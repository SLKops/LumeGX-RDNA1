//! Reuse only CPU argument storage. A recorded batch owns the snapshots
//! until both passes finish. No resource references enter the thread cache.
use super::{DeferredMesh, Had};
use std::{cell::RefCell, sync::OnceLock};

type Pair = (Vec<Had>, Vec<Had>);
const LIMIT: usize = 32;
thread_local! {
    static POOL: RefCell<Vec<Pair>> = const { RefCell::new(Vec::new()) };
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MESH_REUSE_ARGS").as_deref() == Ok("1"))
}

pub(super) fn skip_binds() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MESH_SKIP_BINDS").as_deref() == Ok("1"))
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


pub(super) fn capture_pipeline() -> Pipeline {
    static MODE: OnceLock<Pipeline> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("LARP_MESH_DEFER_PIPELINE").as_deref() {
        Ok("1") => Pipeline::Replay,
        _ => Pipeline::Immediate,
    })
}

fn bounded(args: &Vec<Had>) -> bool {
    args.capacity() <= 16 && args.iter().all(|h| h.words.capacity() <= 64)
}

fn refill(dst: &mut Vec<Had>, src: &[Had]) {
    dst.resize_with(src.len(), Had::default);
    for (out, arg) in dst.iter_mut().zip(src) {
        out.kind = arg.kind;
        out.value = arg.value;
        out.words.clone_from(&arg.words);
    }
}

pub(super) fn capture(had: &[Vec<Had>; 2]) -> Pair {
    if enabled()
        && let Some((mut compute, mut graphics)) = POOL.with(|p| p.borrow_mut().pop())
    {
        refill(&mut compute, &had[1]);
        refill(&mut graphics, &had[0]);
        return (compute, graphics);
    }
    let compute = had[1].clone();
    crate::meshsteps::lap(crate::meshsteps::Step::D_HAD_C);
    let graphics = had[0].clone();
    crate::meshsteps::lap(crate::meshsteps::Step::D_HAD_G);
    (compute, graphics)
}

pub(super) fn recycle(items: &mut [DeferredMesh]) {
    if !enabled() {
        return;
    }
    POOL.with(|p| {
        let mut pool = p.borrow_mut();
        for item in items.iter_mut().take(LIMIT - pool.len()).rev() {
            if bounded(&item.compute_args) && bounded(&item.graphics_args) {
                pool.push((
                    std::mem::take(&mut item.compute_args),
                    std::mem::take(&mut item.graphics_args),
                ));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Arg;
    #[test]
    fn deferred_pipeline_never_leaves_a_false_cache_hit_even_if_bind_fails() {
        let mut current = 0;
        let mut emitted = Vec::new();
        for failed_after in [1, 2] {
            for id in [11, 11, 23] {
                Pipeline::Immediate.install(&mut current, id, || emitted.push(id));
            }
            for &id in [42, 23].iter().take(failed_after) {
                // The caller still has to retain the PSO and record its name.
                assert!(Pipeline::Replay.install(&mut current, id, || panic!("early PSO")));
                assert_eq!(current, 0);
            }
            assert!(Pipeline::Immediate.install(&mut current, 23, || emitted.push(23)));
            assert!(!Pipeline::Immediate.install(&mut current, 23, || panic!("duplicate PSO")));
        }
        assert_eq!(emitted, [11, 23, 23, 11, 23, 23]);
    }

    #[test]
    fn never_reuse_indirect_or_missing_parameters() {
        use crate::draw::unchanged_arg;
        for kind in [Arg::Srv, Arg::Uav, Arg::Cbv, Arg::Table] {
            let mut h = Had {
                kind: kind as u8,
                value: 50,
                words: vec![7],
            };
            let old = [h.clone()];
            h.words.clear();
            assert!(unchanged_arg(&h, 0, &old, Some(1), None));
            assert!(!unchanged_arg(&h, 0, &old, Some(0), None));
            assert!(!unchanged_arg(&h, 1, &old, None, None));
            h.value = 51;
            assert!(!unchanged_arg(&h, 0, &old, None, None));
            h.value = 50;
            h.kind = 0;
            assert!(!unchanged_arg(&h, 0, &old, None, None));
        }
    }

    #[test]
    fn compute_constants_match_only_after_the_previous_base_write() {
        use crate::draw::unchanged_arg;
        let mut h = Had {
            kind: Arg::Constants as u8,
            value: 0,
            words: vec![11, 12, 13],
        };
        let old = [h.clone()];
        let matches = |arg: &Had, d| unchanged_arg(arg, 0, &old, Some(2), Some((0, d)));
        assert!(!matches(&h, 1));
        assert!(matches(&h, 3));
        h.words[1] = 0;
        assert!(matches(&h, 1));
        assert!(!unchanged_arg(&h, 0, &old, None, Some((1, 1))));
        h.words[2] = 22;
        assert!(!matches(&h, 1));
        h.words.pop();
        assert!(!matches(&h, 1));
    }

    #[test]
    fn snapshots_keep_their_own_values_across_rebinding() {
        let mut dst = Vec::new();
        for len in [7, 3, 16, 0, 2, 17] {
            let mut src = vec![Had::default(); len];
            for (i, arg) in src.iter_mut().enumerate() {
                arg.kind = Arg::Constants as u8;
                arg.value = i as u64;
                arg.words = vec![len as u32; i + 1];
            }
            refill(&mut dst, &src);
            src.fill(Had::default());
            assert_eq!(dst.len(), len);
            for (i, arg) in dst.iter().enumerate() {
                assert_eq!((arg.kind, arg.value), (Arg::Constants as u8, i as u64));
                assert_eq!(arg.words, vec![len as u32; i + 1]);
            }
        }
        assert!(!bounded(&dst));
        let mut huge = Had::default();
        huge.words = Vec::with_capacity(65);
        assert!(!bounded(&vec![huge]));
    }
}

#[cfg(test)]
mod offscreen;
