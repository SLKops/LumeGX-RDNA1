use super::*;

#[test]
fn empty_and_mirror_only_queue_keep_event_order() {
    for fast in [false, true] {
        let mut q = Queue::default();
        assert!(matches!(q.scan_events(true), Ok(None)));
        q.mirrors = vec![5, 4, 5, 8];
        let (_, mirrors, _) = match q.scan_events(fast) {
            Ok(batch) => {
                assert!(fast);
                batch.unwrap()
            }
            Err(work) => {
                assert!(!fast && work.is_empty());
                q.drain_events().unwrap()
            }
        };
        assert_eq!(mirrors, [5, 4, 5, 8]);
        assert!(matches!(q.scan_events(true), Ok(None)));
    }
}

#[test]
#[ignore = "requires D3D12, no title"]
fn reading_upload_delays_the_whole_batch_until_ready_or_dropped() {
    let key = [3, 0, 0, 0, 64, 0, 64, (1 << 16) | 1, 28, 1, 0, 0, 0, 0];
    let shape = handle_shape(&key, 0).unwrap();
    let hosted = Hosted::for_handle(&shape).unwrap();
    let late = Late::new(hosted.clone(), shape, 0);
    let mut q = Queue::default();
    q.uploads.push(Pending {
        late: late.clone(),
        frame: 4,
    });
    q.unbind.push((17, hosted));
    q.bytes = 128;
    for state in [Bytes::Waiting, Bytes::Reading] {
        *late.state() = state;
        let Err(work) = q.scan_events(true) else {
            panic!("premature drain")
        };
        assert_eq!(work.len(), 1);
        assert!(Arc::ptr_eq(&work[0], &late));
        assert_eq!(q.bytes, 128);
        assert_eq!(q.unbind.len(), 1);
    }
    q.mirrors.push(19);
    *late.state() = Bytes::Dropped;
    let Ok(Some((uploads, mirrors, unbind))) = q.scan_events(true) else {
        panic!("not drained")
    };
    assert_eq!(q.bytes, 0);
    assert_eq!(unbind[0].0, 17);
    assert_eq!(mirrors, [19]);
    assert!(Arc::ptr_eq(&uploads[0].late, &late));
    assert!(matches!(q.scan_events(true), Ok(None)));
}
