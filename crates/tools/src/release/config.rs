use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};
use time::Date;

const SEMVER: &str = r"([0-9]+\.[0-9]+\.[0-9]+)";

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct VersionEntry {
    pub path: String,
    pub pattern: Option<String>,
    pub regex: Option<String>,
    pub replace: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Changelog {
    pub path: String,
    pub unreleased: String,
    pub heading: String,
    pub changes_heading: String,
    pub pr_heading: String,
}

impl Default for Changelog {
    fn default() -> Self {
        Self {
            path: "CHANGELOG.md".into(),
            unreleased: "## [Unreleased]".into(),
            heading: "## [v{version}] - {date}".into(),
            changes_heading: "### Changed".into(),
            pr_heading: "### Pull requests".into(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Publish {
    pub workflow: String,
    pub r#ref: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub branch: String,
    pub tag_prefix: String,
    pub minor_threshold: usize,
    pub first_release_scan: usize,
    pub version_file: VersionEntry,
    pub files: Vec<VersionEntry>,
    pub after_bump: Vec<String>,
    pub setup: String,
    pub verify: String,
    pub check_workflows: Vec<String>,
    pub publish: Vec<Publish>,
    pub changelog: Changelog,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            branch: "main".into(),
            tag_prefix: "v".into(),
            minor_threshold: 5,
            first_release_scan: 500,
            version_file: VersionEntry::default(),
            files: Vec::new(),
            after_bump: Vec::new(),
            setup: String::new(),
            verify: String::new(),
            check_workflows: Vec::new(),
            publish: Vec::new(),
            changelog: Changelog::default(),
        }
    }
}

pub fn read_text(path: &Path) -> Result<String> {
    Ok(fs::read_to_string(path).with_context(|| format!("Reading {}", path.display()))?.replace("\r\n", "\n"))
}

impl Config {
    pub fn load(root: &Path) -> Result<Self> {
        let cfg: Self = serde_json::from_str(&read_text(&root.join("tools/release.json"))?)?;
        ensure!(
            !cfg.version_file.path.is_empty() && cfg.version_file.pattern.is_some(),
            "tools/release.json needs a version_file {{path, pattern}}"
        );
        Ok(cfg)
    }

    pub fn get(&self, key: &str) -> Result<()> {
        if key == "publish" {
            for entry in &self.publish {
                println!("{} {}", entry.workflow, entry.r#ref);
            }
        } else if key == "files" {
            for entry in &self.files {
                let values = [
                    Some(entry.path.as_str()),
                    entry.pattern.as_deref(),
                    entry.regex.as_deref(),
                    entry.replace.as_deref(),
                ];
                println!("{}", values.into_iter().flatten().collect::<Vec<_>>().join(" "));
            }
        } else {
            let value = serde_json::to_value(self)?;
            let value = key_value(&value, key)?;
            match value {
                Value::Array(values) => values.iter().for_each(print_value),
                value => print_value(value),
            }
        }
        Ok(())
    }
}

pub fn key_value<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    key.split('.')
        .try_fold(value, |value, part| value.get(part).with_context(|| format!("Missing JSON key {key}")))
}

pub fn print_value(value: &Value) {
    match value {
        Value::Null => println!(),
        Value::String(value) => println!("{value}"),
        value => println!("{value}"),
    }
}

pub fn version_key(version: &str) -> Result<Version> {
    let result = Version::parse(version)?;
    ensure!(result.pre.is_empty() && result.build.is_empty(), "Expected MAJOR.MINOR.PATCH: {version}");
    Ok(result)
}

fn pattern_regex(pattern: &str) -> Result<Regex> {
    let (before, after) = pattern
        .split_once("{version}")
        .with_context(|| format!("Pattern without {{version}}: {pattern:?}"))?;
    Ok(Regex::new(&format!("{}{SEMVER}{}", regex::escape(before), regex::escape(after)))?)
}

pub fn read_version(cfg: &Config, text: &str) -> Result<String> {
    let entry = &cfg.version_file;
    let pattern = entry.pattern.as_deref().context("Missing version pattern")?;
    let regex = pattern_regex(pattern)?;
    let matches: Vec<_> = regex.captures_iter(text).collect();
    ensure!(matches.len() == 1, "Expected one version matching {pattern:?} in {}", entry.path);
    let version = &matches[0][1];
    version_key(version)?;
    Ok(version.to_owned())
}

pub fn current_version(cfg: &Config, root: &Path) -> Result<String> {
    read_version(cfg, &read_text(&root.join(&cfg.version_file.path))?)
}

pub fn fields(version: &str, day: Date) -> BTreeMap<&'static str, String> {
    let months = [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ];
    BTreeMap::from([
        ("version", version.into()),
        ("date", day.to_string()),
        ("date_de", format!("{:02}.{:02}.{:04}", day.day(), u8::from(day.month()), day.year())),
        (
            "date_pt",
            format!("{} de {} de {}", day.day(), months[usize::from(u8::from(day.month())) - 1], day.year()),
        ),
    ])
}

pub fn format_fields(template: &str, fields: &BTreeMap<&str, String>) -> String {
    let mut result = template.to_owned();
    for (field, value) in fields {
        result = result.replace(&format!("{{{field}}}"), value);
    }
    result
}

pub fn apply_version(cfg: &Config, root: &Path, old: &str, new: &str, day: Date) -> Result<Vec<String>> {
    let fields = fields(new, day);
    let mut staged = BTreeMap::new();
    let mut changed = Vec::new();
    for entry in std::iter::once(&cfg.version_file).chain(&cfg.files) {
        let text = match staged.get(&entry.path) {
            Some(text) => String::clone(text),
            None => read_text(&root.join(&entry.path))?,
        };
        let updated = if let Some(regex) = &entry.regex {
            let regex = Regex::new(regex)?;
            ensure!(regex.is_match(&text), "tools/release.json: {regex:?} not found in {}", entry.path);
            let replacement =
                format_fields(entry.replace.as_deref().context("Missing regex replacement")?, &fields);
            regex.replace_all(&text, regex::NoExpand(&replacement)).into_owned()
        } else {
            let pattern = entry.pattern.as_deref().context("Missing version pattern")?;
            let regex = pattern_regex(pattern)?;
            let matches: Vec<_> = regex.captures_iter(&text).filter(|cap| &cap[1] == old).collect();
            ensure!(!matches.is_empty(), "tools/release.json: {pattern:?} not found in {}", entry.path);
            let replacement = pattern.replace("{version}", new);
            regex
                .replace_all(
                    &text,
                    |cap: &regex::Captures<'_>| {
                        if &cap[1] == old { replacement.clone() } else { cap[0].to_owned() }
                    },
                )
                .into_owned()
        };
        if updated != text {
            staged.insert(entry.path.clone(), updated);
            changed.push(entry.path.clone());
        }
    }
    // Validate all configured patterns before changing any files.
    for (path, text) in staged {
        fs::write(root.join(path), text)?;
    }
    Ok(changed)
}

pub fn field_mismatches(cfg: &Config, root: &Path, version: &str) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let current = current_version(cfg, root)?;
    if current != version {
        problems.push(format!("{} has {current}, the tag says {version}", cfg.version_file.path));
    }
    let semver = Regex::new(SEMVER)?;
    for entry in &cfg.files {
        let text = read_text(&root.join(&entry.path))?;
        if let Some(regex) = &entry.regex {
            if !entry.replace.as_deref().unwrap_or_default().contains("{version}") {
                continue;
            }
            let re = Regex::new(regex)?;
            let matches: Vec<_> = re.find_iter(&text).collect();
            if matches.is_empty() {
                problems.push(format!("{}: regex {regex:?} not found", entry.path));
            } else if matches.iter().any(|m| !semver.find_iter(m.as_str()).any(|v| v.as_str() == version)) {
                problems.push(format!("{}: regex {regex:?} matches text without {version}", entry.path));
            }
        } else if let Some(pattern) = &entry.pattern {
            let re = pattern_regex(pattern)?;
            let matches: Vec<_> = re.captures_iter(&text).collect();
            if matches.is_empty() || matches.iter().any(|m| &m[1] != version) {
                problems.push(format!(
                    "{}: {:?} not found or differs",
                    entry.path,
                    pattern.replace("{version}", version)
                ));
            }
        } else {
            bail!("Missing pattern or regex in {}", entry.path);
        }
    }
    Ok(problems)
}

/// The lock file must carry the workspace version for every crate of this repository.
pub fn verify_rust_metadata(root: &Path, version: &str) -> Result<()> {
    let cargo: toml::Value = toml::from_str(&read_text(&root.join("Cargo.toml"))?)?;
    let lock: toml::Value = toml::from_str(&read_text(&root.join("Cargo.lock"))?)?;
    let shared =
        cargo.get("workspace").and_then(|workspace| workspace.get("package")?.get("version")?.as_str());
    ensure!(shared == Some(version), "The workspace version does not match the release version.");
    let packages =
        lock.get("package").and_then(toml::Value::as_array).context("Cargo.lock has no packages")?;
    let own: Vec<_> = packages.iter().filter(|package| package.get("source").is_none()).collect();
    ensure!(!own.is_empty(), "Cargo.lock does not list the crates of this repository.");
    for package in own {
        ensure!(
            package.get("version").and_then(toml::Value::as_str) == Some(version),
            "Cargo.lock does not carry version {version} for {}.",
            package.get("name").and_then(toml::Value::as_str).unwrap_or("a crate")
        );
    }
    Ok(())
}

fn heading_regex(heading: &str) -> Result<Regex> {
    let placeholders = Regex::new(r"\{(version|date|date_de|date_pt)\}")?;
    let mut result = String::from("(?m)^");
    let mut offset = 0;
    for cap in placeholders.captures_iter(heading) {
        let matched = cap.get(0).context("Missing placeholder")?;
        result.push_str(&regex::escape(&heading[offset..matched.start()]));
        result.push_str(if &cap[1] == "version" { SEMVER } else { ".+?" });
        offset = matched.end();
    }
    result.push_str(&regex::escape(&heading[offset..]));
    result.push('$');
    Ok(Regex::new(&result)?)
}

pub fn roll_changelog(
    text: &str,
    cl: &Changelog,
    version: &str,
    day: Date,
    prs: &[super::PullRequest],
) -> Result<String> {
    let heading = format_fields(&cl.heading, &fields(version, day));
    let pr_lines =
        prs.iter().map(|pr| format!("- {} (#{})", pr.title, pr.number)).collect::<Vec<_>>().join("\n");
    let version_heading = heading_regex(&cl.heading)?;
    let unreleased = format!("{}\n", cl.unreleased);
    let (prefix, mut body, tail) =
        if let Some(start) = text.find(&unreleased).filter(|_| !cl.unreleased.is_empty()) {
            let body_start = start + unreleased.len();
            let end = version_heading.find_at(text, body_start).map_or(text.len(), |m| m.start());
            (
                format!("{}\n", &text[..body_start]),
                text[body_start..end].trim_matches('\n').to_owned(),
                &text[end..],
            )
        } else {
            let start = version_heading.find(text).map_or(text.len(), |m| m.start());
            let mut prefix = text[..start].to_owned();
            if !prefix.is_empty() && !prefix.ends_with("\n\n") {
                prefix = format!("{}\n\n", prefix.trim_end_matches('\n'));
            }
            (prefix, String::new(), &text[start..])
        };
    if body.is_empty() {
        let lines = if pr_lines.is_empty() { "- Maintenance release." } else { &pr_lines };
        body = format!("{}\n{lines}", cl.changes_heading);
    } else if !pr_lines.is_empty() {
        body.push_str(&format!("\n\n{}\n{pr_lines}", cl.pr_heading));
    }
    Ok(format!("{prefix}{heading}\n\n{body}\n\n{}", tail.trim_start_matches('\n')))
}

pub fn changelog_section(text: &str, cl: &Changelog, version: &str) -> Result<String> {
    let regex = heading_regex(&cl.heading)?;
    for cap in regex.captures_iter(text) {
        if &cap[1] == version {
            let start = cap.get(0).context("Missing heading")?.end();
            let end = regex.find_at(text, start).map_or(text.len(), |m| m.start());
            return Ok(format!("{}\n", text[start..end].trim_matches('\n')));
        }
    }
    bail!("No CHANGELOG section for {version}");
}

pub fn tag_mismatches(cfg: &Config, root: &Path, tag: &str) -> Result<Vec<String>> {
    let Some(version) = tag.strip_prefix(&cfg.tag_prefix).filter(|version| version_key(version).is_ok())
    else {
        return Ok(vec![format!("{tag:?} is not a release tag ({}MAJOR.MINOR.PATCH)", cfg.tag_prefix)]);
    };
    let mut problems = field_mismatches(cfg, root, version)?;
    let text = read_text(&root.join(&cfg.changelog.path))?;
    if !changelog_section(&text, &cfg.changelog, version).is_ok_and(|s| !s.trim().is_empty()) {
        problems.push(format!("{} has no section for {version}", cfg.changelog.path));
    }
    Ok(problems)
}
