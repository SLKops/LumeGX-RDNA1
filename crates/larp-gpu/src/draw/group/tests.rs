use super::*;

#[path = "offscreen.rs"]
mod offscreen;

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
fn grouping_is_fixed_or_alternates_every_three_windows() {
    for (i, grouped) in [
        false, false, false, true, true, true, false, false, false, true,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(!Mode::Off.enabled(i as u64));
        assert!(Mode::On.enabled(i as u64));
        assert_eq!(Mode::Alternate.enabled(i as u64), grouped);
    }
}

fn record(at: u64, args: &[Had]) -> Draw<'_> {
    Draw {
        pipeline: 1,
        root: 2,
        param: 1,
        resource: 3,
        at,
        args,
        noted: false,
    }
}

#[test]
fn equivalent_binds_skip_only_the_indirect_uav_and_inactive_fields() {
    let a = [
        Had {
            kind: Arg::Srv as u8,
            value: 7,
            words: vec![10],
        },
        Had {
            kind: Arg::Uav as u8,
            value: 9,
            words: vec![],
        },
        Had {
            kind: Arg::Constants as u8,
            value: 0,
            words: vec![1, 2],
        },
        Had::default(),
    ];
    let mut b = a.clone();
    b[0].words.clear();
    b[1].value += 5;
    b[2].value += 6;
    b[3].value += 1;
    assert!(same_args(&a, &b, 1));
    assert!(!same_args(&a, &b, 0));
    assert!(!same_args(&a, &b[..3], 1));
    for kind in [Arg::Srv, Arg::Cbv, Arg::Uav, Arg::Table] {
        let mut x = a.clone();
        x[0].kind = kind as u8;
        let mut y = x.clone();
        y[0].value += 1;
        assert!(!same_args(&x, &y, 1));
    }
    b[2].words[0] = 2;
    assert!(!same_args(&a, &b, 1));
    b[2].words = vec![1, 2];
    b[3].kind = Arg::Table as u8;
    assert!(!same_args(&a, &b, 1));
}

#[test]
fn a_hole_state_change_note_or_short_buffer_breaks_a_run() {
    let first = record(0, &[]);
    let next = record(48, &[]);
    let changed = [Had::default()];
    for (item, why) in [
        (Draw { root: 9, ..next }, Ctr::GROUP_ROOT),
        (Draw { param: 9, ..next }, Ctr::GROUP_ROOT),
        (
            Draw {
                pipeline: 9,
                ..next
            },
            Ctr::GROUP_PSO,
        ),
        (
            Draw {
                resource: 9,
                ..next
            },
            Ctr::GROUP_SLOT,
        ),
        (Draw { at: 96, ..next }, Ctr::GROUP_SLOT),
        (
            Draw {
                noted: true,
                ..next
            },
            Ctr::GROUP_NOTE,
        ),
        (
            Draw {
                args: &changed,
                ..next
            },
            Ctr::GROUP_ARGS,
        ),
    ] {
        let span = scan(first, [Some(item)].into_iter(), 4096);
        assert!(span.count == 1 && span.stop == why);
    }
    let hole = scan(first, [None, Some(next)].into_iter(), 4096);
    assert!(hole.count == 1 && hole.stop == Ctr::GROUP_HOLE);
    let pair = |a, b, width| scan(a, [Some(b)].into_iter(), width).count;
    assert_eq!(pair(first, next, 115), 1);
    assert_eq!(pair(first, next, 116), 2);
    assert_eq!(pair(record(1, &[]), record(49, &[]), 4096), 1);
    assert_eq!(
        pair(
            record(u64::MAX - 51, &[]),
            record(u64::MAX - 3, &[]),
            u64::MAX
        ),
        1
    );
    assert_eq!(pair(record(u64::MAX - 47, &[]), first, u64::MAX), 1);
    assert_eq!(
        pair(
            Draw {
                noted: true,
                ..first
            },
            next,
            4096
        ),
        1
    );
}

#[test]
fn expanded_commands_match_individual_order_across_breaks_and_batch_limits() {
    for n in [0, 1, 2, 32, 1024] {
        let mut draws: Vec<_> = (0..n).map(|i| Some(record(i * 48, &[]))).collect();
        if let Some(Some(first)) = draws.first() {
            assert_eq!(
                scan(*first, draws.iter().skip(1).copied(), n * 48 + 20).count as u64,
                n
            );
        }
        for (i, draw) in draws.iter_mut().enumerate() {
            if i % 17 == 4 {
                *draw = None;
            } else {
                let d = draw.as_mut().unwrap();
                d.pipeline = (i / 3) % 2;
                d.resource = i / 11;
                d.param = (i / 5) as u32;
                d.noted = i % 23 == 7;
            }
        }
        let command = |d: Draw, j: u32| {
            (
                d.resource,
                d.at + 20 + 48 * u64::from(j),
                d.pipeline,
                d.root,
                d.param,
            )
        };
        let expected: Vec<_> = draws.iter().flatten().map(|d| command(*d, 0)).collect();
        let mut actual = vec![];
        let mut i = 0;
        while i < draws.len() {
            let Some(first) = draws[i] else {
                i += 1;
                continue;
            };
            let span = scan(first, draws[i + 1..].iter().copied(), n * 48);
            actual.extend((0..span.count).map(|j| command(first, j)));
            i += span.count as usize;
        }
        assert_eq!(actual, expected);
    }
}
