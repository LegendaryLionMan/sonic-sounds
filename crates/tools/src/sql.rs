//! SQL on the studio database, for people who develop it.

use anyhow::{Result, ensure};
use sonic_core::db::{self, Connection};
use std::io::{BufRead, Write};
use std::path::Path;

const TABLES: &str = "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name";
const SCHEMA: &str =
    "SELECT sql || ';' AS sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY type DESC, name";
const WIDTH: usize = 40;

fn show(value: &serde_json::Value, width: usize) -> String {
    let text = match value {
        serde_json::Value::Null => "NULL".to_owned(),
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    if text.chars().count() <= width {
        return text;
    }
    text.chars().take(width - 1).chain(['…']).collect()
}

/// The result as a table. A single column keeps its whole text.
fn query(conn: &Connection, sql: &str) -> Result<String> {
    if conn.prepare(sql)?.column_count() == 0 {
        return Ok(format!("{} rows changed", conn.execute(sql, [])?));
    }
    let rows = db::rows(conn, sql, [])?;
    let names: Vec<String> = conn.prepare(sql)?.column_names().map(str::to_owned).collect();
    let width = if names.len() == 1 { usize::MAX } else { WIDTH };
    let cells: Vec<Vec<String>> =
        rows.iter().map(|row| names.iter().map(|name| show(&row[name.as_str()], width)).collect()).collect();
    if names.len() == 1 {
        return Ok(cells.concat().join("\n"));
    }
    let size = |column: usize| cells.iter().chain([&names]).map(|row| row[column].chars().count()).max();
    let sizes: Vec<_> = (0..names.len()).map(|column| size(column).unwrap_or(0)).collect();
    let line = |row: &Vec<String>| {
        let cells = row.iter().zip(&sizes).map(|(cell, size)| format!("{cell:<size$}"));
        cells.collect::<Vec<_>>().join(" | ").trim_end().to_owned()
    };
    let rule = sizes.iter().map(|size| "-".repeat(*size)).collect::<Vec<_>>().join("-+-");
    let body = cells.iter().map(line).collect::<Vec<_>>().join("\n");
    Ok(format!("{}\n{rule}\n{body}\n{} rows", line(&names), cells.len()))
}

pub fn run(path: &Path, text: Option<String>, tables: bool, schema: bool, write: bool) -> Result<()> {
    ensure!(path.is_file(), "no database at {}. Run: sonic-sounds seed", path.display());
    let conn = if write { db::open(path)? } else { db::open_read_only(path)? };
    let given = if tables { Some(TABLES.to_owned()) } else { schema.then(|| SCHEMA.to_owned()).or(text) };
    if let Some(text) = given {
        println!("{}", query(&conn, &text)?);
        return Ok(());
    }
    println!("{}\nWrite SQL, .tables, .schema or .quit", path.display());
    let mut lines = std::io::stdin().lock().lines();
    loop {
        print!("db> ");
        std::io::stdout().flush()?;
        let Some(line) = lines.next().transpose()? else { return Ok(()) };
        let text = match line.trim() {
            "" => continue,
            ".quit" | ".exit" => return Ok(()),
            ".tables" => TABLES,
            ".schema" => SCHEMA,
            text => text,
        };
        match query(&conn, text) {
            Ok(result) => println!("{result}"),
            Err(error) => println!("{error:#}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_tables_and_reading_is_the_default() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.db");
        let conn = db::open(&path).unwrap();
        assert_eq!(query(&conn, "CREATE TABLE t (id INTEGER, text TEXT)").unwrap(), "0 rows changed");
        assert_eq!(query(&conn, "INSERT INTO t VALUES (1, 'a'), (2, NULL)").unwrap(), "2 rows changed");
        assert_eq!(
            query(&conn, "SELECT * FROM t").unwrap(),
            "id | text\n---+-----\n1  | a\n2  | NULL\n2 rows"
        );
        assert_eq!(query(&conn, TABLES).unwrap(), "t");
        let reader = db::open_read_only(&path).unwrap();
        assert!(query(&reader, "DELETE FROM t").is_err());
    }
}
