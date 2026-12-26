//! The sync status File Explorer's Status column shows: `System.StorageProviderUIStatus` of an item.
//!
//! Its value is a property store packed into a blob: `System.StorageProviderState` (online-only, up to date, pending, syncing, error)
//! and `System.StorageProviderCustomStates`, a second packed store with the marks of the sync program itself, each with its text and
//! its icon (OneDrive: "Shared", "Shortcut", "Excluded from sync"). The program answers through a handler of its sync root, so this
//! works for every Cloud Files provider that reports a state, and gives nothing for the others.
//!
//! Reading it does not download an online-only file: 20 reads in a row of a 40 MB OneDrive file left it at 0 bytes on the disk.
//!
//! The handlers are asked on one thread of their own, never the UI thread nor the shared shell thread: one that never answers stops
//! only these marks.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rf_core::syncstate::{SyncMark, SyncState, SyncStatus, icon_reference};
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Variant::{VARENUM, VT_BLOB, VT_LPWSTR, VT_UI1, VT_UI4, VT_VECTOR};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPersistSerializedPropStorage, IPropertyStore, PCUSERIALIZEDPROPSTORAGE, PSCreateMemoryPropertyStore, PSGetPropertyKeyFromName,
};
use windows::Win32::UI::Shell::{IShellFolder, IShellItem2, SHBindToObject, SHCreateItemWithParent, SHParseDisplayName};
use windows::core::{Interface, PCWSTR, PWSTR, w};

use crate::overlays::Pidl;
use crate::wide::wide;

type Job = Box<dyn FnOnce() + Send>;

/// How long the answer for one batch is waited for.
const LONGEST: Duration = Duration::from_secs(30);

fn worker() -> &'static Mutex<mpsc::Sender<Job>> {
    static WORKER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new().name("syncstatus".into()).spawn(move || {
            // SAFETY: COM is set up once for this thread, which lives as long as the process.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            for job in rx {
                job();
            }
        });
        Mutex::new(tx)
    })
}

struct Keys {
    ui_status: PROPERTYKEY,
    state: PROPERTYKEY,
    custom: PROPERTYKEY,
    labels: PROPERTYKEY,
    icons: PROPERTYKEY,
}

fn keys() -> Option<&'static Keys> {
    static KEYS: OnceLock<Option<Keys>> = OnceLock::new();
    let key = |name: PCWSTR| {
        let mut k = PROPERTYKEY::default();
        // SAFETY: `name` is a NUL-terminated literal, `k` a valid out pointer.
        unsafe { PSGetPropertyKeyFromName(name, &mut k) }.ok().map(|_| k)
    };
    KEYS.get_or_init(|| {
        Some(Keys {
            ui_status: key(w!("System.StorageProviderUIStatus"))?,
            state: key(w!("System.StorageProviderState"))?,
            custom: key(w!("System.StorageProviderCustomStates"))?,
            labels: key(w!("System.ItemCustomState.Values"))?,
            icons: key(w!("System.ItemCustomState.IconReferences"))?,
        })
    })
    .as_ref()
}

/// The property store packed into `v` (a blob, or a vector of bytes).
fn unpack(v: &PROPVARIANT) -> Option<IPropertyStore> {
    // SAFETY: the union member read is the one the variant's type names; the bytes live as long as `v`, and the store copies them.
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        let (data, len) = if inner.vt == VT_BLOB {
            (inner.Anonymous.blob.pBlobData, inner.Anonymous.blob.cbSize)
        } else if inner.vt == VARENUM(VT_VECTOR.0 | VT_UI1.0) {
            (inner.Anonymous.caub.pElems, inner.Anonymous.caub.cElems)
        } else {
            return None;
        };
        if data.is_null() || len == 0 {
            return None;
        }
        let mut raw = std::ptr::null_mut();
        PSCreateMemoryPropertyStore(&IPropertyStore::IID, &mut raw).ok()?;
        let store = (!raw.is_null()).then(|| IPropertyStore::from_raw(raw))?;
        store.cast::<IPersistSerializedPropStorage>().ok()?.SetPropertyStorage(PCUSERIALIZEDPROPSTORAGE(data as isize), len).ok()?;
        Some(store)
    }
}

fn number(v: &PROPVARIANT) -> Option<u32> {
    // SAFETY: as in `unpack`.
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        (inner.vt == VT_UI4).then(|| inner.Anonymous.ulVal)
    }
}

fn strings(v: &PROPVARIANT) -> Vec<String> {
    // SAFETY: as in `unpack`.
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        if inner.vt != VARENUM(VT_VECTOR.0 | VT_LPWSTR.0) || inner.Anonymous.calpwstr.pElems.is_null() {
            return Vec::new();
        }
        let list: &[PWSTR] = std::slice::from_raw_parts(inner.Anonymous.calpwstr.pElems, inner.Anonymous.calpwstr.cElems as usize);
        list.iter().map(|s| if s.is_null() { String::new() } else { s.to_string().unwrap_or_default() }).collect()
    }
}

fn status_of(item: &IShellItem2, k: &Keys) -> Option<SyncStatus> {
    // SAFETY: the keys are valid for the calls; each variant is owned here and cleared on drop.
    unsafe {
        let ui = unpack(&item.GetProperty(&k.ui_status).ok()?)?;
        let state = ui.GetValue(&k.state).ok().as_ref().and_then(number).and_then(SyncState::from_windows);
        let mut marks = Vec::new();
        if let Some(custom) = ui.GetValue(&k.custom).ok().as_ref().and_then(unpack) {
            let labels = custom.GetValue(&k.labels).map(|v| strings(&v)).unwrap_or_default();
            let icons = custom.GetValue(&k.icons).map(|v| strings(&v)).unwrap_or_default();
            marks = labels
                .into_iter()
                .enumerate()
                .map(|(i, label)| SyncMark { label, icon: icons.get(i).and_then(|r| icon_reference(&crate::localized::expand_env(r))) })
                .collect();
        }
        Some(SyncStatus { state, marks })
    }
}

fn folder_of(dir: &Path) -> Option<IShellFolder> {
    let w = wide(dir);
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `w` is NUL-terminated; the list is owned by `Pidl` from here and valid for the bind.
    unsafe {
        SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).ok()?;
        let pidl = Pidl(pidl);
        SHBindToObject(None, pidl.0, None).ok()
    }
}

/// The sync status of the items `names` of `dir`, for each item Windows has one for. Stops early when `cancel` is set.
/// Blocking (about 10 ms an item with OneDrive): call off the UI thread, for the items on screen only.
pub fn read(dir: &Path, names: Vec<String>, cancel: Arc<AtomicBool>) -> Vec<(String, SyncStatus)> {
    let dir = dir.to_path_buf();
    let stop = cancel.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let job = move || {
        let mut out = Vec::new();
        if let (Some(k), Some(folder)) = (keys(), folder_of(&dir)) {
            for name in names {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let mut w = wide(&name);
                let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
                // SAFETY: `w` is NUL-terminated and writable as the call wants; the child list is owned by `Pidl` from here.
                if unsafe { folder.ParseDisplayName(HWND::default(), None, PWSTR(w.as_mut_ptr()), None, &mut child, std::ptr::null_mut()) }.is_err() {
                    continue;
                }
                let child = Pidl(child);
                // SAFETY: `child` is a list relative to `folder`.
                let Ok(item) = (unsafe { SHCreateItemWithParent::<_, IShellItem2>(None, &folder, child.0) }) else { continue };
                if let Some(s) = status_of(&item, k) {
                    out.push((name, s));
                }
            }
        }
        let _ = tx.send(out);
    };
    if worker().lock().send(Box::new(job)).is_err() {
        return Vec::new();
    }
    // (a sync program that never answers holds only the thread above: the caller's is given back when the folder is left, or after a while)
    let asked = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(out) => return out,
            Err(mpsc::RecvTimeoutError::Timeout) if !stop.load(Ordering::Relaxed) && asked.elapsed() < LONGEST => {}
            Err(_) => return Vec::new(),
        }
    }
}
