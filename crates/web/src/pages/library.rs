//! `library.html`: the cassette wall and a large view of the header player.

use super::{cover, note};
use crate::text::{clock, encode, esc, field, first, initials, items, or};
use crate::{dom, player};
use serde_json::Value;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement, MouseEvent};

fn wall(albums: &[Value]) -> String {
    if albums.is_empty() {
        return "<p class=\"hand empty-line\">No albums yet — open <a href=\"/site/intake.html\">intake</a> to start \
                one.</p>"
            .into();
    }
    let card = |album: &Value| {
        let id = field(album, "id");
        let title = first(album, &["title", "id"]);
        let art = if field(album, "cover_path").is_empty() {
            format!(
                "<div class=\"cover-placeholder\" role=\"img\" aria-label=\"{} has no cover yet\">{}</div>",
                esc(&title),
                esc(&initials(&title, 2))
            )
        } else {
            format!(
                "<img class=\"shell-cover\" src=\"{}\" alt=\"{} cover\" loading=\"lazy\">",
                cover(&id),
                esc(&title)
            )
        };
        let count = album["track_count"].as_u64().map(|count| format!("{count} TRACKS"));
        let runtime = album["runtime_min"].as_f64().map(|minutes| format!("{minutes} MIN"));
        let facts = [Some(or(field(album, "status"), "active").to_uppercase()), runtime, count];
        format!(
            "<article class=\"card shell\" data-album=\"{id}\">{art}<p class=\"eyebrow\">{}</p><h3>{title}</h3>\
             <p>Album id: <code>{id}</code></p><div class=\"shell-actions\">\
             <button type=\"button\" class=\"btn\" data-play-album=\"{id}\" aria-label=\"Play {title}\">▷ Play</button>\
             <a class=\"btn secondary\" href=\"/site/album.html?id={}\" aria-label=\"Open {title}\">Open</a></div></article>",
            esc(&facts.into_iter().flatten().collect::<Vec<_>>().join(" · ")),
            encode(&id),
            title = esc(&title),
            id = esc(&id),
        )
    };
    albums.iter().map(card).collect()
}

/// The large player shows the album of the header player and controls the same audio.
fn deck(state: &Value) -> String {
    let tracks = items(&state["tracks"]);
    let album = &state["album"];
    if tracks.is_empty() {
        let text = if album.is_null() {
            "No albums to play yet — seed or build one first."
        } else {
            "No tracks in this album yet."
        };
        return note(text);
    }
    let current = state["currentIdx"].as_u64();
    let playing = state["isPlaying"] == true;
    let title = esc(&field(album, "title"));
    let rows: String = tracks
        .iter()
        .enumerate()
        .map(|(i, track)| {
            let on = current == Some(i as u64);
            let name = esc(&field(track, "title"));
            format!(
                "<li class=\"lib-track{}\" data-track-i=\"{i}\"><span class=\"lib-track-num\">{:02}</span>\
                 <button type=\"button\" class=\"lib-track-play\" aria-label=\"{} {name}\">{}</button>\
                 <span class=\"lib-track-title\">{name}</span><span class=\"lib-track-dur\">{}</span></li>",
                if on { " is-current" } else { "" },
                track["track_num"].as_u64().unwrap_or(i as u64 + 1),
                if on && playing { "Pause" } else { "Play" },
                if on && playing { "❚❚" } else { "▷" },
                clock(track["duration_sec"].as_f64().unwrap_or(0.0)),
            )
        })
        .collect();
    let shown = current.and_then(|i| tracks.get(i as usize));
    let (eyebrow, heading) = match (current, shown) {
        (Some(i), Some(track)) => {
            (format!("▶ track {} of {}", i + 1, tracks.len()), esc(&field(track, "title")))
        }
        _ => ("▶ ready to play".into(), title.clone()),
    };
    let runtime = album["runtime_min"].as_f64().map_or(String::new(), |minutes| format!(" · {minutes} min"));
    format!(
        "<section class=\"lib-player\" id=\"library-player\" aria-label=\"Play {title}\"><div class=\"lib-player-head\">\
         <img class=\"lib-player-cover\" src=\"{}\" alt=\"{title} cover\"><div class=\"lib-player-meta\">\
         <p class=\"lib-player-eyebrow\">{eyebrow}</p><h2 class=\"lib-player-title\">{heading}</h2>\
         <p class=\"lib-player-sub\">{title} · {} tracks{runtime}</p></div></div>\
         <ol class=\"lib-tracklist\" aria-label=\"Tracks\">{rows}</ol><div class=\"lib-controls\">\
         <div class=\"lib-progress\"><span class=\"lib-time lib-time-cur\">0:00</span>\
         <input type=\"range\" class=\"lib-seek\" min=\"0\" max=\"1\" value=\"0\" step=\"0.001\" aria-label=\"Seek\">\
         <span class=\"lib-time lib-time-tot\">0:00</span></div><div class=\"lib-buttons\">\
         <button type=\"button\" class=\"lib-btn lib-prev\" data-lib=\"prev\" aria-label=\"Previous\">⏮</button>\
         <button type=\"button\" class=\"lib-btn lib-playpause\" data-lib=\"play\" aria-label=\"{}\">{}</button>\
         <button type=\"button\" class=\"lib-btn lib-next\" data-lib=\"next\" aria-label=\"Next\">⏭</button>\
         <span class=\"lib-spacer\"></span>\
         <button type=\"button\" class=\"lib-btn lib-vol-icon\" data-lib=\"mute\" aria-label=\"Mute\">🔊</button>\
         <input type=\"range\" class=\"lib-vol\" min=\"0\" max=\"1\" step=\"0.01\" value=\"0.7\" aria-label=\"Volume\">\
         </div></div></section>",
        cover(&field(album, "id")),
        tracks.len(),
        if playing { "Pause" } else { "Play" },
        if playing { "❚❚" } else { "▷" },
    )
}

const MOUNT: &str = "library-player-mount";

fn part(selector: &str) -> Option<HtmlElement> {
    dom::find(&dom::id::<web_sys::Element>(MOUNT)?, selector)
}

fn paint_deck() {
    dom::set_html(MOUNT, &deck(&player::public()));
    paint_levels();
}

fn paint_levels() {
    let state = player::public();
    let (time, length) =
        (state["currentTime"].as_f64().unwrap_or(0.0), state["duration"].as_f64().unwrap_or(0.0));
    for (selector, text) in [(".lib-time-cur", clock(time)), (".lib-time-tot", clock(length))] {
        if let Some(element) = part(selector) {
            element.set_text_content(Some(&text));
        }
    }
    if let Some(seek) = part(".lib-seek") {
        dom::set_value(&seek, &(if length > 0.0 { time / length } else { 0.0 }).to_string());
        dom::set_attr(&seek, "aria-valuetext", &format!("{} of {}", clock(time), clock(length)));
    }
    let (volume, muted) = (player::volume(), player::muted());
    if let Some(slider) = part(".lib-vol") {
        dom::set_value(&slider, &volume.to_string());
    }
    if let Some(button) = part(".lib-vol-icon") {
        button.set_text_content(Some(if muted { "🔇" } else { "🔊" }));
        dom::set_attr(&button, "aria-label", if muted { "Unmute" } else { "Mute" });
    }
}

async fn load() {
    match dom::get("/api/albums").await {
        Ok(albums) => {
            let albums = items(&albums);
            dom::set_html("shell-grid", &wall(&albums));
            let count = albums.len();
            let tracks: u64 = albums.iter().filter_map(|album| album["track_count"].as_u64()).sum();
            let text = format!("{count} ALBUM{} · {tracks} TRACKS", if count == 1 { "" } else { "S" });
            dom::set_text("library-count", &text);
            dom::set_text("library-total", &text.to_lowercase());
            dom::set_text("albums-eyebrow", &format!("/albums · {count}"));
        }
        Err(error) => dom::set_html("shell-grid", &note(&format!("The albums could not be loaded: {error}"))),
    }
}

fn clicked(event: &Event) {
    if let Some(row) = dom::closest(event, ".lib-track") {
        let index = dom::data(&row, "track-i").parse::<usize>().unwrap_or(0);
        if player::public()["currentIdx"].as_u64() == Some(index as u64) {
            player::toggle_play();
        } else {
            player::load_track(index, true);
        }
    } else if let Some(button) = dom::closest(event, "[data-lib]") {
        match dom::data(&button, "lib").as_str() {
            "prev" => {
                // Early in a track it goes to the one before; later it starts this one again.
                if player::public()["currentTime"].as_f64().unwrap_or(0.0) > 3.0 {
                    player::seek_share(0.0);
                } else {
                    player::skip(-1);
                }
            }
            "next" => player::skip(1),
            "mute" => player::toggle_mute(),
            _ => player::toggle_play(),
        }
    } else if let Some(card) = dom::closest(event, ".card.shell")
        && dom::closest(event, "a").is_none()
    {
        let id = dom::data(&card, "album");
        dom::spawn(async move {
            player::load_album(id, Some(0), true).await;
        });
    }
}

/// Cards lean towards the pointer by up to three degrees.
fn tilt(event: &MouseEvent) {
    let over = dom::closest(event, ".card.shell");
    for card in dom::all(".card.shell") {
        let (mut x, mut y) = (0.0, 0.0);
        if over.as_ref() == Some(&card) {
            let area = card.get_bounding_client_rect();
            x = ((f64::from(event.client_x()) - area.left()) / area.width() - 0.5) * 6.0;
            y = (0.5 - (f64::from(event.client_y()) - area.top()) / area.height()) * 6.0;
        }
        dom::style(&card, "--tilt-x", &format!("{x}deg"));
        dom::style(&card, "--tilt-y", &format!("{y}deg"));
    }
}

pub fn start() {
    dom::on(&dom::document(), "click", |event: Event| clicked(&event));
    dom::on(&dom::document(), "mousemove", |event: MouseEvent| tilt(&event));
    dom::on(&dom::document(), "input", |event: Event| {
        let value = |element: &HtmlElement| dom::value_of(element).parse::<f64>().unwrap_or_default();
        if let Some(seek) = dom::closest(&event, ".lib-seek") {
            player::seek_share(value(&seek));
        } else if let Some(volume) = dom::closest(&event, ".lib-vol") {
            player::set_volume(value(&volume));
        }
    });
    dom::on(&dom::window(), "header-player:state", |_: Event| paint_deck());
    if let Some(audio) = dom::id::<HtmlElement>("hp-audio") {
        for name in ["timeupdate", "loadedmetadata", "volumechange"] {
            dom::on(audio.unchecked_ref(), name, |_: Event| paint_levels());
        }
    }
    dom::spawn(load());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_album_opens_on_its_own_page_and_plays_from_the_wall() {
        let html = wall(&[json!({"id": "a b", "title": "Tram & Co", "cover_path": "x", "track_count": 3})]);
        assert!(html.contains("/site/album.html?id=a%20b") && html.contains("data-play-album=\"a b\""));
        assert!(html.contains("ACTIVE · 3 TRACKS") && html.contains("Tram &amp; Co"));
    }

    #[test]
    fn an_album_without_a_cover_shows_its_initials() {
        assert!(wall(&[json!({"id": "a", "title": "harbor"})]).contains(">HA</div>"));
        assert!(wall(&[]).contains("intake.html"));
    }

    #[test]
    fn the_deck_follows_the_header_player() {
        let mut state = json!({"album": {"id": "a", "title": "A"}, "currentIdx": -1, "isPlaying": false,
            "tracks": [{"title": "One", "duration_sec": 65}, {"title": "Two"}]});
        assert!(deck(&state).contains("ready to play") && deck(&state).contains("1:05"));
        state["currentIdx"] = 1.into();
        state["isPlaying"] = true.into();
        let html = deck(&state);
        assert!(html.contains("track 2 of 2") && html.contains("aria-label=\"Pause Two\""));
        assert!(!html.contains("<audio"), "the page has one audio element, in the header");
        assert!(deck(&json!({"album": null, "tracks": []})).contains("No albums to play"));
    }
}
