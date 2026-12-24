use super::*;
use config::{Changelog, VersionEntry};
use time::macros::date;

const DAY: time::Date = date!(2026 - 12 - 13);

fn pr(number: u64, title: &str) -> PullRequest {
    PullRequest { number, title: title.into() }
}

fn root() -> PathBuf {
    sonic_core::paths::root().to_owned()
}

fn copy_configured_files(cfg: &Config, root: &Path) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    for path in std::iter::once(&cfg.version_file.path)
        .chain(cfg.files.iter().map(|f| &f.path))
        .chain(std::iter::once(&cfg.changelog.path))
    {
        let dest = temp.path().join(path);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(root.join(path), dest).unwrap();
    }
    temp
}

#[test]
fn bump_rule() {
    for (count, requested, expected) in [
        (0, Bump::Auto, None),
        (1, Bump::Auto, Some(Bump::Patch)),
        (4, Bump::Auto, Some(Bump::Patch)),
        (5, Bump::Auto, Some(Bump::Minor)),
        (9, Bump::Auto, Some(Bump::Minor)),
        (1, Bump::Major, Some(Bump::Major)),
        (0, Bump::Patch, Some(Bump::Patch)),
    ] {
        assert_eq!(decide_bump(count, requested, 5), expected);
    }
    assert!((0..50).all(|n| decide_bump(n, Bump::Auto, 5) != Some(Bump::Major)));
    for (current, part, expected) in [
        ("1.1.1", Bump::Patch, "1.1.2"),
        ("1.1.9", Bump::Patch, "1.1.10"),
        ("1.1.4", Bump::Minor, "1.2.0"),
        ("1.2.3", Bump::Major, "2.0.0"),
    ] {
        assert_eq!(next_version(current, part).unwrap(), expected);
    }
}

#[test]
fn release_pr_ends_range_and_never_counts() {
    let later = pr(7, "fix: later");
    let release = pr(6, "release: v1.1.2");
    let earlier = pr(3, "docs: earlier");
    assert_eq!(prs_until_release([vec![later.clone()], vec![release.clone()], vec![earlier]]), [later]);
    assert_eq!(release_version_of(&release.title), Some("1.1.2"));
    assert_eq!(release_version_of("release notes for v2"), None);
    assert_eq!(
        prs_until_release([vec![pr(4, "docs"), pr(2, "fix")], vec![pr(4, "duplicate")]]),
        [pr(2, "fix"), pr(4, "docs")]
    );
}

#[test]
fn changelog_moves_unreleased_and_lists_prs() {
    let text = "# Changelog\n\n## [Unreleased]\n\n### Fixed\n- A bug.\n\n## [v1.1.1] - 2026-12-12\n\n### Added\n- Old.\n";
    let out =
        config::roll_changelog(text, &Changelog::default(), "1.1.2", DAY, &[pr(3, "fix: a bug")]).unwrap();
    assert!(out.contains("## [Unreleased]\n\n## [v1.1.2] - 2026-12-13\n\n### Fixed\n- A bug.\n\n### Pull requests\n- fix: a bug (#3)\n\n## [v1.1.1] - 2026-12-12"));
    assert_eq!(out.matches("- Old.").count(), 1);
}

#[test]
fn changelog_other_formats() {
    let cl = Changelog {
        unreleased: String::new(),
        heading: "## [{version}] - {date}".into(),
        ..Default::default()
    };
    let text = "# Changelog\n\nIntro.\n\n## [0.4.0] - 2026-12-08\n\n- Old.\n";
    let out = config::roll_changelog(text, &cl, "0.4.1", DAY, &[pr(2, "docs: x")]).unwrap();
    assert!(out.contains(
        "Intro.\n\n## [0.4.1] - 2026-12-13\n\n### Changed\n- docs: x (#2)\n\n## [0.4.0] - 2026-12-08"
    ));
    let pt = Changelog { heading: "## {version} · {date_pt}".into(), ..cl };
    let text = "# Histórico\n\n## 0.1.0 · 12 de dezembro de 2026\n\n## Atlas interativo\n- Old.\n";
    let out = config::roll_changelog(text, &pt, "0.1.1", DAY, &[pr(4, "fix: y")]).unwrap();
    assert!(out.starts_with(
        "# Histórico\n\n## 0.1.1 · 13 de dezembro de 2026\n\n### Changed\n- fix: y (#4)\n\n## 0.1.0 ·"
    ));
    assert_eq!(config::changelog_section(&out, &pt, "0.1.1").unwrap().trim(), "### Changed\n- fix: y (#4)");
}

#[test]
fn date_fields() {
    let fields = config::fields("1.2.3", DAY);
    assert_eq!(fields["date"], "2026-12-13");
    assert_eq!(fields["date_de"], "13.12.2026");
    assert_eq!(fields["date_pt"], "13 de dezembro de 2026");
    assert_eq!(config::fields("1.2.3", date!(2026 - 03 - 01))["date_pt"], "1 de março de 2026");
}

#[test]
fn pattern_does_not_touch_longer_versions_or_partially_update() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("v.txt");
    let text = "__version__ = \"1.1.1\"\nsee v1.1.10\n";
    fs::write(&file, text).unwrap();
    let cfg = Config {
        version_file: VersionEntry {
            path: "v.txt".into(),
            pattern: Some("__version__ = \"{version}\"".into()),
            ..Default::default()
        },
        files: vec![VersionEntry {
            path: "v.txt".into(),
            pattern: Some("see v{version}".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(config::apply_version(&cfg, tmp.path(), "1.1.1", "1.1.2", DAY).is_err());
    assert_eq!(read_text(&file).unwrap(), text);
}

#[test]
fn repository_bumps_and_checks_every_field() {
    let root = root();
    let mut cfg = Config::load(&root).unwrap();
    let temp = copy_configured_files(&cfg, &root);
    let root = temp.path();
    let old = current_version(&cfg, root).unwrap();
    let new = next_version(&old, Bump::Patch).unwrap();
    let tag = format!("{}{new}", cfg.tag_prefix);
    assert_eq!(config::tag_mismatches(&cfg, root, "main").unwrap().len(), 1);
    assert!(!config::tag_mismatches(&cfg, root, &format!("{tag}-rc1")).unwrap().is_empty());
    let stale = config::tag_mismatches(&cfg, root, &tag).unwrap();
    assert!(
        stale.iter().any(|p| p.contains(&cfg.version_file.path))
            && stale.iter().any(|p| p.contains("CHANGELOG"))
    );
    config::apply_version(&cfg, root, &old, &new, DAY).unwrap();
    assert_eq!(current_version(&cfg, root).unwrap(), new);
    let cl = &cfg.changelog;
    let path = root.join(&cl.path);
    let rolled = config::roll_changelog(&read_text(&path).unwrap(), cl, &new, DAY, &[pr(1, "x")]).unwrap();
    fs::write(path, rolled).unwrap();
    assert!(config::tag_mismatches(&cfg, root, &tag).unwrap().is_empty());
    config::verify_rust_metadata(root, &new).unwrap();

    let about = root.join("about.txt");
    fs::write(&about, format!("Version {new} (2026-01-02)\n")).unwrap();
    cfg.files.extend([
        VersionEntry {
            path: "about.txt".into(),
            regex: Some(r"Version \S+".into()),
            replace: Some("Version {version}".into()),
            ..Default::default()
        },
        VersionEntry {
            path: "about.txt".into(),
            regex: Some(r"\(\d{4}-\d\d-\d\d\)".into()),
            replace: Some("({date})".into()),
            ..Default::default()
        },
    ]);
    assert!(config::tag_mismatches(&cfg, root, &tag).unwrap().is_empty());
    fs::write(&about, format!("Version {old} (2026-01-02)\n")).unwrap();
    let mismatch = config::tag_mismatches(&cfg, root, &tag).unwrap();
    assert_eq!(mismatch.len(), 1);
    assert!(mismatch[0].contains(&format!("matches text without {new}")));
}

#[test]
fn pending_release_scans_past_later_merges() {
    let shas = ["sha_later".to_owned(), "sha_rel".to_owned(), "sha_feat".to_owned()];
    let pulls = |sha: &str| {
        Ok(match sha {
            "sha_later" => vec![pr(12, "fix: post-release merge")],
            "sha_rel" => vec![pr(11, "release: v1.2.0")],
            _ => vec![pr(10, "feat: feature")],
        })
    };
    assert_eq!(
        pending_release_info(&shas, pulls, |_| Ok(false)).unwrap(),
        Some(("1.2.0".into(), "sha_rel".into()))
    );
    assert_eq!(pending_release_info(&shas, pulls, |_| Ok(true)).unwrap(), None);
}

#[test]
fn guard_lets_only_release_prs_through() {
    let cfg = Config::default();
    for (reference, title, fork, base, head, expected) in [
        ("release/v1.2.4", "release: v1.2.4", false, "1.2.3", "1.2.4", true),
        ("release/v1.3.0", "release: v1.3.0", false, "1.2.9", "1.3.0", true),
        ("feature/x", "release: v1.2.4", false, "1.2.3", "1.2.4", false),
        ("release/v1.2.4", "feat: bump", false, "1.2.3", "1.2.4", false),
        ("release/v1.2.5", "release: v1.2.5", false, "1.2.3", "1.2.4", false),
        ("release/v1.2.2", "release: v1.2.2", false, "1.2.3", "1.2.2", false),
        ("release/v1.2.4", "release: v1.2.4", true, "1.2.3", "1.2.4", false),
    ] {
        let event = json!({"pull_request": {"title": title, "head": {"ref": reference, "repo": {"full_name": if fork { "someone/repo" } else { "owner/repo" }}}, "base": {"repo": {"full_name": "owner/repo"}}}});
        assert_eq!(release_pr_of(&event, &cfg, base, head).unwrap(), expected);
    }
    assert!(!release_pr_of(&json!({}), &cfg, "1.2.3", "1.2.4").unwrap());
}

#[test]
fn first_release_scan_limit_and_inherited_tags() {
    let mut shas = (0..12).map(|i| format!("c{i}")).collect::<Vec<_>>();
    assert!(limit_history(&mut shas, 10));
    assert_eq!(shas, (0..10).map(|i| format!("c{i}")).collect::<Vec<_>>());
    assert!(!limit_history(&mut shas, 50));
    let tags = ["v1.0.0", "v1.0.1", "v1.1.0", "v0.1.0", "v0.1.1", "not-a-version", "v0.2.0-rc1"];
    assert_eq!(last_release_tag(tags, "0.1.1", "v").unwrap().as_deref(), Some("v0.1.1"));
    assert_eq!(last_release_tag(tags, "0.1.0", "v").unwrap().as_deref(), Some("v0.1.0"));
    assert_eq!(last_release_tag(["v1.0.0", "v1.1.0"], "0.1.0", "v").unwrap(), None);
    assert_eq!(last_release_tag([], "1.0.0", "v").unwrap(), None);
    assert_eq!(
        last_release_tag(["rel-2.0.0", "rel-1.0.0"], "2.0.0", "rel-").unwrap().as_deref(),
        Some("rel-2.0.0")
    );
}

#[test]
fn owned_release_prs_filter() {
    let prs = json!([
        {"number":1, "title":"release: v0.1.6", "headRefName":"release/v0.1.6", "body":"", "isCrossRepository":false},
        {"number":2, "title":"release: v0.1.7", "headRefName":"release/v0.1.7", "body":"", "isCrossRepository":true},
        {"number":3, "title":"feature", "headRefName":"feature/x", "body":"<!-- auto-release-workflow -->", "isCrossRepository":false},
        {"number":4, "title":"feature", "headRefName":"release/v0.1.6", "body":"<!-- auto-release-workflow -->", "isCrossRepository":false},
    ]);
    assert_eq!(owned_open(&prs).unwrap(), [1, 4]);
}

#[test]
fn repository_workflows_support_release_and_use_rust_guard() {
    let cfg = Config::load(&root()).unwrap();
    let workflows = root().join(".github/workflows");
    assert!(!cfg.check_workflows.is_empty());
    for publish in &cfg.publish {
        assert!(read_text(&workflows.join(&publish.workflow)).unwrap().contains("workflow_dispatch:"));
    }
    let mut guarded = Vec::new();
    for entry in fs::read_dir(&workflows).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "yml")
            && read_text(&path).unwrap().contains("sonic-tools -- release guard")
        {
            guarded.push(path.file_name().unwrap().to_string_lossy().to_string());
        }
    }
    assert!(!guarded.is_empty());
    assert!(guarded.iter().all(|wf| cfg.check_workflows.contains(wf)));
}

#[test]
fn release_workflow_opens_and_merges_with_distinct_tokens() {
    let text = read_text(&root().join(".github/workflows/auto-release.yml")).unwrap();
    assert_eq!(text.matches("GH_TOKEN: ${{ secrets.RELEASE_TOKEN || github.token }}").count(), 2);
    assert!(
        text.contains("GH_TOKEN=\"$MERGE_TOKEN\" gh pr merge")
            && text.contains("MERGE_TOKEN: ${{ github.token }}")
    );
    assert!(text.contains("gh workflow run \"$wf\" --ref \"$TAG\""));
    assert!(text.contains("--force-with-lease=") && !text.contains("git push --force origin"));
    assert!(text.contains("owned-open") && text.contains("pending_commit"));
    assert!(!text.contains("python") && !text.contains("--jq"));
}

#[test]
fn workflow_publishes_only_verified_tag() {
    let text = read_text(&root().join(".github/workflows/release.yml")).unwrap();
    let on = text.split_once("\non:\n").unwrap().1.split_once("\npermissions:").unwrap().0;
    assert_eq!(
        on.lines()
            .filter(|l| l.starts_with("  ") && !l.starts_with("   "))
            .map(str::trim)
            .collect::<Vec<_>>(),
        ["workflow_dispatch:"]
    );
    assert!(text.contains("\npermissions:\n  contents: read\n"));
    assert!(text.contains("cancel-in-progress: false"));
    let (verify, publish) = text.split_once("\n  verify:\n").unwrap().1.split_once("\n  publish:\n").unwrap();
    assert!(!verify.contains("contents: write") && publish.contains("contents: write"));
    assert!(
        verify.contains("security-scan.yml") && publish.contains("needs: [verify, security-gate, package]")
    );
    assert!(
        verify.contains("ref: refs/tags/${{ steps.tag.outputs.tag }}") && !text.contains("github.ref }}")
    );
    assert!(verify.contains("release check-tag") && verify.contains("[[ \"$TAG\" =~ ^v[0-9]+"));
    assert!(
        verify.contains("cargo test --locked --workspace")
            && verify.contains("sonic-tools -- security")
            && verify.contains("--offline --fail-on high")
    );
    assert!(
        publish.contains("moved from")
            && publish.contains("--verify-tag")
            && publish.contains("needs.security-gate.outputs.commit_sha")
    );
    assert!(verify.contains("tag_sha") && verify.contains("EVENT_SHA"));
    assert!(!text.contains("python"));
    let scan = read_text(&root().join(".github/workflows/security-scan.yml")).unwrap();
    assert!(
        scan.contains("persist-credentials: false")
            && scan.contains("commit_sha")
            && scan.contains("--validate-sbom")
    );
}

#[test]
fn workflows_pin_actions_and_never_persist_checkout_credentials() {
    for entry in std::fs::read_dir(root().join(".github/workflows")).unwrap() {
        let path = entry.unwrap().path();
        if !matches!(path.extension().and_then(|ext| ext.to_str()), Some("yml" | "yaml")) {
            continue;
        }
        let text = read_text(&path).unwrap();
        for line in text.lines() {
            let Some(reference) = line.trim_start().trim_start_matches("- ").strip_prefix("uses: ") else {
                continue;
            };
            let reference = reference.split_whitespace().next().unwrap();
            if let Some(local) = reference.strip_prefix("./") {
                assert!(root().join(local).is_file(), "{reference}");
            } else {
                let (_, sha) = reference.split_once('@').expect("pin external actions");
                assert!(sha.len() == 40 && sha.bytes().all(|c| c.is_ascii_hexdigit()), "{reference}");
            }
        }
        for checkout in text.split("uses: actions/checkout@").skip(1) {
            assert!(
                checkout.split("\n      - ").next().unwrap().contains("persist-credentials: false"),
                "{}",
                path.display()
            );
        }
    }
}
