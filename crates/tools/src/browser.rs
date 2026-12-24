//! Drives Chromium through DevTools. Requests that leave this computer are refused.

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

const TIMEOUT: Duration = Duration::from_secs(10);
/// For the browser itself to start or answer. A busy Windows runner took more than 10 s.
const PATIENCE: Duration = Duration::from_secs(40);

/// `CHROME_BIN`, or a Chrome, Chromium or Edge found in the usual places.
pub fn find() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("CHROME_BIN").map(PathBuf::from) {
        ensure!(path.is_file(), "CHROME_BIN is not a file: {}", path.display());
        return Ok(path);
    }
    let mut places = Vec::new();
    let names = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "chrome.exe"];
    for folder in std::env::var_os("PATH").iter().flat_map(std::env::split_paths) {
        places.extend(names.iter().map(|name| folder.join(name)));
    }
    for variable in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(folder) = std::env::var_os(variable).map(PathBuf::from) {
            places.push(folder.join("Google/Chrome/Application/chrome.exe"));
            places.push(folder.join("Microsoft/Edge/Application/msedge.exe"));
        }
    }
    places.push("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
    if let Some(folder) = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH").map(PathBuf::from) {
        places.push(folder.join("chromium"));
    }
    places.push("/opt/pw-browsers/chromium".into());
    places
        .into_iter()
        .find(|path| path.is_file())
        .context("no browser found: install Chrome or Chromium, or set CHROME_BIN to its path")
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Browser {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    /// Nothing when the window belongs to the person at the computer.
    process: Option<Process>,
    _profile: Option<tempfile::TempDir>,
    counter: u64,
    loaded: bool,
    /// Addresses outside this computer that a page asked for. All were refused.
    pub refused: Vec<String>,
    /// Exceptions and console errors, except those of refused requests.
    pub errors: Vec<String>,
    /// Text of the alerts and questions. All were accepted.
    pub dialogs: Vec<String>,
}

impl Browser {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        let profile = tempfile::tempdir()?;
        let mut command = Command::new(find()?);
        command
            .args(["--hide-scrollbars", "--no-first-run", "--no-default-browser-check"])
            .args(["--disable-background-networking", "--disable-component-update", "--disable-sync"])
            .args(["--disable-default-apps", "--no-proxy-server", "--disable-dev-shm-usage", "--mute-audio"])
            .args(["--remote-debugging-port=0", "about:blank"])
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if std::env::var_os("SONIC_SOUNDS_HEADED").is_none() {
            command.arg("--headless=new");
        }
        // Chromium refuses its sandbox for root, which is what containers run as.
        if std::env::var_os("SONIC_SOUNDS_CHROME_NO_SANDBOX").is_some() || running_as_root() {
            command.arg("--no-sandbox");
        }
        let mut process = Process(command.spawn()?);
        let deadline = Instant::now() + PATIENCE;
        let port: u16 = loop {
            let file = std::fs::read_to_string(profile.path().join("DevToolsActivePort"));
            if let Some(port) =
                file.ok().and_then(|text| text.lines().next().and_then(|line| line.parse().ok()))
            {
                break port;
            }
            ensure!(process.0.try_wait()?.is_none(), "the browser stopped before it was ready");
            ensure!(Instant::now() < deadline, "the browser did not open DevTools");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut browser = Self::connect(port)?;
        browser.process = Some(process);
        browser._profile = Some(profile);
        browser.size(width, height)?;
        browser.media(json!([{"name": "prefers-reduced-motion", "value": "reduce"}]), "")?;
        browser.call(
            "Fetch.enable",
            json!({"patterns": [{"urlPattern": "http://*"}, {"urlPattern": "https://*"}]}),
        )?;
        Ok(browser)
    }

    /// Uses the first tab of a browser that already listens on this port.
    pub fn connect(port: u16) -> Result<Self> {
        let deadline = Instant::now() + PATIENCE;
        // The control port can be ready before the first tab.
        let address = loop {
            let tabs: Value = crate::http::agent()
                .get(format!("http://127.0.0.1:{port}/json/list"))
                .call()?
                .body_mut()
                .read_json()?;
            let page = tabs.as_array().and_then(|tabs| tabs.iter().find(|tab| tab["type"] == "page"));
            if let Some(address) = page.and_then(|page| page["webSocketDebuggerUrl"].as_str()) {
                break address.to_owned();
            }
            ensure!(Instant::now() < deadline, "the browser has no tab");
            std::thread::sleep(Duration::from_millis(20));
        };
        let (mut socket, _) = tungstenite::connect(address.as_str())?;
        if let MaybeTlsStream::Plain(stream) = socket.get_mut() {
            stream.set_read_timeout(Some(PATIENCE))?;
            stream.set_nodelay(true)?;
        }
        let mut browser = Self {
            socket,
            process: None,
            _profile: None,
            counter: 0,
            loaded: false,
            refused: Vec::new(),
            errors: Vec::new(),
            dialogs: Vec::new(),
        };
        for domain in ["Page", "Runtime", "Log"] {
            browser.call(&format!("{domain}.enable"), json!({}))?;
        }
        Ok(browser)
    }

    pub fn size(&mut self, width: u32, height: u32) -> Result<()> {
        self.scaled_size(width, height, 1)
    }

    /// `scale` is the number of image pixels per CSS pixel.
    pub fn scaled_size(&mut self, width: u32, height: u32, scale: u32) -> Result<()> {
        let size = json!({"width": width, "height": height, "deviceScaleFactor": scale, "mobile": false});
        self.call("Emulation.setDeviceMetricsOverride", size).map(drop)
    }

    pub fn media(&mut self, features: Value, media: &str) -> Result<()> {
        self.call("Emulation.setEmulatedMedia", json!({"media": media, "features": features})).map(drop)
    }

    fn send(&mut self, method: &str, params: Value) -> Result<u64> {
        self.counter += 1;
        let message = json!({"id": self.counter, "method": method, "params": params});
        self.socket.send(Message::Text(message.to_string().into()))?;
        Ok(self.counter)
    }

    fn read(&mut self) -> Result<Value> {
        let event: Value = loop {
            if let Message::Text(text) = self.socket.read()? {
                break serde_json::from_str(&text)?;
            }
        };
        let params = &event["params"];
        match event["method"].as_str() {
            Some("Page.loadEventFired") => self.loaded = true,
            Some("Runtime.exceptionThrown") => {
                let about = &params["exceptionDetails"];
                let text = about["exception"]["description"].as_str().or(about["text"].as_str());
                self.errors.push(text.unwrap_or("unknown exception").to_owned());
            }
            Some("Runtime.consoleAPICalled") if params["type"] == "error" => {
                self.errors.push(params["args"].to_string());
            }
            Some("Log.entryAdded") if params["entry"]["level"] == "error" => {
                let entry = &params["entry"];
                let url = entry["url"].as_str().unwrap_or_default();
                if url.is_empty() || local(url) {
                    self.errors.push(format!("{} {url}", entry["text"].as_str().unwrap_or_default()));
                }
            }
            Some("Page.javascriptDialogOpening") => {
                self.dialogs.push(params["message"].as_str().unwrap_or_default().to_owned());
                self.send("Page.handleJavaScriptDialog", json!({"accept": true}))?;
            }
            Some("Fetch.requestPaused") => {
                let url = params["request"]["url"].as_str().unwrap_or_default().to_owned();
                let id = params["requestId"].clone();
                if local(&url) {
                    self.send("Fetch.continueRequest", json!({"requestId": id}))?;
                } else {
                    self.refused.push(url);
                    let refusal = json!({"requestId": id, "errorReason": "BlockedByClient"});
                    self.send("Fetch.failRequest", refusal)?;
                }
            }
            _ => {}
        }
        Ok(event)
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.send(method, params)?;
        let deadline = Instant::now() + PATIENCE;
        loop {
            let event = self.read().with_context(|| format!("DevTools: {method}"))?;
            if event["id"] == id {
                ensure!(event["error"].is_null(), "DevTools {method}: {}", event["error"]);
                return Ok(event["result"].clone());
            }
            ensure!(Instant::now() < deadline, "DevTools {method}: no answer");
        }
    }

    pub fn eval(&mut self, expression: &str) -> Result<Value> {
        let params = json!({"expression": expression, "returnByValue": true, "awaitPromise": true});
        let answer = self.call("Runtime.evaluate", params)?;
        let problem = &answer["exceptionDetails"];
        ensure!(problem.is_null(), "{}: {expression}", problem["exception"]["description"]);
        Ok(answer["result"]["value"].clone())
    }

    pub fn is(&mut self, expression: &str) -> Result<bool> {
        Ok(self.eval(&format!("!!({expression})"))? == true)
    }

    pub fn text(&mut self, selector: &str) -> Result<String> {
        let value = self.eval(&format!("document.querySelector({})?.textContent.trim()", json!(selector)))?;
        Ok(value.as_str().unwrap_or_default().to_owned())
    }

    /// Waits until the expression is true.
    pub fn until(&mut self, expression: &str) -> Result<()> {
        let deadline = Instant::now() + TIMEOUT;
        while !self.is(expression)? {
            if Instant::now() > deadline {
                bail!("still not true after {} s: {expression}", TIMEOUT.as_secs());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    fn wait_load(&mut self) -> Result<()> {
        let deadline = Instant::now() + PATIENCE;
        while !self.loaded {
            self.read()?;
            ensure!(Instant::now() < deadline, "the page did not load");
        }
        Ok(())
    }

    /// Opens an address, whatever is there.
    pub fn go(&mut self, address: &str) -> Result<()> {
        self.loaded = false;
        let answer = self.call("Page.navigate", json!({"url": address}))?;
        ensure!(answer["errorText"].is_null(), "{address}: {}", answer["errorText"]);
        self.wait_load()
    }

    /// Opens a page of the studio and waits until it has started.
    pub fn open(&mut self, address: &str) -> Result<()> {
        self.go(address)?;
        self.ready()
    }

    pub fn reload(&mut self) -> Result<()> {
        self.loaded = false;
        self.call("Page.reload", json!({}))?;
        self.wait_load()?;
        self.ready()
    }

    fn ready(&mut self) -> Result<()> {
        self.until("document.documentElement.dataset.ready === 'true'")
    }

    /// Clicks the middle of an element with the mouse, as a person would.
    pub fn click(&mut self, selector: &str) -> Result<()> {
        let find = format!(
            "(() => {{
                const el = document.querySelector({selector});
                if (!el) throw Error('no element ' + {selector});
                const middle = () => {{
                    const b = el.getBoundingClientRect();
                    const x = b.left + b.width / 2, y = b.top + b.height / 2;
                    return b.width && b.height && el.contains(document.elementFromPoint(x, y)) && {{x, y}};
                }};
                const now = middle();
                if (now) return now;
                el.scrollIntoView({{block: 'center'}});
                const then = middle();
                if (!then) {{
                    const b = el.getBoundingClientRect();
                    const over = document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2);
                    const place = [b.left, b.top, b.width, b.height].map(Math.round).join(' ');
                    throw Error('covered or hidden: ' + {selector} + ' at ' + place + ' in ' + innerWidth + 'x'
                        + innerHeight + ', under ' + (over ? over.outerHTML.slice(0, 120) : 'nothing'));
                }}
                return then;
            }})()",
            selector = json!(selector)
        );
        // Content that arrives meanwhile moves the target: aim when it stays in place.
        let mut point = self.eval(&find)?;
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(20));
            let again = self.eval(&find)?;
            if std::mem::replace(&mut point, again.clone()) == again {
                break;
            }
        }
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let mut params = point.clone();
            params["type"] = kind.into();
            if kind != "mouseMoved" {
                params["button"] = "left".into();
                params["clickCount"] = 1.into();
            }
            self.call("Input.dispatchMouseEvent", params)?;
        }
        Ok(())
    }

    /// Presses a key: one character, or a name such as `Escape`.
    pub fn key(&mut self, key: &str) -> Result<()> {
        let code = match key {
            "Tab" => 9,
            "Enter" => 13,
            "Escape" => 27,
            " " => 32,
            "End" => 35,
            "Home" => 36,
            "ArrowLeft" => 37,
            "ArrowUp" => 38,
            "ArrowRight" => 39,
            "ArrowDown" => 40,
            _ => 0,
        };
        let text = match key {
            "Enter" => Some("\r"),
            key if key.chars().count() == 1 => Some(key),
            _ => None,
        };
        let mut params = json!({"type": "keyDown", "key": key, "windowsVirtualKeyCode": code});
        if let Some(text) = text {
            params["text"] = text.into();
        }
        self.call("Input.dispatchKeyEvent", params.clone())?;
        params["type"] = "keyUp".into();
        self.call("Input.dispatchKeyEvent", params).map(drop)
    }

    /// Types into a field, replacing what it holds.
    pub fn fill(&mut self, selector: &str, text: &str) -> Result<()> {
        self.eval(&format!(
            "(() => {{ const el = document.querySelector({}); el.focus(); el.select?.(); }})()",
            json!(selector)
        ))?;
        self.call("Input.insertText", json!({"text": text})).map(drop)
    }

    pub fn screenshot(&mut self, file: &Path) -> Result<()> {
        let answer = self.call("Page.captureScreenshot", json!({"format": "png"}))?;
        let data = answer["data"].as_str().context("the screenshot is empty")?;
        std::fs::write(file, STANDARD.decode(data)?).with_context(|| file.display().to_string())
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let Some(process) = &mut self.process else { return };
        let close = json!({"id": 0, "method": "Browser.close"}).to_string();
        let _ = self.socket.send(Message::Text(close.into()));
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && matches!(process.0.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn local(url: &str) -> bool {
    ["http://127.0.0.1:", "data:", "blob:", "about:", "file:"].iter().any(|start| url.starts_with(start))
}

#[cfg(unix)]
fn running_as_root() -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0)
}

#[cfg(not(unix))]
fn running_as_root() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::local;

    #[test]
    fn only_this_computer_is_local() {
        assert!(local("http://127.0.0.1:8793/site/studio.html") && local("data:image/gif;base64,AA"));
        for url in ["https://fonts.googleapis.com/css2", "http://127.0.0.1.example.com/", "http://10.0.0.1/"]
        {
            assert!(!local(url), "{url}");
        }
    }
}
