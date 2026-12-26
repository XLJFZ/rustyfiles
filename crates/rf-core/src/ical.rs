//! Reading a published calendar (iCalendar, RFC 5545: the "secret address in iCal format" of Google Calendar, Outlook's and Apple's
//! published links) for the Dock's calendar: what happens on which day (a Discord request, 2026-12-05: "Rustyfiles calendar sync with
//! Google calendar", read-only, no sign-in). Pure: the text in, the events and their days out; fetching is the caller's.
//!
//! What is read: VEVENTs with SUMMARY, LOCATION, DTSTART / DTEND (or DURATION in whole days), all-day or timed; RRULE with FREQ
//! DAILY / WEEKLY / MONTHLY / YEARLY, INTERVAL, COUNT, UNTIL, WKST, BYDAY ("the second Monday" and "the last Friday" too), BYMONTHDAY,
//! BYMONTH and BYSETPOS; EXDATE; a RECURRENCE-ID that moves or changes one occurrence; STATUS:CANCELLED. Not read (yet): time zones by
//! name (a TZID time is taken as the PC's own local time, which is right for most people's own calendars), BYYEARDAY, BYWEEKNO.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

/// When an event starts (or ends).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// A whole day (`VALUE=DATE`).
    Day(NaiveDate),
    /// A time of the PC's own clock (a floating time, or one with a TZID: see the module's notes).
    Local(NaiveDateTime),
    /// A UTC time (`...Z`).
    Utc(NaiveDateTime),
}

impl When {
    /// The local date and time, with `offset_minutes` the PC's offset from UTC; `None` for the time of a whole day.
    fn local(self, offset_minutes: i32) -> (NaiveDate, Option<NaiveTime>) {
        match self {
            When::Day(d) => (d, None),
            When::Local(t) => (t.date(), Some(t.time())),
            When::Utc(t) => {
                let l = t + Duration::minutes(i64::from(offset_minutes));
                (l.date(), Some(l.time()))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    /// The last day an occurrence may fall on (UNTIL, read as a whole day on the PC's own date).
    pub until: Option<When>,
    /// BYDAY: the days of the week, each with its place in the month (or in the year, for a yearly rule with no month): 2 is the
    /// second, -1 the last, 0 every one. Empty: the start's own.
    pub by_day: Vec<(i32, Weekday)>,
    /// BYMONTHDAY: the days of the month, a negative one counted from its end (-1: the last day). Empty: the start's own.
    pub by_month_day: Vec<i32>,
    /// BYMONTH, 1 to 12. Empty: the start's own month in a yearly rule, every month in the others.
    pub by_month: Vec<u32>,
    /// BYSETPOS: which of a period's days are kept, the way BYMONTHDAY counts. Empty: all of them.
    pub by_set_pos: Vec<i32>,
    /// WKST: the day a week begins on, which decides the weeks an "every other week" leaves out.
    pub week_start: Weekday,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub uid: String,
    pub summary: String,
    pub location: String,
    pub start: When,
    /// For a whole-day event: the day after its last (as DTEND says it); `None`: one day, or a timed event's own day.
    pub end_day: Option<NaiveDate>,
    pub rule: Option<Rule>,
    /// Occurrences left out (EXDATE, and the ones a RECURRENCE-ID moved away).
    pub except: Vec<When>,
}

/// One day of an event in a range ([`occurrences`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub day: NaiveDate,
    /// The local start time; `None` for a whole-day event.
    pub time: Option<NaiveTime>,
    pub summary: String,
    pub location: String,
}

/// The longest stretch a whole-day event is shown over (a broken DTEND must not fill years).
const MAX_SPAN_DAYS: i64 = 366;
/// The most steps a rule is followed for (a daily rule from 1990 still reaches today; a broken rule cannot run for ever).
const MAX_STEPS: u32 = 50_000;

/// The events of an iCalendar text. Lines that can't be read are skipped; an event without a start is left out.
pub fn parse(text: &str) -> Vec<Event> {
    let mut events = Vec::new();
    let mut moved: Vec<(String, When)> = Vec::new();
    let mut cur: Option<Draft> = None;
    // the part of an event being passed over, by name: a reminder (VALARM) has a SUMMARY, a UID and a DURATION of its own, which
    // took the event's place (a reminder by mail named its event "Alarm notification")
    let mut inner: Option<String> = None;
    for line in unfold(text) {
        let Some((name, params, value)) = split_property(&line) else { continue };
        match (name.as_str(), &mut cur) {
            ("BEGIN", None) if value.eq_ignore_ascii_case("VEVENT") => cur = Some(Draft::default()),
            ("END", Some(_)) if value.eq_ignore_ascii_case("VEVENT") => {
                let d = cur.take().unwrap_or_default();
                inner = None;
                if d.cancelled {
                    // a cancelled occurrence of a series: that day goes
                    if let Some(day) = d.recurrence_id {
                        moved.push((d.uid.clone(), day));
                    }
                    continue;
                }
                if let Some(day) = d.recurrence_id {
                    moved.push((d.uid.clone(), day));
                }
                if let Some(start) = d.start {
                    events.push(Event {
                        uid: d.uid,
                        summary: d.summary,
                        location: d.location,
                        start,
                        end_day: d.end_day,
                        // (an override is one occurrence, never a series of its own)
                        rule: if d.recurrence_id.is_some() { None } else { d.rule },
                        except: d.except,
                    });
                }
            }
            ("END", Some(_)) if inner.as_ref().is_some_and(|part| value.eq_ignore_ascii_case(part)) => inner = None,
            (_, Some(_)) if inner.is_some() => {}
            ("BEGIN", Some(_)) if !value.eq_ignore_ascii_case("VEVENT") => inner = Some(value),
            (_, Some(d)) => d.take(&name, &params, &value),
            _ => {}
        }
    }
    // the occurrences a RECURRENCE-ID replaced (or cancelled) leave their series
    for e in events.iter_mut().filter(|e| e.rule.is_some()) {
        for (uid, day) in &moved {
            if *uid == e.uid && !e.except.contains(day) {
                e.except.push(*day);
            }
        }
    }
    events
}

#[derive(Default)]
struct Draft {
    uid: String,
    summary: String,
    location: String,
    start: Option<When>,
    end_day: Option<NaiveDate>,
    duration_days: Option<i64>,
    rule: Option<Rule>,
    except: Vec<When>,
    recurrence_id: Option<When>,
    cancelled: bool,
}

impl Draft {
    fn take(&mut self, name: &str, params: &str, value: &str) {
        match name {
            "UID" => self.uid = value.to_string(),
            "SUMMARY" => self.summary = unescape(value),
            "LOCATION" => self.location = unescape(value),
            "STATUS" => self.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            "DTSTART" => {
                self.start = when(params, value);
                self.apply_duration();
            }
            "DTEND" => {
                if let Some(When::Day(d)) = when(params, value) {
                    self.end_day = Some(d);
                }
            }
            "DURATION" => {
                self.duration_days = whole_days(value);
                self.apply_duration();
            }
            "RRULE" => self.rule = rule(value),
            "EXDATE" => {
                for part in value.split(',') {
                    if let Some(w) = when(params, part) {
                        self.except.push(w);
                    }
                }
            }
            "RECURRENCE-ID" => self.recurrence_id = when(params, value),
            _ => {}
        }
    }

    fn apply_duration(&mut self) {
        if let (Some(When::Day(d)), Some(n)) = (self.start, self.duration_days) {
            // a duration too big to name a day with is a broken feed's: the event keeps its own day
            self.end_day = Duration::try_days(n).and_then(|n| d.checked_add_signed(n));
        }
    }
}

/// The days in `from..=to` that the events fall on, in order of day and then time (whole-day events first). `offset_minutes`: the
/// PC's offset from UTC, for the times written in UTC.
pub fn occurrences(events: &[Event], from: NaiveDate, to: NaiveDate, offset_minutes: i32) -> Vec<Occurrence> {
    let mut out = Vec::new();
    for e in events {
        let (first_day, time) = e.start.local(offset_minutes);
        // how many days one occurrence covers (a whole-day event over several days)
        let span = match (e.start, e.end_day) {
            (When::Day(s), Some(end)) => (end - s).num_days().clamp(1, MAX_SPAN_DAYS),
            _ => 1,
        };
        let mut push = |start: NaiveDate| {
            for k in 0..span {
                let day = start + Duration::days(k);
                if day >= from && day <= to {
                    out.push(Occurrence { day, time, summary: e.summary.clone(), location: e.location.clone() });
                }
            }
        };
        match &e.rule {
            None => push(first_day),
            Some(r) => {
                // (a limit written in UTC is on the PC's own day, as the occurrences are: its UTC date can be the next one)
                let except: Vec<NaiveDate> = e.except.iter().map(|w| w.local(offset_minutes).0).collect();
                let until = r.until.map(|u| u.local(offset_minutes).0);
                for start in starts(first_day, r, until, to) {
                    if !except.contains(&start) && start + Duration::days(span - 1) >= from {
                        push(start);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| (a.day, a.time.is_some(), a.time).cmp(&(b.day, b.time.is_some(), b.time)));
    out
}

/// The starts of a rule's occurrences from `first`, up to `to` (or `until`, its UNTIL's day, or its COUNT).
fn starts(first: NaiveDate, r: &Rule, until: Option<NaiveDate>, to: NaiveDate) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    let mut days = Vec::new();
    let last = until.map_or(to, |u| u.min(to));
    for step in 0..MAX_STEPS {
        days.clear();
        // (a step too big to name a day with is past any range, so the series is over)
        let Some(begin) = period(first, r, i64::from(step) * i64::from(r.interval.max(1)), &mut days) else { break };
        if begin > last {
            break;
        }
        for (i, &day) in days.iter().enumerate() {
            if day < first || !(r.by_set_pos.is_empty() || r.by_set_pos.iter().any(|&n| is_nth(n, i, days.len()))) {
                continue;
            }
            if day > last || r.count.is_some_and(|c| out.len() >= c as usize) {
                return out;
            }
            out.push(day);
        }
    }
    out
}

/// The `n`th day, week, month or year of a rule after the one `first` is in: the days its BY parts name there go into `days`, in
/// order (none in a month without a 31st), and its first day is given back; `None` when there is no such date.
fn period(first: NaiveDate, r: &Rule, n: i64, days: &mut Vec<NaiveDate>) -> Option<NaiveDate> {
    match r.freq {
        Freq::Daily => {
            let day = first.checked_add_signed(Duration::try_days(n)?)?;
            let kept = (r.by_day.is_empty() || r.by_day.iter().any(|&(_, w)| w == day.weekday())) && in_months(r, day) && on_month_days(r, day);
            days.extend(kept.then_some(day));
            Some(day)
        }
        Freq::Weekly => {
            let back = Duration::days(i64::from(first.weekday().days_since(r.week_start)));
            let week = first.checked_sub_signed(back)?.checked_add_signed(Duration::try_weeks(n)?)?;
            // (a place in the month means nothing in a week: "2MO" is Monday there)
            let named = |d: Weekday| if r.by_day.is_empty() { d == first.weekday() } else { r.by_day.iter().any(|&(_, w)| w == d) };
            days.extend(week.iter_days().take(7).filter(|d| named(d.weekday()) && in_months(r, *d)));
            Some(week)
        }
        Freq::Monthly => {
            let month = add_months(first.with_day(1)?, n)?;
            if in_months(r, month) {
                name_days(month, usize::from(month.num_days_in_month()), first, r, days);
            }
            Some(month)
        }
        Freq::Yearly => {
            let year = add_months(first.with_day(1)?.with_month(1)?, n.checked_mul(12)?)?;
            if r.by_month.is_empty() && !(r.by_day.is_empty() && r.by_month_day.is_empty()) {
                name_days(year, 365 + usize::from(year.leap_year()), first, r, days);
            } else {
                for m in (1..=12).filter(|m| if r.by_month.is_empty() { *m == first.month() } else { r.by_month.contains(m) }) {
                    let month = add_months(year, i64::from(m) - 1)?;
                    name_days(month, usize::from(month.num_days_in_month()), first, r, days);
                }
            }
            Some(year)
        }
    }
}

/// The days BYDAY and BYMONTHDAY name in the `len` days from `begin` (a month, or a year); the start's own day of that month when there
/// is neither.
fn name_days(begin: NaiveDate, len: usize, first: NaiveDate, r: &Rule, days: &mut Vec<NaiveDate>) {
    if r.by_day.is_empty() && r.by_month_day.is_empty() {
        // (nothing in a month without a 31st)
        days.extend(begin.with_day(first.day()));
        return;
    }
    for (i, d) in begin.iter_days().take(len).enumerate() {
        // how many of its day of the week come before it in these days, and after it
        let (before, after) = (i / 7, (len - 1 - i) / 7);
        let on_day = |&(n, w): &(i32, Weekday)| w == d.weekday() && (n == 0 || is_nth(n, before, before + 1 + after));
        if (r.by_day.is_empty() || r.by_day.iter().any(on_day)) && on_month_days(r, d) {
            days.push(d);
        }
    }
}

/// Is `i` (from 0) the `n`th of `len`, a negative `n` counted from the end?
fn is_nth(n: i32, i: usize, len: usize) -> bool {
    n.unsigned_abs() as usize == if n > 0 { i + 1 } else { len - i }
}

fn in_months(r: &Rule, d: NaiveDate) -> bool {
    r.by_month.is_empty() || r.by_month.contains(&d.month())
}

fn on_month_days(r: &Rule, d: NaiveDate) -> bool {
    r.by_month_day.is_empty() || r.by_month_day.iter().any(|&n| is_nth(n, d.day0() as usize, usize::from(d.num_days_in_month())))
}

/// The same day of the month `n` months later; `None` when that month has no such day.
fn add_months(d: NaiveDate, n: i64) -> Option<NaiveDate> {
    let total = n.checked_add(i64::from(d.year()) * 12 + i64::from(d.month0()))?;
    NaiveDate::from_ymd_opt(i32::try_from(total.div_euclid(12)).ok()?, total.rem_euclid(12) as u32 + 1, d.day())
}

/// Lines joined where the text folded them (a line that begins with a space or a tab goes on the one before).
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        match line.strip_prefix([' ', '\t']) {
            Some(rest) if !out.is_empty() => out.last_mut().unwrap().push_str(rest),
            _ => out.push(line.to_string()),
        }
    }
    out
}

/// `NAME;PARAM=...;PARAM="a:b":VALUE` -> (name in upper case, the params, the value). The value starts at the first colon that is
/// not inside quotes.
fn split_property(line: &str) -> Option<(String, String, String)> {
    let mut quoted = false;
    let colon = line.char_indices().find(|&(_, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        c == ':' && !quoted
    })?;
    let (head, value) = (&line[..colon.0], &line[colon.0 + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Some((name.trim().to_ascii_uppercase(), params.to_string(), value.trim().to_string()))
}

fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn when(params: &str, value: &str) -> Option<When> {
    let v = value.trim();
    let date_only = params.to_ascii_uppercase().contains("VALUE=DATE") && !params.to_ascii_uppercase().contains("VALUE=DATE-TIME");
    if date_only || v.len() == 8 {
        // (the first eight bytes, when they end on a character: a broken value need not)
        return NaiveDate::parse_from_str(v.get(..8.min(v.len()))?, "%Y%m%d").ok().map(When::Day);
    }
    let (body, utc) = match v.strip_suffix(['Z', 'z']) {
        Some(b) => (b, true),
        None => (v, false),
    };
    let t = NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M%S").ok()?;
    Some(if utc { When::Utc(t) } else { When::Local(t) })
}

/// A DURATION in whole days (`P3D`, `P1W`); `None` for one with hours (a timed event's: its own day is enough).
fn whole_days(v: &str) -> Option<i64> {
    let v = v.trim().trim_start_matches('+');
    let body = v.strip_prefix('P')?;
    if body.contains('T') {
        return None;
    }
    if let Some(w) = body.strip_suffix('W') {
        return w.parse::<i64>().ok().and_then(|w| w.checked_mul(7));
    }
    body.strip_suffix('D')?.parse::<i64>().ok()
}

fn rule(v: &str) -> Option<Rule> {
    let mut freq = None;
    let (mut interval, mut count, mut until, mut week_start) = (1u32, None, None, Weekday::Mon);
    let (mut by_day, mut by_month_day, mut by_month, mut by_set_pos) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut unread = false;
    for part in v.split(';') {
        let (k, val) = part.split_once('=')?;
        match k.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = match val.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Some(Freq::Daily),
                    "WEEKLY" => Some(Freq::Weekly),
                    "MONTHLY" => Some(Freq::Monthly),
                    "YEARLY" => Some(Freq::Yearly),
                    // (HOURLY and the like are not shown on a calendar of days)
                    _ => None,
                }
            }
            "INTERVAL" => interval = val.trim().parse().unwrap_or(1),
            "COUNT" => count = val.trim().parse().ok(),
            "UNTIL" => until = when("", val),
            "WKST" => week_start = weekday(val.trim()).unwrap_or(Weekday::Mon),
            "BYDAY" => by_day = nth_weekdays(val),
            "BYMONTHDAY" => by_month_day = numbers(val, -31..=31),
            "BYMONTH" => by_month = numbers(val, 1..=12),
            "BYSETPOS" => by_set_pos = numbers(val, -366..=366),
            "BYYEARDAY" | "BYWEEKNO" => unread = true,
            _ => {}
        }
    }
    let freq = freq?;
    if unread && freq == Freq::Yearly {
        // (without the part that is not read, "the Monday of week 20" would be every Monday: such a rule keeps its start's own date)
        (by_day, by_month_day, by_month, by_set_pos) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    }
    Some(Rule { freq, interval, count, until, by_day, by_month_day, by_month, by_set_pos, week_start })
}

/// The numbers of a list ("1,15,-1"), each once; what is not one, or is out of `range`, is left out. (Every day of a long series is
/// held against them, so a broken feed must not make the list long.)
fn numbers<T: std::str::FromStr + Ord>(list: &str, range: std::ops::RangeInclusive<T>) -> Vec<T> {
    let mut out: Vec<T> = list.split(',').filter_map(|n| n.trim().parse().ok()).filter(|n| range.contains(n)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The days of a BYDAY list, each once, as [`numbers`] does it: a year has no 54th Monday.
fn nth_weekdays(list: &str) -> Vec<(i32, Weekday)> {
    let mut out: Vec<(i32, Weekday)> = list.split(',').filter_map(|d| nth_weekday(d.trim())).filter(|(n, _)| (-53..=53).contains(n)).collect();
    out.sort_unstable_by_key(|(n, w)| (*n, w.num_days_from_monday()));
    out.dedup();
    out
}

/// "MO" is every Monday (0), "2MO" the second, "-1MO" the last.
fn nth_weekday(v: &str) -> Option<(i32, Weekday)> {
    let (n, day) = v.split_at_checked(v.len().checked_sub(2)?)?;
    Some((if n.is_empty() { 0 } else { n.parse().ok()? }, weekday(day)?))
}

fn weekday(v: &str) -> Option<Weekday> {
    Some(match v.to_ascii_uppercase().as_str() {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn days(occ: &[Occurrence]) -> Vec<NaiveDate> {
        occ.iter().map(|o| o.day).collect()
    }

    const CAL: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Dentist\\, Dr. Ay\r\nLOCATION:Erzincan\r\nDTSTART:20261207T090000Z\r\nDTEND:20261207T100000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Holiday trip that has a long\r\n  name folded\r\nDTSTART;VALUE=DATE:20261210\r\nDTEND;VALUE=DATE:20261213\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Gym\r\nDTSTART;TZID=Europe/Istanbul:20261201T180000\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH;UNTIL=20261231T000000Z\r\nEXDATE;TZID=Europe/Istanbul:20261208T180000\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Gym (moved)\r\nRECURRENCE-ID;TZID=Europe/Istanbul:20261215T180000\r\nDTSTART;TZID=Europe/Istanbul:20261216T190000\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Birthday\r\nDTSTART;VALUE=DATE:19920229\r\nRRULE:FREQ=YEARLY\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:e\r\nSUMMARY:Called off\r\nSTATUS:CANCELLED\r\nDTSTART:20261209T120000\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn a_published_calendar_is_read_into_its_days() {
        let events = parse(CAL);
        assert_eq!(events.len(), 5, "the cancelled one is left out");
        let dec = occurrences(&events, d(2026, 12, 1), d(2026, 12, 31), 180);
        let of = |name: &str| dec.iter().filter(|o| o.summary == name).map(|o| o.day).collect::<Vec<_>>();
        // UTC 09:00 is 12:00 at UTC+3, on the same day
        let dentist = dec.iter().find(|o| o.summary == "Dentist, Dr. Ay").unwrap();
        assert_eq!((dentist.day, dentist.time), (d(2026, 12, 7), NaiveTime::from_hms_opt(12, 0, 0)));
        assert_eq!(dentist.location, "Erzincan");
        // a whole-day event over three days (DTEND is the day after), its folded name joined
        assert_eq!(of("Holiday trip that has a long name folded"), [d(2026, 12, 10), d(2026, 12, 11), d(2026, 12, 12)]);
        // weekly on Tuesday and Thursday, the 8th left out, the 15th moved to the 16th
        assert_eq!(of("Gym"), [d(2026, 12, 1), d(2026, 12, 3), d(2026, 12, 10), d(2026, 12, 17), d(2026, 12, 22), d(2026, 12, 24), d(2026, 12, 29), d(2026, 12, 31)]);
        assert_eq!(of("Gym (moved)"), [d(2026, 12, 16)]);
        assert!(of("Birthday").is_empty(), "29 February: not in 2026");
        let feb = occurrences(&events, d(2028, 2, 1), d(2028, 2, 29), 180);
        assert_eq!(days(&feb.iter().filter(|o| o.summary == "Birthday").cloned().collect::<Vec<_>>()), [d(2028, 2, 29)]);
    }

    #[test]
    fn whole_day_events_come_first_and_counts_and_intervals_hold() {
        let text = "BEGIN:VEVENT\nSUMMARY:late\nDTSTART:20261205T200000\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:all day\nDTSTART;VALUE=DATE:20261205\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:early\nDTSTART:20261205T080000\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:every other day, 3 times\nDTSTART;VALUE=DATE:20261201\nRRULE:FREQ=DAILY;INTERVAL=2;COUNT=3\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:monthly on the 31st\nDTSTART;VALUE=DATE:20260131\nRRULE:FREQ=MONTHLY\nEND:VEVENT\n";
        let events = parse(text);
        let day = occurrences(&events, d(2026, 12, 5), d(2026, 12, 5), 0);
        let names: Vec<&str> = day.iter().map(|o| o.summary.as_str()).collect();
        assert_eq!(names, ["all day", "every other day, 3 times", "early", "late"]);
        let dec = occurrences(&events, d(2026, 12, 1), d(2026, 12, 31), 0);
        assert_eq!(dec.iter().filter(|o| o.summary.starts_with("every")).map(|o| o.day).collect::<Vec<_>>(), [d(2026, 12, 1), d(2026, 12, 3), d(2026, 12, 5)]);
        let year = occurrences(&events, d(2026, 1, 1), d(2026, 12, 31), 0);
        assert_eq!(year.iter().filter(|o| o.summary.starts_with("monthly")).count(), 7, "only the months with a 31st");
    }

    #[test]
    fn a_series_in_utc_skips_and_ends_on_the_pcs_own_days() {
        // daily at 21:00 on the PC's clock; at UTC-5 that is 02:00 UTC the next day, so its UTC limits name the day after
        let text = "BEGIN:VEVENT\nUID:w\nSUMMARY:Choir\nDTSTART;TZID=America/New_York:20261201T210000\n\
RRULE:FREQ=DAILY;UNTIL=20261206T045959Z\nEXDATE:20261203T020000Z\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:w\nSUMMARY:Choir (moved)\nRECURRENCE-ID:20261204T020000Z\nDTSTART;TZID=America/New_York:20261210T210000\nEND:VEVENT\n";
        let dec = occurrences(&parse(text), d(2026, 12, 1), d(2026, 12, 31), -300);
        let of = |name: &str| dec.iter().filter(|o| o.summary == name).map(|o| o.day).collect::<Vec<_>>();
        // the 2nd left out, the 3rd moved to the 10th, and the 5th the last (UNTIL is 23:59:59 that evening)
        assert_eq!(of("Choir"), [d(2026, 12, 1), d(2026, 12, 4), d(2026, 12, 5)]);
        assert_eq!(of("Choir (moved)"), [d(2026, 12, 10)]);
    }

    #[test]
    fn a_reminder_in_an_event_leaves_the_events_own_texts() {
        // a reminder by mail has to have a SUMMARY (RFC 5545, 3.6.6); others carry a UID, and a DURATION for how long they repeat
        let text = "BEGIN:VEVENT\nUID:g\nSUMMARY:Dentist\nDTSTART;VALUE=DATE:20261201\nRRULE:FREQ=WEEKLY;COUNT=3\n\
BEGIN:VALARM\nACTION:EMAIL\nUID:reminder-1\nSUMMARY:Alarm notification\nDESCRIPTION:This is an event reminder\nTRIGGER:-P1D\nREPEAT:2\nDURATION:P2D\nEND:VALARM\n\
LOCATION:Erzincan\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:g\nSUMMARY:Dentist (moved)\nRECURRENCE-ID;VALUE=DATE:20261208\nDTSTART;VALUE=DATE:20261209\nEND:VEVENT\n";
        let dec = occurrences(&parse(text), d(2026, 12, 1), d(2026, 12, 31), 0);
        let got: Vec<(NaiveDate, &str, &str)> = dec.iter().map(|o| (o.day, o.summary.as_str(), o.location.as_str())).collect();
        assert_eq!(got, [(d(2026, 12, 1), "Dentist", "Erzincan"), (d(2026, 12, 9), "Dentist (moved)", ""), (d(2026, 12, 15), "Dentist", "Erzincan")]);
        // a reminder that is never closed ends with its event
        let two = parse("BEGIN:VEVENT\nSUMMARY:a\nDTSTART:20261201T090000\nBEGIN:VALARM\nSUMMARY:x\nEND:VEVENT\nBEGIN:VEVENT\nSUMMARY:b\nDTSTART:20261202T090000\nEND:VEVENT\n");
        assert_eq!(two.iter().map(|e| e.summary.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    }

    /// A real calendar file named by RF_ICS_FILE (a published calendar saved to disk): every event read, the days of its first year
    /// printed. `cargo test -p rf-core ical -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_real_feed_from_a_file() {
        let Ok(path) = std::env::var("RF_ICS_FILE") else { return };
        let text = std::fs::read_to_string(path).unwrap();
        let events = parse(&text);
        println!("{} events (VEVENTs in the file: {})", events.len(), text.matches("BEGIN:VEVENT").count());
        for o in occurrences(&events, d(2026, 12, 1), d(2027, 1, 31), 180) {
            println!("{} {:?} {}", o.day, o.time, o.summary);
        }
    }

    #[test]
    fn a_series_falls_on_the_days_its_rule_names() {
        let days_of = |start: &str, rule: &str, to: NaiveDate| {
            let text = format!("BEGIN:VEVENT\nSUMMARY:x\nDTSTART;VALUE=DATE:{start}\nRRULE:{rule}\nEND:VEVENT\n");
            days(&occurrences(&parse(&text), d(2026, 1, 1), to, 0))
        };
        // the second Monday, and the last Friday, of each month
        assert_eq!(days_of("20261214", "FREQ=MONTHLY;BYDAY=2MO", d(2027, 3, 31)), [d(2026, 12, 14), d(2027, 1, 11), d(2027, 2, 8), d(2027, 3, 8)]);
        assert_eq!(days_of("20261225", "FREQ=MONTHLY;BYDAY=-1FR", d(2027, 2, 28)), [d(2026, 12, 25), d(2027, 1, 29), d(2027, 2, 26)]);
        // the last working day (one way to write it), the last day, and two days of a month
        assert_eq!(days_of("20270129", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=3", d(2027, 12, 31)), [d(2027, 1, 29), d(2027, 2, 26), d(2027, 3, 31)]);
        assert_eq!(days_of("20261231", "FREQ=MONTHLY;BYMONTHDAY=-1", d(2027, 3, 31)), [d(2026, 12, 31), d(2027, 1, 31), d(2027, 2, 28), d(2027, 3, 31)]);
        assert_eq!(days_of("20261201", "FREQ=MONTHLY;BYMONTHDAY=1,15", d(2027, 1, 31)), [d(2026, 12, 1), d(2026, 12, 15), d(2027, 1, 1), d(2027, 1, 15)]);
        // a year's: the fourth Thursday of November, one day in two months, and the first Monday of the year
        assert_eq!(days_of("20261126", "FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", d(2028, 12, 31)), [d(2026, 11, 26), d(2027, 11, 25), d(2028, 11, 23)]);
        assert_eq!(days_of("20260610", "FREQ=YEARLY;BYMONTH=6,12", d(2027, 6, 30)), [d(2026, 6, 10), d(2026, 12, 10), d(2027, 6, 10)]);
        assert_eq!(days_of("20260105", "FREQ=YEARLY;BYDAY=1MO", d(2027, 12, 31)), [d(2026, 1, 5), d(2027, 1, 4)]);
        // every working day, and every other week when the week begins on Sunday
        assert_eq!(days_of("20261203", "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR", d(2026, 12, 8)), [d(2026, 12, 3), d(2026, 12, 4), d(2026, 12, 7), d(2026, 12, 8)]);
        assert_eq!(days_of("20261206", "FREQ=WEEKLY;WKST=SU;INTERVAL=2;BYDAY=SU,MO", d(2026, 12, 31)), [d(2026, 12, 6), d(2026, 12, 7), d(2026, 12, 20), d(2026, 12, 21)]);
        // a part that is not read: the start's own date each year, not every Monday
        assert_eq!(days_of("20260511", "FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO", d(2027, 12, 31)), [d(2026, 5, 11), d(2027, 5, 11)]);
    }

    #[test]
    fn a_rule_keeps_each_part_once_and_only_what_a_calendar_has() {
        let long = format!("FREQ=YEARLY;BYDAY={}-1FR,MO,MO,54TU;BYMONTHDAY=32,1,-31,1,-32;BYMONTH=13,12,0,12;BYSETPOS=367,-1,-1", "99MO,".repeat(1000));
        let r = rule(&long).unwrap();
        assert_eq!(r.by_day, [(-1, Weekday::Fri), (0, Weekday::Mon)]);
        assert_eq!((r.by_month_day, r.by_month, r.by_set_pos), (vec![-31, 1], vec![12], vec![-1]));
    }

    #[test]
    fn broken_text_never_panics() {
        for t in ["", "BEGIN:VEVENT", "BEGIN:VEVENT\nDTSTART:garbage\nEND:VEVENT", "BEGIN:VEVENT\nDTSTART;VALUE=DATE:2026\nRRULE:FREQ=DAILY;INTERVAL=0\nEND:VEVENT",
            "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260101\nDTEND;VALUE=DATE:29991231\nRRULE:FREQ=WEEKLY;BYDAY=XX,2MO\nEND:VEVENT", "END:VEVENT\nSUMMARY:x",
            // a date value that is not ASCII, a rule interval and a duration too big to count with
            "BEGIN:VEVENT\nDTSTART;VALUE=DATE:€€€\nEND:VEVENT",
            "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260101\nRRULE:FREQ=DAILY;INTERVAL=4294967295\nEND:VEVENT",
            "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260101\nRRULE:FREQ=YEARLY;INTERVAL=4294967295\nEND:VEVENT",
            "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260101\nDURATION:P999999999999999999W\nEND:VEVENT",
            // BY parts that name nothing: no such place, day or month, an empty list, and a day that is not ASCII
            "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260101\nRRULE:FREQ=MONTHLY;BYDAY=0MO,9TU,-2147483648WE,MO€,€,M;BYMONTHDAY=0,99,-99;BYSETPOS=0,-400\nEND:VEVENT",
            "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260101\nRRULE:FREQ=YEARLY;BYMONTH=0,13;BYDAY=;BYMONTHDAY=;WKST=XX\nEND:VEVENT"] {
            let e = parse(t);
            let _ = occurrences(&e, d(2026, 1, 1), d(2026, 12, 31), 0);
        }
        // a whole-day event that runs to the year 2999 is shown for a year at most
        let e = parse("BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260101\nDTEND;VALUE=DATE:29991231\nEND:VEVENT");
        assert_eq!(occurrences(&e, d(2026, 1, 1), d(2030, 12, 31), 0).len(), MAX_SPAN_DAYS as usize);
    }
}
