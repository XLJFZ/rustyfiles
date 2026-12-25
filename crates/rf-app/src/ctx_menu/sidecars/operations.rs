use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_DISPOSITION_INFO_EX_FLAGS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FileDispositionInfo, FileDispositionInfoEx, FileRenameInfo, GetFileInformationByHandle, SetFileInformationByHandle,
};

use super::{Kind, Status, inspect, kind};
use crate::t;
use rf_core::panecompare::name_key;
use rf_core::entry::attrs;

const UNSUPPORTED: u32 = attrs::REPARSE_POINT | attrs::OFFLINE | attrs::RECALL_ON_OPEN | attrs::RECALL_ON_DATA_ACCESS;
const SHARE_READ_WRITE: u32 = FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    volume: u32,
    index: u64,
}

#[derive(Clone, Copy)]
pub(in crate::ctx_menu) enum Operation {
    Copy,
    Move,
    Rename,
}

pub(in crate::ctx_menu) struct Plan {
    operation: Operation,
    files: Vec<(PathBuf, PathBuf)>,
    ids: Vec<Identity>,
}

fn local_directory(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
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
        let ids = files.iter().map(|(from, _)| {
            identity(&open_file(from, 0, SHARE_READ_WRITE | FILE_SHARE_DELETE.0)?)
        }).collect::<io::Result<_>>().map_err(error)?;
        Ok(Self { operation, files, ids })
    }

    pub(in crate::ctx_menu) fn same_files(&self, other: &Self) -> bool {
        self.files == other.files && self.ids == other.ids
    }

    pub(in crate::ctx_menu) fn summary(&self) -> String {
        self.files.iter().map(|(from, to)| format!("{}\n→ {}", from.display(), to.display())).collect::<Vec<_>>().join("\n\n")
    }

    pub(in crate::ctx_menu) fn execute(&self) -> Result<(), String> {
        let mut completed = Vec::<(&Path, &Path, Pending)>::with_capacity(self.files.len());
        for ((from, to), id) in self.files.iter().zip(&self.ids) {
            let moving = !matches!(self.operation, Operation::Copy);
            // Keep the source stable through copy and, on a cross-volume move, deletion.
            let access = if moving { DELETE.0 } else { FILE_READ_DATA.0 };
            let result = open_file(from, access, FILE_SHARE_READ.0).and_then(|file| {
                if identity(&file)? != *id {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, t!("Dosya grubu değişti. İşlemi yeniden başlatın.")));
                }
                match self.operation {
                    Operation::Copy => copy_no_replace(from, to).map(Pending::Copy),
                    Operation::Move | Operation::Rename => move_no_replace(file, from, to),
                }
            });
            match result {
                Ok(file) => completed.push((from, to, file)),
                Err(error) => {
                    return Err(rollback(&completed, from, to, error));
                }
            }
        }
        // A process exit closes every handle, committing any pending deletions.
        // Publish the complete family before marking even the first source.
        for i in 0..completed.len() {
            let (from, to, pending) = &mut completed[i];
            if let Pending::Transfer { source, deleting, .. } = pending {
                if let Err(error) = set_delete_pending(source, true) {
                    let (from, to) = (*from, *to);
                    return Err(rollback(&completed, from, to, error));
                }
                *deleting = true;
            }
        }
        Ok(())
    }
}

fn rollback(completed: &[(&Path, &Path, Pending)], from: &Path, to: &Path, error: io::Error) -> String {
    let mut report = format!("{}\n→ {}\n{error}", from.display(), to.display());
    // Keep a complete destination until every source deletion has been cancelled.
    // If cancellation fails, the destination is the only guaranteed complete group.
    let mut restored = true;
    for (original, destination, pending) in completed.iter().rev() {
        if let Pending::Transfer { source, deleting: true, .. } = pending
            && let Err(error) = set_delete_pending(source, false)
        {
            restored = false;
            report.push_str(&format!("\n\n{}\n{}\n→ {}\n{error}", t!("Geri alma tamamlanamadı."), original.display(), destination.display()));
        }
    }
    for (previous_from, previous_to, file) in completed.iter().rev() {
        let undo = match file {
            Pending::Copy(copy) => remove_copy(copy),
            Pending::Rename(source) => rename_handle(source, previous_from),
            Pending::Transfer { copy, .. } if restored => remove_copy(copy),
            Pending::Transfer { .. } => continue,
        };
        if let Err(error) = undo {
            report.push_str(&format!("\n\n{}\n{}\n{error}", t!("Geri alma tamamlanamadı."), previous_to.display()));
        }
    }
    report
}

fn open_file(path: &Path, access: u32, share: u32) -> io::Result<File> {
    OpenOptions::new().access_mode(access | FILE_READ_ATTRIBUTES.0).share_mode(share).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(path)
}

fn handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}

fn win_error(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(error.code().0 & 0xffff)
}

fn identity(file: &File) -> io::Result<Identity> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: The file owns the open handle and info is writable for the call.
    unsafe { GetFileInformationByHandle(handle(file), &mut info) }.map_err(win_error)?;
    if info.dwFileAttributes & (UNSUPPORTED | attrs::DIRECTORY) != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, t!("Dosya grubu değişti. İşlemi yeniden başlatın.")));
    }
    Ok(Identity {
        volume: info.dwVolumeSerialNumber,
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    })
}

fn rename_handle(file: &File, to: &Path) -> io::Result<()> {
    let name: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    let name_offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let len = name_offset + name.len() * size_of::<u16>();
    // FILE_RENAME_INFO has a variable-length UTF-16 name. The array has the
    // structure's native alignment and zeroes ReplaceIfExists and RootDirectory.
    let mut data = vec![FILE_RENAME_INFO::default(); len.div_ceil(size_of::<FILE_RENAME_INFO>())];
    data[0].FileNameLength = ((name.len() - 1) * size_of::<u16>()) as u32;
    // SAFETY: data is aligned, initialized and large enough for the name and fixed fields.
    unsafe {
        let filename = data.as_mut_ptr().cast::<u8>().add(name_offset).cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), filename, name.len());
        SetFileInformationByHandle(handle(file), FileRenameInfo, data.as_ptr().cast(), len as u32)
    }.map_err(win_error)
}

enum Pending {
    Copy(File),
    Rename(File),
    Transfer { source: File, copy: File, deleting: bool },
}

fn set_delete_pending(file: &File, delete: bool) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: delete };
    // SAFETY: The file owns the handle for the duration of the call.
    unsafe {
        SetFileInformationByHandle(handle(file), FileDispositionInfo, std::ptr::from_ref(&info).cast(), size_of_val(&info) as u32)
    }.map_err(win_error)
}

fn remove_copy(file: &File) -> io::Result<()> {
    // FILE_DISPOSITION_DELETE | FILE_DISPOSITION_POSIX_SEMANTICS | FILE_DISPOSITION_IGNORE_READONLY_ATTRIBUTE.
    let info = FILE_DISPOSITION_INFO_EX { Flags: FILE_DISPOSITION_INFO_EX_FLAGS(0x1 | 0x2 | 0x10) };
    // SAFETY: The file owns the handle and the structure is valid for the duration of the call.
    unsafe {
        SetFileInformationByHandle(handle(file), FileDispositionInfoEx, std::ptr::from_ref(&info).cast(), size_of_val(&info) as u32)
    }.map_err(win_error)
}

fn move_no_replace(file: File, from: &Path, to: &Path) -> io::Result<Pending> {
    match rename_handle(&file, to) {
        Ok(()) => Ok(Pending::Rename(file)),
        Err(error) if error.raw_os_error() == Some(17) => {
            let copy = copy_no_replace(from, to)?;
            Ok(Pending::Transfer { source: file, copy, deleting: false })
        }
        Err(error) => Err(error),
    }
}

fn with_cleanup(error: io::Error, path: &Path, cleanup: io::Result<()>) -> io::Error {
    match cleanup {
        Ok(()) => error,
        Err(failure) => io::Error::other(format!("{error}\n\n{}\n{}\n{failure}", t!("Geri alma tamamlanamadı."), path.display())),
    }
}

pub(in crate::ctx_menu) static OPERATIONS: std::sync::Mutex<()> = std::sync::Mutex::new(());

static STAGE_ID: AtomicU64 = AtomicU64::new(0);

fn copy_no_replace(from: &Path, to: &Path) -> io::Result<File> {
    let parent = to.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let id = STAGE_ID.fetch_add(1, Ordering::Relaxed);
    let stage = parent.join(format!(".rf-sidecars-{}-{id}", std::process::id()));
    copy_via_stage(from, to, &stage)
}

fn copy_via_stage(from: &Path, to: &Path, stage: &Path) -> io::Result<File> {
    use windows::Win32::Storage::FileSystem::{
        COPY_FILE_FAIL_IF_EXISTS, COPYPROGRESSROUTINE_PROGRESS, CopyFileExW, LPPROGRESS_ROUTINE_CALLBACK_REASON,
        PROGRESS_CANCEL, PROGRESS_QUIET,
    };
    use windows::core::PCWSTR;

    // Retain the destination before CopyFileEx releases it. Reopening by
    // name could publish or remove another file after a replacement (#5612).
    unsafe extern "system" fn retain_copy(
        _: i64, _: i64, _: i64, _: i64, _: u32, _: LPPROGRESS_ROUTINE_CALLBACK_REASON,
        _: HANDLE, destination: HANDLE, data: *const std::ffi::c_void,
    ) -> COPYPROGRESSROUTINE_PROGRESS {
        use std::os::windows::io::BorrowedHandle;
        // SAFETY: CopyFileEx supplies a live destination and the caller's
        // exclusive result slot for this synchronous callback.
        let slot = unsafe { &mut *data.cast_mut().cast::<io::Result<File>>() };
        let borrowed = unsafe { BorrowedHandle::borrow_raw(destination.0) };
        *slot = borrowed.try_clone_to_owned().map(File::from);
        if slot.is_ok() { PROGRESS_QUIET } else { PROGRESS_CANCEL }
    }

    let source: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = stage.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut retained: io::Result<File> = Err(io::ErrorKind::Other.into());
    // SAFETY: Both paths are nul-terminated and retained outlives the call.
    let result = unsafe {
        CopyFileExW(PCWSTR(source.as_ptr()), PCWSTR(target.as_ptr()), Some(retain_copy),
            Some(std::ptr::from_mut(&mut retained).cast()), None, COPY_FILE_FAIL_IF_EXISTS)
    }.map_err(win_error);
    let file = match retained {
        Ok(file) => file,
        Err(error) => return Err(result.err().unwrap_or(error)),
    };
    match result.and_then(|_| rename_handle(&file, to)) {
        Ok(()) => Ok(file),
        Err(error) => Err(with_cleanup(error, stage, remove_copy(&file))),
    }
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

    #[test]
    fn moving_refuses_an_active_sidecar_writer_and_restores_prior_members() {
        fixture(|raw, source, target| {
            let plan = Plan::new(raw, Operation::Move, target.to_str().unwrap()).unwrap();
            let sidecar = source.join("山.XMP");
            let writer = OpenOptions::new().write(true)
                .share_mode(SHARE_READ_WRITE | FILE_SHARE_DELETE.0).open(&sidecar).unwrap();
            assert!(plan.execute().is_err());
            drop(writer);
            assert_eq!(fs::read(raw).unwrap(), b"raw");
            assert_eq!(fs::read(sidecar).unwrap(), b"xmp");
            assert_eq!(fs::read_dir(target).unwrap().count(), 0);
        });
    }

    // Exercise the post-copy transfer state without a second physical volume.
    // Opening these handles on a single volume keeps the tests usable on CI.
    fn published(plan: &Plan, marked: usize) -> Vec<(&Path, &Path, Pending)> {
        let mut entries = Vec::new();
        for (from, to) in &plan.files {
            let source = open_file(from, DELETE.0, FILE_SHARE_READ.0).unwrap();
            let copy = copy_no_replace(from, to).unwrap();
            entries.push((from.as_path(), to.as_path(), Pending::Transfer { source, copy, deleting: false }));
        }
        for (_, _, entry) in entries.iter_mut().take(marked) {
            let Pending::Transfer { source, deleting, .. } = entry else { unreachable!() };
            set_delete_pending(source, true).unwrap();
            *deleting = true;
        }
        entries
    }

    fn assert_family(dir: &Path) {
        assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
        for (ext, bytes) in [("NEF", b"raw"), ("XMP", b"xmp"), ("ACR", b"acr")] {
            assert_eq!(&fs::read(dir.join(format!("山.{ext}"))).unwrap(), bytes);
        }
    }

    #[test]
    fn transfer_rollback_restores_each_marked_prefix() {
        for marked in 0..3 {
            fixture(|raw, source, target| {
                let plan = Plan::new(raw, Operation::Move, target.to_str().unwrap()).unwrap();
                let entries = published(&plan, marked);
                let (from, to, _) = &entries[marked];
                let error = io::Error::other("injected mark failure");
                let report = rollback(&entries, from, to, error);
                drop(entries);
                assert!(report.contains("injected mark failure"));
                assert_family(source);
                assert_eq!(fs::read_dir(target).unwrap().count(), 0);
            });
        }
    }

    #[test]
    fn failed_cancellation_preserves_all_published_members() {
        fixture(|raw, source, target| {
            let plan = Plan::new(raw, Operation::Move, target.to_str().unwrap()).unwrap();
            let mut entries = published(&plan, 1);
            // A handle without DELETE cannot cancel a disposition.
            if let Pending::Transfer { source: handle, deleting, .. } = &mut entries[1].2 {
                *handle = open_file(&plan.files[1].0, FILE_READ_DATA.0, FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).unwrap();
                *deleting = true;
            }
            let report = rollback(&entries, raw, &target.join("山.NEF"), io::Error::other("commit failed"));
            drop(entries);
            assert!(report.contains("山.XMP"));
            assert_family(source);
            assert_family(target);
        });
    }

    #[test]
    fn closing_handles_mid_commit_preserves_the_complete_destination() {
        for marked in 0..=3 {
            fixture(|raw, _, target| {
                let plan = Plan::new(raw, Operation::Move, target.to_str().unwrap()).unwrap();
                drop(published(&plan, marked));
                assert_family(target);
                for (index, (from, _)) in plan.files.iter().enumerate() {
                    assert_eq!(from.try_exists().unwrap(), index >= marked);
                }
            });
        }
    }

    #[test]
    fn a_reader_does_not_prevent_cancelling_source_deletion() {
        fixture(|raw, _, _| {
            let reader = OpenOptions::new().read(true).share_mode(SHARE_READ_WRITE | FILE_SHARE_DELETE.0).open(raw).unwrap();
            let source = open_file(raw, DELETE.0, FILE_SHARE_READ.0).unwrap();
            set_delete_pending(&source, true).unwrap();
            set_delete_pending(&source, false).unwrap();
            drop(source);
            assert_eq!(fs::read(raw).unwrap(), b"raw");
            drop(reader);
            assert_eq!(fs::read(raw).unwrap(), b"raw");
        });
    }

    #[test]
    fn a_foreign_stage_is_neither_overwritten_nor_published() {
        fixture(|raw, _, target| {
            let stage = target.join("stage");
            let to = target.join("山.NEF");
            fs::write(&stage, b"another owner").unwrap();
            assert!(copy_via_stage(raw, &to, &stage).is_err());
            assert_eq!(fs::read(stage).unwrap(), b"another owner");
            assert!(!to.exists());
        });
    }

    #[test]
    fn empty_sidecars_are_copied() {
        fixture(|raw, source, target| {
            fs::write(source.join("山.XMP"), b"").unwrap();
            Plan::new(raw, Operation::Copy, target.to_str().unwrap()).unwrap().execute().unwrap();
            assert!(fs::read(target.join("山.XMP")).unwrap().is_empty());
        });
    }

    #[test]
    fn published_copy_cannot_be_replaced_while_its_rollback_handle_is_open() {
        fixture(|raw, _, target| {
            let to = target.join("山.NEF");
            let file = copy_no_replace(raw, &to).unwrap();
            let replacement = target.join("replacement.nef");
            fs::write(&replacement, b"replacement").unwrap();
            assert!(fs::rename(&replacement, &to).is_err());
            remove_copy(&file).unwrap();
            drop(file);
            assert!(!to.exists());
            assert_eq!(fs::read(replacement).unwrap(), b"replacement");
        });
    }

    #[test]
    fn readonly_copies_are_rolled_back_on_late_collision() {
        fixture(|raw, _, target| {
            let mut permissions = raw.metadata().unwrap().permissions();
            permissions.set_readonly(true);
            fs::set_permissions(raw, permissions).unwrap();
            let plan = Plan::new(raw, Operation::Copy, target.to_str().unwrap()).unwrap();
            let collision = target.join("山.XMP");
            fs::write(&collision, b"existing").unwrap();
            let result = plan.execute();
            let readonly = raw.metadata().unwrap().permissions().readonly();
            let mut permissions = raw.metadata().unwrap().permissions();
            permissions.set_readonly(false);
            fs::set_permissions(raw, permissions).unwrap();
            assert!(result.is_err());
            assert!(readonly);
            assert_eq!(fs::read(&collision).unwrap(), b"existing");
            assert_eq!(fs::read_dir(target).unwrap().count(), 1);
        });
    }
}
