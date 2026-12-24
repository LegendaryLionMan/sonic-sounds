//! A studio with synthetic data in a temporary folder, served by the real daemon.

use crate::http::{self, Answer};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sonic_core::db::seed::TRACKS;
use sonic_core::{paths, storage};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const ALBUM: &str = "half-light-hours";
/// Long enough to jump 15 seconds both ways. The other tracks last 4 seconds.
pub const FIRST_TRACK_SECONDS: u32 = 90;

pub struct Lab {
    _temp: tempfile::TempDir,
    pub data: PathBuf,
    /// Folder with the `site/` that the daemon must serve.
    pub root: PathBuf,
    pub port: u16,
    pub start_ms: f64,
    daemon: Child,
}

fn ffmpeg(args: &[&str], output: &Path) -> Result<Child> {
    let program = paths::which("ffmpeg").context("ffmpeg is needed to make the test album")?;
    Command::new(program)
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
        .args(args)
        .arg(output)
        .stdin(Stdio::null())
        .spawn()
        .context("ffmpeg did not start")
}

/// Tones, flat colours and one-second videos under the names that `seed` expects.
fn album(root: &Path) -> Result<()> {
    for folder in ["music", "cover-art", "posters", "merch", "videos"] {
        std::fs::create_dir_all(root.join(folder))?;
    }
    let mut running = Vec::new();
    for (index, (number, title, ..)) in TRACKS.into_iter().enumerate() {
        let tone = format!("sine=frequency={}:sample_rate=44100", 220 + 40 * index);
        let length = if index == 0 { FIRST_TRACK_SECONDS } else { 4 }.to_string();
        let file = root.join("music").join(format!("{number}-{}.mp3", storage::slugify(title)));
        running.push(ffmpeg(&[&tone, "-t", &length, "-b:a", "128k"], &file)?);
    }
    let images = [
        "cover-art/album-cover-front-square.png",
        "cover-art/artwork-01.png",
        "posters/poster-01.png",
        "merch/cassette-sticker.png",
        "merch/tote-bag.png",
    ];
    for (name, colour) in images.into_iter().zip(["0x3b4252", "0x5e81ac", "0x88c0d0", "0xa3be8c", "0xebcb8b"])
    {
        let source = format!("color=c={colour}:s=320x320");
        running.push(ffmpeg(&[&source, "-frames:v", "1"], &root.join(name))?);
    }
    let video = root.join("videos/visualizer-01.mp4");
    running.push(ffmpeg(&["color=c=0xb48ead:s=320x240:d=1:r=10", "-pix_fmt", "yuv420p"], &video)?);
    for mut process in running {
        ensure!(process.wait()?.success(), "ffmpeg could not make the test album");
    }
    Ok(())
}

impl Lab {
    /// Runs `binary`, or the program built next to this one, on a new copy of the test data.
    pub fn start(root: &Path, binary: Option<PathBuf>, port: u16) -> Result<Self> {
        let here = std::env::current_exe()?.with_file_name("");
        let name = |name: &str| here.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let binary = binary.unwrap_or_else(|| name("sonic-sounds"));
        ensure!(binary.is_file(), "{} is missing. Run: cargo build --workspace", binary.display());
        ensure!(
            std::net::TcpStream::connect(("127.0.0.1", port)).is_err(),
            "port {port} is in use by another program"
        );
        // A program unpacked from an archive serves the files next to it.
        let beside = binary.parent().filter(|folder| folder.join("site").is_dir());
        let root = beside.unwrap_or(root).to_owned();
        let temp = tempfile::tempdir()?;
        // Spaces and accents on purpose.
        let data = sonic_core::paths::real(temp.path())?.join("estúdio de testes");
        std::fs::create_dir_all(data.join("home"))?;
        album(&data.join("Half-Light-Hours"))?;
        std::fs::create_dir_all(data.join("Half-Light-Hours/lyrics"))?;
        std::fs::write(
            data.join("Half-Light-Hours/lyrics/01-dusk-index.md"),
            "# Dusk Index\n\n[Verse 1]\nLuz na janela, não me esqueças\n",
        )?;

        let command = |args: &[&str]| {
            let mut command = Command::new(&binary);
            command
                .args(args)
                .env("HOME", data.join("home"))
                .env("USERPROFILE", data.join("home"))
                .env("SONIC_SOUNDS_DB_PATH", data.join("studio.db"))
                .env("SONIC_SOUNDS_LOCK_PATH", data.join("daemon.lock"))
                .env("SONIC_SOUNDS_LOG_PATH", data.join("daemon.log"))
                .env("SONIC_SOUNDS_ALBUMS_ROOT", data.join("albums"))
                .env("SONIC_SOUNDS_ALBUM_CANONICAL", data.join("Half-Light-Hours"))
                .env("SONIC_SOUNDS_MIRROR_DIR", data.join("mirror"))
                .env("SONIC_SOUNDS_MMX_CMD", name("fake-mmx"))
                .env("FAKE_MMX_LOG", data.join("mmx.log"))
                .env_remove("SONIC_SOUNDS_MUSIC_API_URL")
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            command
        };
        ensure!(command(&["seed"]).status()?.success(), "the test data could not be created");
        let begin = Instant::now();
        let daemon = command(&["serve", "--port", &port.to_string()]).stderr(Stdio::null()).spawn()?;
        let mut lab = Self { _temp: temp, data, root, port, start_ms: 0.0, daemon };
        while !lab.get("/api/health").is_ok_and(|answer| answer.status == 200) {
            ensure!(lab.daemon.try_wait()?.is_none(), "the daemon stopped: {}", lab.log());
            ensure!(begin.elapsed() < Duration::from_secs(20), "the daemon is not ready: {}", lab.log());
            std::thread::sleep(Duration::from_millis(5));
        }
        lab.start_ms = begin.elapsed().as_secs_f64() * 1000.0;
        Ok(lab)
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.data.join("daemon.log")).unwrap_or_default()
    }

    /// Memory in use by the daemon in MB, on systems with /proc.
    pub fn memory(&self) -> Option<f64> {
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.daemon.id())).ok()?;
        let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
        Some(line.split_whitespace().next()?.parse::<f64>().ok()? / 1024.0)
    }

    pub fn url(&self, page: &str) -> String {
        format!("http://127.0.0.1:{}/site/{page}", self.port)
    }

    pub fn get(&self, path: &str) -> Result<Answer> {
        http::send(self.port, "GET", path, &[], None)
    }

    pub fn range(&self, path: &str, range: &str) -> Result<Answer> {
        http::send(self.port, "GET", path, &[("Range", range)], None)
    }

    pub fn send(&self, method: &str, path: &str, body: Value) -> Result<Answer> {
        http::send(self.port, method, path, &[], Some(&body))
    }

    pub fn session(&self, album: &str) -> Result<String> {
        let answer = self.send("POST", "/api/sessions", json!({"album_id": album}))?;
        ensure!(answer.status == 201, "no session: {} {}", answer.status, answer.text());
        Ok(answer.json()["id"].as_str().context("the session has no id")?.to_owned())
    }

    /// Completes every open session, so that the next suite has the three places free.
    pub fn close_sessions(&self) -> Result<()> {
        for session in self.get("/api/sessions")?.list() {
            if session["status"] != "done" {
                let id = session["id"].as_str().unwrap_or_default();
                self.send("POST", &format!("/api/sessions/{id}/complete"), json!({}))?;
            }
        }
        Ok(())
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}
