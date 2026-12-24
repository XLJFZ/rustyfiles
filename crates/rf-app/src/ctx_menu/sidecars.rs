use std::ffi::OsString;
use std::fs::{self, DirEntry};
use std::io;
use std::path::Path;

use crate::t;

#[cfg(windows)]
#[path = "sidecars/operations.rs"]
pub(super) mod operations;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Raw,
    Xmp,
    Acr,
    Other,
}

fn kind(path: &Path) -> Kind {
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "xmp" => Kind::Xmp,
        "acr" => Kind::Acr,
        ext if rf_convert::is_camera_raw(ext) => Kind::Raw,
        _ => Kind::Other,
    }
}

pub(super) fn supports(path: &Path) -> bool {
    kind(path) != Kind::Other
}

#[derive(Debug, PartialEq, Eq)]
enum Status {
    Missing,
    Single(OsString),
    Unavailable(OsString),
    Multiple,
}

impl Status {
    fn add(&mut self, name: OsString, ordinary_file: bool) {
        *self = match (&*self, ordinary_file) {
            (Status::Missing, true) => Status::Single(name),
            (Status::Missing, false) => Status::Unavailable(name),
            _ => Status::Multiple,
        };
    }

    fn conflicting(&self) -> bool {
        matches!(self, Status::Unavailable(_) | Status::Multiple)
    }
}

struct Family {
    raw: Status,
    xmp: Status,
    acr: Status,
    other_names: Vec<OsString>,
    other_count: usize,
}

impl Family {
    fn conflicting(&self) -> bool {
        self.raw.conflicting() || self.xmp.conflicting() || self.acr.conflicting() || self.other_count > 0
    }
}

fn is_ordinary_file(entry: &DirEntry) -> io::Result<bool> {
    if !entry.file_type()?.is_file() {
        return Ok(false);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use rf_core::entry::attrs;
        let unavailable = attrs::REPARSE_POINT | attrs::OFFLINE | attrs::RECALL_ON_OPEN | attrs::RECALL_ON_DATA_ACCESS;
        if entry.metadata()?.file_attributes() & unavailable != 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

fn inspect(selected: &Path) -> io::Result<Family> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "expected a file in a local directory");
    let folder = selected.parent().filter(|_| selected.is_absolute()).ok_or_else(invalid)?;
    let stem = rf_core::panecompare::name_key(selected.file_stem().and_then(|stem| stem.to_str()).ok_or_else(invalid)?);
    let selected_name = selected.file_name().ok_or_else(invalid)?;
    let mut family = Family { raw: Status::Missing, xmp: Status::Missing, acr: Status::Missing, other_names: Vec::new(), other_count: 0 };
    let mut found = false;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let path = Path::new(&name);
        if !path.file_stem().and_then(|stem| stem.to_str()).is_some_and(|part| rf_core::panecompare::name_key(part) == stem) {
            continue;
        }
        found |= name == selected_name;
        let member = match kind(path) {
            Kind::Raw => &mut family.raw,
            Kind::Xmp => &mut family.xmp,
            Kind::Acr => &mut family.acr,
            Kind::Other => {
                if !entry.file_type()?.is_dir() {
                    family.other_count += 1;
                    // Keep a short, deterministic list in the dialog even in a large folder.
                    let index = family.other_names.partition_point(|n| n < &name);
                    if index < 3 {
                        family.other_names.insert(index, name);
                        family.other_names.truncate(3);
                    }
                }
                continue;
            }
        };
        member.add(name, is_ordinary_file(&entry)?);
    }
    if !found {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(family)
}

pub(super) fn describe(selected: &Path) -> String {
    if rf_win::drives::is_network_path(selected) {
        return t!("Yan dosyalar yalnızca yerel klasörlerde denetlenir.").to_string();
    }
    let family = match inspect(selected) {
        Ok(family) => family,
        Err(error) => return format!("{}\n\n{error}", t!("Yan dosyalar denetlenemedi.")),
    };
    let value = |status| match status {
        Status::Missing => t!("Bulunamadı").to_string(),
        Status::Single(name) => name.to_string_lossy().into_owned(),
        Status::Unavailable(name) => format!("{} ({})", name.to_string_lossy(), t!("Kullanılamıyor")),
        Status::Multiple => t!("Birden çok öğe").to_string(),
    };
    let mut lines = vec![selected.file_name().unwrap_or_default().to_string_lossy().into_owned()];
    if family.conflicting() {
        lines.push(t!("Aynı adlı dosyaların ilişkisi kesin değil.").to_string());
    }
    if family.other_count > 0 {
        lines.push(format!("{} {}", t!("Aynı kök ada sahip diğer dosyalar"), family.other_count));
        lines.extend(family.other_names.iter().map(|name| name.to_string_lossy().into_owned()));
    }
    lines.push(String::new());
    lines.extend([format!("RAW  {}", value(family.raw)), format!("XMP  {}", value(family.xmp)), format!("ACR  {}", value(family.acr))]);
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(case: &str) -> Self {
            let serial = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let path = std::env::temp_dir().join(format!("rf-sidecars-{}-{serial}-{case}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn sidecar_inspection_counts_conflicts_in_the_directory_even_when_hidden_in_the_list() {
        let dir = TestDir::new("conflicts");
        let selected = dir.0.join("Image.NEF");
        fs::write(&selected, b"original").unwrap();
        fs::write(dir.0.join("image.XMP"), b"sidecar").unwrap();
        fs::write(dir.0.join("unrelated.acr"), b"unrelated").unwrap();
        let unique = inspect(&selected).unwrap();
        assert!(!unique.conflicting());
        assert_eq!(unique.xmp, Status::Single("image.XMP".into()));
        assert_eq!(unique.acr, Status::Missing);

        fs::write(dir.0.join("Image.jpg"), b"other owner").unwrap();
        fs::create_dir(dir.0.join("Image.ACR")).unwrap();
        let conflict = inspect(&selected).unwrap();
        assert!(conflict.conflicting());
        assert_eq!(conflict.other_count, 1);
        assert_eq!(conflict.other_names, [OsString::from("Image.jpg")]);
        assert_eq!(conflict.acr, Status::Unavailable("Image.ACR".into()));
        assert_eq!(fs::read(selected).unwrap(), b"original");
    }

    #[test]
    fn sidecar_inspection_rejects_a_missing_selection_and_distinguishes_orphans() {
        let dir = TestDir::new("orphans");
        let selected = dir.0.join("image.acr");
        assert_eq!(inspect(&selected).err().unwrap().kind(), io::ErrorKind::NotFound);
        fs::write(&selected, b"sidecar only").unwrap();
        let orphan = inspect(&selected).unwrap();
        assert_eq!(orphan.raw, Status::Missing);
        assert_eq!(orphan.xmp, Status::Missing);
        assert_eq!(orphan.acr, Status::Single("image.acr".into()));
    }
}
