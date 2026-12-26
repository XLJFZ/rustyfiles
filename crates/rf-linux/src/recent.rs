//! The desktop's recent items on Linux: `recently-used.xbel` in the data folder, which GTK's and KDE's programs (and
//! the file chooser) write when a file is opened. Read for Home's "Recent", the way Windows' Recent folder is.

use std::path::{Path, PathBuf};

/// The folder that holds `recently-used.xbel` (`$XDG_DATA_HOME`, else `~/.local/share`): watched for changes.
pub fn dir() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// The recent local items, newest first, each once: (path, when it was last used in ms since 1970).
pub fn items(limit: usize) -> Vec<(PathBuf, i64)> {
    let Some(file) = dir().map(|d| d.join("recently-used.xbel")) else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(file) else { return Vec::new() };
    let mut out = parse(&text);
    out.sort_by(|a, b| b.1.cmp(&a.1));
    let mut seen: Vec<PathBuf> = Vec::new();
    out.retain(|(p, _)| {
        let new = !seen.contains(p);
        if new {
            seen.push(p.clone());
        }
        new
    });
    out.truncate(limit);
    out
}

/// Every `<bookmark>` of an xbel file that names a local file: its path and the latest of its `modified` and `visited`
/// times. Pure; a bookmark it cannot read is left out.
pub(crate) fn parse(text: &str) -> Vec<(PathBuf, i64)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("<bookmark ") {
        rest = &rest[at + "<bookmark ".len()..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        let Some(path) = attr(tag, "href").and_then(|h| file_uri_path(&unescape(h))) else { continue };
        let used = ["modified", "visited", "added"].iter().filter_map(|k| attr(tag, k).and_then(parse_time)).max();
        if let Some(ms) = used {
            out.push((path, ms));
        }
    }
    out
}

/// The value of `name="..."` in a tag's attributes.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let start = from + i;
        let before_ok = start == 0 || tag[..start].ends_with(char::is_whitespace);
        let after = &tag[start + name.len()..];
        if before_ok && let Some(v) = after.strip_prefix("=\"") {
            return v.find('"').map(|e| &v[..e]);
        }
        from = start + name.len();
    }
    None
}

/// The five XML entities and numeric references.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(semi) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let name = &tail[1..semi];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=semi]),
        }
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
    out
}

/// The path of a `file://` URI on this computer (`file:///a%20b`, `file://localhost/a`); other places (sftp, smb, a
/// trash or a recent: URI) have none.
pub(crate) fn file_uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut raw = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            raw.push(b);
            i += 3;
            continue;
        }
        raw.push(bytes[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStringExt as _;
    let path = PathBuf::from(std::ffi::OsString::from_vec(raw));
    Path::new(&path).is_absolute().then_some(path)
}

/// An RFC 3339 time in UTC as xbel writes it ("2025-10-08T12:38:09.638324Z"), in ms since 1970.
fn parse_time(s: &str) -> Option<i64> {
    let s = s.strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut d = date.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let (hms, frac) = time.split_once('.').unwrap_or((time, ""));
    let mut t = hms.splitn(3, ':').map(|p| p.parse::<i64>().ok());
    let (hh, mm, ss) = (t.next()??, t.next()??, t.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let ms: i64 = format!("{:0<3}", frac.chars().take(3).collect::<String>()).parse().ok()?;
    Some(((days_from_civil(y, m, day) * 24 + hh) * 60 + mm) * 60_000 + ss * 1000 + ms)
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_bookmarks_are_read_with_their_latest_time() {
        let text = r#"<?xml version="1.0"?>
<xbel version="1.0">
  <bookmark href="file:///home/u/Documents" added="2025-10-08T12:26:42.635183Z" modified="2025-10-08T12:38:09.638324Z" visited="2025-10-08T12:26:42.635184Z">
  </bookmark>
  <bookmark href="file:///home/u/a%20b%26c/%D1%84.txt" added="1970-01-01T00:00:01Z" modified="1970-01-01T00:00:02.5Z" visited="1970-01-01T00:00:00Z"/>
  <bookmark href="sftp://host/x.txt" added="2025-01-01T00:00:00Z" modified="2025-01-01T00:00:00Z" visited="2025-01-01T00:00:00Z"/>
  <bookmark href="file:///home/u/it&apos;s&amp;more.txt" modified="2000-02-29T23:59:59Z"/>
</xbel>"#;
        let items = parse(text);
        assert_eq!(items.len(), 3, "the sftp one is not a local file");
        assert_eq!(items[0], (PathBuf::from("/home/u/Documents"), 1_759_927_089_638));
        assert_eq!(items[1], (PathBuf::from("/home/u/a b&c/ф.txt"), 2_500));
        assert_eq!(items[2], (PathBuf::from("/home/u/it's&more.txt"), 951_868_799_000));
    }

    #[test]
    fn odd_uris_and_times_are_left_out() {
        assert_eq!(file_uri_path("file://localhost/tmp/x"), Some(PathBuf::from("/tmp/x")));
        assert_eq!(file_uri_path("file://otherhost/tmp/x"), None);
        assert_eq!(file_uri_path("trash:///x"), None);
        assert_eq!(file_uri_path("file:///bad%2"), Some(PathBuf::from("/bad%2")));
        assert_eq!(parse_time("2025-13-01T00:00:00Z"), None);
        assert_eq!(parse_time("2025-01-01T00:00:00+02:00"), None);
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert!(parse(r#"<bookmark href="file:///a" />"#).is_empty(), "no time: not listed");
    }
}
