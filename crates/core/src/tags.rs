//! ID3v2.4 tags for mastered tracks and for whole album folders.

use anyhow::{Context, Result};
use id3::frame::{Comment, Lyrics, Picture, PictureType};
use id3::{Tag, TagLike, Version};
use std::path::Path;

#[derive(Default)]
pub struct Tags<'a> {
    pub artist: &'a str,
    pub album: &'a str,
    pub title: &'a str,
    pub track: String,
    pub year: i32,
    pub isrc: Option<&'a str>,
    pub album_artist: Option<&'a str>,
    pub genre: Option<&'a str>,
    pub comment: Option<&'a str>,
    pub lyrics: Option<&'a str>,
    /// Image file and its description.
    pub cover: Option<(&'a Path, &'a str)>,
}

/// Adds or replaces the given tags. Other tags and the audio stay as they are.
pub fn write(path: &Path, tags: &Tags) -> Result<()> {
    let mut tag = match Tag::read_from_path(path) {
        Ok(tag) => tag,
        Err(error) if matches!(error.kind, id3::ErrorKind::NoTag) => Tag::new(),
        Err(error) => return Err(error).with_context(|| format!("cannot read tags of {}", path.display())),
    };
    for (id, value) in [
        ("TPE1", Some(tags.artist)),
        ("TALB", Some(tags.album)),
        ("TIT2", Some(tags.title)),
        ("TRCK", Some(&*tags.track)),
        ("TDRC", Some(&*tags.year.to_string())),
        ("TSRC", tags.isrc),
        ("TPE2", tags.album_artist),
        ("TCON", tags.genre),
    ] {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            tag.set_text(id, value);
        }
    }
    if let Some(text) = tags.comment {
        tag.add_frame(Comment { lang: "eng".into(), description: String::new(), text: text.into() });
    }
    if let Some(text) = tags.lyrics {
        tag.add_frame(Lyrics { lang: "eng".into(), description: String::new(), text: text.into() });
    }
    if let Some((cover, description)) = tags.cover {
        let data = std::fs::read(cover).with_context(|| format!("cannot read {}", cover.display()))?;
        tag.remove_picture_by_type(PictureType::CoverFront);
        tag.add_frame(Picture {
            mime_type: crate::storage::mime(cover).into(),
            picture_type: PictureType::CoverFront,
            description: description.into(),
            data,
        });
    }
    tag.write_to_path(path, Version::Id3v24).with_context(|| format!("cannot tag {}", path.display()))
}

/// Track number and title from names such as `v2-05-dawn-index.clean`.
pub fn parse_stem(stem: &str) -> (u32, String) {
    let mut name = stem;
    if let Some(rest) = name.strip_prefix('v')
        && let Some((version, rest)) = rest.split_once('-')
        && !version.is_empty()
        && version.bytes().all(|b| b.is_ascii_digit())
    {
        name = rest;
    }
    if let Some((head, suffix)) = name.rsplit_once('.')
        && (matches!(suffix, "clean" | "padded")
            || suffix
                .strip_prefix('v')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
    {
        name = head;
    }
    let digits = name.bytes().take_while(u8::is_ascii_digit).count();
    let number = name[..digits].parse().unwrap_or(0);
    let title = if digits > 0 { name[digits..].trim_start_matches('-') } else { name };
    let words: Vec<_> = title
        .split('-')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or(String::new(), |first| first.to_uppercase().chain(chars).collect())
        })
        .collect();
    (number, words.join(" "))
}

/// Lyrics without the heading, the `**Key:** value` lines and the production note.
pub fn lyrics_text(markdown: &str) -> String {
    let is_meta = |line: &str| {
        line.trim().strip_prefix("**").and_then(|rest| rest.split_once(":**")).is_some_and(|(key, value)| {
            !key.is_empty()
                && key.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !value.trim().is_empty()
        })
    };
    let lines: Vec<_> = markdown
        .lines()
        .filter(|line| !line.starts_with("# ") && !line.starts_with("Production:") && !is_meta(line))
        .collect();
    lines.join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_every_tag_and_keeps_the_audio_and_other_frames() {
        let dir = tempfile::tempdir().unwrap();
        let (mp3, cover) = (dir.path().join("a.mp3"), dir.path().join("c.png"));
        let audio: Vec<u8> = [0xff, 0xfb, 0x90, 0x64].iter().copied().cycle().take(4000).collect();
        std::fs::write(&mp3, &audio).unwrap();
        std::fs::write(&cover, b"png").unwrap();
        let mut existing = Tag::new();
        existing.set_text("TBPM", "96");
        existing.write_to_path(&mp3, Version::Id3v24).unwrap();
        let tags = Tags {
            artist: "Maren Sol",
            album: "Ú",
            title: "Dusk",
            track: "1".into(),
            year: 2026,
            isrc: Some("USS1Z2500001"),
            lyrics: Some("la\nla"),
            cover: Some((&cover, "cover")),
            ..Default::default()
        };
        write(&mp3, &tags).unwrap();
        write(&mp3, &tags).unwrap();
        let tag = Tag::read_from_path(&mp3).unwrap();
        assert_eq!(tag.version(), Version::Id3v24);
        let text = |id: &str| tag.get(id).unwrap().content().text().unwrap().to_owned();
        assert_eq!(
            ["TPE1", "TALB", "TIT2", "TRCK", "TDRC", "TSRC", "TBPM"].map(text),
            ["Maren Sol", "Ú", "Dusk", "1", "2026", "USS1Z2500001", "96"]
        );
        assert_eq!(tag.pictures().count(), 1);
        assert_eq!(tag.pictures().next().unwrap().mime_type, "image/png");
        assert_eq!(tag.lyrics().next().unwrap().text, "la\nla");
        assert!(std::fs::read(&mp3).unwrap().ends_with(&audio));
    }

    #[test]
    fn reads_track_names() {
        assert_eq!(parse_stem("01-dusk-index"), (1, "Dusk Index".into()));
        assert_eq!(parse_stem("v2-05-twenty-two.clean"), (5, "Twenty Two".into()));
        assert_eq!(parse_stem("vinyl"), (0, "Vinyl".into()));
        assert_eq!(parse_stem("12-standing-still.v3"), (12, "Standing Still".into()));
    }

    #[test]
    fn strips_metadata_from_lyrics() {
        let text = "# Title\n**Mood:** calm\nProduction: x\n\n[Verse]\nHello **you**\n";
        assert_eq!(lyrics_text(text), "[Verse]\nHello **you**");
    }
}
