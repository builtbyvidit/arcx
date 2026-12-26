//! Finds ums, false starts and immediate repeats that can be cut from a recording.

use crate::words::{ends_sentence, plain};
use arcx_core::project::Word;

/// Never words in any of the languages we know of.
const ALWAYS: &[&str] = &["uh", "uhh", "uhm", "umm", "ummm", "uhhh", "erm", "ähm", "äh", "öhm", "euh", "えーと", "えっと", "ええと"];
/// Fillers in English, but ordinary words in German or Portuguese.
const ENGLISH: &[&str] = &["um", "er"];
/// Words that are repeated by accident far more often than on purpose. "That that",
/// "had had", "very very" and "no no" are left out because people mean them.
const LITTLE: &[&str] = &[
    "i", "i'm", "i'll", "i've", "a", "an", "the", "and", "but", "or", "if", "of", "to", "for", "with", "at", "by", "from", "as", "we", "we're", "he", "she", "they", "they're", "it's", "there's",
    "my", "your", "our", "his", "their", "this", "when", "because", "what's", "let's",
];

/// Stretches to cut, in order and without overlaps. Deliberately misses doubtful
/// cases: cutting a real word is worse than leaving an "um" in.
pub fn fillers(words: &[Word]) -> Vec<(f64, f64)> {
    let said: Vec<String> = words.iter().map(|w| plain(&w.w)).collect();
    let english = looks_english(&said);
    let mut cut = vec![false; words.len()];
    for i in 0..words.len() {
        let next = said.get(i + 1).map_or("", String::as_str);
        let filler = ALWAYS.contains(&said[i].as_str()) || (english && ENGLISH.contains(&said[i].as_str()));
        cut[i] = filler && words[i].d < 2.0 && !matches!(next, "huh" | "oh");
    }
    // Repeats are looked for among the words that stay, so "I um I think" loses both.
    let kept: Vec<usize> = (0..words.len()).filter(|&i| !cut[i]).collect();
    let mut k = 0;
    while k < kept.len() {
        let n = repeat_length(&kept, k, words, &said);
        for &i in &kept[k..k + n] { cut[i] = true; }
        k += n.max(1);
    }
    ranges(words, &cut)
}

/// How many words starting at `kept[from]` are said again straight after.
fn repeat_length(kept: &[usize], from: usize, words: &[Word], said: &[String]) -> usize {
    let at = &kept[from..];
    let word = |k: usize| said[at[k]].as_str();
    let close = |k: usize| {
        let (a, b) = (&words[at[k]], &words[at[k + 1]]);
        b.t - (a.t + a.d) < 1.0 && !ends_sentence(&a.w)
    };
    // "wh- what": a word broken off and started again.
    if at.len() > 1 && close(0) && words[at[0]].w.trim_end().ends_with(['-', '–', '—']) {
        let stem = word(0);
        if !stem.is_empty() && word(1).starts_with(stem) && (word(1) != stem || LITTLE.contains(&stem)) { return 1; }
    }
    // Longest first: "I think I think" is one repeat of two words.
    for n in (2..=4).rev() {
        if at.len() < 2 * n { continue; }
        let same = (0..n).all(|k| !word(k).is_empty() && word(k) == word(k + n)) && (0..2 * n - 1).all(close);
        // "again and again and again" is rhetoric, not a stumble.
        let chain = (at.len() > 2 * n && word(2 * n) == word(0)) || (from > 0 && said[kept[from - 1]] == word(n - 1));
        if same && !chain && (0..n).any(|k| LITTLE.contains(&word(k))) && word(0) != word(1) { return n; }
    }
    usize::from(at.len() > 1 && close(0) && word(0) == word(1) && LITTLE.contains(&word(0)))
}

fn looks_english(said: &[String]) -> bool {
    let count = |list: &[&str]| said.iter().filter(|w| list.contains(&w.as_str())).count();
    let english = count(&["the", "and", "of", "you", "that", "is", "it", "we", "this", "to", "i", "i'm", "it's", "so", "a", "was"]);
    let other = count(&["der", "die", "das", "und", "ich", "ist", "nicht", "ein", "eine", "wir", "mit", "zu", "que", "não", "uma", "de", "é", "eu", "os", "do", "da", "em", "para", "com"]);
    english > 2 * other
}

fn ranges(words: &[Word], cut: &[bool]) -> Vec<(f64, f64)> {
    const MARGIN: f64 = 0.04;
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        if !cut[i] { i += 1; continue; }
        let from = i;
        while i < words.len() && cut[i] { i += 1; }
        let (first, last) = (&words[from], &words[i - 1]);
        // Reach a little into the silence on each side. With no silence there,
        // stay inside: recognisers are rarely exact and a clipped word is audible.
        let edge = |gap: f64| if gap > 0.02 { MARGIN.min(gap / 2.0) } else { -0.02 };
        let before = if from == 0 { first.t } else { first.t - (words[from - 1].t + words[from - 1].d) };
        let end = last.t + last.d;
        let after = words.get(i).map_or(MARGIN * 2.0, |n| n.t - end);
        let range = ((first.t - edge(before)).max(0.0), end + edge(after));
        if range.1 - range.0 >= 0.08 { out.push(range); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words of 0.3 s with 0.1 s between them.
    fn say(text: &str) -> Vec<Word> {
        text.split(' ').enumerate().map(|(i, w)| Word { t: i as f64 * 0.4, d: 0.3, w: w.into() }).collect()
    }

    /// What is left after the cuts.
    fn left(text: &str) -> String {
        let words = say(text);
        let cuts = fillers(&words);
        let kept: Vec<&str> = words.iter()
            .filter(|w| !cuts.iter().any(|c| c.0 <= w.t + 0.03 && c.1 >= w.t + w.d - 0.03))
            .map(|w| w.w.as_str()).collect();
        kept.join(" ")
    }

    #[test]
    fn cuts_ums_stutters_and_repeats() {
        assert_eq!(left("So, um, I think uh this is it."), "So, I think this is it.");
        assert_eq!(left("I, I, I want the the red one"), "I want the red one");
        assert_eq!(left("I um I think it is"), "I think it is");
        assert_eq!(left("and wh- what is it"), "and what is it");
        assert_eq!(left("I think I think we should go"), "I think we should go");
    }

    #[test]
    fn leaves_deliberate_words_alone() {
        for text in [
            "I know that that is very very good", "no no no it is fine", "again and again and again", "uh huh that is it",
            "He had had it. It was over.", "I did it. I did it.", "New York New York", "it is what it is",
            "Er ist um die Ecke und das ist gut", "é um dia que não acaba", "धीरे धीरे चलो",
        ] {
            assert_eq!(left(text), text);
        }
    }

    #[test]
    fn margins_never_touch_the_neighbours() {
        let w = |t, d, s: &str| Word { t, d, w: s.into() };
        let words = [w(0.0, 0.5, "the"), w(0.5, 0.4, "uh"), w(0.9, 0.5, "end"), w(2.0, 0.3, "uh"), w(3.0, 0.4, "it")];
        let cuts = fillers(&words);
        assert_eq!(cuts.len(), 2);
        assert!(cuts[0].0 > 0.5 && cuts[0].1 < 0.9);
        assert!(cuts[1].0 > 1.4 && cuts[1].0 < 2.0 && cuts[1].1 > 2.3 && cuts[1].1 < 3.0);
        assert!(fillers(&[]).is_empty());
    }
}
