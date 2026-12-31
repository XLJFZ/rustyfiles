use gpui::{App, Entity, ParentElement, SharedString, Styled, TextOverflow, Window, div};
use rf_ui::input::InputState;
pub use rf_ui::input::{first_strong_is_rtl, has_rtl};

/// The filled part of a slider's track, held at the track's left whichever way the window reads. A slider's thumb and the pointer on
/// it are measured from the left; an ordinary child of the track went to its right in Arabic, away from the thumb (issue 6929).
pub fn from_the_left<E: Styled>(part: E) -> E {
    part.absolute().top_0().left_0()
}

/// Which of `n` places, counted from the left, the `i`th child of a row stands at (a row runs from the right in a right-to-left window).
pub fn place_from_the_left(i: usize, n: usize, rtl: bool) -> usize {
    if rtl { n.saturating_sub(i + 1) } else { i }
}

/// Isolate each component only in the displayed copy. Adjacent Arabic folder names
/// otherwise swap places around neutral separators in a single text run.
pub fn display_path(path: &str) -> String {
    if !has_rtl(path) || !path.contains(['\\', '/']) {
        return path.to_owned();
    }
    let mut out = String::from("\u{200e}");
    for ch in path.chars() {
        if matches!(ch, '\\' | '/') {
            out.push('\u{200e}');
            out.push(ch);
            out.push('\u{200e}');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Puts `text` into its `cell`, at the side its line starts from. In a right-to-left window the cell is a flex row for that; a text
/// that is itself the item of such a row never gets narrower than its line: a long name lost its beginning, without an ellipsis, or
/// ran out of its card. In an element of its own it is cut or wrapped as the cell says.
///
/// The "…" of a right-to-left text is followed by a mark that keeps it at the end of the text, on the left: in the isolate of
/// [`display_text`] it stood on the right, before the first word (issue 115). Such a text is one line here; a cell that wraps is
/// given its lines one by one.
pub fn at_start<E: Styled + ParentElement>(cell: E, text: impl Into<SharedString>) -> E {
    let text = text.into();
    let cell = if first_strong_is_rtl(&text) { cell.text_overflow(TextOverflow::Truncate("…\u{200f}".into())) } else { cell };
    if crate::i18n::active().is_rtl() {
        cell.flex().child(div().min_w_0().overflow_hidden().child(text))
    } else {
        cell.child(text)
    }
}

pub fn display_text(text: &str) -> String {
    if text.starts_with('\u{2067}') && text.ends_with('\u{2069}') {
        return text.to_owned();
    }
    if first_strong_is_rtl(text) {
        format!("\u{2067}{text}\u{2069}")
    } else {
        text.to_owned()
    }
}

/// What stands for the part of `name` that does not fit. The isolate of [`display_text`] makes the line run left to right, and a bare
/// "…" went to the right of a Hebrew or Arabic name, before its first word. A right-to-left mark after it keeps it at the name's end,
/// as the grid's own cut has it (issue 115). A name that starts in Latin letters gets the plain "…".
fn ellipsis(name: &str) -> &'static str {
    if first_strong_is_rtl(name) { "…\u{200f}" } else { "…" }
}

/// Puts `name`, as [`display_text`] gives it, into its `cell` on one line, cut at its end when it does not fit.
pub fn cut_name<E: Styled + gpui::ParentElement>(cell: E, name: impl Into<gpui::SharedString>) -> E {
    let name = name.into();
    cell.text_overflow(gpui::TextOverflow::Truncate(ellipsis(&name).into())).child(name)
}

/// The text a rename box holds for `name` and the byte offset of the name inside it. The box holds the same isolate the
/// committed row shows the name in. Without it a Persian name put its Latin extension on the left in the box and on the
/// right in the row. Every F2 flipped the name. (issue 3527)
pub fn edit_text(name: &str) -> (String, usize) {
    // The box always adds its own pair around a right-to-left name, even when the name carries a pair of its own:
    // that is what lets strip_edit_marks take out exactly the pair added here and leave the name's own marks alone.
    if first_strong_is_rtl(name) {
        (format!("\u{2067}{name}\u{2069}"), '\u{2067}'.len_utf8())
    } else {
        (name.to_owned(), 0)
    }
}

/// `text` from a rename box with the isolate pair of [`edit_text`] taken out. The pair guides the layout only and
/// must never reach the file name itself; isolate marks that are part of the name stay.
pub fn strip_edit_marks(text: &str) -> String {
    let mut name = text.to_owned();
    for at in box_marks(text).into_iter().rev() {
        name.remove(at);
    }
    name
}

/// Byte offsets, in order, of the marks in `text` that are the box's own.
fn box_marks(text: &str) -> Vec<usize> {
    let last = text.len().saturating_sub('\u{2069}'.len_utf8());
    if text.starts_with('\u{2067}') && text.ends_with('\u{2069}') {
        return vec![0, last];
    }
    // End or Home puts the caret outside the pair, and what is typed there lands beyond a mark. The pair still is the
    // box's: it holds a right to left text and one of its marks is still at its edge of the box. Left in, both marks
    // went into the file name. (issue 4751)
    let mut open = Vec::new();
    for (at, c) in text.char_indices() {
        match c {
            '\u{2066}' | '\u{2067}' | '\u{2068}' => open.push((at, c)),
            '\u{2069}' => {
                let Some((from, mark)) = open.pop() else { continue };
                if mark != '\u{2067}' || !first_strong_is_rtl(&text[from + mark.len_utf8()..at]) {
                    continue;
                }
                // a name's own pair at its end, such as after "clip ", stands behind a space: nothing typed at Home does
                let before = &text[..from];
                let own_tail = before.ends_with(char::is_whitespace) && !before.trim().is_empty();
                if from == 0 || (at == last && !own_tail) {
                    return vec![from, at];
                }
            }
            _ => {}
        }
    }
    // The pair is broken: an edit took one of the box's two marks out (End, then Backspace, deletes the closing one and nothing
    // on the screen changes). The half that is left is still the box's and must not reach the name. It is told from a mark of
    // the name's own by having no partner: an opening mark at the very start of a text with more openers than closers, or a
    // closing mark at the very end of one with more closers than openers.
    let opens = text.chars().filter(|c| matches!(c, '\u{2066}' | '\u{2067}' | '\u{2068}')).count();
    let closes = text.chars().filter(|c| *c == '\u{2069}').count();
    if opens > closes && text.starts_with('\u{2067}') {
        return vec![0];
    }
    if closes > opens && text.ends_with('\u{2069}') {
        return vec![last];
    }
    Vec::new()
}

/// Puts the isolate of [`edit_text`] back around a rename box text that an edit left without it. Typing a Persian name
/// over a Latin stem is that edit. The selection keeps its place in the name. (issue 3527)
pub fn keep_edit_isolate(state: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    let val = state.read(cx).value();
    let plain = strip_edit_marks(&val);
    let (shown, offset) = edit_text(&plain);
    if shown == val.as_str() {
        return;
    }
    let range = state.read(cx).selected_range();
    let reversed = state.read(cx).is_selection_reversed();
    // the caret keeps its place in the name, so one that stood outside the pair comes back inside it
    let marks = box_marks(&val);
    let at = |i: usize| {
        let gone: usize = marks.iter().filter(|&&m| m < i).count() * '\u{2069}'.len_utf8();
        (i.saturating_sub(gone) + offset).min(shown.len())
    };
    let range = at(range.start)..at(range.end);
    state.update(cx, |s, cx| {
        s.set_value(shown, window, cx);
        s.set_selected_range_with_direction(range, reversed, cx);
    });
}

/// The drive card capacity line with its free word between the two sizes. The line opens with the free size and its Latin unit is the first strong character. A plain line is then laid out left to right and the Arabic free word pulls the number and unit pairs apart. Each pair keeps its own left to right isolate here. The whole line takes a right to left isolate when the free word needs one so it reads in Arabic order. (issue 2588)
/// With Arabic units the first strong character is Arabic already, so the plain line reads right as it is.
pub fn capacity_line(free: &str, free_word: &str, total: &str) -> String {
    if has_rtl(free_word) && !first_strong_is_rtl(free) {
        format!("\u{2067}\u{2066}{free}\u{2069} {free_word} / \u{2066}{total}\u{2069}\u{2069}")
    } else {
        format!("{free} {free_word} / {total}")
    }
}

/// The two halves of [`capacity_line`] when the units are written out in a right to left script, so that a narrow card can put the
/// total on a line of its own. (The text system breaks such a line at its wrong end: the number went below its own unit.) `None`:
/// the line is short enough as one.
pub fn capacity_parts(free: &str, free_word: &str, total: &str) -> Option<(String, String)> {
    (has_rtl(free_word) && first_strong_is_rtl(free)).then(|| (format!("{free} {free_word}"), format!("/ {total}")))
}

/// A size for a line that opens with a Latin path or name. Such a line runs left to right, which parts an Arabic unit from its
/// number. The size is embedded right to left (U+202B, U+202C); on Windows an isolate (U+2067) changed nothing here.
pub fn size_after_name(size: &str) -> String {
    if first_strong_is_rtl(size) { format!("\u{202B}{size}\u{202C}") } else { size.to_owned() }
}

/// Puts an absolutely positioned column handle at the edge the column grows from: its right one, or its left one when the layout is
/// right to left. rf-gpui does not mirror an absolute element with a `left` or `right` of its own, so a plain `right_0` left the
/// handle at the column's fixed edge in Arabic, Hebrew and Persian. (issue 5608)
pub fn at_trailing_edge<E: Styled>(el: E, rtl: bool) -> E {
    if rtl { el.left_0() } else { el.right_0() }
}

/// The opposite of [`at_trailing_edge`]: where a column begins.
pub fn at_leading_edge<E: Styled>(el: E, rtl: bool) -> E {
    if rtl { el.right_0() } else { el.left_0() }
}

/// An element `width` wide, standing just past the edge a column ends at.
pub fn past_trailing_edge<E: Styled>(el: E, width: f32, rtl: bool) -> E {
    if rtl { el.left(gpui::px(-width)) } else { el.right(gpui::px(-width)) }
}

/// The key a Left or Right arrow stands for in a row or a tree that runs along the text: right to left, Left goes on and Right goes
/// back. Every other key is itself.
pub fn key_along_reading(key: &str, rtl: bool) -> &str {
    match key {
        "left" if rtl => "right",
        "right" if rtl => "left",
        _ => key,
    }
}

/// How much wider a drag of its handle from `from` to `to` makes a column. The pointer's place is never mirrored, and right to left
/// a column grows to the left. (issue 5608)
pub fn widened(from: f32, to: f32, rtl: bool) -> f32 {
    if rtl { from - to } else { to - from }
}

/// How far along a row of columns a sideways scroll by `x` goes. The scroll's direction is never mirrored (`x` above 0 moves what is
/// shown to the right), and right to left the later columns are to the left, so moving to the right goes on to them. `turned`: a
/// wheel turned with Shift, which goes on or back and not to a side, so it is the same in both.
pub fn scrolled_along(x: f32, turned: bool, rtl: bool) -> f32 {
    if rtl && !turned { x } else { -x }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_paths_keep_disk_order() {
        for path in [r"C:\مشاريع\العميل\Logo-v2.psd", r"\\server\Share\حساب\تقرير 2026.pdf", "/tmp/صور/ملف/"] {
            let label = display_path(path);
            assert_eq!(label.replace('\u{200e}', ""), path);
            assert_eq!(label.matches('\u{200e}').count(), 1 + 2 * path.matches(['\\', '/']).count());
        }
        assert_eq!(display_path(r"C:\Users\demo"), r"C:\Users\demo");
    }

    #[test]
    fn dragging_a_column_edge_outwards_widens_it_in_both_directions() {
        assert_eq!(widened(100., 140., false), 40.);
        assert_eq!(widened(100., 60., true), 40.);
        assert_eq!(widened(100., 140., true), -40.);
    }

    #[test]
    fn a_sideways_scroll_moves_the_columns_with_the_fingers_in_both_directions() {
        assert_eq!(scrolled_along(-40., false, false), 40., "to the left: on to the later columns, which are to the right");
        assert_eq!(scrolled_along(40., false, true), 40., "right to left they are to the left");
        assert_eq!(scrolled_along(-40., false, true), -40.);
        for rtl in [false, true] {
            assert_eq!(scrolled_along(-40., true, rtl), 40., "Shift and the wheel towards you goes on");
        }
    }

    #[test]
    fn isolates_only_rtl_first_strong_display_text() {
        assert_eq!(display_text("سلام"), "\u{2067}سلام\u{2069}");
        assert_eq!(display_text("\u{2067}سلام\u{2069}"), "\u{2067}سلام\u{2069}");
        assert_eq!(display_text("Folder سلام"), "Folder سلام");
        assert_eq!(display_text("123 سلام"), "\u{2067}123 سلام\u{2069}");
    }

    #[test]
    fn a_cut_right_to_left_name_ends_in_its_ellipsis() {
        // Hebrew only; Hebrew, then Latin, with an extension; Arabic: the mark stands behind the "…"
        for name in ["תיקייה ארוכה מאוד עם שם שלא נכנס", "דוחות Final Report 2025.pdf", "تقارير المشروع الكبير"] {
            assert_eq!(ellipsis(name), "…\u{200f}", "{name:?}");
            assert_eq!(ellipsis(&display_text(name)), "…\u{200f}", "{name:?}");
        }
        // a name that starts in Latin letters, and one without letters, are cut as they were
        for name in ["A very long folder name.pdf", "Report דוחות.pdf", "2025-12-28"] {
            assert_eq!(ellipsis(&display_text(name)), "…", "{name:?}");
        }
    }

    #[test]
    fn a_rename_box_holds_the_row_isolate_and_gives_the_name_back() {
        let (shown, offset) = edit_text("سلام.mp4");
        assert_eq!(shown, "\u{2067}سلام.mp4\u{2069}");
        assert_eq!(offset, 3);
        assert_eq!(strip_edit_marks(&shown), "سلام.mp4");
        let (shown, offset) = edit_text("clip.mp4");
        assert_eq!((shown.as_str(), offset), ("clip.mp4", 0));
        assert_eq!(strip_edit_marks(&shown), "clip.mp4");
    }

    #[test]
    fn a_rename_box_gives_back_a_name_with_its_own_isolate_marks() {
        // F2 then Enter without typing must not rename the file: only the pair the box added comes out,
        // the marks that are part of the name itself stay, wherever they sit in it
        for name in [
            "\u{2067}سلام\u{2069}.mp4",
            "سلام \u{2066}clip\u{2069}.mp4",
            "clip \u{2067}سلام\u{2069}.mp4",
            "\u{2066}clip\u{2069}.mp4",
        ] {
            let (shown, _) = edit_text(name);
            assert_eq!(strip_edit_marks(&shown), name, "{name:?}");
        }
    }

    #[test]
    fn half_of_the_boxes_pair_never_reaches_the_name() {
        // End, then Backspace: the closing mark is gone and the box looks the same. Enter must not leave the opening one in the name.
        assert_eq!(strip_edit_marks("\u{2067}سلام.mp4"), "سلام.mp4");
        // Home, then Delete: the opening mark is gone
        assert_eq!(strip_edit_marks("سلام.mp4\u{2069}"), "سلام.mp4");
        // the same with a name that has a pair of its own: only the box's half goes
        assert_eq!(strip_edit_marks("\u{2067}سلام \u{2066}clip\u{2069}.mp4"), "سلام \u{2066}clip\u{2069}.mp4");
        // and a text the box never wrapped is left as it is
        assert_eq!(strip_edit_marks("clip.mp4"), "clip.mp4");
        assert_eq!(strip_edit_marks("clip \u{2067}سلام\u{2069}.mp4"), "clip \u{2067}سلام\u{2069}.mp4");
    }

    #[test]
    fn text_typed_outside_the_boxes_pair_does_not_save_the_marks() {
        // F2, End, "1" (issue 4751)
        assert_eq!(strip_edit_marks("\u{2067}ملف.txt\u{2069}1"), "ملف.txt1");
        // F2, Home, "x" and Home, space
        assert_eq!(strip_edit_marks("x\u{2067}ملف.txt\u{2069}"), "xملف.txt");
        assert_eq!(strip_edit_marks(" \u{2067}ملف.txt\u{2069}"), " ملف.txt");
        // a name that ends in a pair of its own keeps it
        assert_eq!(strip_edit_marks("clip \u{2067}سلام\u{2069}"), "clip \u{2067}سلام\u{2069}");
    }

    #[test]
    fn a_capacity_line_keeps_each_size_with_its_unit_in_arabic() {
        assert_eq!(capacity_line("120 GB", "فارغ", "1.00 TB"), "\u{2067}\u{2066}120 GB\u{2069} فارغ / \u{2066}1.00 TB\u{2069}\u{2069}");
        assert_eq!(capacity_line("120 GB", "free", "1.00 TB"), "120 GB free / 1.00 TB");
    }

    #[test]
    fn a_capacity_line_with_arabic_units_needs_no_marks() {
        assert_eq!(capacity_line("120 غيغابايت", "فارغ", "1.00 تيرابايت"), "120 غيغابايت فارغ / 1.00 تيرابايت");
        assert_eq!(capacity_parts("120 غيغابايت", "فارغ", "1.00 تيرابايت"), Some(("120 غيغابايت فارغ".into(), "/ 1.00 تيرابايت".into())));
        assert_eq!(capacity_parts("120 GB", "فارغ", "1.00 TB"), None);
        assert_eq!(capacity_parts("120 GB", "free", "1.00 TB"), None);
    }

    #[test]
    fn a_size_after_a_latin_name_is_embedded_only_with_an_arabic_unit() {
        assert_eq!(size_after_name("3.70 غيغابايت"), "\u{202B}3.70 غيغابايت\u{202C}");
        assert_eq!(size_after_name("3.70 GB"), "3.70 GB");
        assert_eq!(size_after_name("3,70 ГБ"), "3,70 ГБ");
    }

    #[test]
    fn a_rows_children_are_counted_from_the_left() {
        assert_eq!((0..4).map(|i| place_from_the_left(i, 4, false)).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert_eq!((0..4).map(|i| place_from_the_left(i, 4, true)).collect::<Vec<_>>(), [3, 2, 1, 0]);
    }

    #[test]
    fn only_left_and_right_change_with_the_reading_direction() {
        for (key, rtl) in [("left", "right"), ("right", "left"), ("up", "up"), ("home", "home"), ("enter", "enter")] {
            assert_eq!(key_along_reading(key, true), rtl);
            assert_eq!(key_along_reading(key, false), key);
        }
    }
}
