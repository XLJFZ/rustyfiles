//! Up and Down in a single-line rename box. Positions in the field are UTF-8 bytes.

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub(super) enum Arrow {
    Collapse(usize),
    Move(Caret),
}

pub(super) struct Caret {
    column: usize,
    from_end: bool,
    in_extension: bool,
}

// rtl::edit_text encloses an RTL name in two invisible marks. Neither is a column.
fn name(text: &str) -> &str {
    text.strip_prefix('\u{2067}').and_then(|s| s.strip_suffix('\u{2069}')).unwrap_or(text)
}

pub(super) fn arrow(text: &str, selection: Range<usize>, whole_name: bool, down: bool, from_end: bool) -> Arrow {
    if !selection.is_empty() {
        return Arrow::Collapse(if down { selection.end } else { selection.start });
    }
    let plain = name(text);
    let start = (text.len() - plain.len()) / 2;
    let at = selection.start.saturating_sub(start).min(plain.len());
    let (stem, _) = rf_core::rename::split_ext(plain, whole_name);
    let in_extension = at > stem.len();
    let part = if in_extension { plain } else { stem };
    let column = if from_end { part[at..].graphemes(true).count() } else { part[..at].graphemes(true).count() };
    Arrow::Move(Caret { column, from_end, in_extension })
}

impl Caret {
    /// The new box initially selects its stem. Stay inside that range even for a shorter name,
    /// unless the user was explicitly editing the extension.
    pub(super) fn position(&self, text: &str, stem: Range<usize>) -> usize {
        let part = if self.in_extension { name(text) } else { &text[stem.clone()] };
        let indices = part.grapheme_indices(true);
        let at = if self.from_end {
            indices.map(|(i, g)| i + g.len()).rev().nth(self.column).unwrap_or(0)
        } else {
            indices.map(|(i, _)| i).nth(self.column).unwrap_or(part.len())
        };
        stem.start + at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn move_to(old: &str, new: &str, from_end: bool, whole: bool) -> String {
        let at = old.find('|').unwrap();
        let old = old.replace('|', "");
        let Arrow::Move(caret) = arrow(&old, at..at, whole, true, from_end) else { panic!() };
        let plain = name(new);
        let start = (new.len() - plain.len()) / 2;
        let end = start + rf_core::rename::split_ext(plain, whole).0.len();
        let mut result = new.to_string();
        result.insert(caret.position(new, start..end), '|');
        result
    }

    #[test]
    fn first_arrow_collapses_a_selection_without_committing() {
        assert!(matches!(arrow("hello.txt", 1..4, false, false, false), Arrow::Collapse(1)));
        assert!(matches!(arrow("hello.txt", 1..4, false, true, false), Arrow::Collapse(4)));
    }

    #[test]
    fn count_visible_characters_not_bytes_or_code_points() {
        assert_eq!(move_to("실험_|001.csv", "abc002.csv", false, false), "abc|002.csv");
        assert_eq!(move_to("a|b", "👩‍💻가", false, false), "👩‍💻|가");
        assert_eq!(move_to("e\u{301}|x", "한글", false, false), "한|글");
    }

    #[test]
    fn ctrl_counts_from_the_stem_end_and_short_names_clamp() {
        assert_eq!(move_to("a_|01.csv", "측정_02.xlsx", true, false), "측정_|02.xlsx");
        assert_eq!(move_to("long|er.txt", "짧음.md", false, false), "짧음|.md");
        assert_eq!(move_to("|long.txt", "x.md", true, false), "|x.md");
        assert_eq!(move_to("x|.txt", "long.csv", true, false), "long|.csv");
        assert_eq!(move_to("|a", "b", false, false), "|b");
    }

    #[test]
    fn folders_hidden_extensions_and_explicit_extension_edits() {
        assert_eq!(move_to("a.0|1", "b.02", false, true), "b.0|2");
        assert_eq!(move_to("a.t|xt", "bb.csv", true, false), "bb.c|sv");
        assert_eq!(move_to(".|env", ".git", false, false), ".|git");
    }

    #[test]
    fn rtl_marks_are_outside_the_name() {
        assert_eq!(move_to("\u{2067}ب|ت.txt\u{2069}", "가나.csv", false, false), "가|나.csv");
        assert_eq!(move_to("a|b.csv", "\u{2067}بت.txt\u{2069}", false, false), "\u{2067}ب|ت.txt\u{2069}");
    }
}
