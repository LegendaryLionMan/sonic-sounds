//! Album production files outside the database: synced lyrics, generation
//! manifests, the locked sonic DNA and the drift check against it.

use crate::storage::write_atomic;
use crate::tags::{self, Tags};
use crate::{Row, Value, db, mmx, paths, sweepers};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SECTIONS: [(&str, f64); 10] = [
    ("Intro", 0.06),
    ("Verse 1", 0.13),
    ("Pre-Chorus", 0.05),
    ("Chorus", 0.13),
    ("Verse 2", 0.13),
    ("Pre-Chorus", 0.05),
    ("Chorus", 0.13),
    ("Bridge", 0.12),
    ("Chorus", 0.13),
    ("Outro", 0.07),
];

fn stamp() -> String {
    db::now().replace(' ', "T") + "Z"
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Files of a folder with one extension, sorted by name.
fn files(dir: &Path, extension: &str) -> Result<Vec<PathBuf>> {
    let entries = fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))?;
    let mut found: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && crate::storage::extension(path) == extension)
        .collect();
    found.sort();
    Ok(found)
}

fn read_json(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("invalid JSON in {}", path.display()))
}

/// Duration, bitrate, size, sample rate and channels, as measured by ffprobe.
pub fn probe(path: &Path) -> Result<Row> {
    let ffprobe = paths::which("ffprobe").context("ffprobe is not on PATH")?;
    let output = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", "a:0", "-of", "json"])
        .args(["-show_entries", "format=duration,bit_rate:stream=sample_rate,channels"])
        .arg(path)
        .output()?;
    ensure!(output.status.success(), "ffprobe cannot read {}", path.display());
    let report: Value = serde_json::from_slice(&output.stdout)?;
    let number = |value: &Value| value.as_f64().or_else(|| value.as_str()?.parse().ok());
    let (format, stream) = (&report["format"], &report["streams"][0]);
    let duration =
        number(&format["duration"]).with_context(|| format!("no duration in {}", path.display()))?;
    let result = json!({
        "file": path.to_string_lossy(),
        "md5": sweepers::md5(path)?.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        "size_bytes": fs::metadata(path)?.len(),
        "duration_seconds": (duration * 1000.0).round() / 1000.0,
        "bitrate_bps": number(&format["bit_rate"]).map(|n| n as i64),
        "sample_rate_hz": number(&stream["sample_rate"]).map(|n| n as i64),
        "channels": stream["channels"],
    });
    result.as_object().cloned().context("unexpected ffprobe report")
}

/// `**Key:** value` lines, with lowercase keys.
fn metadata(text: &str) -> Row {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("**")?.split_once(":**"))
        .filter(|(key, value)| !key.is_empty() && !key.contains([' ', '*']) && !value.trim().is_empty())
        .map(|(key, value)| (key.to_lowercase(), typed(&key.to_lowercase(), value.trim())))
        .collect()
}

fn typed(key: &str, value: &str) -> Value {
    match value.parse::<i64>() {
        Ok(number) if key == "bpm" => number.into(),
        _ => value.into(),
    }
}

fn clock(seconds: f64) -> String {
    let hundredths = (seconds * 100.0).round() as u64;
    format!("{:02}:{:02}.{:02}", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
}

/// Synced lyrics from `[Section]` headings. Each heading takes the next slot
/// with its name in a typical song, and its lines are spread evenly.
pub fn lrc(markdown: &str, title: &str, artist: &str, album: &str, seconds: f64) -> String {
    let mut sections: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in markdown.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            sections.push((name.trim(), Vec::new()));
        } else if let Some((_, lines)) = sections.last_mut()
            && !line.is_empty()
            && !line.starts_with("# ")
            && !line.starts_with("Production:")
            && metadata(line).is_empty()
        {
            lines.push(line);
        }
    }
    let mut out = format!("[ar:{artist}]\n[al:{album}]\n[ti:{title}]\n[length:{}]\n\n", clock(seconds));
    let mut next = 0;
    for (name, lines) in sections {
        let slot =
            |from: usize| (from..SECTIONS.len()).find(|index| SECTIONS[*index].0.eq_ignore_ascii_case(name));
        let Some(index) = slot(next) else { continue };
        next = index + 1;
        let start: f64 = SECTIONS[..index].iter().map(|(_, weight)| weight * seconds).sum();
        out += &format!("[{}][music: {}]\n", clock(start), name.to_lowercase());
        let step = SECTIONS[index].1 * seconds / lines.len().max(1) as f64;
        for (position, line) in lines.iter().enumerate() {
            out += &format!("[{}]{line}\n", clock(start + (position as f64 + 0.5) * step));
        }
    }
    out + "\n[tool:sonic-sounds]\n"
}

/// Writes `lyrics-lrc/<track>.lrc` for every `lyrics/<track>.md`.
pub fn write_lrc(album_dir: &Path, artist: &str, album: &str) -> Result<Vec<(String, f64)>> {
    let mut written = Vec::new();
    for path in files(&album_dir.join("lyrics"), "md")? {
        let name = stem(&path);
        let text = fs::read_to_string(&path)?;
        let measured = probe(&album_dir.join("music").join(format!("{name}.mp3"))).ok();
        let declared = || {
            let header = metadata(&text);
            let (minutes, seconds) = header.get("length")?.as_str()?.split_once(':')?;
            Some(minutes.parse::<f64>().ok()? * 60.0 + seconds.parse::<f64>().ok()?)
        };
        let seconds =
            measured.and_then(|audio| audio["duration_seconds"].as_f64()).or_else(declared).unwrap_or(210.0);
        let content = lrc(&text, &tags::parse_stem(&name).1, artist, album, seconds);
        write_atomic(&album_dir.join("lyrics-lrc").join(format!("{name}.lrc")), content.as_bytes())?;
        written.push((name, seconds));
    }
    ensure!(!written.is_empty(), "no .md files in {}", album_dir.join("lyrics").display());
    Ok(written)
}

/// Values shared by every track of an album.
pub struct AlbumTags<'a> {
    pub artist: &'a str,
    pub album: &'a str,
    pub year: i32,
    pub genre: Option<&'a str>,
    pub comment: Option<&'a str>,
    pub cover: Option<&'a Path>,
}

/// Tags every MP3 of an album folder in place.
pub fn tag_album(album_dir: &Path, shared: &AlbumTags) -> Result<Vec<String>> {
    let tracks = files(&album_dir.join("music"), "mp3")?;
    let default_cover = album_dir.join("cover-art").join("album-cover-front-square.jpg");
    let default_cover = default_cover.is_file().then_some(default_cover);
    let cover = shared.cover.or(default_cover.as_deref());
    let mut tagged = Vec::new();
    for path in &tracks {
        let name = stem(path);
        let (number, title) = tags::parse_stem(&name);
        let lyrics = fs::read_to_string(album_dir.join("lyrics").join(format!("{name}.md"))).ok();
        let lyrics = lyrics.as_deref().map(tags::lyrics_text);
        tags::write(
            path,
            &Tags {
                artist: shared.artist,
                album: shared.album,
                title: &title,
                track: format!("{number}/{}", tracks.len()),
                year: shared.year,
                album_artist: Some(shared.artist),
                genre: shared.genre,
                comment: shared.comment,
                lyrics: lyrics.as_deref(),
                cover: cover.map(|path| (path, "Front")),
                ..Default::default()
            },
        )?;
        tagged.push(name);
    }
    Ok(tagged)
}

/// Prompt text, `--flag` list and `**Key:**` header of a prompt file.
fn parse_prompt(path: &Path) -> Result<(String, Row, Row)> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("cannot read {}", path.display()))?
        .replace("\r\n", "\n");
    let body = Regex::new(r"(?s)```\n(.*?)\n```")?
        .captures(&text)
        .map(|found| found[1].to_owned())
        .with_context(|| format!("no ``` block in {}", path.display()))?;
    let section =
        text.split("## Other flags\n").nth(1).unwrap_or_default().split("\n## ").next().unwrap_or_default();
    let flag = Regex::new(r"(?m)^\s*-\s+`--([\w-]+)`[ \t]*(.*)$")?;
    let flags = flag
        .captures_iter(section)
        .map(|found| (found[1].to_owned(), typed(&found[1], found[2].trim())))
        .collect();
    Ok((body, flags, metadata(&text)))
}

/// `intake-data/<album>.json`, next to the album or in the project.
fn intake_file(album_dir: &Path, name: &str) -> Option<PathBuf> {
    [Some(album_dir), album_dir.parent(), Some(paths::root())]
        .into_iter()
        .flatten()
        .map(|dir| dir.join("intake-data").join(name))
        .find(|path| path.is_file())
}

fn album_name(album_dir: &Path) -> Result<String> {
    let name =
        album_dir.file_name().with_context(|| format!("not an album folder: {}", album_dir.display()))?;
    Ok(name.to_string_lossy().into_owned())
}

/// The locked `M09_sonicDNA` of an album.
pub fn sonic_dna(album_dir: &Path) -> Result<Option<Row>> {
    let Some(path) = intake_file(album_dir, &format!("{}.json", album_name(album_dir)?)) else {
        return Ok(None);
    };
    let dna = read_json(&path)?["values"]["M09_sonicDNA"]["value"].as_object().cloned();
    Ok(dna.filter(|dna| !dna.is_empty()))
}

/// Records what produced one track: model, prompt, flags, lyrics and audio.
/// With `regen`, the previous manifest goes into `history`.
pub fn write_manifest(album_dir: &Path, track: &str, regen: bool) -> Result<PathBuf> {
    let audio = album_dir.join("music").join(format!("{track}.mp3"));
    ensure!(audio.is_file(), "MP3 not found: {}", audio.display());
    let prompt = [Some(album_dir), album_dir.parent(), Some(paths::root())]
        .into_iter()
        .flatten()
        .map(|dir| dir.join("scripts").join("prompts").join(format!("{track}.md")))
        .find(|path| path.is_file())
        .with_context(|| format!("prompt file not found for {track}"))?;
    let (body, flags, header) = parse_prompt(&prompt)?;
    let model = [&header, &flags]
        .iter()
        .find_map(|source| source.get("model")?.as_str())
        .unwrap_or(mmx::latest("music"));
    mmx::validate_music_model(model)?;
    let schema = intake_file(album_dir, "schema.json").map(|path| read_json(&path)).transpose()?;
    let lyrics = album_dir.join("lyrics").join(format!("{track}.md"));
    let lyrics_size = fs::metadata(&lyrics).ok().map(|meta| meta.len());
    let mut manifest = json!({
        "manifest_version": "1.0",
        "track_slug": track,
        "track_index": Some(tags::parse_stem(track).0).filter(|number| *number > 0),
        "generated_at": stamp(),
        "model": model,
        "schema_version": schema.and_then(|schema| schema["schemaVersion"].as_str().map(str::to_owned)).unwrap_or_else(|| "unknown".into()),
        "sonic_dna_locked_at": sonic_dna(album_dir)?.and_then(|dna| dna.get("lockedAt").cloned()),
        "prompt": {"body": body, "chars": body.chars().count(), "source_file": prompt.to_string_lossy()},
        "flags": flags,
        "lyrics_source": lyrics_size.map(|_| lyrics.to_string_lossy()),
        "lyrics_chars": lyrics_size.unwrap_or(0),
        "output": probe(&audio)?,
    });
    let target = album_dir.join("music").join(format!("{track}.generation-manifest.json"));
    if regen && target.is_file() {
        let mut previous = read_json(&target)?;
        let mut history = previous.as_object_mut().and_then(|old| old.shift_remove("history"));
        let entry = json!({"archived_at": stamp(), "manifest": previous});
        match history.as_mut().and_then(Value::as_array_mut) {
            Some(list) => list.push(entry),
            None => history = Some(json!([entry])),
        }
        manifest["history"] = history.unwrap_or_default();
    }
    write_atomic(&target, serde_json::to_string_pretty(&manifest)?.as_bytes())?;
    Ok(target)
}

/// Tracks to process: the given one, or every MP3 of the album.
pub fn track_names(album_dir: &Path, track: Option<&str>) -> Result<Vec<String>> {
    match track {
        Some(track) => Ok(vec![track.to_owned()]),
        None => Ok(files(&album_dir.join("music"), "mp3")?.iter().map(|path| stem(path)).collect()),
    }
}

const DNA_FIELDS: [&str; 6] = ["genre", "vocals", "mood", "instruments", "references", "tempoProfile"];

fn instruments(production: &str, genre: &str) -> &'static str {
    let genre = genre.to_lowercase();
    let known = [
        "folk",
        "hard rock",
        "rock",
        "metal",
        "punk",
        "indie",
        "ambient",
        "electronic",
        "jazz",
        "country",
        "grunge",
    ];
    match (production, known.into_iter().find(|name| genre.contains(name)).unwrap_or("*")) {
        ("stripped", "folk") => "fingerpicked acoustic guitar, light pad, room reverb",
        ("stripped", "ambient") => "fingerpicked acoustic guitar, soft synth pad, room reverb",
        ("stripped", "indie") => "fingerpicked acoustic guitar, brushed drums, room reverb",
        ("full-band", "rock" | "hard rock") => {
            "dual electric guitars through Marshall stacks, palm-muted chug, double-kick drums, cowbell"
        }
        ("full-band", "metal") => "electric guitars with high gain, double-kick drums, bass, distortion",
        ("full-band", "punk") => "electric guitars with high gain, fast drums, bass, distortion",
        ("cinematic", _) => "orchestral strings, piano, ambient pads, room reverb",
        ("electronic", _) => "synthesizers, drum machine, ambient pads",
        ("hybrid", "grunge") => "overdriven electric guitar, brushed drums, light pad",
        ("hybrid", "folk") => "fingerpicked acoustic guitar, brushed drums, light pad",
        ("hybrid", "hard rock") => "dual electric guitars, brushed drums, double-kick, cowbell",
        ("hybrid", "rock") => "dual electric guitars, brushed drums, light pad",
        _ => "acoustic guitar, light drums, room reverb",
    }
}

fn mood(production: &str) -> &'static str {
    match production {
        "stripped" => "intimate, dusky, melancholic",
        "full-band" => "aggressive, swaggering, energetic",
        "cinematic" => "atmospheric, lush, contemplative",
        "electronic" => "driving, hypnotic, textured",
        "hybrid" => "warm, layered, dynamic",
        _ => "neutral, balanced",
    }
}

/// Sonic DNA derived from the genre, vocal, production, references and runtime.
pub fn derive_dna(values: &Value) -> Row {
    let text = |key: &str, inner: &str| {
        let value = &values[key];
        value.as_str().or_else(|| value[inner].as_str()).unwrap_or_default().to_owned()
    };
    let genre = text("M03_genre", "value");
    let production = text("R12_production", "value");
    let references = &values["M04_references"];
    let references = references
        .as_array()
        .or_else(|| references["artists"].as_array())
        .or_else(|| references["value"].as_array());
    let artists: Vec<_> = references
        .into_iter()
        .flatten()
        .take(3)
        .filter_map(|reference| reference.as_str().or_else(|| reference["artist"].as_str()))
        .filter(|artist| !artist.is_empty())
        .collect();
    let runtime = |key: &str| values["M07_runtime"][key].as_str().filter(|text| !text.is_empty());
    let tempo = match (runtime("min_per_track"), runtime("max_per_track")) {
        (Some(min), Some(max)) => format!("{min} - {max} per track"),
        (Some(min), None) => format!("{min}+ per track"),
        _ => "moderate".into(),
    };
    let dna = json!({
        "genre": genre,
        "vocals": text("M05_vocal", "primary_style"),
        "mood": mood(&production),
        "instruments": instruments(&production, &genre),
        "references": artists.join(", "),
        "tempoProfile": tempo,
    });
    dna.as_object().cloned().unwrap_or_default()
}

pub struct LockOptions {
    pub intake: Option<PathBuf>,
    pub overrides: Row,
    pub locked_by: String,
    pub force: bool,
    pub dry_run: bool,
}

/// Writes the sonic DNA into the intake file. It becomes the contract that
/// later generations are compared with. An existing lock needs `force`.
pub fn lock_brief(album_dir: &Path, options: &LockOptions) -> Result<(PathBuf, Row)> {
    let name = format!("{}.json", album_name(album_dir)?);
    let path = options.intake.clone().or_else(|| intake_file(album_dir, &name));
    let path = path.with_context(|| format!("intake file not found: intake-data/{name}"))?;
    let mut intake = read_json(&path)?;
    if intake["values"]["M09_sonicDNA"]["value"].is_object() && !options.force && !options.dry_run {
        bail!("the sonic DNA is already locked in {}; use --force to replace it", path.display());
    }
    let mut dna = derive_dna(&intake["values"]);
    for (key, value) in &options.overrides {
        ensure!(
            DNA_FIELDS.contains(&key.as_str()),
            "unknown field {key}; expected one of {}",
            DNA_FIELDS.join(", ")
        );
        dna.insert(key.clone(), value.clone());
    }
    dna.insert("lockedAt".into(), stamp().into());
    dna.insert("lockedBy".into(), options.locked_by.clone().into());
    if options.dry_run {
        return Ok((path, dna));
    }
    let mut backup = path.clone().into_os_string();
    backup.push(".pre-lock-brief.bak");
    if !Path::new(&backup).exists() {
        fs::copy(&path, &backup).with_context(|| format!("cannot back up {}", path.display()))?;
    }
    ensure!(intake.is_object(), "{} must hold a JSON object", path.display());
    if !intake["values"].is_object() {
        intake["values"] = json!({});
    }
    intake["values"]["M09_sonicDNA"] = json!({"value": dna, "isDefault": false});
    intake["intakeFormVersion"] =
        format!("{}-brief-locked", stamp().replace(':', "").replace('T', "-").get(..15).unwrap_or_default())
            .into();
    if intake["schemaVersion"].is_null() {
        intake["schemaVersion"] = "v2.2".into();
    }
    write_atomic(&path, serde_json::to_string_pretty(&intake)?.as_bytes())?;
    Ok((path, dna))
}

#[derive(Debug, PartialEq)]
pub struct Drift {
    pub field: &'static str,
    pub locked: Value,
    pub current: Value,
    pub severity: &'static str,
}

/// Fields that change how the album sounds. Prompt and lyrics may be reworded.
pub fn drift(current: &Row, locked: &Row, allowed: &[String]) -> Vec<Drift> {
    const FIELDS: [&str; 8] = ["vocals", "genre", "mood", "instruments", "references", "bpm", "key", "model"];
    let plain = |value: &Value| {
        let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
        text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
    };
    FIELDS
        .into_iter()
        .filter(|field| !allowed.iter().any(|name| name == field))
        .filter_map(|field| {
            let get = |row: &Row| row.get(field).cloned().unwrap_or_default();
            let (locked, current) = (get(locked), get(current));
            let severity = match (locked.is_null(), current.is_null()) {
                (true, true) => return None,
                (false, false) if plain(&locked) == plain(&current) => return None,
                (false, false) if field == "mood" => "low",
                (false, false) => "high",
                _ => "medium",
            };
            Some(Drift { field, locked, current, severity })
        })
        .collect()
}

/// Flags and model of a manifest, as one flat object.
pub fn manifest_state(path: &Path) -> Result<Row> {
    let manifest = read_json(path)?;
    let mut state = manifest["flags"].as_object().cloned().unwrap_or_default();
    state.insert("model".into(), manifest["model"].clone());
    Ok(state)
}

pub fn prompt_state(path: &Path) -> Result<Row> {
    let (_, mut flags, header) = parse_prompt(path)?;
    flags.extend(header);
    Ok(flags)
}

/// Manifests of an album, by track name.
pub fn manifests(album_dir: &Path, track: Option<&str>) -> Result<Vec<(String, PathBuf)>> {
    const SUFFIX: &str = ".generation-manifest.json";
    let found: Vec<_> = files(&album_dir.join("music"), "json")?
        .into_iter()
        .filter_map(|path| Some((path.file_name()?.to_str()?.strip_suffix(SUFFIX)?.to_owned(), path)))
        .filter(|(name, _)| track.is_none_or(|track| track == name))
        .collect();
    ensure!(!found.is_empty(), "no generation manifest found; run `sonic-sounds manifest` first");
    Ok(found)
}

/// Compares every album file with its copy, using the sweeper's own layout.
pub fn verify_mirror(source: &Path, mirror: &Path) -> Result<Value> {
    ensure!(source.is_dir(), "albums folder not found: {}", source.display());
    let (mut matched, mut different, mut missing) = (0, Vec::new(), Vec::new());
    for entry in walkdir::WalkDir::new(source).sort_by_file_name() {
        let entry = entry?;
        if !entry.path().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(source)?;
        let copy = mirror.join(rel);
        if !copy.is_file() {
            missing.push(rel.to_string_lossy().into_owned());
        } else if sweepers::md5(entry.path())? == sweepers::md5(&copy)? {
            matched += 1;
        } else {
            different.push(rel.to_string_lossy().into_owned());
        }
    }
    Ok(json!({
        "ok": different.is_empty() && missing.is_empty(),
        "files_checked": matched + different.len() + missing.len(),
        "matched": matched,
        "mismatches": different,
        "missing": missing,
        "base_dir": source.to_string_lossy(),
        "mirror_dir": mirror.to_string_lossy(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROMPT: &str = "# 01-razor\n**BPM:** 145\n**Key:** E minor\n\n## Prompt\n```\nHard rock\nin E minor\n```\n\n## Other flags\n\n- `--vocals` raw tenor\n- `--genre` hard rock\n\n## Notes\n- `--mood` ignored\n";

    fn album(dir: &Path) -> PathBuf {
        let album = dir.join("albums").join("razor álbum");
        for folder in ["music", "lyrics", "scripts/prompts"] {
            fs::create_dir_all(album.join(folder)).unwrap();
        }
        fs::create_dir_all(dir.join("albums/intake-data")).unwrap();
        fs::write(album.join("scripts/prompts/01-razor.md"), PROMPT).unwrap();
        fs::write(album.join("lyrics/01-razor.md"), "# Razor\n**Length:** 1:40\n\n[Verse 1]\none\ntwo\n")
            .unwrap();
        album
    }

    fn intake(dir: &Path, value: &Value) -> PathBuf {
        let path = dir.join("albums/intake-data/razor álbum.json");
        fs::write(&path, value.to_string()).unwrap();
        path
    }

    #[test]
    fn repeated_sections_move_forward_in_time() {
        let text = "[Chorus]\na\n[Pre-Chorus]\nb\n[Chorus]\nc\nd\n[Solo]\nx\n[Chorus]\ne\n";
        let out = lrc(text, "T", "A", "B", 100.0);
        let times: Vec<_> = out.lines().filter(|line| line.starts_with("[0")).collect();
        assert_eq!(
            times,
            [
                "[00:24.00][music: chorus]",
                "[00:30.50]a",
                "[00:50.00][music: pre-chorus]",
                "[00:52.50]b",
                "[00:55.00][music: chorus]",
                "[00:58.25]c",
                "[01:04.75]d",
                "[01:20.00][music: chorus]",
                "[01:26.50]e",
            ]
        );
        assert!(out.starts_with("[ar:A]\n[al:B]\n[ti:T]\n[length:01:40.00]\n"));
    }

    #[test]
    fn lrc_uses_the_declared_length_without_audio() {
        let dir = tempfile::tempdir().unwrap();
        let album = album(dir.path());
        assert_eq!(write_lrc(&album, "A", "B").unwrap(), [("01-razor".to_owned(), 100.0)]);
        let text = fs::read_to_string(album.join("lyrics-lrc/01-razor.lrc")).unwrap();
        assert!(text.contains("[ti:Razor]") && text.contains("[00:09.25]one"), "{text}");
    }

    #[test]
    fn reads_prompt_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.md");
        fs::write(&path, PROMPT).unwrap();
        let (body, flags, header) = parse_prompt(&path).unwrap();
        assert_eq!(body, "Hard rock\nin E minor");
        assert_eq!(Value::Object(flags), json!({"vocals": "raw tenor", "genre": "hard rock"}));
        assert_eq!(Value::Object(header), json!({"bpm": 145, "key": "E minor"}));
    }

    #[test]
    fn locking_derives_overrides_backs_up_and_refuses_to_relock() {
        let dir = tempfile::tempdir().unwrap();
        let album = album(dir.path());
        let path = intake(
            dir.path(),
            &json!({"values": {
                "M03_genre": "90s hard rock", "M05_vocal": {"primary_style": "wail"}, "R12_production": {"value": "full-band"},
                "M04_references": [{"artist": "X"}, "Y", {}], "M07_runtime": {"min_per_track": "3:00", "max_per_track": "4:00"}
            }}),
        );
        let mut options = LockOptions {
            intake: None,
            overrides: Row::from_iter([("mood".to_owned(), "calm".into())]),
            locked_by: "agent".into(),
            force: false,
            dry_run: true,
        };
        let before = fs::read(&path).unwrap();
        lock_brief(&album, &options).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
        options.dry_run = false;
        lock_brief(&album, &options).unwrap();
        let dna = sonic_dna(&album).unwrap().unwrap();
        assert_eq!(
            (&dna["vocals"], &dna["mood"], &dna["references"]),
            (&json!("wail"), &json!("calm"), &json!("X, Y"))
        );
        assert!(dna["instruments"].as_str().unwrap().contains("Marshall"));
        assert_eq!(dna["tempoProfile"], "3:00 - 4:00 per track");
        assert_eq!(
            fs::read(dir.path().join("albums/intake-data/razor álbum.json.pre-lock-brief.bak")).unwrap(),
            before
        );
        assert!(lock_brief(&album, &options).unwrap_err().to_string().contains("--force"));
        options.overrides = Row::from_iter([("nope".to_owned(), "x".into())]);
        options.force = true;
        assert!(lock_brief(&album, &options).is_err());
    }

    #[test]
    fn drift_ignores_case_and_grades_changes() {
        let row = |value: Value| value.as_object().unwrap().clone();
        let locked = row(json!({"genre": "Dream  Folk", "vocals": "soft", "mood": "calm", "bpm": 90}));
        assert!(
            drift(
                &row(json!({"genre": "dream folk", "vocals": "soft", "mood": "calm", "bpm": 90})),
                &locked,
                &[]
            )
            .is_empty()
        );
        let found = drift(
            &row(json!({"genre": "rock", "mood": "loud", "bpm": 90, "key": "E"})),
            &locked,
            &["key".into()],
        );
        let short: Vec<_> = found.iter().map(|d| (d.field, d.severity)).collect();
        assert_eq!(short, [("vocals", "medium"), ("genre", "high"), ("mood", "low")]);
    }

    #[test]
    fn manifests_record_the_audio_and_keep_history() {
        let (Some(ffmpeg), Some(_)) = (paths::which("ffmpeg"), paths::which("ffprobe")) else { return };
        let dir = tempfile::tempdir().unwrap();
        let album = album(dir.path());
        let mp3 = album.join("music/01-razor.mp3");
        let made = Command::new(ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "anullsrc=d=2"])
            .arg(&mp3)
            .status()
            .unwrap();
        assert!(made.success());
        write_manifest(&album, "01-razor", false).unwrap();
        write_manifest(&album, "01-razor", true).unwrap();
        let path = write_manifest(&album, "01-razor", true).unwrap();
        let manifest = read_json(&path).unwrap();
        assert_eq!((&manifest["model"], &manifest["track_index"]), (&json!("music-3.0"), &json!(1)));
        assert!((manifest["output"]["duration_seconds"].as_f64().unwrap() - 2.0).abs() < 0.2);
        assert_eq!(manifest["history"].as_array().unwrap().len(), 2);
        assert_eq!(manifests(&album, None).unwrap().len(), 1);
        assert_eq!(manifest_state(&path).unwrap()["genre"], "hard rock");
        fs::write(
            album.join("scripts/prompts/01-razor.md"),
            PROMPT.replace("**Key:** E minor", "**Model:** music-2.6"),
        )
        .unwrap();
        assert!(write_manifest(&album, "01-razor", false).unwrap_err().to_string().contains("Blocked"));

        let shared = AlbumTags {
            artist: "A",
            album: "B",
            year: 2026,
            genre: Some("Grunge"),
            comment: None,
            cover: None,
        };
        assert_eq!(tag_album(&album, &shared).unwrap(), ["01-razor"]);
        let tag = id3::Tag::read_from_path(&mp3).unwrap();
        assert_eq!(id3::TagLike::title(&tag), Some("Razor"));
        assert_eq!(tag.lyrics().next().unwrap().text, "[Verse 1]\none\ntwo");
    }

    #[test]
    fn mirror_check_matches_the_sweeper() {
        let dir = tempfile::tempdir().unwrap();
        let (source, copy) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir_all(source.join("x")).unwrap();
        fs::write(source.join("x/1"), "1").unwrap();
        assert_eq!(
            verify_mirror(&source, &copy).unwrap()["missing"],
            json!([Path::new("x").join("1").to_string_lossy()])
        );
        sweepers::mirror(&source, &copy).unwrap();
        assert_eq!(verify_mirror(&source, &copy).unwrap()["ok"], true);
        fs::write(copy.join("x/1"), "2").unwrap();
        assert_eq!(verify_mirror(&source, &copy).unwrap()["mismatches"].as_array().unwrap().len(), 1);
    }
}
