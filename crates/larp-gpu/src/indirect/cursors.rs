//! One zeroed allocation counter per batch, carved out of the unused tail of
//! the list's 256-byte GPU budget. Only the first 11 words have diagnostics.
use super::{ClampBatch, HostList, clamp};
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

pub(crate) const NOTES: usize = 11;
pub(crate) const WORDS: usize = NOTES + 32;
const _: () = assert!(WORDS * 4 <= 256);

#[derive(Default)]
pub(crate) struct Slots {
    next: usize,
}

impl Slots {
    pub(crate) fn arm(&mut self, local: bool) {
        self.next = if local { NOTES } else { WORDS };
    }

    pub(crate) fn take(&mut self) -> Option<u64> {
        if !(NOTES..WORDS).contains(&self.next) {
            return None;
        }
        let offset = self.next * 4;
        self.next += 1;
        Some(offset as u64)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Off,
    On,
    Alternate,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(
        || match std::env::var("LARP_MESH_LOCAL_COUNTERS").as_deref() {
            Ok("1") => Mode::On,
            Ok("alternate") => Mode::Alternate,
            _ => Mode::Off,
        },
    )
}

static WINDOW: AtomicUsize = AtomicUsize::new(0);
static LOCAL: AtomicUsize = AtomicUsize::new(0);
static FALLBACK: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn enabled() -> bool {
    (match mode() {
        Mode::Off => false,
        Mode::On => true,
        Mode::Alternate => WINDOW.load(Relaxed) & 2 != 0,
    }) && !crate::meshsteps::on()
}

pub(crate) fn window() {
    if mode() == Mode::Alternate {
        let n = WINDOW.fetch_add(1, Relaxed);
        tracing::info!(
            "mesh counter window {n}: active={} local={} fallback={}",
            n & 2 != 0,
            LOCAL.swap(0, Relaxed),
            FALLBACK.swap(0, Relaxed)
        );
    }
}

/// Only used for uninterrupted batches of ordinary clamps. The UAV at
/// register u2 is a StructuredBuffer<uint> and only word zero is accessed.
/// The existing COPY_DEST -> UAV transition orders the zero writes before
/// all clamps. No two batches share a word, even when the list is replayed.
pub(super) fn begin(list: &HostList) -> Option<ClampBatch<'_>> {
    let c = clamp()?;
    let budget = list.budget()?;
    let Some(offset) = list.next_mesh_counter() else {
        if mode() == Mode::Alternate {
            FALLBACK.fetch_add(1, Relaxed);
        }
        return None;
    };
    let counter = budget.checked_add(offset)?;
    // SAFETY: the per-list default heap buffer stays alive through execution,
    // the 4-byte counter lies past the last accessed budget and note word.
    // record_passes binds all other parameters before the first dispatch.
    unsafe {
        let l = &list.list;
        l.SetComputeRootSignature(&c.root);
        l.SetPipelineState(&c.pso);
        l.SetComputeRootUnorderedAccessView(4, budget);
        l.SetComputeRootUnorderedAccessView(5, counter);
    }
    if mode() == Mode::Alternate {
        LOCAL.fetch_add(1, Relaxed);
    }
    Some(ClampBatch {
        list,
        bound: Some((c, budget)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_never_overlaps_notes_or_wraps() {
        let mut slots = Slots::default();
        assert_eq!(slots.take(), None);
        slots.arm(true);
        for i in NOTES..WORDS {
            assert_eq!(slots.take(), Some(i as u64 * 4));
        }
        assert_eq!(slots.take(), None);
        assert_eq!(slots.take(), None);
        slots.arm(false);
        assert_eq!(slots.take(), None);
        slots.arm(true);
        assert_eq!(slots.take(), Some(NOTES as u64 * 4));
    }

    #[test]
    #[ignore = "requires D3D12, LARP_MESH_LOCAL_COUNTERS=1, no title"]
    fn gpu_counter_is_fresh_for_each_batch_and_recording() {
        use crate::{barriers, host, hostmem::Pool, indirect, meshrecords};
        assert!(enabled(), "set LARP_MESH_LOCAL_COUNTERS=1 for this test");
        let host = host::host().unwrap();
        let (src, mapped) = host.upload_buffer(Pool::Bind, 256).unwrap();
        let ring = host.uav_buffer(Pool::Bind, 65536).unwrap();
        let list = host.new_list().unwrap();
        const N: usize = WORDS - NOTES + 3;
        const STRIDE: u64 = indirect::BATCH_RECORD_BYTES;
        let read = host
            .read_back_buffer(Pool::Bind, (N * 3) as u64 * STRIDE)
            .unwrap();
        // SAFETY: the three source records, ring, scratch and readback live until
        // synchronous execution completes. The list resets only after completion.
        unsafe {
            let gpu = ring.GetGPUVirtualAddress();
            for round in 0..2 {
                if round != 0 {
                    list.reset();
                }
                for i in 0..3 {
                    mapped
                        .cast::<[u32; 4]>()
                        .add(i)
                        .write([1 + round, 1, 1, u32::from(i != 1)]);
                }
                let mut output = Vec::new();
                for batch_index in 0..N {
                    // Also check that the packed path never consumes a local slot.
                    let packed = batch_index == 1;
                    let batch = indirect::begin_mesh_batch(&list, false, packed).unwrap();
                    assert_eq!(
                        batch.bound.is_some(),
                        !packed && batch_index <= WORDS - NOTES
                    );
                    for i in 0..3u64 {
                        let record = indirect::mesh_records_batch_args(
                            &batch,
                            (&src, 16 * i),
                            Some((&src, 16 * i + 12)),
                            16,
                            (5, 6, 64),
                            (gpu, 512),
                        )
                        .unwrap();
                        output.push(record);
                    }
                    // Isolate successive batches as the real draw replay would.
                    barriers::wait(&list, barriers::Wait::ClampAfter);
                    meshrecords::compute_to_compute(&list);
                }
                barriers::wait(&list, barriers::Wait::CopyBefore);
                for (i, (buf, at)) in output.iter().enumerate() {
                    list.list
                        .CopyBufferRegion(&read, i as u64 * STRIDE, buf, *at, STRIDE);
                }
                list.close();
                host.execute(&[&list]);
                let mut data = std::ptr::null_mut();
                read.Map(0, None, Some(&mut data)).unwrap();
                let result = std::slice::from_raw_parts(data.cast::<[u32; 12]>(), N * 3).to_vec();
                read.Unmap(0, None);
                list.release();
                for batch in result.chunks_exact(3) {
                    let mut addresses = Vec::new();
                    for (index, w) in batch.iter().enumerate() {
                        let n = if index == 1 { 0 } else { 1 + round };
                        assert_eq!(w[2], n);
                        assert_eq!(w[7], 6);
                        assert_eq!(w[8], n);
                        assert_eq!(w[..2], w[5..7]);
                        if n > 0 {
                            addresses.push(u64::from(w[0]) | u64::from(w[1]) << 32);
                        }
                    }
                    addresses.sort_unstable();
                    assert_eq!(addresses, [gpu, gpu + 256]);
                }
            }
        }
    }
}
