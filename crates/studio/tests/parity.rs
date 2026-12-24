//! Replays the requests recorded against the Python daemon v0.5.4 and compares
//! every response. Each difference must be listed, with its reason.

mod support;

use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use support::Studio;

/// Request pattern, field pattern, reason.
const DEVIATIONS: &[(&str, &str, &str)] = &[
    ("^GET /$", "^/content_type$", "a redirect has no body"),
    ("^DELETE /api/decisions/2$", "^/content_type$", "204 has no body"),
    ("^GET /api/health$", "/subsystems/static$", "reports whether the WebAssembly interface was built"),
    ("^GET /api/mmx/status$", "^/json/cmd$", "path of the simulated CLI"),
    ("^DELETE /api/health$", "^/headers/Allow$", "same methods, another order"),
    ("^(GET|HEAD) ", "^/headers/Accept-Ranges$", "every file now accepts ranges, so the first seek works"),
    (
        "^GET /api/audio/",
        "^/headers/(Content-Range|Cache-Control)$",
        "416 always states the size; suffix ranges are cached like the rest",
    ),
    ("^GET /api/albums/.*/storage/file", "^/content_type$", "Python repeated the charset"),
    ("/api/(build|events)", "output_path$", "builds now honour SONIC_SOUNDS_ALBUMS_ROOT"),
    ("/api/(build|events)", "(error|content)$", "messages no longer carry the Python exception class"),
    ("^GET /api/intake/brief", "/brief_json$", "same JSON; the seed no longer escapes non-ASCII text"),
    (
        "^POST /api/albums/half-light-hours/finalize$",
        "^/json/mastered_files/",
        "finalize now finds the MP3s of the album",
    ),
];

fn differences(at: &str, old: &Value, new: &Value, out: &mut Vec<(String, Value, Value)>) {
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
                let get = |map: &sonic_core::Row| map.get(key).cloned().unwrap_or_else(|| "<absent>".into());
                differences(&format!("{at}/{key}"), &get(a), &get(b), out);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                differences(&format!("{at}/{index}"), a, b, out);
            }
        }
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => {}
        _ if old == new => {}
        _ => out.push((at.to_owned(), old.clone(), new.clone())),
    }
}

/// Rows created within one second have no defined order.
fn unordered(path: &str, value: &mut Value) {
    let path = path.split('?').next().unwrap_or(path);
    if let Value::Array(rows) = value
        && (matches!(path, "/api/albums" | "/api/sessions" | "/api/intake/briefs")
            || path.ends_with("/sessions"))
    {
        rows.sort_by_key(|row| [&row["id"], &row["album_id"], &row["status"]].map(ToString::to_string));
    }
}

struct Normalizer {
    root: String,
    port: String,
    saved: HashMap<String, String>,
    rules: Vec<(Regex, &'static str)>,
}

impl Normalizer {
    fn new(root: &str, port: u16) -> Self {
        let rules = [
            (r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", "<uuid>"),
            (r"20\d\d-\d\d-\d\d( \d\d:\d\d:\d\d(\.\d+)?|T\d\d:\d\d:\d\d(\.\d+)?Z)", "<ts>"),
            (r#""(elapsed_sec|mtime|idle_hours)":[\d.e+-]+"#, r#""$1":0"#),
            (r" in \d+\.\ds", " in 0.0s"),
        ];
        let rules = rules.map(|(pattern, text)| (Regex::new(pattern).unwrap(), text)).into();
        // JSON text escapes the backslashes of a Windows path.
        let root = serde_json::to_string(root).unwrap().trim_matches('"').to_owned();
        Self { root, port: format!(":{port}"), saved: HashMap::new(), rules }
    }

    fn apply(&self, value: &Value) -> Value {
        let mut text = value.to_string().replace(&self.root, "<root>").replace(&self.port, ":<port>");
        for (name, id) in &self.saved {
            text = text.replace(id, &format!("<{name}>"));
        }
        // Midnight is only in the constants of the example album, which must stay the same.
        text = text.replace("T00:00:00Z", "T<midnight>");
        for (rule, with) in &self.rules {
            text = rule.replace_all(&text, *with).into_owned();
        }
        text = text.replace("T<midnight>", "T00:00:00Z");
        if cfg!(windows) {
            text = text.replace("\\\\", "/");
        }
        serde_json::from_str(&text).unwrap()
    }

    fn fill(&self, text: &str) -> String {
        self.saved.iter().fold(text.to_owned(), |text, (name, id)| text.replace(&format!("${{{name}}}"), id))
    }
}

#[test]
fn answers_like_the_python_daemon() {
    let recorded: Value = serde_json::from_str(include_str!("fixtures/python-0.5.4.json")).unwrap();
    let rules: Vec<_> =
        DEVIATIONS.iter().map(|(a, b, _)| (Regex::new(a).unwrap(), Regex::new(b).unwrap())).collect();
    let mut used = vec![false; rules.len()];
    let studio = Studio::seeded();
    let daemon = studio.start();
    let mut normal = Normalizer::new(&studio.dir.to_string_lossy(), daemon.port);
    let mut unexpected = Vec::new();

    for (index, step) in recorded["steps"].as_array().unwrap().iter().enumerate() {
        let request: Value = serde_json::from_str(&normal.fill(&step["request"].to_string())).unwrap();
        let (method, path) = (request["method"].as_str().unwrap(), request["path"].as_str().unwrap());
        let mut headers: Vec<(&str, &str)> = request["headers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (&**k, v.as_str().unwrap()))
            .collect();
        let body = if let Some(form) = request["form"].as_object() {
            headers.push(("Content-Type", "application/x-www-form-urlencoded"));
            let pairs = form.iter().map(|(key, value)| (key, value.as_str().unwrap()));
            Some(form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish())
        } else {
            let body = request
                .get("json")
                .map(ToString::to_string)
                .or_else(|| Some(request.get("raw")?.as_str()?.into()));
            if body.is_some() {
                headers.push(("Content-Type", "application/json"));
            }
            body
        };
        let encoded: String = path
            .bytes()
            .map(|b| {
                if (33..127).contains(&b) && b != b'$' {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        let response = daemon.send(method, &encoded, &headers, body.as_deref().map(str::as_bytes));

        for (name, value) in [
            ("X-Content-Type-Options", "nosniff"),
            ("X-Frame-Options", "DENY"),
            ("Referrer-Policy", "same-origin"),
            ("Server", "sonic-sounds"),
        ] {
            assert_eq!(response.header(name), Some(value), "{method} {path}: {name}");
        }
        let kind = response.header("Content-Type").unwrap_or_default().to_owned();
        let mut answer = json!({"request": step["request"], "status": response.status, "content_type": kind});
        let mut kept = sonic_core::Row::new();
        for name in
            ["Content-Range", "Accept-Ranges", "Cache-Control", "Location", "Content-Disposition", "Allow"]
        {
            if let Some(value) = response.header(name) {
                kept.insert(name.into(), value.into());
            }
        }
        answer["headers"] = kept.into();
        if kind.contains("json") {
            let body = response.json();
            for (name, field) in step["request"]["save"].as_object().into_iter().flatten() {
                normal.saved.insert(name.clone(), body[field.as_str().unwrap()].as_str().unwrap().into());
            }
            answer["json"] = normal.apply(&body);
        } else if response.status < 300 {
            if step.get("length").is_some() {
                answer["length"] = response.body.len().into();
            }
            if step.get("sha256").is_some() {
                let hash = Sha256::digest(&response.body);
                answer["sha256"] = hash.iter().map(|b| format!("{b:02x}")).collect::<String>().into();
            }
        }

        let mut old = step.clone();
        if cfg!(windows) {
            // The answer had its backslashes changed above, even one that came from the request.
            old["json"] = serde_json::from_str(&old["json"].to_string().replace("\\\\", "/")).unwrap();
        }
        if old["headers"].is_null() {
            old["headers"] = json!({});
        }
        unordered(path, &mut old["json"]);
        unordered(path, &mut answer["json"]);
        let mut found = Vec::new();
        differences("", &old, &answer, &mut found);
        let name = format!("{method} {path}");
        for (at, old, new) in found {
            match rules.iter().position(|(request, field)| request.is_match(&name) && field.is_match(&at)) {
                Some(rule) => used[rule] = true,
                None => unexpected.push(format!("{index} {name}\n    {at}: {old} -> {new}")),
            }
        }
    }
    assert!(unexpected.is_empty(), "{} unexpected differences:\n{}", unexpected.len(), unexpected.join("\n"));
    for (rule, used) in DEVIATIONS.iter().zip(used) {
        // The interface is built in some environments and not in others.
        assert!(used || rule.1.contains("static"), "stale deviation: {rule:?}");
    }

    let old: Vec<String> = recorded["mmx_log"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line.as_str().unwrap().replace("<checkout>", "<root>"))
        .filter(|line| line.contains(" generate "))
        .collect();
    if cfg!(unix) {
        let root = studio.dir.to_string_lossy().into_owned();
        let new: Vec<_> = studio.generations().iter().map(|line| line.replace(&root, "<root>")).collect();
        assert_eq!(new, old, "MiniMax command lines");
    }
}
