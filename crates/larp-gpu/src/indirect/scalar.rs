//! Optional single-record preparation for uninterrupted mesh batches.
use super::{Clamp, SOURCE, host, make_from};
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Off,
    On,
    Alternate,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("LARP_MESH_SCALAR").as_deref() {
        Ok("1") => Mode::On,
        Ok("alternate") => Mode::Alternate,
        _ => Mode::Off,
    })
}

static WINDOW: AtomicUsize = AtomicUsize::new(0);
static BATCHES: AtomicUsize = AtomicUsize::new(0);
static FALLBACK: AtomicUsize = AtomicUsize::new(0);

fn pipeline() -> Option<&'static Clamp> {
    static PSO: OnceLock<Option<Clamp>> = OnceLock::new();
    PSO.get_or_init(|| {
        let source = format!("#define SINGLE_MESH 1\n{SOURCE}");
        make_from(&host()?.device, &source)
            .map_err(|e| tracing::warn!(error = %e, "single mesh clamp unavailable, using normal clamps"))
            .ok()
    })
    .as_ref()
}

pub(super) fn selected() -> Option<&'static Clamp> {
    let setting = mode();
    if setting == Mode::Off
        || (setting == Mode::Alternate && WINDOW.load(Relaxed) & 2 == 0)
        || crate::meshsteps::on()
    {
        return None;
    }
    let result = pipeline();
    if setting == Mode::Alternate {
        let count = if result.is_some() {
            &BATCHES
        } else {
            &FALLBACK
        };
        count.fetch_add(1, Relaxed);
    }
    result
}

pub(crate) fn window() {
    if mode() == Mode::Alternate {
        let n = WINDOW.fetch_add(1, Relaxed);
        tracing::info!(
            "mesh scalar window {n}: active={} batches={} fallback={}",
            n & 2 != 0,
            BATCHES.swap(0, Relaxed),
            FALLBACK.swap(0, Relaxed)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::{barriers, hostmem::Pool, meshrecords};

    #[test]
    #[ignore = "requires D3D12, no title"]
    fn same_arguments_at_count_ring_and_budget_limits() {
        let host = host().expect("D3D12");
        let scalar = super::pipeline().expect("single-record shader");
        // Count zero, invalid x, zero y, truncated y/z, no count and a
        // ring too small. The last two charge 7 + 1 groups respectively.
        let mut data = vec![
            [4u32, 1, 1, 0],
            [u32::MAX, 1, 1, 1],
            [1, 0, 1, 1],
            [7, 2, 3, 2],
            [1, 1, 1, 0],
        ];
        // 8 + 16 * 65535 leaves exactly 8 groups of budget.
        data.extend([[65535, 1, 1, 1]; 16]);
        data.extend([[8, 1, 1, 1], [1, 1, 1, 1]]);
        let size = data.len() as u64 * BATCH_RECORD_BYTES;
        let (src, mapped) = host
            .upload_buffer(Pool::Bind, data.len() as u64 * 16)
            .unwrap();
        let ring = host.uav_buffer(Pool::Bind, 65536).unwrap();
        // SAFETY: input and output are sized for all records. All buffers
        // remain live until synchronous execution finishes before readback.
        unsafe {
            mapped
                .cast::<[u32; 4]>()
                .copy_from_nonoverlapping(data.as_ptr(), data.len());
            let gpu = ring.GetGPUVirtualAddress();
            let run = |special: bool, last: u64| {
                let read = host.read_back_buffer(Pool::Bind, size).unwrap();
                let list = host.new_list().unwrap();
                let batch = if special {
                    start_with(&list, scalar, true).unwrap()
                } else {
                    mesh_records_batch_start(&list, false).unwrap()
                };
                let mut outputs = Vec::new();
                for i in 0..data.len() {
                    // Order the atomic allocations so even addresses match.
                    meshrecords::compute_to_compute(&list);
                    let at = if i == 21 { last } else { i as u64 * 16 };
                    outputs.push(
                        mesh_records_batch_args(
                            &batch,
                            (&src, at),
                            (i != 4).then_some((&src, at + 12)),
                            if i == 4 { 12 } else { 16 },
                            (1, 30 + i as u32, 256),
                            (gpu, if i == 3 { 0 } else { 65536 }),
                        )
                        .unwrap(),
                    );
                }
                barriers::wait(&list, barriers::Wait::CopyBefore);
                for (i, (out, pos)) in outputs.iter().enumerate() {
                    list.list.CopyBufferRegion(
                        &read,
                        i as u64 * BATCH_RECORD_BYTES,
                        out,
                        *pos,
                        BATCH_RECORD_BYTES,
                    );
                }
                list.close();
                host.execute(&[&list]);
                let mut ptr = std::ptr::null_mut();
                read.Map(0, None, Some(&mut ptr)).unwrap();
                let result =
                    std::slice::from_raw_parts(ptr.cast::<[u32; 12]>(), data.len()).to_vec();
                read.Unmap(0, None);
                list.release();
                result
            };
            for (last, fits) in [(21 * 16, 1), (5 * 16, 0)] {
                let baseline = run(false, last);
                assert_eq!(baseline, run(true, last));
                for (i, record) in baseline.iter().enumerate() {
                    let groups = match i {
                        4..=20 => 1,
                        21 => fits,
                        _ => 0,
                    };
                    assert_eq!((record[2], record[8]), (groups, groups), "record {i}");
                }
            }
        }
    }
}
