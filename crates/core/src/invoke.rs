//! Runs the MiniMax action of a pipeline layer.

use crate::Row;
use crate::mmx::{Client, Outcome, Request};
use anyhow::{Context, Result};
use std::path::Path;

/// Output goes to `<base>/<album>/<layer>/`. A layer without an action succeeds
/// and points at the manual step.
pub fn invoke(
    client: &Client,
    action: Option<&str>,
    album: &str,
    layer: &str,
    base: &Path,
    options: &Row,
    retry: bool,
) -> Result<Outcome> {
    let dir = base.join(album).join(layer);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    match action {
        Some(action) => client.execute(action, &Request::new(options), &dir, retry),
        None => Ok(Outcome {
            action: "<none>".into(),
            output_path: Some(dir.join("MANUAL.md").to_string_lossy().into_owned()),
            ..Default::default()
        }),
    }
}
