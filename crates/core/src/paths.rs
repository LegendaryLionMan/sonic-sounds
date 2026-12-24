//! Portable path resolution. No user-specific directory is ever hardcoded.

use std::env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn has_resources(dir: &Path) -> bool {
    dir.join("pipeline-deps.json").is_file() && dir.join("site").is_dir()
}

/// Absolute path without links. Windows answers with `\\?\C:\…`, a form that
/// other programs, such as `mmx` and FFmpeg, may refuse.
pub fn real(path: &Path) -> std::io::Result<PathBuf> {
    let path = path.canonicalize()?;
    Ok(match path.to_str().and_then(without_prefix) {
        Some(plain) => plain.into(),
        None => path,
    })
}

fn without_prefix(path: &str) -> Option<&str> {
    let plain = path.strip_prefix(r"\\?\")?;
    (plain.as_bytes().get(1) == Some(&b':')).then_some(plain)
}

fn find_root() -> PathBuf {
    if let Some(root) = env_path("SONIC_SOUNDS_ROOT") {
        return root;
    }
    let exe = env::current_exe().and_then(|path| real(&path)).ok();
    let cwd = env::current_dir().ok();
    let starts = [exe.as_deref().and_then(Path::parent), cwd.as_deref()];
    for start in starts.into_iter().flatten() {
        if let Some(root) = start.ancestors().find(|dir| has_resources(dir)) {
            return root.to_path_buf();
        }
    }
    starts[0].or(starts[1]).unwrap_or(Path::new(".")).to_path_buf()
}

/// Directory with `site/` and `pipeline-deps.json`: the checkout, or the folder
/// where a release archive was unpacked. `SONIC_SOUNDS_ROOT` overrides it.
pub fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(find_root)
}

/// Non-empty environment variable as a path.
pub fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name).filter(|value| !value.to_string_lossy().trim().is_empty()).map(PathBuf::from)
}

pub fn site_dir() -> PathBuf {
    root().join("site")
}

pub fn meta_dir() -> PathBuf {
    root().join(".meta")
}

pub fn assets_dir() -> PathBuf {
    let assets = root().join("assets");
    if assets.exists() { assets } else { root().join("archive").join("design-assets") }
}

pub fn home() -> PathBuf {
    env::home_dir().unwrap_or_else(env::temp_dir)
}

fn from_env_or(name: &str, default: &str) -> PathBuf {
    let path = env_path(name).unwrap_or_else(|| meta_dir().join(default));
    std::path::absolute(&path).unwrap_or(path)
}

pub fn db_path() -> PathBuf {
    from_env_or("SONIC_SOUNDS_DB_PATH", "sonic-sounds.db")
}

pub fn lock_path() -> PathBuf {
    from_env_or("SONIC_SOUNDS_LOCK_PATH", "daemon.lock")
}

pub fn log_path() -> PathBuf {
    from_env_or("SONIC_SOUNDS_LOG_PATH", "daemon.log")
}

pub fn albums_root() -> PathBuf {
    env_path("SONIC_SOUNDS_ALBUMS_ROOT").unwrap_or_else(|| root().join("albums"))
}

/// Canonical seed media: environment override, OneDrive vault, local `albums/`.
pub fn album_canonical(slug: &str) -> PathBuf {
    if let Some(path) = env_path("SONIC_SOUNDS_ALBUM_CANONICAL") {
        return path;
    }
    let vault = home().join("OneDrive").join("Hermes").join("albums").join(slug);
    let local = root().join("albums").join(slug.to_lowercase());
    if !vault.exists() && local.exists() { local } else { vault }
}

pub fn mirror_dir() -> PathBuf {
    env_path("SONIC_SOUNDS_MIRROR_DIR").unwrap_or_else(|| {
        ["OneDrive", "Hermes", "Agents", "planning", "sonic-sounds"]
            .iter()
            .fold(home(), |path, part| path.join(part))
    })
}

/// Executable lookup on `PATH`, honouring `PATHEXT` on Windows.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.components().count() > 1 {
        return path.is_file().then(|| path.to_path_buf());
    }
    let extensions: Vec<String> = if cfg!(windows) {
        let list = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let known = path.extension().is_some();
        known.then(String::new).into_iter().chain(list.split(';').map(str::to_lowercase)).collect()
    } else {
        vec![String::new()]
    };
    env::split_paths(&env::var_os("PATH")?).find_map(|dir| {
        extensions.iter().map(|ext| dir.join(format!("{name}{ext}"))).find(|path| path.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_programs_get_ordinary_windows_paths() {
        assert_eq!(without_prefix(r"\\?\C:\Música\álbuns"), Some(r"C:\Música\álbuns"));
        assert_eq!(without_prefix(r"\\?\UNC\server\share"), None);
        assert_eq!(without_prefix("/srv/música"), None);
        let here = real(Path::new(".")).unwrap();
        assert!(here.is_absolute() && !here.to_string_lossy().starts_with(r"\\?\"));
    }
}
