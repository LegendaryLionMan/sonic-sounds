//! `albums.html`: open sessions, every album and the form for a new one.

use super::{album_of, cover, session_title};
use crate::dom;
use crate::text::{encode, esc, field, initials, items, minute, or};
use serde_json::{Value, json};
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement, HtmlFormElement, KeyboardEvent};

fn empty(text: &str) -> String {
    format!("<div class=\"empty-card\"><p class=\"hand\">{}</p></div>", esc(text))
}

fn session_cards(sessions: &[Value], albums: &[Value]) -> String {
    let card = |session: &Value| {
        let id = esc(&field(session, "id"));
        let active = session["status"] == "active";
        let (class, action, label) =
            if active { ("yellow", "pause", "⏸ Pause") } else { ("cyan", "resume", "▶ Resume") };
        let artist =
            album_of(session, albums).map(|album| field(album, "primary_artist_id")).unwrap_or_default();
        format!(
            "<div class=\"session-card\" data-session=\"{id}\"><div class=\"meta\"><span class=\"layer\">{} · since {}\
             </span><span class=\"album-title\">{}</span><span class=\"artist\">{}</span></div>\
             <div class=\"card-actions\"><button type=\"button\" class=\"btn btn-{class}\" data-session-action=\"{action}\" \
             data-id=\"{id}\">{label}</button><button type=\"button\" class=\"btn btn-red\" \
             data-session-action=\"complete\" data-id=\"{id}\">✓ Complete</button>\
             <a class=\"btn btn-ghost\" href=\"/site/studio.html?session={}\">Studio</a></div></div>",
            esc(&field(session, "status")),
            minute(&field(session, "created_at")),
            esc(&session_title(session, albums)),
            esc(&artist),
            encode(&field(session, "id")),
        )
    };
    let open = |session: &&Value| matches!(session["status"].as_str(), Some("active" | "paused"));
    let cards: String = sessions.iter().filter(open).map(card).collect();
    if cards.is_empty() { empty("No active sessions. Open one from an album below.") } else { cards }
}

fn rank(album: &Value) -> usize {
    ["draft", "queued", "active", "paused", "done"].iter().position(|s| album["status"] == *s).unwrap_or(0)
}

fn album_cards(albums: &[Value]) -> String {
    if albums.is_empty() {
        return empty("No albums yet. The first one sets the tone.");
    }
    let mut albums: Vec<_> = albums.iter().collect();
    albums.sort_by_key(|album| std::cmp::Reverse((rank(album), field(album, "release_date"))));
    let card = |album: &Value| {
        let id = field(album, "id");
        let title = esc(&field(album, "title"));
        let art = if field(album, "cover_path").is_empty() {
            format!(
                "<span class=\"album-cover-placeholder\">{}</span>",
                esc(&initials(&field(album, "title"), 1))
            )
        } else {
            format!("<img src=\"{}\" alt=\"\" loading=\"lazy\">", cover(&id))
        };
        let status = or(field(album, "status"), "draft");
        let badge = match status.as_str() {
            "active" | "paused" => "badge-active",
            "queued" => "badge-queued",
            "done" => "badge-done",
            _ => "badge-draft",
        };
        let runtime = album["runtime_min"].as_f64().map_or("—".into(), |minutes| format!("{minutes} min"));
        format!(
            "<a class=\"album-card\" data-id=\"{}\" href=\"/site/album.html?id={}\"><div class=\"album-header\">\
             <div class=\"album-cover\">{art}</div><div class=\"album-title\">{title}</div></div>\
             <div class=\"album-meta\"><span>{} · {}</span></div><div class=\"album-bottom\">\
             <span class=\"album-runtime\">{runtime}</span><span class=\"badge {badge}\">{}</span></div></a>",
            esc(&id),
            encode(&id),
            esc(&field(album, "primary_artist_id")),
            esc(&or(field(album, "release_date"), "—")),
            esc(&status),
        )
    };
    albums.into_iter().map(card).collect()
}

async fn refresh() {
    let load = LOADS.with(dom::Loads::begin);
    let (sessions, albums) = (dom::get("/api/sessions").await, dom::get("/api/albums").await);
    if LOADS.with(|loads| loads.is_old(load)) {
        return;
    }
    let (Ok(sessions), Ok(albums)) = (sessions, albums) else {
        return dom::set_text("status-text", "daemon offline");
    };
    let (sessions, albums) = (items(&sessions), items(&albums));
    let active = sessions.iter().filter(|session| session["status"] == "active").count();
    let done = albums.iter().filter(|album| album["status"] == "done").count();
    dom::set_text("stat-active", &active.to_string());
    dom::set_text("stat-albums", &albums.len().to_string());
    dom::set_text("stat-done", &done.to_string());
    dom::set_text("status-text", &format!("{active} ACTIVE"));
    if let Some(pill) = dom::id::<HtmlElement>("status-pill") {
        pill.set_class_name(if active > 0 { "pill status-active" } else { "pill status-done" });
    }
    dom::set_html("session-grid", &session_cards(&sessions, &albums));
    dom::set_html("album-grid", &album_cards(&albums));
    dom::set_text(
        "foot-meta-text",
        &format!("{} sessions tracked · 12 layers · mixtape '85", sessions.len()),
    );
}

async fn change_session(id: String, action: String) {
    if let Err(error) = dom::post(&format!("/api/sessions/{}/{action}", encode(&id)), &json!({})).await {
        dom::alert(&format!("Action failed: {error}"));
    }
    refresh().await;
}

thread_local! {
    static LOADS: dom::Loads = dom::Loads::default();
    /// Control that opened the form, which gets the focus back.
    static OPENER: RefCell<Option<HtmlElement>> = const { RefCell::new(None) };
}

const FORM: &str = "new-album-modal";

fn show_form(open: bool) {
    let Some(form) = dom::id::<HtmlElement>(FORM) else { return };
    if open {
        let active = dom::document().active_element().and_then(|active| active.dyn_into().ok());
        OPENER.set(active);
    }
    form.set_hidden(!open);
    // The page behind the form cannot be reached while it is open.
    if let Some(page) = dom::all(".wrap").first() {
        let _ = page.toggle_attribute_with_force("inert", open);
    }
    let next = if open { dom::find(&form, "input") } else { OPENER.take() };
    if let Some(next) = next {
        dom::focus(&next);
    }
}

fn show_error(message: &str) {
    dom::set_text("form-error", message);
    if let Some(error) = dom::id::<HtmlElement>("form-error") {
        error.set_hidden(message.is_empty());
    }
}

fn new_album(value: impl Fn(&str) -> String) -> Value {
    let id = value("id").to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
    let date = value("release_date");
    json!({
        "id": id,
        "title": value("title"),
        "primary_artist_id": or(value("primary_artist_id"), "maren-sol"),
        "release_date": if date.is_empty() { Value::Null } else { date.into() },
        "runtime_min": value("runtime_min").parse::<u32>().unwrap_or(40),
    })
}

async fn create(form: HtmlFormElement) {
    let album = new_album(|name| {
        let input = dom::find::<HtmlElement>(&form, &format!("[name={name}]"));
        input.map(|input| dom::value_of(&input).trim().to_owned()).unwrap_or_default()
    });
    show_error("");
    match dom::post("/api/albums", &album).await {
        Ok(_) => {
            show_form(false);
            form.reset();
            refresh().await;
        }
        Err(error) => show_error(&error),
    }
}

pub fn start() {
    dom::on_click("new-album-btn", || {
        show_error("");
        show_form(true);
    });
    dom::on_click("modal-close-btn", || show_form(false));
    dom::on_click("modal-cancel-btn", || show_form(false));
    if let Some(modal) = dom::id::<HtmlElement>(FORM) {
        let backdrop = modal.clone();
        dom::on(&modal, "click", move |event: Event| {
            if event.target().is_some_and(|target| js_sys::Object::is(&target, &backdrop)) {
                show_form(false);
            }
        });
        dom::on(&dom::document(), "keydown", move |event: KeyboardEvent| {
            if event.key() == "Escape" && !modal.hidden() {
                show_form(false);
            }
        });
    }
    if let Some(form) = dom::id::<HtmlFormElement>("new-album-form") {
        let source = form.clone();
        dom::on(&form, "submit", move |event: Event| {
            event.prevent_default();
            dom::spawn(create(source.clone()));
        });
    }
    dom::on(&dom::document(), "click", |event: Event| {
        if let Some(button) = dom::closest(&event, "[data-session-action]") {
            dom::spawn(change_session(dom::data(&button, "id"), dom::data(&button, "session-action")));
        }
    });
    dom::set_text("daemon-host", &dom::window().location().host().unwrap_or_default());
    dom::spawn(refresh());
    dom::every(30_000, || dom::spawn(refresh()));
    dom::on(&dom::window(), "focus", |event: Event| {
        if event.target().is_some_and(|target| target.is_instance_of::<web_sys::Window>()) {
            dom::spawn(refresh());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sessions_show_their_album_and_link_to_the_studio() {
        let albums = [json!({"id": "a", "title": "Harbor", "primary_artist_id": "maren-sol"})];
        let sessions = [
            json!({"id": "s1", "album_id": "a", "status": "active", "created_at": "2026-06-01 10:00:00"}),
            json!({"id": "s2", "album_id": "a", "status": "done"}),
        ];
        let html = session_cards(&sessions, &albums);
        assert_eq!(html.matches("session-card").count(), 1);
        assert!(html.contains(">Harbor<") && html.contains("/site/studio.html?session=s1"));
        assert!(html.contains("⏸ Pause") && html.contains("since 2026-06-01 10:00"));
        assert!(session_cards(&[], &albums).contains("No active sessions"));
    }

    #[test]
    fn finished_albums_come_first_then_the_newest() {
        let album = |id: &str, status: &str, date: &str| json!({"id": id, "title": id, "status": status, "release_date": date});
        let html = album_cards(&[
            album("x1", "active", "2025"),
            album("x2", "done", "2020"),
            album("x3", "active", "2026"),
        ]);
        let place = |id: &str| html.find(&format!("data-id=\"{id}\"")).unwrap();
        assert!(place("x2") < place("x3") && place("x3") < place("x1"));
    }

    #[test]
    fn the_form_becomes_a_valid_album() {
        let values = [("id", "Midnight  Room"), ("title", "Midnight Room"), ("runtime_min", "x")];
        let album = new_album(|name| {
            values.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).into()).unwrap_or_default()
        });
        assert_eq!(
            album,
            json!({"id": "midnight-room", "title": "Midnight Room", "primary_artist_id": "maren-sol",
                "release_date": null, "runtime_min": 40})
        );
    }
}
