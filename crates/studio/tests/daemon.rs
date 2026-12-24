//! Daemon behaviour that a recording cannot cover: restarts, upgrades, locks,
//! paid jobs, ranges and the command line.

mod support;

use serde_json::{Value, json};
use sonic_core::db;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use support::{Studio, pattern};

const LEGACY: &[u8] = include_bytes!("fixtures/v0_5_4.sqlite");

/// Every row of every table, so that a comparison covers ids, relations and states.
fn dump(path: &Path) -> Vec<(String, Vec<sonic_core::Row>)> {
    let conn = db::open_read_only(path).unwrap();
    db::check(&conn).unwrap();
    let query = "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT IN ('quota_snapshots', 'sqlite_sequence') ORDER BY name";
    let tables = db::rows(&conn, query, []).unwrap();
    let names = tables.iter().map(|row| row["name"].as_str().unwrap().to_owned());
    names
        .map(|name| (name.clone(), db::rows(&conn, &format!("SELECT * FROM \"{name}\""), []).unwrap()))
        .collect()
}

fn invoke(prompt: &str) -> Value {
    json!({"album_id": "half-light-hours", "layer_id": "06_cover_art", "prompt": prompt})
}

#[test]
fn opens_a_v0_5_4_database_unchanged_and_survives_restarts() {
    let studio = Studio::empty();
    fs::write(studio.db(), LEGACY).unwrap();
    let before = dump(&studio.db());
    assert!(before.iter().map(|(_, rows)| rows.len()).sum::<usize>() > 70);
    let daemon = studio.start();
    assert_eq!(daemon.get("/api/albums/half-light-hours/tracks").json().as_array().unwrap().len(), 10);
    daemon.kill();
    assert!(studio.dir.join("d.lock").exists(), "a killed daemon leaves its lock behind");
    // The next start replaces the stale lock and finds the same data.
    let daemon = studio.start();
    for (old, new) in before.iter().zip(dump(&studio.db())) {
        assert_eq!(*old, new);
    }
    let change = json!({"title": "Depois da migração"});
    assert_eq!(daemon.json("PATCH", "/api/albums/half-light-hours", &change).status, 200);
    daemon.kill();
    let daemon = studio.start();
    assert_eq!(daemon.get("/api/albums/half-light-hours").json()["title"], "Depois da migração");
    let report: Value = serde_json::from_str(&studio.ok(&["migrate"])).unwrap();
    assert_eq!(
        (&report["applied"], &report["schema_version"], &report["backup"]),
        (&json!([]), &json!(1), &Value::Null)
    );
}

#[test]
fn backup_of_a_running_studio_restores_every_row() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    assert_eq!(daemon.json("POST", "/api/albums/quick-create", &json!({"title": "Só no WAL"})).status, 201);
    let copy = studio.dir.join("cópia de segurança.db");
    studio.ok(&["backup", copy.to_str().unwrap()]);
    let saved = dump(&copy);
    let refused = studio.run(&["restore", copy.to_str().unwrap()]);
    assert!(!refused.status.success(), "restore must wait for the daemon to stop");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("stop the daemon first"));
    assert_eq!(daemon.json("PATCH", "/api/albums/half-light-hours", &json!({"title": "mudou"})).status, 200);
    daemon.kill();
    assert_ne!(dump(&studio.db()), saved);
    let message = studio.ok(&["restore", copy.to_str().unwrap()]);
    assert!(message.contains("before-restore"), "{message}");
    assert_eq!(dump(&studio.db()), saved);
    assert_eq!(studio.start().get("/api/albums/s-no-wal").status, 200);
}

#[test]
fn only_one_daemon_runs_per_lock() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    let second = studio.run(&["serve", "--port", "0"]);
    assert!(!second.status.success());
    let error = String::from_utf8_lossy(&second.stderr).into_owned();
    assert!(error.contains(&format!("PID {}", daemon.pid())), "{error}");
    assert_eq!(daemon.get("/api/health").status, 200);
}

#[test]
fn listens_only_on_this_computer() {
    let studio = Studio::seeded();
    for host in ["0.0.0.0", "192.168.1.10", "::"] {
        let output = studio.run(&["serve", "--port", "0", "--host", host]);
        assert!(!output.status.success(), "{host}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("only listens on this computer"));
    }
    assert!(!studio.dir.join("d.lock").exists());
}

#[test]
fn other_websites_cannot_use_the_studio() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    let path = "/api/albums/half-light-hours/archive";
    let status = |method, path, header| daemon.send(method, path, &[header], None).status;
    assert_eq!(status("POST", path, ("Origin", "https://example.com")), 403);
    assert_eq!(status("POST", path, ("Origin", "null")), 403);
    // A foreign name that resolves to this computer.
    assert_eq!(status("GET", "/api/albums", ("Host", "example.com:8765")), 403);
    assert_eq!(daemon.get("/api/albums/half-light-hours").json()["status"], "active");

    let own = format!("http://127.0.0.1:{}", daemon.port);
    assert_eq!(status("POST", path, ("Origin", &own)), 200);
    assert_eq!(status("GET", "/api/albums", ("Host", "[::1]:8765")), 200);
}

#[cfg(unix)]
#[test]
fn stops_cleanly_and_records_the_job_it_interrupts() {
    use std::time::{Duration, Instant};
    let studio = Studio::seeded();
    let daemon = studio.start();
    let port = daemon.port;
    let body = invoke("VERY SLOW").to_string();
    let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let head = format!(
        "POST /api/build/invoke HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    client.write_all(head.as_bytes()).unwrap();
    let start = Instant::now();
    while studio.generations().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    let start = Instant::now();
    assert!(daemon.terminate().success());
    assert!(start.elapsed() < Duration::from_secs(10));
    assert!(!studio.dir.join("d.lock").exists());
    let jobs =
        db::jobs::list(&db::open(&studio.db()).unwrap(), None, Some("06_cover_art"), None, None).unwrap();
    assert_eq!((&jobs[0]["status"], &jobs[0]["exit_code"]), (&json!("blocked"), &json!(130)));
    let log = fs::read_to_string(studio.dir.join("d.log")).unwrap();
    assert!(log.contains("received SIGTERM") && log.trim_end().ends_with("stopped"), "{log}");
}

#[test]
fn a_job_interrupted_by_a_crash_can_be_retried() {
    let studio = Studio::seeded();
    db::execute(&db::open(&studio.db()).unwrap(), "UPDATE build_jobs SET status = 'running'", []).unwrap();
    let daemon = studio.start();
    let jobs = daemon.get("/api/build/jobs?layer_id=06_cover_art").json();
    assert_eq!((&jobs[0]["status"], &jobs[0]["ui_status"]), (&json!("crashed"), &json!("failed")));
    assert_eq!(studio.generations().len(), 0, "recovery must not pay for the job again");
    let again = daemon.json("POST", "/api/build/invoke", &invoke("again"));
    assert_eq!(again.status, 200, "{}", again.json());
}

#[test]
fn simultaneous_requests_pay_for_one_generation() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    let mut codes: Vec<u16> = std::thread::scope(|scope| {
        let calls: Vec<_> = (0..6)
            .map(|_| scope.spawn(|| daemon.json("POST", "/api/build/invoke", &invoke("SLOW cover")).status))
            .collect();
        calls.into_iter().map(|call| call.join().unwrap()).collect()
    });
    codes.sort_unstable();
    assert_eq!(codes, [200, 409, 409, 409, 409, 409]);
    assert_eq!(studio.generations().len(), 1);
}

#[test]
fn failed_generations_are_never_repeated_by_themselves() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    for (index, (prompt, code)) in [("QUOTA", 4), ("NETWORK", 6), ("FAIL", 3)].into_iter().enumerate() {
        let response = daemon.json("POST", "/api/build/invoke", &invoke(prompt));
        let body = response.json();
        assert_eq!(
            (response.status, &body["exit_code"], &body["status"]),
            (500, &json!(code), &json!("blocked"))
        );
        assert_eq!(studio.generations().len(), index + 1, "{prompt}");
    }
}

#[test]
fn music_comes_from_the_configured_endpoint() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/generate", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 4096];
        while !request.ends_with(b"}") {
            let read = stream.read(&mut buffer).unwrap();
            request.extend_from_slice(&buffer[..read]);
        }
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\naudio").unwrap();
        String::from_utf8(request).unwrap()
    });
    let studio = Studio::seeded();
    let mut command = studio.command(&["serve", "--port", "0"]);
    // A server on this computer is reached directly, whatever proxy the system uses.
    command.env("SONIC_SOUNDS_MUSIC_API_URL", url).env("HTTPS_PROXY", "http://127.0.0.1:9");
    let daemon = studio.start_with(command);
    let body = json!({"album_id": "half-light-hours", "layer_id": "05_instrumental", "prompt": "olá", "duration_sec": 30});
    let response = daemon.json("POST", "/api/build/invoke", &body);
    assert_eq!(response.status, 200, "{}", response.json());
    assert_eq!(fs::read(response.json()["output_path"].as_str().unwrap()).unwrap(), b"audio");
    let request = server.join().unwrap();
    assert!(
        request.contains(r#""model":"music-3.0""#) && request.contains(r#""duration_sec":30"#),
        "{request}"
    );
    assert!(studio.generations().is_empty());
}

#[test]
fn the_studio_works_without_minimax() {
    let studio = Studio::seeded();
    let mut command = studio.command(&["serve", "--port", "0"]);
    command.env("SONIC_SOUNDS_MMX_CMD", "no-such-program");
    let daemon = studio.start_with(command);
    assert_eq!(daemon.get("/api/health").json()["subsystems"]["mmx"], "not found");
    assert_eq!(daemon.get("/api/mmx/status").json()["installed"], false);
    assert_eq!(daemon.get("/api/audio/half-light-hours:01").status, 200);
    let body = daemon.json("POST", "/api/build/invoke", &invoke("x")).json();
    assert!(body["error"].as_str().unwrap().contains("no-such-program"), "{body}");
}

#[test]
fn audio_ranges_and_revalidation() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    let path = "/api/audio/half-light-hours:01";
    let audio = pattern(100_004, 1);
    let full = daemon.get(path);
    assert_eq!((full.status, full.header("Accept-Ranges"), &full.body), (200, Some("bytes"), &audio));
    let etag = full.header("ETag").unwrap();
    let part = |headers: &[(&str, &str)]| daemon.send("GET", path, headers, None);
    let seek = part(&[("Range", "bytes=50000-50099")]);
    assert_eq!((seek.status, seek.header("Content-Range")), (206, Some("bytes 50000-50099/100004")));
    assert_eq!(seek.body, audio[50_000..50_100]);
    assert_eq!(part(&[("Range", "bytes=-4")]).body, audio[100_000..]);
    let outside = part(&[("Range", "bytes=100004-")]);
    assert_eq!((outside.status, outside.header("Content-Range")), (416, Some("bytes */100004")));
    assert_eq!(part(&[("Range", "bytes=0-9"), ("If-Range", etag)]).status, 206);
    assert_eq!(part(&[("Range", "bytes=0-9"), ("If-Range", "\"old\"")]).status, 200);
    let cached = part(&[("If-None-Match", etag)]);
    assert_eq!((cached.status, cached.body.len()), (304, 0));
    let head = daemon.send("HEAD", path, &[], None);
    assert_eq!((head.header("Content-Length"), head.body.len()), (Some("100004"), 0));
}

#[test]
fn a_file_name_with_accents_downloads() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    fs::write(studio.dir.join("Half-Light-Hours/press/nota é.txt"), "olá").ok();
    fs::create_dir_all(studio.dir.join("Half-Light-Hours/press")).unwrap();
    fs::write(studio.dir.join("Half-Light-Hours/press/nota é.txt"), "olá").unwrap();
    let response =
        daemon.get("/api/albums/half-light-hours/storage/file?path=press/nota%20%C3%A9.txt&download=1");
    assert_eq!(response.status, 200);
    assert_eq!(
        response.header("Content-Disposition"),
        Some("attachment; filename*=UTF-8''nota%20%C3%A9.txt")
    );
}

#[test]
fn a_poller_far_behind_still_advances() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    let session = daemon.json("POST", "/api/sessions", &json!({"album_id": "half-light-hours"})).json();
    let id = session["id"].as_str().unwrap();
    for n in 0..5 {
        let event = json!({"session_id": id, "role": "user", "kind": "chat", "content": n.to_string()});
        assert_eq!(daemon.json("POST", "/api/events", &event).status, 201);
    }
    let page = daemon.get(&format!("/api/sessions/{id}/events?since_id=3&limit=2")).json();
    assert_eq!((&page[0]["content"], page.as_array().unwrap().len()), (&json!("3"), 2));
}

#[test]
fn concurrent_writers_wait_for_each_other() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    let codes: Vec<u16> = std::thread::scope(|scope| {
        let create = |n: usize| {
            let body = json!({"title": format!("Álbum {n}"), "tracks": ["a", "b"]});
            daemon.json("POST", "/api/albums/quick-create", &body).status
        };
        let calls: Vec<_> = (0..16).map(|n| scope.spawn(move || create(n))).collect();
        calls.into_iter().map(|call| call.join().unwrap()).collect()
    });
    assert_eq!(codes, [201; 16]);
    assert_eq!(daemon.get("/api/albums").json().as_array().unwrap().len(), 17);
}

#[test]
fn a_failed_quick_create_leaves_nothing_behind() {
    let studio = Studio::seeded();
    let daemon = studio.start();
    let bad =
        json!({"title": "Meio", "artist": "Alguém", "tracks": ["ok", {"title": "x", "duration_sec": [1]}]});
    assert_eq!(daemon.json("POST", "/api/albums/quick-create", &bad).status, 400);
    assert_eq!(daemon.get("/api/albums/meio").status, 404);
    assert!(!studio.dir.join("albums/meio").exists());
}

#[test]
fn command_line() {
    let studio = Studio::seeded();
    assert_eq!(
        studio.ok(&["status"]),
        "active sessions: 0/3\npaused: 0\ndone albums: 0/1\nquota remaining: general N/A, video N/A\n"
    );
    assert!(studio.ok(&["list", "albums"]).contains("half-light-hours               Half-Light Hours"));
    assert_eq!(studio.ok(&["list", "sessions"]), "(no sessions)\n");
    assert!(studio.ok(&["list", "artists"]).contains("Maren Sol"));
    let conn = db::open(&studio.db()).unwrap();
    let id = db::sessions::open_session(&conn, "half-light-hours").unwrap().unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(studio.ok(&["chat", "--session", &id, "--message", "olá"]), "event_id: 1\n");
    assert_eq!(studio.ok(&["pause", &id]), format!("paused: {id} status=paused\n"));
    assert!(!studio.run(&["pause", &id]).status.success());
    assert_eq!(studio.ok(&["resume", &id]), format!("resumed: {id} status=active\n"));
    assert_eq!(studio.ok(&["complete", &id]), format!("completed: {id} status=done\n"));

    let plan: Value =
        serde_json::from_str(&studio.ok(&["invoke", "06_cover_art", "--dry-run", "--prompt", "p"])).unwrap();
    assert_eq!((&plan["action"], &plan["layer_id"]), (&json!("image.generate"), &json!("06_cover_art")));
    assert!(studio.generations().is_empty());
    let done: Value =
        serde_json::from_str(&studio.ok(&["invoke", "image.generate", "--prompt", "p"])).unwrap();
    assert!(Path::new(done["output_path"].as_str().unwrap()).starts_with(studio.dir.join("albums")));
    assert_eq!(studio.run(&["invoke", "image.generate", "--prompt", "FAIL"]).status.code(), Some(3));

    let doctor: Value = serde_json::from_str(&studio.ok(&["doctor"])).unwrap();
    assert_eq!((&doctor["db_ok"], &doctor["mmx"]["key_preview"]), (&json!(true), &json!("sk-t...2222")));
    let done: Value =
        serde_json::from_str(&studio.ok(&["finalize", "half-light-hours", "--skip-mastering"])).unwrap();
    assert_eq!(
        (done["mastered_files"].as_array().unwrap().len(), &done["album_status"]),
        (9, &json!("done"))
    );
    assert!(!studio.run(&["finalize", "none"]).status.success());
    assert!(!studio.run(&["seed"]).status.success(), "never replaces a database without --force");
    assert!(studio.ok(&["--help"]).contains("serve"));
    assert_eq!(studio.run(&["list", "nope"]).status.code(), Some(2));
}

#[test]
fn a_missing_database_is_reported_and_not_created() {
    let studio = Studio::empty();
    assert!(!studio.run(&["status"]).status.success());
    assert_eq!(studio.run(&["doctor"]).status.code(), Some(1));
    assert!(!studio.db().exists());
}
