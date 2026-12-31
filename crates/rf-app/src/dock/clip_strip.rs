//! The clipboard history on the right island (the user, 2026-12-30): the wheel over the clock moves everything on the island up like a
//! strip, and the copied entries come from below, the newest first, one a notch; turned back, the clock is on top. An entry that is
//! rested on for a second is copied again. The wait is told by the island's outline, which fills from the middle of the bottom edge up
//! both sides and closes at the top.
//!
//! Nothing is copied when the wheel goes back to the clock or the pointer leaves the island. Pure: times come in, places go out;
//! `right.rs` draws it and does the copying.

use rf_win::dock::spring::Spring;

use super::level_bar::Glide;

/// How long an entry is rested on before it is copied, in ms.
pub const REST_MS: u64 = 1000;
/// How long the copied entry stays with its tick, in ms.
pub const TOLD_MS: u64 = 900;
/// The outline's width, in dock units.
pub const LINE: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The wheel is being turned, or an entry is rested on.
    Looking,
    /// The entry is on its way to the clipboard.
    Copying,
    Copied,
    /// On the way back to the clock.
    Leaving,
}

/// The strip while it is on the island. Page 0 is the island as it always is, page n the entry `rows[n - 1]`.
#[derive(Clone, Debug)]
pub struct ClipStrip<T> {
    pub rows: Vec<T>,
    pos: Glide,
    at: usize,
    phase: Phase,
    /// When the phase began, or the wheel was last turned.
    since: u64,
    /// Leaves with a full outline (an entry was copied), which fades on the way.
    full: bool,
}

/// A page on the island now: which one, how far below its place (in island heights) and how opaque.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub page: usize,
    pub below: f32,
    pub alpha: f32,
}

impl<T: Clone> ClipStrip<T> {
    pub fn new(rows: Vec<T>) -> ClipStrip<T> {
        ClipStrip { rows, pos: Glide::resting(0.0, Spring::new(380.0, 0.2)), at: 0, phase: Phase::Looking, since: 0, full: false }
    }

    /// The wheel was turned by `n` entries, down the list or (negative) back up. Back at the clock the strip is over.
    pub fn turn(&mut self, n: i32, now: u64, animate: bool) {
        if self.phase == Phase::Leaving {
            return;
        }
        self.at = self.at.saturating_add_signed(n as isize).min(self.rows.len());
        self.phase = if self.at == 0 { Phase::Leaving } else { Phase::Looking };
        self.since = now;
        self.pos.go(self.at as f32, now, animate);
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The entry the strip stands on.
    pub fn current(&self) -> Option<&T> {
        self.rows.get(self.at.checked_sub(1)?)
    }

    /// The entry was rested on long enough.
    pub fn due(&self, now: u64) -> bool {
        self.phase == Phase::Looking && self.at > 0 && now.saturating_sub(self.since) >= REST_MS
    }

    pub fn copying(&mut self, now: u64) {
        (self.phase, self.since) = (Phase::Copying, now);
    }

    /// The clipboard's answer. One that comes after the wheel was turned on is about an entry that is not shown any more.
    pub fn copied(&mut self, done: bool, now: u64, animate: bool) {
        if self.phase != Phase::Copying {
            return;
        }
        if done {
            (self.phase, self.since, self.full) = (Phase::Copied, now, true);
        } else {
            self.leave(now, animate);
        }
    }

    /// The tick was shown long enough.
    pub fn told(&self, now: u64) -> bool {
        self.phase == Phase::Copied && now.saturating_sub(self.since) >= TOLD_MS
    }

    /// Back to the clock, straight from the entry it stands on and not past all the newer ones.
    pub fn leave(&mut self, now: u64, animate: bool) {
        if self.phase == Phase::Leaving {
            return;
        }
        self.full = self.phase == Phase::Copied;
        if let Some(row) = self.current().cloned() {
            self.rows = vec![row];
            self.pos.shift(1.0 - self.at as f32);
        }
        (self.at, self.phase, self.since) = (0, Phase::Leaving, now);
        self.pos.go(0.0, now, animate);
    }

    /// Back at rest: the island has nothing left to draw of it.
    pub fn gone(&self, now: u64) -> bool {
        self.phase == Phase::Leaving && self.pos.settled(now)
    }

    /// It needs another frame: it glides, or the outline fills.
    pub fn moving(&self, now: u64) -> bool {
        !self.pos.settled(now) || self.phase == Phase::Looking && !self.due(now)
    }

    /// The pages that can be seen now.
    pub fn pages(&self, now: u64) -> Vec<Page> {
        let a = self.pos.at(now);
        (0..=self.rows.len())
            .map(|page| (page, page as f32 - a))
            .filter(|(_, below)| below.abs() < 1.0)
            .map(|(page, below)| Page { page, below, alpha: (1.0 - below.abs() * 1.15).clamp(0.0, 1.0) })
            .collect()
    }

    /// How much of the outline is filled, and how opaque it is.
    pub fn outline(&self, now: u64) -> (f32, f32) {
        match self.phase {
            Phase::Looking => ((now.saturating_sub(self.since) as f32 / REST_MS as f32).min(1.0), 1.0),
            Phase::Copying | Phase::Copied => (1.0, 1.0),
            Phase::Leaving => (if self.full { 1.0 } else { 0.0 }, self.pos.at(now).clamp(0.0, 1.0)),
        }
    }
}

/// The two halves of a rounded outline `w` by `h`, each from the middle of the bottom edge up its side towards the middle of the top
/// one, as far as `filled` (0 to 1) of the way.
pub fn outline(w: f32, h: f32, radius: f32, filled: f32) -> [Vec<(f32, f32)>; 2] {
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let mid = w / 2.0;
    // the right half, whole
    let mut all = vec![(mid, h)];
    let mut corner = |cx: f32, cy: f32, from: f32| {
        for i in 0..=16 {
            let a = from - std::f32::consts::FRAC_PI_2 * i as f32 / 16.0;
            all.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    corner(w - r, h - r, std::f32::consts::FRAC_PI_2);
    corner(w - r, r, 0.0);
    all.push((mid, 0.0));
    let step = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
    let mut left = all.windows(2).map(|p| step(p[0], p[1])).sum::<f32>() * filled.clamp(0.0, 1.0);
    let mut right = vec![all[0]];
    for p in all.windows(2) {
        let len = step(p[0], p[1]);
        if left <= 0.0 {
            break;
        }
        if len > 0.0 {
            let t = (left / len).min(1.0);
            right.push((p[0].0 + (p[1].0 - p[0].0) * t, p[0].1 + (p[1].1 - p[0].1) * t));
        }
        left -= len;
    }
    let mirrored = right.iter().map(|(x, y)| (w - x, *y)).collect();
    [right, mirrored]
}

#[cfg(test)]
mod tests {
    use super::{ClipStrip, Phase, REST_MS, TOLD_MS, outline};

    #[test]
    fn an_entry_rested_on_is_copied_once_and_the_clock_comes_back() {
        let mut s = ClipStrip::new(vec!["a", "b", "c"]);
        s.turn(2, 1000, true);
        assert_eq!(s.current(), Some(&"b"));
        assert!(!s.due(1000 + REST_MS - 1) && s.due(1000 + REST_MS));
        s.copying(2000);
        assert!(!s.due(9000), "not a second time");
        s.copied(true, 2010, true);
        assert!(s.phase() == Phase::Copied && !s.told(2011) && s.told(2010 + TOLD_MS));
        s.leave(3000, true);
        // straight back: the entry above the clock's place is the one that was shown
        let pages = s.pages(3000);
        assert!(pages.len() == 1 && pages[0].page == 1 && s.rows == ["b"]);
        assert_eq!(s.outline(3000), (1.0, 1.0));
        assert!(!s.gone(3000) && s.gone(9000));
        assert_eq!(s.pages(9000)[0].page, 0);
    }

    #[test]
    fn another_turn_starts_the_wait_again() {
        let mut s = ClipStrip::new(vec!["a", "b"]);
        s.turn(1, 0, true);
        s.turn(1, 900, true);
        assert!(!s.due(1000) && s.due(1900));
        s.turn(5, 1000, true);
        assert_eq!(s.current(), Some(&"b"), "the oldest is the end");
        s.copying(2000);
        s.turn(-1, 2001, true);
        s.copied(true, 2010, true);
        assert_eq!(s.phase(), Phase::Looking, "the answer was about the entry before");
    }

    #[test]
    fn back_at_the_clock_or_left_nothing_is_copied() {
        let mut s = ClipStrip::new(vec!["a", "b"]);
        s.turn(1, 0, true);
        s.turn(-1, 100, true);
        assert!(s.phase() == Phase::Leaving && !s.due(9000) && s.gone(9000));
        let mut s = ClipStrip::new(vec!["a", "b"]);
        s.turn(2, 0, true);
        s.leave(500, true);
        s.turn(1, 510, true);
        assert!(!s.due(9000) && s.gone(9000) && s.outline(510).0 == 0.0);
        let mut s = ClipStrip::new(vec!["a"]);
        s.turn(1, 0, false);
        s.copying(1000);
        s.copied(false, 1100, false);
        assert!(s.gone(1100), "the clipboard refused: no tick, and without animations it is back at once");
    }

    #[test]
    fn the_outline_climbs_both_sides_from_the_middle_of_the_bottom() {
        let [right, left] = outline(200.0, 40.0, 20.0, 0.0);
        assert_eq!((right.len(), left.len()), (1, 1));
        let [right, left] = outline(200.0, 40.0, 20.0, 0.25);
        assert!(right.iter().all(|p| p.0 >= 100.0) && left.iter().all(|p| p.0 <= 100.0));
        assert!(right.last().unwrap().1 > 20.0, "still in the lower half");
        assert!((right.last().unwrap().0 + left.last().unwrap().0 - 200.0).abs() < 0.01);
        for half in outline(200.0, 40.0, 20.0, 1.0) {
            let end = half.last().unwrap();
            assert!((end.0 - 100.0).abs() < 0.1 && end.1.abs() < 0.1, "they meet at the top");
        }
    }
}
