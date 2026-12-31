//! The right island as one bar (the user, 2026-12-30): while the wheel is turned over the volume symbol, everything on the island
//! goes, the symbol slides to its left end on a spring, and the level fills the rest: a long bar and its number. A moment after the
//! last turn it all comes back the same way. Over the network symbol (its own switch) it is the brightness, with a bar for every
//! display that answers, all of them turned together.
//!
//! The island keeps its size, so nothing else on the dock moves. Pure: times come in, places go out; `right.rs` draws it.

use rf_win::dock::spring::Spring;

/// How long the bar stays after the last turn of the wheel, in ms.
pub const STAY_MS: u64 = 1300;
/// How much a notch of the wheel changes the brightness of every display, in hundredths.
pub const BRIGHTNESS_STEP: f32 = 0.05;
/// The bar's room (dock units): left of it the symbol, right of it the number.
pub const TRACK_LEFT: f32 = 50.0;
pub const TRACK_RIGHT: f32 = 54.0;
/// The symbol's place while the bar is open, from the island's left edge.
pub const SYMBOL_LEFT: f32 = 10.0;
/// The least height a display's row can be read at.
const ROW_MIN: f32 = 9.0;

/// What the bar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Volume,
    Brightness,
}

/// A number on its way to another one on a spring. Turned around in mid flight it keeps its speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    spring: Spring,
    /// The distance from the target and the speed at `start`.
    from: (f32, f32),
    start: u64,
    target: f32,
}

impl Glide {
    /// At rest at `at`.
    pub fn resting(at: f32, spring: Spring) -> Glide {
        Glide { spring, from: (0.0, 0.0), start: 0, target: at }
    }

    fn state(&self, now: u64) -> (f32, f32) {
        self.spring.at(self.from.0, self.from.1, now.saturating_sub(self.start) as f32)
    }

    pub fn at(&self, now: u64) -> f32 {
        self.target + self.state(now).0
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// From where it is now to `target`; there at once without animations.
    pub fn go(&mut self, target: f32, now: u64, animate: bool) {
        let (here, speed) = (self.at(now), self.state(now).1);
        self.from = if animate { (here - target, speed) } else { (0.0, 0.0) };
        self.start = now;
        self.target = target;
    }

    /// The whole way moved by `by`: where it is, where it goes; nothing of its motion changes.
    pub fn shift(&mut self, by: f32) {
        self.target += by;
    }

    pub fn settled(&self, now: u64) -> bool {
        now.saturating_sub(self.start) as f32 >= self.spring.settle_ms(self.from.0, self.from.1, 0.002)
    }
}

/// The bar while it is on the island.
#[derive(Clone, Debug)]
pub struct LevelBar {
    pub kind: Kind,
    /// 0: the island as it always is, 1: the bar.
    open: Glide,
    levels: Vec<Glide>,
    pub muted: bool,
    /// Which turn it was opened or kept open by: an older turn's timer does not close it.
    pub serial: u64,
}

impl LevelBar {
    /// Shut, with the levels as they are before the turn.
    pub fn new(kind: Kind, levels: &[f32]) -> LevelBar {
        LevelBar { kind, open: Glide::resting(0.0, Spring::new(420.0, 0.2)), levels: levels.iter().map(|l| Glide::resting(*l, Spring::smooth(260.0))).collect(), muted: false, serial: 0 }
    }

    /// The wheel was turned: open (or still open), with these levels.
    pub fn turned(&mut self, levels: &[f32], muted: bool, now: u64, animate: bool) {
        self.serial += 1;
        self.muted = muted;
        self.open.go(1.0, now, animate);
        // (a display came or went meanwhile: its bar starts where it is)
        self.levels.resize(levels.len(), Glide::resting(0.0, Spring::smooth(260.0)));
        for (g, l) in self.levels.iter_mut().zip(levels) {
            g.go(*l, now, animate);
        }
    }

    pub fn close(&mut self, now: u64, animate: bool) {
        self.open.go(0.0, now, animate);
    }

    /// Open, or on its way to it (not on its way back).
    pub fn is_open(&self) -> bool {
        self.open.target() > 0.5
    }

    /// Shut and at rest: the island has nothing left to draw of it.
    pub fn gone(&self, now: u64) -> bool {
        !self.is_open() && self.open.settled(now)
    }

    pub fn moving(&self, now: u64) -> bool {
        !self.open.settled(now) || self.levels.iter().any(|l| !l.settled(now))
    }

    pub fn look(&self, now: u64) -> Look {
        let o = self.open.at(now);
        Look { slide: o, row: 1.0 - (o * 1.9).clamp(0.0, 1.0), bar: ((o - 0.3) / 0.55).clamp(0.0, 1.0), levels: self.levels.iter().map(|l| (l.at(now).clamp(0.0, 1.0), l.target())).collect() }
    }
}

/// A frame of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// How far the symbol is on its way to the left end. It swings a little past 1.
    pub slide: f32,
    /// The opacity of the island's own row, and of the bar and its number: the one is gone before the other can be read.
    pub row: f32,
    pub bar: f32,
    /// Each bar's filled part now, and the level it goes to (the number says that one at once).
    pub levels: Vec<(f32, f32)>,
}

impl Look {
    /// The symbol's left edge, from its own place on the island.
    pub fn symbol_x(&self, own: f32) -> f32 {
        own + (SYMBOL_LEFT - own) * self.slide
    }
}

/// Every level turned by `notches`, all by the same amount. Each stops at its own end.
pub fn step_all(levels: &[f32], notches: i32) -> Vec<f32> {
    levels.iter().map(|l| (l + notches as f32 * BRIGHTNESS_STEP).clamp(0.0, 1.0)).collect()
}

/// The rows for `n` levels on an island `height` high: how many fit, and each one's height.
pub fn rows(n: usize, height: f32) -> (usize, f32) {
    let room = (height - 8.0).max(ROW_MIN);
    let n = n.clamp(1, (room / ROW_MIN) as usize);
    (n, (room / n as f32).min(18.0))
}

#[cfg(test)]
mod tests {
    use super::{Kind, LevelBar, SYMBOL_LEFT, rows, step_all};

    #[test]
    fn it_opens_stays_for_the_last_turn_and_goes() {
        let mut b = LevelBar::new(Kind::Volume, &[0.4]);
        b.turned(&[0.42], false, 1000, true);
        assert!(b.is_open() && b.moving(1010) && !b.gone(1010));
        let start = b.look(1000);
        assert!(start.row > 0.99 && start.bar == 0.0 && (start.symbol_x(80.0) - 80.0).abs() < 0.01);
        let open = b.look(3000);
        assert!(open.row == 0.0 && open.bar == 1.0 && (open.symbol_x(80.0) - SYMBOL_LEFT).abs() < 0.5);
        assert!((open.levels[0].0 - 0.42).abs() < 0.001 && !b.moving(3000));
        b.turned(&[0.44], false, 3000, true);
        assert_eq!(b.serial, 2, "the first turn's timer is not this one's");
        b.close(5000, true);
        assert!(!b.is_open() && !b.gone(5010) && b.gone(8000));
        assert!(b.look(8000).row > 0.99);
    }

    #[test]
    fn a_turn_on_the_way_back_goes_on_from_where_it_is() {
        let mut b = LevelBar::new(Kind::Volume, &[0.4]);
        b.turned(&[0.42], false, 0, true);
        b.close(2000, true);
        let before = b.look(2100).slide;
        b.turned(&[0.44], false, 2100, true);
        assert!((b.look(2100).slide - before).abs() < 0.001 && before > 0.05 && before < 0.999);
    }

    #[test]
    fn without_animations_it_is_there_and_gone_at_once() {
        let mut b = LevelBar::new(Kind::Brightness, &[0.5, 0.7]);
        b.turned(&[0.55, 0.75], false, 10, false);
        assert!(b.look(10).bar == 1.0 && !b.moving(10));
        b.close(20, false);
        assert!(b.gone(20));
    }

    #[test]
    fn the_displays_go_together_and_stop_at_their_own_ends() {
        let near = |a: Vec<f32>, b: [f32; 2]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.001);
        assert!(near(step_all(&[0.80, 0.65], -6), [0.50, 0.35]));
        assert!(near(step_all(&[0.98, 0.65], 1), [1.0, 0.70]));
        assert!(near(step_all(&[0.10, 0.02], -1), [0.05, 0.0]));
    }

    #[test]
    fn the_rows_fit_the_island() {
        assert_eq!(rows(1, 48.0), (1, 18.0));
        assert_eq!(rows(2, 48.0), (2, 18.0));
        assert_eq!(rows(9, 48.0).0, 4, "more displays than can be read: the first ones");
        assert_eq!(rows(3, 5.0).0, 1);
        for n in 1..6 {
            let (n, h) = rows(n, 48.0);
            assert!(n as f32 * h <= 40.01);
        }
    }
}
