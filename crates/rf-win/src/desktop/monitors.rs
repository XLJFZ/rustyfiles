//! The connected monitors, for the wallpaper and the icon layout. Read-only.
//!
//! Rectangles must be physical pixels. A thread that is not per monitor DPI aware is shown virtualised rectangles by Windows.
//! [`list`] therefore enters that awareness for its own call and restores the thread context afterwards. This matters after a
//! display switch. The system scale can otherwise turn a 1920 by 1080 monitor into a 1536 by 864 rectangle at 125 percent.
//!
//! THE DEVICE KEY. A layout is remembered per monitor, so the monitor needs a name that does not change between runs, between modes
//! (beside Explorer or instead of it) or when another monitor is plugged in. `IDesktopWallpaper::GetMonitorDevicePathAt` gives such a
//! path but whether that object answers with no Explorer is unverified (shell plan test T3), and a key that changes with the mode would
//! throw every layout away. So the key is asked of the display driver instead: `EnumDisplayDevices` with
//! `EDD_GET_DEVICE_INTERFACE_NAME` returns the monitor's device-interface path (`\\?\DISPLAY#...`), which is the same kind of string.
//! (Whether it equals the COM one is printed by `desktop_probe`.) When a monitor has no such path the adapter's name (`\\.\DISPLAY2`)
//! is used, which can change when monitors are re-plugged.

use rf_core::desktop::geom::{Rect, Size};
use rf_core::desktop::layout::MonitorSpec;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
use windows::core::{BOOL, PCWSTR};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    /// Stable key for layouts, see the top of this file.
    pub device_key: String,
    /// `\\.\DISPLAY1`
    pub adapter_name: String,
    /// Virtual-screen coordinates, physical pixels (negative left of / above the primary monitor).
    pub rect: Rect,
    /// The part not taken by the taskbar / appbars, virtual-screen coordinates.
    pub work: Rect,
    pub primary: bool,
    pub dpi: u32,
    pub scale_percent: u32,
}

impl MonitorInfo {
    /// What the layout rules need to know.
    pub fn spec(&self) -> MonitorSpec {
        MonitorSpec {
            device: self.device_key.clone(),
            size: Size::new(self.rect.width().max(0) as u32, self.rect.height().max(0) as u32),
            scale_percent: self.scale_percent,
            work: self.work.offset(-self.rect.left, -self.rect.top).intersect(&Rect::from_size(0, 0, self.rect.width().max(0) as u32, self.rect.height().max(0) as u32)),
            primary: self.primary,
            rect: self.rect,
        }
    }
}

/// Makes the process per-monitor-v2 aware (for windowless probes; a process that already has an awareness keeps it and this returns
/// false). Changes nothing outside this process.
pub fn make_process_per_monitor_aware() -> bool {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_ok() }
}

fn rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

fn interface_path(adapter: &[u16; 32]) -> Option<String> {
    let mut dd = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    // monitor 0 of the adapter (a cloned display has more than one; the first is the one that stands for the rectangle)
    if !unsafe { EnumDisplayDevicesW(PCWSTR(adapter.as_ptr()), 0, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME) }.as_bool() {
        return None;
    }
    let s = crate::wide::from_wide(&dd.DeviceID);
    (!s.is_empty()).then_some(s)
}

unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let out = unsafe { &mut *(data.0 as *mut Vec<MonitorInfo>) };
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(h, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) }.as_bool() {
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        let dpi = dx.max(96);
        let adapter_name = crate::wide::from_wide(&mi.szDevice);
        out.push(MonitorInfo {
            device_key: interface_path(&mi.szDevice).unwrap_or_else(|| adapter_name.clone()),
            adapter_name,
            rect: rect(mi.monitorInfo.rcMonitor),
            work: rect(mi.monitorInfo.rcWork),
            primary: mi.monitorInfo.dwFlags & 1 != 0, // MONITORINFOF_PRIMARY
            dpi,
            scale_percent: (dpi * 100 + 48) / 96,
        });
    }
    BOOL(1)
}

/// Ensures no two monitors share a `device_key`, leaving unique keys untouched.
pub fn ensure_unique_keys(monitors: &mut [MonitorInfo]) {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for m in monitors.iter_mut() {
        let count = seen.entry(m.device_key.clone()).or_insert(0);
        *count += 1;
        if *count > 1 {
            m.device_key = format!("{}#{}", m.device_key, m.adapter_name);
            let count2 = seen.entry(m.device_key.clone()).or_insert(0);
            *count2 += 1;
            if *count2 > 1 {
                m.device_key = format!("{}#{count2}", m.device_key);
            }
        }
    }
}

/// Per monitor DPI awareness for one call. The previous thread context comes back when this value is dropped.
struct Aware(DPI_AWARENESS_CONTEXT);

impl Aware {
    fn enter() -> Aware {
        Aware(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for Aware {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

/// The monitors, primary first, then left to right.
pub fn list() -> Vec<MonitorInfo> {
    let _aware = Aware::enter();
    let mut v: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut v as *mut Vec<MonitorInfo> as isize));
    }
    v.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    ensure_unique_keys(&mut v);
    v
}

/// `(device key, rect)` pairs, which is what the wallpaper's registry fallback needs.
pub fn device_rects(ms: &[MonitorInfo]) -> Vec<(String, Rect)> {
    ms.iter().map(|m| (m.device_key.clone(), m.rect)).collect()
}

/// `(model, port)` of a monitor's device path (`\\?\DISPLAY#<model>#<port>#{...}`), which are the names of its entry in the registry
/// too. The port part is another one after the cable went to another port of the graphics card, or to another card.
fn path_parts(key: &str) -> Option<(&str, &str)> {
    let mut parts = key.split('#');
    parts.next().filter(|p| p.eq_ignore_ascii_case(r"\\?\DISPLAY"))?;
    Some((parts.next()?, parts.next()?))
}

/// The EDID (what a monitor tells about itself) that Windows keeps for a device path, also when the monitor is no longer connected
/// there. Blocks (registry): a worker thread.
pub fn kept_edid(key: &str) -> Option<Vec<u8>> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RegGetValueW};
    let (model, port) = path_parts(key)?;
    let (sub, name) = (crate::wide::wide(&format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{model}\{port}\Device Parameters")), crate::wide::wide("EDID"));
    // (an EDID has at most 256 blocks of 128 bytes: none is too long for this, and so none is lost)
    let mut edid = vec![0u8; 256 * 128];
    let mut len = edid.len() as u32;
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(sub.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_BINARY, None, Some(edid.as_mut_ptr().cast()), Some(&mut len)) }.ok().ok()?;
    edid.truncate(len as usize);
    Some(edid)
}

/// Who a monitor is, from the first block of its EDID: maker, product, serial number, week and year of making (bytes 8 to 17),
/// and its serial text when it has one. Not what it can do: the blocks after the first one differ between two ports (Windows
/// keeps 128 bytes for one and 384 for the other, of one monitor), and so do the modes in the first.
fn identity(edid: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    let first = edid.get(..128)?;
    let text = (0..4).map(move |i| &first[54 + 18 * i..][..18]).find(|block| block[..4] == [0, 0, 0, 0xFF]).map(|block| &block[5..]);
    Some((&first[8..18], text))
}

/// Whether an identity tells its monitor from another one of the same model: a serial number that is not empty and not the filler
/// some makers write (0x01010101), or a serial text that is more than spaces, zeros and line ends.
fn has_serial((who, text): (&[u8], Option<&[u8]>)) -> bool {
    (who[4..8] != [0; 4] && who[4..8] != [1; 4]) || text.is_some_and(|t| t.iter().any(|b| !matches!(b, b' ' | b'0' | b'\n' | b'\r' | 0)))
}

/// The connected monitor that was on the device path `old` before its cable went to another port: the only one of that model
/// that is, by the EDIDs Windows keeps (`edid`: [`kept_edid`]), the monitor of `old` ([`identity`]; a serial that is in one of
/// the two and not in the other is no match). Without any serial a monitor counts as moved only when another model is on its old
/// port now: a twin that is merely switched off leaves the port empty, and gives nothing to the one that is on. `old` itself
/// is not connected (the caller looked).
pub fn moved_to<'a>(old: &str, monitors: &'a [MonitorInfo], edid: impl Fn(&str) -> Option<Vec<u8>>) -> Option<&'a MonitorInfo> {
    let (model, port) = path_parts(old)?;
    let kept = edid(old)?;
    let who = identity(&kept)?;
    let mut same = monitors.iter().filter(|m| path_parts(&m.device_key).is_some_and(|(mo, _)| mo.eq_ignore_ascii_case(model)) && edid(&m.device_key).is_some_and(|e| identity(&e) == Some(who)));
    let (found, None) = (same.next()?, same.next()) else { return None };
    // (a monitor whose EDID Windows could not read is listed as `Default_Monitor`: that may be the twin itself, so it takes no port)
    let port_taken = monitors.iter().any(|m| path_parts(&m.device_key).is_some_and(|(mo, p)| p.eq_ignore_ascii_case(port) && !mo.eq_ignore_ascii_case(model)) && edid(&m.device_key).is_some());
    (has_serial(who) || port_taken).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_at_least_one_monitor_and_exactly_one_primary_first() {
        let ms = list();
        assert!(!ms.is_empty());
        assert!(ms[0].primary);
        assert_eq!(ms.iter().filter(|m| m.primary).count(), 1);
        for m in &ms {
            assert!(!m.rect.is_empty() && !m.device_key.is_empty() && m.scale_percent >= 100);
            assert!(m.work.intersect(&m.rect) == m.work, "the work area is inside the monitor");
            let s = m.spec();
            assert_eq!(s.work, m.work.offset(-m.rect.left, -m.rect.top), "work in monitor-local coordinates");
        }
    }

    #[test]
    fn listing_monitors_restores_the_thread_dpi_context() {
        use windows::Win32::UI::HiDpi::{AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_UNAWARE, GetThreadDpiAwarenessContext};
        let before = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE) };
        let ms = list();
        let after = unsafe { GetThreadDpiAwarenessContext() };
        unsafe {
            SetThreadDpiAwarenessContext(before);
        }
        assert!(!ms.is_empty());
        // Windows returns an encoded context so the equality call compares it.
        assert!(unsafe { AreDpiAwarenessContextsEqual(after, DPI_AWARENESS_CONTEXT_UNAWARE) }.as_bool());
    }

    #[test]
    fn spec_translates_the_work_area_to_monitor_coordinates() {
        let m = MonitorInfo {
            device_key: "K".into(),
            adapter_name: "\\\\.\\DISPLAY2".into(),
            rect: Rect::new(-1440, -560, 0, 2000),
            work: Rect::new(-1440, -560, 0, 1900),
            primary: false,
            dpi: 120,
            scale_percent: 125,
        };
        let s = m.spec();
        assert_eq!((s.size, s.work, s.scale_percent, s.rect), (Size::new(1440, 2560), Rect::new(0, 0, 1440, 2460), 125, m.rect));
    }

    #[test]
    fn duplicate_device_keys_are_disambiguated_while_unique_keys_stay_intact() {
        let mk = |key: &str, adapter: &str, left: i32| MonitorInfo {
            device_key: key.into(),
            adapter_name: adapter.into(),
            rect: Rect::new(left, 0, left + 1920, 1080),
            work: Rect::new(left, 0, left + 1920, 1040),
            primary: left == 0,
            dpi: 96,
            scale_percent: 100,
        };
        let mut ms = vec![mk("SAME", r"\\.\DISPLAY1", 0), mk("SAME", r"\\.\DISPLAY2", 1920), mk("UNIQUE", r"\\.\DISPLAY3", 3840)];
        ensure_unique_keys(&mut ms);
        assert_eq!(ms[0].device_key, "SAME");
        assert_ne!(ms[1].device_key, ms[0].device_key);
        assert_eq!(ms[2].device_key, "UNIQUE");
    }

    /// A made-up EDID of the model `product`, with a serial number (`0`: none) and no serial text.
    fn edid(product: u8, number: u32) -> Vec<u8> {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&[0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0]);
        e[10] = product;
        e[12..16].copy_from_slice(&number.to_le_bytes());
        // (two of the four blocks are a name and a range, as in real ones: only a text block makes a serial)
        (e[75], e[93]) = (0xFC, 0xFD);
        e
    }

    /// The EDID with a serial text in one of its four blocks (`place`: 0 to 3).
    fn with_text(mut e: Vec<u8>, place: usize, text: &str) -> Vec<u8> {
        let block = &mut e[54 + 18 * place..][..18];
        block[..5].copy_from_slice(&[0, 0, 0, 0xFF, 0]);
        block[5..5 + text.len()].copy_from_slice(text.as_bytes());
        e
    }

    fn path(model: &str, port: u32) -> String {
        format!(r"\\?\DISPLAY#{model}#4&1a2b3c4d&0&UID{port}#{{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}}")
    }

    /// Where the monitor of `old` is now, with these monitors connected and these EDIDs kept by Windows (connected or not).
    fn moved(old: &str, connected: &[&str], kept: &[(&str, Vec<u8>)]) -> Option<String> {
        let ms: Vec<MonitorInfo> = connected.iter().map(|k| MonitorInfo { device_key: k.to_string(), adapter_name: String::new(), rect: Rect::default(), work: Rect::default(), primary: false, dpi: 96, scale_percent: 100 }).collect();
        moved_to(old, &ms, |key| kept.iter().find(|(k, _)| *k == key).map(|(_, e)| e.clone())).map(|m| m.device_key.clone())
    }

    #[test]
    fn a_monitor_is_found_again_on_another_port() {
        let paths = [path("ACR071A", 1), path("ACR071A", 2), path("DEL4321", 1), path("DEL4321", 2)];
        let [a1, a2, b1, b2] = paths.each_ref().map(|p| p.as_str());
        // to a port that was empty: by its serial number, or by its serial text
        for own in [edid(1, 77), with_text(edid(1, 0), 3, "AB12"), with_text(edid(1, 0x0101_0101), 3, "AB12")] {
            assert_eq!(moved(a1, &[a2], &[(a1, own.clone()), (a2, own)]), Some(a2.to_string()));
        }
        // two models that changed ports with each other: each is found, the one with no serial too (its old port is taken)
        let kept = [(a1, edid(1, 77)), (a2, edid(1, 77)), (b1, edid(2, 0)), (b2, edid(2, 0))];
        assert_eq!(moved(a1, &[a2, b1], &kept), Some(a2.to_string()));
        assert_eq!(moved(b2, &[a2, b1], &kept), Some(b1.to_string()));
        // with no serial and the old port empty it may be a twin that is switched off: not found, as before
        assert_eq!(moved(b2, &[b1], &kept), None);
        assert_eq!(moved(b2, &[b1], &[(b1, edid(2, 0x0101_0101)), (b2, edid(2, 0x0101_0101))]), None, "the filler is no serial");
    }

    #[test]
    fn a_monitor_is_known_by_who_it_is_and_not_by_the_whole_edid() {
        let paths = [path("ACR071A", 1), path("ACR071A", 2)];
        let [a1, a2] = paths.each_ref().map(|p| p.as_str());
        // the other port gives a longer EDID with other modes in the first block: the same monitor
        let mut long = edid(1, 77);
        long[40] = 9;
        long.resize(384, 7);
        assert_eq!(moved(a1, &[a2], &[(a1, edid(1, 77)), (a2, long)]), Some(a2.to_string()));
        // the serial text counts in each of the four blocks, and may stand in another block on the other port
        for place in 0..4 {
            let kept = [(a1, with_text(edid(1, 0), place, "AB12")), (a2, with_text(edid(1, 0), 3 - place, "AB12"))];
            assert_eq!(moved(a1, &[a2], &kept), Some(a2.to_string()), "block {place}");
        }
        // another serial text, another number, another week of making: another monitor
        assert_eq!(moved(a1, &[a2], &[(a1, with_text(edid(1, 77), 3, "AB12")), (a2, with_text(edid(1, 77), 3, "AB13"))]), None);
        assert_eq!(moved(a1, &[a2], &[(a1, edid(1, 77)), (a2, edid(1, 78))]), None);
        let mut later = edid(1, 77);
        later[16] = 30;
        assert_eq!(moved(a1, &[a2], &[(a1, edid(1, 77)), (a2, later)]), None);
        // a serial that one port gives and the other does not (the number, or the text): nobody can say, so it is not found
        assert_eq!(moved(a1, &[a2], &[(a1, edid(1, 77)), (a2, edid(1, 0))]), None);
        assert_eq!(moved(a1, &[a2], &[(a1, with_text(edid(1, 77), 3, "AB12")), (a2, edid(1, 77))]), None);
    }

    #[test]
    fn two_monitors_of_one_model_do_not_get_each_others_place() {
        let paths = [path("ACR071A", 1), path("ACR071A", 2), path("ACR071A", 3), path("DEL4321", 1)];
        let [a1, a2, a3, b1] = paths.each_ref().map(|p| p.as_str());
        // with serial numbers: the one on port 1 is off, its twin is not it; moved to port 3, it is found beside the twin
        let kept = [(a1, edid(1, 77)), (a2, edid(1, 78)), (a3, edid(1, 77))];
        assert_eq!(moved(a1, &[a2], &kept), None);
        assert_eq!(moved(a1, &[a2, a3], &kept), Some(a3.to_string()));
        // without: one of them off leaves its port empty; and with both on other ports nobody can say which is which
        let alike = [(a1, edid(1, 0)), (a2, edid(1, 0)), (a3, edid(1, 0)), (b1, edid(2, 5))];
        assert_eq!(moved(a1, &[a2], &alike), None);
        assert_eq!(moved(a1, &[a2, a3, b1], &alike), None);
        // nor does a monitor that Windows could not read, on the old port, make the twin the one that moved
        let unread = path("Default_Monitor", 1);
        assert_eq!(moved(a1, &[a2, unread.as_str()], &alike), None);
        // a serial text of spaces and zeros is a placeholder: twins with it are twins without a serial
        let blank = with_text(edid(1, 0), 3, "0000\n        ");
        assert_eq!(moved(a1, &[a2], &[(a1, blank.clone()), (a2, blank)]), None);
        // another model's EDID is never the same, whatever port it is on
        assert_eq!(moved(a1, &[b1], &alike), None);
    }

    #[test]
    fn a_monitor_windows_knows_nothing_of_is_not_found() {
        let paths = [path("ACR071A", 1), path("ACR071A", 2)];
        let [a1, a2] = paths.each_ref().map(|p| p.as_str());
        let own = edid(1, 77);
        // no entry for the old path, none for the new one, an EDID that is cut short, and a path that is no device path
        assert_eq!(moved(a1, &[a2], &[(a2, own.clone())]), None);
        assert_eq!(moved(a1, &[a2], &[(a1, own.clone())]), None);
        assert_eq!(moved(a1, &[a2], &[(a1, own[..20].to_vec()), (a2, own[..20].to_vec())]), None);
        assert_eq!(moved(r"\\.\DISPLAY2", &[a2], &[(r"\\.\DISPLAY2", own.clone()), (a2, own)]), None);
    }
}
