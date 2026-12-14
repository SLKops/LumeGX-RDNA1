use super::*;

fn sample() -> Trace {
    Trace {
        origin: Origin::Main,
        closed: 100,
        called: 110,
        start: 140,
        locked: 145,
        textures: 160,
        tail: 180,
        sent: 190,
    }
}

#[test]
fn pending_overlaps_only_the_suffix_before_the_first_send() {
    for (ns, expected) in [
        (0, [0; 8]),
        (8, [0, 0, 0, 0, 0, 0, 8, 0]),
        (25, [0, 0, 0, 0, 0, 15, 10, 0]),
        (75, [0, 0, 25, 5, 15, 20, 10, 0]),
        (98, [8, 10, 30, 5, 15, 20, 10, 0]),
    ] {
        let mut b = Breakdown::default();
        b.add(ns, 1_000_000_000, sample(), false);
        assert_eq!(b.ns, expected);
        assert_eq!(b.ns.iter().sum::<u64>(), ns);
    }
}

#[test]
fn mixed_calls_and_replayed_lists_cannot_invent_a_close_time() {
    let mut t = Trace {
        called: 0,
        closed: 0,
        ..sample()
    };
    assert!(t.include(70, 110));
    assert!(t.include(90, 110));
    assert!(t.include(80, 110));
    assert_eq!(t.closed, 90);
    assert!(!t.include(95, 115));
    assert!(!t.include(111, 110));
    assert!(!t.include(0, 110));
    let stamp = Stamp::default();
    stamp.close(50);
    stamp.execute(110);
    stamp.execute(110);
    assert!(!t.include(stamp.closed.load(Relaxed), stamp.called.load(Relaxed)));
    stamp.reset();
    assert_eq!(stamp.closed.load(Relaxed), 0);
    stamp.execute(120);
    assert_eq!(stamp.called.load(Relaxed), 120);
}

#[test]
fn no_title_call_still_has_measured_host_phases() {
    let mut b = Breakdown::default();
    let t = Trace {
        closed: 0,
        called: 0,
        ..sample()
    };
    b.add(10, 100_000_000, t, false);
    assert_eq!(b.ns, [0, 0, 0, 5, 15, 20, 10, 50]);
    assert_eq!(b.unknown_ns, [0, 0, 0, 0, 50]);
    b.add(
        10,
        100_000_000,
        Trace {
            origin: Origin::Present,
            ..t
        },
        false,
    );
    assert_eq!(b.unknown_ns, [0, 0, 0, 50, 50]);
    assert_eq!(b.origin_ns, [100, 100, 0, 0]);
}

#[test]
fn immediate_sends_stop_at_their_own_calibration() {
    let parent = Trace {
        sent: 0,
        ..sample()
    };
    for (queue, sent, gap, parts, origins) in [
        (
            crate::queues::COMPUTE,
            155,
            60,
            [5, 10, 30, 5, 10, 0, 0, 0],
            [0, 0, 0, 60],
        ),
        (
            crate::queues::GRAPHICS,
            170,
            80,
            [10, 10, 30, 5, 15, 10, 0, 0],
            [0, 0, 80, 0],
        ),
        (
            crate::queues::GRAPHICS,
            190,
            7,
            [0, 0, 0, 0, 0, 0, 7, 0],
            [0, 0, 7, 0],
        ),
    ] {
        let mut aux = Trace {
            sent,
            ..Trace::EMPTY
        };
        aux.ahead(parent, queue);
        let mut b = Breakdown::default();
        b.add(gap, 1_000_000_000, aux, false);
        assert_eq!(b.ns, parts);
        assert_eq!(b.origin_ns, origins);
        assert_eq!(b.unknown_ns, [0; 5]);
    }
}

#[test]
fn immediate_sends_reject_missing_or_out_of_order_marks() {
    let mut b = Breakdown::default();
    for (sent, parent) in [
        (0, sample()),
        (150, Trace::EMPTY),
        (144, sample()),
        (
            150,
            Trace {
                tail: 159,
                ..sample()
            },
        ),
    ] {
        let mut aux = Trace {
            sent,
            ..Trace::EMPTY
        };
        aux.ahead(parent, crate::queues::GRAPHICS);
        b.add(11, 1_000_000_000, aux, false);
    }
    assert_eq!(b.ns[7], 44);
    assert_eq!(b.origin_ns, [0, 0, 44, 0]);
    assert_eq!(b.unknown_ns, [11, 11, 22, 0, 0]);
}

#[test]
fn reject_clipped_or_unordered_clocks_and_conserve_ticks() {
    let mut b = Breakdown::default();
    b.add(2, 10_000_000, sample(), true);
    b.add(3, 10_000_000, Trace::EMPTY, false);
    b.add(
        4,
        10_000_000,
        Trace {
            tail: 195,
            ..sample()
        },
        false,
    );
    b.add(1, 0, sample(), false);
    let mut invalid = Trace::EMPTY;
    invalid.finish(sample());
    b.add(1, 10_000_000, invalid, false);
    assert_eq!(b.ns, [0, 0, 0, 0, 0, 0, 0, 1000]);
    assert_eq!(b.unknown_ns, [600, 0, 400, 0, 0]);
    assert_eq!(b.origin_ns.iter().sum::<u64>(), b.ns.iter().sum::<u64>());
}
