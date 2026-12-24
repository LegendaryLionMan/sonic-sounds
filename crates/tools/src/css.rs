//! Colours written in component styles instead of the theme tokens.

use anyhow::{Context, Result, ensure};
use regex::Regex;
use std::path::{Path, PathBuf};

/// Line, colour and text of every literal colour outside a `:root` block. Black and white
/// with transparency are shadows and veils, which every theme shares.
fn literals(css: &str) -> Result<Vec<(usize, String, String)>> {
    let colour = Regex::new(r"#[0-9a-fA-F]{3,8}\b|\b(?:rgb|hsl)a?\([^)]+\)")?;
    let shade = Regex::new(r"^rgba?\(\s*(?:0\s*,\s*0\s*,\s*0|255\s*,\s*255\s*,\s*255)\s*,")?;
    let comment = Regex::new(r"(?s)/\*.*?\*/")?;
    let css = comment.replace_all(css, |found: &regex::Captures| "\n".repeat(found[0].matches('\n').count()));
    let mut found = Vec::new();
    // Depth of the braces since a `:root` rule opened.
    let mut tokens: Option<i32> = None;
    for (index, line) in css.lines().enumerate() {
        if tokens.is_none() && line.trim_start().starts_with(":root") && !line.contains("] .") {
            tokens = Some(0);
        }
        if let Some(depth) = &mut tokens {
            *depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            if *depth <= 0 && line.contains('}') {
                tokens = None;
            }
            continue;
        }
        for literal in colour.find_iter(line).map(|found| found.as_str()) {
            if !shade.is_match(literal) {
                found.push((index + 1, literal.to_owned(), line.trim().chars().take(80).collect()));
            }
        }
    }
    Ok(found)
}

pub fn audit(root: &Path, file: Option<PathBuf>, strict: bool) -> Result<()> {
    let mut files: Vec<PathBuf> = match file {
        Some(file) => vec![file],
        None => std::fs::read_dir(root.join("site"))?.flatten().map(|entry| entry.path()).collect(),
    };
    files.retain(|path| path.extension().is_some_and(|ext| ext == "css"));
    files.sort();
    let (mut total, mut count) = (0, 0);
    for path in files {
        let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        let found = literals(&text)?;
        if found.is_empty() {
            continue;
        }
        println!("\n{}: {} colours outside :root", path.file_name().unwrap().display(), found.len());
        found.iter().take(20).for_each(|(line, colour, text)| println!("  {line:>5}  {colour:<20}  {text}"));
        total += found.len();
        count += 1;
    }
    println!("\n{total} literal colours in {count} files");
    ensure!(!strict || total == 0, "use the theme tokens of site/themes.css");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::literals;

    #[test]
    fn only_component_colours_are_reported() {
        let css = ":root {\n  --a: #123456;\n}\n:root[data-theme=\"x\"] { --a: #fff; }\n.a { color: #abc; }\n\
            /* #def\n */ .b { box-shadow: 0 0 1px rgba(0, 0, 0, .4); border-color: rgba(1, 2, 3, .5) }\n";
        let found = literals(css).unwrap();
        assert_eq!(
            found.iter().map(|(line, colour, _)| (*line, colour.as_str())).collect::<Vec<_>>(),
            [(5, "#abc"), (7, "rgba(1, 2, 3, .5)")]
        );
    }
}
