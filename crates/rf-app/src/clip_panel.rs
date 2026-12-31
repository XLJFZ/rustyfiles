//! Clipboard operations for the shared input panel. Each listener gets a fresh store
//! so a delayed read from an old window cannot repopulate a cleared history.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use gpui::{App, Global};
use parking_lot::Mutex;
use rf_core::cliphist::{Kept, Limits, Store};
use rf_win::cliphist::listener::{self, Listener};
use rf_win::cliphist::paste::{self, PasteResult};
use rf_win::cliphist::pins::{self, PinFile};
use rf_win::thumbs::Kind;
use rf_win::winkey::ClipKey;
use crate::settings::Settings;

pub const ROW_H: f32 = 44.;

pub fn page_size(height: f32) -> usize {
    ((height / ROW_H) as usize).max(1)
}

pub fn move_selection(selected: usize, len: usize, key: ClipKey, page: usize) -> usize {
    let last = len.saturating_sub(1);
    match key {
        ClipKey::Up => selected.saturating_sub(1),
        ClipKey::Down => (selected + 1).min(last),
        ClipKey::Home => 0,
        ClipKey::End => last,
        ClipKey::PageUp => selected.saturating_sub(page),
        ClipKey::PageDown => (selected + page).min(last),
        _ => selected.min(last),
    }
}

pub fn visible_rows(selected: usize, len: usize, page: usize, top: usize) -> std::ops::Range<usize> {
    let start = top.min(selected).min(len.saturating_sub(page)).max((selected + 1).saturating_sub(page));
    start..(start + page).min(len)
}

/// What a row says about an entry, before it is turned into words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    Text(String),
    File(String),
    /// How many files, and the first one's name.
    Files(usize, String),
    Image(Option<(u32, u32)>),
}

/// An entry's symbol and its words.
pub fn label(shown: &Preview) -> (rf_ui::IconName, String) {
    use rf_ui::IconName as L;
    use crate::t;
    match shown {
        Preview::Text(s) => (L::FileText, s.clone()),
        Preview::File(n) => (L::File, n.clone()),
        Preview::Files(n, first) => (L::Files, format!("{} · {first}", t!("{n} dosya").replace("{n}", &n.to_string()))),
        Preview::Image(Some((w, h))) => (L::Image, t!("Resim {w} x {h}").replace("{w}", &w.to_string()).replace("{h}", &h.to_string())),
        Preview::Image(None) => (L::Image, t!("Resim").to_owned()),
    }
}

/// The row's content for an entry: the first non-empty line of a text with its blanks folded (at most 120 characters), a file's name
/// or how many files and the first one's name, a picture's size.
pub fn preview(kept: &Kept) -> Preview {
    match kept {
        Kept::Text(s) => {
            let line = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
            // A long line needs just its prefix even when there are thousands of words.
            let folded = line.split_whitespace().flat_map(|word| std::iter::once(' ').chain(word.chars()));
            Preview::Text(folded.skip(1).take(120).collect())
        }
        Kept::Files { paths, .. } => {
            let first = paths.first().map_or_else(String::new, |p| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()));
            if paths.len() == 1 { Preview::File(first) } else { Preview::Files(paths.len(), first) }
        }
        Kept::Image { png_or_dib, is_png } => Preview::Image(image_size(png_or_dib, *is_png)),
    }
}

/// A picture's width and height from the head of its bytes: the PNG's IHDR, or the bitmap's info header.
pub fn image_size(bytes: &[u8], is_png: bool) -> Option<(u32, u32)> {
    if is_png {
        if bytes.len() < 24 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
            return None;
        }
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if bytes.len() < 12 {
        return None;
    }
    let w = i32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let h = i32::from_le_bytes(bytes[8..12].try_into().ok()?);
    // (a positive height is bottom-up, a negative one top-down: the picture is as tall either way)
    Some((w.unsigned_abs(), h.unsigned_abs()))
}

/// What a refused paste tells the user, or `None` when nothing needs saying (it was sent, or it failed without a cause to name).
pub fn note_for(result: PasteResult) -> Option<&'static str> {
    match result {
        PasteResult::TargetElevated => Some("elevated"),
        PasteResult::NotForeground | PasteResult::KeysHeld => Some("copied"),
        PasteResult::Sent | PasteResult::Failed => None,
    }
}

/// Where the selected entry stands in `ids`: by its id, so that a copy made while the panel is open (it lands on top and moves every
/// row down) does not move the selection to another entry. An entry that is gone leaves the selection at its old place, held to the
/// list. Pure.
pub fn selected_index(ids: &[u64], selected_id: Option<u64>, fallback: usize) -> usize {
    selected_id.and_then(|id| ids.iter().position(|&i| i == id)).unwrap_or(fallback).min(ids.len().saturating_sub(1))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[derive(Clone)]
pub struct Row {
    pub id: u64,
    pub pinned: bool,
    pub shown: Preview,
    /// When it was copied (ms since 1970).
    pub at_ms: u64,
    /// A picture's small copy for its row (the user, 2026-12-23: the list said only "Image 1920 x 1080"), or the picture of the
    /// first copied file, which comes after the rows (see [`file_pictures`]).
    pub thumb: Option<Arc<gpui::RenderImage>>,
}

/// The rows' small pictures, by entry id: made once, off the interface thread, and dropped with their entry.
static THUMBS: std::sync::LazyLock<Mutex<std::collections::HashMap<u64, Arc<gpui::RenderImage>>>> =
    std::sync::LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

/// The longest side of a row's picture, in pixels: twice what the row shows, for a 2x screen.
const THUMB_SIDE: u32 = 128;

/// A small copy of a copied picture for its row. The clipboard holds a PNG or a bitmap without its file header (CF_DIB): the header
/// is put in front so the BMP reader takes it.
pub fn thumbnail(bytes: &[u8], is_png: bool) -> Option<Arc<gpui::RenderImage>> {
    let img = if is_png { image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()? } else {
        image::load_from_memory_with_format(&dib_as_bmp(bytes)?, image::ImageFormat::Bmp).ok()?
    };
    let mut buf = img.thumbnail(THUMB_SIDE, THUMB_SIDE).to_rgba8();
    crate::icon_theme::to_bgra(buf.as_mut());
    Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buf)])))
}

/// Where the picture of a copied file comes from. A file on the network gets its type's icon from a local stand-in: a server that does
/// not answer would hold up the pictures of all rows after it.
fn picture_source(path: &Path, network: bool, is_dir: bool) -> (PathBuf, Kind) {
    if network {
        (type_stand_in(path), Kind::Icon)
    } else if is_dir {
        (path.to_path_buf(), Kind::Icon)
    } else {
        // (its type's icon when it has no thumbnail; an online-only file is not downloaded for it: see `get_image`)
        (path.to_path_buf(), Kind::Thumbnail)
    }
}

fn type_stand_in(path: &Path) -> PathBuf {
    rf_win::thumbs::stand_in(false, &path.extension().map_or_else(String::new, |e| e.to_string_lossy().to_lowercase()))
}

/// A copied file's picture for its row: blocking, so never on the interface thread.
fn file_picture(path: &Path) -> Option<Arc<gpui::RenderImage>> {
    let network = rf_win::drives::is_network_path(path);
    let (source, kind) = picture_source(path, network, !network && path.is_dir());
    let b = rf_win::thumbs::get_image(&source, THUMB_SIDE, kind)
        // (deleted or moved since it was copied: its type's icon)
        .or_else(|_| rf_win::thumbs::get_image(&type_stand_in(path), THUMB_SIDE, Kind::Icon))
        .ok()?;
    let mut buf = image::RgbaImage::from_raw(b.width, b.height, b.data)?;
    // (Windows may hand over more pixels than asked)
    if buf.width().max(buf.height()) > THUMB_SIDE {
        buf = image::DynamicImage::ImageRgba8(buf).thumbnail(THUMB_SIDE, THUMB_SIDE).to_rgba8();
    }
    Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buf)])))
}

/// The pictures of the copied files that have none yet, by entry id, the newest entry first (issue 6367: a photo copied as a file showed
/// only its name). WHY apart from [`snapshot`]: a video's picture can take seconds, and the list must not wait for it. Dropping the
/// receiver stops the work after the picture being made.
pub fn file_pictures(cx: &App) -> Option<futures::channel::mpsc::UnboundedReceiver<(u64, Arc<gpui::RenderImage>)>> {
    let store = cx.try_global::<Recording>()?.store.clone();
    let (tx, rx) = futures::channel::mpsc::unbounded();
    cx.background_executor().spawn(async move {
        let missing: Vec<(u64, PathBuf)> = {
            let store = store.lock();
            let known = THUMBS.lock();
            store.entries().filter(|e| !known.contains_key(&e.id)).filter_map(|e| match &e.kept {
                Kept::Files { paths, .. } => paths.first().map(|p| (e.id, p.clone())),
                _ => None,
            }).collect()
        };
        for (id, path) in missing {
            if tx.is_closed() {
                return;
            }
            let Some(picture) = file_picture(&path) else { continue };
            THUMBS.lock().insert(id, picture.clone());
            let _ = tx.unbounded_send((id, picture));
        }
    }).detach();
    Some(rx)
}

/// A clipboard bitmap (BITMAPINFOHEADER or a later one, then its masks and colours, then the pixels) as a BMP file.
pub fn dib_as_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |at: usize| dib.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let header = u32_at(0)? as usize;
    let bits = u16::from_le_bytes([*dib.get(14)?, *dib.get(15)?]) as u32;
    let compression = u32_at(16)?;
    let used = u32_at(32)?;
    // BI_BITFIELDS / BI_ALPHABITFIELDS after a plain 40-byte header carry their masks there; later headers hold them inside
    let masks = if header == 40 { match compression { 3 => 12, 6 => 16, _ => 0 } } else { 0 };
    let colours = if used > 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
    let offset = 14 + header + masks + colours as usize * 4;
    if header < 40 || offset - 14 > dib.len() {
        return None;
    }
    let size = 14 + dib.len();
    let mut bmp = Vec::with_capacity(size);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(size as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&(offset as u32).to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status { Off, Unavailable, Starting, Failed, Ready }

#[derive(Clone, Copy)]
pub enum Edit { Pin(u64), Delete(u64), Clear }

struct Recording {
    listener: Arc<Listener>,
    store: Arc<Mutex<Store>>,
    /// The pinned entries on disk; `None` when there is no folder to keep data in.
    pins: Option<Arc<PinFile>>,
    changes: Arc<AtomicU64>,
    active: Arc<AtomicBool>,
}

impl Global for Recording {}

struct Starting;
impl Global for Starting {}

pub fn listener(cx: &App) -> Option<Arc<Listener>> {
    cx.try_global::<Recording>().map(|r| r.listener.clone())
}

fn wanted(cx: &App) -> bool {
    crate::shell::keylayer::history_enabled(cx)
}

pub fn status(cx: &App) -> Status {
    if !cx.try_global::<Settings>().is_some_and(|s| s.shell_clip_panel) { Status::Off }
    else if !wanted(cx) { Status::Unavailable }
    else if cx.has_global::<Recording>() { Status::Ready }
    else if cx.has_global::<Starting>() { Status::Starting }
    else { Status::Failed }
}

/// Whether the last [`sync`] saw the pins kept on disk: switching that or the history off removes the file, a start with it off does
/// not touch it.
static WAS_KEPT: AtomicBool = AtomicBool::new(false);

/// Whether the user wants the pinned entries on disk (Settings → `clip_keep_pins`, a part of the history).
fn keeps_pins(cx: &App) -> bool {
    cx.try_global::<Settings>().is_some_and(|s| s.shell_clip_panel && s.clip_keep_pins)
}

fn pins_path() -> Option<std::path::PathBuf> {
    crate::settings::local_data_dir().map(|dir| dir.join("clipboard-pins.dat"))
}

pub fn sync(cx: &mut App) {
    let keep = keeps_pins(cx);
    let forget = WAS_KEPT.swap(keep, Ordering::AcqRel) && !keep;
    if !wanted(cx) {
        if cx.has_global::<Recording>() {
            crate::emoji_panel::cancel(cx);
            let recording = cx.remove_global::<Recording>();
            recording.active.store(false, Ordering::Release);
            recording.listener.stop();
            // When the history only cannot run now (another choice for the Windows key), the pins stay for the next time.
            cx.background_executor().spawn_blocking(move || {
                if let Some(pins) = &recording.pins {
                    pins.close(&recording.store, forget);
                }
                recording.store.lock().clear(false);
                // A new store counts its ids from one again: the old pictures must not show on its rows.
                THUMBS.lock().clear();
            }).detach();
        } else if forget && let Some(path) = pins_path() {
            cx.background_executor().spawn_blocking(move || pins::forget_file(&path)).detach();
        }
        return;
    }
    if let Some(r) = cx.try_global::<Recording>() {
        // The switch while the history runs: what is pinned now goes to the disk, or the file goes.
        if let Some(pins) = r.pins.clone() && pins.want(keep) {
            let (store, changes) = (r.store.clone(), r.changes.clone());
            cx.background_executor().spawn_blocking(move || {
                pins.save(&store);
                changes.fetch_add(1, Ordering::Release);
            }).detach();
        }
        return;
    }
    if cx.has_global::<Starting>() {
        return;
    }
    cx.set_global(Starting);
    cx.spawn(async move |cx| {
        let pool = cx.background_executor().clone();
        let started = cx.background_executor().spawn_blocking(move || {
            let mut store = Store::new(Limits::default());
            let pins = pins_path().map(|path| Arc::new(PinFile::open(path, keep, &mut store)));
            let store = Arc::new(Mutex::new(store));
            let changes = Arc::new(AtomicU64::new(1));
            // Startup can time out and a stopped listener can finish a late read.
            // Only a listener accepted by the host may keep a copy.
            let active = Arc::new(AtomicBool::new(false));
            let (items, rev, live, file) = (Arc::downgrade(&store), changes.clone(), active.clone(), pins.clone());
            listener::start(move |kept| {
                let Some(items) = items.upgrade() else { return };
                let mut store = items.lock();
                let pinned = store.pins_revision();
                if live.load(Ordering::Acquire) && store.add(kept, now_ms()).is_some() {
                    rev.fetch_add(1, Ordering::Release);
                }
                // (a pinned entry copied again: the listener's thread does not wait for the disk)
                if store.pins_revision() != pinned && let Some(file) = file.clone() {
                    let items = items.clone();
                    pool.spawn_blocking(move || file.save(&items)).detach();
                }
            }).map(|listener| Recording { listener: Arc::new(listener), store, pins, changes, active })
        }).await;
        cx.update(|cx| {
            cx.remove_global::<Starting>();
            match started {
                Ok(recording) if wanted(cx) => {
                    recording.active.store(true, Ordering::Release);
                    cx.set_global(recording);
                    // (the pins' switch can have changed while it started)
                    sync(cx);
                }
                Ok(recording) => recording.listener.stop(),
                Err(e) => log::warn!("clipboard history: the listener could not start: {e:#}"),
            }
            crate::shell::keylayer::history_changed(cx);
        });
    }).detach();
}

pub fn revision(cx: &App) -> u64 {
    cx.try_global::<Recording>().map_or(0, |r| r.changes.load(Ordering::Acquire))
}

/// Only previews cross to the view. Even a single text entry can be a megabyte.
pub fn snapshot(cx: &App) -> Option<gpui::Task<Vec<Row>>> {
    let store = cx.try_global::<Recording>()?.store.clone();
    Some(cx.background_executor().spawn(async move {
        // (the pictures' bytes are copied out under the lock; the small copies are made after it, once per entry)
        let mut new: Vec<(u64, Vec<u8>, bool)> = Vec::new();
        let mut rows: Vec<Row> = {
            let store = store.lock();
            let known = THUMBS.lock();
            store.entries().map(|e| {
                if let Kept::Image { png_or_dib, is_png } = &e.kept && !known.contains_key(&e.id) {
                    new.push((e.id, png_or_dib.clone(), *is_png));
                }
                Row { id: e.id, pinned: e.pinned, shown: preview(&e.kept), at_ms: e.at_ms, thumb: None }
            }).collect()
        };
        let made: Vec<(u64, Arc<gpui::RenderImage>)> = new.into_iter().filter_map(|(id, bytes, png)| thumbnail(&bytes, png).map(|t| (id, t))).collect();
        let mut thumbs = THUMBS.lock();
        thumbs.extend(made);
        thumbs.retain(|id, _| rows.iter().any(|r| r.id == *id));
        for r in &mut rows {
            r.thumb = thumbs.get(&r.id).cloned();
        }
        rows
    }))
}

pub fn edit(edit: Edit, cx: &App) {
    let Some(r) = cx.try_global::<Recording>() else { return };
    let (store, pins, changes) = (r.store.clone(), r.pins.clone(), r.changes.clone());
    cx.background_executor().spawn_blocking(move || {
        {
            let mut store = store.lock();
            match edit {
                Edit::Pin(id) => { store.toggle_pin(id); }
                Edit::Delete(id) => { store.remove(id); }
                Edit::Clear => store.clear(true),
            }
        }
        changes.fetch_add(1, Ordering::Release);
        if let Some(pins) = pins {
            pins.save(&store);
        }
    }).detach();
}

/// Puts an entry on the clipboard again and pastes it nowhere (the Dock's strip, `dock/clip_strip.rs`). Whether it is there now.
pub fn copy_entry(id: u64, cx: &App) -> Option<gpui::Task<bool>> {
    let r = cx.try_global::<Recording>()?;
    let (store, listener) = (r.store.clone(), r.listener.clone());
    Some(cx.background_executor().spawn(async move {
        let Some(entry) = store.lock().get(id).cloned() else { return false };
        paste::copy(&entry.kept, &listener)
    }))
}

pub fn paste_entry(id: u64, target: isize, cx: &App) -> Option<gpui::Task<PasteResult>> {
    let r = cx.try_global::<Recording>()?;
    let (store, listener) = (r.store.clone(), r.listener.clone());
    Some(cx.background_executor().spawn(async move {
        let Some(entry) = store.lock().get(id).cloned() else { return PasteResult::Failed };
        paste::paste(&entry.kept, target, &listener)
    }))
}

#[cfg(test)]
mod tests {
    // (explicit names: `super::*` would bring the toolkit's own `test` attribute along and shadow the standard one)
    use super::{ClipKey, Kept, Preview, page_size, image_size, dib_as_bmp, thumbnail, move_selection, note_for, picture_source, preview, selected_index, visible_rows};

    #[test]
    fn a_copied_picture_gets_a_small_copy_for_its_row() {
        // a 2 x 2, 32-bit bitmap as the clipboard holds it (no file header)
        let mut dib = vec![0u8; 40];
        dib[0] = 40;
        dib[4..8].copy_from_slice(&2i32.to_le_bytes());
        dib[8..12].copy_from_slice(&2i32.to_le_bytes());
        dib[12] = 1;
        dib[14] = 32;
        dib.extend_from_slice(&[0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]);
        let bmp = dib_as_bmp(&dib).unwrap();
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]), 54, "the pixels start after the two headers");
        // (a 32-bit bitmap's fourth byte is padding unless masks say otherwise: the picture stays opaque, not invisible)
        let decoded = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0)[3], 255);
        assert!(thumbnail(&dib, false).is_some());
        // a big PNG comes down to the row's size, its shape kept
        let mut png = Vec::new();
        image::RgbaImage::new(600, 200).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let t = thumbnail(&png, true).unwrap();
        let size = t.size(0);
        assert_eq!((size.width.0, size.height.0), (128, 43));
        assert!(dib_as_bmp(&[0u8; 8]).is_none(), "too short to be a bitmap");
        assert!(thumbnail(b"not a picture", true).is_none());
    }
    use rf_win::cliphist::paste::PasteResult;
    use std::path::PathBuf;

    #[test]
    fn the_selection_stays_on_its_entry_when_the_list_moves() {
        // entry 7 is selected at place 1; something is copied and lands on top: the selection is still entry 7, now at place 2
        assert_eq!(selected_index(&[9, 7, 5], Some(7), 1), 1);
        assert_eq!(selected_index(&[11, 9, 7, 5], Some(7), 1), 2);
        // the selected entry is gone (deleted, or pushed out): the place it had, held to the list
        assert_eq!(selected_index(&[9, 5], Some(7), 1), 1);
        assert_eq!(selected_index(&[9], Some(7), 3), 0);
        assert_eq!(selected_index(&[], Some(7), 3), 0);
        assert_eq!(selected_index(&[9, 5], None, 0), 0);
    }

    #[test]
    fn the_page_fits_below_the_tabs_at_both_sizes() {
        assert_eq!(page_size(432. - 16. - 40. - 24.), 8);
        assert_eq!(page_size(232. - 16. - 40. - 24.), 3);
        assert_eq!(visible_rows(3, 12, 3, 1), 1..4);
        assert_eq!(visible_rows(1, 12, 3, 3), 1..4);
        for page in 1..=8 {
            for len in 1..=50 {
                for sel in 0..len {
                    let rows = visible_rows(sel, len, page, 5);
                    assert_eq!(rows.len(), page.min(len));
                    assert!(rows.contains(&sel) && rows.end <= len);
                }
            }
        }
    }

    #[test]
    fn up_and_down_stop_at_the_ends_and_home_end_and_pages_jump() {
        assert_eq!(move_selection(0, 5, ClipKey::Up, 8), 0);
        assert_eq!(move_selection(4, 5, ClipKey::Down, 8), 4);
        assert_eq!(move_selection(2, 5, ClipKey::Down, 8), 3);
        assert_eq!(move_selection(2, 5, ClipKey::Home, 8), 0);
        assert_eq!(move_selection(2, 5, ClipKey::End, 8), 4);
        assert_eq!(move_selection(3, 30, ClipKey::PageDown, 3), 6);
        assert_eq!(move_selection(28, 30, ClipKey::PageDown, 8), 29);
        assert_eq!(move_selection(3, 30, ClipKey::PageUp, 8), 0);
        assert_eq!(move_selection(0, 0, ClipKey::Down, 8), 0);
    }

    #[test]
    fn a_text_row_is_its_first_line_folded_and_cut() {
        assert_eq!(preview(&Kept::Text("\n  hello   big\tworld \nsecond".into())), Preview::Text("hello big world".into()));
        let long = "x".repeat(500);
        assert_eq!(preview(&Kept::Text(long)), Preview::Text("x".repeat(120)));
    }

    #[test]
    fn a_file_row_is_the_name_or_the_count() {
        let one = Kept::Files { paths: vec![PathBuf::from(r"C:\a\report.pdf")], move_: false };
        assert_eq!(preview(&one), Preview::File("report.pdf".into()));
        let many = Kept::Files { paths: vec![PathBuf::from("a"), PathBuf::from("b"), PathBuf::from("c")], move_: true };
        assert_eq!(preview(&many), Preview::Files(3, "a".into()));
    }

    #[test]
    fn a_file_on_the_network_is_not_asked_for_its_picture() {
        use rf_win::thumbs::Kind;
        let photo = std::path::Path::new(r"C:\a\photo.JPG");
        assert_eq!(picture_source(photo, false, false), (photo.to_path_buf(), Kind::Thumbnail));
        assert_eq!(picture_source(photo, false, true), (photo.to_path_buf(), Kind::Icon), "a folder shows its icon");
        let (stand_in, kind) = picture_source(std::path::Path::new(r"\\server\share\photo.JPG"), true, false);
        assert_eq!((stand_in.extension().and_then(|e| e.to_str()), kind), (Some("jpg"), Kind::Icon));
        assert!(!stand_in.starts_with(r"\\server"));
    }

    #[test]
    fn a_picture_row_reads_its_size_from_the_head_of_the_bytes() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        assert_eq!(image_size(&png, true), Some((640, 480)));
        assert_eq!(image_size(&png[..10], true), None);
        let mut dib = vec![0u8; 40];
        dib[0] = 40;
        dib[4..8].copy_from_slice(&320i32.to_le_bytes());
        dib[8..12].copy_from_slice(&(-200i32).to_le_bytes());
        assert_eq!(image_size(&dib, false), Some((320, 200)), "a top-down bitmap has a negative height");
        assert_eq!(preview(&Kept::Image { png_or_dib: png, is_png: true }), Preview::Image(Some((640, 480))));
    }

    #[test]
    fn only_a_refused_paste_says_something() {
        assert_eq!(note_for(PasteResult::Sent), None);
        assert_eq!(note_for(PasteResult::Failed), None);
        assert_eq!(note_for(PasteResult::TargetElevated), Some("elevated"));
        assert_eq!(note_for(PasteResult::KeysHeld), Some("copied"));
        assert_eq!(note_for(PasteResult::NotForeground), Some("copied"));
    }
}
