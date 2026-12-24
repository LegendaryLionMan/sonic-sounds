//! A browser window on the desktop that people watch while a command drives it.

use crate::browser::{Browser, find};
use anyhow::{Result, ensure};
use clap::Subcommand;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Subcommand)]
pub enum Action {
    /// Open the window, or keep the one that is open
    Start {
        #[arg(default_value = "http://127.0.0.1:8765/")]
        url: String,
    },
    /// Show the tabs
    Status,
    /// Go to an address on this computer
    Nav { url: String },
    /// Click an element
    Click { selector: String },
    /// Evaluate an expression in the page
    Eval { expression: String },
    /// Save a screenshot
    Shot { file: PathBuf },
}

fn tabs(port: u16) -> Result<Value> {
    Ok(crate::http::agent()
        .get(format!("http://127.0.0.1:{port}/json/list"))
        .call()?
        .body_mut()
        .read_json()?)
}

pub fn run(root: &Path, port: u16, action: Action) -> Result<()> {
    if let Action::Start { url } = &action
        && tabs(port).is_err()
    {
        Command::new(find()?)
            .args(["--no-first-run", "--no-default-browser-check", "--window-size=1280,820"])
            .arg(format!("--remote-debugging-port={port}"))
            .arg(format!("--user-data-dir={}", root.join(".tmp/browser").display()))
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        for _ in 0..100 {
            if tabs(port).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let list = tabs(port);
    ensure!(list.is_ok(), "no window listens on port {port}. Run: sonic-tools window start");
    if matches!(action, Action::Start { .. } | Action::Status) {
        for tab in list?.as_array().into_iter().flatten().filter(|tab| tab["type"] == "page") {
            println!("{}  {}", tab["url"].as_str().unwrap_or(""), tab["title"].as_str().unwrap_or(""));
        }
        return Ok(());
    }
    let mut browser = Browser::connect(port)?;
    match action {
        Action::Nav { url } => browser.go(&url)?,
        Action::Click { selector } => browser.click(&selector)?,
        Action::Eval { expression } => println!("{:#}", browser.eval(&expression)?),
        Action::Shot { file } => browser.screenshot(&file)?,
        Action::Start { .. } | Action::Status => {}
    }
    browser.errors.iter().for_each(|error| eprintln!("{error}"));
    Ok(())
}
