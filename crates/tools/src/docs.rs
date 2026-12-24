//! Documentation: links, anchors, text for pictures and diagrams, and offline pages.

use crate::repo::rel;
use anyhow::{Result, ensure};
use regex::{Captures, Regex};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const SKIP: [&str; 7] = [".git", ".meta", ".tmp", "dist", "node_modules", "qa_screenshots", "target"];
/// Folders and files that exist only after a build.
const GENERATED: [&str; 3] = ["dist", ".tmp", "site/wasm"];
/// Reading advice does not apply to records of the past.
const RECORDS: [&str; 1] = ["CHANGELOG.md"];
const FONTS: [&str; 2] = ["fonts.googleapis.com", "fonts.gstatic.com"];

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid pattern")
}

fn files(root: &Path, extension: &str) -> Vec<PathBuf> {
    let walk = WalkDir::new(root).sort_by_file_name().into_iter().filter_entry(|entry| {
        !entry.file_type().is_dir() || !entry.file_name().to_str().is_some_and(|name| SKIP.contains(&name))
    });
    let found = walk.flatten().filter(|entry| entry.file_type().is_file()).map(|entry| entry.into_path());
    found.filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(extension))).collect()
}

/// The lines of a document with their numbers, without code blocks and front matter.
fn prose(text: &str) -> Vec<(usize, &str)> {
    let mut fenced = false;
    let mut front = text.starts_with("---\n");
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if front {
            front = index == 0 || trimmed != "---";
        } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            // Keeps paragraphs before and after the code apart.
            lines.push((index + 1, ""));
        } else if !fenced {
            lines.push((index + 1, line));
        }
    }
    lines
}

/// Heading anchors as GitHub writes them.
fn anchors(text: &str) -> HashSet<String> {
    let heading = regex(r"^#{1,6}\s+(.+?)\s*#*\s*$");
    let link = regex(r"\[([^\]]+)\]\([^)]+\)");
    let noise = regex(r"<[^>]+>|[^\w\s-]");
    let mut seen = HashMap::<String, usize>::new();
    let mut slugs = HashSet::new();
    for (_, line) in prose(text) {
        let Some(found) = heading.captures(line) else { continue };
        let title = link.replace_all(&found[1], "$1").to_lowercase();
        let slug = noise.replace_all(&title, "").trim().replace(' ', "-");
        let count = seen.entry(slug.clone()).or_default();
        slugs.insert(if *count == 0 { slug } else { format!("{slug}-{count}") });
        *count += 1;
    }
    slugs
}

fn decoded(path: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = path.as_bytes();
    while let [first, tail @ ..] = rest {
        let hex = tail.get(..2).and_then(|pair| std::str::from_utf8(pair).ok());
        match hex.and_then(|pair| u8::from_str_radix(pair, 16).ok()) {
            Some(byte) if *first == b'%' => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            _ => {
                bytes.push(*first);
                rest = tail;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Why a link does not work, if it does not.
fn broken(root: &Path, document: &Path, href: &str) -> Option<String> {
    let href = href.trim_matches(&['<', '>'][..]);
    if ["http://", "https://", "mailto:", "data:"].iter().any(|start| href.starts_with(start)) {
        return None;
    }
    let (path, anchor) = href.split_once('#').unwrap_or((href, ""));
    let path = decoded(path.split('?').next().unwrap_or_default());
    let target = if path.is_empty() { document.to_owned() } else { document.with_file_name(&path) };
    let place = target.canonicalize().ok();
    if place.as_ref().is_some_and(|place| !place.starts_with(root)) {
        return Some(format!("{href} is outside the project"));
    }
    let Some(place) = place else {
        let plain = path.trim_start_matches("./").trim_start_matches("../");
        let later = GENERATED.iter().any(|folder| Path::new(plain).starts_with(folder));
        return (!later).then(|| format!("missing {href}"));
    };
    if anchor.is_empty() || place.extension().is_none_or(|ext| ext != "md") {
        return None;
    }
    let text = std::fs::read_to_string(&place).unwrap_or_default();
    (!anchors(&text).contains(anchor)).then(|| format!("missing anchor {href}"))
}

fn attributes(tag: &str) -> HashMap<String, String> {
    let pattern = regex(r#"([A-Za-z_:][\w:.-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'))?"#);
    let value = |found: &Captures| found.get(2).or(found.get(3)).map_or("", |text| text.as_str()).to_owned();
    pattern.captures_iter(tag).skip(1).map(|found| (found[1].to_lowercase(), value(&found))).collect()
}

fn markdown(root: &Path) -> Result<Vec<String>> {
    let link = regex(r#"(!?)\[((?:[^\[\]]|\[[^\]]*\])*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)"#);
    let image = regex(r"(?i)<img\b[^>]*>");
    let code = regex(r"`[^`]+`");
    let mut errors = Vec::new();
    for path in files(root, "md") {
        let text = std::fs::read_to_string(&path)?;
        let name = rel(root, &path);
        for (number, line) in prose(&text) {
            let line = code.replace_all(line, "x");
            let mut wrong = |what: String| errors.push(format!("{name}:{number}: {what}"));
            for found in link.captures_iter(&line) {
                if &found[1] == "!" && found[2].trim().is_empty() {
                    wrong(format!("the image {} has no text", &found[3]));
                }
                // A picture inside the text of a link has its own address.
                for inner in link.captures_iter(&found[2]) {
                    broken(root, &path, &inner[3]).into_iter().for_each(&mut wrong);
                }
                broken(root, &path, &found[3]).into_iter().for_each(&mut wrong);
            }
            for found in image.find_iter(&line) {
                let attributes = attributes(found.as_str());
                let source = attributes.get("src").map_or("", String::as_str);
                if attributes.get("alt").is_none_or(|alt| alt.trim().is_empty()) {
                    wrong(format!("the image {source} has no text"));
                }
                broken(root, &path, source).into_iter().for_each(&mut wrong);
            }
        }
        errors.extend(diagrams(&text).into_iter().map(|line| {
            format!("{name}:{line}: the diagram needs the same information in words in its section")
        }));
    }
    Ok(errors)
}

/// Lines of the Mermaid diagrams whose section has no other text.
fn diagrams(text: &str) -> Vec<usize> {
    let (mut found, mut words, mut open, mut diagram) = (Vec::new(), 0, Vec::new(), false);
    let mut fenced = false;
    for (index, line) in text.lines().chain(["# end"]).enumerate() {
        let line = line.trim();
        if line.starts_with("```") {
            diagram = !fenced && line.starts_with("```mermaid");
            if diagram {
                open.push(index + 1);
            }
            fenced = !fenced;
        } else if !fenced && line.starts_with('#') {
            if words == 0 {
                found.append(&mut open);
            }
            open.clear();
            words = 0;
        } else if !diagram && !line.starts_with("<!--") && line.chars().any(char::is_alphanumeric) {
            words += 1;
        }
        diagram &= fenced;
    }
    found
}

fn pages(root: &Path) -> Result<Vec<String>> {
    let site = root.join("site");
    let silent = regex(r"(?is)<!--.*?-->|<(script|style)\b[^>]*>(.*?)</(?:script|style)>");
    let tag = regex(r#"<(/?)([a-zA-Z][\w-]*)((?:"[^"]*"|'[^']*'|[^>"'])*)>"#);
    let empty =
        ["img", "input", "link", "meta", "br", "hr", "source", "use", "path", "circle", "rect", "line"];
    let mut errors = Vec::new();
    for path in files(&site, "html") {
        let original = std::fs::read_to_string(&path)?;
        // Blanks what is not markup, keeping the line numbers.
        let text = silent.replace_all(&original, |found: &Captures| {
            let inside = found.get(2).map_or(found[0].len(), |inside| inside.len());
            let head =
                found.get(1).map_or(0, |_| found.get(2).unwrap().start() - found.get(0).unwrap().start());
            let lines = "\n".repeat(found[0][head..head + inside].matches('\n').count());
            format!("{}{lines}", &found[0][..head])
        });
        let name = rel(root, &path);
        let mut hidden: Vec<(String, bool)> = Vec::new();
        for found in tag.captures_iter(&text) {
            let kind = found[2].to_lowercase();
            if &found[1] == "/" {
                if let Some(place) = hidden.iter().rposition(|(open, _)| *open == kind) {
                    hidden.truncate(place);
                }
                continue;
            }
            let whole = found.get(0).unwrap();
            let line = text[..whole.start()].matches('\n').count() + 1;
            let mut wrong = |what: String| errors.push(format!("{name}:{line}: {what}"));
            let attributes = attributes(whole.as_str());
            let get = |key: &str| attributes.get(key).map_or("", |value| value.trim());
            let out_of_sight = hidden.last().is_some_and(|(_, hidden)| *hidden)
                || get("aria-hidden") == "true"
                || get("role") == "presentation";
            if kind == "img" && get("alt").is_empty() && !out_of_sight {
                wrong("the image has no text".into());
            }
            if kind == "svg" && !out_of_sight {
                let body = text[whole.end()..].split("</svg>").next().unwrap_or_default();
                let named = !get("aria-label").is_empty() || !get("aria-labelledby").is_empty();
                if !named && !body.contains("<title>") {
                    wrong("the drawing has no name: add aria-label, <title> or aria-hidden".into());
                }
            }
            if !empty.contains(&kind.as_str()) && !whole.as_str().ends_with("/>") {
                hidden.push((kind.clone(), out_of_sight));
            }
            let address = match kind.as_str() {
                "a" | "link" => get("href"),
                "img" | "script" | "source" | "audio" | "video" => get("src"),
                _ => "",
            };
            if let Some((scheme, rest)) = address.split_once("://") {
                let host = rest.split('/').next().unwrap_or_default();
                let about = kind == "link" && matches!(get("rel"), "canonical" | "author" | "license");
                if kind != "a" && !about && !(scheme == "https" && FONTS.contains(&host)) {
                    wrong(format!("the page must work offline, but it loads {address}"));
                }
                continue;
            }
            let local = decoded(address.split(['?', '#']).next().unwrap_or_default());
            let elsewhere = ["data:", "mailto:", "/api/"].iter().any(|start| address.starts_with(start));
            if local.is_empty() || elsewhere {
                continue;
            }
            let plain = local.trim_start_matches('/');
            let found = if local.starts_with('/') {
                root.join(plain).exists() || site.join(plain).exists()
            } else {
                path.with_file_name(&local).exists()
            };
            if !found && !GENERATED.iter().any(|folder| Path::new(plain).starts_with(folder)) {
                wrong(format!("missing {address}"));
            }
        }
    }
    Ok(errors)
}

/// The two copies of the agent skills must be the same.
fn skills(root: &Path) -> Vec<String> {
    let tree = |folder: &str| -> HashMap<String, Vec<u8>> {
        let base = root.join(folder);
        let files = WalkDir::new(&base).into_iter().flatten().filter(|entry| entry.file_type().is_file());
        files
            .map(|entry| (rel(&base, entry.path()), std::fs::read(entry.path()).unwrap_or_default()))
            .collect()
    };
    let (first, second) = (tree(".agents/skills"), tree(".github/skills"));
    let names: HashSet<_> = first.keys().chain(second.keys()).collect();
    let different = names.into_iter().filter(|name| first.get(*name) != second.get(*name));
    different.map(|name| format!("{name} differs between .agents/skills and .github/skills")).collect()
}

fn blocking(root: &Path) -> Result<Vec<String>> {
    let root = &root.canonicalize()?;
    let mut errors = markdown(root)?;
    errors.extend(pages(root)?);
    errors.extend(skills(root));
    Ok(errors)
}

fn words(text: &str) -> usize {
    text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count()
}

/// Advice on long sentences, paragraphs, steps and procedures.
fn advice(root: &Path) -> Result<Vec<String>> {
    let step = regex(r"^\s*\d+\.\s+(.+)$");
    let markup = regex(r"`[^`]+`|https?://\S+");
    let link = regex(r"!?\[([^\]]*)\]\([^)]+\)");
    let passive =
        regex(r"(?i)\b(?:is|are|was|were|be|been)\s+(?:[a-z]+ed|written|shown|kept|sent|run)\s+by\b");
    let clean = |text: &str| link.replace_all(&markup.replace_all(text, "x"), "$1").replace(['*', '_'], "");
    let mut hints = Vec::new();
    for path in files(root, "md") {
        let name = rel(root, &path);
        if RECORDS.contains(&name.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        let mut paragraph: (usize, String) = (0, String::new());
        let mut steps = (0, 0);
        for (number, line) in prose(&text).into_iter().chain([(0, "")]) {
            let trimmed = line.trim();
            let mut hint = |line: usize, what: String| hints.push(format!("{name}:{line}: {what}"));
            let numbered = step.captures(line);
            let list = trimmed.starts_with("- ") || trimmed.starts_with("* ");
            let apart = trimmed.is_empty() || trimmed.starts_with(['#', '|', '>', '<']) || list;
            if apart || numbered.is_some() {
                let body = std::mem::take(&mut paragraph.1);
                let sentences: Vec<_> = body.split_inclusive(". ").collect();
                if sentences.len() > 6 || words(&body) > 90 {
                    hint(paragraph.0, format!("paragraph of {} words, aim for 90", words(&body)));
                }
                if let Some(long) = sentences.iter().map(|text| words(text)).find(|count| *count > 25) {
                    hint(paragraph.0, format!("sentence of {long} words, aim for 25"));
                }
            } else {
                if paragraph.1.is_empty() {
                    paragraph.0 = number;
                }
                paragraph.1 += &format!("{} ", clean(trimmed));
            }
            if let Some(found) = &numbered {
                steps = if steps.0 == 0 { (1, number) } else { (steps.0 + 1, steps.1) };
                let count = words(&clean(&found[1]));
                if count > 20 {
                    hint(number, format!("step of {count} words, aim for 20"));
                }
            } else if (trimmed.is_empty() && number != 0) || line.starts_with(' ') {
                // A blank or indented line does not end a procedure.
            } else {
                if steps.0 > 6 {
                    hint(steps.1, format!("procedure of {} steps, aim for 6", steps.0));
                }
                steps = (0, 0);
            }
            if passive.is_match(line) {
                hint(number, "say who does it".into());
            }
        }
    }
    Ok(hints)
}

pub fn check(root: &Path, advisory: bool) -> Result<()> {
    if advisory {
        let hints = advice(root)?;
        println!("### Reading advice: {} suggestions\n", hints.len());
        hints.iter().take(60).for_each(|hint| println!("- {hint}"));
        return Ok(());
    }
    let errors = blocking(root)?;
    errors.iter().for_each(|error| eprintln!("  {error}"));
    ensure!(errors.is_empty(), "{} problems in the documentation", errors.len());
    println!("documentation: links, anchors, pictures, diagrams, pages and skills are correct");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = temp.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        temp
    }

    fn errors(files: &[(&str, &str)]) -> Vec<String> {
        blocking(project(files).path()).unwrap()
    }

    #[test]
    fn correct_documents_pass() {
        let guide = "# Guia rápido\n\n[a](other%20file.md#a-title-1) [b](#guia-rápido) [c](https://x.example/y)\n\
            [![logo](logo.png)](other%20file.md) `[not a link](nowhere.md)`\n\n\
            ```text\n[also not](nowhere.md)\n```\n\n[later](dist/app.zip)\n";
        let files = [("guide.md", guide), ("other file.md", "# A title\n\n# A `title`\n"), ("logo.png", "")];
        assert_eq!(errors(&files), Vec::<String>::new());
    }

    #[test]
    fn broken_links_anchors_and_pictures_are_found() {
        let text = "[a](gone.md)\n[b](#nowhere)\n![](logo.png)\n<img src=\"logo.png\">\n[c](../../etc)\n";
        let found = errors(&[("docs/guide.md", text), ("docs/logo.png", "")]);
        assert_eq!(found.len(), 5, "{found:?}");
        assert!(found[0].starts_with("docs/guide.md:1: missing gone.md"), "{found:?}");
        assert!(found[1].contains(":2: missing anchor"), "{found:?}");
    }

    #[test]
    fn diagrams_need_words_in_their_section() {
        let diagram = "```mermaid\ngraph LR\nA-->B\n```\n";
        assert_eq!(diagrams(&format!("# One\n{diagram}\n# Two\nText\n{diagram}")), [2]);
        assert_eq!(diagrams(&format!("# One\n{diagram}\nA leads to B.\n")), Vec::<usize>::new());
    }

    #[test]
    fn pages_must_be_complete_and_offline() {
        let page = r#"<link rel="stylesheet" href="here.css"><link rel="canonical" href="https://x.example/">
<!-- <img src="ignored.png"> --><script>const a = "<img>";</script>
<div aria-hidden="true"><svg></svg></div><svg><title>Name</title></svg><script src="/site/wasm/a.js"></script>
<img src="gone.png" alt="Cover">
<svg viewBox="0 0 1 1"><path d="M0 0"/></svg>
<script src="https://cdn.example/lib.js"></script>"#;
        let found = errors(&[("site/index.html", page), ("site/here.css", "")]);
        assert_eq!(found.len(), 3, "{found:?}");
        for (line, error) in [(4, "missing"), (5, "no name"), (6, "offline")] {
            assert!(found[line - 4].contains(&format!(":{line}: ")) && found[line - 4].contains(error));
        }
    }

    #[test]
    fn the_two_skill_folders_must_match() {
        let same = [(".agents/skills/a/SKILL.md", "x"), (".github/skills/a/SKILL.md", "x")];
        assert!(errors(&same).is_empty());
        assert_eq!(errors(&[same[0], (".github/skills/a/SKILL.md", "y")]).len(), 1);
        assert_eq!(errors(&same[..1]).len(), 1);
    }

    #[test]
    fn advice_finds_long_text() {
        let long = "word ".repeat(30);
        let steps = "1. go\n".repeat(7);
        let temp =
            project(&[("a.md", &format!("# T\n\n{long}\n\n{steps}\nEnd.\n")), ("CHANGELOG.md", &long)]);
        let hints = advice(temp.path()).unwrap();
        assert_eq!(hints.len(), 2, "{hints:?}");
        assert!(hints[0].contains("a.md:3: sentence of 30") && hints[1].contains("procedure of 7"));
    }
}
