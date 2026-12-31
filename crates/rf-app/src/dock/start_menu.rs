//! The menus Start opens over itself (an app's right click, the power button), on a glass of their own.
//!
//! WHY a window: glass is a whole window's, and Start has only one, the panel's. The menus were drawn inside that window as solid
//! cards, the one place of the dock where a menu was not glass. This window lies over Start's, is never activated, so Start keeps the
//! keyboard and its own rules for closing, and holds nothing but rows: Start says which and where ([`sync`]), and a click goes back to it.
//! Without glass (HyperGlass off, or a card that cannot draw it) Start draws the menu itself, as before ([`wanted`]).

use std::cell::Cell;

use gpui::*;
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex, tokens::icon, v_flex};
use rf_win::dock::island;
use rf_win::dock::layout::Rect;
use rf_win::dock::panel as geo;

use super::popup_win;
use super::start::StartView;
use crate::glass_watch::{self, PopupGlass};
use crate::theme;

/// A row's height and the menu's inner edge, logical px: what Start places its menus by.
pub(super) const ROW: f32 = 34.0;
pub(super) const PAD: f32 = 6.0;

/// The menu Start wants on the screen.
#[derive(Clone, PartialEq)]
pub(super) struct Menu {
    pub rows: Vec<(L, &'static str)>,
    /// The row the keyboard is on.
    pub hot: usize,
    /// Left, top and width, logical px in Start's window.
    pub at: (f32, f32, f32),
}

impl Menu {
    pub(super) fn height(rows: usize) -> f32 {
        rows as f32 * ROW + 2.0 * PAD
    }

    /// Where it stands on the screen, device px, over a Start whose content begins at `origin`.
    fn rect(&self, origin: (i32, i32), scale: f32) -> Rect {
        let (x, y, w) = self.at;
        let px = |v: f32| (v * scale).round() as i32;
        Rect::from_xywh(origin.0 + px(x), origin.1 + px(y), px(w), px(Self::height(self.rows.len())))
    }
}

struct Made {
    handle: WindowHandle<MenuView>,
    hwnd: isize,
}

#[derive(Default)]
struct Host {
    made: Option<Made>,
    /// What is on the screen, or on its way there.
    now: Option<Menu>,
}

impl Global for Host {}

thread_local! {
    /// The window could not be made: Start draws its menus itself from then on.
    static FAILED: Cell<bool> = const { Cell::new(false) };
}

/// Whether the menus get the window: only where it would have glass.
pub(super) fn wanted() -> bool {
    !FAILED.get() && crate::settings::glass_available() && !super::look::plain() && !super::look::popup_no_glass()
}

/// Says what menu Start has open now (`None`: none). Called while Start draws, so the work is done once the frame is over.
pub(super) fn sync(menu: Option<Menu>, start: WeakEntity<StartView>, start_hwnd: isize, scale: f32, dark: bool, cx: &mut App) {
    if cx.try_global::<Host>().is_none_or(|h| h.now.is_none()) && menu.is_none() {
        return;
    }
    if cx.try_global::<Host>().is_some_and(|h| h.now == menu) {
        return;
    }
    cx.default_global::<Host>().now = menu.clone();
    // (from the message loop, as the dock's other pop-ups are made and shown)
    cx.spawn(async move |cx| {
        let Some(menu) = menu else {
            return cx.update(put_away);
        };
        let shown = cx.update(|cx| {
            // (another one, or none, is wanted by now: that call shows it)
            if cx.try_global::<Host>().and_then(|h| h.now.as_ref()) != Some(&menu) {
                return None;
            }
            let made = ensure(menu.at.2, scale, cx).or_else(|| {
                FAILED.set(true);
                cx.global_mut::<Host>().now = None;
                let _ = start.update(cx, |_, cx| cx.notify());
                None
            })?;
            let origin = rf_win::dock::panel::client_origin(start_hwnd)?;
            let _ = made.0.update(cx, |v, _, cx| v.set(menu.clone(), start.clone(), dark, cx));
            Some((made, menu.rect(origin, scale)))
        });
        let Some(((handle, hwnd), rect)) = shown else { return };
        rf_win::window::set_dark_mode(hwnd, dark);
        geo::show_at(hwnd, rect);
        cx.update(|cx| {
            if cx.try_global::<Host>().is_none_or(|h| h.now.is_none()) {
                return put_away(cx);
            }
            let _ = handle.update(cx, |v, _, cx| v.on_shown(cx));
        });
    })
    .detach();
}

/// Takes the menu off the screen, if one is there.
pub(super) fn put_away(cx: &mut App) {
    let Some(h) = cx.try_global::<Host>() else { return };
    let Some((handle, hwnd)) = h.made.as_ref().map(|m| (m.handle, m.hwnd)) else { return };
    cx.global_mut::<Host>().now = None;
    geo::hide(hwnd);
    let _ = handle.update(cx, |v, _, cx| v.on_hidden(cx));
}

/// The toolkit's id of the window, when it has been made.
pub fn window_ids(cx: &App) -> Vec<WindowId> {
    cx.try_global::<Host>().and_then(|h| h.made.as_ref().map(|m| m.handle.window_id())).into_iter().collect()
}

/// The dock ends: the window goes with it.
pub fn shutdown(cx: &mut App) {
    if !cx.has_global::<Host>() {
        return;
    }
    if let Some(m) = cx.remove_global::<Host>().made {
        let _ = m.handle.update(cx, |v, window, cx| {
            v.on_hidden(cx);
            window.remove_window();
        });
    }
}

fn ensure(width: f32, scale: f32, cx: &mut App) -> Option<(WindowHandle<MenuView>, isize)> {
    if let Some(m) = cx.global::<Host>().made.as_ref() {
        return Some((m.handle, m.hwnd));
    }
    let (_, _, glass) = popup_win::anchor_basis(cx)?;
    let display = cx.primary_display().map(|d| d.id());
    let handle = popup_win::open_hidden((width, Menu::height(4)), display, glass, scale, put_away, |_, _| MenuView::default(), cx)?;
    let hwnd = handle
        .update(cx, |v, window, _| {
            v.hwnd = crate::look::window::hwnd_of(window);
            v.hwnd
        })
        .ok()
        .filter(|h| *h != 0)?;
    // (never activated and without a frame, as the hover preview's)
    if let Err(e) = island::make_popup(hwnd) {
        log::warn!("dock: the Start menu's window could not be styled: {e:#}");
    }
    cx.global_mut::<Host>().made = Some(Made { handle, hwnd });
    Some((handle, hwnd))
}

#[derive(Default)]
struct MenuView {
    hwnd: isize,
    popup: Option<PopupGlass>,
    _watch: Option<Task<()>>,
    menu: Option<Menu>,
    start: Option<WeakEntity<StartView>>,
    dark: bool,
}

impl MenuView {
    fn set(&mut self, menu: Menu, start: WeakEntity<StartView>, dark: bool, cx: &mut Context<Self>) {
        (self.menu, self.start, self.dark) = (Some(menu), Some(start), dark);
        cx.notify();
    }

    fn on_shown(&mut self, cx: &mut Context<Self>) {
        if self.popup.is_none() && self.menu.is_some() {
            self.popup = Some(PopupGlass::start_dock_panel(self.hwnd, self.dark));
            self._watch = Some(glass_watch::watch(cx, |this: &mut Self| this.popup.as_mut()));
        }
        cx.notify();
    }

    fn on_hidden(&mut self, cx: &mut Context<Self>) {
        (self.menu, self.start, self.popup, self._watch) = (None, None, None, None);
        cx.notify();
    }
}

impl Render for MenuView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(menu) = self.menu.clone() else { return div().size_full().into_any_element() };
        // (Start's own palette, so the two never show different text colours side by side)
        let pal = super::panel::palette(cx);
        let fill = glass_watch::dock_panel_fill(pal.mix < 0.5, self.popup.as_ref().is_none_or(|g| g.fallback()));
        let (hover, pressed, text) = (pal.hover_fill().hsla(), pal.pressed_fill().hsla(), pal.text().hsla());
        let mut col = v_flex().size_full().p(px(PAD)).bg(fill).text_color(text);
        if let Some(font) = super::host::dock_font(cx) {
            col = col.font_family(font);
        }
        for (i, (icon, label)) in menu.rows.iter().copied().enumerate() {
            let hot = i == menu.hot;
            col = col.child(
                rf_ui::a11y::menu_item(h_flex().id(("start-menu-row", i)), label, true, None, None, hot)
                    .h(px(ROW))
                    .flex_shrink_0()
                    .px(px(10.))
                    .gap_3()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .text_sm()
                    .when(hot, |d| d.bg(pressed))
                    .when(!hot, |d| d.hover(move |s| s.bg(hover)))
                    .child(Icon::new(icon).size(icon::MD).text_color(text))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let Some(start) = this.start.clone() else { return };
                        cx.defer(move |cx| {
                            let _ = start.update(cx, |start, cx| start.menu_row(i, cx));
                        });
                    })),
            );
        }
        col.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // (not all of it: gpui has a `test` of its own)
    use super::{L, Menu, Rect};

    #[test]
    fn a_menu_stands_where_start_wanted_it_at_any_scale() {
        let menu = Menu { rows: vec![(L::Pin, "a"), (L::Info, "b")], hot: 0, at: (100.0, 40.0, 220.0) };
        assert_eq!(menu.rect((1000, 500), 1.0), Rect::from_xywh(1100, 540, 220, 80));
        // (a second screen left of the first, at 150 %)
        assert_eq!(menu.rect((-2560, 0), 1.5), Rect::from_xywh(-2410, 60, 330, 120));
    }
}
