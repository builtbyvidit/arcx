//! Web pages as clips. A page with an animation in it, made with CSS, GSAP,
//! Three.js, Lottie or anything else, is played frame by frame in the browser
//! that is already on the computer and saved as a video with transparency.
//! Nothing else in ArcX needs a browser.

use crate::server;
use crate::studio::Failure;
use arcx_av::{EncodeOptions, Encoder, Format, Preset};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Shot<'a> { pub address: &'a str, pub width: u32, pub height: u32, pub fps: f64, pub seconds: f64 }

/// Runs before the page's own scripts and puts every clock in it under control:
/// timers, animation frames, CSS animations, video, and GSAP timelines.
const CLOCK: &str = include_str!("../web/clock.js");

/// Chrome, Edge, Brave or Chromium; `ARCX_BROWSER` names another.
fn browser() -> Result<PathBuf, String> {
    if let Some(b) = std::env::var_os("ARCX_BROWSER").map(PathBuf::from).filter(|b| b.is_file()) { return Ok(b); }
    let mut places: Vec<PathBuf> = Vec::new();
    for root in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(PathBuf::from) {
        for app in ["Google/Chrome/Application/chrome.exe", "Microsoft/Edge/Application/msedge.exe", "BraveSoftware/Brave-Browser/Application/brave.exe", "Chromium/Application/chrome.exe"] { places.push(root.join(app)); }
    }
    for app in ["Google Chrome", "Microsoft Edge", "Brave Browser", "Chromium"] { places.push(format!("/Applications/{app}.app/Contents/MacOS/{app}").into()); }
    for name in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge", "brave-browser"] { places.push(Path::new("/usr/bin").join(name)); }
    places.into_iter().find(|p| p.is_file()).ok_or_else(|| "web pages need Chrome, Edge, Brave or Chromium; install one or point ARCX_BROWSER at it".into())
}

/// A page open in a browser of its own, closed again when dropped.
struct Page { browser: Child, socket: Socket, session: String, next: u64, profile: PathBuf }

impl Drop for Page {
    fn drop(&mut self) {
        let _ = self.socket.send(&json!({"id": 0, "method": "Browser.close"}).to_string());
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end && matches!(self.browser.try_wait(), Ok(None)) { std::thread::sleep(Duration::from_millis(30)); }
        let _ = self.browser.kill();
        let _ = self.browser.wait();
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

impl Page {
    fn open(shot: &Shot, scratch: &Path) -> Result<Page, String> {
        // Never one used before: it would still name the port of the last browser.
        static OPENED: AtomicU32 = AtomicU32::new(0);
        let profile = scratch.join(format!("browser-{}-{}", std::process::id(), OPENED.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&profile);
        std::fs::create_dir_all(&profile).map_err(|e| format!("cannot write to {}: {e}", profile.display()))?;
        // The page gets its exact size below. The window is never tiny, as Chrome
        // draws one of those only now and then.
        let mut command = Command::new(browser()?);
        command.args(["--headless=new", "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-sync",
            "--hide-scrollbars", "--mute-audio", "--force-device-scale-factor=1", "--autoplay-policy=no-user-gesture-required"])
            .arg(format!("--user-data-dir={}", profile.display())).arg(format!("--window-size={},{}", shot.width.max(800), shot.height.max(600))).arg("about:blank")
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        { use std::os::windows::process::CommandExt; command.creation_flags(0x0800_0000); }
        let browser = command.spawn().map_err(|e| format!("the browser did not start: {e}"))?;
        let mut page = Page { browser, socket: Socket(None), session: String::new(), next: 1, profile };
        // The browser writes its port and address into its profile once it listens.
        let end = Instant::now() + Duration::from_secs(20);
        let (port, path) = loop {
            let note = std::fs::read_to_string(page.profile.join("DevToolsActivePort")).unwrap_or_default();
            if let Some((port, path)) = note.trim().split_once('\n').and_then(|(p, w)| Some((p.trim().parse::<u16>().ok()?, w.trim().to_string()))) { break (port, path); }
            if Instant::now() > end { return Err("the browser did not answer".into()); }
            std::thread::sleep(Duration::from_millis(40));
        };
        page.socket = Socket::connect(port, &path)?;
        // The tab the browser opened itself. Chrome draws a second one behind it
        // only now and then, which cost seconds for each of the first pictures.
        let tabs = page.call("Target.getTargets", json!({}))?;
        let tab = tabs["targetInfos"].as_array().into_iter().flatten().find(|t| t["type"] == "page").map(|t| t["targetId"].clone());
        let tab = match tab { Some(t) => t, None => page.call("Target.createTarget", json!({"url": "about:blank"}))?["targetId"].clone() };
        let held = page.call("Target.attachToTarget", json!({"targetId": tab, "flatten": true}))?;
        page.session = held["sessionId"].as_str().unwrap_or("").into();
        page.call("Page.bringToFront", json!({}))?;
        page.call("Emulation.setDeviceMetricsOverride", json!({"width": shot.width, "height": shot.height, "deviceScaleFactor": 1, "mobile": false}))?;
        page.call("Emulation.setDefaultBackgroundColorOverride", json!({"color": {"r": 0, "g": 0, "b": 0, "a": 0}}))?;
        page.call("Page.enable", json!({}))?;
        page.call("Page.addScriptToEvaluateOnNewDocument", json!({"source": CLOCK}))?;
        let went = page.call("Page.navigate", json!({"url": shot.address}))?;
        if let Some(e) = went["errorText"].as_str() { return Err(format!("the page did not open: {e}")); }
        let ready = page.run("window.__arcx ? window.__arcx.ready() : new Promise(r => setTimeout(() => r(false), 500))")?;
        if ready != true { page.run("window.__arcx.ready()")?; }
        Ok(page)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        let mut message = json!({"id": id, "method": method, "params": params});
        if !self.session.is_empty() { message["sessionId"] = json!(self.session); }
        self.socket.send(&message.to_string())?;
        loop {
            let answer: Value = serde_json::from_slice(&self.socket.receive()?).map_err(|e| format!("the browser sent something odd: {e}"))?;
            if answer["id"] != id { continue; }
            if let Some(e) = answer["error"]["message"].as_str() { return Err(format!("the browser refused {method}: {e}")); }
            return Ok(answer["result"].clone());
        }
    }

    fn run(&mut self, script: &str) -> Result<Value, String> {
        let done = self.call("Runtime.evaluate", json!({"expression": script, "awaitPromise": true, "returnByValue": true}))?;
        if let Some(e) = done["exceptionDetails"].as_object() {
            let text = e.get("exception").and_then(|x| x["description"].as_str()).or(e.get("text").and_then(Value::as_str)).unwrap_or("unknown");
            return Err(format!("the page has an error: {}", text.lines().next().unwrap_or("")));
        }
        Ok(done["result"]["value"].clone())
    }

    fn picture(&mut self, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let shot = self.call("Page.captureScreenshot", json!({"format": "png", "optimizeForSpeed": true}))?;
        let png = unbase64(shot["data"].as_str().unwrap_or(""));
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png).map_err(|e| format!("the browser's picture is damaged: {e}"))?.into_rgba8();
        if image.dimensions() != (width, height) { return Err(format!("the browser made a picture of {} x {}", image.width(), image.height())); }
        Ok(image.into_raw())
    }
}

/// Hands the browser files from one folder while a page is open. Pages opened
/// as plain files may not load scripts or pictures beside them.
pub struct Folder { server: Arc<tiny_http::Server>, port: u16 }

impl Folder {
    pub fn open(base: &Path) -> Result<Folder, String> {
        let base = base.canonicalize().map_err(|e| format!("cannot open {}: {e}", base.display()))?;
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").map_err(|e| format!("cannot serve the page: {e}"))?);
        let port = server.server_addr().to_ip().ok_or("cannot serve the page")?.port();
        // Four at once, so that a long video does not hold up the rest.
        for _ in 0..4 {
            let (server, base) = (server.clone(), base.clone());
            std::thread::spawn(move || for request in server.incoming_requests() { server::share(request, &base, port); });
        }
        Ok(Folder { server, port })
    }

    /// Where a page is: a file inside the folder, or a web address as it is.
    pub fn address(&self, page: &str) -> String {
        if page.starts_with("https://") || page.starts_with("http://") { return page.into(); }
        let mut out = format!("http://127.0.0.1:{}/", self.port);
        for b in page.replace('\\', "/").bytes() {
            if b.is_ascii_alphanumeric() || b"/._-~".contains(&b) { out.push(b as char); } else { out += &format!("%{b:02X}"); }
        }
        out
    }
}

impl Drop for Folder { fn drop(&mut self) { for _ in 0..4 { self.server.unblock(); } } }

/// Plays the page and writes it as a video with transparency.
pub fn record(shot: &Shot, out: &Path, scratch: &Path, progress: &mut dyn FnMut(f32, &str)) -> Result<f64, Failure> {
    progress(0.0, "Opening the page");
    let mut page = Page::open(shot, scratch)?;
    // A page may say how long it runs.
    let own = page.run("window.__arcx.length()")?.as_f64().unwrap_or(0.0);
    let seconds = if shot.seconds > 0.0 { shot.seconds } else if own > 0.0 { own } else { 5.0 }.clamp(0.1, 600.0);
    let mut encoder = Encoder::start(&EncodeOptions { path: out.into(), width: shot.width, height: shot.height, fps: shot.fps, format: Format::Mov, preset: Preset::Standard, audio: None, threads: 0, hardware: false })?;
    let frames = (seconds * shot.fps).round().max(1.0) as u64;
    for n in 0..frames {
        page.run(&format!("window.__arcx.seek({})", n as f64 * 1000.0 / shot.fps))?;
        encoder.write(&page.picture(shot.width, shot.height)?)?;
        progress(n as f32 / frames as f32, "Playing the page");
    }
    encoder.finish()?;
    Ok(seconds)
}

/// One picture of a page, `seconds` after it opened.
pub fn picture(shot: &Shot, out: &Path, scratch: &Path) -> Result<(), Failure> {
    let mut page = Page::open(shot, scratch)?;
    page.run(&format!("window.__arcx.seek({})", shot.seconds * 1000.0))?;
    let data = page.picture(shot.width, shot.height)?;
    Ok(image::save_buffer(out, &data, shot.width, shot.height, image::ExtendedColorType::Rgba8).map_err(|e| format!("cannot write {}: {e}", out.display()))?)
}

/// The small part of WebSocket that talking to a local browser takes.
struct Socket(Option<TcpStream>);

impl Socket {
    fn connect(port: u16, path: &str) -> Result<Socket, String> {
        let fail = |e: std::io::Error| format!("the browser did not answer: {e}");
        let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(fail)?;
        s.set_nodelay(true).map_err(fail)?;
        s.set_read_timeout(Some(Duration::from_secs(60))).map_err(fail)?;
        // The key only guards against proxies, and there is none on this path.
        write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: a2FkcmthZHJrYWRya2Fkcg==\r\nSec-WebSocket-Version: 13\r\n\r\n").map_err(fail)?;
        let (mut head, mut byte) = (Vec::new(), [0]);
        while !head.ends_with(b"\r\n\r\n") {
            s.read_exact(&mut byte).map_err(fail)?;
            head.push(byte[0]);
            if head.len() > 8192 { return Err("the browser sent something odd".into()); }
        }
        if !head.starts_with(b"HTTP/1.1 101") { return Err("the browser refused the connection".into()); }
        Ok(Socket(Some(s)))
    }

    fn stream(&mut self) -> Result<&mut TcpStream, String> { self.0.as_mut().ok_or_else(|| "the browser is not connected".into()) }

    fn send(&mut self, text: &str) -> Result<(), String> {
        let n = text.len();
        let mut frame = vec![0x81];
        match n {
            0..=125 => frame.push(0x80 | n as u8),
            126..=65535 => { frame.push(0x80 | 126); frame.extend((n as u16).to_be_bytes()); }
            _ => { frame.push(0x80 | 127); frame.extend((n as u64).to_be_bytes()); }
        }
        // Clients must mask; a mask of zero leaves the bytes as they are.
        frame.extend([0; 4]);
        frame.extend(text.as_bytes());
        self.stream()?.write_all(&frame).map_err(|e| format!("the browser stopped: {e}"))
    }

    fn receive(&mut self) -> Result<Vec<u8>, String> {
        let s = self.stream()?;
        let fail = |e: std::io::Error| format!("the browser stopped: {e}");
        let mut message = Vec::new();
        loop {
            let mut head = [0; 2];
            s.read_exact(&mut head).map_err(fail)?;
            let size = match head[1] & 127 {
                126 => { let mut b = [0; 2]; s.read_exact(&mut b).map_err(fail)?; u16::from_be_bytes(b) as u64 }
                127 => { let mut b = [0; 8]; s.read_exact(&mut b).map_err(fail)?; u64::from_be_bytes(b) }
                n => n as u64,
            };
            if size + message.len() as u64 > 256 << 20 { return Err("the browser sent too much at once".into()); }
            let start = message.len();
            message.resize(start + size as usize, 0);
            s.read_exact(&mut message[start..]).map_err(fail)?;
            match head[0] & 15 {
                8 => return Err("the browser closed the page".into()),
                9 | 10 => message.truncate(start),
                _ if head[0] & 0x80 != 0 => return Ok(message),
                _ => {}
            }
        }
    }
}

fn unbase64(text: &str) -> Vec<u8> {
    let (mut out, mut bits, mut have) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for b in text.bytes() {
        let v = match b { b'A'..=b'Z' => b - b'A', b'a'..=b'z' => b - b'a' + 26, b'0'..=b'9' => b - b'0' + 52, b'+' => 62, b'/' => 63, _ => continue };
        bits = bits << 6 | v as u32;
        have += 6;
        if have >= 8 { have -= 8; out.push((bits >> have) as u8); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_pieces() {
        assert_eq!(unbase64("QXJjWA=="), b"ArcX");
        let folder = Folder::open(&std::env::temp_dir()).unwrap();
        assert!(folder.address("my page #1.html").ends_with("/my%20page%20%231.html"));
        assert_eq!(folder.address("https://example.org/a?b"), "https://example.org/a?b");
    }

    #[test]
    fn a_page_becomes_a_transparent_clip() {
        if browser().is_err() { return eprintln!("skipped: no browser on this computer"); }
        let dir = std::env::temp_dir().join(format!("arcx-web-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // One box moved by CSS, one by requestAnimationFrame; both must be at an exact place.
        std::fs::write(dir.join("page.html"), "<style>body{margin:0}div{position:absolute;width:20px;height:20px}#a{top:0;background:#f00;animation:go 1s linear}@keyframes go{to{transform:translateX(100px)}}#b{top:40px;background:#00f}</style>
            <div id=a></div><div id=b></div><script>const s=performance.now();(function f(n){b.style.left=(n-s)/10+'px';requestAnimationFrame(f)})(s)</script>").unwrap();
        let folder = Folder::open(&dir).unwrap();
        let shot = Shot { address: &folder.address("page.html"), width: 160, height: 80, fps: 10.0, seconds: 0.5 };
        picture(&shot, &dir.join("half.png"), &dir).unwrap();
        let p = image::open(dir.join("half.png")).unwrap().into_rgba8();
        let near = |x: u32, y: u32, c: [u8; 4]| p.get_pixel(x, y).0.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 4);
        assert!(near(60, 10, [255, 0, 0, 255]) && near(47, 10, [0, 0, 0, 0]), "CSS is at 50 px: {:?}", p.get_pixel(60, 10));
        assert!(near(60, 50, [0, 0, 255, 255]) && near(47, 50, [0, 0, 0, 0]), "script is at 50 px");
        record(&shot, &dir.join("page.mov"), &dir, &mut |_, _| {}).unwrap();
        let i = arcx_av::probe(&dir.join("page.mov")).unwrap();
        assert!((i.width, i.height) == (160, 80) && (i.duration - 0.5).abs() < 0.02);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
