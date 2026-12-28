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
/// Of a set of volumes the strictest one counts: what comes out is made of all of them, and only one may carry it.
#[cfg(windows)]
pub(crate) fn of(archive: &Path, dest: &Path) -> Mark {
    let to = dest.to_string_lossy().to_lowercase();
    if to.contains(r"\wsl.localhost\") || to.contains(r"\wsl$\") {
        return None;
    }
    let mut best: Option<(u32, Vec<u8>)> = None;
    for part in crate::volume::volume_set(archive) {
        let Some(mark) = read(&part) else { continue };
        let zone = zone_id(&mark);
        // (the first of two alike: its address is the one the user downloaded first)
        if best.as_ref().is_none_or(|(z, _)| zone > *z) {
            best = Some((zone, mark));
        }
    }
    best.map(|(_, mark)| mark.into())
}

#[cfg(windows)]
fn read(file: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut mark = Vec::new();
    std::fs::File::open(stream(file)).ok()?.take(64 << 10).read_to_end(&mut mark).ok()?;
    (!mark.is_empty()).then_some(mark)
}

/// The mark's zone: 0 this PC, 1 intranet, 2 trusted, 3 internet, 4 restricted. One that cannot be read counts as the internet.
#[cfg(windows)]
fn zone_id(mark: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(mark);
    text.lines().find_map(|l| l.trim().strip_prefix("ZoneId=")?.trim().parse().ok()).unwrap_or(3)
}

/// (the Mac has a mark of its own)
#[cfg(not(windows))]
pub(crate) fn of(archive: &Path, _: &Path) -> Mark {
    crate::volume::volume_set(archive).iter().find_map(|part| crate::quarantine::of(part))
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

    /// A set's files can come with and without the mark (one volume copied from a stick, the rest downloaded): the strictest mark of
    /// all its volumes counts, not only the first one's.
    #[test]
    fn one_marked_volume_marks_what_comes_out_of_the_set() {
        let d = std::env::temp_dir().join(format!("rf-zone-set-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/volumes");
        let vol = |n: u32| d.join(format!("vol.part{n}.rar"));
        for n in 1..=3 {
            fs::write(vol(n), fs::read(from.join(format!("vol.part{n}.rar"))).unwrap()).unwrap();
        }
        let internet = &b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/\r\n"[..];
        let intranet = &b"[ZoneTransfer]\r\nZoneId=1\r\n"[..];
        for (i, (marks, want)) in [
            (vec![], None),
            (vec![(3, internet)], Some(internet)),
            (vec![(1, intranet), (2, internet)], Some(internet)),
            (vec![(1, internet), (2, intranet)], Some(internet)),
        ]
        .into_iter()
        .enumerate()
        {
            for n in 1..=3 {
                let _ = fs::remove_file(stream(&vol(n)));
            }
            for (n, m) in marks {
                fs::write(stream(&vol(n)), m).unwrap();
            }
            let out = d.join(format!("out{i}"));
            crate::extract(&vol(1), &out, &mut |_| {}, &|| false).unwrap();
            let mut files = 0;
            let mut dirs = vec![out];
            while let Some(dir) = dirs.pop() {
                for e in fs::read_dir(dir).unwrap() {
                    let p = e.unwrap().path();
                    if p.is_dir() {
                        dirs.push(p);
                    } else {
                        files += 1;
                        assert_eq!(fs::read(stream(&p)).ok().as_deref(), want, "case {i}: {}", p.display());
                    }
                }
            }
            assert!(files > 0, "case {i}: nothing came out");
        }
        let _ = fs::remove_dir_all(&d);
    }
}
