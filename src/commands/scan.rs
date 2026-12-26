use std::time::Duration;

use anyhow::Result;

use crate::ble;
use crate::cli::ScanArgs;
use crate::report;

pub async fn run(args: ScanArgs, verbose: bool) -> Result<()> {
    let adapter = ble::adapter().await?;
    eprintln!("scanning for {}s...", args.timeout);
    let found = ble::scan(&adapter, Duration::from_secs(args.timeout), None).await?;
    if verbose {
        eprintln!("{} peripherals seen", found.len());
    }
    let infos: Vec<_> = found.into_iter().map(|f| f.info).collect();
    let devices = report::scan_devices(&infos, args.all);
    if devices.is_empty() && !args.all {
        eprintln!("no Wahoo or RIVAL device found, rerun with --all to list every device");
    }
    let mut out = std::io::stdout().lock();
    if args.json {
        report::write_json(&mut out, &devices)?;
    } else {
        report::write_scan(&mut out, &devices)?;
    }
    Ok(())
}
