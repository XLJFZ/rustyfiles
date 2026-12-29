//! Hold the wheel and move: what is under the pointer scrolls along with it, as a sheet of paper under a hand (Blender's lists do
//! it). Settings: "Hold the wheel to move the list" (`middle_drag_scroll`), off by default.
//!
//! One place for the whole window (its `root`, or [`in_window`] in a window opened without it), not one for each list. The hand's way
//! is handed to the window as scrolling at the place of the press, so every list, page and menu that hears the wheel follows it, and
//! new ones do without knowing of this.
//!
//! A click of the wheel means something nearly everywhere already: a folder opens in a new tab, a picture opens its convert ring,
//! empty space starts the auto-scroll or goes up. All of these act on the press, when nobody can tell yet whether the wheel will be
//! held and moved. So the press is kept back here, and a release without a move hands the window the same press and release again:
//! what is under the pointer then does what it always did.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    AnyElement, App, CursorStyle, DispatchPhase, EntityId, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, Styled, Subscription, TouchPhase, Window, canvas, point, px,
};

/// The setting. Off, the window has no layer that could keep a press back.
pub static ON: AtomicBool = AtomicBool::new(false);

/// How far the pointer goes before the press is a move and not a click: as far as for the file list's selection box.
const THRESHOLD: f32 = 4.;

/// What a scroll in one direction says of the other. Not zero: a box that scrolls in one direction only takes a scroll with nothing
/// in that direction for its own, and the hand going down would move it sideways.
const STILL: Pixels = px(0.001);

thread_local! {
    static SENDING: Cell<bool> = const { Cell::new(false) };
    /// The events going through the window are the ones sent from here. (Of all windows: a view with a layer of its own may be shown
    /// in a window that has one, and the two would hand a click back and forth.)
    static PASSING: Cell<bool> = const { Cell::new(false) };
}

/// The scroll event being handled comes from the hand, not from the wheel. For the places where the wheel does something else than
/// scroll (switches tabs, zooms a picture): those leave it alone.
pub fn sending() -> bool {
    SENDING.get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Pressed, not moved yet: still a click.
    Pressed,
    Moving,
    /// Something ended it while the wheel is still down: the rest of the press does nothing.
    Ended,
}

struct Held {
    press: MouseDownEvent,
    /// Where the pointer was when the list was last moved.
    last: Point<Pixels>,
    stage: Stage,
    /// The newest move the list has not followed yet. A mouse reports many in a frame, and one step a frame is all that is seen.
    next: Option<MouseMoveEvent>,
    /// The window was in front at the press: it ends when that is no longer so.
    in_front: bool,
    keys: Option<Subscription>,
}

impl Held {
    fn new(press: MouseDownEvent, in_front: bool) -> Self {
        Self { last: press.position, press, stage: Stage::Pressed, next: None, in_front, keys: None }
    }

    fn still_a_click(&self, at: Point<Pixels>) -> bool {
        let by = at - self.press.position;
        self.stage == Stage::Pressed && f32::from(by.x.abs() + by.y.abs()) <= THRESHOLD
    }

    /// The pointer is at `to`: how far the list goes. The first step holds the whole way from the press, so what was under the pointer
    /// then stays under it. Sideways in whole pixels, the rest is kept for the next step: Details rounds its place, and a slow hand
    /// would never move it. Pure.
    fn step(&mut self, to: Point<Pixels>) -> Point<Pixels> {
        let by = to - self.last;
        let by = point(px(f32::from(by.x).trunc()), by.y);
        self.last += by;
        by
    }

    fn end(&mut self) {
        self.stage = Stage::Ended;
        self.next = None;
    }
}

/// The wheel held over one window.
#[derive(Clone, Default)]
pub(crate) struct Hand(Rc<HandState>);

#[derive(Default)]
struct HandState {
    held: RefCell<Option<Held>>,
}

impl Hand {
    fn moving(&self) -> bool {
        self.0.held.borrow().as_ref().is_some_and(|h| h.stage == Stage::Moving)
    }

    /// Sends events of our own through the window, past this layer.
    fn pass(scroll: bool, events: impl IntoIterator<Item = PlatformInput>, window: &mut Window, cx: &mut App) {
        PASSING.set(true);
        for event in events {
            SENDING.set(scroll && matches!(event, PlatformInput::Scroll(_)));
            window.dispatch_event(event, cx);
        }
        SENDING.set(false);
        PASSING.set(false);
    }

    /// Any key ends the move. Esc does nothing else, the others do their own job, as with the auto-scroll. Heard before everything
    /// else, because the keyboard may be in any part of the window.
    fn listen_to_keys(&self, root: EntityId, cx: &mut App) -> Subscription {
        // (weak: the listener is kept in what it would hold)
        let hand = Rc::downgrade(&self.0);
        cx.intercept_keystrokes(move |ev, _, cx| {
            let Some(hand) = hand.upgrade() else { return };
            if let Some(held) = hand.held.borrow_mut().as_mut().filter(|h| h.stage == Stage::Moving) {
                held.end();
                cx.notify(root);
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                }
            }
        })
    }

    fn pressed(&self, ev: &MouseDownEvent, root: EntityId, window: &Window, cx: &mut App) {
        if ev.button != MouseButton::Middle {
            // another button while the wheel is held: it does its job, and the wheel neither moves the list on nor clicks
            if let Some(held) = self.0.held.borrow_mut().as_mut() {
                held.end();
                cx.notify(root);
            }
            return;
        }
        // (with a key held the press is another command, and acts at once as before)
        let mine = !ev.modifiers.modified() && !cx.has_active_drag();
        self.0.held.replace(mine.then(|| Held::new(ev.clone(), window.is_window_active())));
        if mine {
            cx.stop_propagation();
        }
    }

    fn moved(&self, ev: &MouseMoveEvent, root: EntityId, window: &mut Window, cx: &mut App) {
        let mut slot = self.0.held.borrow_mut();
        let Some(held) = slot.as_mut() else { return };
        if ev.pressed_button != Some(MouseButton::Middle) {
            // Let go where nothing told us. (Not so while it is still a click: over the title bar Windows names no button. Nor after
            // another button was pressed, which is named in place of the wheel.)
            if !held.still_a_click(ev.position) && !(held.stage == Stage::Ended && ev.pressed_button.is_some()) {
                *slot = None;
                cx.notify(root);
            }
            return;
        }
        if held.in_front && !window.is_window_active() && held.stage != Stage::Ended {
            held.end();
            cx.notify(root);
        }
        if held.stage == Stage::Ended || held.still_a_click(ev.position) {
            return;
        }
        if held.stage == Stage::Pressed {
            held.stage = Stage::Moving;
            held.keys = Some(self.listen_to_keys(root, cx));
            cx.notify(root);
        }
        cx.stop_propagation();
        if held.next.replace(ev.clone()).is_none() {
            let hand = self.clone();
            window.on_next_frame(move |window, cx| hand.follow(window, cx));
        }
    }

    /// The list goes where the hand is. Not from inside a mouse event: the window hands out one at a time.
    fn follow(&self, window: &mut Window, cx: &mut App) {
        let (at, by, to) = {
            let mut slot = self.0.held.borrow_mut();
            let Some(held) = slot.as_mut().filter(|h| h.stage == Stage::Moving) else { return };
            let Some(to) = held.next.take() else { return };
            (held.press.position, held.step(to.position), to)
        };
        Self::scroll(at, by, to, window, cx);
    }

    fn scroll(at: Point<Pixels>, by: Point<Pixels>, to: MouseMoveEvent, window: &mut Window, cx: &mut App) {
        // Each direction by itself: Details and the folder tree take a scroll with anything sideways in it for theirs alone. `Ended`,
        // because a touchpad's scroll is held to the direction it began in, and a hand is not.
        let turn = |delta| {
            PlatformInput::Scroll(ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(delta),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Ended,
                ..Default::default()
            })
        };
        let across = (by.x != px(0.)).then(|| turn(point(by.x, STILL)));
        let down = (by.y != px(0.)).then(|| turn(point(STILL, by.y)));
        // (then the move itself: a scroll leaves the window thinking that the pointer is at its place)
        Self::pass(true, across.into_iter().chain(down).chain([PlatformInput::MouseMove(to)]), window, cx);
    }

    fn released(&self, ev: &MouseUpEvent, root: EntityId, window: &mut Window, cx: &mut App) {
        let Some(mut held) = self.0.held.take() else { return };
        cx.stop_propagation();
        cx.notify(root);
        let release = ev.clone();
        match held.stage {
            Stage::Pressed if !held.still_a_click(ev.position) || held.in_front && !window.is_window_active() => {}
            Stage::Pressed => window.defer(cx, move |window, cx| {
                Self::pass(false, [PlatformInput::MouseDown(held.press), PlatformInput::MouseUp(release)], window, cx);
            }),
            Stage::Moving => window.defer(cx, move |window, cx| {
                let by = held.step(release.position);
                let to = MouseMoveEvent { position: release.position, pressed_button: None, modifiers: release.modifiers };
                Self::scroll(held.press.position, by, to, window, cx);
            }),
            Stage::Ended => {}
        }
    }
}

/// Whether the window has the layer. (A wheel held while the setting goes off is let go as usual.)
fn needed(hand: &Hand) -> bool {
    ON.load(Ordering::Relaxed) || hand.0.held.borrow().is_some()
}

/// The layer for a window opened without the `root`: a menu, a list of choices, a dialog. First child of what it draws.
pub fn in_window(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    let hand = window.use_keyed_state("wheel-hand", cx, |_, _| Hand::default()).read(cx).clone();
    layer(&hand)
}

/// First of the window's children: its listeners run in the capture phase, and that goes in the order of painting, so they hear a
/// press before every row, tab and menu. While a button is held the window hears its moves and its release from outside of it too.
pub(crate) fn layer(hand: &Hand) -> Option<AnyElement> {
    if !needed(hand) {
        return None;
    }
    let hand = hand.clone();
    let layer = canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let root = window.current_view();
            if hand.moving() {
                window.set_window_cursor_style(CursorStyle::ResizeUpDown);
            }
            let on_press = hand.clone();
            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && !PASSING.get() {
                    on_press.pressed(ev, root, window, cx);
                }
            });
            let on_move = hand.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && !PASSING.get() {
                    on_move.moved(ev, root, window, cx);
                }
            });
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && ev.button == MouseButton::Middle && !PASSING.get() {
                    hand.released(ev, root, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0();
    Some(layer.into_any_element())
}

#[cfg(test)]
mod tests {
    // (no `use super::*`: it brings gpui's own `test` attribute in and `#[test]` then recurses)
    use super::{Hand, Held, ON, Stage, needed};
    use gpui::{MouseButton, MouseDownEvent, Pixels, Point, point, px};
    use std::sync::atomic::Ordering;

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn pressed_at(x: f32, y: f32) -> Held {
        let press = MouseDownEvent { button: MouseButton::Middle, position: at(x, y), click_count: 1, ..Default::default() };
        Held::new(press, true)
    }

    #[test]
    fn a_shaky_click_is_still_a_click() {
        let held = pressed_at(100., 100.);
        for to in [at(100., 100.), at(102., 102.), at(96., 100.), at(100., 104.)] {
            assert!(held.still_a_click(to), "{to:?}");
        }
        for to in [at(100., 105.), at(95., 100.), at(103., 102.)] {
            assert!(!held.still_a_click(to), "{to:?}");
        }
    }

    #[test]
    fn back_at_the_press_a_move_is_no_click() {
        let mut held = pressed_at(100., 100.);
        held.stage = Stage::Moving;
        assert!(!held.still_a_click(at(100., 100.)));
        held.end();
        assert!(!held.still_a_click(at(100., 100.)));
    }

    #[test]
    fn the_list_goes_the_whole_way_of_the_hand() {
        let mut held = pressed_at(100., 100.);
        assert_eq!(held.step(at(100., 106.)), at(0., 6.), "from the press on, and down as the hand");
        assert_eq!(held.step(at(101., 107.5)), at(1., 1.5));
        assert_eq!(held.step(at(100., 100.)), at(-1., -7.5));
    }

    #[test]
    fn a_slow_hand_moves_sideways_too() {
        let mut held = pressed_at(0., 0.);
        let steps: Vec<_> = (1..=8).map(|i| f32::from(held.step(at(i as f32 * 0.25, 0.)).x)).collect();
        assert_eq!(steps, [0., 0., 0., 1., 0., 0., 0., 1.]);
        let back: f32 = (1..=8).map(|i| f32::from(held.step(at(2. - i as f32 * 0.25, 0.)).x)).sum();
        assert_eq!(back, -2., "and the same way back");
    }

    /// Off, there is nothing in the window that could keep a press back.
    #[test]
    fn off_there_is_no_layer() {
        let hand = Hand::default();
        assert!(!ON.load(Ordering::Relaxed), "off until the setting says otherwise");
        assert!(!needed(&hand));
        ON.store(true, Ordering::Relaxed);
        assert!(needed(&hand));
        ON.store(false, Ordering::Relaxed);
        hand.0.held.replace(Some(pressed_at(0., 0.)));
        assert!(needed(&hand), "until a held wheel is let go");
        hand.0.held.take();
        assert!(!needed(&hand));
    }
}
