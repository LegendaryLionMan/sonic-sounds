//! `sonic-sounds`: the daemon and its command line.

mod api;
mod daemon;
mod http;

use anyhow::{Context, Result, bail};
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};
use sonic_core::db::events::{self, NewEvent};
use sonic_core::db::{self, albums, migrations, pipeline, queries, seed, sessions};
use sonic_core::singleton::SingletonLock;
use sonic_core::{Row, finalize, invoke, mmx, paths, production};
use std::net::IpAddr;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "sonic-sounds", version, about = "Local-first music-album studio")]
struct Cli {
    /// Database file [default: SONIC_SOUNDS_DB_PATH or .meta/sonic-sounds.db]
    #[arg(long, global = true, value_name = "PATH")]
    db: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Start the local daemon
    Serve {
        #[arg(long, default_value_t = 8765)]
        port: u16,
        #[arg(long, default_value = "127.0.0.1")]
        host: IpAddr,
        /// Singleton lock file
        #[arg(long)]
        lock: Option<PathBuf>,
        /// Log file
        #[arg(long)]
        log: Option<PathBuf>,
    },
    /// Four-line status summary
    Status,
    /// List albums, sessions or artists
    List {
        what: What,
        /// Only sessions of this album
        #[arg(long)]
        album: Option<String>,
    },
    /// Append a user message to a session
    Chat {
        #[arg(long)]
        session: String,
        #[arg(long)]
        message: String,
    },
    /// Pause a session
    Pause { session: String },
    /// Resume a session
    Resume { session: String },
    /// Complete a session
    Complete { session: String },
    /// Run a pipeline layer or a MiniMax action
    Invoke(Invoke),
    /// Master, tag and close an album
    Finalize {
        album: String,
        /// Copy the tracks without mastering
        #[arg(long)]
        skip_mastering: bool,
        #[arg(long)]
        no_id3: bool,
        #[arg(long, default_value_t = -14.0, allow_negative_numbers = true)]
        target_lufs: f64,
        #[arg(long, default_value_t = -1.0, allow_negative_numbers = true)]
        true_peak_dbtp: f64,
    },
    /// Apply pending database migrations
    Migrate,
    /// Create the example album Half-Light Hours
    Seed {
        /// Replace the existing database
        #[arg(long)]
        force: bool,
    },
    /// Copy the database, including recent changes
    Backup {
        /// Target file [default: next to the database]
        target: Option<PathBuf>,
    },
    /// Replace the database with a backup, keeping the current one
    Restore { source: PathBuf },
    /// Tag every MP3 of an album folder
    Tag {
        album_dir: PathBuf,
        #[arg(long)]
        artist: String,
        #[arg(long)]
        album: String,
        #[arg(long)]
        year: i32,
        #[arg(long)]
        genre: Option<String>,
        #[arg(long)]
        comment: Option<String>,
        /// Cover image [default: cover-art/album-cover-front-square.jpg]
        #[arg(long)]
        cover: Option<PathBuf>,
    },
    /// Create synced lyrics (.lrc) from the Markdown lyrics
    Lrc {
        album_dir: PathBuf,
        #[arg(long)]
        artist: String,
        #[arg(long)]
        album: String,
    },
    /// Record which model, prompt and flags produced each track
    Manifest {
        album_dir: PathBuf,
        #[arg(long)]
        track: Option<String>,
        /// Keep the previous manifest in its history
        #[arg(long)]
        regen: bool,
    },
    /// Lock the sonic DNA of an album in its intake file
    LockBrief {
        album_dir: PathBuf,
        #[arg(long)]
        intake: Option<PathBuf>,
        /// Replace a derived field, such as `--set mood="calm"`
        #[arg(long = "set", value_name = "FIELD=VALUE")]
        overrides: Vec<String>,
        #[arg(long, default_value = "agent")]
        locked_by: String,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Compare generations with the locked sonic DNA
    Drift {
        /// Not needed with --compare
        album_dir: Option<PathBuf>,
        #[arg(long)]
        track: Option<String>,
        /// Check a new prompt file instead of the manifests
        #[arg(long)]
        prompt: Option<PathBuf>,
        /// Compare two manifests with each other
        #[arg(long, num_args = 2, value_names = ["BEFORE", "AFTER"])]
        compare: Vec<PathBuf>,
        /// Fields that may change, separated by commas
        #[arg(long, value_delimiter = ',')]
        allow: Vec<String>,
    },
    /// Check that every album file has an identical copy in the mirror
    VerifyMirror {
        #[arg(long)]
        mirror: Option<PathBuf>,
    },
    /// Check the database, ffmpeg and MiniMax
    Doctor,
}

#[derive(Clone, ValueEnum)]
enum What {
    Albums,
    Sessions,
    Artists,
}

#[derive(Args)]
struct Invoke {
    /// Layer such as `06_cover_art`, or action such as `image.generate`
    action: String,
    #[arg(long, default_value = seed::ALBUM_ID)]
    album: String,
    #[arg(long, default_value = "")]
    prompt: String,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    voice: Option<String>,
    #[arg(long)]
    audio_file: Option<String>,
    #[arg(long)]
    image_path: Option<String>,
    /// Show what would run
    #[arg(long)]
    dry_run: bool,
}

fn print(value: impl Into<Value>) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(&value.into())?);
    Ok(())
}

fn field<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn list(conn: &db::Connection, what: &What, album: Option<&str>) -> Result<()> {
    match what {
        What::Albums => {
            let rows = albums::list_albums(conn, None)?;
            if rows.is_empty() {
                println!("(no albums)");
                return Ok(());
            }
            println!("{:<30} {:<40} {:<10} CREATED", "ID", "TITLE", "STATUS");
            for row in rows {
                let [id, title, status, created] =
                    ["id", "title", "status", "created_at"].map(|key| field(&row, key));
                println!("{id:<30} {title:<40} {status:<10} {created}");
            }
        }
        What::Sessions => {
            let rows = sessions::list_sessions(conn, album, None)?;
            if rows.is_empty() {
                println!("(no sessions)");
                return Ok(());
            }
            println!("{:<40} {:<30} {:<10} LAST ACTIVITY", "ID", "ALBUM", "STATUS");
            for row in rows {
                let [id, album, status, last] =
                    ["id", "album_id", "status", "last_activity_at"].map(|key| field(&row, key));
                println!("{id:<40} {album:<30} {status:<10} {last}");
            }
        }
        What::Artists => {
            let rows = albums::list_artists(conn)?;
            if rows.is_empty() {
                println!("(no artists)");
                return Ok(());
            }
            println!("{:<30} NAME", "ID");
            for row in rows {
                println!("{:<30} {}", field(&row, "id"), field(&row, "name"));
            }
        }
    }
    Ok(())
}

fn run_invoke(options: Invoke) -> Result<ExitCode> {
    let layer = pipeline::layer(&options.action).ok();
    let layer_id = layer.as_ref().map_or("manual", |layer| &layer.id).to_owned();
    let action = match &layer {
        Some(layer) => layer.mmx_action.clone(),
        None => Some(options.action.clone()),
    };
    if options.dry_run {
        print(json!({
            "dry_run": true, "album": options.album, "layer_id": layer_id, "action": action, "model": options.model,
            "prompt": options.prompt,
        }))?;
        return Ok(ExitCode::SUCCESS);
    }
    sonic_core::storage::Workspace::new(&options.album)?;
    let given = [
        ("prompt", Some(options.prompt)),
        ("model", options.model),
        ("voice", options.voice),
        ("audio_file", options.audio_file),
        ("image_path", options.image_path),
    ];
    let request: Row = given
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key.to_owned(), value.into())))
        .collect();
    let client = mmx::Client::from_env();
    let result = invoke::invoke(
        &client,
        action.as_deref(),
        &options.album,
        &layer_id,
        &paths::albums_root(),
        &request,
        false,
    )?;
    print(json!({
        "ok": result.ok(),
        "action": result.action,
        "model": result.model,
        "exit_code": result.exit_code,
        "output_path": result.output_path,
        "stderr": result.stderr.chars().take(300).collect::<String>(),
    }))?;
    Ok(match result.exit_code {
        0 => ExitCode::SUCCESS,
        code => ExitCode::from(u8::try_from(code).unwrap_or(1).max(1)),
    })
}

fn doctor(db_path: &std::path::Path) -> Result<ExitCode> {
    let mmx = mmx::doctor();
    let counts = if db_path.is_file() {
        db::open_read_only(db_path).and_then(|conn| {
            db::check(&conn)?;
            queries::global_status(&conn)
        })
    } else {
        Err(anyhow::anyhow!("database not found; run `sonic-sounds migrate` or `sonic-sounds seed`"))
    };
    let healthy = counts.is_ok() && mmx["installed"] == true;
    let tool = |name: &str| paths::which(name).map(|path| path.to_string_lossy().into_owned());
    print(json!({
        "sonic_sounds_version": sonic_core::VERSION,
        "root": paths::root().to_string_lossy(),
        "interface_ready": api::interface_ready(),
        "db_path": db_path.to_string_lossy(),
        "db_ok": counts.is_ok(),
        "db_counts": counts.unwrap_or_else(|error| {
            Row::from_iter([("error".to_owned(), format!("{error:#}").into())])
        }),
        "ffmpeg": tool("ffmpeg"),
        "ffprobe": tool("ffprobe"),
        "mmx": mmx,
    }))?;
    Ok(if healthy { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Exit codes: 0 without drift, 1 with drift, 2 when nothing can be compared.
fn drift(
    album_dir: Option<PathBuf>,
    track: Option<&str>,
    prompt: Option<PathBuf>,
    compare: &[PathBuf],
    allow: &[String],
) -> Result<ExitCode> {
    let load = || -> Result<(Row, Vec<(String, Row)>)> {
        if let [before, after] = compare {
            let state = production::manifest_state(after)?;
            return Ok((production::manifest_state(before)?, vec![(after.display().to_string(), state)]));
        }
        let dir = std::path::absolute(album_dir.context("an album folder is required")?)?;
        let locked = production::sonic_dna(&dir)?
            .context("no locked sonic DNA; run `sonic-sounds lock-brief` first")?;
        let states = match prompt {
            Some(path) => vec![(path.display().to_string(), production::prompt_state(&path)?)],
            None => production::manifests(&dir, track)?
                .into_iter()
                .map(|(name, path)| Ok((name, production::manifest_state(&path)?)))
                .collect::<Result<_>>()?,
        };
        Ok((locked, states))
    };
    let (locked, states) = match load() {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("error: {error:#}");
            return Ok(ExitCode::from(2));
        }
    };
    let mut drifted = false;
    for (name, state) in states {
        let found = production::drift(&state, &locked, allow);
        println!(
            "{name}: {}",
            if found.is_empty() { "in lock".into() } else { format!("{} change(s)", found.len()) }
        );
        for change in &found {
            println!("  {} ({}): {} -> {}", change.field, change.severity, change.locked, change.current);
        }
        drifted |= !found.is_empty();
    }
    Ok(if drifted { ExitCode::FAILURE } else { ExitCode::SUCCESS })
}

/// Holds the daemon lock while a command replaces the database.
fn exclusive() -> Result<SingletonLock> {
    SingletonLock::acquire(&paths::lock_path()).context("stop the daemon first")
}

fn run(cli: Cli) -> Result<ExitCode> {
    let db_path = cli.db.unwrap_or_else(paths::db_path);
    let Some(command) = cli.command else {
        Cli::command().print_help()?;
        return Ok(ExitCode::SUCCESS);
    };
    let open = || {
        anyhow::ensure!(
            db_path.is_file(),
            "database not found: {} (run `sonic-sounds migrate`)",
            db_path.display()
        );
        db::open(&db_path)
    };
    let changed = |result: Option<Row>, verb: &str, failure: String| match result {
        Some(row) => {
            println!("{verb}: {} status={}", field(&row, "id"), field(&row, "status"));
            Ok(())
        }
        None => bail!(failure),
    };
    match command {
        Command::Serve { port, host, lock, log } => daemon::run(daemon::Options {
            host,
            port,
            db: db_path,
            lock: lock.unwrap_or_else(paths::lock_path),
            log: log.unwrap_or_else(paths::log_path),
        })?,
        Command::Status => println!("{}", queries::status_lines(&queries::global_status(&open()?)?)),
        Command::List { what, album } => list(&open()?, &what, album.as_deref())?,
        Command::Chat { session, message } => {
            let event = NewEvent {
                session: Some(&session),
                role: "user",
                kind: "chat",
                content: Some(&message),
                ..Default::default()
            };
            println!("event_id: {}", events::create(&open()?, &event)?["id"]);
        }
        Command::Pause { session } => changed(
            sessions::pause_session(&open()?, &session)?,
            "paused",
            format!("pause failed: session {session} not found or invalid state"),
        )?,
        Command::Resume { session } => changed(
            sessions::resume_session(&open()?, &session)?,
            "resumed",
            format!("resume failed: session {session} not found, not paused, or 3 sessions already active"),
        )?,
        Command::Complete { session } => changed(
            sessions::complete_session(&open()?, &session)?,
            "completed",
            format!("complete failed: session {session} not found or already done"),
        )?,
        Command::Invoke(options) => return run_invoke(options),
        Command::Finalize { album, skip_mastering, no_id3, target_lufs, true_peak_dbtp } => {
            open()?;
            let options = finalize::Options {
                target_lufs,
                true_peak: true_peak_dbtp,
                skip_mastering,
                id3: !no_id3,
                ..Default::default()
            };
            let result = finalize::run(&db_path, &album, &options)?;
            print(result.with_context(|| format!("finalize failed: album not found: '{album}'"))?)?;
        }
        Command::Migrate => {
            let names = |list: &[(i64, &str)]| {
                list.iter()
                    .map(|(version, name)| json!({"version": version, "name": name}))
                    .collect::<Vec<_>>()
            };
            let report = migrations::run(&db_path)?;
            print(json!({
                "schema_version": report.schema_version,
                "applied": names(&report.applied),
                "skipped": names(&report.skipped),
                "backup": report.backup.map(|path| path.to_string_lossy().into_owned()),
                "errors": [],
            }))?;
        }
        Command::Seed { force } => {
            let _lock = if force && db_path.exists() { Some(exclusive()?) } else { None };
            let canonical = seed::default_canonical();
            if !canonical.exists() {
                eprintln!("album media not found at {}; only the metadata is created", canonical.display());
            }
            print(seed::run(&db_path, &canonical, force)?)?;
        }
        Command::Backup { target } => {
            let target = target.unwrap_or_else(|| db::sibling(&db_path, "backup"));
            db::backup(&db_path, &target)?;
            println!("{}", target.display());
        }
        Command::Restore { source } => {
            let _lock = exclusive()?;
            match db::restore(&source, &db_path)? {
                Some(kept) => println!("restored; the previous database is at {}", kept.display()),
                None => println!("restored"),
            }
        }
        Command::Tag { album_dir, artist, album, year, genre, comment, cover } => {
            let shared = production::AlbumTags {
                artist: &artist,
                album: &album,
                year,
                genre: genre.as_deref(),
                comment: comment.as_deref(),
                cover: cover.as_deref(),
            };
            let tagged = production::tag_album(&album_dir, &shared)?;
            println!("{} track(s) tagged", tagged.len());
        }
        Command::Lrc { album_dir, artist, album } => {
            for (name, seconds) in production::write_lrc(&album_dir, &artist, &album)? {
                println!("{name}.lrc ({seconds:.1}s)");
            }
        }
        Command::Manifest { album_dir, track, regen } => {
            let dir = std::path::absolute(album_dir)?;
            let mut failed = false;
            for name in production::track_names(&dir, track.as_deref())? {
                match production::write_manifest(&dir, &name, regen) {
                    Ok(path) => println!("{}", path.display()),
                    Err(error) => {
                        eprintln!("{name}: {error:#}");
                        failed = true;
                    }
                }
            }
            if failed {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::LockBrief { album_dir, intake, overrides, locked_by, force, dry_run } => {
            let overrides = overrides
                .iter()
                .map(|item| {
                    let (key, value) =
                        item.split_once('=').with_context(|| format!("expected FIELD=VALUE: {item}"))?;
                    Ok((key.to_owned(), value.into()))
                })
                .collect::<Result<Row>>()?;
            let options = production::LockOptions { intake, overrides, locked_by, force, dry_run };
            let (path, dna) = production::lock_brief(&std::path::absolute(album_dir)?, &options)?;
            print(dna)?;
            eprintln!("{} {}", if dry_run { "not written:" } else { "locked in" }, path.display());
        }
        Command::Drift { album_dir, track, prompt, compare, allow } => {
            return drift(album_dir, track.as_deref(), prompt, &compare, &allow);
        }
        Command::VerifyMirror { mirror } => {
            let mirror = mirror.unwrap_or_else(paths::mirror_dir);
            let report = production::verify_mirror(&paths::albums_root(), &mirror)?;
            let healthy = report["ok"] == true;
            print(report)?;
            if !healthy {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Doctor => return doctor(&db_path),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
