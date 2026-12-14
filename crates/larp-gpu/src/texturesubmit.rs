//! Optional CPU experiment for the texture portion of Host::submit.
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Off,
    On,
    Alternate,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        match std::env::var("LARP_TEXTURE_SUBMIT")
            .as_deref()
            .map(str::trim)
        {
            Ok("alternate") => Mode::Alternate,
            Ok("1") => Mode::On,
            _ => Mode::Off,
        }
    })
}

static WINDOW: AtomicU64 = AtomicU64::new(0);
static COST: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static COUNT: AtomicU64 = AtomicU64::new(0);
static OPS: AtomicU64 = AtomicU64::new(0);

fn active(mode: Mode, n: u64) -> bool {
    mode == Mode::On || (mode == Mode::Alternate && n / 3 % 2 == 1)
}

pub(crate) struct Sample {
    pub fast: bool,
    last: Option<Instant>,
}

impl Sample {
    pub fn start() -> Self {
        let mode = mode();
        let measure = mode == Mode::Alternate;
        let fast = active(mode, if measure { WINDOW.load(Relaxed) } else { 0 });
        Self {
            fast,
            last: measure.then(Instant::now),
        }
    }

    pub fn lap(&mut self, index: usize) {
        if let Some(last) = &mut self.last {
            let now = Instant::now();
            COST[index].fetch_add(now.duration_since(*last).as_nanos() as u64, Relaxed);
            *last = now;
        }
    }

    pub fn mips(&mut self, ops: usize) {
        self.lap(0);
        if self.last.is_some() {
            COUNT.fetch_add(1, Relaxed);
            OPS.fetch_add(ops as u64, Relaxed);
        }
    }
}

pub(crate) fn window(frames: f64) {
    if mode() != Mode::Alternate {
        return;
    }
    let n = WINDOW.fetch_add(1, Relaxed);
    let ms: [f64; 5] = std::array::from_fn(|i| COST[i].swap(0, Relaxed) as f64 / (frames * 1e6));
    tracing::info!(
        "texture submit window {}: fast={} settling={} submits={} ops={} ms/frame mips={:.4} queue={:.4} drain={:.4} slots={:.4} buffers={:.4}",
        n,
        active(Mode::Alternate, n),
        n % 3 == 0,
        COUNT.swap(0, Relaxed),
        OPS.swap(0, Relaxed),
        ms[0],
        ms[1],
        ms[2],
        ms[3],
        ms[4]
    );
}

/// One mip drain. The owning vector is append-only and keeps each Arc alive until
/// all lookups finish. Catch up lazily so a failed texture creation is never cached.
#[derive(Default)]
pub(crate) struct Index {
    positions: HashMap<usize, usize>,
    indexed: usize,
}

impl Index {
    pub fn find<T>(&mut self, seen: &[T], key: usize, id: impl Fn(&T) -> usize) -> Option<usize> {
        if seen.len() < 16 {
            return seen.iter().position(|s| id(s) == key);
        }
        for s in &seen[self.indexed..] {
            self.positions.insert(id(s), self.indexed);
            self.indexed += 1;
        }
        self.positions.get(&key).copied()
    }
}

#[cfg(test)]
mod tests;
