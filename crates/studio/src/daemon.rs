//! Daemon lifecycle: lock, log, migrations, sweepers, HTTP, clean shutdown.

use crate::api;
use anyhow::{Context, Result, ensure};
use sonic_core::singleton::SingletonLock;
use sonic_core::sweepers::{self, Sweepers};
use sonic_core::{db, mmx, paths};
use std::fs::OpenOptions;
use std::io::Write;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Options {
    pub host: IpAddr,
    pub port: u16,
    pub db: PathBuf,
    pub lock: PathBuf,
    pub log: PathBuf,
}

/// Writes to the terminal and to the log file. The file is opened for each
/// line, so the rotation sweeper can move it on every platform.
struct Logger {
    path: PathBuf,
    turn: Mutex<()>,
}

impl log::Log for Logger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info && metadata.target().starts_with("sonic")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("{} [{}] {}: {}\n", db::now_ms(), record.target(), record.level(), record.args());
        let _turn = self.turn.lock();
        let _ = std::io::stdout().write_all(line.as_bytes());
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {}
}

fn start_logging(path: &std::path::Path) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    log::set_boxed_logger(Box::new(Logger { path: path.to_owned(), turn: Mutex::new(()) }))?;
    log::set_max_level(log::LevelFilter::Info);
    Ok(())
}

#[cfg(unix)]
async fn shutdown_signal() -> std::io::Result<&'static str> {
    use tokio::signal::unix::{SignalKind, signal};
    let (mut term, mut hangup) = (signal(SignalKind::terminate())?, signal(SignalKind::hangup())?);
    Ok(tokio::select! {
        result = tokio::signal::ctrl_c() => { result?; "SIGINT" }
        _ = term.recv() => "SIGTERM",
        _ = hangup.recv() => "SIGHUP",
    })
}

#[cfg(windows)]
async fn shutdown_signal() -> std::io::Result<&'static str> {
    use tokio::signal::windows::{ctrl_break, ctrl_close, ctrl_shutdown};
    let (mut stop, mut close, mut off) = (ctrl_break()?, ctrl_close()?, ctrl_shutdown()?);
    Ok(tokio::select! {
        result = tokio::signal::ctrl_c() => { result?; "Ctrl+C" }
        _ = stop.recv() => "Ctrl+Break",
        _ = close.recv() => "window closed",
        _ = off.recv() => "system shutdown",
    })
}

pub fn run(options: Options) -> Result<()> {
    ensure!(
        options.host.is_loopback(),
        "Sonic Sounds only listens on this computer: use 127.0.0.1 instead of {}",
        options.host
    );
    start_logging(&options.log)?;
    // The lock comes first: nothing below may touch data that another daemon uses.
    let lock = SingletonLock::acquire(&options.lock)?;
    log::info!("acquired singleton lock at {}", options.lock.display());
    let migrations = db::migrations::run(&options.db)?;
    log::info!("database ready (schema_version={})", migrations.schema_version);
    if let Some(backup) = migrations.backup {
        log::info!("previous database kept at {}", backup.display());
    }
    let recovered = db::jobs::recover_orphans(&db::open(&options.db)?)?;
    if recovered > 0 {
        log::warn!("{recovered} job(s) were interrupted by the previous shutdown");
    }
    if !api::interface_ready() {
        log::warn!("the interface is not built; run `cargo run -p sonic-tools -- web`");
    }

    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let result = runtime.block_on(async {
        let address = SocketAddr::new(options.host, options.port);
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .with_context(|| format!("cannot listen on {address}"))?;
        let sweepers = Sweepers::start(&sweepers::Paths {
            db: options.db.clone(),
            albums: paths::albums_root(),
            mirror: paths::mirror_dir(),
            log: options.log.clone(),
        })?;
        log::info!("listening on http://{}", listener.local_addr()?);
        let app = api::router(api::State { db: options.db.clone(), mmx: Arc::new(mmx::Client::from_env()) });
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let mut server = tokio::spawn(async move {
            axum::serve(listener, app).with_graceful_shutdown(async { drop(stopped.await) }).await
        });
        let outcome = tokio::select! {
            signal = shutdown_signal() => {
                log::info!("received {}; shutting down", signal?);
                mmx::cancel_all();
                drop(stop);
                // Open audio streams may never end on their own.
                match tokio::time::timeout(Duration::from_secs(2), &mut server).await {
                    Ok(result) => result?.map_err(Into::into),
                    Err(_) => { server.abort(); Ok(()) }
                }
            }
            result = &mut server => result?.map_err(Into::into),
        };
        mmx::cancel_all();
        for name in sweepers.stop(Duration::from_secs(5)) {
            log::warn!("sweeper {name} did not stop in time");
        }
        outcome
    });
    // Cancelled jobs still have to write their final status.
    runtime.shutdown_timeout(Duration::from_secs(5));
    drop(lock);
    log::info!("stopped");
    result
}
