//! Finalizing: two-pass loudness normalisation, ID3 tags, report, status `done`.

use crate::db::{self, albums};
use crate::storage::{self, Workspace};
use crate::tags::{self, Tags};
use crate::{Row, Value, compat, paths};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Options {
    pub target_lufs: f64,
    pub true_peak: f64,
    /// Copies the tracks without changing them.
    pub skip_mastering: bool,
    pub id3: bool,
    pub albums_root: PathBuf,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            target_lufs: -14.0,
            true_peak: -1.0,
            skip_mastering: false,
            id3: true,
            albums_root: paths::albums_root(),
        }
    }
}

fn ffmpeg_stderr(ffmpeg: &Path, args: &[&std::ffi::OsStr]) -> Result<String> {
    let output = Command::new(ffmpeg)
        .args(["-hide_banner", "-nostats", "-nostdin", "-y"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("cannot run ffmpeg")?;
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        // The reason is on the last lines; the first ones describe the build.
        let tail: Vec<_> = stderr.trim().lines().rev().take(2).collect();
        bail!("ffmpeg failed: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" "));
    }
    Ok(stderr)
}

/// First-pass measurement, as reported by ffmpeg's `loudnorm`.
#[derive(Debug, Clone, Copy)]
pub struct Loudness {
    pub integrated: f64,
    true_peak: f64,
    range: f64,
    threshold: f64,
    offset: f64,
}

/// `None` for silence and unreadable files.
pub fn measure(ffmpeg: &Path, input: &Path, options: &Options) -> Option<Loudness> {
    let filter = format!("{}:print_format=json", target_filter(options));
    let args = [
        "-i".as_ref(),
        input.as_os_str(),
        "-af".as_ref(),
        filter.as_ref(),
        "-f".as_ref(),
        "null".as_ref(),
        "-".as_ref(),
    ];
    let log = ffmpeg_stderr(ffmpeg, &args).ok()?;
    let report: Value = serde_json::from_str(&log[log.rfind('{')?..=log.rfind('}')?]).ok()?;
    let number = |key: &str| report[key].as_str()?.parse().ok().filter(|n: &f64| n.is_finite());
    Some(Loudness {
        integrated: number("input_i")?,
        true_peak: number("input_tp")?,
        range: number("input_lra")?,
        threshold: number("input_thresh")?,
        offset: number("target_offset")?,
    })
}

fn target_filter(options: &Options) -> String {
    format!(
        "loudnorm=I={}:TP={}:LRA=11",
        compat::float(options.target_lufs),
        compat::float(options.true_peak)
    )
}

fn master(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    loudness: Option<Loudness>,
    options: &Options,
) -> Result<()> {
    let mut filter = target_filter(options);
    if let Some(Loudness { integrated, true_peak, range, threshold, offset }) = loudness {
        filter += &format!(
            ":measured_I={integrated}:measured_TP={true_peak}:measured_LRA={range}:measured_thresh={threshold}:offset={offset}:linear=true"
        );
    }
    let args = [
        "-i".as_ref(),
        input.as_os_str(),
        "-af".as_ref(),
        filter.as_ref(),
        "-ar".as_ref(),
        "48000".as_ref(),
        output.as_os_str(),
    ];
    ffmpeg_stderr(ffmpeg, &args).map(drop)
}

/// Returns `None` when the album does not exist.
pub fn run(db_path: &Path, album: &str, options: &Options) -> Result<Option<Row>> {
    let conn = db::open(db_path)?;
    let Some(row) = albums::get_album(&conn, album)? else { return Ok(None) };
    let space = Workspace::at(album, &options.albums_root)?;
    let ffmpeg = if options.skip_mastering { None } else { paths::which("ffmpeg") };
    if ffmpeg.is_none() && !options.skip_mastering {
        log::warn!("ffmpeg is not on PATH; tracks are copied without mastering");
    }
    let master_dir = space.writable_root().join("_master");
    std::fs::create_dir_all(&master_dir)
        .with_context(|| format!("cannot create {}", master_dir.display()))?;
    let year = time::OffsetDateTime::now_utc().year();
    let find = |reference: &str, folder: &str| space.resolve(reference, &[folder]).ok().flatten();
    let cover = row["cover_path"].as_str().and_then(|path| find(path, "cover-art"));

    let (mut files, mut tagged, mut report) = (Vec::new(), Vec::new(), Vec::new());
    let mut overall = Value::Null;
    for track in albums::list_tracks(&conn, album)? {
        let id = track["id"].as_str().unwrap_or_default();
        let Some(reference) = track["mp3_path"].as_str().filter(|path| !path.is_empty()) else { continue };
        let Some(source) = find(reference, "music") else {
            files.push(
                json!({"track_id": id, "status": "skipped", "reason": format!("mp3 not found: {reference}")}),
            );
            continue;
        };
        let name = format!("{}.mp3", id.replace(':', "-"));
        let target = master_dir.join(&name);
        let out = format!("{album}/_master/{name}");
        let Some(ffmpeg) = &ffmpeg else {
            std::fs::copy(&source, &target).with_context(|| format!("cannot copy {}", source.display()))?;
            files.push(json!({"track_id": id, "status": "dry_run", "out": out}));
            continue;
        };
        let loudness = measure(ffmpeg, &source, options);
        let lufs = loudness.map(|loudness| loudness.integrated);
        let gain = lufs.map_or(0.0, |lufs| options.target_lufs - lufs);
        let result = master(ffmpeg, &source, &target, loudness, options);
        let mut entry = json!({
            "track_id": id,
            "status": if result.is_ok() { "mastered" } else { "failed" },
            "out": out,
            "input_lufs": lufs,
            "gain_db": result.is_ok().then_some(gain),
        });
        if let Err(error) = &result {
            entry["error"] = format!("{error:#}").into();
        }
        files.push(entry);
        if let Some(lufs) = lufs {
            overall = lufs.into();
            report.push(json!({
                "track_id": id,
                "input_lufs": lufs,
                "output_lufs": options.target_lufs,
                "gain_db": result.is_ok().then_some(gain),
                "true_peak_dbtp": options.true_peak,
            }));
        }
        if options.id3 && result.is_ok() {
            let tags = Tags {
                artist: row["primary_artist_id"].as_str().unwrap_or_default(),
                album: row["title"].as_str().unwrap_or(album),
                title: track["title"].as_str().unwrap_or(id),
                track: track["track_num"].to_string(),
                year,
                isrc: track["isrc"].as_str(),
                cover: cover.as_deref().map(|path| (path, "cover")),
                ..Default::default()
            };
            match tags::write(&target, &tags) {
                Ok(()) => tagged.push(id.to_owned()),
                Err(error) => log::warn!("{id}: {error:#}"),
            }
        }
    }
    let stamp = db::now().replace(' ', "T") + "Z";
    let content = json!({
        "album_id": album,
        "target_lufs": options.target_lufs,
        "true_peak_dbtp": options.true_peak,
        "generated_at": stamp,
        "tracks": report,
    });
    storage::write_atomic(
        &master_dir.join("loudness-report.json"),
        serde_json::to_string_pretty(&content)?.as_bytes(),
    )?;
    let row = albums::set_album_status(&conn, album, "done")?.unwrap_or_default();
    let result = json!({
        "ok": true,
        "album_id": album,
        "album_status": row.get("status"),
        "mastered_files": files,
        "id3_applied": tagged,
        "lufs_measured": overall,
        "true_peak": options.true_peak,
        "loudness_report_path": format!("{album}/_master/loudness-report.json"),
    });
    Ok(result.as_object().cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(dir: &Path) -> (PathBuf, Options) {
        let db_path = dir.join("t.db");
        let canonical = dir.join("none");
        db::seed::run(&db_path, &canonical, false).unwrap();
        let options = Options { albums_root: dir.join("álbuns com espaço"), ..Default::default() };
        let music = options.albums_root.join("half-light-hours").join("music");
        std::fs::create_dir_all(&music).unwrap();
        let conn = db::open(&db_path).unwrap();
        let change = Row::from_iter([("mp3_path".to_owned(), "music/01-dusk-index.mp3".into())]);
        albums::update_track(&conn, "half-light-hours:01", &change).unwrap();
        (db_path, options)
    }

    #[test]
    fn copies_tracks_when_mastering_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let (db_path, mut options) = album(dir.path());
        options.skip_mastering = true;
        let root = options.albums_root.join("half-light-hours");
        std::fs::write(root.join("music/01-dusk-index.mp3"), b"audio").unwrap();
        let result = run(&db_path, "half-light-hours", &options).unwrap().unwrap();
        assert_eq!(result["mastered_files"][0]["status"], "dry_run");
        assert_eq!(result["album_status"], "done");
        assert_eq!(std::fs::read(root.join("_master/half-light-hours-01.mp3")).unwrap(), b"audio");
        assert!(run(&db_path, "none", &options).unwrap().is_none());
    }

    #[test]
    fn masters_to_the_target_and_tags() {
        let Some(ffmpeg) = paths::which("ffmpeg") else { return };
        let dir = tempfile::tempdir().unwrap();
        let (db_path, options) = album(dir.path());
        let root = options.albums_root.join("half-light-hours");
        let source = root.join("music/01-dusk-index.mp3");
        let made = Command::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=6",
                "-af",
                "volume=-12dB",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(made.success());
        let before = std::fs::read(&source).unwrap();
        let result = run(&db_path, "half-light-hours", &options).unwrap().unwrap();
        assert_eq!(result["mastered_files"][0]["status"], "mastered", "{result:?}");
        assert_eq!(result["id3_applied"], json!(["half-light-hours:01"]));
        let output = root.join("_master/half-light-hours-01.mp3");
        let lufs = measure(&ffmpeg, &output, &options).unwrap().integrated;
        assert!((lufs + 14.0).abs() < 1.0, "{lufs}");
        assert_eq!(std::fs::read(&source).unwrap(), before, "the source must not change");
    }
}
