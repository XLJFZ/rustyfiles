//! The mouse and the keyboard of the desktop view. The decisions are the pure modules' (`select`, `typeahead`, `drop`); this file
//! feeds them events and carries out what they decide.
//!
//! KEYS. The view has the file list's key context, so the file list's own actions arrive here (the arrows, Home / End, Enter, F2,
//! Delete, Ctrl+A / C / X / V / Z / Y, Shift+F10 and the menu key, F5, Alt+Enter, Escape), and so do the user's own bindings from
//! `settings.toml`. Shift+Left / Right are the desktop's own (`super::ExtendLeft`).
//!
//! DRAGS. A press on an icon followed by a movement of a few pixels drags the selected icons. Inside the window that is our own
//! gesture (the icons follow the pointer, the cell they would land in is outlined, a folder, program or the Recycle Bin under the
//! pointer lights up). When the pointer leaves the window with files in the drag, the gesture becomes the system's OLE drag, as in the
//! file list, so that other programs can take the files. The window listens to the mouse itself while a drag or a rubber band is on,
//! because the window holds the mouse from the press and the pointer may be anywhere.

use std::path::PathBuf;

use gpui::*;
use rf_core::desktop::items::{ItemId, Origin};

use super::drag_picture;
use super::drop::{self, Accepts, DropAction, Effect, Over, Where, Why};
use super::menupoint::Via;
use super::policy::Refusal;
use super::select::{Dir, Mods, item_at, rect_of};
use super::view::{Band, BandFade, DesktopView, Drag, Press};
use super::{ExtendEnd, ExtendHome, ExtendLeft, ExtendRight, IconsLarge, IconsMedium, IconsSmall};
use crate::actions::*;

/// How far a press must move before it is a drag (the file list uses the same).
const DRAG_START: f32 = 6.0;

impl DesktopView {
    /// Hooks every action and key of the view up to `root`.
    pub(super) fn bind_actions(&mut self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|this, _: &SelectNext, _, cx| this.key_move(Dir::Down, false, cx)))
            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.key_move(Dir::Up, false, cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| this.key_move(Dir::Left, false, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| this.key_move(Dir::Right, false, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.key_move(Dir::Home, false, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| this.key_move(Dir::End, false, cx)))
            .on_action(cx.listener(|this, _: &ExtendNext, _, cx| this.key_move(Dir::Down, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendPrev, _, cx| this.key_move(Dir::Up, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendLeft, _, cx| this.key_move(Dir::Left, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendRight, _, cx| this.key_move(Dir::Right, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendHome, _, cx| this.key_move(Dir::Home, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendEnd, _, cx| this.key_move(Dir::End, true, cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                if this.renaming.is_none() {
                    this.sel.select_all(&this.placed);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSelection, _, cx| {
                if let Some(c) = this.sel.cursor.clone() {
                    if !this.sel.selected.remove(&c) {
                        this.sel.selected.insert(c);
                    }
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ClearSelection, window, cx| {
                if this.band.is_some() || this.drag.is_some() || this.press.is_some() {
                    this.cancel_pointer(cx);
                    return;
                }
                if this.renaming.is_some() {
                    this.cancel_rename(window, cx);
                } else if crate::cut_marks::cancel() {
                    // Esc cancels a pending cut before it clears the selection (issue 1927), as in the file list
                    cx.notify();
                } else {
                    this.sel.clear();
                    this.notice = None;
                    this.menu_at.clear();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSelected, window, cx| {
                if this.renaming.is_some() {
                    this.commit_rename(window, cx);
                } else {
                    this.open_selection(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Properties, _, cx| this.properties(cx)))
            .on_action(cx.listener(|this, _: &CopyItems, _, cx| this.copy_selection(rf_win::fileops::Transfer::Copy, cx)))
            .on_action(cx.listener(|this, _: &CutItems, _, cx| this.copy_selection(rf_win::fileops::Transfer::Move, cx)))
            .on_action(cx.listener(|this, _: &PasteItems, window, cx| this.paste(Via::Keyboard, window, cx)))
            .on_action(cx.listener(|this, _: &DeleteItems, window, cx| this.delete_selection(false, window, cx)))
            .on_action(cx.listener(|this, _: &DeletePermanently, window, cx| this.delete_selection(true, window, cx)))
            .on_action(cx.listener(|this, _: &RenameItem, window, cx| this.begin_rename(window, cx)))
            .on_action(cx.listener(|this, _: &NewFolder, _, cx| this.new_item(true, Via::Keyboard, cx)))
            .on_action(cx.listener(|this, _: &NewTextFile, _, cx| this.new_item(false, Via::Keyboard, cx)))
            .on_action(cx.listener(|this, _: &CopyPath, _, cx| this.copy_paths_as_text(cx)))
            .on_action(cx.listener(|this, _: &Undo, _, cx| {
                if this.renaming.is_none() && !this.read_only() {
                    crate::undo::undo(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Redo, _, cx| {
                if this.renaming.is_none() && !this.read_only() {
                    crate::undo::redo(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| this.refresh(cx)))
            .on_action(cx.listener(|this, _: &IconsLarge, _, cx| this.set_icon_size(rf_core::desktop::grid::IconSize::Large, cx)))
            .on_action(cx.listener(|this, _: &IconsMedium, _, cx| this.set_icon_size(rf_core::desktop::grid::IconSize::Medium, cx)))
            .on_action(cx.listener(|this, _: &IconsSmall, _, cx| this.set_icon_size(rf_core::desktop::grid::IconSize::Small, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.step_icon_size(true, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.step_icon_size(false, cx)))
            .on_action(cx.listener(|this, _: &ShowContextMenu, window, cx| {
                // (a menu opened from the keyboard has no pointer position: an older right click's point is not its "here")
                this.menu_at.clear();
                if this.sel.selected.is_empty() {
                    this.show_background_menu(window, cx);
                } else {
                    this.show_item_menu(window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.on_key(ev, window, cx)))
    }

    fn key_move(&mut self, dir: Dir, extend: bool, cx: &mut Context<Self>) {
        if self.renaming.is_some() {
            return;
        }
        self.typing.reset();
        self.sel.move_cursor(dir, extend, &self.placed);
        cx.notify();
    }

    /// Type to select, and Space for the previewer.
    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        // Ctrl+Alt together is AltGr on Windows (Turkish Q: AltGr+Q = @): that is text
        let altgr = m.control && m.alt;
        // Alt+F4 on the desktop asks how to shut down, as on Explorer's desktop (issue 4166)
        if self.renaming.is_none() && !ev.is_held && alt_f4(&ev.keystroke.key, m.alt, m.control, m.shift, m.platform) {
            let explorer = rf_win::desktop::showdesktop::explorer_running();
            match shutdown_route(explorer) {
                ShutdownRoute::WindowsBox => {
                    // (COM, and the call stays in the box until it is answered: a thread of its own)
                    if let Err(e) = std::thread::Builder::new().name("rf-shutdown-box".into()).spawn(|| {
                        if let Err(e) = rf_win::dock::power::windows_shutdown_box() {
                            log::info!("alt+f4: Windows' shut down box did not open: {e}");
                        }
                    }) {
                        log::warn!("alt+f4: the thread did not start: {e}");
                    }
                }
                ShutdownRoute::StartPower => {
                    if !crate::dock::open_power_menu(cx) {
                        log::info!("alt+f4: the Start panel could not open");
                    }
                }
            }
            cx.stop_propagation();
            return;
        }
        if ((m.control || m.alt) && !altgr) || m.platform || self.renaming.is_some() {
            return;
        }
        let now = self.now_ms();
        if ev.keystroke.key == "space" && !m.shift && !self.typing.typing(now) {
            // holding Space repeats the key: one toggle per press
            if !ev.is_held {
                self.preview_toggle(cx);
            }
            cx.stop_propagation();
            return;
        }
        let Some(ch) = ev.keystroke.key_char.as_ref() else { return };
        let names: Vec<(ItemId, String)> = {
            let show_ext = cx.global::<crate::settings::Settings>().show_extensions;
            self.placed.iter().filter_map(|p| self.item(&p.id).map(|it| (p.id.clone(), self.shown_name(it, show_ext)))).collect()
        };
        if let Some(id) = self.typing.key(ch, now, &names, self.sel.cursor.as_ref()) {
            self.sel.only(&id);
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Ctrl + wheel steps through the icon sizes (up = larger).
    pub(super) fn on_wheel(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        if !ev.modifiers.control {
            return;
        }
        // a touchpad sends many small deltas, a wheel one large: a step per 40 pixels of either. What was gathered going the other way,
        // or a while ago, does not count towards this step.
        let d = f32::from(ev.delta.pixel_delta(px(40.)).y);
        let now = self.now_ms();
        if (d > 0.0) != (self.wheel > 0.0) || now.saturating_sub(self.wheel_ms) > 400 {
            self.wheel = 0.0;
        }
        self.wheel_ms = now;
        self.wheel += d;
        if self.wheel.abs() >= 40.0 {
            let up = self.wheel > 0.0;
            self.wheel = 0.0;
            self.step_icon_size(up, cx);
        }
        cx.stop_propagation();
    }

    // ---------- mouse: press, band, drag ----------

    pub(super) fn cancel_pointer(&mut self, cx: &mut Context<Self>) {
        if self.press.take().is_some() | self.band.take().is_some() | self.drag.take().is_some() | self.ext_hover.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn on_tile_down(&mut self, id: &ItemId, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        // (what the slow second click needs to know, read before this press changes it)
        let on_label = std::mem::take(&mut self.label_hit);
        let slow = SlowClick {
            plain: !ev.modifiers.control && !ev.modifiers.shift && !ev.modifiers.alt,
            clicks: ev.click_count,
            was_only: self.sel.selected.len() == 1 && self.sel.is_selected(id),
            on_label,
            had_focus: self.focus.is_focused(window),
            was_renaming: self.renaming.is_some(),
        };
        self.slow_click = None;
        // an open menu closes on this press at once (a Discord report, 2026-12-10: it sometimes needed a second click): the desktop is
        // never activated by a click, so the menu's own close on losing activation does not run, and its watch of the buttons, a look
        // every 120 ms, misses a short click
        if crate::fluent_menu::is_open(cx) {
            crate::fluent_menu::close(window, cx);
        }
        self.notice = None;
        self.menu_at.clear();
        self.typing.reset();
        self.band = None;
        self.band_fade = None;
        self.drag = None;
        self.press = None;
        if self.renaming.is_some() {
            self.commit_rename(window, cx);
        }
        window.focus(&self.focus, cx);
        let mods = Mods { ctrl: ev.modifiers.control, shift: ev.modifiers.shift };
        // Settings, "Open items with a single click": the desktop follows it as the file list does (issue 5013)
        let single = opens_on_single_click(cx.global::<crate::settings::Settings>().single_click, self.item(id).is_some_and(|it| it.is_dir));
        if !mods.ctrl && !mods.shift && ev.click_count >= 2 {
            self.sel.only(id);
            // with the single-click setting the first release has opened it already: a double click out of habit must not
            // start a program twice, as in the file list
            if !single {
                self.open_item(id, cx);
            }
            cx.notify();
            return;
        }
        self.sel.press(id, mods, &self.placed);
        // open on release, so the press can still become a drag, as in the file list
        let open_on_release = slow.plain && single && ev.click_count == 1;
        self.press = Some(Press { id: id.clone(), at: ev.position, open_on_release });
        if !single && slow.arms() {
            self.arm_slow_click(id.clone(), window, cx);
        }
        cx.notify();
    }

    /// Renames `id` once the double-click time has passed, unless a second click, a drag or another press came first (Explorer's
    /// slow second click on a selected icon's name; the file list does the same, `FolderView::arm_slow_click`).
    fn arm_slow_click(&mut self, id: ItemId, window: &mut Window, cx: &mut Context<Self>) {
        self.slow_serial += 1;
        let serial = self.slow_serial;
        self.slow_click = Some((id.clone(), serial));
        #[cfg(windows)]
        let wait = std::time::Duration::from_millis(unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } as u64);
        #[cfg(not(windows))]
        let wait = std::time::Duration::from_millis(500);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update_in(cx, |v, window, cx| {
                if v.slow_click.as_ref() != Some(&(id.clone(), serial)) {
                    return;
                }
                v.slow_click = None;
                // still just this item, the button let go, nothing dragged and no rename open
                let still = v.sel.selected.len() == 1 && v.sel.is_selected(&id) && v.press.is_none() && v.drag.is_none() && v.renaming.is_none();
                if !still {
                    return;
                }
                // The press did not bring the desktop to the front (see `on_pointer_up`), and the rename box needs the keyboard: it
                // does now, as a completed click on the background does.
                if let Some(hwnd) = v.cover.filter(|h| *h != 0)
                    && !rf_win::window::is_foreground(hwnd)
                {
                    rf_win::desktop::cover::activate(hwnd);
                }
                v.begin_rename_of(&id, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn on_tile_right(&mut self, id: &ItemId, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.slow_click = None;
        self.label_hit = false;
        self.press = None;
        self.band = None;
        self.band_fade = None;
        self.drag = None;
        window.focus(&self.focus, cx);
        if self.renaming.is_some() {
            self.commit_rename(window, cx);
        }
        if self.sel.is_selected(id) {
            self.sel.cursor = Some(id.clone());
        } else {
            self.sel.only(id);
        }
        self.show_item_menu(window, cx);
        cx.notify();
    }

    pub(super) fn on_background_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // an open menu closes on this press at once (a Discord report, 2026-12-10: it sometimes needed a second click): the desktop is
        // never activated by a click, so the menu's own close on losing activation does not run, and its watch of the buttons, a look
        // every 120 ms, misses a short click
        let dismissed_ui = crate::fluent_menu::is_open(cx) || self.renaming.is_some();
        if crate::fluent_menu::is_open(cx) {
            crate::fluent_menu::close(window, cx);
        }
        window.focus(&self.focus, cx);
        self.notice = None;
        self.menu_at.clear();
        self.typing.reset();
        self.press = None;
        self.drag = None;
        self.slow_click = None;
        if self.renaming.is_some() {
            self.commit_rename(window, cx);
        }
        let additive = ev.modifiers.control || ev.modifiers.shift;
        // Only treat clearing a selection as consuming the click when the desktop itself was already in the foreground;
        // if another app was active, clicking exposed wallpaper should still reveal the desktop right away.
        let desktop_was_foreground = self.cover.filter(|h| *h != 0).is_some_and(rf_win::window::is_foreground);
        let cleared_selection = desktop_was_foreground && !additive && !self.sel.selected.is_empty();
        if !additive {
            self.sel.clear();
        }
        self.band_fade = None;
        let pt = self.map.to_canvas(f32::from(ev.position.x), f32::from(ev.position.y));
        let can_toggle_desktop = !dismissed_ui && !cleared_selection && !additive && ev.click_count == 1;
        self.band = Some(Band { start: pt, cur: pt, base: self.sel.selected.clone(), additive, can_toggle_desktop, moved: false });
        cx.notify();
    }

    pub(super) fn on_background_right(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The press did not activate the cover (see activation.rs). There is no marquee or drag to wait for with this button: as in
        // Explorer the desktop comes forward with its menu, so the menu and what it starts (Paste, New) act here and not in the
        // program that had the keyboard.
        if let Some(hwnd) = self.cover.filter(|h| *h != 0)
            && !rf_win::window::is_foreground(hwnd)
        {
            rf_win::desktop::cover::activate(hwnd);
        }
        window.focus(&self.focus, cx);
        self.press = None;
        self.band = None;
        self.band_fade = None;
        self.drag = None;
        if self.renaming.is_some() {
            self.commit_rename(window, cx);
        }
        if !window.modifiers().control {
            self.sel.clear();
        }
        // "New" and "Paste" from this menu mean "here"
        let m = window.mouse_position();
        self.menu_at.set(self.map.to_canvas(f32::from(m.x), f32::from(m.y)), std::time::Instant::now());
        self.show_background_menu(window, cx);
        cx.notify();
    }

    /// The window-level mouse move: the rubber band grows, a press becomes a drag, a drag follows the pointer.
    pub(super) fn on_pointer_move(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let pt = self.map.to_canvas(f32::from(ev.position.x), f32::from(ev.position.y));
        let left = ev.pressed_button == Some(MouseButton::Left);
        if !left {
            self.cancel_pointer(cx);
            return;
        }
        if let Some(b) = &mut self.band {
            if !b.move_to(pt) {
                return;
            }
            self.apply_band();
            cx.notify();
            return;
        }
        if let Some(press) = &self.press {
            let d = ev.position - press.at;
            if self.drag.is_none() && d.x.abs() + d.y.abs() > px(DRAG_START) {
                self.begin_drag(window, cx);
            }
        }
        // a drag of icons that can only be moved on the layout (system icons, the Public Desktop's) never turns into the system's file
        // drag: it stays here, and where the button comes up decides the monitor (see `finish_drag`)
        let layout_only = self.drag.as_ref().is_some_and(|d| self.layout_only(&d.ids));
        let Some(d) = &mut self.drag else { return };
        let vp = window.viewport_size();
        let outside = ev.position.x < px(0.) || ev.position.y < px(0.) || ev.position.x > vp.width || ev.position.y > vp.height;
        // a window over the desktop (a folder, a program, the dock) is not the desktop either: the desktop fills the screen, so the
        // pointer never left it there, and the drop only moved the icon (a Reddit report, 2026-11-18)
        let over_other = !outside && d.files && !layout_only && rf_win::window::other_window_at_cursor(crate::look::window::hwnd_of(window));
        if (outside || over_other) && d.files && !layout_only {
            self.leave_window_with_the_drag(window, cx);
            return;
        }
        d.cur = pt;
        let ids = d.ids.clone();
        let over = self.over_at(pt, &ids);
        if let Some(d) = &mut self.drag {
            d.over = over;
        }
        cx.notify();
    }

    fn apply_band(&mut self) {
        let Some(b) = &self.band else { return };
        self.sel.rubber_band(&b.base, rect_of(b.start, b.cur), &self.placed, b.additive);
    }

    fn begin_drag(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.slow_click = None;
        let Some(press) = self.press.take() else { return };
        let ids = self.sel.drag_ids(&press.id, &self.placed);
        if ids.is_empty() {
            return;
        }
        let files = ids.iter().all(|i| self.item(i).is_some_and(|it| !it.is_virtual()));
        let start = self.map.to_canvas(f32::from(press.at.x), f32::from(press.at.y));
        self.sel.drag_began();
        self.drag_icons.clear();
        self.drag = Some(Drag { ids, grabbed: press.id, start, cur: start, over: None, files });
        cx.notify();
    }

    /// Hands off an active internal file drag to Windows OLE drag if the mouse button is still held
    /// and the dragged items can leave the desktop. Returns true when a handoff occurred.
    pub(crate) fn handoff_drag_to_ole(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.drag.as_ref() else { return false };
        let layout_only = self.layout_only(&d.ids);
        let paths = self.paths_of(&d.ids);
        let under_public = self.under_public(&paths);
        let button_held = rf_win::dnd::held_drag_button().is_some();
        if !should_handoff_drag(d.files && !paths.is_empty(), layout_only, self.read_only(), under_public, button_held) {
            return false;
        }
        self.leave_window_with_the_drag(window, cx);
        true
    }

    /// When the desktop window loses activation (for example on Alt+Tab), promote an active file
    /// drag to Windows OLE drag while the mouse button is still held instead of cancelling it.
    pub(super) fn on_window_deactivated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.handoff_drag_to_ole(window, cx) {
            return;
        }
        self.cancel_pointer(cx);
    }

    /// The pointer left the window with files in the drag: the system's drag takes over (as in the file list), so that other programs
    /// can receive them. Not in the read-only preview: a drag out can MOVE files.
    fn leave_window_with_the_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        if self.read_only() {
            self.say(crate::t!("Dosyalar salt okunur önizlemeden sürüklenip çıkarılamaz"), cx);
            return;
        }
        let paths = self.paths_of(&crate::ops::from_grabbed(d.ids, Some(&d.grabbed)));
        if paths.is_empty() {
            return;
        }
        // a drag out can MOVE files, and nothing is moved out of the Public Desktop from here
        if self.under_public(&paths) {
            self.refuse(Refusal::NotYours, cx);
            return;
        }
        let _ = window;
        let icons = std::mem::take(&mut self.drag_icons);
        let start = d.start;
        let ui_thread = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
        unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        }
        rf_win::sta::run_drag(move |owner| {
            let pieces: Vec<drag_picture::Piece> = icons
                .iter()
                .filter_map(|shown| {
                    let size = shown.image.size(0);
                    let size = (size.width.0 as u32, size.height.0 as u32);
                    Some(drag_picture::Piece { data: shown.image.as_bytes(0)?, size, at: shown.at, side: shown.side, name: shown.name.draw() })
                })
                .collect();
            let picture = drag_picture::compose(&pieces, start);
            if let Err(e) = rf_win::dnd::drag_out_with_picture(owner, ui_thread, &paths, picture) {
                log::warn!("desktop drag out: {e:#}");
            }
        });
        cx.notify();
    }

    pub(super) fn on_pointer_up(&mut self, _ev: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = self.band.take() {
            // the band fades out where it was let go, as KDE Plasma's does, unless animations are off: then it is gone at once
            let r = rect_of(b.start, b.cur);
            let is_click = !b.moved && r.width() < 3 && r.height() < 3;
            if crate::settings::animations() && crate::settings::selection_fade_ms(cx.global::<crate::settings::Settings>()) > 0 && (r.width() >= 3 || r.height() >= 3) {
                self.band_fade = Some(BandFade { rect: r, started: std::time::Instant::now() });
            }
            self.drag = None;
            self.press = None;
            if is_click && b.can_toggle_desktop && self.cover.is_some() && cx.global::<crate::settings::Settings>().desktop_click_show_desktop {
                crate::shell::keylayer::toggle_show_desktop();
                cx.notify();
                return;
            }
            // The press deliberately did not activate the cover (see activation.rs), so a marquee or drag does not take the keyboard
            // from the program being typed in. A completed background click does: Explorer focuses its desktop on click, and Ctrl+A,
            // Delete and F2 need that focus. Activate on release, after the gesture, not on the press.
            if let Some(hwnd) = self.cover.filter(|h| *h != 0)
                && !rf_win::window::is_foreground(hwnd)
            {
                rf_win::desktop::cover::activate(hwnd);
            }
            cx.notify();
            return;
        }
        if let Some(d) = self.drag.take() {
            self.press = None;
            self.finish_drag(d, window, cx);
            cx.notify();
            return;
        }
        if let Some(press) = self.press.take() {
            self.sel.release();
            if press.open_on_release {
                self.sel.only(&press.id);
                self.open_item(&press.id, cx);
            }
            cx.notify();
        }
    }

    /// The item under a canvas point, topmost first (not one of `exclude`).
    pub(super) fn over_at(&self, pt: (i32, i32), exclude: &[ItemId]) -> Option<Over> {
        let id = item_at(&self.placed, pt, self.expanded.as_ref(), exclude)?;
        let it = self.item(id)?;
        Some(Over { id: id.clone(), accepts: self.accepts_of_item(it) })
    }

    /// Whether these icons can only be moved on the layout, never handed to another program: a system icon has no file, and nothing is
    /// moved or copied out of the Public Desktop from here. Only in cover mode with more than one monitor, where the other monitors are
    /// other windows of this very desktop and a drag that leaves the window is a move to that monitor.
    fn layout_only(&self, ids: &[ItemId]) -> bool {
        if self.cover.is_none() || self.backend.as_ref().is_none_or(|b| b.specs.len() < 2) {
            return false;
        }
        ids.iter().any(|i| self.item(i).is_some_and(|it| it.is_virtual() || it.origin == Origin::Public))
    }

    /// The icons of `d` put down on monitor `to`: only the layout changes.
    fn move_icons_across(&mut self, d: &Drag, to: usize, cx: &mut Context<Self>) {
        let Some(b) = self.backend.clone() else { return };
        if self.store.get().auto_arrange {
            return self.say(crate::t!("Otomatik düzenleme açıkken simgeler taşınamaz"), cx);
        }
        let delta = (d.cur.0 - d.start.0, d.cur.1 - d.start.1);
        let items: Vec<(ItemId, (i32, i32))> = d.ids.iter().filter_map(|i| self.cell_rect_of(i).map(|r| (i.clone(), (r.left, r.top)))).collect();
        self.touch_layout();
        let moved = rf_core::desktop::arrival::move_across(&mut self.store.edit(), &b.specs, &mut self.resolved, &items, b.canvas, delta, to);
        if !moved.is_empty() {
            self.rebuild_placed();
            self.sel.retain_existing(&self.placed);
            self.schedule_save(cx);
            // the other monitor's window draws the icons now
            self.refresh_peers(cx);
        }
        cx.notify();
    }

    fn finish_drag(&mut self, d: Drag, window: &mut Window, cx: &mut Context<Self>) {
        let inside = self.map.contains(d.cur);
        // let go on another monitor: the icons that cannot leave as files are moved there
        if !inside
            && self.layout_only(&d.ids)
            && let Some((to, _)) = self.backend.as_ref().and_then(|b| rf_core::desktop::arrival::monitor_under(&b.specs, b.canvas, d.cur))
        {
            return self.move_icons_across(&d, to, cx);
        }
        let cell = if inside { self.grid.as_ref().and_then(|g| g.snap(d.cur.0, d.cur.1, true)).map(|(c, _, _)| c) } else { None };
        let over = d.over.clone().or_else(|| self.over_at(d.cur, &d.ids));
        let at = Where { over: over.as_ref(), cell };
        match drop::decide_icons(&d.ids, &at, d.files, self.read_only()) {
            DropAction::MoveIcons { .. } => {
                // Alt or Ctrl+Shift: shortcuts to the items where they were let go, the icons stay (issue 862)
                let paths = if d.files { self.paths_of(&d.ids) } else { Vec::new() };
                if self.links_on_desktop(paths, d.cur, cx) {
                    return;
                }
                let delta = (d.cur.0 - d.start.0, d.cur.1 - d.start.1);
                self.move_icons(&d.ids, delta, cx);
            }
            DropAction::HandTo { target, accepts } => {
                let sources = self.paths_of(&d.ids);
                self.hand_to(&target, accepts, sources, window, cx);
            }
            DropAction::Reject(why) => self.reject(why, cx),
            DropAction::TakeIn => {}
        }
    }

    pub(super) fn reject(&mut self, why: Why, cx: &mut Context<Self>) {
        if why == Why::ReadOnly {
            self.refuse(Refusal::ReadOnly, cx);
        }
        cx.notify();
    }

    // ---------- files dropped in from other programs ----------

    pub(super) fn on_external_move(&mut self, ev: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let pt = self.map.to_canvas(f32::from(ev.event.position.x), f32::from(ev.event.position.y));
        self.ext_hover = Some(pt);
        if let Some(dir) = self.backend.as_ref().and_then(|b| b.target_dir()) {
            let paths: Vec<PathBuf> = ev.drag(cx).paths().to_vec();
            // the pointer shows what the drop would do with what is under it, by the same decision the drop makes
            let (action, _, _) = self.plan_external(&paths, None, pt);
            let take_in = rf_win::dnd::default_transfer(&paths, &dir, false, false);
            let into_folder = match &action {
                DropAction::HandTo { target, accepts: Accepts::Folder } => self.drop_target_folder(target, &paths, false, false).and_then(|(_, verdict)| verdict.ok()),
                _ => None,
            };
            gpui_platform_windows::dnd_hint::set(match drop::effect_of(&action, take_in, into_folder) {
                Effect::Refused => gpui_platform_windows::dnd_hint::NONE,
                Effect::Copy => gpui_platform_windows::dnd_hint::COPY,
                Effect::Move => gpui_platform_windows::dnd_hint::MOVE,
            });
        }
        cx.notify();
    }

    pub(super) fn on_external_drop_background(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let pt = self.ext_hover.take().unwrap_or_else(|| {
            let m = window.mouse_position();
            self.map.to_canvas(f32::from(m.x), f32::from(m.y))
        });
        self.drop_external(paths.paths().to_vec(), None, pt, window, cx);
    }

    pub(super) fn on_external_drop_on_tile(&mut self, id: &ItemId, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let pt = self.ext_hover.take().unwrap_or_else(|| {
            let m = window.mouse_position();
            self.map.to_canvas(f32::from(m.x), f32::from(m.y))
        });
        let over = self.item(id).map(|it| Over { id: id.clone(), accepts: self.accepts_of_item(it) });
        self.drop_external(paths.paths().to_vec(), over, pt, window, cx);
    }

    /// The desktop's own items among `paths` (a path directly inside the Desktop folder or the Public one), if ALL of them are.
    fn own_items(&self, paths: &[PathBuf]) -> Option<Vec<ItemId>> {
        let b = self.backend.as_ref()?;
        let same = |a: &std::path::Path, d: &Option<PathBuf>| d.as_deref().is_some_and(|d| a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(d.to_string_lossy().trim_end_matches('\\')));
        let (user, public) = (b.dir_of(Origin::User), b.dir_of(Origin::Public));
        let mut out = Vec::new();
        for p in paths {
            let (parent, name) = (p.parent()?, p.file_name()?.to_string_lossy().into_owned());
            let id = if same(parent, &user) {
                ItemId::user(&name)
            } else if same(parent, &public) {
                ItemId::public(&name)
            } else {
                return None;
            };
            self.by_id.contains_key(&id).then_some(())?;
            out.push(id);
        }
        (!out.is_empty()).then_some(out)
    }

    /// What dropping `paths` at the canvas point `pt` does (`over`: the item the drop landed on, when GPUI told which; else the item
    /// under the point), and which of the desktop's own items they are. Used by the pointer while dragging and by the drop itself.
    fn plan_external(&self, paths: &[PathBuf], over: Option<Over>, pt: (i32, i32)) -> (DropAction, Vec<ItemId>, bool) {
        let own = self.own_items(paths);
        let ids = own.clone().unwrap_or_default();
        let over = over.or_else(|| self.over_at(pt, &[]));
        let cell = if self.map.contains(pt) { self.grid.as_ref().and_then(|g| g.snap(pt.0, pt.1, true)).map(|(c, _, _)| c) } else { None };
        let at = Where { over: over.as_ref(), cell };
        (drop::decide_external(own.is_some(), &ids, &at, self.read_only()), ids, own.is_some())
    }

    fn drop_external(&mut self, paths: Vec<PathBuf>, over: Option<Over>, pt: (i32, i32), window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let (action, ids, _) = self.plan_external(&paths, over.clone(), pt);
        // let go with the right button: asked first, as in a folder window and in Explorer (issue 6396)
        let takes = matches!(action, DropAction::TakeIn | DropAction::HandTo { accepts: Accepts::Folder, .. });
        if takes && self.asked_keys.is_none() && gpui_platform_windows::dnd_hint::right_button() {
            return self.ask_drop(paths, over, pt, window, cx);
        }
        match action {
            DropAction::MoveIcons { .. } => {
                // Alt or Ctrl+Shift: shortcuts to them where they were let go, the icons stay (issue 862)
                if self.links_on_desktop(paths, pt, cx) {
                    return cx.notify();
                }
                // the item that was grabbed is not known to the drop: the first one stands for the others, which keep their distance
                let first = ids.first().cloned();
                if let Some((_, r)) = first.as_ref().and_then(|f| self.cell_rect_on(f)) {
                    let centre = (r.left + r.width() / 2, r.top + r.height() / 2);
                    let delta = (pt.0 - centre.0, pt.1 - centre.1);
                    self.move_icons(&ids, delta, cx);
                }
            }
            DropAction::HandTo { target, accepts } => self.hand_to(&target, accepts, paths, window, cx),
            DropAction::TakeIn => self.take_in(paths, pt, window, cx),
            DropAction::Reject(why) => self.reject(why, cx),
        }
        cx.notify();
    }

    /// The menu of a right-button drop (Copy here, Move here, Create shortcuts here, Cancel), where the items were let go. A choice
    /// carries the drop out as the keys for it would.
    fn ask_drop(&mut self, paths: Vec<PathBuf>, over: Option<Over>, pt: (i32, i32), window: &mut Window, cx: &mut Context<Self>) {
        use crate::fluent_menu::{self, Item, Menu, MenuIcon};
        use gpui_platform_windows::dnd_hint;
        use rf_ui::IconName as L;
        let me = cx.entity().downgrade();
        let row = |label: &'static str, icon: L, keys: (bool, bool, bool)| {
            let (me, paths, over) = (me.clone(), paths.clone(), over.clone());
            Item::action(label, MenuIcon::Lucide(icon), move |window, cx| {
                let _ = me.update(cx, |v, cx| {
                    v.asked_keys = Some(keys);
                    v.drop_external(paths.clone(), over.clone(), pt, window, cx);
                    v.asked_keys = None;
                });
            })
        };
        // (what the source allows is known only while the drop is handled)
        let allowed = dnd_hint::allowed();
        let mut items = vec![row(crate::t!("Buraya kopyala"), L::Copy, (true, false, false))];
        if allowed & dnd_hint::MOVE != 0 {
            items.push(row(crate::t!("Buraya taşı"), L::Scissors, (false, true, false)));
        }
        if allowed & dnd_hint::LINK != 0 {
            items.push(row(crate::t!("Kısayolları burada oluştur"), L::Link, (false, false, true)));
        }
        items.push(Item::Separator);
        items.push(Item::action(crate::t!("İptal"), MenuIcon::Lucide(L::X), |_, _| {}));
        let (x, y) = self.map.to_window(pt.0, pt.1);
        let at = point(px(x), px(y));
        // A drag of our own may still be ending on its thread, and a menu opened before that is closed by it (issue 2714).
        cx.spawn_in(window, async move |_, cx| {
            let began = std::time::Instant::now();
            while rf_win::dnd::our_drag_running() && began.elapsed() < std::time::Duration::from_secs(5) {
                cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
            }
            cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
            let _ = cx.update(|window, cx| {
                fluent_menu::show_on_desktop(Menu { quick: Vec::new(), items }, at, window, cx);
            });
        })
        .detach();
    }
}

/// What a press on an icon knew when it came, for Explorer's slow second click.
#[derive(Clone, Copy, Debug)]
struct SlowClick {
    /// No Ctrl, Shift or Alt.
    plain: bool,
    clicks: usize,
    /// The item was the only one selected before this press.
    was_only: bool,
    /// The press fell on the name, not on the picture.
    on_label: bool,
    /// The desktop had the keyboard focus before this press (a click that only brings the focus back renames nothing).
    had_focus: bool,
    was_renaming: bool,
}

impl SlowClick {
    /// Whether this press may rename once the double-click time passes. Pure.
    fn arms(self) -> bool {
        self.plain && self.clicks == 1 && self.was_only && self.on_label && self.had_focus && !self.was_renaming
    }
}

/// Whether an active internal desktop drag should be handed off to Windows OLE drag instead of
/// cancelled when switching away from the desktop (for example on Alt+Tab). Pure.
pub(super) fn should_handoff_drag(has_file_drag: bool, layout_only: bool, read_only: bool, under_public: bool, button_held: bool) -> bool {
    has_file_drag && !layout_only && !read_only && !under_public && button_held
}

/// Whether a desktop item opens on one click under the single-click setting (issue 5013): the same choices as the file
/// list's `hand_cursor`, so "Home only" leaves the desktop on double click. Pure.
pub(super) fn opens_on_single_click(pref: crate::settings::ClickPref, is_dir: bool) -> bool {
    match pref {
        crate::settings::ClickPref::Never | crate::settings::ClickPref::Home => false,
        crate::settings::ClickPref::Folders => is_dir,
        crate::settings::ClickPref::Always => true,
    }
}

#[cfg(test)]
mod single_click_tests {
    use super::{opens_on_single_click, should_handoff_drag};
    use crate::settings::ClickPref;

    #[test]
    fn an_active_file_drag_hands_off_to_ole_while_the_mouse_button_is_held() {
        assert!(should_handoff_drag(true, false, false, false, true));
        assert!(!should_handoff_drag(false, false, false, false, true), "no file drag in progress");
        assert!(!should_handoff_drag(true, true, false, false, true), "layout-only items stay on the desktop");
        assert!(!should_handoff_drag(true, false, true, false, true), "read-only preview never starts an OLE drag");
        assert!(!should_handoff_drag(true, false, false, true, true), "Public Desktop items cannot be moved out");
        assert!(!should_handoff_drag(true, false, false, false, false), "mouse button already released");
    }

    #[test]
    fn the_desktop_follows_the_single_click_setting() {
        assert!(opens_on_single_click(ClickPref::Always, false));
        assert!(opens_on_single_click(ClickPref::Always, true));
        assert!(opens_on_single_click(ClickPref::Folders, true), "a folder on the desktop");
        assert!(!opens_on_single_click(ClickPref::Folders, false), "a file still takes two clicks");
        assert!(!opens_on_single_click(ClickPref::Never, true));
        assert!(!opens_on_single_click(ClickPref::Home, true), "Home only leaves the desktop alone");
    }
}

#[cfg(test)]
mod slow_click_tests {
    use super::SlowClick;

    fn press() -> SlowClick {
        SlowClick { plain: true, clicks: 1, was_only: true, on_label: true, had_focus: true, was_renaming: false }
    }

    #[test]
    fn a_click_on_the_name_of_the_only_selected_icon_arms_the_rename() {
        assert!(press().arms());
    }

    #[test]
    fn anything_else_does_not() {
        assert!(!SlowClick { clicks: 2, ..press() }.arms(), "a double click opens");
        assert!(!SlowClick { was_only: false, ..press() }.arms(), "the first click only selects");
        assert!(!SlowClick { on_label: false, ..press() }.arms(), "a click on the picture does not rename, as in Explorer");
        assert!(!SlowClick { plain: false, ..press() }.arms(), "Ctrl or Shift changes the selection");
        assert!(!SlowClick { had_focus: false, ..press() }.arms(), "a click that brings the desktop back only does that");
        assert!(!SlowClick { was_renaming: true, ..press() }.arms(), "a click that ends a rename does not start another");
    }
}

/// Where Alt+F4 on the desktop goes (issue 4166).
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ShutdownRoute {
    /// Explorer is the shell: Windows' own "Shut Down Windows" box, as on Explorer's desktop.
    WindowsBox,
    /// No Explorer: the Start panel's power menu (lock, sleep, sign out, restart, shut down).
    StartPower,
}

pub(super) fn shutdown_route(explorer_running: bool) -> ShutdownRoute {
    if explorer_running { ShutdownRoute::WindowsBox } else { ShutdownRoute::StartPower }
}

/// Whether this key press is plain Alt+F4 (Alt alone: Ctrl+Alt+F4 or Shift+Alt+F4 are other chords, and Win is never part of it).
pub(super) fn alt_f4(key: &str, alt: bool, control: bool, shift: bool, platform: bool) -> bool {
    key == "f4" && alt && !control && !shift && !platform
}

#[cfg(test)]
mod alt_f4_tests {
    use super::{ShutdownRoute, alt_f4, shutdown_route};

    #[test]
    fn only_plain_alt_f4_asks_to_shut_down() {
        assert!(alt_f4("f4", true, false, false, false));
        assert!(!alt_f4("f4", false, false, false, false), "F4 alone is the program's");
        assert!(!alt_f4("f4", true, true, false, false) && !alt_f4("f4", true, false, true, false) && !alt_f4("f4", true, false, false, true));
        assert!(!alt_f4("f3", true, false, false, false));
    }

    #[test]
    fn explorer_shows_windows_box_and_without_it_our_power_menu() {
        assert_eq!(shutdown_route(true), ShutdownRoute::WindowsBox);
        assert_eq!(shutdown_route(false), ShutdownRoute::StartPower);
    }
}
