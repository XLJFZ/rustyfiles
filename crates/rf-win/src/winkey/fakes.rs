//! Stand-ins for the parts of the layer that touch the system, for tests and for the windowless probe: a mask sender that counts, a
//! keyboard probe whose keys the test presses, and a feed that cannot be installed. They send nothing and read nothing.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use parking_lot::Mutex;

use super::mask::MaskSender;
use super::service::{Canary, KeyProbe};
use crate::switcher::hook::{KeyFeed, OnRaw};

/// Counts the masks it was asked to send.
#[derive(Default)]
pub struct FakeMask {
    sent: AtomicU32,
    /// Makes `send` answer false (the system refusing the input).
    pub refuse: std::sync::atomic::AtomicBool,
}

impl FakeMask {
    pub fn sent(&self) -> u32 {
        self.sent.load(Ordering::Relaxed)
    }
}

impl MaskSender for FakeMask {
    fn send(&self) -> bool {
        self.sent.fetch_add(1, Ordering::Relaxed);
        !self.refuse.load(Ordering::Relaxed)
    }

    fn send_tap_mask(&self, _win_vk: u16) -> bool {
        self.sent.fetch_add(1, Ordering::Relaxed);
        !self.refuse.load(Ordering::Relaxed)
    }
}

/// A keyboard whose pressed keys the test sets.
#[derive(Default)]
pub struct FakeProbe {
    down: Mutex<HashSet<u32>>,
    out_of_reach: std::sync::atomic::AtomicBool,
    input: AtomicU32,
}

impl FakeProbe {
    /// A key was struck or the mouse was moved somewhere in the session.
    pub fn input(&self) {
        self.input.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_out_of_reach(&self, v: bool) {
        self.out_of_reach.store(v, Ordering::Relaxed);
    }

    pub fn set(&self, vk: u32, down: bool) {
        let mut d = self.down.lock();
        if down {
            d.insert(vk);
        } else {
            d.remove(&vk);
        }
    }
}

impl KeyProbe for FakeProbe {
    fn down(&self, vk: u32) -> bool {
        self.down.lock().contains(&vk)
    }

    fn front_out_of_reach(&self) -> bool {
        self.out_of_reach.load(Ordering::Relaxed)
    }

    fn last_input(&self) -> u32 {
        self.input.load(Ordering::Relaxed)
    }
}

/// A feed that cannot be started (the system refused the hook).
#[derive(Default)]
pub struct RefusingFeed {
    pub attempts: u32,
}

impl KeyFeed for RefusingFeed {
    fn start_raw(&mut self, _on_raw: OnRaw) -> anyhow::Result<()> {
        self.attempts += 1;
        anyhow::bail!("the system refused the hook")
    }
    fn stop(&mut self) {}
    fn running(&self) -> bool {
        false
    }
}

/// A canary hook whose events the test strikes, and which counts its own starts and stops.
#[derive(Default)]
pub struct FakeCanary {
    events: AtomicU64,
    starts: AtomicU32,
    stops: AtomicU32,
    /// The system refuses the canary hook (see `refuse`).
    refused: std::sync::atomic::AtomicBool,
}

impl FakeCanary {
    /// Keys were struck that the test wants the canary to have heard.
    pub fn advance(&self) {
        self.events.fetch_add(1, Ordering::Relaxed);
    }

    /// Every later start fails, as when the system refuses a second hook.
    pub fn refuse(&self) {
        self.refused.store(true, Ordering::Relaxed);
    }

    pub fn started(&self) -> u32 {
        self.starts.load(Ordering::Relaxed)
    }

    pub fn stopped(&self) -> u32 {
        self.stops.load(Ordering::Relaxed)
    }
}

impl Canary for FakeCanary {
    fn start(&mut self) -> anyhow::Result<()> {
        if self.refused.load(Ordering::Relaxed) {
            anyhow::bail!("refused");
        }
        self.starts.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn stop(&mut self) {
        self.stops.fetch_add(1, Ordering::Relaxed);
    }
    fn events(&self) -> u64 {
        self.events.load(Ordering::Relaxed)
    }
}
