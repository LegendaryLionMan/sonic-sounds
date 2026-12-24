//! Builds the interface: `crates/web` to WebAssembly in `site/wasm/`.

use anyhow::{Context, Result, ensure};
use std::path::Path;
use std::process::Command;

pub const MODULE: &str = "sonic_web";

pub fn build(root: &Path, optimised: bool) -> Result<()> {
    let profile = if optimised { "wasm" } else { "dev" };
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(root)
        .args(["build", "--locked", "--package", "sonic-web", "--target", "wasm32-unknown-unknown"])
        .args(["--profile", profile])
        .status()
        .context("cargo did not start")?;
    ensure!(status.success(), "sonic-web did not compile. Run: rustup target add wasm32-unknown-unknown");

    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), Into::into);
    let folder = if optimised { "wasm" } else { "debug" };
    let input = target.join("wasm32-unknown-unknown").join(folder).join(format!("{MODULE}.wasm"));
    let output = root.join("site/wasm");
    // Generated next to the old files, then swapped, so a running daemon never serves half a build.
    let fresh = tempfile::tempdir_in(root.join("site"))?;
    wasm_bindgen_cli_support::Bindgen::new()
        .input_path(&input)
        .web(true)?
        .typescript(false)
        .remove_name_section(optimised)
        .remove_producers_section(true)
        .generate(fresh.path())?;
    std::fs::create_dir_all(&output)?;
    let mut size = 0;
    for entry in std::fs::read_dir(fresh.path())? {
        let path = entry?.path();
        size += path.metadata()?.len();
        std::fs::rename(&path, output.join(path.file_name().context("no name")?))?;
    }
    println!("site/wasm: {} KB", size / 1024);
    Ok(())
}
