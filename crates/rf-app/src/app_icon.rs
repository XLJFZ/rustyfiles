//! Settings > Appearance > "App icon": the user's icon on rustyfiles' own shortcuts (the work is `rf_win::app_icon`).

use gpui::*;

use crate::t;

/// The Choose… button: a file dialog for an icon, then [`set`].
pub fn pick(window: &mut Window, cx: &mut App) {
    let _ = window;
    let (send, receive) = futures::channel::oneshot::channel();
    let (title, files) = (t!("Simge seçin"), t!("Simge dosyaları"));
    rf_win::sta::run(move |owner| {
        let _ = send.send(rf_win::dialogs::pick(owner, title, rf_win::dialogs::Pick::File { filters: &[(files, "*.ico;*.exe;*.dll")] }));
    });
    cx.spawn(async move |cx| {
        if let Ok(Some(path)) = receive.await {
            let _ = cx.update(|cx| set(Some(path.to_string_lossy().into_owned()), cx));
        }
    })
    .detach();
}

/// Keeps `icon` (`None`: the program's own) and writes it into the shortcuts.
pub fn set(icon: Option<String>, cx: &mut App) {
    let wanted = icon.clone();
    crate::settings::update(cx, move |s| s.app_icon = wanted);
    write(icon);
}

/// At start: the chosen icon goes back on shortcuts that an update wrote again (nothing when none is chosen).
pub fn reapply(icon: Option<String>) {
    if icon.is_some() {
        write(icon);
    }
}

/// A file manager's window has opened: the chosen icon goes on it, and with it on the window class, once in the process. The look at
/// start waits only ten seconds for a window; started with Windows in the background, none came in time, the class kept the
/// program's icon and every window opened later showed it on its taskbar button until the icon was picked again (issue 1721).
pub fn on_window_opened(cx: &App) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(icon) = cx.global::<crate::settings::Settings>().app_icon.clone() else { return };
    if DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let w = rf_win::app_icon::apply_to_windows(Some(&icon));
        log::info!("app icon: {w} window(s) got it as one opened");
    });
}

fn write(icon: Option<String>) {
    std::thread::spawn(move || {
        rf_win::shell::ensure_com();
        let n = rf_win::app_icon::apply(icon.as_deref());
        if n > 0 {
            log::info!("app icon: {n} shortcut(s) changed");
        }
        // the running windows too (#2386: a taskbar button that is not combined shows the window's own icon)
        let w = rf_win::app_icon::apply_to_windows(icon.as_deref());
        log::info!("app icon: {w} window(s) got it");
    });
}
