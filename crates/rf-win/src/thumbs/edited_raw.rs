use super::{Bgra, xmp_adjust};
use crate::look::decode;
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, Prefix};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditSource {
    Bridge,
    Embedded,
    Windows,
}

type FileStamp = (u64, u64, u64);

fn stamp(path: &Path) -> Option<FileStamp> {
    let m = path.symlink_metadata().ok()?;
    // Don't hydrate cloud placeholders or follow a linked sidecar.
    (m.is_file() && m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) == 0)
        .then(|| (m.len(), m.last_write_time(), m.creation_time()))
}

// Only for the selected local file, after finding a sidecar. A second owner
// (even a JPEG next to the RAW) makes a same-stem association ambiguous.
fn unique(path: &Path) -> Option<Option<FileStamp>> {
    let stem = path.file_stem()?.to_str()?.to_lowercase();
    let mut count = 0;
    let mut acr = None;
    for item in path.parent()?.read_dir().ok()? {
        let item = item.ok()?;
        let name = item.file_name();
        if Path::new(&name).file_stem()?.to_str()?.to_lowercase() == stem && !item.file_type().ok()?.is_dir() {
            if item.path().extension()?.eq_ignore_ascii_case("acr") {
                if acr.replace(stamp(&item.path())?).is_some() {
                    return None;
                }
                continue;
            }
            count += 1;
            if count > 2 {
                return None;
            }
        }
    }
    (count == 2).then_some(acr)
}

/// A read-only preview, never the thumbnail or the converter's input.
/// The caller runs this on a worker and keeps the source alongside the pixels.
pub fn edited_raw(path: &Path, size: u32) -> Option<(Bgra, EditSource)> {
    if !path.is_absolute() || !matches!(path.components().next()?, Component::Prefix(p) if matches!(p.kind(), Prefix::Disk(_)))
        || !decode::is_raw(&path.extension()?.to_str()?.to_ascii_lowercase()) {
        return None;
    }
    let sidecar = path.with_extension("xmp");
    let before = stamp(&sidecar)?;
    if before.0 == 0 || before.0 > 4 << 20 {
        return None;
    }
    let original = stamp(path)?;
    let acr = unique(path)?;
    let current = || stamp(&sidecar) == Some(before) && stamp(path) == Some(original)
        && stamp(&path.with_extension("acr")) == acr;
    let size = size.clamp(16, 2048);
    #[cfg(feature = "bridge-previews")]
    if let Some(image) = super::bridge_preview::edited(path, size) {
        return current().then_some((image, EditSource::Bridge));
    }
    let mut xml = String::new();
    std::fs::File::open(sidecar.as_path()).ok()?.take(before.0 + 1).read_to_string(&mut xml).ok()?;
    if xml.len() as u64 != before.0 {
        return None;
    }
    let edits = xmp_adjust::settings(&xml)?;
    let decoded = decode::raw_preview_for_edits(path, size)?;
    let source = match decoded.source {
        decode::DecodedSource::EmbeddedJpeg => EditSource::Embedded,
        decode::DecodedSource::WindowsCodec => EditSource::Windows,
        _ => return None,
    };
    let mut image = decoded.frames.into_iter().next()?.0;
    xmp_adjust::apply(&mut image, edits);
    current().then_some((image, source))
}
