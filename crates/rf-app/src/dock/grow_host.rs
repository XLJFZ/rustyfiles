//! An island that grows into its panel: the part that carries the pure motion (`rf_win::dock::grow`) out on windows, glass and the
//! pointer. The Start panel (out of the left island, `Stays::RowAndField`) and the right island's four panels (the control centre, the
//! calendar, the notifications and the tray's overflow, out of the right island, `Stays::Row`) use it, all with ONE setting
//! ("Paneller adalardan büyüyerek açılsın", `dock_start_grow`, on by default); see "The right island's panels" at the end of this
//! comment.
//!
//! WHAT WAS BUILT: THE FALLBACK OF THE BRIEF, AND WHY. The brief preferred hosting the panel's content in the island's own window, so
//! that one window's glass changes shape. That means the island's window (338 x 56 px, never activated, with the system's rules for an
//! island) becoming the Start panel's window (642 x 776, activated, with the keyboard, the text field, the menus, the glass of a
//! popup) and back, with `panel.rs`'s slot, closing rules and keyboard hand-back all rebuilt around a window that is also an island.
//! Nothing of that can be seen or tried from where this was written (no window may be shown), and a mistake in it would cost the user
//! the island, not only the panel. So the panel keeps its own window and everything that works: it is activated, takes the keyboard,
//! gives it back. What changed is its SIZE and its GLASS:
//!
//! * The panel's window is the GROWN rectangle: the panel's rectangle taken down to the island's bottom edge (the panel's top, the
//!   8 px gap, and the island's own row at the bottom). Its glass is a SHAPE inside that window (`GlassOptions::shape`, the way the
//!   middle island's glass is a shape inside its larger window), and every frame of the motion moves the shape and its corner radius
//!   (`glass::set_options`: one constant and one draw, no new picture of the screen) and the window's REGION with it (`hit::set_region`),
//!   so a click outside the visible glass goes to whatever lies below.
//! * The island's own glass is put away (`IslandGlass::set_hidden`: no shape, the tone frozen) for as long as the panel's glass stands
//!   in its place, and the island's window (that island only) is raised above the panel's and put back above it whenever the panel's
//!   activation has lifted it ([`keep_island_above`], from the panel's own 50 ms watch), so the logo stays where it is, is pressed
//!   where it is, and the eye sees ONE glass growing. The panel's wash (the dark or light tint over its glass, which the island's own
//!   glass does not have) comes in with the growth ([`ViewFrame::wash_alpha`]), so there is no step in the tone at either end. The island's window is never activated and its region stays its own rectangle: a click on the logo
//!   reaches the logo, whatever the panel's region is.
//! * THE ISLAND'S ROW STAYS (`Stays::RowAndField`, the Start panel): the logo and the search field in its place, as the bottom row of
//!   the grown glass. The field WIDENS with the glass, up to the row's right padding or to the pinned apps
//!   when the island holds them (they keep their place and take clicks; `grow_head.rs` has `pins_room`), and the weather, whose
//!   room it takes, fades out at the start of the growth and comes back at the end of the way home (`grow_head.rs`). The
//!   island's window is never activated, so it cannot take keys: the island does not draw its field meanwhile ([`island_fade`]) and
//!   the PANEL draws its own search field, the one with the keyboard, in the same place at the same size ([`ViewFrame::layout`]
//!   has the rectangle, `grow_head.rs` the numbers). A press on the field in the island's window (which lies over it and takes the
//!   pointer) gives the keyboard to the panel's field (`panel::focus_start_field`).
//! * THE HEADER (`Stays::RowAndField`). The account's picture and name, the gear and the power button, which the panel had at the
//!   bottom, stand in a header at the TOP of the panel, in the room the panel's field used to take, with a hairline under it
//!   (`grow_head.rs` has the numbers, `start_row.rs` draws it). The panel's own footer is not drawn while the glass is grown, so the panel
//!   is placed [`panel_size`] shorter and the content between the header and the island's row keeps the height it had.
//! * THE PLAIN FILL FOLLOWS THE ENGINE. Whether the panel paints its dense plain fill (a glass that is not there) or the thin wash over a
//!   running glass is decided in [`view_frame`] from the engine's own report at that frame, the same signal the clock waited for. The
//!   view's `PopupGlass` learns it from a watch every 50 ms; until it did, the first frames of the motion were an opaque dark box. A
//!   frame drawn with the plain fill while the clock runs is counted and the count is in the log line at the end of the motion.
//!
//! WHERE IT DOES NOT HAPPEN. The grown glass is as wide as the panel down to the island's row. Where another island begins inside that
//! width ([`fits`]: 1920 px wide at 125 %, 1366 or 1600 px at 100 %) the glass would lie under that island, so the panel opens the
//! ordinary way there (one info line says why). The glass engine's shape is one rectangle: no L-shaped glass.
//!
//! THE CLOCK. [`rf_win::dock::grow::Run`] (phase, clock, animate; pure and tested) is started when the panel's glass is RUNNING (at once
//! when the engine has none and is not working on one; and, as a net for an engine that neither runs nor fails, after
//! `grow::ARM_ENGINE_MAX_MS` = 1000 ms: the wait is for the engine's own signal, see `grow::arm_done`): until then the island's own glass is
//! still the visible one and the panel is only its own rectangle (with no wash), so the hand-over from one glass to the other happens at
//! the first frame of the motion, where they are the same rectangle with the same radius, not in the middle of it. With animations off
//! the wait is the same (for the glass, not for time) and the panel is whole in one frame; its closing is one frame too and the island
//! gets its glass back in the deadline before the window is hidden, like in every closing. The button pressed again during a closing
//! turns the clock round and keeps what the panel shows (`panel.rs` calls `on_reopen`, not `on_open`).
//!
//! THE WINDOW CALLS. `set_frameless`, the region and the raising of an island are made from the message loop with nothing of the app
//! borrowed (a task, or the body of the task that shows the window), as the notes in `host.rs` ask. The glass engine's `set_options` (also
//! of the island's glass, `set_hidden`) is a message to the engine's thread, not a window call, and is made where the state is.
//!
//! WHO DRIVES THE FRAMES. [`view_frame`], called by the panel's view from its `render`, reads the clock, queues the glass shape and the
//! region for that frame (one task of the message loop, never a window call from inside a render; nothing is queued when the frame is
//! the one already sent) and says whether another frame is wanted (`moving`): the view asks for one with `request_animation_frame`, so
//! the frames follow the display. The island's view asks [`island_fade`] the same way. When the motion has arrived nothing asks for
//! another frame. A DEADLINE task per motion (a timer at the motion's end plus 25 ms, replaced at every turn) applies the last frame
//! whatever the views did, ends the motion, and logs it, so the glass, the region and the island are right even if no frame is ever
//! drawn again (a hidden window, a stalled renderer). The close path has its own net: `finish` is called when the window is hidden and
//! gives the island its glass and the panel's window its region and frame back whether the deadline ran or not.
//!
//! LOG (info). `dock: grow start: ...` when the clock starts or turns, `dock: grow end: ... after N frames in M ms` when the motion has
//! arrived. N counts the frames the panel's view drew for the motion (about 14 for 220 ms on a 60 Hz display, 27 on 120 Hz). After the
//! end line nothing of this runs: no task, no frame request (the views ask for a frame only while `moving`), and the next line of this
//! kind comes with the next press.
//!
//! THE RIGHT ISLAND'S PANELS (`Stays::Row`, `Corner::BottomRight`, no field). The glass grows up and to the left from the island's
//! bottom right corner, which does not move. The island's WHOLE row stays as the bottom row of the grown glass: the network and volume
//! buttons, the clock, the bell and the tray strip are the island's own window (raised above the panel's, as the logo is for the
//! Start panel), so they are drawn where they were and keep working; nothing of the row fades. A hairline stands above the row
//! ([`ViewFrame::line_y`]) and the panel's content comes in over the second half of the motion and leaves first on closing, exactly as
//! the Start panel's. The panel's content is drawn in [`ViewFrame::area`], its own rectangle inside the glass (the narrow overflow
//! panel is lined up with the island's right edge, where it stands with the setting off). Each panel keeps the contents and the layout it has.
//!
//! * PRESSING A BUTTON OF THE ROW while a panel is open: the button of the open panel closes it; another button HANDS OVER. The hand-over
//!   is "close, then open" (the first shrinks into the island, the second grows out of it when the first has gone) and not one glass
//!   going from the one panel's size to the other's; why is in `rf_win::dock::grow_panels` (the rules: `press`), the sequencing is in
//!   `panel.rs` (`PanelHost::after`).
//! * THE ISLAND'S WIDTH CAN CHANGE while a panel is grown (a minute that changes the clock's width, an icon dragged between the
//!   overflow panel and the strip): the host's layout hands the new island to `panel::layout_applied`, which works the growth out again
//!   for the new rectangles and moves the panel's window; the corner it is anchored by does not move. (The left island holds its width
//!   instead, see `left.rs`: its gear and power button are placed for the width it had.)

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::*;
use rf_win::dock::grow::{self, Again, Arrival, Corner, FRect, Frame, Phase, Resize, Run, Shrink, Spec, Stays};
use rf_win::dock::grow_panels;
use rf_win::dock::hit;
use rf_win::dock::island;
use rf_win::dock::layout::{self, Rect};
use rf_win::dock::panel::{PanelId, Side};
use rf_win::glass::GlassOptions;

use super::backdrop::{self, IslandGlass};
use super::grow_head::{self, Layout};
use super::host::{self, Kind};
use crate::settings::Settings;

/// How a panel is grown: which island it grows out of and what of that island stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cfg {
    pub kind: Kind,
    pub stays: Stays,
}

/// Whether (and how) this panel grows out of its island right now. `kind` is the island the panel sits above. The Start panel grows out
/// of the left island (its whole row stays and the panel's field stands in it) when the setting is on and our own Start is; the right
/// island's panels grow out of the right island (the whole row stays) when the setting is on. The panels exist only while their own setting is on, so nothing else is
/// asked here.
pub fn config(id: PanelId, kind: Kind, cx: &App) -> Option<Cfg> {
    let s = cx.try_global::<Settings>()?;
    // Growing the Start glass hides its original window. In the shared island that would also hide the apps (issue 1939).
    if id == PanelId::START && host::leading_kind(cx) == Kind::Middle { return None; }
    stays_for(id, kind, s.dock_start_grow, s.dock_own_start).map(|stays| Cfg { kind, stays })
}

/// [`config`]'s rule, with the two settings as values (`grow`: "panels grow out of their islands"; `own_start`: our own Start).
fn stays_for(id: PanelId, kind: Kind, grow: bool, own_start: bool) -> Option<Stays> {
    if !grow {
        return None;
    }
    match kind {
        Kind::Left => (id == PanelId::START && own_start).then_some(Stays::RowAndField),
        // Every panel of the right island grows out of it, the panel of hidden tray icons too. (From 2026-11-16 to 2026-11-29 that
        // panel was a pop-up: a request that the DOCK should not grow when the tray opens was read as this island; it meant the
        // middle island.)
        Kind::Right => Some(Stays::Row),
        Kind::Middle => None,
    }
}

/// The panel that has a growth going on (open, shrinking back, or home with its window still there), if any.
pub fn current_id(cx: &App) -> Option<PanelId> {
    grow_ref(cx).map(|g| g.id)
}

/// How the growth of the panel `id` is configured, when one is going on.
pub fn cfg_of(id: PanelId, cx: &App) -> Option<Cfg> {
    grow_ref(cx).filter(|g| g.id == id).map(|g| g.cfg)
}

/// Whether this panel is the one that is growing (open, or shrinking back and not hidden yet).
pub fn active_for(id: PanelId, cx: &App) -> bool {
    grow_ref(cx).is_some_and(|g| g.id == id) || left_ref(cx).is_some_and(|g| g.id == id)
}

struct Grow {
    id: PanelId,
    /// The monitor whose dock the panel grows out of.
    mon: host::MonId,
    cfg: Cfg,
    spec: Spec,
    /// The life of the growth: its phase and its clock (pure, `rf_win::dock::grow::Run`; every decision of when is made there).
    run: Run,
    hwnd: isize,
    island: Rc<RefCell<IslandGlass>>,
    dark: bool,
    /// The monitor's scale: the panel window's logical px.
    scale: f32,
    /// How far the grown glass reaches below the panel's own rectangle (the gap and the island's row), device px.
    extra: i32,
    /// The panel's own rectangle inside the grown glass (screen coordinates, device px): where its view draws its content.
    content: Rect,
    /// Where the header, the content, the island's row and the panel's field stand in the glass, for a panel that gives up its own
    /// bottom row and draws a header and a field (`Stays::RowAndField`); `None` for one that keeps its own layout.
    head: Option<Layout>,
    shown_at: Instant,
    began: Instant,
    frames: u32,
    /// How many of those frames were drawn with the PLAIN fill (the engine did not report the glass as running at that frame): zero is
    /// what a good opening has; the count is logged at the end of the motion so a live run says whether the dark box came back.
    plain_frames: u32,
    /// The panel's window has asked to be told of its first frame, and has drawn it (see [`Grow::stands_in`]).
    asked: bool,
    drawn: bool,
    /// The last shape and radius queued for the window, and its area (to send the smaller glass before the smaller region).
    sent: Option<(FRect, f32)>,
    arm: Option<Task<()>>,
    deadline: Option<Task<()>>,
    /// The panel window's rectangle (device px, screen coordinates): the grown rectangle, and while the standing glass changes its
    /// size ([`Resize`]) the rectangle that holds it all the way. The glass's shape and the view's lengths are counted from its corner.
    window: Rect,
    /// The standing glass on its way to a new size (`spec.grown` is where it is going), and the task that ends it.
    resize: Option<Resize>,
    resize_end: Option<Task<()>>,
    /// This panel takes the place of another one that stands.
    glide: Option<Glide>,
    /// This is the panel whose place is being taken: the frame and the moment it stood at when the other one was asked for. It stays as
    /// it is until the new one's glass runs, then its content fades over the new glass and moves with it.
    left: Option<(Frame, u64)>,
}

/// These panels change height while open: animate their glass on a spring inside a still window instead of resizing the HWND per tick (issue 3295).
fn resizes_on_a_spring(id: PanelId) -> bool {
    id == super::panel::NOTIFICATIONS || id == PanelId::CONTROL_CENTRE
}

/// Reserve clipped transparent headroom above the Control Centre so opening a detail (including spring overshoot) avoids a Win32 window resize (issue 3295).
fn window_with_headroom(id: PanelId, grown: Rect, scale: f32, work_top: i32) -> Rect {
    if id != PanelId::CONTROL_CENTRE {
        return grown;
    }
    let room = layout::px(super::cc_model::detail_height(super::cc_model::DETAIL_USABLE_ROWS) + super::cc_model::GAP + 12.0, scale);
    Rect::new(grown.left, (grown.top - room).max(work_top), grown.right, grown.bottom)
}

/// The growth of the open panel, and the panel under it whose place it is taking ([`leave_standing`]).
#[derive(Default)]
struct GrowGlobal(Option<Grow>, Option<Grow>);

/// The glass of another panel this one takes over: where it stood, how fast its edges moved, and when this panel's clock started.
#[derive(Clone, Copy)]
struct Glide {
    from: Frame,
    vel: [f32; 4],
    began: Option<u64>,
}

impl Global for GrowGlobal {}

fn grow_ref(cx: &App) -> Option<&Grow> {
    cx.try_global::<GrowGlobal>()?.0.as_ref()
}

fn grow_mut(cx: &mut App) -> Option<&mut Grow> {
    if !cx.has_global::<GrowGlobal>() {
        return None;
    }
    cx.global_mut::<GrowGlobal>().0.as_mut()
}

/// The panel whose place the growing one is taking, while its window still stands.
fn left_ref(cx: &App) -> Option<&Grow> {
    cx.try_global::<GrowGlobal>()?.1.as_ref()
}

/// The growth of the panel `id`: the open one's, or the one's it is taking the place of.
fn grow_mut_of(id: PanelId, cx: &mut App) -> Option<&mut Grow> {
    if !cx.has_global::<GrowGlobal>() {
        return None;
    }
    let g = cx.global_mut::<GrowGlobal>();
    [g.0.as_mut(), g.1.as_mut()].into_iter().flatten().find(|g| g.id == id)
}

/// Whether the glass of the open panel `open` can become the panel `asked`'s: both keep the whole row of the same island, the open one
/// stands (it is not on its way home, and is not taking another one's place itself), and animations are on.
pub fn can_glide(open: PanelId, asked: PanelId, cx: &App) -> bool {
    let Some(g) = grow_ref(cx) else { return false };
    open != asked
        && crate::settings::animations()
        && left_ref(cx).is_none()
        && g.stands_on(open, host::active(cx))
        && g.cfg.stays == Stays::Row
        && g.run.phase == Phase::Running
        && !g.run.is_closing()
        && config(asked, g.cfg.kind, cx) == Some(g.cfg)
}

/// The open panel's glass stops where it is and stays for the panel that takes its place: the next [`prepare`] starts from it.
pub fn leave_standing(cx: &mut App) {
    let now = backdrop::now_ms();
    if !cx.has_global::<GrowGlobal>() {
        return;
    }
    let all = cx.global_mut::<GrowGlobal>();
    let Some(mut g) = all.0.take() else { return };
    g.left = Some((g.frame(now), now));
    g.arm = None;
    g.deadline = None;
    g.resize_end = None;
    all.1 = Some(g);
}

/// The other panel could not open grown after all: the one left standing is the growth again, to be put away as usual.
pub fn take_back(cx: &mut App) {
    if cx.has_global::<GrowGlobal>() {
        let all = cx.global_mut::<GrowGlobal>();
        if let Some(mut g) = all.1.take() {
            g.left = None;
            all.0 = Some(g);
        }
    }
}

/// The window of the panel left standing: it is kept above the new one's while its content fades.
pub fn left_window(cx: &App) -> Option<isize> {
    left_ref(cx).map(|g| g.hwnd)
}

/// The panel left standing goes: its content has faded, or the one in its place is going itself. The island's
/// glass stays away, it is the new panel's to give back.
fn let_go(cx: &mut App) {
    if !cx.has_global::<GrowGlobal>() {
        return;
    }
    let Some(g) = cx.global_mut::<GrowGlobal>().1.take() else { return };
    let (id, hwnd) = (g.id, g.hwnd);
    drop(g);
    // (a new panel that never came to its first frame: its glass must not stay held back)
    if let Some(new) = grow_ref(cx) {
        rf_win::glass::take_over(hwnd, new.hwnd);
    }
    super::panel::hide_left_behind(id, cx);
    plain_window_later(hwnd, cx);
}

/// The window gets its region and its system frame back, unless a growth has it again by then.
fn plain_window_later(hwnd: isize, cx: &mut App) {
    cx.spawn(async move |cx| {
        let reopened = cx.update(|cx| grow_ref(cx).is_some_and(|g| g.hwnd == hwnd) || left_ref(cx).is_some_and(|g| g.hwnd == hwnd));
        if !reopened {
            grow::clear_region(hwnd);
            grow::set_frameless(hwnd, false);
        }
    })
    .detach();
}

/// The window of a panel that took another one's place: it may grow and never shrinks while the panel is open. A smaller window gives
/// the glass new, empty buffers, and that was a flash at the very end of the movement (the user, 2026-12-30). The room left over is
/// outside the window's region: nothing is drawn there and a click goes to what lies under it.
fn hold_window(need: Rect, prev: Rect) -> Rect {
    union(need, prev)
}

/// The smallest rectangle that holds both.
fn union(a: Rect, b: Rect) -> Rect {
    Rect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom))
}

/// Runs `job` from the message loop, outside any update of the app (every call that touches a window, a region or the glass engine is
/// made there: see the notes at the top of `host.rs`).
fn later(cx: &App, job: impl FnOnce() + 'static) {
    cx.foreground_executor()
        .spawn(async move {
            job();
        })
        .detach();
}

fn screen_rect(r: FRect) -> Rect {
    Rect::new(r[0].floor() as i32, r[1].floor() as i32, (r[0] + r[2]).ceil() as i32, (r[1] + r[3]).ceil() as i32)
}

// ---------------------------------------------------------------- what a frame sends

/// What one frame sends to the window: its region and its glass.
struct Push {
    hwnd: isize,
    dark: bool,
    parts: Vec<hit::Part>,
    shape: FRect,
    radius: f32,
    /// The glass got bigger than the last one sent: the region goes first, so the system never clips a glass that has just grown; for
    /// a smaller one the glass goes first and the region follows.
    growing: bool,
}

impl Push {
    fn run(self) {
        let glass = || {
            rf_win::glass::set_options(
                self.hwnd,
                GlassOptions { dark: self.dark, radius_px: Some(self.radius), cut_corners: true, shape: Some(self.shape), shadow: None, notch_ear: None },
            )
        };
        if self.growing {
            hit::set_region(self.hwnd, &self.parts);
            glass();
        } else {
            glass();
            hit::set_region(self.hwnd, &self.parts);
        }
    }
}

impl Grow {
    /// Whether this is the growth of the panel `id` out of the dock of the monitor `mon`.
    fn stands_on(&self, id: PanelId, mon: host::MonId) -> bool {
        self.id == id && self.mon == mon
    }

    /// Whether the panel's window shows the island's ground, so that the island draws none of its own. A glass that runs has been
    /// presented already (the clock waited for it). Without one (a solid dock) the fill is the panel's own first frame: with the island's
    /// gone as the clock started, the row stood on nothing for a frame.
    fn stands_in(&self, glass_up: bool) -> bool {
        self.run.phase == Phase::Running && (glass_up || self.drawn)
    }

    fn frame(&self, now: u64) -> Frame {
        if let Some((f, _)) = self.left {
            return f;
        }
        let mut f = self.spec.at(self.run.s_at(now));
        if let Some(g) = &self.glide {
            match g.began {
                // (its glass is still starting: it waits where the other panel's stands)
                None => f = Frame { s: 1.0, u: 1.0, content: 0.0, ..g.from },
                Some(t) => f.content *= grow::glide_in(now.saturating_sub(t)),
            }
        }
        // (the standing glass on its way to a new size: the motion's own frame is the grown glass, which is where it is going)
        if let Some(r) = &self.resize {
            f.rect = grow::glass_in(r.glass(self.spec.grown, now).0, self.window);
            f.radius = f.radius.min(f.rect[2].min(f.rect[3]) / 2.0).max(0.0);
        }
        f
    }

    /// A frame's glass in the panel window's own coordinates: x, y, w, h.
    fn in_window(&self, f: &Frame) -> FRect {
        [f.rect[0] - self.window.left as f32, f.rect[1] - self.window.top as f32, f.rect[2], f.rect[3]]
    }

    /// The frame as a thing to send, or `None` when it is the one already sent.
    fn plan_send(&mut self, f: &Frame) -> Option<Push> {
        let shape = self.in_window(f);
        if self.sent == Some((shape, f.radius)) {
            return None;
        }
        let area = |s: &FRect| s[2] * s[3];
        let growing = self.sent.is_none_or(|(old, _)| area(&shape) >= area(&old));
        self.sent = Some((shape, f.radius));
        let parts = hit::parts(shape, f.radius, &[], self.window.width(), self.window.height());
        Some(Push { hwnd: self.hwnd, dark: self.dark, parts, shape, radius: f.radius, growing })
    }
}

// ---------------------------------------------------------------- starting

/// What `panel.rs` knows when a panel that grows is opened.
pub struct Prep {
    pub id: PanelId,
    pub cfg: Cfg,
    pub side: Side,
    /// The island's visible glass and the panel's content rectangle (`rf_win::dock::panel::place`), device px, screen coordinates.
    pub island_glass: Rect,
    pub panel: Rect,
    pub hwnd: isize,
    pub island: Rc<RefCell<IslandGlass>>,
    pub dark: bool,
    /// The monitor's scale (the panel's lengths are in it; the island's are in dock units).
    pub scale: f32,
}

/// Whether the grown glass of a panel that grows out of `cfg.kind`'s island would NOT lie under another island. The grown glass is as
/// wide as the panel all the way down to the island's row, so on a screen where the next island begins inside that width (a 1920 px
/// wide screen at 125 %, a 1366 or 1600 px wide one at 100 %) it would sit behind that island's first icons, tint what the island's own
/// glass shows and take its clicks. Such a panel does not grow: it opens the ordinary way, a stand-alone pop-up above the island with
/// its own 120 ms easing, exactly as with the setting off. Logged (once for each opening).
pub fn fits(cfg: Cfg, island_glass: Rect, panel: Rect, scale: f32, cx: &App) -> bool {
    let grown = grow::grown_rect(island_glass, panel);
    let margin = layout::px(rf_win::dock::panel::GAP, scale);
    let kinds: Vec<Kind> = [Kind::Left, Kind::Middle, Kind::Right].into_iter().filter(|k| *k != cfg.kind).collect();
    // (an island with no glass rectangle yet is an empty one, which is no island)
    let others: Vec<Rect> = kinds.iter().map(|k| host::visible_glass_rect(*k, cx).unwrap_or_default()).collect();
    match grow_panels::grown_if_clear(island_glass, panel, cfg_corner(cfg), &others, margin) {
        Ok(_) => true,
        Err(grow_panels::Blocked::CornerMoves) => {
            log::info!("dock: grow skipped: the panel is not lined up with its island's edge on this screen; it opens as an ordinary pop-up");
            false
        }
        Err(grow_panels::Blocked::ReachesIsland(i)) => {
            let (kind, other) = (kinds[i], others[i]);
            log::info!(
                "dock: grow skipped: the grown glass ({}x{} px) would lie under the {kind:?} island ({}x{} px at {},{}); the panel opens as an ordinary pop-up",
                grown.width(),
                grown.height(),
                other.width(),
                other.height(),
                other.left,
                other.top
            );
            false
        }
    }
}

/// The width (logical px) the Start panel has before its grown glass would reach the next island, by the rule of [`fits`]: its tiles
/// give way a little to stay inside it (`startpage::narrowed`, issue 5446). `None` where the panel does not grow out of the left
/// island whatever its width (the setting is off, a dock at the side, Start in the middle) or no island stands to the right.
pub fn start_room(cx: &App) -> Option<f32> {
    config(PanelId::START, Kind::Left, cx)?;
    if host::vertical(cx) || host::start_in_middle(cx) {
        return None;
    }
    let (scale, _) = host::monitor_work(cx)?;
    let left = host::visible_glass_rect(Kind::Left, cx)?.left;
    let next = [Kind::Middle, Kind::Right]
        .into_iter()
        .filter_map(|k| host::visible_glass_rect(k, cx))
        .filter(|r| r.width() > 0 && r.height() > 0 && r.left > left)
        .map(|r| r.left)
        .min()?;
    Some((next - layout::px(rf_win::dock::panel::GAP, scale) - left) as f32 / scale)
}

/// The corner of its island a panel's growth is anchored by.
fn cfg_corner(cfg: Cfg) -> Corner {
    match cfg.kind {
        Kind::Right => Corner::BottomRight,
        Kind::Left | Kind::Middle => Corner::BottomLeft,
    }
}

/// The size (logical px) a panel that grows is placed with, from the size it would have as an ordinary panel: one that draws a header
/// and a field (the Start panel) gives up its own bottom row (the island's row is its bottom row, its account, gear and power button
/// are in the header, `grow_head.rs`), so its content area keeps the height it had and the glass is one row shorter. The others keep
/// their size.
pub fn panel_size(cfg: Cfg, size: (f32, f32)) -> (f32, f32) {
    match cfg.stays {
        Stays::RowAndField => (size.0, grow::height_without_own_row(size.1)),
        Stays::Row => size,
    }
}

/// Sets up (or, for a panel that is already growing or shrinking, updates) the growth of a panel that is being opened, and returns the
/// panel window's rectangle: the grown rectangle. `None` when there is no layout yet; the panel then opens as an ordinary one.
/// Opening it again while it is closing keeps the clock where it is and turns it round.
pub fn prepare(p: Prep, cx: &mut App) -> Option<Rect> {
    let unit = host::side_unit(cx)?;
    let spec = Spec::new(p.island_glass, p.panel, Corner::from(p.side), layout::radius() * unit, layout::panel_radius() * p.scale);
    let grown = spec.grown;
    let extra = grown.bottom - p.panel.bottom;
    // (the Start panel is as wide as its glass; a narrow panel of the right island is lined up with the island's right edge in a glass as wide as the island)
    let content = super::panel::grown_content(p.id, grown, p.panel, p.side);
    let mon = host::active(cx);
    // (the pinned apps that are not running stand at the left island's right end: the field stops before them, so they stay usable)
    let pins_room = host::left_island_on(mon, cx).map_or(0.0, |l| super::left::pins_extra(l.read(cx).pins()));
    // (the island's search may be a round button: the panel's field starts at its size, left.rs's `button`)
    let button = host::vertical(cx) || super::plan::shown_search(host::content_on(mon, cx).search) == Some(rf_win::dock::monitors::Search::Button);
    let field_units = if button { super::plan::SEARCH_BUTTON } else { super::plan::SEARCH_W };
    let head = (p.cfg.stays == Stays::RowAndField).then(|| grow_head::layout_with_field(p.island_glass, p.panel, grown, unit, p.scale, pins_room, field_units));
    let animate = crate::settings::animations();
    let now = backdrop::now_ms();
    let work_top = host::monitor_work(cx).map_or(grown.top, |(_, w)| w.top);
    let base_window = window_with_headroom(p.id, grown, p.scale, work_top);
    // WHY the monitor too (issue 1842): a press on the clock of ANOTHER monitor is a click outside the open calendar, which starts to
    // shrink, and the click that follows found it shrinking and turned it round, with the first monitor's island and scale. From a
    // 125 % display to a 100 % one its content came out 0.8 of its width. There it is a new growth, out of the island pressed.
    if let Some(g) = grow_mut(cx)
        && g.stands_on(p.id, mon)
    {
        // already there (the second look after the view has opened, or the button pressed again during a closing): the rectangles may
        // have moved, the clock is kept
        let was = g.spec.grown;
        // (the glass as it is drawn now, and how fast its edges move, before anything changes)
        let glass_now = g.frame(now).rect;
        let vel_now = g.resize.map_or([0.0; 4], |r| r.glass(was, now).1);
        let waiting_from = g.glide.filter(|_| g.run.phase == Phase::Arming).map(|g| g.from.rect);
        let standing = g.run.phase == Phase::Running && !g.run.is_closing() && !g.run.moving(now);
        g.spec = spec;
        // (the display's scale can be changed while the panel stands)
        g.scale = p.scale;
        g.extra = extra;
        g.content = content;
        g.head = head;
        g.dark = p.dark;
        g.sent = None;
        // A standing panel whose size changed: the glass goes there on a spring, in a window that holds it all the way (see `Resize`).
        // The same size asked again while it is under way (the island's layout looked at again) changes nothing.
        let mut resize_for = None;
        let glided = g.glide.is_some();
        let held = |need: Rect, prev: Rect| {
            if glided {
                hold_window(need, prev)
            } else if p.id == PanelId::CONTROL_CENTRE {
                Rect::new(need.left, prev.top.min(need.top), need.right, need.bottom)
            } else {
                need
            }
        };
        if let Some(from) = waiting_from {
            g.window = union(base_window, Resize::window(from, grown));
        } else if animate && standing && (resizes_on_a_spring(p.id) || g.resize.is_some()) {
            if grown != was {
                let r = Resize::start(glass_now, vel_now, grown, now);
                g.window = held(Resize::window(glass_now, grown), g.window);
                g.resize = Some(r);
                resize_for = Some(r.remaining_ms(now));
                log::info!("dock: grow resize: {}x{} -> {}x{} px on a spring, {} ms", was.width(), was.height(), grown.width(), grown.height(), r.remaining_ms(now));
            } else if g.resize.is_none() {
                g.window = held(grown, g.window);
            }
        } else {
            g.resize = None;
            g.resize_end = None;
            g.window = held(grown, g.window);
        }
        let window = g.window;
        if let Again::TurnedBack { from, remaining_ms } = g.run.reopen(now, animate) {
            log::info!("dock: grow start: turned back to opening from s={from:.2}, {remaining_ms} ms to go");
            schedule_deadline(remaining_ms, cx);
        }
        if let Some(ms) = resize_for {
            schedule_resize_end(ms, cx);
            // (deferred: this runs inside the panel view's own update, when its list has changed, and a view cannot be updated while
            // it is being updated; the first try of this in a test dock ended in exactly that panic)
            cx.defer(nudge_views);
        }
        return Some(window);
    }
    // Another panel stands and this one takes its place: its glass starts as that one's, in a window that holds both.
    let glide = left_ref(cx).and_then(|g| {
        let (from, since) = g.left?;
        Some(Glide { from, vel: g.resize.map_or([0.0; 4], |r| r.glass(g.spec.grown, since).1), began: None })
    });
    if glide.is_some() {
        // (its glass is made and drawn unseen, and comes in the frame the other one's goes: `start_clock`)
        rf_win::glass::hold(p.hwnd);
    }
    let window = glide.map_or(base_window, |g| union(base_window, Resize::window(g.from.rect, grown)));
    if glide.is_none() {
        // (a growth of another panel that was left behind gives the island its glass back first)
        release(cx);
    }
    cx.default_global::<GrowGlobal>().0 = Some(Grow {
        id: p.id,
        mon,
        cfg: p.cfg,
        spec,
        run: Run::new(animate),
        hwnd: p.hwnd,
        island: p.island,
        dark: p.dark,
        scale: p.scale,
        extra,
        content,
        head,
        shown_at: Instant::now(),
        began: Instant::now(),
        frames: 0,
        plain_frames: 0,
        asked: false,
        drawn: false,
        sent: None,
        arm: None,
        deadline: None,
        window,
        resize: None,
        resize_end: None,
        glide,
        left: None,
    });
    Some(window)
}

/// One timer per change of size: when the spring has come to rest (and a little over) the glass is the new size, and the window, which
/// held both sizes meanwhile, is placed again as the grown rectangle alone. Whether or not a view drew the frames in between.
fn schedule_resize_end(remaining_ms: u32, cx: &mut App) {
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(u64::from(remaining_ms) + DEADLINE_SLACK_MS)).await;
        cx.update(end_resize);
    });
    if let Some(g) = grow_mut(cx) {
        g.resize_end = Some(task);
    }
}

fn end_resize(cx: &mut App) {
    let now = backdrop::now_ms();
    let Some(g) = grow_mut(cx) else { return };
    let Some(r) = g.resize else { return };
    if !r.done(now) {
        // (a change in mid flight started a new spring: wait for that one)
        schedule_resize_end(r.remaining_ms(now), cx);
        return;
    }
    g.resize = None;
    g.resize_end = None;
    g.sent = None;
    let id = g.id;
    // (the window is placed as the grown rectangle: `panel.rs` asks `prepare` again, which now has nothing under way)
    cx.defer(move |cx| super::panel::place_again(id, cx));
    nudge_views(cx);
}

/// Whether this panel is on its way back into its island right now: the button pressed now is a REVERSAL of the motion (the panel keeps
/// what it shows: the typed text, the page), not a new opening.
pub fn is_closing(id: PanelId, cx: &App) -> bool {
    let mon = host::active(cx);
    grow_ref(cx).is_some_and(|g| g.stands_on(id, mon) && g.run.is_closing())
}

/// Called from the task that shows the panel's window, BEFORE it is shown: what to do (outside any update of the app, the window calls
/// of it are the message loop's) so that the window cuts its own corners from now on and its region is the island's rectangle (or
/// wherever the glass is, when this is a turn round): the window never shows as a whole for a frame. `None`: no growth.
pub fn before_show(cx: &mut App) -> Option<impl FnOnce() + use<>> {
    let now = backdrop::now_ms();
    let g = grow_mut(cx)?;
    let hwnd = g.hwnd;
    let f = g.frame(now);
    let send = g.plan_send(&f);
    Some(move || {
        grow::set_frameless(hwnd, true);
        if let Some(send) = send {
            send.run();
        }
    })
}

/// After the panel's window was moved while it is open (its height changed, the island's rectangle changed): what to do, outside any
/// update of the app, so that the window's region and the glass's shape are in the new window's coordinates at once and not with the
/// view's next frame. `None`: no growth.
pub fn after_move(cx: &mut App) -> Option<impl FnOnce() + use<>> {
    let now = backdrop::now_ms();
    let g = grow_mut(cx)?;
    let f = g.frame(now);
    let send = g.plan_send(&f)?;
    Some(move || send.run())
}

/// The island's window (the one the glass grows out of): to be raised above the panel's after the panel is in front, so that the logo
/// (or the island's row) is drawn over the grown glass and takes its clicks. Only that island: the others are not under the glass
/// (`fits`) and are none of the growth's business (the app menu, the hover preview and the tray tip stay where they are in the order).
/// The caller raises it (`rf_win::dock::island::raise`) outside any update of the app.
pub fn island_to_raise(cx: &App) -> Option<isize> {
    let g = grow_ref(cx)?;
    host::island_window_on(g.mon, g.cfg.kind, cx).map(|(_, hwnd)| hwnd)
}

/// Puts the island back above the panel when something has put the panel above it: the activation of a topmost window raises it over
/// the other topmost windows (a native menu or dialog of the panel returning, the panel taken back by a click, a reversal). A look at
/// the order first, so that nothing is sent while the island is where it belongs. Called from the panel's own watch (every 50 ms while
/// it is open); the raising is a message-loop task like every window call.
pub fn keep_island_above(cx: &App) {
    let Some(g) = grow_ref(cx) else { return };
    let Some((_, isl)) = host::island_window_on(g.mon, g.cfg.kind, cx) else { return };
    if island::is_above(g.hwnd, isl) {
        later(cx, move || island::raise(isl));
    }
}

/// The panel is on the screen and its glass has been asked for: the clock starts when the glass runs (`grow::arm_done`: or at once when
/// the engine has none and is not working on one; or after `grow::ARM_ENGINE_MAX_MS` for an engine that neither runs nor fails; with
/// animations off too: the wait is for the glass and not for any motion, so that the island's own glass is not put away while the
/// panel's is still starting; or at once when the glass is running already: a turn round).
pub fn shown(cx: &mut App) {
    let Some(g) = grow_mut(cx) else { return };
    g.shown_at = Instant::now();
    if g.run.phase != Phase::Arming {
        return;
    }
    let hwnd = g.hwnd;
    if glass_running(hwnd) {
        start_clock(cx);
        return;
    }
    let task = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(8)).await;
            if cx.update(arm_step) {
                break;
            }
        }
    });
    if let Some(g) = grow_mut(cx) {
        g.arm = Some(task);
    }
}

fn glass_running(hwnd: isize) -> bool {
    matches!(rf_win::glass::state(hwnd), rf_win::glass::GlassState::Running)
}

/// What the engine says about the panel's window now. (`attach_with` has put "starting" in the table by the time the panel's view has
/// handled `on_shown`, which is before `shown` runs, so "off" here is a window the engine refused or lost, not one it has not met yet.)
fn engine(hwnd: isize) -> grow::Engine {
    use rf_win::glass::GlassState;
    match rf_win::glass::state(hwnd) {
        GlassState::Running => grow::Engine::Running,
        GlassState::Starting => grow::Engine::Starting,
        GlassState::Off | GlassState::Failed(_) => grow::Engine::Gone,
    }
}

/// One look of the wait for the panel's glass. True when the wait is over.
fn arm_step(cx: &mut App) -> bool {
    let Some(g) = grow_ref(cx) else { return true };
    if g.run.phase != Phase::Arming {
        return true;
    }
    if grow::arm_done(engine(g.hwnd), g.shown_at.elapsed().as_millis() as u64) {
        start_clock(cx);
        return true;
    }
    false
}

/// The glass runs: the clock starts, the island's glass is put away (the panel's glass has the island's rectangle and radius at this
/// first frame, and no wash yet: `Run::wash_alpha`), and both views draw for it.
fn start_clock(cx: &mut App) {
    let now = backdrop::now_ms();
    let Some(g) = grow_mut(cx) else { return };
    let mut resize_ms = None;
    let rem = if let Some(glide) = &mut g.glide {
        glide.began = Some(now);
        let r = Resize::start(glide.from.rect, glide.vel, g.spec.grown, now);
        g.run.start_grown(now);
        g.resize = Some(r);
        resize_ms = Some(r.remaining_ms(now));
        0
    } else {
        g.run.start(now)
    };
    g.began = Instant::now();
    g.frames = 0;
    g.plain_frames = 0;
    g.arm = None;
    g.island.borrow_mut().set_hidden(true);
    let (a, b) = (g.glide.map_or(g.spec.island, |g| screen_rect(g.from.rect)), g.spec.grown);
    log::info!(
        "dock: grow start: opening, {rem} ms (animations {}), engine {:?}, glass {}x{} -> {}x{} px, waited {:?} for the glass",
        if g.run.animate { "on" } else { "off" },
        engine(g.hwnd),
        a.width(),
        a.height(),
        b.width(),
        b.height(),
        g.shown_at.elapsed()
    );
    schedule_deadline(rem, cx);
    if let Some(ms) = resize_ms {
        schedule_resize_end(ms, cx);
        // The one step from glass to glass, then the first panel's content fades over the new glass and its window goes.
        if let (Some(old), Some(new)) = (left_ref(cx).map(|g| g.hwnd), grow_ref(cx).map(|g| g.hwnd)) {
            rf_win::glass::take_over(old, new);
        }
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(grow::GLIDE_OUT_MS + LET_GO_SLACK_MS)).await;
            cx.update(|cx| {
                if left_ref(cx).is_some_and(|g| g.left.is_some_and(|(_, since)| since <= now)) {
                    let_go(cx);
                }
            });
        })
        .detach();
    }
    nudge_views(cx);
}

/// How long after its fade the window of a panel whose place is taken goes (ms): its last frame, with nothing on it, is drawn by then.
const LET_GO_SLACK_MS: u64 = 30;

/// How long after a motion's end the deadline looks at it (ms): the last frame is applied and the motion ended then, whether or not a
/// view drew it.
const DEADLINE_SLACK_MS: u64 = 25;

/// How long after a closing motion's end the window is hidden (ms): after the deadline has given the island its glass back, which the
/// engine needs a frame or two to draw. The two glasses stand in the same rectangle meanwhile and the panel's wash is gone by then.
const WINDOW_STAYS_MS: u32 = 60;

/// One timer per motion: at its end (and a little over) the last frame is applied and the motion is ended, whether or not a view drew it.
fn schedule_deadline(remaining_ms: u32, cx: &mut App) {
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(u64::from(remaining_ms) + DEADLINE_SLACK_MS)).await;
        cx.update(settle);
    });
    if let Some(g) = grow_mut(cx) {
        g.deadline = Some(task);
    }
}

/// The deadline: if the motion has arrived, applies its last frame and ends it (the island gets its glass back when it came home);
/// if not (a clock that ran late), waits for the rest.
fn settle(cx: &mut App) {
    let now = backdrop::now_ms();
    let Some(g) = grow_mut(cx) else { return };
    let opening = match g.run.settle(now) {
        Arrival::Idle => return,
        Arrival::Late { remaining_ms } => {
            schedule_deadline(remaining_ms, cx);
            return;
        }
        Arrival::Opened => true,
        Arrival::Home => false,
    };
    let f = g.frame(now);
    let send = g.plan_send(&f);
    log::info!(
        "dock: grow end: {} finished after {} frames in {:?}, {} of them with the plain fill",
        if opening { "opening" } else { "closing" },
        g.frames,
        g.began.elapsed(),
        g.plain_frames
    );
    g.deadline = None;
    if !opening {
        // home: the island's glass is back (same rectangle, same radius as the panel's now, and no wash on it), the field is the island's again
        g.island.borrow_mut().set_hidden(false);
    }
    if let Some(send) = send {
        later(cx, move || send.run());
    }
    if opening {
        // (also when no view drew a frame)
        if let Some(g) = grow_mut(cx) {
            g.drawn = true;
        }
        keep_island_above(cx);
    }
    nudge_views(cx);
}

fn nudge_views(cx: &mut App) {
    if let Some(v) = super::panel::view(cx) {
        v.update(cx, |_, cx| cx.notify());
    }
    if let Some(l) = super::panel::left_view(cx) {
        l.update(cx, |_, cx| cx.notify());
    }
    // the right island (its fill is not drawn while its glass has grown) and the right island's panel that is growing
    // (deferred: the press that started this may come from the right island's own key handler, and an entity cannot be updated while it
    // is being updated)
    if let Some(r) = host::right_island_on(host::active(cx), cx) {
        cx.defer(move |cx| {
            r.update(cx, |_, cx| cx.notify());
        });
    }
    if let Some(id) = current_id(cx) {
        super::panel::redraw(id, cx);
    }
    // (the panel whose place is being taken fades on the same clock)
    if let Some(id) = left_ref(cx).map(|g| g.id) {
        super::panel::redraw(id, cx);
    }
}

// ---------------------------------------------------------------- closing

// (the end of a motion that was cut short is logged by `release`)

/// The panel is being put away: the clock turns towards the island. Returns how long the window must stay, ms (0: it may go at once),
/// `None` when no growth is going on. A panel that closes before its glass ever came (still waiting) has nothing to shrink. With
/// animations off the clock arrives at once, and the island still gets its glass back in the deadline before the window goes, like in
/// every closing.
pub fn begin_close(cx: &mut App) -> Option<u32> {
    let_go(cx);
    let now = backdrop::now_ms();
    let g = grow_mut(cx)?;
    match g.run.begin_close(now) {
        Shrink::Nothing => {
            g.arm = None;
            g.deadline = None;
            Some(0)
        }
        Shrink::Shrinking { from, remaining_ms } => {
            log::info!("dock: grow start: closing from s={from:.2}, {remaining_ms} ms{}", if g.run.animate { "" } else { " (animations off)" });
            // (a change of size that was under way is over: the glass goes home from the size it was going to; the window stays as it is)
            g.resize = None;
            g.resize_end = None;
            g.began = Instant::now();
            g.frames = 0;
            schedule_deadline(remaining_ms, cx);
            nudge_views(cx);
            Some(remaining_ms + WINDOW_STAYS_MS)
        }
    }
}

/// The panel goes at once (another panel takes its place, the layout changed, a full-screen program came): no motion, the island has its
/// glass, the window has its region and its frame back. Called BEFORE the window is hidden where the order is ours (the engine is told
/// to draw the island's glass first).
pub fn abort(cx: &mut App) {
    release(cx);
}

/// The panel's window has been hidden: the island has its glass (it has, since the deadline: this is the net for a deadline that never
/// ran), the window its region and its system frame (the next opening, grown or not, starts from a plain window), the state is gone.
pub fn finish(id: PanelId, cx: &mut App) {
    // (only the growth of this panel: a panel that was handed over to has started its own growth by now, which is not this window's)
    if grow_ref(cx).is_some_and(|g| g.id == id) {
        release(cx);
    }
}

fn release(cx: &mut App) {
    let_go(cx);
    if !cx.has_global::<GrowGlobal>() {
        return;
    }
    let Some(g) = cx.global_mut::<GrowGlobal>().0.take() else { return };
    // (only a motion that was still going is "cut short"; one that the deadline has ended, or an opened panel that is put away, is not)
    if g.run.moving(backdrop::now_ms()) {
        log::info!("dock: grow end: cut short after {} frames in {:?}", g.frames, g.began.elapsed());
    }
    g.island.borrow_mut().set_hidden(false);
    let hwnd = g.hwnd;
    // (the tasks go with the state)
    drop(g);
    plain_window_later(hwnd, cx);
    nudge_views(cx);
}

// ---------------------------------------------------------------- what the views ask

/// What the panel's view draws for one frame, in the window's logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewFrame {
    /// The opacity of the header and the pages.
    pub content: f32,
    /// The opacity of the panel's search field in the island's row: 0 while the island's own field is still the one seen, 1 from the
    /// moment the glass runs (the island's field is put away in the same frame, see [`island_fade`]).
    pub field_alpha: f32,
    /// The glass's own progress, 0 (the island) to 1 (the grown panel): the field in the island's row widens by it
    /// (`grow_head::Layout::field_width`).
    pub grow: f32,
    /// The glass's rectangle and radius: what the plain fill is drawn in (over the glass, or alone when the glass is not there).
    pub wash: FRect,
    pub wash_radius: f32,
    /// How opaque that fill is: it comes in with the growth (the island's own glass has none), see `Run::wash_alpha`.
    pub wash_alpha: f32,
    /// The fill is the PLAIN one (the glass is not there). Decided from the engine's own report at this frame (`Run::wash`), not from
    /// the view's belief, which is up to 50 ms late: see there for the dark first frame that came of it.
    pub plain: bool,
    /// The height of the grown glass below the panel's own rectangle (the gap and the island's row): the view leaves it empty.
    pub extra_bottom: f32,
    /// The panel's own rectangle inside the window (x, y, w, h): its view draws its content there. For a panel as wide as its glass that
    /// is the window above the island's row; the narrow overflow panel is lined up with the island's right edge.
    pub area: FRect,
    /// The hairline above the island's row (the whole row stays, for both kinds): its y in the window. It comes in with `content`.
    pub line_y: Option<f32>,
    /// Where the header, the content, the island's row and the panel's field stand, when the panel has given up its own bottom row
    /// and draws a header and a field (the Start panel): the view draws the header (with `content` as its opacity) and the field
    /// there, and no bottom row of its own.
    pub layout: Option<Layout>,
    /// Another frame is wanted.
    pub moving: bool,
}

/// The panel view's frame, and the sending of the glass's shape and the window's region for it. `None`: no growth is going on, the
/// view draws as an ordinary panel. Called from `render`: it queues the sending, it does not touch a window. Whether the glass is there
/// is read from the engine here (a lookup in a table behind a lock, once for each frame drawn).
pub fn view_frame(id: PanelId, window: &mut Window, cx: &mut App) -> Option<ViewFrame> {
    let now = backdrop::now_ms();
    // how far the change from one panel to the other is, and where the glass both stand on is now
    let taking = left_ref(cx).and_then(|_| grow_ref(cx)).and_then(|n| Some((now.saturating_sub(n.glide?.began?), n.frame(now).rect)));
    let g = grow_mut_of(id, cx)?;
    let leaves = g.left.is_some();
    let mut f = g.frame(now);
    if let (true, Some((ms, glass))) = (leaves, taking) {
        // (inside its own window, which does not change any more)
        f.rect = grow::glass_in(glass, g.window);
        f.content *= grow::glide_out(ms);
    }
    let resizing = g.resize.is_some() || leaves;
    let fading = leaves || g.glide.is_some_and(|g| g.began.is_some_and(|t| now.saturating_sub(t) < grow::GLIDE_IN_MS));
    let moving = g.run.moving(now) || resizing || fading;
    if g.run.moving(now) {
        g.frames += 1;
    }
    let running = g.run.phase == Phase::Running;
    let mut wash = g.run.wash(f.u, glass_running(g.hwnd));
    if let Some((ms, _)) = taking {
        // (one tint on the glass all the way: what the leaving panel gives up the new one takes)
        let old = grow::glide_out(ms);
        wash.alpha *= if leaves { old } else { 1.0 - old };
    }
    if running && wash.plain {
        g.plain_frames += 1;
    }
    if running && !std::mem::replace(&mut g.asked, true) {
        // (called when the frame drawn now is on the screen)
        window.on_next_frame(move |_, cx| {
            if let Some(g) = grow_mut(cx).filter(|g| g.id == id) {
                g.drawn = true;
                // (deferred: this window is being updated, and the panel's redraw goes through it)
                cx.defer(nudge_views);
            }
        });
    }
    let scale = g.scale.max(0.1);
    let origin = (g.window.left as f32, g.window.top as f32);
    let logical = |r: FRect| [(r[0] - origin.0) / scale, (r[1] - origin.1) / scale, r[2] / scale, r[3] / scale];
    // The panel's own rectangle. While the glass goes to a new size its content goes with the glass: the edges of the rectangle that
    // are the glass's edges are where the glass's are at this frame, so the header stays at the glass's top all the way.
    let mut area = [g.content.left as f32, g.content.top as f32, g.content.width() as f32, g.content.height() as f32];
    if resizing {
        let to = g.spec.grown;
        let (d_left, d_top, d_right) = (f.rect[0] - to.left as f32, f.rect[1] - to.top as f32, f.rect[0] + f.rect[2] - to.right as f32);
        if g.content.left == to.left {
            area[0] += d_left;
            area[2] -= d_left;
        }
        if g.content.right == to.right {
            area[2] += d_right;
        }
        if g.content.top == to.top {
            area[1] += d_top;
            area[3] -= d_top;
        }
        area[2] = area[2].max(0.0);
        area[3] = area[3].max(0.0);
    }
    let vf = ViewFrame {
        content: if running { f.content } else { 0.0 },
        field_alpha: if running { 1.0 } else { 0.0 },
        grow: if running { f.u } else { 0.0 },
        wash: logical(f.rect),
        wash_radius: f.radius / scale,
        wash_alpha: wash.alpha,
        plain: wash.plain,
        extra_bottom: g.extra as f32 / scale,
        area: logical(area),
        line_y: Some((g.spec.island.top - g.window.top) as f32 / scale),
        layout: g.head,
        moving,
    };
    // (the leaving panel's glass is not seen any more, and its region stays)
    let send = if leaves { None } else { g.plan_send(&f) };
    if let Some(send) = send {
        later(cx, move || send.run());
    }
    Some(vf)
}

/// The panel's glass shape for the moment its glass is attached: x, y, w, h in the window's device px, and the radius. `None` when the
/// panel does not grow.
pub fn shape_for_attach(id: PanelId, cx: &App) -> Option<(FRect, f32)> {
    let g = grow_ref(cx).filter(|g| g.id == id)?;
    let f = g.frame(backdrop::now_ms());
    Some((g.in_window(&f), f.radius))
}

/// The glass's rectangle on the screen now (device px, rounded out): what a click is "on the panel" for. `None` when the panel does not grow.
pub fn visible_rect(cx: &App) -> Option<Rect> {
    let g = grow_ref(cx)?;
    Some(screen_rect(g.frame(backdrop::now_ms()).rect))
}

/// The height of the grown glass below the panel's own rectangle, logical px; 0 when the panel does not grow.
pub fn extra_bottom(cx: &App) -> f32 {
    grow_ref(cx).map_or(0.0, |g| g.extra as f32 / g.scale.max(0.1))
}

/// Where the header (the account, the gear and the power button) and the rest stand while a growth that has a header is going on (the
/// power menu opens from it); `None`: the panel has its own bottom row.
pub fn head_layout(cx: &App) -> Option<Layout> {
    grow_ref(cx)?.head
}

/// Whether the panel's search field stands in the island's row (the glass is grown out of the island and the Start panel draws its
/// field there): the keys' route between the field and the content follows (`rf_win::dock::startkeys`).
pub fn field_in_row(cx: &App) -> bool {
    grow_ref(cx).is_some_and(|g| g.head.is_some())
}

/// The height (logical px) of the bottom row the panel does not draw while its glass is grown (its line and its row: the island's row is
/// the glass's bottom row then, the account, the gear and the power button are in the header); 0 for a panel that draws its own. The
/// page layout counts it back in, so the content has the height it had.
pub fn own_row_given_up(cx: &App) -> f32 {
    grow_ref(cx).filter(|g| g.head.is_some()).map_or(0.0, |_| grow::OWN_ROW_H)
}

/// What an island draws while its glass is part of the grown one: its whole row, as it is. Only its search field is not drawn when the
/// panel draws its own in its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandFade {
    /// The island's search field is not drawn: the panel's stands in its place (and takes the island's presses on it).
    pub field_hidden: bool,
    /// The opacity of the island's weather: the panel's field widens over its room while the Start panel is open
    /// (`grow_head::weather_alpha`); 1 for the islands whose row stays whole.
    pub weather: f32,
    /// The glass is moving: the island draws again next frame (its weather follows the motion).
    pub moving: bool,
}

/// What the island `kind` draws now; `None` when its glass is its own (nothing grows out of it at the moment, or the panel's glass is
/// not up yet, or it has none and has not painted its fill yet).
pub fn island_fade(mon: host::MonId, kind: Kind, cx: &App) -> Option<IslandFade> {
    let g = grow_ref(cx)?;
    if g.cfg.kind != kind || g.mon != mon || !(g.stands_in(glass_running(g.hwnd)) || left_ref(cx).is_some()) {
        return None;
    }
    let field_hidden = g.cfg.stays.field_is_the_panels();
    let now = backdrop::now_ms();
    let weather = if field_hidden { super::grow_head::weather_alpha(g.frame(now).u) } else { 1.0 };
    Some(IslandFade { field_hidden, weather, moving: field_hidden && g.run.moving(now) })
}

#[cfg(test)]
mod tests {
    // (not `super::*`: that would bring in gpui's own `test` attribute, which shadows the standard one)
    use super::{Cfg, Corner, Grow, IslandGlass, Instant, Kind, PanelId, Phase, Rc, RefCell, Rect, Run, Settings, Spec, Stays, cfg_corner, hit, panel_size, screen_rect};

    /// Which panels grow: Start out of the left island, every panel of the right island out of it (the hidden tray icons' too).
    #[test]
    fn the_right_islands_panels_grow_out_of_it_the_tray_panel_too() {
        use super::stays_for;
        let overflow = super::super::panel::OVERFLOW;
        assert_eq!(stays_for(overflow, Kind::Right, true, true), Some(Stays::Row));
        assert_eq!(stays_for(PanelId("control-centre"), Kind::Right, true, true), Some(Stays::Row));
        assert_eq!(stays_for(PanelId::START, Kind::Left, true, true), Some(Stays::RowAndField));
        assert_eq!(stays_for(PanelId::START, Kind::Left, true, false), None, "Windows' own Start does not grow");
        assert_eq!(stays_for(PanelId("control-centre"), Kind::Right, false, true), None, "the setting is off");
        assert_eq!(stays_for(PanelId("anything"), Kind::Middle, true, true), None);
    }

    /// The right island's panels grow out of its bottom RIGHT corner, the left island's out of its bottom left one, and neither of them
    /// gives up any bottom row but the Start panel's (the right island's whole row stays as it is).
    #[test]
    fn a_panel_is_anchored_by_its_islands_corner_and_only_the_start_panel_gives_up_a_row() {
        let right = Cfg { kind: Kind::Right, stays: Stays::Row };
        let left = Cfg { kind: Kind::Left, stays: Stays::RowAndField };
        assert_eq!(cfg_corner(right), Corner::BottomRight);
        assert_eq!(cfg_corner(left), Corner::BottomLeft);
        for size in [(360.0, 480.0), (340.0, 520.0), (380.0, 300.0), (136.0, 64.0)] {
            assert_eq!(panel_size(right, size), size, "the right island's panels keep the size they have");
        }
    }

    /// The Start panel gives up its own bottom row when it grows (its account, gear and power button are in the header); the others keep
    /// their size.
    #[test]
    fn only_the_panel_with_a_header_gives_up_its_bottom_row() {
        let start = Cfg { kind: Kind::Left, stays: Stays::RowAndField };
        assert_eq!(panel_size(start, (642.0, 720.0)), (642.0, 655.0));
        assert_eq!(panel_size(Cfg { kind: Kind::Right, stays: Stays::Row }, (360.0, 500.0)), (360.0, 500.0));
    }

    fn a_growth() -> Grow {
        let island = Rect::new(12, 1334, 342, 1382);
        let panel = Rect::new(12, 606, 654, 1326);
        let spec = Spec::new(island, panel, Corner::BottomLeft, 24.0, 8.0);
        let mut run = Run::new(true);
        run.start(0);
        Grow {
            id: PanelId::START,
            mon: crate::dock::host::MonId::HOME,
            cfg: Cfg { kind: Kind::Left, stays: Stays::RowAndField },
            spec,
            run,
            hwnd: 0,
            island: Rc::new(RefCell::new(IslandGlass::new())),
            dark: true,
            scale: 1.0,
            extra: 56,
            content: panel,
            head: None,
            shown_at: Instant::now(),
            began: Instant::now(),
            frames: 0,
            plain_frames: 0,
            asked: false,
            drawn: false,
            sent: None,
            arm: None,
            deadline: None,
            window: spec.grown,
            resize: None,
            resize_end: None,
            glide: None,
            left: None,
        }
    }

    /// One panel takes another's place: its glass waits where the other's stands, then goes to its own size without passing the island,
    /// while the first one's stays put and only its content fades.
    #[test]
    fn a_glass_glides_from_one_panel_to_the_next() {
        use super::{Glide, Resize, grow};
        let mut old = a_growth();
        let from = old.frame(1_000);
        old.left = Some((from, 1_000));
        assert_eq!((old.frame(1_040).rect, old.frame(1_040).content), (from.rect, 1.0), "it stands as it was until the new glass runs");
        // a shorter panel out of the same corner
        let mut new = a_growth();
        new.spec = Spec::new(Rect::new(12, 1334, 342, 1382), Rect::new(12, 900, 420, 1326), Corner::BottomLeft, 24.0, 8.0);
        new.window = Resize::window(from.rect, new.spec.grown);
        new.run = Run::new(true);
        new.glide = Some(Glide { from, vel: [0.0; 4], began: None });
        assert_eq!((new.frame(1_050).rect, new.frame(1_050).content), (from.rect, 0.0));
        new.run.start_grown(1_060);
        new.glide = Some(Glide { from, vel: [0.0; 4], began: Some(1_060) });
        new.resize = Some(Resize::start(from.rect, [0.0; 4], new.spec.grown, 1_060));
        assert_eq!(new.frame(1_060).rect, from.rect, "no jump as it takes over");
        let (mut last, end) = (from.rect[3], new.spec.grown);
        for t in (1_070..1_200).step_by(10) {
            let h = new.frame(t).rect[3];
            assert!(h <= last && h > end.height() as f32 * 0.9, "towards its own height, never down to the island");
            last = h;
        }
        let done = new.frame(6_000);
        assert_eq!((screen_rect(done.rect), done.content), (end, 1.0));
        // at rest the window is not made smaller again (its glass would be empty for a moment), and a bigger glass still fits
        assert_eq!(super::hold_window(end, new.window), new.window);
        let taller = Rect::new(end.left, end.top - 500, end.right, end.bottom);
        assert_eq!(super::hold_window(taller, new.window).top, taller.top);
    }

    /// Issue 1842: a panel that shrinks on one monitor and is asked for on another is a new opening there, not a turn round.
    #[test]
    fn a_growth_belongs_to_its_monitor() {
        use crate::dock::host::MonId;
        let g = a_growth();
        assert!(g.stands_on(PanelId::START, MonId::HOME));
        assert!(!g.stands_on(PanelId::START, MonId(7)));
        assert!(!g.stands_on(PanelId::CONTROL_CENTRE, MonId::HOME));
    }

    /// A solid dock's island keeps its fill until the panel has drawn its own; one with glass hands over as the clock starts.
    #[test]
    fn a_solid_island_keeps_its_ground_until_the_panel_has_drawn() {
        let mut g = a_growth();
        assert!(!g.stands_in(false), "the clock runs, the panel has drawn nothing yet");
        assert!(g.stands_in(true), "its glass is on the screen");
        g.drawn = true;
        assert!(g.stands_in(false));
    }

    /// Every frame sends the glass and the region once, never the same twice, the region first for a bigger glass and last for a smaller
    /// one, and the region is the glass (a click outside the glass is the window below's).
    #[test]
    fn a_frame_is_sent_once_and_the_region_follows_the_glass() {
        let mut g = a_growth();
        let first = g.plan_send(&g.frame(0)).expect("the first frame is sent");
        assert!(first.growing);
        assert_eq!(first.shape, [0.0, 728.0, 330.0, 48.0], "the island's rectangle in the grown window");
        assert!(hit::takes_pointer(&first.parts, 100, 750) && !hit::takes_pointer(&first.parts, 100, 700), "only the island's rectangle");
        assert!(g.plan_send(&g.frame(0)).is_none(), "the same frame again sends nothing");
        // running 110 ms of 220: bigger
        let mid = g.plan_send(&g.frame(110)).expect("a bigger glass");
        assert!(mid.growing && mid.shape[3] > 48.0 && mid.shape[3] < 776.0);
        assert!(hit::takes_pointer(&mid.parts, 100, 700));
        // closing again: smaller, so the glass goes first and the region after it
        g.run.begin_close(110);
        let back = g.plan_send(&g.frame(150)).expect("a smaller glass");
        assert!(!back.growing && back.shape[3] < mid.shape[3]);
        // arrived at the panel: the whole window, no frame is sent twice
        let mut h = a_growth();
        let last = h.plan_send(&h.frame(220)).unwrap();
        assert_eq!(last.shape, [0.0, 0.0, 642.0, 776.0]);
        assert!(h.plan_send(&h.frame(10_000)).is_none());
        // while the glass is still starting (nothing runs) the frame is the island's, whatever the clock says
        let mut w = a_growth();
        w.run = Run::new(true);
        assert_eq!(w.frame(10_000), w.spec.at(0.0));
        // and once the island is home again
        let mut c = a_growth();
        c.run.begin_close(300);
        c.run.settle(1_000);
        assert_eq!(c.run.phase, Phase::Closed);
        assert_eq!(c.frame(10_000), c.spec.at(0.0));
    }

    #[test]
    fn the_setting_is_on_by_default_and_can_be_turned_off() {
        assert!(Settings::default().dock_start_grow, "on unless turned off");
        assert!(Settings::parse_lenient_pub("theme = \"dark\"\n").unwrap().dock_start_grow);
        let on = Settings { dock_start_grow: false, ..Default::default() };
        let back = Settings::parse_lenient_pub(&toml::to_string_pretty(&on).unwrap()).unwrap();
        assert!(!back.dock_start_grow, "off survives a save and a load");
        assert!(Settings::parse_lenient_pub("dock_start_grow = 3\n").unwrap().dock_start_grow, "a wrong value falls back to the default");
    }

    #[test]
    fn a_rect_on_the_screen_is_rounded_out() {
        assert_eq!(screen_rect([10.4, 20.6, 100.0, 50.2]), Rect::new(10, 20, 111, 71));
    }
}
