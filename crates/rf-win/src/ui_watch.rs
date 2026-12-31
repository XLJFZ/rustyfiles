//! Notes in the log when the UI thread stops answering for a while, always on and cheap.
//!
//! WHY (issue 748: "the application freezes" on a right click, and the log had nothing to say about it). The detailed stall trace
//! (`RUSTYFILES_TRACE_STALL`) wakes the UI thread every 10 ms and is off unless asked for, so a freeze a user meets leaves no trace.
//!
//! HOW. A message-only window is made on the UI thread; a thread of its own sends it `WM_NULL` every [`EVERY`] with a time limit. A
//! UI thread that does not take it within [`HELD_FOR`] is held: the thread keeps asking until it answers, and the log says once,
//! at the end, how long the window was held (and once when it starts, for a freeze that never ends). The UI thread is woken twice
//! a second at most and does nothing but answer.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, PowerRegisterSuspendResumeNotification,
    PowerUnregisterSuspendResumeNotification,
};
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_CALLBACK, HWND_MESSAGE, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL,
    PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, SMTO_BLOCK, SendMessageTimeoutW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_NULL,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::core::{HSTRING, w};

/// How often the UI thread is asked.
const EVERY: Duration = Duration::from_secs(2);
/// Longer than this without an answer is a hold worth a line.
const HELD_FOR: Duration = Duration::from_secs(1);
/// A gap this large between wall-monotonic `Instant` and unbiased interrupt time means the PC slept or hibernated.
const SLEEP_GAP: Duration = Duration::from_secs(1);
/// Safety cap on how long a suspend notice can keep probes quiet while the PC is awake, in case a resume notice never arrives.
const SUSPEND_CAP: Duration = Duration::from_secs(30);
/// Sentinel in `PowerState::suspend_since_100ns` when the PC is not suspending.
const NOT_SUSPENDING: u64 = u64::MAX;

/// What a hold of `held` deserves in the log: nothing for a short one.
pub fn worth_a_line(held: Duration) -> bool {
    held >= HELD_FOR
}

/// Converts Windows' 100-nanosecond unbiased interrupt ticks to a `Duration` without overflowing.
fn unbiased_to_duration(ticks_100ns: u64) -> Duration {
    Duration::new(ticks_100ns / 10_000_000, ((ticks_100ns % 10_000_000) * 100) as u32)
}

/// Reads Windows' unbiased interrupt clock (100 ns ticks), which pauses while the PC sleeps or hibernates.
fn awake_now_ticks() -> Option<u64> {
    let mut ticks = 0u64;
    unsafe { QueryUnbiasedInterruptTime(&mut ticks) }.as_bool().then_some(ticks)
}

/// Elapsed `(total, awake)` durations since a probe began. `Instant` (QPC) counts sleep; unbiased time does not.
fn elapsed_pair(asked_total: Instant, asked_awake: Option<u64>, now_awake: Option<u64>) -> (Duration, Duration) {
    let total = asked_total.elapsed();
    let awake = match (asked_awake, now_awake) {
        (Some(start), Some(end)) => unbiased_to_duration(end.saturating_sub(start)),
        _ => total,
    };
    (total, awake)
}

fn slept_during(total: Duration, awake: Duration) -> Duration {
    total.saturating_sub(awake)
}

fn spans_sleep(total: Duration, awake: Duration) -> bool {
    slept_during(total, awake) >= SLEEP_GAP
}

/// Whether a timed-out initial probe represents a real UI hold rather than a Windows sleep/resume transition.
fn should_start_hold(awake: Duration, total: Duration, suspending: bool, power_changed: bool) -> bool {
    !suspending && !power_changed && !spans_sleep(total, awake) && worth_a_line(awake)
}

fn format_answered(what: &str, awake: Duration, total: Duration) -> String {
    if spans_sleep(total, awake) {
        format!(
            "ui held: the {what} window answered again after {} ms (excluding {} ms while the PC slept)",
            awake.as_millis(),
            slept_during(total, awake).as_millis(),
        )
    } else {
        format!("ui held: the {what} window answered again after {} ms", awake.as_millis())
    }
}

/// Lock-free suspend/resume state updated by Windows' power callback.
struct PowerState {
    suspend_since_100ns: AtomicU64,
    generation: AtomicU64,
}

impl PowerState {
    fn new() -> Self {
        Self { suspend_since_100ns: AtomicU64::new(NOT_SUSPENDING), generation: AtomicU64::new(0) }
    }

    fn on_power_event(&self, event: u32, now_awake: Option<u64>) {
        match event {
            PBT_APMSUSPEND => {
                // Clamp below `NOT_SUSPENDING` so a suspend timestamp never collides with the sentinel; without an awake
                // timestamp we skip setting `suspend_since_100ns` so `SUSPEND_CAP` can never be bypassed.
                if let Some(t) = now_awake {
                    self.suspend_since_100ns.store(t.min(NOT_SUSPENDING - 1), Ordering::Release);
                }
                self.generation.fetch_add(1, Ordering::Release);
            }
            PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL => {
                self.suspend_since_100ns.store(NOT_SUSPENDING, Ordering::Release);
                self.generation.fetch_add(1, Ordering::Release);
            }
            _ => {}
        }
    }

    fn is_suspending(&self, now_awake: Option<u64>) -> bool {
        let since = self.suspend_since_100ns.load(Ordering::Acquire);
        if since == NOT_SUSPENDING {
            return false;
        }
        now_awake.is_some_and(|now| unbiased_to_duration(now.saturating_sub(since)) < SUSPEND_CAP)
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}

unsafe extern "system" fn power_callback(context: *const core::ffi::c_void, event: u32, _setting: *const core::ffi::c_void) -> u32 {
    if !context.is_null() {
        let state = unsafe { &*context.cast::<PowerState>() };
        state.on_power_event(event, awake_now_ticks());
    }
    0
}

/// Registers for suspend/resume notices on the watch thread (an `HWND_MESSAGE` window never receives `WM_POWERBROADCAST`).
struct PowerWatch {
    state: *mut PowerState,
    handle: Option<HPOWERNOTIFY>,
}

impl PowerWatch {
    fn register() -> Self {
        let state = Box::into_raw(Box::new(PowerState::new()));
        let mut params = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(power_callback), Context: state.cast() };
        let mut raw_handle = std::ptr::null_mut();
        let err = unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((&mut params as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast()),
                &mut raw_handle,
            )
        };
        let handle = (err == ERROR_SUCCESS && !raw_handle.is_null()).then_some(HPOWERNOTIFY(raw_handle as isize));
        Self { state, handle }
    }

    fn state(&self) -> &PowerState {
        unsafe { &*self.state }
    }
}

impl Drop for PowerWatch {
    fn drop(&mut self) {
        // Unregister first: Windows waits for any running callback to finish before returning, so freeing `state` afterward is sound.
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = PowerUnregisterSuspendResumeNotification(h);
            }
        }
        unsafe {
            drop(Box::from_raw(self.state));
        }
    }
}

/// DLLs that game overlays load into every program that draws with Direct3D, and whose they are. RivaTuner's has stopped a window
/// that was being resized for good (issue 1002, and again with 1.3.5-beta.2): with its name in the log nobody has to guess.
const OVERLAYS: [(&str, &str); 4] =
    [("RTSSHooks64.dll", "RivaTuner / MSI Afterburner"), ("GameOverlayRenderer64.dll", "Steam"), ("DiscordHook64.dll", "Discord"), ("nvspcap64.dll", "NVIDIA")];

/// Whose overlays are in this process, given whether a DLL is loaded.
fn overlays_in(loaded: impl Fn(&str) -> bool) -> Vec<&'static str> {
    OVERLAYS.iter().filter(|(dll, _)| loaded(dll)).map(|(_, whose)| *whose).collect()
}

/// Starts the watch. Call ON THE UI THREAD, once (`what` names the process in the log: "file manager", "dock").
pub fn start(what: &'static str) {
    // (a STATIC window answers WM_NULL by itself; message-only, it is never seen)
    let Ok(h) = (unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("rf-ui-watch"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) }) else {
        return;
    };
    let raw = h.0 as isize;
    let _ = std::thread::Builder::new().name("ui-watch".into()).spawn(move || {
        let h = HWND(raw as *mut _);
        let power = PowerWatch::register();
        loop {
            std::thread::sleep(EVERY);
            if power.state().is_suspending(awake_now_ticks()) {
                continue;
            }
            let gen_before = power.state().generation();
            let asked_total = Instant::now();
            let asked_awake = awake_now_ticks();
            if answers_within(h, HELD_FOR) {
                continue;
            }
            if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(h)) }.as_bool() {
                return;
            }
            let now_awake = awake_now_ticks();
            let (total, awake) = elapsed_pair(asked_total, asked_awake, now_awake);
            let power_changed = power.state().generation() != gen_before;
            // Windows pauses threads and GPU work while suspending and waking, and `Instant` keeps counting across S3/S4 sleep:
            // ignore probes hit by a power transition so sleep is never logged as a freeze or blamed on an overlay.
            if !should_start_hold(awake, total, power.state().is_suspending(now_awake), power_changed) {
                continue;
            }
            log::warn!("ui held: the {what} window has not answered for {} ms", awake.as_millis());
            // (a line of its own, after the first. The question for a DLL does not wait for the loader's lock, tried on Windows 11: when
            // this line came only at the end of a hold, it was the log itself that waited for the disk, see rf-app's `logfile`)
            let overlays = overlays_in(|dll| unsafe { GetModuleHandleW(&HSTRING::from(dll)) }.is_ok());
            if !overlays.is_empty() {
                log::warn!("ui held: another program's overlay is loaded in rustyfiles: {}", overlays.join(", "));
            }
            // (asked again until it answers: then how long it was held in all)
            while !answers_within(h, Duration::from_secs(5)) {
                if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(h)) }.as_bool() {
                    return;
                }
            }
            let (total, held) = elapsed_pair(asked_total, asked_awake, awake_now_ticks());
            if worth_a_line(held) {
                log::warn!("{}", format_answered(what, held, total));
            }
        }
    });
}

fn answers_within(h: HWND, limit: Duration) -> bool {
    let ms = limit.as_millis().min(u32::MAX as u128) as u32;
    // (no SMTO_ABORTIFHUNG: a thread Windows already calls hung is still waited for, to know how long it was held)
    let r = unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_BLOCK, ms, None) };
    r.0 != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_hold_of_a_second_or_more_is_written() {
        assert!(!worth_a_line(Duration::from_millis(200)));
        assert!(!worth_a_line(Duration::from_millis(999)));
        assert!(worth_a_line(Duration::from_millis(1000)));
        assert!(worth_a_line(Duration::from_secs(30)));
    }

    #[test]
    fn a_loaded_overlay_is_named_by_its_program() {
        assert_eq!(overlays_in(|dll| dll == "RTSSHooks64.dll"), ["RivaTuner / MSI Afterburner"]);
        assert!(overlays_in(|_| false).is_empty());
    }

    #[test]
    fn unbiased_ticks_convert_to_exact_duration() {
        assert_eq!(unbiased_to_duration(0), Duration::ZERO);
        assert_eq!(unbiased_to_duration(10_000), Duration::from_millis(1));
        assert_eq!(unbiased_to_duration(12_345_678), Duration::new(1, 234_567_800));
        // Large tick counts must not overflow 100 ns multiplication.
        assert_eq!(unbiased_to_duration(u64::MAX), Duration::new(u64::MAX / 10_000_000, ((u64::MAX % 10_000_000) * 100) as u32));
    }

    #[test]
    fn probe_spanning_sleep_is_not_reported_as_a_hold() {
        // Normal 1.05 s hold with no sleep gap is reported.
        assert!(should_start_hold(Duration::from_millis(1050), Duration::from_millis(1050), false, false));
        // Sleep during the probe: total clock jumped 37 minutes while awake time stayed small or normal.
        assert!(!should_start_hold(Duration::from_millis(200), Duration::from_secs(2252), false, false));
        assert!(!should_start_hold(Duration::from_millis(1050), Duration::from_secs(2254), false, false));
    }

    #[test]
    fn probe_during_suspend_or_power_transition_is_not_reported_as_a_hold() {
        let state = PowerState::new();
        let t0 = 50_000_000_000u64; // 5000 s awake
        assert!(!state.is_suspending(Some(t0)));

        let gen_before = state.generation();
        state.on_power_event(PBT_APMSUSPEND, Some(t0));
        assert!(state.is_suspending(Some(t0 + 35_000_000))); // 3.5 s later while suspending
        assert!(!should_start_hold(Duration::from_millis(1010), Duration::from_millis(1010), state.is_suspending(Some(t0 + 35_000_000)), false));

        // Even if resume arrives before the probe finishes, the power generation changed during the probe.
        state.on_power_event(PBT_APMRESUMEAUTOMATIC, Some(t0 + 40_000_000));
        assert!(!state.is_suspending(Some(t0 + 40_000_000)));
        assert_ne!(state.generation(), gen_before);
        assert!(!should_start_hold(Duration::from_millis(1010), Duration::from_millis(1010), false, state.generation() != gen_before));
    }

    #[test]
    fn suspend_flag_expires_if_resume_never_arrives() {
        let state = PowerState::new();
        let t0 = 10_000_000_000u64;
        state.on_power_event(PBT_APMSUSPEND, Some(t0));
        // Still suspending 29 s awake later (and across arbitrarily long sleep where unbiased ticks stay paused).
        assert!(state.is_suspending(Some(t0 + 29 * 10_000_000)));
        // Once awake time exceeds the safety cap without a resume notice, probes resume normally.
        assert!(!state.is_suspending(Some(t0 + 30 * 10_000_000)));
        // If the unbiased clock cannot be read, suspending falls back to false instead of silencing probes forever.
        assert!(!state.is_suspending(None));

        let fallback = PowerState::new();
        let gen_before = fallback.generation();
        fallback.on_power_event(PBT_APMSUSPEND, None);
        assert_ne!(fallback.generation(), gen_before);
        assert!(!fallback.is_suspending(Some(t0)));
    }

    #[test]
    fn answered_line_excludes_sleep_time_only_when_pc_slept() {
        assert_eq!(
            format_answered("file manager", Duration::from_millis(4433), Duration::from_millis(4433)),
            "ui held: the file manager window answered again after 4433 ms",
        );
        assert_eq!(
            format_answered("file manager", Duration::from_millis(4120), Duration::from_millis(2_256_790)),
            "ui held: the file manager window answered again after 4120 ms (excluding 2252670 ms while the PC slept)",
        );
    }

    #[test]
    fn power_watch_registers_and_unregisters_cleanly() {
        let watch = PowerWatch::register();
        assert!(watch.handle.is_some(), "Windows should accept the suspend/resume callback registration");
        assert!(awake_now_ticks().is_some(), "QueryUnbiasedInterruptTime should succeed on Windows");
        drop(watch);
    }

    /// A window of a thread that reads its messages answers at once.
    #[test]
    fn a_window_whose_thread_reads_its_messages_answers() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, TranslateMessage};
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            tx.send(h.0 as isize).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        });
        let h = HWND(rx.recv().unwrap() as *mut _);
        assert!(answers_within(h, Duration::from_secs(2)));
    }

    /// A window of a thread that is busy does not answer within the limit.
    #[test]
    fn a_window_whose_thread_is_busy_does_not() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            tx.send(h.0 as isize).unwrap();
            std::thread::sleep(Duration::from_secs(3));
        });
        let h = HWND(rx.recv().unwrap() as *mut _);
        let t = Instant::now();
        assert!(!answers_within(h, Duration::from_millis(300)));
        assert!(t.elapsed() >= Duration::from_millis(250));
    }
}
