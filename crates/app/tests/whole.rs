//! Drives the finished program the way people, agents and web pages do.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

fn arcx() -> Command { Command::new(env!("CARGO_BIN_EXE_arcx")) }

fn run(args: &[&str]) -> (bool, String, String) {
    let o = arcx().args(args).output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

fn ok(args: &[&str]) -> String {
    let (good, out, err) = run(args);
    assert!(good, "arcx {args:?} failed:\n{out}\n{err}");
    out
}

/// A project with a two-second test video that has a tone in its second half.
fn project(name: &str) -> (PathBuf, String) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("media")).unwrap();
    let made = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2", "-f", "lavfi", "-i", "sine=440:d=2",
        "-af", "volume=0:enable='lt(t,1)'", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"]).arg(dir.join("media/clip.mp4")).status().unwrap();
    assert!(made.success());
    let file = dir.join("film.json").to_string_lossy().into_owned();
    ok(&["new", &file, "--size", "640x360"]);
    let ops = json!({"label": "First cut", "ops": [
        {"op": "add", "track": "pictures", "clip": {"type": "video", "src": "media/clip.mp4", "start": 0, "duration": 2}},
        {"op": "add", "track": "titles", "clip": {"type": "text", "text": "Hello *there*", "start": 0, "duration": 3, "size": 48, "enter": {"type": "rise"}}},
        {"op": "add", "track": "pictures", "clip": {"type": "shape", "shape": "rect", "fill": "#204060", "w": "100%", "h": "100%", "start": 2, "duration": 1}}]});
    let path = dir.join("ops.json");
    std::fs::write(&path, ops.to_string()).unwrap();
    ok(&["edit", &file, path.to_str().unwrap()]);
    (dir, file)
}

fn media(path: &Path) -> Value {
    let o = Command::new("ffprobe").args(["-v", "error", "-show_streams", "-show_format", "-of", "json"]).arg(path).output().unwrap();
    serde_json::from_slice(&o.stdout).unwrap()
}

#[test]
fn makes_a_correct_video_from_the_command_line() {
    let (dir, file) = project("export");
    let out = dir.join("film.mp4");
    let report: Value = serde_json::from_str(&ok(&["export", &file, "-o", out.to_str().unwrap(), "--preset", "draft", "--json"])).unwrap();
    assert_eq!((&report["frames"], &report["width"], &report["height"]), (&json!(90), &json!(640), &json!(360)));
    assert!(report["drawn"].as_u64().unwrap() < 90, "the still ending is drawn once");
    assert_eq!(report["warnings"], json!([]));
    let info = media(&out);
    let video = info["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!((&video["codec_name"], &video["nb_frames"], &video["color_space"]), (&json!("h264"), &json!("90"), &json!("bt709")));
    assert!(info["streams"].as_array().unwrap().iter().any(|s| s["codec_type"] == "audio"));
    // The last second is plain colour behind the title: compare a corner pixel.
    let o = Command::new("ffmpeg").args(["-v", "error", "-ss", "2.5", "-i"]).arg(&out).args(["-frames:v", "1", "-vf", "crop=4:4:20:20", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]).output().unwrap();
    for (got, want) in o.stdout.iter().zip([0x20, 0x40, 0x60]) { assert!((*got as i32 - want).abs() <= 4, "{:?}", &o.stdout[..3]); }
}

#[test]
fn a_clip_that_comes_in_later_is_on_the_right_frame() {
    let (dir, file) = project("later");
    let path = dir.join("more.json");
    let ops = json!({"label": "More", "ops": [
        {"op": "add", "track": "over", "clip": {"type": "video", "src": "media/clip.mp4", "start": 0.7, "duration": 0.8, "trim": 0.4}},
        {"op": "add", "track": "over", "clip": {"type": "video", "src": "media/clip.mp4", "start": 1.5, "duration": 0.5, "trim": 1.1}}]});
    std::fs::write(&path, ops.to_string()).unwrap();
    ok(&["edit", &file, path.to_str().unwrap()]);
    let small = |from: &Path, at: &str| {
        let o = Command::new("ffmpeg").args(["-v", "error", "-ss", at, "-i"]).arg(from).args(["-frames:v", "1", "-vf", "scale=160:90", "-pix_fmt", "gray", "-f", "rawvideo", "-"]).output().unwrap();
        assert_eq!(o.stdout.len(), 160 * 90);
        o.stdout
    };
    let apart = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>() as f32 / a.len() as f32;
    // A part that begins just before a clip must open it as well as the whole film does.
    for (n, part) in [vec![], vec!["--from", "0.5", "--to", "2"]].into_iter().enumerate() {
        let out = dir.join(format!("film{n}.mp4"));
        let mut args = vec!["export", &file, "-o", out.to_str().unwrap()];
        args.extend(&part);
        ok(&args);
        for frame in [21, 22, 44, 45, 46, 59] {
            let at = frame as f64 / 30.0;
            let still = dir.join(format!("{frame}.png"));
            ok(&["frame", &file, &format!("{at:.4}"), "-o", still.to_str().unwrap()]);
            let seek = format!("{:.4}", at - if part.is_empty() { 0.0 } else { 0.5 } - 0.005);
            let far = apart(&small(&out, &seek), &small(&still, "0"));
            assert!(far < 4.0, "frame {frame} of film {n} differs by {far}");
        }
    }
}

#[test]
fn a_frame_shows_the_right_moment_of_a_video() {
    let (dir, file) = project("moment");
    let shot = dir.join("shot.png");
    ok(&["frame", &file, "1.5", "-o", shot.to_str().unwrap(), "--width", "320"]);
    // The title covers the middle, so compare the bottom strip with the source.
    let o = Command::new("ffmpeg").args(["-v", "info", "-i"]).arg(&shot).args(["-ss", "1.5", "-i"]).arg(dir.join("media/clip.mp4"))
        .args(["-lavfi", "[0:v]format=yuv420p,crop=320:40:0:136[a];[1:v]trim=end_frame=1,crop=320:40:0:136[b];[a][b]psnr", "-frames:v", "1", "-f", "null", "-"]).output().unwrap();
    let log = String::from_utf8_lossy(&o.stderr);
    let psnr: f64 = log.split("average:").nth(1).and_then(|s| s.split_whitespace().next()).and_then(|s| s.parse().ok()).unwrap_or_else(|| panic!("{log}"));
    assert!(psnr > 28.0, "only {psnr} dB alike");
}

#[test]
fn mistakes_are_explained_and_change_nothing() {
    let (dir, file) = project("mistakes");
    let before = std::fs::read_to_string(&file).unwrap();
    let bad = dir.join("bad.json");
    std::fs::write(&bad, r##"[{"op":"set","id":"text1","props":{"size":90}},{"op":"set","id":"text1","props":{"colour":"#fff"}}]"##).unwrap();
    let (good, _, err) = run(&["edit", &file, bad.to_str().unwrap()]);
    assert!(!good && err.contains("colour") && err.contains("fill"), "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    assert!(!run(&["frame", &file]).0 && !run(&["nonsense"]).0);
}

#[test]
fn skills_cut_pauses() {
    let (_, file) = project("pauses");
    let said = ok(&["skill", &file, "tighten"]);
    assert!(said.contains("Cut 1 pause"), "{said}");
    let p: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let end = p["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).map(|c| c["start"].as_f64().unwrap_or(0.0) + c["duration"].as_f64().unwrap()).fold(0.0, f64::max);
    assert!((end - 2.09).abs() < 0.06, "three seconds less the silent first one, plus a breath: {end}");
}

#[test]
fn a_person_can_edit_from_the_command_line() {
    let (dir, file) = project("hand");
    let read = || serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let clip = |id: &str| read()["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap().clone()).find(|c| c["id"] == id).unwrap_or_else(|| panic!("no {id}"));
    let start = read();

    let said = ok(&["add", &file, "text", "Where E=mc2 came from", "size=60", "enter=rise:0.5", "scale@0=1", "scale@2=1.1:linear", "--at", "4", "--for", "2"]);
    assert!(said.contains("text2"), "{said}");
    let c = clip("text2");
    assert_eq!((&c["text"], &c["start"], &c["duration"], &c["keys"]["scale"][1]["ease"]), (&json!("Where E=mc2 came from"), &json!(4.0), &json!(2.0), &json!("linear")));
    ok(&["add", &file, "video", dir.join("media/clip.mp4").to_str().unwrap(), "--at", "6"]);
    assert_eq!((&clip("video2")["src"], &clip("video2")["duration"]), (&json!("media/clip.mp4"), &json!(2.0)));
    ok(&["set", &file, "video2", "filter=noir", "effects=grain:0.4", "exposure=0.5", "tiltY=-10"]);
    assert_eq!(clip("video2")["effects"][0]["type"], "grain");
    ok(&["split", &file, "video2", "7"]);
    ok(&["trim", &file, "video3", "7", "7.5"]);
    ok(&["move", &file, "video3", "9"]);
    assert_eq!(clip("video3")["start"], 9.0);
    ok(&["rm", &file, "video3"]);
    assert!(ok(&["list", &file]).contains("Where E=mc2 came from"));

    ok(&["template", &file, "headline", "title=Low tide", "--palette", "lagoon", "--at", "1"]);
    assert!(read().to_string().contains("Low tide"));
    assert!(ok(&["undo", &file]).contains("headline") && !read().to_string().contains("Low tide"));
    assert!(ok(&["redo", &file]).contains("headline") && read().to_string().contains("Low tide"));

    let srt = dir.join("in.srt");
    std::fs::write(&srt, "1\r\n00:00:01,000 --> 00:00:02,000\r\nFirst light\r\n\r\n2\r\n00:00:02,500 --> 00:00:03,500\r\nगति और बल\r\n").unwrap();
    ok(&["subtitles", &file, srt.to_str().unwrap(), "--style", "sweep.lagoon"]);
    let out = dir.join("out.srt");
    ok(&["subtitles", &file, out.to_str().unwrap()]);
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("00:00:01,000 -->") && text.contains("First light") && text.contains("गति और बल"), "{text}");

    // Each step was a separate run of the program, and all of them can be taken back.
    let mut steps = 0;
    while run(&["undo", &file]).0 { steps += 1; assert!(steps < 50); }
    let back = read();
    assert!(back["tracks"].as_array().unwrap().is_empty() && back != start, "back to the empty project, before the first cut");
}

#[test]
fn every_choice_can_be_listed_and_pictured() {
    let (dir, file) = project("choices");
    let count = |kind: &str| serde_json::from_str::<Value>(&ok(&[kind, "--json"])).unwrap().as_array().unwrap().len();
    let all = ["looks", "effects", "filters", "transitions", "moves", "templates"].map(count);
    assert!(all.iter().sum::<usize>() >= 850, "{all:?}");
    let out = dir.join("p.jpg");
    for (kind, id) in [("effect", "glitch"), ("filter", "noir"), ("transition", "cube"), ("move", "letters"), ("template", "headline.lagoon"), ("style", "duet.lagoon")] {
        ok(&["preview", &file, kind, id, "-o", out.to_str().unwrap()]);
        assert!(std::fs::metadata(&out).unwrap().len() > 2000, "{kind} {id}");
        std::fs::remove_file(&out).unwrap();
    }
    assert!(!run(&["preview", &file, "effect", "nope"]).0);
}

struct Kill(Child);
impl Drop for Kill { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }

#[test]
fn an_agent_can_work_over_mcp() {
    let (_, file) = project("agent");
    let mut c = Kill(arcx().args(["mcp", &file]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap());
    let mut input = c.0.stdin.take().unwrap();
    let mut output = BufReader::new(c.0.stdout.take().unwrap());
    let mut ask = |id: u64, method: &str, params: Value| -> Value {
        writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["id"], id);
        v
    };
    assert_eq!(ask(1, "initialize", json!({"protocolVersion": "2025-06-18"}))["result"]["serverInfo"]["name"], "arcx");
    let tools = ask(2, "tools/list", json!({}));
    let size = tools["result"]["tools"].to_string().len();
    assert!(size < 9000, "the tool list costs an agent {size} characters");
    let call = |name: &str, args: Value| json!({"name": name, "arguments": args});
    let r = ask(3, "tools/call", call("edit", json!({"label": "Add", "ops": [{"op": "add", "track": "titles", "clip": {"type": "text", "text": "Two", "start": 3, "duration": 1}}]})));
    let text: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!((&text["newClips"], &text["length"]), (&json!(["text2"]), &json!(4.0)));
    let r = ask(4, "tools/call", call("look", json!({"times": [0.5, 3.5]})));
    assert_eq!(r["result"]["content"][0]["mimeType"], "image/jpeg");
    assert!(r["result"]["content"][0]["data"].as_str().unwrap().starts_with("/9j/"));
    let r = ask(5, "tools/call", call("edit", json!({"label": "Bad", "ops": [{"op": "set", "id": "nope", "props": {}}]})));
    assert!(r["result"]["isError"] == true && r["result"]["content"][0]["text"].as_str().unwrap().contains("nope"));
    assert_eq!(ask(6, "nothing/here", json!({}))["error"]["code"], -32601);
    assert!(std::fs::read_to_string(&file).unwrap().contains("Two"), "saved as it goes");
}

/// One raw request, so the headers are exactly what the test says.
fn http(port: u16, head: &str, body: &str) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "{head}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut all = Vec::new();
    s.read_to_end(&mut all).unwrap();
    let cut = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&all[..cut]).into_owned();
    (head.split_whitespace().nth(1).unwrap().parse().unwrap(), head.to_lowercase(), all[cut + 4..].to_vec())
}

#[test]
fn the_editor_answers_its_own_page_and_nobody_else() {
    let (_, file) = project("server");
    let mut c = Kill(arcx().args(["open", &file, "--no-browser", "--port", "47311"]).stdout(Stdio::piped()).spawn().unwrap());
    let mut line = String::new();
    BufReader::new(c.0.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let port: u16 = line.split("127.0.0.1:").nth(1).unwrap().split('/').next().unwrap().parse().unwrap();
    let host = format!("Host: 127.0.0.1:{port}");

    let (status, head, page) = http(port, &format!("GET / HTTP/1.1\r\n{host}"), "");
    let page = String::from_utf8(page).unwrap();
    assert!(status == 200 && head.contains("content-security-policy"));
    let token = page.split("arcx-token\" content=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    assert_eq!(token.len(), 32);
    let auth = format!("{host}\r\nx-arcx-token: {token}");

    assert_eq!(http(port, &format!("GET /api/project HTTP/1.1\r\n{host}"), "").0, 401, "no token");
    assert_eq!(http(port, &format!("GET / HTTP/1.1\r\nHost: evil.example:{port}"), "").0, 403, "a renamed host");
    for path in ["/media/../ops.json", "/media/%2e%2e/%2e%2e/secret", "/media/C:%5CWindows%5Cwin.ini", "/media//etc/passwd"] {
        assert_eq!(http(port, &format!("GET {path} HTTP/1.1\r\n{auth}"), "").0, 400, "{path}");
    }

    let (status, _, body) = http(port, &format!("GET /api/project HTTP/1.1\r\n{auth}"), "");
    let p: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!((status, &p["length"]), (200, &json!(3.0)));
    let (status, _, body) = http(port, &format!("POST /api/ops HTTP/1.1\r\n{auth}"), r#"{"label":"Bigger","ops":[{"op":"set","id":"text1","props":{"size":60}}]}"#);
    assert_eq!((status, serde_json::from_slice::<Value>(&body).unwrap()["canUndo"].clone()), (200, json!(true)));
    assert_eq!(http(port, &format!("POST /api/ops HTTP/1.1\r\n{auth}"), r#"{"ops":[{"op":"set","id":"text1","props":{"size":"big"}}]}"#).0, 422);
    let (status, head, body) = http(port, &format!("GET /api/frame?t=1&w=320 HTTP/1.1\r\n{auth}"), "");
    assert!(status == 200 && head.contains("x-width: 320") && body.len() == 320 * 180 * 4);
    let (status, head, body) = http(port, &format!("GET /media/media/clip.mp4 HTTP/1.1\r\n{auth}\r\nRange: bytes=4-7"), "");
    assert_eq!((status, &body[..]), (206, &b"ftyp"[..]), "{head}");
    let (status, _, body) = http(port, &format!("GET /api/schema HTTP/1.1\r\n{auth}"), "");
    let schema: Value = serde_json::from_slice(&body).unwrap();
    assert!(status == 200 && schema["captionStyles"].as_array().unwrap().len() >= 14);
    assert_eq!(schema["effects"].as_array().unwrap().len(), 40);
    let get = |path: &str| { let r = http(port, &format!("GET {path} HTTP/1.1\r\n{auth}"), ""); assert_eq!(r.0, 200, "{path}: {}", String::from_utf8_lossy(&r.2)); r.2 };
    let looks: Value = serde_json::from_slice(&get("/api/caption-looks")).unwrap();
    let style = looks["looks"][100]["id"].as_str().unwrap();
    for path in [format!("/api/style-preview?id={style}"), "/api/preview?kind=effect&id=vhs".into(), "/api/preview?kind=template&id=bars.citrus".into()] { assert!(get(&path).starts_with(&[0xFF, 0xD8]), "{path}"); }
    assert!(serde_json::from_slice::<Value>(&get("/api/templates")).unwrap()["templates"].as_array().unwrap().len() >= 30);
    let post = |path: &str, body: &str| { let r = http(port, &format!("POST {path} HTTP/1.1\r\n{auth}"), body); (r.0, serde_json::from_slice::<Value>(&r.2).unwrap()) };
    assert_eq!(post("/api/templates/apply", r#"{"id":"headline","palette":"cobalt","t":1,"slots":{"title":"Hello"}}"#).0, 200);
    // A drag sends many edits and is taken back in one step.
    for size in [70, 80, 90] { assert_eq!(post("/api/ops", &format!(r#"{{"label":"Resize","merge":"drag1","ops":[{{"op":"set","id":"text1","props":{{"size":{size}}}}}]}}"#)).0, 200); }
    let p = post("/api/undo", "{}").1.to_string();
    assert!(p.contains("\"size\":60.0") && p.contains("Hello"), "{p}");
    assert_eq!(post("/api/subtitles?name=a.srt", "1\n00:00:00,000 --> 00:00:01,000\nOne two\n").0, 200);
    assert!(String::from_utf8(get("/api/subtitles?format=vtt")).unwrap().starts_with("WEBVTT"));
    assert_eq!(post("/api/media?name=a.cube", "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").1["src"], "luts/a.cube");
    assert_eq!(post("/api/media?name=b.cube", "nonsense").0, 400);
    assert_eq!(http(port, &format!("POST /api/media?name=evil.exe HTTP/1.1\r\n{auth}"), "MZ").0, 400);
    assert_eq!(http(port, &format!("POST /api/media?name=fake.png HTTP/1.1\r\n{auth}"), "not a picture").0, 400);
}
