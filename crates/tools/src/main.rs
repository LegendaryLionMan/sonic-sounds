//! Development commands: `cargo run -p sonic-tools -- <command>`.

mod browser;
mod e2e;
mod http;
mod web;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "sonic-tools", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build the interface into site/wasm/.
    Web {
        /// Faster build, larger file.
        #[arg(long)]
        dev: bool,
    },
    /// Check a real daemon with a real browser, on test data in a temporary folder.
    E2e {
        /// Run only the suites whose name contains this text. Can be repeated.
        #[arg(long)]
        only: Vec<String>,
        #[arg(long, env = "SONIC_SOUNDS_E2E_PORT", default_value_t = 8793)]
        port: u16,
        /// Daemon to check. Default: the one built next to this program.
        #[arg(long)]
        binary: Option<std::path::PathBuf>,
    },
}

fn main() -> Result<()> {
    let root = sonic_core::paths::root();
    match Cli::parse().command {
        Command::Web { dev } => web::build(root, !dev),
        Command::E2e { only, port, binary } => e2e::run(root, binary, port, &only),
    }
}
