mod info;
mod inspect;
mod monitor;
mod scan;

use anyhow::Result;

use crate::cli::{Cli, Command};

pub async fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Scan(args) => scan::run(args, cli.verbose).await,
        Command::Info(args) => info::run(args, cli.verbose).await,
        Command::Inspect(args) => inspect::run(args, cli.verbose).await,
        Command::Monitor(args) => monitor::run(args, cli.verbose).await,
    }
}
