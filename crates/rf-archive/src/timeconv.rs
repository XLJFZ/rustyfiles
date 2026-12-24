//! Time conversions. ZIP stores DOS local time (no zone), so we convert through the Windows
//! time-zone APIs to match what Explorer shows.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn unix_ms(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
}

/// Seconds since 1970 (negative before it) as an archive stores them, or `None` for a date the system cannot hold or that is
/// further from 1970 than the year 9999: the number comes from the file, and plain `+` and `-` panic on such a one, which closes
/// the app (issue 5394). (Linux holds any 64-bit number of seconds, but the calendar functions do not.)
pub fn from_unix_secs(secs: i64) -> Option<SystemTime> {
    const YEAR_9999_END: u64 = 253_402_300_799;
    let away = secs.unsigned_abs();
    if away > YEAR_9999_END {
        return None;
    }
    let away = Duration::from_secs(away);
    if secs < 0 { UNIX_EPOCH.checked_sub(away) } else { UNIX_EPOCH.checked_add(away) }
}

#[cfg(windows)]
pub use win::*;
#[cfg(not(windows))]
pub use portable::*;

#[cfg(windows)]
mod win {
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use std::os::windows::io::AsRawHandle;

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime,
};

/// 100 ns ticks between 1601-01-01 and 1970-01-01.
const EPOCH_DIFF_TICKS: u64 = 116_444_736_000_000_000;

pub fn systemtime_to_filetime(t: SystemTime) -> Option<FILETIME> {
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    let ticks = EPOCH_DIFF_TICKS + (d.as_nanos() / 100) as u64;
    Some(FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 })
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetFileTime(handle: isize, creation: *const FILETIME, access: *const FILETIME, write: *const FILETIME) -> i32;
}

/// Stamps the created time of an extracted file with its entry time. A plain archive entry
/// carries no true created time so without this Windows stamps the new file with the
/// extraction moment and a photo then sorts by the day it was extracted on anything that
/// reads the created date. The entry time is the closest date the archive carries.
pub fn set_created(file: &std::fs::File, t: SystemTime) {
    let Some(ft) = systemtime_to_filetime(t) else { return };
    // SAFETY: plain Win32 call on the open file handle. The null pointers leave the
    // access and write times alone.
    unsafe { SetFileTime(file.as_raw_handle() as isize, &ft, std::ptr::null(), std::ptr::null()); }
}

pub fn filetime_to_systemtime(ft: FILETIME) -> Option<SystemTime> {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    let since = ticks.checked_sub(EPOCH_DIFF_TICKS)?;
    Some(UNIX_EPOCH + Duration::from_nanos(since.checked_mul(100)?))
}

/// DOS local time fields -> `SystemTime` (UTC based).
pub fn dos_local_to_systemtime(y: u16, mo: u8, d: u8, h: u8, mi: u8, s: u8) -> Option<SystemTime> {
    let local = SYSTEMTIME {
        wYear: y,
        wMonth: mo as u16,
        wDayOfWeek: 0,
        wDay: d as u16,
        wHour: h as u16,
        wMinute: mi as u16,
        wSecond: s as u16,
        wMilliseconds: 0,
    };
    let mut utc = SYSTEMTIME::default();
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).ok()?;
        let mut ft = FILETIME::default();
        SystemTimeToFileTime(&utc, &mut ft).ok()?;
        filetime_to_systemtime(ft)
    }
}

/// `SystemTime` -> local (year, month, day, hour, minute, second).
pub fn systemtime_to_local_fields(t: SystemTime) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let ft = systemtime_to_filetime(t)?;
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some((local.wYear, local.wMonth as u8, local.wDay as u8, local.wHour as u8, local.wMinute as u8, local.wSecond as u8))
}
}

/// Off Windows the local zone comes from the C library (TZ / /etc/localtime) through chrono.
#[cfg(not(windows))]
mod portable {
    use std::time::SystemTime;

    use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};

    /// DOS local time fields -> `SystemTime` (UTC based). In the hour a DST change repeats,
    /// the earlier instant wins, like Windows.
    pub fn dos_local_to_systemtime(y: u16, mo: u8, d: u8, h: u8, mi: u8, s: u8) -> Option<SystemTime> {
        let naive = NaiveDate::from_ymd_opt(y as i32, mo as u32, d as u32)?.and_hms_opt(h as u32, mi as u32, s as u32)?;
        let local = Local.from_local_datetime(&naive).earliest()?;
        Some(local.into())
    }

    /// Off Windows there is no portable way to stamp a birth time so extraction there
    /// restores the modified time only.
    pub fn set_created(_file: &std::fs::File, _t: SystemTime) {}

    /// `SystemTime` -> local (year, month, day, hour, minute, second).
    pub fn systemtime_to_local_fields(t: SystemTime) -> Option<(u16, u8, u8, u8, u8, u8)> {
        let l: DateTime<Local> = t.into();
        let y = u16::try_from(l.year()).ok()?;
        Some((y, l.month() as u8, l.day() as u8, l.hour() as u8, l.minute() as u8, l.second() as u8))
    }
}
