//! The preview pane in a phone's (or a camera's) folder. Its files have no path on a disk, so the pane shows a copy: the focused file
//! is copied into a temp folder of its own with the shell's copy engine (which knows how to pull a file off a phone), on a thread of
//! its own, and the pane previews the copy. The pane could not even be opened in such a folder before (Discord, Galaxy S23: "the
//! preview pane option can't be opened when I open the Galaxy folder").
//!
//! A phone answers slowly: nothing here waits on the interface thread, the copy starts only once the focus has rested on the file for
//! a moment (arrow keys walking down a folder copy nothing), a copy that comes back for a file no longer focused is thrown away, and
//! files larger than an archive member the pane would unpack are not copied at all (the pane shows the name and the size).
use super::*;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

/// How long the focus rests on a file before it is copied.
const SETTLE: Duration = Duration::from_millis(250);

#[derive(Clone, PartialEq, Eq)]
struct Key {
    view: u64,
    parsing: String,
    size: Option<u64>,
    modified: i64,
}

enum State {
    Copying,
    TooLarge,
    Failed,
    Ready(PathBuf),
}

pub(super) struct DevicePreview {
    key: Key,
    entry: rf_core::Entry,
    state: State,
    stop: Arc<AtomicBool>,
}

impl Drop for DevicePreview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // (the copy's own folder goes with it; a viewer that still holds the file leaves it to the temp clean after two days)
        if let State::Ready(path) = &self.state
            && let Some(dir) = path.parent().map(Path::to_path_buf)
        {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(2));
                let _ = std::fs::remove_dir_all(dir);
            });
        }
    }
}

/// Whether a file of `size` is copied for the pane: only a known size up to what the pane unpacks from an archive.
fn copies(size: Option<u64>) -> bool {
    size.is_some_and(|n| n <= crate::archive_view::PREVIEW_EXTRACT_MAX)
}

/// Copies the item `parsing` into a new folder under the temp root (cleared by `archive_view::clean_temp` after two days) without
/// any window of the shell's, and gives the copy. Blocks: its own thread.
fn copy_one(parsing: &str) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::FOF_NO_UI;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dest = crate::archive_view::temp_root().join(format!("cihaz-onizleme-{stamp:x}"));
    std::fs::create_dir_all(&dest).ok()?;
    if let Err(e) = rf_win::fileops::shell_copy(&[PathBuf::from(parsing)], &dest, FOF_NO_UI.0 as u32) {
        log::warn!("device preview: the file could not be copied off the device: {e:#}");
        let _ = std::fs::remove_dir_all(&dest);
        return None;
    }
    // (the shell names the copy: the folder is read rather than the name guessed)
    let copy = std::fs::read_dir(&dest).ok()?.flatten().map(|e| e.path()).find(|p| p.is_file());
    if copy.is_none() {
        let _ = std::fs::remove_dir_all(&dest);
    }
    copy
}

impl DevicePreview {
    pub(super) fn target(&self) -> Option<(PathBuf, rf_core::Entry)> {
        let State::Ready(path) = &self.state else { return None };
        Some((path.clone(), self.entry.clone()))
    }

    /// What the pane shows while there is no copy to preview: the file's name, its size, and what is happening.
    pub(super) fn placeholder(&self, p: &Palette) -> Option<AnyElement> {
        let note = match &self.state {
            State::Ready(_) => return None,
            State::Copying => Some(t!("Kopyalanıyor").to_string()),
            State::TooLarge => Some(t!("Boyut çok büyük").to_string()),
            State::Failed => None,
        };
        let mut panel = v_flex().size_full().items_center().justify_center().gap_2().p_3()
            .text_color(p.text_secondary).text_size(px(13.)).overflow_hidden()
            .child(div().text_color(p.text).child(self.entry.name.to_string()));
        if let Some(size) = self.key.size {
            panel = panel.child(format::size(size));
        }
        if let Some(note) = note {
            panel = panel.child(note);
        }
        Some(panel.into_any_element())
    }
}

impl Workspace {
    fn device_key(&self, cx: &App) -> Option<(Key, rf_core::Entry)> {
        let view = self.bars_pane(cx);
        let (parsing, size, entry) = view.read(cx).device_file()?;
        Some((Key { view: view.entity_id().as_u64(), parsing, size, modified: entry.modified_ms }, entry))
    }

    /// Follows the focused file of a device's folder while the pane is shown (`pane`): a copy of it is made once the focus rests.
    pub(super) fn sync_device_preview(&mut self, pane: bool, cx: &mut Context<Self>) {
        let Some((key, entry)) = self.device_key(cx).filter(|_| pane) else {
            self.device_preview = None;
            return;
        };
        if self.device_preview.as_ref().is_some_and(|p| p.key == key) {
            return;
        }
        let too_large = !copies(key.size);
        let preview = DevicePreview { key: key.clone(), entry, state: if too_large { State::TooLarge } else { State::Copying }, stop: Arc::default() };
        if !too_large {
            let stop = preview.stop.clone();
            let parsing = key.parsing.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                if stop.load(Ordering::Relaxed) { return; }
                let (tx, rx) = futures::channel::oneshot::channel();
                let _ = std::thread::Builder::new().name("device-preview".into()).spawn(move || {
                    let _ = tx.send(copy_one(&parsing));
                });
                let copy = rx.await.ok().flatten();
                let _ = this.update(cx, |ws, cx| {
                    match ws.device_preview.as_mut() {
                        Some(p) if p.key == key && !stop.load(Ordering::Relaxed) => {
                            p.state = copy.map_or(State::Failed, State::Ready);
                            cx.notify();
                        }
                        // (the focus moved on while the phone answered: the copy is not wanted, and goes off this thread)
                        _ => if let Some(dir) = copy.as_deref().and_then(Path::parent).map(Path::to_path_buf) {
                            cx.background_spawn(async move { let _ = std::fs::remove_dir_all(dir); }).detach();
                        },
                    }
                });
            }).detach();
        }
        self.device_preview = Some(preview);
    }
}

#[cfg(test)]
mod tests {
    use super::copies;

    #[test]
    fn only_a_file_of_known_and_modest_size_is_copied_off_the_device() {
        assert!(copies(Some(3 << 20)), "a photo");
        assert!(copies(Some(crate::archive_view::PREVIEW_EXTRACT_MAX)));
        assert!(!copies(Some(crate::archive_view::PREVIEW_EXTRACT_MAX + 1)), "a long video");
        assert!(!copies(None), "a device that gave no size");
    }
}
