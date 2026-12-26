mod ble;
mod cli;
mod commands;
mod config;
mod face;
mod local;
mod package;
mod protocol;
mod report;
mod trace;

use std::process::ExitCode;

use clap::Parser;

#[tokio::main]
async fn main() -> ExitCode {
    // clap exits with code 2 on usage errors before we get here.
    let cli = cli::Cli::parse();
    match commands::run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) if err.is::<ble::Interrupted>() => {
            eprintln!("interrupted");
            ExitCode::from(130)
        }
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}
