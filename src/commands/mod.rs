mod config;
mod decode_trace;
mod info;
mod inspect;
mod monitor;
mod scan;
mod watchface;

use anyhow::Result;

use crate::cli::{Cli, ColorCommand, Command, ConfigCommand, WatchfaceCommand, WidgetCommand};
use crate::config::Change;

pub async fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Scan(args) => scan::run(args, cli.verbose).await,
        Command::Info(args) => info::run(args, cli.verbose).await,
        Command::Inspect(args) => inspect::run(args, cli.verbose).await,
        Command::Monitor(args) => monitor::run(args, cli.verbose).await,
        Command::DecodeTrace(args) => decode_trace::run(args),
        Command::Config(ConfigCommand::Dump(args)) => config::dump(args, cli.verbose).await,
        Command::Config(ConfigCommand::Pull(args)) => config::pull(args, cli.verbose).await,
        Command::Config(ConfigCommand::Sync(args)) => config::sync(args, cli.verbose).await,
        Command::Config(ConfigCommand::Set(setting)) => config::set(setting.change()),
        Command::Watchface(WatchfaceCommand::Set { face }) => config::set(Change::Face(face)),
        Command::Watchface(WatchfaceCommand::Preview(args)) => watchface::preview(&args),
        Command::Watchface(WatchfaceCommand::Build(args)) => watchface::build(&args),
        Command::Color(ColorCommand::Set { color }) => config::set(Change::Accent(color)),
        Command::Widget(WidgetCommand::Set { widget, state }) => {
            config::set(Change::Widget(widget, state.is_on()))
        }
    }
}
