//! Everything the header player remembers and decides. No browser access.

use crate::text::field;
use serde_json::{Value, json};

const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const MINUTE: f64 = 60_000.0;
const AUDIBLE: f64 = 0.05;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::All => "all",
            Self::One => "one",
        }
    }
}

/// What happens when a track ends.
#[derive(Debug, PartialEq, Eq)]
pub enum After {
    Replay,
    Play(usize),
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    A,
    B,
}

#[derive(Debug)]
pub struct State {
    pub album: Value,
    pub album_id: Option<String>,
    pub tracks: Vec<Value>,
    pub current: Option<usize>,
    pub playing: bool,
    pub time: f64,
    pub duration: f64,
    /// Where the slider is. Silence keeps it there.
    pub volume: f64,
    pub muted: bool,
    pub repeat: Repeat,
    pub shuffle: bool,
    order: Vec<usize>,
    pub sleep_at: Option<f64>,
    pub loop_a: Option<f64>,
    pub loop_b: Option<f64>,
    pub speed: f64,
    pub show_remaining: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            album: Value::Null,
            album_id: None,
            tracks: Vec::new(),
            current: None,
            playing: false,
            time: 0.0,
            duration: 0.0,
            volume: 0.7,
            muted: false,
            repeat: Repeat::Off,
            shuffle: false,
            order: Vec::new(),
            sleep_at: None,
            loop_a: None,
            loop_b: None,
            speed: 1.0,
            show_remaining: false,
        }
    }
}

impl State {
    /// Reads the record written by [`State::saved`] or by the JavaScript player before it.
    pub fn restore(saved: &str, now: f64) -> Self {
        let mut state = Self::default();
        let Ok(saved @ Value::Object(_)) = serde_json::from_str::<Value>(saved) else { return state };
        let level = |key: &str| saved[key].as_f64().map(|value| value.clamp(0.0, 1.0));
        state.time = saved["currentTime"].as_f64().unwrap_or(0.0).max(0.0);
        state.muted = saved["muted"] == true;
        // Version 0.5 saved a muted player with volume 0 and the real one beside it.
        let place = if state.muted { "volumeBeforeMute" } else { "volume" };
        state.volume = level(place).unwrap_or(0.7);
        state.album_id = saved["albumId"].as_str().map(Into::into);
        state.current = saved["currentIdx"].as_u64().map(|index| index as usize);
        state.repeat = match saved["repeat"].as_str() {
            Some("all") => Repeat::All,
            Some("one") => Repeat::One,
            _ => Repeat::Off,
        };
        state.shuffle = saved["shuffle"] == true;
        // A deadline that passed while no page was open must not stop the next session.
        state.sleep_at = saved["sleepAt"].as_f64().filter(|at| *at > now);
        state.playing = saved["isPlaying"] == true;
        state
    }

    pub fn saved(&self, now: f64) -> String {
        json!({
            "albumId": self.album_id,
            "currentIdx": self.current.map_or(-1, |index| index as i64),
            "currentTime": self.time,
            "volume": if self.muted { 0.0 } else { self.volume },
            "volumeBeforeMute": self.volume,
            "muted": self.muted,
            "repeat": self.repeat.name(),
            "shuffle": self.shuffle,
            "sleepAt": self.sleep_at,
            "isPlaying": self.playing,
            "ts": now,
        })
        .to_string()
    }

    pub fn track(&self) -> Option<&Value> {
        self.tracks.get(self.current?)
    }

    /// Length from the audio file, or from the database until the file is read.
    pub fn length(&self) -> f64 {
        if self.duration > 0.0 {
            return self.duration;
        }
        self.track().and_then(|track| track["duration_sec"].as_f64()).unwrap_or(0.0)
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.tracks.iter().position(|track| field(track, "id") == id)
    }

    /// Replaces the album. The track, time and loop belong to the old one.
    pub fn open(&mut self, album: Value, tracks: Vec<Value>) {
        self.album_id = Some(field(&album, "id")).filter(|id| !id.is_empty());
        (self.album, self.tracks) = (album, tracks);
        self.order.clear();
        self.current = None;
        self.select(None);
    }

    /// Makes a track current, from its start.
    pub fn select(&mut self, index: Option<usize>) {
        self.current = index.filter(|index| *index < self.tracks.len());
        (self.time, self.duration) = (0.0, 0.0);
        (self.loop_a, self.loop_b) = (None, None);
    }

    /// Track `delta` places away in playing order, stopping at both ends.
    pub fn step(&self, delta: i64) -> Option<usize> {
        let last = self.tracks.len().checked_sub(1)?;
        let Some(current) = self.current else { return Some(self.at(0)) };
        let place = (self.place(current) as i64 + delta).clamp(0, last as i64);
        Some(self.at(place as usize))
    }

    pub fn first(&self) -> Option<usize> {
        (!self.tracks.is_empty()).then(|| self.at(0))
    }

    pub fn after_end(&self) -> After {
        let Some(current) = self.current.filter(|_| !self.tracks.is_empty()) else { return After::Stop };
        match self.repeat {
            Repeat::One => After::Replay,
            _ if self.place(current) + 1 < self.tracks.len() => After::Play(self.at(self.place(current) + 1)),
            Repeat::All => After::Play(self.at(0)),
            Repeat::Off => After::Stop,
        }
    }

    fn shuffled(&self) -> bool {
        self.shuffle && self.order.len() == self.tracks.len()
    }

    fn at(&self, place: usize) -> usize {
        if self.shuffled() { self.order[place] } else { place }
    }

    fn place(&self, index: usize) -> usize {
        if self.shuffled() { self.order.iter().position(|i| *i == index).unwrap_or(0) } else { index }
    }

    /// Draws the shuffled order. The current track comes first, so nothing is skipped.
    pub fn deal(&mut self, mut random: impl FnMut() -> f64) {
        self.order = (0..self.tracks.len()).collect();
        for i in (1..self.order.len()).rev() {
            let j = ((random() * (i + 1) as f64) as usize).min(i);
            self.order.swap(i, j);
        }
        if let Some(place) = self.order.iter().position(|i| Some(*i) == self.current) {
            self.order.swap(0, place);
        }
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        // Asking for sound with the slider at the bottom must give sound.
        if !self.muted && self.volume <= AUDIBLE {
            self.volume = 0.7;
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.volume = (volume.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        // Moving the slider is a request to hear something.
        self.muted = false;
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }

    /// Off, 15, 30, 60 minutes, off.
    pub fn cycle_sleep(&mut self, now: f64) {
        let minutes = match self.sleep_minutes(now) {
            None => 15.0,
            Some(15) => 30.0,
            Some(30) => 60.0,
            Some(_) => return self.sleep_at = None,
        };
        self.sleep_at = Some(now + minutes * MINUTE);
    }

    /// Step of the sleep timer that is running.
    pub fn sleep_minutes(&self, now: f64) -> Option<u32> {
        let left = self.sleep_at? - now;
        match left / MINUTE {
            left if left <= 0.0 => None,
            left if left <= 15.0 => Some(15),
            left if left <= 30.0 => Some(30),
            _ => Some(60),
        }
    }

    /// True once, when the sleep deadline has passed.
    pub fn sleep_due(&mut self, now: f64) -> bool {
        self.sleep_at.take_if(|at| now >= *at).is_some()
    }

    /// Target of a relative seek; none until the length is known.
    pub fn seek_by(&self, seconds: f64) -> Option<f64> {
        (self.duration > 0.0).then(|| (self.time + seconds).clamp(0.0, self.duration))
    }

    pub fn mark(&mut self, mark: Mark) {
        let now = self.time;
        match (mark, self.loop_a, self.loop_b) {
            (Mark::A, _, b) => {
                self.loop_a = Some(now);
                self.loop_b = b.filter(|b| *b > now);
            }
            (Mark::B, _, Some(_)) => (self.loop_a, self.loop_b) = (None, None),
            (Mark::B, a, None) => {
                let a = a.unwrap_or(now);
                self.loop_a = Some(a);
                self.loop_b = Some(now.max(a + 0.5));
            }
        }
    }

    /// Where to jump when playback passes the end of the A/B loop.
    pub fn loop_back(&self) -> Option<f64> {
        self.loop_a.filter(|_| self.loop_b.is_some_and(|b| self.time >= b))
    }

    pub fn change_speed(&mut self, steps: i64) {
        let place = SPEEDS.iter().position(|speed| *speed == self.speed).unwrap_or(2) as i64;
        self.speed = SPEEDS[(place + steps).clamp(0, SPEEDS.len() as i64 - 1) as usize];
    }

    /// Detail of the `header-player:state` event and result of `HeaderPlayer.getState()`.
    pub fn public(&self) -> Value {
        json!({
            "albumId": self.album_id,
            "album": self.album,
            "tracks": self.tracks,
            "currentIdx": self.current.map_or(-1, |index| index as i64),
            "currentTrack": self.track(),
            "isPlaying": self.playing,
            "currentTime": self.time,
            "duration": self.length(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(count: usize, current: usize) -> State {
        let tracks = (0..count).map(|i| json!({"id": format!("t{i}"), "duration_sec": 100 + i})).collect();
        let mut state = State::default();
        state.open(json!({"id": "a", "title": "A"}), tracks);
        state.select(Some(current));
        state
    }

    #[test]
    fn repeat_all_plays_every_track_before_starting_over() {
        let mut state = playing(3, 0);
        state.repeat = Repeat::All;
        assert_eq!(state.after_end(), After::Play(1));
        state.select(Some(2));
        assert_eq!(state.after_end(), After::Play(0));
    }

    #[test]
    fn the_album_stops_after_its_last_track_without_repeat() {
        assert_eq!(playing(3, 1).after_end(), After::Play(2));
        assert_eq!(playing(3, 2).after_end(), After::Stop);
        assert_eq!(State::default().after_end(), After::Stop);
    }

    #[test]
    fn repeat_one_replays() {
        let mut state = playing(3, 1);
        state.repeat = Repeat::One;
        assert_eq!(state.after_end(), After::Replay);
    }

    #[test]
    fn shuffle_visits_every_track_once() {
        let mut state = playing(10, 4);
        state.shuffle = true;
        let mut seed = 7u64;
        state.deal(|| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        });
        let mut seen = vec![4];
        while let After::Play(next) = state.after_end() {
            seen.push(next);
            state.select(Some(next));
        }
        assert_ne!(seen, [4, 5, 6, 7, 8, 9, 0, 1, 2, 3], "must not be the album order");
        assert_eq!(state.step(-1), Some(seen[8]), "previous goes back along the shuffled order");
        seen.sort_unstable();
        assert_eq!(seen, (0..10).collect::<Vec<_>>());
    }

    #[test]
    fn previous_and_next_stop_at_the_ends() {
        assert_eq!(playing(3, 0).step(-1), Some(0));
        assert_eq!(playing(3, 2).step(1), Some(2));
        assert_eq!(playing(3, 0).step(1), Some(1));
        assert_eq!(State::default().step(1), None);
    }

    #[test]
    fn mute_keeps_the_volume_for_later() {
        let mut state = State::default();
        state.set_volume(0.4);
        state.toggle_mute();
        assert!(state.muted && state.volume == 0.4);
        let again = State::restore(&state.saved(0.0), 0.0);
        assert!(again.muted && again.volume == 0.4);
        state.toggle_mute();
        assert!(!state.muted && state.volume == 0.4);
    }

    #[test]
    fn moving_the_slider_unmutes() {
        let mut state = State::default();
        state.toggle_mute();
        state.set_volume(0.3);
        assert!(!state.muted);
    }

    #[test]
    fn the_sleep_timer_steps_and_fires_once() {
        let mut state = State::default();
        let mut steps = Vec::new();
        for _ in 0..4 {
            state.cycle_sleep(0.0);
            steps.push(state.sleep_minutes(0.0));
        }
        assert_eq!(steps, [Some(15), Some(30), Some(60), None]);
        state.cycle_sleep(0.0);
        assert!(!state.sleep_due(14.0 * MINUTE));
        assert!(state.sleep_due(15.0 * MINUTE));
        assert!(!state.sleep_due(16.0 * MINUTE));
    }

    #[test]
    fn a_loop_can_be_set_and_cleared() {
        let mut state = playing(2, 0);
        state.time = 10.0;
        state.mark(Mark::A);
        assert_eq!(state.loop_back(), None);
        state.mark(Mark::B);
        assert_eq!((state.loop_a, state.loop_b), (Some(10.0), Some(10.5)));
        state.time = 10.6;
        assert_eq!(state.loop_back(), Some(10.0));
        state.mark(Mark::B);
        assert_eq!((state.loop_a, state.loop_b), (None, None));
    }

    #[test]
    fn a_loop_does_not_survive_the_track() {
        let mut state = playing(2, 0);
        state.mark(Mark::B);
        state.select(Some(1));
        assert_eq!((state.loop_a, state.loop_b), (None, None));
    }

    #[test]
    fn relative_seeks_stay_inside_the_track() {
        let mut state = playing(1, 0);
        assert_eq!(state.seek_by(15.0), None);
        (state.duration, state.time) = (20.0, 10.0);
        assert_eq!(state.seek_by(15.0), Some(20.0));
        assert_eq!(state.seek_by(-15.0), Some(0.0));
    }

    #[test]
    fn speed_moves_one_level_at_a_time() {
        let mut state = State::default();
        state.change_speed(1);
        assert_eq!(state.speed, 1.25);
        state.change_speed(9);
        assert_eq!(state.speed, 2.0);
        state.change_speed(-9);
        assert_eq!(state.speed, 0.5);
    }

    #[test]
    fn the_record_of_the_javascript_player_is_restored() {
        let saved = r#"{"albumId":"a","currentIdx":3,"currentTime":42.5,"volume":0.35,"volumeBeforeMute":0.35,
            "muted":false,"repeat":"all","shuffle":true,"sleepAt":900000,"isPlaying":true,"ts":1}"#;
        let state = State::restore(saved, 1000.0);
        assert_eq!((state.album_id.as_deref(), state.current, state.time), (Some("a"), Some(3), 42.5));
        assert_eq!(
            (state.volume, state.repeat, state.shuffle, state.playing),
            (0.35, Repeat::All, true, true)
        );
        let again = State::restore(&state.saved(2.0), 1000.0);
        assert_eq!(again.saved(2.0), state.saved(2.0));
    }

    #[test]
    fn damaged_or_expired_records_are_harmless() {
        for saved in ["", "null", "[]", "{\"volume\":\"loud\",\"currentIdx\":-1}", "{\"volume\":9}"] {
            let state = State::restore(saved, 0.0);
            assert!(state.current.is_none() && state.volume <= 1.0, "{saved}");
        }
        assert_eq!(State::restore("{\"sleepAt\":5}", 10.0).sleep_at, None);
    }
}
