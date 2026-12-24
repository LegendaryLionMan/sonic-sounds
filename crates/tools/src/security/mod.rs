//! Secrets, ignored files, unsafe patterns, advisories and the CycloneDX inventory.
//! Adapted from the WebApp Boilerplate 2.0.0. Findings never show the matched text.

mod sbom;
mod scanners;

use crate::repo::{as_str, default_root, read_json, write};
use anyhow::Result;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use time::{Date, OffsetDateTime, macros::format_description};

const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];

#[derive(clap::Args)]
pub struct Args {
    #[arg(long, default_value_os_t = default_root())]
    root: PathBuf,
    #[arg(long, default_value = "high", value_parser = SEVERITIES)]
    fail_on: String,
    #[arg(long)]
    offline: bool,
    #[arg(long)]
    out: Option<PathBuf>,
    #[arg(long)]
    json_out: Option<PathBuf>,
    #[arg(long)]
    sbom_out: Option<PathBuf>,
    #[arg(long)]
    release_version: Option<String>,
    #[arg(long)]
    commit: Option<String>,
    #[arg(long)]
    validate_sbom: bool,
}

fn finding(
    rule: &str,
    severity: &str,
    path: &str,
    line: Option<usize>,
    message: &str,
    remediation: &str,
) -> Value {
    let location = line.map_or_else(|| path.to_string(), |line| format!("{path}:{line}"));
    json!({"id":format!("{rule}:{location}"),"rule":rule,"severity":severity,"path":path,"line":line,"message":message,"remediation":remediation})
}

fn severity_rank(severity: &str) -> usize {
    SEVERITIES.iter().position(|v| *v == severity).unwrap_or(2)
}

fn wildcard(pattern: &str, text: &str) -> bool {
    let mut expression = String::from("^");
    for ch in pattern.chars() {
        match ch {
            '*' => expression.push_str(".*"),
            '?' => expression.push('.'),
            _ => expression.push_str(&regex::escape(&ch.to_string())),
        }
    }
    expression.push('$');
    regex::Regex::new(&expression).is_ok_and(|r| r.is_match(text))
}

fn waivers(root: &Path, today: Date, findings: &mut Vec<Value>) -> Vec<Value> {
    let path = ".security-ignore.json";
    if !root.join(path).exists() {
        return vec![];
    }
    let mut active = Vec::new();
    let mut reject = |rule: &str, message: &str| {
        findings.push(finding(
            rule,
            "high",
            path,
            None,
            message,
            "Provide a valid, scoped waiver with reason and expiration date (YYYY-MM-DD).",
        ))
    };
    let Ok(data) = read_json(&root.join(path)) else {
        reject("waiver.invalid_json", "Invalid waiver JSON.");
        return active;
    };
    let Some(entries) = data.as_array() else {
        reject("waiver.invalid_shape", "Waivers must be a JSON array.");
        return active;
    };
    for (index, entry) in entries.iter().enumerate() {
        let label = format!("Waiver #{}", index + 1);
        if as_str(entry, "reason").trim().is_empty()
            || as_str(entry, "expires_at").is_empty()
            || !["id", "rule", "path"].iter().any(|key| !as_str(entry, key).is_empty())
        {
            reject(
                "waiver.missing_fields",
                &format!("{label} must specify reason, expiration, and a selector."),
            );
            continue;
        }
        let Ok(expiration) =
            Date::parse(as_str(entry, "expires_at"), format_description!("[year]-[month]-[day]"))
        else {
            reject("waiver.bad_date", &format!("{label} has an invalid expiration date."));
            continue;
        };
        if expiration < today {
            reject("expired_security_waiver", &format!("{label} expired on {expiration}."));
            continue;
        }
        active.push(entry.clone());
    }
    active
}

fn matches_waiver(f: &Value, waiver: &Value) -> bool {
    let rule = as_str(f, "rule");
    !rule.starts_with("waiver.")
        && !rule.starts_with("expired_")
        && !rule.starts_with("audit.")
        && rule != "deps.audit_failed"
        && rule != "workflows.zizmor_failed"
        && ["id", "rule"]
            .iter()
            .all(|key| as_str(waiver, key).is_empty() || as_str(waiver, key) == as_str(f, key))
        && (as_str(waiver, "path").is_empty() || wildcard(as_str(waiver, "path"), as_str(f, "path")))
}

fn blocks(finding: &Value, fail_on: &str) -> bool {
    as_str(finding, "rule").starts_with("audit.")
        || severity_rank(as_str(finding, "severity")) <= severity_rank(fail_on)
}

fn run_gate(root: &Path, fail_on: &str, offline: bool, today: Date) -> Result<Value> {
    let mut findings = Vec::new();
    scanners::audit(root, offline, &mut findings)?;
    let gitignore = scanners::gitignore(root, &mut findings)?;
    scanners::static_checks(root, &mut findings)?;
    if !offline {
        scanners::online(root, &mut findings)?;
    }
    let active_waivers = waivers(root, today, &mut findings);
    let mut active = Vec::new();
    let mut waived = Vec::new();
    for mut item in findings {
        if let Some(waiver) = active_waivers.iter().find(|w| matches_waiver(&item, w)) {
            item["waiver_reason"] = waiver["reason"].clone();
            item["expires_at"] = waiver["expires_at"].clone();
            waived.push(item);
        } else {
            active.push(item);
        }
    }
    active.sort_by_key(|f| severity_rank(as_str(f, "severity")));
    let counts = Value::Object(
        SEVERITIES
            .iter()
            .map(|s| (s.to_string(), json!(active.iter().filter(|f| as_str(f, "severity") == *s).count())))
            .collect(),
    );
    let blocking = active.iter().filter(|f| blocks(f, fail_on)).count();
    Ok(json!({"fail_on":fail_on,"offline":offline,"passed":blocking==0,"counts":counts,
        "blocking_count":blocking,"waived_count":waived.len(),"gitignore":gitignore,"findings":active,"waived":waived}))
}

fn markdown(report: &Value) -> String {
    let status = if report["passed"] == true { "PASSED" } else { "FAILED" };
    let mode = if report["offline"] == true { "offline" } else { "online" };
    let mut text = format!(
        "# Security Gate Report ({status})\n\n- Fail threshold: `{}+` | Mode: `{mode}`\n",
        as_str(report, "fail_on")
    );
    for severity in SEVERITIES {
        text.push_str(&format!("- {severity}: {}\n", report["counts"][severity]));
    }
    let gitignore = &report["gitignore"];
    text.push_str(&format!(
        "- Waived: {}\n- Gitignore exists: {}\n",
        report["waived_count"], gitignore["exists"]
    ));
    for name in ["missing_secret_patterns", "missing_runtime_patterns", "tracked_ignored_files"] {
        text.push_str(&format!("- {name}: {}\n", gitignore[name]));
    }
    text.push_str("\n## Findings\n\n| Severity | Rule | Location | Message | Remediation |\n| --- | --- | --- | --- | --- |\n");
    for item in report["findings"].as_array().into_iter().flatten() {
        let line = item["line"].as_u64().map(|n| format!(":{n}")).unwrap_or_default();
        text.push_str(&format!(
            "| **{}** | `{}` | `{}{}` | {} | {} |\n",
            as_str(item, "severity").to_uppercase(),
            as_str(item, "rule"),
            as_str(item, "path"),
            line,
            as_str(item, "message").replace('|', "/"),
            as_str(item, "remediation").replace('|', "/")
        ));
    }
    if report["waived_count"].as_u64().unwrap_or(0) > 0 {
        text.push_str("\n## Waived findings\n\n");
        for item in report["waived"].as_array().into_iter().flatten() {
            text.push_str(&format!(
                "- `{}` (expires `{}`): {}\n",
                as_str(item, "id"),
                as_str(item, "expires_at"),
                as_str(item, "waiver_reason")
            ));
        }
    }
    text
}

/// Whether nothing blocks.
pub fn execute(args: Args) -> Result<bool> {
    let root = args.root.canonicalize()?;
    let report = run_gate(&root, &args.fail_on, args.offline, OffsetDateTime::now_utc().date())?;
    if let Some(path) = args.out {
        write(&path, &markdown(&report))?;
    }
    if let Some(path) = args.json_out {
        write(&path, &(serde_json::to_string_pretty(&report)? + "\n"))?;
    }
    if args.validate_sbom || args.sbom_out.is_some() {
        let bom = sbom::generate(&root, args.release_version.as_deref(), args.commit.as_deref())?;
        sbom::validate(&bom, args.release_version.as_deref())?;
        if let Some(path) = args.sbom_out {
            write(&path, &(serde_json::to_string_pretty(&bom)? + "\n"))?;
        }
    }
    let passed = report["passed"] == true;
    println!(
        "SECURITY GATE {}: critical={} high={} medium={} low={} waived={}",
        if passed { "PASSED" } else { "FAILED" },
        report["counts"]["critical"],
        report["counts"]["high"],
        report["counts"]["medium"],
        report["counts"]["low"],
        report["waived_count"]
    );
    for item in report["findings"].as_array().into_iter().flatten() {
        if blocks(item, &args.fail_on) {
            let line = item["line"].as_u64().map(|n| format!(":{n}")).unwrap_or_default();
            println!(
                "  [{}] {} ({}{})",
                as_str(item, "severity").to_uppercase(),
                as_str(item, "rule"),
                as_str(item, "path"),
                line
            );
        }
    }
    Ok(passed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};
    use time::macros::date;

    fn seed() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let patterns = scanners::REQUIRED_IGNORES
            .iter()
            .chain(scanners::RUNTIME_IGNORES)
            .map(|(pat, _)| *pat)
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(dir.path().join(".gitignore"), patterns + "\n").unwrap();
        fs::create_dir(dir.path().join("crates")).unwrap();
        dir
    }

    fn gate(dir: &Path) -> Value {
        run_gate(&dir.canonicalize().unwrap(), "high", true, date!(2026 - 12 - 01)).unwrap()
    }

    fn rule(report: &Value, rule: &str) -> bool {
        report["findings"].as_array().unwrap().iter().any(|f| f["rule"] == rule)
    }

    #[test]
    fn real_repo_passes_offline() {
        let report = gate(&default_root());
        assert_eq!(report["passed"], true, "{}", markdown(&report));
    }

    #[test]
    fn scans_credentials_without_exposing_matched_value() {
        let dir = seed();
        fs::write(dir.path().join(".env.production"), "PORT=8000").unwrap();
        let secret = format!("ghp_{}", "AbCd1234".repeat(4));
        fs::write(dir.path().join("crates/cfg.rs"), format!("const API_KEY: &str = \"{secret}\";\n"))
            .unwrap();
        let report = gate(dir.path());
        assert!(rule(&report, "credentials.forbidden_file"));
        assert!(rule(&report, "credentials.hardcoded_assignment"));
        assert!(rule(&report, "audit.api_key_or_token"));
        assert!(!report.to_string().contains(&secret));
        assert!(!markdown(&report).contains(&secret));
        assert_eq!(report["passed"], false);
    }

    #[test]
    fn detects_missing_and_tracked_ignore_rules() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            assert!(Command::new("git").current_dir(dir.path()).args(args).status().unwrap().success())
        };
        git(&["init", "-q"]);
        fs::write(dir.path().join(".gitignore"), "*.log\n").unwrap();
        fs::write(dir.path().join("app.log"), "tracked despite gitignore").unwrap();
        git(&["add", "-f", ".gitignore", "app.log"]);
        let report = gate(dir.path());
        assert!(rule(&report, "gitignore.missing_secret_pattern"));
        assert!(rule(&report, "gitignore.tracked_ignored_file"));
        assert_eq!(report["passed"], false);
    }

    #[test]
    fn waiver_has_expiration_and_scope() {
        let dir = seed();
        fs::write(dir.path().join("crates/bad.rs"), "let sock = TcpListener::bind(\"0.0.0.0:80\");").unwrap();
        fs::write(
            dir.path().join(".security-ignore.json"),
            json!([{"rule":"static.rust.zero_bind","path":"crates/*.rs",
            "reason":"test","expires_at":"2026-12-31"}])
            .to_string(),
        )
        .unwrap();
        let active = gate(dir.path());
        assert_eq!(active["passed"], true);
        assert_eq!(active["waived_count"], 1);
        let expired =
            run_gate(&dir.path().canonicalize().unwrap(), "high", true, date!(2027 - 01 - 05)).unwrap();
        assert_eq!(expired["passed"], false);
        assert!(rule(&expired, "expired_security_waiver"));
    }

    #[test]
    fn sbom_includes_locked_crates_and_actions_with_version_validation() {
        let root = default_root().canonicalize().unwrap();
        let bom = sbom::generate(&root, Some("v9.8.7"), None).unwrap();
        assert_eq!(bom["bomFormat"], "CycloneDX");
        assert_eq!(bom["specVersion"], "1.5");
        assert_eq!(bom["metadata"]["component"]["version"], "9.8.7");
        if root.join(".git").exists() {
            assert!(
                bom["metadata"]["component"]["properties"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["name"] == "sonic:commit_sha")
            );
        }
        assert!(sbom::validate(&bom, Some("v9.8.7")).is_ok());
        assert!(sbom::validate(&bom, Some("v9.8.8")).is_err());
        let components = bom["components"].as_array().unwrap();
        assert!(components.iter().any(|p| p["name"] == "serde_json" && p["scope"] == "required"));
        assert!(components.iter().any(|p| p["name"] == "actions/checkout" && p["scope"] == "excluded"));
    }
}
