//! The events of published calendars for the clock's panel (`cal_view.rs`): `Settings::dock_calendar_url`, one address per line (a
//! Discord request, 2026-12-05: "Rustyfiles calendar sync with Google calendar"; discussion 3124: several feeds in the same panel:
//! personal events, holidays and shared calendars each come as their own address). The text of each feed is fetched on a thread of
//! its own at the start and every half hour, read with `rf_core::ical`, and kept in memory; a copy of the last good text of each feed
//! stays beside the settings (`calendar.ics` for the first, `calendar-<hash>.ics` for the others) so the panel has the events from the
//! start, before the network answers, and without one. One feed that fails leaves the others as they are.
//!
//! The addresses are secrets (Google's is called so: whoever has it reads the calendar). They are never logged, and an error is logged
//! without them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use chrono::{NaiveDateTime, TimeZone as _};
use parking_lot::{Mutex, RwLock};
use rf_core::ical::{self, Event, Occurrence};

/// How often the calendars are fetched again.
const EVERY: Duration = Duration::from_secs(30 * 60);
/// One request's time limit (the whole answer may take three times this, see `http_get_limited`).
const TIMEOUT_MS: u32 = 20_000;
/// The largest calendar taken: years of events of a busy calendar stay well under it.
const MAX_BYTES: usize = 8 * 1024 * 1024;

/// The addresses the events are of, the colour written after each, and each feed's events (the same order).
struct State {
    urls: Vec<String>,
    colours: Vec<Option<u32>>,
    feeds: Vec<Vec<Event>>,
}

/// One day of an event, and the calendars that carry it: their places in the setting, in order (the first address is 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedDay {
    pub feeds: Vec<usize>,
    pub event: Occurrence,
}

static STATE: RwLock<State> = RwLock::new(State { urls: Vec::new(), colours: Vec::new(), feeds: Vec::new() });
/// Bumped at every change of the addresses: fetching threads of an older list stop.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The addresses in the setting: one per line, blank lines and surrounding spaces ignored, in the order written. An address written
/// twice is kept once (its events would be the same).
pub fn parse_urls(text: &str) -> Vec<String> {
    parse_feeds(text).into_iter().map(|(url, _)| url).collect()
}

/// The addresses as [`parse_urls`] gives them, each with the calendar's colour when one is written after it: `https://… #30D158`
/// (issue 3589). An address has no space in it, so what follows one and begins with `#` is never a part of it: a colour that can't be
/// read is left out, and the calendar gets one of ours.
fn parse_feeds(text: &str) -> Vec<(String, Option<u32>)> {
    let mut feeds: Vec<(String, Option<u32>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let (url, colour) = match line.rsplit_once(char::is_whitespace) {
            Some((url, colour)) if colour.starts_with('#') => (url.trim_end(), rf_win::accent::parse_hex(colour)),
            _ => (line, None),
        };
        if !url.is_empty() && !feeds.iter().any(|(u, _)| u == url) {
            feeds.push((url.to_string(), colour));
        }
    }
    feeds
}

/// Whether an address is set (the panel has room for the events then).
pub fn has_feed() -> bool {
    !STATE.read().urls.is_empty()
}

/// Whether there is more than one calendar to tell apart (issue 3589).
pub fn several() -> bool {
    STATE.read().urls.len() > 1
}

/// The colour the user gave each calendar, in the setting's order (`None`: ours to choose).
pub fn colours() -> Vec<Option<u32>> {
    STATE.read().colours.clone()
}

/// The events of `from..=to` (the panel's grid, or one day), at the PC's own time.
pub fn events(from: rf_win::dock::calendar::Date, to: rf_win::dock::calendar::Date) -> Vec<FeedDay> {
    let (Some(from), Some(to)) = (naive(from), naive(to)) else { return Vec::new() };
    let st = STATE.read();
    if st.urls.is_empty() {
        return Vec::new();
    }
    merge(st.feeds.iter().map(|events| ical::occurrences(events, from, to, offset_minutes)).collect())
}

/// The PC's offset from UTC, in minutes, at a time in UTC. Windows reads the zone's rules again for every answer (tens of microseconds)
/// and the panel asks for the same times at every frame, so the answers are kept; for a minute only, as the PC's zone can be changed.
fn offset_minutes(utc: NaiveDateTime) -> i32 {
    static KNOWN: Mutex<Option<(Instant, HashMap<NaiveDateTime, i32>)>> = Mutex::new(None);
    let mut known = KNOWN.lock();
    let _ = known.take_if(|(since, _)| since.elapsed() >= Duration::from_secs(60));
    let (_, answers) = known.get_or_insert_with(|| (Instant::now(), HashMap::new()));
    *answers.entry(utc).or_insert_with(|| chrono::Local.from_utc_datetime(&utc).offset().local_minus_utc() / 60)
}

/// The occurrences of several feeds as one list: in order of day and time, and one both feeds carry (a shared holiday) shown once,
/// with both feeds on it.
fn merge(lists: Vec<Vec<Occurrence>>) -> Vec<FeedDay> {
    let mut out: Vec<FeedDay> = Vec::new();
    let mut seen = std::collections::HashMap::new();
    for (feed, list) in lists.into_iter().enumerate() {
        for o in list {
            let at = *seen.entry((o.day, o.time, o.summary.clone(), o.location.clone())).or_insert(out.len());
            match out.get_mut(at) {
                Some(there) if there.feeds.contains(&feed) => {}
                Some(there) => there.feeds.push(feed),
                None => out.push(FeedDay { feeds: vec![feed], event: o }),
            }
        }
    }
    out.sort_by(|a, b| (a.event.day, a.event.time.is_some(), a.event.time).cmp(&(b.event.day, b.event.time.is_some(), b.event.time)));
    out
}

fn naive(d: rf_win::dock::calendar::Date) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::from_ymd_opt(d.year, u32::from(d.month), u32::from(d.day))
}

/// The addresses from the settings, at the dock's start and at every reload: a changed list takes the cached copies at once (of the
/// addresses that were there before, when still in the same place) and fetches every address again; an empty list clears the events
/// and stops the fetching.
pub fn sync(urls_text: &str) {
    let (urls, colours): (Vec<String>, Vec<Option<u32>>) = parse_feeds(urls_text).into_iter().unzip();
    let mut st = STATE.write();
    // (another colour is no reason to fetch again)
    st.colours = colours;
    if st.urls == urls {
        return;
    }
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let old = std::mem::replace(&mut st.urls, urls.clone());
    st.feeds = urls.iter().enumerate().map(|(i, u)| read_cache(u, i == 0)).collect();
    drop(st);
    // A copy of an address that left the list must not stay on disk.
    for (i, old_url) in old.iter().enumerate() {
        if urls.get(i) != Some(old_url) {
            let _ = cache_path(old_url, i == 0).map(std::fs::remove_file);
        }
    }
    for (i, url) in urls.into_iter().enumerate() {
        let primary = i == 0;
        let _ = std::thread::Builder::new().name("rf-calendar-feed".into()).spawn(move || {
            while GENERATION.load(Ordering::SeqCst) == generation {
                match fetch(&url) {
                    Ok(text) => {
                        let events = ical::parse(&text);
                        log::info!("calendar: {} events read", events.len());
                        let updated = {
                            let mut st = STATE.write();
                            if GENERATION.load(Ordering::SeqCst) == generation {
                                if let Some(slot) = st.feeds.get_mut(i) {
                                    *slot = events;
                                }
                                true
                            } else {
                                false
                            }
                        };
                        if updated {
                            write_cache(&url, primary, &text);
                        }
                    }
                    // (the error says the host at most, never the address)
                    Err(e) => log::warn!("calendar: the published calendar could not be fetched: {e:#}"),
                }
                // a sleep in short steps, so that a new address ends this thread soon
                for _ in 0..(EVERY.as_secs() / 5) {
                    if GENERATION.load(Ordering::SeqCst) != generation {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(5));
                }
            }
        });
    }
}

/// `webcal://` is the same address over https.
fn https_of(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("webcal://").map(|_| &url["webcal://".len()..]) {
        return Some(format!("https://{rest}"));
    }
    lower.starts_with("https://").then(|| url.to_string())
}

fn fetch(url: &str) -> anyhow::Result<String> {
    let Some(https) = https_of(url) else { anyhow::bail!("the address is not an https:// or webcal:// address") };
    rf_win::weather::http_get_limited(&https, TIMEOUT_MS, MAX_BYTES)
}

fn url_hash(url: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    h.finish()
}

/// The cache is kept with a line naming a hash of its address on top, so that another address never shows the old calendar.
fn tag(url: &str) -> String {
    format!("X-RUSTYFILES-FEED:{:016x}", url_hash(url))
}

/// The first feed keeps the cache file's old name, so a copy saved before several addresses still fits; the others get a file of
/// their own named by their address's hash.
fn cache_path(url: &str, primary: bool) -> Option<std::path::PathBuf> {
    let dir = crate::settings::app_dir()?;
    Some(if primary { dir.join("calendar.ics") } else { dir.join(format!("calendar-{:016x}.ics", url_hash(url))) })
}

fn read_cache(url: &str, primary: bool) -> Vec<Event> {
    let Some(text) = cache_path(url, primary).and_then(|p| std::fs::read_to_string(p).ok()) else { return Vec::new() };
    match text.split_once('\n') {
        Some((first, rest)) if first.trim_end() == tag(url) => ical::parse(rest),
        _ => Vec::new(),
    }
}

fn write_cache(url: &str, primary: bool, text: &str) {
    if let Some(p) = cache_path(url, primary) {
        let _ = std::fs::write(p, format!("{}\n{text}", tag(url)));
    }
}

#[cfg(test)]
mod tests {
    use super::{https_of, merge, parse_feeds, parse_urls};
    use chrono::{NaiveDate, NaiveTime};
    use rf_core::ical::Occurrence;

    #[test]
    fn a_webcal_address_is_fetched_over_https_and_nothing_else_is_taken() {
        assert_eq!(https_of("webcal://p01-calendars.icloud.com/x.ics").as_deref(), Some("https://p01-calendars.icloud.com/x.ics"));
        assert_eq!(https_of("WEBCAL://Host/Path.ics").as_deref(), Some("https://Host/Path.ics"), "the path keeps its case");
        assert_eq!(https_of("https://calendar.google.com/calendar/ical/a/private-b/basic.ics").as_deref(), Some("https://calendar.google.com/calendar/ical/a/private-b/basic.ics"));
        assert_eq!(https_of("http://plain.example/x.ics"), None);
        assert_eq!(https_of("file:///C:/x.ics"), None);
    }

    #[test]
    fn the_calendar_setting_holds_one_address_per_line_in_order() {
        assert!(parse_urls("").is_empty());
        assert!(parse_urls(" \n\t\n\r\n").is_empty());
        assert_eq!(parse_urls("https://a.example/a.ics"), ["https://a.example/a.ics"], "one address, as before");
        assert_eq!(
            parse_urls("  https://a.example/a.ics  \n\n https://b.example/b.ics\n\t\r\nhttps://c.example/c.ics\r\n"),
            ["https://a.example/a.ics", "https://b.example/b.ics", "https://c.example/c.ics"]
        );
        assert_eq!(parse_urls("https://a.example/a.ics\nhttps://a.example/a.ics\n"), ["https://a.example/a.ics"], "an address written twice is fetched once");
    }

    #[test]
    fn a_colour_after_an_address_is_the_calendars_own() {
        let feeds = parse_feeds("https://a.example/a.ics\nhttps://b.example/b.ics #30D158\r\nwebcal://c.example/c.ics\t#ff453a \n");
        assert_eq!(
            feeds,
            [("https://a.example/a.ics".to_string(), None), ("https://b.example/b.ics".to_string(), Some(0x30D158)), ("webcal://c.example/c.ics".to_string(), Some(0xFF453A))]
        );
        assert_eq!(parse_feeds("https://a.example/a.ics #green"), [("https://a.example/a.ics".to_string(), None)], "a colour that can't be read does not lose the calendar");
        assert_eq!(parse_feeds("https://a.example/a.ics#30D158"), [("https://a.example/a.ics#30D158".to_string(), None)], "without a space it is part of the address");
        assert_eq!(parse_urls("https://a.example/a.ics #30D158\nhttps://a.example/a.ics"), ["https://a.example/a.ics"], "the same calendar, once");
    }

    fn occ(day: u32, hour: Option<u32>, summary: &str, location: &str) -> Occurrence {
        Occurrence {
            day: NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
            time: hour.map(|h| NaiveTime::from_hms_opt(h, 0, 0).unwrap()),
            summary: summary.to_string(),
            location: location.to_string(),
        }
    }

    #[test]
    fn events_of_several_feeds_are_merged_in_time_order_and_shown_once() {
        let personal = vec![occ(18, Some(12), "Team lunch", ""), occ(16, Some(10), "Dentist appointment", "Clinic")];
        let holidays = vec![occ(16, None, "Winter holiday", ""), occ(16, Some(10), "Dentist appointment", "Clinic")];
        let merged = merge(vec![personal, holidays]);
        assert_eq!(
            merged.iter().map(|d| d.event.summary.as_str()).collect::<Vec<_>>(),
            ["Winter holiday", "Dentist appointment", "Team lunch"],
            "all-day first, then by time, the shared event once"
        );
        assert_eq!(merged.iter().map(|d| d.feeds.clone()).collect::<Vec<_>>(), [vec![1], vec![0, 1], vec![0]], "each knows its calendars (issue 3589)");
        assert!(merge(Vec::new()).is_empty());
        assert_eq!(merge(vec![Vec::new(), vec![occ(16, None, "Winter holiday", "")]]).len(), 1, "an empty feed does not hide the others");
    }
}
