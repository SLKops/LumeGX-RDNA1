//! Attribute only the part of a graphics gap before the next submission was
//! sent. Use durations anchored at the queue calibration, never compare raw
//! CPU and card clocks. These are overlaps, not predicted savings.

use crate::{host::HostList, timeline::now};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[inline]
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("LARP_SUBMIT_GAPS").is_ok_and(|s| s.trim() == "1")
            && crate::cardzones::times()
    })
}

/// Travels with the underlying list through cuts, detach and held queues.
#[derive(Default)]
pub(crate) struct Stamp {
    closed: AtomicU64,
    called: AtomicU64,
}

impl Stamp {
    pub fn reset(&self) {
        self.closed.store(0, Relaxed);
        self.called.store(0, Relaxed);
    }

    pub fn close(&self, at: u64) {
        self.closed.store(at, Relaxed);
    }

    pub fn execute(&self, at: u64) {
        // A repeated list cannot identify a unique originating call.
        let _ = self.called.fetch_update(Relaxed, Relaxed, |old| {
            Some(if old == 0 { at } else { u64::MAX })
        });
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
enum Origin {
    #[default]
    Main,
    Present,
    AheadGraphics,
    AheadCompute,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Trace {
    origin: Origin,
    closed: u64,
    called: u64,
    start: u64,
    locked: u64,
    textures: u64,
    tail: u64,
    sent: u64,
}

impl Trace {
    pub const EMPTY: Self = Self {
        origin: Origin::Main,
        closed: 0,
        called: 0,
        start: 0,
        locked: 0,
        textures: 0,
        tail: 0,
        sent: 0,
    };

    pub fn begin(runs: &[&HostList], own: bool, late: bool) -> Self {
        // A compute submission can also issue immediate copies on graphics.
        if !late || !on() {
            return Self::EMPTY;
        }
        let mut trace = Self {
            origin: if own { Origin::Present } else { Origin::Main },
            start: now(),
            ..Self::EMPTY
        };
        for list in runs.iter().filter(|l| l.is_title()) {
            let closed = list.delivery.closed.load(Relaxed);
            let called = list.delivery.called.load(Relaxed);
            if !trace.include(closed, called) {
                trace.closed = 0;
                trace.called = 0;
                break;
            }
        }
        trace
    }

    fn include(&mut self, closed: u64, called: u64) -> bool {
        if closed == 0
            || closed > called
            || called > self.start
            || (self.called != 0 && self.called != called)
        {
            return false;
        }
        self.closed = self.closed.max(closed);
        self.called = called;
        true
    }

    pub fn locked(&mut self) {
        if self.start != 0 {
            self.locked = now();
        }
    }

    pub fn textures(&mut self) {
        if self.start != 0 {
            self.textures = now();
        }
    }

    pub fn tail(&mut self) {
        if self.start != 0 {
            self.tail = now();
        }
    }

    pub fn calibrated(before: u64) -> Self {
        let mut t = Self::EMPTY;
        if before != 0 {
            let elapsed = now().saturating_sub(before);
            // A descheduled thread makes the position of the sample uncertain.
            if elapsed <= 500_000 {
                t.sent = before + elapsed / 2;
            }
        }
        t
    }

    pub fn finish(&mut self, mut trace: Self) {
        trace.sent = self.sent;
        *self = trace;
    }

    /// An immediate graphics copy has its own calibration. Reuse only the
    /// prefix of the enclosing submission that existed at that calibration.
    pub fn ahead(&mut self, parent: Self, queue: usize) {
        let sent = self.sent;
        let origin = if queue == crate::queues::COMPUTE {
            Origin::AheadCompute
        } else {
            Origin::AheadGraphics
        };
        *self = Self {
            origin,
            sent,
            ..parent
        };
        // Copies are recorded after acquiring the submission lock. Invalid
        // marker order must remain visible to Breakdown rather than be fixed up.
        if parent.locked <= sent
            && parent.locked <= parent.textures
            && parent.textures <= parent.tail
        {
            self.textures = parent.textures.min(sent);
            self.tail = parent.tail.min(sent);
        }
    }
}

#[derive(Default)]
pub(crate) struct Breakdown {
    ns: [u64; 8],
    // Two cross-checks, not extra time: all gaps by origin, unassigned by reason.
    origin_ns: [u64; 4],
    unknown_ns: [u64; 5],
}

impl Breakdown {
    pub fn add(&mut self, ticks: u64, hz: u64, trace: Trace, clipped: bool) {
        if ticks == 0 || hz == 0 {
            return;
        }
        let gap =
            (u128::from(ticks) * 1_000_000_000 / u128::from(hz)).min(u128::from(u64::MAX)) as u64;
        let Trace {
            origin,
            closed,
            called,
            start,
            locked,
            textures,
            tail,
            sent,
        } = trace;
        self.origin_ns[origin as usize] += gap;
        let marks = [closed, called, start, locked, textures, tail, sent];
        let invalid = if clipped || sent == 0 {
            Some(0)
        } else if start == 0 {
            Some(1)
        } else if marks.windows(2).any(|w| w[0] > w[1]) {
            Some(2)
        } else {
            None
        };
        if let Some(reason) = invalid {
            self.unknown_ns[reason] += gap;
            self.ns[7] += gap;
            return;
        }
        // Walk backwards from the first send, stopping where the previous
        // list ended. With no reliable game call only host stages are known.
        let mut left = gap;
        let first = if closed == 0 { 2 } else { 0 };
        for i in (first..6).rev() {
            let part = left.min(marks[i + 1] - marks[i]);
            self.ns[i + 1] += part;
            left -= part;
        }
        self.ns[if first == 0 { 0 } else { 7 }] += left;
        if first != 0 {
            self.unknown_ns[if origin == Origin::Present { 3 } else { 4 }] += left;
        }
    }

    pub fn report(&self, frames: f64) {
        let [early, ready, queue, lock, prepare, textures, tail, other] =
            self.ns.map(|n| n as f64 / (1e6 * frames));
        tracing::info!(
            "graphics pending ms/frame: pre_close={early:.4} ready={ready:.4} queue={queue:.4} sweep_lock={lock:.4} prepare={prepare:.4} textures={textures:.4} tail={tail:.4} unknown={other:.4}"
        );
        let ms = |n: u64| n as f64 / (1e6 * frames);
        let [main, present, graphics, compute] = self.origin_ns.map(ms);
        let [clock, missing, order, before_present, unlinked] = self.unknown_ns.map(ms);
        tracing::info!(
            "graphics pending sources ms/frame: main={main:.4} present={present:.4} ahead_graphics={graphics:.4} ahead_compute={compute:.4} clock={clock:.4} missing={missing:.4} order={order:.4} before_present={before_present:.4} unlinked={unlinked:.4}"
        );
    }
}

#[cfg(test)]
mod tests;
