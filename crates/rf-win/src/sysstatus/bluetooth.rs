//! Bluetooth: whether the radio is on, which devices are paired and which of them are connected (WinRT `Radio`, and
//! `DeviceInformation` over the paired and the connected devices' selectors). Reading only: the radio is switched through
//! `super::radio` (the user's press on the tile's button), and a device is not connected or disconnected from here.
//!
//! RUNS only while the panel is open ([`subscribe`] starts a thread of its own, MTA; dropping the follower ends it): the radio's
//! `StateChanged`, a `DeviceWatcher` on the connected devices (classic and low energy), and Core Audio's `IMMNotificationClient`
//! (Bluetooth audio endpoints coming active or unplugged) post a message, and the thread reads again. Calling [`Bluetooth::refresh`]
//! reads immediately without waiting for the burst or poll interval.
//! The watcher also announces every device that is already connected when it starts; those announcements are one burst and are
//! read once.
//!
//! A machine without a Bluetooth adapter gives `available: false` and the tile is left out. An adapter whose radio the
//! listing misses for a moment still gives a tile and its state reads as unavailable until a later reading finds the
//! radio (issue 2745).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Devices::Radios::{Radio, RadioState};
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{HSTRING, IInspectable, Interface, PCWSTR, Ref, implement};
use windows_collections::{IIterable, IMapView};

use super::init_mta;

pub use super::radio::Power;

/// One paired device.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Device {
    pub name: String,
    pub connected: bool,
    /// It is paired with this PC (false: only connected).
    pub paired: bool,
    /// Its address (twelve hex digits), when Windows' id for it carries one: what its battery and its sound are found by.
    pub address: Option<String>,
    /// Its battery in percent, when it reports one.
    pub battery: Option<u8>,
    /// It has sound here (a headset, a speaker): its sound can be connected and let go (`btaudio::set_connected`).
    pub audio: bool,
    /// Its stereo side can be used now (what Windows calls "music"), and its microphone ("voice"): `btaudio::sound_links`.
    pub music: bool,
    pub voice: bool,
}

/// The devices with what is known of each by its address: the battery it reports, whether it has sound, and of that sound whether
/// its music and its voice can be used (`sound`: (address, music, voice)).
///
/// ONE ROW FOR ONE DEVICE. A phone (and many a headset) is listed twice by Windows, once as a classic device and once as a low
/// energy one, with two names and the same address (seen with "Alex's iPhone", not connected, and "4", connected,
/// both with the phone's battery). Two entries of one address are one device: connected if either is, under the longer of the two
/// names (the short one is what the low energy side happens to call itself), where the first of them stood.
pub fn with_details(mut devices: Vec<Device>, addresses: &[(String, String)], batteries: &[(String, u8)], audio: &[String], sound: &[(String, bool, bool)]) -> Vec<Device> {
    for d in &mut devices {
        // A dual-mode headset can appear under the same name with both a Classic audio MAC and a separate BLE address
        // (issue 8002: when Classic disconnects while BLE lingers, the BLE entry arrives first in `addresses`). Prefer an
        // address that matches a known audio endpoint, then one with a battery reading, while keeping batteries from either.
        let mut names_addrs = addresses.iter().filter(|(name, _)| *name == d.name).map(|(_, a)| a);
        let first = names_addrs.next();
        let all: Vec<&String> = first.into_iter().chain(names_addrs).collect();
        d.address = all
            .iter()
            .copied()
            .find(|a| audio.contains(*a))
            .or_else(|| all.iter().copied().find(|a| batteries.iter().any(|(b, _)| b == *a)))
            .or(first)
            .cloned();
        if let Some(a) = &d.address {
            d.battery = batteries.iter().find(|(b, _)| b == a).or_else(|| all.iter().find_map(|alt| batteries.iter().find(|(b, _)| b == *alt))).map(|(_, level)| *level);
            d.audio = audio.contains(a);
            (d.music, d.voice) = sound.iter().find(|(b, ..)| b == a).map_or((false, false), |&(_, music, voice)| (music, voice));
        }
    }
    let mut out: Vec<Device> = Vec::new();
    for d in devices {
        match out.iter_mut().find(|o| o.address.is_some() && o.address == d.address) {
            Some(first) => {
                first.connected |= d.connected;
                first.paired |= d.paired;
                first.audio |= d.audio;
                first.music |= d.music;
                first.voice |= d.voice;
                first.battery = first.battery.or(d.battery);
                if d.name.chars().count() > first.name.chars().count() {
                    first.name = d.name;
                }
            }
            None => out.push(d),
        }
    }
    // A device with sound is connected iff its sound is, as Windows' own Settings says: an LE-only battery link
    // without music or voice is not connected (issue 1325), and an active audio endpoint counts as connected even
    // when WinRT's connection selector lags behind.
    for d in &mut out {
        if d.audio {
            d.connected = d.music || d.voice;
        }
    }
    out
}

/// The list of devices as it is shown: every paired device once, the connected ones first (in the order Windows gave them), the
/// others by name. A device that is connected without being in the list of paired ones is in it all the same.
pub fn devices_of(paired: Vec<String>, connected: &[String]) -> Vec<Device> {
    let mut out: Vec<Device> = connected.iter().map(|n| Device { name: n.clone(), connected: true, paired: paired.contains(n), ..Default::default() }).collect();
    let mut rest: Vec<String> = paired.into_iter().filter(|n| !connected.contains(n)).collect();
    rest.sort_by_key(|n| n.to_lowercase());
    rest.dedup();
    out.extend(rest.into_iter().map(|name| Device { name, paired: true, ..Default::default() }));
    out
}

/// The rows of `with_details` without the devices that are only connected: Windows can go on calling a device connected after it was
/// removed from the PC, and its own Settings lists the paired ones alone. All of them stay when none is paired (that listing may have
/// failed).
pub fn paired_only(mut devices: Vec<Device>) -> Vec<Device> {
    if devices.iter().any(|d| d.paired) {
        devices.retain(|d| d.paired);
    }
    devices
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BluetoothSnapshot {
    /// The machine has a Bluetooth adapter.
    pub available: bool,
    pub power: Power,
    /// The names of the connected devices (in the order Windows gave them, without repeats).
    pub connected: Vec<String>,
    /// The paired devices, the connected ones first (`devices_of`). Empty while the radio is off.
    pub devices: Vec<Device>,
    /// The adapter's Bluetooth version ("5.4"), when Windows tells its LMP version.
    pub version: Option<&'static str>,
}

/// The adapter's version, kept once it is known (the adapter does not change while it is there; one plugged in later is read when
/// it first answers).
fn adapter_version() -> Option<&'static str> {
    static KNOWN: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    if let Some(v) = KNOWN.get() {
        return Some(v);
    }
    let v = super::btaudio::adapter_lmp_version().and_then(super::btaudio::version_of_lmp)?;
    Some(KNOWN.get_or_init(|| v))
}

enum Msg {
    Read,
    Refresh,
    Quit,
}

/// The follower of [`subscribe`] and [`subscribe_paced`]. Dropping it ends its thread.
#[must_use = "dropping a Bluetooth follower ends it"]
pub struct Bluetooth {
    tx: Sender<Msg>,
}

impl Bluetooth {
    /// Asks the follower thread to read Bluetooth state right away without waiting for the burst or poll timer.
    pub fn refresh(&self) {
        let _ = self.tx.send(Msg::Refresh);
    }
}

impl Drop for Bluetooth {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit);
    }
}

/// `DEVPKEY_Bluetooth_Battery`: requested directly on `DeviceWatcher` so inline battery readings arrive with zero SetupAPI walk.
const BATTERY_KEY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";

/// How often the asynchronous SetupAPI battery fallback (`btaudio::battery_levels`) refreshes off the hot path.
const BATTERY_REFRESH: Duration = Duration::from_secs(15);

const BURST: Duration = Duration::from_millis(200);
/// The longest a burst is waited out: a headset that reports something several times a second (its battery, its signal) never lets it
/// end, and the list then went on showing it as connected long after it was switched off (issue 8002).
const BURST_MOST: Duration = Duration::from_secs(1);

/// How long to wait for the next word of a burst that has gone on for `burst`; `None` when it is time to read.
fn burst_wait(burst: Duration) -> Option<Duration> {
    let left = BURST_MOST.saturating_sub(burst);
    (!left.is_zero()).then(|| left.min(BURST))
}

/// Leading-edge debounce: an event arriving after at least `BURST` of quiet reads right away (0 ms sleep); rapid follow-up events
/// within `BURST` coalesce through [`burst_wait`] up to `BURST_MOST`. Pure.
fn should_read_now(since_last_read: Duration) -> bool {
    since_last_read >= BURST
}

/// One device tracked incrementally by a WinRT `DeviceWatcher` (classic or LE, connected or paired).
#[derive(Clone, Debug, PartialEq, Eq)]
struct WatchedEntry {
    name: String,
    address: Option<String>,
    battery: Option<u8>,
}

/// Merges Win32 `BluetoothFindFirstDevice` classic records (`< 5 ms`), incremental `DeviceWatcher` entries (`0 ms`), and cached
/// SetupAPI batteries (`0 ms`) into the `(connected, paired, addresses, batteries)` inputs of [`devices_of`] and [`with_details`].
/// Classic entries precede LE entries so dual-mode headsets always expose their Classic audio MAC first. Pure.
fn collect_watched(
    classic: &[(String, String, bool)],
    watched: &[Vec<WatchedEntry>; 4],
    setupapi_batteries: &[(String, u8)],
) -> (Vec<String>, Vec<String>, Vec<(String, String)>, Vec<(String, u8)>) {
    let (mut connected, mut paired, mut addresses, mut batteries) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let push_name = |list: &mut Vec<String>, name: &str| {
        if !name.trim().is_empty() && !list.iter().any(|n| n == name) {
            list.push(name.to_string());
        }
    };
    let push_addr = |list: &mut Vec<(String, String)>, name: &str, addr: &str| {
        if !list.iter().any(|(n, a)| n == name && a == addr) {
            list.push((name.to_string(), addr.to_string()));
        }
    };
    let push_battery = |list: &mut Vec<(String, u8)>, addr: &str, pct: u8| {
        if pct <= 100 && !list.iter().any(|(a, _)| a == addr) {
            list.push((addr.to_string(), pct));
        }
    };
    for (name, addr, is_connected) in classic {
        push_name(&mut paired, name);
        push_addr(&mut addresses, name, addr);
        if *is_connected {
            push_name(&mut connected, name);
        }
    }
    // Slots: 0 = connected classic, 1 = connected LE, 2 = paired classic, 3 = paired LE.
    for slot in [0usize, 1] {
        for e in &watched[slot] {
            push_name(&mut connected, &e.name);
            if let Some(a) = &e.address {
                push_addr(&mut addresses, &e.name, a);
                if let Some(pct) = e.battery {
                    push_battery(&mut batteries, a, pct);
                }
            }
        }
    }
    for slot in [2usize, 3] {
        for e in &watched[slot] {
            push_name(&mut paired, &e.name);
            if let Some(a) = &e.address {
                push_addr(&mut addresses, &e.name, a);
                if let Some(pct) = e.battery {
                    push_battery(&mut batteries, a, pct);
                }
            }
        }
    }
    for (addr, pct) in setupapi_batteries {
        push_battery(&mut batteries, addr, *pct);
    }
    (connected, paired, addresses, batteries)
}

/// Incremental state populated directly by `Follow`'s four `DeviceWatcher`s so events never re-run slow `FindAllAsyncAqsFilter` scans.
#[derive(Default)]
struct WatcherCache {
    slots: [Vec<(String, WatchedEntry)>; 4],
    ready: [bool; 4],
}

/// Keeps the last completed watcher entries across brief Control Centre close/reopen so BLE-only devices never flicker out during
/// the ~50 ms before a new watcher finishes `EnumerationCompleted`.
static LAST_WATCHED: Mutex<[Vec<WatchedEntry>; 4]> = Mutex::new([Vec::new(), Vec::new(), Vec::new(), Vec::new()]);

impl WatcherCache {
    fn sync_fallback(&self, slot: usize) {
        if self.ready[slot]
            && let Ok(mut last) = LAST_WATCHED.lock()
        {
            last[slot] = self.slots[slot].iter().map(|(_, e)| e.clone()).collect();
        }
    }

    fn upsert(&mut self, slot: usize, id: String, entry: WatchedEntry) {
        if let Some((_, existing)) = self.slots[slot].iter_mut().find(|(k, _)| *k == id) {
            existing.name = entry.name;
            existing.address = entry.address.or_else(|| existing.address.clone());
            existing.battery = entry.battery.or(existing.battery);
        } else {
            self.slots[slot].push((id, entry));
        }
        self.sync_fallback(slot);
    }

    fn update_battery(&mut self, slot: usize, id: &str, battery: Option<u8>) -> bool {
        let Some((_, existing)) = self.slots[slot].iter_mut().find(|(k, _)| k == id) else { return false };
        if let Some(pct) = battery
            && existing.battery != Some(pct)
        {
            existing.battery = Some(pct);
            self.sync_fallback(slot);
            return true;
        }
        false
    }

    fn remove(&mut self, slot: usize, id: &str) -> bool {
        let before = self.slots[slot].len();
        self.slots[slot].retain(|(k, _)| k != id);
        let removed = self.slots[slot].len() != before;
        if removed {
            self.sync_fallback(slot);
        }
        removed
    }

    fn mark_ready(&mut self, slot: usize) {
        self.ready[slot] = true;
        self.sync_fallback(slot);
    }

    fn snapshot(&self) -> [Vec<WatchedEntry>; 4] {
        let fallback = LAST_WATCHED.lock().ok().map(|l| l.clone());
        std::array::from_fn(|slot| {
            let mut out: Vec<WatchedEntry> = self.slots[slot].iter().map(|(_, e)| e.clone()).collect();
            if !self.ready[slot]
                && let Some(fb) = fallback.as_ref()
            {
                for e in &fb[slot] {
                    if !out.iter().any(|x| x.name == e.name && x.address == e.address) {
                        out.push(e.clone());
                    }
                }
            }
            out
        })
    }
}

/// Asynchronous SetupAPI battery cache (for headsets whose battery lives only on a `GUID_DEVCLASS_SYSTEM` Hands-Free node, issue 312).
/// Never blocks connect/disconnect updates; refreshes on a single non-overlapping worker thread and wakes `rf-bluetooth` if changed.
static BATTERY_CACHE: Mutex<Option<(Vec<(String, u8)>, Instant)>> = Mutex::new(None);
static BATTERY_BUSY: AtomicBool = AtomicBool::new(false);

fn cached_batteries(wake: &Sender<Msg>, force: bool) -> Vec<(String, u8)> {
    let (current, stale) = match BATTERY_CACHE.lock() {
        Ok(guard) => match guard.as_ref() {
            Some((list, at)) => (list.clone(), force || at.elapsed() >= BATTERY_REFRESH),
            None => (Vec::new(), true),
        },
        Err(_) => (Vec::new(), true),
    };
    if stale && !BATTERY_BUSY.swap(true, Ordering::AcqRel) {
        let wake = wake.clone();
        let prev = current.clone();
        let spawned = std::thread::Builder::new().name("rf-bt-battery".into()).spawn(move || {
            let fresh = super::btaudio::battery_levels();
            if let Ok(mut guard) = BATTERY_CACHE.lock() {
                *guard = Some((fresh.clone(), Instant::now()));
            }
            BATTERY_BUSY.store(false, Ordering::Release);
            if fresh != prev {
                let _ = wake.send(Msg::Read);
            }
        });
        if spawned.is_err() {
            BATTERY_BUSY.store(false, Ordering::Release);
        }
    }
    current
}

/// How often the list is read again while it is followed with the panel open.
const REFRESH: Duration = Duration::from_secs(3);

/// A reading that could not see the radio (the listing missed it, or its state was still `Unknown`) is not believed at once: the
/// last good one stays for up to `HOLD_READS` readings, taken `HOLD_WAIT` apart, and only then does the new one show (issue 3228:
/// Bluetooth turned on from the dock vanished or fell back to off until it had settled).
const HOLD_READS: u32 = 8;
const HOLD_WAIT: Duration = Duration::from_secs(1);

/// What to tell after a reading, and whether the reading was accepted (not held back by `last`). `transient` says the reading saw
/// no radio, or a radio whose state was not known yet; `held` counts the readings in a row that were not believed (kept by the
/// caller). Pure, so the rule is tested without a radio.
fn steady_settled(last: Option<&BluetoothSnapshot>, now: BluetoothSnapshot, transient: bool, held: &mut u32) -> (BluetoothSnapshot, bool) {
    if let Some(last) = last
        && transient
        && last.available
        && *held < HOLD_READS
    {
        *held += 1;
        return (last.clone(), false);
    }
    *held = if transient { (*held).max(1) } else { 0 };
    (now, true)
}

#[cfg(test)]
fn steady(last: Option<&BluetoothSnapshot>, now: BluetoothSnapshot, transient: bool, held: &mut u32) -> BluetoothSnapshot {
    steady_settled(last, now, transient, held).0
}

/// Whether a reading is in doubt: the reading itself was (`transient`: no radio, or one that does not know its state yet), or
/// it says the radio cannot be switched while the last good reading had it on (issue 3228: a connected radio that turns into
/// "unavailable" for a moment must not take the tile's connected state with it).
fn doubtful(last: Option<&BluetoothSnapshot>, now: &BluetoothSnapshot, transient: bool) -> bool {
    transient || (now.power == Power::Disabled && last.is_some_and(|l| l.available && l.power == Power::On))
}

/// How long after the start or after a word from Windows the quick reading goes on for a follower that is not a panel, and how often
/// it looks when that time has passed.
const SETTLE: Duration = Duration::from_secs(20);
const IDLE: Duration = Duration::from_secs(120);

/// Who follows. A panel that is open shows the list, so it looks every few seconds. HyperIsland follows all day with nothing open
/// (issue 3184: a reading is four device queries, a walk over the sound endpoints and the batteries' SetupAPI properties, every 3 s
/// for as long as the PC is on): it reads when Windows says something changed, looks quickly for a while after that (a headset's
/// music and voice come a few seconds after its connection), and otherwise only rarely.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Panel,
    Background,
}

/// How long the thread waits before it reads again when nothing was said: `quiet` is the time since the start or since the last word
/// from Windows.
fn wait_for(pace: Pace, quiet: Duration) -> Duration {
    match pace {
        Pace::Panel => REFRESH,
        Pace::Background if quiet < SETTLE => REFRESH,
        Pace::Background => IDLE,
    }
}

/// Follows Bluetooth with a panel open (see [`Pace::Panel`]).
pub fn subscribe(callback: impl Fn(&BluetoothSnapshot) + Send + Sync + 'static) -> Bluetooth {
    subscribe_paced(Pace::Panel, callback)
}

/// Follows Bluetooth (see the module docs): `callback` is called from the thread of its own, at once with the first reading and at
/// every change after it.
pub fn subscribe_paced(pace: Pace, callback: impl Fn(&BluetoothSnapshot) + Send + Sync + 'static) -> Bluetooth {
    let (tx, rx) = channel::<Msg>();
    let wake = tx.clone();
    let spawned = std::thread::Builder::new().name("rf-bluetooth".into()).spawn(move || {
        init_mta();
        let mut shown: Option<BluetoothSnapshot> = None;
        let mut good: Option<BluetoothSnapshot> = cached();
        let tell = |shown: &mut Option<BluetoothSnapshot>, s: BluetoothSnapshot| {
            if shown.as_ref() != Some(&s) {
                // (counts only: no name and no address goes into the log)
                let count = |has: fn(&Device) -> bool| s.devices.iter().filter(|d| has(d)).count();
                log::info!("bluetooth: {} connected, {} with music, {} with voice, {} with a battery", s.connected.len(), count(|d| d.music), count(|d| d.voice), count(|d| d.battery.is_some()));
                callback(&s);
                *shown = Some(s);
            }
        };
        let mut held = 0u32;
        let mut keep = Follow::new(&wake);
        let mut last_connected: Vec<String> = Vec::new();
        let read_and_tell = |keep: &mut Follow, shown: &mut Option<BluetoothSnapshot>, good: &mut Option<BluetoothSnapshot>, held: &mut u32, last_connected: &mut Vec<String>, force_battery: bool| {
            let (now, transient) = read_with_doubt_fast(keep, &wake, force_battery);
            let transient = doubtful(good.as_ref(), &now, transient);
            let (s, settled) = steady_settled(good.as_ref(), now, transient, held);
            if settled {
                *good = Some(s.clone());
                remember(&s);
            }
            // Refresh SetupAPI battery off-thread right away whenever the set of connected devices changes.
            if s.connected != *last_connected {
                *last_connected = s.connected.clone();
                if !s.connected.is_empty() && !force_battery {
                    let _ = cached_batteries(&wake, true);
                }
            }
            tell(shown, s);
        };
        read_and_tell(&mut keep, &mut shown, &mut good, &mut held, &mut last_connected, false);
        let mut heard = Instant::now();
        let mut last_read = Instant::now();
        loop {
            // (a reading that was not believed is looked at again soon)
            let wait = if held > 0 && held < HOLD_READS { HOLD_WAIT } else { wait_for(pace, heard.elapsed()) };
            let msg = match rx.recv_timeout(wait) {
                Ok(msg) => msg,
                // (music or voice can come or go with no word from the connection watchers: look again; the same reading is not told)
                Err(RecvTimeoutError::Timeout) => {
                    // the radio may have appeared or been recreated since the last read
                    keep.refresh_radio(&wake);
                    read_and_tell(&mut keep, &mut shown, &mut good, &mut held, &mut last_connected, false);
                    last_read = Instant::now();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let mut force_battery = false;
            match msg {
                Msg::Quit => break,
                Msg::Read => {
                    heard = Instant::now();
                    if should_read_now(last_read.elapsed()) {
                        // Leading edge after quiet: drain any already-queued pokes and read at once with 0 ms sleep.
                        while let Ok(queued) = rx.try_recv() {
                            match queued {
                                Msg::Quit => {
                                    keep.stop();
                                    return;
                                }
                                Msg::Refresh => force_battery = true,
                                Msg::Read => {}
                            }
                        }
                    } else {
                        while let Some(wait) = burst_wait(heard.elapsed()) {
                            match rx.recv_timeout(wait) {
                                Ok(Msg::Quit) => {
                                    keep.stop();
                                    return;
                                }
                                Ok(Msg::Refresh) => {
                                    force_battery = true;
                                    break;
                                }
                                Ok(Msg::Read) => continue,
                                Err(_) => break,
                            }
                        }
                    }
                }
                Msg::Refresh => {
                    force_battery = true;
                    heard = Instant::now();
                    while let Ok(queued) = rx.try_recv() {
                        if matches!(queued, Msg::Quit) {
                            keep.stop();
                            return;
                        }
                    }
                }
            }
            read_and_tell(&mut keep, &mut shown, &mut good, &mut held, &mut last_connected, force_battery);
            last_read = Instant::now();
        }
        keep.stop();
    });
    if let Err(e) = spawned {
        log::warn!("bluetooth: the thread did not start: {e}");
    }
    Bluetooth { tx }
}

/// Reads once on the calling thread (a probe). Blocks.
pub fn read_once() -> BluetoothSnapshot {
    init_mta();
    read()
}

fn radio() -> Option<Radio> {
    super::radio::find(super::radio::Kind::Bluetooth)
}

/// How long a cached reading stays fresh across panel reopenings: long enough to bridge a brief glitch right after closing or
/// switching, short enough that Bluetooth turned off in Windows is not hidden by an old connected snapshot.
const CACHE_FRESH: Duration = Duration::from_secs(10);

/// The last settled reading, kept across follower threads with its timestamp: a new panel's thread starts from it while fresh, so a
/// listing that misses the radio on its first reading does not show the tile as unavailable while the connection is still there.
static LAST: std::sync::Mutex<Option<(BluetoothSnapshot, Instant)>> = std::sync::Mutex::new(None);

fn fresh_cached(slot: Option<&(BluetoothSnapshot, Instant)>, now: Instant) -> Option<BluetoothSnapshot> {
    slot.filter(|(_, at)| now.saturating_duration_since(*at) < CACHE_FRESH).map(|(s, _)| s.clone())
}

fn cached() -> Option<BluetoothSnapshot> {
    LAST.lock().ok().and_then(|slot| fresh_cached(slot.as_ref(), Instant::now()))
}

fn remember(snapshot: &BluetoothSnapshot) {
    if let Ok(mut slot) = LAST.lock() {
        *slot = Some((snapshot.clone(), Instant::now()));
    }
}

/// The reading when the radio listing has no Bluetooth radio in it. The tile stays while the machine has an adapter
/// (issue 2745: the tile vanished again and again while Bluetooth was on and a keyboard was connected) and the state
/// reads as unavailable until a later reading finds the radio. No adapter means no tile as before.
fn without_radio(adapter_present: bool, version: Option<&'static str>) -> BluetoothSnapshot {
    if adapter_present {
        BluetoothSnapshot { available: true, power: Power::Disabled, version, ..Default::default() }
    } else {
        BluetoothSnapshot::default()
    }
}

fn read() -> BluetoothSnapshot {
    read_with_doubt().0
}

/// Fast follower read: reuses `Follow`'s cached `Radio`, Win32 `BluetoothFindFirstDevice` (`< 5 ms`), incremental `DeviceWatcher`
/// entries (`0 ms`), and asynchronous `BatteryCache` (`0 ms`) — zero WinRT `FindAllAsyncAqsFilter` or blocking SetupAPI scans.
fn read_with_doubt_fast(keep: &mut Follow, wake: &Sender<Msg>, force_battery: bool) -> (BluetoothSnapshot, bool) {
    let Some(radio) = keep.cached_radio(wake) else {
        return (without_radio(super::btaudio::adapter_present(), adapter_version()), true);
    };
    let doubt = radio.State().map_or(true, |s| s == RadioState::Unknown);
    let snapshot = read_radio_fast(&radio, &keep.watched(), &cached_batteries(wake, force_battery));
    if !doubt && snapshot.power != Power::Disabled {
        remember(&snapshot);
    }
    (snapshot, doubt)
}

fn read_radio_fast(radio: &Radio, watched: &[Vec<WatchedEntry>; 4], setupapi_batteries: &[(String, u8)]) -> BluetoothSnapshot {
    let power = super::radio::power_of(radio);
    let version = adapter_version();
    if power != Power::On {
        return BluetoothSnapshot { available: true, power, version, ..Default::default() };
    }
    let classic = super::btaudio::classic_paired();
    let (connected, paired, addresses, batteries) = collect_watched(&classic, watched, setupapi_batteries);
    let sounds = super::btaudio::sounds();
    let mut devices = paired_only(with_details(devices_of(paired, &connected), &addresses, &batteries, &super::btaudio::audio_of(&sounds), &super::btaudio::sound_links(&sounds)));
    // Keep connected devices first if audio link state promoted or demoted any row.
    devices.sort_by_key(|d| !d.connected);
    // (the names the tile tells are the rows' own: a device listed twice is told once, by the name its row has)
    let connected = devices.iter().filter(|d| d.connected).map(|d| d.name.clone()).collect();
    BluetoothSnapshot { available: true, power, connected, devices, version }
}

/// The reading, and whether it is in doubt: no radio in the listing, or a radio that does not know its state yet (what an adapter
/// that is coming up says). The state `Unknown` reads as off, and a missing radio as unavailable (see `power_of`, `without_radio`).
fn read_with_doubt() -> (BluetoothSnapshot, bool) {
    let Some(radio) = radio() else { return (without_radio(super::btaudio::adapter_present(), adapter_version()), true) };
    let doubt = radio.State().map_or(true, |s| s == RadioState::Unknown);
    let snapshot = read_radio(&radio);
    if !doubt && snapshot.power != Power::Disabled {
        remember(&snapshot);
    }
    (snapshot, doubt)
}

fn read_radio(radio: &Radio) -> BluetoothSnapshot {
    let power = super::radio::power_of(radio);
    let version = adapter_version();
    if power != Power::On {
        return BluetoothSnapshot { available: true, power, version, ..Default::default() };
    }
    let (connected, mut addresses) = found(selectors());
    let (paired, more) = found(paired_selectors());
    addresses.extend(more);
    // (one walk over the sound endpoints, which opens nothing on their drivers: this is read again every few seconds)
    let sounds = super::btaudio::sounds();
    let mut devices = paired_only(with_details(devices_of(paired, &connected), &addresses, &super::btaudio::battery_levels(), &super::btaudio::audio_of(&sounds), &super::btaudio::sound_links(&sounds)));
    // Keep connected devices first if audio link state promoted or demoted any row.
    devices.sort_by_key(|d| !d.connected);
    // (the names the tile tells are the rows' own: a device listed twice is told once, by the name its row has)
    let connected = devices.iter().filter(|d| d.connected).map(|d| d.name.clone()).collect();
    BluetoothSnapshot { available: true, power, connected, devices, version }
}

fn paired_selectors() -> Vec<windows::core::HSTRING> {
    let mut v = Vec::new();
    if let Ok(s) = BluetoothDevice::GetDeviceSelectorFromPairingState(true) {
        v.push(s);
    }
    if let Ok(s) = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) {
        v.push(s);
    }
    v
}

fn selectors() -> Vec<windows::core::HSTRING> {
    let mut v = Vec::new();
    if let Ok(s) = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected) {
        v.push(s);
    }
    if let Ok(s) = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected) {
        v.push(s);
    }
    v
}

/// The devices the selectors find: their names, each once, in the order Windows gave them; and (name, address) for every one
/// whose id carries an address.
fn found(selectors: Vec<windows::core::HSTRING>) -> (Vec<String>, Vec<(String, String)>) {
    let (mut names, mut addresses): (Vec<String>, Vec<(String, String)>) = (Vec::new(), Vec::new());
    for sel in selectors {
        let Some(found) = DeviceInformation::FindAllAsyncAqsFilter(&sel).ok().and_then(|op| op.join().ok()) else { continue };
        for d in found {
            if let Ok(n) = d.Name() {
                let n = n.to_string();
                if n.trim().is_empty() {
                    continue;
                }
                if let Some(a) = d.Id().ok().and_then(|id| super::btaudio::address_of_winrt_id(&id.to_string())) {
                    addresses.push((n.clone(), a));
                }
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    (names, addresses)
}

fn battery_from_props(props: &IMapView<HSTRING, IInspectable>) -> Option<u8> {
    let v = props.Lookup(&HSTRING::from(BATTERY_KEY)).ok()?;
    let n = v.cast::<IPropertyValue>().ok()?.GetUInt8().ok()?;
    (n <= 100).then_some(n)
}

/// The four watcher selectors in slot order: `[connected_classic, connected_le, paired_classic, paired_le]`.
fn watcher_selectors() -> [(usize, Option<HSTRING>); 4] {
    [
        (0, BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).ok()),
        (1, BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).ok()),
        (2, BluetoothDevice::GetDeviceSelectorFromPairingState(true).ok()),
        (3, BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).ok()),
    ]
}

/// The handlers that make the thread read again, and what is needed to take them off.
struct Follow {
    radio: Option<(Radio, i64)>,
    watchers: Vec<(DeviceWatcher, i64, i64, i64, i64)>,
    cache: Arc<Mutex<WatcherCache>>,
    audio: Option<(IMMDeviceEnumerator, IMMNotificationClient)>,
}

impl Follow {
    fn new(wake: &Sender<Msg>) -> Follow {
        let audio = unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok().and_then(|en| {
            let events: IMMNotificationClient = AudioEvents { tx: wake.clone() }.into();
            unsafe { en.RegisterEndpointNotificationCallback(&events) }.ok().map(|()| (en, events))
        });
        let cache = Arc::new(Mutex::new(WatcherCache::default()));
        let mut f = Follow { radio: None, watchers: Vec::new(), cache: cache.clone(), audio };
        f.refresh_radio(wake);
        let props: IIterable<HSTRING> = vec![HSTRING::from(BATTERY_KEY)].into();
        for (slot, sel) in watcher_selectors() {
            let Some(sel) = sel else { continue };
            let Ok(w) = DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(&sel, &props) else { continue };
            let (a, u, r, e) = (poke(wake), poke(wake), poke(wake), poke(wake));
            let (c_add, c_upd, c_rem, c_end) = (cache.clone(), cache.clone(), cache.clone(), cache.clone());
            let tokens = (
                w.Added(&TypedEventHandler::new(move |_, info: Ref<DeviceInformation>| {
                    if let Some(info) = info.as_ref()
                        && let (Ok(id), Ok(name)) = (info.Id(), info.Name())
                    {
                        let name = name.to_string();
                        if !name.trim().is_empty() {
                            let id_s = id.to_string();
                            let address = super::btaudio::address_of_winrt_id(&id_s);
                            let battery = info.Properties().ok().and_then(|p| battery_from_props(&p));
                            if let Ok(mut c) = c_add.lock() {
                                c.upsert(slot, id_s, WatchedEntry { name, address, battery });
                            }
                            a();
                        }
                    }
                    Ok(())
                })),
                w.Updated(&TypedEventHandler::new(move |_, update: Ref<DeviceInformationUpdate>| {
                    if let Some(update) = update.as_ref()
                        && let Ok(id) = update.Id()
                    {
                        let battery = update.Properties().ok().and_then(|p| battery_from_props(&p));
                        let changed = c_upd.lock().ok().is_some_and(|mut c| c.update_battery(slot, &id.to_string(), battery));
                        if changed {
                            u();
                        }
                    }
                    Ok(())
                })),
                w.Removed(&TypedEventHandler::new(move |_, update: Ref<DeviceInformationUpdate>| {
                    if let Some(update) = update.as_ref()
                        && let Ok(id) = update.Id()
                    {
                        let removed = c_rem.lock().ok().is_some_and(|mut c| c.remove(slot, &id.to_string()));
                        if removed {
                            r();
                        }
                    }
                    Ok(())
                })),
                w.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
                    if let Ok(mut c) = c_end.lock() {
                        c.mark_ready(slot);
                    }
                    e();
                    Ok(())
                })),
            );
            if let (Ok(a), Ok(u), Ok(r), Ok(e)) = tokens
                && w.Start().is_ok()
            {
                f.watchers.push((w, a, u, r, e));
            }
        }
        f
    }

    fn watched(&self) -> [Vec<WatchedEntry>; 4] {
        self.cache.lock().map(|c| c.snapshot()).unwrap_or_default()
    }

    /// Reuses the cached `Radio` handle while its state answers cleanly (skipping `Radio::GetRadiosAsync()` on every event);
    /// re-discovers it only when missing or reporting `Unknown` / an error.
    fn cached_radio(&mut self, wake: &Sender<Msg>) -> Option<Radio> {
        if let Some((r, _)) = &self.radio
            && r.State().is_ok_and(|s| s != RadioState::Unknown)
        {
            return Some(r.clone());
        }
        self.refresh_radio(wake);
        self.radio.as_ref().map(|(r, _)| r.clone())
    }

    /// Puts the state handler on the radio (again, when there is a different one than before).
    fn refresh_radio(&mut self, wake: &Sender<Msg>) {
        let Some(r) = radio() else {
            self.radio = None;
            return;
        };
        if self.radio.as_ref().is_some_and(|(old, _)| *old == r) {
            return;
        }
        if let Some((old, t)) = self.radio.take() {
            let _ = old.RemoveStateChanged(t);
        }
        let p = poke(wake);
        if let Ok(t) = r.StateChanged(&TypedEventHandler::new(move |_, _| {
            p();
            Ok(())
        })) {
            self.radio = Some((r, t));
        }
    }

    fn stop(&mut self) {
        if let Some((r, t)) = self.radio.take() {
            let _ = r.RemoveStateChanged(t);
        }
        for (w, a, u, r, e) in self.watchers.drain(..) {
            let _ = w.Stop();
            let _ = w.RemoveAdded(a);
            let _ = w.RemoveUpdated(u);
            let _ = w.RemoveRemoved(r);
            let _ = w.RemoveEnumerationCompleted(e);
        }
        if let Some((en, events)) = self.audio.take() {
            unsafe {
                let _ = en.UnregisterEndpointNotificationCallback(&events);
            }
        }
    }
}

/// Core Audio endpoint callbacks: Bluetooth A2DP/HFP endpoints transition between ACTIVE and UNPLUGGED after the ACL link
/// settles (without always firing WinRT's Bluetooth DeviceWatcher), so listening here lets the panel sync right away.
#[implement(IMMNotificationClient)]
struct AudioEvents {
    tx: Sender<Msg>,
}

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for AudioEvents_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> windows::core::Result<()> {
        let _ = self.tx.send(Msg::Read);
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(Msg::Read);
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(Msg::Read);
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, _flow: EDataFlow, _role: ERole, _id: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(Msg::Read);
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

fn poke(wake: &Sender<Msg>) -> impl Fn() + Send + 'static {
    let tx = wake.clone();
    move || {
        let _ = tx.send(Msg::Read);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue 8002: words that never stop coming do not put the reading off for good.
    #[test]
    fn a_burst_that_does_not_end_is_read_after_a_second() {
        assert_eq!(burst_wait(Duration::ZERO), Some(BURST));
        assert_eq!(burst_wait(Duration::from_millis(900)), Some(Duration::from_millis(100)));
        assert_eq!(burst_wait(BURST_MOST), None);
        assert_eq!(burst_wait(Duration::from_secs(40)), None);
    }

    /// First event after quiet reads at once (0 ms sleep); rapid follow-up events within `BURST` coalesce.
    #[test]
    fn leading_edge_reads_immediately_after_quiet_and_coalesces_followups() {
        assert!(!should_read_now(Duration::ZERO));
        assert!(!should_read_now(Duration::from_millis(199)));
        assert!(should_read_now(BURST));
        assert!(should_read_now(Duration::from_secs(5)));
    }

    /// Fast-path watcher merge combines Win32 classic devices, BLE watcher entries, inline watcher batteries, and SetupAPI
    /// fallback batteries without calling `FindAllAsyncAqsFilter`.
    #[test]
    fn collect_watched_merges_classic_ble_and_inline_battery_without_find_all() {
        let classic = vec![("iBall SoundStar".to_string(), "3021BF30CE8C".to_string(), true)];
        let watched = [
            vec![],
            vec![WatchedEntry { name: "MX Master 3S".into(), address: Some("F00DCAFE0001".into()), battery: Some(85) }],
            vec![],
            vec![WatchedEntry { name: "MX Master 3S".into(), address: Some("F00DCAFE0001".into()), battery: Some(85) }],
        ];
        let setupapi = vec![("3021BF30CE8C".to_string(), 100), ("F00DCAFE0001".to_string(), 40)];
        let (connected, paired, addresses, batteries) = collect_watched(&classic, &watched, &setupapi);
        assert_eq!(connected, ["iBall SoundStar", "MX Master 3S"]);
        assert_eq!(paired, ["iBall SoundStar", "MX Master 3S"]);
        assert_eq!(addresses[0], ("iBall SoundStar".to_string(), "3021BF30CE8C".to_string()));
        assert_eq!(batteries, [("F00DCAFE0001".to_string(), 85), ("3021BF30CE8C".to_string(), 100)]);
    }

    #[test]
    fn a_device_gets_its_battery_and_its_sound_by_its_address() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let list = devices_of(names(&["Kulaklık", "Fare", "Klavye"]), &names(&["Fare"]));
        let addresses = vec![("Fare".to_string(), "F00DCAFE0001".to_string()), ("Kulaklık".to_string(), "94DB56ABCDEF".to_string())];
        let out = with_details(list, &addresses, &[("F00DCAFE0001".to_string(), 49)], &["94DB56ABCDEF".to_string()], &[]);
        let shown: Vec<(&str, Option<u8>, bool, bool)> = out.iter().map(|d| (d.name.as_str(), d.battery, d.audio, d.address.is_some())).collect();
        assert_eq!(shown, [("Fare", Some(49), false, true), ("Klavye", None, false, false), ("Kulaklık", None, true, true)]);
        // a phone that Windows lists twice (classic and low energy, one address): one row, connected, under its longer name
        let twice = devices_of(names(&["Alex's iPhone", "Klavye"]), &names(&["4"]));
        let phone = vec![("4".to_string(), "AABBCCDDEEFF".to_string()), ("Alex's iPhone".to_string(), "AABBCCDDEEFF".to_string())];
        let out = with_details(twice, &phone, &[("AABBCCDDEEFF".to_string(), 49)], &[], &[]);
        let shown: Vec<(&str, bool, Option<u8>)> = out.iter().map(|d| (d.name.as_str(), d.connected, d.battery)).collect();
        assert_eq!(shown, [("Alex's iPhone", true, Some(49)), ("Klavye", false, None)]);
        // two devices without an address are two devices, whatever their names
        let none = with_details(devices_of(names(&["a", "b"]), &[]), &[], &[], &[], &[]);
        assert_eq!(none.len(), 2);
    }

    #[test]
    fn music_and_voice_go_to_the_row_of_the_address_and_survive_two_entries_becoming_one() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let list = devices_of(names(&["Headset LE", "Mouse"]), &names(&["Headset"]));
        let addresses = vec![("Headset".to_string(), "A".to_string()), ("Headset LE".to_string(), "A".to_string()), ("Mouse".to_string(), "B".to_string())];
        let sound = [("A".to_string(), true, true), ("C".to_string(), true, false)];
        let out = with_details(list, &addresses, &[("A".to_string(), 40)], &["A".to_string()], &sound);
        let shown: Vec<(&str, bool, bool, Option<u8>)> = out.iter().map(|d| (d.name.as_str(), d.music, d.voice, d.battery)).collect();
        assert_eq!(shown, [("Headset LE", true, true, Some(40)), ("Mouse", false, false, None)]);
        // the flags and the battery of the second entry reach the one row, also when the first had none
        let two = vec![
            Device { name: "a".into(), connected: true, ..Default::default() },
            Device { name: "bb".into(), ..Default::default() },
        ];
        let one_address = vec![("a".to_string(), "A".to_string()), ("bb".to_string(), "A".to_string())];
        let out = with_details(two, &one_address, &[("A".to_string(), 7)], &[], &[("A".to_string(), false, true)]);
        assert_eq!((out.len(), out[0].music, out[0].voice, out[0].battery), (1, false, true, Some(7)));
    }

    /// Issue 1325: earbuds Windows' own Settings shows as "Paired" were shown as connected: their low energy side stays connected
    /// (it reports the battery) while their sound is not. A device with sound counts as connected when its sound is (music or
    /// voice), as in Windows; one without sound as before.
    #[test]
    fn earbuds_whose_sound_is_not_connected_are_not_connected() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let list = devices_of(names(&["Buds Pro", "Fare"]), &names(&["Buds Pro LE", "Fare"]));
        let addresses = vec![("Buds Pro".to_string(), "A".to_string()), ("Buds Pro LE".to_string(), "A".to_string()), ("Fare".to_string(), "B".to_string())];
        let out = with_details(list.clone(), &addresses, &[("A".to_string(), 80)], &["A".to_string()], &[("A".to_string(), false, false)]);
        let shown: Vec<(&str, bool)> = out.iter().map(|d| (d.name.as_str(), d.connected)).collect();
        assert_eq!(shown, [("Buds Pro LE", false), ("Fare", true)]);
        // their sound connected: connected
        let out = with_details(list, &addresses, &[], &["A".to_string()], &[("A".to_string(), true, false)]);
        assert!(out[0].connected);
    }

    /// A Bluetooth headset whose Core Audio endpoint (music or voice) is already active counts as connected even if WinRT's
    /// connected-device selector has not caught up yet.
    #[test]
    fn an_audio_device_with_active_sound_counts_as_connected_even_when_winrt_lags() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // WinRT reports nothing connected yet, while Core Audio already has stereo + voice active for "iBall SoundStar".
        let list = devices_of(names(&["IT-14S B", "iBall SoundStar"]), &[]);
        let addresses = vec![("IT-14S B".to_string(), "111111111111".to_string()), ("iBall SoundStar".to_string(), "222222222222".to_string())];
        let mut out = with_details(
            list,
            &addresses,
            &[("222222222222".to_string(), 100)],
            &["111111111111".to_string(), "222222222222".to_string()],
            &[("111111111111".to_string(), false, false), ("222222222222".to_string(), true, true)],
        );
        out.sort_by_key(|d| !d.connected);
        let shown: Vec<(&str, bool, bool, bool, Option<u8>)> = out.iter().map(|d| (d.name.as_str(), d.connected, d.music, d.voice, d.battery)).collect();
        assert_eq!(shown, [("iBall SoundStar", true, true, true, Some(100)), ("IT-14S B", false, false, false, None)]);
    }

    /// Issue 8002: a dual-mode headset (Classic audio MAC + separate BLE address under the same name) stays stuck on
    /// connected after powering off if the lingering BLE address wins over the paired Classic audio MAC, or lags on connect
    /// when BLE appears before Classic.
    #[test]
    fn a_dual_mode_headset_with_a_lingering_ble_address_clears_connected_when_sound_stops() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // BLE still reports "soundcore Liberty 4 NC" connected (first in `addresses`), while paired Classic holds the audio MAC.
        let list = devices_of(names(&["soundcore Liberty 4 NC"]), &names(&["soundcore Liberty 4 NC"]));
        let addresses = vec![
            ("soundcore Liberty 4 NC".to_string(), "FB9988776655".to_string()),
            ("soundcore Liberty 4 NC".to_string(), "AA1122334455".to_string()),
        ];
        // Headphones powered off: audio endpoint is no longer active -> must clear connected even though BLE lingered.
        let off = with_details(
            list.clone(),
            &addresses,
            &[("FB9988776655".to_string(), 60)],
            &["AA1122334455".to_string()],
            &[("AA1122334455".to_string(), false, false)],
        );
        assert_eq!(off.len(), 1);
        assert!(!off[0].connected);
        assert!(off[0].audio);
        assert_eq!(off[0].address.as_deref(), Some("AA1122334455"));
        // Headphones connecting (A2DP active while BLE arrived first): connects immediately and keeps BLE battery.
        let on = with_details(
            list,
            &addresses,
            &[("FB9988776655".to_string(), 60)],
            &["AA1122334455".to_string()],
            &[("AA1122334455".to_string(), true, false)],
        );
        assert_eq!(on.len(), 1);
        assert!(on[0].connected);
        assert!(on[0].music);
        assert_eq!(on[0].battery, Some(60));
    }

    /// A headset taken off the PC long ago was still shown, as connected, because Windows still called it that. The second entry of a
    /// paired device (its low energy side, under another name) belongs to that device and stays with it.
    #[test]
    fn a_device_that_is_no_longer_paired_is_not_listed() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let list = devices_of(names(&["Buds", "Alex's iPhone"]), &names(&["Old headset", "4"]));
        let phone = vec![("4".to_string(), "A".to_string()), ("Alex's iPhone".to_string(), "A".to_string()), ("Old headset".to_string(), "B".to_string())];
        let out = paired_only(with_details(list, &phone, &[], &[], &[]));
        let shown: Vec<(&str, bool)> = out.iter().map(|d| (d.name.as_str(), d.connected)).collect();
        assert_eq!(shown, [("Alex's iPhone", true), ("Buds", false)]);
        // nothing is paired, or the paired ones could not be read: what is connected is shown
        assert_eq!(paired_only(devices_of(Vec::new(), &names(&["Mouse"]))).len(), 1);
    }

    #[test]
    fn the_paired_devices_are_listed_once_with_the_connected_ones_first() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let list = devices_of(names(&["Klavye", "kulaklık", "Fare", "Hoparlör", "Fare"]), &names(&["Fare", "Kumanda"]));
        let shown: Vec<(&str, bool)> = list.iter().map(|d| (d.name.as_str(), d.connected)).collect();
        assert_eq!(shown, [("Fare", true), ("Kumanda", true), ("Hoparlör", false), ("Klavye", false), ("kulaklık", false)]);
        assert!(devices_of(Vec::new(), &[]).is_empty());
    }

    #[test]
    fn a_missing_radio_keeps_the_tile_while_the_adapter_is_there() {
        // issue 2745: Bluetooth on and a keyboard connected and still the tile came and went with the radio listing
        let s = without_radio(true, Some("5.4"));
        assert!(s.available);
        assert_eq!(s.power, Power::Disabled);
        assert_eq!(s.version, Some("5.4"));
        assert!(s.connected.is_empty() && s.devices.is_empty());
        // no adapter at all: no tile
        assert_eq!(without_radio(false, None), BluetoothSnapshot::default());
    }

    /// Issue 3184: the follower that runs all day (HyperIsland) must not read every 3 s for ever.
    #[test]
    fn a_background_follower_looks_often_only_just_after_a_word_from_windows() {
        let s = Duration::from_secs;
        assert_eq!(wait_for(Pace::Panel, s(0)), REFRESH);
        assert_eq!(wait_for(Pace::Panel, s(3600)), REFRESH, "an open panel keeps its pace");
        assert_eq!(wait_for(Pace::Background, s(0)), REFRESH);
        assert_eq!(wait_for(Pace::Background, SETTLE - Duration::from_millis(1)), REFRESH);
        assert_eq!(wait_for(Pace::Background, SETTLE), IDLE);
        assert_eq!(wait_for(Pace::Background, s(3600)), IDLE);
    }

    /// Issue 3228: an adapter that is coming up leaves the radio listing or says "unknown" for a moment; the tile must not follow.
    #[test]
    fn a_reading_with_no_radio_in_it_is_not_believed_at_once_and_not_for_ever() {
        let on = BluetoothSnapshot { available: true, power: Power::On, connected: vec!["Fare".into()], ..Default::default() };
        let gone = without_radio(true, None);
        let mut held = 0;
        // the radio is missing for a moment: the last good reading stays, for as many readings as it is allowed to
        for _ in 0..HOLD_READS {
            assert_eq!(steady(Some(&on), gone.clone(), true, &mut held), on);
        }
        // it did not come back: what was read is told, and it stays told (no new hold until a real reading has come)
        assert_eq!(steady(Some(&on), gone.clone(), true, &mut held), gone);
        assert_eq!(steady(Some(&on), gone.clone(), true, &mut held), gone);
        // a real reading is told as it is and the hold starts afresh
        let off = BluetoothSnapshot { available: true, power: Power::Off, ..Default::default() };
        assert_eq!(steady(Some(&on), off.clone(), false, &mut held), off);
        assert_eq!(held, 0);
        assert_eq!(steady(Some(&off), gone.clone(), true, &mut held), off);
        // nothing told before, or a machine with no adapter: nothing to hold
        let mut fresh = 0;
        assert_eq!(steady(None, gone.clone(), true, &mut fresh), gone);
        assert_eq!(fresh, 1, "a first reading that saw no radio is asked again after a second, not after the full refresh");
        assert_eq!(steady(Some(&BluetoothSnapshot::default()), BluetoothSnapshot::default(), true, &mut fresh), BluetoothSnapshot::default());
    }

    /// Issue 3228: a connected radio that reads "disabled" for a moment must not turn the tile unavailable.
    #[test]
    fn a_disabled_reading_does_not_take_back_a_radio_that_was_on() {
        let on = BluetoothSnapshot { available: true, power: Power::On, connected: vec!["Fare".into()], ..Default::default() };
        let off = BluetoothSnapshot { available: true, power: Power::Off, ..Default::default() };
        let disabled = BluetoothSnapshot { available: true, power: Power::Disabled, ..Default::default() };
        assert!(doubtful(Some(&on), &disabled, false));
        assert!(doubtful(Some(&on), &disabled, true));
        assert!(!doubtful(Some(&off), &disabled, false));
        assert!(!doubtful(None, &disabled, false));
        assert!(!doubtful(Some(&on), &off, false));
    }

    #[test]
    fn a_default_snapshot_is_no_radio_and_nothing_connected() {
        let s = BluetoothSnapshot::default();
        assert!(!s.available && s.connected.is_empty());
        assert_eq!(s.power, Power::Off);
    }

    #[test]
    fn expired_cache_does_not_hold_stale_connected_state() {
        let on = BluetoothSnapshot { available: true, power: Power::On, connected: vec!["Buds".into()], ..Default::default() };
        let t0 = Instant::now();
        let slot = Some((on.clone(), t0));
        assert_eq!(fresh_cached(slot.as_ref(), t0 + CACHE_FRESH - Duration::from_millis(1)), Some(on));
        assert_eq!(fresh_cached(slot.as_ref(), t0 + CACHE_FRESH), None, "stale cache must expire");
    }

    #[test]
    fn settled_disabled_reading_marks_state_as_settled() {
        let on = BluetoothSnapshot { available: true, power: Power::On, connected: vec!["Buds".into()], ..Default::default() };
        let gone = without_radio(true, None);
        let mut held = 0;
        for _ in 0..HOLD_READS {
            let (snap, settled) = steady_settled(Some(&on), gone.clone(), true, &mut held);
            assert_eq!(snap, on);
            assert!(!settled);
        }
        let (snap, settled) = steady_settled(Some(&on), gone.clone(), true, &mut held);
        assert_eq!(snap, gone);
        assert!(settled, "after HOLD_READS the settled state replaces the old cached snapshot");
    }
}
