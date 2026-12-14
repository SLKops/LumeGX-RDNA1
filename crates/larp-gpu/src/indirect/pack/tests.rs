use super::*;

#[test]
fn falls_back_for_unrepresentable_arguments() {
    let shape = (5, 18, 64);
    assert!(encode(2, None, 16, shape).is_none());
    assert!(encode(0, Some(1), 16, shape).is_none());
    assert!(encode(0, None, 8, shape).is_none());
    assert!(encode(0, None, 16, (5, 65536, 64)).is_none());
    assert!(encode(1 << 32, None, 16, shape).is_none());
    assert!(encode(0, Some(0xfffffffc), 16, shape).is_none());
    assert_eq!(
        encode(16, None, 16, shape),
        Some([16, u32::MAX, 5 | (18 << 16), 64])
    );
}

#[test]
#[ignore = "requires D3D12, no title"]
fn equivalent_mesh_arguments() {
    use crate::{barriers, hostmem::Pool, meshrecords};
    let host = host().expect("D3D12");
    let data = [
        [7, 1, 1, 0],
        [7, 2, 3, 1],
        [65536, 1, 1, 1],
        [2, 1, 1, 2],
        [4, 0, 1, 1],
        [1, 1, 1, 1],
        [0, 1, 1, 0],
        [9, 1, 1, 1],
        [3, 1, 1, 0],
        [6, 1, 1, 1],
        [5, 1, 1, 1],
        [2, 1, 1, 0],
    ];
    let size = data.len() as u64 * BATCH_RECORD_BYTES;
    let (src, mapped) = host
        .upload_buffer(Pool::Bind, data.len() as u64 * 16)
        .unwrap();
    let ring = host.uav_buffer(Pool::Bind, 65536).unwrap();
    let shape = |i: usize| (5 + i as u32, 3 + i as u32, 64 + 16 * i as u32);
    // SAFETY: the upload contains four words per input. The buffers remain live
    // until synchronous execution completes and only then is readback mapped.
    unsafe {
        mapped
            .cast::<[u32; 4]>()
            .copy_from_nonoverlapping(data.as_ptr(), data.len());
        let gpu = ring.GetGPUVirtualAddress();
        let run = |pack: bool| {
            let read = host.read_back_buffer(Pool::Bind, size).unwrap();
            let list = host.new_list().unwrap();
            let batch = mesh_records_batch_start(&list, false).unwrap();
            meshrecords::compute_to_compute(&list);
            let mut outputs = Vec::new();
            // Full pack, scalar, short pack without counts, scalar again.
            for (first, n, counted) in [(0, 8, true), (8, 1, false), (9, 2, false), (11, 1, true)] {
                if pack && n > 1 {
                    let words: Vec<_> = (first..first + n)
                        .map(|i| {
                            let at = i as u64 * 16;
                            encode(at, counted.then_some(at + 12), 16, shape(i)).unwrap()
                        })
                        .collect();
                    let (out, at) =
                        dispatch(&list, &src, counted.then_some(&src), &words, (gpu, 65536))
                            .unwrap();
                    outputs.push((out, at, n as u64 * BATCH_RECORD_BYTES));
                } else {
                    for i in first..first + n {
                        let at = i as u64 * 16;
                        let (out, pos) = mesh_records_batch_args(
                            &batch,
                            (&src, at),
                            counted.then_some((&src, at + 12)),
                            16,
                            shape(i),
                            (gpu, 65536),
                        )
                        .unwrap();
                        outputs.push((out, pos, BATCH_RECORD_BYTES));
                    }
                }
            }
            barriers::wait(&list, barriers::Wait::CopyBefore);
            let mut offset = 0;
            for (out, at, bytes) in &outputs {
                list.list.CopyBufferRegion(&read, offset, out, *at, *bytes);
                offset += bytes;
            }
            list.close();
            host.execute(&[&list]);
            let mut ptr = std::ptr::null_mut();
            read.Map(0, None, Some(&mut ptr)).unwrap();
            let mut result =
                std::slice::from_raw_parts(ptr.cast::<[u32; 12]>(), data.len()).to_vec();
            read.Unmap(0, None);
            list.release();
            let mut ranges = Vec::new();
            for (i, words) in result.iter_mut().enumerate() {
                let groups = [0, 6, 0, 2, 0, 1, 0, 9, 3, 6, 5, 0][i];
                assert_eq!(words[2], groups);
                assert_eq!(words[7], shape(i).1);
                assert_eq!(words[8], groups);
                assert_eq!(words[..2], words[5..7]);
                let addr = u64::from(words[0]) | u64::from(words[1]) << 32;
                let start = addr.checked_sub(gpu).unwrap();
                if groups > 0 {
                    assert_eq!(start % 256, 0);
                    ranges.push((
                        start,
                        start + u64::from((groups * shape(i).2).next_multiple_of(256)),
                    ));
                } else {
                    assert_eq!(start, 0);
                }
                // The atomic allocator may hand out disjoint ranges in any order.
                words[..2].fill(0);
                words[5..7].fill(0);
            }
            ranges.sort_unstable();
            assert_eq!(ranges[0].0, 0);
            assert!(ranges.windows(2).all(|p| p[0].1 == p[1].0));
            assert!(ranges.last().unwrap().1 <= 65536);
            result
        };
        assert_eq!(run(false), run(true));
    }
}
