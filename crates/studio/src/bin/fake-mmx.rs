//! Stand-in for the `mmx` CLI, used only by the tests. It never calls a service.

use std::io::Write;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(log) = std::env::var_os("FAKE_MMX_LOG")
        && let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(log)
    {
        let _ = writeln!(log, "{}", args.join(" "));
    }
    let value = |flag: &str| args.iter().position(|arg| arg == flag).and_then(|index| args.get(index + 1));
    let usage = r#"{"model_remains":[{"model_name":"general","current_interval_remaining_percent":81,"remains_time":3600000},{"model_name":"video","current_interval_remaining_percent":64,"remains_time":3600000}]}"#;
    match (args.first().map(String::as_str), args.get(1).map(String::as_str)) {
        (Some("--version"), _) => return println!("mmx 1.0.31"),
        (Some("--help"), _) => return println!("  image\n  music"),
        (Some("auth"), _) => {
            return println!(
                r#"{{"method":"api_key","source":"env","key":"sk-test-000011112222","usage":{usage}}}"#
            );
        }
        (Some("quota"), _) => return println!("{usage}"),
        _ => {}
    }
    let prompt = value("--prompt").map(String::as_str).unwrap_or_default();
    for (word, code, message) in
        [("FAIL", 3, "simulated failure"), ("QUOTA", 4, "quota exceeded"), ("NETWORK", 6, "transport error")]
    {
        if prompt.contains(word) {
            eprintln!("{message}");
            std::process::exit(code);
        }
    }
    if prompt.contains("SLOW") {
        std::thread::sleep(Duration::from_secs(if prompt.contains("VERY") { 60 } else { 2 }));
    }
    let target = match (value("--out-dir"), value("--out").or_else(|| value("--download"))) {
        (Some(dir), _) => format!("{dir}/image-001.png"),
        (None, Some(out)) if std::path::Path::new(out).is_dir() => format!("{out}/track.mp3"),
        (None, Some(out)) => out.clone(),
        (None, None) => return println!(r#"{{"text":"ok"}}"#),
    };
    if let Err(error) = std::fs::write(&target, "simulated") {
        eprintln!("cannot write {target}: {error}");
        std::process::exit(1);
    }
    println!("saved: {target}");
}
