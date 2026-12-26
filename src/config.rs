//! Codec for the configuration messages on channel e019. See docs/protocol.md.

use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

/// First bytes of the frames on e019.
const FRAGMENT: u8 = 0x15;
const LAST_FRAGMENT: u8 = 0x16;
const ACK: u8 = 0x17;
/// The app opens every session with this frame and the watch answers with its
/// whole configuration.
pub const HELLO: [u8; 2] = [0x18, 0x00];

/// The app writes values up to this size, which needs an ATT MTU of 185.
pub const MAX_FRAME: usize = 182;
const FRAME_HEADER: usize = 3;

/// Number of sections in a message from the app.
const APP_SECTIONS: usize = 12;
/// Section with the watch settings and the workout profiles.
const WATCH_SECTION: usize = 1;
/// Index of the node that holds the settings of the watch itself.
const WATCH_NODE: u16 = 0xffff;

pub const WATCH_FACE: u16 = 0x39;
pub const ACCENT_COLOR: u16 = 0x3b;
pub const LIGHT_MODE: u16 = 0x61;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub id: u16,
    pub value: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub kind: u8,
    pub index: u16,
    pub fields: Vec<Field>,
    /// Field id and Unix time.
    pub timestamps: Vec<(u16, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub kind: u8,
    pub sections: Vec<Vec<Node>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum Accent {
    Blue = 0,
    Green = 2,
    Yellow = 3,
    Orange = 4,
    Red = 5,
    Purple = 6,
    Gray = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum Face {
    UtilityAnalog = 0,
    SimpleAnalog = 1,
    UtilityDigital = 2,
    SimpleDigital = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum LightMode {
    Off = 0,
    On = 1,
    Auto = 2,
}

/// Widgets whose toggle was seen on the wire. The watch has more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
#[repr(u8)]
pub enum Widget {
    WorldClock = 1,
    Steps = 2,
    WorkoutCalories = 4,
    Battery = 6,
    HeartRate = 10,
}

/// Decoded value of `WATCH_FACE`: the face, then one node per widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchFace {
    nodes: Vec<Node>,
}

/// One setting to write. Only settings seen in a capture of the app are here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Accent(Accent),
    LightMode(LightMode),
    Face(Face),
    Badge(bool),
    Widget(Widget, bool),
}

/// Settings with a confirmed meaning. `None` when the watch did not send the
/// field or sent a value never seen in a capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub watch_face: Option<Face>,
    pub accent_color: Option<Accent>,
    pub light_mode: Option<LightMode>,
    pub notification_badge: Option<bool>,
    pub widgets: Vec<WidgetState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WidgetState {
    pub id: u8,
    pub name: Option<Widget>,
    pub enabled: bool,
}

/// Joins fragments into message payloads.
#[derive(Debug, Default)]
pub struct Reassembler {
    sequence: u8,
    next: u8,
    payload: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ack {
    pub sequence: u8,
    pub fragment: u8,
    pub status: u8,
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let (head, rest) = self
            .rest
            .split_at_checked(length)
            .context("truncated configuration message")?;
        self.rest = rest;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into()?)
    }

    fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn node(&mut self) -> Result<Node> {
        let [kind] = self.array()?;
        let index = self.u16()?;
        let mut fields = Vec::new();
        for _ in 0..self.u16()? {
            let id = self.u16()?;
            let length = self.u16()?.into();
            let value = self.take(length)?.to_vec();
            fields.push(Field { id, value });
        }
        let mut timestamps = Vec::new();
        for _ in 0..self.u16()? {
            timestamps.push((self.u16()?, self.array().map(u32::from_le_bytes)?));
        }
        Ok(Node {
            kind,
            index,
            fields,
            timestamps,
        })
    }
}

impl Node {
    fn write(&self, out: &mut Vec<u8>) {
        out.push(self.kind);
        out.extend(self.index.to_le_bytes());
        write_count(out, self.fields.len());
        for field in &self.fields {
            out.extend(field.id.to_le_bytes());
            write_count(out, field.value.len());
            out.extend(&field.value);
        }
        write_count(out, self.timestamps.len());
        for (id, time) in &self.timestamps {
            out.extend(id.to_le_bytes());
            out.extend(time.to_le_bytes());
        }
    }

    fn byte(&self, id: u16) -> Option<u8> {
        let field = self.fields.iter().find(|field| field.id == id)?;
        field.value.first().copied()
    }

    /// Overwrites a field without changing its size.
    fn set(&mut self, id: u16, number: u8) -> Result<()> {
        let field = self
            .fields
            .iter_mut()
            .find(|field| field.id == id && !field.value.is_empty())
            .with_context(|| format!("the watch face block has no field {id}"))?;
        field.value.fill(0);
        field.value[0] = number;
        Ok(())
    }
}

/// Counts come from parsed messages or from values the CLI bounds.
fn write_count(out: &mut Vec<u8>, count: usize) {
    let count = u16::try_from(count).expect("count fits the 16-bit wire field");
    out.extend(count.to_le_bytes());
}

impl Message {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader { rest: bytes };
        let [kind] = reader.array()?;
        let mut sections = Vec::new();
        while !reader.rest.is_empty() {
            let count = reader.u16()?;
            sections.push((0..count).map(|_| reader.node()).collect::<Result<_>>()?);
        }
        ensure!(
            !sections.is_empty(),
            "configuration message without sections"
        );
        Ok(Self { kind, sections })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![self.kind];
        for section in &self.sections {
            write_count(&mut out, section.len());
            for node in section {
                node.write(&mut out);
            }
        }
        out
    }

    /// The message the app sends to change one setting of the watch.
    pub fn setting(id: u16, value: Vec<u8>) -> Self {
        let mut sections = vec![Vec::new(); APP_SECTIONS];
        sections[WATCH_SECTION].push(Node {
            kind: 0,
            index: WATCH_NODE,
            fields: vec![Field { id, value }],
            timestamps: Vec::new(),
        });
        Self { kind: 0, sections }
    }

    /// Settings of the watch, without the workout profiles.
    pub fn watch_fields(&self) -> Option<&[Field]> {
        let nodes = self.sections.get(WATCH_SECTION)?;
        let node = nodes.iter().find(|node| node.index == WATCH_NODE)?;
        Some(&node.fields)
    }
}

impl WatchFace {
    /// In the first node, the face id. In the others, the widget id.
    const KIND: u16 = 1;
    const BADGE: u16 = 6;
    const WIDGET_ENABLED: u16 = 4;

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader { rest: bytes };
        let mut nodes = Vec::new();
        while !reader.rest.is_empty() {
            nodes.push(reader.node()?);
        }
        Ok(Self { nodes })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for node in &self.nodes {
            node.write(&mut out);
        }
        out
    }

    fn settings(&mut self) -> Result<&mut Node> {
        self.nodes.first_mut().context("empty watch face block")
    }

    pub fn set_face(&mut self, face: Face) -> Result<()> {
        self.settings()?.set(Self::KIND, face as u8)
    }

    pub fn set_badge(&mut self, on: bool) -> Result<()> {
        self.settings()?.set(Self::BADGE, on.into())
    }

    pub fn set_widget(&mut self, widget: Widget, on: bool) -> Result<()> {
        let kind = [widget as u8, 0];
        self.nodes
            .iter_mut()
            .skip(1)
            .find(|node| {
                let mut fields = node.fields.iter();
                fields.any(|field| field.id == Self::KIND && field.value == kind)
            })
            .with_context(|| format!("the watch does not list the widget {widget:?}"))?
            .set(Self::WIDGET_ENABLED, on.into())
    }
}

impl Reassembler {
    /// Returns the payload when `frame` completes it. Frames that are not
    /// message fragments are ignored.
    pub fn push(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some(&kind @ (FRAGMENT | LAST_FRAGMENT)) = frame.first() else {
            return Ok(None);
        };
        let &[_, sequence, index, ref data @ ..] = frame else {
            bail!("short configuration frame");
        };
        if index == 0 {
            self.payload.clear();
            self.sequence = sequence;
        } else if (sequence, index) != (self.sequence, self.next) {
            self.next = 0;
            bail!("lost a configuration fragment before {sequence}/{index}");
        }
        self.payload.extend(data);
        if kind == LAST_FRAGMENT {
            self.next = 0;
            return Ok(Some(std::mem::take(&mut self.payload)));
        }
        self.next = index.wrapping_add(1);
        Ok(None)
    }
}

impl Ack {
    pub fn parse(frame: &[u8]) -> Option<Self> {
        let &[ACK, sequence, fragment, status] = frame else {
            return None;
        };
        Some(Self {
            sequence,
            fragment,
            status,
        })
    }
}

/// Splits a payload into frames of at most `max_frame` bytes.
pub fn fragment(sequence: u8, payload: &[u8], max_frame: usize) -> Result<Vec<Vec<u8>>> {
    ensure!(
        max_frame > FRAME_HEADER,
        "frame size {max_frame} is too small"
    );
    let mut chunks: Vec<&[u8]> = payload.chunks(max_frame - FRAME_HEADER).collect();
    if chunks.is_empty() {
        chunks.push(&[]);
    }
    let last = u8::try_from(chunks.len() - 1).context("message needs too many frames")?;
    Ok((0..=last)
        .zip(chunks)
        .map(|(index, chunk)| {
            let kind = if index == last {
                LAST_FRAGMENT
            } else {
                FRAGMENT
            };
            [&[kind, sequence, index], chunk].concat()
        })
        .collect())
}

impl Change {
    fn field(self) -> u16 {
        match self {
            Self::Accent(_) => ACCENT_COLOR,
            Self::LightMode(_) => LIGHT_MODE,
            Self::Face(_) | Self::Badge(_) | Self::Widget(..) => WATCH_FACE,
        }
    }

    /// The new value of the field, given the one the watch has now.
    fn value(self, current: &[u8]) -> Result<Vec<u8>> {
        let edit = |edit: &dyn Fn(&mut WatchFace) -> Result<()>| {
            let mut block = WatchFace::parse(current)?;
            edit(&mut block)?;
            Ok(block.encode())
        };
        match self {
            Self::Accent(accent) => Ok(vec![accent as u8]),
            Self::LightMode(mode) => Ok(vec![mode as u8]),
            Self::Face(face) => edit(&|block| block.set_face(face)),
            Self::Badge(on) => edit(&|block| block.set_badge(on)),
            Self::Widget(widget, on) => edit(&|block| block.set_widget(widget, on)),
        }
    }
}

/// The variant with this wire code, if a capture showed it.
fn known<T: ValueEnum + Copy>(code: u8, wire: impl Fn(T) -> u8) -> Option<T> {
    T::value_variants()
        .iter()
        .copied()
        .find(|&variant| wire(variant) == code)
}

impl Settings {
    /// Changes that bring another copy to these settings.
    pub fn changes(&self) -> Vec<Change> {
        let widgets = self.widgets.iter();
        [
            self.watch_face.map(Change::Face),
            self.accent_color.map(Change::Accent),
            self.light_mode.map(Change::LightMode),
            self.notification_badge.map(Change::Badge),
        ]
        .into_iter()
        .flatten()
        .chain(widgets.filter_map(|w| Some(Change::Widget(w.name?, w.enabled))))
        .collect()
    }

    pub fn from_fields(fields: &[Field]) -> Result<Self> {
        let value = |id| fields.iter().find(|f| f.id == id).map(|f| &f.value[..]);
        let byte = |id| value(id).and_then(|v| v.first().copied());
        let face = value(WATCH_FACE).map(WatchFace::parse).transpose()?;
        let (settings, widgets) = match &face {
            Some(face) => (face.nodes.first(), face.nodes.get(1..).unwrap_or_default()),
            None => (None, &[][..]),
        };
        Ok(Self {
            watch_face: settings
                .and_then(|node| node.byte(WatchFace::KIND))
                .and_then(|code| known(code, |face: Face| face as u8)),
            accent_color: byte(ACCENT_COLOR).and_then(|code| known(code, |a: Accent| a as u8)),
            light_mode: byte(LIGHT_MODE).and_then(|code| known(code, |m: LightMode| m as u8)),
            notification_badge: settings
                .and_then(|node| node.byte(WatchFace::BADGE))
                .map(|badge| badge != 0),
            widgets: widgets.iter().filter_map(WidgetState::new).collect(),
        })
    }
}

/// The fields that `changes` alter, with their new values. Several changes to
/// the same field become one write. The watch leaves out a light mode that was
/// never changed, so a missing field is written too when its value stands alone.
pub fn plan(current: &[Field], changes: &[Change]) -> Result<Vec<Field>> {
    let mut wanted = current.to_vec();
    for change in changes {
        let id = change.field();
        match wanted.iter_mut().find(|field| field.id == id) {
            Some(field) => field.value = change.value(&field.value)?,
            None => {
                let value = change
                    .value(&[])
                    .with_context(|| format!("the watch did not report field 0x{id:02x}"))?;
                wanted.push(Field { id, value });
            }
        }
    }
    wanted.retain(|field| !current.contains(field));
    Ok(wanted)
}

impl WidgetState {
    fn new(node: &Node) -> Option<Self> {
        let id = node.byte(WatchFace::KIND)?;
        Some(Self {
            id,
            name: known(id, |widget: Widget| widget as u8),
            enabled: node.byte(WatchFace::WIDGET_ENABLED)? != 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACE_FRAMES: [&str; 2] = [
        "151100000000010000ffff01003900d60000ffff05000100020003000200020000000300020002000500020002000600010000000000ffff02000100020006000400010000000000ffff0200010002000a000400010000000000ffff02000100020002000400010000000000ffff0400010002000100020004005858580003000400000000000400010000000000ffff02000100020004000400010000000000ffff02000100020005000400010000000000ffff0200",
        "1611010100020007000400010000000000ffff02000100020008000400010000000000ffff02000100020009000400010000000000000000000000000000000000000000000000000000",
    ];

    fn bytes(hex: &str) -> Vec<u8> {
        hex::decode(hex).expect("hex")
    }

    fn join(frames: &[Vec<u8>]) -> Vec<u8> {
        let mut reassembler = Reassembler::default();
        let mut payloads = frames
            .iter()
            .filter_map(|f| reassembler.push(f).expect("frame"));
        let payload = payloads.next().expect("payload");
        assert!(payloads.next().is_none());
        payload
    }

    fn captured_face() -> WatchFace {
        let frames = FACE_FRAMES.map(bytes);
        let message = Message::parse(&join(&frames)).expect("message");
        let fields = message.watch_fields().expect("fields");
        assert_eq!((fields.len(), fields[0].id), (1, WATCH_FACE));
        WatchFace::parse(&fields[0].value).expect("face")
    }

    /// The captured message with one byte of the watch face value replaced.
    fn captured_face_with(changes: &[(usize, u8)]) -> Vec<Vec<u8>> {
        let mut payload = join(&FACE_FRAMES.map(bytes));
        for &(offset, value) in changes {
            payload[14 + offset] = value;
        }
        fragment(0x11, &payload, MAX_FRAME).expect("frames")
    }

    fn frames(id: u16, value: Vec<u8>, sequence: u8) -> Vec<Vec<u8>> {
        fragment(sequence, &Message::setting(id, value).encode(), MAX_FRAME).expect("frames")
    }

    #[test]
    fn accent_color_frames_match_the_app() {
        // Sequence and value of every color change in the capture.
        let captured = [
            (0x09, Accent::Red, "05"),
            (0x0a, Accent::Blue, "00"),
            (0x0b, Accent::Green, "02"),
            (0x0c, Accent::Yellow, "03"),
            (0x0d, Accent::Orange, "04"),
            (0x0e, Accent::Purple, "06"),
            (0x0f, Accent::Gray, "07"),
        ];
        for (sequence, accent, value) in captured {
            let zeros = "00".repeat(22);
            let expected = format!("16{sequence:02x}00000000010000ffff01003b000100{value}{zeros}");
            let sent = frames(ACCENT_COLOR, vec![accent as u8], sequence);
            assert_eq!(sent, [bytes(&expected)], "{accent:?}");
        }
    }

    #[test]
    fn light_mode_frame_matches_the_app() {
        let sent = frames(LIGHT_MODE, vec![LightMode::Off as u8], 0x22);
        let expected =
            "162200000000010000ffff0100610001000000000000000000000000000000000000000000000000";
        assert_eq!(sent, [bytes(expected)]);
        assert_eq!((LightMode::On as u8, LightMode::Auto as u8), (1, 2));
    }

    #[test]
    fn watch_face_frames_round_trip() {
        let sent = frames(WATCH_FACE, captured_face().encode(), 0x11);
        assert_eq!(sent, FACE_FRAMES.map(bytes));
    }

    #[test]
    fn watch_face_edits_match_the_captured_bytes() {
        // Offsets and values the app changed in the capture.
        for (face, code) in [
            (Face::UtilityAnalog, 0),
            (Face::SimpleAnalog, 1),
            (Face::UtilityDigital, 2),
            (Face::SimpleDigital, 3),
        ] {
            let mut edited = captured_face();
            edited.set_face(face).expect("face");
            let sent = frames(WATCH_FACE, edited.encode(), 0x11);
            assert_eq!(sent, captured_face_with(&[(9, code)]), "{face:?}");
        }
        for (widget, offset) in [
            (Widget::Battery, 51),
            (Widget::HeartRate, 69),
            (Widget::Steps, 87),
            (Widget::WorldClock, 121),
            (Widget::WorkoutCalories, 139),
        ] {
            let mut edited = captured_face();
            edited.set_widget(widget, true).expect("widget");
            let sent = frames(WATCH_FACE, edited.encode(), 0x11);
            assert_eq!(sent, captured_face_with(&[(offset, 1)]), "{widget:?}");
            edited.set_widget(widget, false).expect("widget");
            assert_eq!(edited, captured_face());
        }
        let mut edited = captured_face();
        edited.set_badge(true).expect("badge");
        let sent = frames(WATCH_FACE, edited.encode(), 0x11);
        assert_eq!(sent, captured_face_with(&[(33, 1)]));
    }

    #[test]
    fn edits_fail_when_the_block_lacks_the_field() {
        let mut empty = WatchFace { nodes: Vec::new() };
        assert!(empty.set_face(Face::SimpleAnalog).is_err());
        assert!(empty.set_badge(true).is_err());
        assert!(empty.set_widget(Widget::Steps, true).is_err());
    }

    #[test]
    fn reads_the_echo_of_the_watch() {
        let echo = "16000000010000ffff00000000010000ffff01003b00010005000000000000000000000000000000000000";
        let message = Message::parse(&join(&[bytes(echo)])).expect("message");
        let expected = Field {
            id: ACCENT_COLOR,
            value: vec![5],
        };
        assert_eq!(message.watch_fields(), Some(&[expected][..]));
        assert_eq!(message.sections.len(), 10);
    }

    #[test]
    fn keeps_timestamps_and_every_node() {
        let node = Node {
            kind: 0,
            index: 7,
            fields: vec![Field {
                id: 0x26,
                value: vec![1, 2, 3],
            }],
            timestamps: vec![(7, 1_700_000_000)],
        };
        let message = Message {
            kind: 0,
            sections: vec![vec![], vec![node.clone(), node]],
        };
        assert_eq!(Message::parse(&message.encode()).expect("message"), message);
        assert_eq!(message.watch_fields(), None);
    }

    #[test]
    fn parses_acks() {
        let ack = Ack::parse(&[0x17, 0x11, 1, 0]).expect("ack");
        assert_eq!(
            ack,
            Ack {
                sequence: 0x11,
                fragment: 1,
                status: 0
            }
        );
        assert_eq!(Ack::parse(&[0x17, 1, 0]), None);
        assert_eq!(Ack::parse(&[0x18, 0, 0, 0]), None);
    }

    #[test]
    fn reassembly_rejects_gaps_and_recovers() {
        let [first, last] = FACE_FRAMES.map(bytes);
        let mut reassembler = Reassembler::default();
        assert!(reassembler.push(&last).is_err());
        assert!(reassembler.push(&[0x15, 1]).is_err());
        assert!(
            reassembler
                .push(&[0x17, 1, 0, 0])
                .expect("not data")
                .is_none()
        );
        assert!(reassembler.push(&first).expect("first").is_none());
        assert!(reassembler.push(&last).expect("last").is_some());
    }

    #[test]
    fn truncated_messages_are_errors() {
        let payload = join(&FACE_FRAMES.map(bytes));
        // The tail is only empty sections, so cut inside the node.
        for cut in 0..payload.len() - 20 {
            let parsed = Message::parse(&payload[..cut]);
            assert!(parsed.is_err() || cut == 3, "{cut}");
        }
        let value = captured_face().encode();
        for cut in 1..18 {
            assert!(WatchFace::parse(&value[..cut]).is_err(), "{cut}");
        }
    }

    #[test]
    fn fragment_limits() {
        assert!(fragment(1, &[0; 10], FRAME_HEADER).is_err());
        assert!(fragment(1, &[0; 300], FRAME_HEADER + 1).is_err());
        assert_eq!(fragment(1, &[], MAX_FRAME).expect("frames"), [[0x16, 1, 0]]);
    }

    #[test]
    fn changes_name_their_field() {
        let changes = [
            (Change::Accent(Accent::Red), ACCENT_COLOR),
            (Change::LightMode(LightMode::On), LIGHT_MODE),
            (Change::Face(Face::SimpleDigital), WATCH_FACE),
            (Change::Badge(true), WATCH_FACE),
            (Change::Widget(Widget::Steps, true), WATCH_FACE),
        ];
        for (change, field) in changes {
            assert_eq!(change.field(), field, "{change:?}");
        }
    }

    #[test]
    fn changes_produce_the_new_value() {
        let red = Change::Accent(Accent::Red);
        assert_eq!(red.value(&[0]).expect("value"), [5]);
        let auto = Change::LightMode(LightMode::Auto);
        assert_eq!(auto.value(&[0]).expect("value"), [2]);
        let current = captured_face().encode();
        for (change, offset, value) in [
            (Change::Face(Face::UtilityAnalog), 9, 0),
            (Change::Badge(true), 33, 1),
            (Change::Widget(Widget::Steps, true), 87, 1),
        ] {
            let mut expected = current.clone();
            expected[offset] = value;
            assert_eq!(change.value(&current).expect("value"), expected);
            assert!(change.value(&[1, 2]).is_err(), "{change:?}");
        }
    }

    #[test]
    fn settings_from_the_captured_fields() {
        let mut face = captured_face();
        face.set_widget(Widget::Steps, true).expect("widget");
        let fields = [
            Field {
                id: WATCH_FACE,
                value: face.encode(),
            },
            Field {
                id: ACCENT_COLOR,
                value: vec![0],
            },
            Field {
                id: LIGHT_MODE,
                value: vec![2],
            },
        ];
        let settings = Settings::from_fields(&fields).expect("settings");
        assert_eq!(settings.watch_face, Some(Face::SimpleDigital));
        assert_eq!(settings.accent_color, Some(Accent::Blue));
        assert_eq!(settings.light_mode, Some(LightMode::Auto));
        assert_eq!(settings.notification_badge, Some(false));
        let ids: Vec<u8> = settings.widgets.iter().map(|w| w.id).collect();
        assert_eq!(ids, [6, 10, 2, 1, 4, 5, 7, 8, 9]);
        let on: Vec<_> = settings.widgets.iter().filter(|w| w.enabled).collect();
        assert_eq!(on.len(), 1);
        assert_eq!(on[0].name, Some(Widget::Steps));
    }

    #[test]
    fn plan_merges_changes_and_skips_what_is_already_set() {
        let face = captured_face();
        let current = [
            Field {
                id: WATCH_FACE,
                value: face.encode(),
            },
            Field {
                id: ACCENT_COLOR,
                value: vec![0],
            },
            Field {
                id: LIGHT_MODE,
                value: vec![2],
            },
        ];
        let changes = [
            Change::Accent(Accent::Red),
            Change::LightMode(LightMode::Auto),
            Change::Face(Face::SimpleAnalog),
            Change::Widget(Widget::Steps, true),
            Change::Badge(false),
        ];
        let mut edited = face;
        edited.set_face(Face::SimpleAnalog).expect("face");
        edited.set_widget(Widget::Steps, true).expect("widget");
        let expected = [
            Field {
                id: WATCH_FACE,
                value: edited.encode(),
            },
            Field {
                id: ACCENT_COLOR,
                value: vec![5],
            },
        ];
        assert_eq!(plan(&current, &changes).expect("plan"), expected);
        assert!(plan(&current, &[]).expect("plan").is_empty());
    }

    #[test]
    fn plan_writes_a_setting_the_watch_does_not_report() {
        // A watch that never changed the light mode leaves the field out.
        let light = plan(&[], &[Change::LightMode(LightMode::Auto)]).expect("plan");
        let expected = Field {
            id: LIGHT_MODE,
            value: vec![2],
        };
        assert_eq!(light, [expected]);
        assert!(plan(&[], &[Change::Badge(true)]).is_err());
    }

    #[test]
    fn settings_become_changes() {
        let fields = [
            Field {
                id: WATCH_FACE,
                value: captured_face().encode(),
            },
            Field {
                id: ACCENT_COLOR,
                value: vec![6],
            },
        ];
        let changes = Settings::from_fields(&fields).expect("settings").changes();
        let mut expected = vec![
            Change::Face(Face::SimpleDigital),
            Change::Accent(Accent::Purple),
            Change::Badge(false),
        ];
        // The four widgets without a confirmed name are left out.
        let widgets = [
            Widget::Battery,
            Widget::HeartRate,
            Widget::Steps,
            Widget::WorldClock,
            Widget::WorkoutCalories,
        ];
        expected.extend(widgets.map(|widget| Change::Widget(widget, false)));
        assert_eq!(changes, expected);
    }

    #[test]
    fn unknown_values_are_not_guessed() {
        let fields = [Field {
            id: ACCENT_COLOR,
            value: vec![1],
        }];
        let settings = Settings::from_fields(&fields).expect("settings");
        assert_eq!(settings.accent_color, None);
        assert_eq!(settings.watch_face, None);
        assert!(settings.widgets.is_empty());
        let broken = [Field {
            id: WATCH_FACE,
            value: vec![1],
        }];
        assert!(Settings::from_fields(&broken).is_err());
    }
}
