//! Worked example: the artist Maren Sol and the album Half-Light Hours.

use super::pipeline::{LAYER_ORDER, layers};
use super::{execute, migrations, open};
use crate::{Row, paths, storage};
use anyhow::{Context, Result, ensure};
use rusqlite::params;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const ALBUM_ID: &str = "half-light-hours";

/// Number, title, seconds, mood.
pub const TRACKS: [(&str, &str, i64, &str); 10] = [
    ("01", "Dusk Index", 204, "Intimate fingerpicked opener"),
    ("02", "Lease on a Vanishing", 252, "Hushed → swelling strings"),
    ("03", "Half-Light Hours", 278, "Atmospheric piano"),
    ("04", "You, in Static", 198, "Lo-fi bedroom"),
    ("05", "The Cartographer", 236, "Anthemic, handclaps"),
    ("06", "Borrowed Coats", 242, "Autumnal folk"),
    ("07", "Maps for the Disappearing", 264, "Anthemic harmonies"),
    ("08", "Silver Bay", 188, "Stripped piano ballad"),
    ("09", "What the Window Knew", 286, "Electronic-textured"),
    ("10", "Dawn Index (Reprise)", 216, "Gentle closer"),
];

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            n => hash.update(&buffer[..n]),
        }
    }
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

fn files(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut found: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && extensions.contains(&storage::extension(path).as_str()))
        .collect();
    found.sort();
    found
}

fn insert_assets(conn: &rusqlite::Connection, canonical: &Path) -> Result<usize> {
    const IMAGES: &[&str] = &["jpg", "jpeg", "png", "webp"];
    let mut count = 0;
    for (folder, extensions) in [
        ("cover-art", IMAGES),
        ("posters", IMAGES),
        ("merch", &["jpg", "png", "webp"][..]),
        ("videos", &["mp4", "mov", "webm"]),
    ] {
        for path in files(&canonical.join(folder), extensions) {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let (prefix, kind) = match folder {
                "cover-art" if stem.contains("front") => ("cover", "cover"),
                "cover-art" => ("cover", "artwork"),
                "posters" => ("poster", "poster"),
                "merch" if stem.contains("cassette") => ("cassette", "cassette"),
                "merch" => ("merch", "merch"),
                _ => ("video", "video"),
            };
            execute(
                conn,
                "INSERT INTO assets (id, album_id, kind, path, mime, size_bytes, sha256)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![
                    format!("{ALBUM_ID}:{prefix}:{stem}"),
                    ALBUM_ID,
                    kind,
                    format!("{folder}/{name}"),
                    storage::mime(&path),
                    fs::metadata(&path)?.len() as i64,
                    sha256_file(&path)?,
                ],
            )?;
            count += 1;
        }
    }
    Ok(count)
}

/// Creates a seeded database. `force` replaces an existing one.
pub fn run(db: &Path, canonical: &Path, force: bool) -> Result<Row> {
    if db.exists() {
        ensure!(force, "Database already exists at {}. Use --force to overwrite.", db.display());
        for suffix in ["", "-wal", "-shm"] {
            let mut name = db.as_os_str().to_owned();
            name.push(suffix);
            if Path::new(&name).exists() {
                fs::remove_file(&name)?;
            }
        }
    }
    migrations::run(db)?;
    let conn = open(db)?;
    let tx = crate::db::transaction(&conn)?;

    execute(
        &tx,
        "INSERT INTO artists (id, name, persona, hometown_city, hometown_region, hometown_country,
                              formed_year, is_fictional, is_default)
         VALUES ('maren-sol', 'Maren Sol',
                 'indie folk artist, late-20s, dream-folk vocalist, breathy delivery',
                 'Vancouver', 'British Columbia', 'Canada', 2018, 0, 1)",
        [],
    )?;

    let dna = json!({
        "genre": "dream-folk",
        "vocals": "Maren Sol, breathy mezzo-soprano, close-mic, intimate",
        "mood": "nostalgic, tender, half-lit windows, late autumn",
        "instruments": "acoustic guitar, light piano, brushed drums, fingerpicked strings",
        "references": "Maren Sol, Sufjan Stevens, Adrianne Lenker, Big Thief",
        "tempoProfile": "70-95 BPM, slow-to-mid",
        "lockedAt": "2026-08-05T00:00:00Z"
    });
    let dna_text = crate::compat::json(&dna, false);
    let cover = files(&canonical.join("cover-art"), &["jpg", "jpeg", "png", "webp"])
        .iter()
        .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
        .find(|name| name.starts_with("album-cover-front-square"))
        .unwrap_or_else(|| "album-cover-front-square.jpg".into());
    execute(
        &tx,
        "INSERT INTO albums (id, title, primary_artist_id, status, release_date, runtime_min,
                             cover_path, cassette_sticker_path, isrc, m09_sonic_dna, locked_at)
         VALUES (?, 'Half-Light Hours', 'maren-sol', 'active', '2026-09-21', 40, ?,
                 'merch/cassette-sticker-mixtape85.png', 'USS1Z2500001', ?, '2026-08-05T00:00:00Z')",
        params![ALBUM_ID, format!("cover-art/{cover}"), dna_text],
    )?;

    for (number, title, seconds, mood) in TRACKS {
        let name = format!("{number}-{}", storage::slugify(title));
        let existing = |folder: &str, ext: &str| {
            let rel = format!("{folder}/{name}.{ext}");
            canonical.join(&rel).exists().then_some(rel)
        };
        let mp3 = existing("music", "mp3");
        execute(
            &tx,
            "INSERT INTO tracks (id, album_id, track_num, title, duration_sec, isrc, lyrics_path,
                                 lrc_path, mp3_path, mood, status)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                format!("{ALBUM_ID}:{number}"),
                ALBUM_ID,
                number.parse::<i64>()?,
                title,
                seconds,
                format!("USS1Z25{:05}", number.parse::<i64>()?),
                existing("lyrics", "md"),
                existing("lyrics-lrc", "lrc"),
                mp3,
                mood,
                if mp3.is_some() { "tagged" } else { "todo" },
            ],
        )?;
    }

    let assets = insert_assets(&tx, canonical)?;
    let declared = layers()?;

    for id in LAYER_ORDER {
        let gated = declared.iter().any(|layer| layer.id == id && layer.approval_required);
        execute(
            &tx,
            "INSERT INTO build_jobs (album_id, layer_id, status, approved_at, started_at, completed_at)
             VALUES (?, ?, 'done', ?, '2026-08-01T00:00:00Z', '2026-08-04T00:00:00Z')",
            params![ALBUM_ID, id, gated.then_some("2026-08-05T00:00:00Z")],
        )?;
    }

    let brief = json!({
        "concept": "Half-Light Hours is a memory-journal album — 10 vignettes from the half-lit windows of late autumn.",
        "locked_decisions": {
            "M01_concept": "memory-journal, half-lit windows, late autumn",
            "M02_scope": "album, 10 tracks, ~37 min",
            "M03_genre": "dream-folk, atmospheric, intimate",
            "M04_references": ["Maren Sol (artist's own work)", "Sufjan Stevens", "Adrianne Lenker"],
            "M05_vocal": "solo, breathy mezzo-soprano, close-mic",
            "M06_language": "english only",
            "M07_runtime": "3:00-4:00 per track",
            "M08_artistName": "Maren Sol",
            "M08_bandName": null,
            "M08_creditLine": null
        },
        "sonic_dna": dna
    });
    execute(
        &tx,
        "INSERT INTO album_briefs (album_id, brief_json, sonic_dna_json) VALUES (?, ?, ?)",
        params![ALBUM_ID, serde_json::to_string_pretty(&brief)?, dna_text],
    )?;
    let summary = json!({"tracks": TRACKS.len(), "assets": assets});
    execute(
        &tx,
        "INSERT INTO audit_log (actor, action, target, payload_json)
         VALUES ('daemon', 'seed.half-light-hours', ?, ?)",
        params![ALBUM_ID, crate::compat::json(&summary, false)],
    )?;
    tx.commit()?;
    Ok(Row::from_iter([
        ("artist".to_owned(), 1.into()),
        ("album".to_owned(), 1.into()),
        ("tracks".to_owned(), TRACKS.len().into()),
        ("assets".to_owned(), assets.into()),
        ("layers_marked_done".to_owned(), LAYER_ORDER.len().into()),
    ]))
}

pub fn default_canonical() -> PathBuf {
    paths::album_canonical("Half-Light-Hours")
}
