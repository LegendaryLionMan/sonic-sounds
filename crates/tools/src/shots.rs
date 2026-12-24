//! Screenshots of the studio with test data, and comparison with earlier ones.

use crate::browser::Browser;
use crate::e2e::lab::Lab;
use crate::e2e::{PAGES, THEMES};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

/// Name, page, theme, width, height and workspace view of the pictures in `qa_screenshots/`.
const GUIDE: [(&str, &str, &str, u32, u32, &str); 8] = [
    ("01_workspace_studio", "workspace.html", "mixtape85", 1280, 800, ""),
    ("02_workspace_create", "workspace.html", "mixtape85", 1280, 800, "create"),
    ("03_workspace_vault", "workspace.html", "mixtape85", 1280, 800, "vault"),
    ("04_library_wall", "library.html", "mixtape85", 1280, 800, ""),
    ("05_theme_tokyo_night", "workspace.html", "tokyo-night", 1280, 800, ""),
    ("06_theme_catppuccin_latte", "workspace.html", "catppuccin-latte", 1280, 800, ""),
    ("07_workspace_mobile", "workspace.html", "mixtape85", 390, 844, ""),
    ("08_library_mobile", "library.html", "mixtape85", 390, 844, ""),
];
const SIZES: [(u32, u32); 6] = [(360, 780), (390, 844), (768, 1024), (844, 390), (1024, 768), (1440, 900)];

struct Shot {
    name: String,
    page: String,
    theme: String,
    size: (u32, u32),
    view: String,
}

fn capture(lab: &Lab, shots: &[Shot], scale: u32, out: &Path) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let mut browser = Browser::new(1280, 800)?;
    browser.open(&lab.url("index.html"))?;
    for shot in shots {
        browser.scaled_size(shot.size.0, shot.size.1, scale)?;
        let theme = json!({"v": 1, "theme": shot.theme}).to_string();
        browser.eval(&format!(
            "localStorage.clear(); localStorage.setItem('sonic-sounds:theme:v1', {}); 0",
            json!(theme)
        ))?;
        browser.open(&lab.url(&shot.page))?;
        if !shot.view.is_empty() {
            browser.click(&format!(".ws-nav-btn[data-view={}]", shot.view))?;
        }
        // Requests of the page end, then two frames are drawn.
        browser.until("[...document.images].every(image => image.complete || image.loading === 'lazy')")?;
        browser.eval("new Promise(done => setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(() => done(0))), 300))")?;
        browser.screenshot(&out.join(format!("{}.png", shot.name)))?;
        problems.extend(browser.errors.drain(..).map(|error| format!("{}: {error}", shot.name)));
    }
    Ok(problems)
}

/// Shares the work among four browsers.
fn capture_all(lab: &Lab, shots: &[Shot], scale: u32, out: &Path) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let mut problems = Vec::new();
    std::thread::scope(|scope| -> Result<()> {
        let parts = shots.chunks(shots.len().div_ceil(4));
        let running: Vec<_> = parts.map(|part| scope.spawn(|| capture(lab, part, scale, out))).collect();
        for thread in running {
            problems.extend(thread.join().expect("a browser thread panicked")?);
        }
        Ok(())
    })?;
    problems.iter().for_each(|problem| eprintln!("  {problem}"));
    ensure!(problems.is_empty(), "{} errors in the pages", problems.len());
    println!("{} screenshots in {}", shots.len(), out.display());
    Ok(())
}

/// Pictures for the documentation: `qa_screenshots/` and the map of the workspace.
pub fn guide(root: &Path, port: u16, binary: Option<PathBuf>) -> Result<()> {
    let lab = Lab::start(root, binary, port)?;
    lab.session(crate::e2e::lab::ALBUM)?;
    let shots: Vec<_> = GUIDE
        .iter()
        .map(|(name, page, theme, width, height, view)| Shot {
            name: (*name).into(),
            page: (*page).into(),
            theme: (*theme).into(),
            size: (*width, *height),
            view: (*view).into(),
        })
        .collect();
    let out = root.join("qa_screenshots");
    capture_all(&lab, &shots, 2, &out)?;

    let mut browser = Browser::new(1280, 800)?;
    browser.open(&lab.url("workspace.html"))?;
    let areas =
        [("one", ".header-player"), ("two", ".ws-rail"), ("three", ".ws-stage"), ("four", ".ws-inspector")];
    let mut boxes = String::new();
    for (index, (class, selector)) in areas.iter().enumerate() {
        let place = browser.eval(&format!(
            "(() => {{ const b = document.querySelector({}).getBoundingClientRect(); \
             return [b.left + 2, Math.max(b.top, 0) + 2, b.width - 8, Math.min(b.bottom, innerHeight) - Math.max(b.top, 0) - 8]; }})()",
            json!(selector)
        ))?;
        let side = |index: usize| place[index].as_f64().unwrap_or_default();
        boxes += &format!(
            "<b class=\"{class}\" style=\"left:{}px;top:{}px;width:{}px;height:{}px\"><span>{}</span></b>",
            side(0),
            side(1),
            side(2),
            side(3),
            index + 1
        );
    }
    let page = std::fs::read_to_string(root.join("tools/branding/elements-map.html"))?
        .replace("{image}", &address(&out.join("01_workspace_studio.png")))
        .replace("{boxes}", &boxes);
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("map.html");
    std::fs::write(&file, page)?;
    render(&mut browser, &file, (1280, 1000), &root.join("docs/studio-elements-map.png"))
}

fn address(file: &Path) -> String {
    let path = file.to_string_lossy().replace('\\', "/").replace(' ', "%20");
    format!("file:///{}", path.trim_start_matches('/'))
}

fn render(browser: &mut Browser, page: &Path, size: (u32, u32), out: &Path) -> Result<()> {
    browser.scaled_size(size.0, size.1, 2)?;
    browser.go(&address(page))?;
    browser.screenshot(out)?;
    println!("{}", out.display());
    Ok(())
}

/// The banner of the README.
pub fn branding(root: &Path) -> Result<()> {
    let mut browser = Browser::new(1120, 360)?;
    let page = root.join("tools/branding/banner.html");
    // The corners outside the rounded card stay transparent.
    let clear = json!({"color": {"r": 0, "g": 0, "b": 0, "a": 0}});
    browser.call("Emulation.setDefaultBackgroundColorOverride", clear)?;
    render(&mut browser, &page, (1120, 360), &root.join("docs/header-banner.png"))
}

/// Every page at six sizes, in one theme or in all.
pub fn sweep(root: &Path, port: u16, binary: Option<PathBuf>, theme: &str, out: &Path) -> Result<()> {
    let themes: Vec<_> = THEMES.into_iter().filter(|name| theme == "all" || *name == theme).collect();
    ensure!(!themes.is_empty(), "no theme is called {theme}");
    let lab = Lab::start(root, binary, port)?;
    let mut shots = Vec::new();
    for theme in themes {
        for page in PAGES {
            for size in SIZES {
                let stem = page.split('.').next().unwrap_or(page);
                shots.push(Shot {
                    name: format!("{theme}-{stem}-{}x{}", size.0, size.1),
                    page: page.into(),
                    theme: theme.into(),
                    size,
                    view: String::new(),
                });
            }
        }
    }
    capture_all(&lab, &shots, 1, out)
}

type Picture = ((u32, u32), Vec<[u8; 3]>);

fn pixels(file: &Path) -> Result<Picture> {
    let source = BufReader::new(File::open(file).with_context(|| file.display().to_string())?);
    let mut decoder = png::Decoder::new(source);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size().context("the image is too large")?];
    let info = reader.next_frame(&mut data)?;
    let step = info.color_type.samples();
    let colour = |pixel: &[u8]| if step < 3 { [pixel[0]; 3] } else { [pixel[0], pixel[1], pixel[2]] };
    Ok(((info.width, info.height), data[..info.buffer_size()].chunks_exact(step).map(colour).collect()))
}

/// Part of the pixels that changed visibly, from 0 to 100.
fn difference(first: &Path, second: &Path) -> Result<f64> {
    let ((size, old), (other, new)) = (pixels(first)?, pixels(second)?);
    if size != other {
        return Ok(100.0);
    }
    let changed = old.iter().zip(&new).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 16));
    Ok(changed.count() as f64 * 100.0 / old.len().max(1) as f64)
}

/// Compares the pictures that both folders have. Fails above `threshold` per cent.
pub fn compare(before: &Path, after: &Path, threshold: f64) -> Result<()> {
    let mut names: Vec<_> = std::fs::read_dir(before)
        .with_context(|| before.display().to_string())?
        .flatten()
        .map(|entry| entry.file_name())
        .filter(|name| name.to_string_lossy().ends_with(".png"))
        .collect();
    names.sort();
    let mut changed = 0;
    for name in &names {
        let state = if after.join(name).is_file() {
            let part = difference(&before.join(name), &after.join(name))?;
            changed += usize::from(part > threshold);
            format!("{part:6.2} %")
        } else {
            changed += 1;
            "missing ".into()
        };
        println!("{state}  {}", name.display());
    }
    ensure!(!names.is_empty(), "{} has no pictures", before.display());
    ensure!(changed == 0, "{changed} of {} pictures changed more than {threshold} %", names.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(file: &Path, size: u32, dark: usize) {
        let mut encoder = png::Encoder::new(File::create(file).unwrap(), size, size);
        encoder.set_color(png::ColorType::Rgba);
        let pixel = |index| if index < dark { [0, 0, 0, 255] } else { [250, 250, 250, 255] };
        let data: Vec<u8> = (0..(size * size) as usize).flat_map(pixel).collect();
        encoder.write_header().unwrap().write_image_data(&data).unwrap();
    }

    #[test]
    fn comparison_counts_changed_pixels() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        picture(&old.path().join("a.png"), 10, 0);
        assert!(compare(old.path(), new.path(), 100.0).is_err(), "a missing picture is a change");
        picture(&new.path().join("a.png"), 10, 7);
        assert_eq!(difference(&old.path().join("a.png"), &new.path().join("a.png")).unwrap(), 7.0);
        assert!(
            compare(old.path(), new.path(), 7.0).is_ok() && compare(old.path(), new.path(), 6.9).is_err()
        );
        picture(&new.path().join("a.png"), 9, 0);
        assert!(compare(old.path(), new.path(), 99.0).is_err(), "another size is a change");
    }
}
