//! The sound of a project as one 48 kHz stereo WAV.
//!
//! FFmpeg decodes, stretches, places and adds up the clips, streaming from
//! disk. The sum then passes through here for loudness: measured once, and
//! written with one steady gain, so quiet passages stay quiet.

use crate::loudness::{Limiter, Meter, RATE};
use crate::probe::{source, Kind, Source};
use crate::process::{self, Args, Job, Scratch};
use arcx_core::project::{Clip, Project};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

const TARGET: f64 = -14.0;
const CEILING: f64 = -1.5;
/// Quieter than this is room noise, not content.
const NOISE: f64 = -50.0;
const MOST_BOOST: f64 = 20.0;
/// Beyond this much limiting, being a little quieter sounds better.
const MOST_LIMITING: f64 = 8.0;
/// FFmpeg opens its inputs all at once; larger projects are mixed in stages.
const MOST_INPUTS: usize = 24;
/// Volume curves are written at this rate and interpolated by the resampler.
const CURVE_RATE: usize = 6000;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Bus { Speech, Ducked, Other }

/// Something to add to the mix: a clip, or the sum of several.
struct Part {
    input: Args,
    /// Filters after the input, up to `length` samples of stereo float.
    chain: String,
    curve: Option<PathBuf>,
    start: u64,
    length: u64,
    bus: Bus,
}

/// The sound clips inside projects that are shown as clips, moved to where they
/// are heard. Everything else about the project stays as it is.
fn flatten(project: &Project, base: &Path, depth: u32) -> Result<Project, String> {
    let mut all = project.clone();
    let mut found = Vec::new();
    for track in all.tracks.iter_mut() {
        let (inner, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut track.clips).into_iter().partition(|c| c.kind == "project");
        track.clips = rest;
        if track.muted { continue; }
        for outer in inner.iter().filter(|c| c.hidden != Some(true)) {
            let src = outer.src.as_deref().unwrap_or("");
            if depth == 0 { return Err(format!("{src} contains itself, or projects are nested too deep")); }
            let scene = flatten(&arcx_core::project::load_inner(base, src, &outer.id)?, base, depth - 1)?;
            let (skip, rate) = (outer.trim.unwrap_or(0.0), outer.speed.unwrap_or(1.0));
            for mut t in scene.tracks.into_iter().filter(|t| !t.muted) {
                t.clips.retain_mut(|c| {
                    if !c.has_sound() || c.hidden == Some(true) { return false; }
                    c.start = outer.start + (c.start - skip) / rate;
                    c.duration /= rate;
                    c.speed = Some(c.speed.unwrap_or(1.0) * rate).filter(|s| *s != 1.0);
                    let early = (outer.start - c.start).max(0.0);
                    c.trim = Some(c.trim.unwrap_or(0.0) + early * c.speed.unwrap_or(1.0)).filter(|t| *t > 0.0);
                    c.start += early;
                    c.duration = (c.duration - early).min(outer.end() - c.start);
                    let level = outer.volume.unwrap_or(1.0);
                    c.volume = Some(c.volume.unwrap_or(1.0) * level).filter(|v| *v != 1.0);
                    for k in c.keys.get_mut("volume").into_iter().flatten() {
                        k.t = k.t / rate - early;
                        k.v = arcx_core::project::Len::Px(k.v.px(1.0) * level);
                    }
                    c.duration > 0.001
                });
                if !t.clips.is_empty() { found.push(t); }
            }
        }
    }
    all.duration = Some(project.length());
    all.tracks.append(&mut found);
    Ok(all)
}

/// Whether anything in the project can be heard.
pub fn has_sound(project: &Project, base: &Path) -> bool {
    flatten(project, base, 6).is_ok_and(|p| p.tracks.iter().any(|t| !t.muted && t.clips.iter().any(|c| c.has_sound() && c.hidden != Some(true))))
}

/// Mixes the project, or the part from `range.0` to `range.1` seconds, to
/// `out` at -14 LUFS with peaks under -1.5 dBTP. Sources are found relative
/// to `base`. The WAV is always exactly as long as the project or range.
pub fn mix(project: &Project, base: &Path, out: &Path, range: Option<(f64, f64)>) -> Result<(), String> {
    let project = &flatten(project, base, 6)?;
    let (from, to) = range.unwrap_or((0.0, project.length()));
    if !(from >= 0.0 && to >= from && to.is_finite()) { return Err(format!("{from} to {to} s is not a time range.")); }
    if let Some(dir) = process::full(out).parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create the folder {}: {e}", dir.display()))?;
    }
    let scratch = Scratch::new(out)?;
    let window = (at_sample(from), at_sample(to));
    let total = window.1 - window.0;
    let mut parts = Vec::new();
    let mut loops = HashMap::new();
    for track in project.tracks.iter().filter(|t| !t.muted) {
        let voice = track.name.trim().eq_ignore_ascii_case("voice");
        for clip in track.clips.iter().filter(|c| c.has_sound() && c.hidden != Some(true)) {
            let bus = if clip.duck == Some(true) { Bus::Ducked } else if voice || clip.kind == "video" { Bus::Speech } else { Bus::Other };
            parts.extend(part(clip, base, window, bus, &scratch, &mut loops)?);
        }
    }
    let wav = scratch.file("mix.wav");
    if parts.is_empty() {
        let mut w = Wav::create(&wav)?;
        w.silence(total)?;
        w.finish()?;
        return process::put_in_place(&wav, out);
    }
    for round in 0.. {
        if parts.len() <= MOST_INPUTS { break; }
        parts = combine(parts, &scratch, round)?;
    }
    let sum = scratch.file("sum.raw");
    let (loudness, peak) = add_up(&parts, total, &scratch, &sum)?;
    level(&sum, &wav, loudness, peak)?;
    process::put_in_place(&wav, out)
}

fn at_sample(seconds: f64) -> u64 { (seconds.max(0.0) * RATE as f64).round() as u64 }
fn seconds(samples: u64) -> f64 { samples as f64 / RATE as f64 }

fn raw_input() -> Args { Args::new().add(&["-f", "f32le", "-ar", "48000", "-ac", "2"]) }

/// Compressed sound needs the packets before a cut to decode the cut itself,
/// so decoding starts this much early and the surplus is removed afterwards.
const RUN_UP: f64 = 0.5;

fn from_place(path: &Path, place: f64, wanted: Option<f64>) -> Args {
    let mut args = Args::new().add(&["-vn"]);
    // Asking for time 0 is not the same as not asking: it loses the run-up
    // that AAC files keep before their start.
    if place > RUN_UP { args = args.add(&["-ss", &format!("{:.6}", place - RUN_UP)]); }
    if let Some(w) = wanted { args = args.add(&["-t", &format!("{:.6}", w + RUN_UP + 1.0)]); }
    args.input(path)
}

/// To 48 kHz stereo float, with gaps and late starts in the file filled, so
/// that sample 0 is the moment `place`. Goes with `from_place`.
fn to_stereo(source: &Source, place: f64) -> String {
    let surplus = at_sample(place.min(RUN_UP));
    let cut = if surplus > 0 { format!(",atrim=start_sample={surplus},asetpts=PTS-STARTPTS") } else { String::new() };
    format!("{}aresample=48000:async=1:first_pts=0,aformat=sample_fmts=fltp:channel_layouts=stereo{cut}", source.spread())
}

type Loops = HashMap<(PathBuf, u64), (PathBuf, u64)>;

fn part(clip: &Clip, base: &Path, window: (u64, u64), bus: Bus, scratch: &Scratch, loops: &mut Loops) -> Result<Option<Part>, String> {
    let (begin, end) = (at_sample(clip.start), at_sample(clip.end()));
    let (first, last) = (begin.max(window.0), end.min(window.1));
    if last <= first { return Ok(None); }
    let volume = clip.volume.unwrap_or(1.0).max(0.0);
    let moving = clip.keys.get("volume").is_some_and(|k| !k.is_empty());
    if volume == 0.0 && !moving { return Ok(None); }
    let name = clip.src.as_deref().unwrap_or("");
    let path = base.join(name);
    let source = source(&path).map_err(|e| format!("Clip \"{}\": {e}", clip.id))?;
    if !source.info.has_audio {
        if clip.kind == "audio" { return Err(format!("Clip \"{}\": {name} has no sound in it. Use another file, or remove the clip.", clip.id)); }
        return Ok(None);
    }

    let (skipped, length) = (seconds(first - begin), last - first);
    let speed = clip.speed.unwrap_or(1.0);
    let trim = clip.trim.unwrap_or(0.0).max(0.0);
    let place = trim + skipped * speed;
    let wanted = seconds(length) * speed;
    let (input, mut chain) = if clip.r#loop == Some(true) && place + wanted > source.info.duration + 1e-3 {
        let (file, period) = one_round(&path, &source, trim, scratch, loops)?;
        if period == 0 { return Ok(None); }
        let into = at_sample(place - trim) % period;
        (Args(vec!["-stream_loop".into(), "-1".into()]).join(raw_input()).input(&file),
            format!("atrim=start_sample={into},asetpts=PTS-STARTPTS,aformat=sample_fmts=fltp:channel_layouts=stereo"))
    } else {
        if place >= source.info.duration { return Ok(None); }
        (from_place(&path, place, Some(wanted)), to_stereo(&source, place))
    };
    chain += &stretch(speed);
    chain += &format!(",apad=whole_len={length},atrim=end_sample={length}");
    let curve = curve(clip, skipped, length, scratch)?;
    if curve.is_none() && volume != 1.0 { chain += &format!(",volume={volume}"); }
    Ok(Some(Part { input, chain, curve, start: first - window.0, length, bus }))
}

/// Changes speed and keeps the pitch. One `atempo` above 2 skips sound
/// instead of blending it, so larger changes are made in steps.
fn stretch(speed: f64) -> String {
    if (speed - 1.0).abs() < 1e-6 { return String::new(); }
    // The filter holds back its last window; the padding pushes it out.
    let mut chain = String::from(",apad=pad_len=9600");
    let mut left = speed;
    while left > 2.0 { chain += ",atempo=2"; left /= 2.0; }
    while left < 0.5 { chain += ",atempo=0.5"; left /= 0.5; }
    chain + &format!(",atempo={left}")
}

/// Decodes from `trim` to the end of the file once, for FFmpeg to repeat from
/// disk. Repeating the original would bring back the part that was trimmed
/// off, and compressed files do not repeat without a gap.
fn one_round(path: &Path, source: &Source, trim: f64, scratch: &Scratch, loops: &mut Loops) -> Result<(PathBuf, u64), String> {
    let key = (path.to_path_buf(), at_sample(trim));
    if let Some(done) = loops.get(&key) { return Ok(done.clone()); }
    let file = scratch.file(&format!("loop{}.raw", loops.len()));
    let mut chain = to_stereo(source, trim);
    if source.info.kind == Kind::Video {
        // The picture repeats after the length of the whole file; so must the sound.
        let period = at_sample(source.info.duration - trim);
        chain += &format!(",apad=whole_len={period},atrim=end_sample={period}");
    }
    let args = process::quiet().join(from_place(path, trim, None))
        .add(&["-map", "0:a:0", "-af", &chain, "-f", "f32le"]).path(&file);
    process::run(args, process::nothing).map_err(|why| format!("Could not read the sound of {}: {why}", path.display()))?;
    let period = std::fs::metadata(&file).map_or(0, |m| m.len() / 8);
    loops.insert(key, (file.clone(), period));
    Ok((file, period))
}

/// Volume keyframes and fades of a clip as one curve to multiply with.
fn curve(clip: &Clip, skipped: f64, length: u64, scratch: &Scratch) -> Result<Option<PathBuf>, String> {
    let (fade_in, fade_out) = (clip.fade_in.unwrap_or(0.0), clip.fade_out.unwrap_or(0.0));
    let keyed = clip.keys.get("volume").is_some_and(|k| !k.is_empty());
    if !keyed && fade_in <= 0.0 && fade_out <= 0.0 { return Ok(None); }
    let file = process::beside(&scratch.file("curve"), "raw");
    let failed = |e: std::io::Error| format!("Could not write {}: {e}", file.display());
    let mut w = BufWriter::new(File::create(&file).map_err(failed)?);
    // Quarter of a sine: sounds even to the ear, where a straight line dips late.
    let fade = |t: f64, over: f64| if over <= 0.0 { 1.0 } else { ((t / over).clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2).sin() };
    let count = length as usize * CURVE_RATE / RATE + CURVE_RATE / 10;
    for i in 0..count {
        let t = skipped + i as f64 / CURVE_RATE as f64;
        let volume = clip.at("volume", t, clip.volume, 1.0, 1.0).max(0.0) as f64;
        let v = volume * fade(t, fade_in) * fade(clip.duration - t, fade_out);
        w.write_all(&(v as f32).to_le_bytes()).map_err(failed)?;
    }
    w.flush().map_err(failed)?;
    drop(w);
    Ok(Some(file))
}

/// Inputs and graph that place each part on the timeline, as `[p0]`, `[p1]`...
fn place(parts: &[Part], origin: u64) -> (Args, String) {
    let (mut args, mut graph, mut n) = (Args::new(), String::new(), 0);
    for (i, p) in parts.iter().enumerate() {
        args = args.join(p.input.clone());
        let source = n;
        n += 1;
        let delay = p.start - origin;
        let delay = if delay > 0 { format!("adelay={delay}S|{delay}S") } else { "anull".into() };
        match &p.curve {
            None => graph += &format!("[{source}:a:0]{},{delay}[p{i}];\n", p.chain),
            Some(file) => {
                args = args.add(&["-f", "f32le", "-ar", &CURVE_RATE.to_string(), "-ac", "1"]).input(file);
                graph += &format!("[{source}:a:0]{}[s{i}];\n[{n}:a:0]pan=stereo|c0=c0|c1=c0,aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo[c{i}];\n\
                    [s{i}][c{i}]amultiply,{delay}[p{i}];\n", p.chain);
                n += 1;
            }
        }
    }
    (args, graph)
}

fn sum(labels: &[String]) -> String {
    let all = labels.concat();
    if labels.len() == 1 { return format!("{all}anull"); }
    format!("{all}amix=inputs={}:normalize=0:dropout_transition=0:duration=longest", labels.len())
}

fn labels(parts: &[Part], bus: Option<Bus>) -> Vec<String> {
    parts.iter().enumerate().filter(|(_, p)| bus.is_none_or(|b| b == p.bus)).map(|(i, _)| format!("[p{i}]")).collect()
}

/// Runs a graph that ends in `[out]`, passing its sound to `each`.
fn render(inputs: Args, graph: &str, scratch: &Scratch, each: impl FnMut(&[f32]) -> Result<(), String>) -> Result<(), String> {
    let file = process::beside(&scratch.file("graph"), "txt");
    std::fs::write(&file, graph).map_err(|e| format!("Could not write {}: {e}", file.display()))?;
    let args = process::quiet().join(inputs).graph(&file)
        .add(&["-map", "[out]", "-ar", "48000", "-ac", "2", "-f", "f32le", "pipe:1"]);
    let mut job = Job::start(args, Stdio::null(), Stdio::piped(), process::nothing)?;
    let mut pipe = job.stdout();
    process::samples(&mut pipe, each)?;
    drop(pipe);
    job.finish().map(|_| ()).map_err(|why| format!("Mixing the sound failed: {why}"))
}

/// Sums clips that are close in time, a few at a time, into fewer parts.
fn combine(mut parts: Vec<Part>, scratch: &Scratch, round: usize) -> Result<Vec<Part>, String> {
    parts.sort_by_key(|p| (p.bus as u8, p.start));
    let mut out = Vec::new();
    while !parts.is_empty() {
        let bus = parts[0].bus;
        let n = parts.iter().take(MOST_INPUTS).take_while(|p| p.bus == bus).count();
        let group: Vec<Part> = parts.drain(..n).collect();
        let start = group.iter().map(|p| p.start).min().unwrap_or(0);
        let end = group.iter().map(|p| p.start + p.length).max().unwrap_or(0);
        let file = scratch.file(&format!("stem{round}-{}.raw", out.len()));
        let (inputs, graph) = place(&group, start);
        let mut w = Floats::create(&file)?;
        render(inputs, &format!("{graph}{}[out]", sum(&labels(&group, None))), scratch, |s| w.write(s))?;
        drop(w);
        out.push(Part {
            input: raw_input().input(&file), chain: "aformat=sample_fmts=fltp:channel_layouts=stereo".into(),
            curve: None, start, length: end - start, bus,
        });
    }
    Ok(out)
}

/// Adds all parts to a raw file of exactly `total` samples and measures it.
fn add_up(parts: &[Part], total: u64, scratch: &Scratch, file: &Path) -> Result<(f64, f64), String> {
    let (inputs, mut graph) = place(parts, 0);
    let bus = |b| labels(parts, Some(b));
    let (speech, ducked, other) = (bus(Bus::Speech), bus(Bus::Ducked), bus(Bus::Other));
    if speech.is_empty() || ducked.is_empty() {
        graph += &format!("{}[out]", sum(&labels(parts, None)));
    } else {
        let whole = format!("apad=whole_len={total},atrim=end_sample={total}");
        // Lifting and then clipping the speech gives the compressor the same
        // strong signal for a soft or a loud speaker, and nothing for room
        // noise. The key runs a tenth of a second early, so the music is
        // already down when the first word starts.
        let early = (RATE as u64 / 10).min(total / 4);
        graph += &format!("{},{whole},asplit=2[speech][k];\n", sum(&speech));
        graph += &format!("[k]atrim=start_sample={early},asetpts=PTS-STARTPTS,volume=30dB,aformat=sample_fmts=s16,volume=0.25,aformat=sample_fmts=fltp,{whole}[key];\n");
        graph += &format!("{},{whole}[music];\n", sum(&ducked));
        graph += "[music][key]sidechaincompress=threshold=0.05:ratio=8:attack=40:release=500[under];\n";
        let mut last = vec!["[speech]".to_string(), "[under]".to_string()];
        last.extend(other);
        graph += &format!("{}[out]", sum(&last));
    }
    let mut w = Floats::create(file)?;
    let mut meter = Meter::new();
    let mut left = total as usize * 2;
    render(inputs, &graph, scratch, |s| {
        let s = &s[..s.len().min(left)];
        left -= s.len();
        meter.push(s);
        w.write(s)
    })?;
    let quiet = [0.0; 4096];
    while left > 0 {
        let n = left.min(quiet.len());
        meter.push(&quiet[..n]);
        w.write(&quiet[..n])?;
        left -= n;
    }
    Ok((meter.loudness(), meter.peak()))
}

/// Writes the final WAV with one steady gain. Peaks that would pass the
/// ceiling are limited; everything else is changed by the same amount.
fn level(sum: &Path, wav: &Path, loudness: f64, peak: f64) -> Result<(), String> {
    let audible = loudness > NOISE;
    let highest = CEILING + MOST_LIMITING - peak;
    let mut gain = if audible { (TARGET - loudness).min(MOST_BOOST).min(highest) } else { 0f64.min(CEILING - peak) };
    let mut ceiling = CEILING;
    for last in [false, false, true] {
        let limiting = peak + gain > CEILING;
        let (got, top) = write_wav(sum, wav, gain, limiting.then_some(ceiling))?;
        if !limiting || last { return Ok(()); }
        let missing = TARGET - got;
        let raise = if audible && missing > 0.3 { missing.min(MOST_BOOST - gain).min(highest - gain).max(0.0) } else { 0.0 };
        let over = top - CEILING;
        if raise < 0.1 && over < 0.05 { return Ok(()); }
        gain += raise;
        if over > 0.0 { ceiling -= over + 0.05; }
    }
    Ok(())
}

fn write_wav(sum: &Path, wav: &Path, gain: f64, ceiling: Option<f64>) -> Result<(f64, f64), String> {
    let mut from = File::open(sum).map(BufReader::new).map_err(|e| format!("Could not read {}: {e}", sum.display()))?;
    let mut out = Wav::create(wav)?;
    let mut meter = Meter::new();
    let plain = 10f64.powf(gain / 20.0) as f32;
    let mut limiter = ceiling.map(|c| Limiter::new(gain, c));
    let mut block = Vec::new();
    process::samples(&mut from, |s| {
        block.clear();
        match &mut limiter {
            Some(l) => l.run(s, &mut block),
            None => block.extend(s.iter().map(|x| x * plain)),
        }
        // Only a limited signal has to be measured again.
        if limiter.is_some() { meter.push(&block); }
        out.write(&block)
    })?;
    if let Some(l) = &mut limiter {
        block.clear();
        l.flush(&mut block);
        meter.push(&block);
        out.write(&block)?;
    }
    out.finish()?;
    Ok((meter.loudness(), meter.peak()))
}

/// Headerless 32-bit float samples, for work files of any length.
struct Floats { file: File, path: PathBuf, bytes: Vec<u8> }

impl Floats {
    fn create(path: &Path) -> Result<Floats, String> {
        let file = File::create(path).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(Floats { file, path: path.into(), bytes: Vec::new() })
    }
    fn write(&mut self, samples: &[f32]) -> Result<(), String> {
        // Samples come in blocks, so each block is one write.
        self.bytes.clear();
        self.bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        self.file.write_all(&self.bytes).map_err(|e| full(&self.path, e))
    }
}

fn full(path: &Path, e: std::io::Error) -> String { format!("Could not write {}: {e}. Check the free disk space.", path.display()) }

/// A 16-bit 48 kHz stereo WAV. Its header is completed at the end.
struct Wav { file: File, path: PathBuf, bytes: Vec<u8>, size: u64 }

impl Wav {
    fn create(path: &Path) -> Result<Wav, String> {
        let file = File::create(path).map_err(|e| full(path, e))?;
        let mut w = Wav { file, path: path.into(), bytes: Vec::new(), size: 0 };
        w.header()?;
        Ok(w)
    }
    fn header(&mut self) -> Result<(), String> {
        // Past 4 GB (six hours) the size fields stay at their maximum, which
        // players and FFmpeg take as "until the end of the file".
        let size = |n: u64| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend(size(self.size + 36));
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend([1, 0, 2, 0]); // PCM, two channels
        h.extend((RATE as u32).to_le_bytes());
        h.extend((RATE as u32 * 4).to_le_bytes());
        h.extend([4, 0, 16, 0]); // bytes per frame, bits per sample
        h.extend(b"data");
        h.extend(size(self.size));
        self.file.write_all(&h).map_err(|e| full(&self.path, e))
    }
    fn write(&mut self, samples: &[f32]) -> Result<(), String> {
        self.bytes.clear();
        // The conversion to i16 stays within its range by itself. Adding half
        // away from zero rounds; `round` would be a slow call per sample.
        self.bytes.extend(samples.iter().flat_map(|s| ((s * 32767.0 + 0.5f32.copysign(*s)) as i16).to_le_bytes()));
        self.size += self.bytes.len() as u64;
        self.file.write_all(&self.bytes).map_err(|e| full(&self.path, e))
    }
    fn silence(&mut self, frames: u64) -> Result<(), String> {
        std::io::copy(&mut std::io::Read::take(std::io::repeat(0), frames * 4), &mut self.file).map_err(|e| full(&self.path, e))?;
        self.size += frames * 4;
        Ok(())
    }
    fn finish(mut self) -> Result<(), String> {
        self.file.seek(SeekFrom::Start(0)).map_err(|e| full(&self.path, e))?;
        self.header()
    }
}
