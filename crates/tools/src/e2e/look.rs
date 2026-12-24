//! What a person sees: layout, contrast, themes, names, print.

use super::lab::Lab;
use super::{PAGES, Report, THEMES};
use crate::browser::Browser;
use anyhow::Result;
use serde_json::{Value, json};

pub const SIZES: [(u32, u32); 6] =
    [(360, 740), (390, 844), (768, 1024), (1024, 768), (1440, 900), (844, 390)];
pub const TRANSPORT: [&str; 7] = ["seek-back", "prev", "play", "next", "seek-fwd", "repeat", "shuffle"];

/// Shared by the scripts below: is the element drawn, and how to name it in a message.
const TOOLS: &str = "
    const seen = el => { const b = el.getBoundingClientRect(), s = getComputedStyle(el);
        return b.width > 0 && b.height > 0 && s.visibility !== 'hidden' && s.opacity !== '0'; };
    const name = el => el.tagName.toLowerCase() + (el.id ? '#' + el.id : '') +
        [...el.classList].map(c => '.' + c).join('');";

fn measure(browser: &mut Browser) -> Result<Value> {
    browser.eval(&format!(
        "(() => {{ {TOOLS}
        const width = document.documentElement.clientWidth;
        const box = document.querySelector('.hp-cassette-art').getBoundingClientRect();
        const targets = [...document.querySelectorAll('button, a, select, input:not([type=hidden])')]
            .filter(el => seen(el) && !(el.tagName === 'A' && getComputedStyle(el).display === 'inline'))
            .filter(el => {{ const b = el.getBoundingClientRect(); return b.width < 43.5 || b.height < 43.5; }});
        const cut = [...document.querySelectorAll('.header-player button, .hp-vol, .hp-seek')].filter(seen)
            .filter(el => {{ const b = el.getBoundingClientRect();
                return b.left < 0 || b.right > width + 0.5 || b.bottom > innerHeight; }});
        // Every control of the bar can be reached: nothing lies on top of its middle.
        const covered = [...document.querySelectorAll('.hp-transport button, .hp-right button')]
            .filter(el => {{ const b = el.getBoundingClientRect();
                return !el.contains(document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2)); }});
        // The navigation bar leaves the title below it in sight.
        scrollTo({{top: 0, behavior: 'instant'}});
        const bar = document.querySelector('nav.topbar');
        const over = bar ? bar.getBoundingClientRect().bottom - bar.nextElementSibling.getBoundingClientRect().top : 0;
        const first = document.querySelector('main, .ws-shell, .wrap').getBoundingClientRect().top + scrollY;
        return {{
            overflow: document.documentElement.scrollWidth - width,
            cassette: [Math.round(box.width), Math.round(box.height)],
            players: document.querySelectorAll('.header-player').length,
            audio: document.querySelectorAll('audio').length,
            pickers: document.querySelectorAll('.theme-picker-btn').length,
            order: [...document.querySelectorAll('.hp-transport [data-action]')].filter(seen)
                .sort((a, b) => a.getBoundingClientRect().left - b.getBoundingClientRect().left)
                .map(el => el.dataset.action),
            symbols: [...document.querySelectorAll('.hp-transport button')].map(el => el.textContent).join(' '),
            small: [...new Set(targets.map(name))], cut: cut.map(name), covered: covered.map(name),
            over: Math.max(0, Math.round(over)),
            hidden: first < document.querySelector('.header-player').getBoundingClientRect().bottom,
        }};
    }})()"
    ))
}

pub fn layout(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(360, 740)?;
    for page in PAGES {
        for (width, height) in SIZES {
            browser.size(width, height)?;
            browser.open(&lab.url(page))?;
            browser.until("document.querySelector('.hp-meta-title').textContent !== '—'")?;
            let found = measure(&mut browser)?;
            let at = format!("{page} {width}×{height}");
            for (what, wanted) in [
                ("overflow", json!(0)),
                ("cassette", json!([78, 46])),
                ("players", json!(1)),
                ("audio", json!(1)),
                ("pickers", json!(1)),
                ("order", json!(TRANSPORT)),
                ("symbols", json!("⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀")),
                ("small", json!([])),
                ("cut", json!([])),
                ("covered", json!([])),
                ("over", json!(0)),
                ("hidden", json!(false)),
            ] {
                report.equal(format!("{at}: {what}"), &found[what], &wanted);
            }
        }
    }
    browser.size(1440, 900)?;
    // The guide of the first visit scrolls the page by itself.
    browser.eval("localStorage.setItem('studio-guide-seen', '1')")?;
    browser.open(&lab.url("studio.html"))?;
    browser.eval("scrollTo({top: 400, behavior: 'instant'})")?;
    browser.until("scrollY > 100")?;
    let gaps = "(() => { const box = e => document.querySelector(e).getBoundingClientRect();
        const bar = box('.topbar');
        return [Math.round(bar.top - box('.header-player').bottom), box('.sidebar').top >= bar.bottom]; })()";
    std::thread::sleep(std::time::Duration::from_millis(500));
    report.equal("the bar of the studio stays below the player", browser.eval(gaps)?, json!([0, true]));
    report.equal("no errors in the pages", browser.errors.as_slice(), &[]);
    let outside = browser.refused.iter().find(|url| !url.starts_with("https://fonts.googleapis.com/"));
    report.equal("only the fonts are asked from outside", outside, None);
    Ok(())
}

pub fn contrast(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(1440, 900)?;
    let script = format!(
        "(() => {{ {TOOLS}
        const read = text => {{ const n = text.match(/[\\d.]+/g).map(Number);
            const k = text.startsWith('color(') ? 255 : 1;
            return [n[0] * k, n[1] * k, n[2] * k, n[3] ?? 1]; }};
        const over = (a, b) => [0, 1, 2].map(i => a[i] * a[3] + b[i] * (1 - a[3])).concat(1);
        const light = c => {{ const f = c.slice(0, 3).map(v => v / 255)
            .map(v => v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
            return 0.2126 * f[0] + 0.7152 * f[1] + 0.0722 * f[2]; }};
        const found = {{}};
        let count = 0;
        const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
        while (walker.nextNode()) {{
            const el = walker.currentNode.parentElement;
            if (!walker.currentNode.data.trim() || !seen(el)) continue;
            if (el.closest('[aria-hidden=true], :disabled, .theme-picker-menu, option')) continue;
            // Colours behind the text, from the nearest solid one up. Pictures cannot be judged.
            const layers = []; let picture = false, opacity = 1;
            for (let up = el; up; up = up.parentElement) {{
                const s = getComputedStyle(up); opacity *= s.opacity;
                if (up !== document.body && s.backgroundImage.includes('url(')) picture = true;
                const c = read(s.backgroundColor);
                if (c[3] > 0) layers.push(c);
                if (c[3] === 1) break;
            }}
            if (picture) continue;
            const back = layers.reverse().reduce((under, c) => over(c, under), [255, 255, 255, 1]);
            const style = getComputedStyle(el), ink = read(style.color);
            ink[3] *= opacity;
            const pair = [light(over(ink, back)), light(back)].sort((a, b) => b - a);
            const ratio = (pair[0] + 0.05) / (pair[1] + 0.05), size = parseFloat(style.fontSize);
            const large = size >= 24 || (size >= 18.66 && style.fontWeight >= 700);
            count++;
            if (ratio < (large ? 3 : 4.5) - 0.02) found[name(el)] = ratio.toFixed(2);
        }}
        return {{count, found}};
    }})()"
    );
    for theme in THEMES {
        for page in PAGES {
            browser.go(&lab.url("index.html"))?;
            browser.eval(&format!(
                "localStorage.setItem('sonic-sounds:theme:v1', '{{\"theme\":\"{theme}\"}}')"
            ))?;
            browser.open(&lab.url(page))?;
            browser.until("document.querySelector('.hp-meta-title').textContent !== '—'")?;
            std::thread::sleep(std::time::Duration::from_millis(60));
            let result = browser.eval(&script)?;
            report.check(
                format!("{theme} {page}: text was found"),
                result["count"].as_u64() > Some(5),
                &result,
            );
            report.equal(format!("{theme} {page}: contrast"), &result["found"], &json!({}));
        }
    }
    Ok(())
}

pub fn themes(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(390, 844)?;
    browser.open(&lab.url("albums.html"))?;
    let theme = "document.documentElement.dataset.theme";
    report.equal("the default theme", browser.eval(theme)?, json!("mixtape85"));
    let inside = "(() => { const b = document.querySelector('.theme-picker-menu').getBoundingClientRect();
        return b.left >= 0 && b.right <= innerWidth; })()";
    let mut colours = Vec::new();
    for name in THEMES {
        browser.click(".theme-picker-btn")?;
        browser.until("document.querySelector('.theme-picker.is-open')")?;
        report.check(format!("{name}: the menu fits"), browser.is(inside)?, "it does not");
        browser.click(&format!("[data-theme-id='{name}']"))?;
        browser.until(&format!("{theme} === '{name}'"))?;
        let marked = "[...document.querySelectorAll('.theme-picker-row[aria-selected=true]')]
            .map(row => row.dataset.themeId).join()";
        report.equal(format!("{name}: marked"), browser.eval(marked)?, json!(name));
        colours.push(browser.eval("getComputedStyle(document.body).backgroundColor")?);
        browser.open(&lab.url("library.html"))?;
        report.equal(format!("{name}: kept on another page"), browser.eval(theme)?, json!(name));
        browser.reload()?;
        report.equal(format!("{name}: kept after a reload"), browser.eval(theme)?, json!(name));
        // Before the module runs, or the page would flash in the wrong colours.
        report.check(
            format!("{name}: cassette"),
            browser.is("document.querySelector('.hp-cassette-art').offsetWidth === 78")?,
            "changed size",
        );
    }
    colours.sort_by_key(Value::to_string);
    colours.dedup();
    report.equal("each theme has its own background", colours.len(), THEMES.len());

    let place = "(() => { const b = document.querySelector('.theme-picker-btn').getBoundingClientRect();
        return [b.left + scrollX, b.top + scrollY].map(Math.round).join(); })()";
    let wait = || std::thread::sleep(std::time::Duration::from_millis(200));
    // The guide of the first visit scrolls the page.
    browser.eval("localStorage.setItem('studio-guide-seen', '1')")?;
    for page in ["library.html", "albums.html", "album.html?id=half-light-hours", "studio.html"] {
        browser.open(&lab.url(page))?;
        for width in [360, 390, 600, 720, 768, 844, 1024, 1100, 1280, 1440] {
            browser.size(width, 844)?;
            // Each system has its own fonts, and some are wider.
            for spacing in ["", "0.1em"] {
                let mut places = Vec::new();
                for text in ["…", "12 ALBUMS · 120 TRACKS"] {
                    // The sessions of the studio arrive late too.
                    browser.eval(&format!(
                        "document.querySelector('.topbar .pill > :last-child').textContent = '{text}';
                        document.querySelectorAll('.topbar .picker').forEach(picker =>
                            picker.replaceChildren(new Option('{text} · {text}')));
                        document.querySelectorAll('.topbar *').forEach(part =>
                            part.style.letterSpacing = '{spacing}')"
                    ))?;
                    places.push(browser.eval(place)?);
                }
                report.equal(
                    format!(
                        "{page} at {width}, letter spacing {spacing:?}: the button waits for the pointer"
                    ),
                    &places[0],
                    &places[1],
                );
            }
        }
    }

    // The open menu follows a button that moves all the same.
    let inside = "(() => { const b = document.querySelector('.theme-picker-menu').getBoundingClientRect();
        return b.left >= 0 && b.right <= innerWidth && b.top >= 0 && b.bottom <= innerHeight; })()";
    browser.size(390, 844)?;
    browser.open(&lab.url("library.html"))?;
    let widen = "document.querySelector('.topbar a.command').style.width";
    browser.eval(&format!("{widen} = '200px'"))?;
    browser.click(".theme-picker-btn")?;
    let before = browser.eval(place)?;
    browser.eval(&format!("{widen} = '40px'"))?;
    report.check("the button moves", browser.eval(place)? != before, "it stays, so nothing is tested");
    wait();
    report.check("the menu follows the button", browser.is(inside)?, "part of it is outside the window");
    browser.size(844, 390)?;
    wait();
    report.check("the menu fits after a rotation", browser.is(inside)?, "part of it is outside the window");
    browser.click("[data-theme-id='gruvbox-dark']")?;
    browser.until(&format!("{theme} === 'gruvbox-dark'"))?;

    browser.size(390, 844)?;
    browser.click(".theme-picker-btn")?;
    wait();
    let height = "document.querySelector('.theme-picker-menu').offsetHeight";
    let before = browser.eval(height)?;
    browser.eval("scrollTo(0, 200)")?;
    wait();
    report.equal("scrolling keeps the height of the menu", browser.eval(height)?, before);
    browser.eval("scrollTo(0, 0)")?;
    browser.key("Escape")?;
    browser.size(390, 844)?;

    browser.click(".theme-picker-btn")?;
    browser.key("ArrowDown")?;
    browser.key("Escape")?;
    report.check(
        "Escape closes the menu",
        !browser.is("document.querySelector('.theme-picker.is-open')")?,
        "open",
    );
    let focused = "document.activeElement.className";
    report.equal("focus returns to the button", browser.eval(focused)?, json!("theme-picker-btn"));

    for damaged in ["{\"theme\":\"no-such\"}", "{", "null"] {
        browser.eval(&format!("localStorage.setItem('sonic-sounds:theme:v1', {})", json!(damaged)))?;
        browser.reload()?;
        report.equal(format!("saved {damaged}"), browser.eval(theme)?, json!("mixtape85"));
    }
    Ok(())
}

/// Names for screen readers, headings, languages, ids and the visible focus.
pub fn names(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(1440, 900)?;
    for page in PAGES {
        browser.open(&lab.url(page))?;
        browser.until("document.querySelector('.hp-meta-title').textContent !== '—'")?;
        let found = browser.eval(&format!(
            "(() => {{ {TOOLS}
            const text = el => (el.getAttribute('aria-label') || el.labels?.[0]?.textContent || el.title ||
                el.textContent || '').trim();
            const all = selector => [...document.querySelectorAll(selector)];
            const ids = all('[id]').map(el => el.id), levels = all('h1,h2,h3,h4').filter(seen).map(h => +h.tagName[1]);
            return {{
                unnamed: all('button, a, input:not([type=hidden]), select, textarea, [role=slider], [role=dialog]')
                    .filter(el => !text(el) && !el.getAttribute('aria-labelledby')).map(name),
                images: all('img:not([alt])').map(name),
                repeated: ids.filter((id, i) => ids.indexOf(id) !== i),
                h1: levels.filter(level => level === 1).length,
                jumps: levels.filter((level, i) => i && level > levels[i - 1] + 1),
                landmarks: all('main').length,
                open: ['keys-open', 'lyrics-open', 'is-open'].filter(c => document.querySelector('.header-player.' + c)),
                handlers: all('*').filter(el => [...el.attributes].some(a => a.name.startsWith('on'))).map(name),
            }};
        }})()"
        ))?;
        for (what, wanted) in [
            ("unnamed", json!([])),
            ("images", json!([])),
            ("repeated", json!([])),
            ("h1", json!(1)),
            ("jumps", json!([])),
            ("landmarks", json!(1)),
            ("open", json!([])),
            ("handlers", json!([])),
        ] {
            report.equal(format!("{page}: {what}"), &found[what], &wanted);
        }
        for step in 1..=12 {
            browser.key("Tab")?;
            let outline = browser.eval(
                "(() => { const el = document.activeElement, s = getComputedStyle(el);
                return el === document.body || (s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) >= 2)
                    || s.boxShadow !== 'none' ? '' : el.outerHTML.slice(0, 90); })()",
            )?;
            report.equal(format!("{page}: focus is visible at step {step}"), outline, json!(""));
        }
    }
    Ok(())
}

pub fn media(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(794, 1123)?;
    for page in PAGES {
        browser.media(json!([]), "")?;
        browser.open(&lab.url(page))?;
        browser.media(json!([]), "print")?;
        let paper = browser.eval(
            "[getComputedStyle(document.body).backgroundColor, getComputedStyle(document.querySelector('h1')).color,
              getComputedStyle(document.querySelector('.header-player')).display]",
        )?;
        report.equal(format!("{page}: print"), paper, json!(["rgb(255, 255, 255)", "rgb(0, 0, 0)", "none"]));
        browser.media(json!([{"name": "prefers-reduced-motion", "value": "reduce"}]), "")?;
        let moving = browser.eval(
            "document.getAnimations().filter(a => a.effect.getComputedTiming().duration > 20).length",
        )?;
        report.equal(format!("{page}: reduced motion"), moving, json!(0));
    }
    Ok(())
}

/// The page must say what is wrong when the WebAssembly file is missing.
pub fn broken_build(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(390, 844)?;
    browser.call("Page.addScriptToEvaluateOnNewDocument", json!({
        "source": "WebAssembly.instantiateStreaming = () => Promise.reject(new Error('missing')); WebAssembly.instantiate = WebAssembly.instantiateStreaming;"
    }))?;
    browser.go(&lab.url("studio.html"))?;
    browser.until("document.querySelector('.boot-error')")?;
    let text = browser.text(".boot-error")?;
    report.check("the message has the command", text.contains("sonic-tools -- web"), text);
    Ok(())
}
