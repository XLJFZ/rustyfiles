//! The Recycle Bin's list in groups (issue 5520): the headings and the rows under them, and which of the groups are folded. The page
//! keeps the rows it shows in one list of places (its selection, its keys and its commands work on that), so what is here only says
//! which line of the list each of those rows is on.

use std::collections::HashSet;

use crate::folder_view::GroupBy;

/// What the bin can be grouped by. Its one date is the date of deletion, which stands where a folder has the modified date.
pub const KEYS: [GroupBy; 4] = [GroupBy::None, GroupBy::Type, GroupBy::Modified, GroupBy::Size];

/// A line of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// The heading of group `n`.
    Heading(usize),
    /// The shown row at this place.
    Row(usize),
}

#[derive(Default)]
pub struct Groups {
    /// Each group's heading and its items, in the order they are shown. Empty: the list is not grouped.
    groups: Vec<(String, Vec<usize>)>,
    /// The headings of the folded groups; they stay folded when the bin is read again.
    folded: HashSet<String>,
    lines: Vec<Line>,
}

impl Groups {
    pub fn set(&mut self, groups: Vec<(String, Vec<usize>)>) {
        self.groups = groups;
        self.lay_out();
    }

    /// Forgets the folded groups too: another grouping has other headings.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn on(&self) -> bool {
        !self.groups.is_empty()
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn heading(&self, n: usize) -> Option<(&str, usize, bool)> {
        self.groups.get(n).map(|(label, items)| (label.as_str(), items.len(), self.folded.contains(label)))
    }

    pub fn items(&self, n: usize) -> &[usize] {
        self.groups.get(n).map_or(&[], |(_, items)| items)
    }

    /// All items of all groups, the folded ones' too.
    pub fn count(&self) -> usize {
        self.groups.iter().map(|(_, items)| items.len()).sum()
    }

    pub fn fold(&mut self, n: usize, fold: bool) {
        let Some((label, _)) = self.groups.get(n) else { return };
        if fold {
            self.folded.insert(label.clone());
        } else {
            self.folded.remove(label);
        }
        self.lay_out();
    }

    /// Takes the headings away and gives the items of all groups, the folded ones' too, in their order.
    pub fn dissolve(&mut self) -> Vec<usize> {
        self.lines.clear();
        std::mem::take(&mut self.groups).into_iter().flat_map(|(_, items)| items).collect()
    }

    /// The items with a row of their own: those of the groups that are open.
    pub fn shown(&self) -> Vec<usize> {
        self.groups.iter().filter(|(label, _)| !self.folded.contains(label)).flat_map(|(_, items)| items.iter().copied()).collect()
    }

    fn lay_out(&mut self) {
        self.lines.clear();
        let mut place = 0;
        for (n, (label, items)) in self.groups.iter().enumerate() {
            self.lines.push(Line::Heading(n));
            if !self.folded.contains(label) {
                self.lines.extend((place..place + items.len()).map(Line::Row));
                place += items.len();
            }
        }
    }

    /// The line of the row at `place`: the headings above it push it down.
    pub fn line_of(&self, place: usize) -> usize {
        self.lines.iter().position(|l| *l == Line::Row(place)).unwrap_or(place)
    }

    /// The place of the row on a line of the list, or of the last one past its end. `None` on a heading.
    pub fn row_at(&self, line: usize) -> Option<usize> {
        match self.lines.get(line.min(self.lines.len().saturating_sub(1)))? {
            Line::Row(place) => Some(*place),
            _ => None,
        }
    }

    /// The places of the rows a selection box meets. The headings are as tall as the rows and are never part of it.
    pub fn band(&self, top: f32, bottom: f32, row_h: f32) -> Vec<usize> {
        let all: Vec<usize> = (0..self.lines.len()).collect();
        let met = rf_core::recycle_bin::band_selection(&all, &HashSet::new(), top, bottom, row_h);
        met.into_iter().filter_map(|l| if let Line::Row(place) = self.lines[l] { Some(place) } else { None }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Groups, Line};

    fn three() -> Groups {
        let mut g = Groups::default();
        g.set(vec![("PDF".into(), vec![4, 1]), ("ZIP".into(), vec![0]), ("TXT".into(), vec![3, 2])]);
        g
    }

    #[test]
    fn a_line_gives_its_row_and_a_heading_none() {
        let g = three();
        let rows: Vec<_> = (0..10).map(|l| g.row_at(l)).collect();
        assert_eq!(rows, [None, Some(0), Some(1), None, Some(2), None, Some(3), Some(4), Some(4), Some(4)]);
        assert_eq!(Groups::default().row_at(0), None);
    }

    #[test]
    fn a_folded_group_keeps_its_heading_and_its_count_and_gives_up_its_rows() {
        let mut g = three();
        assert_eq!(g.shown(), [4, 1, 0, 3, 2]);
        assert_eq!(g.lines().len(), 8);
        g.fold(0, true);
        assert_eq!(g.shown(), [0, 3, 2]);
        assert_eq!(g.lines(), [Line::Heading(0), Line::Heading(1), Line::Row(0), Line::Heading(2), Line::Row(1), Line::Row(2)]);
        assert_eq!(g.heading(0), Some(("PDF", 2, true)));
        assert_eq!(g.count(), 5, "the bar's count is of the items, folded or not");
        // the bin is read again: the same heading is still folded
        g.set(vec![("PDF".into(), vec![0]), ("ZIP".into(), vec![1])]);
        assert_eq!(g.shown(), [1]);
        g.fold(0, false);
        assert_eq!(g.shown(), [0, 1]);
        g.fold(1, true);
        assert_eq!(g.dissolve(), [0, 1], "nothing stays hidden without a heading to open it by");
        assert!(!g.on() && g.lines().is_empty());
    }

    #[test]
    fn a_row_is_found_under_the_headings_and_a_box_never_takes_a_heading() {
        let mut g = three();
        assert_eq!(g.line_of(0), 1);
        assert_eq!(g.line_of(2), 4);
        g.fold(0, true);
        assert_eq!(g.line_of(0), 2, "two headings above it now");
        // lines 32 high: from the middle of the second heading into the third one
        let mut met = g.band(40.0, 100.0, 32.0);
        met.sort();
        assert_eq!(met, [0]);
        assert!(g.band(0.0, 60.0, 32.0).is_empty());
    }
}
