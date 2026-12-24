use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{Kind, Status, inspect, kind};
use crate::t;
use rf_core::panecompare::name_key;
use rf_win::organize::move_no_replace;

#[derive(Clone, Copy)]
pub(in crate::ctx_menu) enum Operation {
    Copy,
    Move,
    Rename,
}

pub(in crate::ctx_menu) struct Plan {
    operation: Operation,
    files: Vec<(PathBuf, PathBuf)>,
    ids: Vec<u64>,
}

fn local_directory(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    use rf_core::entry::attrs;
    const UNSUPPORTED: u32 = attrs::REPARSE_POINT | attrs::OFFLINE | attrs::RECALL_ON_OPEN | attrs::RECALL_ON_DATA_ACCESS;
    if !path.is_absolute() || rf_win::drives::is_network_path(path) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, t!("Yerel bir klasör seçin.")));
    }
    for ancestor in path.ancestors() {
        if !ancestor.has_root() { break; }
        let info = fs::symlink_metadata(ancestor)?;
        if !info.is_dir() || info.file_attributes() & UNSUPPORTED != 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, t!("Yerel bir klasör seçin.")));
        }
    }
    Ok(())
}

impl Plan {
    pub(in crate::ctx_menu) fn new(raw: &Path, operation: Operation, input: &str) -> Result<Self, String> {
        let error = |e: io::Error| e.to_string();
        let source = raw.parent().ok_or_else(|| t!("Yerel bir klasör seçin.").to_string())?;
        local_directory(source).map_err(error)?;
        let family = inspect(raw).map_err(error)?;
        let mut names = Vec::with_capacity(3);
        if !family.conflicting() && let Status::Single(name) = family.raw && Some(name.as_os_str()) == raw.file_name() {
            names.push(name);
            for member in [family.xmp, family.acr] {
                if let Status::Single(name) = member { names.push(name); }
            }
        }
        if names.len() < 2 {
            return Err(t!("Yalnızca kesin eşleşen RAW ve yan dosyalar birlikte işlenebilir.").into());
        }
        let original_stem = raw.file_stem().and_then(|stem| stem.to_str()).ok_or_else(|| t!("Geçersiz ad").to_string())?;
        let (destination, stem) = match operation {
            Operation::Copy | Operation::Move => (Path::new(input), original_stem),
            Operation::Rename => (source, input),
        };
        if matches!(operation, Operation::Rename) {
            rf_core::rename::validate(stem).map_err(|e| e.to_string())?;
        }
        local_directory(destination).map_err(error)?;
        let target_key = name_key(stem);
        for entry in fs::read_dir(destination).map_err(error)? {
            let entry = entry.map_err(error)?;
            if entry.path().file_stem().and_then(|s| s.to_str()).is_some_and(|s| name_key(s) == target_key) {
                return Err(format!("{}\n{}", t!("Hedefte aynı kök ada sahip bir öğe var."), entry.path().display()));
            }
        }
        let mut files = Vec::with_capacity(names.len());
        for name in names {
            let target_name = if matches!(operation, Operation::Rename) {
                let ext = Path::new(&name).extension().unwrap_or_default().to_string_lossy();
                let target = format!("{stem}.{ext}");
                rf_core::rename::validate(&target).map_err(|e| e.to_string())?;
                target.into()
            } else {
                name.clone()
            };
            files.push((source.join(name), destination.join(target_name)));
        }
        let ids = files.iter().map(|(from, _)| identity(from)).collect::<io::Result<_>>().map_err(error)?;
        Ok(Self { operation, files, ids })
    }

    pub(in crate::ctx_menu) fn same_files(&self, other: &Self) -> bool {
        self.files == other.files && self.ids == other.ids
    }

    pub(in crate::ctx_menu) fn summary(&self) -> String {
        self.files.iter().map(|(from, to)| format!("{}\n→ {}", from.display(), to.display())).collect::<Vec<_>>().join("\n\n")
    }

    pub(in crate::ctx_menu) fn execute(&self) -> Result<(), String> {
        let mut completed: Vec<(&Path, &Path, Option<u64>)> = Vec::with_capacity(self.files.len());
        for ((from, to), id) in self.files.iter().zip(&self.ids) {
            let result = verify_identity(from, *id).and_then(|()| match self.operation {
                Operation::Copy => copy_no_replace(from, to),
                Operation::Move | Operation::Rename => move_no_replace(from, to),
            });
            if let Err(error) = result {
                let mut report = format!("{}\n→ {}\n{error}", from.display(), to.display());
                for (previous_from, previous_to, id) in completed.into_iter().rev() {
                    let undo = id.ok_or(io::ErrorKind::InvalidData.into()).and_then(|id| verify_identity(previous_to, id))
                        .and_then(|()| match self.operation {
                            Operation::Copy => fs::remove_file(previous_to),
                            Operation::Move | Operation::Rename => move_no_replace(previous_to, previous_from),
                        });
                    if let Err(error) = undo {
                        report.push_str(&format!("\n\n{}\n{}\n{error}", t!("Geri alma tamamlanamadı."), previous_to.display()));
                    }
                }
                return Err(report);
            }
            completed.push((from, to, identity(to).ok()));
        }
        Ok(())
    }
}

fn identity(path: &Path) -> io::Result<u64> {
    rf_win::usn::file_id(path).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, t!("Dosya grubu değişti. İşlemi yeniden başlatın.")))
}

fn verify_identity(path: &Path, expected: u64) -> io::Result<()> {
    (identity(path)? == expected).then_some(())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, t!("Dosya grubu değişti. İşlemi yeniden başlatın.")))
}

pub(in crate::ctx_menu) static OPERATIONS: std::sync::Mutex<()> = std::sync::Mutex::new(());

static STAGE_ID: AtomicU64 = AtomicU64::new(0);

fn copy_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let parent = to.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let stage = loop {
        let id = STAGE_ID.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".rf-sidecars-{}-{id}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => break path,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let partial = stage.join("copy.part");
    let result = fs::copy(from, &partial).and_then(|_| move_no_replace(&partial, to));
    if result.is_err() { let _ = fs::remove_file(&partial); }
    let _ = fs::remove_dir(&stage);
    result
}

pub(in crate::ctx_menu) fn supports_raw(path: &Path) -> bool {
    kind(path) == Kind::Raw
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(run: impl FnOnce(&Path, &Path, &Path)) {
        let root = std::env::temp_dir().join(format!("rf-family-{}-{}", std::process::id(), STAGE_ID.fetch_add(1, Ordering::Relaxed)));
        let source = root.join("source");
        let target = root.join("target");
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(root);
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        let raw = source.join("山.NEF");
        fs::write(&raw, b"raw").unwrap();
        fs::write(source.join("山.XMP"), b"xmp").unwrap();
        fs::write(source.join("山.ACR"), b"acr").unwrap();
        run(&raw, &source, &target);
    }

    #[test]
    fn copy_move_and_rename_keep_all_members_and_bytes() {
        fixture(|raw, source, target| {
            Plan::new(raw, Operation::Copy, target.to_str().unwrap()).unwrap().execute().unwrap();
            let copy = target.join("山.NEF");
            Plan::new(&copy, Operation::Rename, "新.山").unwrap().execute().unwrap();
            let renamed = target.join("新.山.NEF");
            Plan::new(&renamed, Operation::Move, source.to_str().unwrap()).unwrap().execute().unwrap();
            for (ext, bytes) in [("NEF", b"raw"), ("XMP", b"xmp"), ("ACR", b"acr")] {
                assert_eq!(&fs::read(source.join(format!("山.{ext}"))).unwrap(), bytes);
                assert_eq!(&fs::read(source.join(format!("新.山.{ext}"))).unwrap(), bytes);
            }
            assert_eq!(fs::read_dir(target).unwrap().count(), 0);
        });
    }

    #[test]
    fn conflicts_are_rejected_and_late_collisions_restore_prior_members() {
        fixture(|raw, source, target| {
            fs::write(target.join("山.jpg"), b"another owner").unwrap();
            assert!(Plan::new(raw, Operation::Copy, target.to_str().unwrap()).is_err());
            assert!(Plan::new(raw, Operation::Rename, "..\\invalid").is_err());
            fs::remove_file(target.join("山.jpg")).unwrap();
            for op in [Operation::Copy, Operation::Move] {
                let plan = Plan::new(raw, op, target.to_str().unwrap()).unwrap();
                fs::write(target.join("山.XMP"), b"late collision").unwrap();
                assert!(plan.execute().is_err());
                assert_eq!(fs::read(raw).unwrap(), b"raw");
                assert_eq!(fs::read(target.join("山.XMP")).unwrap(), b"late collision");
                assert_eq!(fs::read_dir(target).unwrap().count(), 1);
                fs::remove_file(target.join("山.XMP")).unwrap();
            }
            fs::write(source.join("山.jpg"), b"ambiguous").unwrap();
            assert!(Plan::new(raw, Operation::Move, target.to_str().unwrap()).is_err());
        });
    }
}
