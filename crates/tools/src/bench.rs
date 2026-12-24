//! Times and memory of the daemon with the test album.

use crate::e2e::lab::{ALBUM, Lab};
use anyhow::{Result, ensure};
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Milliseconds until the first byte of the body, or until the end.
fn time(port: u16, path: &str, range: Option<String>, whole: bool) -> Result<f64> {
    let begin = Instant::now();
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    let range = range.map(|range| format!("Range: {range}\r\n")).unwrap_or_default();
    let head = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{range}\r\n");
    stream.write_all(head.as_bytes())?;
    let (mut data, mut part) = (Vec::new(), [0; 16 * 1024]);
    loop {
        let count = stream.read(&mut part)?;
        data.extend_from_slice(&part[..count]);
        let body = data.windows(4).position(|end| end == b"\r\n\r\n").is_some_and(|at| data.len() > at + 4);
        if count == 0 || (body && !whole) {
            break;
        }
        if whole && body {
            stream.read_to_end(&mut data)?;
            break;
        }
    }
    let status = String::from_utf8_lossy(&data[..data.len().min(15)]).into_owned();
    ensure!(status.contains(" 20"), "{path}: {status}");
    Ok(begin.elapsed().as_secs_f64() * 1000.0)
}

/// Middle value and 95th percentile.
fn summary(mut values: Vec<f64>) -> (f64, f64) {
    values.sort_by(f64::total_cmp);
    (values[values.len() / 2], values[values.len() * 95 / 100])
}

pub fn run(root: &Path, binary: Option<PathBuf>, port: u16, rounds: usize, as_json: bool) -> Result<()> {
    ensure!((1..=20).contains(&rounds), "use 1 to 20 rounds");
    let audio = format!("/api/audio/{ALBUM}:01");
    let (mut starts, mut idle, mut loaded) = (Vec::new(), Vec::new(), Vec::new());
    let names = ["first audio byte", "seek of 64 KB", "/api/health", "workspace.html"];
    let mut times = [const { Vec::new() }; 4];
    for _ in 0..rounds {
        let lab = Lab::start(root, binary.clone(), port)?;
        starts.push(lab.start_ms);
        std::thread::sleep(Duration::from_secs(1));
        idle.extend(lab.memory());
        let size = lab.get(&audio)?.body.len();
        for index in 0..40 {
            let from = (index * 7919 * 131) % (size - 70_000);
            let range = Some(format!("bytes={from}-{}", from + 65_535));
            times[0].push(time(port, &audio, None, false)?);
            times[1].push(time(port, &audio, range, true)?);
            times[2].push(time(port, "/api/health", None, true)?);
            times[3].push(time(port, "/site/workspace.html", None, true)?);
        }
        loaded.extend(lab.memory());
    }
    let mut report = json!({"rounds": rounds, "ready_ms": summary(starts).0});
    // Memory is read from /proc, which only Linux has.
    if !idle.is_empty() {
        report["idle_mb"] = json!(summary(idle).0);
        report["after_requests_mb"] = json!(summary(loaded).0);
    }
    for (name, values) in names.into_iter().zip(times) {
        let (middle, high) = summary(values);
        report[name] = json!({"median_ms": middle, "p95_ms": high});
    }
    if as_json {
        println!("{report:#}");
        return Ok(());
    }
    for (name, value) in report.as_object().into_iter().flatten() {
        match value["median_ms"].as_f64() {
            Some(middle) => {
                println!("{name:<20} {middle:8.2} ms   p95 {:.2} ms", value["p95_ms"].as_f64().unwrap_or(0.0))
            }
            None => println!("{name:<20} {:8.1}", value.as_f64().unwrap_or(0.0)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn summary_gives_the_middle_and_the_slow_end() {
        assert_eq!(super::summary((1..=100).rev().map(f64::from).collect()), (51.0, 96.0));
        assert_eq!(super::summary(vec![3.0]), (3.0, 3.0));
    }
}
