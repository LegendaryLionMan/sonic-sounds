//! What the header player shows, as text and markup.

use super::state::{Repeat, State};
use crate::text::{clock, esc, field};

pub const MARKUP: &str = include_str!("markup.html");
pub const NO_LYRICS: &str = "<p class=\"hp-lyrics-empty\">Lyrics aren't transcribed yet.<br>\
    <span class=\"hand\">Edit them in the Workspace Track Inspector.</span></p>";

pub fn title(state: &State) -> String {
    let shown = state.track().unwrap_or(&state.album);
    let title = field(shown, "title");
    if title.is_empty() { "—".into() } else { title }
}

pub fn number(state: &State, index: usize) -> String {
    format!("{:02}", state.tracks[index]["track_num"].as_u64().unwrap_or(index as u64 + 1))
}

pub fn subtitle(state: &State, broken: bool) -> String {
    let Some(current) = state.current.filter(|index| *index < state.tracks.len()) else {
        return match state.tracks.len() {
            0 => "no tracks loaded".into(),
            count => format!("{count} tracks"),
        };
    };
    let mut parts = vec![format!("track {} / {}", number(state, current), state.tracks.len())];
    if broken {
        parts.push("no audio file yet".into());
    }
    if state.speed != 1.0 {
        parts.push(format!("{}×", state.speed));
    }
    match (state.loop_a, state.loop_b) {
        (Some(a), Some(b)) => parts.push(format!("A↔B {}–{}", clock(a), clock(b))),
        (Some(a), None) => parts.push(format!("A {}", clock(a))),
        _ => {}
    }
    parts.push(field(&state.album, "primary_artist_id"));
    parts.retain(|part| !part.is_empty());
    parts.join(" · ")
}

pub fn repeat(mode: Repeat) -> (&'static str, &'static str) {
    match mode {
        Repeat::Off => ("↻", "Repeat: off"),
        Repeat::All => ("🔁", "Repeat: album"),
        Repeat::One => ("🔂", "Repeat: one"),
    }
}

pub fn elapsed(state: &State) -> String {
    if state.show_remaining {
        format!("−{}", clock((state.length() - state.time).max(0.0)))
    } else {
        clock(state.time)
    }
}

pub fn tracks(state: &State) -> String {
    if state.tracks.is_empty() {
        return "<li class=\"hp-empty\">no tracks yet</li>".into();
    }
    let row = |(i, track): (usize, &serde_json::Value)| {
        let current = state.current == Some(i);
        let title = esc(&field(track, "title"));
        let playing = current && state.playing;
        format!(
            "<li class=\"hp-track-item{}\" data-track-idx=\"{i}\"><span class=\"hp-track-num\">{}</span>\
             <span class=\"hp-track-title\">{title}</span><span class=\"hp-track-dur\">{}</span>\
             <button type=\"button\" class=\"hp-track-play\" aria-label=\"{} {title}\">{}</button></li>",
            if current { " is-current" } else { "" },
            number(state, i),
            clock(track["duration_sec"].as_f64().unwrap_or(0.0)),
            if playing { "Pause" } else { "Play" },
            if playing { "⏸" } else { "▷" },
        )
    };
    state.tracks.iter().enumerate().map(row).collect()
}

pub fn lyrics(text: &str) -> String {
    if text.trim().is_empty() {
        NO_LYRICS.into()
    } else {
        format!("<pre class=\"hp-lyrics-text\">{}</pre>", esc(text.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Order and symbols of the transport are fixed by AGENTS.md.
    #[test]
    fn the_seven_controls_keep_their_order_and_symbols() {
        let start = MARKUP.find("hp-transport").unwrap();
        let transport = &MARKUP[start..start + MARKUP[start..].find("</div>").unwrap()];
        let symbols: Vec<_> =
            transport.split("</button>").filter_map(|part| part.rsplit_once('>')).map(|p| p.1).collect();
        assert_eq!(symbols[..7], ["⟲", "⏮", "▷", "⏭", "⟳", "↻", "🔀"]);
        assert!(MARKUP.contains(">⏱</button>"));
    }

    #[test]
    fn the_subtitle_reports_speed_and_loop() {
        let mut state = State::default();
        assert_eq!(subtitle(&state, false), "no tracks loaded");
        state.open(json!({"id": "a", "title": "A <b>", "primary_artist_id": "maren-sol"}), vec![json!({})]);
        assert_eq!(subtitle(&state, false), "1 tracks");
        assert_eq!(title(&state), "A <b>");
        state.select(Some(0));
        (state.speed, state.loop_a, state.loop_b) = (1.5, Some(5.0), Some(65.0));
        assert_eq!(subtitle(&state, false), "track 01 / 1 · 1.5× · A↔B 0:05–1:05 · maren-sol");
        assert!(subtitle(&state, true).contains("no audio file yet"));
    }

    #[test]
    fn remaining_time_counts_down() {
        let mut state = State::default();
        (state.duration, state.time) = (90.0, 30.0);
        assert_eq!(elapsed(&state), "0:30");
        state.show_remaining = true;
        assert_eq!(elapsed(&state), "−1:00");
    }

    #[test]
    fn titles_and_lyrics_cannot_add_markup() {
        let mut state = State::default();
        state.open(json!({}), vec![json!({"title": "<img src=x>", "track_num": 7})]);
        let list = tracks(&state);
        assert!(list.contains("&lt;img src=x&gt;") && !list.contains("<img") && list.contains(">07<"));
        assert!(lyrics("<script>").contains("&lt;script&gt;"));
        assert_eq!(lyrics(" \n"), NO_LYRICS);
    }
}
