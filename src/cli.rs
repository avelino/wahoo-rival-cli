use std::path::PathBuf;

use chrono::NaiveTime;
use clap::{Args, Parser, Subcommand, ValueEnum};
use uuid::Uuid;

use crate::config::{Accent, Change, Face, LightMode, Widget};
use crate::package::Version;
use crate::protocol;

#[derive(Debug, Parser)]
#[command(name = "wahoo-rival-cli", version)]
#[command(about = "Inspect and configure the Wahoo ELEMNT RIVAL over BLE")]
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
    /// Print the RIVAL frames of a PacketLogger capture, without Bluetooth
    ///
    /// Only the five RIVAL channels are printed. Traffic of other devices in
    /// the capture is counted, never shown. A Wahoo trainer with the same channels
    /// is not told apart from the watch.
    DecodeTrace(DecodeTraceArgs),
    /// Settings of the watch and of ~/.config/wahoo-rival.toml
    #[command(subcommand)]
    Config(ConfigCommand),
    /// Choose the watch face, or preview one made of your own images
    #[command(subcommand)]
    Watchface(WatchfaceCommand),
    /// Choose the accent color in the settings file
    #[command(subcommand)]
    Color(ColorCommand),
    /// Turn a watch face widget on or off in the settings file
    #[command(subcommand)]
    Widget(WidgetCommand),
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Print the settings of the watch
    Dump(DumpArgs),
    /// Copy the settings of the watch into the settings file
    Pull(PullArgs),
    /// Write to the watch what differs from the settings file
    Sync(SyncArgs),
    /// Change a setting that has no command of its own in the settings file
    #[command(subcommand)]
    Set(SettingCommand),
}

#[derive(Debug, Subcommand)]
pub enum SettingCommand {
    /// Light mode of the workout screens
    LightMode {
        #[arg(value_enum)]
        mode: LightMode,
    },
    /// Notification badge on the watch face
    NotificationBadge {
        #[arg(value_enum)]
        state: Switch,
    },
}

#[derive(Debug, Subcommand)]
pub enum WatchfaceCommand {
    /// Edit the settings file, `config sync` applies it
    Set {
        #[arg(value_enum)]
        face: Face,
    },
    /// Check the images of a custom Utility Analog face and draw it, offline
    ///
    /// The folder needs uaback.png, ua-hour.png, ua-min.png and ua-cap.png.
    /// Nothing is sent to the watch. The second hand, the date and the widgets are
    /// drawn by the firmware and are not in the preview.
    Preview(PreviewArgs),
    /// Build an update package with custom images, without touching the watch
    ///
    /// Starts from the official 1.57.8 package and changes only the images and
    /// their version, so the other components stay as installed. The CLI does not
    /// install it.
    Build(BuildArgs),
}

#[derive(Debug, Args)]
pub struct BuildArgs {
    /// Folder of the official package, the one with package.bin
    #[arg(long, value_name = "DIR")]
    pub package: PathBuf,

    /// Folder with the images of the face. Without it, the official images are kept
    #[arg(long, value_name = "DIR")]
    pub face: Option<PathBuf>,

    /// Version of the images, which must differ from the one on the watch
    #[arg(long, value_name = "VERSION")]
    pub images_version: Version,

    /// Folder to create
    #[arg(long, value_name = "DIR")]
    pub out: PathBuf,
}

#[derive(Debug, Args)]
pub struct PreviewArgs {
    /// Folder with the images
    #[arg(value_name = "DIR")]
    pub dir: PathBuf,

    /// PNG file to write, replaced if it exists
    #[arg(long, value_name = "FILE", default_value = "preview.png")]
    pub out: PathBuf,

    /// Time to show, as HH:MM
    #[arg(long, default_value = "10:10", value_parser = parse_time)]
    pub time: NaiveTime,

    /// Size of each pixel of the watch in the PNG
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(1..=8))]
    pub scale: u8,
}

#[derive(Debug, Subcommand)]
pub enum ColorCommand {
    /// Edit the settings file, `config sync` applies it
    Set {
        #[arg(value_enum)]
        color: Accent,
    },
}

#[derive(Debug, Subcommand)]
pub enum WidgetCommand {
    /// Edit the settings file, `config sync` applies it
    Set {
        #[arg(value_enum)]
        widget: Widget,
        #[arg(value_enum)]
        state: Switch,
    },
}

impl SettingCommand {
    pub fn change(self) -> Change {
        match self {
            Self::LightMode { mode } => Change::LightMode(mode),
            Self::NotificationBadge { state } => Change::Badge(state.is_on()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Switch {
    On,
    Off,
}

impl Switch {
    pub fn is_on(self) -> bool {
        self == Self::On
    }
}

#[derive(Debug, Args)]
pub struct DumpArgs {
    #[command(flatten)]
    pub device: DeviceArgs,

    /// Also print every field as hex. It can hold private data, such as location
    #[arg(long)]
    pub raw: bool,

    /// Print JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct PullArgs {
    #[command(flatten)]
    pub device: DeviceArgs,
}

#[derive(Debug, Args)]
pub struct SyncArgs {
    #[command(flatten)]
    pub device: DeviceArgs,

    /// Print the frames as hex and do not change the watch
    ///
    /// It still connects and asks for the current settings, to know what
    /// differs.
    #[arg(long)]
    pub dry_run: bool,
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

#[derive(Debug, Args)]
pub struct DecodeTraceArgs {
    /// PacketLogger capture (.pklg)
    #[arg(value_name = "FILE")]
    pub file: PathBuf,

    /// Value handle of a channel, for captures without GATT discovery (repeatable)
    #[arg(long, value_name = "CHANNEL=HANDLE", value_parser = parse_channel_handle)]
    pub map: Vec<(u16, Uuid)>,

    /// Apply --map only to this connection handle
    #[arg(long, value_name = "HANDLE", value_parser = parse_handle, requires = "map")]
    pub connection: Option<u16>,

    /// Print one JSON object per line
    #[arg(long)]
    pub json: bool,
}

fn parse_time(input: &str) -> Result<NaiveTime, String> {
    NaiveTime::parse_from_str(input, "%H:%M")
        .map_err(|_| "use HH:MM, for example 10:10".to_string())
}

/// Accepts decimal or `0x` hexadecimal.
fn parse_handle(input: &str) -> Result<u16, String> {
    let parsed = match input.strip_prefix("0x") {
        Some(digits) => u16::from_str_radix(digits, 16),
        None => input.parse(),
    };
    parsed.map_err(|err| format!("invalid handle '{input}': {err}"))
}

/// Parses `e019=0x25` into the handle and the channel UUID.
fn parse_channel_handle(input: &str) -> Result<(u16, Uuid), String> {
    let (name, handle) = input
        .split_once('=')
        .ok_or("use CHANNEL=HANDLE, for example e019=0x25")?;
    let channel = protocol::RIVAL_CHANNELS
        .into_iter()
        .find(|&uuid| protocol::short_name(uuid).eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("unknown RIVAL channel '{name}'"))?;
    match parse_handle(handle)? {
        0 => Err("handle 0 is reserved".to_string()),
        handle => Ok((handle, channel)),
    }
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
    fn decode_trace_flags() {
        let argv = [
            "decode-trace",
            "a.pklg",
            "--map",
            "e019=0x25",
            "--map",
            "E01C=40",
            "--connection",
            "0x41",
            "--json",
        ];
        let Ok(Command::DecodeTrace(args)) = parse(&argv) else {
            panic!("decode-trace did not parse");
        };
        assert_eq!(args.file, PathBuf::from("a.pklg"));
        let [e019, e01c, ..] = protocol::RIVAL_CHANNELS;
        assert_eq!(args.map, [(0x25, e019), (40, e01c)]);
        assert_eq!(args.connection, Some(0x41));
        assert!(args.json);
        for map in ["e019", "e019=", "beef=1", "e019=0x10000", "e019=0"] {
            assert!(
                parse(&["decode-trace", "a", "--map", map]).is_err(),
                "{map}"
            );
        }
        assert!(parse(&["decode-trace"]).is_err());
    }

    #[test]
    fn set_commands() {
        let Ok(Command::Color(ColorCommand::Set { color })) = parse(&["color", "set", "red"])
        else {
            panic!("color set did not parse");
        };
        assert_eq!(color, Accent::Red);
        let argv = ["watchface", "set", "utility-digital"];
        let Ok(Command::Watchface(WatchfaceCommand::Set { face })) = parse(&argv) else {
            panic!("watchface set did not parse");
        };
        assert_eq!(face, Face::UtilityDigital);
        let argv = ["widget", "set", "heart-rate", "off"];
        let Ok(Command::Widget(WidgetCommand::Set { widget, state })) = parse(&argv) else {
            panic!("widget set did not parse");
        };
        assert_eq!((widget, state.is_on()), (Widget::HeartRate, false));
    }

    #[test]
    fn watchface_preview_defaults_and_flags() {
        let argv = ["watchface", "preview", "faces/classic"];
        let Ok(Command::Watchface(WatchfaceCommand::Preview(args))) = parse(&argv) else {
            panic!("watchface preview did not parse");
        };
        assert_eq!(args.dir, PathBuf::from("faces/classic"));
        assert_eq!(args.out, PathBuf::from("preview.png"));
        assert_eq!(
            (args.time.to_string().as_str(), args.scale),
            ("10:10:00", 2)
        );
        for flags in [["--time", "24:00"], ["--time", "noon"], ["--scale", "0"]] {
            assert!(
                parse(&[&argv[..], &flags[..]].concat()).is_err(),
                "{flags:?}"
            );
        }
        assert!(parse(&argv[..2]).is_err());
    }

    #[test]
    fn watchface_build_flags() {
        let argv = [
            "watchface",
            "build",
            "--package",
            "update",
            "--images-version",
            "1.0.24",
            "--out",
            "new",
        ];
        let Ok(Command::Watchface(WatchfaceCommand::Build(args))) = parse(&argv) else {
            panic!("watchface build did not parse");
        };
        assert_eq!(args.images_version, Version::new(1, 0, 24));
        assert!(args.face.is_none());
        assert!(parse(&argv[..6]).is_err());
    }

    #[test]
    fn config_commands() {
        let Ok(Command::Config(ConfigCommand::Dump(args))) = parse(&["config", "dump"]) else {
            panic!("config dump did not parse");
        };
        assert!(!args.raw && !args.json);
        let argv = ["config", "sync", "--dry-run", "--name", "rival"];
        let Ok(Command::Config(ConfigCommand::Sync(args))) = parse(&argv) else {
            panic!("config sync did not parse");
        };
        assert!(args.dry_run);
        assert_eq!(args.device.name.as_deref(), Some("rival"));
        let pull = parse(&["config", "pull"]);
        assert!(matches!(pull, Ok(Command::Config(ConfigCommand::Pull(_)))));
        for (argv, expected) in [
            (["light-mode", "auto"], Change::LightMode(LightMode::Auto)),
            (["notification-badge", "on"], Change::Badge(true)),
        ] {
            let argv = ["config", "set", argv[0], argv[1]];
            let Ok(Command::Config(ConfigCommand::Set(setting))) = parse(&argv) else {
                panic!("{argv:?} did not parse");
            };
            assert_eq!(setting.change(), expected);
        }
        for argv in [
            &["config"][..],
            &["config", "set", "0x3b", "05"],
            &["color", "set", "pink"],
            &["widget", "set", "steps"],
        ] {
            assert!(parse(argv).is_err(), "{argv:?}");
        }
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
