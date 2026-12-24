//! The header player with real sound files.

use super::Report;
use super::lab::{FIRST_TRACK_SECONDS, Lab};
use crate::browser::Browser;
use anyhow::Result;
use serde_json::json;

const AUDIO: &str = "document.getElementById('hp-audio')";

fn action(name: &str) -> String {
    format!(".header-player [data-action='{name}']")
}

fn playing(browser: &mut Browser) -> Result<()> {
    browser.until(&format!("!{AUDIO}.paused && {AUDIO}.currentTime > 0"))
}

/// A page with the example album in the player and nothing playing.
fn fresh(lab: &Lab, page: &str) -> Result<Browser> {
    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url(page))?;
    // Another suite may create albums at the same time.
    browser.until("window.HeaderPlayer.getState().albumId")?;
    browser.eval("window.HeaderPlayer.loadAlbum('half-light-hours')")?;
    browser.until("window.HeaderPlayer.getState().tracks?.length === 10")?;
    Ok(browser)
}

fn time(browser: &mut Browser) -> Result<f64> {
    Ok(browser.eval(&format!("{AUDIO}.currentTime"))?.as_f64().unwrap_or(-1.0))
}

fn current(browser: &mut Browser) -> Result<i64> {
    Ok(browser.eval("window.HeaderPlayer.getState().currentIdx")?.as_i64().unwrap_or(-9))
}

pub fn controls(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = fresh(lab, "albums.html")?;
    let label = |browser: &mut Browser, name: &str| {
        browser.eval(&format!("document.querySelector(\"{}\").title", action(name)))
    };
    report.equal("symbol before", browser.text(&action("play"))?, "▷".to_owned());
    browser.click(&action("play"))?;
    playing(&mut browser)?;
    report.equal("symbol while playing", browser.text(&action("play"))?, "⏸".to_owned());
    report.equal("first track", browser.text(".hp-meta-title")?, "Dusk Index".to_owned());
    browser.click(&action("seek-fwd"))?;
    let ahead = time(&mut browser)?;
    report.check("+15 s", (15.0..18.0).contains(&ahead), ahead);
    browser.click(&action("seek-back"))?;
    let back = time(&mut browser)?;
    report.check("−15 s", back < 4.0, back);
    browser.click(&action("next"))?;
    browser.until("window.HeaderPlayer.getState().currentIdx === 1")?;
    playing(&mut browser)?;
    browser.click(&action("prev"))?;
    browser.until("window.HeaderPlayer.getState().currentIdx === 0")?;
    browser.click(&action("play"))?;
    browser
        .until(&format!("{AUDIO}.paused && document.querySelector('.hp-btn-play').textContent === '▷'"))?;
    report.check("symbol when paused", true, "");

    for wanted in ["Repeat: album", "Repeat: one", "Repeat: off"] {
        browser.click(&action("repeat"))?;
        report.equal("repeat", label(&mut browser, "repeat")?, json!(wanted));
    }
    for wanted in ["Shuffle: on", "Shuffle: off"] {
        browser.click(&action("shuffle"))?;
        report.equal("shuffle", label(&mut browser, "shuffle")?, json!(wanted));
    }
    for minutes in [15, 30, 60] {
        browser.click(&action("sleep"))?;
        let title = label(&mut browser, "sleep")?.to_string();
        report.check(format!("sleep {minutes}"), title.contains(&format!("{minutes} min")), title);
        report.equal("the clock stays", browser.text(&action("sleep"))?, "⏱".to_owned());
        let lit = browser.is(&format!("document.querySelector(\"{}.is-active\")", action("sleep")))?;
        report.check("the clock is lit", lit, "it is not");
    }
    browser.click(&action("sleep"))?;
    report.equal("sleep off", label(&mut browser, "sleep")?, json!("Sleep timer (off)"));

    let silent = format!("{AUDIO}.muted || {AUDIO}.volume === 0");
    let slider = "document.querySelector('.hp-vol').value";
    let before = browser.eval(slider)?;
    browser.click(&action("mute"))?;
    report.check("mute", browser.is(&silent)?, "still sounding");
    report.equal("the slider keeps its place", browser.eval(slider)?, before);
    browser.click(&action("mute"))?;
    report.check("unmute", !browser.is(&silent)?, "still silent");
    browser.eval("(() => { const v = document.querySelector('.hp-vol'); v.value = 0.3; v.dispatchEvent(new Event('input', {bubbles: true})); })()")?;
    report.equal("volume", browser.eval(&format!("{AUDIO}.volume.toFixed(2)"))?, json!("0.30"));
    let bar = "document.querySelector('.hp-vol').style.getPropertyValue('--vol-pct')";
    report.equal("the bar follows the volume", browser.eval(bar)?, json!("30.0%"));
    report.equal("no errors", browser.errors.as_slice(), &[]);
    Ok(())
}

pub fn keyboard(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = fresh(lab, "library.html")?;
    let state = "window.HeaderPlayer.getState()";
    browser.key(" ")?;
    playing(&mut browser)?;
    browser.key(" ")?;
    browser.until(&format!("{AUDIO}.paused"))?;
    report.check("Space plays and pauses", true, "");
    browser.key("ArrowRight")?;
    browser.until(&format!("{state}.currentIdx === 1"))?;
    browser.key("ArrowLeft")?;
    browser.until(&format!("{state}.currentIdx === 0"))?;
    playing(&mut browser)?;
    browser.key(" ")?;
    browser.key(".")?;
    let ahead = time(&mut browser)?;
    report.check("full stop goes 15 s ahead", ahead >= 15.0, ahead);
    browser.key(",")?;
    let back = time(&mut browser)?;
    report.check("comma goes 15 s back", back < ahead - 10.0, back);
    let volume = format!("Math.round({AUDIO}.volume * 100)");
    let before = browser.eval(&volume)?.as_f64().unwrap_or(0.0);
    browser.key("ArrowUp")?;
    report.equal("↑", browser.eval(&volume)?.as_f64(), Some(before + 5.0));
    browser.key("ArrowDown")?;
    report.equal("↓", browser.eval(&volume)?.as_f64(), Some(before));
    for (key, class) in [("l", "lyrics-open"), ("t", "is-open"), ("?", "keys-open")] {
        let open = format!("document.querySelector('.header-player.{class}')");
        browser.key(key)?;
        report.check(format!("{key} opens its panel"), browser.is(&open)?, "closed");
        browser.key("Escape")?;
        report.check(format!("Escape closes {class}"), !browser.is(&open)?, "open");
    }
    for (key, selector) in [("m", "mute"), ("r", "repeat"), ("s", "shuffle")] {
        let title = format!("document.querySelector(\"{}\").title", action(selector));
        let before = browser.eval(&title)?;
        browser.key(key)?;
        report.check(format!("{key} changes {selector}"), browser.eval(&title)? != before, &before);
        browser.key(key)?;
    }
    browser.key("+")?;
    report.equal("+", browser.eval(&format!("{AUDIO}.playbackRate"))?, json!(1.25));
    browser.key("-")?;
    report.equal("−", browser.eval(&format!("{AUDIO}.playbackRate"))?, json!(1));
    browser.key("i")?;
    let left = browser.text("[data-role=cur]")?;
    report.check("i shows the time left", left.starts_with(['-', '−']), &left);
    browser.key("i")?;

    // A shortcut must not fire while a person writes.
    browser.open(&lab.url("workspace.html"))?;
    browser.click("[data-view=create]")?;
    browser.fill("#qc-title", "")?;
    for key in ["m", "s", "?", " "] {
        browser.key(key)?;
    }
    report.equal(
        "typing goes to the field",
        browser.eval("document.getElementById('qc-title').value")?,
        json!("ms? "),
    );
    let quiet =
        browser.is(&format!("{AUDIO}.paused && !{AUDIO}.muted && !document.querySelector('.keys-open')"))?;
    report.check("typing does not control the player", quiet, "it does");
    Ok(())
}

pub fn seeking(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = fresh(lab, "studio.html?guide=off")?;
    browser.click(&action("play"))?;
    playing(&mut browser)?;
    browser.click(".hp-seek")?;
    let half = f64::from(FIRST_TRACK_SECONDS) / 2.0;
    let place = time(&mut browser)?;
    report.check("a click in the middle", (place - half).abs() < 3.0, place);
    browser.eval("document.querySelector('.hp-seek').focus()")?;
    browser.key("ArrowRight")?;
    let further = time(&mut browser)?;
    report.check("→ on the bar", further >= place + 4.0 && further < place + 9.0, further);
    browser.key("Home")?;
    let start = time(&mut browser)?;
    report.check("Home", start < 2.0, start);

    // A/B: from 10 s to 11 s.
    browser.eval("document.activeElement.blur()")?;
    browser.eval(&format!("{AUDIO}.currentTime = 10"))?;
    browser.key("[")?;
    browser.eval(&format!("{AUDIO}.currentTime = 11.2"))?;
    browser.key("]")?;
    std::thread::sleep(std::time::Duration::from_millis(1800));
    let inside = time(&mut browser)?;
    report.check("the A/B loop goes round", (9.9..11.6).contains(&inside), inside);
    browser.key("]")?;
    browser.eval(&format!("{AUDIO}.currentTime = 12"))?;
    std::thread::sleep(std::time::Duration::from_millis(400));
    let outside = time(&mut browser)?;
    report.check("] again ends it", outside > 12.0, outside);

    let to_end = format!("{AUDIO}.currentTime = {AUDIO}.duration - 0.2");
    browser.eval(&to_end)?;
    browser.until("window.HeaderPlayer.getState().currentIdx === 1")?;
    playing(&mut browser)?;
    report.check("the next track starts by itself", true, "");
    browser.key("r")?;
    browser.key("r")?;
    browser.eval(&to_end)?;
    std::thread::sleep(std::time::Duration::from_millis(700));
    let (index, place) = (current(&mut browser)?, time(&mut browser)?);
    report.check("repeat one", index == 1 && place < 2.0, format_args!("track {index}, {place} s"));
    browser.key("r")?;
    browser.eval("window.HeaderPlayer.playTrack(9)")?;
    browser.until("window.HeaderPlayer.getState().currentIdx === 9")?;
    playing(&mut browser)?;
    browser.eval(&to_end)?;
    browser.until(&format!("{AUDIO}.paused"))?;
    report.equal("the album ends", current(&mut browser)?, 9);
    report.equal("no errors", browser.errors.as_slice(), &[]);
    Ok(())
}

pub fn persistence(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = fresh(lab, "albums.html")?;
    browser.click(&action("play"))?;
    playing(&mut browser)?;
    browser.eval(&format!("{AUDIO}.currentTime = 40"))?;
    for name in ["sleep", "mute", "shuffle"] {
        browser.click(&action(name))?;
    }
    for page in ["library.html", "workspace.html", "intake.html"] {
        browser.open(&lab.url(page))?;
        browser.until(&format!("{AUDIO}.readyState > 0 && {AUDIO}.currentTime >= 39"))?;
        let kept = browser.eval(&format!(
            "[window.HeaderPlayer.getState().currentIdx, {AUDIO}.muted,
              document.querySelector('[data-action=shuffle]').title,
              document.querySelector('[data-action=sleep]').title.includes('min remaining')]"
        ))?;
        report.equal(format!("{page}: kept"), kept, json!([0, true, "Shuffle: on", true]));
        let place = time(&mut browser)?;
        report.check(format!("{page}: place"), (39.0..60.0).contains(&place), place);
    }
    for damaged in ["{", "null", "{\"currentIdx\":99,\"volume\":\"x\"}"] {
        browser
            .eval(&format!("localStorage.setItem('sonic-sounds:header-player:v1', {})", json!(damaged)))?;
        browser.open(&lab.url("albums.html"))?;
        browser.until("window.HeaderPlayer.getState().tracks?.length > 0")?;
    }
    report.equal("a damaged record does no harm", browser.errors.as_slice(), &[]);
    Ok(())
}

pub fn panels(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = fresh(lab, "studio.html?guide=off")?;
    for (width, height) in [(1440, 900), (390, 844), (844, 390)] {
        browser.size(width, height)?;
        for (panel, class, key) in [
            ("hp-lyrics-panel", "lyrics-open", "l"),
            ("hp-tracklist-panel", "is-open", "t"),
            ("hp-keys-panel", "keys-open", "?"),
        ] {
            let hidden =
                format!("getComputedStyle(document.querySelector('.{panel}')).visibility === 'hidden'");
            browser.until(&hidden)?;
            browser.key(key)?;
            browser.until(&format!("!({hidden})"))?;
            std::thread::sleep(std::time::Duration::from_millis(60));
            let place = browser.eval(&format!(
                "(() => {{ const b = document.querySelector('.{panel}').getBoundingClientRect(),
                    bar = document.querySelector('.hp-transport').getBoundingClientRect();
                return b.left >= 0 && b.right <= innerWidth + 0.5 && b.bottom <= innerHeight + 0.5 &&
                    ('{class}' === 'keys-open' || b.top >= bar.bottom); }})()"
            ))?;
            report.equal(format!("{panel} fits {width}×{height}"), place, json!(true));
            browser.key("Escape")?;
        }
    }
    browser.size(1440, 900)?;
    browser.click(&action("toggle-list"))?;
    browser.until("document.querySelectorAll('.hp-track-item').length === 10")?;
    browser.click(".hp-track-item[data-track-idx='2']")?;
    browser.until("window.HeaderPlayer.getState().currentIdx === 2")?;
    playing(&mut browser)?;
    report.equal("a track of the list plays", browser.text(".hp-meta-title")?, "Half-Light Hours".to_owned());
    browser.key("Escape")?;
    browser.eval("window.HeaderPlayer.playTrack(0)")?;
    browser.key("l")?;
    browser
        .until("document.querySelector('[data-role=lyrics-body]').textContent.includes('não me esqueças')")?;
    report.check("the lyrics are shown", true, "");
    browser.key("Escape")?;
    browser.click("[data-open-keys]")?;
    report.check(
        "the ⌘K button works",
        browser.is("document.querySelector('.header-player.keys-open')")?,
        "closed",
    );
    Ok(())
}

/// Page controls drive the header player. There is never a second sound.
pub fn single(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = fresh(lab, "library.html")?;
    let sounding = "[...document.querySelectorAll('audio, video')].filter(m => !m.paused).length";
    browser.until("document.querySelectorAll('.lib-track').length === 10")?;
    browser.click(".lib-track[data-track-i='1'] .lib-track-play")?;
    playing(&mut browser)?;
    report.equal("library: one sound", browser.eval(sounding)?, json!(1));
    report.equal("library: same track in the bar", current(&mut browser)?, 1);
    browser.open(&lab.url("album.html?id=half-light-hours"))?;
    browser.until("document.querySelectorAll('.track-row-full').length === 10")?;
    browser.click(".track-row-full:nth-child(4) .t-play")?;
    browser.until("window.HeaderPlayer.getState().currentIdx === 3")?;
    playing(&mut browser)?;
    report.equal("album: one sound", browser.eval(sounding)?, json!(1));
    browser.click(&action("play"))?;
    browser.until(
        "document.querySelector('.track-row-full:nth-child(4) .t-play').dataset.playing === 'false'",
    )?;
    report.check("album: the row follows the bar", true, "");
    // Views change inside the workspace: the bar must stay the same element and keep playing.
    browser.open(&lab.url("workspace.html"))?;
    browser.until("document.querySelectorAll('.ws-track-row').length === 10")?;
    browser.click(".ws-track-row:nth-child(1) [data-play-track]")?;
    playing(&mut browser)?;
    browser.eval("document.querySelector('.header-player').dataset.mine = '1'")?;
    for view in ["create", "library", "vault", "studio"] {
        browser.click(&format!("[data-view={view}]"))?;
        let same = browser.eval(&format!(
            "[document.querySelectorAll('.header-player').length, document.querySelectorAll('audio').length,
              document.querySelector('.header-player').dataset.mine, {AUDIO}.paused]"
        ))?;
        report.equal(format!("{view}: the same player goes on"), same, json!([1, 1, "1", false]));
    }
    Ok(())
}
