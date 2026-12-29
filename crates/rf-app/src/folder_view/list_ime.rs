//! Input method text in the file list (issue 4662): 苹果 typed there jumps to the file, as in Explorer.
//!
//! WHY THE LIST TAKES TEXT INPUT. Typed letters reach the list as keys. What an input method makes of them is no key, and GPUI turns
//! the input method off in a window where nothing takes text, so Chinese, Japanese and Korean could not be typed in the list at all.
//!
//! WHY ONLY WITH SUCH A KEYBOARD. Where text is taken, GPUI gives AltGr to the text and not to the shortcuts: a Ctrl+Alt shortcut
//! that is also a letter of a Polish or German keyboard would stop working in the list. Those keyboards need nothing from here.
//!
//! What is being composed shows in a small box over the list and selects nothing; the text that was chosen goes where typed letters
//! go ([`FolderView::typed_text`]).

use std::ops::Range;

use super::*;

/// The box of the composed letters: its distance from the list's corner, and its height.
const INSET: f32 = 8.;
const HEIGHT: f32 = 30.;

/// The text an input method is composing in the list.
#[derive(Default)]
pub(super) struct Composition {
    text: String,
    /// It began while a name was being typed: the chosen text is the next part of it, however long the choosing took.
    goes_on: bool,
}

impl Composition {
    pub(super) fn is_open(&self) -> bool {
        !self.text.is_empty()
    }
}

/// Whether the keyboard layout is one of a language written with an input method: Chinese, Japanese or Korean. `id`: the layout's
/// name as Windows gives it, eight hexadecimal digits that end in the language ("00000804").
fn writes_with_input_method(id: &str) -> bool {
    let language = id.get(id.len().saturating_sub(4)..).and_then(|l| u16::from_str_radix(l, 16).ok());
    // (the low ten bits are the language without its country)
    id.len() == 8 && matches!(language.map(|l| l & 0x3ff), Some(0x04 | 0x11 | 0x12))
}

/// Whether a committed text is the input method's. Windows also makes a character of every key the list has handled already, and that
/// one comes the same way: taken too, every letter would count twice. A text that was being composed is the input method's, and so is
/// one in the characters only an input method writes (【 and ， come without composing).
fn from_input_method(composing: bool, text: &str) -> bool {
    let wide = |c: char| matches!(c, '\u{1100}'..='\u{11FF}' | '\u{2E80}'..='\u{A4CF}' | '\u{AC00}'..='\u{D7FF}' | '\u{F900}'..='\u{FAFF}' | '\u{FE30}'..='\u{FE4F}' | '\u{FF00}'..='\u{FFEF}' | '\u{20000}'..='\u{3FFFF}');
    !text.is_empty() && !text.chars().any(char::is_control) && (composing || text.chars().any(wide))
}

/// Whether a committed text is a press of the Space key that never came as a key: a Chinese input method takes the key itself and
/// writes a space, narrow or full width, so Space no longer opened the preview (issue 7206). `since_key`: how long ago Space
/// did come as a key, when the space is only that key's character.
fn space_key_taken(composing: bool, text: &str, since_key: Option<Duration>) -> bool {
    !composing && matches!(text, " " | "\u{3000}") && since_key.is_none_or(|d| d > Duration::from_millis(500))
}

impl FolderView {
    /// Whether an input method may write in the list now: where typed letters look for a name.
    fn takes_input_method(&self, cx: &App) -> bool {
        self.renaming.is_none()
            && !matches!(self.location(), Location::Settings | Location::DiskUsage(_) | Location::Downloads | Location::WhatsNew | Location::RecycleBin)
            && crate::keymap_editor::capturing(cx).is_none()
            && writes_with_input_method(cx.keyboard_layout().id())
    }

    /// Over the list while it has the keyboard: what takes the input method's text, and the letters being composed.
    pub(super) fn input_method_layer(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.focus.is_focused(window) || !self.takes_input_method(cx) {
            // (a composition the keyboard went away from is over)
            self.composition = Composition::default();
            return None;
        }
        let (view, focus) = (cx.entity(), self.focus.clone());
        let takes = canvas(|_, _, _| (), move |bounds, _, window, cx| window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx));
        let shown = self.composition.is_open().then(|| {
            div()
                .absolute()
                .left(px(INSET))
                .top(px(INSET))
                .h(px(HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .bg(p.card_bg)
                .border_1()
                .border_color(p.border)
                .shadow_md()
                .text_sm()
                .child(self.composition.text.clone())
        });
        // (nothing here takes the mouse: the list under it stays as it is)
        Some(div().absolute().inset_0().child(takes.absolute().inset_0()).children(shown).into_any_element())
    }
}

impl EntityInputHandler for FolderView {
    /// The list is no text field: Space, or a name typed to jump to a file, leaves the pointer where it is (issue 7591).
    fn hides_cursor_on_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        // (the list has no text of its own: the caret is after what is composed)
        let end = self.composition.text.encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.composition.is_open().then(|| 0..self.composition.text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composition = Composition::default();
        cx.notify();
    }

    /// The chosen text, or the end of a composition with nothing chosen (Escape).
    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let composition = std::mem::take(&mut self.composition);
        if composition.is_open() {
            cx.notify();
        }
        let now = Instant::now();
        let typing = !self.typeahead.0.is_empty() && now.duration_since(self.typeahead.1) <= TYPEAHEAD_PAUSE;
        if !typing && !self.tc_on && space_key_taken(composition.is_open(), text, self.space_key_at.map(|at| now.duration_since(at))) {
            if self.can_preview() || QUICK_LOOK_OPEN.load(Ordering::Relaxed) {
                cx.emit(FolderEvent::QuickLook);
            }
        } else if from_input_method(composition.is_open(), text) {
            if composition.goes_on {
                self.typeahead.1 = now;
            }
            self.typed_text(text, now, cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composition.is_open() {
            self.composition.goes_on = !self.typeahead.0.is_empty() && self.typeahead.1.elapsed() <= TYPEAHEAD_PAUSE;
        }
        self.composition.text = text.to_string();
        cx.notify();
    }

    /// A paste into the list is the files' (its shortcut), never text to look for.
    fn paste(&mut self, _: ClipboardItem, _: &mut Window, _: &mut Context<Self>) {}

    /// Where the input method puts its candidates: Windows takes the middle of this, which is the lower edge of the box.
    fn bounds_for_range(&mut self, _: Range<usize>, list: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(list.origin + point(px(INSET), px(INSET + HEIGHT / 2.)), size(px(1.), px(HEIGHT))))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }

    fn accepts_text_input(&self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        self.takes_input_method(cx)
    }
}

#[cfg(test)]
mod tests {
    // (not `use super::*`: that brings gpui's `test` attribute macro into scope and #[test] then loops)
    use super::{from_input_method, space_key_taken, writes_with_input_method};
    use std::time::Duration;

    #[test]
    fn a_space_the_input_method_writes_for_a_key_that_never_came_is_the_key() {
        assert!(space_key_taken(false, " ", None));
        assert!(space_key_taken(false, "\u{3000}", Some(Duration::from_secs(3))));
        // the key came and was handled: its character is not a second press
        assert!(!space_key_taken(false, " ", Some(Duration::from_millis(5))));
        // Space that picks a candidate writes the candidate
        assert!(!space_key_taken(true, " ", None));
        assert!(!space_key_taken(false, "苹果", None));
    }

    #[test]
    fn only_the_keyboards_of_languages_written_with_an_input_method_turn_it_on() {
        for id in ["00000804", "00000404", "00000C04", "E0200804", "00000411", "00000412"] {
            assert!(writes_with_input_method(id), "{id}");
        }
        // US, Turkish Q, Polish, German; what GPUI says when Windows gives no name; other systems' names
        for id in ["00000409", "0000041F", "00000415", "00000407", "unknown", "", "com.apple.keylayout.US", "拼音"] {
            assert!(!writes_with_input_method(id), "{id}");
        }
    }

    #[test]
    fn a_key_the_list_has_handled_does_not_count_again() {
        for typed in ["p", "P", "ş", "é", " ", "\r", "\u{8}", ""] {
            assert!(!from_input_method(false, typed), "{typed:?}");
        }
    }

    #[test]
    fn what_an_input_method_writes_is_taken() {
        for chosen in ["苹果", "りんご", "사과", "【", "，"] {
            assert!(from_input_method(false, chosen), "{chosen}");
        }
        assert!(from_input_method(true, "ping"), "Enter leaves the letters as they are");
        assert!(!from_input_method(true, ""), "Escape: nothing was chosen");
    }
}
