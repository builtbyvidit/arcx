//! The local web server behind the editor. It listens on this computer only, and
//! every request needs the token that is written into the page, so another
//! website open in the same browser cannot reach a project.

use crate::studio::{Failure, Studio};
use crate::{catalog, chat, export, skills, templates};
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

include!(concat!(env!("OUT_DIR"), "/ui.rs"));

/// Requests with a JSON body larger than this are refused.
const MAX_JSON: u64 = 32 << 20;
const MAX_UPLOAD: u64 = 8 << 30;

pub struct Running { pub url: String, server: Arc<Server>, token: String, port: u16 }

/// Finds a free port, starting at `port`.
pub fn bind(port: u16) -> Result<Running, Failure> {
    for p in port..port.saturating_add(20) {
        if let Ok(server) = Server::http(("127.0.0.1", p)) {
            return Ok(Running { url: format!("http://127.0.0.1:{p}/"), server: Arc::new(server), token: token(), port: p });
        }
    }
    Err(format!("ports {port} to {} are all in use; choose another with --port", port.saturating_add(19)).into())
}

/// 128 random bits from the operating system, by way of the standard library's hash seeds.
fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2).map(|_| format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())).collect()
}

pub fn run(running: Running, studio: Arc<Studio>) {
    // Watch for edits made to the file by something other than this program.
    let watched = studio.clone();
    std::thread::spawn(move || {
        let mut told = String::new();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(700));
            match watched.reload_if_touched() {
                Ok(_) => told.clear(),
                Err(f) => {
                    let text = f.text();
                    if text != told { watched.tell("problem", f.json()); told = text; }
                }
            }
        }
    });
    let shared = Arc::new((running.token, running.port, studio, chat::Chat::default()));
    let workers: Vec<_> = (0..6).map(|_| {
        let (server, shared) = (running.server.clone(), shared.clone());
        std::thread::spawn(move || while let Ok(request) = server.recv() { handle(request, &shared.0, shared.1, &shared.2, &shared.3); })
    }).collect();
    for w in workers { let _ = w.join(); }
}

enum Reply {
    Json(Value),
    Bytes(Vec<u8>, &'static str, Vec<(&'static str, String)>),
    File(PathBuf, &'static str),
}

fn handle(mut request: Request, token: &str, port: u16, studio: &Arc<Studio>, chat: &chat::Chat) {
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let query: Vec<(String, String)> = query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect();
    let get = |key: &str| lookup(&query, key);
    let header = |name: &'static str| request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string());

    // A page elsewhere can point a hostname at 127.0.0.1; it cannot fake the Host header.
    let host = header("Host").unwrap_or_default();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return refuse(request, 403, "this address is not allowed");
    }
    let is_get = *request.method() == Method::Get;
    let api = path.starts_with("/api/") || path.starts_with("/media/");
    if !api {
        if !is_get { return refuse(request, 405, "not allowed"); }
        return page(request, path, token);
    }
    let given = header("x-arcx-token").or_else(|| get("token").map(String::from)).unwrap_or_default();
    if !same(&given, token) { return refuse(request, 401, "this window is out of date; reload it"); }
    if !is_get && *request.method() != Method::Post { return refuse(request, 405, "not allowed"); }

    if path == "/api/events" { return events(request, studio); }
    let range = header("Range");
    let result = if path == "/api/media" && !is_get {
        upload(&mut request, studio, get("name").unwrap_or("file"))
    } else if path == "/api/subtitles" && !is_get {
        let mut text = Vec::new();
        match request.as_reader().take(MAX_JSON).read_to_end(&mut text) {
            Ok(_) => crate::add_subtitles(studio, &String::from_utf8_lossy(&text), None, "you").map(|_| Reply::Json(studio.summary())),
            Err(e) => Err(format!("the file did not arrive: {e}").into()),
        }
    } else {
        let mut body = Vec::new();
        let read = if is_get { Ok(0) } else { request.as_reader().take(MAX_JSON + 1).read_to_end(&mut body) };
        if read.is_err() || body.len() as u64 > MAX_JSON { return refuse(request, 413, "the request is too large"); }
        let parsed = if body.is_empty() { Ok(json!({})) } else { serde_json::from_slice(&body) };
        match parsed {
            Ok(body) => route(is_get, path, &query, &body, studio, chat),
            Err(e) => Err(format!("the request is not valid JSON: {e}").into()),
        }
    };
    match result {
        Ok(Reply::Json(v)) => send(request, 200, v.to_string().into_bytes(), "application/json", &[]),
        Ok(Reply::Bytes(b, mime, extra)) => send(request, 200, b, mime, &extra),
        Ok(Reply::File(path, mime)) => file(request, path, mime, range.as_deref()),
        Err(f) => {
            let status = if f.issues.is_empty() { 400 } else { 422 };
            send(request, status, f.json().to_string().into_bytes(), "application/json", &[]);
        }
    }
}

fn lookup<'a>(query: &'a [(String, String)], key: &str) -> Option<&'a str> { query.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()) }

fn route(is_get: bool, path: &str, query: &[(String, String)], body: &Value, studio: &Arc<Studio>, chat: &chat::Chat) -> Result<Reply, Failure> {
    let get = |key: &str| lookup(query, key);
    let number = |key: &str, default: f64| get(key).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(default);
    let text = |key: &str| body[key].as_str().ok_or_else(|| Failure::from(format!("\"{key}\" is missing")));
    let by = body["by"].as_str().unwrap_or("you");
    let job = |id: u64| Ok(Reply::Json(json!({"job": id})));
    let summary = || Ok(Reply::Json(studio.summary()));
    if let Some(src) = path.strip_prefix("/media/").filter(|_| is_get) {
        let full = studio.inside(&decode(src))?;
        let mime = mime(&full);
        return Ok(Reply::File(full, mime));
    }
    match (is_get, path) {
        (true, "/api/project") => summary(),
        (false, "/api/ops") => {
            let ops = body["ops"].as_array().ok_or("\"ops\" must be a list")?;
            studio.drag(body["label"].as_str().unwrap_or("Edit"), by, ops, body["merge"].as_str())?;
            summary()
        }
        (false, "/api/undo") => { studio.undo(by)?; summary() }
        (false, "/api/redo") => { studio.redo(by)?; summary() }
        (true, "/api/schema") => Ok(Reply::Json(crate::schema(&studio.engine))),
        (true, "/api/frame") => {
            let (p, rev, warnings) = studio.frame(number("t", 0.0), number("w", 960.0) as u32)?;
            let extra = vec![("x-width", p.width().to_string()), ("x-height", p.height().to_string()), ("x-rev", rev.to_string()), ("x-warnings", encode(&warnings.join("\n")))];
            Ok(Reply::Bytes(p.take(), "application/octet-stream", extra))
        }
        (true, "/api/bounds") => {
            let list: Vec<Value> = studio.engine.bounds(&studio.project().0, number("t", 0.0)).into_iter()
                .map(|b| json!({"id": b.id, "x": b.x, "y": b.y, "w": b.w, "h": b.h, "rotation": b.rotation})).collect();
            Ok(Reply::Json(json!(list)))
        }
        (true, "/api/audio") => Ok(Reply::File(studio.sound()?, "audio/wav")),
        (true, "/api/media") => Ok(Reply::Json(json!(studio.media()))),
        (true, "/api/thumb") => {
            let p = studio.thumb(get("src").unwrap_or(""), number("t", 0.0), number("h", 90.0) as u32)?;
            Ok(Reply::Bytes(crate::jpeg(&p, 78)?, "image/jpeg", vec![("Cache-Control", "private, max-age=300".into())]))
        }
        (true, "/api/peaks") => {
            let rate = 50;
            Ok(Reply::Json(json!({"perSecond": rate, "peaks": arcx_av::peaks(&studio.inside(get("src").unwrap_or(""))?, rate)?})))
        }
        (true, "/api/style-preview") => {
            Ok(Reply::Bytes(catalog::caption_picture(&studio.engine, get("id").unwrap_or(""))?, "image/jpeg", vec![("Cache-Control", "private, max-age=3600".into())]))
        }
        (true, "/api/preview") => {
            Ok(Reply::Bytes(catalog::strip(studio, get("kind").unwrap_or(""), get("id").unwrap_or(""))?, "image/jpeg", vec![("Cache-Control", "private, max-age=3600".into())]))
        }
        (true, "/api/caption-looks") => Ok(Reply::Json(catalog::caption_looks(&studio.engine))),
        (true, "/api/templates") => Ok(Reply::Json(templates::list())),
        (false, "/api/templates/apply") => { templates::apply(studio, body, by)?; summary() }
        (true, "/api/subtitles") => Ok(Reply::Bytes(crate::subtitles(studio, get("format").unwrap_or("srt"))?.into_bytes(), "text/plain; charset=utf-8", vec![])),
        (true, "/api/stock/providers") => Ok(Reply::Json(json!(arcx_stock::providers()))),
        (true, "/api/stock/search") => {
            let q = arcx_stock::Query {
                text: get("q").unwrap_or("").into(), kind: get("kind").unwrap_or("image").into(),
                provider: get("provider").filter(|p| !p.is_empty()).map(String::from),
                commercial: get("commercial") != Some("false"), page: number("page", 1.0).max(1.0) as u32,
            };
            Ok(Reply::Json(serde_json::to_value(arcx_stock::search(&q)?).map_err(|e| e.to_string())?))
        }
        (false, "/api/stock/fetch") => {
            let item: arcx_stock::Item = serde_json::from_value(body["item"].clone()).map_err(|e| format!("not a search result: {e}"))?;
            let by = by.to_string();
            job(studio.job("stock", move |s, _, progress| {
                progress(0.2, "Downloading");
                crate::add_stock(s, &item, &by)
            }))
        }
        (true, "/api/speech") => Ok(Reply::Json(json!({"engines": arcx_speech::engines(), "voices": arcx_speech::voices()}))),
        (false, "/api/transcribe") => {
            let args = body.clone();
            let by = by.to_string();
            job(studio.job("transcribe", move |s, _, progress| crate::transcribe(s, &args, &by, progress)))
        }
        (false, "/api/speak") => {
            let (words, voice, rate) = (text("text")?.to_string(), body["voice"].as_str().unwrap_or("").to_string(), body["rate"].as_f64().unwrap_or(1.0) as f32);
            job(studio.job("speak", move |s, _, progress| {
                progress(0.2, "Speaking");
                crate::make(s, "voice", &voice, |out| arcx_speech::speak(&words, &voice, rate, out))
            }))
        }
        (true, "/api/music") => Ok(Reply::Json(json!({"moods": arcx_stock::moods(), "effects": arcx_stock::effects()}))),
        (false, "/api/music") => {
            let score = arcx_stock::Score {
                mood: text("mood")?.into(), seconds: body["seconds"].as_f64().unwrap_or(30.0).clamp(4.0, 900.0),
                bpm: body["bpm"].as_f64(), seed: body["seed"].as_u64().unwrap_or(1),
            };
            job(studio.job("music", move |s, _, progress| {
                progress(0.1, "Composing");
                crate::make(s, "music", &format!("{} {}", score.mood, score.seed), |out| arcx_stock::compose(&score, out))
            }))
        }
        (false, "/api/effect") => {
            let (id, seed) = (text("id")?.to_string(), body["seed"].as_u64().unwrap_or(1));
            job(studio.job("effect", move |s, _, _| crate::make(s, "sounds", &format!("{id} {seed}"), |out| arcx_stock::effect(&id, seed, out))))
        }
        (true, "/api/skills") => Ok(Reply::Json(skills::list())),
        (false, "/api/skills/run") => {
            let (id, args, by) = (text("id")?.to_string(), body["args"].clone(), by.to_string());
            job(studio.job("skill", move |s, _, progress| skills::run(s, &id, &args, &by, progress)))
        }
        (true, "/api/credits") => Ok(Reply::Json(json!({"text": arcx_stock::credits(&studio.project().0)}))),
        (true, "/api/agents") => Ok(Reply::Json(chat::agents())),
        (false, "/api/chat") => { chat.send(studio, body)?; Ok(Reply::Json(json!({"ok": true}))) }
        (false, "/api/chat/stop") => { chat.stop(); Ok(Reply::Json(json!({"ok": true}))) }
        (false, "/api/export") => {
            let format = body["format"].as_str().unwrap_or("mp4").to_string();
            if format != "wav" && !arcx_av::FORMATS.contains(&format.as_str()) { return Err(format!("unknown format \"{format}\"").into()); }
            let project = studio.project().0;
            let stem = file_stem(body["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(if project.name.is_empty() { "video" } else { &project.name }));
            let folder = studio.base.join("exports");
            std::fs::create_dir_all(&folder).map_err(|e| format!("cannot write to {}: {e}", folder.display()))?;
            let options = export::Options {
                out: free_name(&folder, &stem, &format), format, preset: body["preset"].as_str().unwrap_or("standard").into(),
                scale: body["scale"].as_f64().unwrap_or(1.0).clamp(0.1, 4.0), ..Default::default()
            };
            job(studio.job("export", move |s, cancel, progress| s.export(&options, cancel, progress)))
        }
        (false, p) if p.starts_with("/api/jobs/") && p.ends_with("/cancel") => {
            let id = p["/api/jobs/".len()..p.len() - "/cancel".len()].parse().map_err(|_| "not a job")?;
            Ok(Reply::Json(json!({"ok": studio.cancel(id)})))
        }
        _ => Err(format!("there is nothing at {path}").into()),
    }
}

fn page(request: Request, path: &str, token: &str) {
    let name = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
    let Some((_, bytes)) = UI.iter().find(|(n, _)| *n == name) else { return refuse(request, 404, "not found") };
    let mime = mime(std::path::Path::new(name));
    if name == "index.html" {
        let html = String::from_utf8_lossy(bytes).replace("__ARCX_TOKEN__", token);
        let policy = "default-src 'self'; img-src 'self' blob: data: https:; media-src 'self' blob: https:; style-src 'self' 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";
        return send(request, 200, html.into_bytes(), mime, &[("Content-Security-Policy", policy.into()), ("Cache-Control", "no-store".into())]);
    }
    send(request, 200, bytes.to_vec(), mime, &[("Cache-Control", "no-cache".into())]);
}

fn events(request: Request, studio: &Arc<Studio>) {
    let inbox = studio.listen();
    // Written by hand because the event stream must be flushed line by line.
    std::thread::spawn(move || {
        let mut out = request.into_writer();
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\nretry: 1500\n\n";
        if out.write_all(head.as_bytes()).and_then(|_| out.flush()).is_err() { return; }
        loop {
            // The heartbeat is how a closed window is noticed.
            let line = match inbox.recv_timeout(std::time::Duration::from_secs(15)) {
                Ok(line) => line,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => ": \n\n".into(),
                Err(_) => return,
            };
            if out.write_all(line.as_bytes()).and_then(|_| out.flush()).is_err() { return; }
        }
    });
}

fn upload(request: &mut Request, studio: &Studio, name: &str) -> Result<Reply, Failure> {
    let given = std::path::Path::new(name);
    let ext = given.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let table = ext == "cube";
    if !table && crate::studio::media_kind(given).is_none() { return Err(format!("\"{name}\" is not a picture, video or sound file ArcX can use").into()); }
    let folder = studio.base.join(if table { "luts" } else { "media" });
    std::fs::create_dir_all(&folder).map_err(|e| format!("cannot write to {}: {e}", folder.display()))?;
    let path = free_name(&folder, &file_stem(&given.file_stem().unwrap_or_default().to_string_lossy()), &ext);
    let part = path.with_extension(format!("{ext}.part"));
    let copied = std::fs::File::create(&part).and_then(|mut f| std::io::copy(&mut request.as_reader().take(MAX_UPLOAD), &mut f));
    let done = copied.and_then(|_| std::fs::rename(&part, &path));
    if let Err(e) = done { let _ = std::fs::remove_file(&part); return Err(format!("could not save \"{name}\": {e}").into()); }
    let src = format!("{}/{}", if table { "luts" } else { "media" }, path.file_name().unwrap_or_default().to_string_lossy());
    let entry = if table { studio.engine.check_lut(&src).map(|_| json!({"src": src, "kind": "lut"})).map_err(Failure::from) } else { studio.entry(&src, None) };
    match entry {
        Ok(entry) => Ok(Reply::Json(entry)),
        Err(f) => { let _ = std::fs::remove_file(&path); Err(f) }
    }
}

/// A file name that works on every system.
pub fn file_stem(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '(' | ')') { c } else { '-' }).collect();
    let clean: String = clean.trim_matches(|c| matches!(c, ' ' | '-' | '.')).chars().take(80).collect();
    let device = ["con", "prn", "aux", "nul"].contains(&clean.to_lowercase().as_str())
        || clean.len() == 4 && ["com", "lpt"].iter().any(|d| clean.to_lowercase().starts_with(d));
    if clean.is_empty() || device { format!("file-{clean}").trim_end_matches('-').into() } else { clean }
}

pub fn free_name(folder: &std::path::Path, stem: &str, ext: &str) -> PathBuf {
    let first = folder.join(format!("{stem}.{ext}"));
    if !first.exists() { return first; }
    (2..).map(|n| folder.join(format!("{stem} {n}.{ext}"))).find(|p| !p.exists()).expect("endless range")
}

/// Answers a page that `web` is playing with a file from the project folder.
pub fn share(request: Request, base: &std::path::Path, port: u16) {
    let header = |name: &'static str| request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string());
    if header("Host") != Some(format!("127.0.0.1:{port}")) || *request.method() != Method::Get { return refuse(request, 403, "not allowed"); }
    let path = request.url().split(['?', '#']).next().unwrap_or("").trim_start_matches('/').replace('+', "%2B");
    let path = decode(&path);
    // Names with a dot in front hold settings and passwords, never page parts.
    let hidden = path.split(['/', '\\']).any(|p| p.starts_with('.'));
    let Some(full) = base.join(&path).canonicalize().ok().filter(|f| !hidden && f.starts_with(base) && f.is_file()) else { return refuse(request, 404, "there is no such file") };
    let range = header("Range");
    let kind = mime(&full);
    file(request, full, kind, range.as_deref());
}

/// Always says how long the answer is, which players need in order to seek.
fn file(request: Request, path: PathBuf, mime: &str, range: Option<&str>) {
    let opened = std::fs::File::open(&path).and_then(|f| f.metadata().map(|m| (f, m.len())));
    let Ok((mut f, len)) = opened else { return refuse(request, 404, "the file is gone") };
    let wanted = range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')).and_then(|(a, b)| match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) if a <= b && a < len => Some((a, b.min(len - 1))),
        (Ok(a), Err(_)) if a < len => Some((a, len - 1)),
        (Err(_), Ok(n)) if n > 0 && len > 0 => Some((len.saturating_sub(n), len - 1)),
        _ => None,
    });
    let (from, to) = wanted.unwrap_or((0, len.saturating_sub(1)));
    if f.seek(SeekFrom::Start(from)).is_err() { return refuse(request, 500, "the file cannot be read"); }
    let size = if len == 0 { 0 } else { to - from + 1 };
    let mut headers = headers(mime, &[("Accept-Ranges", "bytes".into())]);
    if wanted.is_some() { headers.extend(Header::from_bytes("Content-Range", format!("bytes {from}-{to}/{len}"))); }
    let status = StatusCode(if wanted.is_some() { 206 } else { 200 });
    let _ = request.respond(Response::new(status, headers, f.take(size), Some(size as usize), None).with_chunked_threshold(usize::MAX));
}

fn headers(mime: &str, extra: &[(&str, String)]) -> Vec<Header> {
    let mut out: Vec<Header> = Vec::new();
    out.extend(Header::from_bytes("Content-Type", mime));
    out.extend(Header::from_bytes("X-Content-Type-Options", "nosniff"));
    // An SVG or HTML file from the project folder must not run scripts here.
    if mime == "image/svg+xml" { out.extend(Header::from_bytes("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; sandbox")); }
    for (k, v) in extra { out.extend(Header::from_bytes(*k, v.as_str())); }
    out
}

fn send(request: Request, status: u16, body: Vec<u8>, mime: &str, extra: &[(&str, String)]) {
    let len = body.len();
    let _ = request.respond(Response::new(StatusCode(status), headers(mime, extra), std::io::Cursor::new(body), Some(len), None).with_chunked_threshold(usize::MAX));
}

fn refuse(request: Request, status: u16, why: &str) {
    send(request, status, json!({"error": why}).to_string().into_bytes(), "application/json", &[]);
}

/// Compares without stopping at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::with_capacity(s.len()), 0);
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match b[i] {
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => { out.push((h * 16 + l) as u8); i += 2; }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn mime(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8", "js" | "mjs" => "text/javascript; charset=utf-8", "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml", "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "webp" => "image/webp", "gif" => "image/gif",
        "mp4" | "m4v" => "video/mp4", "webm" => "video/webm", "mov" => "video/quicktime", "mp3" => "audio/mpeg", "wav" => "audio/wav",
        "m4a" => "audio/mp4", "ogg" | "oga" | "opus" => "audio/ogg", "flac" => "audio/flac",
        "json" => "application/json", "wasm" => "application/wasm", "woff2" => "font/woff2", "woff" => "font/woff", "ttf" => "font/ttf", _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_on_every_system() {
        for (given, safe) in [("My clip", "My clip"), ("../../etc/passwd", "etc-passwd"), ("CON", "file-CON"), ("com1", "file-com1"), ("a/b:c*", "a-b-c"), ("", "file"), ("गति", "गति")] {
            assert_eq!(file_stem(given).trim_matches('-'), safe, "{given}");
        }
    }

    #[test]
    fn urls_decode() {
        assert_eq!(decode("a%20b+c%2F%E0%A4%97"), "a b c/ग");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%zz%4"), "%zz%4");
        assert_eq!(decode(&encode("x y/ग\n")), "x y/ग\n");
    }

    #[test]
    fn tokens_differ_and_compare() {
        let (a, b) = (token(), token());
        assert!(a.len() == 32 && a != b && same(&a, &a.clone()) && !same(&a, &b) && !same(&a, ""));
    }
}
