use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use uuid::Uuid;

use crate::protocol;

#[derive(Debug, Parser)]
#[command(name = "wahoo-rival-cli", version)]
#[command(about = "Read-only BLE inspection of the Wahoo ELEMNT RIVAL")]
pub struct Cli {
    /// Print progress details on stderr
    #[arg(short, long, global = true)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Scan for BLE peripherals
    Scan(ScanArgs),
    /// Read device information and battery level
    Info(InfoArgs),
    /// Dump every GATT service, characteristic and descriptor
    Inspect(InspectArgs),
    /// Print notifications and indications
    ///
    /// By default, a device with the RIVAL ee06 service is monitored on the
    /// NOTIFY characteristics of that service only. Any other device is
    /// monitored on every NOTIFY and INDICATE characteristic.
    Monitor(MonitorArgs),
}

#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Scan duration in seconds
    #[arg(
        long,
        default_value_t = 10,
        value_parser = clap::value_parser!(u64).range(1..=3600),
    )]
    pub timeout: u64,

    /// Show every device, not only Wahoo and RIVAL candidates
    #[arg(long)]
    pub all: bool,

    /// Print JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct DeviceArgs {
    /// Case-insensitive substring of the device name
    #[arg(long, value_parser = parse_pattern, conflicts_with = "id")]
    pub name: Option<String>,

    /// Exact platform identifier, as printed by scan
    #[arg(long, value_parser = parse_pattern)]
    pub id: Option<String>,

    /// Seconds to scan while looking for the device
    #[arg(
        long,
        default_value_t = 15,
        value_parser = clap::value_parser!(u64).range(1..=3600),
    )]
    pub timeout: u64,
}

#[derive(Debug, Args)]
pub struct InfoArgs {
    #[command(flatten)]
    pub device: DeviceArgs,

    /// Print JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct InspectArgs {
    #[command(flatten)]
    pub device: DeviceArgs,

    /// Read every characteristic that supports READ
    #[arg(long)]
    pub read: bool,

    /// Print JSON
    #[arg(long)]
    pub json: bool,

    /// Also write the report as pretty JSON to this file
    #[arg(long, value_name = "FILE")]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct MonitorArgs {
    #[command(flatten)]
    pub device: DeviceArgs,

    /// Only subscribe to this characteristic (2a37 or the full 128-bit form)
    #[arg(
        long = "char",
        value_name = "UUID",
        value_parser = protocol::parse_uuid,
    )]
    pub characteristic: Option<Uuid>,

    /// Subscribe to every NOTIFY and INDICATE characteristic, not only ee06
    #[arg(long, conflicts_with = "characteristic")]
    pub all: bool,

    /// Seconds to listen
    #[arg(
        long,
        default_value_t = 30,
        value_parser = clap::value_parser!(u64).range(1..=3600),
    )]
    pub duration: u64,

    /// Print one JSON object per line
    #[arg(long)]
    pub json: bool,
}

fn parse_pattern(input: &str) -> Result<String, String> {
    if input.trim().is_empty() {
        return Err("value must not be empty".to_string());
    }
    Ok(input.to_string())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    fn parse(args: &[&str]) -> Result<Command, clap::Error> {
        let argv = std::iter::once("wahoo-rival-cli").chain(args.iter().copied());
        Cli::try_parse_from(argv).map(|cli| cli.command)
    }

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn scan_defaults_and_flags() {
        let Ok(Command::Scan(args)) = parse(&["scan"]) else {
            panic!("scan did not parse");
        };
        assert_eq!((args.timeout, args.all, args.json), (10, false, false));

        let Ok(Command::Scan(args)) = parse(&["scan", "--timeout", "3", "--all", "--json"]) else {
            panic!("scan did not parse");
        };
        assert_eq!((args.timeout, args.all, args.json), (3, true, true));
    }

    #[test]
    fn info_defaults_and_flags() {
        let Ok(Command::Info(args)) = parse(&["info"]) else {
            panic!("info did not parse");
        };
        assert_eq!(args.device.timeout, 15);
        assert!(args.device.name.is_none() && args.device.id.is_none() && !args.json);

        let Ok(Command::Info(args)) = parse(&["info", "--name", "rival", "--json"]) else {
            panic!("info did not parse");
        };
        assert_eq!(args.device.name.as_deref(), Some("rival"));
        assert!(args.json);
    }

    #[test]
    fn inspect_flags() {
        let argv = [
            "inspect",
            "--id",
            "abc",
            "--read",
            "--json",
            "--out",
            "a.json",
            "--timeout",
            "5",
        ];
        let Ok(Command::Inspect(args)) = parse(&argv) else {
            panic!("inspect did not parse");
        };
        assert_eq!(args.device.id.as_deref(), Some("abc"));
        assert_eq!(args.device.timeout, 5);
        assert!(args.read && args.json);
        assert_eq!(args.out, Some(PathBuf::from("a.json")));
    }

    #[test]
    fn monitor_defaults_and_flags() {
        let Ok(Command::Monitor(args)) = parse(&["monitor"]) else {
            panic!("monitor did not parse");
        };
        assert_eq!(args.duration, 30);
        assert!(args.characteristic.is_none() && !args.all && !args.json);

        let Ok(Command::Monitor(args)) = parse(&["monitor", "--all"]) else {
            panic!("monitor did not parse");
        };
        assert!(args.all);

        let argv = ["monitor", "--char", "2A37", "--duration", "60", "--json"];
        let Ok(Command::Monitor(args)) = parse(&argv) else {
            panic!("monitor did not parse");
        };
        assert_eq!(args.characteristic, protocol::parse_uuid("2a37").ok());
        assert_eq!(args.duration, 60);
        assert!(args.json);
    }

    #[test]
    fn verbose_is_global() {
        let argv = ["wahoo-rival-cli", "scan", "-v"];
        assert!(Cli::try_parse_from(argv).is_ok_and(|cli| cli.verbose));
    }

    #[test]
    fn invalid_input_is_rejected() {
        let cases: [&[&str]; 8] = [
            &[],
            &["write"],
            &["scan", "--timeout", "0"],
            &["scan", "--timeout", "abc"],
            &["info", "--name", ""],
            &["info", "--name", "a", "--id", "b"],
            &["monitor", "--char", "zzzz"],
            &["monitor", "--all", "--char", "2a37"],
        ];
        for args in cases {
            assert!(parse(args).is_err(), "{args:?} should fail");
        }
    }
}
