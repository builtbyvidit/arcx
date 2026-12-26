//! Groups timed words into subtitles that are comfortable to read.

use crate::words::{ends_clause, ends_sentence, plain, space_between, tidy, unspaced};
use arcx_core::project::Word;

const LINE: f32 = 42.0;
const SPEED: f64 = 17.0; // characters per second
const LONGEST: f64 = 7.0;
const SHORTEST: f64 = 1.0;

/// One subtitle: whole milliseconds, one or two lines.
#[derive(Debug, PartialEq)]
pub struct Cue {
    pub start: u64,
    pub end: u64,
    pub lines: Vec<String>,
}

/// Chinese, Japanese and Korean characters are twice as wide and say more: about
/// 16 fit on a line, and 9 can be read in a second.
fn wide(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11FF | 0x2E80..=0xD7FF | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF)
}
fn invisible(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x064B..=0x065F | 0x200B..=0x200F | 0xFE00..=0xFE0F)
}
fn width(s: &str) -> f32 { s.chars().map(|c| if invisible(c) { 0.0 } else if wide(c) { 2.6 } else { 1.0 }).sum() }
fn reading(s: &str) -> f64 { s.chars().map(|c| if invisible(c) { 0.0 } else if wide(c) { 1.9 } else { 1.0 }).sum() }

/// How bad it is to break after word `i`: 0 is a full stop, 7 splits "of the | house".
fn break_cost(words: &[Word], i: usize) -> f32 {
    let Some(next) = words.get(i + 1) else { return 0.0 };
    let word = &words[i];
    if ends_sentence(&word.w) { return 0.0; }
    let gap = next.t - (word.t + word.d);
    if gap > 0.6 { return 0.5; }
    if ends_clause(&word.w) { return 1.0; }
    let (this, after) = (plain(&word.w), plain(&next.w));
    const CLINGS: &[&str] = &[
        "a", "an", "the", "of", "to", "in", "on", "at", "for", "with", "from", "by", "my", "your", "his", "her", "its", "our", "their", "this", "these",
        "and", "or", "but", "i", "is", "are", "was", "were", "not", "very", "mr", "mrs", "dr", "i'm", "we", "he", "she", "they",
        "el", "la", "los", "las", "un", "una", "de", "del", "y", "le", "les", "une", "des", "du", "et", "der", "die", "das", "ein", "eine", "und",
    ];
    const OPENS: &[&str] = &["and", "but", "or", "so", "because", "that", "which", "who", "when", "where", "while", "if", "then", "with", "for", "from", "to", "in", "on", "y", "pero", "que", "et", "mais", "und", "aber", "dass"];
    if CLINGS.contains(&this.as_str()) { return 7.0; }
    if OPENS.contains(&after.as_str()) { return 2.5; }
    let edge = (word.w.chars().last(), next.w.chars().next());
    if let (Some(a), Some(b)) = edge {
        if unspaced(a) && unspaced(b) {
            // Japanese particles and endings are in hiragana, so a change back to
            // kanji or katakana usually starts a new phrase.
            let kana = |c: char| (0x3041..=0x309F).contains(&(c as u32));
            return if kana(a) && !kana(b) { 3.0 } else { 5.5 };
        }
    }
    4.0 - (gap as f32 * 3.0).min(1.0)
}

struct Text {
    /// Running totals, so the size of any stretch is a subtraction.
    width: Vec<f32>,
    reading: Vec<f64>,
    space: Vec<bool>,
}

impl Text {
    fn new(words: &[Word]) -> Text {
        let mut t = Text { width: vec![0.0], reading: vec![0.0], space: vec![false] };
        for (i, w) in words.iter().enumerate() {
            let space = i > 0 && space_between(&words[i - 1].w, &w.w);
            let extra = f32::from(u8::from(space));
            t.width.push(t.width[i] + extra + width(&w.w));
            t.reading.push(t.reading[i] + f64::from(extra) + reading(&w.w));
            t.space.push(space);
        }
        t
    }
    /// Words `a..b` on one line, without the space before the first.
    fn width(&self, a: usize, b: usize) -> f32 { self.width[b] - self.width[a] - f32::from(u8::from(self.space[a + 1])) }
    fn reading(&self, a: usize, b: usize) -> f64 { self.reading[b] - self.reading[a] - f64::from(u8::from(self.space[a + 1])) }

    /// Where to start the second line. `Some(b)` means one line is enough.
    fn layout(&self, a: usize, b: usize, breaks: &[f32]) -> Option<(usize, f32)> {
        if self.width(a, b) <= LINE || b - a == 1 { return Some((b, 0.0)); }
        (a + 1..b).filter_map(|k| {
            let (top, bottom) = (self.width(a, k), self.width(k, b));
            let fits = (top <= LINE || k - a == 1) && (bottom <= LINE || b - k == 1);
            fits.then(|| (k, breaks[k - 1] * 0.5 + (top - bottom).abs() * 0.04))
        }).min_by(|x, y| x.1.total_cmp(&y.1))
    }
}

pub fn build(words: &[Word]) -> Vec<Cue> {
    let words = tidy(words);
    let n = words.len();
    if n == 0 { return Vec::new(); }
    let text = Text::new(&words);
    let breaks: Vec<f32> = (0..n).map(|i| break_cost(&words, i)).collect();
    let end = |i: usize| words[i].t + words[i].d;

    // Cheapest way to cut the first `b` words into cues: (cost, start of the last cue, its second line).
    let mut best: Vec<(f32, usize, usize)> = vec![(f32::INFINITY, 0, 0); n + 1];
    best[0].0 = 0.0;
    for a in 0..n {
        let mut inside = 0.0;
        for b in a + 1..=n {
            if b - a > 1 {
                let gap = words[b - 1].t - end(b - 2);
                if gap > 0.6 { inside += 4.0 * (gap as f32).min(5.0) + if gap > 1.5 { 30.0 } else { 0.0 }; }
                if ends_sentence(&words[b - 2].w) { inside += 1.5; }
                if text.width(a, b) > 2.0 * LINE || end(b - 1) - words[a].t > LONGEST { break; }
            }
            let Some((split, line_cost)) = text.layout(a, b, &breaks) else { continue };
            let room = words.get(b).map_or(f64::INFINITY, |w| w.t) - words[a].t;
            let hurry = (text.reading(a, b) / SPEED / room.max(0.05) - 1.0).clamp(0.0, 3.0) as f32;
            let brief = (1.0 - room / SHORTEST).max(0.0) as f32;
            let stub = if b - a == 1 && breaks[b - 1] > 0.5 { 3.0 } else { 0.0 };
            let cost = best[a].0 + 2.0 + breaks[b - 1] + line_cost + inside + 6.0 * hurry + 5.0 * brief + stub;
            if cost < best[b].0 { best[b] = (cost, a, split); }
        }
    }

    let mut cues = Vec::new();
    let mut b = n;
    while b > 0 {
        let (_, a, split) = best[b];
        let mut lines = vec![crate::words::join(&words[a..split])];
        if split < b { lines.push(crate::words::join(&words[split..b])); }
        let wanted = (words[a].t + (text.reading(a, b) / SPEED).max(SHORTEST)).max(end(b - 1));
        let stop = words.get(b).map_or(wanted, |w| wanted.min(w.t));
        cues.push(Cue { start: ms(words[a].t), end: ms(stop), lines });
        b = a;
    }
    cues.reverse();
    // Rounding, or words without a length, must not produce empty or overlapping cues.
    let mut last = 0;
    for c in &mut cues {
        c.start = c.start.max(last);
        c.end = c.end.max(c.start + 1);
        last = c.end;
    }
    cues
}

fn ms(t: f64) -> u64 { (t * 1000.0).round() as u64 }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{spread, units};

    fn talk(text: &str, seconds: f64) -> Vec<Word> { spread(&units(text), 1.0, 1.0 + seconds) }

    fn check(cues: &[Cue]) {
        for c in cues {
            assert!(c.lines.len() <= 2 && c.end > c.start, "{c:?}");
            assert!(c.lines.iter().all(|l| width(l) <= LINE), "{c:?}");
            assert!(c.end - c.start <= 7100, "{c:?}");
        }
        assert!(cues.windows(2).all(|p| p[0].end <= p[1].start));
    }

    #[test]
    fn breaks_at_phrases_and_stays_readable() {
        let text = "The lighthouse was built in 1874, and it guided ships through the narrow channel for almost a century. \
                    Nobody lives there now. Still, every evening at dusk, a volunteer walks up the ninety-one steps to light the lamp by hand.";
        let cues = build(&talk(text, 16.0));
        check(&cues);
        let all: Vec<&str> = cues.iter().flat_map(|c| c.lines.iter().map(String::as_str)).collect();
        assert_eq!(all.join(" "), text.split_whitespace().collect::<Vec<_>>().join(" "));
        for line in &all {
            let last = line.rsplit(' ').next().unwrap();
            assert!(!["the", "a", "of", "to", "and", "in"].contains(&last), "badly broken: {all:?}");
        }
        for c in &cues {
            let chars: f64 = c.lines.iter().map(|l| reading(l)).sum();
            assert!(chars / ((c.end - c.start) as f64 / 1000.0) <= SPEED + 0.5, "{c:?}");
        }
    }

    #[test]
    fn pauses_separate_cues_and_short_ones_linger() {
        let w = |t, d, s: &str| Word { t, d, w: s.into() };
        let cues = build(&[w(0.0, 0.2, "Yes."), w(5.0, 0.3, "Go"), w(5.3, 0.3, "now")]);
        assert_eq!(cues.len(), 2);
        assert_eq!((cues[0].start, cues[0].end), (0, 1000));
        assert_eq!(cues[1].start, 5000);
    }

    #[test]
    fn scripts_without_spaces_fit_too() {
        let ja = "昨日、友達と一緒に新しい映画を見に行きました。とても面白かったので、来週もう一度見るつもりです。";
        let cues = build(&talk(ja, 9.0));
        check(&cues);
        assert!(cues.iter().flat_map(|c| &c.lines).all(|l| l.chars().count() <= 16 && !l.starts_with(['、', '。', 'っ', 'ゃ'])), "{cues:?}");
        assert_eq!(cues.iter().flat_map(|c| c.lines.clone()).collect::<String>(), ja);
        // One long "word", as some recognisers return for Thai.
        let th = Word { t: 0.0, d: 8.0, w: "วันนี้อากาศดีมากเราจึงออกไปเดินเล่นที่สวนสาธารณะใกล้บ้านกับครอบครัวและเพื่อนบ้านทุกคนอย่างมีความสุข".into() };
        check(&build(&[th]));
    }

    #[test]
    fn hopeless_input_still_gives_valid_cues() {
        let w = |t, s: &str| Word { t, d: 0.0, w: s.into() };
        let cues = build(&[w(1.0, "a"), w(1.0, "b"), w(1.0, "c"), w(0.5, &"x".repeat(90))]);
        assert!(cues.windows(2).all(|p| p[0].end <= p[1].start) && cues.iter().all(|c| c.end > c.start));
        assert!(build(&[]).is_empty());
    }

    #[test]
    fn an_hour_of_speech_is_quick() {
        let text = "This is an ordinary sentence with a few words in it, and it goes on. ".repeat(700);
        let words = talk(&text, 3600.0);
        let start = std::time::Instant::now();
        check(&build(&words));
        assert!(start.elapsed().as_secs_f64() < 2.0);
    }
}
