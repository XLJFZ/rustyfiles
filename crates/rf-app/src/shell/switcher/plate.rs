//! The mark of the selected card where the switcher has no glass: a plate that slides from card to card. With glass the mark is the
//! engine's lens (`rf_glass`, `spring.rs`), and this moves the same way: each edge is a spring of its own and the edges in front of
//! the travel are the stiffer ones, so the plate stretches like a drop on its way. Pure arithmetic on a time in ms.

use rf_win::dock::Rect;
use rf_win::dock::spring::Spring;

/// The lens's two springs in the terms of `dock::spring` (one period without damping: 2 pi / 22 and 2 pi / 15 seconds; damping 0.82).
const LEAD_MS: f32 = 285.6;
const TRAIL_MS: f32 = 418.9;
const BOUNCE: f32 = 0.18;
/// Within this of its target (px) an edge is there.
const EPS: f32 = 0.25;
/// A centre that moves less than this (px) along an axis does not travel along it.
const TRAVEL_EPS: f32 = 0.5;

/// left, top, right, bottom in the window's device px.
type Edges = [f32; 4];

pub struct Plate {
    /// Which card it marks (the window's handle): another key means the selection moved.
    key: isize,
    to: Edges,
    /// How far each edge was from its target, and how fast it moved, at `since`.
    off: Edges,
    vel: Edges,
    ms: Edges,
    since: f32,
}

fn edges(r: Rect) -> Edges {
    [r.left as f32, r.top as f32, r.right as f32, r.bottom as f32]
}

impl Plate {
    /// At rest on a card.
    pub fn at(key: isize, r: Rect) -> Plate {
        Plate { key, to: edges(r), off: [0.0; 4], vel: [0.0; 4], ms: [LEAD_MS; 4], since: 0.0 }
    }

    /// The selected card and its place now. The same card at the same place changes nothing; anything else is slid to from where the
    /// plate is, keeping its speed (`animate` false: it is there at once).
    pub fn go(&mut self, key: isize, r: Rect, now: f32, animate: bool) {
        let to = edges(r);
        if self.key == key && self.to == to {
            return;
        }
        if !animate {
            *self = Plate::at(key, r);
            return;
        }
        let (dx, dy) = ((to[0] + to[2] - self.to[0] - self.to[2]) / 2.0, (to[1] + to[3] - self.to[1] - self.to[3]) / 2.0);
        // (the near edge, the far edge) along an axis: the far one leads when the travel is towards it
        let pair = |d: f32| if d > TRAVEL_EPS { (TRAIL_MS, LEAD_MS) } else if d < -TRAVEL_EPS { (LEAD_MS, TRAIL_MS) } else { (LEAD_MS, LEAD_MS) };
        let ((left, right), (top, bottom)) = (pair(dx), pair(dy));
        for i in 0..4 {
            let (off, vel) = self.edge(i, now);
            self.off[i] = self.to[i] + off - to[i];
            self.vel[i] = vel;
        }
        (self.key, self.to, self.ms, self.since) = (key, to, [left, top, right, bottom], now);
    }

    fn edge(&self, i: usize, now: f32) -> (f32, f32) {
        Spring::new(self.ms[i], BOUNCE).at(self.off[i], self.vel[i], now - self.since)
    }

    /// Where it is now (left, top, right, bottom), and whether it is still on its way.
    pub fn place(&self, now: f32) -> (Edges, bool) {
        let rests = |i: usize| now - self.since >= Spring::new(self.ms[i], BOUNCE).settle_ms(self.off[i], self.vel[i], EPS);
        if (0..4).all(rests) {
            return (self.to, false);
        }
        (std::array::from_fn(|i| self.to[i] + self.edge(i, now).0), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Rect = Rect { left: 20, top: 20, right: 280, bottom: 220 };
    const B: Rect = Rect { left: 300, top: 20, right: 560, bottom: 220 };

    #[test]
    fn it_slides_to_the_next_card_stretching_and_comes_to_rest_on_it() {
        let mut p = Plate::at(1, A);
        assert_eq!(p.place(0.0), ([20.0, 20.0, 280.0, 220.0], false));
        p.go(2, B, 1000.0, true);
        assert_eq!(p.place(1000.0), ([20.0, 20.0, 280.0, 220.0], true), "it starts where it was");
        let (mid, moving) = p.place(1080.0);
        assert!(moving && mid[0] > 20.0 && mid[0] < 300.0);
        assert!(mid[2] - mid[0] > 265.0, "the front edge runs ahead: it is wider on the way");
        assert_eq!((mid[1], mid[3]), (20.0, 220.0), "nothing moves up or down");
        assert_eq!(p.place(2500.0), ([300.0, 20.0, 560.0, 220.0], false));
    }

    #[test]
    fn a_step_back_on_the_way_turns_without_a_jump() {
        let mut p = Plate::at(1, A);
        p.go(2, B, 0.0, true);
        let (before, _) = p.place(90.0);
        p.go(1, A, 90.0, true);
        let (after, moving) = p.place(90.0);
        assert!(moving && before.iter().zip(after).all(|(a, b)| (a - b).abs() < 0.01), "{before:?} {after:?}");
        assert_eq!(p.place(2000.0), ([20.0, 20.0, 280.0, 220.0], false));
    }

    #[test]
    fn without_animations_it_jumps_and_the_same_card_again_is_no_move() {
        let mut p = Plate::at(1, A);
        p.go(2, B, 0.0, false);
        assert_eq!(p.place(0.0), ([300.0, 20.0, 560.0, 220.0], false));
        p.go(2, B, 5.0, true);
        assert!(!p.place(5.0).1);
    }
}
