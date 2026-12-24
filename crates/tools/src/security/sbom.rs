use crate::repo::*;
use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub fn generate(root: &Path, tag: Option<&str>, commit: Option<&str>) -> Result<Value> {
    let manifest = read_toml(&root.join(MANIFEST))?;
    let name = "sonic-sounds";
    let version =
        manifest["workspace"]["package"]["version"].as_str().context("missing workspace version")?;
    let version = tag.filter(|tag| !tag.trim().is_empty()).map_or(version, |tag| tag.trim_start_matches('v'));
    let resolved = root
        .join(".git")
        .exists()
        .then(|| git(root, &["rev-parse", "HEAD"]))
        .and_then(Result::ok)
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_default();
    let commit = commit.unwrap_or(&resolved);
    if !resolved.is_empty() && commit != resolved {
        bail!("SBOM commit does not match the checked-out revision");
    }
    let mut components = Vec::new();
    for package in cargo_packages(root)? {
        let package_name = package["name"].as_str().context("missing lockfile package name")?;
        let package_version = package["version"].as_str().context("missing lockfile package version")?;
        if package.get("source").is_none() {
            continue;
        }
        let mut component = json!({"type":"library","name":package_name,"version":package_version,"scope":"required",
            "purl":format!("pkg:cargo/{package_name}@{package_version}"),"properties":[
                {"name":"sonic:ecosystem","value":"cargo"},{"name":"sonic:layer","value":"app"}]});
        if let Some(checksum) = package.get("checksum").and_then(toml::Value::as_str) {
            component["hashes"] = json!([{"alg":"SHA-256","content":checksum}]);
        }
        components.push(component);
    }
    let uses = Regex::new(r"uses:\s*([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)?)@([^\s#]+)")?;
    let mut seen = BTreeSet::new();
    for path in workflows(root) {
        for item in uses.captures_iter(&fs::read_to_string(path)?) {
            let (action, reference) = (&item[1], &item[2]);
            if seen.insert((action.to_string(), reference.to_string())) {
                components.push(json!({"type":"library","name":action,"version":reference,"scope":"excluded",
                    "purl":format!("pkg:github/{action}@{reference}"),"properties":[
                    {"name":"sonic:ecosystem","value":"github-actions"},{"name":"sonic:layer","value":"dev-ci"}]}));
            }
        }
    }
    // Generate a reproducible RFC 9562 UUIDv8 from the application identity.
    let mut bytes = Sha256::digest(format!("{name}:{version}:{commit}"));
    bytes[6] = 0x80 | (bytes[6] & 0x0f);
    bytes[8] = 0x80 | (bytes[8] & 0x3f);
    let hex = bytes[..16].iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    let serial =
        format!("urn:uuid:{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]);
    let mut properties = Vec::new();
    if !commit.is_empty() {
        properties.push(json!({"name":"sonic:commit_sha","value":commit}));
    }
    if let Some(tag) = tag {
        properties.push(json!({"name":"sonic:release_tag","value":tag}));
    }
    Ok(json!({"bomFormat":"CycloneDX","specVersion":"1.5","serialNumber":serial,"version":1,
        "metadata":{"timestamp":OffsetDateTime::now_utc().format(&Rfc3339)?,
            "component":{"type":"application","name":name,"version":version,"properties":properties}},
        "components":components}))
}

pub fn validate(bom: &Value, expected: Option<&str>) -> Result<()> {
    let version = as_str(&bom["metadata"]["component"], "version");
    if bom["bomFormat"] != "CycloneDX"
        || bom["specVersion"] != "1.5"
        || !Regex::new(r"^urn:uuid:[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$")?
            .is_match(as_str(bom, "serialNumber"))
        || version.is_empty()
        || version == "0.0.0"
        || expected.is_some_and(|tag| tag.trim_start_matches('v') != version)
        || bom["components"].as_array().is_none_or(Vec::is_empty)
    {
        bail!("SBOM VALIDATION FAILED: invalid CycloneDX metadata, version or component inventory");
    }
    Ok(())
}
