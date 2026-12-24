//! Checks over HTTP, without a browser.

use super::lab::{ALBUM, Lab};
use super::{PAGES, Report};
use anyhow::{Context, Result};
use regex::Regex;
use serde_json::{Value, json};
use std::time::Instant;

fn file(page: &str) -> &str {
    page.split('?').next().unwrap_or(page)
}

/// The daemon must serve the files of this folder, not those of another copy.
pub fn tree(lab: &Lab, report: &mut Report) -> Result<()> {
    let names = PAGES.iter().map(|page| file(page)).chain([
        "boot.js",
        "themes.css",
        "common.css",
        "header-player.css",
        "wasm/sonic_web.js",
        "wasm/sonic_web_bg.wasm",
    ]);
    for name in names {
        let served = lab.get(&format!("/site/{name}"))?;
        let disk = std::fs::read(lab.root.join("site").join(name)).with_context(|| name.to_owned())?;
        report.check(format!("{name} is the file of this folder"), served.body == disk, served.status);
        let kind = match name.rsplit_once('.').map(|(_, end)| end) {
            Some("html") => "text/html",
            Some("css") => "text/css",
            Some("js") => "text/javascript",
            _ => "application/wasm",
        };
        let found = served.header("content-type");
        report.check(format!("{name} is {kind}"), found.starts_with(kind), found);
    }
    let identity = lab.get("/api/debug/identity")?.json();
    let same = |name: &str, path: &std::path::Path| {
        let found = identity[name].as_str().map(std::path::PathBuf::from);
        found.and_then(|found| found.canonicalize().ok()) == path.canonicalize().ok()
    };
    report.check("identity: project", same("proj_root", &lab.root), &identity);
    report.check("identity: site", same("site_dir", &lab.root.join("site")), &identity);
    report.check("identity: database", same("db_path", &lab.data.join("studio.db")), &identity);
    Ok(())
}

/// The best of three, with the limits used since version 0.5.
pub fn times(lab: &Lab, report: &mut Report) -> Result<()> {
    let track = format!("/api/audio/{ALBUM}:01");
    let mut cases = vec![
        ("/api/health".to_owned(), 50.0),
        ("/api/albums".into(), 100.0),
        (format!("/api/albums/{ALBUM}/tracks"), 100.0),
        (format!("/api/albums/{ALBUM}/assets"), 100.0),
        (track, 500.0),
    ];
    cases.extend(PAGES.iter().map(|page| (format!("/site/{page}"), 250.0)));
    for (path, limit) in cases {
        let mut best = f64::MAX;
        for _ in 0..3 {
            let start = Instant::now();
            let answer = lab.get(&path)?;
            best = best.min(start.elapsed().as_secs_f64() * 1000.0);
            report.equal(format!("{path} answers"), answer.status, 200);
        }
        report.check(format!("{path} in less than {limit} ms"), best < limit, format_args!("{best:.0} ms"));
    }
    Ok(())
}

pub fn contract(lab: &Lab, report: &mut Report) -> Result<()> {
    let health = lab.get("/api/health")?.json();
    report.check("health is ok", health["status"] == "ok", &health);
    report.check("the interface is built", health["subsystems"]["static"] == "ok", &health);
    let albums = lab.get("/api/albums")?.list();
    let album = albums.iter().find(|album| album["id"] == ALBUM).context("the example album is missing")?;
    for field in ["id", "title", "status", "primary_artist_id", "track_count", "cover_path"] {
        report.check(format!("album has {field}"), album.get(field).is_some(), album);
    }
    report.equal("track count", album["track_count"].clone(), json!(10));
    let tracks = lab.get(&format!("/api/albums/{ALBUM}/tracks"))?.list();
    report.equal("ten tracks", tracks.len(), 10);
    for field in ["id", "title", "track_num", "duration_sec"] {
        report.check(format!("track has {field}"), tracks[0].get(field).is_some(), &tracks[0]);
    }
    for list in ["sessions", "assets", "decisions"] {
        let answer = lab.get(&format!("/api/albums/{ALBUM}/{list}"))?;
        report.check(format!("{list} is a list"), answer.json().is_array(), answer.text());
    }
    for (path, status) in [("/api/albums/no-such-album", 404), ("/api/nothing", 404), ("/site/nothing", 404)]
    {
        report.equal(path, lab.get(path)?.status, status);
    }
    let state = lab.get("/site/state.json")?;
    report.check("state.json is an object", state.status == 200 && state.json().is_object(), state.text());
    Ok(())
}

pub fn sessions(lab: &Lab, report: &mut Report) -> Result<()> {
    lab.close_sessions()?;
    let mut open = Vec::new();
    for _ in 0..3 {
        open.push(lab.session(ALBUM)?);
    }
    let start = || lab.send("POST", "/api/sessions", json!({"album_id": ALBUM}));
    report.equal("a fourth session is refused", start()?.status, 409);
    let id = &open[0];
    let act = |action: &str| -> Result<(u16, Value)> {
        let answer = lab.send("POST", &format!("/api/sessions/{id}/{action}"), json!({}))?;
        Ok((answer.status, answer.json()["status"].clone()))
    };
    report.equal("pause", act("pause")?, (200, json!("paused")));
    report.equal("resume", act("resume")?, (200, json!("active")));

    let event = json!({"session_id": id, "role": "user", "kind": "chat", "content": "olá"});
    let first = lab.send("POST", "/api/events", event.clone())?;
    report.equal("event", first.status, 201);
    lab.send("POST", "/api/events", event)?;
    let cursor = first.json()["id"].as_i64().unwrap_or_default();
    let after = lab.get(&format!("/api/sessions/{id}/events?since_id={cursor}"))?.list();
    report.equal("events after the cursor", after.len(), 1);
    let latest = lab.get(&format!("/api/sessions/{id}/events/latest_id"))?.json();
    report.check("latest event", latest["latest_event_id"].as_i64() > Some(cursor), &latest);

    let decision = json!({"session_id": id, "code": "M03", "tier": "mandatory",
        "question": "Género?", "answer": "folk"});
    let made = lab.send("POST", "/api/decisions", decision)?;
    report.equal("decision", made.status, 201);
    let address = format!("/api/decisions/{}", made.json()["id"]).replace('"', "");
    let cleared = lab.send("PATCH", &address, json!({"answer": null}))?;
    report.check("null clears the answer", cleared.json()["answer"].is_null(), cleared.text());
    report.equal("decision removed", lab.send("DELETE", &address, json!({}))?.status, 204);

    report.equal("complete", act("complete")?, (200, json!("done")));
    report.equal("a finished session does not pause", act("pause")?.0, 409);
    let again = start()?;
    report.equal("a place is free again", again.status, 201);
    lab.close_sessions()
}

pub fn headers(lab: &Lab, report: &mut Report) -> Result<()> {
    for path in ["/api/health", "/api/albums", "/site/albums.html", "/site/wasm/sonic_web.js", "/api/nothing"]
    {
        let answer = lab.get(path)?;
        report.equal(format!("{path}: server"), answer.header("server"), "sonic-sounds");
        report.equal(format!("{path}: type"), answer.header("x-content-type-options"), "nosniff");
        report.equal(format!("{path}: frames"), answer.header("x-frame-options"), "DENY");
        report.equal(format!("{path}: referrer"), answer.header("referrer-policy"), "same-origin");
        report.equal(format!("{path}: no CORS"), answer.header("access-control-allow-origin"), "");
        report.equal(format!("{path}: no banner"), answer.header("x-powered-by"), "");
        let policy = answer.header("content-security-policy");
        let strict = policy.contains("script-src 'self' 'wasm-unsafe-eval';")
            && policy.contains("frame-ancestors 'none'")
            && policy.contains("default-src 'self'");
        report.check(format!("{path}: content policy"), strict, policy);
    }
    Ok(())
}

pub fn paths(lab: &Lab, report: &mut Report) -> Result<()> {
    let attempts = [
        "/site/../Cargo.toml",
        "/site/..%2fCargo.toml",
        "/site/%2e%2e/Cargo.toml",
        "/site/../../etc/passwd",
        "/site/..\\..\\windows\\system32\\config\\sam",
        "/site/.../.../etc/passwd",
        "/site%2f..%2f..%2fCargo.toml",
        "/site/../Cargo.toml%00.html",
        "/site/..%5c..%5cwindows%5csystem32",
        "/site/%252e%252e/Cargo.toml",
        "/site//etc/passwd",
        "/site///etc/passwd",
        "/site/C:/Windows/win.ini",
        "/site/.git/HEAD",
        "/site/.env",
        "/assets/../.git/HEAD",
        "/assets/..%2f..%2fetc%2fpasswd",
    ];
    for path in attempts {
        let answer = lab.get(path)?;
        let text = answer.text();
        let safe = !["[workspace]", "root:x:", "ref: refs", "[fonts]"].iter().any(|leak| text.contains(leak));
        report.check(path, (400..500).contains(&answer.status) && safe, answer.status);
    }
    let file = format!("/api/albums/{ALBUM}/storage/file?path=../../studio.db");
    let answer = lab.get(&file)?;
    report.check(&file, (400..500).contains(&answer.status), answer.status);
    report.equal("the daemon is still there", lab.get("/api/health")?.status, 200);
    Ok(())
}

pub fn metadata(lab: &Lab, report: &mut Report) -> Result<()> {
    let rules = [
        ("title", r"<title>[^<]+</title>"),
        ("description", r#"<meta name="description" content="[^"]+""#),
        ("og:title", r#"<meta property="og:title""#),
        ("og:description", r#"<meta property="og:description""#),
        ("canonical", r#"<link rel="canonical""#),
        ("lang", r#"<html lang="[a-z]+""#),
        ("charset", r#"(?i)<meta charset="utf-8""#),
        ("viewport", r#"<meta name="viewport""#),
        ("one h1", r"<h1\b"),
        ("only the shared script", r"<script\b"),
        ("boot.js", r#"<script src="/site/boot.js"></script>"#),
    ];
    for page in PAGES.map(file) {
        let html = lab.get(&format!("/site/{page}"))?.text();
        for (name, rule) in rules {
            report.equal(format!("{page}: {name}"), Regex::new(rule)?.find_iter(&html).count(), 1);
        }
    }
    Ok(())
}

pub fn intake(lab: &Lab, report: &mut Report) -> Result<()> {
    let answers = |references: Value| {
        let mut answers = json!({"M01_concept": "Memory journal", "M02_scope": "album", "M03_genre": "dream-folk",
            "M07_runtime": "standard", "M08_artist": "E2E Artist", "R09_title": "E2E Test Album"});
        for (name, value) in references.as_object().into_iter().flatten() {
            answers[name] = value.clone();
        }
        answers
    };
    let cases = [
        ("three fields", json!({"M04_ref1": "Um", "M04_ref2": "Dois", "M04_ref3": "Três"}), 3),
        ("a list", json!({"M04_references": ["Um", "Dois"]}), 2),
    ];
    for (index, (name, references, count)) in cases.into_iter().enumerate() {
        let album = format!("e2e-intake-{index}");
        let body =
            json!({"primary_artist_id": "e2e-artist", "album_id": album, "questions": answers(references)});
        report.equal(name, lab.send("POST", "/api/intake/submit", body)?.status, 200);
        let brief = lab.get(&format!("/api/intake/brief/{album}"))?.json();
        let stored: Value = serde_json::from_str(brief["brief_json"].as_str().unwrap_or("{}"))?;
        let questions = &stored["questions"];
        report.equal(
            format!("{name}: references"),
            questions["M04_references"].as_array().map(Vec::len),
            Some(count),
        );
        report.check(format!("{name}: one form"), questions.get("M04_ref1").is_none(), questions);
    }
    let nameless = json!({"primary_artist_id": "e2e-artist", "questions": {}});
    report.equal("no title", lab.send("POST", "/api/intake/submit", nameless)?.status, 400);
    let nobody = json!({"questions": answers(json!({}))});
    report.equal("no artist", lab.send("POST", "/api/intake/submit", nobody)?.status, 400);
    lab.close_sessions()
}

pub fn audio(lab: &Lab, report: &mut Report) -> Result<()> {
    let path = format!("/api/audio/{ALBUM}:01");
    let whole = lab.get(&path)?;
    let size = whole.body.len();
    report.equal("whole file", whole.status, 200);
    report.equal("type", whole.header("content-type"), "audio/mpeg");
    report.equal("ranges are offered", whole.header("accept-ranges"), "bytes");
    let sound = whole.body.starts_with(b"ID3") || whole.body.first() == Some(&0xff);
    report.check("the body is an MP3", sound && size > 100_000, size);
    let (middle, last) = (size / 2, size - 1);
    for (range, from, to) in [
        (format!("bytes={middle}-"), middle, last),
        ("bytes=100-299".into(), 100, 299),
        ("bytes=-500".into(), size - 500, last),
        (format!("bytes=10-{}", size * 2), 10, last),
    ] {
        let part = lab.range(&path, &range)?;
        report.equal(format!("{range}: status"), part.status, 206);
        report.equal(
            format!("{range}: position"),
            part.header("content-range").to_owned(),
            format!("bytes {from}-{to}/{size}"),
        );
        report.check(format!("{range}: bytes"), part.body == whole.body[from..=to], part.body.len());
    }
    let beyond = lab.range(&path, &format!("bytes={}-", size * 2))?;
    report.equal("beyond the end", beyond.status, 416);
    report.equal(
        "beyond the end: size",
        beyond.header("content-range").to_owned(),
        format!("bytes */{size}"),
    );
    for number in 1..=10 {
        let part = lab.range(&format!("/api/audio/{ALBUM}:{number:02}"), "bytes=0-1023")?;
        report.equal(format!("track {number}"), (part.status, part.body.len()), (206, 1024));
    }
    let cover = lab.get(&format!("/api/albums/{ALBUM}/cover"))?;
    let picture = cover.header("content-type").starts_with("image/") && cover.body.starts_with(b"\x89PNG");
    report.check("cover", cover.status == 200 && picture, cover.status);
    for asset in lab.get(&format!("/api/albums/{ALBUM}/assets"))?.list() {
        let id = asset["id"].as_str().unwrap_or_default();
        let answer = lab.get(&format!("/api/assets/{id}"))?;
        report.equal(format!("asset {id}"), json!(answer.body.len()), asset["size_bytes"].clone());
    }
    Ok(())
}
