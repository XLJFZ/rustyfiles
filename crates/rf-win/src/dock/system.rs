//! What the dock needs to know about the screen, and how it learns that it changed: the primary monitor (its rectangle, work area
//! and DPI), the band the application desktop toolbar reserves at the bottom of it, and one hidden window that hears about every
//! change.
//!
//! [`DockSystem`] owns that hidden window on a thread of its own (a zero-size, never shown pop-up: the toolbar needs an owner, and
//! the messages that tell of display, DPI, work-area, theme and clock changes are broadcast to top-level windows, which a
//! message-only window would not get). It sends [`SystemEvent`]s to a callback on that thread; the app turns them into a re-read of
//! [`primary_monitor`] and a re-placement of the islands. Dropping it takes the reserved band back.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::band::{AppBarCalls, Applied, Band, MAX_REGISTER_TRIES, TrayId, announcement_is_restart};
use super::layout::{DockEdge, Rect, edge_axes, edge_axes_back, placement_area_on_edge};
use crate::shellhost::ShellMode;
use crate::shellhost::watch::{Cause, ModeWatch, Seen, SystemLook};

/// The primary monitor as the dock sees it, device px.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    /// The monitor handle (an `HMONITOR`).
    pub handle: isize,
    /// The whole monitor.
    pub rect: Rect,
    /// What is left of it after the Windows taskbar and other desktop toolbars (ours included, once it has reserved its band).
    pub work: Rect,
    /// Effective DPI of the monitor (96 = 100 %).
    pub dpi: u32,
}

impl MonitorInfo {
    /// Device px per logical px.
    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }
}

/// Makes the calling thread per-monitor DPI aware (v2) for as long as it lives, so that rectangles come back in device px whatever
/// the process was started as. GPUI's own process already is; this makes the functions here correct from any caller.
struct Aware(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT);

impl Aware {
    fn enter() -> Aware {
        use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
        Aware(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for Aware {
    fn drop(&mut self) {
        use windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext;
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

/// The calling thread per-monitor DPI aware until the returned guard is dropped (for the other files of this module).
pub(super) fn aware_thread() -> impl Drop {
    Aware::enter()
}

fn rect_of(r: windows::Win32::Foundation::RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

/// The primary monitor now. `None` only when Windows has no monitor to give (a session without a display).
pub fn primary_monitor() -> Option<MonitorInfo> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let _aware = Aware::enter();
    unsafe {
        // the primary monitor's top left corner is the origin of the virtual screen
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if hmon.is_invalid() {
            return None;
        }
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (0u32, 0u32);
        let dpi = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 { dx } else { 96 };
        Some(MonitorInfo { handle: hmon.0 as isize, rect: rect_of(mi.rcMonitor), work: rect_of(mi.rcWork), dpi })
    }
}

/// What changed on the system, for the dock to react to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEvent {
    /// The display configuration, the primary monitor's DPI or its work area changed (also: the Windows taskbar moved, hid itself or
    /// came back, another desktop toolbar came or went, our own band was set). Read [`primary_monitor`] again and re-place the islands.
    /// Coalesced: a burst of messages gives one event.
    LayoutChanged,
    /// The light / dark theme or the accent colour changed. Read [`crate::accent`] again.
    ThemeChanged,
    /// A full-screen application came to the front on the primary monitor (`true`) or left it (`false`).
    Fullscreen(bool),
    /// A window focus or size change arrived that may affect full-screen state on a secondary monitor
    /// (sent only while [`watch_all_monitors`] is on and the primary monitor's own state did not change).
    FullscreenHint,
    /// A window is on another monitor now (dragged, Win+Shift+Arrow, or moved by a program): a dock that shows only its own monitor's
    /// windows lists them again. The task list's events do not say this: the window keeps its place in the list.
    WindowChangedMonitor,
    /// The system time or time zone changed, or the machine woke up: show the clock again.
    TimeChanged,
    /// The shell window came, went or is another one (Explorer closed, restarted or replaced), and the mode is now this. Sent from the
    /// watch in [`crate::shellhost::watch`]; the receiver compares the mode with the one it knows to see whether the MODE changed.
    ShellChanged(ShellMode),
    /// A display woke from power-off, the machine resumed from sleep, or the display topology changed: glass surfaces that fell back
    /// while capture was unavailable should try again. Coalesced with [`SystemEvent::LayoutChanged`].
    DisplayWake,
}

#[derive(Default)]
struct Shared {
    /// The thickness the app wants reserved (`None`: no band), device px.
    want: Option<i32>,
    edge: DockEdge,
    /// The band the system granted.
    band: Option<Rect>,
}

/// The hidden window, the toolbar registration and the change watch. See the module docs.
pub struct DockSystem {
    hwnd: isize,
    shared: Arc<Mutex<Shared>>,
    fullscreen: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Signalled when the window thread has ended (so that dropping never waits for ever on a thread stuck in the shell).
    ended: std::sync::mpsc::Receiver<()>,
}

/// How long dropping waits for the window thread to take the band back and end.
const END_WAIT: Duration = Duration::from_secs(3);

/// The band the host took out of the work area ITSELF, with no shell to ask (see `shellhost/workarea.rs`). The islands float inside it
/// just like inside a granted band, so [`DockSystem::placement_area`] puts it back the same way. `None`: there is none.
static OWN_BAND: Mutex<Option<Rect>> = Mutex::new(None);

fn own_band() -> Option<Rect> {
    *OWN_BAND.lock().unwrap_or_else(|p| p.into_inner())
}

/// Tells the placement about a band the host took itself (or that it gave it back).
pub fn set_own_band(band: Option<Rect>) {
    let changed = {
        let mut g = OWN_BAND.lock().unwrap_or_else(|p| p.into_inner());
        let changed = *g != band;
        *g = band;
        changed
    };
    // the islands are placed from it, so they are placed again when it changed. (The work area's own change says so too, but a work
    // area that an earlier host left as wanted is adopted without any change, and the islands stayed above their band.)
    if changed {
        wake_system();
    }
}

// ---------------------------------------------------------------- the bottom edge while the taskbar hide is in force
//
// With `shell_hide_taskbar` on, the host hides Explorer's taskbar and TAKES THE BOTTOM EDGE: it sets the work area itself (the monitor
// less the dock's band) instead of leaving the hidden taskbar's strip in it (`rf_shellguard::tbwork`, `rf_win::taskbar_hide`). The dock
// has two parts in that: its placement works from the monitor's bottom edge, and its own desktop-toolbar registration with Explorer
// is GIVEN BACK and stays given back (a second band on top of the host's own). Both are one call here, [`take_edge`], and one back,
// [`give_back_edge`]; the registration is registered again when the edge is given back.

/// The dock's band while the host owns the bottom edge: the bottom strip of the primary monitor (empty when the dock reserves none).
static EDGE: Mutex<Option<Rect>> = Mutex::new(None);
/// The registration with Explorer is not to be held (the host owns the edge).
static APPBAR_SUPPRESSED: AtomicBool = AtomicBool::new(false);
/// Our registration with Explorer is held right now (kept by the system thread after every look).
static APPBAR_HELD: AtomicBool = AtomicBool::new(false);
/// The host has docks on the other monitors (or is about to): the 2 s tick then also looks at every monitor's rectangle, work area and
/// scale, so that a change of a monitor that is not the primary one (its scale, its resolution, its place) reaches the host too. Off, the
/// tick looks at the primary monitor only, as it always did.
static WATCH_ALL: AtomicBool = AtomicBool::new(false);

/// Switches the look at every monitor on or off (the host: a dock on every monitor is wanted).
pub fn watch_all_monitors(on: bool) {
    WATCH_ALL.store(on, Ordering::Relaxed);
}

/// The system window (0: there is none), so that the host's thread can wake it.
static SYSTEM_WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Coalesces bursts of full-screen wake hints into at most one queued `WM_CHECK_FULLSCREEN`.
static FS_CHECK_QUEUED: AtomicBool = AtomicBool::new(false);

/// Asks the dock system thread to re-check full-screen state immediately (coalesced, non-blocking).
pub fn check_fullscreen_now() {
    request_fullscreen_check();
}

fn request_fullscreen_check() {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
    let h = SYSTEM_WINDOW.load(Ordering::SeqCst);
    if h != 0 && !FS_CHECK_QUEUED.swap(true, Ordering::AcqRel) {
        // SAFETY: posting to a window of this process; if it is gone the post fails and nothing happens.
        if unsafe { PostMessageW(Some(HWND(h as *mut _)), WM_CHECK_FULLSCREEN, WPARAM(0), LPARAM(0)) }.is_err() {
            FS_CHECK_QUEUED.store(false, Ordering::Release);
        }
    }
}

fn edge_band() -> Option<Rect> {
    *EDGE.lock().unwrap_or_else(|p| p.into_inner())
}

fn wake_system() {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
    let h = SYSTEM_WINDOW.load(Ordering::SeqCst);
    if h != 0 {
        // SAFETY: posting to a window of this process; if it is gone the post fails and nothing happens.
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_RESERVE, WPARAM(0), LPARAM(0));
        }
    }
}

/// The host owns the bottom edge now: the dock's band is `band` (the bottom strip of the primary monitor), the islands are placed from
/// the monitor's bottom edge, and the registration with Explorer is given back and stays given back. Does NOT wait: [`appbar_held`]
/// turns false when the system thread has removed the registration. Telling it again only moves the strip.
pub fn take_edge(band: Rect) {
    *EDGE.lock().unwrap_or_else(|p| p.into_inner()) = Some(band);
    APPBAR_SUPPRESSED.store(true, Ordering::SeqCst);
    wake_system();
}

/// The host gives the edge back (the taskbar is shown again): the placement works from the work area again and the band is registered
/// with Explorer again. Does not wait. Safe when the edge was never taken.
pub fn give_back_edge() {
    let was = APPBAR_SUPPRESSED.swap(false, Ordering::SeqCst);
    let had = EDGE.lock().unwrap_or_else(|p| p.into_inner()).take().is_some();
    if was || had {
        wake_system();
    }
}

/// Whether the dock holds a desktop-toolbar registration with Explorer. False also when there is no dock system in this process.
pub fn appbar_held() -> bool {
    APPBAR_HELD.load(Ordering::SeqCst)
}

/// The window that holds our toolbar registration right now (0: none). Read by the panic hook, which can run on any thread.
static BAR_WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

// ---------------------------------------------------------------- the bands of the docks on the other monitors
//
// While Explorer's taskbar hides itself (`rf_shellguard::tbctl`, `explorer_keeps_bands`) the dock on every other monitor keeps a band
// of its own registered with Explorer, like the home dock's: Explorer then computes that monitor's work area itself and keeps it
// through every recomputation. A registration belongs to a window, so each of these bands has a hidden window of its own on the
// system thread; they tell the system window when Explorer moves them.

/// The bands wanted on the other monitors (device name, thickness in device px). Empty: none.
static OTHER_WANT: Mutex<Vec<(String, i32)>> = Mutex::new(Vec::new());
/// The windows that hold a registration for another monitor's band right now, for the panic hook.
static OTHER_BAR_WINDOWS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// The docks on the other monitors keep these bands registered with Explorer (an empty list: none; the registrations are given
/// back). Does not wait: the system thread registers, moves and removes them. Costs a lock and a comparison when nothing changed.
pub fn set_other_bands(bands: Vec<(String, i32)>) {
    let changed = {
        let mut g = OTHER_WANT.lock().unwrap_or_else(|p| p.into_inner());
        let changed = *g != bands;
        *g = bands;
        changed
    };
    if changed {
        wake_system();
    }
}

fn other_want() -> Vec<(String, i32)> {
    OTHER_WANT.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// One other monitor's band: its hidden window and its registration.
struct OtherBar {
    monitor: String,
    hwnd: isize,
    band: Band,
    recovery: BandRecovery,
}

// Explorer can lose just one appbar when a display reconnects, without restarting
// its main tray. The normal set-position retries then run out against a stale
// registration. Check the actual work area twice before renewing that one bar.
#[derive(Default)]
struct BandRecovery {
    missing: bool,
    next: Duration,
}

impl BandRecovery {
    fn due(&mut self, now: Duration, missing: bool) -> bool {
        let again = self.missing && missing && now >= self.next;
        self.missing = missing;
        if again {
            self.next = now + Duration::from_secs(30);
        }
        again
    }
}

fn band_missing(info: MonitorInfo, edge: DockEdge, thickness: i32) -> bool {
    use super::layout::edge_axes;
    let screen = edge_axes(info.rect, edge);
    let work = edge_axes(info.work, edge);
    thickness > 0 && screen.bottom - work.bottom < thickness
}

fn renew_lost_bands(ctx: &mut Ctx, displays: &[super::monitors::Display]) -> bool {
    if ctx.others.is_empty() || ctx.retry_armed || ctx.layout_pending || APPBAR_SUPPRESSED.load(Ordering::SeqCst) {
        return false;
    }
    let edge = ctx.shared().edge;
    let now = ctx.started.elapsed();
    let want = other_want();
    let mut renew = false;
    for o in &mut ctx.others {
        let display = displays.iter().find(|d| !d.primary && d.name == o.monitor);
        let size = want.iter().find(|(name, _)| *name == o.monitor);
        let missing = match (display, size) {
            (Some(d), Some((_, px))) => band_missing(d.info, edge, *px)
                && !ctx.fullscreen.load(Ordering::Relaxed) && !super::fullscreen::on_monitor(d.info.rect),
            _ => false,
        };
        if o.recovery.due(now, missing) {
            log::warn!("dock: renewing missing appbar on {}", o.monitor);
            o.band.announced();
            renew = true;
        }
    }
    renew
}

/// Which of the held bands go (their monitor is no longer wanted or no longer there) and which monitors need a new one. Pure, so that
/// the bookkeeping is a test: `held` and `present` are device names, `want` is the wish.
fn other_bands_plan(held: &[String], want: &[(String, i32)], present: &[String]) -> (Vec<String>, Vec<String>) {
    let wanted = |m: &String| want.iter().any(|(w, _)| w == m) && present.contains(m);
    let go: Vec<String> = held.iter().filter(|m| !wanted(m)).cloned().collect();
    let mut come: Vec<String> = Vec::new();
    for (m, _) in want {
        if present.contains(m) && !held.contains(m) && !come.contains(m) {
            come.push(m.clone());
        }
    }
    (go, come)
}

const WM_CHECK_FULLSCREEN: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 3;
const WM_RESERVE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;
/// The message the system sends the toolbar's window about toolbars (`uCallbackMessage`).
const WM_BAR: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;
const TIMER_POLL: usize = 1;
const TIMER_DEBOUNCE: usize = 2;
/// One shot: the toolbar registration is tried again after Explorer refused it right after its announcement.
const TIMER_RETRY: usize = 3;

/// Delays before retrying a failed or timed-out toolbar registration (31 s total, covering a slow Explorer sign-in; issue 777).
const RETRY_DELAYS_MS: [u32; 5] = [1_000, 2_000, 4_000, 8_000, 16_000];
const POLL_MS: u32 = 500;
const DEBOUNCE_MS: u32 = 150;

fn retry_delay_ms(tries: u8) -> u32 {
    RETRY_DELAYS_MS[usize::from(tries.saturating_sub(1)).min(RETRY_DELAYS_MS.len() - 1)]
}

struct Ctx {
    on_event: Box<dyn Fn(SystemEvent) + Send>,
    shared: Arc<Mutex<Shared>>,
    fullscreen: Arc<AtomicBool>,
    /// The toolbar registration and the band last granted (see `band.rs`).
    band: Band,
    /// Failed registrations since the last announcement or success.
    register_tries: u8,
    /// Failed secondary-monitor registrations since the last success or announcement.
    other_register_tries: u8,
    /// Whether `TIMER_RETRY` is currently armed (issue 777: pairs with `PROBE_PAUSED` so one retry round probes at most once).
    retry_armed: bool,
    /// The apply running now was started by `TIMER_RETRY`, not by a change of the screen or of the taskbar.
    retry_round: bool,
    /// The home band / the other monitors' bands gave up after [`MAX_REGISTER_TRIES`]: a retry round (armed by the other kind) does not
    /// start them over, only a real change does. Before this the two kinds shared the one timer and kept starting each other again
    /// every 16 s for good (seen after a Remote Desktop session changed the monitors, 2026-12-22).
    home_gave_up: bool,
    others_gave_up: bool,
    /// Whether the shell window is still the one the host saw (see `shellhost/watch.rs`).
    shell: ModeWatch,
    started: std::time::Instant,
    last_monitor: Option<MonitorInfo>,
    /// Every monitor as the last 2 s tick saw it (only kept while [`watch_all_monitors`] is on).
    last_all: Vec<MonitorInfo>,
    ticks: u32,
    layout_pending: bool,
    /// Explorer's taskbar window as it was when it took our registration (see [`announcement_is_restart`]).
    tray_at_registration: Option<TrayId>,
    /// The edge state the app was last told about, so that taking or giving back the edge is announced once.
    edge_seen: (bool, Option<Rect>, Option<Rect>),
    /// The bands of the docks on the other monitors that are registered with Explorer (see [`set_other_bands`]).
    others: Vec<OtherBar>,
    /// Whether `RegisterShellHookWindow` succeeded for this system window (deregistered on `WM_DESTROY`).
    shell_hooked: bool,
    /// Whether `GUID_CONSOLE_DISPLAY_STATE` last reported the console display turned off (`0`).
    display_off: bool,
    /// A display wake, system resume, or display topology change arrived and will emit [`SystemEvent::DisplayWake`] once `TIMER_DEBOUNCE` fires.
    wake_pending: bool,
    /// The band was not moved because a program was in full screen (see [`waits_for_fullscreen`]): done when it has left.
    band_deferred: bool,
}

impl Ctx {
    fn emit(&self, e: SystemEvent) {
        (self.on_event)(e);
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl DockSystem {
    /// Starts the hidden window and its thread. `on_event` runs on that thread (not the UI thread): hand the event over to the UI
    /// thread and return. It must not drop the `DockSystem`.
    pub fn start(on_event: impl Fn(SystemEvent) + Send + 'static) -> anyhow::Result<DockSystem> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let fullscreen = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel::<Result<isize, String>>();
        let (s2, f2) = (shared.clone(), fullscreen.clone());
        let (end_tx, ended) = std::sync::mpsc::channel::<()>();
        install_panic_cleanup();
        let thread = std::thread::Builder::new().name("rf-dock-system".into()).spawn(move || {
            let ctx = Box::new(Ctx {
                on_event: Box::new(on_event),
                shared: s2,
                fullscreen: f2,
                band: Band::new(),
                register_tries: 0,
                other_register_tries: 0,
                retry_armed: false,
                retry_round: false,
                home_gave_up: false,
                others_gave_up: false,
                shell: ModeWatch::new(&SystemLook),
                started: std::time::Instant::now(),
                last_monitor: None,
                last_all: Vec::new(),
                ticks: 0,
                layout_pending: false,
                tray_at_registration: None,
                edge_seen: (false, None, None),
                others: Vec::new(),
                shell_hooked: false,
                display_off: false,
                wake_pending: false,
                band_deferred: false,
            });
            run(ctx, tx);
            let _ = end_tx.send(());
        })?;
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(hwnd)) => Ok(DockSystem { hwnd, shared, fullscreen, thread: Some(thread), ended }),
            Ok(Err(e)) => Err(anyhow::anyhow!(e)),
            Err(e) => Err(anyhow::anyhow!("the dock's system window did not start: {e}")),
        }
    }

    /// Asks the system to keep `thickness_px` (device px, see [`super::layout::reserved_thickness`]) free above the bottom of the
    /// primary monitor: maximised windows then stop above the band. Registers the toolbar the first time and moves it afterwards.
    /// Asynchronous: a [`SystemEvent::LayoutChanged`] follows when the work area has changed.
    pub fn reserve(&self, thickness_px: i32) {
        self.reserve_on(Some(thickness_px), DockEdge::Bottom);
    }

    /// Keep the selected edge free, or release the band when the thickness is absent.
    pub fn reserve_on(&self, thickness_px: Option<i32>, edge: DockEdge) {
        {
            let mut shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
            shared.want = thickness_px.map(|t| t.max(1));
            shared.edge = edge;
        }
        self.post_reserve();
    }

    /// Gives the band back (the toolbar is unregistered). The dock then only floats.
    pub fn release(&self) {
        self.shared.lock().unwrap_or_else(|p| p.into_inner()).want = None;
        self.post_reserve();
    }

    fn post_reserve(&self) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_RESERVE, WPARAM(0), LPARAM(0));
        }
    }

    /// The band the system granted, if any.
    pub fn band(&self) -> Option<Rect> {
        self.shared.lock().unwrap_or_else(|p| p.into_inner()).band
    }

    /// The area to place the islands in: the primary monitor's work area with this toolbar's band put back (see
    /// [`placement_area`]). `None` without a monitor.
    pub fn placement_area(&self) -> Option<(MonitorInfo, Rect)> {
        let m = primary_monitor()?;
        let shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
        let band = edge_band().or(shared.band).or(own_band());
        // The active band may still belong to the previous edge during a change: its SHAPE tells the orientation (tall or wide),
        // and within that orientation the edge the dock now stands at (`shared.edge`) tells which side — the shape alone cannot
        // tell left from right or top from bottom. Before `shared.edge` was ever set on this orientation it keeps the old default.
        let edge = band.map_or(shared.edge, |b| {
            let vertical = b.width() < b.height();
            match (vertical, shared.edge) {
                (true, e @ (DockEdge::Left | DockEdge::Right)) => e,
                (true, _) => DockEdge::Right,
                (false, e @ (DockEdge::Bottom | DockEdge::Top)) => e,
                (false, _) => DockEdge::Bottom,
            }
        });
        Some((m, placement_area_on_edge(m.work, band, m.rect, edge)))
    }

    /// The last known state of the full-screen check (kept up to date by the watch).
    pub fn fullscreen(&self) -> bool {
        self.fullscreen.load(Ordering::Relaxed)
    }
}

impl Drop for DockSystem {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.thread.take()
            && t.thread().id() != std::thread::current().id()
        {
            // The window thread makes synchronous calls to Explorer (the toolbar messages). With Explorer hung they never return,
            // and the dock must still be able to end: wait a while, then leave the thread to die with the process.
            if !matches!(self.ended.recv_timeout(END_WAIT), Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
                let _ = t.join();
            } else {
                log::warn!("dock: the system window did not end in {END_WAIT:?}; the toolbar band may stay until Explorer notices");
            }
        }
    }
}

/// If the dock panics (the release build then aborts, and no destructor runs) the toolbar band is given back first, from the panic
/// hook. Installed once; the hook that was there (the crash log) still runs after it.
fn install_panic_cleanup() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            remove_registered_bar();
            previous(info);
        }));
    });
}

/// `ABM_REMOVE` for the window that holds a registration, if any. Safe to call from any thread and more than once.
fn remove_registered_bar() {
    let h = BAR_WINDOW.swap(0, Ordering::SeqCst);
    if h != 0 {
        let mut d = bar_data(windows::Win32::Foundation::HWND(h as *mut _));
        unsafe { remove_bar_message(&mut d) };
    }
    // (try_lock: the hook may run on the thread that holds the list)
    let others = OTHER_BAR_WINDOWS.try_lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
    for h in others {
        let mut d = bar_data(windows::Win32::Foundation::HWND(h as *mut _));
        unsafe { remove_bar_message(&mut d) };
    }
}

/// The id of the broadcast message Explorer sends every top-level window when its taskbar is (re)created: after it crashed or was
/// restarted it has forgotten every application toolbar.
fn taskbar_created() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(windows::core::w!("TaskbarCreated")) })
}

/// The registered `"SHELLHOOK"` message delivered by `RegisterShellHookWindow` for top-level activation and full-screen changes.
fn shellhook_msg() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(windows::core::w!("SHELLHOOK")) })
}

// ---------------------------------------------------------------- the toolbar messages, straight to Explorer
//
// WHY NOT `SHAppBarMessage`. It sends to the FIRST window of class `Shell_TrayWnd`, and while the tray host runs that window is ours,
// in this very process; the host passes every message on to Explorer. For the messages that ask for an answer (`ABM_QUERYPOS`,
// `ABM_SETPOS`) that did not work from this process: measured on 2026-12-04, they came back at once with the rectangle that was sent and
// Explorer changed nothing (a band registered above the visible taskbar stayed there when the taskbar hid itself: 48 px of nothing above
// the dock; a changed thickness was never taken). The same calls from another program through the same host worked, and so did the
// dock's own when a relay of ANOTHER process stood in front. Why this process's are lost was not found (shell32 allocates the answer's
// memory in the process that owns the window it found, which here is the sender itself). So the dock does not go through its own
// window: it builds the request as shell32 does (`tray_wire::appbar`) and sends it to Explorer's own taskbar window, with a time limit
// (shell32 waits for ever, and this thread must be able to end).

thread_local! {
    /// Explorer's own taskbar window and its process, as last found (looked up again when the window is no longer that process's).
    static EXPLORER_TRAY: std::cell::Cell<Option<(isize, u32)>> = const { std::cell::Cell::new(None) };
    /// Set on the dock system thread after a `DIRECT == 0` probe times out so the rest of the retry round skips probing until
    /// `TIMER_RETRY` fires (issue 777: at most one `BAR_SEND_MS` wait per retry round across all monitors and messages).
    static PROBE_PAUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn probe_paused() -> bool {
    PROBE_PAUSED.with(std::cell::Cell::get)
}

fn set_probe_paused(paused: bool) {
    PROBE_PAUSED.with(|c| c.set(paused));
}

/// How long one toolbar message may take. Explorer answers in a millisecond or two; one that hangs must not hold the dock's thread.
const BAR_SEND_MS: u32 = 4000;

fn explorer_tray() -> Option<(isize, u32)> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    if let Some((hwnd, pid)) = EXPLORER_TRAY.with(std::cell::Cell::get) {
        let mut now = 0u32;
        // SAFETY: reads the owner of a window handle; a handle that is gone gives 0.
        if unsafe { GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut now)) } != 0 && now == pid {
            return Some((hwnd, pid));
        }
    }
    let found = explorer_tray_id().map(|t| (t.hwnd, t.pid));
    EXPLORER_TRAY.with(|c| c.set(found));
    found
}

/// Result of one direct `WM_COPYDATA` (`DW_APPBAR`) send to Explorer's taskbar window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SendOutcome {
    /// Explorer received and answered the message (`SendMessageTimeoutW` returned non-zero).
    Answered(usize),
    /// Explorer did not take the message in time (busy at sign-in, hung, or shared memory could not be allocated).
    TimedOut,
}

/// What [`bar_message`] should do with direct `DW_APPBAR` messaging on this Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirectDecision {
    UseDirect,
    UseShell32,
    RetryLater,
}

/// Whether Explorer on this Windows answers a request built here (0: not asked yet, 1: yes, 2: no). The layout of the request is read
/// from Windows 11; a Windows that does not understand it must not lose the dock's band, so the first use asks a question that
/// changes nothing (where the taskbar is) and looks at the answer.
///
/// WHY TIMEOUT DOES NOT SET 2 (issue 777): at Windows sign-in Explorer can take more than 4 s to finish starting, so the first
/// `ABM_GETTASKBARPOS` probe times out (`TimedOut`). Marking direct messaging unsupported on a timeout permanently fell back to
/// `SHAppBarMessage`, whose `ABM_QUERYPOS`/`ABM_SETPOS` replies are lost while the tray host owns the first `Shell_TrayWnd`,
/// leaving every monitor without a reserved band for the whole session. Only a real answer from Explorer that did not fill a valid
/// taskbar rectangle sets 2; a timeout keeps 0 so the next retry probes again once Explorer is ready.
static DIRECT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Pure state transition for [`DIRECT`] and the dock thread's per-round probe pause: `(next_direct, next_paused, decision)`.
fn decide_direct(current: u8, paused: bool, probe: Option<(SendOutcome, bool)>) -> (u8, bool, DirectDecision) {
    match current {
        1 => (1, false, DirectDecision::UseDirect),
        2 => (2, false, DirectDecision::UseShell32),
        _ if paused => (0, true, DirectDecision::RetryLater),
        _ => match probe {
            Some((SendOutcome::Answered(ans), sane)) if ans != 0 && sane => (1, false, DirectDecision::UseDirect),
            Some((SendOutcome::Answered(_), _)) => (2, false, DirectDecision::UseShell32),
            Some((SendOutcome::TimedOut, _)) | None => (0, true, DirectDecision::RetryLater),
        },
    }
}

/// Whether [`remove_registered_bar`] should try sending `ABM_REMOVE` directly to Explorer first (only when direct messaging is
/// already confirmed and Explorer has a taskbar window); otherwise it falls back to `SHAppBarMessage` so closing never skips removal
/// (issue 777).
fn removal_tries_direct(direct_state: u8, has_explorer_tray: bool) -> bool {
    direct_state == 1 && has_explorer_tray
}

/// A taskbar rectangle that can be one: not empty.
fn sane_taskbar_rect(rc: &windows::Win32::Foundation::RECT) -> bool {
    rc.right > rc.left && rc.bottom > rc.top
}

fn direct_decision(tray: isize, pid: u32, use_pause: bool) -> DirectDecision {
    let cur = DIRECT.load(Ordering::Relaxed);
    let paused = use_pause && probe_paused();
    if cur == 1 || cur == 2 || paused {
        let (_, next_paused, decision) = decide_direct(cur, paused, None);
        if use_pause {
            set_probe_paused(next_paused);
        }
        return decision;
    }
    let mut d = windows::Win32::UI::Shell::APPBARDATA { cbSize: size_of::<windows::Win32::UI::Shell::APPBARDATA>() as u32, ..Default::default() };
    // SAFETY: a read-only question; `d` is ours.
    let outcome = unsafe { send_to_explorer(tray, pid, windows::Win32::UI::Shell::ABM_GETTASKBARPOS, &mut d) };
    let (next, next_paused, decision) = decide_direct(cur, false, Some((outcome, sane_taskbar_rect(&d.rc))));
    if next != cur {
        if next == 2 {
            log::warn!("dock: Explorer did not answer a toolbar message sent to it directly on this Windows; shell32's own call is used");
        }
        DIRECT.store(next, Ordering::Relaxed);
    }
    if use_pause {
        set_probe_paused(next_paused);
    }
    decision
}

/// One toolbar message for the window in `d`; `d` takes the answer of the messages that have one. The return value is Explorer's
/// (0: refused, not delivered in time, or no answer could be read). Sent to Explorer's own taskbar window when there is one and this
/// Windows answers such a request ([`direct_decision`]); on a transient timeout returns 0 and pauses further probes until
/// `TIMER_RETRY` fires so one retry round waits at most `BAR_SEND_MS` once.
unsafe fn bar_message(msg: u32, d: &mut windows::Win32::UI::Shell::APPBARDATA) -> usize {
    match explorer_tray() {
        Some((tray, pid)) => match direct_decision(tray, pid, true) {
            DirectDecision::UseDirect => match unsafe { send_to_explorer(tray, pid, msg, d) } {
                SendOutcome::Answered(v) => v,
                SendOutcome::TimedOut => 0,
            },
            DirectDecision::UseShell32 => unsafe { windows::Win32::UI::Shell::SHAppBarMessage(msg, d) },
            DirectDecision::RetryLater => 0,
        },
        None => unsafe { windows::Win32::UI::Shell::SHAppBarMessage(msg, d) },
    }
}

/// `ABM_REMOVE` on shutdown/panic: uses direct messaging only when already confirmed (`DIRECT == 1`), falling back to
/// `SHAppBarMessage` whenever the direct path cannot be used or times out so a band is never left reserved on exit (issue 777).
unsafe fn remove_bar_message(d: &mut windows::Win32::UI::Shell::APPBARDATA) {
    let tray = explorer_tray();
    if removal_tries_direct(DIRECT.load(Ordering::Relaxed), tray.is_some())
        && let Some((tray, pid)) = tray
        && matches!(unsafe { send_to_explorer(tray, pid, windows::Win32::UI::Shell::ABM_REMOVE, d) }, SendOutcome::Answered(_))
    {
        return;
    }
    unsafe { windows::Win32::UI::Shell::SHAppBarMessage(windows::Win32::UI::Shell::ABM_REMOVE, d) };
}

/// Sends a taskbar-state `ABM_*` message (`ABM_GETSTATE`, `ABM_SETSTATE`) directly to Explorer's real taskbar window (never our
/// own tray host's `Shell_TrayWnd`, issue 777). Returns `None` when Explorer has no taskbar window or did not answer in time.
pub(crate) fn explorer_state_message(msg: u32, lparam: isize) -> Option<usize> {
    let (tray, pid) = explorer_tray()?;
    let mut d = windows::Win32::UI::Shell::APPBARDATA {
        cbSize: size_of::<windows::Win32::UI::Shell::APPBARDATA>() as u32,
        hWnd: windows::Win32::Foundation::HWND(tray as *mut _),
        lParam: windows::Win32::Foundation::LPARAM(lparam),
        ..Default::default()
    };
    match direct_decision(tray, pid, false) {
        DirectDecision::UseDirect => match unsafe { send_to_explorer(tray, pid, msg, &mut d) } {
            SendOutcome::Answered(v) => Some(v),
            SendOutcome::TimedOut => None,
        },
        DirectDecision::UseShell32 => Some(unsafe { windows::Win32::UI::Shell::SHAppBarMessage(msg, &mut d) }),
        DirectDecision::RetryLater => None,
    }
}

/// The request as shell32 builds it, to the taskbar window `tray` of process `pid`.
unsafe fn send_to_explorer(tray: isize, pid: u32, msg: u32, d: &mut windows::Win32::UI::Shell::APPBARDATA) -> SendOutcome {
    use crate::tray_wire::appbar::{ABD_LEN, AbMessage, AppBarLayout, AppBarRequest, reply};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::UI::Shell::{ABM_GETTASKBARPOS, ABM_QUERYPOS, ABM_SETPOS, SHAllocShared, SHFreeShared, SHLockShared, SHUnlockShared};
    use windows::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA};
    let mut req = AppBarRequest {
        layout: AppBarLayout::V3,
        abd_cb_size: ABD_LEN as u32,
        hwnd: d.hWnd.0 as usize as u32,
        callback_message: d.uCallbackMessage,
        edge: d.uEdge,
        rect: crate::tray_wire::Rect { left: d.rc.left, top: d.rc.top, right: d.rc.right, bottom: d.rc.bottom },
        lparam: d.lParam.0 as i64,
        message: AbMessage::from_u32(msg),
        shared_memory: 0,
        // (the process that owns the tray window, as shell32 writes it: the memory for the answer is allocated there)
        source_pid: pid,
        trailing_len: 0,
    };
    let wants_answer = matches!(msg, ABM_QUERYPOS | ABM_SETPOS | ABM_GETTASKBARPOS);
    let shared = if wants_answer {
        let abd = req.encode();
        // SAFETY: `abd` holds at least ABD_LEN bytes; the function copies them into a block of Explorer's.
        let h = unsafe { SHAllocShared(Some(abd.as_ptr() as *const _), ABD_LEN as u32, pid) };
        if h.is_invalid() {
            return SendOutcome::TimedOut;
        }
        req.shared_memory = h.0 as isize as i64;
        Some(h)
    } else {
        None
    };
    let block = req.encode();
    let cds = COPYDATASTRUCT { dwData: crate::tray_wire::DW_APPBAR, cbData: block.len() as u32, lpData: block.as_ptr() as *mut _ };
    let mut answer = 0usize;
    // SAFETY: `cds` and `block` live until the call returns; the system copies them for the receiver.
    let sent = unsafe { SendMessageTimeoutW(HWND(tray as *mut _), WM_COPYDATA, WPARAM(d.hWnd.0 as usize), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, BAR_SEND_MS, Some(&mut answer)) };
    if let Some(h) = shared {
        if sent.0 != 0 {
            // SAFETY: the block was made above with ABD_LEN bytes; it is read while locked and given back.
            unsafe {
                let p = SHLockShared(h, pid);
                if p.is_null() {
                    answer = 0;
                } else {
                    if let Some((edge, rc)) = reply(std::slice::from_raw_parts(p as *const u8, ABD_LEN)) {
                        d.uEdge = edge;
                        d.rc = windows::Win32::Foundation::RECT { left: rc.left, top: rc.top, right: rc.right, bottom: rc.bottom };
                    }
                    let _ = SHUnlockShared(p);
                }
            }
        }
        // SAFETY: frees the block made above (also when Explorer did not answer: it cannot write into it later).
        unsafe {
            let _ = SHFreeShared(h, pid);
        }
    }
    if sent.0 == 0 {
        log::warn!("dock: Explorer did not take a toolbar message ({}) in {BAR_SEND_MS} ms", AbMessage::from_u32(msg).name());
        EXPLORER_TRAY.with(|c| c.set(None));
        return SendOutcome::TimedOut;
    }
    SendOutcome::Answered(answer)
}

/// The toolbar message block of `SHAppBarMessage`, for this window.
fn bar_data(hwnd: windows::Win32::Foundation::HWND) -> windows::Win32::UI::Shell::APPBARDATA {
    windows::Win32::UI::Shell::APPBARDATA { cbSize: size_of::<windows::Win32::UI::Shell::APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_BAR, ..Default::default() }
}

/// The real toolbar calls: messages to Explorer's taskbar window (`SHAppBarMessage`), for this window.
/// The rectangles of Explorer's taskbars on the secondary monitors (`Shell_SecondaryTrayWnd`), shown or not.
fn secondary_taskbars() -> Vec<Rect> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowRect};
    use windows::core::w;
    let mut out = Vec::new();
    let mut after: Option<HWND> = None;
    for _ in 0..16 {
        let Ok(h) = (unsafe { FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) }) else { break };
        if h.0.is_null() {
            break;
        }
        let mut r = RECT::default();
        if unsafe { GetWindowRect(h, &mut r) }.is_ok() {
            out.push(Rect::new(r.left, r.top, r.right, r.bottom));
        }
        after = Some(h);
    }
    out
}

/// What Explorer offered a band on another monitor (`got`, for the whole `asked` monitor), with the cut of that monitor's own taskbar
/// given back: the side at the dock's edge is put back to the monitor's edge when it was cut by exactly the thickness of a taskbar that
/// stands across that monitor (its rectangle, shown or slid away, overlaps it along the edge). Any other cut (another program's
/// toolbar) is kept. Pure.
fn untrim_autohidden(asked: Rect, got: Rect, bars: &[Rect], edge: DockEdge) -> Rect {
    // (in the dock's own axes its edge is always the bottom: one rule for the four edges)
    let (a, g) = (edge_axes(asked, edge), edge_axes(got, edge));
    let cut = a.bottom - g.bottom;
    let across = |b: &Rect| b.left < a.right && b.right > a.left && b.width() >= a.width() / 2;
    if cut <= 0 || !bars.iter().map(|b| edge_axes(*b, edge)).any(|b| across(&b) && (b.height() - cut).abs() <= 1) {
        return got;
    }
    edge_axes_back(Rect { bottom: a.bottom, ..g }, edge)
}

struct RealBar {
    hwnd: windows::Win32::Foundation::HWND,
    edge: DockEdge,
    /// The band of a dock on another monitor (its window is kept in the list of those, not as the home dock's).
    other: bool,
}

impl RealBar {
    fn home(hwnd: windows::Win32::Foundation::HWND, edge: DockEdge) -> RealBar {
        RealBar { hwnd, edge, other: false }
    }

    fn note(&self, held: bool) {
        let h = self.hwnd.0 as isize;
        if self.other {
            let mut g = OTHER_BAR_WINDOWS.lock().unwrap_or_else(|p| p.into_inner());
            g.retain(|x| *x != h);
            if held {
                g.push(h);
            }
        } else {
            BAR_WINDOW.store(if held { h } else { 0 }, Ordering::SeqCst);
        }
    }
}

impl AppBarCalls for RealBar {
    fn register(&mut self) -> bool {
        let mut d = bar_data(self.hwnd);
        if unsafe { bar_message(windows::Win32::UI::Shell::ABM_NEW, &mut d) } == 0 {
            return false;
        }
        self.note(true);
        true
    }

    fn query(&mut self, edge: Rect) -> Rect {
        let mut d = bar_data(self.hwnd);
        d.uEdge = match self.edge {
            DockEdge::Bottom => windows::Win32::UI::Shell::ABE_BOTTOM,
            DockEdge::Top => windows::Win32::UI::Shell::ABE_TOP,
            DockEdge::Right => windows::Win32::UI::Shell::ABE_RIGHT,
            DockEdge::Left => windows::Win32::UI::Shell::ABE_LEFT,
        };
        d.rc = windows::Win32::Foundation::RECT { left: edge.left, top: edge.top, right: edge.right, bottom: edge.bottom };
        unsafe { bar_message(windows::Win32::UI::Shell::ABM_QUERYPOS, &mut d) };
        let got = rect_of(d.rc);
        // Explorer keeps the room of its taskbar on a SECONDARY monitor out of what it offers there even while that taskbar hides itself
        // (measured: the primary is offered down to its bottom edge, the second monitor 48 px less, its taskbar's height), and the band
        // of the dock there stood a taskbar's height above the monitor's edge. A taskbar that hides itself holds no room: that cut is
        // given back. Only a cut of exactly the height of that monitor's own taskbar, and only while it hides itself.
        if self.other && crate::taskbar_autohide::get() == Some(true) {
            return untrim_autohidden(edge, got, &secondary_taskbars(), self.edge);
        }
        got
    }

    fn set_pos(&mut self, rc: Rect) {
        let mut d = bar_data(self.hwnd);
        d.uEdge = match self.edge {
            DockEdge::Bottom => windows::Win32::UI::Shell::ABE_BOTTOM,
            DockEdge::Top => windows::Win32::UI::Shell::ABE_TOP,
            DockEdge::Right => windows::Win32::UI::Shell::ABE_RIGHT,
            DockEdge::Left => windows::Win32::UI::Shell::ABE_LEFT,
        };
        d.rc = windows::Win32::Foundation::RECT { left: rc.left, top: rc.top, right: rc.right, bottom: rc.bottom };
        unsafe { bar_message(windows::Win32::UI::Shell::ABM_SETPOS, &mut d) };
    }

    fn remove(&mut self) {
        let mut d = bar_data(self.hwnd);
        unsafe { bar_message(windows::Win32::UI::Shell::ABM_REMOVE, &mut d) };
        self.note(false);
    }
}

/// Whether the band stays as it is for now. An exclusive full-screen game switches the resolution, and moving the band for the new
/// one changes the work area under it a second or so later: some games answer by dropping to a small window in the top left corner
/// (issue 5832). Only a band already held waits; the first registration and giving the band back go through.
fn waits_for_fullscreen(held: bool, wanted: bool, fullscreen: bool) -> bool {
    held && wanted && fullscreen
}

/// Brings the band in line with what the app wants (see `band.rs` for the rules) and tells the app when it changed.
unsafe fn apply_reservation(hwnd: windows::Win32::Foundation::HWND, ctx: &mut Ctx) {
    use windows::Win32::UI::WindowsAndMessaging::SetTimer;
    // If a previous probe already timed out and `TIMER_RETRY` is waiting, skip consuming extra retries on intervening events.
    let paused_before = probe_paused() && ctx.retry_armed;
    // While the host owns the bottom edge no band is registered (the host sets the work area itself): the wish is "none".
    // Nor while the host keeps the band itself with no shell at all (`set_own_band`): there is no taskbar to register with, our tray
    // host passes the message on to an Explorer that is not there, and every `ABM_NEW` was refused (and retried) for nothing.
    let host_owns = own_band().is_some();
    let (want, edge) = {
        let shared = ctx.shared();
        (if APPBAR_SUPPRESSED.load(Ordering::SeqCst) || host_owns { None } else { shared.want }, shared.edge)
    };
    if !ctx.retry_round {
        ctx.home_gave_up = false;
        ctx.others_gave_up = false;
    }
    if want.is_none() {
        ctx.register_tries = 0;
    }
    ctx.band_deferred = waits_for_fullscreen(ctx.band.registered(), want.is_some(), super::fullscreen::on_primary() || super::fullscreen::game_is_starting());
    if ctx.band_deferred {
        return;
    }
    let view = primary_monitor().map(|m| (m.rect, m.work));
    let applied = ctx.band.apply_on(&mut RealBar::home(hwnd, edge), want, view, edge);
    APPBAR_HELD.store(ctx.band.registered(), Ordering::SeqCst);
    if !ctx.band.registered() {
        ctx.tray_at_registration = None;
        let stale = ctx.shared().band.take().is_some();
        if stale && applied != Applied::Released {
            ctx.emit(SystemEvent::LayoutChanged);
        }
    }
    match applied {
        Applied::Set(granted) => {
            if ctx.register_tries > 0 {
                log::info!("dock: reserved {granted:?} after {} retry(s)", ctx.register_tries);
            }
            ctx.register_tries = 0;
            if ctx.tray_at_registration.is_none() {
                ctx.tray_at_registration = explorer_tray_id();
            }
            ctx.shared().band = Some(granted);
            log::debug!("dock: reserved {granted:?}");
            ctx.emit(SystemEvent::LayoutChanged);
        }
        Applied::Released => {
            ctx.shared().band = None;
            ctx.emit(SystemEvent::LayoutChanged);
        }
        Applied::RegisterFailed => {
            if !paused_before && !(ctx.retry_round && ctx.home_gave_up) {
                ctx.register_tries += 1;
                if ctx.register_tries < MAX_REGISTER_TRIES {
                    let delay = retry_delay_ms(ctx.register_tries);
                    log::debug!("dock: the desktop toolbar was refused (try {}), again in {delay} ms", ctx.register_tries);
                    if !ctx.retry_armed {
                        unsafe { SetTimer(Some(hwnd), TIMER_RETRY, delay, None) };
                        ctx.retry_armed = true;
                    }
                } else {
                    log::warn!("dock: the desktop toolbar could not be registered ({} tries); it is tried again at the next change of the screen or of the taskbar", ctx.register_tries);
                    ctx.register_tries = 0;
                    ctx.home_gave_up = true;
                }
            }
        }
        Applied::Unchanged => {}
    }
    unsafe { apply_other_bands(hwnd, ctx, edge, paused_before) };
    // Keep the probe paused only while `TIMER_RETRY` is armed to wake us; once retries finish (or succeed) a later screen or
    // taskbar change may probe again.
    if !ctx.retry_armed {
        set_probe_paused(false);
    }
}

/// Brings the bands of the docks on the other monitors in line with the wish ([`set_other_bands`]): a hidden window and a
/// registration for each wanted monitor that is there, none for the others. Called wherever the home band is looked at (the wish
/// changed, Explorer moved a toolbar, the screens changed, Explorer started again).
unsafe fn apply_other_bands(system: windows::Win32::Foundation::HWND, ctx: &mut Ctx, edge: DockEdge, paused_before: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, SetTimer};
    // While the host owns the edges it sets these monitors' work areas itself: no band is registered.
    let want = if APPBAR_SUPPRESSED.load(Ordering::SeqCst) || own_band().is_some() { Vec::new() } else { other_want() };
    if want.is_empty() {
        ctx.other_register_tries = 0;
    }
    if want.is_empty() && ctx.others.is_empty() {
        return;
    }
    let displays = super::monitors::displays();
    let present: Vec<String> = displays.iter().filter(|d| !d.primary).map(|d| d.name.clone()).collect();
    let held: Vec<String> = ctx.others.iter().map(|o| o.monitor.clone()).collect();
    let (go, come) = other_bands_plan(&held, &want, &present);
    let mut changed = false;
    for m in &go {
        if let Some(i) = ctx.others.iter().position(|o| o.monitor == *m) {
            let mut o = ctx.others.remove(i);
            let hwnd = windows::Win32::Foundation::HWND(o.hwnd as *mut _);
            if o.band.apply(&mut RealBar { hwnd, edge, other: true }, None, None) == Applied::Released {
                changed = true;
            }
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            log::debug!("dock: the band on {m} is given back");
        }
    }
    for m in come {
        match unsafe { other_bar_window(system) } {
            Some(hwnd) => ctx.others.push(OtherBar { monitor: m, hwnd, band: Band::new(), recovery: BandRecovery::default() }),
            None => log::warn!("dock: no window for the band on {m}; that monitor's work area stays as it is"),
        }
    }
    let mut refused = false;
    for o in ctx.others.iter_mut() {
        let Some(thickness) = want.iter().find(|(m, _)| *m == o.monitor).map(|(_, t)| (*t).max(1)) else { continue };
        let Some(d) = displays.iter().find(|d| d.name == o.monitor) else { continue };
        let hwnd = windows::Win32::Foundation::HWND(o.hwnd as *mut _);
        match o.band.apply_on(&mut RealBar { hwnd, edge, other: true }, Some(thickness), Some((d.info.rect, d.info.work)), edge) {
            Applied::Set(granted) => {
                log::debug!("dock: reserved {granted:?} on {}", o.monitor);
                changed = true;
            }
            Applied::RegisterFailed => refused = true,
            Applied::Released => changed = true,
            Applied::Unchanged => {}
        }
    }
    if changed {
        ctx.emit(SystemEvent::LayoutChanged);
    }
    if refused {
        if !paused_before && !(ctx.retry_round && ctx.others_gave_up) {
            ctx.other_register_tries += 1;
            if ctx.other_register_tries < MAX_REGISTER_TRIES {
                let delay = retry_delay_ms(ctx.other_register_tries);
                if !ctx.retry_armed {
                    unsafe { SetTimer(Some(system), TIMER_RETRY, delay, None) };
                    ctx.retry_armed = true;
                }
            } else {
                log::warn!("dock: a secondary monitor's toolbar could not be registered ({} tries); it is tried again at the next change of the screen or of the taskbar", ctx.other_register_tries);
                ctx.other_register_tries = 0;
                ctx.others_gave_up = true;
            }
        }
    } else {
        if ctx.other_register_tries > 0 && changed {
            log::info!("dock: secondary monitor bands reserved after {} retry(s)", ctx.other_register_tries);
        }
        ctx.other_register_tries = 0;
    }
}

/// A hidden window for one other monitor's band. Its only work is to pass Explorer's toolbar notifications on to the system window,
/// which looks at every band then.
unsafe fn other_bar_window(system: windows::Win32::Foundation::HWND) -> Option<isize> {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, GWLP_USERDATA, RegisterClassExW, SetWindowLongPtrW, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
    use windows::core::w;
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class = w!("RustyfilesDockBand");
        let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(other_bar_proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        // (registered again for every window: that failing the second time is fine)
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None).ok()?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, system.0 as isize);
        Some(hwnd.0 as isize)
    }
}

unsafe extern "system" fn other_bar_proc(hwnd: windows::Win32::Foundation::HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, GWLP_USERDATA, GetWindowLongPtrW, PostMessageW};
    unsafe {
        // ABN_STATECHANGE 0, ABN_POSCHANGED 1: the taskbar or another toolbar changed. Posted, not sent: Explorer waits for this answer.
        if msg == WM_BAR && wp.0 <= 1 {
            let system = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if system != 0 {
                let _ = PostMessageW(Some(HWND(system as *mut _)), WM_RESERVE, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

/// Explorer's own taskbar window right now (the one of class `Shell_TrayWnd` that Explorer owns): handle, owner, the owner's start
/// time. `None` when there is none or it cannot be told. A look through the list of windows, made only when an announcement or a
/// registration needs it.
fn explorer_tray_id() -> Option<TrayId> {
    let live = rf_shellguard::win::tbwin::list_taskbar_windows().ok()?;
    live.iter().find(|w| w.class == rf_shellguard::tbmodel::PRIMARY && w.explorer && w.start != 0).map(|w| TrayId { hwnd: w.handle, pid: w.pid, start: w.start })
}

/// The 2 s tick and the taskbar announcement ask the shell watch whether the shell window is another one; the app is told when it is.
fn watch_shell(ctx: &mut Ctx, cause: Cause) {
    let now = ctx.started.elapsed().as_millis() as u64;
    if let Seen::Changed { mode, mode_changed } = ctx.shell.check(&SystemLook, now, cause) {
        log::info!("shell host: the shell window changed, mode {}{}", mode.name(), if mode_changed { " (the mode changed)" } else { "" });
        ctx.emit(SystemEvent::ShellChanged(mode));
    }
    if ctx.shell.mode() == crate::shellhost::ShellMode::Shell {
        crate::shellhost::shellhook::ensure_taskman_if_missing();
    }
}

const HSHELL_WINDOWDESTROYED: usize = 2;
const HSHELL_WINDOWACTIVATED: usize = 4;
const HSHELL_RUDEAPPACTIVATED: usize = 0x8004;
/// Shell-hook notifications Windows sends when a top-level window enters (`0x35`) or leaves (`0x36`) full screen, including
/// borderless resize-only transitions and secondary monitors (even in shell mode without Explorer).
const HSHELL_FULLSCREEN_ENTER: usize = 0x0035;
const HSHELL_FULLSCREEN_EXIT: usize = 0x0036;
/// `HSHELL_MONITORCHANGED` (winuser.h): a window went to another monitor. Not sent for moves on one monitor.
const HSHELL_MONITORCHANGED: usize = 16;

/// Pure filter for `"SHELLHOOK"` messages on the system window: wakes full-screen checking only on activation, destruction,
/// or full-screen transitions (ignoring flashes, title redraws, and `HSHELL_GETMINRECT`).
fn shellhook_may_toggle_fullscreen(code: usize) -> bool {
    matches!(
        code,
        HSHELL_WINDOWDESTROYED
            | HSHELL_WINDOWACTIVATED
            | HSHELL_RUDEAPPACTIVATED
            | HSHELL_FULLSCREEN_ENTER
            | HSHELL_FULLSCREEN_EXIT
    )
}

unsafe extern "system" fn on_fullscreen_event(
    _hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    event: u32,
    hwnd: windows::Win32::Foundation::HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != 0 || id_child != 0 || hwnd.is_invalid() {
        return;
    }
    // (the switcher lists windows by last use: issue 2152)
    if event == windows::Win32::UI::WindowsAndMessaging::EVENT_SYSTEM_FOREGROUND {
        crate::switcher::mru::used(hwnd.0 as isize);
    }
    request_fullscreen_check();
}

/// Console display power states carried by `GUID_CONSOLE_DISPLAY_STATE` (`WM_POWERBROADCAST` / `PBT_POWERSETTINGCHANGE`).
const DISPLAY_POWER_OFF: u32 = 0;
const DISPLAY_POWER_ON: u32 = 1;

/// Reads the `u32` display power state from a `GUID_CONSOLE_DISPLAY_STATE` notification payload. Pure.
fn display_power_state(data: &[u8]) -> Option<u32> {
    let bytes: [u8; 4] = data.get(..4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

/// Updates `was_off` from a `GUID_CONSOLE_DISPLAY_STATE` payload and returns `true` only when the display transitioned from off to on.
///
/// Ignores the initial `On` notification Windows sends on registration and plain dim/undim transitions (`On -> Dimmed -> On`).
fn display_power_woke(was_off: &mut bool, state: u32) -> bool {
    match state {
        DISPLAY_POWER_OFF => {
            *was_off = true;
            false
        }
        DISPLAY_POWER_ON => std::mem::replace(was_off, false),
        _ => false,
    }
}

fn run(ctx: Box<Ctx>, tx: std::sync::mpsc::Sender<Result<isize, String>>) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Power::{RegisterPowerSettingNotification, UnregisterPowerSettingNotification};
    use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
    use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
        EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, GetMessageW, MSG, RegisterClassExW, RegisterShellHookWindow, SetTimer,
        TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::w;
    let _ = shellhook_msg();
    unsafe {
        let hinst = match GetModuleHandleW(None) {
            Ok(h) => h,
            Err(e) => {
                let _ = tx.send(Err(format!("module handle: {e}")));
                return;
            }
        };
        let class = w!("RustyfilesDockSystem");
        let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        // a second DockSystem in the same process registers the same class again: that failing is fine
        RegisterClassExW(&wc);
        let raw = Box::into_raw(ctx);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), Some(raw as *const _));
        let hwnd = match hwnd {
            Ok(h) => h,
            Err(e) => {
                drop(Box::from_raw(raw));
                let _ = tx.send(Err(format!("the dock's system window: {e}")));
                return;
            }
        };
        if RegisterShellHookWindow(hwnd).as_bool() {
            (&mut *raw).shell_hooked = true;
        }
        let display_power = RegisterPowerSettingNotification(HANDLE(hwnd.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        SetTimer(Some(hwnd), TIMER_POLL, POLL_MS, None);
        SYSTEM_WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
        // Event-driven full-screen detection on this existing message loop (zero new threads, no `EVENT_OBJECT_LOCATIONCHANGE`
        // so cursor/caret motion never wakes this thread): shell-hook full-screen notifications handle borderless F11/video
        // resizes, while these low-frequency WinEvents cover focus switches, minimize/restore, and drag/snap resizes.
        let fs_ranges = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ];
        let fs_hooks: Vec<_> = fs_ranges
            .iter()
            .map(|&(a, b)| SetWinEventHook(a, b, None, Some(on_fullscreen_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS))
            .collect();
        let _ = tx.send(Ok(hwnd.0 as isize));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for h in fs_hooks {
            if !h.is_invalid() {
                let _ = UnhookWinEvent(h);
            }
        }
        if let Ok(p) = display_power {
            let _ = UnregisterPowerSettingNotification(p);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: windows::Win32::Foundation::HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::System::Power::POWERBROADCAST_SETTING;
    use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
    use windows::Win32::UI::WindowsAndMessaging::{
        CREATESTRUCTW, DefWindowProcW, DeregisterShellHookWindow, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, KillTimer,
        PBT_POWERSETTINGCHANGE, PostQuitMessage, SetTimer, SetWindowLongPtrW, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_ENDSESSION,
        WM_NCCREATE, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_THEMECHANGED, WM_TIMECHANGE, WM_TIMER,
    };
    // WM_DWMCOLORIZATIONCOLORCHANGED
    const WM_DWM_COLOR: u32 = 0x0320;
    // PBT_APMRESUMEAUTOMATIC
    const PBT_RESUME: usize = 0x0012;
    const SPI_SETWORKAREA: usize = 0x002F;

    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lp.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ctx;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        if msg == WM_DESTROY {
            // the last message: free the state, end the loop
            let mut ctx = Box::from_raw(ptr);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            // (the band is given back: want None)
            SYSTEM_WINDOW.store(0, Ordering::SeqCst);
            FS_CHECK_QUEUED.store(false, Ordering::Release);
            if ctx.shell_hooked {
                let _ = DeregisterShellHookWindow(hwnd);
            }
            ctx.band.apply(&mut RealBar::home(hwnd, DockEdge::Bottom), None, None);
            for mut o in std::mem::take(&mut ctx.others) {
                let other = windows::Win32::Foundation::HWND(o.hwnd as *mut _);
                o.band.apply(&mut RealBar { hwnd: other, edge: DockEdge::Bottom, other: true }, None, None);
                let _ = DestroyWindow(other);
            }
            APPBAR_HELD.store(false, Ordering::SeqCst);
            ctx.shared().band = None;
            drop(ctx);
            PostQuitMessage(0);
            return LRESULT(0);
        }
        let ctx = &mut *ptr;
        let schedule_layout = |ctx: &mut Ctx| {
            if !ctx.layout_pending {
                ctx.layout_pending = true;
                SetTimer(Some(hwnd), TIMER_DEBOUNCE, DEBOUNCE_MS, None);
            }
        };
        if msg == taskbar_created() {
            // Explorer started again and knows nothing of our toolbar: register anew. The granted band is the same rectangle as
            // before, so forget it, or the new registration would be skipped as "unchanged". (Not every announcement is a restart - our
            // own tray host broadcasts it too - so `Band` gives a registration that is still held back first. BAR_WINDOW is left as it
            // is: it names the window that may hold a registration, which the panic hook gives back.)
            //
            // A broadcast that is not a restart (our own tray host sends one when it starts and stops) leaves the registration alone:
            // Explorer's taskbar window is provably the same one (see `announcement_is_restart`).
            let registered = ctx.band.registered();
            let restart = announcement_is_restart(registered, ctx.tray_at_registration, if registered { explorer_tray_id() } else { None });
            if restart {
                ctx.band.announced();
                for o in ctx.others.iter_mut() {
                    o.band.announced();
                }
                ctx.tray_at_registration = None;
                let _ = KillTimer(Some(hwnd), TIMER_RETRY);
                ctx.retry_armed = false;
                set_probe_paused(false);
                ctx.register_tries = 0;
                ctx.other_register_tries = 0;
                ctx.shared().band = None;
                apply_reservation(hwnd, ctx);
                schedule_layout(ctx);
            } else {
                log::debug!("dock: TaskbarCreated from another program; Explorer's taskbar is the same one, the band stays");
            }
            // (and the shell window is looked at: it is new, and the parts that depend on it - the desktop, the band - are told)
            watch_shell(ctx, Cause::Announced);
            return LRESULT(0);
        }
        let sh = shellhook_msg();
        if sh != 0 && msg == sh {
            if shellhook_may_toggle_fullscreen(wp.0) {
                request_fullscreen_check();
            }
            if wp.0 == HSHELL_MONITORCHANGED {
                ctx.emit(SystemEvent::WindowChangedMonitor);
            }
            return LRESULT(0);
        }
        match msg {
            WM_CHECK_FULLSCREEN => {
                FS_CHECK_QUEUED.store(false, Ordering::Release);
                // (another window came to the front: the islands are looked at too)
                super::island::put_back_on_top();
                if !check_fullscreen(ctx) && WATCH_ALL.load(Ordering::Relaxed) {
                    ctx.emit(SystemEvent::FullscreenHint);
                }
                LRESULT(0)
            }
            WM_RESERVE => {
                apply_reservation(hwnd, ctx);
                // the host took or gave back the bottom edge (beside Explorer, or by itself with no shell: the own band): the islands are
                // placed again (from the edge, or from the work area)
                let edge = (APPBAR_SUPPRESSED.load(Ordering::SeqCst), edge_band(), own_band());
                if edge != ctx.edge_seen {
                    ctx.edge_seen = edge;
                    ctx.emit(SystemEvent::LayoutChanged);
                }
                LRESULT(0)
            }
            WM_BAR => {
                // ABN_STATECHANGE 0, ABN_POSCHANGED 1: the Windows taskbar or another toolbar changed, ask again where the band may go
                // ABN_FULLSCREENAPP 2: look at the window in front now
                match wp.0 {
                    0 | 1 => {
                        apply_reservation(hwnd, ctx);
                        schedule_layout(ctx);
                    }
                    2 => {
                        let _ = check_fullscreen(ctx);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                let _ = check_fullscreen(ctx);
                ctx.wake_pending = true;
                schedule_layout(ctx);
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                if wp.0 == SPI_SETWORKAREA {
                    schedule_layout(ctx);
                } else if wp.0 == 0 && lp.0 != 0 {
                    // a named setting: "ImmersiveColorSet" is the theme or the accent, "TraySettings" the Windows taskbar's own
                    let name = windows::core::PCWSTR(lp.0 as *const u16).to_string().unwrap_or_default();
                    match name.as_str() {
                        "ImmersiveColorSet" => ctx.emit(SystemEvent::ThemeChanged),
                        "TraySettings" | "WindowMetrics" => schedule_layout(ctx),
                        _ => {}
                    }
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_THEMECHANGED | WM_DWM_COLOR => {
                ctx.emit(SystemEvent::ThemeChanged);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_TIMECHANGE => {
                ctx.emit(SystemEvent::TimeChanged);
                LRESULT(0)
            }
            WM_POWERBROADCAST => {
                if wp.0 == PBT_RESUME {
                    ctx.wake_pending = true;
                    ctx.emit(SystemEvent::TimeChanged);
                    schedule_layout(ctx);
                } else if wp.0 as u32 == PBT_POWERSETTINGCHANGE && lp.0 != 0 {
                    let s = &*(lp.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                        let data = std::slice::from_raw_parts(s.Data.as_ptr(), s.DataLength as usize);
                        if display_power_state(data).is_some_and(|st| display_power_woke(&mut ctx.display_off, st)) {
                            ctx.wake_pending = true;
                            schedule_layout(ctx);
                        }
                    }
                }
                LRESULT(1) // TRUE: the request is granted
            }
            WM_TIMER => {
                match wp.0 {
                    TIMER_DEBOUNCE => {
                        let _ = KillTimer(Some(hwnd), TIMER_DEBOUNCE);
                        ctx.layout_pending = false;
                        let woke = std::mem::take(&mut ctx.wake_pending);
                        // the band depends on the monitor (its size, the taskbar's place): ask again, then tell the app
                        apply_reservation(hwnd, ctx);
                        ctx.last_monitor = primary_monitor();
                        ctx.emit(SystemEvent::LayoutChanged);
                        if woke {
                            ctx.emit(SystemEvent::DisplayWake);
                        }
                    }
                    TIMER_RETRY => {
                        let _ = KillTimer(Some(hwnd), TIMER_RETRY);
                        ctx.retry_armed = false;
                        set_probe_paused(false);
                        ctx.retry_round = true;
                        apply_reservation(hwnd, ctx);
                        ctx.retry_round = false;
                    }

                    TIMER_POLL => {
                        let _ = check_fullscreen(ctx);
                        crate::workfit::front_window();
                        if ctx.band_deferred && !ctx.fullscreen.load(Ordering::Relaxed) {
                            apply_reservation(hwnd, ctx);
                            if !ctx.band_deferred {
                                schedule_layout(ctx);
                            }
                        }
                        ctx.ticks = ctx.ticks.wrapping_add(1);
                        // every 2 s: a DPI change does not always come with a message to a window that is not shown
                        if ctx.ticks.is_multiple_of(4) {
                            // (one GetShellWindow call; see shellhost/watch.rs)
                            watch_shell(ctx, Cause::Tick);
                            crate::workfit::windows_behind();
                            let now = primary_monitor();
                            if now != ctx.last_monitor && !ctx.layout_pending {
                                ctx.last_monitor = now;
                                schedule_layout(ctx);
                            }
                            // the other monitors (a DPI change of one of them is not told to this window): only with docks on them
                            if WATCH_ALL.load(Ordering::Relaxed) {
                                let displays = super::monitors::displays();
                                if renew_lost_bands(ctx, &displays) {
                                    apply_reservation(hwnd, ctx);
                                }
                                let all: Vec<MonitorInfo> = displays.into_iter().map(|d| d.info).collect();
                                if all != ctx.last_all {
                                    let first = ctx.last_all.is_empty();
                                    ctx.last_all = all;
                                    if !first && !ctx.layout_pending {
                                        schedule_layout(ctx);
                                    }
                                }
                            } else if !ctx.last_all.is_empty() {
                                ctx.last_all.clear();
                            }
                        }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_ENDSESSION => {
                if wp.0 != 0 {
                    // (written to the log so that a dock that ends with the session says why)
                    log::warn!("shell host exits: the session is ending");
                    ctx.band.apply(&mut RealBar::home(hwnd, DockEdge::Bottom), None, None);
                    for o in ctx.others.iter_mut() {
                        let other = windows::Win32::Foundation::HWND(o.hwnd as *mut _);
                        o.band.apply(&mut RealBar { hwnd: other, edge: DockEdge::Bottom, other: true }, None, None);
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn check_fullscreen(ctx: &mut Ctx) -> bool {
    let now = super::fullscreen::on_primary();
    super::fullscreen::log_front(now);
    if now {
        // Suppress topmost re-assertion immediately on the system thread so no queued UI layout pass
        // can re-assert HWND_TOPMOST before the UI thread drains SystemEvent::Fullscreen(true).
        super::island::set_topmost_suppressed(true);
    }
    if ctx.fullscreen.swap(now, Ordering::Relaxed) != now {
        ctx.emit(SystemEvent::Fullscreen(now));
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secondary_appbar_recovers_only_after_a_persistent_loss_and_backs_off() {
        let rect = Rect::new(2560, -361, 4480, 719);
        let mut m = MonitorInfo { handle: 1, rect, work: rect, dpi: 96 };
        assert!(band_missing(m, DockEdge::Bottom, 72));
        m.work.bottom = 647;
        assert!(!band_missing(m, DockEdge::Bottom, 72));
        assert!(band_missing(m, DockEdge::Right, 72));
        m.work.right -= 72;
        assert!(!band_missing(m, DockEdge::Right, 72));
        let mut r = BandRecovery::default();
        for (t, missing, due) in [(0,true,false),(2,false,false),(4,true,false),(6,true,true),
            (8,true,false),(34,true,false),(36,true,true),(70,false,false),(72,true,false)] {
            assert_eq!(r.due(Duration::from_secs(t), missing), due);
        }
    }

    #[test]
    fn only_a_held_band_waits_for_a_full_screen_program_to_leave() {
        assert!(waits_for_fullscreen(true, true, true));
        assert!(!waits_for_fullscreen(true, true, false));
        assert!(!waits_for_fullscreen(false, true, true), "the first registration goes through");
        assert!(!waits_for_fullscreen(true, false, true), "giving the band back goes through");
    }

    #[test]
    fn the_primary_monitor_is_readable() {
        // read-only: this machine has a display (the suite needs a desktop session anyway)
        let m = primary_monitor().expect("a primary monitor");
        assert!(m.rect.width() > 0 && m.rect.height() > 0);
        assert!(m.rect.covers(&m.work), "{m:?}");
        assert!(m.dpi >= 96 || m.dpi > 0);
        assert!(m.scale() > 0.5);
    }

    /// The statics are the process's: this is the only test that touches them. There is no system window here (the id is 0), so
    /// nothing is posted and nothing reaches Explorer.
    #[test]
    fn taking_the_edge_suppresses_the_registration_and_giving_it_back_registers_again_and_is_safe_twice() {
        assert!(!APPBAR_SUPPRESSED.load(Ordering::SeqCst) && edge_band().is_none() && !appbar_held(), "nothing is taken at the start");
        let strip = Rect::new(0, 1362, 2560, 1440);
        take_edge(strip);
        assert!(APPBAR_SUPPRESSED.load(Ordering::SeqCst), "the registration is not to be held");
        assert_eq!(edge_band(), Some(strip), "the placement works from the monitor's bottom edge");
        // telling again only moves the strip
        let thinner = Rect::new(0, 1348, 2560, 1440);
        take_edge(thinner);
        assert_eq!(edge_band(), Some(thinner));
        give_back_edge();
        assert!(!APPBAR_SUPPRESSED.load(Ordering::SeqCst) && edge_band().is_none());
        give_back_edge();
        assert!(!APPBAR_SUPPRESSED.load(Ordering::SeqCst) && edge_band().is_none(), "a second give-back changes nothing");
        // (with no system window the held flag is simply false: the host's wait for the dock to let go ends at once)
        assert!(!appbar_held());
    }

    #[test]
    fn a_direct_probe_timeout_keeps_the_state_unknown_and_only_a_bad_reply_falls_back() {
        // Timeout while Explorer is still busy at sign-in (issue 777): stay 0, pause further probes until the retry timer, and do not poison to shell32
        assert_eq!(decide_direct(0, false, Some((SendOutcome::TimedOut, false))), (0, true, DirectDecision::RetryLater));
        assert_eq!(decide_direct(0, false, Some((SendOutcome::TimedOut, true))), (0, true, DirectDecision::RetryLater));
        // Once paused, later messages in the same retry round skip probing immediately
        assert_eq!(decide_direct(0, true, None), (0, true, DirectDecision::RetryLater));
        // Real answer with a valid taskbar rectangle confirms direct messaging permanently and clears any pause
        assert_eq!(decide_direct(0, false, Some((SendOutcome::Answered(1), true))), (1, false, DirectDecision::UseDirect));
        assert_eq!(decide_direct(1, true, None), (1, false, DirectDecision::UseDirect));
        // Real answer from Explorer with zero or an empty rectangle means this Windows did not understand our block
        assert_eq!(decide_direct(0, false, Some((SendOutcome::Answered(0), true))), (2, false, DirectDecision::UseShell32));
        assert_eq!(decide_direct(0, false, Some((SendOutcome::Answered(1), false))), (2, false, DirectDecision::UseShell32));
        assert_eq!(decide_direct(2, true, None), (2, false, DirectDecision::UseShell32));
        // Progressive retry schedule covers a slow sign-in without hammering Explorer
        assert_eq!((1..=6).map(retry_delay_ms).collect::<Vec<_>>(), vec![1_000, 2_000, 4_000, 8_000, 16_000, 16_000]);
    }

    #[test]
    fn removal_uses_direct_only_when_confirmed_and_falls_back_otherwise() {
        // Only a confirmed direct path with a live Explorer tray tries direct ABM_REMOVE; otherwise shutdown falls back to SHAppBarMessage
        assert!(removal_tries_direct(1, true));
        assert!(!removal_tries_direct(0, true));
        assert!(!removal_tries_direct(2, true));
        assert!(!removal_tries_direct(1, false));
    }

    #[test]
    fn only_a_rectangle_that_is_one_counts_as_the_taskbars_answer() {
        use windows::Win32::Foundation::RECT;
        assert!(sane_taskbar_rect(&RECT { left: 0, top: 1392, right: 2560, bottom: 1440 }));
        assert!(sane_taskbar_rect(&RECT { left: -1440, top: 2311, right: 0, bottom: 2359 }), "a monitor to the left");
        assert!(!sane_taskbar_rect(&RECT::default()), "what comes back when nothing was written");
        assert!(!sane_taskbar_rect(&RECT { left: 0, top: 1440, right: 2560, bottom: 1440 }));
    }

    #[test]
    fn a_secondary_taskbar_that_hides_itself_does_not_lift_the_band() {
        use super::untrim_autohidden;
        // the left monitor of two 2560x1440 ones, its taskbar 48 px high: shown, or slid down out of sight
        let mon = Rect::new(-2560, 0, 0, 1440);
        let offered = Rect::new(-2560, 0, 0, 1392);
        for bar in [Rect::new(-2560, 1392, 0, 1440), Rect::new(-2560, 1438, 0, 1486)] {
            assert_eq!(untrim_autohidden(mon, offered, &[bar], DockEdge::Bottom), mon);
        }
        // another program's toolbar (a cut of another height) is kept, and so is a cut on a monitor without a taskbar
        assert_eq!(untrim_autohidden(mon, Rect::new(-2560, 0, 0, 1400), &[Rect::new(-2560, 1392, 0, 1440)], DockEdge::Bottom), Rect::new(-2560, 0, 0, 1400));
        assert_eq!(untrim_autohidden(mon, offered, &[Rect::new(0, 1392, 2560, 1440)], DockEdge::Bottom), offered);
        // nothing cut: as offered
        assert_eq!(untrim_autohidden(mon, mon, &[Rect::new(-2560, 1392, 0, 1440)], DockEdge::Bottom), mon);
        // the same on the other edges, each with a taskbar 48 px thick along it
        for (edge, offered, bar) in [
            (DockEdge::Top, Rect::new(-2560, 48, 0, 1440), Rect::new(-2560, 0, 0, 48)),
            (DockEdge::Left, Rect::new(-2512, 0, 0, 1440), Rect::new(-2560, 0, -2512, 1440)),
            (DockEdge::Right, Rect::new(-2560, 0, -48, 1440), Rect::new(-48, 0, 0, 1440)),
        ] {
            assert_eq!(untrim_autohidden(mon, offered, &[bar], edge), mon, "{edge:?}");
            assert_eq!(untrim_autohidden(mon, offered, &[], edge), offered, "{edge:?}: another program's cut is kept");
        }
    }

    #[test]
    fn the_bands_on_other_monitors_come_for_wanted_monitors_that_are_there_and_go_for_the_rest() {
        let n = |s: &str| s.to_string();
        let want = vec![(n("B"), 48), (n("C"), 48)];
        // nothing held yet: one for each wanted monitor that is plugged in
        assert_eq!(other_bands_plan(&[], &want, &[n("B"), n("C")]), (vec![], vec![n("B"), n("C")]));
        // a wanted monitor that is not there gets none
        assert_eq!(other_bands_plan(&[], &want, &[n("B")]), (vec![], vec![n("B")]));
        // held and still wanted: nothing to do
        assert_eq!(other_bands_plan(&[n("B"), n("C")], &want, &[n("B"), n("C")]), (vec![], vec![]));
        // a monitor that was unplugged, and one that is no longer wanted, give theirs back
        assert_eq!(other_bands_plan(&[n("B"), n("C")], &want, &[n("B")]), (vec![n("C")], vec![]));
        assert_eq!(other_bands_plan(&[n("B"), n("C")], &[(n("C"), 30)], &[n("B"), n("C")]), (vec![n("B")], vec![]));
        // the wish emptied: all go
        assert_eq!(other_bands_plan(&[n("B")], &[], &[n("B")]), (vec![n("B")], vec![]));
        // a monitor named twice in the wish gets one band
        assert_eq!(other_bands_plan(&[], &[(n("B"), 48), (n("B"), 30)], &[n("B")]), (vec![], vec![n("B")]));
    }

    #[test]
    fn events_are_comparable_and_small() {
        assert_eq!(SystemEvent::Fullscreen(true), SystemEvent::Fullscreen(true));
        assert_ne!(SystemEvent::Fullscreen(true), SystemEvent::Fullscreen(false));
        assert_eq!(SystemEvent::FullscreenHint, SystemEvent::FullscreenHint);
        assert_eq!(SystemEvent::DisplayWake, SystemEvent::DisplayWake);
        assert!(size_of::<SystemEvent>() <= 2);
    }

    #[test]
    fn display_power_wake_fires_only_after_the_display_was_off() {
        assert_eq!(display_power_state(&[]), None);
        assert_eq!(display_power_state(&[1, 0, 0]), None);
        assert_eq!(display_power_state(&0u32.to_le_bytes()), Some(DISPLAY_POWER_OFF));
        assert_eq!(display_power_state(&1u32.to_le_bytes()), Some(DISPLAY_POWER_ON));
        assert_eq!(display_power_state(&2u32.to_le_bytes()), Some(2));

        let mut was_off = false;
        // Initial registration notification (`On`) and dim/undim cycles do not count as a wake from power-off.
        assert!(!display_power_woke(&mut was_off, DISPLAY_POWER_ON));
        assert!(!display_power_woke(&mut was_off, 2));
        assert!(!display_power_woke(&mut was_off, DISPLAY_POWER_ON));
        // Off -> On fires once; repeated On does not fire again.
        assert!(!display_power_woke(&mut was_off, DISPLAY_POWER_OFF));
        assert!(display_power_woke(&mut was_off, DISPLAY_POWER_ON));
        assert!(!display_power_woke(&mut was_off, DISPLAY_POWER_ON));
        // Off -> Dimmed -> On still counts as waking from off.
        assert!(!display_power_woke(&mut was_off, DISPLAY_POWER_OFF));
        assert!(!display_power_woke(&mut was_off, 2));
        assert!(display_power_woke(&mut was_off, DISPLAY_POWER_ON));
    }

    #[test]
    fn shellhook_filter_wakes_only_on_fullscreen_and_activation_codes() {
        assert!(shellhook_may_toggle_fullscreen(HSHELL_FULLSCREEN_ENTER));
        assert!(shellhook_may_toggle_fullscreen(HSHELL_FULLSCREEN_EXIT));
        assert!(shellhook_may_toggle_fullscreen(HSHELL_RUDEAPPACTIVATED));
        assert!(shellhook_may_toggle_fullscreen(HSHELL_WINDOWACTIVATED));
        assert!(shellhook_may_toggle_fullscreen(HSHELL_WINDOWDESTROYED));

        // Noise codes (flash, redraw, getminrect, appcommand) never wake full-screen checks.
        assert!(!shellhook_may_toggle_fullscreen(5)); // HSHELL_GETMINRECT
        assert!(!shellhook_may_toggle_fullscreen(6)); // HSHELL_REDRAW
        assert!(!shellhook_may_toggle_fullscreen(12)); // HSHELL_APPCOMMAND
        assert!(!shellhook_may_toggle_fullscreen(0x8006)); // HSHELL_FLASH
    }
}
