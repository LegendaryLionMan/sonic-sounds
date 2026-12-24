//! Artists, albums, tracks and assets.

use super::{execute, row, rows, sql, text, update};
use crate::Row;
use anyhow::{Context, Result};
use rusqlite::{Connection, params, params_from_iter};
use serde_json::Value;

const ALBUM_FIELDS: &[&str] = &[
    "title",
    "primary_artist_id",
    "status",
    "release_date",
    "runtime_min",
    "cover_path",
    "cassette_sticker_path",
    "isrc",
    "m09_sonic_dna",
];
const TRACK_FIELDS: &[&str] =
    &["title", "duration_sec", "isrc", "lyrics_path", "lrc_path", "mp3_path", "mood", "cover_path", "status"];

pub fn list_artists(conn: &Connection) -> Result<Vec<Row>> {
    rows(conn, "SELECT * FROM artists ORDER BY name", [])
}

pub fn get_artist(conn: &Connection, id: &str) -> Result<Option<Row>> {
    row(conn, "SELECT * FROM artists WHERE id = ?", [id])
}

pub fn create_artist(
    conn: &Connection,
    id: &str,
    name: &str,
    persona: Option<&str>,
    fictional: bool,
) -> Result<Row> {
    execute(
        conn,
        "INSERT INTO artists (id, name, persona, is_fictional, is_default) VALUES (?, ?, ?, ?, 0)",
        params![id, name, persona, fictional],
    )?;
    get_artist(conn, id)?.context("artist missing after insert")
}

pub fn list_albums(conn: &Connection, status: Option<&str>) -> Result<Vec<Row>> {
    let (clause, values) = super::filter(&[("status =", status)]);
    let query = format!("SELECT * FROM albums {clause} ORDER BY created_at DESC");
    rows(conn, &query, params_from_iter(values))
}

pub fn get_album(conn: &Connection, id: &str) -> Result<Option<Row>> {
    row(conn, "SELECT * FROM albums WHERE id = ?", [id])
}

/// `fields` must hold `id`, `title` and `primary_artist_id`; the rest is optional.
pub fn create_album(conn: &Connection, fields: &Row) -> Result<Row> {
    let get = |key: &str| fields.get(key).unwrap_or(&Value::Null);
    let status = fields.get("status").cloned().unwrap_or_else(|| "active".into());
    let mut values = vec![sql(get("id"))?, sql(get("title"))?, sql(get("primary_artist_id"))?, sql(&status)?];
    for key in &ALBUM_FIELDS[3..] {
        values.push(sql(get(key))?);
    }
    let id = values[0].clone();
    execute(
        conn,
        "INSERT INTO albums (id, title, primary_artist_id, status, release_date, runtime_min,
                             cover_path, cassette_sticker_path, isrc, m09_sonic_dna)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params_from_iter(values),
    )?;
    row(conn, "SELECT * FROM albums WHERE id = ?", [id])?.context("album missing after insert")
}

pub fn update_album(conn: &Connection, id: &str, fields: &Row) -> Result<Option<Row>> {
    update(conn, "albums", id, fields, ALBUM_FIELDS, true)?;
    get_album(conn, id)
}

pub fn set_album_status(conn: &Connection, id: &str, status: &str) -> Result<Option<Row>> {
    update_album(conn, id, &Row::from_iter([("status".to_owned(), status.into())]))
}

pub fn list_tracks(conn: &Connection, album: &str) -> Result<Vec<Row>> {
    rows(conn, "SELECT * FROM tracks WHERE album_id = ? ORDER BY track_num", [album])
}

pub fn count_tracks(conn: &Connection, album: &str) -> Result<i64> {
    super::count(conn, "SELECT COUNT(*) FROM tracks WHERE album_id = ?", [album])
}

pub fn get_track(conn: &Connection, id: &str) -> Result<Option<Row>> {
    row(conn, "SELECT * FROM tracks WHERE id = ?", [id])
}

/// The track id is `<album>:<number>`, with the number padded to two digits.
pub fn create_track(
    conn: &Connection,
    album: &str,
    number: i64,
    title: &str,
    mood: Option<&str>,
    duration: &Value,
) -> Result<Row> {
    let id = format!("{album}:{number:02}");
    execute(
        conn,
        "INSERT INTO tracks (id, album_id, track_num, title, duration_sec, mood, status)
         VALUES (?, ?, ?, ?, ?, ?, 'todo')",
        params![id, album, number, title, sql(duration)?, mood],
    )?;
    get_track(conn, &id)?.context("track missing after insert")
}

pub fn update_track(conn: &Connection, id: &str, fields: &Row) -> Result<Option<Row>> {
    update(conn, "tracks", id, fields, TRACK_FIELDS, true)?;
    get_track(conn, id)
}

pub fn list_assets(conn: &Connection, album: &str, kind: Option<&str>) -> Result<Vec<Row>> {
    let (clause, mut values) = super::filter(&[("AND kind =", kind)]);
    values.insert(0, text(album));
    let clause = clause.trim_start_matches("WHERE ");
    let query = format!("SELECT * FROM assets WHERE album_id = ? {clause} ORDER BY id");
    rows(conn, &query, params_from_iter(values))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::migrations::memory;
    use serde_json::json;

    fn album(id: &str) -> Row {
        json!({"id": id, "title": "T", "primary_artist_id": "a"}).as_object().unwrap().clone()
    }

    #[test]
    fn album_updates_touch_only_the_given_known_fields() {
        let conn = memory();
        create_artist(&conn, "a", "A", None, false).unwrap();
        create_album(&conn, &album("x")).unwrap();
        let change = json!({"title": "New", "id": "evil", "isrc": null});
        let row = update_album(&conn, "x", change.as_object().unwrap()).unwrap().unwrap();
        assert_eq!(
            (&row["title"], &row["id"], &row["status"]),
            (&json!("New"), &json!("x"), &json!("active"))
        );
        assert!(get_album(&conn, "evil").unwrap().is_none());
    }

    #[test]
    fn integrity_errors_keep_the_sqlite_message() {
        let conn = memory();
        create_artist(&conn, "a", "A", None, false).unwrap();
        create_album(&conn, &album("x")).unwrap();
        let error = create_album(&conn, &album("x")).unwrap_err().to_string();
        assert_eq!(error, "UNIQUE constraint failed: albums.id");
        let mut orphan = album("y");
        orphan["primary_artist_id"] = "ghost".into();
        assert_eq!(create_album(&conn, &orphan).unwrap_err().to_string(), "FOREIGN KEY constraint failed");
    }

    #[test]
    fn tracks_are_numbered_and_ordered() {
        let conn = memory();
        create_artist(&conn, "a", "A", None, false).unwrap();
        create_album(&conn, &album("x")).unwrap();
        create_track(&conn, "x", 10, "Ten", None, &json!(200)).unwrap();
        create_track(&conn, "x", 2, "Two", Some("calm"), &Value::Null).unwrap();
        let ids: Vec<_> = list_tracks(&conn, "x").unwrap().into_iter().map(|t| t["id"].clone()).collect();
        assert_eq!(ids, ["x:02", "x:10"]);
        assert_eq!(count_tracks(&conn, "x").unwrap(), 2);
    }
}
