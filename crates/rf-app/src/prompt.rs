//! A small Fluent dialog (title, message, optional text box, buttons) drawn by the app, so
//! questions look like the rest of rustyfiles instead of a Win32 message box. One at a time;
//! the workspace of its window paints it on top — unless that window could not hold it (see
//! `show_inner`).

use std::cell::Cell;
use std::rc::Rc;

use rf_ui::input::{InputEvent, InputState};
use rf_ui::{Icon, IconName, tokens::icon};
use gpui::*;
use rf_ui::look::Popup;
use rf_ui::{FluentBuilder as _, h_flex, v_flex};

use crate::theme::{self, Palette};

/// Button handler: gets the text box value (if any). `Err(message)` keeps the dialog open and
/// shows the message under the text box (invalid input); an empty one shows nothing (a [`Body`] shows where the problem is).
pub type OnButton = Rc<dyn Fn(Option<String>, &mut Window, &mut App) -> Result<(), String>>;

pub struct Button {
    pub label: SharedString,
    pub kind: Kind,
    pub run: OnButton,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Primary,
    Normal,
    Danger,
}

impl Button {
    pub fn new(label: impl Into<SharedString>, kind: Kind, run: impl Fn(Option<String>, &mut Window, &mut App) -> Result<(), String> + 'static) -> Self {
        Self { label: label.into(), kind, run: Rc::new(run) }
    }
    /// A button that just closes.
    pub fn cancel() -> Self {
        Self::new(crate::t!("İptal"), Kind::Normal, |_, _, _| Ok(()))
    }
}

/// A labelled row of mutually exclusive options (segmented control). The caller keeps the
/// `selected` cell and reads it in its button handler.
pub struct Choice {
    pub label: SharedString,
    pub options: Vec<SharedString>,
    pub selected: Rc<std::cell::Cell<usize>>,
}

/// A small icon button at the left end of the button row, for a side action that does not close the dialog (a conversion dialog's
/// "reset the defaults", the user's 2026-12-10). `run` says whether the button stays after it ran.
pub struct SideButton {
    pub icon: IconName,
    pub tip: SharedString,
    pub run: Rc<dyn Fn(&mut App) -> bool>,
}

/// A row with a check box (a torrent's files to download): its text, a quieter note at its right (a size) and whether it is ticked.
pub struct Check {
    pub label: SharedString,
    pub note: SharedString,
    pub on: Rc<std::cell::Cell<bool>>,
}

/// A dialog's own controls under its message, in a view of their own. `has_keys` says whether one of its fields has the keyboard
/// (the keys are then that field's); `enter` puts the keyboard on its first (`true`) or last field when Tab comes round.
pub struct Body {
    pub view: AnyView,
    pub has_keys: Rc<dyn Fn(&Window, &App) -> bool>,
    pub enter: Rc<dyn Fn(bool, &mut Window, &mut App)>,
}

/// Makes a [`Body`] in the dialog's window, given what presses the main button (for Enter in its fields).
pub type MakeBody = Box<dyn FnOnce(Rc<dyn Fn(&mut Window, &mut App)>, &mut Window, &mut App) -> Body>;

pub struct DialogView {
    title: SharedString,
    message: Option<SharedString>,
    error: Option<SharedString>,
    input: Option<Entity<InputState>>,
    /// The multiline text box (a list of addresses, one per line); `input` is then empty.
    textarea: Option<Entity<InputState>>,
    /// The text box hides what is typed (a password): it has an eye button that shows it, and while shown it can be copied (issue
    /// 204: "A button to see what is being typed when extracting or creating a password protected compressed file").
    masked: bool,
    choices: Vec<Choice>,
    checks: Vec<Check>,
    body: Option<Body>,
    buttons: Vec<Button>,
    side: Option<SideButton>,
    focus: FocusHandle,
    /// The button the keyboard is on: it carries a ring, Enter and Space press it, Tab, Shift+Tab and the arrows move it. It starts on the
    /// main button (`main_button`); in a dialog with a text box it starts nowhere, and Tab leaves the box for the buttons.
    keyed: Option<usize>,
    /// A default button chosen by the caller (overrides `main_button`), e.g. Cancel on a destructive question.
    default: Option<usize>,
    /// The default button (the one Enter presses) and where it was drawn last: Windows' "Snap To" puts the pointer on it (issue 148).
    snap_ix: Option<usize>,
    snap_at: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The layout with a symbol by the title (see [`Rich`]); `None`: the plain one.
    rich: Option<Rich>,
    /// The window the dialog belongs to, when it is a window of its own on HyperGlass (see [`show_windowed`]); `None`: it is drawn
    /// inside that window. The buttons' work runs in the owner either way.
    owner: Option<AnyWindowHandle>,
    /// The top a dialog with a [`Body`] keeps while fields open and close below, so what was clicked stays under the pointer
    /// (`None` before the first frame), and its height.
    anchor: Rc<Cell<Option<f32>>>,
    card_h: Rc<Cell<f32>>,
    glass: Option<crate::glass_watch::PopupGlass>,
    _glass_watch: Option<Task<()>>,
    surface: Popup,
    _sub: Option<Subscription>,
}

/// A dialog that shows what it is about: a symbol in the title's line, and under it the item (its icon, its name, the folder it is
/// in), the message and a list (the programs that hold it).
pub struct Rich {
    pub symbol: IconName,
    /// The item: its icon, its name, and where it is.
    pub item: (IconName, SharedString, Option<SharedString>),
    /// The list's heading and its rows (an icon, a text, a small text after it).
    pub list: Option<(SharedString, Vec<(IconName, SharedString, SharedString)>)>,
}

/// The dialog on show: the window it belongs to, the dialog, the focus to give back, and its own window when it has one.
struct Host(Option<(AnyWindowHandle, Entity<DialogView>, Option<FocusHandle>, Option<AnyWindowHandle>)>);
impl Global for Host {}

/// Shows a dialog. `input = Some(initial)` adds a text box (Enter = first Primary button).
pub fn show(
    title: impl Into<SharedString>,
    message: Option<String>,
    input: Option<(String, String)>,
    buttons: Vec<Button>,
    window: &mut Window,
    cx: &mut App,
) {
    show_with(title, message, input, Vec::new(), buttons, window, cx)
}

/// `show` plus option rows under the text box.
pub fn show_with(
    title: impl Into<SharedString>,
    message: Option<String>,
    input: Option<(String, String)>,
    choices: Vec<Choice>,
    buttons: Vec<Button>,
    window: &mut Window,
    cx: &mut App,
) {
    show_inner(title, message, input, false, false, choices, Vec::new(), buttons, None, None, None, None, window, cx)
}

/// Like [`show`], with a multiline text box instead of a single-line one (several addresses, one per line). Enter adds a line; the
/// main button saves.
#[cfg(windows)]
pub fn show_multiline(title: impl Into<SharedString>, message: Option<String>, input: Option<(String, String)>, buttons: Vec<Button>, window: &mut Window, cx: &mut App) {
    show_inner(title, message, input, false, true, Vec::new(), Vec::new(), buttons, None, None, None, None, window, cx)
}

/// `show_with` plus check boxes under the option rows and a side button left of the buttons (a conversion dialog's "keep these as
/// the defaults" and "reset the defaults").
#[allow(clippy::too_many_arguments)]
pub fn show_with_checks(
    title: impl Into<SharedString>,
    message: Option<String>,
    choices: Vec<Choice>,
    checks: Vec<Check>,
    buttons: Vec<Button>,
    side: Option<SideButton>,
    window: &mut Window,
    cx: &mut App,
) {
    show_inner(title, message, None, false, false, choices, checks, buttons, None, side, None, None, window, cx)
}

/// A dialog whose controls under the message are a view of the caller's ([`Body`]); its buttons read what they need from it.
pub fn show_form(title: impl Into<SharedString>, message: Option<String>, body: MakeBody, buttons: Vec<Button>, window: &mut Window, cx: &mut App) {
    show_inner(title, message, None, false, false, Vec::new(), Vec::new(), buttons, None, None, Some(body), None, window, cx)
}

/// Whether a dialog is up. Showing another one would put it away, unanswered.
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<Host>().is_some_and(|h| h.0.is_some())
}

/// Whether the dialog on show was asked from `window`.
pub(crate) fn is_open_over(window: &Window, cx: &App) -> bool {
    cx.try_global::<Host>().and_then(|h| h.0.as_ref()).is_some_and(|h| h.0 == window.window_handle())
}

/// Where the keyboard goes when a new dialog closes: to what has it now, or, when the dialog takes the place of another one of the
/// same window (`waiting`), to what that one was going to give it back to. The first dialog is gone by then, and the keyboard with it.
fn gives_back<T>(waiting: Option<Option<T>>, now: Option<T>) -> Option<T> {
    waiting.unwrap_or(now)
}

/// A plain notice with one button.
pub fn notice(title: impl Into<SharedString>, message: String, window: &mut Window, cx: &mut App) {
    show(title, Some(message), None, vec![Button::new(crate::t!("Tamam"), Kind::Primary, |_, _, _| Ok(()))], window, cx)
}

/// A yes/no question. The receiver gets `true` for "Evet" and `false` for "Hayır"; Escape, or a dialog put away some other way,
/// drops the sender with the dialog, which a waiting side reads as "no" too (`rx.await.unwrap_or(false)`).
///
/// For questions that were Windows message boxes shown from the shell thread: those belonged to that thread's hidden window, so
/// Windows opened them BEHIND the program's own window and without the focus (issue 30: the question about a changed file
/// extension had to be found with Alt+Tab), and they looked like nothing else in the program.
pub fn ask(title: impl Into<SharedString>, message: String, window: &mut Window, cx: &mut App) -> futures::channel::oneshot::Receiver<bool> {
    let (tx, rx) = futures::channel::oneshot::channel::<bool>();
    let tx = Rc::new(std::cell::Cell::new(Some(tx)));
    let answer = |yes: bool| {
        let tx = tx.clone();
        move |_: Option<String>, _: &mut Window, _: &mut App| {
            if let Some(tx) = tx.take() {
                let _ = tx.send(yes);
            }
            Ok(())
        }
    };
    let buttons = vec![Button::new(crate::t!("Evet"), Kind::Primary, answer(true)), Button::new(crate::t!("Hayır"), Kind::Normal, answer(false))];
    show(title, Some(message), None, buttons, window, cx);
    rx
}

/// A question with buttons of its own: the receiver gets the index of the button pressed. Escape, or a dialog put away some other
/// way, drops the sender (the waiting side reads it as the last button, Cancel by custom).
/// Laid out with a symbol by the title when `rich` is given ([`Rich`]).
pub fn pick_rich(
    title: impl Into<SharedString>,
    message: String,
    rich: Option<Rich>,
    labels: Vec<(SharedString, Kind)>,
    window: &mut Window,
    cx: &mut App,
) -> futures::channel::oneshot::Receiver<usize> {
    pick_rich_inner(title, message, rich, labels, None, window, cx)
}

/// [`pick_rich`] with an explicit default button (the one Enter presses and "Snap To" points at), for a question whose
/// destructive button must not be the default: `pick_rich` makes the first `Danger` button the default.
pub fn pick_rich_with_default(
    title: impl Into<SharedString>,
    message: String,
    rich: Option<Rich>,
    labels: Vec<(SharedString, Kind)>,
    default_ix: usize,
    window: &mut Window,
    cx: &mut App,
) -> futures::channel::oneshot::Receiver<usize> {
    pick_rich_inner(title, message, rich, labels, Some(default_ix), window, cx)
}

#[allow(clippy::too_many_arguments)]
fn pick_rich_inner(
    title: impl Into<SharedString>,
    message: String,
    rich: Option<Rich>,
    labels: Vec<(SharedString, Kind)>,
    default: Option<usize>,
    window: &mut Window,
    cx: &mut App,
) -> futures::channel::oneshot::Receiver<usize> {
    let (tx, rx) = futures::channel::oneshot::channel::<usize>();
    let tx = Rc::new(std::cell::Cell::new(Some(tx)));
    let buttons = labels
        .into_iter()
        .enumerate()
        .map(|(ix, (label, kind))| {
            let tx = tx.clone();
            Button::new(label, kind, move |_: Option<String>, _: &mut Window, _: &mut App| {
                if let Some(tx) = tx.take() {
                    let _ = tx.send(ix);
                }
                Ok(())
            })
        })
        .collect();
    show_inner(title, Some(message), None, false, false, Vec::new(), Vec::new(), buttons, rich, None, None, default, window, cx);
    rx
}

/// A dialog whose text box hides what is typed (passwords).
pub fn show_secret(title: impl Into<SharedString>, message: Option<String>, placeholder: String, buttons: Vec<Button>, window: &mut Window, cx: &mut App) {
    show_inner(title, message, Some((String::new(), placeholder)), true, false, Vec::new(), Vec::new(), buttons, None, None, None, None, window, cx)
}

#[allow(clippy::too_many_arguments)]
fn show_inner(
    title: impl Into<SharedString>,
    message: Option<String>,
    input: Option<(String, String)>,
    masked: bool,
    multiline: bool,
    choices: Vec<Choice>,
    checks: Vec<Check>,
    buttons: Vec<Button>,
    rich: Option<Rich>,
    side: Option<SideButton>,
    body: Option<MakeBody>,
    default: Option<usize>,
    window: &mut Window,
    cx: &mut App,
) {
    crate::hover_tip::dismiss(cx);
    let waiting = is_open_over(window, cx).then(|| cx.global::<Host>().0.as_ref().and_then(|h| h.2.clone()));
    let restore = gives_back(waiting, window.focused(cx));
    let parts = Parts { title: title.into(), message, input, masked, multiline, choices, checks, buttons, rich, side, body, default };
    // on HyperGlass the dialog is a window of its own on the same glass: a dialog drawn inside the window can
    // only be a plain card over it. The same when the window could not hold a card above other programs' windows:
    // the desktop's cover window is below every one of them, so a delete asked there would sink under whatever
    // was opened over the desktop (issue 1026); and a card over a window that is itself always-on-top would go
    // under a normal window brought forward. Both ask as a window of their own, topmost while it is up. A window whose
    // middle is past the screen's edge or behind the taskbar asks that way too (see `card_out_of_sight`).
    let owner_hwnd = crate::look::window::hwnd_of(window);
    let buried = rf_win::desktop::cover::is_cover(owner_hwnd) || rf_win::window::is_topmost(owner_hwnd);
    if (crate::settings::glass_available() && crate::glass::shown(owner_hwnd)) || buried || card_out_of_sight(RICH_W, window, cx) {
        show_windowed(parts, restore, owner_hwnd, buried, window, cx);
        return;
    }
    let view = make_view(parts, None, window, cx);
    snap_pointer(&view, window, cx);
    focus_view(&view, window, cx);
    cx.set_global(Host(Some((window.window_handle(), view, restore, None))));
    window.refresh();
}

/// What stays free above and below the tallest card, together. A maximized window's frame lies past the screen's edges by less.
const CARD_MARGIN: f32 = 24.;

/// Whether a card `width` wide in the middle of `window` could lie past the edge of the screen's free area. WHY: a window dragged mostly below
/// the taskbar showed its dialog down there, out of sight, while the dialog's layer took every click, the title bar's too: neither
/// the buttons nor the window could be reached, and only Esc helped. How tall the card gets is known only once it is laid out (a list,
/// a long message), so it is taken to be as tall as a dialog gets in this window.
pub(crate) fn card_out_of_sight(width: f32, window: &Window, cx: &App) -> bool {
    // (Wayland does not say where a window is)
    if !cfg!(windows) {
        return false;
    }
    let win = window.bounds();
    window.display(cx).is_some_and(|d| !card_fits(win, size(px(width), win.size.height - px(CARD_MARGIN)), d.visible_bounds()))
}

/// Whether a card of `card` size in the middle of a window at `win` (cut to the window when that is smaller) is all inside `area`.
fn card_fits(win: Bounds<Pixels>, card: Size<Pixels>, area: Bounds<Pixels>) -> bool {
    let card = size(card.width.min(win.size.width), card.height.min(win.size.height));
    let at = Bounds::new(win.center() - point(card.width / 2., card.height / 2.), card);
    at.left() >= area.left() && at.top() >= area.top() && at.right() <= area.right() && at.bottom() <= area.bottom()
}

/// `start` moved so that `len` from there stays between `lo` and `hi`; at `lo` when it is longer than that.
fn kept_in(start: f32, len: f32, lo: f32, hi: f32) -> f32 {
    start.min(hi - len).max(lo)
}

/// Where a dialog's own window of this size goes: over the middle of `window`, but never past the edge of the screen's free area.
pub(crate) fn origin_in_sight(width: f32, height: f32, window: &Window, cx: &App) -> Point<Pixels> {
    let ob = window.bounds();
    let mut origin = point(ob.origin.x + (ob.size.width - px(width)) / 2., ob.origin.y + (ob.size.height - px(height)) / 2.);
    if let Some(area) = window.display(cx).map(|d| d.visible_bounds()).filter(|_| cfg!(windows)) {
        origin.x = px(kept_in(origin.x.into(), width, area.left().into(), area.right().into()));
        origin.y = px(kept_in(origin.y.into(), height, area.top().into(), area.bottom().into()));
    }
    origin
}

/// What a dialog is made of (see [`show_inner`]).
struct Parts {
    title: SharedString,
    message: Option<String>,
    input: Option<(String, String)>,
    masked: bool,
    multiline: bool,
    choices: Vec<Choice>,
    checks: Vec<Check>,
    buttons: Vec<Button>,
    rich: Option<Rich>,
    side: Option<SideButton>,
    body: Option<MakeBody>,
    default: Option<usize>,
}

/// The dialog as a window of its own over `window` (its owner: it stays above it and minimizes with it), centred on it but never past
/// the edge of the screen's free area, on
/// the popup material chosen in Settings (issue 3660), as tall as its content. The owner shows a dim veil that takes the clicks meanwhile (`current`). `topmost` keeps the
/// window above every other program's window until the question is answered, for an owner that could not hold a card above them
/// (the desktop's cover window, or a window that is itself always-on-top, issue 1026).
fn show_windowed(parts: Parts, restore: Option<FocusHandle>, owner_hwnd: isize, topmost: bool, window: &mut Window, cx: &mut App) {
    let owner = window.window_handle();
    let width = if parts.rich.is_some() { RICH_W } else { PLAIN_W };
    let height = 220.;
    let origin = origin_in_sight(width, height, window, cx);
    let dark = Palette::for_window(window).dark;
    // Automatic keeps the dialog's glass. A chosen menu material takes precedence (issue 3660). A window without glass that asks this
    // way only because it is partly off the screen keeps the plain card its dialogs are at any other place (issue 7494).
    // One asked from the desktop is on glass when the desktop's menus are, and not with "No glass" chosen (issue 7733).
    let glass = (topmost && crate::fluent_menu::desktop_has_glass()) || (crate::settings::glass_available() && crate::glass::shown(owner_hwnd));
    let surface = theme::popup(cx, glass, !glass);
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size(px(width), px(height))))),
        display_id: window.display(cx).map(|d| d.id()),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: surface.background(false),
        ..Default::default()
    };
    let made: Rc<std::cell::RefCell<Option<Entity<DialogView>>>> = Rc::default();
    let got = made.clone();
    let opened = cx.open_window_sync(opts, move |w, cx| {
        let hwnd = crate::theme::style_popup(w, cx, dark, false);
        rf_win::window::set_owner(hwnd, owner_hwnd);
        crate::glass::keep_out_of_capture(hwnd);
        let view = make_view(parts, Some(owner), w, cx);
        view.update(cx, |v, cx| {
            v.surface = surface;
            if surface.glass() {
                v.glass = Some(crate::glass_watch::PopupGlass::start_panel(hwnd, dark));
                v._glass_watch = Some(crate::glass_watch::watch(cx, |t: &mut DialogView| t.glass.as_mut()));
            }
        });
        snap_pointer(&view, w, cx);
        focus_view(&view, w, cx);
        rf_win::window::bring_to_front(hwnd);
        // (a modal question asked from a window that could not hold a card above other programs' windows stays
        // above every one of them until it is answered, issue 1026)
        if topmost {
            let _ = rf_win::window::set_topmost(hwnd, true);
        }
        *got.borrow_mut() = Some(view.clone());
        view
    });
    let view = made.borrow_mut().take();
    match (opened, view) {
        (Ok(handle), Some(view)) => {
            cx.set_global(Host(Some((owner, view, restore, Some(handle.into())))));
            window.refresh();
        }
        (r, _) => {
            if let Err(e) = r {
                log::warn!("dialog window: {e:#}");
            }
        }
    }
}

/// Windows' "Snap To" (Mouse settings: "Automatically move pointer to the default button in a dialog box", issue 148): its own
/// dialogs put the pointer on their default button, so ours do too, once the dialog has come in (its animation is 160 ms).
fn snap_pointer(view: &Entity<DialogView>, window: &mut Window, cx: &mut App) {
    if rf_win::sysparams::snap_to_default_button() {
        let at = view.read(cx).snap_at.clone();
        window
            .spawn(cx, async move |cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(220)).await;
                let _ = cx.update(|window, _| {
                    let (Some(b), Some(hwnd)) = (at.get(), window_hwnd(window)) else { return };
                    let k = window.scale_factor();
                    let c = b.center();
                    rf_win::sysparams::put_pointer_in(hwnd, (f32::from(c.x) * k).round() as i32, (f32::from(c.y) * k).round() as i32);
                });
            })
            .detach();
    }
}

fn focus_view(view: &Entity<DialogView>, window: &mut Window, cx: &mut App) {
    if let Some(enter) = view.read(cx).body.as_ref().map(|b| b.enter.clone()) {
        return enter(true, window, cx);
    }
    if let Some(t) = view.read(cx).textarea.clone() {
        t.update(cx, |s, cx| s.focus(window, cx));
        return;
    }
    match view.read(cx).input.clone() {
        Some(i) => i.update(cx, |s, cx| s.focus(window, cx)),
        None => window.focus(&view.read(cx).focus.clone(), cx),
    }
}

/// The dialog's width: the plain one, and the one with a symbol by its title.
const PLAIN_W: f32 = 440.;
const RICH_W: f32 = 520.;

fn make_view(parts: Parts, owner: Option<AnyWindowHandle>, window: &mut Window, cx: &mut App) -> Entity<DialogView> {
    let Parts { title, message, input, masked, multiline, choices, checks, buttons, rich, side, body, default } = parts;
    cx.new(|cx| {
        let me: WeakEntity<DialogView> = cx.weak_entity();
        let body = body.map(|make| {
            // deferred: Enter comes from inside the body's update, and the button reads the body
            let submit: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |window: &mut Window, cx: &mut App| {
                let me = me.clone();
                window.defer(cx, move |window, cx| {
                    let _ = me.update(cx, |d, cx| d.press_primary(window, cx));
                });
            });
            make(submit, window, cx)
        });
        let (input, textarea) = if multiline {
            let textarea = input.map(|(initial, placeholder)| {
                cx.new(|cx| InputState::new(window, cx).auto_grow(2, 8).placeholder(placeholder).default_value(initial))
            });
            (None, textarea)
        } else {
            let input = input.map(|(initial, placeholder)| {
                cx.new(|cx| {
                    let mut s = InputState::new(window, cx).placeholder(placeholder).masked(masked);
                    s.set_value(initial, window, cx);
                    s
                })
            });
            (input, None)
        };
        let sub = if let Some(t) = textarea.as_ref() {
            Some(cx.subscribe_in(t, window, |this: &mut DialogView, _, ev: &InputEvent, _window, cx| {
                // (Enter belongs to the box: it starts a new line)
                if let InputEvent::Change = ev
                    && this.error.take().is_some()
                {
                    cx.notify();
                }
            }))
        } else {
            input.as_ref().map(|i| {
                cx.subscribe_in(i, window, |this: &mut DialogView, _, ev: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        this.press_primary(window, cx);
                    } else if let InputEvent::Change = ev {
                        if this.error.take().is_some() {
                            cx.notify();
                        }
                    }
                })
            })
        };
        let main = default.or_else(|| main_button(&buttons.iter().map(|b| b.kind).collect::<Vec<_>>()));
        let keyed = if input.is_some() || textarea.is_some() || body.is_some() { None } else { main.or(Some(0)) };
        let snap_ix = main.or(if buttons.is_empty() { None } else { Some(0) });
        DialogView {
            title: title.into(),
            message: message.map(Into::into),
            error: None,
            input,
            textarea,
            masked,
            choices,
            checks,
            body,
            buttons,
            side,
            default,
            focus: cx.focus_handle(),
            keyed,
            snap_ix,
            snap_at: Rc::new(Cell::new(None)),
            rich,
            owner,
            anchor: Rc::new(Cell::new(None)),
            card_h: Rc::new(Cell::new(0.)),
            glass: None,
            _glass_watch: None,
            surface: Popup::Card,
            _sub: sub,
        }
    })
}

fn window_hwnd(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// What `window` paints over itself for the dialog on show: the dialog, or, when the dialog is a window of its own, a dim veil
/// that takes the clicks (a click on it brings the dialog forward).
pub fn current(window: &Window, cx: &App) -> Option<AnyElement> {
    let (handle, view, _, popup) = cx.try_global::<Host>()?.0.as_ref()?;
    if *handle != window.window_handle() {
        return None;
    }
    Some(match popup {
        None => view.clone().into_any_element(),
        Some(popup) => veil(*popup),
    })
}

/// The dim veil over a window whose dialog is the window `popup`: it takes the clicks, and a click on it brings the dialog forward.
pub(crate) fn veil(popup: AnyWindowHandle) -> AnyElement {
    div()
        .id("dialog-veil")
        .absolute()
        .inset_0()
        .bg(hsla(0., 0., 0., 0.25))
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            let _ = popup.update(cx, |_, w, _| w.activate_window());
        })
        .into_any_element()
}

/// A provider can ask its next question after another window has opened a dialog.
#[cfg(windows)]
pub(crate) fn active_id(cx: &App) -> Option<EntityId> {
    Some(cx.try_global::<Host>()?.0.as_ref()?.1.entity_id())
}

pub fn close(window: &mut Window, cx: &mut App) {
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
            w.activate_window();
            give_back(w, cx)
        });
    }
}

impl DialogView {
    /// The buttons, with the side button (if any) at the row's left end.
    fn button_row(&self, buttons: Div, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(side) = self.side.as_ref() else { return buttons.into_any_element() };
        let tip = side.tip.clone();
        let icon = rf_ui::a11y::button(div().id("dlg-side"), tip.clone())
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.border)
            .bg(p.hover)
            .text_color(p.text)
            .hover(|s| s.opacity(0.9))
            .active(|s| s.opacity(0.8))
            .tooltip(move |_, cx| rf_ui::tooltip::text(&tip, cx))
            .child(Icon::new(side.icon).size(icon::MD))
            .on_click(cx.listener(|this, _, _, cx| {
                let Some(run) = this.side.as_ref().map(|s| s.run.clone()) else { return };
                if !run(cx) {
                    this.side = None;
                }
                cx.notify();
            }));
        h_flex().items_center().child(icon).child(div().flex_1()).child(buttons).into_any_element()
    }

    fn value(&self, cx: &App) -> Option<String> {
        if let Some(t) = self.textarea.as_ref() {
            return Some(t.read(cx).value().to_string());
        }
        self.input.as_ref().map(|i| i.read(cx).value().to_string())
    }

    /// Closes this dialog. `close` closes the one [`Host`] remembers, the last one asked. An earlier one that is a window of its own
    /// is still up beside it, and its buttons closed the other dialog, or nothing once that was gone (issue 5371).
    fn put_away(&self, window: &mut Window, cx: &mut App) {
        let last = cx.try_global::<Host>().and_then(|h| h.0.as_ref()).and_then(|h| h.3);
        if self.owner.is_some() && last != Some(window.window_handle()) {
            window.remove_window();
        } else {
            close(window, cx);
        }
    }

    fn press(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.buttons.get(ix) else { return };
        let (run, value) = (b.run.clone(), self.value(cx));
        // (the button's work belongs to the window the dialog was asked from, also when the dialog is a window of its own)
        let r = match self.owner {
            Some(owner) => owner.update(cx, |_, w, cx| run(value, w, cx)).unwrap_or(Ok(())),
            None => run(value, window, cx),
        };
        match r {
            Ok(()) => self.put_away(window, cx),
            Err(e) => {
                self.error = (!e.is_empty()).then(|| e.into());
                cx.notify();
            }
        }
    }

    /// Moves the keyboard to the next (`step` 1) or the previous (-1) button, round. From the text box it goes to the first or the
    /// last button, and the box gives up the keyboard. With a [`Body`] the round goes through its fields too.
    fn step(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.buttons.len();
        if n == 0 {
            return;
        }
        if let (Some(body), Some(ix)) = (self.body.as_ref(), self.keyed)
            && ((step > 0 && ix + 1 == n) || (step < 0 && ix == 0))
        {
            let enter = body.enter.clone();
            self.keyed = None;
            enter(step > 0, window, cx);
            cx.notify();
            return;
        }
        self.keyed = Some(next_button(self.keyed, step, n));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Enter: the dialog's main button, which is the `Primary` one or, in a question whose answer destroys something, the `Danger`
    /// one. WHY (issue 42: "When using Shift + Delete ... pressing Enter does not confirm the action"): Enter looked for `Primary`
    /// only, and the permanent delete's "Delete" is `Danger`, so Enter did nothing there. Explorer's own question takes Enter too.
    fn press_primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.default.or_else(|| main_button(&self.buttons.iter().map(|b| b.kind).collect::<Vec<_>>())) {
            self.press(ix, window, cx);
        }
    }
}

impl DialogView {
    /// The check boxes, in a list that scrolls past ten rows.
    fn check_list(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut list = v_flex().id("dlg-checks").max_h(px(300.)).overflow_y_scroll().rounded(theme::RADIUS_SM).border_1().border_color(p.border).bg(p.content_bg);
        for (i, c) in self.checks.iter().enumerate() {
            let on = c.on.get();
            let cell = c.on.clone();
            let mark = div()
                .size(px(16.))
                .flex_shrink_0()
                .rounded(px(4.))
                .border_1()
                .border_color(if on { p.accent } else { p.border })
                .when(on, |d| d.bg(p.accent).flex().items_center().justify_center().child(Icon::new(IconName::Check).size(icon::XS).text_color(p.accent_text)));
            list = list.child(
                rf_ui::a11y::checkbox(h_flex().id(("dlg-check", i)), c.label.clone(), on)
                    .h(px(30.))
                    .px_2()
                    .gap_2()
                    .items_center()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(mark)
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(c.label.clone()))
                    .child(div().flex_shrink_0().text_xs().text_color(p.text_secondary).child(c.note.clone()))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cell.set(!cell.get());
                        cx.notify();
                    })),
            );
        }
        list.into_any_element()
    }
}

impl Render for DialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let normal_hover = p.dialog_button_hover();
        let normal_pressed = p.dialog_button_pressed();
        let windowed = self.owner.is_some();
        let mut buttons = h_flex().gap_2().justify_end();
        for (ix, b) in self.buttons.iter().enumerate() {
            let (bg, fg) = match b.kind {
                Kind::Primary => (p.accent, p.accent_text),
                Kind::Danger => (p.danger, p.accent_text),
                Kind::Normal => (p.hover, p.text),
            };
            let keyed = self.keyed == Some(ix);
            // (the default button's place, for "Snap To")
            let probe = (self.snap_ix == Some(ix)).then(|| {
                let at = self.snap_at.clone();
                canvas(move |b, _, _| at.set(Some(b)), |_, _, _, _| {}).absolute().size_full()
            });
            buttons = buttons.child(
                rf_ui::a11y::button(div().id(("dlg-btn", ix)), b.label.clone())
                    .relative()
                    .children(probe)
                    // the keyboard's button: a ring in the text's colour around it, outside its own fill
                    .when(keyed, |d| d.border_2().border_color(p.text))
                    .min_w(px(96.))
                    .h(px(32.))
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::RADIUS_SM)
                    .text_sm()
                    .cursor_pointer()
                    .bg(bg)
                    .text_color(fg)
                    .when(b.kind == Kind::Normal && !keyed, |d| d.border_1().border_color(p.border))
                    .when(b.kind != Kind::Normal && !keyed, |d| d.border_2().border_color(transparent_black()))
                    .when(b.kind == Kind::Normal, |d| d.hover(|s| s.bg(normal_hover)).active(|s| s.bg(normal_pressed)))
                    .when(b.kind != Kind::Normal, |d| d.hover(|s| {
                        if b.kind == Kind::Primary {
                            p.dialog_primary_hover(s)
                        } else {
                            let s = s.bg(p.dialog_colored_button(bg, false));
                            if keyed { s } else { s.border_color(p.dialog_colored_border()) }
                        }
                    }).active(|s| s.bg(p.dialog_colored_button(bg, true))))
                    .child(b.label.clone())
                    .on_click(cx.listener(move |this, _, window, cx| this.press(ix, window, cx))),
            );
        }
        let mut choice_rows = Vec::new();
        for (ci, c) in self.choices.iter().enumerate() {
            let cell = c.selected.clone();
            let pick = cx.listener(move |_, oi: &usize, _, cx| {
                cell.set(*oi);
                cx.notify();
            });
            let seg = segmented(format!("dlg-ch-{ci}"), &c.options, c.selected.get(), &p, move |oi, window, cx| pick(&oi, window, cx));
            choice_rows.push(
                v_flex()
                    .gap_1()
                    .child(div().text_xs().text_color(p.text_secondary).child(c.label.clone()))
                    .child(seg),
            );
        }
        // see `anchor`; a window of its own is held by `fit_window`
        let held = !windowed && self.body.is_some();
        let top = held.then(|| self.anchor.get()).flatten().map(|a| a.min(f32::from(window.viewport_size().height) - self.card_h.get() - 12.).max(12.));
        let measure = held.then(|| {
            let (anchor, card_h) = (self.anchor.clone(), self.card_h.clone());
            canvas(
                move |b, window, _| {
                    let h = f32::from(b.size.height);
                    if anchor.get().is_none() {
                        anchor.set(Some((f32::from(window.viewport_size().height) - h) / 2.));
                    }
                    if (card_h.get() - h).abs() > 0.5 {
                        card_h.set(h);
                        // a refresh asked for while the window draws is dropped
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        });
        let room = if windowed && cfg!(windows) { window.display(cx).map(|d| d.visible_bounds().size.height) } else { None };
        let (settled, keep_top) = (self.anchor.clone(), self.body.is_some());
        // What is between the title and the buttons scrolls when the dialog would be taller than its window, or than the screen for a
        // window of its own: a list of thirty errors pushed the title and OK out of sight.
        let limited = !windowed || room.is_some();
        let title_only = self.message.is_none() && self.input.is_none() && self.textarea.is_none() && self.body.is_none()
            && self.error.is_none() && choice_rows.is_empty() && self.checks.is_empty();
        div()
            .id("dialog-layer")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            // (in the window of its own; the main window has the layer already)
            .children(if windowed { rf_ui::wheel_pan::in_window(window, cx) } else { None })
            .when(!windowed, |d| d.bg(hsla(0., 0., 0., 0.35)))
            .when(windowed, |d| d.items_start())
            .when_some(top, |d, t| d.items_start().pt(px(t)))
            .track_focus(&self.focus)
            .key_context(crate::actions::DIALOG_CTX)
            .on_action(cx.listener(|this, _: &crate::actions::DialogNext, window, cx| this.step(1, window, cx)))
            .on_action(cx.listener(|this, _: &crate::actions::DialogPrev, window, cx| this.step(-1, window, cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                // (the text box keeps its own keys while it has the keyboard, and so do a body's fields)
                let in_box = this.input.as_ref().is_some_and(|i| i.read(cx).focus_handle(cx).is_focused(window))
                    || this.textarea.as_ref().is_some_and(|t| t.read(cx).focus_handle(cx).is_focused(window))
                    || this.body.as_ref().is_some_and(|b| (b.has_keys)(window, cx));
                match crate::rtl::key_along_reading(&ev.keystroke.key, window.is_layout_rtl()) {
                    "escape" => {
                        this.put_away(window, cx);
                        cx.stop_propagation();
                    }
                    "left" | "up" if !in_box => {
                        this.step(-1, window, cx);
                        cx.stop_propagation();
                    }
                    "right" | "down" if !in_box => {
                        this.step(1, window, cx);
                        cx.stop_propagation();
                    }
                    // (not a HELD Enter: the press that asked the question, still down, must not answer it)
                    "enter" | "space" if !in_box && !ev.is_held => {
                        match this.keyed {
                            Some(ix) => this.press(ix, window, cx),
                            None if ev.keystroke.key == "enter" => this.press_primary(window, cx),
                            None => {}
                        }
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(
                rf_ui::a11y::dialog(v_flex().id("dialog-card"), self.title.clone(), about(self.rich.as_ref(), self.message.as_ref()))
                    .relative()
                    .w(px(if self.rich.is_some() { RICH_W } else { PLAIN_W }))
                    .when(!windowed, |d| d.max_h(window.viewport_size().height - px(CARD_MARGIN)))
                    .when_some(room, |d, h| d.max_h(h))
                    .bg(p.popup_fill(self.surface, self.glass.as_ref()))
                    .when(!windowed, |d| rf_ui::tokens::raised(d).border_color(p.border))
                    // a window of its own: its material is its surface (glass or a chosen Mica or Acrylic, each with the
                    // popups' wash over it; Solid as the plain card), and it is as tall as this card (issue 3660)
                    .when(windowed, |d| {
                        let fit = move |b: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                            if fit_window(b, keep_top && settled.get().is_some(), window, cx) {
                                settled.set(Some(0.));
                            }
                        };
                        d.child(canvas(fit, |_, _, _, _| {}).absolute().size_full())
                    })
                    .children(measure)
                    .overflow_hidden()
                    .text_color(p.text)
                    .children(self.rich.as_ref().map(|r| {
                        div()
                            .id("dlg-rich")
                            .when(limited, |d| d.min_h_0().overflow_y_scroll())
                            .child(rich_body(&self.title, self.message.clone(), r, &p))
                    }))
                    .when(self.rich.is_none(), |d| d.child(
                        div().flex_shrink_0().px_6().pt_6().map(|d| if title_only { d.pb_6() } else { d.pb_3() })
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(self.title.clone())),
                    ))
                    .when(self.rich.is_none() && !title_only, |d| d.child(
                        v_flex()
                            .id("dlg-content")
                            .when(limited, |d| d.min_h_0().overflow_y_scroll())
                            .px_6()
                            .pb_6()
                            .gap_3()
                            .children(self.message.clone().map(|m| div().text_sm().text_color(p.text_secondary).child(m)))
                            .children(self.input.as_ref().map(|i| text_box(i, self.masked, None, if self.error.is_some() { p.danger } else { p.accent }, &p)))
                            .children(self.textarea.as_ref().map(|t| {
                                let border = if self.error.is_some() { p.danger } else { p.accent };
                                crate::text_menu::textarea(t, &p, Some(border))
                            }))
                            .children(self.body.as_ref().map(|b| b.view.clone()))
                            .children(self.error.clone().map(|e| div().text_xs().text_color(p.danger).child(e)))
                            .children(choice_rows)
                            .when(!self.checks.is_empty(), |d| d.child(self.check_list(&p, cx))),
                    ))
                    .child(div().flex_shrink_0().px_6().py_4().bg(p.hover).border_t_1().border_color(p.divider).child(self.button_row(buttons, &p, cx)))
                    .with_animation("dialog-in", Animation::new(std::time::Duration::from_millis(160)).with_easing(ease_out_quint()), move |el, t| {
                        if windowed { el.opacity(t) } else { el.opacity(t).mt(px(10. * (1. - t))) }
                    }),
            )
    }
}

/// A segmented control (a dialog's [`Choice`]): the chosen option is raised, a click gives `pick` its index.
pub(crate) fn segmented(id: impl Into<SharedString>, options: &[SharedString], selected: usize, p: &Palette, pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Div {
    let id: SharedString = id.into();
    let pick = Rc::new(pick);
    let (hover, pressed) = (p.dialog_button_hover(), p.dialog_button_pressed());
    let mut seg = h_flex().p(px(2.)).gap(px(2.)).rounded(theme::RADIUS_SM).bg(p.content_bg).border_1().border_color(p.border);
    for (oi, o) in options.iter().enumerate() {
        let on = oi == selected;
        let pick = pick.clone();
        seg = seg.child(
            rf_ui::a11y::radio(div().id(SharedString::from(format!("{id}-{oi}"))), o.clone(), on)
                .flex_1()
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .text_sm()
                .cursor_pointer()
                .border_1().border_color(transparent_black())
                .when(on, |d| d.bg(p.card_bg).shadow_sm().font_weight(FontWeight::MEDIUM).hover(|s| s.border_color(p.text)))
                .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(hover)).active(|s| s.bg(pressed)))
                .child(o.clone())
                .on_click(move |_, window, cx| pick(oi, window, cx)),
        );
    }
    seg
}

/// The colour of the symbol by a dialog's title: Windows' warning amber, and on a light card the Dock's darker one, as the first has a
/// contrast of only 1.9 to 1 there.
fn symbol_color(dark: bool) -> Hsla {
    if dark { Hsla { h: 38. / 360., s: 0.95, l: 0.52, a: 1. } } else { rgb(0xD97706).into() }
}

/// A dialog in a window of its own: the window is made as tall as the dialog, keeping its middle where it was (or its top, with
/// `keep_top`) unless that would put a part of it past the screen's free area, after this paint. Whether the window had the dialog's height already.
pub(crate) fn fit_window(card: Bounds<Pixels>, keep_top: bool, window: &mut Window, cx: &mut App) -> bool {
    let hwnd = crate::look::window::hwnd_of(window);
    let k = window.scale_factor();
    let want = (f32::from(card.size.height) * k).round() as i32;
    let Some((r, _)) = rf_win::window::rect(hwnd) else { return false };
    let have = r[3] - r[1];
    if want > 0 && (want - have).abs() > 1 {
        let mut top = if keep_top { r[1] } else { r[1] + (have - want) / 2 };
        if let Some(area) = window.display(cx).map(|d| d.visible_bounds()).filter(|_| cfg!(windows)) {
            top = kept_in(top as f32, want as f32, f32::from(area.top()) * k, f32::from(area.bottom()) * k).round() as i32;
        }
        // from a task, as `toggle_compact` does: GPUI drops a new size that comes while the app is borrowed, as it still is in a
        // deferred call
        cx.spawn(async move |_| rf_win::window::place_quietly(hwnd, [r[0], top, r[2], top + want])).detach();
        return false;
    }
    true
}

/// A text box as dialogs draw it, with `suffix` at its end. A masked one has the eye button and can't be copied or cut while
/// hidden (issue 204).
pub(crate) fn text_box(i: &Entity<InputState>, masked: bool, suffix: Option<AnyElement>, border: Hsla, p: &Palette) -> rf_ui::input::Input {
    crate::text_menu::input(i).dialog(p.content_bg, border)
        .when(masked, |d| d.mask_toggle(crate::t!("Parolayı göster"), crate::t!("Parolayı gizle")))
        .when_some(suffix, |d, s| d.suffix(s))
}

/// The top of a [`Rich`] dialog: the symbol, small, in the title's line; under it, all from the same edge, the item, the message and
/// the list. The gaps are 12 between these and 8 or 4 inside them. (The symbol stood in a 64 px tile beside the whole text: higher
/// than the title, on the middle of nothing, and with an empty column under it.)
fn rich_body(title: &SharedString, message: Option<SharedString>, r: &Rich, p: &Palette) -> impl IntoElement {
    let (icon, name, place) = r.item.clone();
    v_flex()
        .p_6()
        .gap_3()
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(Icon::new(r.symbol).size(icon::XL).text_color(symbol_color(p.dark)))
                .child(div().flex_1().min_w_0().text_lg().font_weight(FontWeight::SEMIBOLD).child(title.clone())),
        )
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .px_3()
                .py_2()
                .rounded(theme::RADIUS_SM)
                .bg(p.hover)
                .child(Icon::new(icon).size(px(28.)).text_color(p.accent))
                .child(
                    v_flex()
                        .min_w_0()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_ellipsis().overflow_hidden().whitespace_nowrap().child(name))
                        .children(place.map(|pl| div().text_xs().text_color(p.text_secondary).text_ellipsis().overflow_hidden().whitespace_nowrap().child(pl))),
                ),
        )
        // (its paragraphs a small gap apart, not a whole empty line)
        .children(message.map(|m| {
            v_flex().gap_2().text_sm().text_color(p.text_secondary).children(m.split("\n\n").map(|part| div().child(part.to_owned())))
        }))
        .children(r.list.clone().map(|(heading, rows)| {
            v_flex()
                .gap_1()
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child(heading))
                // (a list that scrolls past ten rows: a long one pushed the buttons off the screen, Discord 2026-12-14)
                .child(v_flex().id("dlg-rich-list").max_h(px(300.)).overflow_y_scroll().children(rows.into_iter().map(|(ic, text, end)| {
                    // (what belongs to a row's text stands right after it, not at the far edge)
                    h_flex()
                        .gap_2()
                        .items_center()
                        .py_1()
                        .child(Icon::new(ic).size(icon::MD).text_color(p.text_secondary))
                        .child(div().min_w_0().text_sm().text_ellipsis().overflow_hidden().whitespace_nowrap().child(text))
                        // (several programs named for one file must leave room for the file's name)
                        .child(div().flex_shrink_0().max_w(relative(0.6)).text_xs().text_ellipsis().overflow_hidden().whitespace_nowrap().text_color(p.text_tertiary).child(end))
                })))
        }))
}

/// What a dialog is about, for a screen reader: the item of a [`Rich`] one and the message.
fn about(rich: Option<&Rich>, message: Option<&SharedString>) -> Option<SharedString> {
    let parts: Vec<&str> = rich.map(|r| r.item.1.as_ref()).into_iter().chain(message.map(|m| m.as_ref())).collect();
    (!parts.is_empty()).then(|| parts.join("\n").into())
}

/// The button after `from` going `step` (round); from none: the first going forward, the last going back.
fn next_button(from: Option<usize>, step: isize, n: usize) -> usize {
    match from {
        None if step >= 0 => 0,
        None => n - 1,
        Some(i) => (i as isize + step).rem_euclid(n as isize) as usize,
    }
}

/// Which button Enter presses: the first `Primary`, else the first `Danger`, else none.
fn main_button(kinds: &[Kind]) -> Option<usize> {
    kinds.iter().position(|k| *k == Kind::Primary).or_else(|| kinds.iter().position(|k| *k == Kind::Danger))
}

#[cfg(test)]
mod main_button_tests {
    use super::{Kind, main_button};

    #[test]
    fn the_keyboard_goes_round_the_buttons() {
        use super::next_button;
        assert_eq!((next_button(Some(0), 1, 2), next_button(Some(1), 1, 2)), (1, 0));
        assert_eq!((next_button(Some(0), -1, 2), next_button(None, 1, 3), next_button(None, -1, 3)), (1, 0, 2));
    }

    /// Tab, then two names whose files are both in use: the second question takes the first one's place, and the keyboard still goes
    /// back to the name being typed.
    #[test]
    fn a_dialog_in_place_of_another_gives_the_keyboard_back_to_what_had_it_first() {
        use super::gives_back;
        assert_eq!(gives_back(None, Some("name box")), Some("name box"));
        assert_eq!(gives_back(Some(Some("name box")), Some("first dialog")), Some("name box"));
        assert_eq!(gives_back(Some(None), Some("first dialog")), None, "nothing had it: not the dialog that is gone");
    }

    #[test]
    fn enter_presses_the_primary_button_else_the_danger_one() {
        assert_eq!(main_button(&[Kind::Normal, Kind::Primary]), Some(1));
        assert_eq!(main_button(&[Kind::Danger, Kind::Normal]), Some(0), "a permanent delete: Enter confirms it (issue 42)");
        assert_eq!(main_button(&[Kind::Danger, Kind::Primary]), Some(1), "a primary button wins over a danger one");
        assert_eq!(main_button(&[Kind::Normal]), None);
    }
}

#[cfg(test)]
mod placement_tests {
    use super::{CARD_MARGIN, RICH_W, card_fits, kept_in};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn a_card_past_the_screens_free_area_does_not_fit() {
        // (a 1920 x 1080 screen with a 48 px taskbar)
        let area = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1032.)));
        let fits = |x, y, w, h| card_fits(Bounds::new(point(px(x), px(y)), size(px(w), px(h))), size(px(RICH_W), px(h - CARD_MARGIN)), area);
        assert!(fits(300., 100., 1280., 800.));
        assert!(fits(-8., -8., 1936., 1048.), "maximized: the frame lies past the edges, the card does not");
        assert!(!fits(300., 300., 1280., 800.), "the window's foot is behind the taskbar: a tall card's buttons would be too");
        assert!(!fits(300., 750., 1280., 800.), "only the top of the window is above the taskbar");
        assert!(!fits(-900., 100., 1280., 800.) && !fits(1500., 100., 1280., 800.), "past the left and the right edge");
        assert!(fits(1500., 780., 400., 250.), "a small window in the corner cuts the card, the screen does not");
    }

    #[test]
    fn a_dialogs_window_is_moved_into_the_free_area() {
        assert_eq!(kept_in(400., 220., 0., 1032.), 400.);
        assert_eq!(kept_in(1040., 220., 0., 1032.), 812.);
        assert_eq!(kept_in(-300., 440., -200., 1720.), -200.);
        assert_eq!(kept_in(500., 1200., 0., 1032.), 0., "taller than the screen: its top stays in sight");
    }
}

#[cfg(test)]
mod dialog_material_tests {
    use crate::settings::MenuMaterial::{Acrylic, Automatic, Glass, Mica, Solid};
    use gpui::WindowBackgroundAppearance::{Blurred, MicaBackdrop, Opaque, Transparent};
    use rf_ui::look::Popup;

    #[test]
    fn a_chosen_popup_material_wins_over_the_glass_behind_the_dialog() {
        let dialog_material = |choice, materials, glass| {
            let surface = crate::settings::popup_material(choice).resolve(true, false, materials, glass);
            (surface.glass(), surface.background(false), surface == Popup::Card)
        };
        assert_eq!(dialog_material(Automatic, true, true), (true, Transparent, false), "Automatic keeps the glass");
        assert_eq!(dialog_material(Solid, true, true), (false, Opaque, true), "issue 3660: Solid, not HyperGlass");
        assert_eq!(dialog_material(Mica, true, true), (false, MicaBackdrop, false), "issue 3660: Mica, not HyperGlass");
        assert_eq!(dialog_material(Acrylic, true, true), (false, Blurred, false));
        assert_eq!(dialog_material(Glass, true, true), (true, Transparent, false));
        assert_eq!(dialog_material(Mica, false, true), (false, Opaque, true), "no materials on this Windows: plain");
        assert_eq!(dialog_material(Glass, true, false), (false, Opaque, true), "no glass here: plain");
    }
}
