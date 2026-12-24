//! One module per page of `site/`. Each has pure functions that write markup from API answers.

pub mod album;
pub mod albums;
pub mod dashboard;
pub mod guide;
pub mod intake;
pub mod library;
pub mod studio;
pub mod workspace;

use crate::text::{esc, field, first};
use serde_json::Value;

/// The 12 layers of `pipeline-deps.json`, as the build runner knows them.
pub const LAYERS: [(&str, &str); 12] = [
    ("01_brief", "Brief"),
    ("02_lyrics_drafts", "Lyrics Drafts"),
    ("03_lyrics_finalize", "Lyrics Finalize"),
    ("04_vocal_recordings", "Vocal Recordings"),
    ("05_instrumental", "Instrumental"),
    ("06_cover_art", "Cover Art"),
    ("07_cassette_sticker", "Cassette Sticker"),
    ("08_audio_mastering", "Audio Mastering"),
    ("09_metadata_isrc", "Metadata + ISRC"),
    ("10_distribution", "Distribution"),
    ("11_press_kit", "Press Kit"),
    ("12_finalize", "Finalize"),
];

/// Album title and artist of a session, from the list of albums.
fn album_of<'a>(session: &Value, albums: &'a [Value]) -> Option<&'a Value> {
    albums.iter().find(|album| album["id"] == session["album_id"])
}

fn session_title(session: &Value, albums: &[Value]) -> String {
    album_of(session, albums)
        .map_or_else(|| first(session, &["album_id", "id"]), |album| field(album, "title"))
}

fn cover(id: &str) -> String {
    format!("/api/albums/{}/cover", crate::text::encode(id))
}

fn note(text: &str) -> String {
    format!("<p class=\"hand empty-line\">{}</p>", esc(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layers_are_those_of_the_pipeline() {
        let pipeline: Value = serde_json::from_str(include_str!("../../../../pipeline-deps.json")).unwrap();
        let known: Vec<_> = pipeline["days"].as_array().unwrap().iter().map(|day| field(day, "id")).collect();
        assert_eq!(known, LAYERS.map(|layer| layer.0));
    }
}
