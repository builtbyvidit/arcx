//! HTTPS through the system `curl`.
//!
//! Every setting, including the address and any key, is written to curl's stdin
//! as a config file, so nothing private appears in the process list and no text
//! can be mistaken for an option.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

pub const USER_AGENT: &str = "ArcX/0.1";
/// Search answers are a few hundred kilobytes; anything far larger is a fault.
const MAX_ANSWER: u64 = 8 << 20;
const MAX_REDIRECTS: usize = 5;

/// One quoted line of a curl config file. Control characters could start a new
/// setting, so they are refused rather than escaped.
fn setting(name: &str, value: &str) -> Result<String, String> {
    if value.chars().any(char::is_control) {
        return Err("The address or key contains characters that are not allowed.".into());
    }
    Ok(format!("{name} = \"{}\"\n", value.replace('\\', "\\\\").replace('"', "\\\"")))
}

fn curl(config: &str) -> Result<Child, String> {
    let mut command = Command::new("curl");
    command.args(["-q", "-K", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| {
        format!("Could not start curl ({e}). It is part of Windows 10 and later; on other systems, install it.")
    })?;
    let sent = child.stdin.take().map(|mut pipe| pipe.write_all(config.as_bytes()));
    if !matches!(sent, Some(Ok(()))) {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Could not pass the request to curl. Try again.".into());
    }
    Ok(child)
}

/// What curl said when it finished: the HTTP status, where a redirect points,
/// and its own error text.
struct Outcome {
    status: u16,
    redirect: String,
    problem: String,
}

const STATUS_MARK: &str = "arcx-status ";

fn finish(mut child: Child) -> Result<Outcome, String> {
    let mut err = String::new();
    if let Some(pipe) = child.stderr.take() {
        let _ = pipe.take(64 << 10).read_to_string(&mut err);
    }
    child.wait().map_err(|e| format!("curl did not finish: {e}"))?;
    Ok(outcome(&err))
}

fn outcome(stderr: &str) -> Outcome {
    let mut out = Outcome { status: 0, redirect: String::new(), problem: String::new() };
    for line in stderr.lines() {
        if let Some(rest) = line.strip_prefix(STATUS_MARK) {
            let (status, redirect) = rest.split_once(' ').unwrap_or((rest, ""));
            out.status = status.parse().unwrap_or(0);
            out.redirect = redirect.trim().to_string();
        } else if out.problem.is_empty() {
            out.problem = line.trim().to_string();
        }
    }
    out
}

fn base_config(url: &str, max_time: f64) -> Result<String, String> {
    let mut c = String::from("silent\nshow-error\nfail\ngloboff\n");
    c += &setting("url", url)?;
    c += &setting("user-agent", USER_AGENT)?;
    c += &setting("proto", "=https")?;
    c += "write-out = \"%{stderr}\\narcx-status %{http_code} %{redirect_url}\\n\"\n";
    c += &format!("max-time = {max_time:.2}\n");
    Ok(c)
}

/// Asks one of the known providers and returns the answer as text. Redirects are
/// not followed, so a key can never travel to another host.
pub fn ask(url: &str, headers: &[String], deadline: Instant) -> Result<String, String> {
    let left = deadline.saturating_duration_since(Instant::now()).as_secs_f64();
    if left < 0.2 { return Err("did not answer in time".into()); }
    let mut config = base_config(url, left)?;
    config += "compressed\n";
    for h in headers { config += &setting("header", h)?; }
    let mut child = curl(&config)?;
    let mut body = Vec::new();
    if let Some(pipe) = child.stdout.take() {
        let read = pipe.take(MAX_ANSWER + 1).read_to_end(&mut body);
        if read.is_err() || body.len() as u64 > MAX_ANSWER {
            let _ = child.kill();
            let _ = child.wait();
            return Err("sent an answer that is too large or was cut off".into());
        }
    }
    let end = finish(child)?;
    match end.status {
        200..=299 => Ok(String::from_utf8_lossy(&body).into_owned()),
        401 | 403 => Err("refused the request; check that the key is right and still active".into()),
        429 => Err("says too many requests were made; wait and try again".into()),
        500..=599 => Err(format!("has a fault at the moment (HTTP {})", end.status)),
        0 if Instant::now() >= deadline || end.problem.contains("timed out") => Err("did not answer in time".into()),
        0 => Err("could not be reached; check the internet connection".into()),
        s => Err(format!("answered with HTTP {s}")),
    }
}

/// Splits an address into its host after checking that it is plain public HTTPS.
pub fn https_host(url: &str) -> Result<String, String> {
    let bad = |why: &str| Err(format!("This file's address cannot be used: {why}."));
    let Some(scheme) = url.get(..8) else { return bad("it is not an https address") };
    if !scheme.eq_ignore_ascii_case("https://") { return bad("it is not an https address"); }
    if url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') { return bad("it contains spaces or backslashes"); }
    let rest = &url[8..];
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.contains('@') { return bad("it contains a user name"); }
    let host = authority.strip_suffix(":443").unwrap_or(authority).to_ascii_lowercase();
    if host.contains(':') || host.contains('[') { return bad("it uses an unusual port or a bare network address"); }
    let named = host.contains('.') && host.len() <= 253 && !host.starts_with(['.', '-'])
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !named { return bad("the host name is not valid"); }
    Ok(host)
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => public_v6(v6),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0 || a == 10 || a == 127 || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let embedded = |hi: u16, lo: u16| public_v4(Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo)));
    if let Some(v4) = ip.to_ipv4_mapped() { return public_v4(v4); }
    // NAT64, used by some mobile networks to reach IPv4 hosts.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] { return embedded(s[6], s[7]); }
    if s[0] == 0x2002 { return embedded(s[1], s[2]); }
    // Only 2000::/3 is public; within it, 2001::/23 is special-purpose and 2001:db8::/32 is for examples.
    s[0] & 0xe000 == 0x2000 && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8))
}

/// Resolves a host once and refuses it if any address is private. curl is then
/// pinned to these addresses, so a second lookup cannot give a different answer.
fn public_addresses(host: &str) -> Result<Vec<IpAddr>, String> {
    let found: Vec<IpAddr> = (host, 443).to_socket_addrs()
        .map_err(|_| format!("Could not find {host}. Check the internet connection."))?
        .map(|a| a.ip()).collect();
    if found.is_empty() { return Err(format!("Could not find {host}. Check the internet connection.")); }
    if !found.iter().all(|ip| is_public(*ip)) {
        return Err(format!("{host} points to a private network address, so the download was stopped."));
    }
    Ok(found)
}

/// Streams a public file to `out`, following redirects one at a time so each
/// host is checked. Returns the number of bytes.
pub fn download(url: &str, limit: u64, out: &mut std::fs::File) -> Result<u64, String> {
    use std::io::{Seek, SeekFrom};
    let mut url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let host = https_host(&url)?;
        let pinned: Vec<String> = public_addresses(&host)?.iter().map(|ip| match ip {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        }).collect();
        let mut config = base_config(&url, 3600.0)?;
        config += &setting("resolve", &format!("{host}:443:{}", pinned.join(",")))?;
        // A stalled transfer is given up; a slow but steady one is not.
        config += "connect-timeout = 15\nspeed-limit = 500\nspeed-time = 30\n";
        config += &format!("max-filesize = {limit}\n");

        let restart = |e: std::io::Error| format!("Could not write the download: {e}. Check the free disk space.");
        out.set_len(0).map_err(restart)?;
        out.seek(SeekFrom::Start(0)).map_err(restart)?;
        let mut child = curl(&config)?;
        let copied = match child.stdout.take() {
            Some(pipe) => std::io::copy(&mut pipe.take(limit + 1), out),
            None => Ok(0),
        };
        let too_big = || format!("The file is larger than {} MB, so it was not downloaded. Pick a smaller one.", limit >> 20);
        let bytes = match copied {
            Ok(n) if n <= limit => n,
            other => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(other.map_or_else(restart, |_| too_big()));
            }
        };
        let end = finish(child)?;
        match end.status {
            200..=299 if end.problem.is_empty() => return Ok(bytes),
            300..=399 if !end.redirect.is_empty() => url = end.redirect,
            _ if end.problem.contains("(63)") => return Err(too_big()),
            0 => return Err(format!("Could not reach {host}. Check the internet connection and try again.")),
            200..=299 => return Err(format!("The download from {host} stopped early ({}). Try again.", end.problem.trim_start_matches("curl: "))),
            429 => return Err(format!("{host} says too many requests were made. Wait a while and try again.")),
            s => return Err(format!("{host} did not provide the file (HTTP {s}). Open its page, or pick another result.")),
        }
    }
    Err("The file's address redirects too many times. Pick another result.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_https_hosts_are_accepted() {
        assert_eq!(https_host("https://Upload.Wikimedia.org:443/a/b.jpg").unwrap(), "upload.wikimedia.org");
        for url in [
            "http://example.com/a", "file:///c:/x", "https://", "https://localhost/a", "https://user@example.com/",
            "https://example.com:8080/", "https://[::1]/", "https://exa mple.com/", "https://example.com\\@evil.test/", "é", "https://-x.com/",
        ] {
            assert!(https_host(url).is_err(), "{url}");
        }
    }

    #[test]
    fn private_addresses_are_refused() {
        for ip in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.9.9", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0",
            "224.0.0.1", "255.255.255.255", "::1", "::", "fe80::1", "fd00::1", "ff02::1", "::ffff:127.0.0.1", "64:ff9b::a00:1",
            "2002:7f00:1::", "2001:db8::1", "2001::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "172.32.0.1", "100.128.0.1", "2606:4700::1111", "::ffff:8.8.8.8", "64:ff9b::808:808"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn a_name_that_resolves_to_this_machine_is_refused() {
        // Numeric forms that some resolvers read as 127.0.0.1.
        let mut f = scratch();
        for url in ["https://127.0.0.1/x", "https://127.1/x", "https://192.168.0.1/x"] {
            let e = download(url, 1000, &mut f.1).unwrap_err();
            assert!(e.contains("private") || e.contains("Could not find"), "{url}: {e}");
        }
        drop(f.1);
        std::fs::remove_dir_all(f.0.parent().unwrap()).unwrap();
    }

    fn scratch() -> (std::path::PathBuf, std::fs::File) {
        let path = crate::text::test_dir("net").join("x");
        let file = std::fs::File::create(&path).unwrap();
        (path, file)
    }

    #[test]
    fn settings_cannot_be_injected() {
        assert_eq!(setting("url", r#"a"b\c"#).unwrap(), "url = \"a\\\"b\\\\c\"\n");
        assert!(setting("url", "a\nproxy = x").is_err());
    }

    #[test]
    fn reads_the_status_line() {
        let o = outcome("curl: (22) The requested URL returned error: 404\n\narcx-status 404 \n");
        assert_eq!((o.status, o.redirect.as_str()), (404, ""));
        let o = outcome("\narcx-status 302 https://example.com/x\n");
        assert_eq!((o.status, o.redirect.as_str(), o.problem.as_str()), (302, "https://example.com/x", ""));
    }
}
