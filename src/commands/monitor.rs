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
    let targets = select_targets(&session.services(), args.characteristic)?;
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

fn select_targets(services: &BTreeSet<Service>, only: Option<Uuid>) -> Result<Vec<Characteristic>> {
    let wanted: Vec<&Characteristic> = services
        .iter()
        .flat_map(|service| &service.characteristics)
        .filter(|c| only.is_none_or(|uuid| c.uuid == uuid))
        .collect();
    if let (Some(uuid), true) = (only, wanted.is_empty()) {
        bail!("characteristic {uuid} not found on this device");
    }
    let notifying = CharPropFlags::NOTIFY | CharPropFlags::INDICATE;
    let targets: Vec<Characteristic> = wanted
        .into_iter()
        .filter(|c| c.properties.intersects(notifying))
        .cloned()
        .collect();
    if targets.is_empty() {
        bail!("nothing to monitor: no NOTIFY or INDICATE characteristic selected");
    }
    Ok(targets)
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

    fn characteristic(short: u16, properties: CharPropFlags) -> Characteristic {
        Characteristic {
            uuid: uuid_from_u16(short),
            service_uuid: uuid_from_u16(0x180d),
            properties,
            descriptors: BTreeSet::new(),
        }
    }

    #[test]
    fn selects_notifying_characteristics() {
        let services = BTreeSet::from([Service {
            uuid: uuid_from_u16(0x180d),
            primary: true,
            characteristics: BTreeSet::from([
                characteristic(0x2a37, CharPropFlags::NOTIFY),
                characteristic(0x2a38, CharPropFlags::READ),
            ]),
        }]);
        let all = select_targets(&services, None).map(|targets| targets.len());
        assert_eq!(all.ok(), Some(1));
        assert!(select_targets(&services, Some(uuid_from_u16(0x2a38))).is_err());
        assert!(select_targets(&services, Some(uuid_from_u16(0x2a19))).is_err());
    }
}
