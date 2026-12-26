//! Cleaning up text that comes from strangers.

/// Percent-encodes everything except unreserved characters.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { out.push(b as char) } else { out += &format!("%{b:02X}"); }
    }
    out
}

/// Encodes each part of a path but keeps its slashes.
pub fn encode_path(s: &str) -> String {
    s.split('/').map(encode).collect::<Vec<_>>().join("/")
}

/// Makes an address from an API usable: https, and nothing left unescaped.
pub fn tidy_url(url: &str) -> String {
    let url = url.trim();
    let url = if let Some(rest) = url.strip_prefix("//") { format!("https://{rest}") }
        else if let Some(rest) = url.strip_prefix("http://") { format!("https://{rest}") }
        else { url.to_string() };
    if !url.starts_with("https://") { return String::new(); }
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        if c.is_ascii_graphic() && !"\"<>\\^`{|}".contains(c) { out.push(c) } else { out += &encode(&c.to_string()); }
    }
    out
}

/// Plain text from a snippet of HTML, on one line and of a sensible length.
pub fn plain(html: &str) -> String {
    // Some providers escape their markup twice, so tags are removed again after decoding.
    let text = strip_tags(&decode_entities(&strip_tags(html)));
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    let line = words.join(" ");
    if line.chars().count() <= 200 { return line; }
    let short: String = line.chars().take(199).collect();
    format!("{}\u{2026}", short.trim_end())
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('<') {
        out += &rest[..at];
        let tag = &rest[at + 1..];
        let is_tag = tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        if !is_tag {
            out.push('<');
            rest = tag;
            continue;
        }
        // The contents of these are code, not text.
        let lower = tag.get(..6).unwrap_or("").to_ascii_lowercase();
        let close = ["style", "script"].iter().find(|n| lower.starts_with(**n)).and_then(|n| tag.to_ascii_lowercase().find(&format!("</{n}")));
        let from = close.unwrap_or(0);
        out.push_str(if is_block(tag) { " " } else { "" });
        match tag[from..].find('>') {
            Some(end) => rest = &tag[from + end + 1..],
            None => return out,
        }
    }
    out + rest
}

fn is_block(tag: &str) -> bool {
    let name: String = tag.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    matches!(name.as_str(), "br" | "p" | "div" | "li" | "ul" | "ol" | "td" | "tr" | "th" | "table" | "hr" | "dd" | "dt")
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out += &rest[..at];
        rest = &rest[at..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i);
        let decoded = end.and_then(|e| entity(&rest[1..e]).map(|c| (e, c)));
        match decoded {
            Some((e, c)) => { out.push(c); rest = &rest[e + 1..]; }
            None => { out.push('&'); rest = &rest[1..]; }
        }
    }
    out + rest
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let code = match n.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ',
        "ndash" => '\u{2013}', "mdash" => '\u{2014}', "hellip" => '\u{2026}', "copy" => '\u{a9}',
        "lsquo" => '\u{2018}', "rsquo" => '\u{2019}', "ldquo" => '\u{201c}', "rdquo" => '\u{201d}',
        _ => return None,
    })
}

/// A file name made from a title: letters, digits and single dashes only, so it
/// can neither leave the folder nor hit a name Windows reserves.
pub fn file_stem(title: &str, fallback: &str) -> String {
    let clean = |s: &str| {
        let mut out = String::new();
        for c in s.chars().flat_map(char::to_lowercase) {
            if c.is_alphanumeric() { out.push(c) } else if !out.is_empty() && !out.ends_with('-') { out.push('-') }
            if out.chars().count() >= 60 { break; }
        }
        out.trim_matches('-').to_string()
    };
    let mut stem = clean(title);
    if stem.is_empty() { stem = clean(fallback); }
    if stem.is_empty() { stem = "file".into(); }
    if is_reserved(&stem) { stem = format!("media-{stem}"); }
    stem
}

fn is_reserved(stem: &str) -> bool {
    if ["con", "prn", "aux", "nul"].contains(&stem) { return true; }
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    port.is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| "0123456789\u{b9}\u{b2}\u{b3}".contains(c)))
}

/// A folder for test files, on the drive with room for them.
#[cfg(test)]
pub fn test_dir(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/stock").join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_plain_text() {
        assert_eq!(plain("<a rel=\"x\" href=\"https://e.org\">Taro Taylor</a>  edit by <b>R &amp; B</b>"), "Taro Taylor edit by R & B");
        assert_eq!(plain("a<br>b<style>p{x:1}</style>\n\tc"), "a b c");
        assert_eq!(plain("&lt;script&gt;alert(1)&lt;/script&gt;Tom&#39;s &#x41;"), "Tom's A");
        assert_eq!(plain("1 < 2 & 3 &bogus; <unclosed"), "1 < 2 & 3 &bogus;");
        assert!(plain(&"\u{e9}".repeat(900)).chars().count() <= 200);
    }

    #[test]
    fn addresses_are_made_safe() {
        assert_eq!(tidy_url("http://a.org/x y/\u{e9}%20z"), "https://a.org/x%20y/%C3%A9%20z");
        assert_eq!(tidy_url("//a.org/x"), "https://a.org/x");
        assert_eq!(tidy_url("javascript:alert(1)"), "");
        assert_eq!(encode_path("a b/c#d"), "a%20b/c%23d");
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_stem("../../Windows/System32", "x"), "windows-system32");
        assert_eq!(file_stem("Volc\u{e1}n: \"de\" Fuego?.jpg", "x"), "volc\u{e1}n-de-fuego-jpg");
        for name in ["CON", "nul", "Com1", "LPT9", "aux.", "com\u{b9}"] {
            assert!(file_stem(name, "x").starts_with("media-"), "{name}");
        }
        assert_eq!(file_stem("***", "pexels-12"), "pexels-12");
        assert_eq!(file_stem("", "/"), "file");
        assert!(file_stem(&"long name ".repeat(50), "x").chars().count() <= 60);
    }
}
