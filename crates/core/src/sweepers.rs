//! Five periodic maintenance tasks, one thread each.

use crate::db::{self, sessions};
use crate::{Row, Value, mmx};
use anyhow::{Context, Result};
use md5::{Digest, Md5};
use serde_json::json;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Paths {
    pub db: PathBuf,
    pub albums: PathBuf,
    pub mirror: PathBuf,
    pub log: PathBuf,
}

/// Name, minutes between runs, whether it also runs at start, task.
type Task = (&'static str, u64, bool, fn(&Paths) -> Result<Value>);

pub const TASKS: [Task; 5] = [
    ("idle_pause", 5, true, |paths| idle_pause(&paths.db, sessions::IDLE_THRESHOLD_HOURS)),
    ("wal_checkpoint", 15, true, |paths| wal_checkpoint(&paths.db)),
    ("quota", 5, true, |paths| quota(&paths.db)),
    // The mirror reads every file, so it waits an hour after start.
    ("mirror", 60, false, |paths| mirror(&paths.albums, &paths.mirror)),
    ("log_rotate", 5, true, |paths| log_rotate(&paths.log, 10 * 1024 * 1024)),
];

#[derive(Default)]
struct Stop {
    flag: Mutex<bool>,
    wake: Condvar,
}

pub struct Sweepers {
    stop: Arc<Stop>,
    threads: Vec<(&'static str, std::thread::JoinHandle<()>)>,
}

fn run(name: &str, task: fn(&Paths) -> Result<Value>, paths: &Paths) {
    match std::panic::catch_unwind(|| task(paths)) {
        Ok(Ok(result)) => log::info!("sweep[{name}] {result}"),
        Ok(Err(error)) => log::error!("sweep[{name}] failed: {error:#}"),
        Err(_) => log::error!("sweep[{name}] panicked"),
    }
}

impl Sweepers {
    pub fn start(paths: &Paths) -> std::io::Result<Self> {
        let stop = Arc::new(Stop::default());
        let mut threads = Vec::new();
        for (name, minutes, at_start, task) in TASKS {
            let (stop, paths) = (stop.clone(), paths.clone());
            let body = move || {
                if at_start {
                    run(name, task, &paths);
                }
                let interval = Duration::from_secs(minutes * 60);
                loop {
                    let flag = stop.flag.lock().unwrap_or_else(PoisonError::into_inner);
                    let (flag, wait) = stop
                        .wake
                        .wait_timeout_while(flag, interval, |stopped| !*stopped)
                        .unwrap_or_else(PoisonError::into_inner);
                    drop(flag);
                    if !wait.timed_out() {
                        break;
                    }
                    run(name, task, &paths);
                }
            };
            threads.push((name, std::thread::Builder::new().name(format!("sweeper-{name}")).spawn(body)?));
        }
        Ok(Self { stop, threads })
    }

    /// Signals every thread and waits up to `timeout`. Returns the ones still busy.
    pub fn stop(self, timeout: Duration) -> Vec<&'static str> {
        *self.stop.flag.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.stop.wake.notify_all();
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline && self.threads.iter().any(|(_, thread)| !thread.is_finished()) {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.threads.iter().filter(|(_, thread)| !thread.is_finished()).map(|(name, _)| *name).collect()
    }
}

/// Pauses active sessions without activity for `hours`.
pub fn idle_pause(db_path: &Path, hours: f64) -> Result<Value> {
    let conn = db::open(db_path)?;
    let active = sessions::list_sessions(&conn, None, Some("active"))?;
    let (mut paused, mut errors) = (Vec::new(), Vec::new());
    for session in &active {
        let id = session["id"].as_str().unwrap_or_default();
        let result = sessions::idle_hours(&conn, id).and_then(|idle| {
            if idle.is_some_and(|idle| idle >= hours) && sessions::pause_session(&conn, id)?.is_some() {
                paused.push(id);
            }
            Ok(())
        });
        if let Err(error) = result {
            errors.push(format!("{id}: {error:#}"));
        }
    }
    Ok(json!({"candidates": active.len(), "paused": paused.len(), "paused_ids": paused, "errors": errors}))
}

/// Writes the WAL back into the database and truncates it.
pub fn wal_checkpoint(db_path: &Path) -> Result<Value> {
    let conn = db::open(db_path)?;
    let (busy, log, checkpointed): (i64, i64, i64) =
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    Ok(json!({"busy": busy, "log": log, "checkpointed": checkpointed, "mode": "TRUNCATE"}))
}

fn quota(db_path: &Path) -> Result<Value> {
    // Without MiniMax the studio still works, so this is not an error.
    let Some(quota) = mmx::quota() else {
        return Ok(json!({"ok": false, "error": "mmx quota is unavailable"}));
    };
    record_quota(db_path, &quota)?;
    Ok(json!({"ok": true, "general_pct": quota["general_pct"], "video_pct": quota["video_pct"]}))
}

pub fn record_quota(db_path: &Path, quota: &Row) -> Result<()> {
    let conn = db::open(db_path)?;
    let tx = crate::db::transaction(&conn)?;
    let remaining = quota["interval_remains_ms"].as_i64().unwrap_or(0);
    for (kind, key) in [("general", "general_pct"), ("video", "video_pct"), ("speech", "audio_pct")] {
        if let Some(percent) = quota[key].as_f64() {
            db::execute(
                &tx,
                "INSERT INTO quota_snapshots (model_kind, interval_pct, interval_remaining_ms) VALUES (?, ?, ?)",
                rusqlite::params![kind, percent, remaining],
            )?;
        }
    }
    Ok(tx.commit()?)
}

pub fn md5(path: &Path) -> Result<Vec<u8>> {
    let mut file = std::fs::File::open(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mut hash = Md5::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(hash.finalize().to_vec()),
            n => hash.update(&buffer[..n]),
        }
    }
}

fn same(a: &Path, b: &Path) -> Result<bool> {
    let sizes = (std::fs::metadata(a)?.len(), std::fs::metadata(b).map(|meta| meta.len()).ok());
    Ok(Some(sizes.0) == sizes.1 && md5(a)? == md5(b)?)
}

/// Copies new and changed files. Files that exist only in the mirror stay there.
pub fn mirror(source: &Path, target: &Path) -> Result<Value> {
    let (mut copied, mut current, mut errors) = (0, 0, Vec::new());
    if source.exists() {
        std::fs::create_dir_all(target).with_context(|| format!("cannot create {}", target.display()))?;
        for entry in walkdir::WalkDir::new(source).into_iter().flatten() {
            if !entry.path().is_file() {
                continue;
            }
            let rel = entry.path().strip_prefix(source)?;
            let destination = target.join(rel);
            let result = same(entry.path(), &destination).and_then(|same| {
                if same {
                    current += 1;
                } else {
                    std::fs::create_dir_all(destination.parent().unwrap_or(target))?;
                    std::fs::copy(entry.path(), &destination)?;
                    copied += 1;
                }
                Ok(())
            });
            if let Err(error) = result {
                errors.push(format!("{}: {error:#}", rel.display()));
            }
        }
    }
    Ok(json!({
        "ok": errors.is_empty(),
        "copied": copied,
        "up_to_date": current,
        "errors": errors,
        "source_dir": source.to_string_lossy(),
        "mirror_dir": target.to_string_lossy(),
    }))
}

/// Moves a log above `max_bytes` to `<name>.1`, keeping one generation.
pub fn log_rotate(log: &Path, max_bytes: u64) -> Result<Value> {
    let size = std::fs::metadata(log).ok().map(|meta| meta.len());
    let mut backup = None;
    if size.is_some_and(|size| size >= max_bytes) {
        let mut name = log.as_os_str().to_owned();
        name.push(".1");
        std::fs::rename(log, &name)?;
        backup = Some(PathBuf::from(name).to_string_lossy().into_owned());
    }
    Ok(
        json!({"rotated": backup.is_some(), "size_before": size, "log_path": log.to_string_lossy(), "backup_path": backup}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn seeded(dir: &Path) -> PathBuf {
        let path = dir.join("t.db");
        db::seed::run(&path, &dir.join("none"), false).unwrap();
        path
    }

    #[test]
    fn pauses_only_idle_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let path = seeded(dir.path());
        let conn = db::open(&path).unwrap();
        let open = || {
            sessions::open_session(&conn, "half-light-hours").unwrap().unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let (idle, busy) = (open(), open());
        db::execute(
            &conn,
            "UPDATE album_sessions SET last_activity_at = datetime('now', '-13 hours') WHERE id = ?",
            [&idle],
        )
        .unwrap();
        let result = idle_pause(&path, 12.0).unwrap();
        assert_eq!((&result["candidates"], &result["paused_ids"]), (&json!(2), &json!([idle])));
        assert_eq!(sessions::get_session(&conn, &busy).unwrap().unwrap()["status"], "active");
    }

    #[test]
    fn checkpoint_empties_the_wal() {
        let dir = tempfile::tempdir().unwrap();
        let path = seeded(dir.path());
        let conn = db::open(&path).unwrap();
        db::execute(&conn, "INSERT INTO artists (id, name) VALUES ('z', 'Z')", []).unwrap();
        let wal = dir.path().join("t.db-wal");
        assert!(fs::metadata(&wal).unwrap().len() > 0);
        assert_eq!(wal_checkpoint(&path).unwrap()["busy"], 0);
        assert_eq!(fs::metadata(&wal).unwrap().len(), 0);
    }

    #[test]
    fn stores_quota_including_zero() {
        let dir = tempfile::tempdir().unwrap();
        let path = seeded(dir.path());
        record_quota(&path, &mmx::parse_quota(&json!({"general": 0, "video": 12.5}))).unwrap();
        let status = db::queries::global_status(&db::open(&path).unwrap()).unwrap();
        assert_eq!(status["quota_remaining"], json!({"general": 0.0, "video": 12.5}));
    }

    #[test]
    fn mirror_copies_changes_and_never_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let (source, target) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir_all(source.join("x")).unwrap();
        fs::write(source.join("x/1.txt"), "one").unwrap();
        fs::write(source.join("2.txt"), "two").unwrap();
        assert_eq!(mirror(&source, &target).unwrap()["copied"], 2);
        fs::write(source.join("2.txt"), "TWO").unwrap();
        fs::write(target.join("only.txt"), "keep").unwrap();
        let second = mirror(&source, &target).unwrap();
        assert_eq!((&second["copied"], &second["up_to_date"]), (&json!(1), &json!(1)));
        assert_eq!(fs::read_to_string(target.join("2.txt")).unwrap(), "TWO");
        assert!(target.join("only.txt").exists());
        assert_eq!(mirror(&dir.path().join("none"), &target).unwrap()["copied"], 0);
    }

    #[test]
    fn rotates_only_large_logs() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("d.log");
        assert_eq!(log_rotate(&log, 3).unwrap()["rotated"], false);
        fs::write(&log, "12").unwrap();
        assert_eq!(log_rotate(&log, 3).unwrap()["rotated"], false);
        for text in ["1234", "5678"] {
            fs::write(&log, text).unwrap();
            assert_eq!(log_rotate(&log, 3).unwrap()["rotated"], true);
        }
        assert!(!log.exists());
        assert_eq!(fs::read_to_string(dir.path().join("d.log.1")).unwrap(), "5678");
    }
}
