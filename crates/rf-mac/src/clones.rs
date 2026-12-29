//! What a file takes on the disk when others share its blocks: APFS clones (`cp -c`, Finder's
//! Duplicate) and hard links each report the full size, so a folder of clones showed many times
//! what it takes (issue 7187).

use std::collections::HashSet;
use std::ffi::{c_char, c_int, c_void, CString};
use std::fs::Metadata;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::diskusage::{AttrList, CMN_RETURNED_ATTRS, EINVAL, ENOTSUP};

/// The shared files one walk has counted. The walk stays on one disk, so the numbers are enough.
#[derive(Default)]
pub struct Seen {
    links: Mutex<HashSet<u64>>,
    clones: Mutex<HashSet<u64>>,
    /// The disk knows no clones (HFS+, exFAT, a share): asked once, not for every file.
    no_clones: AtomicBool,
}

impl Seen {
    /// The bytes the file at `path` adds to the walk's total: all of its blocks the first time,
    /// then only those that no other file shares.
    ///
    /// A clone changed since it was made has an id of its own and counts in full, the blocks it
    /// still shares too: macOS does not say with whom it shares them.
    pub fn size_on_disk(&self, path: &Path, m: &Metadata) -> u64 {
        let allocated = m.blocks() * 512;
        if allocated == 0 || m.nlink() > 1 && !first(&self.links, m.ino()) {
            return 0;
        }
        if self.no_clones.load(Ordering::Relaxed) {
            return allocated;
        }
        match clone_of(path) {
            Ok(Some(c)) if c.files > 1 && !first(&self.clones, c.id) => c.private.min(allocated),
            Ok(Some(_)) => allocated,
            answer => {
                // (an error of the file itself, gone or closed to us, says nothing about the disk)
                if answer.map_or_else(|e| matches!(e.raw_os_error(), Some(ENOTSUP | EINVAL)), |_| true) {
                    self.no_clones.store(true, Ordering::Relaxed);
                }
                allocated
            }
        }
    }
}

fn first(seen: &Mutex<HashSet<u64>>, id: u64) -> bool {
    seen.lock().unwrap_or_else(|e| e.into_inner()).insert(id)
}

struct Sharing {
    /// Bytes that no other file shares.
    private: u64,
    id: u64,
    /// How many files have this id.
    files: u32,
}

// getattrlist(2) and <sys/attr.h>
unsafe extern "C" {
    fn getattrlist(path: *const c_char, list: *mut c_void, buf: *mut c_void, size: usize, options: u32) -> c_int;
}
const CMNEXT_PRIVATESIZE: u32 = 0x0000_0008;
const CMNEXT_CLONEID: u32 = 0x0000_0100;
const CMNEXT_CLONE_REFCNT: u32 = 0x0000_1000;
const FSOPT_NOFOLLOW: u32 = 0x0000_0001;
const FSOPT_ATTR_CMN_EXTENDED: u32 = 0x0000_0020;

/// None on a disk that answers without clones.
fn clone_of(path: &Path) -> std::io::Result<Option<Sharing>> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    let wanted = CMNEXT_PRIVATESIZE | CMNEXT_CLONEID | CMNEXT_CLONE_REFCNT;
    let mut want = AttrList { bitmapcount: 5, reserved: 0, commonattr: CMN_RETURNED_ATTRS, volattr: 0, dirattr: 0, fileattr: 0, forkattr: wanted };
    // the length, the five words of what was returned (forkattr last), then the three values
    // in the order of their bits
    let mut b = [0u32; 11];
    // SAFETY: `path`, `want` and `b` are valid for the sizes given
    if unsafe { getattrlist(path.as_ptr(), (&raw mut want).cast(), b.as_mut_ptr().cast(), size_of_val(&b), FSOPT_NOFOLLOW | FSOPT_ATTR_CMN_EXTENDED) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let long = |at: usize| u64::from(b[at]) | u64::from(b[at + 1]) << 32;
    Ok((b[5] & wanted == wanted).then(|| Sharing { private: long(6), id: long(8), files: b[10] }))
}
