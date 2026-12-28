//! Plain text fields. One entity owns editing, platform input and the shaped text
//! for a field, including when rename moves between list and tile layouts.

mod accessibility;
mod field;
mod keys;
mod layout;
mod multiple;
mod state;
mod textarea;
mod visual;

pub(crate) use accessibility::text_runs;

use gpui::{Entity, EventEmitter, FocusHandle, Focusable, Pixels, SharedString, Subscription, Task};
use std::ops::Range;
use std::time::Instant;

use textarea::Rows;

pub use field::Input;
pub use keys::{Edit, NextField, PreviousField, step, word_at};
pub(crate) use keys::bindings;
pub use layout::{grapheme_stop, inset, reveal};
pub use textarea::Textarea;
pub use visual::{Edges, first_strong_is_rtl, has_rtl};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Focus,
    Blur,
    Change,
    PressEnter { secondary: bool, shift: bool },
}

#[derive(Clone, Default)]
struct Value {
    text: SharedString,
    anchor: usize,
    head: usize,
    extra: Option<Box<[(usize, usize)]>>,
}

struct Composition {
    before: Value,
    marked: Range<usize>,
}

pub struct InputState {
    focus: FocusHandle,
    _listeners: [Subscription; 3],
    value: Value,
    placeholder: SharedString,
    rows: Option<Rows>,
    masked: bool,
    menu_enabled: bool,
    composition: Option<Composition>,
    undo: Vec<Value>,
    redo: Vec<Value>,
    /// What the last edit took out of the text; `None` when that is not known (undo, several carets).
    replaced: Option<SharedString>,
    typing: Option<Instant>,
    layout: Option<layout::Layout>,
    visual_path: std::cell::OnceCell<Vec<usize>>,
    scroll: gpui::Point<Pixels>,
    reveal: bool,
    goal_x: Option<Pixels>,
    dragging: bool,
    thumb_grab: Option<Pixels>,
    blink: Option<Task<()>>,
    caret_visible: bool,
}

impl EventEmitter<InputEvent> for InputState {}

impl Focusable for InputState {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

type Menu = fn(&Entity<InputState>, gpui::Point<Pixels>, &mut gpui::Window, &mut gpui::App);
