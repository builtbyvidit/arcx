//! What a licence is called and what it allows.

#[derive(Clone, Debug, PartialEq)]
pub struct Licence {
    pub name: String,
    pub url: String,
    /// The terms are known and allow commercial use.
    pub commercial: bool,
    /// No derivatives: the work may be shared but not edited.
    pub no_derivatives: bool,
    pub share_alike: bool,
}

impl Licence {
    pub fn unknown() -> Licence {
        Licence { name: "Unknown".into(), url: String::new(), commercial: false, no_derivatives: false, share_alike: false }
    }

    pub fn named(name: &str, url: &str, commercial: bool) -> Licence {
        Licence { name: name.into(), url: url.into(), commercial, ..Licence::unknown() }
    }

    fn creative_commons(code: &str, version: &str, place: &str) -> Licence {
        let mut name = format!("CC {}", code.to_uppercase());
        for part in [version, &place.to_uppercase()] {
            if !part.is_empty() { name += " "; name += part; }
        }
        let url = match (version, place) {
            ("", _) => String::new(),
            (v, "") => format!("https://creativecommons.org/licenses/{code}/{v}/"),
            (v, p) => format!("https://creativecommons.org/licenses/{code}/{v}/{p}/"),
        };
        let has = |part: &str| code.split('-').any(|c| c == part);
        Licence { name, url, commercial: !has("nc"), no_derivatives: has("nd"), share_alike: has("sa") }
    }

    /// Reads a licence from the name and address a provider gives. The address
    /// decides when it is a Creative Commons one, since names vary more.
    pub fn read(name: &str, url: &str) -> Licence {
        let url = crate::text::tidy_url(url);
        if let Some(found) = from_url(&url) { return found; }
        let name = crate::text::plain(name);
        match from_name(&name) {
            Some(mut found) => {
                if found.url.is_empty() { found.url = url; }
                found
            }
            // A licence we do not know the terms of keeps its name, and is never called commercial.
            None if !name.is_empty() && !name.eq_ignore_ascii_case("unknown") => Licence::named(&name, &url, false),
            None => Licence { url, ..Licence::unknown() },
        }
    }

    /// A sentence for the person choosing, when the licence limits what they may do.
    pub fn note(&self) -> String {
        let mut notes = Vec::new();
        if self.name == "Unknown" { notes.push("No licence is stated. Ask the author before using it."); }
        else if !self.commercial { notes.push(if self.name.contains("NC") { "Not for commercial use." } else { "Check on its page whether commercial use is allowed." }); }
        if self.no_derivatives { notes.push("No derivatives: it may not be edited, cropped, trimmed or combined with other material."); }
        if self.share_alike { notes.push("Share alike: a work built on it must carry the same licence."); }
        notes.join(" ")
    }
}

const PUBLIC_DOMAIN_MARK: &str = "https://creativecommons.org/publicdomain/mark/1.0/";
const CC0: &str = "https://creativecommons.org/publicdomain/zero/1.0/";
const CC_CODES: &[&str] = &["by-nc-nd", "by-nc-sa", "by-nc", "by-nd", "by-sa", "by"];

fn from_url(url: &str) -> Option<Licence> {
    let lower = url.to_ascii_lowercase();
    let path = lower.strip_prefix("https://")?;
    let path = path.strip_prefix("www.").unwrap_or(path).strip_prefix("creativecommons.org/")?;
    let mut parts = path.split(['/', '?', '#']).filter(|p| !p.is_empty());
    match (parts.next()?, parts.next()?) {
        ("publicdomain", "zero") => Some(Licence::named("CC0", CC0, true)),
        ("publicdomain", "mark") => Some(Licence::named("Public domain", PUBLIC_DOMAIN_MARK, true)),
        ("licenses", "publicdomain") => Some(Licence::named("Public domain", "https://creativecommons.org/licenses/publicdomain/", true)),
        ("licenses", code) => {
            // Version 1.0 wrote these parts in another order.
            let code = match code { "by-nd-nc" => "by-nc-nd", "by-sa-nc" => "by-nc-sa", c => c };
            if !CC_CODES.contains(&code) { return None; }
            let version = parts.next().filter(|v| is_version(v)).unwrap_or("");
            let place = parts.next().filter(|p| (2..=8).contains(&p.len()) && !p.starts_with("deed") && !p.starts_with("legal")
                && p.bytes().all(|b| b.is_ascii_alphabetic())).unwrap_or("");
            Some(Licence::creative_commons(code, version, place))
        }
        _ => None,
    }
}

fn is_version(s: &str) -> bool {
    matches!(s.as_bytes(), [a, b'.', b] if a.is_ascii_digit() && b.is_ascii_digit())
}

fn from_name(name: &str) -> Option<Licence> {
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| c.is_whitespace() || "-_/,()".contains(c)).filter(|w| !w.is_empty()).collect();
    let has = |w: &str| words.contains(&w);
    if has("cc0") || lower.contains("creative commons 0") || lower.contains("creative commons zero") {
        return Some(Licence::named("CC0", CC0, true));
    }
    // "Not public domain" and the like must not pass.
    if !has("not") && (lower.starts_with("public domain") || matches!(lower.as_str(), "pd" | "pdm")) {
        return Some(Licence::named("Public domain", "", true));
    }
    // Several licences on offer: too easy to misread, so it is left as named.
    if has("or") || has("and") { return None; }
    let version = words.iter().copied().find(|w| is_version(w)).unwrap_or("");
    if matches!(words.first(), Some(&"cc")) || matches!(words.first(), Some(&"by")) {
        let parts: Vec<&str> = words.iter().copied().filter(|w| *w != "cc").take_while(|w| matches!(*w, "by" | "nc" | "nd" | "sa")).collect();
        let code = parts.join("-");
        if !CC_CODES.contains(&code.as_str()) { return None; }
        let place = words.last().copied().filter(|w| !version.is_empty() && *w != version && w.len() <= 4 && w.bytes().all(|b| b.is_ascii_alphabetic()))
            .unwrap_or("");
        return Some(Licence::creative_commons(&code, version, place));
    }
    // On its own, "Attribution" is a different licence on Wikimedia Commons.
    let long = lower.strip_prefix("creative commons")?.trim();
    if long.starts_with("attribution") {
        let mut code = String::from("by");
        if lower.contains("noncommercial") || lower.contains("non commercial") || lower.contains("non-commercial") { code += "-nc"; }
        if lower.contains("noderiv") || lower.contains("no deriv") { code += "-nd"; }
        if lower.contains("share") { code += "-sa"; }
        if CC_CODES.contains(&code.as_str()) { return Some(Licence::creative_commons(&code, version, "")); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalised() {
        for (name, url, want) in [
            ("CC BY-SA 4.0", "https://creativecommons.org/licenses/by-sa/4.0", "CC BY-SA 4.0"),
            ("", "http://creativecommons.org/licenses/by-sa/3.0/de/", "CC BY-SA 3.0 DE"),
            ("", "https://creativecommons.org/licenses/by/4.0/deed.en", "CC BY 4.0"),
            ("cc-by-nc-4.0", "", "CC BY-NC 4.0"),
            ("CC BY-SA 3.0 de", "", "CC BY-SA 3.0 DE"),
            ("Creative Commons 0", "", "CC0"),
            ("Creative Commons Attribution NonCommercial", "", "CC BY-NC"),
            ("Attribution", "", "Attribution"),
            ("", "https://creativecommons.org/publicdomain/mark/1.0/", "Public domain"),
            ("Public domain", "", "Public domain"),
            ("GFDL", "", "GFDL"),
            ("", "", "Unknown"),
        ] {
            assert_eq!(Licence::read(name, url).name, want, "{name} {url}");
        }
    }

    #[test]
    fn limits_are_recognised() {
        assert!(Licence::read("CC BY 4.0", "").commercial);
        assert!(!Licence::read("CC BY-NC 4.0", "").commercial);
        assert!(!Licence::read("", "https://creativecommons.org/licenses/by-nd-nc/1.0/").commercial);
        let nd = Licence::read("", "https://creativecommons.org/licenses/by-nd/4.0/");
        assert!(nd.commercial && nd.no_derivatives && nd.note().contains("No derivatives"));
        for (name, url) in [("", ""), ("Not public domain", ""), ("Some licence", ""), ("CC BY 4.0 or CC BY-NC 4.0", ""), ("", "https://evil.test/licenses/by/4.0/")] {
            assert!(!Licence::read(name, url).commercial, "{name} {url}");
        }
    }
}
