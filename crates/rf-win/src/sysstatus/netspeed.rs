//! How fast the network is being used: the bytes received and sent a second, from the counters Windows keeps for every adapter
//! (`GetIfTable2`). No rights and no location consent are needed.
//!
//! ONLY THE CARDS IN THE MACHINE are counted (`HardwareInterface`) while they are up: what goes through a VPN or a virtual switch also
//! goes through the card under it, and would be counted twice. Traffic on the local network is counted too, as in Task Manager.
//!
//! Windows has no event for this, so the caller reads once a second, off the interface's thread, and only while the speed is on screen.

use std::time::Instant;

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

/// `HardwareInterface`, the first bit of `MIB_IF_ROW2::InterfaceAndOperStatusFlags`.
const HARDWARE_INTERFACE: u8 = 1;

/// One adapter's counters since it came up, bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Adapter {
    luid: u64,
    received: u64,
    sent: u64,
}

/// One reading of the counters. Two of them make a [`Rate`].
#[derive(Clone, Debug)]
pub struct Counters {
    at: Instant,
    adapters: Vec<Adapter>,
}

/// Bytes a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rate {
    pub down: u64,
    pub up: u64,
}

/// Reads the counters now. `None` when Windows does not give them or no network card is up. Blocks for a moment.
pub fn read() -> Option<Counters> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return None;
    }
    let at = Instant::now();
    // SAFETY: Windows made `table` with `NumEntries` rows after its head; it is read before it is given back
    let adapters: Vec<Adapter> = unsafe {
        let rows = std::slice::from_raw_parts((&raw const (*table).Table).cast::<MIB_IF_ROW2>(), (*table).NumEntries as usize);
        let adapters = rows
            .iter()
            .filter(|r| r.InterfaceAndOperStatusFlags._bitfield & HARDWARE_INTERFACE != 0 && r.OperStatus == IfOperStatusUp)
            .map(|r| Adapter { luid: r.InterfaceLuid.Value, received: r.InOctets, sent: r.OutOctets })
            .collect();
        FreeMibTable(table.cast());
        adapters
    };
    (!adapters.is_empty()).then_some(Counters { at, adapters })
}

/// The speed between two readings. An adapter that is in only one of them (it came up or went away in between) and one whose counters
/// began again count for nothing. `None` when no time went by.
pub fn rate(before: &Counters, now: &Counters) -> Option<Rate> {
    let secs = now.at.saturating_duration_since(before.at).as_secs_f64();
    if secs <= 0.0 {
        return None;
    }
    let (mut received, mut sent) = (0u64, 0u64);
    for a in &now.adapters {
        if let Some(b) = before.adapters.iter().find(|b| b.luid == a.luid) {
            received = received.saturating_add(a.received.saturating_sub(b.received));
            sent = sent.saturating_add(a.sent.saturating_sub(b.sent));
        }
    }
    Some(Rate { down: (received as f64 / secs) as u64, up: (sent as f64 / secs) as u64 })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Adapter, Counters, Rate, rate};

    fn counters(at: Instant, adapters: &[(u64, u64, u64)]) -> Counters {
        Counters { at, adapters: adapters.iter().map(|&(luid, received, sent)| Adapter { luid, received, sent }).collect() }
    }

    #[test]
    fn the_speed_is_the_bytes_of_every_card_over_the_time_between_the_readings() {
        let t = Instant::now();
        let before = counters(t, &[(1, 1_000, 500), (2, 0, 0)]);
        let now = counters(t + Duration::from_secs(2), &[(1, 5_000, 1_500), (2, 2_000, 0)]);
        assert_eq!(rate(&before, &now), Some(Rate { down: 3_000, up: 500 }));
        assert_eq!(rate(&now, &counters(t + Duration::from_secs(3), &[(1, 5_000, 1_500), (2, 2_000, 0)])), Some(Rate::default()), "an idle network");
    }

    #[test]
    fn a_card_that_came_up_or_started_counting_again_makes_no_jump() {
        let t = Instant::now();
        let later = t + Duration::from_secs(1);
        let before = counters(t, &[(1, 9_000, 9_000)]);
        assert_eq!(rate(&before, &counters(later, &[(1, 9_100, 9_010), (2, 7_000_000, 7_000_000)])), Some(Rate { down: 100, up: 10 }), "a new card");
        assert_eq!(rate(&before, &counters(later, &[(1, 40, 9_010)])), Some(Rate { down: 0, up: 10 }), "a counter that began again");
        assert_eq!(rate(&before, &counters(later, &[(2, 50, 50)])), Some(Rate::default()), "another card altogether");
    }

    #[test]
    fn two_readings_at_the_same_moment_have_no_speed() {
        let t = Instant::now();
        assert_eq!(rate(&counters(t, &[(1, 0, 0)]), &counters(t, &[(1, 10, 10)])), None);
        assert_eq!(rate(&counters(t + Duration::from_secs(1), &[(1, 0, 0)]), &counters(t, &[(1, 10, 10)])), None);
    }

    /// Reads this PC's counters and what a reading costs. Run by hand: `cargo test -p rf-win netspeed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn read_this_pcs_speed() {
        let began = Instant::now();
        let before = super::read();
        println!("{before:?} in {:?}", began.elapsed());
        std::thread::sleep(Duration::from_secs(1));
        let again = Instant::now();
        let now = super::read();
        println!("{:?}, the second reading in {:?}", before.zip(now).and_then(|(a, b)| rate(&a, &b)), again.elapsed());
    }
}
