//! Build queue: at most one row per album and pipeline layer.

use super::pipeline::LAYER_ORDER;
use super::{execute, now, row, rows};
use crate::{Row, compat};
use anyhow::{Context, Result, ensure};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, params, params_from_iter};

/// Queues a layer. Queueing it again returns the existing job.
pub fn queue(conn: &Connection, album: &str, layer: &str) -> Result<Row> {
    ensure!(
        LAYER_ORDER.contains(&layer),
        "Unknown layer_id: {layer}. Must be one of {}",
        compat::repr_list(&LAYER_ORDER)
    );
    let find =
        || row(conn, "SELECT * FROM build_jobs WHERE album_id = ? AND layer_id = ?", params![album, layer]);
    if let Some(job) = find()? {
        return Ok(job);
    }
    execute(
        conn,
        "INSERT INTO build_jobs (album_id, layer_id, status, attempts) VALUES (?, ?, 'todo', 0)
         ON CONFLICT (album_id, layer_id) DO NOTHING",
        params![album, layer],
    )?;
    find()?.context("job missing after insert")
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<Row>> {
    row(conn, "SELECT * FROM build_jobs WHERE id = ?", [id])
}

pub fn list(
    conn: &Connection,
    album: Option<&str>,
    layer: Option<&str>,
    status: Option<&str>,
    limit: Option<i64>,
) -> Result<Vec<Row>> {
    let (clause, mut values) =
        super::filter(&[("album_id =", album), ("layer_id =", layer), ("status =", status)]);
    values.push(Sql::Integer(limit.unwrap_or(-1)));
    let query = format!("SELECT * FROM build_jobs {clause} ORDER BY id ASC LIMIT ?");
    rows(conn, &query, params_from_iter(values))
}

/// Claims a job for one runner. Returns false while another run is in progress,
/// so two requests can never pay for the same generation.
pub fn claim(conn: &Connection, id: i64) -> Result<bool> {
    let query = "UPDATE build_jobs SET status = 'running', started_at = ?1, updated_at = ?1
                 WHERE id = ?2 AND status <> 'running'";
    Ok(execute(conn, query, params![now(), id])? > 0)
}

pub fn succeed(conn: &Connection, id: i64, output: Option<&str>, elapsed: f64) -> Result<()> {
    execute(
        conn,
        "UPDATE build_jobs
         SET status = 'done', completed_at = datetime('now'), updated_at = datetime('now'),
             error = NULL, output_path = COALESCE(?, output_path), elapsed_sec = ?, exit_code = 0
         WHERE id = ?",
        params![output, elapsed, id],
    )?;
    Ok(())
}

/// `blocked` needs a person to look; `failed` is final.
pub fn fail(conn: &Connection, id: i64, error: &str, exit_code: i32, status: &str) -> Result<()> {
    let error: String = error.chars().take(500).collect();
    execute(
        conn,
        "UPDATE build_jobs SET status = ?, error = ?, updated_at = datetime('now'),
                attempts = attempts + 1, exit_code = ? WHERE id = ?",
        params![status, error, exit_code, id],
    )?;
    Ok(())
}

/// Marks jobs left running by a daemon that died. Only the daemon runs jobs, so
/// it calls this once, after taking the singleton lock.
pub fn recover_orphans(conn: &Connection) -> Result<usize> {
    execute(
        conn,
        "UPDATE build_jobs SET status = 'crashed', error = 'daemon stopped during this job',
                updated_at = datetime('now') WHERE status = 'running'",
        [],
    )
}

/// Status names shown by the interface.
pub fn ui_status(status: &str) -> &str {
    match status {
        "todo" => "queued",
        "needs_approval" => "awaiting_approval",
        "running" => "in_progress",
        "done" => "succeeded",
        "crashed" => "failed",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::migrations::memory_with_album;

    #[test]
    fn a_running_job_cannot_be_claimed_twice() {
        let conn = memory_with_album("x");
        let id = queue(&conn, "x", "01_brief").unwrap()["id"].as_i64().unwrap();
        assert_eq!(queue(&conn, "x", "01_brief").unwrap()["id"], id);
        assert!(claim(&conn, id).unwrap());
        assert!(!claim(&conn, id).unwrap());
        fail(&conn, id, "x", 3, "blocked").unwrap();
        assert!(claim(&conn, id).unwrap(), "a blocked job can be retried");
        succeed(&conn, id, Some("out"), 1.5).unwrap();
        let job = get(&conn, id).unwrap().unwrap();
        assert_eq!((&job["status"], &job["attempts"]), (&"done".into(), &1.into()));
        assert!(queue(&conn, "x", "zz").is_err());
    }

    #[test]
    fn jobs_left_running_can_be_retried_after_recovery() {
        let conn = memory_with_album("x");
        let id = queue(&conn, "x", "01_brief").unwrap()["id"].as_i64().unwrap();
        claim(&conn, id).unwrap();
        assert_eq!(recover_orphans(&conn).unwrap(), 1);
        assert_eq!(get(&conn, id).unwrap().unwrap()["status"], "crashed");
        assert!(claim(&conn, id).unwrap());
    }
}
