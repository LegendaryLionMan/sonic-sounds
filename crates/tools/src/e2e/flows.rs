//! Work done page by page, checked in the page and in the data.

use super::Report;
use super::lab::{ALBUM, Lab};
use crate::browser::Browser;
use anyhow::Result;
use serde_json::json;

pub fn new_album(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url("albums.html"))?;
    browser.until("document.querySelectorAll('.album-card').length >= 1")?;
    let hidden = "document.getElementById('new-album-modal').hidden";
    report.check("the form starts closed", browser.is(hidden)?, "open");
    for (way, selector) in [("×", "#modal-close-btn"), ("Cancel", "#modal-cancel-btn"), ("Escape", "")] {
        browser.click("#new-album-btn")?;
        report.check(format!("{way}: opens"), !browser.is(hidden)?, "closed");
        if selector.is_empty() {
            browser.key("Escape")?
        } else {
            browser.click(selector)?
        }
        report.check(format!("{way}: closes"), browser.is(hidden)?, "open");
    }
    let send = |browser: &mut Browser, id: &str| -> Result<()> {
        browser.fill("#new-album-form [name=id]", id)?;
        browser.fill("#new-album-form [name=title]", "Águas & <b>Sal</b>")?;
        browser.click("#new-album-form [type=submit]")
    };
    browser.click("#new-album-btn")?;
    send(&mut browser, ALBUM)?;
    browser.until("!document.getElementById('form-error').hidden")?;
    report.check("a repeated id is explained and the form stays", !browser.is(hidden)?, "closed");
    send(&mut browser, "aguas-e-sal")?;
    browser.until(hidden)?;
    browser.until("[...document.querySelectorAll('.album-card')].some(c => c.textContent.includes('Águas & <b>Sal</b>'))")?;
    let stored = lab.get("/api/albums/aguas-e-sal")?.json();
    report.equal("stored", stored["title"].clone(), json!("Águas & <b>Sal</b>"));
    report.equal("default artist", stored["primary_artist_id"].clone(), json!("maren-sol"));
    browser.errors.retain(|error| !error.contains("409"));
    report.equal("no errors", browser.errors.as_slice(), &[]);
    Ok(())
}

/// The next answer with this address waits, as on a slow computer. `window.held` tells how far it is.
fn hold(address: &str) -> String {
    format!(
        "(() => {{ const real = window.fetch; window.held = 0;
        window.fetch = async (...asked) => {{
            const old = !window.held && String(asked[0].url ?? asked[0]).includes('{address}');
            if (old) window.held = 1;
            const answer = await real(...asked);
            if (old) {{ await new Promise(go => setTimeout(go, 1500)); window.held = 2; }}
            return answer; }};
        window.dispatchEvent(new Event('focus')); }})()"
    )
}

pub fn studio(lab: &Lab, report: &mut Report) -> Result<()> {
    lab.close_sessions()?;
    let id = lab.session(ALBUM)?;
    lab.send(
        "POST",
        "/api/events",
        json!({"session_id": id, "role": "user", "kind": "chat", "content": "<i>olá</i>"}),
    )?;
    lab.send("POST", "/api/decisions", json!({"session_id": id, "code": "M03", "tier": "mandatory", "question": "Género?", "answer": "folk"}))?;
    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url(&format!("studio.html?guide=off&session={id}")))?;
    browser.until(&format!("document.getElementById('meta-session').textContent.includes({})", json!(id)))?;
    browser.until("document.querySelectorAll('.track-row').length === 10")?;
    report.equal("title", browser.text("#album-title")?, "Half-Light Hours".to_owned());
    report.equal("artist", browser.text("#album-artist")?, "maren-sol".to_owned());
    report.equal("twelve layers", browser.eval("document.querySelectorAll('.pipe-cell').length")?, json!(12));
    browser.until("document.querySelectorAll('.event-row').length >= 1 && document.querySelectorAll('.decision-card').length === 1")?;
    let text = browser.text("#event-list")?;
    report.check("text stays text", text.contains("<i>olá</i>"), text);
    let times = browser.is(
        "[...document.querySelectorAll('.track-row .t-meta')].every(t => /\\d:\\d\\d/.test(t.textContent))",
    )?;
    report.check("track lengths", times, "missing");

    let buttons = "['pause','resume','complete'].map(b => document.getElementById('btn-' + b).disabled)";
    report.equal("active", browser.eval(buttons)?, json!([false, true, false]));
    for (button, status, wanted) in
        [("pause", "paused", json!([true, false, false])), ("resume", "active", json!([false, true, false]))]
    {
        browser.click(&format!("#btn-{button}"))?;
        browser
            .until(&format!("document.getElementById('status-text').textContent.trim() === '{status}'"))?;
        report.equal(status, browser.eval(buttons)?, wanted);
        let stored = lab.get(&format!("/api/sessions/{id}"))?.json();
        report.equal(format!("{status} is stored"), stored["status"].clone(), json!(status));
    }

    // An answer that was asked for before the pause arrives after it.
    browser.eval(&hold("/decisions"))?;
    browser.until("window.held === 1")?;
    browser.click("#btn-pause")?;
    browser.until("document.getElementById('status-text').textContent.trim() === 'paused'")?;
    browser.until("window.held === 2")?;
    std::thread::sleep(std::time::Duration::from_millis(200));
    report.equal("a late answer does not undo the pause", browser.text("#status-text")?, "paused".to_owned());
    browser.reload()?;
    browser.until("!document.getElementById('btn-resume').disabled")?;
    browser.click("#btn-resume")?;
    browser.until("document.getElementById('status-text').textContent.trim() === 'active'")?;

    browser.click(".pipe-cell[data-layer='6'] .pipe-invoke")?;
    browser.until("document.querySelector(\".pipe-cell[data-layer='6']\").classList.contains('done')")?;
    let jobs = lab.get(&format!("/api/build/jobs?album_id={ALBUM}"))?.text();
    report.check("the layer ran", jobs.contains("06_cover_art") && jobs.contains("completed"), jobs);

    browser.click("#btn-complete")?;
    browser.until("document.getElementById('status-text').textContent.trim() === 'done'")?;
    report.equal("done", browser.eval(buttons)?, json!([true, true, true]));
    report.equal("no errors", browser.errors.as_slice(), &[]);
    lab.close_sessions()
}

pub fn guide(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(390, 844)?;
    let shown = "document.getElementById('guide-overlay')";
    browser.open(&lab.url("studio.html"))?;
    browser.until(shown)?;
    let fits = format!(
        "(() => {{ const b = {shown}.getBoundingClientRect(); return b.left >= 0 && b.right <= innerWidth && b.bottom <= innerHeight; }})()"
    );
    report.check("it fits", browser.is(&fits)?, "it does not");
    let first = browser.text("#guide-title")?;
    browser.click("#guide-next")?;
    report.check("next step", browser.text("#guide-title")? != first, &first);
    browser.click("#guide-skip")?;
    browser.until(&format!("!{shown}"))?;
    browser.reload()?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    report.check("seen once", !browser.is(shown)?, "it came back");
    browser.click("#help-btn")?;
    browser.until(shown)?;
    browser.open(&lab.url("studio.html?guide=off"))?;
    report.check("guide=off", !browser.is(shown)?, "shown");
    Ok(())
}

pub fn gallery(lab: &Lab, report: &mut Report) -> Result<()> {
    lab.close_sessions()?;
    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url("album.html?id=half-light-hours"))?;
    browser.until("document.querySelectorAll('.asset-tile').length === 6")?;
    report.equal(
        "video tile",
        browser.eval("document.querySelectorAll('.asset-tile .thumb.video').length")?,
        json!(1),
    );
    let open = "document.getElementById('asset-lightbox').classList.contains('is-open')";
    let count = browser.eval("document.querySelectorAll('.asset-tile').length")?.as_u64().unwrap_or(0);
    for index in 1..=count {
        browser.click(&format!(".asset-tile:nth-of-type({index})"))?;
        browser.until(open)?;
        browser.until("document.querySelector('.lb-stage video')?.readyState > 0 || document.querySelector('.lb-stage img')?.naturalWidth > 0 || document.querySelector('.lb-stage video')?.error")?;
        browser.key("Escape")?;
        browser.until(&format!("!{open}"))?;
        let focus = browser.eval("document.activeElement.classList.contains('asset-tile')")?;
        report.equal(format!("tile {index}: focus returns"), focus, json!(true));
    }
    browser.click(".asset-tile")?;
    browser.until(open)?;
    browser.click(".lb-close")?;
    report.check("× closes the preview", !browser.is(open)?, "open");
    browser.click("#open-session-btn")?;
    browser.until(
        "[...document.querySelectorAll('.session-row')].some(row => /active/.test(row.textContent))",
    )?;
    let sessions = lab.get(&format!("/api/albums/{ALBUM}/sessions"))?.list();
    let active = sessions.iter().filter(|session| session["status"] == "active").count();
    report.equal("a session was opened", active, 1);

    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url("albums.html"))?;
    browser.until("document.getElementById('status-text').textContent === '1 ACTIVE'")?;
    browser.eval(&hold("/api/sessions"))?;
    browser.until("window.held === 1")?;
    browser.click("[data-session-action='pause']")?;
    browser.until("document.getElementById('status-text').textContent === '0 ACTIVE'")?;
    browser.until("window.held === 2")?;
    std::thread::sleep(std::time::Duration::from_millis(200));
    let shown = browser.text("#status-text")?;
    report.equal("a late answer does not undo the pause of a card", shown, "0 ACTIVE".to_owned());

    browser.open(&lab.url("album.html?id=no-such"))?;
    browser.until("document.getElementById('album-title').textContent === 'failed to load'")?;
    report.check("an unknown album is explained", true, "");
    lab.close_sessions()
}

pub fn workspace(lab: &Lab, report: &mut Report) -> Result<()> {
    lab.close_sessions()?;
    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url("workspace.html"))?;
    browser.until("document.querySelectorAll('.ws-track-row').length === 10")?;
    report.equal(
        "twelve steps",
        browser.eval("document.querySelectorAll('.ws-layer-pill').length")?,
        json!(12),
    );
    browser.until("document.getElementById('ws-mmx-dot').classList.contains('is-ok')")?;

    // Lyrics: write, save, read from disk, warn about unsaved text.
    browser.click(".ws-track-row:nth-child(2) .ws-track-title")?;
    browser.until("document.getElementById('insp-track-title').textContent === 'Lease on a Vanishing'")?;
    browser.until("!document.getElementById('ws-lyrics-status').textContent.includes('Loading')")?;
    browser.fill("#ws-lyrics-editor", "Refrão à janela")?;
    browser.click("[data-tag='[Chorus]']")?;
    browser.click("#btn-save-lyrics")?;
    browser.until("/saved/i.test(document.getElementById('ws-lyrics-status').textContent)")?;
    let stored = lab.get(&format!("/api/tracks/{ALBUM}:02/lyrics"))?.json();
    let text = stored["markdown"].as_str().unwrap_or_default();
    report.check("lyrics are stored", text.contains("Refrão à janela") && text.contains("[Chorus]"), text);
    browser.fill("#ws-lyrics-editor", "rascunho")?;
    browser.click(".ws-track-row:nth-child(3) .ws-track-title")?;
    browser.until("document.getElementById('insp-track-title').textContent === 'Half-Light Hours'")?;
    report.check(
        "unsaved text is asked about",
        browser.dialogs.iter().any(|text| text.contains("unsaved")),
        "no question",
    );

    // A new album with its folders.
    browser.click("[data-view=create]")?;
    browser.click("[data-create-mode=custom]")?;
    browser.fill("#qc-title", "Maré Baixa")?;
    browser.fill("#qc-tracks", "Sal\nVento")?;
    browser.click("[data-style-chip]")?;
    browser.click("#qc-submit")?;
    browser.until("document.getElementById('ws-hero-title').textContent === 'Maré Baixa'")?;
    let album = lab.get("/api/albums")?.list().into_iter().find(|album| album["title"] == "Maré Baixa");
    let id = album.map(|album| album["id"].as_str().unwrap_or_default().to_owned()).unwrap_or_default();
    let folders = std::fs::read_dir(lab.data.join("albums").join(&id))
        .map(|entries| entries.flatten().filter(|entry| entry.path().is_dir()).count());
    report.equal("twelve folders on disk", folders.unwrap_or(0), 12);
    browser.click("[data-view=vault]")?;
    browser.until("document.querySelectorAll('.ws-folder-btn').length === 12")?;
    browser.click("[data-view=studio]")?;
    browser.until("document.querySelectorAll('.ws-track-row').length === 2")?;

    browser.click(&format!("[data-select-album='{ALBUM}']"))?;
    browser.until("document.querySelectorAll('.ws-track-row').length === 10")?;
    browser.click("[data-layer-id='06_cover_art']")?;
    browser.click("#btn-run-layer")?;
    browser
        .until("/#\\d+|queued|started/i.test(document.getElementById('ws-pipeline-status').textContent)")?;
    browser.click("[data-inspector-tab=activity]")?;
    browser.until("document.getElementById('ws-events-feed').textContent.includes('06_cover_art')")?;
    report.check("the build shows in the activity", true, "");

    browser.click("[data-view=library]")?;
    browser.until("document.querySelectorAll('.ws-lib-card').length >= 2")?;
    browser.fill("#lib-search", "maré")?;
    browser.until("document.querySelectorAll('.ws-lib-card').length === 1")?;
    report.check("the library filters", true, "");
    report.equal("no errors", browser.errors.as_slice(), &[]);
    lab.close_sessions()
}

pub fn library(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url("library.html"))?;
    browser.until("document.querySelectorAll('#shell-grid .card').length >= 1")?;
    let count = lab.get("/api/albums")?.list().len();
    report.equal(
        "a card for each album",
        browser.eval("document.querySelectorAll('#shell-grid .card').length")?,
        json!(count),
    );
    let links =
        browser.eval("[...document.querySelectorAll('#shell-grid a')].map(a => a.getAttribute('href'))")?;
    for link in links.as_array().into_iter().flatten().filter_map(|link| link.as_str()) {
        report.equal(link, lab.get(link)?.status, 200);
    }
    for page in super::PAGES {
        browser.open(&lab.url(page))?;
        let links = browser
            .eval("[...document.querySelectorAll('a[href^=\"/\"]')].map(a => a.getAttribute('href'))")?;
        for link in links.as_array().into_iter().flatten().filter_map(|link| link.as_str()) {
            report.equal(format!("{page} → {link}"), lab.get(link)?.status, 200);
        }
    }
    Ok(())
}

pub fn intake(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url("intake.html"))?;
    let off = "document.getElementById('generateBtn').disabled";
    let counter = "#mandatoryResolved";
    report.check("nothing to export yet", browser.is(off)?, "enabled");
    let enter = |browser: &mut Browser, name: &str, value: &str| {
        browser.eval(&format!(
            "(() => {{ const el = document.querySelector('[name={name}]'); el.value = {};
             if (!el.value) el.selectedIndex = 1;
             for (const kind of ['input', 'change']) el.dispatchEvent(new Event(kind, {{bubbles: true}})); }})()",
            json!(value)
        ))
    };
    let answers = [
        ("M01_concept", "memory journal"),
        ("M02_scope", "album"),
        ("M03_genre", "dream-folk"),
        ("M04_ref1", "Uma Banda"),
        ("M05_approach", "solo"),
        ("M06_languages", "English"),
        ("M07_runtime", "standard"),
        ("M08_artist", "Artista de Teste"),
        ("R09_title", "Álbum de Teste"),
    ];
    for (name, value) in answers {
        enter(&mut browser, name, value)?;
    }
    browser.until(&format!("!{off}"))?;
    let text = browser.text(counter)?;
    report.check("nine of nine", text.contains("9 of 9"), text);
    browser.until("Object.keys(localStorage).some(k => k.startsWith('sonic-sounds.intake.'))")?;
    enter(&mut browser, "M08_artist", "")?;
    browser.until(off)?;
    enter(&mut browser, "M08_artist", "Artista de Teste")?;
    browser.until("Object.keys(localStorage).some(k => k.includes('artista-de-teste') || JSON.parse(localStorage.getItem(k)).data?.M08_artist === 'Artista de Teste')")?;
    std::thread::sleep(std::time::Duration::from_millis(900));
    browser.reload()?;
    if browser.eval("document.querySelector('[name=M01_concept]').value")? != "memory journal" {
        browser.click("#hydrateBtn")?;
    }
    browser.until("document.querySelector('[name=M01_concept]').value === 'memory journal'")?;
    browser.until(&format!("!{off}"))?;
    report.check("the answers come back", true, "");
    // Chrome loses the folder when its name has accents and the system has no UTF-8 locale.
    let folder = tempfile::tempdir()?;
    browser
        .call("Browser.setDownloadBehavior", json!({"behavior": "allow", "downloadPath": folder.path()}))?;
    browser.click("#generateBtn")?;
    browser.until("document.getElementById('confirmationCard').classList.contains('is-shown')")?;
    let name = browser.text("#downloadFileName")?;
    let file = folder.path().join(name.rsplit('/').next().unwrap_or_default());
    let start = std::time::Instant::now();
    while !file.is_file() && start.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let brief: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap_or_default()).unwrap_or_default();
    report.check("the file holds the answers", brief.to_string().contains("memory journal"), &name);
    report.equal("no errors", browser.errors.as_slice(), &[]);
    Ok(())
}

pub fn dashboard(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(1440, 900)?;
    for turn in ["first", "second"] {
        browser.open(&lab.url("dashboard.html"))?;
        browser.until("document.querySelectorAll('.layer-card').length === 12")?;
        report.equal(
            format!("{turn} time: progress"),
            browser.eval("document.querySelectorAll('.progress-bar .seg').length")?,
            json!(12),
        );
    }
    report.check(
        "it says how often it reads",
        browser.text("#body")?.contains("polling every 30s"),
        "missing",
    );
    report.equal("no errors", browser.errors.as_slice(), &[]);
    Ok(())
}

/// Requests fail while the page is open, as when the daemon is stopped.
pub fn offline(lab: &Lab, report: &mut Report) -> Result<()> {
    let mut browser = Browser::new(1440, 900)?;
    browser.open(&lab.url("workspace.html"))?;
    browser.until("document.querySelectorAll('.ws-track-row').length === 10")?;
    browser.until("document.getElementById('ws-lyrics-editor').value !== ''")?;
    browser.call("Fetch.disable", json!({}))?;
    browser.call("Network.enable", json!({}))?;
    browser.call(
        "Network.emulateNetworkConditions",
        json!({"offline": true, "latency": 0, "downloadThroughput": 0, "uploadThroughput": 0}),
    )?;
    browser.fill("#ws-lyrics-editor", "texto por guardar")?;
    browser.click("#btn-save-lyrics")?;
    browser.until("/fail|error|not/i.test(document.getElementById('ws-lyrics-status').textContent)")?;
    let kept = browser.eval("document.getElementById('ws-lyrics-editor').value")?;
    report.equal("the text is not lost", kept, json!("texto por guardar"));
    let exceptions: Vec<_> = browser.errors.iter().filter(|error| error.contains("panicked")).collect();
    report.check("no crash", exceptions.is_empty(), format_args!("{exceptions:?}"));
    Ok(())
}
