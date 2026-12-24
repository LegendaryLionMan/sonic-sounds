//! Every call to MiniMax goes through this module: the `mmx` CLI (1.0.31+)
//! and the optional `MiniMax-Music3` HTTP endpoint.

use crate::{Row, Value, compat, paths};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const LATEST_MODELS: [(&str, &str); 11] = [
    ("text", "MiniMax-M3.1-Flash"),
    ("text_reasoning", "MiniMax-M4"),
    ("image", "MiniMax-H3-Image"),
    ("image_legacy", "image-01"),
    ("video", "MiniMax-H3"),
    ("video_legacy", "MiniMax-Hailuo-2.3"),
    ("speech", "speech-2.8-hd"),
    ("speech_turbo", "speech-2.8-turbo"),
    ("asr", "asr-1.0"),
    ("vision", "MiniMax-VLM"),
    ("music", "music-3.0"),
];
pub const MODALITIES: [&str; 8] = [
    "text.chat",
    "image.generate",
    "video.generate",
    "speech.synthesize",
    "speech.transcribe",
    "vision.describe",
    "search.query",
    "music.generate",
];
const MUSIC_MODELS: [&str; 2] = ["MiniMax-Music3", "music-3.0"];
const RETIRED_MUSIC_MODELS: [&str; 7] =
    ["music-2.6", "music-2.6-free", "music-2.5", "music-2.5+", "music-2.0", "music-1.0", "music-1.5"];
const OUTPUT_EXTENSIONS: [&str; 15] = [
    ".mp3", ".wav", ".flac", ".opus", ".aac", ".jpg", ".jpeg", ".png", ".webp", ".mp4", ".mov", ".webm",
    ".srt", ".vtt", ".json",
];
const MUSIC_RETIRED: &str = "Upstream mmx-cli >= 1.0.28 retired the 'mmx music' command because \
MiniMax Music 3.0 (music-3.0) moved to open-weights distribution (MiniMaxAI/MiniMax-Music3). \
Set SONIC_SOUNDS_MUSIC_API_URL to a MiniMax-Music3 inference endpoint or SONIC_SOUNDS_MMX_CMD \
to a compatible wrapper.";

/// Exit code for a transport error, the only one worth a retry.
pub const RETRY_CODE: i32 = 6;
pub const TIMEOUT_CODE: i32 = 124;
pub const CANCELLED_CODE: i32 = 130;

pub fn latest(kind: &str) -> &'static str {
    LATEST_MODELS.iter().find(|(name, _)| *name == kind).map_or("", |(_, model)| model)
}

static CANCELLED: AtomicBool = AtomicBool::new(false);

/// Ends every running MiniMax process. The daemon calls it on shutdown.
pub fn cancel_all() {
    CANCELLED.store(true, Ordering::SeqCst);
}

#[derive(Debug, Default, Clone)]
pub struct Outcome {
    pub action: String,
    pub args: Vec<String>,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub output_path: Option<String>,
    pub elapsed_sec: f64,
    pub retried: bool,
    pub model: Option<String>,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        self.exit_code == 0
    }
}

pub fn resolve_cmd() -> String {
    if let Ok(command) = std::env::var("SONIC_SOUNDS_MMX_CMD")
        && !command.is_empty()
    {
        return command;
    }
    let npm =
        ["AppData", "Roaming", "npm", "mmx.cmd"].iter().fold(paths::home(), |path, part| path.join(part));
    ["mmx", "mmx.cmd"]
        .iter()
        .find_map(|name| paths::which(name))
        .or_else(|| npm.is_file().then_some(npm))
        .map_or_else(|| "mmx".into(), |path| path.to_string_lossy().into_owned())
}

/// Backslash-escapes a prompt so that it survives a `.cmd` shim on one line.
pub fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r")
}

fn is_media(text: &str) -> bool {
    let text = text.to_lowercase();
    OUTPUT_EXTENSIONS.iter().any(|ext| text.ends_with(ext))
}

/// Output file named by the CLI, or else the newest file in `dir`.
pub fn output_path(stdout: &str, dir: Option<&Path>) -> Option<String> {
    let mut found = None;
    for line in stdout.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line.starts_with('{')
            && let Ok(Value::Object(object)) = serde_json::from_str(line)
        {
            for key in ["path", "file", "saved", "out", "output_path"] {
                if let Some(path) = object.get(key).and_then(Value::as_str).filter(|p| !p.is_empty()) {
                    found = Some(path.to_owned());
                }
            }
            continue;
        }
        let drive = line.as_bytes().get(1) == Some(&b':') && line.as_bytes()[0].is_ascii_alphabetic();
        let candidate = match line.split_once(':') {
            Some((_, tail)) if !drive => tail.trim().trim_matches('"').trim_matches('\''),
            _ if drive || line.starts_with('/') => line,
            _ => continue,
        };
        if is_media(candidate) {
            found = Some(candidate.to_owned());
        }
    }
    found.or_else(|| {
        std::fs::read_dir(dir?)
            .ok()?
            .flatten()
            .filter_map(|entry| {
                Some((entry.metadata().ok().filter(|m| m.is_file())?.modified().ok()?, entry.path()))
            })
            .max()
            .map(|(_, path)| path.to_string_lossy().into_owned())
    })
}

/// Ends a process together with the children it started.
fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    // SAFETY: the child leads its own process group, created in `run`.
    unsafe {
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
    #[cfg(windows)]
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &child.id().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

fn collect(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// Runs a program to completion, until `timeout` or until `cancel` is set.
pub fn run_process(args: &[String], timeout: Duration, cancel: &AtomicBool) -> Outcome {
    let start = Instant::now();
    let action = if args.len() > 2 { args[1..3].join(" ") } else { "mmx".into() };
    let mut outcome = Outcome { action, args: args.to_vec(), exit_code: 1, ..Default::default() };
    let mut command = Command::new(&args[0]);
    command.args(&args[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let config = paths::home().join(".mmx");
    if std::env::var_os("MMX_CONFIG_DIR").is_none() && config.is_dir() {
        command.env("MMX_CONFIG_DIR", config);
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            outcome.stderr = format!("cannot run {}: {error}", args[0]);
            log::error!("mmx invocation failed: {}", outcome.stderr);
            return outcome;
        }
    };
    let (stdout, stderr) = (collect(child.stdout.take()), collect(child.stderr.take()));
    let mut wait = Duration::from_millis(2);
    let stopped = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                outcome.exit_code = status.code().unwrap_or(1);
                break None;
            }
            Ok(None) if cancel.load(Ordering::SeqCst) => break Some((CANCELLED_CODE, "CANCELLED")),
            Ok(None) if start.elapsed() >= timeout => break Some((TIMEOUT_CODE, "TIMEOUT")),
            Ok(None) => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_millis(100));
            }
            Err(error) => {
                log::error!("cannot wait for {}: {error}", args[0]);
                break Some((1, "FAILED"));
            }
        }
    };
    if stopped.is_some() {
        kill_tree(&mut child);
    }
    outcome.stdout = stdout.join().unwrap_or_default();
    outcome.stderr = stderr.join().unwrap_or_default();
    outcome.elapsed_sec = start.elapsed().as_secs_f64();
    if let Some((code, reason)) = stopped {
        outcome.exit_code = code;
        outcome.stderr = format!("{reason} after {:.1}s", outcome.elapsed_sec);
        log::error!("mmx {}: {}", outcome.action, outcome.stderr);
    }
    outcome
}

fn quick(args: &[&str], seconds: u64) -> Outcome {
    let args: Vec<_> = args.iter().map(|arg| (*arg).to_owned()).collect();
    run_process(&args, Duration::from_secs(seconds), &CANCELLED)
}

/// Options of one generation, as sent by the HTTP API or by the CLI.
pub struct Request<'a> {
    options: &'a Row,
}

impl<'a> Request<'a> {
    pub fn new(options: &'a Row) -> Self {
        Self { options }
    }

    fn text(&self, key: &str) -> Option<&'a str> {
        self.options.get(key).and_then(Value::as_str).filter(|value| !value.is_empty())
    }

    /// `default` only applies when the option is absent.
    fn text_or(&self, key: &str, default: &'a str) -> &'a str {
        self.options.get(key).and_then(Value::as_str).unwrap_or(default)
    }

    fn integer(&self, key: &str, default: i64) -> Result<i64> {
        match self.options.get(key) {
            None => Some(default),
            Some(Value::Number(n)) => n.as_i64().or(n.as_f64().map(|n| n as i64)),
            Some(Value::String(s)) => s.trim().parse().ok(),
            Some(_) => None,
        }
        .with_context(|| format!("{key} must be a whole number"))
    }

    fn model(&self, kind: &str) -> &'a str {
        self.text("model").unwrap_or(latest(kind))
    }
}

pub fn validate_music_model(model: &str) -> Result<()> {
    let (quoted, allowed) = (compat::repr(model), compat::repr_list(&MUSIC_MODELS));
    if RETIRED_MUSIC_MODELS.contains(&model) {
        bail!("Blocked music model {quoted}; only {allowed} are allowed");
    }
    if !MUSIC_MODELS.contains(&model) {
        bail!("Unsupported music model {quoted}; expected one of {allowed}");
    }
    Ok(())
}

/// One planned CLI call.
#[derive(Debug, Default)]
pub struct Plan {
    pub args: Vec<String>,
    pub model: String,
    /// Directory searched for the result when the CLI does not name it.
    pub dir: Option<PathBuf>,
    /// File the CLI was asked to write.
    pub file: Option<PathBuf>,
    /// A transport error may be retried once.
    pub retryable: bool,
}

/// Builds the command line for an action. Runs nothing.
pub fn plan(cmd: &str, action: &str, request: &Request, dir: &Path) -> Result<Plan> {
    let mut plan =
        Plan { args: vec![cmd.to_owned()], dir: Some(dir.to_owned()), retryable: true, ..Default::default() };
    macro_rules! arg {
        ($($value:expr),+ $(,)?) => {{ $(plan.args.push($value.to_string());)+ }};
    }
    macro_rules! option {
        ($flag:literal, $value:expr) => {
            if let Some(value) = $value {
                arg!($flag, value);
            }
        };
    }
    let prompt = request.text_or("prompt", "");
    let target = |default: &str| request.text("output_path").map_or_else(|| dir.join(default), PathBuf::from);
    let model = |kind: &str| request.model(kind).to_owned();
    match action {
        "music.generate" => {
            plan.model = model("music");
            validate_music_model(&plan.model)?;
            let or = |text: Option<&str>, default: &str| text.map_or_else(|| default.to_owned(), escape);
            arg!("music", "generate", "--out", escape(&dir.to_string_lossy()));
            arg!("--duration", request.integer("duration_sec", 60)?);
            arg!("--lyrics", or(request.text("lyrics"), "."));
            arg!("--prompt", or(request.text("prompt"), "ambient album track"));
            if request.options.get("instrumental").is_none_or(compat::truthy) {
                arg!("--instrumental");
            }
        }
        "image.generate" => {
            plan.model = model("image");
            let h3 = plan.model == latest("image");
            let prompt = if prompt.is_empty() { "vinyl album cover art" } else { prompt };
            arg!("image", "generate", "--model", plan.model, "--prompt", escape(prompt));
            arg!("--out-dir", dir.display(), "--out-prefix", "image");
            match request.text("size") {
                Some(size) if h3 => arg!("--size", size),
                Some(size) => match size.trim().to_lowercase().split_once('x') {
                    Some((w, h))
                        if [w, h].iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) =>
                    {
                        arg!("--width", w, "--height", h);
                    }
                    _ => arg!("--aspect-ratio", "1:1"),
                },
                None => {
                    let ratio = request.text_or("aspect_ratio", "1:1");
                    if !ratio.is_empty() {
                        arg!("--aspect-ratio", ratio);
                    }
                }
            }
            if h3 {
                option!("--area", request.text("area"));
                option!("--output-format", request.text("output_format"));
            }
            for image in request.options.get("ref_images").and_then(Value::as_array).into_iter().flatten() {
                option!("--image", image.as_str());
            }
            arg!("--quiet");
        }
        "text.chat" => {
            plan.model = model("text");
            plan.dir = None;
            plan.retryable = false;
            arg!("text", "chat", "--model", plan.model);
            arg!("--max-tokens", request.integer("max_tokens", 4096)?, "--message", format!("user:{prompt}"));
            option!("--system", request.text("system"));
            option!(
                "--temperature",
                request.options.get("temperature").and_then(Value::as_f64).map(compat::float)
            );
            // `--quiet` breaks the JSON output of `text chat`.
            arg!("--output", "json");
        }
        "video.generate" => {
            plan.model = model("video");
            let file = target("preview.mp4");
            arg!("video", "generate", "--model", plan.model, "--prompt", escape(prompt));
            if plan.model == latest("video") {
                arg!(
                    "--duration",
                    request.integer("duration", 5)?,
                    "--ratio",
                    request.text_or("ratio", "16:9")
                );
            }
            option!("--image", request.text("image").or(request.text("image_path")));
            option!("--last-frame", request.text("last_frame"));
            arg!("--download", file.display(), "--quiet");
            plan.file = Some(file);
        }
        "speech.synthesize" => {
            plan.model = model("speech");
            let file = target("speech.mp3");
            arg!("speech", "synthesize", "--model", plan.model);
            arg!("--text", request.text("text").unwrap_or(prompt));
            arg!("--voice", request.text_or("voice", "English_expressive_narrator"));
            arg!("--format", request.text_or("fmt", "mp3"), "--out", file.display());
            option!("--emotion", request.text("emotion"));
            plan.file = Some(file);
        }
        "speech.transcribe" => {
            plan.model = model("asr");
            let file = target("transcript.json");
            let format = request.text_or("response_format", "json");
            let audio = request.text("audio_file").context("speech.transcribe requires audio_file")?;
            arg!("speech", "transcribe", "--file", audio, "--model", plan.model, "--response-format", format);
            option!("--language", request.text("language"));
            if matches!(format, "verbose_json" | "srt" | "vtt") {
                option!("--timestamp-level", request.text("timestamp_level"));
            }
            arg!("--out", file.display());
            plan.file = Some(file);
        }
        "vision.describe" => {
            plan.model = latest("vision").into();
            plan.dir = None;
            plan.retryable = false;
            let image = request
                .text("image_path")
                .or(request.text("image"))
                .context("vision.describe requires image_path")?;
            arg!("vision", "describe", "--image", image);
            arg!("--prompt", request.text_or("prompt", "Describe the image."), "--output", "json", "--quiet");
        }
        "search.query" => {
            plan.model = "minimax-search".into();
            plan.dir = None;
            plan.retryable = false;
            arg!(
                "search",
                "query",
                "--q",
                request.text("query").unwrap_or(prompt),
                "--output",
                "json",
                "--quiet"
            );
        }
        other => bail!("unknown mmx_action: {}", compat::repr(other)),
    }
    if let Some(file) = &plan.file {
        plan.dir = file.parent().map(Path::to_owned);
    }
    Ok(plan)
}

/// How calls are executed. Tests shorten the times.
pub struct Client {
    pub cmd: String,
    pub music_url: Option<String>,
    pub timeout: Duration,
    pub retry_delay: Duration,
}

impl Client {
    pub fn from_env() -> Self {
        Self {
            cmd: resolve_cmd(),
            music_url: std::env::var("SONIC_SOUNDS_MUSIC_API_URL")
                .ok()
                .map(|url| url.trim().to_owned())
                .filter(|url| !url.is_empty()),
            timeout: Duration::from_secs(180),
            retry_delay: Duration::from_secs(30),
        }
    }

    pub fn execute(&self, action: &str, request: &Request, dir: &Path, retry: bool) -> Result<Outcome> {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        let plan = plan(&self.cmd, action, request, dir)?;
        if action == "music.generate" {
            if let Some(url) = &self.music_url {
                return self.music_endpoint(url, request, &plan.model, dir);
            }
            if !self.supports_music() {
                return Ok(Outcome {
                    action: action.into(),
                    args: plan.args,
                    exit_code: 2,
                    stderr: MUSIC_RETIRED.into(),
                    model: Some(plan.model),
                    ..Default::default()
                });
            }
        }
        if let Some(dir) = &plan.dir {
            std::fs::create_dir_all(dir)?;
        }
        let mut outcome = run_process(&plan.args, self.timeout, &CANCELLED);
        if outcome.exit_code == RETRY_CODE && plan.retryable && retry {
            log::info!("mmx reported a transport error; retrying in {:?}", self.retry_delay);
            let until = Instant::now() + self.retry_delay;
            while Instant::now() < until && !CANCELLED.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(50).min(self.retry_delay));
            }
            outcome = run_process(&plan.args, self.timeout, &CANCELLED);
            outcome.retried = true;
        }
        outcome.output_path = output_path(&outcome.stdout, plan.dir.as_deref())
            .or_else(|| plan.file.filter(|_| outcome.ok()).map(|file| file.to_string_lossy().into_owned()));
        outcome.model = Some(plan.model);
        Ok(outcome)
    }

    /// `mmx music` left the official CLI in 1.0.28; a custom command decides for itself.
    fn supports_music(&self) -> bool {
        std::env::var("SONIC_SOUNDS_MMX_CMD").is_ok_and(|command| !command.is_empty())
            || quick(&[&self.cmd, "--help"], 10)
                .stdout
                .lines()
                .any(|line| line.starts_with([' ', '\t']) && line.split_whitespace().next() == Some("music"))
    }

    fn music_endpoint(&self, url: &str, request: &Request, model: &str, dir: &Path) -> Result<Outcome> {
        let start = Instant::now();
        let body = json!({
            "model": model,
            "prompt": request.text("prompt").unwrap_or("ambient album track"),
            "lyrics": request.text("lyrics").unwrap_or("."),
            "duration_sec": request.integer("duration_sec", 60)?,
            "instrumental": request.options.get("instrumental").is_none_or(compat::truthy),
        });
        let result = download(url, &body, self.timeout, dir);
        let mut outcome = Outcome {
            action: "music.generate".into(),
            args: vec!["POST".into(), url.into()],
            model: Some(model.into()),
            elapsed_sec: start.elapsed().as_secs_f64(),
            ..Default::default()
        };
        match result {
            Ok(path) => {
                outcome.stdout = path.to_string_lossy().into_owned();
                outcome.output_path = Some(outcome.stdout.clone());
            }
            Err(error) => {
                outcome.exit_code = 1;
                outcome.stderr = format!("{error:#}");
            }
        }
        Ok(outcome)
    }
}

fn download(url: &str, body: &Value, timeout: Duration, dir: &Path) -> Result<PathBuf> {
    let mut config = ureq::Agent::config_builder().timeout_global(Some(timeout));
    let host = url.parse::<ureq::http::Uri>()?.host().unwrap_or_default().to_owned();
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]") {
        config = config.proxy(None);
    }
    let agent: ureq::Agent = config.build().into();
    let mut response = agent.post(url).header("Content-Type", "application/json").send(body.to_string())?;
    let partial = dir.join(format!("track-{}.part", uuid::Uuid::new_v4().simple()));
    let mut file = std::fs::File::create(&partial)?;
    let copied = std::io::copy(&mut response.body_mut().as_reader(), &mut file);
    drop(file);
    let result = match copied {
        Ok(0) => Err(anyhow::anyhow!("the music endpoint returned no audio")),
        Ok(_) => {
            let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
            let path = (seconds..).map(|n| dir.join(format!("track-{n}.mp3"))).find(|path| !path.exists());
            let path = path.context("no free file name")?;
            std::fs::rename(&partial, &path)?;
            Ok(path)
        }
        Err(error) => Err(error.into()),
    };
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

/// Remaining quota from `model_remains` (1.0.31+) or from the older flat shape.
pub fn parse_quota(payload: &Value) -> Row {
    let mut quota = Row::new();
    let remains = payload.get("model_remains").or_else(|| payload.get("data")?.get("model_remains"));
    let mut interval = Value::Null;
    if let Some(Value::Array(items)) = remains {
        for key in ["general_pct", "video_pct", "audio_pct"] {
            quota.insert(key.into(), Value::Null);
        }
        for item in items.iter().filter_map(Value::as_object) {
            if interval.is_null() {
                interval = item.get("remains_time").cloned().unwrap_or_default();
            }
            let name = item.get("model_name").and_then(Value::as_str).unwrap_or_default().to_lowercase();
            let key = match name.as_str() {
                "general" => "general_pct",
                "video" => "video_pct",
                "speech" | "audio" | "tts" => "audio_pct",
                _ => continue,
            };
            let percent = item.get("current_interval_remaining_percent").cloned().unwrap_or_default();
            quota.insert(key.into(), percent);
        }
    } else {
        let first = |names: [&str; 3]| {
            names
                .iter()
                .filter_map(|name| payload.get(*name))
                .find(|v| !v.is_null())
                .cloned()
                .unwrap_or_default()
        };
        for kind in ["general", "video", "audio"] {
            let (percent, long) = (format!("{kind}_pct"), format!("{kind}_remaining_pct"));
            let value = first([&percent, kind, &long]);
            quota.insert(percent, value);
        }
        interval = first(["interval_remains_ms", "interval_remains", ""]);
    }
    quota.insert("interval_remains_ms".into(), if interval.is_null() { 0.into() } else { interval });
    quota
}

pub fn quota() -> Option<Row> {
    let outcome = quick(&[&resolve_cmd(), "quota", "show", "--output", "json", "--quiet"], 15);
    if !outcome.ok() {
        log::warn!("mmx quota show rc={}", outcome.exit_code);
        return None;
    }
    serde_json::from_str(&outcome.stdout).ok().filter(Value::is_object).map(|payload| parse_quota(&payload))
}

fn mask(key: &str) -> Option<String> {
    let chars: Vec<_> = key.chars().collect();
    match chars.len() {
        0 => None,
        1..=10 => Some("***".into()),
        n => Some(format!(
            "{}...{}",
            chars[..4].iter().collect::<String>(),
            chars[n - 4..].iter().collect::<String>()
        )),
    }
}

/// Installation, sign-in and quota of the local CLI. Keys are masked.
pub fn doctor() -> Row {
    let cmd = resolve_cmd();
    let version = quick(&[&cmd, "--version"], 10);
    let installed = version.ok() && version.stdout.to_lowercase().contains("mmx");
    let auth: Value = if installed {
        let status = quick(&[&cmd, "auth", "status", "--output", "json"], 15);
        serde_json::from_str(&status.stdout).ok().filter(|_| status.ok()).unwrap_or_default()
    } else {
        Value::Null
    };
    let quota = auth.get("usage").filter(|usage| usage.is_object()).map(parse_quota).unwrap_or_default();
    let quota_of = |key: &str| quota.get(key).cloned().unwrap_or_default();
    let field = |key: &str| auth.get(key).cloned().unwrap_or_default();
    let models: Row =
        LATEST_MODELS.iter().map(|(kind, model)| ((*kind).to_owned(), (*model).into())).collect();
    let report = json!({
        "installed": installed,
        "cmd": cmd,
        "version": version.stdout.trim().lines().next().filter(|_| installed),
        "auth_ok": compat::truthy(&field("method")),
        "auth_method": field("method"),
        "auth_source": field("source"),
        "key_preview": field("key").as_str().and_then(mask),
        "latest_models": models,
        "modalities": MODALITIES,
        "quota": {
            "general_pct": quota_of("general_pct"),
            "video_pct": quota_of("video_pct"),
            "interval_remains_ms": quota_of("interval_remains_ms"),
        },
    });
    report.as_object().cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(action: &str, options: Value) -> String {
        let options = options.as_object().unwrap().clone();
        let plan = plan("mmx", action, &Request::new(&options), Path::new("out")).unwrap();
        plan.args.join(" ")
    }

    #[test]
    fn builds_each_command_line() {
        assert_eq!(
            args("image.generate", json!({"prompt": "a \"b\"\nc"})),
            r#"mmx image generate --model MiniMax-H3-Image --prompt a \"b\"\nc --out-dir out --out-prefix image --aspect-ratio 1:1 --quiet"#
        );
        assert!(
            args("image.generate", json!({"model": "image-01", "size": "640X480"}))
                .contains("--width 640 --height 480")
        );
        assert!(
            args("image.generate", json!({"size": "2048x2048", "area": "4K"}))
                .contains("--size 2048x2048 --area 4K")
        );
        assert_eq!(
            args("music.generate", json!({"duration_sec": "30", "instrumental": false})),
            "mmx music generate --out out --duration 30 --lyrics . --prompt ambient album track"
        );
        let text = args("text.chat", json!({"prompt": "hi", "temperature": 1}));
        assert!(text.ends_with("--message user:hi --temperature 1.0 --output json"), "{text}");
        assert!(!text.contains("--quiet"));
        let video =
            args("video.generate", json!({"prompt": "p", "image_path": "i.png", "output_path": "v/x.mp4"}));
        assert!(
            video.ends_with("--duration 5 --ratio 16:9 --image i.png --download v/x.mp4 --quiet"),
            "{video}"
        );
        let asr = args(
            "speech.transcribe",
            json!({"audio_file": "a.mp3", "response_format": "srt", "timestamp_level": "word"}),
        );
        assert!(asr.contains("--response-format srt --timestamp-level word"), "{asr}");
        assert!(
            args("vision.describe", json!({"image": "i.png"}))
                .ends_with("--prompt Describe the image. --output json --quiet")
        );
        assert_eq!(
            args("search.query", json!({"query": "q"})),
            "mmx search query --q q --output json --quiet"
        );
        assert!(
            args("speech.synthesize", json!({"prompt": "hello"}))
                .contains("--text hello --voice English_expressive_narrator --format mp3")
        );
    }

    #[test]
    fn rejects_retired_models_and_missing_inputs() {
        let error = |action: &str, options: Value| {
            let options = options.as_object().unwrap().clone();
            plan("mmx", action, &Request::new(&options), Path::new("out")).unwrap_err().to_string()
        };
        assert_eq!(
            error("music.generate", json!({"model": "music-2.6"})),
            "Blocked music model 'music-2.6'; only ['MiniMax-Music3', 'music-3.0'] are allowed"
        );
        assert!(error("music.generate", json!({"model": "x"})).starts_with("Unsupported"));
        assert!(error("music.generate", json!({"duration_sec": "long"})).contains("duration_sec"));
        assert!(error("speech.transcribe", json!({})).contains("audio_file"));
        assert!(error("nope", json!({})).contains("'nope'"));
    }

    #[test]
    fn finds_the_output_file_on_both_platforms() {
        assert_eq!(output_path("saved: /a/b.png\nnote: done", None).unwrap(), "/a/b.png");
        assert_eq!(output_path("C:\\a\\b.mp3", None).unwrap(), "C:\\a\\b.mp3");
        assert_eq!(output_path("Saved: \"C:\\a b\\c.mp4\"", None).unwrap(), "C:\\a b\\c.mp4");
        assert_eq!(output_path("{\"path\": \"x/y.jpg\"}", None).unwrap(), "x/y.jpg");
        assert_eq!(output_path("nothing", None), None);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("only.png"), "x").unwrap();
        assert!(output_path("", Some(dir.path())).unwrap().ends_with("only.png"));
    }

    #[test]
    fn reads_both_quota_shapes() {
        let new = parse_quota(&json!({"data": {"model_remains": [
            {"model_name": "General", "current_interval_remaining_percent": 0, "remains_time": 5},
            {"model_name": "tts", "current_interval_remaining_percent": 7}
        ]}}));
        assert_eq!(
            (&new["general_pct"], &new["video_pct"], &new["audio_pct"]),
            (&json!(0), &Value::Null, &json!(7))
        );
        assert_eq!(new["interval_remains_ms"], 5);
        let old = parse_quota(&json!({"general": 50, "video_remaining_pct": 0}));
        assert_eq!(
            (&old["general_pct"], &old["video_pct"], &old["interval_remains_ms"]),
            (&json!(50), &json!(0), &json!(0))
        );
    }

    #[test]
    fn keys_are_masked() {
        assert_eq!(mask("sk-test-000011112222").unwrap(), "sk-t...2222");
        assert_eq!(mask("short").unwrap(), "***");
        assert_eq!(mask(""), None);
    }

    #[cfg(unix)]
    #[test]
    fn stops_the_whole_process_tree_on_timeout_and_on_cancel() {
        let run = |cancel: bool, timeout| {
            let args = ["/bin/sh", "-c", "sleep 30 & sleep 30"].map(str::to_owned);
            let start = Instant::now();
            let outcome = run_process(&args, timeout, &AtomicBool::new(cancel));
            assert!(start.elapsed() < Duration::from_secs(5));
            outcome.exit_code
        };
        assert_eq!(run(false, Duration::from_millis(100)), TIMEOUT_CODE);
        assert_eq!(run(true, Duration::from_secs(20)), CANCELLED_CODE);
    }

    #[test]
    fn a_missing_program_is_reported() {
        let outcome = run_process(&["no-such-mmx".into()], Duration::from_secs(1), &AtomicBool::new(false));
        assert_eq!(outcome.exit_code, 1);
        assert!(outcome.stderr.contains("no-such-mmx"));
    }
}
