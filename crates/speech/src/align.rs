//! Puts a written script on the timing of what was actually heard.

use crate::words::{plain, spoken_length, spread, tidy, units};
use arcx_core::project::Word;
use std::collections::HashMap;

/// The script word for word, with times taken from `heard`. Words the recogniser
/// got wrong, split or missed are placed between their neighbours. With nothing
/// heard at all, the result is an estimate at an ordinary speaking rate.
pub fn align(script: &str, heard: &[Word]) -> Vec<Word> {
    let script = units(script);
    let heard = tidy(heard);
    if script.is_empty() { return Vec::new(); }
    let left: Vec<Token> = script.iter().map(|w| Token::new(w)).collect();
    let right: Vec<Token> = heard.iter().map(|w| Token::new(&w.w)).collect();
    let mut links = Vec::new();
    link(&left, &right, 0, 0, &mut links);
    place(&script, &heard, &links)
}

struct Token {
    text: String,
    chars: Vec<char>,
    /// Which letters occur, to rule out unrelated words cheaply.
    letters: u64,
}

impl Token {
    fn new(word: &str) -> Token {
        let text = plain(word);
        let chars: Vec<char> = text.chars().collect();
        let letters = chars.iter().fold(0, |m, &c| m | 1 << (c as u32 % 64));
        Token { text, chars, letters }
    }
}

/// Script words `script.0..script.1` were heard as words `heard.0..heard.1`.
type Link = ((usize, usize), (usize, usize));

/// Pins down stretches both sides agree on, then aligns what lies between them.
/// This keeps an hour-long script from needing an enormous table.
fn link(a: &[Token], b: &[Token], a0: usize, b0: usize, out: &mut Vec<Link>) {
    let mut from = (0, 0);
    for (i, j) in anchors(a, b) {
        table(&a[from.0..i], &b[from.1..j], a0 + from.0, b0 + from.1, out);
        from = (i, j);
    }
    table(&a[from.0..], &b[from.1..], a0 + from.0, b0 + from.1, out);
}

/// Three-word runs that occur once in each text, in an order that agrees.
fn anchors(a: &[Token], b: &[Token]) -> Vec<(usize, usize)> {
    fn once(t: &[Token]) -> HashMap<[&str; 3], Option<usize>> {
        let mut seen = HashMap::new();
        for (i, w) in t.windows(3).enumerate() {
            seen.entry([w[0].text.as_str(), &w[1].text, &w[2].text]).and_modify(|e| *e = None).or_insert(Some(i));
        }
        seen
    }
    let other = once(b);
    let mut pairs: Vec<(usize, usize)> = once(a).into_iter().filter_map(|(k, i)| Some((i?, (*other.get(&k)?)?))).collect();
    pairs.sort_unstable();
    // Longest increasing run, so that no anchor crosses another.
    let mut tails: Vec<usize> = Vec::new();
    let mut before = vec![usize::MAX; pairs.len()];
    for (k, p) in pairs.iter().enumerate() {
        let at = tails.partition_point(|&t| pairs[t].1 < p.1);
        if at > 0 { before[k] = tails[at - 1]; }
        if at == tails.len() { tails.push(k) } else { tails[at] = k }
    }
    let mut chain = Vec::new();
    let mut k = tails.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX { chain.push(pairs[k]); k = before[k]; }
    chain.reverse();
    chain
}

const GAP: f32 = 0.7;
/// A little less than leaving both words out, so that a wrong word still takes the place of the right one.
const UNLIKE: f32 = 1.25;

fn difference(a: &Token, b: &Token) -> f32 {
    if a.text == b.text { return 0.0; }
    let (n, m) = (a.chars.len(), b.chars.len());
    let longest = n.max(m);
    if longest == 0 || n.min(m) * 2 < longest { return UNLIKE; }
    if (a.letters & b.letters).count_ones() * 2 < a.letters.count_ones().max(b.letters.count_ones()) { return UNLIKE; }
    let mut row: Vec<usize> = (0..=m).collect();
    for i in 0..n {
        let mut corner = row[0];
        row[0] = i + 1;
        for j in 0..m {
            let change = corner + usize::from(a.chars[i] != b.chars[j]);
            corner = row[j + 1];
            row[j + 1] = change.min(corner + 1).min(row[j] + 1);
        }
    }
    let share = row[m] as f32 / longest as f32;
    if share <= 0.5 { 0.2 + share } else { UNLIKE }
}

/// Least-cost alignment, allowing one word to stand for two ("everyday", "every day").
fn table(a: &[Token], b: &[Token], a0: usize, b0: usize, out: &mut Vec<Link>) {
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 { return; }
    // Unrelated texts have no anchors. Halving both keeps memory bounded.
    if n * m > 9_000_000 {
        let (i, j) = (n / 2, m / 2);
        table(&a[..i], &b[..j], a0, b0, out);
        return table(&a[i..], &b[j..], a0 + i, b0 + j, out);
    }
    let width = m + 1;
    let mut step = vec![0u8; (n + 1) * width];
    let first: Vec<f32> = (0..=m).map(|j| j as f32 * GAP).collect();
    step[1..=m].fill(2);
    let mut rows = [vec![f32::INFINITY; width], first, vec![0.0; width]];
    for i in 1..=n {
        rows[2][0] = i as f32 * GAP;
        step[i * width] = 1;
        for j in 1..=m {
            let (x, y) = (&a[i - 1], &b[j - 1]);
            let unlike = difference(x, y);
            let mut best = (rows[1][j - 1] + unlike, if unlike < UNLIKE { 3 } else { 5 });
            let mut offer = |cost: f32, kind: u8| if cost < best.0 { best = (cost, kind) };
            offer(rows[1][j] + GAP, 1);
            offer(rows[2][j - 1] + GAP, 2);
            if j > 1 && x.text.len() == b[j - 2].text.len() + y.text.len() && x.text.starts_with(&b[j - 2].text) && x.text.ends_with(&y.text) {
                offer(rows[1][j - 2] + 0.1, 4);
            }
            if i > 1 && y.text.len() == a[i - 2].text.len() + x.text.len() && y.text.starts_with(&a[i - 2].text) && y.text.ends_with(&x.text) {
                offer(rows[0][j - 1] + 0.1, 6);
            }
            rows[2][j] = best.0;
            step[i * width + j] = best.1;
        }
        rows.rotate_left(1);
    }
    let start = out.len();
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        // Unlike words (5) leave no link: their place is worked out from the words around them.
        let (di, dj, linked) = match step[i * width + j] { 1 => (1, 0, false), 2 => (0, 1, false), 3 => (1, 1, true), 4 => (1, 2, true), 6 => (2, 1, true), _ => (1, 1, false) };
        if linked { out.push(((a0 + i - di, a0 + i), (b0 + j - dj, b0 + j))); }
        i -= di;
        j -= dj;
    }
    out[start..].reverse();
}

fn place(script: &[String], heard: &[Word], links: &[Link]) -> Vec<Word> {
    let pace = pace(heard);
    let mut out: Vec<Word> = Vec::with_capacity(script.len());
    let (mut i, mut j) = (0, 0);
    let finish = ((script.len(), script.len()), (heard.len(), heard.len()));
    for &((a, a_end), (b, b_end)) in links.iter().chain([&finish]) {
        if a > i && b > j { out.extend(over(&script[i..a], &heard[j..b])); }
        else if a > i { squeeze(&script[i..a], heard.get(b).map(|w| w.t), pace, &mut out); }
        if a_end > a { out.extend(over(&script[a..a_end], &heard[b..b_end])); }
        (i, j) = (a_end, b_end);
    }
    for k in 1..out.len() {
        let end = out[k - 1].t + out[k - 1].d;
        if out[k].t < end { out[k - 1].d = (out[k].t - out[k - 1].t).max(0.0); }
    }
    out
}

/// Seconds per unit of length in this recording.
fn pace(heard: &[Word]) -> f64 {
    let mut each: Vec<f64> = heard.iter().filter(|w| w.d > 0.02).map(|w| w.d / spoken_length(&w.w)).collect();
    if each.is_empty() { return 0.065; }
    each.sort_by(f64::total_cmp);
    each[each.len() / 2].clamp(0.03, 0.15)
}

/// Lays words over a stretch heard differently, keeping the pauses that were heard.
fn over(script: &[String], heard: &[Word]) -> Vec<Word> {
    if script.len() == 1 {
        if heard.len() == 1 { return vec![Word { w: script[0].clone(), ..heard[0].clone() }]; }
        let last = &heard[heard.len() - 1];
        return vec![Word { t: heard[0].t, d: last.t + last.d - heard[0].t, w: script[0].clone() }];
    }
    let size: Vec<f64> = heard.iter().map(|w| spoken_length(&w.w)).collect();
    let total: f64 = size.iter().sum();
    // Position within the spoken text to time. At the seam between two heard words
    // a start belongs to the later one and an end to the earlier.
    let time = |part: f64, is_end: bool| {
        let mut left = part * total;
        for (k, w) in heard.iter().enumerate() {
            let here = if is_end { left <= size[k] + 1e-9 } else { left < size[k] - 1e-9 };
            if here || k + 1 == heard.len() { return w.t + w.d * (left / size[k]).clamp(0.0, 1.0); }
            left -= size[k];
        }
        unreachable!("heard is never empty here")
    };
    let sizes: Vec<f64> = script.iter().map(|w| spoken_length(w)).collect();
    let whole: f64 = sizes.iter().sum();
    let mut at = 0.0;
    script.iter().zip(&sizes).map(|(w, s)| {
        let t = time(at / whole, false);
        at += s;
        Word { t, d: (time(at / whole, true) - t).max(0.0), w: w.clone() }
    }).collect()
}

/// Places words that were not heard at all in the gap where they belong.
fn squeeze(script: &[String], next: Option<f64>, pace: f64, out: &mut Vec<Word>) {
    let need: f64 = script.iter().map(|w| spoken_length(w)).sum::<f64>() * pace;
    let previous = out.last().map(|w| w.t + w.d);
    match (previous, next) {
        (Some(end), None) => out.extend(spread(script, end, end + need)),
        (None, None) => out.extend(spread(script, 0.0, need)),
        (None, Some(next)) => out.extend(spread(script, (next - need).max(0.0), next)),
        (Some(end), Some(next)) if next - end >= need * 0.5 => out.extend(spread(script, end, next.min(end + need))),
        (Some(_), Some(next)) => {
            // No room: the word before was probably timed too long, so share its time.
            let word = out.pop().expect("there is a previous word");
            let group: Vec<String> = std::iter::once(word.w).chain(script.iter().cloned()).collect();
            out.extend(spread(&group, word.t, next.max(word.t)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(list: &[(f64, f64, &str)]) -> Vec<Word> { list.iter().map(|&(t, d, w)| Word { t, d, w: w.into() }).collect() }
    fn find<'a>(words: &'a [Word], w: &str) -> &'a Word { words.iter().find(|x| x.w == w).unwrap_or_else(|| panic!("{w} in {words:?}")) }
    fn valid(words: &[Word], script: &str) {
        assert_eq!(words.iter().map(|w| w.w.as_str()).collect::<Vec<_>>().join(" "), script);
        assert!(words.windows(2).all(|p| p[0].t + p[0].d <= p[1].t + 1e-6), "{words:?}");
        assert!(words.iter().all(|w| w.t >= 0.0 && w.d >= 0.0));
    }

    #[test]
    fn keeps_wording_and_takes_timing() {
        let h = heard(&[(1.0, 0.3, "the"), (1.4, 0.5, "cadre"), (2.0, 0.4, "studio"), (3.0, 0.2, "is"), (3.3, 0.5, "quick")]);
        let out = align("The ArcX studio, is quick!", &h);
        valid(&out, "The ArcX studio, is quick!");
        for (w, h) in out.iter().zip(&h) { assert_eq!((w.t, w.d), (h.t, h.d)); }
    }

    #[test]
    fn handles_split_merged_and_reworded_speech() {
        let h = heard(&[(0.0, 0.3, "every"), (0.3, 0.3, "day"), (1.0, 0.3, "we"), (1.4, 0.8, "bake"), (2.5, 0.4, "twenty"), (3.2, 0.4, "five"), (4.0, 0.7, "doughnuts"), (5.0, 0.5, "cannot")]);
        let out = align("Everyday we bake 25 doughnuts can not", &h);
        valid(&out, "Everyday we bake 25 doughnuts can not");
        assert!((find(&out, "Everyday").d - 0.6).abs() < 1e-9);
        let n = find(&out, "25");
        assert!((n.t - 2.5).abs() < 1e-9 && (n.t + n.d - 3.6).abs() < 1e-9, "{n:?}");
        assert!(find(&out, "not").t > 5.1);
    }

    #[test]
    fn fills_in_words_that_were_missed() {
        let h = heard(&[(2.0, 0.3, "quick"), (2.4, 0.3, "fox"), (4.0, 0.4, "over"), (4.4, 0.4, "dog")]);
        let out = align("The quick fox jumps high over the lazy dog today", &h);
        valid(&out, "The quick fox jumps high over the lazy dog today");
        assert!(find(&out, "The").t < 2.0 && find(&out, "jumps").t > 2.69 && find(&out, "high").t < 4.0);
        assert!(find(&out, "lazy").t > 4.0 && find(&out, "lazy").t < 4.4, "squeezed between over and dog");
        assert_eq!(find(&out, "dog").t, 4.4);
        assert!(find(&out, "today").t >= 4.8);
    }

    #[test]
    fn ignores_extra_speech_and_survives_nothing() {
        let h = heard(&[(0.0, 0.4, "um"), (1.0, 0.3, "hello"), (1.5, 0.3, "uh"), (2.0, 0.3, "world")]);
        let out = align("Hello world", &h);
        assert_eq!((out[0].t, out[1].t), (1.0, 2.0));
        let guess = align("Nothing was heard here.", &[]);
        valid(&guess, "Nothing was heard here.");
        assert!(guess.last().unwrap().t > 0.5);
        assert!(align("  ", &h).is_empty());
        let zh = align("你好,世界", &heard(&[(1.0, 0.4, "你好"), (2.0, 0.4, "世界")]));
        assert_eq!(crate::words::join(&zh), "你好,世界");
        assert_eq!((zh[0].t, zh[2].t), (1.0, 2.0));
    }

    #[test]
    fn long_scripts_stay_in_step() {
        // Numbered so that common phrases repeat but the text as a whole does not.
        let script: Vec<String> = (0..9000).map(|i| if i % 4 == 0 { format!("item{}", i / 4) } else { ["and", "then", "comes"][i % 4 - 1].into() }).collect();
        let h: Vec<Word> = script.iter().enumerate().filter(|(i, _)| i % 11 != 5)
            .map(|(i, w)| Word { t: i as f64 * 0.4, d: 0.3, w: if i % 13 == 7 { "blah".into() } else { w.clone() } }).collect();
        let start = std::time::Instant::now();
        let out = align(&script.join(" "), &h);
        assert!(start.elapsed().as_secs_f64() < 5.0, "{:?}", start.elapsed());
        valid(&out, &script.join(" "));
        for (i, w) in out.iter().enumerate() { assert!((w.t - i as f64 * 0.4).abs() < 1.0, "{i}: {w:?}"); }
    }
}
