//! A daemon on a free port with its own data, and a minimal HTTP client.
#![allow(dead_code)]

use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

pub const BIN: &str = env!("CARGO_BIN_EXE_sonic-sounds");
const TRACKS: [&str; 9] = [
    "dusk-index",
    "lease-on-a-vanishing",
    "half-light-hours",
    "you-in-static",
    "the-cartographer",
    "borrowed-coats",
    "maps-for-the-disappearing",
    "silver-bay",
    "what-the-window-knew",
];

pub fn pattern(size: usize, seed: usize) -> Vec<u8> {
    (0..size).map(|i| ((i * 7 + seed) % 251) as u8).collect()
}

/// Synthetic media for the example album. Nothing here is real music.
fn media(root: &Path) {
    let write = |path: String, bytes: &[u8]| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    };
    for (index, name) in TRACKS.iter().enumerate() {
        write(format!("music/{:02}-{name}.mp3", index + 1), &pattern(100_004 + index, index + 1));
    }
    for (path, size, seed) in [
        ("cover-art/album-cover-front-square.png", 2048, 1),
        ("cover-art/artwork-01.jpg", 1024, 2),
        ("posters/poster-01.png", 512, 3),
        ("merch/cassette-sticker.png", 300, 4),
        ("merch/tote-bag.webp", 301, 5),
        ("videos/visualizer-01.mp4", 4096, 6),
    ] {
        write(path.into(), &pattern(size, seed));
    }
    write("lyrics/01-dusk-index.md".into(), "# Dusk Index\n\n[Verse 1]\nHalf-lit janela — não\n".as_bytes());
    write("lyrics-lrc/01-dusk-index.lrc".into(), b"[00:01.00]Half-lit\n[00:05.50]window\n");
}

/// Isolated data folders. The path has a space and accents on purpose.
pub struct Studio {
    _temp: tempfile::TempDir,
    pub dir: PathBuf,
}

impl Studio {
    pub fn empty() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let dir = sonic_core::paths::real(temp.path()).unwrap().join("estúdio de testes");
        fs::create_dir_all(dir.join("home")).unwrap();
        Self { _temp: temp, dir }
    }

    pub fn seeded() -> Self {
        let studio = Self::empty();
        media(&studio.dir.join("Half-Light-Hours"));
        studio.ok(&["seed"]);
        studio
    }

    pub fn db(&self) -> PathBuf {
        self.dir.join("t.db")
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env("HOME", self.dir.join("home"))
            .env("USERPROFILE", self.dir.join("home"))
            .env("SONIC_SOUNDS_ROOT", Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .env("SONIC_SOUNDS_DB_PATH", self.db())
            .env("SONIC_SOUNDS_LOCK_PATH", self.dir.join("d.lock"))
            .env("SONIC_SOUNDS_LOG_PATH", self.dir.join("d.log"))
            .env("SONIC_SOUNDS_ALBUMS_ROOT", self.dir.join("albums"))
            .env("SONIC_SOUNDS_ALBUM_CANONICAL", self.dir.join("Half-Light-Hours"))
            .env("SONIC_SOUNDS_MIRROR_DIR", self.dir.join("mirror"))
            .env("SONIC_SOUNDS_MMX_CMD", env!("CARGO_BIN_EXE_fake-mmx"))
            .env("FAKE_MMX_LOG", self.dir.join("mmx.log"))
            .env_remove("SONIC_SOUNDS_MUSIC_API_URL");
        command
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    pub fn ok(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Calls made to MiniMax, without the periodic quota checks.
    pub fn generations(&self) -> Vec<String> {
        let log = fs::read_to_string(self.dir.join("mmx.log")).unwrap_or_default();
        log.lines().filter(|line| line.contains(" generate ")).map(str::to_owned).collect()
    }

    pub fn start(&self) -> Daemon {
        self.start_with(self.command(&["serve", "--port", "0"]))
    }

    pub fn start_with(&self, mut command: Command) -> Daemon {
        let log = self.dir.join("d.log");
        let _ = fs::remove_file(&log);
        let mut child = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let start = Instant::now();
        loop {
            let text = fs::read_to_string(&log).unwrap_or_default();
            if let Some((_, rest)) = text.split_once("listening on http://127.0.0.1:")
                && let Some((port, _)) = rest.split_once('\n')
            {
                return Daemon { child, port: port.trim().parse().unwrap() };
            }
            assert!(child.try_wait().unwrap().is_none(), "daemon stopped: {text}");
            assert!(start.elapsed() < Duration::from_secs(20), "daemon not ready: {text}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(&self.body)))
    }
}

pub struct Daemon {
    child: Child,
    pub port: u16,
}

impl Daemon {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> Response {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        let mut head = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        if !headers.iter().any(|(name, _)| *name == "Host") {
            head += &format!("Host: 127.0.0.1:{}\r\n", self.port);
        }
        for (name, value) in headers {
            head += &format!("{name}: {value}\r\n");
        }
        if let Some(body) = body {
            head += &format!("Content-Length: {}\r\n", body.len());
        }
        stream.write_all((head + "\r\n").as_bytes()).unwrap();
        stream.write_all(body.unwrap_or_default()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = raw.windows(4).position(|window| window == b"\r\n\r\n").expect("incomplete response");
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let mut lines = head.lines();
        let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        let headers = lines
            .filter_map(|line| line.split_once(": "))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        Response { status, headers, body: raw[split + 4..].to_vec() }
    }

    pub fn get(&self, path: &str) -> Response {
        self.send("GET", path, &[], None)
    }

    pub fn json(&self, method: &str, path: &str, body: &Value) -> Response {
        self.send(method, path, &[("Content-Type", "application/json")], Some(body.to_string().as_bytes()))
    }

    /// Ends the process without any cleanup, as a power cut would.
    pub fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }

    #[cfg(unix)]
    pub fn terminate(mut self) -> std::process::ExitStatus {
        assert!(Command::new("kill").arg(self.pid().to_string()).status().unwrap().success());
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(start.elapsed() < Duration::from_secs(15), "the daemon did not stop");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
