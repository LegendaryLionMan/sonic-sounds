//! `workspace.html`: albums, pipeline, create deck, library and vault around one album.

use super::cover;
use crate::text::{bytes, duration, encode, esc, field, first, items, or};
use crate::{dom, player};
use serde_json::{Value, json};
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement, HtmlTextAreaElement, KeyboardEvent};

/// Pipeline step: id on the page, name, folder of its files and the layer the runner builds.
struct Step {
    id: &'static str,
    name: &'static str,
    folder: &'static str,
    layer: Option<&'static str>,
}

const fn step(id: &'static str, name: &'static str, folder: &'static str, layer: &'static str) -> Step {
    Step { id, name, folder, layer: if layer.is_empty() { None } else { Some(layer) } }
}

const STEPS: [Step; 12] = [
    step("01_brief", "Concept Brief", "scripts", "01_brief"),
    step("02_lyrics", "Lyrics & Prompts", "lyrics", "02_lyrics_drafts"),
    step("03_music", "Music Generation", "music", "05_instrumental"),
    step("04_mastering", "Loudness Master", "music", "08_audio_mastering"),
    step("05_lrc", "Synced LRC", "lyrics-lrc", ""),
    step("06_cover_art", "Cover Art", "cover-art", "06_cover_art"),
    step("07_cassette", "Cassette Sticker", "merch", "07_cassette_sticker"),
    step("08_posters", "Posters", "posters", ""),
    step("09_social", "Social Kit", "social", ""),
    step("10_spotify", "Spotify Canvas", "spotify", ""),
    step("11_press", "Press / EPK", "press", "11_press_kit"),
    step("12_finalize", "ID3 & Release", "press", "12_finalize"),
];

const CHIPS: [&str; 10] = [
    "Dream Pop",
    "Cassette Warmth",
    "Synthwave Nocturne",
    "Sho-gaze Reverb",
    "Indie Acoustic",
    "Motorik Pulse",
    "Midnight Rhodes",
    "Warm Tape Hiss",
    "Wistful Vocal",
    "Coastal Noir",
];

/// Card of the MiniMax workbench: what it makes, model, command and pipeline step.
const TOOLS: [[&str; 4]; 6] = [
    ["Text & Lyrics", "MiniMax-M3.1-Flash", "mmx text chat", "02_lyrics"],
    ["Cover & Merch", "MiniMax-H3-Image", "mmx image generate", "06_cover_art"],
    ["Canvas & Video", "MiniMax-H3 (4-15s)", "mmx video generate", "10_spotify"],
    ["LRC Alignment", "asr-1.0", "mmx speech transcribe", "05_lrc"],
    ["Podcast & Speech", "speech-2.8-hd", "mmx speech synthesize", "11_press"],
    ["QA Vision & Search", "mmx vision + search", "mmx vision describe", "06_cover_art"],
];

const FOLDERS: [&str; 12] = [
    "cover-art",
    "lyrics",
    "lyrics-lrc",
    "merch",
    "music",
    "posters",
    "press",
    "prompts",
    "scripts",
    "social",
    "spotify",
    "videos",
];

fn muted(text: &str) -> String {
    format!("<span class=\"ws-muted\">{}</span>", esc(text))
}

fn steps(selected: &str) -> String {
    STEPS
        .iter()
        .map(|step| {
            let on = step.id == selected;
            format!(
                "<button type=\"button\" class=\"ws-layer-pill{}\" data-layer-id=\"{id}\" aria-pressed=\"{on}\">\
                 <span class=\"ws-layer-id\">{id}</span><span class=\"ws-layer-name\">{}</span>\
                 <span class=\"ws-layer-folder\">/{}/</span></button>",
                if on { " is-selected" } else { "" },
                esc(step.name),
                step.folder,
                id = step.id,
            )
        })
        .collect()
}

fn chips(selected: &[&str]) -> String {
    let chip = |chip: &&str| {
        let on = selected.contains(chip);
        format!(
            "<button type=\"button\" class=\"ws-chip{}\" data-style-chip=\"{chip}\" aria-pressed=\"{on}\">{chip}</button>",
            if on { " is-active" } else { "" }
        )
    };
    CHIPS.iter().map(chip).collect()
}

fn dna_of(chips: &[&str]) -> String {
    chips.iter().map(|chip| chip.to_lowercase().replace(' ', "-")).collect::<Vec<_>>().join(", ")
}

fn tools() -> String {
    TOOLS
        .iter()
        .map(|[what, model, command, step]| {
            format!(
                "<div class=\"ws-mmx-card\"><span class=\"ws-mmx-model\">{model}</span><h3>{}</h3>\
                 <code>{command}</code><button type=\"button\" class=\"ws-btn\" data-jump-layer=\"{step}\">\
                 Open {step}</button></div>",
                esc(what)
            )
        })
        .collect()
}

/// Status and artist of an album.
fn about(album: &Value) -> String {
    let parts = [or(field(album, "status"), "active"), field(album, "primary_artist_id")];
    esc(parts.join(" · ").trim_end_matches(" · "))
}

fn album_list(albums: &[Value], selected: &str) -> String {
    if albums.is_empty() {
        return muted("No albums yet.");
    }
    let row = |album: &Value| {
        let id = field(album, "id");
        format!(
            "<button type=\"button\" class=\"ws-album-item{}\" data-select-album=\"{}\" aria-pressed=\"{}\">\
             <img class=\"ws-album-thumb\" src=\"{}\" alt=\"\"><span class=\"ws-album-meta\">\
             <span class=\"ws-album-meta-title\">{}</span><span class=\"ws-album-meta-sub\">{}</span></span></button>",
            if id == selected { " is-active" } else { "" },
            esc(&id),
            id == selected,
            cover(&id),
            esc(&field(album, "title")),
            about(album),
        )
    };
    albums.iter().map(row).collect()
}

/// The locked style of an album in one line. It is JSON for seeded albums and plain text for new ones.
fn sonic_dna(raw: &str) -> String {
    if raw.trim().is_empty() {
        return "Click Create Deck to refine Sonic DNA (M09).".into();
    }
    let parsed: Value = serde_json::from_str(raw).unwrap_or_default();
    let parts: Vec<_> = ["genre", "tempoProfile", "mood", "instruments"]
        .iter()
        .map(|key| field(&parsed, key))
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() { raw.into() } else { parts.join(" · ") }
}

fn library(albums: &[Value], search: &str, status: &str) -> String {
    let search = search.trim().to_lowercase();
    let wanted = |album: &&Value| {
        (status == "all" || field(album, "status") == status)
            && ["title", "id", "m09_sonic_dna"]
                .iter()
                .any(|key| field(album, key).to_lowercase().contains(&search))
    };
    let card = |album: &Value| {
        let id = field(album, "id");
        let dna: String = sonic_dna(&field(album, "m09_sonic_dna")).chars().take(110).collect();
        format!(
            "<article class=\"ws-lib-card\"><img class=\"ws-lib-cover\" src=\"{}\" alt=\"{title}\" loading=\"lazy\">\
             <div><h3 class=\"ws-lib-title\">{title}</h3><div class=\"ws-muted\">{}</div></div>\
             <p class=\"ws-muted ws-lib-dna\">{}</p><div class=\"ws-row\">\
             <button type=\"button\" class=\"ws-btn ws-btn-primary\" data-lib-play=\"{id}\">▷ Play</button>\
             <button type=\"button\" class=\"ws-btn\" data-lib-vault=\"{id}\">Vault</button></div></article>",
            cover(&id),
            about(album),
            esc(&dna),
            title = esc(&field(album, "title")),
            id = esc(&id),
        )
    };
    let cards: String = albums.iter().filter(wanted).map(card).collect();
    if cards.is_empty() { muted("No matching albums.") } else { cards }
}

fn number(track: &Value, index: usize) -> String {
    format!("{:02}", track["track_num"].as_u64().unwrap_or(index as u64 + 1))
}

fn track_rows(tracks: &[Value], selected: &str) -> String {
    if tracks.is_empty() {
        return muted("No tracks for this album yet. Add tracks in Create Deck or run Layer 03.");
    }
    let row = |(i, track): (usize, &Value)| {
        let id = field(track, "id");
        format!(
            "<div class=\"ws-track-row{}\" data-track-id=\"{}\"><span class=\"ws-track-num\">{}</span>\
             <button type=\"button\" class=\"ws-track-title\" aria-pressed=\"{}\">{title}</button>\
             <span class=\"ws-track-mood\">{}</span><span class=\"ws-track-dur\">{}</span>\
             <button type=\"button\" class=\"ws-btn ws-btn-icon\" data-play-track=\"{}\" aria-label=\"Play {title}\">▷\
             </button></div>",
            if id == selected { " is-selected" } else { "" },
            esc(&id),
            number(track, i),
            id == selected,
            esc(&or(field(track, "mood"), "studio")),
            duration(track, "--:--"),
            esc(&id),
            title = esc(&field(track, "title")),
        )
    };
    tracks.iter().enumerate().map(row).collect()
}

fn folder_buttons(inventory: &Value, selected: &str) -> String {
    let button = |folder: &&str| {
        let on = *folder == selected;
        format!(
            "<button type=\"button\" class=\"ws-folder-btn{}\" data-vault-folder=\"{folder}\" aria-pressed=\"{on}\">\
             <span>{folder}/</span><span class=\"ws-badge\">{}</span></button>",
            if on { " is-active" } else { "" },
            inventory["folders"][folder]["count"].as_u64().unwrap_or(0),
        )
    };
    FOLDERS.iter().map(button).collect()
}

fn file_rows(inventory: &Value, folder: &str, selected: &str) -> String {
    let files = items(&inventory["folders"][folder]["files"]);
    if files.is_empty() {
        return muted("Folder empty. Click \"Scaffold 12 Folders\" or generate assets.");
    }
    let row = |file: &Value| {
        let path = field(file, "rel_path");
        format!(
            "<button type=\"button\" class=\"ws-file-row{}\" data-preview-rel=\"{}\" data-preview-ext=\"{}\">\
             <span class=\"ws-file-name\">{}</span><span class=\"ws-muted\">{}</span></button>",
            if path == selected { " is-active" } else { "" },
            esc(&path),
            esc(&field(file, "ext")),
            esc(&field(file, "name")),
            bytes(file["size"].as_f64().unwrap_or(0.0)),
        )
    };
    files.iter().map(row).collect()
}

/// Preview of a vault file. `None` means text that must be read first.
fn preview(address: &str, path: &str, kind: &str) -> Option<String> {
    let (address, path) = (esc(address), esc(path));
    Some(match kind {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => format!(
            "<img class=\"ws-preview-img\" src=\"{address}\" alt=\"{path}\"><p class=\"ws-muted\">{path}</p>"
        ),
        "mp3" | "wav" | "ogg" | "m4a" => {
            format!(
                "<p><strong>{path}</strong></p><audio controls preload=\"metadata\" src=\"{address}\"></audio>"
            )
        }
        "mp4" | "webm" => {
            format!("<video controls preload=\"metadata\" src=\"{address}\" aria-label=\"{path}\"></video>")
        }
        "md" | "lrc" | "txt" | "json" | "py" | "css" | "html" | "log" => return None,
        _ => format!("<p>{path}</p><a class=\"ws-btn\" href=\"{address}&amp;download=1\">Download File</a>"),
    })
}

fn feed_item(title: &str, detail: &str) -> String {
    format!("<div class=\"ws-feed-item\"><strong>{}</strong><div>{}</div></div>", esc(title), esc(detail))
}

fn decision_feed(decisions: &[Value]) -> String {
    if decisions.is_empty() {
        return muted("No locked decisions yet.");
    }
    let row = |decision: &Value| {
        let detail = first(decision, &["answer", "question", "rationale"]);
        feed_item(&or(field(decision, "code"), "Decision"), &or(detail, "(no answer)"))
    };
    decisions.iter().take(8).map(row).collect()
}

fn activity_feed(jobs: &[Value], events: &[Value]) -> String {
    let job = |job: &Value| {
        let title = format!("Build #{} · {}", field(job, "id"), field(job, "status"));
        feed_item(&title, [field(job, "layer_id"), field(job, "error")].join(" ").trim())
    };
    let event = |event: &Value| feed_item(&or(field(event, "kind"), "event"), &field(event, "content"));
    // A layer that runs again keeps its number, so the newest work is found by its date.
    let mut recent: Vec<_> = jobs.iter().collect();
    recent.sort_by_key(|job| std::cmp::Reverse((field(job, "updated_at"), job["id"].as_i64())));
    let rows: String =
        recent.into_iter().take(5).map(job).chain(events.iter().rev().take(5).map(event)).collect();
    if rows.is_empty() { muted("No recent build jobs or session events.") } else { rows }
}

/// MiniMax status: ready or not, and the text of the pill.
fn mmx(status: &Value) -> (bool, String) {
    if status["installed"] != true {
        return (false, "mmx offline".into());
    }
    let version = field(status, "version");
    let name = match version.trim() {
        "" => "mmx".into(),
        version if version.to_lowercase().starts_with("mmx") => version.to_owned(),
        version => format!("mmx {version}"),
    };
    if status["auth_ok"] == true { (true, name) } else { (false, format!("{name} · no key")) }
}

fn waveform() -> String {
    let bar = |i: i32| {
        let height =
            18.0 + ((f64::from(i) * 0.55).sin() * 60.0 + (f64::from(i) * 1.1).cos() * 20.0).abs().round();
        let hot = if (10..=22).contains(&i) { " is-hot" } else { "" };
        format!("<span class=\"ws-wave-bar{hot}\" style=\"height:{}%\"></span>", height.min(100.0))
    };
    (0..36).map(bar).collect()
}

#[derive(Default)]
struct Page {
    albums: Vec<Value>,
    album: String,
    tracks: Vec<Value>,
    track: Value,
    step: String,
    view: String,
    /// True while the editor shows LRC instead of Markdown.
    lrc: bool,
    /// Markdown and LRC as they are on disk, and as edited.
    saved: [String; 2],
    draft: [String; 2],
    inventory: Value,
    folder: String,
    file: String,
    chips: Vec<&'static str>,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::default();
}

fn with<T>(action: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with_borrow_mut(action)
}

fn editor() -> Option<HtmlTextAreaElement> {
    dom::id("ws-lyrics-editor")
}

fn keep_draft() {
    if let Some(editor) = editor() {
        with(|page| page.draft[usize::from(page.lrc)] = editor.value());
    }
}

fn unsaved() -> bool {
    keep_draft();
    with(|page| page.draft != page.saved)
}

fn show_draft() {
    if let Some(editor) = editor() {
        editor.set_value(&with(|page| page.draft[usize::from(page.lrc)].clone()));
    }
}

fn mark(selector: &str, attribute: &str, chosen: &str) {
    for button in dom::all(selector) {
        let on = dom::data(&button, attribute) == chosen;
        dom::toggle(&button, "is-active", on);
        dom::set_attr(&button, "aria-pressed", &on.to_string());
    }
}

fn set_view(view: &str) {
    with(|page| page.view = view.into());
    mark(".ws-nav-btn", "view", view);
    for panel in dom::all(".ws-view") {
        dom::toggle(&panel, "is-active", dom::data(&panel, "view-panel") == view);
    }
    if view == "vault" {
        dom::spawn(load_vault());
    }
}

fn paint_albums() {
    let list = with(|page| album_list(&page.albums, &page.album));
    dom::set_html("ws-album-list", &list);
    paint_library();
}

fn paint_library() {
    let (search, status) = (dom::value("lib-search"), dom::value("lib-status-filter"));
    dom::set_html("ws-library-grid", &with(|page| library(&page.albums, &search, &status)));
}

fn paint_tracks() {
    let (rows, count) = with(|page| (track_rows(&page.tracks, &field(&page.track, "id")), page.tracks.len()));
    dom::set_html("ws-tracks", &rows);
    dom::set_text("ws-tracks-summary", &format!("{count} tracks"));
}

fn paint_chips() {
    let (html, dna) = with(|page| (chips(&page.chips), dna_of(&page.chips)));
    dom::set_html("ws-style-chips", &html);
    if let Some(input) = dom::id::<HtmlElement>("qc-dna") {
        dom::set_value(&input, &dna);
    }
}

fn select_step(id: &str) {
    with(|page| page.step = id.into());
    dom::set_html("ws-layers", &steps(id));
    if let Some(step) = STEPS.iter().find(|step| step.id == id) {
        dom::set_text("ws-pipeline-status", &format!("{} → stores outputs in /{}/", step.id, step.folder));
    }
}

fn paint_vault() {
    let (buttons, files, folder) = with(|page| {
        let files = file_rows(&page.inventory, &page.folder, &page.file);
        (folder_buttons(&page.inventory, &page.folder), files, page.folder.clone())
    });
    dom::set_html("ws-vault-folders", &buttons);
    dom::set_text("ws-vault-folder-title", &format!("{folder}/"));
    dom::set_html("ws-file-list", &files);
}

async fn load_vault() {
    let album = with(|page| page.album.clone());
    if album.is_empty() {
        return dom::set_text("ws-vault-summary", "No album selected.");
    }
    dom::set_text("ws-vault-summary", "Scanning canonical storage...");
    let answer = dom::get(&format!("/api/albums/{}/storage", encode(&album))).await;
    // Another album was chosen while this one was read.
    if with(|page| page.album != album) {
        return;
    }
    match answer {
        Ok(found) => {
            let size = bytes(found["total_bytes"].as_f64().unwrap_or(0.0));
            dom::set_text("ws-vault-summary", &format!("{} files · {size}", field(&found, "total_files")));
            let root = found["roots"][0].as_str().map_or_else(|| field(&found, "writable_root"), Into::into);
            dom::set_text("ws-vault-root-label", &root);
            with(|page| page.inventory = found);
            paint_vault();
        }
        Err(error) => dom::set_text("ws-vault-summary", &format!("Vault scan error: {error}")),
    }
}

async fn show_file(path: String, kind: String) {
    let album = with(|page| {
        page.file.clone_from(&path);
        page.album.clone()
    });
    paint_vault();
    let address = format!("/api/albums/{}/storage/file?path={}", encode(&album), encode(&path));
    let html = match preview(&address, &path, &kind) {
        Some(html) => html,
        None => match dom::send("GET", &address, None).await {
            Ok(text) => {
                let start: String = text.chars().take(8000).collect();
                format!("<pre class=\"ws-preview-pre\">{}</pre>", esc(&start))
            }
            Err(error) => muted(&error),
        },
    };
    // A slow file must not replace the one chosen after it.
    if with(|page| page.file == path) {
        dom::set_html("ws-preview-box", &html);
    }
}

async fn load_activity(album: String) {
    let list = async |address: String| items(&dom::get(&address).await.unwrap_or_default());
    let id = encode(&album);
    let decisions = list(format!("/api/albums/{id}/decisions")).await;
    let jobs = list(format!("/api/build/jobs?album_id={id}")).await;
    let sessions = list(format!("/api/albums/{id}/sessions")).await;
    let events = match sessions.first() {
        Some(session) => list(format!("/api/sessions/{}/events", encode(&field(session, "id")))).await,
        None => Vec::new(),
    };
    if with(|page| page.album == album) {
        dom::set_html("ws-decisions-feed", &decision_feed(&decisions));
        dom::set_html("ws-events-feed", &activity_feed(&jobs, &events));
    }
}

async fn select_track(track: Value) {
    let id = field(&track, "id");
    dom::set_text("ws-inspector-badge", &format!("#{}", number(&track, 0)));
    let about = format!("{} · {}", field(&track, "album_id"), duration(&track, "--:--"));
    dom::set_text("insp-track-meta", &about);
    dom::set_text("insp-track-title", &field(&track, "title"));
    dom::set_text("ws-lyrics-status", "Loading lyrics...");
    with(|page| {
        page.track = track;
        (page.saved, page.draft) = Default::default();
    });
    paint_tracks();
    show_draft();
    let found = dom::get(&format!("/api/tracks/{}/lyrics", encode(&id))).await;
    if with(|page| field(&page.track, "id") != id) {
        return;
    }
    let status = match found {
        Ok(found) => {
            let text = [field(&found, "markdown"), field(&found, "lrc")];
            // Words typed while the lyrics were on their way are not thrown away.
            keep_draft();
            with(|page| {
                for (draft, text) in page.draft.iter_mut().zip(&text) {
                    if draft.is_empty() {
                        draft.clone_from(text);
                    }
                }
                page.saved = text;
            });
            show_draft();
            match (found["has_markdown"] == true, found["has_lrc"] == true) {
                (true, true) => "Loaded MD + LRC".into(),
                (true, false) => "Loaded MD".into(),
                (false, true) => "Loaded LRC".into(),
                _ => "No lyrics file on disk yet — write below and click Save Lyrics.".into(),
            }
        }
        Err(error) => error,
    };
    dom::set_text("ws-lyrics-status", &status);
}

fn may_leave_lyrics() -> bool {
    !unsaved() || dom::confirm("The lyrics of this track have unsaved changes. Discard them?")
}

fn choose_track(id: &str) {
    let track = with(|page| page.tracks.iter().find(|track| field(track, "id") == id).cloned());
    let same = with(|page| field(&page.track, "id") == id);
    if let Some(track) = track.filter(|_| !same && may_leave_lyrics()) {
        dom::spawn(select_track(track));
    }
}

async fn select_album(id: String) {
    let album = with(|page| {
        page.album.clone_from(&id);
        page.inventory = Value::Null;
        page.file.clear();
        page.tracks.clear();
        page.albums.iter().find(|album| field(album, "id") == id).cloned()
    });
    paint_albums();
    if let Some(album) = album {
        if let Some(image) = dom::id::<HtmlElement>("ws-hero-cover") {
            dom::set_attr(&image, "src", &cover(&id));
            dom::set_attr(&image, "alt", &format!("Cover of {}", field(&album, "title")));
        }
        dom::set_text("ws-hero-eyebrow", &format!("{id} · {}", or(field(&album, "status"), "active")));
        dom::set_text("ws-hero-title", &field(&album, "title"));
        dom::set_text("ws-hero-dna", &sonic_dna(&field(&album, "m09_sonic_dna")));
    }
    dom::set_html("ws-preview-box", &muted("Select a file to preview it here."));
    dom::spawn(load_activity(id.clone()));
    if with(|page| page.view == "vault") {
        dom::spawn(load_vault());
    }
    let tracks = dom::get(&format!("/api/albums/{}/tracks", encode(&id))).await.unwrap_or_default();
    let tracks = items(&tracks);
    if with(|page| page.album != id) {
        return;
    }
    let start = tracks.first().cloned();
    with(|page| page.tracks = tracks);
    dom::spawn(async move {
        player::load_album(id, None, false).await;
    });
    match start {
        Some(track) => select_track(track).await,
        None => {
            with(|page| {
                page.track = Value::Null;
                (page.saved, page.draft) = Default::default();
            });
            paint_tracks();
            show_draft();
            dom::set_text("ws-inspector-badge", "0 tracks");
            dom::set_text("insp-track-meta", "This album has no tracks");
            dom::set_text("insp-track-title", "No tracks yet");
            dom::set_text("ws-lyrics-status", "");
        }
    }
}

async fn load_albums(wanted: Option<String>) {
    match dom::get("/api/albums").await {
        Ok(found) => {
            let albums = items(&found);
            let has = |id: &str| albums.iter().any(|album| field(album, "id") == id);
            let saved = field(&player::public(), "albumId");
            let pick = wanted.into_iter().chain([saved, "half-light-hours".into()]).find(|id| has(id));
            let pick = pick.or_else(|| albums.first().map(|album| field(album, "id")));
            with(|page| page.albums = albums);
            match pick {
                Some(id) => select_album(id).await,
                None => {
                    paint_albums();
                    paint_tracks();
                }
            }
        }
        Err(error) => dom::set_html("ws-album-list", &muted(&error)),
    }
}

async fn check_mmx() {
    let (ready, text) = match dom::get("/api/mmx/status").await {
        Ok(status) => mmx(&status),
        Err(_) => (false, "mmx unavailable".into()),
    };
    if let Some(dot) = dom::id::<HtmlElement>("ws-mmx-dot") {
        dot.set_class_name(if ready { "ws-dot is-ok" } else { "ws-dot is-warn" });
    }
    dom::set_text("ws-mmx-text", &text);
}

fn create_mode(mode: &str) {
    mark("[data-create-mode]", "create-mode", mode);
    for field in dom::all("[data-custom-only]") {
        field.set_hidden(mode != "custom");
    }
}

async fn run_step() {
    let (album, id) = with(|page| (page.album.clone(), page.step.clone()));
    let Some(step) = STEPS.iter().find(|step| step.id == id).filter(|_| !album.is_empty()) else { return };
    let Some(layer) = step.layer else {
        let text = format!("{id} is made by hand: put its files in /{}/ of the vault.", step.folder);
        return dom::set_text("ws-pipeline-status", &text);
    };
    dom::set_text("ws-pipeline-status", &format!("Queueing {layer}..."));
    dom::disable("btn-run-layer", true);
    let status = match dom::post("/api/build/invoke", &json!({"album_id": album, "layer_id": layer})).await {
        Ok(job) => {
            let error = field(&job, "error");
            let state = or(field(&job, "status"), "queued");
            let detail = if error.is_empty() { String::new() } else { format!(" — {error}") };
            format!("Job #{} · {layer} · {state}{detail}", field(&job, "job_id"))
        }
        Err(error) => format!("Layer invoke note: {error}"),
    };
    dom::disable("btn-run-layer", false);
    dom::set_text("ws-pipeline-status", &status);
    load_activity(album).await;
}

async fn scaffold() {
    let album = with(|page| page.album.clone());
    if album.is_empty() {
        return;
    }
    match dom::post(&format!("/api/albums/{}/scaffold", encode(&album)), &json!({})).await {
        Ok(made) => {
            let count = items(&made["created"]).len();
            dom::set_text("ws-pipeline-status", &format!("Vault ready ({count} items initialized)."));
            set_view("vault");
        }
        Err(error) => dom::set_text("ws-pipeline-status", &error),
    }
}

async fn save_lyrics() {
    keep_draft();
    let (id, lrc, text) =
        with(|page| (field(&page.track, "id"), page.lrc, page.draft[usize::from(page.lrc)].clone()));
    if id.is_empty() {
        return;
    }
    dom::set_text("ws-lyrics-status", "Saving...");
    let body = json!({ if lrc { "lrc" } else { "markdown" }: text });
    let address = format!("/api/tracks/{}/lyrics", encode(&id));
    let status = match dom::send("PUT", &address, Some(&body)).await {
        Ok(saved) => {
            let saved: Value = serde_json::from_str(&saved).unwrap_or_default();
            with(|page| {
                if field(&page.track, "id") == id {
                    page.saved[usize::from(lrc)] = text;
                }
            });
            player::reload_lyrics();
            format!("Saved to {}", field(&saved, if lrc { "lrc_path" } else { "lyrics_path" }))
        }
        Err(error) => format!("Save failed: {error}"),
    };
    dom::set_text("ws-lyrics-status", &status);
}

async fn create_album() {
    let text = |name: &str| dom::value(name).trim().to_owned();
    let title = text("qc-title");
    if title.is_empty() {
        return;
    }
    let tracks: Vec<_> = text("qc-tracks").lines().map(|line| line.trim().to_owned()).collect();
    let album = json!({
        "title": title,
        "artist": or(text("qc-artist"), "Maren Sol"),
        "prompt": text("qc-prompt"),
        "sonic_dna": text("qc-dna"),
        "bpm": text("qc-bpm"),
        "tracks": tracks.into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>(),
        "scaffold": true,
        "open_session": true,
    });
    dom::set_text("qc-status", "Creating album + scaffolding 12-folder vault...");
    // One click makes one album.
    dom::disable("qc-submit", true);
    match dom::post("/api/albums/quick-create", &album).await {
        Ok(created) => {
            let id = field(&created["album"], "id");
            load_albums(Some(id.clone())).await;
            set_view("vault");
            let session = field(&created, "session_note");
            dom::set_text("qc-status", format!("Created {id}! {session}").trim());
        }
        Err(error) => dom::set_text("qc-status", &format!("Create failed: {error}")),
    }
    dom::disable("qc-submit", false);
}

fn insert_tag(tag: &str) {
    let Some(editor) = editor() else { return };
    let text: Vec<u16> = editor.value().encode_utf16().collect();
    let place =
        editor.selection_start().ok().flatten().map_or(text.len(), |at| (at as usize).min(text.len()));
    let line = format!("{tag}\n");
    let (before, rest) = (String::from_utf16_lossy(&text[..place]), String::from_utf16_lossy(&text[place..]));
    editor.set_value(&format!("{before}{line}{rest}"));
    let caret = (place + line.encode_utf16().count()) as u32;
    let _ = editor.set_selection_range(caret, caret);
    dom::focus(&editor);
}

fn clicked(event: &Event) {
    let hit =
        |name: &str| dom::closest(event, &format!("[data-{name}]")).map(|element| dom::data(&element, name));
    if let Some(id) = hit("select-album") {
        if with(|page| page.album != id) && may_leave_lyrics() {
            dom::spawn(select_album(id));
        }
    } else if let Some(id) = hit("lib-play") {
        dom::spawn(async move {
            player::load_album(id.clone(), Some(0), true).await;
            if with(|page| page.album != id) && !unsaved() {
                select_album(id).await;
            }
        });
    } else if let Some(id) = hit("lib-vault") {
        if with(|page| page.album == id) || may_leave_lyrics() {
            with(|page| page.view = "vault".into());
            dom::spawn(async move {
                select_album(id).await;
                set_view("vault");
            });
        }
    } else if let Some(id) = hit("play-track") {
        choose_track(&id);
        dom::spawn(player::play_from(with(|page| page.album.clone()), id));
    } else if let Some(id) = hit("track-id") {
        choose_track(&id);
    } else if let Some(id) = hit("layer-id") {
        select_step(&id);
    } else if let Some(id) = hit("jump-layer") {
        select_step(&id);
        set_view("studio");
    } else if let Some(name) = hit("style-chip") {
        with(|page| match page.chips.iter().position(|chip| *chip == name) {
            Some(place) => drop(page.chips.remove(place)),
            None => page.chips.extend(CHIPS.iter().find(|chip| **chip == name)),
        });
        paint_chips();
    } else if let Some(folder) = hit("vault-folder") {
        with(|page| page.folder = folder);
        paint_vault();
    } else if let Some(path) = hit("preview-rel") {
        dom::spawn(show_file(path, hit("preview-ext").unwrap_or_default()));
    } else if let Some(mode) = hit("create-mode") {
        create_mode(&mode);
    } else if let Some(tab) = hit("inspector-tab") {
        mark("[data-inspector-tab]", "inspector-tab", &tab);
        for name in ["track", "activity"] {
            if let Some(panel) = dom::id::<HtmlElement>(&format!("inspector-{name}")) {
                panel.set_hidden(name != tab);
            }
        }
    } else if let Some(kind) = hit("lyric-kind") {
        keep_draft();
        with(|page| page.lrc = kind == "lrc");
        mark("[data-lyric-kind]", "lyric-kind", &kind);
        show_draft();
    } else if let Some(tag) = hit("tag") {
        insert_tag(&tag);
    } else if let Some(view) = hit("view") {
        set_view(&view);
    }
}

pub fn start() {
    with(|page| {
        page.chips = CHIPS[..2].to_vec();
        page.folder = FOLDERS[0].into();
    });
    set_view("studio");
    create_mode("simple");
    dom::set_html("ws-waveform", &waveform());
    dom::set_html("ws-mmx-grid", &tools());
    select_step(STEPS[0].id);
    dom::set_text("ws-pipeline-status", "Click any layer to inspect folder or run build");
    paint_chips();

    dom::on(&dom::document(), "click", |event: Event| clicked(&event));
    dom::on_click("btn-new-album", || {
        set_view("create");
        if let Some(title) = dom::id::<HtmlElement>("qc-title") {
            dom::focus(&title);
        }
    });
    dom::on_click("btn-open-vault", || set_view("vault"));
    dom::on_click("btn-play-album", || {
        let album = with(|page| page.album.clone());
        dom::spawn(async move {
            player::load_album(album, Some(0), true).await;
        });
    });
    dom::on_click("btn-insp-play", || {
        let (album, track) = with(|page| (page.album.clone(), field(&page.track, "id")));
        if !track.is_empty() {
            dom::spawn(player::play_from(album, track));
        }
    });
    dom::on_click("btn-scaffold-vault", || dom::spawn(scaffold()));
    dom::on_click("btn-run-layer", || dom::spawn(run_step()));
    dom::on_click("btn-save-lyrics", || dom::spawn(save_lyrics()));
    if let Some(form) = dom::id::<HtmlElement>("ws-create-form") {
        dom::on(&form, "submit", |event: Event| {
            event.prevent_default();
            dom::spawn(create_album());
        });
    }
    for (name, event) in [("lib-search", "input"), ("lib-status-filter", "change")] {
        if let Some(control) = dom::id::<HtmlElement>(name) {
            dom::on(&control, event, |_: Event| paint_library());
        }
    }
    dom::on(&dom::document(), "keydown", |event: KeyboardEvent| {
        if dom::typing(&event) || event.ctrl_key() || event.meta_key() || event.alt_key() {
            return;
        }
        match event.key().as_str() {
            "1" => set_view("studio"),
            "2" => set_view("create"),
            "3" => set_view("library"),
            "4" => set_view("vault"),
            _ => {}
        }
    });
    // The inspector follows the music, unless someone is writing lyrics.
    dom::on(&dom::window(), "header-player:state", |event: Event| {
        let state = dom::from_js(&event.unchecked_into::<web_sys::CustomEvent>().detail());
        let track = state["currentTrack"].clone();
        let new = with(|page| track["album_id"] == page.album.as_str() && track["id"] != page.track["id"]);
        if new && !unsaved() {
            dom::spawn(select_track(track));
        }
    });
    dom::on(&dom::window(), "beforeunload", |event: Event| {
        if unsaved() {
            event.prevent_default();
        }
    });
    dom::spawn(check_mmx());
    dom::spawn(load_albums(dom::query("album")));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_buildable_step_names_a_real_layer() {
        for step in &STEPS {
            if let Some(layer) = step.layer {
                assert!(super::super::LAYERS.iter().any(|known| known.0 == layer), "{layer}");
            }
            assert!(FOLDERS.contains(&step.folder), "{}", step.folder);
        }
        for tool in TOOLS {
            assert!(STEPS.iter().any(|step| step.id == tool[3]), "{}", tool[3]);
        }
    }

    #[test]
    fn mmx_status_uses_the_fields_the_daemon_sends() {
        let status = json!({"installed": true, "auth_ok": true, "version": "mmx 1.0.31"});
        assert_eq!(mmx(&status), (true, "mmx 1.0.31".into()));
        assert_eq!(
            mmx(&json!({"installed": true, "version": "1.0.31"})),
            (false, "mmx 1.0.31 · no key".into())
        );
        assert_eq!(mmx(&json!({"installed": false})), (false, "mmx offline".into()));
    }

    #[test]
    fn feeds_show_what_the_daemon_stores() {
        let feed = decision_feed(&[json!({"code": "M01", "answer": "Night trams"})]);
        assert!(feed.contains("M01") && feed.contains("Night trams"));
        let jobs = [json!({"id": 4, "status": "done", "layer_id": "06_cover_art"})];
        let events =
            [json!({"kind": "chat", "content": "first"}), json!({"kind": "chat", "content": "last"})];
        let feed = activity_feed(&jobs, &events);
        assert!(feed.contains("Build #4 · done") && feed.contains("06_cover_art"));
        assert!(feed.find("last") < feed.find("first"), "newest first");
        assert!(activity_feed(&[], &[]).contains("No recent"));
    }

    #[test]
    fn the_library_filters_by_text_and_status() {
        let albums = [
            json!({"id": "a", "title": "Harbor", "status": "active", "m09_sonic_dna": "dream-pop"}),
            json!({"id": "b", "title": "Static", "status": "archived"}),
        ];
        let count = |search: &str, status: &str| library(&albums, search, status).matches("<article").count();
        assert_eq!(
            [count("", "all"), count("DREAM", "all"), count("", "archived"), count("x", "all")],
            [2, 1, 1, 0]
        );
    }

    #[test]
    fn sonic_dna_may_be_json_or_plain_text() {
        assert_eq!(sonic_dna(r#"{"genre":"dream-folk","mood":"tender"}"#), "dream-folk · tender");
        assert_eq!(sonic_dna("dream-pop, tape"), "dream-pop, tape");
        assert!(sonic_dna("").contains("Create Deck"));
        assert_eq!(dna_of(&["Dream Pop", "Coastal Noir"]), "dream-pop, coastal-noir");
    }

    #[test]
    fn the_vault_lists_files_and_picks_a_preview() {
        let inventory = json!({"folders": {"music": {"count": 1, "files":
            [{"rel_path": "music/a\"b.mp3", "name": "a\"b.mp3", "ext": "mp3", "size": 2048}]}}});
        assert_eq!(folder_buttons(&inventory, "music").matches("data-vault-folder").count(), 12);
        let rows = file_rows(&inventory, "music", "");
        assert!(rows.contains("a&quot;b.mp3") && rows.contains("2.0 KB"));
        assert!(file_rows(&inventory, "press", "").contains("Folder empty"));
        assert!(preview("/x", "a.md", "md").is_none());
        assert!(preview("/x?path=a", "a.mp3", "mp3").unwrap().contains("<audio controls"));
        assert!(preview("/x?path=a", "a.zip", "zip").unwrap().contains("download=1"));
    }

    #[test]
    fn names_from_the_database_cannot_add_markup() {
        let bad =
            [json!({"id": "\"><script>", "title": "<script>", "mood": "<i>", "primary_artist_id": "<b>"})];
        let html = album_list(&bad, "") + &library(&bad, "", "all") + &track_rows(&bad, "");
        assert!(!html.contains("<script>") && !html.contains("<i>") && !html.contains("<b>"));
    }
}
