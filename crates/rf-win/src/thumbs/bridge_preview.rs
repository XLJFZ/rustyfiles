//! Optional, read-only use of an existing Adobe Bridge v36 render. Only the urgent
//! pane reads it. Never start Bridge or copy these pictures into the tile cache.
use super::Bgra;
use std::ffi::{CString, c_char, c_void};
use std::fs::{Metadata, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, GetLastError, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_BASIC_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FileBasicInfo, FindClose, FindFirstFileW,
    FindNextFileW, GetFileInformationByHandleEx, GetVolumeInformationByHandleW, WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

fn document(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "jpe" | "jfif" | "psd" | "psb" | "pdd")
}

pub(super) fn handles(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase) else { return false };
    (document(&ext) || matches!(ext.as_str(), "nef" | "arw" | "dng" | "cr2" | "cr3" | "heic" | "heif" | "avif" | "jxl"))
        && matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        && path.is_absolute()
}

pub(super) fn preview(path: &Path, size: u32) -> Option<Bgra> {
    render(path, size, false)
}

pub(super) fn edited(path: &Path, size: u32) -> Option<Bgra> {
    render(path, size, true)
}

fn render(path: &Path, size: u32, require_edits: bool) -> Option<Bgra> {
    if !handles(path) {
        return None;
    }
    // These formats have an independent high-resolution pane decoder. Only
    // substitute a Bridge render if it can fill the requested preview.
    let document = document(&path.extension()?.to_str()?.to_ascii_lowercase());
    let root = PathBuf::from(std::env::var_os("APPDATA")?).join("Adobe/Bridge/Cache/v36");
    let store = root.join("data/store");
    if !store.is_file() {
        return None;
    }
    let src = path.metadata().ok()?;
    let sidecar = path.with_extension("xmp");
    let blocked = (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS).0;
    let (xmp_meta, revision) = match sidecar.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.file_attributes() & blocked == 0 && meta.len() <= 4 << 20 => {
            let mut xml = String::new();
            std::fs::File::open(&sidecar).ok()?.take((4 << 20) + 1).read_to_string(&mut xml).ok()?;
            let revision = instance(&xml)?;
            if xml.len() as u64 != meta.len() || (require_edits && !revision.1) {
                return None;
            }
            (Some(meta), Some(revision))
        }
        Err(e) if !require_edits && e.kind() == std::io::ErrorKind::NotFound => (None, None),
        _ => return None,
    };
    // A companion ACR can change independently of both the RAW and the XMP.
    let acr = path.with_extension("acr");
    let acr_meta = match acr.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.file_attributes() & blocked == 0 => Some(meta),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        _ => return None,
    };
    let xmp_change = sidecar_change_time(&sidecar, xmp_meta.as_ref())?;
    let acr_change = sidecar_change_time(&acr, acr_meta.as_ref())?;
    let hash = lookup(&store, path, src.file_size(), src.last_write_time(), revision.as_ref())?;
    let dir = cache_dir(&root.join("1024"), hash)?;
    let mut file = path.file_name()?.to_owned();
    file.push(".jpg");
    let jpg = dir.join(file);
    let meta = jpg.symlink_metadata().ok()?;
    let stamp = |meta: &Metadata| meta.last_write_time().max(meta.creation_time());
    if !meta.is_file() || meta.file_attributes() & blocked != 0 || meta.len() > 16 << 20
        || !fresh(meta.last_write_time(), stamp(&src), xmp_change, acr_change)
    {
        return None;
    }
    // Bridge's high quality previews are already oriented. Read the JPEG as its own document.
    let (w, h) = image::image_dimensions(&jpg).ok()?;
    if w.max(h) > 4096 || w.max(h) < if document { size } else { size.min(320) } {
        return None;
    }
    // The cache is already reduced. Letting the JPEG decoder subsample it
    // again loses fine detail before the pane gets to filter it.
    let full = crate::pane_picture::decode(&jpg, w.max(h)).ok()?;
    let image = fit_render(full, size.max(1))?;
    // Bridge can rewrite the render while an editor saves a new photo or edit.
    // Check again before delivering the decoded pixels (#4192).
    if !unchanged(Some(&src), path.metadata()) || !unchanged(xmp_meta.as_ref(), sidecar.symlink_metadata())
        || !unchanged(acr_meta.as_ref(), acr.symlink_metadata()) || !unchanged(Some(&meta), jpg.symlink_metadata())
        || sidecar_change_time(&sidecar, xmp_meta.as_ref()) != Some(xmp_change)
        || sidecar_change_time(&acr, acr_meta.as_ref()) != Some(acr_change)
    {
        return None;
    }
    Some(image)
}

// Editors can keep the old last-write time and InstanceID. A Bridge JPEG
// rendered before the sidecar's filesystem change cannot certify those edits.
fn sidecar_change_time(path: &Path, meta: Option<&Metadata>) -> Option<u64> {
    let Some(meta) = meta else { return Some(0) };
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path).ok()?;
    let handle = HANDLE(file.as_raw_handle());
    let mut info = FILE_BASIC_INFO::default();
    let mut filesystem = [0; 32];
    // SAFETY: The opened file and the destination buffer remain valid for the call.
    unsafe {
        GetVolumeInformationByHandleW(handle, None, None, None, None, Some(&mut filesystem)).ok()?;
        GetFileInformationByHandleEx(
            handle, FileBasicInfo,
            std::ptr::from_mut(&mut info).cast(), std::mem::size_of_val(&info) as u32,
        )
    }.ok()?;
    // FAT-family filesystems do not record metadata changes separately.
    let filesystem = String::from_utf16(filesystem.split(|&c| c == 0).next()?).ok()?;
    if !matches!(filesystem.as_str(), "NTFS" | "ReFS") {
        return None;
    }
    let changed = u64::try_from(info.ChangeTime).ok()?;
    (changed != 0 && unchanged(Some(meta), file.metadata()))
        .then(|| changed.max(meta.last_write_time()).max(meta.creation_time()))
}

fn unchanged(before: Option<&Metadata>, after: io::Result<Metadata>) -> bool {
    match (before, after) {
        (Some(before), Ok(after)) => before.len() == after.len()
            && before.file_attributes() == after.file_attributes()
            && before.last_write_time() == after.last_write_time()
            && before.creation_time() == after.creation_time(),
        (None, Err(err)) => err.kind() == io::ErrorKind::NotFound,
        _ => false,
    }
}

// A replacement may preserve the original modification time (#4192). A render
// made before the replacement was created cannot verify the current edit.
fn fresh(render: u64, source: u64, xmp: u64, acr: u64) -> bool {
    render >= source.max(xmp).max(acr)
}

fn fit_render(full: Bgra, size: u32) -> Option<Bgra> {
    use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images};
    let long = full.width.max(full.height);
    if long <= size {
        return Some(full);
    }
    let fit = |n: u32| ((n * size + long / 2) / long).max(1);
    let (width, height) = (fit(full.width), fit(full.height));
    let src = images::ImageRef::new(full.width, full.height, &full.data, PixelType::U8x4).ok()?;
    let mut dst = images::Image::new(width, height, PixelType::U8x4);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom)).use_alpha(false);
    // Fix the order of the separable filter. With 8-bit intermediates, rounding
    // after a column pass first gives a different colour on fine detail.
    let mut rows = images::Image::new(width, full.height, PixelType::U8x4);
    let mut resizer = Resizer::new();
    resizer.resize(&src, &mut rows, &options).ok()?;
    resizer.resize(&rows, &mut dst, &options).ok()?;
    Some(Bgra { width, height, data: dst.into_vec() })
}

fn instance(xml: &str) -> Option<(String, bool)> {
    const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    let doc = roxmltree::Document::parse_with_options(xml, roxmltree::ParsingOptions { nodes_limit: 65536, ..Default::default() }).ok()?;
    let root = doc.root_element();
    let rdf = if root.has_tag_name((RDF, "RDF")) { root } else {
        let mut roots = root.children().filter(|n| n.has_tag_name((RDF, "RDF")));
        let first = roots.next()?;
        if roots.next().is_some() {
            return None;
        }
        first
    };
    // Only top-level properties describe this revision. History and derived
    // documents may carry perfectly valid IDs for completely different edits.
    let mut id = None;
    let mut settings = None;
    for desc in rdf.children().filter(|n| n.has_tag_name((RDF, "Description"))) {
        if desc.attribute((RDF, "about")).is_some_and(|s| !s.is_empty()) { return None; }
        for (key, slot) in [
            (("http://ns.adobe.com/xap/1.0/mm/", "InstanceID"), &mut id),
            (("http://ns.adobe.com/camera-raw-settings/1.0/", "HasSettings"), &mut settings),
        ] {
            if let Some(value) = desc.attribute(key) && slot.replace(value).is_some() {
                return None;
            }
            for child in desc.children().filter(|n| n.has_tag_name(key)) {
                if child.children().any(|n| n.is_element()) || slot.replace(child.text()?.trim()).is_some() {
                    return None;
                }
            }
        }
    }
    let id = id?;
    let edited = match settings {
        Some("True") => true,
        None | Some("False") => false,
        _ => return None,
    };
    (id.len() >= 32 && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b":-.".contains(&b)))
        .then(|| (id.to_owned(), edited))
}

// Bridge v36 stores a flattened property list in a BLOB, not an XML packet.
// Match whole top-level fields, never a bare ID from History[n]/stEvt:instanceID.
fn same_revision(blob: &[u8], expected: Option<&(String, bool)>) -> bool {
    let mut fields = blob.split(|b| b.is_ascii_whitespace()).filter(|s| !s.is_empty());
    let mut id = None;
    let mut edited = None;
    while let Some(field) = fields.next() {
        let slot = match field {
            b"xmpMM:InstanceID" => &mut id,
            b"crs:HasSettings" => &mut edited,
            _ => continue,
        };
        let Some(value) = fields.next() else { return false };
        if slot.replace(value).is_some() {
            return false;
        }
    }
    let has_edits = match edited {
        Some(b"True") => true,
        None | Some(b"False") => false,
        _ => return false,
    };
    match expected {
        Some((current, settings)) => id == Some(current.as_bytes()) && *settings == has_edits,
        None => !has_edits,
    }
}

fn cache_dir(root: &Path, hash: u32) -> Option<PathBuf> {
    // Bridge adds a shortened escaped name before the hash. Never use a database
    // value as a file name. Search for the hash suffix so unrelated cache folders
    // do not exhaust a directory-wide limit.
    let suffix = format!("{hash:08X}");
    let pattern = crate::wide::long_path(&root.join(format!("*{suffix}")));
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: The search pattern is NUL-terminated and data lives through the calls.
    unsafe {
        let search = FindFirstFileW(PCWSTR(pattern.as_ptr()), &mut data).ok()?;
        let mut hit = None;
        let result = loop {
            let name = crate::wide::from_wide(&data.cFileName);
            // Windows may also match an alternate short name or a different case.
            if name.ends_with(&suffix) {
                let attrs = data.dwFileAttributes;
                if hit.is_some() || attrs & 0x10 == 0 || attrs & 0x400 != 0 {
                    break None;
                }
                hit = Some(root.join(name));
            }
            if FindNextFileW(search, &mut data).is_err() {
                break if GetLastError() == ERROR_NO_MORE_FILES { hit } else { None };
            }
        };
        let _ = FindClose(search);
        result
    }
}

// Windows ships SQLite. Open a private read-only connection with no busy wait.
// Use the size index and require an exact path, Windows FILETIME, current preview
// stamp and (when a sidecar is present) the same XMP document revision.
fn lookup(store: &Path, path: &Path, size: u64, stamp: u64, revision: Option<&(String, bool)>) -> Option<u32> {
    let filename = CString::new(store.to_str()?).ok()?;
    let name = CString::new(path.to_str()?).ok()?;
    let query = c"SELECT parentPathHash, CAST(coalesce(xmpText,'') AS BLOB) FROM FileSystem_Nodes INDEXED BY index_FileSystem_Nodes_size
        WHERE size=?1 AND displayPath=?2 COLLATE BINARY AND modifiedOrig=?3
        AND CAST(previewCookie AS TEXT) LIKE CAST(modifiedOrig AS TEXT)||':%'
        AND length(CAST(coalesce(xmpText,'') AS BLOB)) <= 4194304
        LIMIT 2";
    let mut db = null_mut();
    // SQLite borrows name with SQLITE_STATIC. It lives until the statement
    // is finalized. A failed open may also return a connection that needs closing.
    unsafe {
        let rc = sqlite3_open_v2(filename.as_ptr(), &mut db, 1 | 0x40000, std::ptr::null());
        if db.is_null() {
            return None;
        }
        let mut stmt = null_mut();
        let result = if rc == 0 && sqlite3_prepare_v2(db, query.as_ptr(), -1, &mut stmt, null_mut()) == 0
            && !stmt.is_null() && sqlite3_bind_int64(stmt, 1, size as i64) == 0
            && sqlite3_bind_text(stmt, 2, name.as_ptr(), -1, None) == 0
            && sqlite3_bind_int64(stmt, 3, stamp as i64) == 0
            && sqlite3_step(stmt) == 100
        {
            let hash = sqlite3_column_int64(stmt, 0);
            // SQLite owns the bytes until the next step. A zero-length BLOB has a null pointer.
            let ptr = sqlite3_column_blob(stmt, 1);
            let len = sqlite3_column_bytes(stmt, 1);
            let valid = if len == 0 {
                revision.is_none()
            } else {
                !ptr.is_null() && len > 0 && same_revision(std::slice::from_raw_parts(ptr, len as usize), revision)
            };
            (valid && sqlite3_step(stmt) == 101).then(|| u32::try_from(hash).ok()).flatten()
        } else {
            None
        };
        sqlite3_finalize(stmt);
        sqlite3_close(db);
        result
    }
}

type Handle = *mut c_void;

#[link(name = "winsqlite3")]
unsafe extern "C" {
    fn sqlite3_open_v2(path: *const c_char, db: *mut Handle, flags: i32, vfs: *const c_char) -> i32;
    fn sqlite3_prepare_v2(db: Handle, sql: *const c_char, len: i32, stmt: *mut Handle, rest: *mut *const c_char) -> i32;
    fn sqlite3_bind_text(stmt: Handle, i: i32, s: *const c_char, n: i32, destroy: Option<unsafe extern "C" fn(Handle)>) -> i32;
    fn sqlite3_bind_int64(stmt: Handle, i: i32, value: i64) -> i32;
    fn sqlite3_step(stmt: Handle) -> i32;
    fn sqlite3_column_int64(stmt: Handle, i: i32) -> i64;
    fn sqlite3_column_blob(stmt: Handle, i: i32) -> *const u8;
    fn sqlite3_column_bytes(stmt: Handle, i: i32) -> i32;
    fn sqlite3_finalize(stmt: Handle) -> i32;
    fn sqlite3_close(db: Handle) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_render_must_cover_every_input() {
        assert!(fresh(10, 10, 0, 0));
        assert!(fresh(10, 10, 10, 10));
        assert!(!fresh(10, 11, 0, 0));
        assert!(!fresh(10, 9, 11, 0));
        assert!(!fresh(10, 9, 8, 11));
    }

    #[test]
    fn retaining_sidecar_timestamps_does_not_validate_an_old_render() {
        use std::os::windows::fs::FileTimesExt;
        use std::time::{Duration, UNIX_EPOCH};
        let path = std::env::temp_dir().join(format!("rf-bridge-change-time-{}.xmp", std::process::id()));
        let mut file = OpenOptions::new().create_new(true).write(true).open(&path).unwrap();
        struct Remove(PathBuf);
        impl Drop for Remove {
            fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
        }
        let path = Remove(path);
        use std::io::Write;
        file.write_all(b"new edit").unwrap();
        let old = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        file.set_times(std::fs::FileTimes::new().set_created(old).set_modified(old)).unwrap();
        drop(file);
        let meta = path.0.metadata().unwrap();
        let old_render = meta.last_write_time().max(meta.creation_time());
        // Unsupported filesystems reject the Bridge render at lookup time.
        if let Some(changed) = sidecar_change_time(&path.0, Some(&meta)) {
            assert!(!fresh(old_render, 0, changed, 0));
        }
    }

    #[test]
    fn fitting_a_cached_jpeg_keeps_bgra_and_never_enlarges() {
        for (w, h, size, expected) in [(7, 3, 4, (4, 2)), (1, 9, 2, (1, 2)), (3, 2, 12, (3, 2))] {
            let pixel = [19, 100, 212, 255];
            let full = Bgra { width: w, height: h, data: pixel.repeat((w * h) as usize) };
            let out = fit_render(full, size).unwrap();
            assert_eq!((out.width, out.height), expected);
            assert_eq!(out.data, pixel.repeat((out.width * out.height) as usize));
        }
    }

    #[test]
    fn a_directory_hash_must_match_once() {
        let root = std::env::temp_dir().join(format!("rf-bridge-dir-{}", std::process::id()));
        let first = root.join("firstABCD1234");
        let second = root.join("secondABCD1234");
        std::fs::create_dir_all(&first).unwrap();
        for i in 0..4100 {
            std::fs::create_dir(root.join(format!("unrelated-{i}"))).unwrap();
        }
        assert_eq!(cache_dir(&root, 0xabcd1234), Some(first.clone()));
        assert!(cache_dir(&root, 0x1234).is_none());
        std::fs::create_dir(&second).unwrap();
        assert!(cache_dir(&root, 0xabcd1234).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_unidentified_sidecar_cannot_validate_a_cached_render() {
        assert!(instance("xmpMM:InstanceID=\"\"").is_none());
        assert!(instance("xmpMM:InstanceID=\"short\"").is_none());
        let id = "xmp.iid:12345678-1234-1234-1234-123456789012";
        let packet = format!(r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
            xmlns:mm="http://ns.adobe.com/xap/1.0/mm/" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/">
            <r:Description mm:InstanceID="{id}"><c:HasSettings>True</c:HasSettings></r:Description></r:RDF>"#);
        assert_eq!(instance(&packet), Some((id.to_owned(), true)));
        assert!(instance(&packet.replace(id, "short")).is_none());
        assert!(instance(&packet.replace("<c:HasSettings>", &format!("<mm:InstanceID>{id}</mm:InstanceID><c:HasSettings>"))).is_none());
    }

    #[test]
    fn a_previous_edit_in_bridge_history_is_not_the_current_edit() {
        let rev = ("xmp.iid:current".to_owned(), true);
        let blob = b" xmpMM:InstanceID xmp.iid:current xmpMM:History[1]/stEvt:instanceID xmp.iid:old crs:HasSettings True ";
        assert!(same_revision(blob, Some(&rev)));
        assert!(!same_revision(blob, Some(&("xmp.iid:old".to_owned(), true))));
        assert!(!same_revision(blob, None));
        assert!(!same_revision(b"xmpMM:InstanceID xmp.iid:current crs:HasSettings False", Some(&rev)));
        assert!(!same_revision(b"xmpMM:InstanceID xmp.iid:current2 crs:HasSettings True", Some(&rev)));
        assert!(same_revision(b"crs:HasSettings False", None));
    }
}
