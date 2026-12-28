//! A result and the keystrokes waiting for it belong to one edit in one opening.

use std::ops::Range;

use rf_ui::input::{grapheme_stop, step, word_at};
use rf_win::winkey::ClipKey;
use unicode_segmentation::UnicodeSegmentation;

/// Keep pasted search text bounded so a huge clipboard item cannot stall search or shaping (issue 5981).
const MAX_QUERY_BYTES: usize = 256;

#[derive(Default)]
pub(super) struct Query {
    pub text: String,
    pub anchor: usize,
    pub head: usize,
    pub accent: Option<char>,
    pub revision: u64,
    pub running: bool,
    pub waiting: Vec<ClipKey>,
}

fn fit_graphemes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes { return s; }
    let mut end = 0;
    for (i, g) in s.grapheme_indices(true) {
        if i + g.len() > max_bytes { break; }
        end = i + g.len();
    }
    &s[..end]
}

fn sanitize_paste(raw: &str) -> String {
    // Stop shortly past MAX_QUERY_BYTES so a multi-megabyte clipboard cannot stall the UI thread (issue 5981).
    let limit = MAX_QUERY_BYTES + 64;
    let mut out = String::with_capacity(raw.len().min(MAX_QUERY_BYTES));
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') { chars.next(); }
                out.push(' ');
            }
            '\n' => out.push(' '),
            '\t' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

impl Query {
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn has_selection(&self) -> bool {
        self.anchor != self.head
    }

    pub fn selected(&self) -> &str {
        &self.text[self.range()]
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.anchor = 0;
        self.head = 0;
        self.accent = None;
    }

    fn replace_selection(&mut self, input: &str) -> bool {
        let r = self.range();
        let room = MAX_QUERY_BYTES.saturating_sub(self.text.len() - r.len());
        let add = fit_graphemes(input, room);
        if r.is_empty() && add.is_empty() {
            return false;
        }
        self.text.replace_range(r.clone(), add);
        self.head = r.start + add.len();
        self.anchor = self.head;
        true
    }

    pub fn dead(&mut self, accent: char) -> bool {
        let mut changed = false;
        if self.has_selection() {
            let r = self.range();
            self.text.replace_range(r.clone(), "");
            self.anchor = r.start;
            self.head = r.start;
            changed = true;
        }
        if let Some(previous) = self.accent.replace(accent) {
            let mut buf = [0u8; 4];
            if self.replace_selection(previous.encode_utf8(&mut buf)) {
                changed = true;
            }
        }
        changed
    }

    pub fn append(&mut self, text: &str) -> bool {
        if let Some(accent) = self.accent.take() {
            let composed = rf_core::emoji::compose(accent, text);
            self.replace_selection(&composed)
        } else {
            self.replace_selection(text)
        }
    }

    pub fn paste(&mut self, raw: &str) -> bool {
        let clean = sanitize_paste(raw);
        if clean.is_empty() {
            return false;
        }
        self.accent = None;
        self.replace_selection(&clean)
    }

    pub fn backspace(&mut self, word: bool) -> bool {
        if self.accent.take().is_some() {
            return false;
        }
        if self.has_selection() {
            let r = self.range();
            self.text.replace_range(r.clone(), "");
            self.anchor = r.start;
            self.head = r.start;
            return true;
        }
        if self.head == 0 {
            return false;
        }
        let prev = step(&self.text, self.head, true, word);
        self.text.replace_range(prev..self.head, "");
        self.anchor = prev;
        self.head = prev;
        true
    }

    pub fn delete(&mut self, word: bool) -> bool {
        self.accent = None;
        if self.has_selection() {
            let r = self.range();
            self.text.replace_range(r.clone(), "");
            self.anchor = r.start;
            self.head = r.start;
            return true;
        }
        if self.head >= self.text.len() {
            return false;
        }
        let next = step(&self.text, self.head, false, word);
        self.text.replace_range(self.head..next, "");
        self.anchor = self.head;
        true
    }

    pub fn cut(&mut self) -> Option<String> {
        if !self.has_selection() {
            return None;
        }
        self.accent = None;
        let r = self.range();
        let text = self.text[r.clone()].to_owned();
        self.text.replace_range(r.clone(), "");
        self.anchor = r.start;
        self.head = r.start;
        Some(text)
    }

    pub fn select_all(&mut self) -> bool {
        self.accent = None;
        let changed = self.anchor != 0 || self.head != self.text.len();
        self.anchor = 0;
        self.head = self.text.len();
        changed
    }

    pub fn move_horizontal(&mut self, left: bool, word: bool, extend: bool, rtl: bool) -> bool {
        self.accent = None;
        let back = left != rtl;
        if !extend && self.has_selection() {
            let r = self.range();
            let target = if back { r.start } else { r.end };
            self.anchor = target;
            self.head = target;
            return true;
        }
        let next = step(&self.text, self.head, back, word);
        let changed = next != self.head || (!extend && self.anchor != next);
        self.head = next;
        if !extend { self.anchor = next; }
        changed
    }

    pub fn move_edge(&mut self, start: bool, extend: bool) -> bool {
        self.accent = None;
        let target = if start { 0 } else { self.text.len() };
        let changed = target != self.head || (!extend && self.anchor != target);
        self.head = target;
        if !extend { self.anchor = target; }
        changed
    }

    pub fn set_caret(&mut self, byte: usize, extend: bool) {
        let at = grapheme_stop(&self.text, byte);
        self.accent = None;
        self.head = at;
        if !extend { self.anchor = at; }
    }

    pub fn select_word_at(&mut self, byte: usize) {
        let at = grapheme_stop(&self.text, byte);
        self.accent = None;
        let r = word_at(&self.text, at);
        self.anchor = r.start;
        self.head = r.end;
    }

    /// Splice any pending dead accent at the caret so shaping and painting see one string (issue 5981).
    pub fn display(&self) -> (String, usize, Range<usize>, Option<Range<usize>>) {
        let Some(accent) = self.accent else {
            return (self.text.clone(), self.head, self.range(), None);
        };
        let mut s = String::with_capacity(self.text.len() + accent.len_utf8());
        s.push_str(&self.text[..self.head]);
        s.push(accent);
        let end = s.len();
        s.push_str(&self.text[self.head..]);
        (s, end, end..end, Some(self.head..end))
    }

    /// Subtract the temporary dead-accent bytes when mouse hit-testing [`Self::display`] (issue 5981).
    pub fn display_to_text(&self, display_byte: usize) -> usize {
        let Some(accent) = self.accent else {
            return grapheme_stop(&self.text, display_byte);
        };
        let len = accent.len_utf8();
        let raw = if display_byte <= self.head {
            display_byte
        } else if display_byte <= self.head + len {
            self.head
        } else {
            display_byte - len
        };
        grapheme_stop(&self.text, raw)
    }

    pub fn edited(&mut self) {
        self.revision += 1;
        self.waiting.clear();
    }

    pub fn accepts(&self, revision: u64) -> bool {
        self.revision == revision && !self.text.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_enter_and_an_old_scan_cannot_choose_after_an_edit() {
        let mut q = Query::default();
        q.append("he");
        q.edited();
        let first = q.revision;
        q.waiting.push(ClipKey::Enter);
        q.append("a");
        q.edited();
        assert!(!q.accepts(first));
        assert!(q.waiting.is_empty());
        assert!(q.accepts(q.revision));
    }

    #[test]
    fn backspace_cancels_a_dead_key_then_removes_a_whole_grapheme() {
        let mut q = Query::default();
        q.append("ae\u{301}");
        q.accent = Some('^');
        assert!(!q.backspace(false));
        assert!(q.backspace(false));
        assert_eq!(q.text, "a");
        q.accent = Some('´');
        q.append("e");
        assert_eq!(q.text, "aé");
    }

    #[test]
    fn selection_cut_paste_and_word_edits_keep_utf8_boundaries() {
        let mut q = Query::default();
        assert!(q.append("red heart"));
        assert!(q.select_all());
        assert_eq!(q.selected(), "red heart");
        assert_eq!(q.cut().as_deref(), Some("red heart"));
        assert!(q.text.is_empty());
        assert_eq!(q.cut(), None);

        // Paste normalizes newlines/tabs and drops control chars.
        assert!(q.paste("kırmızı\r\nkalp\t\u{0007}"));
        assert_eq!(q.text, "kırmızı kalp");
        assert!(q.move_horizontal(true, true, true, false));
        assert_eq!(q.selected(), "kalp");
        assert!(q.paste("yüz"));
        assert_eq!(q.text, "kırmızı yüz");

        // Ctrl+Backspace deletes the preceding word; Delete removes forward.
        assert!(q.backspace(true));
        assert_eq!(q.text, "kırmızı ");
        assert!(q.move_edge(true, false));
        assert!(q.delete(true));
        assert_eq!(q.text, " ");
        assert!(q.delete(false));
        assert!(q.text.is_empty());
    }

    #[test]
    fn shift_selection_and_collapse_respect_ltr_and_rtl() {
        let mut q = Query::default();
        q.append("heart");
        assert!(q.move_horizontal(true, false, true, false));
        assert!(q.move_horizontal(true, false, true, false));
        assert_eq!(q.selected(), "rt");
        // Collapsing left lands at start of selection; typing inserts in place.
        assert!(q.move_horizontal(true, false, false, false));
        assert!(!q.has_selection());
        assert_eq!(q.head, 3);
        q.append("X");
        assert_eq!(q.text, "heaXrt");

        // RTL Arabic text: visual left moves forward in logical order.
        let mut ar = Query::default();
        ar.append("قلب");
        assert!(ar.move_edge(true, false));
        assert!(ar.move_horizontal(true, false, true, true));
        assert_eq!(ar.selected(), "ق");
        assert!(ar.move_horizontal(false, false, false, true));
        assert_eq!(ar.head, 0);
    }

    #[test]
    fn paste_is_capped_on_grapheme_boundaries_and_empty_paste_keeps_selection() {
        let mut q = Query::default();
        q.append("keep");
        q.select_all();
        assert!(!q.paste("\t\u{0000}"));
        assert_eq!(q.selected(), "keep");

        q.clear();
        let big = "👩‍💻".repeat(40);
        assert!(q.paste(&big));
        assert!(q.text.len() <= MAX_QUERY_BYTES);
        assert_eq!(q.text.len() % "👩‍💻".len(), 0);
    }

    #[test]
    fn mouse_click_word_select_and_dead_key_display_mapping() {
        let mut q = Query::default();
        q.append("happy face");
        q.select_word_at(2);
        assert_eq!(q.selected(), "happy");
        assert!(q.dead('^'));
        assert_eq!(q.text, " face");
        let (shown, caret, sel, accent) = q.display();
        assert_eq!(shown, "^ face");
        assert_eq!(caret, 1);
        assert!(sel.is_empty());
        assert_eq!(accent, Some(0..1));
        assert_eq!(q.display_to_text(0), 0);
        assert_eq!(q.display_to_text(1), 0);
        assert_eq!(q.display_to_text(2), 1);
    }
}
