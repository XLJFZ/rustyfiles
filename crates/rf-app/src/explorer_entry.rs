//! Settings > rustyfiles and Windows: "Open in rustyfiles" in File Explorer's right-click menu, for those who keep Explorer (Discord,
//! 2026-12-28). Off by default; the registry itself says whether it is on (`rf_win::default_fm::menu_entry_on`).

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::*;
use parking_lot::Mutex;
use rf_ui::IconName as L;
use rf_win::default_fm::{self, CLASSES};

use crate::settings_view::{card, switch};
use crate::t;
use crate::theme::Palette;

/// Whether the entry is there, as last read or written (`None`: not read yet).
static ON: Mutex<Option<bool>> = Mutex::new(None);
/// The registry is being read or written.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Runs `job` on another thread, reads what is there then, and draws the windows again.
fn work(job: impl FnOnce() + Send + 'static, cx: &mut App) {
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    cx.spawn(async move |cx| {
        let on = cx
            .background_executor()
            .spawn(async move {
                job();
                default_fm::menu_entry_on(CLASSES)
            })
            .await;
        *ON.lock() = Some(on);
        BUSY.store(false, Ordering::Relaxed);
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

pub(crate) fn row(p: &Palette, cx: &mut App) -> AnyElement {
    let known = *ON.lock();
    if known.is_none() {
        work(|| {}, cx);
    }
    let on = known.unwrap_or(false);
    card(
        p,
        L::Menu,
        t!("Dosya Gezgini'nin menüsünde “rustyfiles'ta aç”"),
        Some(t!("Dosya Gezgini'nde bir klasöre, sürücüye ya da boş alana sağ tıklayınca çıkar. Windows 11'de “Daha fazla seçenek göster” altındadır.")),
        switch("explorer-entry", p, on, move |_, cx| work(move || write(!on), cx)),
    )
}

fn write(on: bool) {
    if !on {
        return default_fm::remove_menu_entry(CLASSES);
    }
    let Ok(exe) = std::env::current_exe().map(|e| rf_win::package::launch_path(&e)) else { return };
    if let Err(e) = default_fm::add_menu_entry(&exe.display().to_string(), t!("rustyfiles'ta aç"), CLASSES) {
        log::warn!("Explorer's menu entry: {e:#}");
    }
    // (a new entry starts with the program's own icon: the chosen one goes on it, issue 3416)
    default_fm::set_menu_icon(crate::settings::Settings::load_readonly().and_then(|s| s.app_icon).as_deref(), CLASSES);
}
