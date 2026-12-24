//! Files, manifests and Git data shared by the repository checks.

use anyhow::{Context, Result};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub const MANIFEST: &str = "Cargo.toml";
pub const LOCK: &str = "Cargo.lock";

pub fn default_root() -> PathBuf {
    sonic_core::paths::root().to_owned()
}

pub fn read_json(path: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(path)?).context("invalid JSON")
}

pub fn read_toml(path: &Path) -> Result<toml::Value> {
    toml::from_str(&fs::read_to_string(path)?).context("invalid TOML")
}

pub fn write(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)?;
    Ok(())
}

pub fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

pub fn git(root: &Path, args: &[&str]) -> std::io::Result<Output> {
    Command::new("git").current_dir(root).args(args).output()
}

pub const SKIP: &[&str] = &[".git", "node_modules", "qa_screenshots", ".meta", ".tmp", "dist", "target"];

pub fn walk(root: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            if let Ok(ty) = entry.file_type() {
                if ty.is_file() {
                    result.push(entry.path());
                } else if ty.is_dir() && !SKIP.contains(&entry.file_name().to_string_lossy().as_ref()) {
                    result.extend(walk(&entry.path()));
                }
            }
        }
    }
    result.sort();
    result
}

pub fn git_paths(root: &Path, args: &[&str]) -> Option<Vec<PathBuf>> {
    if !root.join(".git").exists() {
        return None;
    }
    let output = git(root, args).ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(|p| root.join(p))
            .collect(),
    )
}

pub fn repository_files(root: &Path, untracked: bool) -> Vec<PathBuf> {
    let mut args = vec!["ls-files", "-z", "--cached"];
    if untracked {
        args.extend(["--others", "--exclude-standard"]);
    }
    let mut paths = git_paths(root, &args).unwrap_or_else(|| walk(root));
    paths.retain(|p| p.is_file() && p.canonicalize().is_ok_and(|target| target.starts_with(root)));
    paths.sort();
    paths.dedup();
    paths
}

pub fn workflows(root: &Path) -> Vec<PathBuf> {
    walk(&root.join(".github/workflows"))
        .into_iter()
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("yml" | "yaml")))
        .collect()
}

pub fn cargo_packages(root: &Path) -> Result<Vec<toml::Value>> {
    Ok(read_toml(&root.join(LOCK))?
        .get("package")
        .and_then(toml::Value::as_array)
        .context("Cargo.lock is missing its package inventory")?
        .clone())
}

pub fn as_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}
