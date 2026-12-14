//! Opt-in A/B for the update thread. Never call the driver on the reporting
//! thread or change the saved option. A window is valid only after the driver
//! has accepted the mode, including the one-shot request to turn pacing off.
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Sample {
    index: u64,
    ticks: u64,
    elapsed: Duration,
    invalid: bool,
    accepted: Option<bool>,
}

impl Sample {
    fn off(&self) -> bool {
        self.index / 3 % 2 == 1
    }

    fn valid(&self) -> bool {
        self.ticks > 0 && !self.invalid && self.accepted == Some(!self.off())
    }

    fn advance(&mut self) -> Self {
        let next = Self {
            index: self.index + 1,
            accepted: self.accepted,
            ..Self::default()
        };
        std::mem::replace(self, next)
    }
}

pub(super) fn active() -> Option<&'static Mutex<Sample>> {
    static TRIAL: OnceLock<Option<Mutex<Sample>>> = OnceLock::new();
    TRIAL
        .get_or_init(|| {
            std::env::var("LARP_ANTILAG2_ALTERNATE")
                .is_ok_and(|v| v.trim() == "1")
                .then(Mutex::default)
        })
        .as_ref()
}

pub(super) fn measure(trial: &Mutex<Sample>, allowed: bool, give: impl FnOnce(bool) -> bool) {
    let (index, on) = {
        let sample = trial.lock().unwrap_or_else(|e| e.into_inner());
        (sample.index, allowed && !sample.off())
    };
    // A paced tick may sleep. Never hold the sample lock across the call.
    let start = Instant::now();
    let ok = give(on);
    let elapsed = start.elapsed();
    let mut sample = trial.lock().unwrap_or_else(|e| e.into_inner());
    let switched = sample.accepted != Some(on);
    // A failed OFF request cannot be verified by later no-op ticks. Require
    // a successful ON tick before accepting another switch to OFF.
    sample.accepted = if ok && (on || sample.accepted.is_some()) {
        Some(on)
    } else {
        None
    };
    if sample.index != index {
        sample.invalid |= on == sample.off();
        return;
    }
    sample.invalid |= !allowed || switched || sample.accepted != Some(on);
    sample.ticks += 1;
    sample.elapsed += elapsed;
}

pub(crate) fn window() {
    let Some(trial) = active() else { return };
    let old = trial.lock().unwrap_or_else(|e| e.into_inner()).advance();
    tracing::info!(
        "anti-lag window {}: off={} valid={} ticks={} tick_ms={:.4}",
        old.index,
        old.off(),
        old.valid(),
        old.ticks,
        old.elapsed.as_secs_f64() * 1000.0 / old.ticks.max(1) as f64
    );
}

#[cfg(test)]
mod tests;
