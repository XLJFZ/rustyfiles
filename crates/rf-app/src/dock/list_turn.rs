//! One list that takes the place of another (the lists of the tiles, in the control centre): the old one goes quickly, and only
//! then does the new one come, so that the words of the two never lie over each other.
//!
//! Pure: the time is the caller's, in ms.

/// How long a whole list takes to go, and to come.
const OUT_MS: f32 = 65.0;
const IN_MS: f32 = 105.0;

/// Which list is seen, and how much of it. Turned round in the middle it goes on from what is seen at that moment.
#[derive(Clone, Copy, Debug)]
pub struct ListTurn<T> {
    /// The list on its way out, when there is one, and the one that stands at the end.
    old: Option<T>,
    to: Option<T>,
    /// How much was seen (0 to 1) of the one that was on the screen when this motion began.
    from: f32,
    started_ms: u64,
}

impl<T: Copy + PartialEq> ListTurn<T> {
    pub const fn new() -> ListTurn<T> {
        ListTurn { old: None, to: None, from: 1.0, started_ms: 0 }
    }

    /// No list is out any more: the next one does not take the place of this one.
    pub fn clear(&mut self) {
        *self = ListTurn::new();
    }

    /// The list to show from now on; the same one again starts nothing. Without `animate`, and the first time, it is there at once.
    pub fn set(&mut self, to: T, now_ms: u64, animate: bool) {
        if self.to == Some(to) {
            return;
        }
        *self = match self.seen(now_ms).filter(|_| animate) {
            None => ListTurn { to: Some(to), ..ListTurn::new() },
            // (the one on its way out is wanted again: it comes back from where it is)
            Some((shown, seen)) if shown == to => ListTurn { old: None, to: Some(to), from: seen, started_ms: now_ms },
            Some((shown, seen)) => ListTurn { old: Some(shown), to: Some(to), from: seen, started_ms: now_ms },
        };
    }

    /// The one list that is drawn now, and how much of it is seen (0 to 1).
    pub fn seen(&self, now_ms: u64) -> Option<(T, f32)> {
        let to = self.to?;
        let t = now_ms.saturating_sub(self.started_ms) as f32;
        let (t, from) = match self.old {
            Some(old) if t < self.out_ms() => return Some((old, self.from - t / OUT_MS)),
            Some(_) => (t - self.out_ms(), 0.0),
            None => (t, self.from),
        };
        Some((to, (from + t / IN_MS).min(1.0)))
    }

    /// The list that is going, and the one that comes after it, while the first is still drawn or the second is not there whole.
    pub fn between(&self, now_ms: u64) -> Option<(T, T)> {
        if self.settled(now_ms) { None } else { self.old.zip(self.to) }
    }

    /// The drawn list is on its way out: it is no choice any more.
    pub fn leaving(&self, now_ms: u64) -> bool {
        self.seen(now_ms).map(|(shown, _)| shown) != self.to
    }

    /// Nothing moves, and no frame is needed.
    pub fn settled(&self, now_ms: u64) -> bool {
        self.seen(now_ms).is_none_or(|(shown, seen)| Some(shown) == self.to && seen >= 1.0)
    }

    fn out_ms(&self) -> f32 {
        self.from * OUT_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned() -> ListTurn<&'static str> {
        let mut l = ListTurn::new();
        l.set("wifi", 0, true);
        l.set("bluetooth", 1_000, true);
        l
    }

    #[test]
    fn the_first_list_and_a_list_without_animations_are_there_at_once() {
        let mut l = ListTurn::new();
        assert_eq!(l.seen(0), None);
        assert!(l.settled(0));
        l.set("wifi", 0, true);
        assert_eq!((l.seen(0), l.settled(0)), (Some(("wifi", 1.0)), true));
        l.set("bluetooth", 5, false);
        assert_eq!((l.seen(5), l.settled(5)), (Some(("bluetooth", 1.0)), true));
        l.clear();
        l.set("wifi", 9, true);
        assert!(l.settled(9));
    }

    #[test]
    fn the_old_list_is_gone_before_the_new_one_comes() {
        let l = turned();
        assert_eq!(l.seen(1_000), Some(("wifi", 1.0)));
        assert!(l.leaving(1_000) && l.between(1_030) == Some(("wifi", "bluetooth")));
        let (mut last, mut changes) = (l.seen(1_000).unwrap(), 0);
        for t in 1_001..1_300 {
            let is = l.seen(t).unwrap();
            if is.0 != last.0 {
                changes += 1;
                assert!(last.1 < 0.03 && is.1 < 0.03, "both nearly unseen at the change");
                assert_eq!(t, 1_065);
            }
            last = is;
        }
        assert_eq!(changes, 1);
        assert!(!l.settled(1_160) && l.settled(1_171));
        assert_eq!(l.between(1_171), None);
    }

    #[test]
    fn clicked_back_and_forth_nothing_jumps() {
        let mut l = turned();
        // back while the first is still going: it comes back from where it is
        let before = l.seen(1_030).unwrap();
        l.set("wifi", 1_030, true);
        assert_eq!(l.seen(1_030).unwrap(), before);
        assert!(!l.leaving(1_030) && l.settled(1_200));
        // and through many clicks, wherever they fall: no step of a ms is larger than the quicker of the two motions makes
        let mut l = turned();
        let names = ["wifi", "bluetooth", "ethernet"];
        let mut last = l.seen(1_000).unwrap();
        for t in 1_001..3_000u64 {
            if t % 37 == 0 {
                l.set(names[(t / 37 % 3) as usize], t, true);
            }
            let is = l.seen(t).unwrap();
            if is.0 == last.0 {
                assert!((is.1 - last.1).abs() < 0.017, "at {t}: {last:?} to {is:?}");
            } else {
                assert!(is.1 < 0.03 && last.1 < 0.03, "at {t}: {last:?} to {is:?}");
            }
            last = is;
        }
    }
}
