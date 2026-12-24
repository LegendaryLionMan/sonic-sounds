//! Persistent header player: one cassette and one audio element on every page.

pub mod state;
pub mod view;

use crate::dom;
use crate::text::{clock, encode, field, items};
use serde_json::Value;
use state::{After, Mark, State};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;
use web_sys::{Element, Event, HtmlAudioElement, HtmlElement, KeyboardEvent, MouseEvent, TouchEvent};

const STORAGE: &str = "sonic-sounds:header-player:v1";

struct Player {
    state: State,
    root: HtmlElement,
    audio: HtmlAudioElement,
    /// The album of the last visit is back, or there is none.
    resumed: bool,
    /// Position to restore as soon as the file is open.
    resume_at: Option<f64>,
    broken: bool,
    lyrics_of: String,
    list: String,
    saved_second: i64,
}

thread_local! {
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
}

/// Runs with the player. Never dispatch an event inside: listeners may call back.
fn with<T>(action: impl FnOnce(&mut Player) -> T) -> Option<T> {
    PLAYER.with_borrow_mut(|player| player.as_mut().map(action))
}

impl Player {
    fn part<T: JsCast>(&self, selector: &str) -> Option<T> {
        dom::find(&self.root, selector)
    }

    fn text(&self, selector: &str, text: &str) {
        if let Some(element) = self.part::<Element>(selector)
            && element.text_content().as_deref() != Some(text)
        {
            element.set_text_content(Some(text));
        }
    }

    fn label(&self, selector: &str, label: &str) {
        if let Some(element) = self.part::<Element>(selector) {
            dom::set_attr(&element, "aria-label", label);
            dom::set_attr(&element, "title", label);
        }
    }

    fn save(&self) {
        dom::store(STORAGE, &self.state.saved(dom::now()));
    }

    fn apply_volume(&self) {
        self.audio.set_volume(self.state.volume);
        self.audio.set_muted(self.state.muted);
    }

    fn apply_speed(&self) {
        // Loading a file resets the rate to the default one, so both are set.
        self.audio.set_default_playback_rate(self.state.speed);
        self.audio.set_playback_rate(self.state.speed);
    }

    fn seek(&mut self, to: f64) {
        self.audio.set_current_time(to);
        self.state.time = to;
        self.paint_time();
        self.save();
    }

    fn paint_time(&self) {
        let state = &self.state;
        let length = state.length();
        self.text("[data-role=cur]", &view::elapsed(state));
        self.text("[data-role=dur]", &clock(length));
        let share = if length > 0.0 { (state.time / length * 100.0).min(100.0) } else { 0.0 };
        if let Some(fill) = self.part::<HtmlElement>(".hp-seek-fill") {
            dom::style(&fill, "width", &format!("{share}%"));
        }
        if let Some(seek) = self.part::<Element>(".hp-seek") {
            dom::set_attr(&seek, "aria-valuemax", &(length as i64).to_string());
            dom::set_attr(&seek, "aria-valuenow", &(state.time as i64).to_string());
            dom::set_attr(&seek, "aria-valuetext", &format!("{} of {}", clock(state.time), clock(length)));
        }
    }

    fn paint(&mut self) {
        let state = &self.state;
        if !state.album.is_null() {
            self.text(".hp-meta-eyebrow", &format!("/cassette · {}", field(&state.album, "title")));
            self.text("[data-role=album-title]", &field(&state.album, "title"));
        }
        self.text(".hp-meta-title", &view::title(state));
        self.text(".hp-meta-sub", &view::subtitle(state, self.broken));
        self.text("[data-role=track-count]", &format!("{} tracks", state.tracks.len()));
        let name = state.track().map_or("— no track —".into(), |track| field(track, "title"));
        self.text("[data-role=lyrics-track-name]", &name);

        dom::toggle(&self.root, "is-playing", state.playing);
        self.text(".hp-btn-play", if state.playing { "⏸" } else { "▷" });
        self.label(".hp-btn-play", if state.playing { "Pause" } else { "Play" });

        self.text(".hp-btn-mute", if state.muted { "🔇" } else { "🔊" });
        self.label(".hp-btn-mute", if state.muted { "Unmute" } else { "Mute" });
        if let Some(button) = self.part::<Element>(".hp-btn-mute") {
            dom::toggle(&button, "is-muted", state.muted);
        }
        dom::toggle(&self.root, "is-muted", state.muted);
        if let Some(slider) = self.part::<HtmlElement>(".hp-vol") {
            dom::set_value(&slider, &state.volume.to_string());
            dom::style(&slider, "--vol-pct", &format!("{:.1}%", state.volume * 100.0));
        }

        let (icon, label) = view::repeat(state.repeat);
        self.text("[data-action=repeat]", icon);
        self.label("[data-action=repeat]", label);
        if let Some(button) = self.part::<Element>("[data-action=repeat]") {
            dom::toggle(&button, "is-active", state.repeat != state::Repeat::Off);
            dom::set_attr(&button, "data-mode", state.repeat.name());
        }
        self.label("[data-action=shuffle]", if state.shuffle { "Shuffle: on" } else { "Shuffle: off" });
        if let Some(button) = self.part::<Element>("[data-action=shuffle]") {
            dom::toggle(&button, "is-active", state.shuffle);
        }

        // The symbol stays the same; class and label carry the state.
        let minutes = state.sleep_minutes(dom::now());
        let label =
            minutes.map_or("Sleep timer (off)".into(), |left| format!("Sleep timer: {left} min remaining"));
        self.label("[data-action=sleep]", &label);
        if let Some(button) = self.part::<Element>("[data-action=sleep]") {
            dom::toggle(&button, "is-active", minutes.is_some());
        }
        self.paint_time();

        let list = view::tracks(state);
        if list != self.list
            && let Some(element) = self.part::<Element>("[data-role=tracklist]")
        {
            dom::replace(&element, &list);
            self.list = list;
        }
    }

    fn open_file(&mut self) {
        let Some(track) = self.state.track() else { return };
        self.audio.set_src(&format!("/api/audio/{}", encode(&field(track, "id"))));
        self.broken = false;
        self.apply_speed();
        self.apply_volume();
    }

    fn play(&self) {
        // The page may not play before the first click. The pause state then stays as it was.
        if let Ok(started) = self.audio.play() {
            dom::spawn(async move {
                if let Err(reason) = dom::wait(started).await {
                    dom::warn(&format!("[header-player] play: {reason}"));
                }
            });
        }
    }
}

fn announce() {
    if let Some(state) = with(|player| player.state.public()) {
        dom::announce("header-player:state", &state);
    }
}

pub fn public() -> Value {
    with(|player| player.state.public()).unwrap_or_default()
}

pub fn load_track(index: usize, autoplay: bool) {
    let track = with(|player| {
        if index >= player.state.tracks.len() {
            return None;
        }
        player.resume_at = None;
        player.state.select(Some(index));
        player.open_file();
        player.paint();
        if autoplay {
            player.play();
        }
        player.save();
        player.state.track().cloned()
    });
    if let Some(Some(track)) = track {
        refresh_lyrics(field(&track, "id"));
        announce();
    }
}

pub fn play_track(id: &str, autoplay: bool) -> bool {
    match with(|player| player.state.position(id)).flatten() {
        Some(index) => {
            load_track(index, autoplay);
            true
        }
        None => false,
    }
}

pub fn toggle_play() {
    let first = with(|player| {
        if player.state.track().is_none() {
            return player.state.first();
        }
        if player.audio.paused() {
            player.play();
        } else {
            let _ = player.audio.pause();
        }
        None
    });
    if let Some(Some(first)) = first {
        load_track(first, true);
    }
}

pub fn skip(delta: i64) {
    if let Some(Some(index)) = with(|player| player.state.step(delta)) {
        load_track(index, true);
    }
}

pub fn skip_seconds(seconds: f64) {
    with(|player| {
        if let Some(to) = player.state.seek_by(seconds) {
            player.seek(to);
        }
    });
}

fn change(action: impl FnOnce(&mut Player)) {
    with(|player| {
        action(player);
        player.paint();
        player.save();
    });
}

fn change_volume(by: f64) {
    set_volume(volume() + by);
}

pub fn toggle_mute() {
    change(|player| {
        player.state.toggle_mute();
        player.apply_volume();
    });
}

fn toggle_shuffle() {
    change(|player| {
        player.state.shuffle = !player.state.shuffle;
        player.state.deal(js_sys::Math::random);
    });
}

fn change_speed(steps: i64) {
    change(|player| {
        player.state.change_speed(steps);
        player.apply_speed();
    });
}

fn mark(mark: Mark) {
    change(|player| {
        player.state.time = player.audio.current_time();
        player.state.mark(mark);
    });
}

const PANELS: [&str; 3] = ["is-open", "lyrics-open", "keys-open"];

fn panel(class: &str, open: Option<bool>) {
    with(|player| {
        let open = open.unwrap_or_else(|| !player.root.class_list().contains(class));
        dom::toggle(&player.root, class, open);
        if class == "is-open"
            && let Some(button) = player.part::<Element>("[data-action=toggle-list]")
        {
            dom::set_attr(&button, "aria-expanded", &open.to_string());
        }
    });
}

fn close_panels() {
    PANELS.iter().for_each(|class| panel(class, Some(false)));
}

/// Reads the lyrics of the current track again, after an edit.
pub fn reload_lyrics() {
    let id = with(|player| {
        player.lyrics_of.clear();
        player.state.track().map(|track| field(track, "id"))
    });
    if let Some(Some(id)) = id {
        refresh_lyrics(id);
    }
}

fn refresh_lyrics(id: String) {
    let known = with(|player| std::mem::replace(&mut player.lyrics_of, id.clone()) == id);
    if known != Some(false) {
        return;
    }
    dom::spawn(async move {
        let found = dom::get(&format!("/api/tracks/{}/lyrics", encode(&id))).await.unwrap_or_default();
        let markdown = field(&found, "markdown");
        let text = if markdown.trim().is_empty() { field(&found, "lrc") } else { markdown };
        with(|player| {
            // A slow answer must not replace the lyrics of a newer track.
            if player.lyrics_of == id
                && let Some(body) = player.part::<Element>("[data-role=lyrics-body]")
            {
                body.set_inner_html(&view::lyrics(&text));
                dom::set_attr(&body, "data-loaded-track", &id);
            }
        });
    });
}

async fn fetch_album(id: &str) -> Option<(Value, Vec<Value>)> {
    let album = dom::get(&format!("/api/albums/{}", encode(id))).await.ok()?;
    let tracks = dom::get(&format!("/api/albums/{}/tracks", encode(id))).await.unwrap_or_default();
    Some((album, items(&tracks)))
}

fn set_album(player: &mut Player, album: Value, tracks: Vec<Value>) {
    player.state.open(album, tracks);
    player.state.deal(js_sys::Math::random);
    player.lyrics_of.clear();
}

/// Puts an album in the player. With no track, music that is playing goes on undisturbed.
pub async fn load_album(id: String, index: Option<usize>, autoplay: bool) -> Option<Value> {
    // Asked again after the wait: the last visit may be back by then, or a track playing.
    let busy = || {
        with(|player| {
            let same = player.state.album_id.as_deref() == Some(&id)
                && !(player.resumed && player.state.tracks.is_empty());
            index.is_none() && (same || player.state.playing)
        })
    };
    if busy()? {
        return Some(public());
    }
    let (album, tracks) = fetch_album(&id).await?;
    if busy()? {
        return Some(public());
    }
    with(|player| {
        let _ = player.audio.pause();
        player.state.playing = false;
        set_album(player, album, tracks);
        player.paint();
        player.save();
    });
    announce();
    if let Some(index) = index {
        load_track(index, autoplay);
    }
    Some(public())
}

/// Plays one track, from whatever album it is in.
pub async fn play_from(album: String, track: String) {
    if play_track(&track, true) {
        return;
    }
    let Some((album, tracks)) = fetch_album(&album).await else { return };
    with(|player| set_album(player, album, tracks));
    play_track(&track, true);
}

/// Goes to a share of the track, from 0 to 1.
pub fn seek_share(share: f64) {
    with(|player| {
        if player.state.duration > 0.0 {
            player.seek(share.clamp(0.0, 1.0) * player.state.duration);
        }
    });
}

pub fn set_volume(volume: f64) {
    change(|player| {
        player.state.set_volume(volume);
        player.apply_volume();
    });
}

pub fn muted() -> bool {
    with(|player| player.state.muted).unwrap_or(false)
}

pub fn volume() -> f64 {
    with(|player| player.state.volume).unwrap_or(0.7)
}

/// Finds the saved album, or the first one with tracks, and goes back to the saved place.
async fn resume() {
    let Ok(albums) = dom::get("/api/albums").await else {
        with(|player| {
            player.resumed = true;
            player.paint();
        });
        return;
    };
    let albums = items(&albums);
    let saved = with(|player| player.state.album_id.clone()).flatten();
    let mut ids: Vec<_> = albums.iter().map(|album| field(album, "id")).collect();
    ids.sort_by_key(|id| Some(id) != saved.as_ref());
    let mut found = None;
    for id in ids {
        match fetch_album(&id).await {
            Some((album, tracks)) if !tracks.is_empty() => {
                found = Some((album, tracks));
                break;
            }
            _ => {}
        }
    }
    let (album, tracks) = found.unwrap_or_else(|| (albums.first().cloned().unwrap_or_default(), Vec::new()));
    let lyrics = with(|player| {
        player.resumed = true;
        // Something was started while the list was loading.
        if !player.state.album.is_null() {
            return None;
        }
        let same = saved.as_deref() == Some(field(&album, "id").as_str());
        let (current, time) = (player.state.current, player.state.time);
        let was_playing = std::mem::take(&mut player.state.playing);
        set_album(player, album, tracks);
        if same && current.is_some_and(|index| index < player.state.tracks.len()) {
            player.state.select(current);
            player.state.deal(js_sys::Math::random);
            player.open_file();
            player.state.time = time;
            player.resume_at = Some(time);
            if was_playing {
                player.play();
            }
        }
        player.paint();
        player.state.track().map(|track| field(track, "id"))
    });
    if let Some(Some(id)) = lyrics {
        refresh_lyrics(id);
    }
    announce();
}

pub fn mount() {
    if dom::find::<Element>(&dom::body(), ".header-player").is_some() {
        return;
    }
    let document = dom::document();
    let root: HtmlElement = document.create_element("div").expect("creates an element").unchecked_into();
    root.set_class_name("header-player");
    root.set_inner_html(view::MARKUP);
    let audio: HtmlAudioElement =
        document.create_element("audio").expect("creates an element").unchecked_into();
    audio.set_id("hp-audio");
    audio.set_preload("metadata");
    audio.set_hidden(true);
    let body = dom::body();
    dom::toggle(&body, "has-header-player", true);
    // First in the page, so the keyboard reaches it first, as the eye does.
    let _ = body.prepend_with_node_2(&root, &audio);

    let state = State::restore(&dom::load(STORAGE).unwrap_or_default(), dom::now());
    let player = Player {
        state,
        root: root.clone(),
        audio: audio.clone(),
        resumed: false,
        resume_at: None,
        broken: false,
        lyrics_of: String::new(),
        list: String::new(),
        saved_second: 0,
    };
    player.apply_volume();
    if let Some(lyrics) = player.part::<Element>("[data-role=lyrics-body]") {
        lyrics.set_inner_html(view::NO_LYRICS);
    }
    PLAYER.set(Some(player));
    wire_controls(&root);
    wire_seek(&root);
    wire_audio(&audio);
    wire_keyboard();
    export();
    dom::spawn(resume());
}

fn wire_controls(root: &HtmlElement) {
    dom::on(root, "click", |event: Event| {
        if let Some(item) = dom::closest(&event, ".hp-track-item") {
            let Ok(index) = dom::data(&item, "track-idx").parse::<usize>() else { return };
            let current = with(|player| player.state.current) == Some(Some(index));
            if current && dom::closest(&event, ".hp-track-play").is_some() {
                toggle_play();
            } else {
                load_track(index, true);
                let narrow = dom::window().match_media("(max-width: 720px)").ok().flatten();
                if narrow.is_some_and(|narrow| narrow.matches()) {
                    panel("is-open", Some(false));
                }
            }
            return;
        }
        let Some(button) = dom::closest(&event, "[data-action]") else { return };
        match dom::data(&button, "action").as_str() {
            "play" => toggle_play(),
            "prev" => skip(-1),
            "next" => skip(1),
            "seek-back" => skip_seconds(-15.0),
            "seek-fwd" => skip_seconds(15.0),
            "repeat" => change(|player| player.state.cycle_repeat()),
            "shuffle" => toggle_shuffle(),
            "mute" => toggle_mute(),
            "sleep" => change(|player| player.state.cycle_sleep(dom::now())),
            "toggle-list" => panel("is-open", None),
            "close-lyrics" => panel("lyrics-open", Some(false)),
            "close-keys" => panel("keys-open", Some(false)),
            _ => {}
        }
    });
    if let Some(slider) = dom::find::<HtmlElement>(root, ".hp-vol") {
        let source = slider.clone();
        dom::on(&slider, "input", move |_: Event| {
            set_volume(dom::value_of(&source).parse().unwrap_or(0.7));
        });
    }
    // Before the click acts: afterwards the clicked row may already have been replaced.
    let inside = root.clone();
    dom::on_capture(&dom::document(), "click", move |event| {
        let target = event.target().and_then(|target| target.dyn_into::<web_sys::Node>().ok());
        if dom::closest(&event, "[data-open-keys]").is_some() {
            panel("keys-open", None);
        } else if !inside.contains(target.as_ref()) {
            close_panels();
        }
    });
    // One sound at a time: a player inside the page pauses this one, and the reverse.
    dom::on_capture(&dom::document(), "play", |event| {
        let Some(started) = event.target() else { return };
        for media in dom::all("audio, video") {
            if !js_sys::Object::is(&media, &started) {
                let _ = media.unchecked_into::<web_sys::HtmlMediaElement>().pause();
            }
        }
    });
}

fn wire_seek(root: &HtmlElement) {
    let Some(seek) = dom::find::<HtmlElement>(root, ".hp-seek") else { return };
    let bar = seek.clone();
    let share = move |x: f64| {
        let area = bar.get_bounding_client_rect();
        ((x - area.left()) / area.width().max(1.0)).clamp(0.0, 1.0)
    };
    fn preview(share: Option<f64>) {
        with(|player| {
            let length = player.state.length();
            let share = share.filter(|_| length > 0.0);
            let place = format!("{:.2}%", share.unwrap_or(0.0) * 100.0);
            if let Some(hover) = player.part::<HtmlElement>(".hp-seek-hover") {
                dom::style(&hover, "width", &place);
            }
            if let Some(tip) = player.part::<HtmlElement>(".hp-seek-tooltip") {
                tip.set_text_content(Some(&clock(share.unwrap_or(0.0) * length)));
                dom::style(&tip, "left", &place);
                dom::style(&tip, "opacity", if share.is_some() { "1" } else { "0" });
            }
        });
    }
    let at = share.clone();
    dom::on(&seek, "click", move |event: MouseEvent| {
        seek_share(at(event.client_x().into()));
    });
    let at = share.clone();
    dom::on(&seek, "mousemove", move |event: MouseEvent| preview(Some(at(event.client_x().into()))));
    dom::on(&seek, "mouseleave", |_: Event| preview(None));
    dom::on(&seek, "touchmove", move |event: TouchEvent| {
        if let Some(touch) = event.touches().get(0) {
            preview(Some(share(touch.client_x().into())));
        }
    });
    dom::on(&seek, "touchend", |_: Event| preview(None));
    dom::on(&seek, "keydown", |event: KeyboardEvent| {
        let step = match event.key().as_str() {
            "ArrowLeft" | "ArrowDown" => -5.0,
            "ArrowRight" | "ArrowUp" => 5.0,
            "Home" => f64::MIN,
            "End" => f64::MAX,
            _ => return,
        };
        event.prevent_default();
        skip_seconds(step);
    });
}

fn wire_audio(audio: &HtmlAudioElement) {
    dom::on(audio, "timeupdate", |_: Event| {
        with(|player| {
            // The old file still reports its time while the saved position waits.
            if player.resume_at.is_some() {
                return;
            }
            player.state.time = player.audio.current_time();
            if let Some(start) = player.state.loop_back() {
                player.audio.set_current_time(start);
                player.state.time = start;
            }
            if player.state.sleep_due(dom::now()) {
                let _ = player.audio.pause();
                player.paint();
            }
            player.paint_time();
            let second = (dom::now() / 2000.0) as i64;
            if second != player.saved_second {
                player.saved_second = second;
                player.save();
            }
        });
    });
    dom::on(audio, "loadedmetadata", |_: Event| {
        with(|player| {
            player.state.duration = Some(player.audio.duration()).filter(|d| d.is_finite()).unwrap_or(0.0);
            if let Some(time) = player.resume_at.take() {
                let time = time.min(player.state.duration);
                player.audio.set_current_time(time);
                player.state.time = time;
            }
            player.paint();
        });
    });
    for (name, playing) in [("play", true), ("pause", false)] {
        dom::on(audio, name, move |_: Event| {
            change(|player| player.state.playing = playing);
            announce();
        });
    }
    dom::on(audio, "ended", |_: Event| match with(|player| player.state.after_end()) {
        Some(After::Play(index)) => load_track(index, true),
        Some(After::Replay) => {
            with(|player| {
                player.seek(0.0);
                player.play();
            });
        }
        _ => {
            change(|player| player.state.playing = false);
            announce();
        }
    });
    dom::on(audio, "error", |_: Event| {
        change(|player| {
            player.state.playing = false;
            player.broken = true;
        });
        announce();
    });
}

fn wire_keyboard() {
    dom::on(&dom::document(), "keydown", |event: KeyboardEvent| {
        let key = event.key();
        if key == "Escape" {
            return close_panels();
        }
        // Someone else handled the key, or it belongs to the browser or to a text box.
        if event.default_prevented() || event.ctrl_key() || event.meta_key() || event.alt_key() {
            return;
        }
        if dom::typing(&event) || (key == " " && dom::closest(&event, "button, a, summary").is_some()) {
            return;
        }
        match key.to_lowercase().as_str() {
            " " => toggle_play(),
            "m" => toggle_mute(),
            "r" => change(|player| player.state.cycle_repeat()),
            "s" => toggle_shuffle(),
            "l" => panel("lyrics-open", None),
            "t" => panel("is-open", None),
            "," => skip_seconds(-15.0),
            "." => skip_seconds(15.0),
            "[" => mark(Mark::A),
            "]" => mark(Mark::B),
            "+" | "=" => change_speed(1),
            "-" | "_" => change_speed(-1),
            "i" => change(|player| player.state.show_remaining = !player.state.show_remaining),
            "?" => panel("keys-open", None),
            "arrowleft" => skip(-1),
            "arrowright" => skip(1),
            "arrowup" => change_volume(0.05),
            "arrowdown" => change_volume(-0.05),
            _ => return,
        }
        if matches!(key.as_str(), " " | "ArrowUp" | "ArrowDown") {
            event.prevent_default();
        }
    });
}

/// `window.HeaderPlayer`, kept for scripts and tests written against the JavaScript player.
fn export() {
    let api = js_sys::Object::new();
    let set = |name: &str, action: JsValue| {
        let _ = js_sys::Reflect::set(&api, &name.into(), &action);
    };
    let index = |value: Option<f64>| value.filter(|value| *value >= 0.0).map(|value| value as usize);
    set(
        "loadAlbum",
        Closure::<dyn Fn(String, Option<f64>, Option<bool>) -> js_sys::Promise>::new(
            move |id, at: Option<f64>, autoplay: Option<bool>| {
                wasm_bindgen_futures::future_to_promise(async move {
                    let state = load_album(id, index(at), autoplay.unwrap_or(false)).await;
                    Ok(state.map_or(JsValue::NULL, |state| dom::to_js(&state)))
                })
            },
        )
        .into_js_value(),
    );
    set(
        "playTrack",
        Closure::<dyn Fn(f64, Option<bool>)>::new(move |at, autoplay: Option<bool>| {
            if let Some(at) = index(Some(at)) {
                load_track(at, autoplay.unwrap_or(true));
            }
        })
        .into_js_value(),
    );
    set(
        "playTrackById",
        Closure::<dyn Fn(String, Option<bool>) -> bool>::new(|id: String, autoplay: Option<bool>| {
            play_track(&id, autoplay.unwrap_or(true))
        })
        .into_js_value(),
    );
    set("togglePlay", Closure::<dyn Fn()>::new(toggle_play).into_js_value());
    set("skip", Closure::<dyn Fn(f64)>::new(|delta: f64| skip(delta as i64)).into_js_value());
    set("skipSec", Closure::<dyn Fn(f64)>::new(skip_seconds).into_js_value());
    set("getState", Closure::<dyn Fn() -> JsValue>::new(|| dom::to_js(&public())).into_js_value());
    set("refreshLyrics", Closure::<dyn Fn()>::new(reload_lyrics).into_js_value());
    let _ = js_sys::Reflect::set(&dom::window(), &"HeaderPlayer".into(), &api);
}
