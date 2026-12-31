//! "These items already exist", asked when a copy or move meets names already at the
//! destination. Two steps, like Windows 11: first three big answers for everything (replace,
//! skip, keep both), one click each; "Choose for each file…" turns the dialog into a list
//! with a choice per item and both versions' size and date. The copy thread waits for it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::SystemTime;

use rf_ui::{Icon, IconName as L, tokens::icon};
use gpui::*;
use rf_ui::{FluentBuilder as _, h_flex, v_flex};
use rf_win::fastcopy::{Conflict, Resolve};

use crate::select_box::{Choice, select_box};
use crate::t;
use crate::theme::{self, Palette};

/// Rows drawn in the list; the rest keep both.
const SHOWN: usize = 200;

pub type Reply = Sender<Option<Vec<Resolve>>>;

pub(crate) fn cloud_folder(c: &Conflict) -> bool {
    (c.src_dir || c.dst_dir) && (rf_core::hyperdrive::is_cloud(&c.src) || rf_core::hyperdrive::is_cloud(&c.dst))
}

pub(crate) fn folder_note() -> &'static str {
    t!("Klasör değiştirilirse içindeki dosyaların üzerine tek tek sorulmadan yazılır.")
}

pub struct ConflictView {
    list: Vec<Conflict>,
    choice: Vec<Resolve>,
    /// The per-item list instead of the three big answers.
    each: bool,
    /// Keyboard highlight among the big answers (0..4).
    hl: usize,
    /// Taken by the first answer (the copy thread waits for exactly one).
    reply: Rc<RefCell<Option<Reply>>>,
    focus: FocusHandle,
    /// The dialog is a window of its own (see [`show_windowed`]).
    windowed: bool,
}

/// The window the question belongs to, the dialog, what had the keyboard before it, and the dialog's own window when it has one.
struct Host(Option<(AnyWindowHandle, Entity<ConflictView>, Option<FocusHandle>, Option<AnyWindowHandle>)>);
impl Global for Host {}

/// The dialog's width with the big answers and with the list.
const BIG_W: f32 = 480.;
const LIST_W: f32 = 640.;
/// How much of the height it has room in the dialog may take.
const MOST_H: f32 = 0.85;

/// Shows the dialog in `window` (or the active window, or any). No window: both are kept. The
/// reply can be answered by something else too (the strip or card of the Status Center):
/// whoever takes it first answers, and the other finds it gone.
pub fn show_shared(list: Vec<Conflict>, reply: Rc<RefCell<Option<Reply>>>, window: Option<AnyWindowHandle>, cx: &mut App) {
    let main_wins = crate::workspace::main_windows(cx);
    let cover_ids = crate::shell::cover::window_ids(cx);
    let can_render = |w: AnyWindowHandle| main_wins.contains(&w) || cover_ids.contains(&w.window_id());
    let cover_win = || cx.windows().into_iter().find(|w| cover_ids.contains(&w.window_id()));
    let target = window
        .filter(|w| can_render(*w))
        .or_else(|| cx.active_window().filter(|w| can_render(*w)))
        .or_else(|| main_wins.into_iter().next())
        .or_else(cover_win)
        .or(window)
        .or_else(|| cx.active_window())
        .or_else(|| cx.windows().first().copied());
    let Some(target) = target else {
        if let Some(r) = reply.borrow_mut().take() {
            let _ = r.send(Some(vec![Resolve::KeepBoth; list.len()]));
        }
        return;
    };
    let r2 = reply.clone();
    let shown = target.update(cx, move |_, window, cx| {
        crate::hover_tip::dismiss(cx);
        // one at a time: an older question still open is answered "cancel"
        if let Some(Some((_, old, _, popup))) = cx.try_global::<Host>().map(|h| h.0.clone()) {
            old.update(cx, |v, _| v.send(None));
            if let Some(popup) = popup {
                let _ = popup.update(cx, |_, w, _| w.remove_window());
            }
        }
        let restore = window.focused(cx);
        let n = list.len();
        let chosen = cx.global::<crate::settings::Settings>().conflict_in_dialog.then(|| crate::transfer_view::primary_answer(cx));
        let hl = first_highlight(chosen, list.iter().any(cloud_folder));
        let view = cx.new(|cx| ConflictView { list, choice: vec![Resolve::KeepBoth; n], each: false, hl, reply: r2, focus: cx.focus_handle(), windowed: false });
        window.focus(&view.read(cx).focus.clone(), cx);
        let hwnd = crate::look::window::hwnd_of(window);
        let cover = rf_win::desktop::cover::is_cover(hwnd);
        if cover {
            rf_win::desktop::cover::activate(hwnd);
        } else {
            window.activate_window();
        }
        // (the desktop's cover window lies below every other window: drawn inside it, the question about a file dragged to the desktop
        // was behind the window the file came from, issue 8421; the other dialogs ask that way too, issue 1026)
        let width = view.read(cx).own_width();
        let popup = if cover || crate::prompt::card_out_of_sight(width, window, cx) { show_windowed(&view, hwnd, window, cx) } else { None };
        cx.set_global(Host(Some((window.window_handle(), view, restore, popup))));
        window.refresh();
    });
    // the window is gone: the copy takes "no reply" as "cancel"
    if shown.is_err() {
        drop(reply.borrow_mut().take());
    }
}

/// The dialog as a window of its own, for a window whose middle is past the screen's edge or behind the taskbar: drawn inside it the
/// answers were out of sight, and the layer under them took every click, the title bar's too, so only Esc helped (as #5575 for the
/// other dialogs), and for the desktop's cover window, which is below all the others: the dialog is always-on-top there. `None`: it could
/// not be opened, and the dialog stays inside `window`.
fn show_windowed(view: &Entity<ConflictView>, owner_hwnd: isize, window: &mut Window, cx: &mut App) -> Option<AnyWindowHandle> {
    let (width, height) = (view.read(cx).own_width(), 400.);
    let dark = Palette::for_window(window).dark;
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(crate::prompt::origin_in_sight(width, height, window, cx), size(px(width), px(height))))),
        display_id: window.display(cx).map(|d| d.id()),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    };
    let root = view.clone();
    let opened = cx.open_window_sync(opts, move |w, cx| {
        let hwnd = theme::style_popup(w, cx, dark, false);
        rf_win::window::set_owner(hwnd, owner_hwnd);
        crate::glass::keep_out_of_capture(hwnd);
        // (Alt+F4 is "cancel": the copy waits for an answer. Not now: Windows is still asking this window whether it may close)
        let me = root.downgrade();
        w.on_window_should_close(cx, move |w, cx| {
            let (me, popup) = (me.clone(), w.window_handle());
            cx.defer(move |cx| {
                let _ = popup.update(cx, |_, w, cx| me.update(cx, |v, cx| v.answer(None, w, cx)));
            });
            false
        });
        w.focus(&root.read(cx).focus.clone(), cx);
        rf_win::window::bring_to_front(hwnd);
        if rf_win::window::is_topmost(owner_hwnd) || rf_win::desktop::cover::is_cover(owner_hwnd) {
            let _ = rf_win::window::set_topmost(hwnd, true);
        }
        root.update(cx, |v, _| v.windowed = true);
        root
    });
    match opened {
        Ok(h) => Some(h.into()),
        Err(e) => {
            log::warn!("conflict window: {e:#}");
            None
        }
    }
}

/// Takes the dialog away without answering, when it is the one showing `reply`'s question
/// (somebody else answered from the strip or a card). A dialog showing another operation's
/// question stays: closing it would answer that one "cancel".
pub fn dismiss_if(reply: &Rc<RefCell<Option<Reply>>>, cx: &mut App) {
    let Some(Some((handle, view, _, _))) = cx.try_global::<Host>().map(|h| h.0.clone()) else { return };
    if !Rc::ptr_eq(&view.read(cx).reply, reply) {
        return;
    }
    if handle.update(cx, |_, window, cx| close(window, cx)).is_err() {
        cx.set_global(Host(None));
    }
}

/// Whether the open dialog is the one that asks the question of `reply`.
pub fn shows(reply: &Rc<RefCell<Option<Reply>>>, cx: &App) -> bool {
    is_open(cx) && cx.try_global::<Host>().and_then(|h| h.0.as_ref()).is_some_and(|(_, view, _, _)| Rc::ptr_eq(&view.read(cx).reply, reply))
}

/// Whether a question's dialog is open in a window that is still there.
pub fn is_open(cx: &App) -> bool {
    let Some(Some((owner, _, _, _))) = cx.try_global::<Host>().map(|h| &h.0) else { return false };
    cx.windows().iter().any(|w| w.window_id() == owner.window_id())
}

/// Brings the open dialog's window forward. `false`: no dialog is open.
pub fn bring_forward(cx: &mut App) -> bool {
    if !is_open(cx) {
        return false;
    }
    let Some((owner, view, _, popup)) = cx.global::<Host>().0.clone() else { return false };
    popup
        .unwrap_or(owner)
        .update(cx, |_, window, cx| {
            window.activate_window();
            window.focus(&view.read(cx).focus.clone(), cx);
        })
        .is_ok()
}

/// What `window` paints over itself for the dialog on show: the dialog, or a veil when the dialog is a window of its own.
pub fn current(window: &Window, cx: &App) -> Option<AnyElement> {
    let (handle, view, _, popup) = cx.try_global::<Host>()?.0.as_ref()?;
    (*handle == window.window_handle()).then(|| match popup {
        Some(popup) => crate::prompt::veil(*popup),
        None => view.clone().into_any_element(),
    })
}

fn close(window: &mut Window, cx: &mut App) {
    let Some(Some((owner, _, restore, popup))) = cx.try_global::<Host>().map(|h| h.0.clone()) else { return };
    cx.set_global(Host(None));
    let here = window.window_handle();
    if let Some(popup) = popup {
        if popup == here {
            window.remove_window();
        } else {
            let _ = popup.update(cx, |_, w, _| w.remove_window());
        }
    }
    let give_back = move |w: &mut Window, cx: &mut App| {
        if let Some(f) = &restore {
            w.focus(f, cx);
        }
        w.refresh();
    };
    if owner == here {
        give_back(window, cx);
    } else {
        let _ = owner.update(cx, |_, w, cx| {
            let hwnd = crate::look::window::hwnd_of(w);
            if rf_win::desktop::cover::is_cover(hwnd) {
                rf_win::desktop::cover::activate(hwnd);
            } else {
                w.activate_window();
            }
            give_back(w, cx)
        });
    }
    // (not now: this window is being updated, and the next question may open in it)
    cx.defer(crate::status_center::ask_waiting);
}

fn ms(t: Option<SystemTime>) -> Option<i64> {
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64)
}

/// The big answers, in order: (answer, icon). `None` = "choose for each".
const BIG: [(Option<Resolve>, L); 4] = [
    (Some(Resolve::Replace), L::Replace),
    (Some(Resolve::Skip), L::SkipForward),
    (Some(Resolve::KeepBoth), L::CopyPlus),
    (None, L::ListChecks),
];

/// The big answer highlighted when the dialog opens, the one Enter gives. With every question asked here (`conflict_in_dialog`) it is
/// the answer `chosen` in Settings, as on the strip and the card; else (`None`) the first one there is, as it always was.
fn first_highlight(chosen: Option<crate::settings::ConflictPrimary>, folder_conflict: bool) -> usize {
    let first = usize::from(folder_conflict);
    let Some(chosen) = chosen else { return first };
    let chosen = crate::transfer_view::offered_primary(chosen, folder_conflict);
    BIG.iter().position(|(r, _)| r.as_ref().is_some_and(|r| crate::transfer_view::is_primary(r, chosen))).unwrap_or(first)
}

impl ConflictView {
    /// The widest this dialog gets, and the width of its own window: only several items have the list.
    fn own_width(&self) -> f32 {
        if self.list.len() == 1 { BIG_W } else { LIST_W }
    }

    fn send(&mut self, answer: Option<Vec<Resolve>>) {
        if let Some(r) = self.reply.borrow_mut().take() {
            let _ = r.send(answer);
        }
    }

    fn answer(&mut self, answer: Option<Vec<Resolve>>, window: &mut Window, cx: &mut Context<Self>) {
        self.send(answer);
        close(window, cx);
    }

    fn all(&mut self, r: Resolve, window: &mut Window, cx: &mut Context<Self>) {
        let v = vec![r; self.list.len()];
        self.answer(Some(v), window, cx);
    }

    /// Replace where the incoming file is newer, skip the rest.
    fn newer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self
            .list
            .iter()
            .map(|c| match (c.src_time, c.dst_time) {
                (Some(a), Some(b)) if a > b && !c.mismatched() && !cloud_folder(c) => Resolve::Replace,
                _ => Resolve::Skip,
            })
            .collect();
        self.answer(Some(v), window, cx);
    }

    fn pick_big(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        match BIG[ix].0.clone() {
            Some(r) => self.all(r, window, cx),
            None => {
                self.each = true;
                cx.notify();
            }
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let first = usize::from(self.list.iter().any(cloud_folder));
        let end = BIG.len() - usize::from(self.list.len() == 1);
        match ev.keystroke.key.as_str() {
            "escape" if self.each => {
                self.each = false;
                cx.notify();
            }
            "escape" => self.answer(None, window, cx),
            "enter" if self.each => {
                let c = self.choice.clone();
                self.answer(Some(c), window, cx);
            }
            "enter" => self.pick_big(self.hl, window, cx),
            "down" if !self.each => {
                self.hl = if self.hl + 1 == end { first } else { self.hl + 1 };
                cx.notify();
            }
            "up" if !self.each => {
                self.hl = if self.hl == first { end - 1 } else { self.hl - 1 };
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Drop for ConflictView {
    /// Closed any other way (the window went away): the copy must not wait forever.
    fn drop(&mut self) {
        self.send(None);
    }
}

fn label(r: &Resolve) -> &'static str {
    match r {
        // (given on the strip only, for one item; it is not one of this list's choices)
        Resolve::KeepBoth | Resolve::As(_) => t!("İkisini de tut"),
        Resolve::Replace => t!("Değiştir"),
        Resolve::Skip => t!("Atla"),
    }
}

/// "23 bayt · 08.11.2026 05:57" (or "Klasör · …").
fn facts(size: u64, is_dir: bool, time: Option<SystemTime>) -> String {
    let mut parts = vec![if is_dir { t!("Klasör").to_string() } else { rf_core::format::size(size) }];
    if let Some(ms) = ms(time) {
        parts.push(rf_core::format::datetime_full(ms));
    }
    parts.join(" · ")
}

fn side(p: &Palette, title: &str, size: u64, is_dir: bool, time: Option<SystemTime>, newer: bool) -> Div {
    h_flex()
        .gap_1()
        .text_xs()
        .text_color(p.text_secondary)
        .child(div().w(px(56.)).flex_shrink_0().child(title.to_string()))
        .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(facts(size, is_dir, time)))
        .when(newer, |d| d.child(div().flex_shrink_0().px_1().rounded(px(3.)).bg(p.hover).text_color(p.accent).child(t!("daha yeni"))))
}

/// What the question is about, for a screen reader: the file and its two versions, or for several files where they go.
fn about(list: &[Conflict], route: &str) -> SharedString {
    let mut lines = vec![route.to_owned()];
    if let [c] = list {
        let (src_newer, dst_newer) = newer_flags(c);
        let version = |title: &str, facts: String, newer: bool| format!("{title}: {facts}{}", if newer { format!(" ({})", t!("daha yeni")) } else { String::new() });
        lines.insert(0, rf_core::history::display_name(&c.src));
        lines.push(version(t!("Gelen"), facts(c.src_size, c.src_dir, c.src_time), src_newer));
        lines.push(version(t!("Hedefte"), facts(c.dst_size, c.dst_dir, c.dst_time), dst_newer));
    }
    if list.iter().any(cloud_folder) {
        lines.push(folder_note().to_owned());
    }
    lines.join("\n").into()
}

fn newer_flags(c: &Conflict) -> (bool, bool) {
    match (c.src_time, c.dst_time) {
        (Some(a), Some(b)) => (a > b, b > a),
        _ => (false, false),
    }
}

impl ConflictView {
    /// The three big answers and "choose for each".
    fn render_big(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let one = self.list.len() == 1;
        let text = |r: Option<Resolve>| -> (&'static str, &'static str) {
            match (r, one) {
                (Some(Resolve::Replace), true) => (t!("Dosyayı değiştir"), t!("Gelen dosya, hedeftekinin yerine geçer")),
                (Some(Resolve::Replace), false) => (t!("Dosyaları değiştir"), t!("Gelenler, hedeftekilerin yerine geçer")),
                (Some(Resolve::Skip), true) => (t!("Bu dosyayı atla"), t!("Hedefteki olduğu gibi kalır")),
                (Some(Resolve::Skip), false) => (t!("Bu dosyaları atla"), t!("Hedeftekiler olduğu gibi kalır")),
                (Some(Resolve::KeepBoth | Resolve::As(_)), true) => (t!("İkisini de tut"), t!("Gelen dosya \"(2)\" gibi yeni bir adla eklenir")),
                (Some(Resolve::KeepBoth | Resolve::As(_)), false) => (t!("İkisini de tut"), t!("Gelenler \"(2)\" gibi yeni adlarla eklenir")),
                (None, _) => (t!("Her dosya için seç…"), t!("Boyutları ve tarihleri karşılaştırarak")),
            }
        };
        let mut col = v_flex().px_4().gap_1();
        for (ix, (r, icon)) in BIG.iter().enumerate() {
            // "choose for each" only makes sense for several
            if r.is_none() && one || ix == 0 && self.list.iter().any(cloud_folder) {
                continue;
            }
            let (title, desc) = text(r.clone());
            let on = ix == self.hl;
            col = col.child(
                rf_ui::a11y::option(h_flex().id(("big", ix)), title, on)
                    .px_3()
                    .py_2p5()
                    .gap_3()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.border } else { gpui::transparent_black() })
                    .when(on, |d| d.bg(p.hover))
                    .hover(|s| s.bg(p.hover))
                    .active(|s| s.bg(p.pressed))
                    .cursor_pointer()
                    .child(div().w(px(3.)).h(px(28.)).rounded_full().when(on, |d| d.bg(p.accent)))
                    .child(Icon::new(*icon).size(icon::XL).text_color(if on { p.accent } else { p.text_secondary }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
                            .child(div().text_xs().text_color(p.text_secondary).child(desc)),
                    )
                    .when(r.is_none(), |d| d.child(Icon::new(L::ChevronRight).size(icon::SM).text_color(p.text_secondary)))
                    .on_hover(cx.listener(move |v, on: &bool, _, cx| {
                        if *on && v.hl != ix {
                            v.hl = ix;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |v, _, window, cx| v.pick_big(ix, window, cx))),
            );
        }
        col
    }

    /// One row per item with its own answer.
    fn render_each(&self, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let me = cx.entity();
        let mut rows = v_flex().id("conflict-list").flex_1().min_h_0().overflow_y_scroll().gap_1().px_4();
        for (i, c) in self.list.iter().take(SHOWN).enumerate() {
            let name = rf_core::history::display_name(&c.src);
            let (src_newer, dst_newer) = newer_flags(c);
            let options: Vec<Resolve> = if c.mismatched() || cloud_folder(c) { vec![Resolve::KeepBoth, Resolve::Skip] } else { vec![Resolve::KeepBoth, Resolve::Replace, Resolve::Skip] };
            let current = self.choice[i].clone();
            let me2 = me.clone();
            rows = rows.child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_3()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.content_bg)
                    .child(Icon::new(if c.src_dir { L::Folder } else { L::File }).size(icon::LG).text_color(p.text_secondary))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().text_sm().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                            .child(side(p, t!("Gelen"), c.src_size, c.src_dir, c.src_time, src_newer))
                            .child(side(p, t!("Hedefte"), c.dst_size, c.dst_dir, c.dst_time, dst_newer)),
                    )
                    .child(div().w(px(170.)).flex_shrink_0().child(select_box(SharedString::from(format!("conflict-{i}")), p, label(&current), move |_| {
                        options
                            .iter()
                            .map(|r| {
                                let me3 = me2.clone();
                                let r = r.clone();
                                Choice::new(label(&r), r == current, move |_, cx| {
                                    me3.update(cx, |v, cx| {
                                        v.choice[i] = r.clone();
                                        cx.notify();
                                    })
                                })
                            })
                            .collect()
                    }))),
            );
        }
        if self.list.len() > SHOWN {
            rows = rows.child(div().px_3().py_2().text_xs().text_color(p.text_secondary).child(format!("+{} · {}", self.list.len() - SHOWN, t!("diğerlerinde ikisi de tutulur"))));
        }
        rows
    }
}

fn button(p: &Palette, id: &'static str, text: &'static str, primary: bool) -> Stateful<Div> {
    rf_ui::a11y::button(div().id(id), text)
        .min_w(px(96.))
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .cursor_pointer()
        .bg(if primary { p.accent } else { p.hover })
        .text_color(if primary { p.accent_text } else { p.text })
        .when(primary, |d| d.border_2().border_color(transparent_black()))
        .when(!primary, |d| d.border_1().border_color(p.border))
        .when(primary, |d| d.hover(|s| p.dialog_primary_hover(s)).active(|s| s.bg(p.dialog_colored_button(p.accent, true))))
        .when(!primary, |d| d.hover(|s| s.bg(p.dialog_button_hover())).active(|s| s.bg(p.dialog_button_pressed())))
        .child(text)
}

impl Render for ConflictView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let n = self.list.len();
        let folders = self.list.iter().any(cloud_folder);
        let place = |c: Option<&Conflict>, dst: bool| {
            if let Some(p) = c.and_then(|c| rf_core::hyperdrive::CloudPath::parse(if dst { &c.dst } else { &c.src })).and_then(|p| p.parent()) {
                return p.name().to_owned();
            }
            c.and_then(|c| if dst { c.dst.parent() } else { c.src.parent() }).map(rf_core::history::display_name).unwrap_or_default()
        };
        let route = format!("{} → {}", place(self.list.first(), false), place(self.list.first(), true));
        let title = if n == 1 { t!("Bu ad hedefte zaten var").to_string() } else { format!("{} {}", n, t!("öğe hedefte zaten var")) };

        // a single clash: both versions side by side under the title
        let single = (n == 1).then(|| {
            let c = &self.list[0];
            let (src_newer, dst_newer) = newer_flags(c);
            let name = rf_core::history::display_name(&c.src);
            h_flex()
                .mx_6()
                .mb_3()
                .px_3()
                .py_2()
                .gap_3()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .bg(p.content_bg)
                .child(Icon::new(if c.src_dir { L::Folder } else { L::File }).size(px(22.)).text_color(p.text_secondary))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(div().text_sm().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                        .child(side(&p, t!("Gelen"), c.src_size, c.src_dir, c.src_time, src_newer))
                        .child(side(&p, t!("Hedefte"), c.dst_size, c.dst_dir, c.dst_time, dst_newer)),
                )
        });

        let windowed = self.windowed;
        let body: AnyElement = if self.each {
            self.render_each(&p, cx).into_any_element()
        } else if windowed {
            // (on a low screen the answers scroll and the buttons stay in sight)
            v_flex().id("conflict-big").min_h_0().overflow_y_scroll().child(self.render_big(&p, cx)).into_any_element()
        } else {
            self.render_big(&p, cx).into_any_element()
        };
        let room = if windowed { window.display(cx).map(|d| d.visible_bounds().size.height) } else { None };

        let footer = if self.each {
            h_flex()
                .gap_2()
                .child(
                    button(&p, "cf-back", t!("Geri"), false).on_click(cx.listener(|v, _, _, cx| {
                        v.each = false;
                        cx.notify();
                    })),
                )
                .child(div().flex_1())
                .child(button(&p, "cf-cancel", t!("İptal"), false).on_click(cx.listener(|v, _, window, cx| v.answer(None, window, cx))))
                .child(button(&p, "cf-go", t!("Devam"), true).on_click(cx.listener(|v, _, window, cx| {
                    let c = v.choice.clone();
                    v.answer(Some(c), window, cx);
                })))
        } else {
            h_flex()
                .gap_2()
                .items_center()
                .when(!folders, |d| d.child(
                    rf_ui::a11y::link(div().id("cf-newer"), t!("Yalnızca daha yenileri değiştir"))
                        .text_sm()
                        .text_color(p.accent)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child(t!("Yalnızca daha yenileri değiştir"))
                        .on_click(cx.listener(|v, _, window, cx| v.newer(window, cx))),
                ))
                .child(div().flex_1())
                .child(button(&p, "cf-cancel", t!("İptal"), false).on_click(cx.listener(|v, _, window, cx| v.answer(None, window, cx))))
        };

        div()
            .id("conflict-layer")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .when(!windowed, |d| d.bg(hsla(0., 0., 0., 0.35)))
            .when(windowed, |d| d.items_start())
            .occlude()
            // (in the window of its own; the main window has the layer already)
            .children(if windowed { rf_ui::wheel_pan::in_window(window, cx) } else { None })
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| v.on_key(ev, window, cx)))
            .child(
                rf_ui::a11y::dialog(v_flex().id("conflict-card"), title.clone(), Some(about(&self.list, &route)))
                    .bg(p.card_bg)
                    .when(!windowed, |d| {
                        d.w(px(if self.each { LIST_W } else { BIG_W })).max_h(relative(MOST_H)).rounded(theme::RADIUS).border_1().border_color(p.border).shadow_lg()
                    })
                    // a window of its own is as tall as this card
                    .when(windowed, |d| {
                        let fit = |b: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                            crate::prompt::fit_window(b, false, window, cx);
                        };
                        d.relative().w(px(self.own_width())).when_some(room, |d, h| d.max_h(h * MOST_H)).child(canvas(fit, |_, _, _, _| {}).absolute().size_full())
                    })
                    .overflow_hidden()
                    .text_color(p.text)
                    .child(
                        v_flex()
                            .px_6()
                            .pt_6()
                            .pb_4()
                            .gap_1()
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(div().text_sm().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(route)),
                    )
                    .when(folders, |d| d.child(div().px_6().pb_2().text_xs().text_color(p.text_secondary).child(folder_note())))
                    .children(single)
                    .child(v_flex().min_h_0().flex_1().child(body))
                    .child(div().px_6().py_4().mt_3().bg(p.hover).border_t_1().border_color(p.divider).child(footer))
                    .with_animation("conflict-in", Animation::new(std::time::Duration::from_millis(160)).with_easing(ease_out_quint()), move |el, t| {
                        if windowed { el.opacity(t) } else { el.opacity(t).mt(px(10. * (1. - t))) }
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{BIG, about, first_highlight};
    use crate::settings::ConflictPrimary as C;
    use rf_win::fastcopy::{Conflict, Resolve as R};
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_screen_reader_hears_which_file_is_there_already_and_which_version_is_newer() {
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let c = Conflict {
            src: "in/a.txt".into(), dst: "out/a.txt".into(), src_dir: false, dst_dir: false, src_size: 10, dst_size: 7,
            src_time: Some(old), dst_time: Some(old + Duration::from_secs(60)),
        };
        let one = about(std::slice::from_ref(&c), "in → out");
        let lines: Vec<&str> = one.lines().collect();
        assert_eq!(lines[..2], ["a.txt", "in → out"]);
        assert_eq!(lines.len(), 4, "one line for each version");
        let newer = format!("({})", crate::t!("daha yeni"));
        assert!(!lines[2].ends_with(&newer) && lines[3].ends_with(&newer), "only the existing file is newer");
        assert_eq!(about(&[c.clone(), c], "in → out"), "in → out", "several files: only where they go");
    }

    #[test]
    fn enter_gives_the_answer_chosen_in_settings_when_every_question_is_asked_here() {
        let lit = |chosen, folders| BIG[first_highlight(chosen, folders)].0.clone();
        assert_eq!([C::KeepBoth, C::Replace, C::Skip].map(|c| lit(Some(c), false)), [Some(R::KeepBoth), Some(R::Replace), Some(R::Skip)]);
        // cloud folders offer no Replace
        assert_eq!([C::KeepBoth, C::Replace, C::Skip].map(|c| lit(Some(c), true)), [Some(R::KeepBoth), Some(R::KeepBoth), Some(R::Skip)]);
        // the setting is off: the first answer, as before
        assert_eq!([lit(None, false), lit(None, true)], [Some(R::Replace), Some(R::Skip)]);
    }
}
