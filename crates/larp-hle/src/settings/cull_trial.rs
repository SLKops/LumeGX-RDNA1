//! Compare the game's own small object threshold with a higher preset.
//! Only the settings manager handles the live field. Never persist a trial
//! value or replace an explicit choice in the menu, file or environment.
use super::{Opt, Pick, QUEUED, get};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};

const KEY: &str = "small_cull_threshold";
static TRIAL: OnceLock<Mutex<Trial>> = OnceLock::new();

pub(super) fn install(live: bool) {
    if !std::env::var("LARP_SMALL_CULL_ALTERNATE").is_ok_and(|v| v.trim() == "1") {
        return;
    }
    if !live {
        tracing::warn!("small cull trial unavailable: live settings disabled");
        return;
    }
    if TRIAL.set(Mutex::default()).is_ok() {
        larp_gpu::on_every_report(report);
    }
}

pub(super) fn active() -> bool {
    TRIAL.get().is_some()
}

#[derive(Default)]
struct Trial {
    index: u64,
    levels: Option<(f64, f64)>,
    checks: u32,
    mixed: bool,
    stopped: bool,
}

impl Trial {
    fn raised(&self) -> bool {
        self.index % 6 >= 3
    }

    fn valid(&self) -> bool {
        self.index % 3 != 0 && self.checks > 0 && !self.mixed && !self.stopped
    }

    fn advance(&mut self) {
        self.index += 1;
        self.mixed = false;
        self.checks = 0;
    }

    fn observe(&mut self, opt: &Opt, current: f64, conflict: bool) -> Option<Pick> {
        if self.stopped {
            return None;
        }
        if conflict || opt.wanted.is_some() || opt.queued.is_some() || opt.env.is_some() {
            self.stopped = true;
            tracing::warn!("small cull trial stopped: explicit graphics setting");
            // If draw_scale changed, release only our own temporary override.
            return (self.levels.is_some()
                && opt.wanted.is_none()
                && opt.queued.is_none()
                && opt.env.is_none()
                && opt.running.is_some())
            .then_some(None);
        }
        let Some(base) = opt.title else { return None };
        if self.levels.is_none() {
            // Wait for an unmodified, committed baseline.
            if opt.running.is_some() || base != current {
                return None;
            }
            if !(0.0..4.0).contains(&base) {
                self.stopped = true;
                tracing::warn!(base, "small cull trial unavailable: no higher preset");
                return None;
            }
            self.levels = Some((base, if base < 2.0 { 2.0 } else { 4.0 }));
        }
        let (original, high) = self.levels?;
        if base != original {
            self.stopped = true;
            tracing::warn!("small cull trial stopped: baseline changed");
            return opt.running.is_some().then_some(None);
        }
        let (expected, pick) = if self.raised() {
            (
                high,
                Some(
                    opt.def
                        .choices
                        .iter()
                        .position(|choice| choice.value == high)?,
                ),
            )
        } else {
            (original, None)
        };
        self.checks += 1;
        self.mixed |= current != expected || opt.running != pick;
        (opt.running != pick).then_some(pick)
    }
}

/// SAFETY: current is the manager's readable settings block during asking().
pub(super) unsafe fn observe(opts: &mut [Opt], current: *const u8) {
    let Some(lock) = TRIAL.get() else { return };
    let mut trial = lock.lock().unwrap_or_else(|e| e.into_inner());
    if trial.stopped {
        return;
    }
    let conflict = opts
        .iter()
        .any(|o| o.def.key == "draw_scale" && (o.written().is_some() || o.queued.is_some()));
    let Some(opt) = opts.iter_mut().find(|o| o.def.key == KEY) else {
        return;
    };
    // SAFETY: the field comes from the same settings table as the manager copy.
    if let Some(value) = unsafe { get(current, opt.def.target) }
        && let Some(pick) = trial.observe(opt, value, conflict)
    {
        opt.queued = Some(pick);
        QUEUED.store(true, Ordering::Release);
    }
}

fn report() {
    let Some(lock) = TRIAL.get() else { return };
    let mut trial = lock.lock().unwrap_or_else(|e| e.into_inner());
    let (base, high) = trial.levels.unwrap_or_default();
    tracing::info!(
        "small cull window {}: raised={} valid={} checks={} base={} high={}",
        trial.index,
        trial.raised(),
        trial.valid(),
        trial.checks,
        base,
        high
    );
    trial.advance();
}

#[cfg(test)]
mod tests;
