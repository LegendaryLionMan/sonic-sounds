//! `studio.html`: one build session with its pipeline, tracks, assets, events and decisions.

use super::{LAYERS, album_of, cover, note, session_title};
use crate::text::{ago, duration, encode, esc, field, first, items, minute, or};
use crate::{dom, player};
use serde_json::{Value, json};
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement};

const REFRESH: i32 = 15_000;
const POLL: i32 = 2_000;

/// State of each layer from its last job, or from build events written by other tools.
fn layer_states(jobs: &[Value], events: &[Value]) -> [String; 12] {
    let reached = events
        .iter()
        .filter(|event| event["kind"] == "build")
        .filter_map(|event| event["payload"]["layer"].as_u64())
        .max()
        .unwrap_or(0) as usize;
    std::array::from_fn(|i| {
        let last = jobs
            .iter()
            .filter(|job| job["layer_id"] == LAYERS[i].0)
            .max_by_key(|job| job["id"].as_u64().unwrap_or(0));
        match last {
            Some(job) => field(job, "status"),
            None if i + 1 < reached => "done".into(),
            None if i + 1 == reached => "active".into(),
            None => String::new(),
        }
    })
}

/// Last layer that was started, counted from 1.
fn current_layer(states: &[String; 12]) -> Option<usize> {
    states.iter().rposition(|state| !state.is_empty()).map(|i| i + 1)
}

fn pipeline(states: &[String; 12]) -> String {
    let current = current_layer(states);
    let cell = |(i, ((id, name), state)): (usize, (&(&str, &str), &String))| {
        let number = i + 1;
        let (class, label, disabled) = match state.as_str() {
            "todo" | "needs_approval" => (" running", "queued", " disabled"),
            "running" => (" running", "running…", " disabled"),
            "done" | "succeeded" => (" done", "✓ done", " disabled"),
            "failed" | "crashed" | "blocked" => (" failed", "retry", ""),
            _ => ("", "invoke", ""),
        };
        let place = match state.as_str() {
            "done" | "succeeded" => "done",
            _ if current == Some(number) => "active",
            _ => "upcoming",
        };
        format!(
            "<div class=\"pipe-cell {place}\" data-layer=\"{number}\"><span class=\"pipe-cell-num\">{number:02}</span>\
             <span class=\"pipe-cell-name\">{name}</span><button type=\"button\" class=\"pipe-invoke{class}\" \
             data-layer=\"{number}\" data-layer-id=\"{id}\" aria-label=\"{name}: {label}\"{disabled}>{label}</button></div>",
            name = esc(name),
        )
    };
    LAYERS.iter().zip(states).enumerate().map(cell).collect()
}

fn session_options(sessions: &[Value], albums: &[Value], selected: &str) -> String {
    if sessions.is_empty() {
        return "<option value=\"\">— no sessions —</option>".into();
    }
    let option = |session: &Value| {
        let id = field(session, "id");
        format!(
            "<option value=\"{}\"{}>{} · {}</option>",
            esc(&id),
            if id == selected { " selected" } else { "" },
            esc(&session_title(session, albums)),
            esc(&field(session, "status")),
        )
    };
    sessions.iter().map(option).collect()
}

fn track_rows(tracks: &[Value]) -> String {
    if tracks.is_empty() {
        return note("No tracks yet.");
    }
    let row = |(i, track): (usize, &Value)| {
        let title = esc(&or(field(track, "title"), "(untitled)"));
        format!(
            "<div class=\"track-row\"><span class=\"t-num\">{:02}</span><span class=\"t-title\">{title}</span>\
             <span class=\"t-meta\">{}</span><button type=\"button\" class=\"t-play\" data-track-id=\"{}\" \
             aria-label=\"Play {title}\">▷</button></div>",
            i + 1,
            duration(track, "—"),
            esc(&field(track, "id")),
        )
    };
    tracks.iter().enumerate().map(row).collect()
}

fn asset_rows(assets: &[Value], now: f64) -> String {
    if assets.is_empty() {
        return note("No assets yet.");
    }
    let row = |asset: &Value| {
        format!(
            "<div class=\"asset-row\"><span class=\"a-kind\">{}</span><span class=\"a-name\">{}</span>\
             <span class=\"a-time\">{}</span></div>",
            esc(&or(field(asset, "kind"), "—")),
            esc(&first(asset, &["path", "id"])),
            ago(&field(asset, "created_at"), now),
        )
    };
    assets.iter().map(row).collect()
}

fn event_rows(events: &[Value]) -> String {
    if events.is_empty() {
        return note("No events yet.");
    }
    let row = |event: &Value| {
        let content = match field(event, "content") {
            text if !text.is_empty() => text,
            _ => first(&event["payload"], &["event", "layer_id", "error"]),
        };
        format!(
            "<div class=\"event-row {role}\"><span class=\"e-role\">{role}</span><span class=\"e-kind\">{}</span>\
             <span class=\"e-content\">{}</span></div>",
            esc(&field(event, "kind")),
            esc(&content),
            role = esc(&field(event, "role")),
        )
    };
    events.iter().map(row).collect()
}

fn decision_cards(decisions: &[Value]) -> String {
    if decisions.is_empty() {
        return note("No decisions yet.");
    }
    let card = |decision: &Value| {
        let part = |key: &str, open: &str, close: &str| match field(decision, key) {
            text if text.is_empty() => String::new(),
            text => format!("{open}{}{close}", esc(&text)),
        };
        let tier = esc(&or(field(decision, "tier"), "recommended"));
        format!(
            "<div class=\"decision-card tier-{tier}\"><div class=\"d-head\"><span class=\"d-code\">{}</span>\
             <span class=\"d-tier tier-badge-{tier}\">{tier}</span></div>{}<p class=\"d-answer\">{}</p>{}\
             <div class=\"d-meta\">{}{}</div></div>",
            esc(&field(decision, "code")),
            part("question", "<p class=\"d-question\">", "</p>"),
            esc(&or(field(decision, "answer"), "(no answer)")),
            part("rationale", "<p class=\"d-rationale\">“", "”</p>"),
            part("source_doc", "<span>DOC: ", "</span>"),
            part("locked_at", "<span>LOCKED ", "</span>"),
        )
    };
    decisions.iter().map(card).collect()
}

#[derive(Default)]
struct Page {
    albums: Vec<Value>,
    sessions: Vec<Value>,
    session: String,
    events: Vec<Value>,
    jobs: Vec<Value>,
    /// Layer being built now, from its click to the answer.
    building: Option<usize>,
    toast: Option<i32>,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::default();
    static LOADS: dom::Loads = dom::Loads::default();
}

fn with<T>(action: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with_borrow_mut(action)
}

fn session() -> Option<Value> {
    with(|page| page.sessions.iter().find(|session| field(session, "id") == page.session).cloned())
}

fn toast(message: &str, kind: &str) {
    let Some(element) = dom::id::<HtmlElement>("toast") else { return };
    element.set_text_content(Some(message));
    element.set_class_name(&format!("toast {kind}"));
    element.set_hidden(false);
    let timer = dom::after(3000, move || element.set_hidden(true));
    if let Some(old) = with(|page| page.toast.replace(timer)) {
        dom::cancel(old);
    }
}

fn paint_pipeline() {
    let mut states = with(|page| layer_states(&page.jobs, &page.events));
    if let Some(layer) = with(|page| page.building) {
        states[layer] = "running".into();
    }
    dom::set_html("pipeline", &pipeline(&states));
    let layer = current_layer(&states);
    dom::set_text("stat-layer", &layer.map_or("—".into(), |layer| format!("{layer:02}")));
    dom::set_text("stat-phase", &layer.map_or("—".into(), |layer| LAYERS[layer - 1].1.to_uppercase()));
}

fn paint_session(session: Option<&Value>, album: &Value) {
    let empty = Value::Null;
    let row = session.unwrap_or(&empty);
    let status = field(row, "status");
    let title = session.map(|session| with(|page| session_title(session, &page.albums)));
    dom::set_text("album-title", &title.unwrap_or_else(|| "—".into()));
    let artist =
        if session.is_some() { field(album, "primary_artist_id") } else { "No session selected".into() };
    dom::set_text("album-artist", &artist);
    let runtime = album["runtime_min"].as_f64().map_or("—".into(), |minutes| format!("{minutes} MIN"));
    dom::set_text("stat-runtime", &runtime);
    dom::set_text("stat-idle", &ago(&first(row, &["last_activity_at", "created_at"]), dom::now()));
    dom::set_text("meta-session", &or(field(row, "id"), "—"));
    dom::set_text("meta-album-id", &or(field(row, "album_id"), "—"));
    dom::set_text("meta-opened", &minute(&field(row, "created_at")));
    dom::set_text("meta-updated", &minute(&field(row, "last_activity_at")));
    dom::disable("btn-pause", status != "active");
    dom::disable("btn-resume", status != "paused");
    dom::disable("btn-complete", !matches!(status.as_str(), "active" | "paused" | "queued"));
    if let Some(pill) = dom::id::<HtmlElement>("status-pill") {
        pill.set_class_name(&format!("pill status-{}", or(status.clone(), "none")));
    }
    dom::set_text("status-text", &or(status, "no session"));

    if let Some(image) = dom::id::<HtmlElement>("album-cover") {
        let id = field(album, "id");
        if id.is_empty() {
            dom::set_attr(&image, "alt", "album cover — no album selected");
        } else {
            dom::set_attr(&image, "src", &cover(&id));
            dom::set_attr(&image, "alt", &format!("{} — album cover", field(album, "title")));
        }
    }
    dom::set_text("cover-meta", &or(field(album, "title"), "no album selected"));
}

async fn list(address: String) -> Vec<Value> {
    items(&dom::get(&address).await.unwrap_or_default())
}

async fn refresh() {
    let load = LOADS.with(dom::Loads::begin);
    let sessions = match dom::get("/api/sessions").await {
        Ok(found) => items(&found),
        Err(error) => return toast(&format!("sessions fetch failed: {error}"), "error"),
    };
    let albums = list("/api/albums".into()).await;
    if LOADS.with(|loads| loads.is_old(load)) {
        return;
    }
    with(|page| {
        if !sessions.iter().any(|session| field(session, "id") == page.session) {
            page.session = sessions.first().map(|session| field(session, "id")).unwrap_or_default();
        }
        (page.sessions, page.albums) = (sessions, albums);
    });
    let session = session();
    let shown = session.clone().unwrap_or_default();
    let (id, album_id) = (field(&shown, "id"), field(&shown, "album_id"));
    let (mut tracks, mut assets, mut events, mut jobs, mut decisions) = Default::default();
    if !album_id.is_empty() {
        let album = encode(&album_id);
        tracks = list(format!("/api/albums/{album}/tracks")).await;
        assets = list(format!("/api/albums/{album}/assets")).await;
        // Events of the album include those of the build runner, which belong to no session.
        events = list(format!("/api/events?album={album}&limit=200")).await;
        jobs = list(format!("/api/build/jobs?album_id={album}")).await;
        decisions = list(format!("/api/sessions/{}/decisions", encode(&id))).await;
    }
    // Something changed while this was loading: another session, or its status.
    if LOADS.with(|loads| loads.is_old(load)) || with(|page| page.session != id) {
        return;
    }
    let album = with(|page| {
        (page.events, page.jobs) = (events, jobs);
        album_of(&shown, &page.albums).cloned().unwrap_or_default()
    });
    dom::set_html(
        "session-picker",
        &with(|page| session_options(&page.sessions, &page.albums, &page.session)),
    );
    paint_session(session.as_ref(), &album);
    paint_pipeline();
    dom::set_html("track-list", &track_rows(&tracks));
    dom::set_html("asset-list", &asset_rows(&assets, dom::now()));
    dom::set_html("event-list", &with(|page| event_rows(&page.events)));
    dom::set_html("decision-list", &decision_cards(&decisions));
    let count = with(|page| page.sessions.len());
    let plural = if count == 1 { "" } else { "s" };
    dom::set_text("foot-meta-text", &format!("{count} session{plural} · 12 layers · mixtape '85"));
}

/// Adds the events written since the last one shown.
async fn poll_events() {
    let Some(session) = session() else { return };
    let last = with(|page| page.events.iter().filter_map(|event| event["id"].as_u64()).max().unwrap_or(0));
    let id = field(&session, "id");
    let new = list(format!("/api/sessions/{}/events?since_id={last}", encode(&id))).await;
    let rows = with(|page| {
        if new.is_empty() || page.session != id {
            return None;
        }
        for event in new {
            if !page.events.iter().any(|known| known["id"] == event["id"]) {
                page.events.push(event);
            }
        }
        Some(event_rows(&page.events))
    });
    if let Some(rows) = rows {
        dom::set_html("event-list", &rows);
        paint_pipeline();
    }
}

async fn invoke(layer: usize) {
    let album = session().map(|session| field(&session, "album_id")).unwrap_or_default();
    if album.is_empty() {
        return toast("no album selected", "error");
    }
    if with(|page| page.building.is_some()) {
        return toast("another layer is still running", "error");
    }
    let (id, number) = (LAYERS[layer].0, layer + 1);
    with(|page| page.building = Some(layer));
    paint_pipeline();
    toast(&format!("queueing layer {number:02}…"), "");
    let body = json!({"album_id": album, "layer_id": id, "synchronous": true});
    let answer = dom::post("/api/build/invoke", &body).await;
    with(|page| page.building = None);
    match answer {
        Ok(job) if matches!(job["status"].as_str(), Some("done" | "succeeded")) => {
            toast(&format!("layer {number:02} ✓ done"), "ok");
        }
        Ok(job) => {
            let error = or(field(&job, "error"), "see daemon log");
            toast(&format!("layer {number:02} {}: {error}", field(&job, "status")), "error");
        }
        Err(error) => toast(&format!("invoke failed: {error}"), "error"),
    }
    paint_pipeline();
    refresh().await;
}

async fn change_session(action: &'static str) {
    let id = with(|page| page.session.clone());
    if id.is_empty() {
        return;
    }
    match dom::post(&format!("/api/sessions/{}/{action}", encode(&id)), &json!({})).await {
        Ok(_) => toast(&format!("{action} OK"), "ok"),
        Err(error) => toast(&format!("{action} failed: {error}"), "error"),
    }
    refresh().await;
}

/// The top bar shrinks while the page scrolls. The CSS reads the variable and the class.
fn follow_scroll() {
    let y = dom::window().scroll_y().unwrap_or(0.0);
    let progress = ((y - 200.0) / 200.0).clamp(0.0, 1.0);
    dom::style(&dom::root(), "--scroll-progress", &format!("{progress:.3}"));
    dom::toggle(&dom::body(), "is-scrolled", y > 200.0);
}

pub fn start() {
    with(|page| page.session = dom::query("session").unwrap_or_default());
    if let Some(picker) = dom::id::<HtmlElement>("session-picker") {
        let source = picker.clone();
        dom::on(&picker, "change", move |_: Event| {
            with(|page| page.session = dom::value_of(&source));
            dom::spawn(refresh());
        });
    }
    for (button, action) in [("btn-pause", "pause"), ("btn-resume", "resume"), ("btn-complete", "complete")] {
        dom::on_click(button, move || dom::spawn(change_session(action)));
    }
    dom::on_click("back-btn", || dom::go("/site/albums.html"));
    dom::on(&dom::document(), "click", |event: Event| {
        if let Some(button) = dom::closest(&event, ".pipe-invoke") {
            let layer = dom::data(&button, "layer").parse::<usize>().unwrap_or(0);
            if (1..=12).contains(&layer) {
                dom::spawn(invoke(layer - 1));
            }
        } else if let Some(button) = dom::closest(&event, "#track-list .t-play") {
            let album = session().map(|session| field(&session, "album_id")).unwrap_or_default();
            dom::spawn(player::play_from(album, dom::data(&button, "track-id")));
        }
    });
    let waiting = std::rc::Rc::new(std::cell::Cell::new(false));
    dom::on(&dom::window(), "scroll", move |_: Event| {
        if !waiting.replace(true) {
            let waiting = waiting.clone();
            dom::next_frame(move || {
                waiting.set(false);
                follow_scroll();
            });
        }
    });
    follow_scroll();
    dom::set_text("daemon-host", &dom::window().location().host().unwrap_or_default());
    dom::spawn(refresh());
    dom::every(REFRESH, || dom::spawn(refresh()));
    dom::every(POLL, || dom::spawn(poll_events()));
    dom::on(&dom::window(), "focus", |event: Event| {
        if event.target().is_some_and(|target| target.is_instance_of::<web_sys::Window>()) {
            dom::spawn(refresh());
        }
    });
    super::guide::start();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipeline_shows_the_last_job_of_each_layer() {
        let jobs = [
            json!({"id": 1, "layer_id": "01_brief", "status": "failed"}),
            json!({"id": 9, "layer_id": "01_brief", "status": "done"}),
            json!({"id": 3, "layer_id": "02_lyrics_drafts", "status": "failed"}),
        ];
        let states = layer_states(&jobs, &[]);
        assert_eq!(current_layer(&states), Some(2));
        let html = pipeline(&states);
        assert_eq!(html.matches("class=\"pipe-invoke").count(), 12);
        assert_eq!([html.matches("✓ done</button>").count(), html.matches("retry</button>").count()], [1, 1]);
    }

    #[test]
    fn events_from_other_tools_still_move_the_pipeline() {
        let events = [json!({"kind": "build", "payload": {"layer": 3}}), json!({"kind": "chat"})];
        let states = layer_states(&[], &events);
        assert_eq!(states[..4], ["done", "done", "active", ""]);
        assert_eq!(current_layer(&layer_states(&[], &[])), None);
    }

    #[test]
    fn a_session_is_named_after_its_album() {
        let albums = [json!({"id": "a", "title": "Harbor <Lights>"})];
        let sessions = [json!({"id": "s1", "album_id": "a", "status": "active"})];
        let html = session_options(&sessions, &albums, "s1");
        assert!(html.contains("Harbor &lt;Lights&gt; · active") && html.contains(" selected"));
        assert_eq!(session_title(&sessions[0], &[]), "a");
    }

    #[test]
    fn lists_show_a_note_while_empty() {
        for html in [track_rows(&[]), asset_rows(&[], 0.0), event_rows(&[]), decision_cards(&[])] {
            assert!(html.contains("empty-line"));
        }
    }

    #[test]
    fn a_decision_shows_its_answer_and_reason() {
        let html = decision_cards(&[
            json!({"code": "M01", "tier": "mandatory", "answer": "<b>", "rationale": "why"}),
        ]);
        assert!(html.contains("tier-mandatory") && html.contains("&lt;b&gt;") && html.contains("“why”"));
    }
}
