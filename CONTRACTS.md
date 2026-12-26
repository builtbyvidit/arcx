# ArcX: how the parts fit together

ArcX is a video studio in one small native program. An AI agent and a person edit
the same project file; the same engine draws the preview and the export.

Goals, in order: correct output, low memory and CPU (must run on an old PC with
2 cores, 4 GB RAM and no GPU), small binary, and a finish that looks professionally made.

## Packages and owners

| Path | Crate | Owner |
|---|---|---|
| `crates/core` | `arcx-core` | lead: project format, validation, easing, colours, edit operations |
| `crates/draw` | `arcx-draw` | lead: draws a frame (text, shapes, images, caption styles, transitions, effects, grading, 3D layers and solids) |
| `crates/av` | `arcx-av` | AV: FFmpeg, probing, decoding, audio mix, analysis, encoding, QA |
| `crates/speech` | `arcx-speech` | Speech: speech-to-text engines, subtitles, voices |
| `crates/stock` | `arcx-stock` | Stock: media search and download, credits, built-in music and sound effects |
| `crates/app` | `arcx` (binary) | lead: CLI, HTTP server, MCP server, skills, AI chat, films as code (`script.rs`), batches, web pages as clips (`web.rs`) |
| `crates/app/ui` | static files | UI: the editor |

Write only inside the folder you own. If you need a change elsewhere, say so in your
report; do not make it. Never edit `arcx-core`; read `crates/core/src/project.rs` for the format.

## Rules for everyone

- Build only your crate: `cargo test -p <crate>`. Write temporary files under `out/<your crate>/`
  and delete what you made when finished.
- No C compiler or `dlltool` exists here. Crates that compile C, or that link Windows
  libraries through `windows-link`/raw-dylib, fail to build. Prefer std. Allowed without
  asking: `serde`, `serde_json`, `arcx-core`. Anything else must be pure Rust, and justified in your report.
- Do not download models, installers, datasets or programs. Do not install anything.
- Do not copy code from other video tools; several are AGPL. Reading for ideas is fine.
- External programs are started with `std::process::Command` and an argument list, never a
  shell string. Pass user text through files or stdin where it could be mistaken for an option.
  On Windows set `CREATE_NO_WINDOW` (0x08000000) so no console flashes up.
- Never put personal data, project names or paths in a web request. User agent: `ArcX/0.1`.
- Errors are `Result<T, String>` with a sentence a person can act on: what failed, and what to do.
- Stream instead of buffering. Never hold a whole decoded video or long audio file in memory.
- Tests must be real: generate tiny media with FFmpeg and assert on the result. Tests that
  need the network or an optional engine are `#[ignore]`d with a reason; run them once yourself.
- Plain readable Rust. Comments say why, not what. No emoji, no filler, no dead code.
- Report honestly: what works, what you verified and how, what does not work.

## Inside a project

- `vars` holds defaults for `{{name}}`. `Project::filled` puts them in, and everything that draws,
  mixes or checks works on the filled project. The file keeps the blanks.
- A `project` clip names another project file. The engine draws it as a picture (`Engine::inner_frame`),
  and the mixer adds its sounds (`mix::flatten`). Nesting stops at six levels.
- A `model` clip is a solid. It is drawn where it stands in space, so it needs no layer to tilt.
  `crates/draw/src/solid.rs` first finds which triangle each sample shows, then lights every pixel once.
- `FIELDS` in `crates/core/src/project.rs` is the only list of properties. Validation, the
  inspector, the agent tools and the types for scripts are all made from it.
- A web page is played once and saved as a video. Drawing a film never needs a browser.

## `arcx-av`

```rust
pub fn ffmpeg() -> Result<PathBuf, String>;             // ARCX_FFMPEG, then beside the exe, then PATH
pub struct Info { kind: Kind, duration: f64, width: u32, height: u32, fps: f64, has_audio: bool, codec: String } // serde
pub enum Kind { Image, Video, Audio }
pub fn probe(path: &Path) -> Result<Info, String>;
pub struct Reader;                                      // sequential RGBA frames at the output frame rate
impl Reader { pub fn open(path: &Path, o: &ReadOptions) -> Result<Reader, String>; pub fn next(&mut self, buf: &mut [u8]) -> Result<bool, String>; }
pub struct ReadOptions { start: f64, fps: f64, width: u32, height: u32, speed: f64, looped: bool, loop_from: f64 }
pub fn frame_at(path: &Path, t: f64, width: u32, height: u32) -> Result<Vec<u8>, String>; // RGBA
pub struct Encoder;                                     // takes finished frames, adds the audio mix
impl Encoder { pub fn start(o: &EncodeOptions) -> Result<Encoder, String>; pub fn write(&mut self, frame: &[u8]) -> Result<(), String>; pub fn repeat(&mut self) -> Result<(), String>; pub fn finish(self) -> Result<(), String>; }
pub fn rgba_to_yuv420(rgba: &[u8], width: usize, height: usize, out: &mut Vec<u8>); // BT.709 limited, fast integer maths
pub fn mix(project: &Project, base: &Path, out: &Path, range: Option<(f64, f64)>) -> Result<(), String>; // 48 kHz stereo WAV
pub fn peaks(path: &Path, per_second: u32) -> Result<Vec<u8>, String>;
pub fn silences(path: &Path, level_db: f64, min: f64) -> Result<Vec<(f64, f64)>, String>;
pub fn beats(path: &Path) -> Result<Beats, String>;     // { bpm, beats: Vec<f64> }
pub fn scenes(path: &Path, sensitivity: f64) -> Result<Vec<f64>, String>;
pub fn check(path: &Path, expect: &Expect) -> Result<Vec<Finding>, String>; // size, fps, length, loudness, clipping, black, frozen, silence
```

Mixing covers volume (including `keys.volume`), fades, trim, speed with pitch kept, loop, muted
tracks, `duck` (dips under clips that are speech: audio on a track named "Voice", or a video clip
without `duck`), and loudness to -14 LUFS with a -1.5 dBTP ceiling. Formats: mp4 (H.264, AAC,
faststart), webm (VP9, Opus), mov (ProRes 4444 with alpha), gif, png (a folder of pictures), hls (a folder of
pieces for streaming). mov, gif and png take RGBA frames, the others YUV 4:2:0. Presets: draft, standard, high.

## `arcx-speech`

```rust
pub fn engines() -> Vec<Engine>;     // { id, name, about, installed, offline, models: Vec<Model>, setup }
pub struct Model { id, name, about, megabytes: u32, installed: bool, words: bool, languages: String, recommended: bool }
pub fn transcribe(audio: &Path, o: &Options, progress: &mut dyn FnMut(f32, &str)) -> Result<Transcript, String>;
pub struct Options { engine: String, model: String, language: Option<String>, allow_download: bool, prompt: Option<String> }
pub struct Transcript { language: String, words: Vec<arcx_core::project::Word> }
pub fn read_subtitles(text: &str) -> Result<Vec<Word>, String>;        // SRT, VTT, or ArcX/Whisper JSON
pub fn write_subtitles(words: &[Word], format: &str) -> Result<String, String>; // srt, vtt, txt, json
pub fn align(script: &str, heard: &[Word]) -> Vec<Word>;               // script wording, heard timing
pub fn fillers(words: &[Word]) -> Vec<(f64, f64)>;                     // um, uh, repeats
pub fn voices() -> Vec<Voice>;
pub fn speak(text: &str, voice: &str, rate: f32, out: &Path) -> Result<(), String>;
```

Engines: faster-whisper, Vosk (both through the user's own Python), FFmpeg's `whisper` filter,
whisper.cpp if present, and any OpenAI-compatible endpoint with the user's own key. A model is
only ever fetched when `allow_download` is true; otherwise say its name, size and source.
Voices: Windows voices, Piper, OpenAI-compatible endpoint.

## `arcx-stock`

```rust
pub fn providers() -> Vec<Provider>;  // { id, name, kinds, needs_key, has_key, about, key_url, key_name }
pub struct Query { text: String, kind: String /* image, video, audio */, provider: Option<String>, commercial: bool, page: u32 }
pub fn search(q: &Query) -> Result<Results, String>; // { items: Vec<Item>, warnings: Vec<String>, more: bool }
pub struct Item { id, provider, kind, title, author, license, license_url, page, thumb, url, width, height, duration, bytes, editable, note } // serde camelCase
pub fn fetch(item: &Item, dir: &Path) -> Result<Fetched, String>;     // { file, credit: arcx_core::project::Credit }
pub fn credits(project: &Project) -> String;                          // text for a video description
pub fn moods() -> Vec<Mood>;  pub fn compose(s: &Score, out: &Path) -> Result<(), String>; // built-in music
pub fn effects() -> Vec<Effect>;  pub fn effect(id: &str, seed: u64, out: &Path) -> Result<(), String>;
```

Providers without a key: Wikimedia Commons, Openverse, NASA, Internet Archive. With the user's
key: Pexels, Pixabay, Freesound. HTTP goes through the system `curl`, with keys passed on
stdin (`-K -`) so they never show in the process list. Only `https`, public hosts, a size limit,
and a file type checked by content. A file keeps its author, licence and page.

## Edit operations (`POST /api/ops`)

`{"ops": [...], "label": "Split clip", "by": "you"}`; one call is one undo step.

```json
{"op": "add", "track": "track1", "clip": {"type": "text", "text": "Hi", "start": 0, "duration": 2}}
{"op": "set", "id": "text1", "props": {"size": 90, "opacity": null}}
{"op": "remove", "ids": ["text1"], "ripple": false}
{"op": "move", "id": "text1", "start": 3.2, "track": "track2"}
{"op": "trim", "id": "video1", "start": 1.0, "end": 4.0}
{"op": "split", "id": "video1", "t": 2.5}
{"op": "addTrack", "name": "Titles", "index": 2}
{"op": "setTrack", "id": "track1", "props": {"muted": true}}
{"op": "moveTrack", "id": "track1", "index": 0}
{"op": "removeTrack", "id": "track1"}
{"op": "setProject", "props": {"width": 1080, "height": 1920}}
```

`props` with `null` removes a property. `t` in `split`, and `start`/`end` in `trim`, are project time.
Later tracks draw on top, so the editor lists tracks bottom-up.

## HTTP API (server on 127.0.0.1)

Errors are JSON `{"error": "...", "issues": [{"path", "problem", "fix"}]}` with a 4xx status.
A request marked "job" answers `{job: id}` at once; its progress and result come as `job` events.
Every request carries `x-arcx-token`, read from `<meta name="arcx-token">`; `EventSource`, `<img>`
and `<audio>` use `?token=`.

| Request | Answer |
|---|---|
| `GET /api/project` | `{project, rev, path, length, canUndo, canRedo}` |
| `POST /api/ops`, `/api/undo`, `/api/redo` | same shape |
| `GET /api/events` | event stream: `project {rev, by, label}`, `job {id, kind, state: running/done/failed, progress, message, result}`, `chat {id, state, text, action}` |
| `GET /api/schema` | `{kinds, fields: [{name, type, min, max, options, on, animates, doc}], eases, moves, transitions, effects, filters, captionStyles: [{id, name, about}], fonts}` |
| `GET /api/frame?t=&w=` | raw RGBA bytes; `x-width`, `x-height`, `x-rev`, `x-warnings` headers |
| `GET /api/bounds?t=` | `[{id, x, y, w, h, rotation}]` in project px, topmost last |
| `GET /api/audio` | the current mix as WAV |
| `GET /api/media` | `[{src, kind, duration, width, height, bytes, fps?, hasAudio?, credit?}]` |
| `POST /api/media?name=` | body is the file; answers one media entry |
| `GET /media/<src>` | the file, with range support |
| `GET /api/thumb?src=&t=&h=` | JPEG |
| `GET /api/peaks?src=` | `{perSecond, peaks: [0..255]}` |
| `GET /api/style-preview?id=` | JPEG of a caption style |
| `GET /api/preview?kind=&id=` | JPEG of an effect, filter, transition, move or template |
| `GET /api/caption-looks`, `GET /api/templates` | `{bases, palettes, faces, looks}`; `{templates, palettes}` |
| `POST /api/templates/apply` | same shape as `/api/project` |
| `GET /api/subtitles?format=`, `POST /api/subtitles` | the captions as text; body is an SRT or VTT file |
| `GET /api/credits` | `{text}` |
| `GET /api/stock/providers`, `GET /api/stock/search?q=&kind=&provider=&page=&commercial=` | see `arcx-stock` |
| `POST /api/stock/fetch` `{item}` | job; result is a media entry |
| `GET /api/speech` | `{engines, voices}` |
| `POST /api/transcribe` `{src, engine, model, language, allowDownload, style}` | job; adds a captions clip |
| `POST /api/speak` `{text, voice, rate}` | job; result is a media entry |
| `GET /api/music` | `{moods, effects}` |
| `POST /api/music` `{mood, seconds, bpm, seed}`, `POST /api/effect` `{id, seed}` | job; result is a media entry |
| `GET /api/skills`, `POST /api/skills/run` `{id, args}` | `[{id, name, about, args: [{name, type, default, doc}]}]`; job |
| `GET /api/agents` | `[{id, name, ready, setup}]` for the chat |
| `POST /api/chat` `{text, agent, selection, t}`, `POST /api/chat/stop` | chat events follow |
| `POST /api/export` `{format, preset, name, scale}`, `POST /api/jobs/<id>/cancel` | job; result `{file, bytes, seconds, findings}` |
