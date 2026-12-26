//! The downloaded mark (`Zone.Identifier`) of an archive goes to every file taken out of it, as Explorer does: without it Windows
//! asked nothing before a program from a downloaded zip ran, and Office opened its documents without Protected View.

use std::path::Path;
use std::sync::Arc;

/// The mark's bytes.
pub(crate) type Mark = Option<Arc<[u8]>>;

#[cfg(windows)]
fn stream(p: &Path) -> std::ffi::OsString {
    let mut s = p.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    s
}

/// The mark of `archive`; `None` when it has none, or when `dest` is a WSL drive (its file server makes a file of the stream).
#[cfg(windows)]
pub(crate) fn of(archive: &Path, dest: &Path) -> Mark {
    use std::io::Read;
    let to = dest.to_string_lossy().to_lowercase();
    if to.contains(r"\wsl.localhost\") || to.contains(r"\wsl$\") {
        return None;
    }
    let mut mark = Vec::new();
    std::fs::File::open(stream(archive)).ok()?.take(64 << 10).read_to_end(&mut mark).ok()?;
    (!mark.is_empty()).then(|| mark.into())
}

/// (the Mac has a mark of its own)
#[cfg(not(windows))]
pub(crate) fn of(archive: &Path, _: &Path) -> Mark {
    crate::quarantine::of(archive)
}

/// Marks `file`. Before its times are set: writing the stream changes them. A file system without streams cannot carry it.
#[cfg(windows)]
pub(crate) fn put(mark: &Mark, file: &Path) {
    if let Some(m) = mark {
        let _ = std::fs::write(stream(file), m);
    }
}

/// (on the Mac the file got its mark when it was made: see `quarantine`)
#[cfg(not(windows))]
pub(crate) fn put(_: &Mark, _: &Path) {}

#[cfg(all(test, windows))]
mod tests {
    use super::stream;
    use std::fs;

    #[test]
    fn what_comes_out_of_a_downloaded_archive_is_marked_too() {
        let d = std::env::temp_dir().join(format!("rf-zone-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let from = d.join("from");
        fs::create_dir_all(from.join("sub")).unwrap();
        fs::write(from.join("a.txt"), b"small").unwrap();
        fs::write(from.join("sub/big.bin"), vec![7u8; 5 << 20]).unwrap();
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        fs::File::options().write(true).open(from.join("a.txt")).unwrap().set_modified(old).unwrap();
        for (name, format) in [("t.zip", crate::Format::Zip), ("t.7z", crate::Format::SevenZ), ("t.tar.gz", crate::Format::TarGz), ("t.tar.zst", crate::Format::TarZst)] {
            let arch = d.join(name);
            crate::compress(&[from.join("a.txt"), from.join("sub")], &arch, format, 3, &mut |_| {}, &|| false).unwrap();
            for mark in [None, Some(&b"[ZoneTransfer]\r\nZoneId=3\r\n"[..])] {
                if let Some(m) = mark {
                    fs::write(stream(&arch), m).unwrap();
                }
                let out = d.join(format!("out-{name}-{}", mark.is_some()));
                fs::create_dir_all(&out).unwrap();
                fs::write(out.join("mine.txt"), b"x").unwrap();
                crate::extract(&arch, &out, &mut |_| {}, &|| false).unwrap();
                for f in ["a.txt", "sub/big.bin"] {
                    assert_eq!(fs::read(stream(&out.join(f))).ok().as_deref(), mark, "{name} {f}");
                }
                assert!(fs::read(stream(&out.join("mine.txt"))).is_err(), "a file that was there before");
                let time = fs::metadata(out.join("a.txt")).unwrap().modified().unwrap();
                assert!(time.duration_since(old).unwrap_or_default().as_secs() < 3, "{name}: the mark changed the file's time");
            }
        }
        let _ = fs::remove_dir_all(&d);
    }
}
