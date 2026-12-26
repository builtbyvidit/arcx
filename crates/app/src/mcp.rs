//! Model Context Protocol over standard input and output, for any agent that
//! speaks it.

use crate::studio::Studio;
use crate::tools::{self, Part};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

pub fn base64(data: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { out.push(if i <= c.len() { SET[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }); }
    }
    out
}

pub fn run(studio: &Studio) {
    let out = std::io::stdout();
    let send = |v: Value| { let mut o = out.lock(); let _ = writeln!(o, "{v}").and_then(|_| o.flush()); };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() { continue; }
        let message: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => { send(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}})); continue; }
        };
        // Notifications have no id and get no answer.
        let Some(id) = message.get("id").filter(|v| !v.is_null()).cloned() else { continue };
        let token = message["params"]["_meta"]["progressToken"].clone();
        let mut progress = |p: f32, note: &str| if !token.is_null() {
            send(json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": {"progressToken": token, "progress": p, "total": 1, "message": note}}));
        };
        send(match answer(studio, &message, &mut progress) {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, text)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": text}}),
        });
    }
}

fn answer(studio: &Studio, m: &Value, progress: &mut dyn FnMut(f32, &str)) -> Result<Value, (i32, String)> {
    let p = &m["params"];
    match m["method"].as_str().unwrap_or("") {
        "initialize" => {
            let asked = p["protocolVersion"].as_str().unwrap_or("");
            Ok(json!({
                "protocolVersion": if VERSIONS.contains(&asked) { asked } else { VERSIONS[0] },
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "arcx", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "ArcX is a video studio. A person may have the same project open and sees each edit as you make it. Read guide \"start\" first. Make an edit, look at the frames, fix what is wrong, run review, then export.",
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools::list()})),
        "tools/call" => {
            let name = p["name"].as_str().ok_or((-32602, "\"name\" is missing".to_string()))?;
            let none = json!({});
            let args = if p["arguments"].is_object() { &p["arguments"] } else { &none };
            Ok(match tools::call(studio, name, args, progress) {
                Ok(parts) => json!({"content": parts.into_iter().map(|part| match part {
                    Part::Text(t) => json!({"type": "text", "text": t}),
                    Part::Jpeg(b) => json!({"type": "image", "data": base64(&b), "mimeType": "image/jpeg"}),
                }).collect::<Vec<_>>()}),
                Err(f) => json!({"content": [{"type": "text", "text": f.text()}], "isError": true}),
            })
        }
        other => Err((-32601, format!("unknown method {other}"))),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard() {
        for (raw, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] { assert_eq!(super::base64(raw.as_bytes()), coded); }
    }
}
