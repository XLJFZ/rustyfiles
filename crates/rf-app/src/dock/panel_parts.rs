//! The few pieces the clock's panel (`cal_view.rs`) and the bell's panel (`notif_view.rs`) share, in the look of the control centre's:
//! the colours of one frame, a round or flat button with the keyboard ring, and opening a page of Windows' settings.

use std::path::Path;
use std::time::Duration;

use rf_ui::{Icon, IconName as L};
use gpui::*;
use rf_ui::FluentBuilder as _;

use super::look::Palette;
use crate::theme::Palette as ThemePalette;

/// The colours of one frame.
pub struct Look {
    pub pal: Palette,
    /// The system dark look (light text on dark glass).
    pub dark: bool,
    pub accent: Hsla,
    /// The glyph or text on a surface filled with the accent: dark on a light accent, white on a deep one.
    pub on_accent: Hsla,
}

impl Look {
    /// The island's palette at this moment decides the tone; the app's own palette supplies the accent (lifted on dark, as everywhere
    /// in the app) and the colour that goes on it.
    pub fn of(pal: Palette) -> Look {
        let dark = pal.mix < 0.5;
        let theme = if super::look::follows_app_theme() {
            super::look::app_theme(dark)
        } else if dark {
            ThemePalette::dark()
        } else {
            ThemePalette::light()
        };
        Look { pal, dark, accent: theme.accent, on_accent: theme.accent_text }
    }
}

/// A round button with a glyph. `focus` makes it a keyboard stop (a ring in the accent colour while it has the focus by key), `tip`
/// names it for the pointer, `enabled` false greys it and makes it inert.
pub fn round_button(id: impl Into<ElementId>, icon: L, size: f32, look: &Look, focus: Option<&FocusHandle>, tip: Option<&'static str>, enabled: bool) -> Stateful<Div> {
    let (hover, pressed) = (look.pal.hover_fill().hsla(), look.pal.pressed_fill().hsla());
    let ring = look.accent;
    let glyph = if enabled { look.pal.text().hsla() } else { look.pal.text_secondary().hsla().opacity(0.4) };
    let base = div().id(id);
    let base = match tip {
        Some(tip) => rf_ui::a11y::menu_button(base, tip, enabled),
        None => base,
    };
    base
        .size(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(transparent_black())
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .when_some(focus, |d, f| d.track_focus(f).focus_visible(move |s| s.border_color(ring)))
                .when_some(tip, |d, tip| d.tooltip(move |_, cx| rf_ui::tooltip::label(tip, cx)))
        })
        .child(Icon::new(icon).size(px(size * 0.5)).text_color(glyph))
}

/// Opens a Windows page (`ms-settings:...`) through the shell, on the thread for starts and from a thread that may wait for it.
/// Called on the user's click in a panel or on an island: the window that opens (Windows' Settings, Windows Security: programs this
/// process does not start itself) is given the right to take the foreground, or it would open behind a maximised window that is in
/// front again the moment the panel is gone (`StartView::let_it_come_forward` has the whole reason).
pub fn open_uri(uri: &'static str) {
    rf_win::look::win::allow_any_foreground();
    std::thread::spawn(move || {
        open_now(&format!("dock panel: cannot open {uri}"), move || rf_win::shell::open(Path::new(uri)));
    });
}

/// Runs `f`, which opens what the user just clicked, on the thread that does nothing else, as the start of an app does
/// (`sta::call_launch`, issue 7492), or the click waited behind the shell thread's work: the hundreds of icons Start's "All apps" asks for. Blocks: from a thread that
/// may wait. When it does not work the log says why after `failed` (issue 4703: "could not be opened" alone told a refusal of Windows'
/// from a shell that never answered to nobody).
pub fn open_now<R: Send + 'static>(failed: &str, f: impl FnOnce() -> anyhow::Result<R> + Send + 'static) {
    const LIMIT: Duration = Duration::from_secs(15);
    match rf_win::sta::call_launch(LIMIT, f) {
        Some(Ok(_)) => {}
        Some(Err(e)) => log::warn!("{failed}: {e:#}"),
        None => log::warn!("{failed}: the shell did not answer in {LIMIT:?}"),
    }
}
