use super::*;
use crate::draw::Sent;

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
fn pipeline_choice_follows_batch_boundaries_and_resets() {
    use group::Mode::{Off, On};
    let mut batch = Batch::default();
    for n in [1, 2, 32] {
        assert_eq!(batch.pipeline(true, On), Pipeline::Replay);
        for _ in 1..n {
            assert_eq!(batch.pipeline(false, Off), Pipeline::Replay);
        }
        // A heap change or full batch starts with an empty item list.
        assert_eq!(batch.pipeline(true, Off), Pipeline::Immediate);
        assert_eq!(batch.pipeline(false, On), Pipeline::Immediate);
    }
    assert_eq!(batch.pipeline(true, On), Pipeline::Replay);
    batch = Batch::default();
    assert_eq!(batch.pipeline(true, Off), Pipeline::Immediate);
}

#[test]
fn reuse_tracks_changes_in_signature_kind_and_constant_count() {
    for compact in [false, true] {
        let mut dst = Vec::new();
        for len in [7, 7, 3, 16, 0, 2, 17] {
            let mut src = vec![Had::default(); len];
            for i in 0..6 {
                for (slot, h) in src.iter_mut().enumerate() {
                    h.kind = [Arg::Constants as u8, Arg::Table as u8, 0][(slot + i) % 3];
                    h.value = (slot * 13 + i) as u64;
                    h.words = vec![i as u32; (slot + 1) * (5 - i)];
                }
                let reference = snapshot(&src, compact);
                refill(&mut dst, &src, compact);
                src.fill(Had::default());
                assert_eq!(calls(&dst, None), calls(&reference, None));
                assert_eq!(dst.len(), reference.len());
                for (a, b) in dst.iter().zip(&reference) {
                    assert_eq!((a.kind, a.value, &a.words), (b.kind, b.value, &b.words));
                }
            }
        }
    }
}

#[test]
fn pool_limits_include_spare_capacity() {
    let mut args = vec![Had::default(); 16];
    args[0].words = Vec::with_capacity(64);
    assert!(bounded(&args));
    args[0].words = Vec::with_capacity(65);
    assert!(!bounded(&args));
    assert!(!bounded(&Vec::with_capacity(17)));
}

// Use the offscreen fixture for real DeferredMesh owners. The timed region only
// captures and releases CPU arguments. It does not submit commands to D3D12.
impl Batch {
    pub(in crate::draw) fn check_pool(items: &mut [DeferredMesh]) {
        use std::hint::black_box;
        use std::time::Instant;
        assert_eq!(items.len(), MAX_PAIRS + 1);
        POOL.with(|p| p.borrow_mut().clear());
        let mut batch = Batch {
            reuse: true,
            hits: 0,
            ..Default::default()
        };
        let args = |value| {
            (0..7)
                .map(|i| Had {
                    kind: if i == 0 { Arg::Constants } else { Arg::Srv } as u8,
                    value,
                    words: if i == 0 {
                        vec![value as u32; 8]
                    } else {
                        vec![]
                    },
                })
                .collect::<Vec<_>>()
        };
        let had = [args(77), args(88)];
        for item in items.iter_mut() {
            (item.compute_args, item.graphics_args) = batch.capture(&had, false);
        }
        let ptr = items[0].graphics_args[0].words.as_ptr();
        batch.recycle(items);
        assert_eq!(POOL.with(|p| p.borrow().len()), MAX_PAIRS);
        assert!(!items[MAX_PAIRS].graphics_args.is_empty());
        let changed = [args(99), args(111)];
        for item in items.iter_mut() {
            (item.compute_args, item.graphics_args) = batch.capture(&changed, false);
            assert_eq!(calls(&item.compute_args, None), calls(&changed[1], None));
            assert_eq!(calls(&item.graphics_args, None), calls(&changed[0], None));
        }
        assert_eq!(items[0].graphics_args[0].words.as_ptr(), ptr);
        assert_eq!(batch.hits, MAX_PAIRS);
        batch.recycle(items);
        if !cfg!(debug_assertions) {
            let mut times = [Vec::new(), Vec::new()];
            let chunk = &mut items[..MAX_PAIRS];
            for round in 0..=15 {
                for path in [round % 2, 1 - round % 2] {
                    batch.reuse = path == 1;
                    let start = Instant::now();
                    for _ in 0..1000 {
                        batch.hits = 0;
                        for item in chunk.iter_mut() {
                            (item.compute_args, item.graphics_args) =
                                batch.capture(black_box(&had), false);
                        }
                        black_box(&chunk);
                        batch.recycle(chunk);
                        for item in chunk.iter_mut() {
                            item.compute_args = Vec::new();
                            item.graphics_args = Vec::new();
                        }
                    }
                    if round != 0 {
                        times[path].push(start.elapsed().as_nanos() / 1000);
                    }
                }
            }
            for ns in &mut times {
                ns.sort_unstable();
            }
            println!(
                "32 pairs x 7 args, capture and release, median ns: base {} reuse {}",
                times[0][7], times[1][7]
            );
        }
        // Refill with the fixture's empty signature before executing on the GPU.
        batch.reuse = true;
        batch.hits = 0;
        for item in items {
            (item.compute_args, item.graphics_args) = batch.capture(&[vec![], vec![]], false);
        }
        assert_eq!(batch.hits, MAX_PAIRS);
        take_hits();
    }
}

fn candidate(entries: usize, records: usize, matches: usize) -> Box<Built> {
    Box::new(Built {
        made: true,
        layout: 17,
        entries: vec![0; entries],
        records: (0..records)
            .map(|i| (i < matches).then_some([1; 4]))
            .collect(),
        ..Built::default()
    })
}

fn score(b: &Built) -> usize {
    b.entries
        .iter()
        .zip(&b.records)
        .filter(|(_, r)| **r == Some([1; 4]))
        .count()
}

#[test]
fn pruning_preserves_the_original_winner_and_ties() {
    let alive = |b: &Built| b.counts.moved == 0;
    let mut shelf = vec![candidate(9, 9, 9), candidate(9, 9, 9), candidate(9, 9, 9)];
    shelf[0].made = false;
    shelf[1].layout = 18;
    shelf[2].counts.moved = 1;
    assert_eq!(shelf_winner(&[], None, 17, alive, score, true), None);
    assert_eq!(shelf_winner(&shelf, None, 17, alive, score, true), None);
    for a in 0..=4 {
        for b in 0..=4 {
            for c in 0..=4 {
                shelf.truncate(3);
                shelf.extend([candidate(4, 4, a), candidate(2, 4, b), candidate(4, 3, c)]);
                for here in [None, Some(0), Some(1), Some(2), Some(3), Some(4)] {
                    let original = shelf
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| b.made && b.layout == 17 && alive(b))
                        .map(|(j, b)| (score(b), j))
                        .max()
                        .filter(|(s, _)| here.is_none_or(|h| *s > h))
                        .map(|(_, j)| j);
                    for prune in [false, true] {
                        assert_eq!(
                            shelf_winner(&shelf, here, 17, alive, score, prune),
                            original
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn equal_bounds_skip_reads_but_a_larger_candidate_can_win() {
    let shelf = [candidate(3, 3, 3), candidate(0, 4, 0), candidate(5, 4, 4)];
    for (here, winner, pairs) in [
        (None, Some(2), 7),
        (Some(3), Some(2), 4),
        (Some(4), None, 0),
    ] {
        let mut read = 0;
        let best = shelf_winner(
            &shelf,
            here,
            17,
            |_| true,
            |b| {
                read += b.entries.len().min(b.records.len());
                score(b)
            },
            true,
        );
        assert_eq!((best, read), (winner, pairs));
    }
}

// Logical calls of replay_args, omitting the parameter supplied by the indirect command.
fn calls(args: &[Had], skip: Option<usize>) -> Vec<(usize, u8, u64, &[u32])> {
    args.iter()
        .enumerate()
        .filter(|(i, h)| h.kind != 0 && Some(*i) != skip)
        .map(|(i, h)| {
            if h.kind == Arg::Constants as u8 {
                (i, h.kind, 0, h.words.as_slice())
            } else {
                (i, h.kind, h.value, &[][..])
            }
        })
        .collect()
}

/// Alternate the order each round. Report only per-operation CPU time on synthetic data.
#[test]
#[ignore = "run alone in release with --ignored --nocapture"]
fn recording_costs() {
    use std::hint::black_box;
    use std::time::Instant;

    fn compare(label: &str, iterations: usize, mut run: impl FnMut(bool)) {
        let mut ns = [Vec::new(), Vec::new()];
        for round in 0..=15 {
            for path in [round % 2, 1 - round % 2] {
                let start = Instant::now();
                for _ in 0..iterations {
                    run(path != 0);
                }
                if round != 0 {
                    ns[path].push(start.elapsed().as_nanos() / iterations as u128);
                }
            }
        }
        for samples in &mut ns {
            samples.sort_unstable();
        }
        println!(
            "{label}: original {} ns, experiment {} ns (median)",
            ns[0][7], ns[1][7]
        );
    }

    let shelf = (0..4)
        .map(|i| candidate(16, 16, 12 + i))
        .collect::<Vec<_>>();
    for here in [Some(8), Some(16)] {
        compare(&format!("4 x 16 shelf, prior {here:?}"), 100_000, |prune| {
            black_box(shelf_winner(
                black_box(&shelf),
                black_box(here),
                17,
                |_| true,
                score,
                prune,
            ));
        });
    }
    for stale in [0, 2] {
        let args = (0..7)
            .map(|i| Had {
                kind: if i == 0 {
                    Arg::Constants as u8
                } else {
                    Arg::Srv as u8
                },
                value: i,
                words: if i <= stale { vec![1; 8] } else { vec![] },
            })
            .collect::<Vec<_>>();
        let mut batch = Vec::with_capacity(32);
        compare(
            &format!("32 pairs of 7 args, {stale} stale blocks per side"),
            500,
            |compact| {
                for _ in 0..32 {
                    batch.push((
                        snapshot(black_box(&args), compact),
                        snapshot(black_box(&args), compact),
                    ));
                }
                black_box(&batch);
                batch.clear();
            },
        );
    }
}

#[test]
fn deferred_arguments_remain_owned_after_rebinding_and_reset() {
    assert!(snapshot(&[], true).is_empty());
    for compute in [false, true] {
        let mut sent = Sent::default();
        let mut batch = Vec::new();
        for i in 0..32 {
            let h = sent.at(compute, 3);
            match i % 4 {
                0 => {
                    h.kind = Arg::Constants as u8;
                    h.words = vec![i, i + 1, i + 2];
                }
                1 => {
                    h.kind = Arg::Srv as u8;
                    h.value = 0x1234 + u64::from(i);
                }
                2 => sent.begin(compute),
                _ => {
                    h.kind = Arg::Constants as u8;
                    h.words.clear();
                    h.words.push(i);
                }
            }
            for (slot, kind) in [(0, Arg::Table), (1, Arg::Cbv), (5, Arg::Uav)] {
                let h = sent.at(compute, slot);
                h.kind = kind as u8;
                h.words = vec![7; 8];
                h.value = u64::from(i + slot);
            }
            let source = &sent.had[usize::from(compute)];
            batch.push((source.clone(), snapshot(source, true)));
            assert_eq!(source[0].words.len(), 8);
        }
        drop(sent);
        for (full, compact) in batch {
            assert_eq!(full.len(), compact.len());
            for (old, new) in full.iter().zip(&compact) {
                assert_eq!((old.kind, old.value), (new.kind, new.value));
                if old.kind != Arg::Constants as u8 {
                    assert_eq!(new.words.capacity(), 0);
                }
            }
            for skip in [None, Some(0), Some(3), Some(5)] {
                assert_eq!(calls(&full, skip), calls(&compact, skip));
            }
        }
    }
}
