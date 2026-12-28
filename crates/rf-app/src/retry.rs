//! When something that failed is tried again without anybody asking: soon at first, then ever more rarely, and in the end not at all.
//! Used for a folder that could not be watched (`folder_view`, issue 6346).

use std::time::{Duration, Instant};

/// How long to wait after `tries` failed tries on schedule and one more. None: no more tries.
pub fn wait(tries: usize) -> Option<Duration> {
    const MIN: u64 = 60;
    const HOUR: u64 = 60 * MIN;
    const WAITS: [u64; 11] = [1, 5, 15, 30, MIN, 10 * MIN, HOUR, 3 * HOUR, 6 * HOUR, 12 * HOUR, 24 * HOUR];
    WAITS.get(tries).map(|s| Duration::from_secs(*s))
}

/// Where in the schedule something is. A new one starts from the first wait.
#[derive(Default)]
pub struct Schedule {
    tries: usize,
    due: Option<Instant>,
}

impl Schedule {
    /// A try failed at `now`: how long until the next one, None for never. A try out of turn, made before the scheduled one was due,
    /// changes nothing about when that one comes.
    pub fn failed(&mut self, now: Instant) -> Option<Duration> {
        if let Some(due) = self.due
            && due > now
        {
            return Some(due - now);
        }
        let wait = wait(self.tries)?;
        self.tries += 1;
        self.due = Some(now + wait);
        Some(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::{Schedule, wait};
    use std::time::{Duration, Instant};

    const SECONDS: [u64; 11] = [1, 5, 15, 30, 60, 600, 3600, 10800, 21600, 43200, 86400];

    #[test]
    fn the_waits_grow_from_a_second_to_a_day_and_end() {
        let waits: Vec<u64> = (0..).map_while(wait).map(|w| w.as_secs()).collect();
        assert_eq!(waits, SECONDS);
        assert_eq!(wait(usize::MAX), None);
    }

    #[test]
    fn a_try_out_of_turn_keeps_the_place_in_the_schedule() {
        let mut now = Instant::now();
        let mut s = Schedule::default();
        for wait in SECONDS {
            let wait = Duration::from_secs(wait);
            assert_eq!(s.failed(now), Some(wait));
            assert_eq!(s.failed(now + wait / 4), Some(wait - wait / 4), "the window came to the front");
            now += wait;
        }
        assert_eq!(s.failed(now), None);
        assert_eq!(s.failed(now + Duration::from_secs(1)), None);
        assert_eq!(Schedule::default().failed(now), Some(Duration::from_secs(1)), "started anew");
    }
}
