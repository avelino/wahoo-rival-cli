use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use btleplug::api::{CharPropFlags, Characteristic, Service, ValueNotification};
use chrono::{Local, SecondsFormat};
use futures::StreamExt;
use tokio::time::{Instant, interval, sleep};
use uuid::Uuid;

use crate::ble::Session;
use crate::cli::MonitorArgs;
use crate::protocol;
use crate::report::{self, MonitorFrame};

pub async fn run(args: MonitorArgs, verbose: bool) -> Result<()> {
    let session = Session::open(&args.device, verbose).await?;
    let result = monitor(&session, &args).await;
    session.close().await;
    result
}

/// Ctrl-C is a normal way to stop, so it ends in success.
async fn monitor(session: &Session, args: &MonitorArgs) -> Result<()> {
    let selection = Selection::new(args.characteristic, args.all);
    let (targets, description) = select_targets(&session.services(), selection)?;
    eprintln!("monitoring {description}");
    let mut subscribed = Vec::new();
    let result = tokio::select! {
        signal = tokio::signal::ctrl_c() => signal.context("could not listen for Ctrl-C"),
        result = listen(session, args, &targets, &mut subscribed) => result,
    };
    if session.is_connected().await {
        for characteristic in &subscribed {
            if let Err(err) = session.unsubscribe(characteristic).await {
                eprintln!("warning: unsubscribe {}: {err:#}", characteristic.uuid);
            }
        }
    }
    result
}

#[derive(Debug, Clone, Copy)]
enum Selection {
    /// The ee06 NOTIFY channels, or everything on a device without ee06.
    Default,
    All,
    Only(Uuid),
}

impl Selection {
    fn new(only: Option<Uuid>, all: bool) -> Self {
        match only {
            Some(uuid) => Self::Only(uuid),
            None if all => Self::All,
            None => Self::Default,
        }
    }
}

/// Returns the characteristics to subscribe to and a short description of the set.
fn select_targets(
    services: &BTreeSet<Service>,
    selection: Selection,
) -> Result<(Vec<Characteristic>, String)> {
    let rival = services.iter().any(|s| s.uuid == protocol::RIVAL_SERVICE);
    let rival_only = matches!(selection, Selection::Default) && rival;
    let wanted: Vec<&Characteristic> = services
        .iter()
        .filter(|service| !rival_only || service.uuid == protocol::RIVAL_SERVICE)
        .flat_map(|service| &service.characteristics)
        .filter(|c| match selection {
            Selection::Only(uuid) => c.uuid == uuid,
            Selection::Default | Selection::All => true,
        })
        .collect();
    if let (Selection::Only(uuid), true) = (selection, wanted.is_empty()) {
        bail!("characteristic {uuid} not found on this device");
    }
    let flags = if rival_only {
        CharPropFlags::NOTIFY
    } else {
        CharPropFlags::NOTIFY | CharPropFlags::INDICATE
    };
    let targets: Vec<Characteristic> = wanted
        .into_iter()
        .filter(|c| c.properties.intersects(flags))
        .cloned()
        .collect();
    if targets.is_empty() {
        if rival_only {
            bail!("nothing to monitor: service ee06 has no NOTIFY characteristic, try --all");
        }
        bail!("nothing to monitor: no NOTIFY or INDICATE characteristic selected");
    }
    let count = targets.len();
    let description = match selection {
        Selection::Only(uuid) => format!("characteristic {uuid}"),
        _ if rival_only => {
            let known = targets
                .iter()
                .filter(|c| protocol::RIVAL_CHANNELS.contains(&c.uuid))
                .count();
            format!(
                "service ee06 only: {count} NOTIFY characteristics ({known} of {} known RIVAL channels), use --all for everything",
                protocol::RIVAL_CHANNELS.len()
            )
        }
        _ => format!("all {count} NOTIFY/INDICATE characteristics"),
    };
    Ok((targets, description))
}

/// Pushes into `subscribed` so the caller can clean up even if this is cancelled.
async fn listen(
    session: &Session,
    args: &MonitorArgs,
    targets: &[Characteristic],
    subscribed: &mut Vec<Characteristic>,
) -> Result<()> {
    // Open the stream first so early frames are not lost.
    let mut frames = session.notifications().await?;
    for target in targets {
        match session.subscribe(target).await {
            Ok(()) => subscribed.push(target.clone()),
            Err(err) => eprintln!("warning: subscribe {}: {err:#}", target.uuid),
        }
    }
    if subscribed.is_empty() {
        bail!("every subscription failed");
    }
    eprintln!("listening for {}s, press Ctrl-C to stop", args.duration);
    let start = Instant::now();
    let deadline = sleep(Duration::from_secs(args.duration));
    tokio::pin!(deadline);
    // The stream does not end when the device drops, so poll the link.
    let mut health = interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            () = &mut deadline => return Ok(()),
            _ = health.tick() => {
                if !session.is_connected().await {
                    bail!("the device disconnected");
                }
            }
            next = frames.next() => {
                let Some(notification) = next else {
                    bail!("the notification stream ended");
                };
                print_frame(notification, start.elapsed(), args.json)?;
            }
        }
    }
}

fn print_frame(notification: ValueNotification, elapsed: Duration, json: bool) -> Result<()> {
    let frame = MonitorFrame {
        timestamp: Local::now().to_rfc3339_opts(SecondsFormat::Millis, false),
        elapsed_s: elapsed.as_millis() as f64 / 1000.0,
        service_uuid: notification.service_uuid,
        characteristic_uuid: notification.uuid,
        name: protocol::classify(notification.uuid).name,
        length: notification.value.len(),
        hex: hex::encode(notification.value),
    };
    let mut out = std::io::stdout().lock();
    if json {
        report::write_json_line(&mut out, &frame)?;
    } else {
        report::write_frame(&mut out, &frame)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use btleplug::api::bleuuid::uuid_from_u16;

    use super::*;

    fn characteristic(uuid: Uuid, properties: CharPropFlags) -> Characteristic {
        Characteristic {
            uuid,
            service_uuid: uuid_from_u16(0x180d),
            properties,
            descriptors: BTreeSet::new(),
        }
    }

    fn service(uuid: Uuid, characteristics: &[(Uuid, CharPropFlags)]) -> Service {
        Service {
            uuid,
            primary: true,
            characteristics: characteristics
                .iter()
                .map(|&(uuid, properties)| characteristic(uuid, properties))
                .collect(),
        }
    }

    fn heart_rate() -> Service {
        service(
            uuid_from_u16(0x180d),
            &[
                (uuid_from_u16(0x2a37), CharPropFlags::NOTIFY),
                (uuid_from_u16(0x2a38), CharPropFlags::READ),
                (uuid_from_u16(0x2a39), CharPropFlags::INDICATE),
            ],
        )
    }

    fn watch() -> BTreeSet<Service> {
        let mut channels: Vec<(Uuid, CharPropFlags)> = protocol::RIVAL_CHANNELS
            .iter()
            .map(|&uuid| {
                let flags = CharPropFlags::WRITE_WITHOUT_RESPONSE | CharPropFlags::NOTIFY;
                (uuid, flags)
            })
            .collect();
        channels.push((uuid_from_u16(0x1234), CharPropFlags::WRITE));
        BTreeSet::from([heart_rate(), service(protocol::RIVAL_SERVICE, &channels)])
    }

    fn selected(services: &BTreeSet<Service>, selection: Selection) -> Vec<Uuid> {
        let (targets, _) = select_targets(services, selection).expect("targets");
        let mut uuids: Vec<Uuid> = targets.iter().map(|c| c.uuid).collect();
        uuids.sort();
        uuids
    }

    #[test]
    fn default_picks_only_the_rival_channels() {
        let mut expected = protocol::RIVAL_CHANNELS.to_vec();
        expected.sort();
        assert_eq!(selected(&watch(), Selection::new(None, false)), expected);
    }

    #[test]
    fn default_without_rival_service_picks_everything_notifying() {
        let services = BTreeSet::from([heart_rate()]);
        let expected = [uuid_from_u16(0x2a37), uuid_from_u16(0x2a39)];
        assert_eq!(selected(&services, Selection::new(None, false)), expected);
    }

    #[test]
    fn all_and_only_selections() {
        assert_eq!(selected(&watch(), Selection::new(None, true)).len(), 7);
        let heart = uuid_from_u16(0x2a37);
        let only = Selection::new(Some(heart), false);
        assert_eq!(selected(&watch(), only), [heart]);
        for missing in [0x2a38, 0x2a19] {
            let selection = Selection::Only(uuid_from_u16(missing));
            assert!(select_targets(&watch(), selection).is_err());
        }
    }

    #[test]
    fn rival_service_without_notify_does_not_fall_back() {
        let silent = service(protocol::RIVAL_SERVICE, &[]);
        let services = BTreeSet::from([heart_rate(), silent]);
        assert!(select_targets(&services, Selection::Default).is_err());
    }
}
