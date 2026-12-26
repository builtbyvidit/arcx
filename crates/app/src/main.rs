//! ArcX: a video studio that agents and people share.

mod batch;
mod catalog;
mod chat;
mod cli;
mod export;
mod footage;
mod journal;
mod mcp;
mod script;
mod server;
mod skills;
mod studio;
mod templates;
mod tools;
mod web;

use arcx_core::{anim, look, project};
use arcx_draw::{captions, Engine};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use studio::{Failure, Studio};

const HELP: &str = "\
ArcX, a video studio for agents and people

Projects
  arcx new <project.json> [--size 1920x1080] [--fps 30] [--name NAME]
  arcx open <project.json> [--port 4870] [--no-browser]   edit it in the browser
  arcx mcp <project.json>                                 serve an AI agent (made if missing)

Editing
";

const HELP_MORE: &str = "  arcx edit <project.json> <ops.json|->     apply a list of operations as one step
  arcx skill <project.json> [id] [name=value ...]     cut pauses, cut to the beat, reframe and more

  Values: x=50%  enter=rise:0.5  effects=glow:0.6,grain  scale@0=1 scale@4=1.1:linear (keyframes)

Seeing and saving
  arcx check <project.json>                 report every problem, with fixes
  arcx frame <project.json> <seconds> [-o frame.png] [--width 1280]
  arcx sheet <project.json> [-o sheet.jpg] [--times 0,1.5,3]
  arcx export <project.json> [-o video.mp4] [--preset draft|standard|high] [--scale 1] [--threads N]
           [--from S] [--to S] [--fps N] [--hardware]    a part, another frame rate, or the graphics chip
           [--format png|hls]                            a folder of pictures, or of pieces for streaming
           Files may end in .mp4, .webm, .mov (transparent), .gif or .wav (sound only).
  arcx compare <a.mp4> <b.mp4> [-o side.mp4]    how alike two videos look, and where they differ most

One project, many videos
  \"vars\": {\"city\": \"Oslo\"} in a project fills {{city}} in any text, colour or file name.
  arcx export <project.json> -o oslo.mp4 --set city=Oslo --set number1.to=40    a variable, or one clip's property
  arcx export <project.json> -o \"out/{{city}}.mp4\" --batch rows.csv           a video for each row (CSV or JSON)

Films as code
  arcx run <film.js|film.ts> [-o film.json] [--set name=value] [--watch]    make a project from a script (needs Node)
  arcx code <project.json> [-o film.js]                                     turn a project into a script

Web pages as clips
  arcx web <project.json> <page.html|address> [--at S] [--for S] [--size 1920x1080] [--still]
           Plays CSS, GSAP, Three.js or Lottie in the browser you already have and adds it as a transparent clip.

Media and sound
  arcx search <words> [--kind image|video|audio]
  arcx fetch <project.json> <words> [--kind image|video|audio] [--pick 1]     add a search result, with its credit
  arcx music <mood> <out.wav> [--seconds 30] [--bpm 96] [--seed 1]
  arcx sound <effect> <out.wav> [--seed 1]
  arcx speak <text> <out.wav> [--voice ID]
  arcx transcribe <project.json> <file> [--engine ID] [--model ID] [--style ID] [--language en] [--allow-download]

Looking things up
  arcx effects | filters | transitions | moves | templates | palettes | styles | looks
  arcx preview <project.json> <effect|filter|transition|move|template|style> <id> [-o preview.jpg]
  arcx guide [topic]     editing guides       arcx properties <type>   what a clip can do
  arcx engines           speech engines       arcx sounds              moods and effects

Add --json for machine-readable output where there is any.
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(f) = run(&args) {
        if args.iter().any(|a| a == "--json") { println!("{}", f.json()); } else { eprintln!("{}", f.text()); }
        std::process::exit(1);
    }
}

/// Command-line words, split into plain ones and `--options`.
pub struct Args<'a> { plain: Vec<&'a str>, options: Vec<(&'a str, &'a str)> }

const SWITCHES: &[&str] = &["json", "no-browser", "allow-download", "ripple", "watch", "hardware", "still"];

impl<'a> Args<'a> {
    fn new(list: &'a [String]) -> Result<Args<'a>, Failure> {
        let (mut plain, mut options, mut i) = (Vec::new(), Vec::new(), 0);
        while i < list.len() {
            let a = match list[i].as_str() { "--help" | "-h" => "help", "--version" | "-V" => "version", a => a };
            let name = if a == "-o" { Some("out") } else { a.strip_prefix("--") };
            match name {
                Some(n) if SWITCHES.contains(&n) => options.push((n, "")),
                Some(n) => { i += 1; options.push((n, list.get(i).ok_or_else(|| Failure::from(format!("{a} needs a value")))?)); }
                None => plain.push(a),
            }
            i += 1;
        }
        Ok(Args { plain, options })
    }
    fn get(&self, name: &str) -> Option<&'a str> { self.options.iter().find(|(n, _)| *n == name).map(|(_, v)| *v) }
    fn all(&self, name: &'a str) -> impl Iterator<Item = &'a str> + '_ { self.options.iter().filter(move |(n, _)| *n == name).map(|(_, v)| *v) }
    fn has(&self, name: &str) -> bool { self.get(name).is_some() }
    fn number(&self, name: &str, default: f64) -> Result<f64, Failure> {
        self.get(name).map_or(Ok(default), |v| v.parse().map_err(|_| format!("--{name} must be a number, not \"{v}\"").into()))
    }
    fn at(&self, n: usize, what: &str) -> Result<&'a str, Failure> { self.plain.get(n).copied().ok_or_else(|| format!("{what} is missing; run arcx help").into()) }
}

fn run(list: &[String]) -> Result<(), Failure> {
    let a = Args::new(list)?;
    let json_out = a.has("json");
    let open = || -> Result<Studio, Failure> { Studio::open(Path::new(a.at(1, "the project file")?)) };
    let show = |v: &Value| println!("{}", serde_json::to_string_pretty(v).expect("plain data"));
    if let Some(said) = cli::run(&a, &open)? {
        if json_out { show(&open()?.summary()); } else { println!("{said}"); }
        return Ok(());
    }
    match a.plain.first().copied().unwrap_or("help") {
        "help" => print!("{HELP}{}{HELP_MORE}", cli::HELP),
        "version" => println!("arcx {}", env!("CARGO_PKG_VERSION")),
        "new" => {
            let path = Path::new(a.at(1, "the project file")?);
            if path.exists() { return Err(format!("{} already exists", path.display()).into()); }
            create(path, a.get("size").unwrap_or("1920x1080"), a.number("fps", 30.0)?, a.get("name"))?;
            println!("Made {}", path.display());
        }
        "open" => {
            let path = Path::new(a.at(1, "the project file")?);
            if !path.exists() { create(path, "1920x1080", 30.0, None)?; }
            let studio = Arc::new(Studio::open(path)?);
            let running = server::bind(a.number("port", 4870.0)? as u16)?;
            println!("ArcX is open at {}  (Ctrl+C to close)", running.url);
            if !a.has("no-browser") { browse(&running.url); }
            server::run(running, studio);
        }
        "mcp" => {
            let path = Path::new(a.at(1, "the project file")?);
            if !path.exists() { create(path, "1920x1080", 30.0, None)?; }
            mcp::run(&Studio::open(path)?);
        }
        "check" => {
            let studio = open()?;
            let found = skills::run(&studio, "review", &json!({}), "you", &mut |_, _| {})?;
            if json_out { show(&found); return Ok(()); }
            for f in found["findings"].as_array().into_iter().flatten() {
                println!("{:>7}  {:>7.2}s  {}  {} {}", f["level"].as_str().unwrap_or(""), f["t"].as_f64().unwrap_or(0.0), f["clip"].as_str().unwrap_or("-"), f["problem"].as_str().unwrap_or(""), f["fix"].as_str().unwrap_or(""));
            }
            println!("{}", found["summary"].as_str().unwrap_or(""));
        }
        "edit" => {
            let source = a.at(2, "the operations file")?;
            let text = if source == "-" { std::io::read_to_string(std::io::stdin()) } else { std::fs::read_to_string(source) }.map_err(|e| format!("cannot read {source}: {e}"))?;
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("the operations are not valid JSON: {e}"))?;
            let ops = v.as_array().or(v["ops"].as_array()).ok_or("expected a list of operations")?;
            let studio = open()?;
            studio.edit(v["label"].as_str().unwrap_or("Edit"), "agent", ops)?;
            if json_out { show(&studio.summary()); } else { println!("Applied {} operation{}. The project is {:.2} seconds long.", ops.len(), if ops.len() == 1 { "" } else { "s" }, studio.project().0.length()); }
        }
        "frame" => {
            let t: f64 = a.at(2, "the time in seconds")?.parse().map_err(|_| "the time must be a number of seconds")?;
            let studio = open()?;
            let width = a.number("width", studio.project().0.width as f64)? as u32;
            let (picture, _, warnings) = studio.frame(t, width)?;
            let out = a.get("out").unwrap_or("frame.png");
            picture.save_png(out).map_err(|e| format!("cannot write {out}: {e}"))?;
            for w in warnings { eprintln!("Problem: {w}"); }
            println!("{out}");
        }
        "sheet" => {
            let studio = open()?;
            let length = studio.project().0.length();
            let times: Vec<f64> = match a.get("times") {
                Some(l) => l.split(',').map(|v| v.trim().parse().map_err(|_| Failure::from(format!("\"{v}\" is not a time")))).collect::<Result<_, _>>()?,
                None => (0..6).map(|n| length * (n as f64 + 0.5) / 6.0).collect(),
            };
            let (jpeg, warnings) = tools::contact_sheet(&studio, &times)?;
            let out = a.get("out").unwrap_or("sheet.jpg");
            std::fs::write(out, jpeg).map_err(|e| format!("cannot write {out}: {e}"))?;
            for w in warnings { eprintln!("Problem: {w}"); }
            println!("{out}");
        }
        "export" => {
            let studio = open()?;
            let out = PathBuf::from(a.get("out").unwrap_or("video.mp4"));
            let format = a.get("format").or(out.extension().and_then(|e| e.to_str())).unwrap_or("").to_lowercase();
            if format != "wav" && !arcx_av::FORMATS.contains(&format.as_str()) { return Err("the file must end in .mp4, .webm, .mov, .gif or .wav, or add --format png or hls for a folder".into()); }
            let range = (a.has("from") || a.has("to")).then(|| Ok::<_, Failure>((a.number("from", 0.0)?, a.number("to", f64::INFINITY)?))).transpose()?;
            let o = export::Options {
                preset: a.get("preset").unwrap_or("standard").into(), scale: a.number("scale", 1.0)?.clamp(0.1, 4.0),
                threads: a.number("threads", 0.0)? as usize, range, hardware: a.has("hardware"), ..export::Options::new(out, &format)
            };
            let given = batch::pairs(a.all("set"))?;
            let mut rows = match a.get("batch") { Some(f) => batch::rows(Path::new(f))?, None => vec![Default::default()] };
            for r in &mut rows { for (k, v) in &given { r.entry(k.clone()).or_insert_with(|| v.clone()); } }
            if a.has("fps") { studio.pace(a.number("fps", 30.0)?)?; }
            let mut last = -1;
            let reports = batch::export(&studio, &rows, &o, &AtomicBool::new(false), &mut |p, note| {
                let step = (p * 10.0) as i32;
                if step != last && !json_out { last = step; eprintln!("{note} {:.0}%", p * 100.0); }
            })?;
            if json_out { show(&if a.has("batch") { json!(reports) } else { reports[0].clone() }); return Ok(()); }
            for report in reports {
                let picture = if report["frames"] == 0 { String::new() } else { format!("{} x {}, {} frames ({} drawn), ", report["width"], report["height"], report["frames"], report["drawn"]) };
                println!("{}  {picture}{:.1} MB in {:.1} s", report["file"].as_str().unwrap_or(""), report["bytes"].as_f64().unwrap_or(0.0) / 1e6, report["seconds"].as_f64().unwrap_or(0.0));
                for w in report["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str) { println!("Problem: {w}"); }
                for f in report["findings"].as_array().into_iter().flatten() { println!("Check: {f}"); }
            }
        }
        "compare" => {
            let (one, two) = (a.at(1, "the first video")?, a.at(2, "the second video")?);
            let found = arcx_av::compare(Path::new(one), Path::new(two), a.get("out").map(Path::new))?;
            if json_out { show(&json!(found)); return Ok(()); }
            println!("{:.1}% alike over {} frames. They differ most at {:.2} s ({:.1}%).", found.similarity * 100.0, found.frames, found.lowest_at, found.lowest * 100.0);
            if (found.lengths.0 - found.lengths.1).abs() > 0.05 { println!("The lengths differ: {:.2} s and {:.2} s.", found.lengths.0, found.lengths.1); }
        }
        "run" => {
            let file = Path::new(a.at(1, "the script")?);
            let (out, given) = (script::target(file, a.get("out")), batch::pairs(a.all("set"))?);
            let folder = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
            loop {
                let seen = script::newest(folder);
                match script::build(file, &out, &given) {
                    Ok(p) if json_out => show(&json!({"file": out, "length": p.length()})),
                    Ok(p) => println!("Made {} ({:.2} s)", out.display(), p.length()),
                    Err(f) if a.has("watch") => eprintln!("{}", f.text()),
                    Err(f) => return Err(f),
                }
                if !a.has("watch") { break; }
                while script::newest(folder) == seen { std::thread::sleep(std::time::Duration::from_millis(250)); }
            }
        }
        "code" => {
            let out = a.get("out").map_or_else(|| Path::new(a.plain.get(1).unwrap_or(&"film")).with_extension("js"), PathBuf::from);
            script::export(&open()?.project().0, &out)?;
            println!("Made {}  (arcx run {} turns it back into a project)", out.display(), out.display());
        }
        "web" => {
            let studio = open()?;
            let page = a.at(2, "the page")?;
            let mut v = json!({"page": page, "still": a.has("still")});
            for (k, name) in [("at", "at"), ("for", "seconds")] { if a.has(k) { v[name] = json!(a.number(k, 0.0)?); } }
            if let Some((w, h)) = a.get("size").and_then(|s| s.split_once('x')) { v["width"] = json!(w.parse::<u32>().ok()); v["height"] = json!(h.parse::<u32>().ok()); }
            let mut last = -1;
            let done = add_page(&studio, &v, "you", &mut |p, note| { let step = (p * 10.0) as i32; if step != last && !json_out { last = step; eprintln!("{note} {:.0}%", p * 100.0); } })?;
            if json_out { show(&done); } else { println!("Added {} as clip {}", done["src"].as_str().unwrap_or(""), done["clip"].as_str().unwrap_or("")); }
        }
        "skill" => {
            let Some(id) = a.plain.get(2) else { show(&skills::list()); return Ok(()); };
            let mut given = serde_json::Map::new();
            for pair in &a.plain[3..] {
                let (k, v) = pair.split_once('=').ok_or_else(|| Failure::from(format!("write \"{pair}\" as name=value")))?;
                given.insert(k.into(), v.parse::<f64>().map_or_else(|_| json!(v), |n| json!(n)));
            }
            let done = skills::run(&open()?, id, &Value::Object(given), "agent", &mut |_, note| if !json_out { eprintln!("{note}") })?;
            if json_out || done["findings"].is_array() { show(&done); } else { println!("{}", done["summary"].as_str().unwrap_or("Done")); }
        }
        "transcribe" => {
            let mut v = json!({"src": a.at(2, "the file")?, "allowDownload": a.has("allow-download")});
            for k in ["engine", "model", "style", "language"] { if let Some(x) = a.get(k) { v[k] = json!(x); } }
            show(&transcribe(&open()?, &v, "agent", &mut |p, note| eprintln!("{note} {:.0}%", p * 100.0))?);
        }
        "search" => {
            let q = arcx_stock::Query { text: a.plain[1..].join(" "), kind: a.get("kind").unwrap_or("image").into(), provider: None, commercial: true, page: 1 };
            let found = arcx_stock::search(&q)?;
            if json_out { show(&serde_json::to_value(&found).map_err(|e| e.to_string())?); return Ok(()); }
            for i in &found.items { println!("{}  [{}] {} / {}\n    {}", i.provider, i.license, i.title, i.author, i.page); }
            for w in &found.warnings { eprintln!("{w}"); }
        }
        "music" => {
            let score = arcx_stock::Score { mood: a.at(1, "the mood")?.into(), seconds: a.number("seconds", 30.0)?, bpm: a.get("bpm").and_then(|b| b.parse().ok()), seed: a.number("seed", 1.0)? as u64 };
            arcx_stock::compose(&score, Path::new(a.at(2, "the output file")?))?;
            println!("{}", a.plain[2]);
        }
        "sound" => { arcx_stock::effect(a.at(1, "the effect")?, a.number("seed", 1.0)? as u64, Path::new(a.at(2, "the output file")?))?; println!("{}", a.plain[2]); }
        "speak" => { arcx_speech::speak(a.at(1, "the text")?, a.get("voice").unwrap_or(""), 1.0, Path::new(a.at(2, "the output file")?))?; println!("{}", a.plain[2]); }
        "guide" => match a.plain.get(1) {
            Some(t) => println!("{}", tools::GUIDES.iter().find(|g| g.0 == *t).ok_or_else(|| Failure::from(format!("there is no guide \"{t}\"")))?.2),
            None => for (id, about, _) in tools::GUIDES { println!("{id:<11} {about}"); },
        },
        "properties" => show(&tools::properties(a.at(1, "the clip type")?)?),
        kind if catalog::KINDS.contains(&kind) => {
            let all = catalog::list(kind)?;
            if json_out { show(&json!(all.iter().map(|(id, name, about)| json!({"id": id, "name": name, "about": about})).collect::<Vec<_>>())); return Ok(()); }
            for (id, name, about) in &all { println!("{id:<22} {}", if about.is_empty() { name } else { about }); }
        }
        "preview" => {
            let (kind, id, out) = (a.at(2, "what kind")?, a.at(3, "which one")?, a.get("out").unwrap_or("preview.jpg"));
            let studio = open()?;
            let picture = if kind == "style" { catalog::caption_picture(&studio.engine, id)? } else { catalog::strip(&studio, kind, id)? };
            std::fs::write(out, picture).map_err(|e| format!("cannot write {out}: {e}"))?;
            println!("{out}");
        }
        "fetch" => {
            let q = arcx_stock::Query { text: a.plain.get(2..).unwrap_or(&[]).join(" "), kind: a.get("kind").unwrap_or("image").into(), provider: None, commercial: true, page: 1 };
            let studio = open()?;
            let found = arcx_stock::search(&q)?;
            let pick = a.number("pick", 1.0)?.max(1.0) as usize;
            let item = found.items.get(pick - 1).ok_or_else(|| Failure::from(format!("the search found {} results", found.items.len())))?;
            let entry = add_stock(&studio, item, "you")?;
            if json_out { show(&entry); } else { println!("{}  \"{}\" by {} ({})", entry["src"].as_str().unwrap_or(""), item.title, item.author, item.license); }
        }
        "engines" => show(&json!({"engines": arcx_speech::engines(), "voices": arcx_speech::voices()})),
        "sounds" => show(&json!({"moods": arcx_stock::moods(), "effects": arcx_stock::effects()})),
        other => return Err(format!("unknown command \"{other}\"; run arcx help").into()),
    }
    Ok(())
}

/// Plays a web page into a file in the project folder and adds it as a clip.
fn add_page(studio: &Studio, v: &Value, by: &str, progress: &mut dyn FnMut(f32, &str)) -> Result<Value, Failure> {
    let page = v["page"].as_str().ok_or("\"page\" is missing")?;
    let online = page.starts_with("https://") || page.starts_with("http://");
    if !online { studio.inside(page)?; }
    let (p, still) = (studio.project().0, v["still"] == true);
    let side = |k: &str, own: u32| (v[k].as_u64().unwrap_or(own as u64) as u32).clamp(16, 3840) & !1;
    let folder = web::Folder::open(&studio.base)?;
    let at = v["at"].as_f64().unwrap_or(0.0).max(0.0);
    let shot = web::Shot { address: &folder.address(page), width: side("width", p.width), height: side("height", p.height), fps: p.fps, seconds: v["seconds"].as_f64().unwrap_or(0.0) };
    let name = Path::new(page.split(['?', '#']).next().unwrap_or(page)).file_stem().map_or_else(|| "page".into(), |s| server::file_stem(&s.to_string_lossy()));
    let out = server::free_name(&studio.base, &name, if still { "png" } else { "mov" });
    let seconds = if still { web::picture(&shot, &out, &studio.scratch()?)?; 5.0 } else { web::record(&shot, &out, &studio.scratch()?, progress)? };
    let src = out.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let old: Vec<String> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.clone()).collect();
    studio.edit("Add web page", by, &[json!({"op": "add", "track": name, "clip": {"type": if still { "image" } else { "video" }, "src": src, "start": at, "duration": seconds}})])?;
    let clip = studio.project().0.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.clone()).find(|i| !old.contains(i));
    Ok(json!({"src": src, "clip": clip, "seconds": seconds}))
}

fn create(path: &Path, size: &str, fps: f64, name: Option<&str>) -> Result<(), Failure> {
    let (w, h) = size.split_once('x').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))).ok_or("write --size like 1920x1080")?;
    let name = name.map_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), String::from);
    let p = project::Project::parse(&json!({"arcx": 1, "name": name, "width": w, "height": h, "fps": fps, "background": "#000000", "tracks": []}).to_string())?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) { std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?; }
    journal::Journal::of(path).clear();
    Ok(studio::save(path, &p)?)
}

fn browse(url: &str) {
    let mut c = if cfg!(windows) { let mut c = std::process::Command::new("rundll32"); c.args(["url.dll,FileProtocolHandler", url]); c }
        else { let mut c = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }); c.arg(url); c };
    if c.spawn().is_err() { println!("Open that address in your browser."); }
}

/// What the editor needs to know to build its inspector and menus.
pub fn schema(engine: &Engine) -> Value {
    let fields: Vec<Value> = project::FIELDS.iter().map(|f| {
        let mut v = json!({"name": f.name, "animates": f.animates, "doc": f.doc, "on": project::KINDS.iter().filter(|k| f.applies_to(k)).collect::<Vec<_>>()});
        use project::Ty::*;
        let (kind, more) = match f.ty {
            Num(a, b) => ("number", json!({"min": a, "max": b})), Len => ("length", json!({})), Str => ("text", json!({})), Bool => ("bool", json!({})),
            Paint => ("paint", json!({})), Shadow => ("shadow", json!({})), One(o) => ("choice", json!({"options": o})), Move(o) => ("move", json!({"options": o})),
            Words => ("words", json!({})), Data => ("data", json!({})), Effects => ("effects", json!({})), Curve => ("curve", json!({})),
        };
        v["type"] = json!(kind);
        for (k, x) in more.as_object().into_iter().flatten() { v[k] = x.clone(); }
        v
    }).collect();
    json!({
        "kinds": project::KINDS, "fields": fields, "eases": anim::EASES, "moves": project::MOVES, "transitions": project::TRANSITIONS, "fonts": engine.fonts(), "merge": true,
        "effects": look::EFFECTS.iter().map(|e| json!({"id": e.id, "name": e.name, "about": e.about, "color": if e.color.is_empty() { json!(false) } else { json!(e.color) }})).collect::<Vec<_>>(),
        "filters": look::FILTERS.iter().map(|f| json!({"id": f.id, "name": f.name, "about": f.about})).collect::<Vec<_>>(),
        "captionStyles": captions::STYLES.iter().map(|s| json!({"id": s.id, "name": s.name, "about": s.about})).collect::<Vec<_>>(),
    })
}

pub fn jpeg(p: &tiny_skia::Pixmap, quality: u8) -> Result<Vec<u8>, Failure> {
    let rgb: Vec<u8> = p.data().chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(&rgb, p.width(), p.height(), image::ExtendedColorType::Rgb8).map_err(|e| format!("could not make a JPEG: {e}"))?;
    Ok(out)
}

/// Subtitles become a captions clip with a time for every word.
pub fn add_subtitles(studio: &Studio, text: &str, style: Option<&str>, by: &str) -> Result<usize, Failure> {
    let words = arcx_speech::read_subtitles(text)?;
    let end = words.iter().map(|w| w.t + w.d).fold(0.0, f64::max);
    if words.is_empty() { return Err("there are no words in that file".into()); }
    let project = studio.project().0;
    let tracks = || std::iter::once("captions".to_string()).chain((2..).map(|n| format!("captions{n}")));
    // Two sets of captions at once, such as translations, need a track each.
    let track = tracks().find(|id| project.tracks.iter().find(|t| t.id == *id).is_none_or(|t| t.clips.is_empty())).expect("endless range");
    let mut edits = Vec::new();
    if !project.tracks.iter().any(|t| t.id == track) { edits.push(json!({"op": "addTrack", "id": track, "name": "Captions"})); }
    edits.push(json!({"op": "add", "track": track, "clip": {"type": "captions", "start": 0, "duration": ((end + 0.3) * 1000.0).round() / 1000.0, "style": style.unwrap_or("clean"), "words": words}}));
    studio.edit("Import subtitles", by, &edits)?;
    Ok(words.len())
}

/// All captions in the project as `srt`, `vtt` or `txt`.
pub fn subtitles(studio: &Studio, format: &str) -> Result<String, Failure> {
    let project = studio.project().0;
    let mut words: Vec<project::Word> = project.tracks.iter().filter(|t| !t.hidden).flat_map(|t| &t.clips).filter(|c| c.kind == "captions" && c.hidden != Some(true))
        .flat_map(|c| c.words.iter().flatten().map(|w| project::Word { t: w.t + c.start, d: w.d, w: w.w.replace('*', "") })).collect();
    if words.is_empty() { return Err("there are no captions to save".into()); }
    words.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(arcx_speech::write_subtitles(&words, format)?)
}

/// Makes a file in a project folder and describes it.
pub fn make(studio: &Studio, folder: &str, name: &str, write: impl FnOnce(&Path) -> Result<(), String>) -> Result<Value, Failure> {
    let dir = studio.base.join(folder);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
    let path = server::free_name(&dir, &server::file_stem(name), "wav");
    write(&path)?;
    studio.entry(&format!("{folder}/{}", path.file_name().unwrap_or_default().to_string_lossy()), None)
}

pub fn add_stock(studio: &Studio, item: &arcx_stock::Item, by: &str) -> Result<Value, Failure> {
    let got = arcx_stock::fetch(item, &studio.base.join("stock"))?;
    let file = Path::new(&got.file).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let src = format!("stock/{file}");
    let entry = studio.entry(&src, Some(&got.credit));
    if entry.is_err() { let _ = std::fs::remove_file(studio.base.join(&src)); }
    let entry = entry?;
    studio.credit(&src, got.credit, by)?;
    Ok(entry)
}

/// Speech to a captions clip, lined up with wherever the file is on the timeline.
pub fn transcribe(studio: &Studio, args: &Value, by: &str, progress: &mut dyn FnMut(f32, &str)) -> Result<Value, Failure> {
    let src = args["src"].as_str().ok_or("\"src\" is missing")?;
    let file = studio.inside(src)?;
    let engines = arcx_speech::engines();
    let chosen = |key: &str| args[key].as_str().filter(|v| !v.is_empty()).map(String::from);
    // The smallest model there is: quick enough on any computer, and a bigger one can be asked for.
    let ready = engines.iter().filter(|e| e.installed && e.offline).flat_map(|e| e.models.iter().filter(|m| m.installed).map(move |m| (m.megabytes, e.id.to_string(), m.id.to_string()))).min().map(|(_, e, m)| (e, m));
    let (engine, model) = match (chosen("engine"), chosen("model"), ready) {
        (Some(e), Some(m), _) => (e, m),
        (Some(e), None, _) => { let m = engines.iter().find(|x| x.id == e).and_then(|x| x.models.iter().find(|m| m.installed).or(x.models.first())).map(|m| m.id.to_string()).ok_or("say which model to use")?; (e, m) }
        (None, _, Some(pair)) => pair,
        (None, _, None) => return Err("no speech model is on this computer yet; choose one in the Captions panel, which shows the size before downloading".into()),
    };
    let options = arcx_speech::Options { engine, model, language: chosen("language"), allow_download: args["allowDownload"] == true, prompt: None };
    let heard = arcx_speech::transcribe(&file, &options, progress)?;
    if heard.words.is_empty() { return Err("no speech was found in that file".into()); }
    let project = studio.project().0;
    let style = chosen("style").unwrap_or_else(|| "duet".into());
    let mut edits = Vec::new();
    if !project.tracks.iter().any(|t| t.id == "captions") { edits.push(json!({"op": "addTrack", "id": "captions", "name": "Captions"})); }
    let mut add = |start: f64, duration: f64, skip: f64, speed: f64| {
        let words: Vec<Value> = heard.words.iter().map(|w| ((w.t - skip) / speed, w.d / speed, &w.w)).filter(|(t, d, _)| *t > -0.05 && t + d < duration + 0.3)
            .map(|(t, d, w)| json!({"t": (t.max(0.0) * 1000.0).round() / 1000.0, "d": (d * 1000.0).round() / 1000.0, "w": w})).collect();
        if !words.is_empty() { edits.push(json!({"op": "add", "track": "captions", "clip": {"type": "captions", "start": start, "duration": duration, "style": style, "words": words}})); }
    };
    let placed: Vec<&project::Clip> = project.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.src.as_deref() == Some(src)).collect();
    for c in &placed { add(c.start, c.duration, c.trim.unwrap_or(0.0), c.speed.unwrap_or(1.0)); }
    if placed.is_empty() { let end = heard.words.iter().map(|w| w.t + w.d).fold(0.0, f64::max); add(0.0, end + 0.5, 0.0, 1.0); }
    studio.edit("Add captions", by, &edits)?;
    Ok(json!({"language": heard.language, "words": heard.words.len(), "text": arcx_speech::join(&heard.words)}))
}
