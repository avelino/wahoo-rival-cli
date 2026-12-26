//! Conversation with the configuration channel. See docs/protocol.md.

use std::collections::{BTreeMap, VecDeque};
use std::future::ready;
use std::io::Write;
use std::pin::Pin;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use futures::{Stream, StreamExt};
use serde::Serialize;
use tokio::time::timeout;

use crate::ble::{self, Session};
use crate::cli::{DumpArgs, PullArgs, SyncArgs};
use crate::config::{self, Ack, Change, Field, Message, Reassembler, Settings};
use crate::local;
use crate::protocol;
use crate::report;

/// The watch answered every request of the captures within two seconds.
const REPLY_TIMEOUT: Duration = Duration::from_secs(10);
/// Settings that the first full message of the watch always carries.
const DUMP_FIELDS: [u16; 2] = [config::WATCH_FACE, config::ACCENT_COLOR];

#[derive(Serialize)]
struct DumpReport<'a> {
    settings: &'a Settings,
    /// Hex of every field by id, only with `--raw`.
    #[serde(skip_serializing_if = "Option::is_none")]
    raw: Option<BTreeMap<String, String>>,
}

/// Edits the settings file. The watch changes on the next `config sync`.
pub fn set(change: Change) -> Result<()> {
    let path = local::path()?;
    local::save(&path, &[change])?;
    println!("updated {}", path.display());
    eprintln!("run `config sync` to apply it to the watch");
    Ok(())
}

pub async fn dump(args: DumpArgs, verbose: bool) -> Result<()> {
    let session = Session::open(&args.device, verbose).await?;
    let fields = ble::interruptible(async { Ok(Link::open(&session).await?.fields) }).await;
    session.close().await;
    let fields = fields?;
    let settings = Settings::from_fields(&fields)?;
    let raw = args.raw.then(|| {
        let hex = |field: &Field| (format!("0x{:04x}", field.id), hex::encode(&field.value));
        fields.iter().map(hex).collect()
    });
    let report = DumpReport {
        settings: &settings,
        raw,
    };
    let mut out = std::io::stdout().lock();
    if args.json {
        report::write_json(&mut out, &report)?;
    } else {
        write!(out, "{}", local::render(&settings.changes())?)?;
        for (id, hex) in report.raw.iter().flatten() {
            writeln!(out, "# {id} {hex}")?;
        }
    }
    Ok(())
}

/// Copies the settings of the watch into the settings file.
pub async fn pull(args: PullArgs, verbose: bool) -> Result<()> {
    let session = Session::open(&args.device, verbose).await?;
    let fields = ble::interruptible(async { Ok(Link::open(&session).await?.fields) }).await;
    session.close().await;
    let settings = Settings::from_fields(&fields?)?;
    let path = local::path()?;
    let changes = settings.changes();
    local::save(&path, &changes)?;
    println!("updated {}", path.display());
    let kept = local::kept(&local::load(&path)?, &changes);
    if !kept.is_empty() {
        eprintln!("the watch did not report these, the file keeps them:");
        eprint!("{}", local::render(&kept)?);
    }
    Ok(())
}

/// Writes to the watch the settings that differ from the file.
pub async fn sync(args: SyncArgs, verbose: bool) -> Result<()> {
    let changes = local::load(&local::path()?)?;
    let session = Session::open(&args.device, verbose).await?;
    let result = ble::interruptible(apply(&session, &changes, args.dry_run)).await;
    session.close().await;
    result
}

async fn apply(session: &Session, changes: &[Change], dry_run: bool) -> Result<()> {
    let mut link = Link::open(session).await?;
    let plan = config::plan(&link.fields, changes)?;
    if plan.is_empty() {
        println!("the watch already matches the file");
        return Ok(());
    }
    // The app counts messages from 1.
    for (sequence, field) in (1..).zip(&plan) {
        let payload = Message::setting(field.id, field.value.clone()).encode();
        let max_frame = session.max_write().min(config::MAX_FRAME);
        let frames = config::fragment(sequence, &payload, max_frame)?;
        if dry_run {
            for frame in &frames {
                println!("{}", hex::encode(frame));
            }
            continue;
        }
        session.send_config(&frames).await?;
        let last = u8::try_from(frames.len() - 1)?;
        link.replies.acknowledged(sequence, last).await?;
        link.replies.echoed(field.id, &field.value).await?;
        println!("0x{:04x}: written and confirmed by the watch", field.id);
    }
    if dry_run {
        eprintln!("dry run: nothing was changed on the watch");
    }
    Ok(())
}

type Frames = Pin<Box<dyn Stream<Item = Vec<u8>> + Send>>;

/// A session whose configuration channel is open.
struct Link {
    replies: Replies<Frames>,
    fields: Vec<Field>,
}

impl Link {
    async fn open(session: &Session) -> Result<Self> {
        // Open the stream first so early frames are not lost.
        let notifications = session.notifications().await?;
        // The watch ignores the hello until every channel has a subscriber.
        for uuid in protocol::RIVAL_CHANNELS {
            let channel = session.rival_channel(uuid)?;
            session.subscribe(&channel).await?;
        }
        let frames = notifications.filter_map(|notification| {
            ready((notification.uuid == protocol::CONFIG_CHANNEL).then_some(notification.value))
        });
        let mut replies = Replies::new(frames.boxed());
        session.send_config(&[config::HELLO.to_vec()]).await?;
        let fields = replies.settings().await?;
        Ok(Self { replies, fields })
    }
}

/// Frames of the watch, read in the order that a request needs them.
struct Replies<S> {
    frames: S,
    reassembler: Reassembler,
    /// Settings that arrived while waiting for an ack.
    held: VecDeque<Vec<Field>>,
}

impl<S: Stream<Item = Vec<u8>> + Unpin> Replies<S> {
    fn new(frames: S) -> Self {
        Self {
            frames,
            reassembler: Reassembler::default(),
            held: VecDeque::new(),
        }
    }

    async fn frame(&mut self) -> Result<Vec<u8>> {
        self.frames
            .next()
            .await
            .context("the notification stream ended")
    }

    fn fields(&mut self, frame: &[u8]) -> Result<Option<Vec<Field>>> {
        let Some(payload) = self.reassembler.push(frame)? else {
            return Ok(None);
        };
        let message = Message::parse(&payload)?;
        Ok(message.watch_fields().map(<[Field]>::to_vec))
    }

    async fn next_fields(&mut self) -> Result<Vec<Field>> {
        loop {
            if let Some(fields) = self.held.pop_front() {
                return Ok(fields);
            }
            let frame = self.frame().await?;
            if let Some(fields) = self.fields(&frame)? {
                return Ok(fields);
            }
        }
    }

    /// Waits for the full settings and skips partial updates.
    async fn settings(&mut self) -> Result<Vec<Field>> {
        let search = async {
            loop {
                let fields = self.next_fields().await?;
                if DUMP_FIELDS
                    .iter()
                    .all(|id| fields.iter().any(|field| field.id == *id))
                {
                    return Ok(fields);
                }
            }
        };
        timeout(REPLY_TIMEOUT, search)
            .await
            .context("the watch did not send its settings")?
    }

    async fn acknowledged(&mut self, sequence: u8, last: u8) -> Result<()> {
        let search = async {
            loop {
                let frame = self.frame().await?;
                match Ack::parse(&frame) {
                    Some(ack) if (ack.sequence, ack.fragment) == (sequence, last) => {
                        return anyhow::Ok(ack.status);
                    }
                    Some(_) => {}
                    None => {
                        let fields = self.fields(&frame)?;
                        self.held.extend(fields);
                    }
                }
            }
        };
        let status = timeout(REPLY_TIMEOUT, search)
            .await
            .context("the watch did not acknowledge the write")??;
        ensure!(
            status == 0,
            "the watch refused the write: status 0x{status:02x}"
        );
        Ok(())
    }

    /// The watch sends back every setting that it stored.
    async fn echoed(&mut self, id: u16, value: &[u8]) -> Result<()> {
        let search = async {
            loop {
                let fields = self.next_fields().await?;
                if fields.iter().any(|f| f.id == id && f.value == value) {
                    return Ok(());
                }
            }
        };
        timeout(REPLY_TIMEOUT, search)
            .await
            .context("the watch acknowledged the write but did not confirm the new value")?
    }
}

#[cfg(test)]
mod tests {
    use futures::stream;

    use super::*;
    use crate::config::{ACCENT_COLOR, LIGHT_MODE, WATCH_FACE};

    fn replies(frames: Vec<Vec<u8>>) -> Replies<impl Stream<Item = Vec<u8>> + Unpin> {
        Replies::new(stream::iter(frames))
    }

    fn message(id: u16, value: &[u8]) -> Vec<Vec<u8>> {
        let payload = Message::setting(id, value.to_vec()).encode();
        config::fragment(0, &payload, 20).expect("frames")
    }

    /// Small stand-in for the dump: the real one carries private data.
    fn dump_frames() -> Vec<Vec<u8>> {
        let mut dump = Message::setting(ACCENT_COLOR, vec![0]);
        let face = Field {
            id: WATCH_FACE,
            value: vec![0],
        };
        dump.sections[1][0].fields.push(face);
        config::fragment(0, &dump.encode(), 20).expect("frames")
    }

    #[tokio::test]
    async fn settings_skip_partial_updates() {
        let mut frames = vec![vec![0x18, 0, 0]];
        frames.extend(message(0x74, &[1]));
        frames.extend(dump_frames());
        let fields = replies(frames).settings().await.expect("settings");
        assert_eq!(fields.len(), 2);
        assert!(replies(message(0x74, &[1])).settings().await.is_err());
    }

    #[tokio::test]
    async fn acknowledged_checks_sequence_fragment_and_status() {
        let ack = |frame: [u8; 4]| vec![vec![0x17, 9, 0, 0], frame.to_vec()];
        assert!(
            replies(ack([0x17, 1, 1, 0]))
                .acknowledged(1, 1)
                .await
                .is_ok()
        );
        assert!(
            replies(ack([0x17, 1, 0, 0]))
                .acknowledged(1, 1)
                .await
                .is_err()
        );
        let refused = replies(ack([0x17, 1, 1, 3])).acknowledged(1, 1).await;
        assert!(refused.expect_err("refused").to_string().contains("0x03"));
    }

    #[tokio::test]
    async fn echo_must_carry_the_written_value() {
        let mut frames = message(LIGHT_MODE, &[5]);
        frames.extend(message(ACCENT_COLOR, &[5]));
        assert!(
            replies(frames.clone())
                .echoed(ACCENT_COLOR, &[5])
                .await
                .is_ok()
        );
        assert!(replies(frames).echoed(ACCENT_COLOR, &[4]).await.is_err());
    }

    #[tokio::test]
    async fn echo_before_the_ack_is_kept() {
        let mut frames = message(ACCENT_COLOR, &[5]);
        frames.push(vec![0x17, 1, 0, 0]);
        let mut replies = replies(frames);
        replies.acknowledged(1, 0).await.expect("ack");
        replies.echoed(ACCENT_COLOR, &[5]).await.expect("echo");
    }
}
