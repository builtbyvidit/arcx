//! Reads and writes subtitle files.

use crate::cues;
use crate::words::{join, spread, tidy, units};
use arcx_core::project::Word;
use serde_json::{json, Value};

/// Reads SRT, WebVTT (with word timestamps if it has them) or JSON from ArcX,
/// Whisper, whisper.cpp, Vosk or an OpenAI-style service. Where a file only times
/// whole lines, the time is shared out between the words by length.
pub fn read_subtitles(text: &str) -> Result<Vec<Word>, String> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() { return Err("The subtitle file is empty.".into()); }
    let words = if text.starts_with(['{', '[']) && !text.contains("-->") { read_json(text)? } else { read_cues(text)? };
    let words = tidy(&words);
    if words.is_empty() { return Err("The subtitle file has timings but no words.".into()); }
    Ok(words)
}

/// `format` is `srt`, `vtt`, `txt` or `json`. JSON keeps every word's time; the others hold readable lines.
pub fn write_subtitles(words: &[Word], format: &str) -> Result<String, String> {
    match format.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "srt" => Ok(cues::build(words).iter().enumerate().map(|(i, c)| {
            format!("{}\n{} --> {}\n{}\n\n", i + 1, clock(c.start, ','), clock(c.end, ','), c.lines.join("\n"))
        }).collect()),
        "vtt" => {
            let body: String = cues::build(words).iter().map(|c| {
                let text = c.lines.join("\n").replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                format!("{} --> {}\n{text}\n\n", clock(c.start, '.'), clock(c.end, '.'))
            }).collect();
            Ok(format!("WEBVTT\n\n{body}"))
        }
        "txt" => {
            // A long pause starts a new paragraph.
            let words = tidy(words);
            let paragraphs: Vec<String> = words.chunk_by(|a, b| b.t - (a.t + a.d) < 2.0).map(join).collect();
            Ok(paragraphs.join("\n\n") + "\n")
        }
        "json" => serde_json::to_string_pretty(&json!({ "words": words })).map_err(|e| format!("Could not write the words as JSON: {e}")),
        other => Err(format!("\"{other}\" is not a subtitle format ArcX writes. Use srt, vtt, txt or json.")),
    }
}

fn clock(ms: u64, mark: char) -> String {
    format!("{:02}:{:02}:{:02}{mark}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// `1:02:03,450`, `02:03.4` or `3.45`, whatever follows it.
fn parse_clock(s: &str) -> Option<f64> {
    let s = s.trim();
    let s = &s[..s.find(|c: char| !(c.is_ascii_digit() || ":,.".contains(c))).unwrap_or(s.len())];
    if s.is_empty() || s.matches(':').count() > 2 { return None; }
    s.replace(',', ".").split(':').try_fold(0.0, |total, part| Some(total * 60.0 + part.parse::<f64>().ok()?))
}

fn read_cues(text: &str) -> Result<Vec<Word>, String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.lines().collect();
    let timing = |line: &str| -> Option<(f64, f64)> {
        let (a, b) = line.split_once("-->")?;
        Some((parse_clock(a)?, parse_clock(b)?))
    };
    let starts: Vec<(usize, (f64, f64))> = lines.iter().enumerate().filter_map(|(i, l)| Some((i, timing(l)?))).collect();
    if starts.is_empty() {
        return Err("No subtitle timings were found. ArcX reads SRT, WebVTT and JSON with word times.".into());
    }
    let stamped = lines.iter().any(|l| inline_stamp(l));
    let mut out = Vec::new();
    let mut previous = String::new();
    for (k, &(at, (start, end))) in starts.iter().enumerate() {
        let next = starts.get(k + 1).map_or(lines.len(), |s| s.0);
        let mut body: Vec<&str> = lines[at + 1..next].to_vec();
        // The next cue's number sits directly above its timing, with or without a blank line.
        if next < lines.len() && body.last().is_some_and(|l| !l.trim().is_empty() && l.trim().chars().all(|c| c.is_ascii_digit())) { body.pop(); }
        // After a blank line, WebVTT may hold a cue name or a NOTE that is not spoken.
        if let Some(blank) = body.iter().position(|l| l.trim().is_empty()) {
            let notes = body[blank..].iter().any(|l| ["NOTE", "STYLE", "REGION"].iter().any(|w| l.starts_with(w)));
            if blank > 0 && (notes || lines[0].trim_start().starts_with("WEBVTT")) { body.truncate(blank); }
        }
        let mut kept = Vec::new();
        for line in body {
            let shown = strip_tags(line);
            if shown.trim().is_empty() { continue; }
            // Rolling captions repeat the line above; only the line with word times is new.
            if stamped && !inline_stamp(line) && shown.trim() == previous { continue; }
            previous = shown.trim().to_string();
            kept.push(line);
        }
        let mut from = start;
        let mut pieces: Vec<(f64, String)> = vec![(start, String::new())];
        for line in kept {
            let mut rest = line;
            while let Some(open) = rest.find('<') {
                pieces.last_mut().expect("never empty").1.push_str(&rest[..open]);
                let Some(close) = rest[open..].find('>') else {
                    pieces.last_mut().expect("never empty").1.push('<');
                    rest = &rest[open + 1..];
                    continue;
                };
                let tag = &rest[open + 1..open + close];
                match parse_clock(tag).filter(|_| tag.contains(':')) {
                    Some(t) => { from = t.clamp(from, end.max(from)); pieces.push((from, String::new())); }
                    None if is_tag(tag) => {}
                    None => pieces.last_mut().expect("never empty").1.push_str(&rest[open..=open + close]),
                }
                rest = &rest[open + close + 1..];
            }
            let last = &mut pieces.last_mut().expect("never empty").1;
            last.push_str(rest);
            last.push('\n');
        }
        for (i, (t, text)) in pieces.iter().enumerate() {
            let until = pieces.get(i + 1).map_or(end, |p| p.0);
            out.extend(spread(&units(&unescape(&strip_braces(text))), *t, until.max(*t)));
        }
    }
    Ok(out)
}

fn is_tag(tag: &str) -> bool {
    let name = tag.trim_start_matches('/').split([' ', '.']).next().unwrap_or("").to_ascii_lowercase();
    matches!(name.as_str(), "b" | "i" | "u" | "s" | "c" | "v" | "font" | "ruby" | "rt" | "lang" | "span" | "br" | "br/")
}

fn inline_stamp(line: &str) -> bool {
    line.split('<').skip(1).any(|p| p.split_once('>').is_some_and(|(t, _)| t.contains(':') && parse_clock(t).is_some() && !t.contains(' ')))
}

fn strip_tags(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('<') {
        out.push_str(before);
        rest = after.split_once('>').map_or("", |p| p.1);
    }
    out + rest
}

/// Removes positioning codes such as `{\an8}`.
fn strip_braces(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("{\\") {
        out.push_str(&rest[..at]);
        rest = rest[at..].find('}').map_or("", |close| &rest[at + close + 1..]);
    }
    out + rest
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&quot;", "\"").replace("&#39;", "'")
        .replace("&lrm;", "").replace("&rlm;", "").replace("&amp;", "&")
}

fn read_json(text: &str) -> Result<Vec<Word>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("The file looks like JSON but cannot be read: {e}"))?;
    let words = json_words(&value);
    if words.is_empty() {
        return Err("No timed words were found in the JSON. Expected a list of {t, d, w}, or Whisper output with segments or words.".into());
    }
    Ok(words)
}

/// Words from any of the JSON shapes speech programs produce.
pub(crate) fn json_words(v: &Value) -> Vec<Word> {
    if let Some(list) = v.as_array() { return list.iter().flat_map(json_words).collect(); }
    let num = |k: &str| v[k].as_f64();
    let text = ["w", "word", "text"].iter().find_map(|k| v[*k].as_str());
    let filled = |k: &str| v[k].as_array().is_some_and(|l| !l.is_empty());
    // Word lists are more precise than the segments around them.
    for key in ["words", "result", "segments", "transcription", "cues"] {
        if filled(key) { return json_words(&v[key]); }
    }
    let Some(text) = text else { return Vec::new() };
    if let (Some(t), Some(d)) = (num("t"), num("d")) { return vec![Word { t, d, w: text.trim().into() }]; }
    let span = if let (Some(a), Some(b)) = (num("start"), num("end")) {
        Some((a, b))
    } else if let (Some(a), Some(b)) = (v["offsets"]["from"].as_f64(), v["offsets"]["to"].as_f64()) {
        Some((a / 1000.0, b / 1000.0))
    } else {
        None
    };
    span.map_or_else(Vec::new, |(a, b)| spread(&units(text), a, b.max(a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(words: &[Word]) -> Vec<&str> { words.iter().map(|w| w.w.as_str()).collect() }
    fn near(a: f64, b: f64) -> bool { (a - b).abs() < 0.0015 }

    #[test]
    fn reads_a_messy_srt() {
        let src = "\u{feff}1\r\n0:00:01,5 --> 00:00:03,000 X1:20\r\n<i>Hello</i> {\\an8}there,\r\nworld\r\n2\r\n00:00:04.000 --> 00:00:05.000\r\n1984\r\n\r\n\r\n00:00:06,000 --> 00:00:07,000\r\n- 5 < 6 & more";
        let w = read_subtitles(src).unwrap();
        assert_eq!(texts(&w)[..3], ["Hello", "there,", "world"]);
        assert!(texts(&w).contains(&"1984"), "a number can be the text: {w:?}");
        assert_eq!(texts(&w)[texts(&w).len() - 5..], ["- 5", "<", "6", "&", "more"]);
        assert!(near(w[0].t, 1.5) && near(w[2].t + w[2].d, 3.0));
    }

    #[test]
    fn reads_vtt_word_times_and_rolling_captions() {
        let src = "WEBVTT\nKind: captions\n\nNOTE made by hand\n\nintro\n00:01.000 --> 00:03.000 align:start position:0%\n \nso<00:00:01.400><c> welcome</c><00:00:02.200><c.x> back</c>\n\n\
                   00:00:03.000 --> 00:00:03.010\nso welcome back\n \n\n00:03.010 --> 00:05.000\nso welcome back\nto<00:00:03.500><c> R&amp;D</c>\n\nNOTE bye\nnot spoken\n";
        let w = read_subtitles(src).unwrap();
        assert_eq!(texts(&w), ["so", "welcome", "back", "to", "R&D"]);
        assert!(near(w[1].t, 1.4) && near(w[1].d, 0.8) && near(w[4].t, 3.5));
    }

    #[test]
    fn reads_every_json_shape() {
        for src in [
            r#"[{"t":1,"d":0.5,"w":"one"},{"t":2,"d":0.5,"w":"two"}]"#,
            r#"{"language":"en","words":[{"t":1,"d":0.5,"w":"one"},{"t":2,"d":0.5,"w":"two"}]}"#,
            r#"{"text":"one two","segments":[{"start":1,"end":2.5,"text":" one two","words":[{"word":" one","start":1,"end":1.5},{"word":" two","start":2,"end":2.5}]}]}"#,
            r#"{"text":"one two","words":[{"word":"one","start":1,"end":1.5},{"word":"two","start":2,"end":2.5}]}"#,
            r#"{"transcription":[{"offsets":{"from":1000,"to":1500},"text":" one"},{"offsets":{"from":2000,"to":2500},"text":" two"}]}"#,
            r#"{"result":[{"conf":1,"word":"one","start":1,"end":1.5},{"conf":1,"word":"two","start":2,"end":2.5}],"text":"one two"}"#,
        ] {
            let w = read_subtitles(src).unwrap();
            assert_eq!(texts(&w), ["one", "two"], "{src}");
            assert!(near(w[0].t, 1.0) && near(w[0].d, 0.5) && near(w[1].t, 2.0), "{src}: {w:?}");
        }
    }

    #[test]
    fn says_what_is_wrong() {
        assert!(read_subtitles("  ").unwrap_err().contains("empty"));
        assert!(read_subtitles("hello").unwrap_err().contains("SRT"));
        assert!(read_subtitles("{\"a\":1}").unwrap_err().contains("JSON"));
        assert!(write_subtitles(&[], "doc").unwrap_err().contains("srt"));
    }

    #[test]
    fn written_files_read_back() {
        let text = "Tom & Jerry <3 cheese. They ran, and ran, until the clock struck twelve and everybody went home to sleep.";
        let words = spread(&units(text), 61.0, 68.0);
        for format in ["srt", "vtt", "json"] {
            let file = write_subtitles(&words, format).unwrap();
            let back = read_subtitles(&file).unwrap();
            assert_eq!(join(&back), text, "{file}");
            assert!(near(back[0].t, 61.0), "{file}");
        }
        assert!(write_subtitles(&words, "srt").unwrap().starts_with("1\n00:01:01,000 --> "));
        assert!(write_subtitles(&words, "vtt").unwrap().contains("Tom &amp; Jerry &lt;3"));
        assert_eq!(write_subtitles(&words, "txt").unwrap(), format!("{text}\n"));
        assert_eq!(read_subtitles(&write_subtitles(&words, "json").unwrap()).unwrap(), words);
    }
}
