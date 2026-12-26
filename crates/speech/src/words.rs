//! Splitting text into timed words and putting words back together, in any script.

use arcx_core::project::Word;

/// Scripts written without spaces between words.
pub(crate) fn unspaced(c: char) -> bool {
    matches!(c as u32,
        0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF // Thai, Lao, Burmese, Khmer
        | 0x2E80..=0x2FDF | 0x3005..=0x3007 | 0x3040..=0x30FF | 0x3100..=0x312F | 0x31F0..=0x31FF
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F | 0x20000..=0x3FFFF)
}

/// Full-width punctuation carries its own spacing.
fn wide_mark(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x3004 | 0x3008..=0x303F | 0xFF00..=0xFF0F | 0xFF1A..=0xFF20 | 0xFF3B..=0xFF3D | 0xFF5B..=0xFF65)
}

/// Marks and small letters that belong to the character before them.
fn trailing(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x200D | 0xFE00..=0xFE0F | 0x3099..=0x309C
        | 0x0E30..=0x0E3A | 0x0E45..=0x0E4E | 0x0EB0..=0x0EBC | 0x0EC6..=0x0ECD
        | 0x102B..=0x103E | 0x1056..=0x1059 | 0x105E..=0x1060 | 0x1062..=0x1064 | 0x1067..=0x106D | 0x1071..=0x1074 | 0x1082..=0x108D
        | 0x17B4..=0x17D3
        | 0x3041 | 0x3043 | 0x3045 | 0x3047 | 0x3049 | 0x3063 | 0x3083 | 0x3085 | 0x3087
        | 0x30A1 | 0x30A3 | 0x30A5 | 0x30A7 | 0x30A9 | 0x30C3 | 0x30E3 | 0x30E5 | 0x30E7 | 0x30FC)
}

/// Letters written before the consonant they follow, and the Khmer and Burmese stacking signs.
fn leading(c: char) -> bool {
    matches!(c as u32, 0x0E40..=0x0E44 | 0x0EC0..=0x0EC4 | 0x17D2 | 0x1039)
}

const OPENING: &str = "([{«„“‘¿¡「『（【《〈［｛";

fn punctuation(c: char) -> bool {
    c.is_ascii_punctuation() && !"$&+#%@=<>*^|~_\\/".contains(c)
        || OPENING.contains(c)
        || "»”’…–—·।॥؟،؛۔։။၊។៕".contains(c)
        || wide_mark(c)
}

pub(crate) fn only_punctuation(s: &str) -> bool {
    !s.is_empty() && s.chars().all(punctuation)
}

/// The pieces of `text` that can each carry a time: words, or single characters
/// in scripts without spaces. Loose punctuation stays with its neighbour.
pub(crate) fn units(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // Text waiting for the word it introduces, such as an opening quote.
    let mut pending = String::new();
    for token in text.split(|c: char| c.is_whitespace() || c == '\u{200B}').filter(|t| !t.is_empty()) {
        if only_punctuation(token) {
            let opens = token.chars().all(|c| OPENING.contains(c));
            match out.last_mut() {
                Some(last) if !opens => {
                    let tight = token.chars().all(wide_mark) || last.chars().last().is_some_and(unspaced);
                    if !tight { last.push(' '); }
                    last.push_str(token);
                }
                // A dash that opens a line of dialogue has no word to lean on yet.
                _ => { pending.push_str(token); if !opens { pending.push(' '); } }
            }
            continue;
        }
        if !token.chars().any(unspaced) {
            out.push(std::mem::take(&mut pending) + token);
            continue;
        }
        let first = out.len();
        let mut hold = std::mem::take(&mut pending);
        for c in token.chars() {
            let joins_previous = out.len() > first && hold.is_empty() && {
                let before = out.last().and_then(|w| w.chars().last()).unwrap_or(' ');
                trailing(c) || leading(before) || (punctuation(c) && !OPENING.contains(c))
                    || (!unspaced(c) && !OPENING.contains(c) && !unspaced(before) && !wide_mark(before))
            };
            if joins_previous {
                out.last_mut().expect("checked above").push(c);
            } else if OPENING.contains(c) {
                hold.push(c);
            } else {
                hold.push(c);
                out.push(std::mem::take(&mut hold));
            }
        }
        if !hold.is_empty() {
            match out.last_mut() { Some(last) => last.push_str(&hold), None => out.push(hold) }
        }
    }
    let rest = pending.trim_end();
    if !rest.is_empty() {
        match out.last_mut() { Some(last) => { last.push(' '); last.push_str(rest) } None => out.push(rest.into()) }
    }
    out
}

pub(crate) fn space_between(before: &str, after: &str) -> bool {
    let tight = |c: Option<char>| c.is_none_or(|c| unspaced(c) || wide_mark(c));
    !tight(before.chars().last()) && !tight(after.chars().next())
}

/// The words as running text, without spaces where the script has none.
pub fn join(words: &[Word]) -> String {
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && space_between(&out, &w.w) { out.push(' '); }
        out.push_str(&w.w);
    }
    out
}

/// How long a word takes to say, relative to others, and the pause its punctuation asks for.
fn weight(unit: &str) -> (f64, f64) {
    let spoken: f64 = unit.chars().map(|c| {
        if trailing(c) || punctuation(c) || c.is_whitespace() { 0.0 } else if c.is_numeric() { 2.5 } else if unspaced(c) { 2.0 } else { 1.0 }
    }).sum();
    let pause = match unit.trim_end_matches(['"', '\'', '”', '’', ')', '」', '』']).chars().last() {
        Some('.' | '!' | '?' | '…' | '。' | '！' | '？' | '।' | '؟') => 4.0,
        Some(',' | ';' | ':' | '،' | '、' | '，' | '–' | '—') => 2.0,
        _ => 0.0,
    };
    (spoken + 1.0, pause)
}

pub(crate) fn spoken_length(unit: &str) -> f64 { weight(unit).0 }

/// Estimates word times inside a stretch where only the start and end are known.
pub(crate) fn spread(units: &[String], start: f64, end: f64) -> Vec<Word> {
    let weights: Vec<(f64, f64)> = units.iter().map(|u| weight(u)).collect();
    let last = weights.len().saturating_sub(1);
    let total: f64 = weights.iter().enumerate().map(|(i, w)| w.0 + if i < last { w.1 } else { 0.0 }).sum();
    let scale = (end - start).max(0.0) / total.max(1.0);
    let mut t = start;
    units.iter().zip(&weights).map(|(unit, (spoken, pause))| {
        let word = Word { t, d: spoken * scale, w: unit.clone() };
        t += (spoken + pause) * scale;
        word
    }).collect()
}

/// Lower case without punctuation, for comparing words.
pub(crate) fn plain(word: &str) -> String {
    let lower: String = word.chars().flat_map(char::to_lowercase).map(|c| if c == '’' { '\'' } else { c }).collect();
    lower.trim_matches(|c: char| punctuation(c) || c.is_whitespace()).into()
}

/// True when the word ends a sentence. Abbreviations and initials do not.
pub(crate) fn ends_sentence(word: &str) -> bool {
    let bare = word.trim_end_matches(['"', '\'', '”', '’', '»', ')', ']', '」', '』', '）']);
    match bare.chars().last() {
        Some('!' | '?' | '…' | '。' | '！' | '？' | '।' | '॥' | '؟' | '۔' | '။' | '។' | '։') => true,
        Some('.') => {
            let stem = bare.trim_end_matches('.').to_lowercase();
            let stem = stem.trim_start_matches(|c: char| !c.is_alphanumeric());
            let initial = stem.chars().count() == 1 && stem.chars().all(char::is_alphabetic) && stem != "i";
            !initial && !stem.contains('.')
                && !matches!(stem, "mr" | "mrs" | "ms" | "dr" | "prof" | "st" | "vs" | "etc" | "jr" | "sr" | "no" | "approx" | "inc" | "ltd")
        }
        _ => false,
    }
}

pub(crate) fn ends_clause(word: &str) -> bool {
    word.trim_end_matches(['"', '\'', '”', '’', '»', ')', '」', '』']).ends_with([',', ';', ':', '،', '؛', '、', '，', '；', '：', '–', '—'])
        || word.ends_with([')', '」', '』', '）'])
}

/// Sorted, finite, non-overlapping times and one unit of text per word.
pub(crate) fn tidy(words: &[Word]) -> Vec<Word> {
    let mut list: Vec<Word> = Vec::with_capacity(words.len());
    for w in words.iter().filter(|w| w.t.is_finite() && !w.w.trim().is_empty()) {
        let (t, d) = (w.t.max(0.0), if w.d.is_finite() { w.d.max(0.0) } else { 0.0 });
        let parts = units(&w.w);
        if parts.len() <= 1 {
            list.push(Word { t, d, w: parts.into_iter().next().unwrap_or_else(|| w.w.trim().into()) });
        } else {
            list.extend(spread(&parts, t, t + d));
        }
    }
    list.sort_by(|a, b| a.t.total_cmp(&b.t));
    for i in 1..list.len() {
        let room = list[i].t - list[i - 1].t;
        if list[i - 1].d > room + 1e-6 { list[i - 1].d = room; }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timed(text: &str) -> Vec<Word> { spread(&units(text), 0.0, 10.0) }

    #[test]
    fn splits_and_joins_every_script() {
        assert_eq!(units("- Hello ,  \"big\" world — yes"), ["- Hello ,", "\"big\"", "world —", "yes"]);
        assert_eq!(units("rock & roll"), ["rock", "&", "roll"]);
        assert_eq!(units("今日は、「晴れ」です。"), ["今", "日", "は、", "「晴", "れ」", "で", "す。"]);
        assert_eq!(units("用 iPhone15 拍"), ["用", "iPhone15", "拍"]);
        assert_eq!(units("เก็บ"), ["เก็", "บ"]);
        for text in ["今日は、「晴れ」です。", "用iPhone拍照。", "สวัสดีครับ", "नमस्ते दुनिया, कैसे हो?", "안녕 세상", "مرحبا بالعالم"] {
            assert_eq!(join(&timed(text)), text);
        }
    }

    #[test]
    fn spread_follows_length_and_pauses() {
        let w = timed("I understand. Go");
        assert!(w[1].d > w[0].d * 3.0);
        assert!(w[2].t > w[1].t + w[1].d, "a pause after the full stop");
        assert!((w[2].t + w[2].d - 10.0).abs() < 1e-9);
    }

    #[test]
    fn sentences_are_not_ended_by_abbreviations() {
        for w in ["done.", "\"done.\"", "why?", "終。"] { assert!(ends_sentence(w), "{w}"); }
        for w in ["Dr.", "e.g.", "J.", "3.5", "and"] { assert!(!ends_sentence(w), "{w}"); }
    }

    #[test]
    fn tidy_repairs_bad_times() {
        let w = |t, d, s: &str| Word { t, d, w: s.into() };
        let out = tidy(&[w(2.0, 1.0, "b"), w(-1.0, 5.0, "a"), w(f64::NAN, 1.0, "x"), w(3.0, f64::INFINITY, "c d")]);
        assert_eq!(out.iter().map(|w| w.w.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "d"]);
        assert!(out.windows(2).all(|p| p[0].t + p[0].d <= p[1].t + 1e-9));
    }
}
