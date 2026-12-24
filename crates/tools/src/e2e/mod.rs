//! End-to-end checks: the real daemon, a real browser and data made for the occasion.

mod api;
mod flows;
pub mod lab;
mod look;
mod player;

use anyhow::{Result, ensure};
use lab::Lab;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const PAGES: [&str; 8] = [
    "workspace.html",
    "studio.html",
    "albums.html",
    "album.html?id=half-light-hours",
    "library.html",
    "intake.html",
    "dashboard.html",
    "index.html",
];
pub const THEMES: [&str; 6] =
    ["mixtape85", "tokyo-night", "catppuccin-latte", "gruvbox-dark", "everforest", "kanagawa"];

/// The checks of one suite. A failure does not stop the others.
#[derive(Default)]
pub struct Report {
    passed: usize,
    failures: Vec<String>,
}

impl Report {
    pub fn check(&mut self, what: impl AsRef<str>, ok: bool, detail: impl std::fmt::Display) {
        if ok {
            self.passed += 1;
        } else {
            self.failures.push(format!("{}: {detail}", what.as_ref()));
        }
    }

    pub fn equal<T: PartialEq + std::fmt::Debug>(&mut self, what: impl AsRef<str>, found: T, wanted: T) {
        let ok = found == wanted;
        self.check(what, ok, format_args!("found {found:?}, wanted {wanted:?}"));
    }
}

type Run = fn(&Lab, &mut Report) -> Result<()>;

/// Suites of a group run one after another, groups run at the same time. The first group is
/// alone, because it measures times and fills the three places for sessions.
const GROUPS: [&[(&str, Run)]; 5] = [
    &[
        ("served tree", api::tree),
        ("page and API times", api::times),
        ("API contract", api::contract),
        ("session states and limit", api::sessions),
        ("security headers", api::headers),
        ("paths outside the site", api::paths),
        ("page metadata", api::metadata),
        ("intake API", api::intake),
        ("audio ranges and covers", api::audio),
    ],
    &[("layout at six sizes", look::layout)],
    &[
        ("contrast in six themes", look::contrast),
        ("themes", look::themes),
        ("names and headings", look::names),
        ("print and motion", look::media),
        ("without the module", look::broken_build),
    ],
    &[
        ("player controls", player::controls),
        ("player keyboard", player::keyboard),
        ("seek and end of track", player::seeking),
        ("place kept between pages", player::persistence),
        ("player panels", player::panels),
        ("one sound at a time", player::single),
    ],
    &[
        ("new album", flows::new_album),
        ("studio session", flows::studio),
        ("guide", flows::guide),
        ("album and gallery", flows::gallery),
        ("workspace", flows::workspace),
        ("library", flows::library),
        ("intake form", flows::intake),
        ("dashboard", flows::dashboard),
        ("daemon gone", flows::offline),
    ],
];

pub fn run(root: &Path, binary: Option<PathBuf>, port: u16, only: &[String]) -> Result<()> {
    let begin = Instant::now();
    let lab = Lab::start(root, binary, port)?;
    println!("daemon on 127.0.0.1:{port}, ready in {:.0} ms", lab.start_ms);
    let chosen = |name: &str| only.is_empty() || only.iter().any(|word| name.contains(word.as_str()));
    let group = |suites: &[(&str, Run)]| {
        let mut done = Vec::new();
        for (name, suite) in suites.iter().filter(|(name, _)| chosen(name)) {
            let start = Instant::now();
            let mut report = Report::default();
            if let Err(error) = suite(&lab, &mut report) {
                report.failures.push(format!("stopped: {error:#}"));
            }
            let state = if report.failures.is_empty() { "ok  " } else { "FAIL" };
            println!("{state} {name}: {} checks, {:.1} s", report.passed, start.elapsed().as_secs_f64());
            report.failures.iter().for_each(|failure| println!("       {failure}"));
            done.push(report);
        }
        done
    };
    let mut reports = group(GROUPS[0]);
    std::thread::scope(|scope| {
        let running: Vec<_> = GROUPS[1..].iter().map(|suites| scope.spawn(|| group(suites))).collect();
        for thread in running {
            reports.extend(thread.join().expect("a suite panicked"));
        }
    });
    let passed: usize = reports.iter().map(|report| report.passed).sum();
    let failed: usize = reports.iter().map(|report| report.failures.len()).sum();
    println!(
        "{passed} checks passed, {failed} failed, {} suites, {:.0} s",
        reports.len(),
        begin.elapsed().as_secs_f64()
    );
    ensure!(!reports.is_empty(), "no suite has that name");
    ensure!(failed == 0, "the end-to-end checks failed");
    Ok(())
}
