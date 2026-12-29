// The calendar page reads .ics files that other programs and people send.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let events = rf_core::ical::parse(text);
    if let (Some(from), Some(to)) = (
        chrono::NaiveDate::from_ymd_opt(2026, 1, 1),
        chrono::NaiveDate::from_ymd_opt(2026, 12, 31),
    ) {
        let _ = rf_core::ical::occurrences(&events, from, to, |_| 180);
    }
});
