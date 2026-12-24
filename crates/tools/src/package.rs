//! The archive that people download: program, interface and the files they need, nothing else.

use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

const FILES: [&str; 5] =
    ["LICENSE", "README.md", "docs/USER_MANUAL.md", "intake-data/schema.json", "pipeline-deps.json"];
const PROGRAMS: [&str; 2] = ["sonic-sounds", "sonic-web"];

/// Files under version control. Databases, albums, logs and keys never are.
fn tracked(root: &Path, folder: &str) -> Result<Vec<String>> {
    let output = Command::new("git").current_dir(root).args(["ls-files", "-z", "--", folder]).output()?;
    ensure!(output.status.success(), "git ls-files: {}", String::from_utf8_lossy(&output.stderr));
    let names = String::from_utf8(output.stdout)?;
    Ok(names.split('\0').filter(|name| !name.is_empty()).map(str::to_owned).collect())
}

/// Licence texts of every crate that ends up in the program or in the interface.
fn licences(root: &Path) -> Result<String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .current_dir(root)
        .args(["metadata", "--locked", "--format-version", "1"])
        .output()?;
    ensure!(output.status.success(), "cargo metadata: {}", String::from_utf8_lossy(&output.stderr));
    let data: Value = serde_json::from_slice(&output.stdout)?;
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let packages: BTreeMap<String, Value> =
        list(&data["packages"]).into_iter().map(|p| (p["id"].as_str().unwrap_or("").to_owned(), p)).collect();
    let nodes: BTreeMap<String, Value> = list(&data["resolve"]["nodes"])
        .into_iter()
        .map(|node| (node["id"].as_str().unwrap_or("").to_owned(), node["deps"].clone()))
        .collect();
    let mut waiting: Vec<String> = packages
        .iter()
        .filter(|(_, package)| PROGRAMS.iter().any(|name| package["name"] == *name))
        .map(|(id, _)| id.clone())
        .collect();
    ensure!(waiting.len() == PROGRAMS.len(), "the workspace has no {}", PROGRAMS.join(" or "));
    let mut seen = BTreeSet::new();
    while let Some(id) = waiting.pop() {
        for dep in list(nodes.get(&id).unwrap_or(&Value::Null)) {
            // Crates used only by tests or by build scripts are not shipped.
            if list(&dep["dep_kinds"]).iter().any(|kind| kind["kind"].is_null()) {
                waiting.extend(dep["pkg"].as_str().filter(|id| !seen.contains(*id)).map(str::to_owned));
            }
        }
        seen.insert(id);
    }
    let mut text = String::from("Sonic Sounds includes these Rust crates.\n");
    for package in seen.iter().filter_map(|id| packages.get(id)).filter(|p| !p["source"].is_null()) {
        let field = |name: &str| package[name].as_str().unwrap_or("not stated").to_owned();
        text += &format!(
            "\n{}\n{} {}\nLicence: {}\n",
            "=".repeat(72),
            field("name"),
            field("version"),
            field("license")
        );
        let folder = PathBuf::from(field("manifest_path")).with_file_name("");
        let mut files: Vec<_> = std::fs::read_dir(&folder)?.flatten().map(|entry| entry.path()).collect();
        files.retain(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_uppercase();
            path.is_file()
                && ["LICENSE", "LICENCE", "COPYING", "NOTICE"].iter().any(|word| name.starts_with(word))
        });
        files.sort();
        for file in files {
            text += &format!("\n{}\n", String::from_utf8_lossy(&std::fs::read(file)?).trim_end());
        }
    }
    Ok(text)
}

/// Name in the archive, contents, and whether it is a program.
type Entry = (String, Vec<u8>, bool);

fn zip(entries: &[Entry], file: File) -> Result<()> {
    let mut archive = zip::ZipWriter::new(file);
    for (name, data, program) in entries {
        let mode = if *program { 0o755 } else { 0o644 };
        archive.start_file(name, zip::write::SimpleFileOptions::default().unix_permissions(mode))?;
        archive.write_all(data)?;
    }
    archive.finish()?;
    Ok(())
}

fn tar(entries: &[Entry], file: File) -> Result<()> {
    let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(file, flate2::Compression::best()));
    for (name, data, program) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(if *program { 0o755 } else { 0o644 });
        header.set_mtime(0);
        archive.append_data(&mut header, name, data.as_slice())?;
    }
    archive.into_inner()?.finish()?;
    Ok(())
}

/// Writes `dist/sonic-sounds-<version>-<system>-<processor>` and its SHA-256.
pub fn build(root: &Path, binary: Option<PathBuf>, out: Option<PathBuf>) -> Result<PathBuf> {
    let program = format!("sonic-sounds{}", std::env::consts::EXE_SUFFIX);
    let binary = binary.unwrap_or_else(|| root.join("target/release").join(&program));
    ensure!(binary.is_file(), "{} is missing. Run: cargo build --locked --release", binary.display());
    let interface = ["site/wasm/sonic_web.js", "site/wasm/sonic_web_bg.wasm"];
    let mut names = tracked(root, "site")?;
    names.retain(|name| !name.ends_with(".md"));
    ensure!(!names.is_empty(), "the interface is not under version control");
    names.extend(FILES.iter().chain(&interface).map(|name| (*name).to_owned()));

    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    let title = format!("sonic-sounds-{version}-{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let mut entries: Vec<Entry> = vec![
        (format!("{title}/{program}"), std::fs::read(&binary)?, true),
        (format!("{title}/THIRD-PARTY-LICENSES.txt"), licences(root)?.into_bytes(), false),
    ];
    for name in names {
        let data = std::fs::read(root.join(&name))
            .with_context(|| format!("{name} is missing. Run: cargo run -p sonic-tools -- web"))?;
        entries.push((format!("{title}/{name}"), data, false));
    }
    entries.sort();
    let out = out.unwrap_or_else(|| root.join("dist"));
    std::fs::create_dir_all(&out)?;
    let windows = cfg!(windows);
    let path = out.join(format!("{title}.{}", if windows { "zip" } else { "tar.gz" }));
    let file = File::create(&path)?;
    if windows {
        zip(&entries, file)?
    } else {
        tar(&entries, file)?
    }
    let data = std::fs::read(&path)?;
    let sum: String = Sha256::digest(&data).iter().map(|byte| format!("{byte:02x}")).collect();
    let name = path.file_name().context("no name")?.to_string_lossy().into_owned();
    std::fs::write(out.join(format!("{name}.sha256")), format!("{sum}  {name}\n"))?;
    println!("{}: {} files, {} KB", path.display(), entries.len(), data.len() / 1024);
    Ok(path)
}

/// Unpacks an archive, or the only one in a folder, and returns the program inside.
pub fn unpack(archive: &Path, folder: &Path) -> Result<PathBuf> {
    let mut archive = archive.to_owned();
    if archive.is_dir() {
        let mut found: Vec<_> = std::fs::read_dir(&archive)?.flatten().map(|entry| entry.path()).collect();
        found.retain(|path| path.extension().is_some_and(|ext| ext == "zip" || ext == "gz"));
        ensure!(found.len() == 1, "{} has {} archives, not one", archive.display(), found.len());
        archive = found.remove(0);
    }
    let file = File::open(&archive).with_context(|| archive.display().to_string())?;
    if archive.extension().is_some_and(|ext| ext == "zip") {
        zip::ZipArchive::new(file)?.extract(folder)?;
    } else {
        tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(folder)?;
    }
    let title = std::fs::read_dir(folder)?.flatten().next().context("the archive is empty")?;
    let program = title.path().join(format!("sonic-sounds{}", std::env::consts::EXE_SUFFIX));
    ensure!(program.is_file(), "the archive has no program");
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_formats_keep_names_contents_and_the_program() {
        let program = format!("a/sonic-sounds{}", std::env::consts::EXE_SUFFIX);
        let entries: Vec<Entry> =
            vec![(program, b"x".to_vec(), true), ("a/site/página.html".into(), b"<p>".to_vec(), false)];
        for name in ["a.zip", "a.tar.gz"] {
            let folder = tempfile::tempdir().unwrap();
            let archive = folder.path().join(name);
            let file = File::create(&archive).unwrap();
            if name == "a.zip" { zip(&entries, file) } else { tar(&entries, file) }.unwrap();
            let program = unpack(folder.path(), &folder.path().join("out")).unwrap();
            assert_eq!(std::fs::read(program.with_file_name("site").join("página.html")).unwrap(), b"<p>");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(program.metadata().unwrap().permissions().mode() & 0o777, 0o755);
            }
        }
    }

    #[test]
    fn only_shipped_crates_are_credited() {
        let text = licences(sonic_core::paths::root()).unwrap();
        assert!(text.contains("\naxum ") && text.contains("\nwasm-bindgen "));
        assert!(!text.contains("\nwasm-bindgen-cli-support ") && !text.contains("\nsonic-core "));
    }
}
