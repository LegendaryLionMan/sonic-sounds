//! `album.html?id=…`: everything known about one album.

use super::cover;
use crate::text::{duration, encode, esc, field, first, initials, items, minute, or};
use crate::{dom, player};
use serde_json::{Value, json};
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement, KeyboardEvent};

fn empty(text: &str) -> String {
    format!("<div class=\"empty-note\">{}</div>", esc(text))
}

/// Label and value cells; `class` names the kind of cell.
fn cells(class: &str, facts: &[(&str, String)]) -> String {
    let cell = |(name, value): &(&str, String)| {
        format!(
            "<div class=\"{class}\"><span class=\"mk\">{name}</span><span class=\"mv\">{}</span></div>",
            esc(value)
        )
    };
    facts.iter().map(cell).collect()
}

fn facts(album: &Value, tracks: usize, sessions: usize) -> String {
    let or_dash = |key: &str| or(field(album, key), "—");
    cells(
        "album-meta-cell",
        &[
            ("artist", or_dash("primary_artist_id")),
            ("release", or_dash("release_date")),
            ("runtime", album["runtime_min"].as_f64().map_or("—".into(), |minutes| format!("{minutes} min"))),
            ("status", or_dash("status")),
            ("isrc", or_dash("isrc")),
            ("tracks", tracks.to_string()),
            ("sessions", sessions.to_string()),
            ("created", minute(&field(album, "created_at"))),
        ],
    )
}

fn track_rows(tracks: &[Value], playing: &str) -> String {
    if tracks.is_empty() {
        return empty("no tracks yet for this album");
    }
    let row = |track: &Value| {
        let id = field(track, "id");
        let on = id == playing;
        let missing = field(track, "mp3_path").is_empty();
        format!(
            "<div class=\"track-row-full\" data-track-id=\"{}\"><span class=\"t-num\">{}</span>\
             <span class=\"t-title\">{title}</span><span class=\"t-mood\">{}</span>\
             <span class=\"t-duration\">{}</span><button type=\"button\" class=\"t-play\" data-playing=\"{on}\" \
             aria-label=\"{} {title}\"{}>{}</button></div>",
            esc(&id),
            track["track_num"].as_u64().map_or("·".into(), |number| format!("{number:02}")),
            esc(&field(track, "mood")),
            duration(track, ""),
            if on { "Pause" } else { "Play" },
            if missing { " disabled title=\"No audio file yet\"" } else { "" },
            if on { "⏸ pause" } else { "▷ play" },
            title = esc(&field(track, "title")),
        )
    };
    tracks.iter().map(row).collect()
}

fn session_rows(sessions: &[Value]) -> String {
    if sessions.is_empty() {
        return empty("no sessions yet for this album");
    }
    let row = |session: &Value| {
        let id = field(session, "id");
        format!(
            "<div class=\"session-row\" data-session-id=\"{}\"><span class=\"s-id\">{}</span><span>created {}</span>\
             <span>{}</span><a class=\"btn-ghost\" target=\"_blank\" href=\"/site/studio.html?session={}\">\
             open studio ↗</a></div>",
            esc(&id),
            esc(&id.chars().take(8).collect::<String>()),
            minute(&field(session, "created_at")),
            esc(&field(session, "status")),
            encode(&id),
        )
    };
    sessions.iter().map(row).collect()
}

fn sonic_dna(raw: &str) -> String {
    let parsed: Value = serde_json::from_str(raw).unwrap_or_default();
    let known = [
        ("genre", "genre"),
        ("vocals", "vocals"),
        ("mood", "mood"),
        ("instruments", "instruments"),
        ("references", "references"),
        ("tempo", "tempoProfile"),
    ];
    let mut facts: Vec<_> = known.iter().map(|(name, key)| (*name, field(&parsed, key))).collect();
    if !parsed.is_object() {
        // Albums made with Quick Create keep one line of plain text.
        facts = vec![("style", raw.trim().into())];
    }
    facts.retain(|(_, value)| !value.is_empty());
    if facts.is_empty() { empty("no sonic DNA on file") } else { cells("dna-cell", &facts) }
}

fn is_video(kind: &str, mime: &str) -> bool {
    kind == "video" || mime.starts_with("video/")
}

fn asset_tiles(assets: &[Value]) -> String {
    if assets.is_empty() {
        return empty("no assets yet");
    }
    let tile = |asset: &Value| {
        let id = field(asset, "id");
        let kind = or(field(asset, "kind"), "asset").to_lowercase();
        let (mime, path) = (field(asset, "mime").to_lowercase(), field(asset, "path"));
        let label = or(path.rsplit(['/', '\\']).next().unwrap_or_default().into(), &id);
        let thumb = if is_video(&kind, &mime) {
            "<span class=\"thumb video\" aria-hidden=\"true\">▶</span>".into()
        } else {
            format!("<img class=\"thumb\" src=\"/api/assets/{}\" alt=\"\" loading=\"lazy\">", encode(&id))
        };
        format!(
            "<button type=\"button\" class=\"asset-tile\" data-asset-id=\"{}\" data-asset-kind=\"{kind}\" \
             data-asset-mime=\"{}\" data-asset-path=\"{path}\" aria-label=\"Preview {label}\">{thumb}\
             <span class=\"badge\">{kind}</span><span class=\"label\" title=\"{path}\">{label}</span></button>",
            esc(&id),
            esc(&mime),
            kind = esc(&kind),
            path = esc(&path),
            label = esc(&label),
        )
    };
    assets.iter().map(tile).collect()
}

#[derive(Default)]
struct Page {
    id: String,
    tracks: Vec<Value>,
    /// Tile that opened the preview.
    opener: Option<HtmlElement>,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::default();
}

fn with<T>(action: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with_borrow_mut(action)
}

fn paint_tracks() {
    let state = player::public();
    let playing =
        if state["isPlaying"] == true { field(&state["currentTrack"], "id") } else { String::new() };
    dom::set_html("track-list", &with(|page| track_rows(&page.tracks, &playing)));
}

fn fail(title: &str, reason: &str) {
    dom::set_text("album-title", title);
    dom::set_text("album-eyebrow", &format!("/error · {reason}"));
    dom::set_text("status-text", "error");
}

async fn load() {
    let id = with(|page| page.id.clone());
    let address = format!("/api/albums/{}", encode(&id));
    let album = match dom::get(&address).await {
        Ok(album) => album,
        Err(error) => return fail("failed to load", &error),
    };
    let list = async |name: &str| dom::get(&format!("{address}/{name}")).await.map(|found| items(&found));
    let (mut tracks, sessions, assets) =
        (list("tracks").await.unwrap_or_default(), list("sessions").await, list("assets").await);
    let sessions = sessions.unwrap_or_default();
    tracks.sort_by_key(|track| track["track_num"].as_u64().unwrap_or(0));

    let title = first(&album, &["title", "id"]);
    dom::set_text("album-eyebrow", &format!("/album · {id}"));
    dom::set_text("album-title", &title);
    let status = or(field(&album, "status"), "draft");
    let runtime = or(field(&album, "runtime_min"), "?");
    let lede = format!("by {} · {runtime} min · {status}", field(&album, "primary_artist_id"));
    dom::set_text("album-lede", &lede);
    dom::set_text("status-text", &status.to_uppercase());
    if let Some(pill) = dom::id::<HtmlElement>("status-pill") {
        pill.set_class_name(&format!("pill status-{status}"));
    }
    let art = if field(&album, "cover_path").is_empty() {
        format!("<div class=\"album-cover-placeholder\">{}</div>", esc(&initials(&title, 1)))
    } else {
        format!("<img src=\"{}\" alt=\"{} cover\">", cover(&id), esc(&title))
    };
    dom::set_html("album-cover-large", &art);
    dom::set_html("album-meta-grid", &facts(&album, tracks.len(), sessions.len()));
    dom::set_text("tracks-count", &tracks.len().to_string());
    dom::set_text("sessions-count", &sessions.len().to_string());
    dom::set_html("session-list", &session_rows(&sessions));
    dom::set_html("sonic-dna", &sonic_dna(&field(&album, "m09_sonic_dna")));
    match assets {
        Ok(assets) => {
            dom::set_text("assets-count", &assets.len().to_string());
            dom::set_html("asset-list", &asset_tiles(&assets));
        }
        Err(_) => {
            dom::set_text("assets-count", "?");
            dom::set_html("asset-list", &empty("asset lookup unavailable"));
        }
    }
    dom::set_text(
        "foot-meta-text",
        &format!("{} tracks · {} sessions · {status}", tracks.len(), sessions.len()),
    );
    with(|page| page.tracks = tracks);
    paint_tracks();
}

const PREVIEW: &str = "asset-lightbox";

fn open_preview(tile: HtmlElement) {
    let Some(preview) = dom::id::<HtmlElement>(PREVIEW) else { return };
    let (id, kind) = (dom::data(&tile, "asset-id"), dom::data(&tile, "asset-kind"));
    let path = or(dom::data(&tile, "asset-path"), &id);
    let address = format!("/api/assets/{}", encode(&id));
    if let Some(stage) = dom::find::<HtmlElement>(&preview, ".lb-stage") {
        stage.set_inner_html(&if is_video(&kind, &dom::data(&tile, "asset-mime")) {
            format!("<video src=\"{address}\" controls autoplay></video>")
        } else {
            format!("<img src=\"{address}\" alt=\"{}\">", esc(&path))
        });
    }
    if let Some(about) = dom::find::<HtmlElement>(&preview, ".lb-meta") {
        about.set_inner_html(&format!(
            "<span><span class=\"a-kind\">{}</span> <span class=\"a-name\">{}</span></span>\
             <a href=\"{address}\" download>Download</a>",
            esc(&kind),
            esc(&path)
        ));
    }
    dom::toggle(&preview, "is-open", true);
    dom::set_attr(&preview, "aria-hidden", "false");
    if let Some(close) = dom::find::<HtmlElement>(&preview, ".lb-close") {
        dom::focus(&close);
    }
    with(|page| page.opener = Some(tile));
}

fn close_preview() {
    let Some(preview) = dom::id::<HtmlElement>(PREVIEW) else { return };
    if !preview.class_list().contains("is-open") {
        return;
    }
    dom::toggle(&preview, "is-open", false);
    dom::set_attr(&preview, "aria-hidden", "true");
    if let Some(stage) = dom::find::<HtmlElement>(&preview, ".lb-stage") {
        // Also stops a video.
        stage.set_inner_html("");
    }
    if let Some(opener) = with(|page| page.opener.take()) {
        dom::focus(&opener);
    }
}

async fn open_session() {
    let id = with(|page| page.id.clone());
    match dom::post("/api/sessions", &json!({"album_id": id})).await {
        Ok(session) => {
            dom::open_tab(&format!("/site/studio.html?session={}", encode(&field(&session, "id"))));
            load().await;
        }
        Err(error) => dom::alert(&format!("start session failed: {error}")),
    }
}

pub fn start() {
    dom::on_click("back-btn", || {
        let history = dom::window().history().ok();
        match history.filter(|history| history.length().is_ok_and(|length| length > 1)) {
            Some(history) => drop(history.back()),
            None => dom::go("/site/albums.html"),
        }
    });
    let Some(id) = dom::query("id").filter(|id| !id.is_empty()) else {
        return fail("no album id", "missing ?id=");
    };
    dom::set_text("crumb-id", &id);
    dom::document().set_title(&format!("sonic-sounds · {id}"));
    dom::set_text("daemon-host", &dom::window().location().host().unwrap_or_default());
    with(|page| page.id = id);
    dom::on_click("open-session-btn", || dom::spawn(open_session()));
    dom::on(&dom::window(), "header-player:state", |_: Event| paint_tracks());
    dom::on(&dom::document(), "click", |event: Event| {
        if let Some(button) = dom::closest(&event, ".t-play") {
            let track = dom::closest(&event, ".track-row-full").map(|row| dom::data(&row, "track-id"));
            let track = track.unwrap_or_default();
            // Pausing keeps the place; the same button then goes on from there.
            if dom::data(&button, "playing") == "true"
                || field(&player::public()["currentTrack"], "id") == track
            {
                player::toggle_play();
            } else {
                dom::spawn(player::play_from(with(|page| page.id.clone()), track));
            }
        } else if let Some(tile) = dom::closest(&event, ".asset-tile") {
            open_preview(tile);
        } else if dom::closest(&event, ".lb-close").is_some()
            || event.target().is_some_and(|target| {
                target.dyn_into::<HtmlElement>().is_ok_and(|target| target.id() == PREVIEW)
            })
        {
            close_preview();
        }
    });
    dom::on(&dom::document(), "keydown", |event: KeyboardEvent| {
        if event.key() == "Escape" {
            close_preview();
        }
    });
    dom::spawn(load());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_without_a_file_cannot_be_played() {
        let tracks = [
            json!({"id": "a:1", "title": "One", "mp3_path": "music/1.mp3", "track_num": 1}),
            json!({"id": "a:2"}),
        ];
        let html = track_rows(&tracks, "a:1");
        assert!(html.contains("⏸ pause") && html.contains("data-track-id=\"a:1\""));
        assert_eq!(html.matches(" disabled").count(), 1);
    }

    #[test]
    fn sonic_dna_reads_json_and_plain_text() {
        let html = sonic_dna(r#"{"genre":"dream-folk","tempoProfile":"70 BPM","unknown":1}"#);
        assert!(html.contains("dream-folk") && html.contains(">tempo<") && !html.contains("unknown"));
        assert!(sonic_dna("dream-pop, tape").contains(">style<"));
        assert!(sonic_dna("").contains("no sonic DNA") && sonic_dna("{}").contains("no sonic DNA"));
    }

    #[test]
    fn assets_show_a_picture_or_a_video_mark() {
        let html = asset_tiles(&[
            json!({"id": "a:cover:x", "kind": "cover", "path": "cover-art/x.png"}),
            json!({"id": "a:video:y", "kind": "clip", "mime": "video/mp4"}),
        ]);
        assert_eq!([html.matches("<img").count(), html.matches("thumb video").count()], [1, 1]);
        assert!(html.contains("Preview x.png") && html.contains("/api/assets/a%3Acover%3Ax"));
    }

    #[test]
    fn a_session_links_to_its_studio() {
        assert!(session_rows(&[json!({"id": "1234567890"})]).contains(">12345678<"));
        assert!(session_rows(&[json!({"id": "s&1"})]).contains("session=s%261"));
    }
}
