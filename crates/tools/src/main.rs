//! Development commands: `cargo run -p sonic-tools -- <command>`.

mod bench;
mod browser;
mod css;
mod deps;
mod docs;
mod e2e;
mod http;
mod package;
mod release;
mod repo;
mod security;
mod shots;
mod sql;
mod web;
mod window;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "sonic-tools", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// The daemon that a command starts with test data.
#[derive(clap::Args)]
struct Daemon {
    #[arg(long, env = "SONIC_SOUNDS_E2E_PORT", default_value_t = 8793)]
    port: u16,
    /// Program to start. Default: the one built next to this program
    #[arg(long)]
    binary: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Build the interface into site/wasm/
    Web {
        /// Faster build, larger file
        #[arg(long)]
        dev: bool,
    },
    /// Check a real daemon with a real browser, on test data in a temporary folder
    E2e {
        /// Run only the suites whose name contains this text. Can be repeated
        #[arg(long)]
        only: Vec<String>,
        /// Unpack this archive outside the checkout and check its program
        #[arg(long, conflicts_with = "binary")]
        package: Option<PathBuf>,
        #[command(flatten)]
        daemon: Daemon,
    },
    /// Take the pictures of qa_screenshots/ and docs/
    Screenshots {
        /// Take every page at six sizes into this folder instead
        #[arg(long)]
        sweep: Option<PathBuf>,
        /// Theme of the sweep, or all
        #[arg(long, default_value = "mixtape85")]
        theme: String,
        #[command(flatten)]
        daemon: Daemon,
    },
    /// Compare the screenshots of two folders
    Compare {
        before: PathBuf,
        after: PathBuf,
        /// Highest accepted change, in per cent of the pixels
        #[arg(long, default_value_t = 2.0)]
        threshold: f64,
    },
    /// Draw docs/header-banner.png
    Branding,
    /// Measure times and memory of the daemon
    Bench {
        #[arg(long, default_value_t = 5)]
        rounds: usize,
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        daemon: Daemon,
    },
    /// Check links, anchors, pictures, diagrams, pages and skills
    Docs {
        /// Print reading advice instead. Never fails
        #[arg(long)]
        advisory: bool,
    },
    /// List colours written outside the theme tokens
    Css {
        #[arg(long)]
        file: Option<PathBuf>,
        /// Fail if there are any
        #[arg(long)]
        strict: bool,
    },
    /// Look for secrets, unsafe patterns and advisories, and write the inventory of parts
    Security(security::Args),
    /// Report versions, licences and age of the dependencies
    Deps(deps::Args),
    /// Prepare and check releases
    Release {
        #[command(subcommand)]
        operation: release::Operation,
    },
    /// Make the archive for this system in dist/
    Package {
        #[arg(long)]
        binary: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run SQL on the studio database. Reads only, unless --write is given
    Sql {
        query: Option<String>,
        #[arg(long)]
        tables: bool,
        #[arg(long)]
        schema: bool,
        #[arg(long)]
        write: bool,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Drive a browser window that stays open on the desktop
    Window {
        #[arg(long, default_value_t = 9333)]
        port: u16,
        #[command(subcommand)]
        action: window::Action,
    },
}

/// Whether everything checked is in order.
fn run(command: Command) -> Result<bool> {
    let root = sonic_core::paths::root();
    match command {
        Command::Web { dev } => web::build(root, !dev)?,
        Command::E2e { only, package, daemon } => {
            let folder = tempfile::tempdir()?;
            let binary = match package {
                Some(archive) => Some(package::unpack(&archive, &folder.path().join("instalação de teste"))?),
                None => daemon.binary,
            };
            e2e::run(root, binary, daemon.port, &only)?;
        }
        Command::Screenshots { sweep: Some(out), theme, daemon } => {
            shots::sweep(root, daemon.port, daemon.binary, &theme, &out)?;
        }
        Command::Screenshots { daemon, .. } => shots::guide(root, daemon.port, daemon.binary)?,
        Command::Compare { before, after, threshold } => shots::compare(&before, &after, threshold)?,
        Command::Branding => shots::branding(root)?,
        Command::Bench { rounds, json, daemon } => {
            bench::run(root, daemon.binary, daemon.port, rounds, json)?;
        }
        Command::Docs { advisory } => docs::check(root, advisory)?,
        Command::Css { file, strict } => css::audit(root, file, strict)?,
        Command::Security(args) => return security::execute(args),
        Command::Deps(args) => return deps::execute(args),
        Command::Release { operation } => release::run_command(root, operation)?,
        Command::Package { binary, out } => drop(package::build(root, binary, out)?),
        Command::Sql { query, tables, schema, write, db } => {
            sql::run(&db.unwrap_or_else(sonic_core::paths::db_path), query, tables, schema, write)?;
        }
        Command::Window { port, action } => window::run(root, port, action)?,
    }
    Ok(true)
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            // GitHub shows lines that start like this next to the failed step.
            let mark = if std::env::var_os("GITHUB_ACTIONS").is_some() { "::error::" } else { "Error: " };
            eprintln!("{mark}{error:#}");
            ExitCode::FAILURE
        }
    }
}
