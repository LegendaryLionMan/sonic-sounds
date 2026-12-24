use super::{finding, wildcard};
use crate::repo::*;
use anyhow::Result;
use regex::Regex;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const SECRET_NAMES: &[&str] = &[
    ".env",
    "id_rsa",
    "id_ed25519",
    "credentials.json",
    "secrets.json",
    "secrets.yaml",
    "secrets.yml",
    ".pypirc",
    ".npmrc",
    "token.json",
];
const SECRET_GLOBS: &[&str] = &[
    ".env.*",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "*.jks",
    "*.kdbx",
    "id_rsa.*",
    "id_ed25519.*",
    "credentials.*.json",
    "*service-account*.json",
];
const EXAMPLES: &[&str] = &[".env.example", ".env.sample", ".env.template"];
const TEXT_SKIP: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "ico", "bmp", "mp3", "wav", "flac", "ogg", "mp4", "mov", "webm",
    "db", "db-wal", "db-shm", "sqlite", "sqlite3", "pyc", "pyo", "woff", "woff2", "ttf", "otf", "eot", "bin",
    "elf", "uf2", "zip", "gz", "tar", "pdf", "exe", "dll", "wasm",
];
const PLACEHOLDER_USERS: &[&str] = &[
    "<user>",
    "<username>",
    "user",
    "username",
    "yourname",
    "your-user",
    "alice",
    "bob",
    "runner",
    "vscode",
    "codespace",
    "developer",
    "...",
];

pub const REQUIRED_IGNORES: &[(&str, &str)] = &[
    (".env", ".env"),
    (".env.*", ".env.local"),
    ("*.pem", "cert.pem"),
    ("*.key", "private.key"),
    ("*.p12", "keystore.p12"),
    ("*.pfx", "cert.pfx"),
    ("credentials*.json", "credentials.json"),
    ("*service-account*.json", "gcp-service-account.json"),
    ("secrets.json", "secrets.json"),
    (".pypirc", ".pypirc"),
    (".npmrc", ".npmrc"),
    ("id_rsa", "id_rsa"),
    ("id_ed25519", "id_ed25519"),
];
pub const RUNTIME_IGNORES: &[(&str, &str)] = &[
    (".tmp/", ".tmp/scratch.txt"),
    ("*.log", "app.log"),
    ("dist/", "dist/bundle.html"),
    ("*.db", "local.db"),
    ("*.sqlite", "local.sqlite"),
    ("*.sqlite3", "local.sqlite3"),
    (".meta/", ".meta/cache.json"),
    ("node_modules/", "node_modules/pkg/index.js"),
    ("/target/", "target/debug/bin"),
];

fn name(rel: &str) -> String {
    rel.rsplit('/').next().unwrap_or(rel).to_lowercase()
}

fn forbidden(rel: &str) -> bool {
    let name = name(rel);
    !EXAMPLES.contains(&name.as_str())
        && (SECRET_NAMES.contains(&name.as_str()) || SECRET_GLOBS.iter().any(|pat| wildcard(pat, &name)))
}

fn placeholder(value: &str) -> bool {
    let low = value.trim().to_lowercase();
    [
        "changeme",
        "change-me",
        "placeholder",
        "example",
        "your-token",
        "your_token",
        "your-api-key",
        "your_api_key",
        "dummy",
        "redacted",
    ]
    .contains(&low.as_str())
        || ["<", "${", "{{", "demo", "test", "example", "fake", "sample"]
            .iter()
            .any(|prefix| low.starts_with(prefix))
        || low.starts_with('$') && low[1..].chars().all(|c| c.is_alphanumeric() || c == '_')
        || low.chars().collect::<std::collections::BTreeSet<_>>().len() <= 2
}

fn source_scanner(rel: &str) -> bool {
    rel == "crates/tools/src/security/mod.rs" || rel == "crates/tools/src/security/scanners.rs"
}

pub fn audit(root: &Path, offline: bool, findings: &mut Vec<Value>) -> Result<()> {
    let content = [
        (
            "api_key_or_token",
            Regex::new(
                r"\b(?:sk-[A-Za-z0-9_-]{20,}|gh[pousr]_[A-Za-z0-9_]{20,}|github_pat_[A-Za-z0-9_]{20,}|AIzaSy[A-Za-z0-9_-]{20,}|xai-[A-Za-z0-9_-]{20,}|(?:AKIA|ASIA)[A-Z0-9]{16})\b",
            )?,
        ),
        ("private_key_block", Regex::new(r"-----BEGIN (?:RSA |EC |OPENSSH |DSA |PGP )?PRIVATE KEY-----")?),
        (
            "credentialed_db_uri",
            Regex::new(r#"(?:postgres|postgresql|mongodb|redis|mysql)://[^"'\s]+:[^@\s]+@"#)?,
        ),
    ];
    let paths = [
        (
            "hardcoded_windows_user_path",
            Regex::new(r#"(?i)[A-Za-z]:(?:\\{1,2}|/)Users(?:\\{1,2}|/)([^\\/\s"'\x60<>)\]]+)"#)?,
        ),
        ("hardcoded_macos_user_path", Regex::new(r#"/Users/([^/\s"'\x60<>)\]]+)"#)?),
        ("hardcoded_linux_user_path", Regex::new(r#"/home/([^/\s"'\x60<>)\]]+)"#)?),
    ];
    let assignment = Regex::new(
        r#"(?i)\b(?:RELEASE_TOKEN|GH_TOKEN|GITHUB_TOKEN|API_KEY|SECRET_KEY|AWS_SECRET_ACCESS_KEY|MINIMAX_API_KEY|PASSWORD|PASSWD|PRIVATE_KEY)\b["']?\s*(?::[A-Za-z0-9_&<' >,:\[\]]+=|[:=])\s*(?:"([^"\r\n]{10,})"|'([^'\r\n]{10,})')"#,
    )?;
    let uri = Regex::new(r#"https?://[A-Za-z0-9._-]+:[^@\s"'<>]{4,}@[A-Za-z0-9._-]+"#)?;
    let tracked = repository_files(root, false).into_iter().collect::<std::collections::BTreeSet<_>>();
    for path in repository_files(root, true) {
        let rel = rel(root, &path);
        if rel.split('/').any(|p| SKIP.contains(&p)) {
            continue;
        }
        let is_tracked = tracked.contains(&path);
        if is_tracked && forbidden(&rel) {
            findings.push(finding(
                "credentials.forbidden_file",
                "critical",
                &rel,
                None,
                "Tracked credential or key file must never be committed.",
                "Untrack the file, rotate its credentials and add it to .gitignore.",
            ));
        }
        if source_scanner(&rel)
            || path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| TEXT_SKIP.contains(&e.to_lowercase().as_str()))
        {
            continue;
        }
        let bytes = fs::read(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        for (i, line) in text.lines().enumerate() {
            let n = Some(i + 1);
            for (rule, pattern) in &content {
                if pattern.is_match(line) {
                    findings.push(finding(
                        &format!("audit.{rule}"),
                        "critical",
                        &rel,
                        n,
                        "Credential or private key detected (matched value redacted).",
                        "Remove and rotate the exposed credential.",
                    ));
                }
            }
            for (rule, pattern) in &paths {
                if pattern.captures_iter(line).any(|captures| {
                    let start = captures.get(0).unwrap().start();
                    if !rule.contains("windows")
                        && line[..start].chars().next_back().is_some_and(|c| {
                            c.is_ascii_alphanumeric()
                                || c == '_'
                                || (*rule == "hardcoded_macos_user_path" && c == ':')
                        })
                    {
                        return false;
                    }
                    let user = captures[1].trim_matches(&['.', ',', ';', ':'][..]).to_lowercase();
                    !PLACEHOLDER_USERS.contains(&user.as_str())
                }) {
                    findings.push(finding(
                        &format!("audit.{rule}"),
                        "high",
                        &rel,
                        n,
                        "Hardcoded personal home directory (matched value redacted).",
                        "Resolve the path from the environment, project root or temporary directory.",
                    ));
                }
            }
            if !is_tracked || rel.split('/').any(|part| matches!(part, "tests")) {
                continue;
            }
            if uri.is_match(line) {
                findings.push(finding(
                    "credentials.http_basic_auth_uri",
                    "critical",
                    &rel,
                    n,
                    "URL contains embedded credentials (redacted).",
                    "Use a runtime secret store.",
                ));
            }
            if assignment
                .captures_iter(line)
                .any(|m| !placeholder(m.get(1).or_else(|| m.get(2)).unwrap().as_str()))
            {
                findings.push(finding(
                    "credentials.hardcoded_assignment",
                    "critical",
                    &rel,
                    n,
                    "Potential credential assignment detected (redacted).",
                    "Load credentials from environment or secret store.",
                ));
            }
        }
    }
    if !offline
        && let Ok(output) = Command::new("gitleaks")
            .current_dir(root)
            .args([
                "detect",
                "--source",
                ".",
                "--no-git",
                "--redact",
                "--report-format",
                "json",
                "--report-path",
                "-",
            ])
            .output()
        && let Ok(leaks) = serde_json::from_slice::<Vec<Value>>(&output.stdout)
    {
        for leak in leaks {
            findings.push(finding(
                "credentials.gitleaks",
                "critical",
                as_str(&leak, "File"),
                leak["StartLine"].as_u64().map(|n| n as usize),
                "Potential credential detected (redacted).",
                "Remove and rotate the exposed credential.",
            ));
        }
    }
    Ok(())
}

fn ignored_without_git(text: &str, sample: &str) -> bool {
    let mut matched = false;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let negated = line.starts_with('!');
        let pattern = line.trim_start_matches('!').trim_start_matches('/').trim_end_matches('/');
        if sample.split('/').any(|part| wildcard(pattern, part))
            || wildcard(pattern, sample)
            || sample.starts_with(&format!("{pattern}/"))
        {
            matched = !negated;
        }
    }
    matched
}

pub fn gitignore(root: &Path, findings: &mut Vec<Value>) -> Result<Value> {
    let mut summary = json!({"exists":root.join(".gitignore").is_file(),"missing_secret_patterns":[],
        "missing_runtime_patterns":[],"tracked_ignored_files":[]});
    if summary["exists"] != true {
        findings.push(finding(
            "gitignore.missing_file",
            "high",
            ".gitignore",
            None,
            "Missing repository .gitignore.",
            "Add a root .gitignore.",
        ));
        return Ok(summary);
    }
    let text = fs::read_to_string(root.join(".gitignore"))?;
    for (rules, kind, severity) in
        [(REQUIRED_IGNORES, "secret", "high"), (RUNTIME_IGNORES, "runtime", "medium")]
    {
        for (pattern, sample) in rules {
            let ignored = if root.join(".git").exists() {
                git(root, &["check-ignore", "--no-index", "-q", sample])?.status.success()
            } else {
                ignored_without_git(&text, sample)
            };
            if !ignored {
                summary[format!("missing_{kind}_patterns")].as_array_mut().unwrap().push(json!(pattern));
                findings.push(finding(
                    &format!("gitignore.missing_{kind}_pattern"),
                    severity,
                    ".gitignore",
                    None,
                    &format!("Missing {kind} ignore pattern {pattern}."),
                    &format!("Add {pattern} to .gitignore."),
                ));
            }
        }
    }
    for path in git_paths(root, &["ls-files", "-z", "-i", "-c", "--exclude-standard"]).unwrap_or_default() {
        let rel = rel(root, &path);
        summary["tracked_ignored_files"].as_array_mut().unwrap().push(json!(rel));
        findings.push(finding(
            "gitignore.tracked_ignored_file",
            if forbidden(&rel) { "critical" } else { "high" },
            &rel,
            None,
            "Tracked file matches an ignore rule.",
            "Untrack the file or explicitly unignore intentional inputs.",
        ));
    }
    for path in git_paths(root, &["ls-files", "-z", "--others", "--exclude-standard"]).unwrap_or_default() {
        let rel = rel(root, &path);
        if forbidden(&rel)
            || ["*.sqlite", "*.sqlite3", "*.bak", "*.orig", "*.swp"].iter().any(|p| wildcard(p, &name(&rel)))
        {
            findings.push(finding(
                "gitignore.unignored_local_artifact",
                "medium",
                &rel,
                None,
                "Untracked sensitive or local artifact is not ignored.",
                "Remove the artifact or add a matching ignore rule.",
            ));
        }
    }
    Ok(summary)
}

pub fn static_checks(root: &Path, findings: &mut Vec<Value>) -> Result<()> {
    let patterns = [
        (
            "static.js.document_write",
            "medium",
            Regex::new(r"\bdocument\.write\s*\(")?,
            "Unsafe DOM injection. Use textContent or DOM nodes.",
        ),
        (
            "static.js.template_innerhtml",
            "medium",
            Regex::new(r#"\.innerHTML\s*[+]?=\s*[^"'\x60\n;]*\x60[^\x60]*\$\{"#)?,
            "Review template interpolations for HTML escaping.",
        ),
        (
            "static.rust.zero_bind",
            "high",
            Regex::new(
                r#"(?i)\bbind\s*\(\s*\(?\s*(?:"0\.0\.0\.0(?::[^"]*)?"|"\[::\](?::[^"]*)?"|(?:Ipv4Addr|Ipv6Addr)::UNSPECIFIED|\[0\s*,\s*0\s*,\s*0\s*,\s*0\])"#,
            )?,
            "Bind local server to the loopback interface.",
        ),
    ];
    for path in walk(&root.join("site")).into_iter().chain(walk(&root.join("crates"))) {
        let rel = rel(root, &path);
        if source_scanner(&rel) {
            continue;
        }
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(extension, "rs" | "js") {
            continue;
        }
        let text = fs::read_to_string(&path)?;
        for (i, line) in text.lines().enumerate() {
            for (rule, severity, pattern, message) in &patterns {
                if rule.starts_with(&format!("static.{extension}.")) && pattern.is_match(line)
                    || extension == "rs" && rule.starts_with("static.rust.") && pattern.is_match(line)
                {
                    findings.push(finding(
                        rule,
                        severity,
                        &rel,
                        Some(i + 1),
                        message,
                        "Review and replace the unsafe pattern.",
                    ));
                }
            }
        }
    }
    let permissions = Regex::new(r"(?m)^permissions\s*:")?;
    let untrusted = Regex::new(
        r"\$\{\{\s*(?:github\.event\.(?:issue|pull_request|comment|discussion|head_commit)\.(?:title|body|message|name)|github\.head_ref)\s*\}\}",
    )?;
    for path in workflows(root) {
        let rel = rel(root, &path);
        let text = fs::read_to_string(path)?;
        if !permissions.is_match(&text) {
            findings.push(finding(
                "workflows.missing_permissions",
                "medium",
                &rel,
                None,
                "Workflow lacks top-level permissions.",
                "Set least privilege explicitly.",
            ));
        }
        if text.contains("pull_request_target:") && text.contains("github.event.pull_request.head.sha") {
            findings.push(finding(
                "workflows.pwn_request",
                "critical",
                &rel,
                None,
                "Privileged PR trigger checks out untrusted head.",
                "Use pull_request or trusted code.",
            ));
        }
        let mut run_indent = None;
        for (i, line) in text.lines().enumerate() {
            let indent = line.len() - line.trim_start().len();
            if run_indent.is_some_and(|n| indent <= n) && !line.trim().is_empty() {
                run_indent = None;
            }
            let run = line.trim_start().trim_start_matches("- ").starts_with("run:");
            if run {
                run_indent = Some(indent);
            }
            if (run || run_indent.is_some()) && untrusted.is_match(line) {
                findings.push(finding(
                    "workflows.script_injection",
                    "high",
                    &rel,
                    Some(i + 1),
                    "Untrusted event expression interpolated in shell code.",
                    "Pass event data through an environment variable.",
                ));
            }
        }
    }
    Ok(())
}

pub fn online(root: &Path, findings: &mut Vec<Value>) -> Result<()> {
    let output = Command::new("cargo").current_dir(root).args(["audit", "--file", LOCK, "--json"]).output();
    let data = output.as_ref().ok().and_then(|out| serde_json::from_slice::<Value>(&out.stdout).ok());
    if let Some(data) = data
        && let Some(vulnerabilities) = data["vulnerabilities"]["list"].as_array()
    {
        for item in vulnerabilities {
            let id = as_str(&item["advisory"], "id");
            let pkg = as_str(&item["package"], "name");
            findings.push(finding(
                "deps.cargo_audit",
                "high",
                LOCK,
                None,
                &format!("Crate {pkg} has a RustSec advisory ({id})."),
                "Upgrade to a fixed version according to RustSec.",
            ));
        }
        if let Some(warnings) = data["warnings"].as_object() {
            for (kind, entries) in warnings {
                for item in entries.as_array().into_iter().flatten() {
                    let pkg = as_str(&item["package"], "name");
                    let id = as_str(&item["advisory"], "id");
                    findings.push(finding(
                        "deps.cargo_audit_warning",
                        if kind == "unsound" { "high" } else { "medium" },
                        LOCK,
                        None,
                        &format!("Crate {pkg} has a RustSec {kind} warning ({id})."),
                        "Review the RustSec notice and upgrade or replace the affected crate.",
                    ));
                }
            }
        }
        if vulnerabilities.is_empty() && output.is_ok_and(|out| !out.status.success()) {
            findings.push(finding(
                "deps.audit_failed",
                "critical",
                LOCK,
                None,
                "Cargo audit did not complete successfully.",
                "Fix the cargo-audit installation or advisory database connection.",
            ));
        }
    } else {
        findings.push(finding(
            "deps.audit_failed",
            "critical",
            LOCK,
            None,
            "Cargo lockfile vulnerability audit unavailable.",
            "Install cargo-audit and verify advisory database access.",
        ));
    }
    // Findings are data. Only an execution error should cause a non-zero exit.
    let output = Command::new("zizmor")
        .current_dir(root)
        .args(["--no-exit-codes", "--format", "json", ".github/workflows"])
        .output();
    let report = output.as_ref().ok().filter(|o| o.status.success()).map(|o| o.stdout.as_slice());
    workflow_report(report, findings);
    Ok(())
}

fn workflow_report(report: Option<&[u8]>, findings: &mut Vec<Value>) {
    let items = report.and_then(|bytes| serde_json::from_slice::<Vec<Value>>(bytes).ok());
    let Some(items) = items.filter(|items| items.iter().all(|v| !as_str(v, "ident").is_empty())) else {
        findings.push(finding(
            "workflows.zizmor_failed",
            "critical",
            ".github/workflows",
            None,
            "Workflow scanner unavailable, failed or returned an invalid report.",
            "Check the zizmor installation and scan inputs.",
        ));
        return;
    };
    for item in items {
        let ident = as_str(&item, "ident");
        let severity = as_str(&item["determinations"], "severity").to_lowercase();
        let severity = match (ident, severity.as_str()) {
            (_, "critical" | "high") => severity.as_str(),
            ("template-injection" | "dangerous-triggers" | "impostor-commit" | "github-env", _) => "high",
            ("unpinned-uses" | "artipacked" | "excessive-permissions" | "cache-poisoning", _) => "medium",
            (_, "low") => "low",
            _ => "medium",
        };
        // Never copy source snippets or annotations into the public security report.
        let primary = item["locations"]
            .as_array()
            .and_then(|locations| locations.iter().find(|l| l["symbolic"]["kind"] == "Primary"));
        let path = primary
            .and_then(|l| l.pointer("/symbolic/key/Local/verbatim_path")?.as_str())
            .unwrap_or(".github/workflows")
            .replace('\\', "/");
        let line = primary
            .and_then(|l| l.pointer("/concrete/location/start_point/row")?.as_u64())
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| n.checked_add(1));
        findings.push(finding(
            &format!("workflows.zizmor.{ident}"),
            severity,
            &path,
            line,
            "Workflow hardening finding.",
            "Review zizmor's recommendation.",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_failure_is_critical_and_distinct_from_a_clean_scan() {
        for report in [None, Some(b"invalid".as_slice()), Some(b"[{}]".as_slice())] {
            let mut rows = vec![];
            workflow_report(report, &mut rows);
            assert_eq!(rows[0]["rule"], "workflows.zizmor_failed");
            assert_eq!(rows[0]["severity"], "critical");
        }
        let mut rows = vec![];
        workflow_report(Some(b"[]"), &mut rows);
        assert!(rows.is_empty());
    }

    #[test]
    fn workflow_findings_keep_severity_and_primary_location_without_source() {
        let report = json!([{
            "ident": "artipacked", "determinations": {"severity":"High"},
            "locations":[{"symbolic":{"kind":"Related"}}, {
                "symbolic":{"kind":"Primary","key":{"Local":{"verbatim_path":".github/workflows\\test.yml"}}},
                "concrete":{"location":{"start_point":{"row":11}}, "feature":"PRIVATE_SAMPLE"}
            }]
        }]);
        let mut rows = vec![];
        workflow_report(Some(report.to_string().as_bytes()), &mut rows);
        assert_eq!(rows[0]["severity"], "high");
        assert_eq!(rows[0]["path"], ".github/workflows/test.yml");
        assert_eq!(rows[0]["line"], 12);
        assert!(!rows[0].to_string().contains("PRIVATE_SAMPLE"));
    }
}
