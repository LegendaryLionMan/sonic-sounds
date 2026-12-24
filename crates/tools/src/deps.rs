//! Versions, licences and age of the crates and GitHub actions in use.
//! Adapted from the WebApp Boilerplate 2.0.0.

use crate::repo::*;
use anyhow::{Context, Result, bail};
use regex::Regex;
use semver::{Version, VersionReq};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use time::{Date, OffsetDateTime, macros::format_description};

#[derive(clap::Args)]
pub struct Args {
    #[arg(long, default_value_os_t = default_root())]
    root: PathBuf,
    #[arg(long)]
    offline: bool,
    #[arg(long)]
    markdown: bool,
    #[arg(long)]
    json_out: Option<PathBuf>,
    #[arg(long)]
    check_policy: bool,
    #[arg(long)]
    should_open_pr: bool,
    #[arg(long)]
    apply_safe_updates: bool,
}

fn load_policy(root: &Path) -> Result<Value> {
    let mut policy = json!({"schema_version":1,"auto_pr":false,"cooldown_days":5,"schedule":"weekly",
        "disallowed_licenses":["GPL-3.0-only","AGPL-3.0-only","SSPL-1.0"],"ignore_packages":[],"update_ecosystems":["cargo"]});
    let path = root.join("tools/deps-policy.json");
    if path.exists() {
        let data = read_json(&path)?;
        for (key, value) in data.as_object().context("dependency policy must be a JSON object")? {
            policy[key] = value.clone();
        }
    }
    if !policy["auto_pr"].is_boolean()
        || policy["cooldown_days"].as_u64().is_none()
        || !["ignore_packages", "disallowed_licenses", "update_ecosystems"]
            .iter()
            .all(|key| policy[key].as_array().is_some_and(|items| items.iter().all(Value::is_string)))
    {
        bail!(
            "invalid dependency policy (boolean auto_pr, nonnegative cooldown_days, string lists required)"
        );
    }
    Ok(policy)
}

fn should_open_pr(policy: &Value, input: bool, var: bool) -> bool {
    policy["auto_pr"] == true || input || var
}

fn opt_in(policy: &Value) -> bool {
    let enabled = |name| std::env::var(name).is_ok_and(|v| v.eq_ignore_ascii_case("true"));
    should_open_pr(policy, enabled("INPUT_OPEN_PR"), enabled("VARS_DEPS_AUTO_PR"))
}

/// Every manifest of the workspace with its own dependency tables.
fn manifests(root: &Path) -> Result<Vec<(String, toml::Value)>> {
    let main = read_toml(&root.join(MANIFEST))?;
    let members = main.get("workspace").and_then(|w| w.get("members")).and_then(toml::Value::as_array);
    let mut list = Vec::new();
    for member in members.into_iter().flatten().filter_map(toml::Value::as_str) {
        let path = format!("{member}/{MANIFEST}");
        list.push((path.clone(), read_toml(&root.join(path))?));
    }
    list.insert(0, (MANIFEST.into(), main));
    Ok(list)
}

fn parse_dependencies(root: &Path) -> Result<Vec<Value>> {
    let packages = cargo_packages(root)?;
    let own = packages.iter().filter(|package| package.get("source").is_none());
    // Locked as "name", or "name version" when several versions are in use.
    let direct: Vec<&str> = own
        .filter_map(|package| package.get("dependencies")?.as_array())
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for (source, manifest) in manifests(root)? {
        let mut places = vec![&manifest];
        places.extend(manifest.get("workspace"));
        places.extend(
            manifest.get("target").and_then(toml::Value::as_table).into_iter().flat_map(|t| t.values()),
        );
        let tables = ["dependencies", "dev-dependencies", "build-dependencies"];
        let found =
            places.iter().flat_map(|place| tables.iter().filter_map(|table| place.get(*table)?.as_table()));
        for (name, dep) in found.flatten() {
            let elsewhere = |key| dep.get(key).is_some();
            if elsewhere("workspace") || elsewhere("path") {
                continue;
            }
            let package = dep.get("package").and_then(toml::Value::as_str).unwrap_or(name);
            let requirement =
                dep.as_str().or_else(|| dep.get("version").and_then(toml::Value::as_str)).unwrap_or("*");
            let locked = direct.iter().find_map(|entry| {
                if *entry == package {
                    packages.iter().find(|p| p["name"].as_str() == Some(package))?["version"].as_str()
                } else {
                    entry.strip_prefix(&format!("{package} "))?.split_whitespace().next()
                }
            });
            let version = locked.unwrap_or(requirement);
            let registry = !elsewhere("git") && !elsewhere("registry");
            if seen.insert((package.to_owned(), version.to_owned(), requirement.to_owned())) {
                result.push(
                    json!({"ecosystem":"cargo","name":package,"spec":version,"requirement":requirement,
                    "source":source,"editable":registry,"registry":registry}),
                );
            }
        }
    }
    let uses = Regex::new(r"uses:\s*([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)?)@([^\s#]+)")?;
    for path in workflows(root) {
        let source = rel(root, &path);
        for found in uses.captures_iter(&fs::read_to_string(path)?) {
            let action = &found[1];
            let reference = &found[2];
            if seen.insert((action.into(), reference.into(), source.clone())) {
                result.push(
                    json!({"ecosystem":"github-actions","name":action,"spec":reference,"source":source,
                    "editable":false,"registry":false}),
                );
            }
        }
    }
    Ok(result)
}

fn version(text: &str) -> Option<Version> {
    let text = text.trim().trim_start_matches('v');
    Version::parse(text)
        .ok()
        .or_else(|| Version::parse(&format!("{text}.0")).ok())
        .or_else(|| Version::parse(&format!("{text}.0.0")).ok())
}

fn classify(current: &str, latest: &str) -> &'static str {
    let (Some(current), Some(latest)) = (version(current), version(latest)) else {
        return "unknown";
    };
    if !latest.pre.is_empty() {
        return "prerelease";
    }
    if latest <= current {
        return "up-to-date";
    }
    if latest.major != current.major
        || latest.major == 0 && latest.minor != current.minor
        || latest.major == 0 && latest.minor == 0 && latest.patch != current.patch
    {
        return "major";
    }
    if latest.minor != current.minor {
        return "minor";
    }
    "patch"
}

fn age(timestamp: &str, today: Date) -> Option<i64> {
    let day = Date::parse(timestamp.get(..10)?, format_description!("[year]-[month]-[day]")).ok()?;
    Some((today - day).whole_days())
}

fn lookup(client: &ureq::Agent, item: &Value, today: Date) -> Value {
    let empty = json!({"latest":null,"age_days":null,"license":"","current_license":""});
    if item["registry"] != true {
        return empty;
    }
    let name = as_str(item, "name");
    let url = format!("https://crates.io/api/v1/crates/{name}");
    let Some(data) =
        client.get(&url).call().ok().and_then(|mut answer| answer.body_mut().read_json::<Value>().ok())
    else {
        return empty;
    };
    let Some(versions) = data["versions"].as_array() else {
        return empty;
    };
    let current = versions.iter().find(|v| v["num"] == item["spec"]);
    let latest = versions
        .iter()
        .filter(|v| v["yanked"] != true)
        .filter_map(|v| version(as_str(v, "num")).filter(|v| v.pre.is_empty()).map(|ver| (ver, v)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, v)| v);
    if let Some(latest) = latest {
        json!({"latest":latest["num"],"age_days":age(as_str(latest,"created_at"),today),
            "license":as_str(latest,"license"),"current_license":current.map(|v|as_str(v,"license")).unwrap_or("")})
    } else {
        empty
    }
}

fn license_ok(license: &str, policy: &Value) -> bool {
    let licenses = license.split(|c: char| c.is_whitespace() || "()".contains(c));
    !licenses.into_iter().any(|token| {
        policy["disallowed_licenses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|blocked| blocked.as_str().unwrap_or("").eq_ignore_ascii_case(token))
    })
}

fn evaluate(
    root: &Path,
    policy: &Value,
    offline: bool,
    mut fetch: impl FnMut(&Value) -> Value,
) -> Result<Value> {
    let mut rows = Vec::new();
    let mut candidates = Vec::new();
    let mut violations = Vec::new();
    for mut item in parse_dependencies(root)? {
        let data = if offline {
            json!({"latest":null,"age_days":null,"license":"","current_license":""})
        } else {
            fetch(&item)
        };
        let bump = if offline { "offline" } else { classify(as_str(&item, "spec"), as_str(&data, "latest")) };
        let current_license = as_str(&data, "current_license");
        let license = as_str(&data, "license");
        let licensed = license_ok(license, policy) && license_ok(current_license, policy);
        let cooled = data["age_days"]
            .as_i64()
            .is_some_and(|age| age >= 0 && (age as u64) >= policy["cooldown_days"].as_u64().unwrap());
        let compatible = VersionReq::parse(as_str(&item, "requirement"))
            .ok()
            .zip(version(as_str(&data, "latest")))
            .is_some_and(|(req, ver)| req.matches(&ver));
        let ignored = policy["ignore_packages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry.as_str().unwrap_or("").eq_ignore_ascii_case(as_str(&item, "name")));
        let ecosystem_enabled =
            policy["update_ecosystems"].as_array().unwrap().iter().any(|entry| entry == &item["ecosystem"]);
        let safe = !offline
            && ecosystem_enabled
            && !ignored
            && licensed
            && !license.is_empty()
            && cooled
            && compatible
            && matches!(bump, "minor" | "patch")
            && item["editable"] == true;
        item["latest"] = data["latest"].clone();
        item["bump"] = json!(bump);
        item["age_days"] = data["age_days"].clone();
        item["cooldown_ok"] = json!(cooled);
        item["license"] = json!(license);
        item["current_license"] = json!(current_license);
        item["license_ok"] = json!(licensed);
        item["ignored"] = json!(ignored);
        item["safe_update"] = json!(safe);
        if !licensed {
            violations.push(item.clone());
        }
        if safe {
            candidates.push(item.clone());
        }
        rows.push(item);
    }
    let updates =
        rows.iter().filter(|item| matches!(as_str(item, "bump"), "major" | "minor" | "patch")).count();
    Ok(json!({"offline":offline,"policy":policy,"auto_pr_enabled":opt_in(policy),
        "dependencies":rows,"updates_available":updates,"safe_candidates":candidates,"license_violations":violations}))
}

fn inventory(root: &Path) -> Result<BTreeSet<(String, String)>> {
    Ok(cargo_packages(root)?
        .iter()
        .map(|p| {
            (p["name"].as_str().unwrap_or("").to_string(), p["version"].as_str().unwrap_or("").to_string())
        })
        .collect())
}

fn apply_updates(root: &Path, report: &Value) -> Result<Vec<String>> {
    let candidates = report["safe_candidates"].as_array().context("missing safe_candidates")?;
    let allowed: BTreeMap<_, _> =
        candidates.iter().map(|p| ((as_str(p, "name"), as_str(p, "spec")), as_str(p, "latest"))).collect();
    let initial = fs::read(root.join(LOCK))?;
    for item in candidates {
        let (name, current, latest) = (as_str(item, "name"), as_str(item, "spec"), as_str(item, "latest"));
        let previous = fs::read(root.join(LOCK))?;
        let before = inventory(root)?;
        if !before.contains(&(name.to_string(), current.to_string())) {
            continue;
        }
        let output = Command::new("cargo")
            .current_dir(root)
            .args([
                "update",
                "--manifest-path",
                MANIFEST,
                "-p",
                &format!("{name}@{current}"),
                "--precise",
                latest,
            ])
            .output();
        let allowed_changes = inventory(root).is_ok_and(|after| {
            after.difference(&before).all(|(name, new)| {
                before.iter().any(|(old_name, old)| {
                    old_name == name && allowed.get(&(name.as_str(), old.as_str())) == Some(&new.as_str())
                })
            }) && before.difference(&after).all(|(name, old)| {
                allowed
                    .get(&(name.as_str(), old.as_str()))
                    .is_some_and(|latest| after.contains(&(name.clone(), latest.to_string())))
            })
        });
        if !output.is_ok_and(|out| out.status.success()) || !allowed_changes {
            // A resolver change outside the approved candidates must not bypass policy.
            fs::write(root.join(LOCK), previous)?;
            eprintln!(
                "Skipped update of {name}: resolution failed or required unapproved dependency changes."
            );
        }
    }
    if fs::read(root.join(LOCK))? == initial { Ok(vec![]) } else { Ok(vec![LOCK.into()]) }
}

fn markdown(report: &Value) -> String {
    let mut text = format!(
        "# Dependency Health Report\n\n- Automated PR mode: `{}`\n- Cooldown: {} days | Updates available: {} | Safe candidates: {}\n\n",
        report["auto_pr_enabled"],
        report["policy"]["cooldown_days"],
        report["updates_available"],
        report["safe_candidates"].as_array().map_or(0, Vec::len)
    );
    text.push_str("| Ecosystem | Package | Current | Latest | Bump | Age (d) | Current license | Latest license | Source |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for item in report["dependencies"].as_array().into_iter().flatten() {
        let clean = |key| as_str(item, key).replace('|', "/");
        text.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {}{} | {} |\n",
            clean("ecosystem"),
            clean("name"),
            clean("spec"),
            clean("latest"),
            clean("bump"),
            item["age_days"],
            clean("current_license"),
            clean("license"),
            if item["license_ok"] == false { " **BLOCKED**" } else { "" },
            clean("source")
        ));
    }
    text
}

/// Whether every licence is allowed.
pub fn execute(args: Args) -> Result<bool> {
    let root = args.root.canonicalize()?;
    let policy = load_policy(&root)?;
    if args.should_open_pr {
        println!("{}", opt_in(&policy));
        return Ok(true);
    }
    if args.check_policy && !args.markdown && args.json_out.is_none() {
        println!("Policy OK (auto_pr={}, cooldown_days={})", policy["auto_pr"], policy["cooldown_days"]);
        return Ok(true);
    }
    let client: ureq::Agent = ureq::Agent::config_builder()
        .user_agent("sonic-tools-deps/1.0")
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .into();
    let today = OffsetDateTime::now_utc().date();
    let mut report = evaluate(&root, &policy, args.offline, |item| lookup(&client, item, today))?;
    if args.apply_safe_updates && report["license_violations"].as_array().is_some_and(Vec::is_empty) {
        report["applied_files"] = json!(apply_updates(&root, &report)?);
    }
    if let Some(path) = args.json_out {
        write(&path, &(serde_json::to_string_pretty(&report)? + "\n"))?;
    }
    if args.markdown {
        print!("{}", markdown(&report));
    } else {
        println!(
            "DEPS CHECK: updates={} safe={} license_violations={} auto_pr={}",
            report["updates_available"],
            report["safe_candidates"].as_array().map_or(0, Vec::len),
            report["license_violations"].as_array().map_or(0, Vec::len),
            report["auto_pr_enabled"]
        );
    }
    Ok(report["license_violations"].as_array().is_some_and(Vec::is_empty))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_reports_cargo_versions() {
        let root = default_root().canonicalize().unwrap();
        let report =
            evaluate(&root, &load_policy(&root).unwrap(), true, |_| panic!("offline network")).unwrap();
        assert_eq!(report["offline"], true);
        assert_eq!(report["policy"]["auto_pr"], false);
        assert!(report["dependencies"].as_array().unwrap().iter().any(|d| d["name"] == "serde_json"
            && d["ecosystem"] == "cargo"
            && version(as_str(d, "spec")).is_some()));
    }

    #[test]
    fn opt_in_sources() {
        let policy = json!({"auto_pr":false});
        assert!(!should_open_pr(&policy, false, false));
        assert!(should_open_pr(&policy, true, false));
        assert!(should_open_pr(&policy, false, true));
        assert!(should_open_pr(&json!({"auto_pr":true}), false, false));
    }

    #[test]
    fn policy_checks_license_cooldown_and_semver_compatibility() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let names = ["safe", "breaking", "fresh", "unknown-age", "beta", "copyleft", "exact"];
        let mut manifest = String::from("[package]\nname = \"demo\"\nversion = \"1.0.0\"\n[dependencies]\n");
        let mut lock = String::from("[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\ndependencies = [");
        for name in names {
            let req = if name == "exact" { "=1.0.0" } else { "1" };
            manifest.push_str(&format!("{name} = \"{req}\"\n"));
            lock.push_str(&format!("\"{name}\","));
        }
        lock.push_str("]\n");
        for name in names {
            lock.push_str(&format!("[[package]]\nname = \"{name}\"\nversion = \"1.0.0\"\nsource = \"registry+https://example.com/index\"\n"));
        }
        write(&root.join(MANIFEST), &manifest).unwrap();
        write(&root.join(LOCK), &lock).unwrap();
        let policy = load_policy(root).unwrap();
        let report = evaluate(root, &policy, false, |dep| {
            let name = as_str(dep, "name");
            let latest = match name {
                "breaking" => "2.0.0",
                "beta" => "1.1.0-beta.1",
                _ => "1.1.0",
            };
            let age = match name {
                "fresh" => json!(1),
                "unknown-age" => Value::Null,
                _ => json!(10),
            };
            let license = if name == "copyleft" { "MIT OR GPL-3.0-only" } else { "MIT" };
            json!({"latest":latest,"age_days":age,"license":license,"current_license":"MIT"})
        })
        .unwrap();
        let safe = report["safe_candidates"].as_array().unwrap();
        assert_eq!(safe.len(), 1);
        assert_eq!(safe[0]["name"], "safe");
        assert_eq!(report["license_violations"][0]["name"], "copyleft");
        assert_eq!(classify("0.3.2", "0.4.0"), "major");
        assert_eq!(classify("0.3.2", "0.3.3"), "patch");
    }

    #[test]
    fn workflow_protects_human_edits() {
        let workflow = fs::read_to_string(default_root().join(".github/workflows/deps-check.yml")).unwrap();
        assert!(workflow.contains("--force-with-lease="));
        assert!(!workflow.contains("git push --force origin"));
        assert!(workflow.contains("41898282+github-actions[bot]@users.noreply.github.com"));
    }
}
