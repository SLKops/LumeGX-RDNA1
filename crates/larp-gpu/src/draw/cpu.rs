//! Independent recording experiments. All keep the old defaults until measured in game.

use super::{Arg, Built, DeferredMesh, Had, group};
use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(super) struct Options {
    pub compact_args: bool,
    pub prune_shelf: bool,
    pub group_draws: group::Mode,
    pub reuse_args: group::Mode,
    pub skip_binds: group::Mode,
    pub reuse_clamp: group::Mode,
    pub defer_pipeline: group::Mode,
}

#[inline]
pub(super) fn options() -> &'static Options {
    static OPTIONS: OnceLock<Options> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let enabled = |key| std::env::var(key).is_ok_and(|v| v.trim() == "1");
        let compact_args = enabled("LARP_MESH_COMPACT_ARGS");
        let prune_shelf = enabled("LARP_TABLE_PRUNE");
        let group_draws = group::Mode::requested("LARP_MESH_GROUP_DRAWS");
        let reuse_args = group::Mode::requested("LARP_MESH_REUSE_ARGS");
        let skip_binds = group::Mode::requested("LARP_MESH_SKIP_BINDS");
        let reuse_clamp = group::Mode::requested("LARP_MESH_REUSE_CLAMP");
        let defer_pipeline = group::Mode::requested("LARP_MESH_DEFER_PIPELINE");
        tracing::info!(
            compact_args,
            prune_shelf,
            ?group_draws,
            ?reuse_args,
            ?skip_binds,
            ?reuse_clamp,
            ?defer_pipeline,
            "CPU recording options"
        );
        Options {
            compact_args,
            prune_shelf,
            group_draws,
            reuse_args,
            skip_binds,
            reuse_clamp,
            defer_pipeline,
        }
    })
}

/// Sent retains old constant buffers across signature and argument changes. Only constants
/// consume them in replay_args. Keep parameter indices and own every active word until flush.
#[inline]
pub(super) fn snapshot(args: &[Had], compact: bool) -> Vec<Had> {
    if !compact {
        return args.to_vec();
    }
    args.iter()
        .map(|h| Had {
            kind: h.kind,
            value: h.value,
            words: if h.kind == Arg::Constants as u8 {
                h.words.clone()
            } else {
                Vec::new()
            },
        })
        .collect()
}

// A list may change recording threads. Transfer ownership on checkout and return only
// the CPU vectors after replay. Never cache a DeferredMesh or its resource references.
type Pair = (Vec<Had>, Vec<Had>);
const MAX_PAIRS: usize = 32;
thread_local! {
    static POOL: RefCell<Vec<Pair>> = const { RefCell::new(Vec::new()) };
}
static HITS: AtomicU64 = AtomicU64::new(0);

pub(super) fn take_hits() -> u64 {
    HITS.swap(0, Relaxed)
}

fn bounded(args: &Vec<Had>) -> bool {
    args.capacity() <= 16 && args.iter().all(|h| h.words.capacity() <= 64)
}

fn refill(dst: &mut Vec<Had>, src: &[Had], compact: bool) {
    dst.resize_with(src.len(), Had::default);
    for (out, arg) in dst.iter_mut().zip(src) {
        out.kind = arg.kind;
        out.value = arg.value;
        if compact && arg.kind != Arg::Constants as u8 {
            out.words.clear();
        } else {
            out.words.clone_from(&arg.words);
        }
    }
}

/// Capture prepares descriptors and roots for replay. Nothing may draw or
/// dispatch with this pipeline until flush_mesh installs the recorded PSO.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pipeline {
    #[default]
    Immediate,
    Replay,
}

impl Pipeline {
    #[inline]
    pub(super) fn install(self, current: &mut usize, next: usize, emit: impl FnOnce()) -> bool {
        if self == Self::Replay {
            // Never let a later immediate bind trust a PSO we didn't emit.
            // This also covers failures during resource preparation.
            *current = 0;
        } else if *current == next {
            return false;
        } else {
            emit();
            *current = next;
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Batch {
    reuse: bool,
    hits: usize,
    pipeline: Pipeline,
}

impl Batch {
    /// A report may switch modes while the list is being recorded. Keep
    /// the first item's decision through both passes and the whole batch.
    pub(super) fn pipeline(&mut self, first: bool, mode: group::Mode) -> Pipeline {
        if first {
            self.pipeline = if group::active(mode) {
                Pipeline::Replay
            } else {
                Pipeline::Immediate
            };
        }
        self.pipeline
    }

    pub(super) fn report_pipeline(&self, records: usize, dropped: usize) {
        if options().defer_pipeline != group::Mode::Off {
            group::pipeline_counts(self.pipeline == Pipeline::Replay, records, dropped);
        }
    }

    #[inline]
    pub(super) fn capture(&mut self, had: &[Vec<Had>; 2], first: bool) -> Pair {
        let opts = options();
        if first {
            self.reuse = group::active(opts.reuse_args);
            self.hits = 0;
        }
        let compact = opts.compact_args;
        if self.reuse {
            if let Some((mut compute, mut graphics)) = POOL.with(|p| p.borrow_mut().pop()) {
                self.hits += 1;
                refill(&mut compute, &had[1], compact);
                refill(&mut graphics, &had[0], compact);
                return (compute, graphics);
            }
        }
        let compute = snapshot(&had[1], compact);
        crate::meshsteps::lap(crate::meshsteps::Step::D_HAD_C);
        let graphics = snapshot(&had[0], compact);
        crate::meshsteps::lap(crate::meshsteps::Step::D_HAD_G);
        (compute, graphics)
    }

    pub(super) fn recycle(&self, items: &mut [DeferredMesh]) {
        if !self.reuse {
            return;
        }
        POOL.with(|p| {
            let mut pool = p.borrow_mut();
            // Reverse insertion keeps similar positions together on the next batch.
            for item in items.iter_mut().take(MAX_PAIRS - pool.len()).rev() {
                if bounded(&item.compute_args) && bounded(&item.graphics_args) {
                    pool.push((
                        std::mem::take(&mut item.compute_args),
                        std::mem::take(&mut item.graphics_args),
                    ));
                }
            }
        });
        if self.hits != 0 {
            HITS.fetch_add(self.hits as u64, Relaxed);
        }
    }
}

/// The prior table wins ties. A candidate can score at most one point per zipped pair,
/// regardless of the record contents. Among shelf candidates the highest index wins ties.
#[inline]
pub(super) fn shelf_winner(
    shelf: &[Box<Built>],
    here: Option<usize>,
    layout: u64,
    alive: impl Fn(&Built) -> bool,
    mut alike: impl FnMut(&Built) -> usize,
    prune: bool,
) -> Option<usize> {
    let stats = crate::tablesteps::on();
    let mut best = None;
    for (j, b) in shelf.iter().enumerate() {
        if !b.made || b.layout != layout || !alive(b) {
            continue;
        }
        let pairs = b.entries.len().min(b.records.len());
        let skip = prune && here.is_some_and(|score| pairs <= score);
        if stats {
            crate::tablesteps::shelf_candidate(pairs, skip);
        }
        if !skip {
            best = best.max(Some((alike(b), j)));
        }
    }
    best.filter(|&(score, _)| here.is_none_or(|h| score > h))
        .map(|(_, j)| j)
}

/// Payload cloned by Built::copy_from, excluding capacity and scalar fields.
pub(super) fn copy_bytes(b: &Built) -> usize {
    use std::mem::size_of_val;
    size_of_val(b.entries.as_slice())
        + size_of_val(b.owing.as_slice())
        + size_of_val(b.at.as_slice())
        + size_of_val(b.words.as_slice())
        + size_of_val(b.bytes.as_slice())
        + size_of_val(b.records.as_slice())
}

#[cfg(test)]
mod tests;
