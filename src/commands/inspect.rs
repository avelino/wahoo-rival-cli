use std::path::Path;

use anyhow::{Context, Result, bail};
use btleplug::api::CharPropFlags;
use chrono::{Local, SecondsFormat};

use crate::ble::{self, Session};
use crate::cli::InspectArgs;
use crate::report::{self, DeviceRef, InspectReport, SCHEMA_VERSION, ServiceReport};

pub async fn run(args: InspectArgs, verbose: bool) -> Result<()> {
    if let Some(path) = &args.out {
        check_parent(path)?;
    }
    let session = Session::open(&args.device, verbose).await?;
    let services = ble::interruptible(dump(&session, args.read, verbose)).await;
    session.close().await;
    let report = InspectReport {
        schema_version: SCHEMA_VERSION,
        timestamp: Local::now().to_rfc3339_opts(SecondsFormat::Millis, false),
        device: DeviceRef::new(session.device()),
        read_performed: args.read,
        services: services?,
    };
    if let Some(path) = &args.out {
        save(path, &report)?;
    }
    let mut out = std::io::stdout().lock();
    if args.json {
        report::write_json(&mut out, &report)?;
    } else {
        report::write_inspect(&mut out, &report)?;
    }
    Ok(())
}

/// Fails before scanning when the report could never be saved.
fn check_parent(path: &Path) -> Result<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() && !parent.is_dir() => {
            bail!("directory {} does not exist", parent.display())
        }
        _ => Ok(()),
    }
}

fn save(path: &Path, report: &InspectReport) -> Result<()> {
    let mut json = Vec::new();
    report::write_json(&mut json, report)?;
    std::fs::write(path, json).with_context(|| format!("could not write {}", path.display()))?;
    eprintln!("report written to {}", path.display());
    Ok(())
}

/// A failed read is recorded on its characteristic and the dump goes on.
async fn dump(session: &Session, read: bool, verbose: bool) -> Result<Vec<ServiceReport>> {
    let mut connected = true;
    let mut reports = Vec::new();
    for service in session.services() {
        let mut report = ServiceReport::new(&service);
        let entries = report.characteristics.iter_mut();
        for (characteristic, entry) in service.characteristics.iter().zip(entries) {
            if !read || !characteristic.properties.contains(CharPropFlags::READ) {
                continue;
            }
            if verbose {
                eprintln!("reading {}", characteristic.uuid);
            }
            let result = if connected {
                session.read(characteristic).await
            } else {
                Err("device disconnected".to_string())
            };
            if connected && result.is_err() && !session.is_connected().await {
                eprintln!("warning: the device disconnected, the report is partial");
                connected = false;
            }
            entry.set_read(result);
        }
        reports.push(report);
    }
    Ok(reports)
}
