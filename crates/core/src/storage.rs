//! The 12-folder album vault, its inventory and the lyrics files.

use crate::{Row, Value, compat, paths};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const FOLDERS: [&str; 12] = [
    "cover-art",
    "lyrics",
    "lyrics-lrc",
    "merch",
    "music",
    "posters",
    "press",
    "prompts",
    "scripts",
    "social",
    "spotify",
    "videos",
];

/// Lowercase ASCII slug with hyphens. Empty when nothing is left.
pub fn slugify(text: &str) -> String {
    let mut slug = String::new();
    for ch in text.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

/// Slug for a file name, never empty.
pub fn slugify_segment(text: &str) -> String {
    let slug = slugify(text);
    if slug.is_empty() { "untitled".into() } else { slug }
}

/// Lowercase extension without the dot.
pub fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn mime(path: &Path) -> &'static str {
    match extension(path).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "mp3" => "audio/mpeg",
        "wav" => "audio/x-wav",
        "flac" => "audio/flac",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "wasm" => "application/wasm",
        "md" => "text/markdown; charset=utf-8",
        "txt" | "lrc" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Accepts only paths that stay inside the album folder.
pub fn safe_rel_path(raw: &str) -> Result<PathBuf> {
    let clean = raw.trim().replace('\\', "/");
    if clean.is_empty() {
        bail!("empty relative path");
    }
    if clean.starts_with('/') || clean.chars().nth(1) == Some(':') {
        bail!("absolute path not allowed: {raw}");
    }
    let parts: Vec<_> = clean.split('/').filter(|part| !matches!(*part, "" | ".")).collect();
    if parts.is_empty() || parts.contains(&"..") || clean.contains('\0') {
        bail!("path traversal denied: {raw}");
    }
    let path: PathBuf = parts.iter().collect();
    // A part such as `C:x` is a drive prefix on Windows.
    if path.components().any(|part| !matches!(part, Component::Normal(_))) {
        bail!("absolute path not allowed: {raw}");
    }
    Ok(path)
}

/// Writes through a temporary file, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let mut name = path.file_name().context("missing file name")?.to_owned();
    name.push(format!(".{}.tmp", uuid::Uuid::new_v4().simple()));
    let temporary = path.with_file_name(name);
    let result = fs::write(&temporary, content).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.with_context(|| format!("cannot write {}", path.display()))
}

/// Text with `\n` line endings; invalid UTF-8 is replaced.
fn read_text(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).replace("\r\n", "\n"))
}

fn text<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or_default().trim()
}

pub struct Workspace {
    album: String,
    root: PathBuf,
}

impl Workspace {
    pub fn new(album: &str) -> Result<Self> {
        Self::at(album, &paths::albums_root())
    }

    pub fn at(album: &str, albums_root: &Path) -> Result<Self> {
        let clean = album.trim();
        if clean.is_empty() || clean.contains(['/', '\\', ':', '\0']) || clean.contains("..") || clean == "."
        {
            bail!("invalid album_id: {}", compat::repr(album));
        }
        Ok(Self { album: clean.to_owned(), root: albums_root.to_path_buf() })
    }

    /// Where new files go: `<albums root>/<album id>`.
    pub fn writable_root(&self) -> PathBuf {
        self.root.join(&self.album)
    }

    fn matching(&self, dir: &Path) -> Vec<PathBuf> {
        let mut found: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().to_lowercase() == self.album.to_lowercase())
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        found.sort();
        found
    }

    /// Existing folders for this album: local workspace first, then the vault.
    pub fn roots(&self) -> Vec<PathBuf> {
        let mut candidates = vec![self.writable_root()];
        candidates.extend(self.matching(&self.root));
        if let Some(canonical) = paths::env_path("SONIC_SOUNDS_ALBUM_CANONICAL") {
            let name = canonical.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            let album = self.album.to_lowercase();
            if name == album || album == crate::db::seed::ALBUM_ID {
                candidates.push(canonical);
            }
        }
        candidates.extend(self.matching(&paths::home().join("OneDrive").join("Hermes").join("albums")));
        let mut seen = HashSet::new();
        candidates
            .into_iter()
            .filter(|path| {
                let key = path.to_string_lossy();
                seen.insert(if cfg!(windows) { key.to_lowercase() } else { key.into_owned() })
            })
            .filter(|path| path.is_dir())
            .collect()
    }

    /// Creates the missing folders and files. Existing ones are never changed.
    pub fn scaffold(&self, title: Option<&str>, artist: Option<&str>, dna: Option<&str>) -> Result<Row> {
        let root = self.writable_root();
        let mut created = Vec::new();
        for folder in FOLDERS.iter().copied().chain(["scripts/prompts"]) {
            let dir = root.join(folder);
            if !dir.exists() {
                fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
                created.push(folder);
            }
        }
        let given = |value: Option<&'_ str>| value.filter(|v| !v.is_empty()).map(str::to_owned);
        let readme = root.join("README.md");
        if !readme.exists() {
            let mut lines = vec![
                format!("# {}", given(title).unwrap_or_else(|| self.album.clone())),
                String::new(),
                format!("- **Album ID:** `{}`", self.album),
                format!("- **Artist:** {}", given(artist).unwrap_or_else(|| "TBD".into())),
            ];
            lines.extend(given(dna).map(|dna| format!("- **Sonic DNA (M09):** {dna}")));
            lines.extend([
                String::new(),
                "## Canonical Vault Structure".into(),
                "Generated using the Maren Sol (`Half-Light-Hours`) 12-folder standard:".into(),
                String::new(),
            ]);
            lines.extend(FOLDERS.iter().map(|folder| format!("- `{folder}/`")));
            lines.push(String::new());
            write_atomic(&readme, lines.join("\n").as_bytes())?;
            created.push("README.md");
        }
        let manifest = root.join("music").join("tag-manifest.json");
        if !manifest.exists() {
            let content = serde_json::to_string_pretty(&json!({"album_id": self.album, "tracks": []}))?;
            write_atomic(&manifest, content.as_bytes())?;
            created.push("music/tag-manifest.json");
        }
        let result = json!({
            "album_id": self.album,
            "root": root.to_string_lossy(),
            "folders": FOLDERS,
            "created": created,
        });
        Ok(result.as_object().cloned().unwrap_or_default())
    }

    /// Every file of the album, grouped by folder. Local files win over the vault.
    pub fn inventory(&self) -> Row {
        let mut folders: Vec<(&str, u64, Vec<Value>)> =
            FOLDERS.iter().copied().chain(["root"]).map(|name| (name, 0, Vec::new())).collect();
        let roots = self.roots();
        let mut seen = HashSet::new();
        for root in &roots {
            for entry in walkdir::WalkDir::new(root).sort_by_file_name().into_iter().flatten() {
                let Ok(meta) = fs::metadata(entry.path()) else { continue };
                if !meta.is_file() {
                    continue;
                }
                let Ok(rel) = entry.path().strip_prefix(root) else { continue };
                let parts: Vec<_> = rel.iter().map(|part| part.to_string_lossy()).collect();
                let rel = parts.join("/");
                if !seen.insert(if cfg!(windows) { rel.to_lowercase() } else { rel.clone() }) {
                    continue;
                }
                let bucket = if parts.len() > 1 {
                    folders.iter().position(|(name, ..)| *name == parts[0]).unwrap_or(FOLDERS.len())
                } else {
                    FOLDERS.len()
                };
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0.0, |time| (time.as_secs_f64() * 100.0).round() / 100.0);
                let (name, bytes, files) = &mut folders[bucket];
                *bytes += meta.len();
                files.push(json!({
                    "name": parts.last(),
                    "rel_path": rel,
                    "folder": name,
                    "size": meta.len(),
                    "mtime": mtime,
                    "ext": extension(entry.path()),
                    "source_root": root.to_string_lossy(),
                }));
            }
        }
        let writable = self.writable_root();
        let list: Vec<_> = roots.iter().map(|root| root.to_string_lossy()).collect();
        let total_files: usize = folders.iter().map(|(.., files)| files.len()).sum();
        let total_bytes: u64 = folders.iter().map(|(_, bytes, _)| bytes).sum();
        let folders: Row = folders
            .into_iter()
            .map(|(name, bytes, files)| {
                (name.to_owned(), json!({"count": files.len(), "bytes": bytes, "files": files}))
            })
            .collect();
        let result = json!({
            "album_id": self.album,
            "root": roots.first().unwrap_or(&writable).to_string_lossy(),
            "writable_root": writable.to_string_lossy(),
            "roots": list,
            "total_files": total_files,
            "total_bytes": total_bytes,
            "folders": folders,
        });
        result.as_object().cloned().unwrap_or_default()
    }

    /// Finds a file by relative path, or by name inside `folders`. Links that
    /// lead outside the album are ignored.
    pub fn resolve(&self, reference: &str, folders: &[&str]) -> Result<Option<PathBuf>> {
        let rel = safe_rel_path(reference)?;
        let name = rel.file_name().unwrap_or_default().to_owned();
        for root in self.roots() {
            let Ok(real_root) = root.canonicalize() else { continue };
            let probes = std::iter::once(root.join(&rel))
                .chain(folders.iter().map(|folder| root.join(folder).join(&name)));
            for probe in probes {
                if probe.canonicalize().is_ok_and(|real| real.starts_with(&real_root) && real.is_file()) {
                    return Ok(Some(probe));
                }
            }
        }
        Ok(None)
    }

    fn lyric_names(track: &Row) -> (String, String) {
        let number = track.get("track_num").and_then(Value::as_i64).filter(|n| *n != 0).unwrap_or(1);
        let title = match text(track, "title") {
            "" => format!("track-{number:02}"),
            title => title.to_owned(),
        };
        let stem = format!("{number:02}-{}", slugify_segment(&title));
        let name = |key: &str, ext: &str| {
            let stored = text(track, key).replace('\\', "/");
            match stored.rsplit('/').next() {
                Some(name) if !matches!(name, "" | "." | "..") => name.to_owned(),
                _ => format!("{stem}.{ext}"),
            }
        };
        (name("lyrics_path", "md"), name("lrc_path", "lrc"))
    }

    pub fn read_lyrics(&self, track: &Row) -> Result<Row> {
        let (md, lrc) = Self::lyric_names(track);
        let find = |key: &str, folder: &str, name: &str| {
            let stored = text(track, key);
            let rel = if stored.is_empty() { format!("{folder}/{name}") } else { stored.to_owned() };
            self.resolve(&rel, &[folder])
        };
        let md_file = find("lyrics_path", "lyrics", &md)?;
        let lrc_file = find("lrc_path", "lyrics-lrc", &lrc)?;
        let read = |file: &Option<PathBuf>| file.as_deref().map_or(Ok(String::new()), read_text);
        let result = json!({
            "track_id": track["id"],
            "album_id": self.album,
            "track_num": track.get("track_num"),
            "title": track.get("title"),
            "lyrics_path": format!("lyrics/{md}"),
            "lrc_path": format!("lyrics-lrc/{lrc}"),
            "markdown": read(&md_file)?,
            "lrc": read(&lrc_file)?,
            "has_markdown": md_file.is_some(),
            "has_lrc": lrc_file.is_some(),
        });
        Ok(result.as_object().cloned().unwrap_or_default())
    }

    /// Writes the given texts into the local workspace, never into the vault.
    /// Returns the track columns that changed.
    pub fn write_lyrics(&self, track: &Row, markdown: Option<&str>, lrc: Option<&str>) -> Result<Row> {
        let (md_name, lrc_name) = Self::lyric_names(track);
        let mut changes = Row::new();
        for (content, folder, name, column) in
            [(markdown, "lyrics", md_name, "lyrics_path"), (lrc, "lyrics-lrc", lrc_name, "lrc_path")]
        {
            fs::create_dir_all(self.writable_root().join(folder))?;
            let Some(content) = content else { continue };
            write_atomic(&self.writable_root().join(folder).join(&name), content.as_bytes())?;
            let rel = format!("{folder}/{name}");
            if track.get(column).and_then(Value::as_str) != Some(&rel) {
                changes.insert(column.into(), rel.into());
            }
        }
        Ok(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(value: Value) -> Row {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn slugs_are_ascii_with_single_hyphens() {
        assert_eq!(slugify("  Dawn Index (Reprise) "), "dawn-index-reprise");
        assert_eq!(slugify("Harbor Lights & Após Chuva"), "harbor-lights-ap-s-chuva");
        assert_eq!(slugify("---"), "");
        assert_eq!(slugify_segment("???"), "untitled");
    }

    #[test]
    fn rejects_paths_that_leave_the_album() {
        for bad in ["", " ", "../x", "a/../../x", "/etc/passwd", "C:/x", "c:x", "..\\x", ".", "a\0b"] {
            assert!(safe_rel_path(bad).is_err(), "{bad:?}");
        }
        assert_eq!(safe_rel_path("./music\\a.mp3").unwrap(), Path::new("music").join("a.mp3"));
        for bad in ["", "a/b", "a\\b", "..", ".", "C:"] {
            assert!(Workspace::at(bad, Path::new("x")).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn scaffold_creates_twelve_folders_once() {
        let dir = tempfile::tempdir().unwrap();
        let space = Workspace::at("álbum novo", &dir.path().join("os meus álbuns")).unwrap();
        let first = space.scaffold(Some("Novo"), Some("Eu"), None).unwrap();
        assert_eq!(first["created"].as_array().unwrap().len(), 15);
        fs::write(space.writable_root().join("README.md"), "mine").unwrap();
        let second = space.scaffold(None, None, None).unwrap();
        assert_eq!(second["created"], json!([]));
        assert_eq!(fs::read_to_string(space.writable_root().join("README.md")).unwrap(), "mine");
        let inventory = space.inventory();
        assert_eq!(inventory["total_files"], 2);
        assert_eq!(inventory["folders"]["music"]["count"], 1);
    }

    #[test]
    fn lyrics_round_trip_and_report_changed_columns() {
        let dir = tempfile::tempdir().unwrap();
        let space = Workspace::at("a", dir.path()).unwrap();
        let mut row = track(json!({"id": "a:03", "track_num": 3, "title": "Olá, Mar"}));
        let changes = space.write_lyrics(&row, Some("# Olá\r\n"), None).unwrap();
        assert_eq!(changes, track(json!({"lyrics_path": "lyrics/03-ol-mar.md"})));
        row.extend(changes);
        assert!(space.write_lyrics(&row, Some("# Olá\n"), None).unwrap().is_empty());
        let read = space.read_lyrics(&row).unwrap();
        assert_eq!((&read["markdown"], &read["has_lrc"]), (&json!("# Olá\n"), &json!(false)));
    }

    #[test]
    fn stored_paths_cannot_escape_when_writing() {
        let dir = tempfile::tempdir().unwrap();
        let space = Workspace::at("a", &dir.path().join("albums")).unwrap();
        let row = track(json!({"id": "a:01", "track_num": 1, "title": "T", "lyrics_path": "../../evil.md"}));
        space.write_lyrics(&row, Some("x"), None).unwrap();
        assert!(!dir.path().join("evil.md").exists());
        assert!(space.writable_root().join("lyrics").join("evil.md").exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_leading_outside_are_not_served() {
        let dir = tempfile::tempdir().unwrap();
        let space = Workspace::at("a", &dir.path().join("albums")).unwrap();
        space.scaffold(None, None, None).unwrap();
        fs::write(dir.path().join("secret.txt"), "s").unwrap();
        std::os::unix::fs::symlink(
            dir.path().join("secret.txt"),
            space.writable_root().join("press/link.txt"),
        )
        .unwrap();
        assert_eq!(space.resolve("press/link.txt", &FOLDERS).unwrap(), None);
        assert_eq!(space.resolve("link.txt", &FOLDERS).unwrap(), None);
    }
}
