//! Release on merge: picks the version, updates every place that shows it and prints the notes.
//! Adapted from the WebApp Boilerplate 2.0.0.

mod config;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, bail, ensure};
use clap::{Subcommand, ValueEnum};
use config::{Config, current_version, read_text, version_key};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use time::OffsetDateTime;

#[derive(Subcommand)]
pub enum Operation {
    /// Pick the next version from merged PRs and update the version fields.
    Prepare {
        #[arg(long)]
        repo: String,
        #[arg(long, value_enum, default_value_t = Bump::Auto)]
        bump: Bump,
    },
    /// Reject changes to a version made outside the release workflow.
    Guard {
        #[arg(long)]
        base: String,
    },
    /// Print a value from tools/release.json.
    Get { key: String },
    /// Check every version field and CHANGELOG against the release tag.
    CheckTag { tag: String },
    /// Check the current version and its associated metadata.
    CheckCurrent,
    /// Print the CHANGELOG section for a version.
    Notes { version: String },
    /// Print a JSON field from standard input (used by the release workflow).
    Json { key: String },
    /// Print the state and merge status of a GitHub pull request JSON object.
    PrStatus,
    /// List numbers of open automation-owned release PRs from GitHub JSON.
    OwnedOpen,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Bump {
    Auto,
    Patch,
    Minor,
    Major,
}

fn decide_bump(count: usize, requested: Bump, threshold: usize) -> Option<Bump> {
    if requested != Bump::Auto {
        Some(requested)
    } else if count == 0 {
        None
    } else if count >= threshold {
        Some(Bump::Minor)
    } else {
        Some(Bump::Patch)
    }
}

fn next_version(current: &str, part: Bump) -> Result<String> {
    let mut version = version_key(current)?;
    match part {
        Bump::Auto => bail!("The automatic bump must be resolved first"),
        Bump::Patch => version.patch = version.patch.checked_add(1).context("Patch overflow")?,
        Bump::Minor => {
            version.minor = version.minor.checked_add(1).context("Minor overflow")?;
            version.patch = 0;
        }
        Bump::Major => {
            version.major = version.major.checked_add(1).context("Major overflow")?;
            version.minor = 0;
            version.patch = 0;
        }
    }
    Ok(version.to_string())
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
struct PullRequest {
    number: u64,
    title: String,
}

fn release_version_of(title: &str) -> Option<&str> {
    let version = title.strip_prefix("release: ")?;
    let version = version.strip_prefix('v').unwrap_or(version);
    version_key(version).ok().map(|_| version)
}

fn prs_until_release(commits: impl IntoIterator<Item = Vec<PullRequest>>) -> Vec<PullRequest> {
    let mut prs = BTreeMap::new();
    for found in commits {
        if found.iter().any(|pr| release_version_of(&pr.title).is_some()) {
            break;
        }
        for pr in found {
            prs.entry(pr.number).or_insert(pr);
        }
    }
    prs.into_values().collect()
}

fn last_release_tag<'a>(
    tags: impl IntoIterator<Item = &'a str>,
    current: &str,
    prefix: &str,
) -> Result<Option<String>> {
    let current = version_key(current)?;
    Ok(tags
        .into_iter()
        .filter_map(|tag| {
            let tag = tag.trim();
            let key = version_key(tag.strip_prefix(prefix)?).ok()?;
            (key <= current).then_some((key, tag))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, tag)| tag.to_owned()))
}

fn run(root: &Path, command: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(command)
        .args(args)
        .current_dir(root)
        .output()
        .with_context(|| format!("Running {command}"))?;
    ensure!(
        output.status.success(),
        "{command} {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

fn pulls_of(root: &Path, repo: &str, sha: &str, branch: &str) -> Result<Vec<PullRequest>> {
    let endpoint = format!("repos/{repo}/commits/{sha}/pulls");
    let text = run(root, "gh", &["api", &endpoint, "--paginate", "--slurp"])?;
    let pages: Vec<Vec<Value>> = serde_json::from_str(&text)?;
    pages
        .into_iter()
        .flatten()
        .filter(|pr| !pr["merged_at"].is_null() && pr["base"]["ref"].as_str() == Some(branch))
        .map(|pr| Ok(serde_json::from_value(pr)?))
        .collect()
}

fn release_tag(root: &Path, cfg: &Config, current: &str) -> Result<Option<String>> {
    let tags = run(root, "git", &["tag", "--merged", "HEAD", "--list", &format!("{}*", cfg.tag_prefix)])?;
    last_release_tag(tags.lines(), current, &cfg.tag_prefix)
}

fn commit_shas(root: &Path, tag: Option<&str>, limit: usize) -> Result<Vec<String>> {
    let output = match tag {
        Some(tag) => run(root, "git", &["rev-list", "--first-parent", &format!("{tag}..HEAD")])?,
        None => run(root, "git", &["rev-list", "--first-parent", &format!("--max-count={limit}"), "HEAD"])?,
    };
    Ok(output.split_whitespace().map(str::to_owned).collect())
}

fn limit_history(shas: &mut Vec<String>, limit: usize) -> bool {
    let truncated = shas.len() > limit;
    shas.truncate(limit);
    truncated
}

fn tag_exists(root: &Path, tag: &str) -> Result<bool> {
    let output = Command::new("git")
        .args(["rev-parse", "-q", "--verify", &format!("refs/tags/{tag}")])
        .current_dir(root)
        .output()?;
    Ok(output.status.success())
}

fn pending_release_info(
    shas: &[String],
    mut pulls: impl FnMut(&str) -> Result<Vec<PullRequest>>,
    mut tagged: impl FnMut(&str) -> Result<bool>,
) -> Result<Option<(String, String)>> {
    for sha in shas {
        let prs = pulls(sha)?;
        if let Some(version) = prs.iter().find_map(|pr| release_version_of(&pr.title)) {
            return Ok(if tagged(version)? { None } else { Some((version.to_owned(), sha.clone())) });
        }
    }
    Ok(None)
}

fn prepare(root: &Path, cfg: &Config, repo: &str, requested: Bump) -> Result<()> {
    let old = current_version(cfg, root)?;
    ensure_fields(cfg, root, &old)?;
    let last_tag = release_tag(root, cfg, &old)?;
    let mut shas = commit_shas(root, last_tag.as_deref(), cfg.first_release_scan.saturating_add(1))?;
    if last_tag.is_none() && limit_history(&mut shas, cfg.first_release_scan) {
        eprintln!(
            "Note: first release; only the newest {} commits were checked for merged pull requests (raise \"first_release_scan\" in tools/release.json to count more).",
            cfg.first_release_scan
        );
    }
    // Reuse the commit lookups and stop at the most recent release PR.
    let mut found = BTreeMap::new();
    for sha in &shas {
        let prs = pulls_of(root, repo, sha, &cfg.branch)?;
        let stop = prs.iter().any(|pr| release_version_of(&pr.title).is_some());
        found.insert(sha.clone(), prs);
        if stop {
            break;
        }
    }
    let prs = prs_until_release(shas.iter().filter_map(|sha| found.get(sha).cloned()));
    let pending_shas = if last_tag.is_some() { &shas[..] } else { &shas[..shas.len().min(50)] };
    let pending = pending_release_info(
        pending_shas,
        |sha| Ok(found.get(sha).cloned().unwrap_or_default()),
        |version| tag_exists(root, &format!("{}{version}", cfg.tag_prefix)),
    )?;
    let bump = if pending.is_some() { None } else { decide_bump(prs.len(), requested, cfg.minor_threshold) };
    let mut plan = json!({
        "last_tag": last_tag,
        "prs": prs,
        "bump": bump,
        "from": old,
        "pending_tag": pending.as_ref().map(|p| &p.0),
        "pending_commit": pending.as_ref().map(|p| &p.1),
        "version": null,
    });
    if let Some(bump) = bump {
        let new = next_version(&old, bump)?;
        let tag = format!("{}{new}", cfg.tag_prefix);
        ensure!(
            !tag_exists(root, &tag)?,
            "Tag {tag} already exists but the version is {old}: it may have been inherited from the boilerplate. Remove the conflicting inherited tag before starting the workflow again."
        );
        let day = OffsetDateTime::now_utc().date();
        let path = root.join(&cfg.changelog.path);
        let changelog = config::roll_changelog(&read_text(&path)?, &cfg.changelog, &new, day, &prs)?;
        plan["files"] = json!(config::apply_version(cfg, root, &old, &new, day)?);
        plan["version"] = json!(new);
        fs::write(path, changelog)?;
        for command in &cfg.after_bump {
            eprintln!("$ {command}");
            let mut process = if cfg!(windows) {
                let mut cmd = Command::new("cmd");
                cmd.arg("/C");
                cmd
            } else {
                let mut cmd = Command::new("sh");
                cmd.arg("-c");
                cmd
            };
            let status = process
                .arg(command)
                .current_dir(root)
                .env("RELEASE_VERSION", &new)
                .stdout(Stdio::from(io::stderr()))
                .status()?;
            ensure!(status.success(), "Version bump hook failed: {command}");
        }
    }
    println!("{plan}");
    Ok(())
}

fn release_pr_of(event: &Value, cfg: &Config, base: &str, head: &str) -> Result<bool> {
    let pr = &event["pull_request"];
    let tag = format!("{}{head}", cfg.tag_prefix);
    let head_repo = pr["head"]["repo"]["full_name"].as_str();
    let base_repo = pr["base"]["repo"]["full_name"].as_str();
    Ok(head_repo.is_some()
        && head_repo == base_repo
        && pr["head"]["ref"] == format!("release/{tag}")
        && pr["title"] == format!("release: {tag}")
        && version_key(head)? > version_key(base)?)
}

fn github_event() -> Result<Value> {
    match env::var_os("GITHUB_EVENT_PATH").map(PathBuf::from).filter(|p| p.is_file()) {
        Some(path) => Ok(serde_json::from_str(&read_text(&path)?)?),
        None => Ok(json!({})),
    }
}

fn ensure_fields(cfg: &Config, root: &Path, version: &str) -> Result<()> {
    let problems = config::field_mismatches(cfg, root, version)?;
    ensure!(problems.is_empty(), "{}", problems.join("\n"));
    config::verify_rust_metadata(root, version)
}

fn guard(root: &Path, cfg: &Config, base_ref: &str) -> Result<()> {
    // Read the base branch's own version contract, including pre-Rust releases.
    let base_cfg: Config =
        serde_json::from_str(&run(root, "git", &["show", &format!("{base_ref}:tools/release.json")])?)?;
    let base = config::read_version(
        &base_cfg,
        &run(root, "git", &["show", &format!("{base_ref}:{}", base_cfg.version_file.path)])?
            .replace("\r\n", "\n"),
    )?;
    let head = current_version(cfg, root)?;
    if base != head {
        ensure!(
            release_pr_of(&github_event()?, cfg, &base, &head)?,
            "This pull request changes the version ({base} -> {head}). Versions are bumped only by the release workflow after the merge (Release on merge). Describe the change under the CHANGELOG's Unreleased section instead."
        );
        check_tag(root, cfg, &format!("{}{head}", cfg.tag_prefix))?;
        println!("Release pull request: version {base} -> {head} by the release workflow.");
    } else {
        ensure_fields(cfg, root, &head)?;
        println!("Version unchanged ({head}).");
    }
    Ok(())
}

fn check_tag(root: &Path, cfg: &Config, tag: &str) -> Result<()> {
    let problems = config::tag_mismatches(cfg, root, tag)?;
    ensure!(problems.is_empty(), "{}", problems.join("\n"));
    config::verify_rust_metadata(root, tag.strip_prefix(&cfg.tag_prefix).context("Missing tag prefix")?)?;
    println!("{tag} matches every version field.");
    Ok(())
}

fn input_json() -> Result<Value> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    Ok(serde_json::from_str(&text)?)
}

fn owned_open(value: &Value) -> Result<Vec<u64>> {
    let entries = value.as_array().context("Expected an array of pull requests")?;
    Ok(entries
        .iter()
        .filter(|pr| {
            pr["isCrossRepository"] == false
                && pr["headRefName"].as_str().is_some_and(|s| s.starts_with("release/"))
                && (pr["body"].as_str().is_some_and(|s| s.contains("<!-- auto-release-workflow -->"))
                    || pr["title"].as_str().and_then(release_version_of).is_some())
        })
        .filter_map(|pr| pr["number"].as_u64())
        .collect())
}

pub fn run_command(root: &Path, operation: Operation) -> Result<()> {
    let operation = match operation {
        Operation::Json { key } => {
            config::print_value(config::key_value(&input_json()?, &key)?);
            return Ok(());
        }
        Operation::PrStatus => {
            let value = input_json()?;
            println!(
                "{} {}",
                value["state"].as_str().context("Missing state")?,
                value["mergeStateStatus"].as_str().unwrap_or_default()
            );
            return Ok(());
        }
        Operation::OwnedOpen => {
            for number in owned_open(&input_json()?)? {
                println!("{number}");
            }
            return Ok(());
        }
        operation => operation,
    };
    let cfg = Config::load(root)?;
    match operation {
        Operation::Prepare { repo, bump } => prepare(root, &cfg, &repo, bump),
        Operation::Guard { base } => guard(root, &cfg, &base),
        Operation::Get { key } => cfg.get(&key),
        Operation::CheckTag { tag } => check_tag(root, &cfg, &tag),
        Operation::CheckCurrent => {
            check_tag(root, &cfg, &format!("{}{}", cfg.tag_prefix, current_version(&cfg, root)?))
        }
        Operation::Notes { version } => {
            let version = version.strip_prefix(&cfg.tag_prefix).unwrap_or(&version);
            print!(
                "{}",
                config::changelog_section(
                    &read_text(&root.join(&cfg.changelog.path))?,
                    &cfg.changelog,
                    version
                )?
            );
            Ok(())
        }
        _ => unreachable!("JSON operations run before loading the project"),
    }
}
