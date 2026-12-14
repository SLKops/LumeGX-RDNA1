//! Consecutive draws of one mesh flush. Only the records UAV and draw arguments
//! may vary: both come from the indirect stream, at the signature's stride.

use super::{Arg, DeferredMesh, Had};
use crate::indirect::{BATCH_DRAW_AT, BATCH_RECORD_BYTES};
use crate::meshsteps::Ctr;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Off,
    On,
    Alternate,
}

impl Mode {
    pub(super) fn requested(key: &str) -> Self {
        if crate::meshsteps::on() {
            return Self::Off;
        }
        match std::env::var(key).as_deref().map(str::trim) {
            Ok("1") => Self::On,
            Ok("alternate") => Self::Alternate,
            _ => Self::Off,
        }
    }

    fn enabled(self, window: u64) -> bool {
        match self {
            Self::Off => false,
            Self::On => true,
            Self::Alternate => (window / BLOCK) % 2 == 1,
        }
    }
}

// Alternate whole blocks of FPS reports. Read the choice once per flush.
// The first report of each block may include commands already in flight.
const BLOCK: u64 = 3;
static WINDOW: AtomicU64 = AtomicU64::new(0);
static SAVED: AtomicU64 = AtomicU64::new(0);
static BINDS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static REUSED_CLAMPS: AtomicU64 = AtomicU64::new(0);
static PIPELINE_RECORDS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn pipeline_counts(deferred: bool, records: usize, dropped: usize) {
    PIPELINE_RECORDS[usize::from(deferred)].fetch_add(records as u64, Relaxed);
    if dropped != 0 {
        PIPELINE_RECORDS[2].fetch_add(dropped as u64, Relaxed);
    }
}

pub(super) fn reused_clamps(records: usize) {
    REUSED_CLAMPS.fetch_add(records as u64, Relaxed);
}

/// One choice for both passes, with only local counters in the inner loops.
#[derive(Default)]
pub(super) struct Binds {
    pub enabled: bool,
    pub args: usize,
    pub pipelines: usize,
}

impl Binds {
    pub fn finish(&self) {
        if self.enabled {
            BINDS[0].fetch_add(self.args as u64, Relaxed);
            BINDS[1].fetch_add(self.pipelines as u64, Relaxed);
        }
    }
}

pub(super) fn active(mode: Mode) -> bool {
    match mode {
        Mode::Alternate => mode.enabled(WINDOW.load(Relaxed)),
        _ => mode == Mode::On,
    }
}

pub(super) fn saved(calls: usize) {
    SAVED.fetch_add(calls as u64, Relaxed);
}

pub(crate) fn window() {
    let options = super::cpu::options();
    let mode = options.group_draws;
    if mode == Mode::Off
        && options.reuse_args == Mode::Off
        && options.skip_binds == Mode::Off
        && options.reuse_clamp == Mode::Off
        && options.defer_pipeline == Mode::Off
    {
        return;
    }
    let n = WINDOW.fetch_add(1, Relaxed);
    let reuse = options.reuse_args;
    if reuse != Mode::Off {
        tracing::info!(
            "mesh pool window {}: reuse={} settling={} pairs_reused={}",
            n,
            reuse.enabled(n),
            reuse == Mode::Alternate && n % BLOCK == 0,
            super::cpu::take_hits()
        );
    }
    let binds = options.skip_binds;
    if binds != Mode::Off {
        tracing::info!(
            "mesh binds window {}: skip={} settling={} args_saved={} pipelines_saved={}",
            n,
            binds.enabled(n),
            binds == Mode::Alternate && n % BLOCK == 0,
            BINDS[0].swap(0, Relaxed),
            BINDS[1].swap(0, Relaxed)
        );
    }
    let clamp = options.reuse_clamp;
    if clamp != Mode::Off {
        tracing::info!(
            "mesh clamp window {}: reuse={} settling={} records={}",
            n,
            clamp.enabled(n),
            clamp == Mode::Alternate && n % BLOCK == 0,
            REUSED_CLAMPS.swap(0, Relaxed)
        );
    }
    let pipeline = options.defer_pipeline;
    if pipeline != Mode::Off {
        let [immediate, deferred, missing] =
            PIPELINE_RECORDS.each_ref().map(|n| n.swap(0, Relaxed));
        tracing::info!(
            "mesh pipeline window {}: defer={} settling={} immediate={} deferred={} missing={}",
            n,
            pipeline.enabled(n),
            pipeline == Mode::Alternate && n % BLOCK == 0,
            immediate,
            deferred,
            missing
        );
    }
    if mode == Mode::Off {
        return;
    }
    let enabled = mode.enabled(n);
    let settling = mode == Mode::Alternate && n % BLOCK == 0;
    tracing::info!(
        "mesh draw window {}: grouped={} settling={} calls_saved={}",
        n,
        enabled,
        settling,
        SAVED.swap(0, Relaxed)
    );
}

#[derive(Clone, Copy)]
struct Draw<'a> {
    pipeline: usize,
    root: usize,
    param: u32,
    resource: usize,
    at: u64,
    args: &'a [Had],
    noted: bool,
}

impl<'a> Draw<'a> {
    fn of(item: &'a DeferredMesh, slot: &Option<(ID3D12Resource, u64)>) -> Option<Self> {
        let (pipeline, root) = item.draw.as_ref()?;
        let (res, at) = slot.as_ref()?;
        Some(Self {
            pipeline: pipeline.as_raw() as usize,
            root: root.as_raw() as usize,
            param: item.records_vs?,
            resource: res.as_raw() as usize,
            at: *at,
            args: &item.graphics_args,
            noted: item.note.is_some(),
        })
    }
}

/// Same calls as replay_args(false). Unknown slots make no call on either side.
/// An inactive word vector can survive a switch from constants to a view.
fn same_args(a: &[Had], b: &[Had], param: u32) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).enumerate().all(|(i, (x, y))| {
            if i == param as usize {
                return true;
            }
            if x.kind != y.kind {
                return false;
            }
            match x.kind {
                0 => true,
                k if k == Arg::Constants as u8 => x.words == y.words,
                k if (Arg::Srv as u8..=Arg::Table as u8).contains(&k) => x.value == y.value,
                _ => false,
            }
        })
}

pub(super) struct Span {
    pub count: u32,
    pub stop: Ctr,
}

fn scan<'a>(first: Draw<'a>, rest: impl Iterator<Item = Option<Draw<'a>>>, width: u64) -> Span {
    let mut count = 1u32;
    let mut stop = Ctr::GROUP_END;
    if first.noted {
        return Span {
            count,
            stop: Ctr::GROUP_NOTE,
        };
    }
    for next in rest {
        let Some(next) = next else {
            stop = Ctr::GROUP_HOLE;
            break;
        };
        // batch_signature's key is exactly (root, param, true). The first
        // signature has already been obtained. All items still hold their COM refs.
        let at = first.at.checked_add(u64::from(count) * BATCH_RECORD_BYTES);
        // Cover the full final stride from the DRAW offset, including its padding.
        let end = next.at.checked_add(BATCH_DRAW_AT + BATCH_RECORD_BYTES);
        stop = if next.noted {
            Ctr::GROUP_NOTE
        } else if next.root != first.root || next.param != first.param {
            Ctr::GROUP_ROOT
        } else if next.pipeline != first.pipeline {
            Ctr::GROUP_PSO
        } else if next.resource != first.resource || at != Some(next.at) {
            Ctr::GROUP_SLOT
        } else if first.at % 4 != 0 || !end.is_some_and(|n| n <= width) {
            Ctr::GROUP_LIMIT
        } else if !same_args(first.args, next.args, first.param) {
            Ctr::GROUP_ARGS
        } else {
            count += 1;
            continue;
        };
        break;
    }
    Span { count, stop }
}

/// One cache per flush. A larger scratch buffer can replace the old one
/// within a flush; each slot retains its original resource.
#[derive(Default)]
pub(super) struct Scratch {
    resource: usize,
    width: u64,
}

impl Scratch {
    pub fn span(
        &mut self,
        items: &[DeferredMesh],
        slots: &[Option<(ID3D12Resource, u64)>],
    ) -> Span {
        let mut draws = items
            .iter()
            .zip(slots)
            .map(|(item, slot)| Draw::of(item, slot));
        let Some(Some(first)) = draws.next() else {
            return Span {
                count: 1,
                stop: Ctr::GROUP_HOLE,
            };
        };
        if first.resource != self.resource {
            // SAFETY: Draw::of succeeded, so slots[0] owns this buffer.
            self.width = unsafe { slots[0].as_ref().unwrap().0.GetDesc() }.Width;
            self.resource = first.resource;
        }
        scan(first, draws, self.width)
    }
}

/// Record only the graphics portion of one flush. The caller orders the
/// compute passes and owns the resources for the lifetime of the commands.
/// Returns how many per-record calls were replaced by a preceding draw.
pub(super) fn replay(
    list: &super::HostList,
    items: &[DeferredMesh],
    args: &[Option<(ID3D12Resource, u64)>],
    shortcuts: bool,
    steps: bool,
    group: bool,
    binds: &mut Binds,
) -> usize {
    use super::{D3D_PRIMITIVE_TOPOLOGY, mesh_replay_compare, note_batched, replay_args};
    use crate::meshsteps::{Step, add, lap, skip};
    let l = &list.list;
    let mut saved = 0;
    let group = group && !steps;
    // SAFETY: the list is open, its items hold their PSOs and roots. Each
    // span is in the same live buffer, with the same root signature and
    // parameter. The indirect stream supplies the records UAV at each draw.
    unsafe {
        l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY(4));
        lap(Step::G_TOPO);
        let mut root = 0usize;
        let mut prev: Option<&DeferredMesh> = None;
        let mut prev_sig = 0usize;
        let mut sigs = crate::recordshortcuts::Reuse::new(shortcuts);
        let mut scratch = Scratch::default();
        let mut next = 0;
        for (i, (it, a)) in items.iter().zip(args).enumerate() {
            if group && i < next {
                continue;
            }
            let (Some((res, at)), Some((pso, rs)), Some(param)) = (a, &it.draw, it.records_vs)
            else {
                continue;
            };
            let key = (rs.as_raw() as usize, param, true);
            let Some(signature) =
                sigs.get(key, || crate::meshrecords::batch_signature(rs, param, true))
            else {
                continue;
            };
            lap(Step::G_SIG);
            // The step profiler measures eligibility with the original calls.
            // Otherwise an opt-in span replaces only identical graphics binds.
            let mut count = 1;
            if (steps || group) && i >= next {
                let span = scratch.span(&items[i..], &args[i..]);
                next = i + span.count as usize;
                if steps {
                    lap(Step::G_SCAN);
                    crate::meshsteps::draw_span(span.count, span.stop);
                    skip();
                } else {
                    count = span.count;
                    saved += count as usize - 1;
                }
            }
            let same_root = rs.as_raw() as usize == root;
            if !same_root {
                l.SetGraphicsRootSignature(rs);
                root = rs.as_raw() as usize;
            }
            lap(Step::G_ROOT);
            if steps {
                mesh_replay_compare(false, it, prev, same_root);
                let sig = windows::core::Interface::as_raw(signature) as usize;
                add(Ctr::SIG_SAME_G, u64::from(sig == prev_sig));
                prev_sig = sig;
                skip();
            }
            let prior = prev.filter(|_| binds.enabled && same_root);
            binds.args += replay_args(l, false, &it.graphics_args, Some(param), prior);
            if prior
                .and_then(|p| p.draw.as_ref())
                .is_some_and(|(old, _)| old.as_raw() == pso.as_raw())
            {
                binds.pipelines += 1;
            } else {
                l.SetPipelineState(pso);
            }
            lap(Step::G_PSO);
            note_batched(list, it, "draw");
            l.ExecuteIndirect(
                signature,
                count,
                res,
                *at + crate::indirect::BATCH_DRAW_AT,
                None,
                0,
            );
            lap(Step::G_EXEC);
            prev = Some(it);
        }
    }
    saved
}

#[cfg(test)]
mod tests;
