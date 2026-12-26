//! The assistant in the editor. It has no model of its own: it drives an agent
//! already on this computer (Claude Code or Codex, signed in as the person is),
//! or any OpenAI-compatible endpoint, including a local model through Ollama.
//! Whichever it is, it can only use ArcX's own tools.

use crate::studio::{Failure, Studio};
use crate::tools::{self, Part};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const BRIEF: &str = "You are the assistant inside ArcX, a video editor. The person has the project open and watches each edit as you make it. \
Work only through the arcx tools. Read guide \"start\" before your first edit, and look at the frames after changing anything visible. \
Make the change they ask for and nothing more. Do not export unless they ask. Finish with one or two plain sentences saying what changed.";

#[derive(Default)]
pub struct Chat { inner: Arc<Inner> }

#[derive(Default)]
struct Inner {
    busy: AtomicBool,
    stop: AtomicBool,
    turn: AtomicU64,
    child: Mutex<Option<Child>>,
    /// The agent's own conversation id, so a follow-up has context.
    session: Mutex<Option<(String, String)>>,
    /// Conversation so far with an endpoint that keeps no state.
    messages: Mutex<Vec<Value>>,
}

struct Endpoint { url: String, model: String, key: Option<String> }

/// `ARCX_AI_URL`, `ARCX_AI_MODEL` and `ARCX_AI_KEY`; a local Ollama needs only the model.
fn endpoint() -> Option<Endpoint> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let model = var("ARCX_AI_MODEL")?;
    Some(Endpoint { url: var("ARCX_AI_URL").unwrap_or_else(|| "http://127.0.0.1:11434/v1".into()).trim_end_matches('/').into(), model, key: var("ARCX_AI_KEY") })
}

/// Finds a program on the PATH, including the `.cmd` wrappers npm makes on Windows.
fn find(name: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH")?).flat_map(|d| endings.iter().map(move |e| d.join(format!("{name}{e}")))).find(|p| p.is_file())
}

pub fn agents() -> Value {
    let cli = |id: &str, name: &str| json!({"id": id, "name": name, "ready": find(id).is_some(), "setup": format!("Install {name} and sign in once in a terminal.")});
    let own = endpoint();
    json!([
        cli("claude", "Claude Code"), cli("codex", "Codex"),
        {"id": "endpoint", "name": own.as_ref().map_or("Local or other model".into(), |e| e.model.clone()), "ready": own.is_some(),
         "setup": "Set ARCX_AI_MODEL to a model that can use tools. Ollama is used by default; for another service also set ARCX_AI_URL and ARCX_AI_KEY."}
    ])
}

impl Chat {
    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::Relaxed);
        if let Some(child) = self.inner.child.lock().expect("agent").as_mut() { end(child); }
    }

    pub fn send(&self, studio: &Arc<Studio>, body: &Value) -> Result<(), Failure> {
        let text = body["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or("write a message first")?.to_string();
        let agent = body["agent"].as_str().unwrap_or("claude").to_string();
        let known = agents();
        let found = known.as_array().into_iter().flatten().find(|a| a["id"] == agent.as_str()).ok_or("choose an assistant first")?;
        if found["ready"] != true { return Err(found["setup"].as_str().unwrap_or("that assistant is not set up").into()); }
        if self.inner.busy.swap(true, Ordering::AcqRel) { return Err("the assistant is still working; stop it first".into()); }
        self.inner.stop.store(false, Ordering::Relaxed);

        let mut prompt = String::new();
        if let Some(ids) = body["selection"].as_array().filter(|l| !l.is_empty()) {
            prompt += &format!("[Selected clips: {}] ", ids.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "));
        }
        if let Some(t) = body["t"].as_f64() { prompt += &format!("[Playhead at {t:.2} s] "); }
        prompt += &text;

        let id = self.inner.turn.fetch_add(1, Ordering::Relaxed) + 1;
        let (inner, studio) = (self.inner.clone(), studio.clone());
        std::thread::spawn(move || {
            let say = |v: Value| { let mut v = v; v["id"] = json!(id); studio.tell("chat", v); };
            say(json!({"state": "running"}));
            let done = if agent == "endpoint" { talk(&inner, &studio, &prompt, &say) } else { drive(&inner, &studio, &agent, &prompt, &say) };
            *inner.child.lock().expect("agent") = None;
            inner.busy.store(false, Ordering::Release);
            say(match done {
                _ if inner.stop.load(Ordering::Relaxed) => json!({"state": "stopped"}),
                Ok(()) => json!({"state": "done"}),
                Err(f) => json!({"state": "failed", "text": f.text()}),
            });
        });
        Ok(())
    }
}

/// Ends the agent and whatever it started; a wrapper script outlives a plain kill.
fn end(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).creation_flags(0x0800_0000).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    let _ = child.kill();
}

fn drive(inner: &Inner, studio: &Studio, agent: &str, prompt: &str, say: &dyn Fn(Value)) -> Result<(), Failure> {
    let program = find(agent).ok_or("that assistant is no longer installed")?;
    let own = std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
    let project = studio.path.to_string_lossy().into_owned();
    let resume = inner.session.lock().expect("session").clone().filter(|(a, _)| a == agent).map(|(_, id)| id);
    let mut c = Command::new(program);
    let input = if agent == "claude" {
        let config = studio.scratch()?.join("agent.json");
        std::fs::write(&config, json!({"mcpServers": {"arcx": {"command": own, "args": ["mcp", project]}}}).to_string()).map_err(|e| e.to_string())?;
        c.args(["-p", "--output-format", "stream-json", "--verbose", "--strict-mcp-config", "--mcp-config"]).arg(&config)
            .args(["--allowedTools", "mcp__arcx", "--disallowedTools", "Bash,PowerShell,Edit,Write,NotebookEdit,WebFetch,WebSearch,Agent,Task"]);
        if let Some(id) = &resume { c.args(["--resume", id]); }
        if resume.is_some() { prompt.to_string() } else { format!("{BRIEF}\n\n{prompt}") }
    } else {
        c.arg("exec");
        if resume.is_some() { c.arg("resume"); }
        let quoted = |s: &str| serde_json::to_string(s).expect("text");
        c.args(["--json", "--skip-git-repo-check", "-c", "approval_policy=\"never\"", "-c", "sandbox_mode=\"read-only\""])
            .args(["-c", &format!("mcp_servers.arcx.command={}", quoted(&own)), "-c", &format!("mcp_servers.arcx.args=[\"mcp\",{}]", quoted(&project))]);
        if let Some(id) = &resume { c.arg(id); }
        c.arg("-");
        if resume.is_some() { prompt.to_string() } else { format!("{BRIEF}\n\n{prompt}") }
    };
    c.current_dir(&studio.base).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    let mut child = c.spawn().map_err(|e| format!("could not start {agent}: {e}"))?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    *inner.child.lock().expect("agent") = Some(child);
    if let Some(mut stdin) = stdin { let _ = stdin.write_all(input.as_bytes()); }
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(e) = stderr { let _ = e.take(64 << 10).read_to_string(&mut text); }
        text
    });
    let (mut said, mut trouble) = (false, None);
    for line in stdout.into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        for e in read_event(&v) {
            match e {
                Event::Session(id) => *inner.session.lock().expect("session") = Some((agent.into(), id)),
                Event::Text(t) => { said = true; say(json!({"state": "running", "text": t})); }
                Event::Action(a) => say(json!({"state": "running", "action": a})),
                Event::Trouble(t) => trouble = Some(t),
            }
        }
    }
    let status = inner.child.lock().expect("agent").as_mut().map(|c| c.wait());
    let errors = errors.join().unwrap_or_default();
    if let Some(t) = trouble { return Err(t.into()); }
    if !said && !matches!(status, Some(Ok(s)) if s.success()) {
        let last: Vec<&str> = errors.lines().filter(|l| !l.trim().is_empty()).collect();
        return Err(format!("{agent} stopped: {}", last.last().unwrap_or(&"no reason given")).into());
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Event { Session(String), Text(String), Action(String), Trouble(String) }

/// Understands the event streams of Claude Code and Codex.
fn read_event(v: &Value) -> Vec<Event> {
    let string = |v: &Value| v.as_str().map(String::from);
    let mut out = Vec::new();
    match v["type"].as_str().unwrap_or("") {
        "system" if v["subtype"] == "init" => out.extend(string(&v["session_id"]).map(Event::Session)),
        "assistant" => for part in v["message"]["content"].as_array().into_iter().flatten() {
            match part["type"].as_str().unwrap_or("") {
                "text" => out.extend(string(&part["text"]).filter(|t| !t.trim().is_empty()).map(Event::Text)),
                "tool_use" => out.push(Event::Action(describe(part["name"].as_str().unwrap_or(""), &part["input"]))),
                _ => {}
            }
        },
        "result" if v["is_error"] == true => out.push(Event::Trouble(string(&v["result"]).unwrap_or_else(|| "the assistant stopped with an error".into()))),
        "thread.started" => out.extend(string(&v["thread_id"]).map(Event::Session)),
        "item.completed" if v["item"]["type"] == "agent_message" => out.extend(string(&v["item"]["text"]).map(Event::Text)),
        "item.started" if v["item"]["type"] == "mcp_tool_call" => out.push(Event::Action(describe(v["item"]["tool"].as_str().unwrap_or(""), &v["item"]["arguments"]))),
        "turn.failed" => out.push(Event::Trouble(string(&v["error"]["message"]).unwrap_or_else(|| "the assistant stopped with an error".into()))),
        _ => {}
    }
    out
}

/// What the assistant is doing, in words for the person watching.
fn describe(tool: &str, input: &Value) -> String {
    let field = |k: &str| input[k].as_str().unwrap_or("").to_string();
    match tool.rsplit("__").next().unwrap_or(tool) {
        "edit" => { let l = field("label"); if l.is_empty() { "Editing".into() } else { l } }
        "look" => "Looking at the frames".into(),
        "review" => "Reviewing the edit".into(),
        "guide" => format!("Reading the {} guide", field("topic")),
        "search_stock" => format!("Searching for \"{}\"", field("query")),
        "add_stock" => "Adding stock media".into(),
        "make_sound" => "Making a sound".into(),
        "transcribe" => "Transcribing speech".into(),
        "skill" => format!("Running {}", field("id")),
        "undo" => "Undoing".into(),
        "export" => "Exporting".into(),
        _ => "Reading the project".into(),
    }
}

/// A tool loop with an OpenAI-compatible endpoint.
fn talk(inner: &Inner, studio: &Studio, prompt: &str, say: &dyn Fn(Value)) -> Result<(), Failure> {
    let e = endpoint().ok_or("set ARCX_AI_MODEL first")?;
    let local = ["http://127.0.0.1", "http://localhost", "http://[::1]"].iter().any(|h| e.url.strip_prefix(h).is_some_and(|r| r.is_empty() || r.starts_with([':', '/'])));
    if !local && !e.url.starts_with("https://") { return Err("ARCX_AI_URL must use https unless it is on this computer".into()); }
    let sees = std::env::var("ARCX_AI_VISION").is_ok_and(|v| v == "1");
    let functions: Vec<Value> = tools::list().into_iter().map(|t| json!({"type": "function", "function": {"name": t["name"], "description": t["description"], "parameters": t["inputSchema"]}})).collect();
    let mut messages = std::mem::take(&mut *inner.messages.lock().expect("messages"));
    if messages.is_empty() { messages.push(json!({"role": "system", "content": BRIEF})); }
    messages.push(json!({"role": "user", "content": prompt}));
    let done = (|| {
        for _ in 0..40 {
            if inner.stop.load(Ordering::Relaxed) { return Ok(()); }
            let answer = post(inner, &e, &json!({"model": e.model, "messages": messages, "tools": functions}))?;
            let m = answer["choices"][0]["message"].clone();
            if !m.is_object() { return Err(Failure::from(format!("{} sent an answer ArcX does not understand", e.model))); }
            if let Some(t) = m["content"].as_str().filter(|t| !t.trim().is_empty()) { say(json!({"state": "running", "text": t})); }
            let calls = m["tool_calls"].as_array().cloned().unwrap_or_default();
            messages.push(m);
            if calls.is_empty() { return Ok(()); }
            let mut pictures = Vec::new();
            for call in calls {
                let name = call["function"]["name"].as_str().unwrap_or("").to_string();
                let args = match &call["function"]["arguments"] { Value::String(s) => serde_json::from_str(s).unwrap_or(json!({})), v => v.clone() };
                say(json!({"state": "running", "action": describe(&name, &args)}));
                let text = match tools::call(studio, &name, &args, &mut |_, _| {}) {
                    Ok(parts) => parts.into_iter().map(|p| match p {
                        Part::Text(t) => t,
                        Part::Jpeg(b) if sees => { pictures.push(b); "The frames follow.".into() }
                        Part::Jpeg(_) => "The frames were drawn, but this model cannot see pictures. Use review to check the layout.".into(),
                    }).collect::<Vec<_>>().join("\n"),
                    Err(f) => format!("Error: {}", f.text()),
                };
                messages.push(json!({"role": "tool", "tool_call_id": call["id"], "content": text}));
            }
            for p in pictures {
                messages.push(json!({"role": "user", "content": [{"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{}", crate::mcp::base64(&p))}}]}));
            }
        }
        Err("the assistant took too many steps; ask for something smaller".into())
    })();
    // Keep the conversation, but not without end: small models have short memories.
    if messages.len() > 60 {
        let mut from = messages.len() - 40;
        while from < messages.len() && messages[from]["role"] != "user" { from += 1; }
        messages.drain(1..from);
    }
    if done.is_ok() { *inner.messages.lock().expect("messages") = messages; }
    done
}

fn post(inner: &Inner, e: &Endpoint, body: &Value) -> Result<Value, Failure> {
    let clean = |s: &str| s.replace(['\\', '"', '\r', '\n'], "");
    // The key and the conversation go in through a pipe, never the command line.
    let mut config = format!("url = \"{}/chat/completions\"\nheader = \"Content-Type: application/json\"\n", clean(&e.url));
    if let Some(k) = &e.key { config += &format!("header = \"Authorization: Bearer {}\"\n", clean(k)); }
    let quoted = body.to_string().replace('\\', "\\\\").replace('"', "\\\"");
    config += &format!("data-raw = \"{quoted}\"\n");
    let mut c = Command::new("curl");
    c.args(["-q", "-sS", "--max-time", "900", "-K", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    let mut child = c.spawn().map_err(|e| format!("could not start curl: {e}"))?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    *inner.child.lock().expect("agent") = Some(child);
    if let Some(mut s) = stdin { let _ = s.write_all(config.as_bytes()); }
    let (mut out, mut err) = (Vec::new(), String::new());
    if let Some(s) = stdout { let _ = s.take(32 << 20).read_to_end(&mut out); }
    if let Some(s) = stderr { let _ = s.take(8 << 10).read_to_string(&mut err); }
    if let Some(c) = inner.child.lock().expect("agent").as_mut() { let _ = c.wait(); }
    if out.is_empty() { return Err(format!("could not reach {}: {}", e.url, err.trim()).into()); }
    let v: Value = serde_json::from_slice(&out).map_err(|_| format!("{} did not answer with JSON", e.url))?;
    let problem = v["error"]["message"].as_str().or(v["error"].as_str());
    match problem { Some(p) => Err(format!("{}: {p}", e.model).into()), None => Ok(v) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_event_streams() {
        let claude = json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Done."}, {"type": "tool_use", "name": "mcp__arcx__edit", "input": {"label": "Bigger title"}}]}});
        assert_eq!(read_event(&claude), [Event::Text("Done.".into()), Event::Action("Bigger title".into())]);
        assert_eq!(read_event(&json!({"type": "system", "subtype": "init", "session_id": "s1"})), [Event::Session("s1".into())]);
        assert_eq!(read_event(&json!({"type": "result", "is_error": true, "result": "limit reached"})), [Event::Trouble("limit reached".into())]);
        assert_eq!(read_event(&json!({"type": "item.completed", "item": {"type": "agent_message", "text": "Hi"}})), [Event::Text("Hi".into())]);
        assert!(read_event(&json!({"type": "something new"})).is_empty() && read_event(&json!(3)).is_empty());
    }
}
