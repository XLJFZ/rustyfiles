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
use windows::Win32::System::Variant::{VARENUM, VT_BLOB, VT_I4, VT_LPWSTR, VT_UI1, VT_UI4, VT_UNKNOWN, VT_VECTOR};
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

/// The property store packed into `v` (a blob, a vector of bytes, or an `IPropertyStore` directly).
fn unpack(v: &PROPVARIANT) -> Option<IPropertyStore> {
    // SAFETY: the union member read is the one the variant's type names; the bytes live as long as `v`, and the store copies them.
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        if inner.vt == VT_UNKNOWN {
            return inner.Anonymous.punkVal.as_ref()?.cast::<IPropertyStore>().ok();
        }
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

/// Extracts a non-negative 32-bit state code from a `VT_UI4` or `VT_I4` property value.
fn number(v: &PROPVARIANT) -> Option<u32> {
    // SAFETY: as in `unpack`.
    unsafe {
        let inner = &v.Anonymous.Anonymous;
        if inner.vt == VT_UI4 {
            Some(inner.Anonymous.ulVal)
        } else if inner.vt == VT_I4 {
            u32::try_from(inner.Anonymous.lVal).ok()
        } else {
            None
        }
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

/// Resolves a [`SyncStatus`] from `System.StorageProviderUIStatus` and a lazy fallback read of
/// `System.StorageProviderState` (issue 6303: providers such as Synology Drive report a folder's
/// state on `System.StorageProviderState` even when `System.StorageProviderUIStatus` is absent or
/// omits the state).
fn status_from_variants(ui_prop: Option<&PROPVARIANT>, state_prop: impl FnOnce() -> Option<PROPVARIANT>, k: &Keys) -> Option<SyncStatus> {
    let ui = ui_prop.and_then(unpack);
    // SAFETY: the keys are valid for the calls; each variant is owned here and cleared on drop.
    unsafe {
        let state = ui
            .as_ref()
            .and_then(|ui| ui.GetValue(&k.state).ok())
            .as_ref()
            .and_then(number)
            .and_then(SyncState::from_windows)
            .or_else(|| state_prop().as_ref().and_then(number).and_then(SyncState::from_windows));
        let mut marks = Vec::new();
        if let Some(custom) = ui.as_ref().and_then(|ui| ui.GetValue(&k.custom).ok()).as_ref().and_then(unpack) {
            let labels = custom.GetValue(&k.labels).map(|v| strings(&v)).unwrap_or_default();
            let icons = custom.GetValue(&k.icons).map(|v| strings(&v)).unwrap_or_default();
            marks = labels
                .into_iter()
                .enumerate()
                .map(|(i, label)| SyncMark { label, icon: icons.get(i).and_then(|r| icon_reference(&crate::localized::expand_env(r))) })
                .collect();
        }
        (state.is_some() || !marks.is_empty()).then_some(SyncStatus { state, marks })
    }
}

fn status_of(item: &IShellItem2, k: &Keys) -> Option<SyncStatus> {
    // SAFETY: the keys are valid for the calls; each variant is owned here and cleared on drop.
    unsafe {
        let ui_prop = item.GetProperty(&k.ui_status).ok();
        status_from_variants(ui_prop.as_ref(), || item.GetProperty(&k.state).ok(), k)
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
    let asked = Instant::now();
    let job = move || {
        let mut out = Vec::new();
        // (it waited behind a program that did not answer: nobody waits for this one any more, and it would ask that program again)
        if cancel.load(Ordering::Relaxed) || asked.elapsed() >= LONGEST {
            return;
        }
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
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(out) => return out,
            Err(mpsc::RecvTimeoutError::Timeout) if !stop.load(Ordering::Relaxed) && asked.elapsed() < LONGEST => {}
            Err(_) => return Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    use rf_core::entry::{Entry, EntryKind, attrs};
    use windows::Win32::System::Com::StructuredStorage::{
        CAUB, InitPropVariantFromStringVector, PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
    };
    use windows::Win32::System::Com::{BLOB, COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::Variant::{VARENUM, VT_BLOB, VT_UI1, VT_VECTOR};
    use windows::Win32::UI::Shell::PropertiesSystem::{
        IPersistSerializedPropStorage, IPropertyStore, PSCreateMemoryPropertyStore, SERIALIZEDPROPSTORAGE,
    };
    use windows::core::{IUnknown, Interface, w};

    use super::{Keys, SyncMark, SyncState, SyncStatus, keys, number, status_from_variants, unpack};

    /// Initializes COM on the current test thread and returns the resolved Windows property keys.
    fn init_keys() -> &'static Keys {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        keys().expect("Windows storage provider property keys")
    }

    /// Creates an empty in-memory `IPropertyStore` for tests.
    fn memory_store() -> IPropertyStore {
        unsafe {
            let mut raw = std::ptr::null_mut();
            PSCreateMemoryPropertyStore(&IPropertyStore::IID, &mut raw).expect("PSCreateMemoryPropertyStore");
            IPropertyStore::from_raw(raw)
        }
    }

    /// Serializes `store` into a `PROPVARIANT` as either `VT_BLOB` (`as_blob = true`) or `VT_VECTOR | VT_UI1`.
    fn pack_store(store: &IPropertyStore, as_blob: bool) -> PROPVARIANT {
        unsafe {
            let persist: IPersistSerializedPropStorage = store.cast().expect("IPersistSerializedPropStorage");
            let mut ptr: *mut SERIALIZEDPROPSTORAGE = std::ptr::null_mut();
            let mut size = 0u32;
            persist.GetPropertyStorage(&mut ptr, &mut size).expect("GetPropertyStorage");
            let data = ptr as *mut u8;
            if as_blob {
                PROPVARIANT {
                    Anonymous: PROPVARIANT_0 {
                        Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                            vt: VT_BLOB,
                            wReserved1: 0,
                            wReserved2: 0,
                            wReserved3: 0,
                            Anonymous: PROPVARIANT_0_0_0 { blob: BLOB { cbSize: size, pBlobData: data } },
                        }),
                    },
                }
            } else {
                PROPVARIANT {
                    Anonymous: PROPVARIANT_0 {
                        Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                            vt: VARENUM(VT_VECTOR.0 | VT_UI1.0),
                            wReserved1: 0,
                            wReserved2: 0,
                            wReserved3: 0,
                            Anonymous: PROPVARIANT_0_0_0 { caub: CAUB { cElems: size, pElems: data } },
                        }),
                    },
                }
            }
        }
    }

    /// Wraps a `PROPVARIANT` as `VT_UNKNOWN` referencing `store`.
    fn store_as_unknown(store: &IPropertyStore) -> PROPVARIANT {
        let unk: IUnknown = store.cast().expect("IUnknown");
        PROPVARIANT::from(unk)
    }

    /// Issue 6303: Synology Drive online-only folder has attributes 0x410 (DIRECTORY | REPARSE_POINT,
    /// so attribute-only classification says Available), `System.StorageProviderState = 1` (OnlineOnly),
    /// and may have an empty/missing `System.StorageProviderUIStatus`.
    #[test]
    fn synology_folder_falls_back_to_direct_storage_provider_state() {
        let k = init_keys();
        // Verify attribute-only state for the reporter's exact folder attributes (0x410) is Available,
        // proving Windows' direct System.StorageProviderState must override it.
        let mut folder = Entry::new("HTTP Referer header - Claude_files", EntryKind::Dir, 0, 0, 0, attrs::DIRECTORY | attrs::REPARSE_POINT);
        folder.cloud = true;
        assert_eq!(SyncState::of_entry(&folder), Some(SyncState::Available));

        let empty = PROPVARIANT::default();
        let direct_state = PROPVARIANT::from(1u32);
        let got = status_from_variants(Some(&empty), || Some(direct_state), k);
        assert_eq!(got, Some(SyncStatus { state: Some(SyncState::OnlineOnly), marks: Vec::new() }));

        let direct_state_missing_ui = PROPVARIANT::from(1u32);
        let got = status_from_variants(None, || Some(direct_state_missing_ui), k);
        assert_eq!(got, Some(SyncStatus { state: Some(SyncState::OnlineOnly), marks: Vec::new() }));
    }

    /// Issue 6303: When `System.StorageProviderUIStatus` unpacks to a store that omits
    /// `System.StorageProviderState` (e.g. carries only custom states or is empty), fall back to
    /// direct `System.StorageProviderState` while preserving any custom marks.
    #[test]
    fn ui_status_without_state_falls_back_and_keeps_custom_marks() {
        let k = init_keys();
        let custom = memory_store();
        unsafe {
            let labels = InitPropVariantFromStringVector(Some(&[w!("Shared")])).expect("labels");
            let icons = InitPropVariantFromStringVector(Some(&[w!(r"C:\Sync\icons.dll,-10")])).expect("icons");
            custom.SetValue(&k.labels, &labels).expect("labels");
            custom.SetValue(&k.icons, &icons).expect("icons");
        }
        let ui = memory_store();
        unsafe {
            ui.SetValue(&k.custom, &pack_store(&custom, true)).expect("custom");
        }
        let ui_blob = pack_store(&ui, true);
        let got = status_from_variants(Some(&ui_blob), || Some(PROPVARIANT::from(1u32)), k);
        assert_eq!(
            got,
            Some(SyncStatus {
                state: Some(SyncState::OnlineOnly),
                marks: vec![SyncMark { label: "Shared".into(), icon: Some((PathBuf::from(r"C:\Sync\icons.dll"), -10)) }],
            })
        );
    }

    /// OneDrive / iCloud / Dropbox / Google Drive path: when `System.StorageProviderUIStatus` already
    /// carries `System.StorageProviderState`, it wins and the direct state fallback is never queried.
    #[test]
    fn ui_status_state_takes_precedence_without_querying_fallback() {
        let k = init_keys();
        let custom = memory_store();
        unsafe {
            let labels = InitPropVariantFromStringVector(Some(&[w!("Shared")])).expect("labels");
            let icons = InitPropVariantFromStringVector(Some(&[w!(r"C:\OneDrive\res.dll,-582")])).expect("icons");
            custom.SetValue(&k.labels, &labels).expect("labels");
            custom.SetValue(&k.icons, &icons).expect("icons");
        }
        let ui = memory_store();
        unsafe {
            ui.SetValue(&k.state, &PROPVARIANT::from(2u32)).expect("state");
            ui.SetValue(&k.custom, &pack_store(&custom, true)).expect("custom");
        }
        let ui_blob = pack_store(&ui, true);
        let fallback_called = AtomicBool::new(false);
        let got = status_from_variants(
            Some(&ui_blob),
            || {
                fallback_called.store(true, Ordering::Relaxed);
                Some(PROPVARIANT::from(1u32))
            },
            k,
        );
        assert!(!fallback_called.load(Ordering::Relaxed));
        assert_eq!(
            got,
            Some(SyncStatus {
                state: Some(SyncState::Available),
                marks: vec![SyncMark { label: "Shared".into(), icon: Some((PathBuf::from(r"C:\OneDrive\res.dll"), -582)) }],
            })
        );
    }

    #[test]
    fn unpack_handles_vt_unknown_and_vt_vector_ui1() {
        let k = init_keys();
        let ui = memory_store();
        unsafe {
            ui.SetValue(&k.state, &PROPVARIANT::from(1u32)).expect("state");
        }

        let as_unknown = store_as_unknown(&ui);
        assert!(unpack(&as_unknown).is_some());
        assert_eq!(
            status_from_variants(Some(&as_unknown), || None, k),
            Some(SyncStatus { state: Some(SyncState::OnlineOnly), marks: Vec::new() })
        );

        let as_vec = pack_store(&ui, false);
        assert!(unpack(&as_vec).is_some());
        assert_eq!(
            status_from_variants(Some(&as_vec), || None, k),
            Some(SyncStatus { state: Some(SyncState::OnlineOnly), marks: Vec::new() })
        );
    }

    #[test]
    fn number_accepts_vt_ui4_and_non_negative_vt_i4() {
        let _ = init_keys();
        assert_eq!(number(&PROPVARIANT::from(1u32)), Some(1));
        assert_eq!(number(&PROPVARIANT::from(1i32)), Some(1));
        assert_eq!(number(&PROPVARIANT::from(0i32)), Some(0));
        assert_eq!(number(&PROPVARIANT::from(-1i32)), None);
        assert_eq!(number(&PROPVARIANT::default()), None);
    }

    #[test]
    fn plain_local_item_with_no_state_or_marks_returns_none() {
        let k = init_keys();
        let empty = PROPVARIANT::default();
        assert_eq!(status_from_variants(Some(&empty), || Some(PROPVARIANT::from(0u32)), k), None);
        assert_eq!(status_from_variants(None, || None, k), None);
        let empty_store = pack_store(&memory_store(), true);
        assert_eq!(status_from_variants(Some(&empty_store), || None, k), None);
    }
}
