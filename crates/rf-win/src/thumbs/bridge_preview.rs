//! Optional, read-only use of an existing Adobe Bridge v36 render. Only the urgent
//! pane reads it. Never start Bridge or copy these pictures into the tile cache.
use super::Bgra;
use std::ffi::{CString, c_char, c_void};
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

pub(super) fn preview(path: &Path, size: u32) -> Option<Bgra> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    // These formats have an independent high-resolution pane decoder. Only
    // substitute a Bridge render if it can fill the requested preview.
    let document = matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "jfif" | "psd" | "psb" | "pdd");
    if !(document || matches!(ext.as_str(), "nef" | "arw" | "dng" | "cr2" | "cr3" | "heic" | "heif" | "avif" | "jxl"))
        || !matches!(path.components().next()?, std::path::Component::Prefix(p) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        || !path.is_absolute()
    {
        return None;
    }
    let root = PathBuf::from(std::env::var_os("APPDATA")?).join("Adobe/Bridge/Cache/v36");
    let store = root.join("data/store");
    if !store.is_file() {
        return None;
    }
    let src = path.metadata().ok()?;
    let sidecar = path.with_extension("xmp");
    let (stamp, revision) = match sidecar.metadata() {
        Ok(meta) => {
            let mut xml = String::new();
            std::fs::File::open(&sidecar).ok()?.take(1 << 20).read_to_string(&mut xml).ok()?;
            (meta.last_write_time(), instance(&xml)?)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (0, String::new()),
        _ => return None,
    };
    let hash = lookup(&store, path, src.file_size(), src.last_write_time(), &revision)?;
    let dir = cache_dir(&root.join("1024"), hash)?;
    let mut file = path.file_name()?.to_owned();
    file.push(".jpg");
    let jpg = dir.join(file);
    let meta = jpg.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 16 << 20 || meta.last_write_time() < stamp.max(src.last_write_time()) {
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
    fit_render(full, size.max(1))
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

fn instance(xml: &str) -> Option<String> {
    let id = xml.split_once("xmpMM:InstanceID=\"")?.1.split_once('"')?.0;
    (id.len() >= 32 && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b":-.".contains(&b)))
        .then(|| id.to_owned())
}

fn cache_dir(root: &Path, hash: u32) -> Option<PathBuf> {
    // Bridge adds a shortened escaped name before the hash. Never use a database
    // value as a file name. Reject ambiguous matches and directory junctions.
    let suffix = format!("{hash:08X}");
    let mut hit = None;
    for (n, entry) in root.read_dir().ok()?.enumerate() {
        if n >= 4096 {
            return None;
        }
        let entry = entry.ok()?;
        if entry.file_name().to_str()?.ends_with(&suffix) {
            if hit.is_some() || !entry.file_type().ok()?.is_dir() || entry.metadata().ok()?.file_attributes() & 0x400 != 0 {
                return None;
            }
            hit = Some(entry.path());
        }
    }
    hit
}

// Windows ships SQLite. Open a private read-only connection with no busy wait.
// Use the size index and require an exact path, Windows FILETIME, current preview
// stamp and (when a sidecar is present) the same XMP document revision.
fn lookup(store: &Path, path: &Path, size: u64, stamp: u64, revision: &str) -> Option<u32> {
    let filename = CString::new(store.to_str()?).ok()?;
    let name = CString::new(path.to_str()?).ok()?;
    let id = CString::new(revision).ok()?;
    let query = c"SELECT parentPathHash FROM FileSystem_Nodes INDEXED BY index_FileSystem_Nodes_size
        WHERE size=?1 AND displayPath=?2 COLLATE BINARY AND modifiedOrig=?3
        AND CAST(previewCookie AS TEXT) LIKE CAST(modifiedOrig AS TEXT)||':%'
        AND ((?4<>'' AND instr(xmpText,?4)>0) OR (?4='' AND instr(coalesce(xmpText,''),'crs:HasSettings=\"True\"')=0))
        LIMIT 2";
    let mut db = null_mut();
    // SQLite borrows name and id with SQLITE_STATIC. Both live until the statement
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
            && sqlite3_bind_text(stmt, 4, id.as_ptr(), -1, None) == 0 && sqlite3_step(stmt) == 100
        {
            let hash = sqlite3_column_int64(stmt, 0);
            (sqlite3_step(stmt) == 101).then(|| u32::try_from(hash).ok()).flatten()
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
    fn sqlite3_finalize(stmt: Handle) -> i32;
    fn sqlite3_close(db: Handle) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(cache_dir(&root, 0xabcd1234), Some(first.clone()));
        assert!(cache_dir(&root, 0x1234).is_none());
        std::fs::create_dir(&second).unwrap();
        assert!(cache_dir(&root, 0xabcd1234).is_none());
        std::fs::remove_dir(first).unwrap();
        std::fs::remove_dir(second).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn an_unidentified_sidecar_cannot_validate_a_cached_render() {
        assert!(instance("xmpMM:InstanceID=\"\"").is_none());
        assert!(instance("xmpMM:InstanceID=\"short\"").is_none());
        let id = "xmp.iid:12345678-1234-1234-1234-123456789012";
        assert_eq!(instance(&format!("xmpMM:InstanceID=\"{id}\"")).as_deref(), Some(id));
    }
}
