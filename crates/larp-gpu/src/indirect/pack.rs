//! Optional coalescing of one-record mesh clamps on the emulated path.
use super::*;
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

pub(crate) const MAX: usize = 8;
const WORDS: usize = 4 + MAX * 4;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Off,
    On,
    Alternate,
}

static WINDOW: AtomicUsize = AtomicUsize::new(0);
static RECORDS_SEEN: AtomicUsize = AtomicUsize::new(0);
static SAVED: AtomicUsize = AtomicUsize::new(0);

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("LARP_MESH_PACK").as_deref() {
        Ok("1") => Mode::On,
        Ok("alternate") => Mode::Alternate,
        _ => Mode::Off,
    })
}

pub(crate) fn active() -> bool {
    (match mode() {
        Mode::Off => false,
        Mode::On => true,
        Mode::Alternate => WINDOW.load(Relaxed) & 2 != 0,
    }) && !crate::meshsteps::on()
}

pub(crate) fn report(records: usize, saved: usize) {
    RECORDS_SEEN.fetch_add(records, Relaxed);
    SAVED.fetch_add(saved, Relaxed);
}

pub(crate) fn window() {
    if mode() == Mode::Off {
        return;
    }
    let enabled = active();
    let n = WINDOW.fetch_add(1, Relaxed);
    tracing::info!(
        "mesh pack window {n}: active={enabled} records={} saved={}",
        RECORDS_SEEN.swap(0, Relaxed),
        SAVED.swap(0, Relaxed)
    );
}

pub(crate) fn encode(
    src: u64,
    count: Option<u64>,
    stride: u32,
    (groups, corners, rb): (u32, u32, u32),
) -> Option<[u32; 4]> {
    let size = validate_layout((10, stride, 1), src, count)?;
    // Let the normal clamp relocate offsets outside the packed range.
    u32::try_from(src.checked_add(size)?).ok()?;
    if let Some(at) = count {
        u32::try_from(at.checked_add(4)?).ok()?;
    }
    let groups = groups.min(most_record_groups());
    if groups > 65535 || corners > 65535 {
        return None;
    }
    Some([
        src as u32,
        count.map_or(u32::MAX, |at| at as u32),
        groups | (corners << 16),
        rb,
    ])
}

fn pipeline() -> Option<&'static Clamp> {
    static PSO: OnceLock<Option<Clamp>> = OnceLock::new();
    PSO.get_or_init(|| {
        let source = format!("#define PACKED_MESH 1\n{SOURCE}");
        make_with_words(&host()?.device, &source, WORDS as u32)
            .map_err(
                |e| tracing::warn!(error = %e, "mesh pack unavailable, using individual clamps"),
            )
            .ok()
    })
    .as_ref()
}

/// No commands are recorded on failure. All input offsets come from encode.
pub(crate) fn dispatch(
    list: &HostList,
    src: &ID3D12Resource,
    count: Option<&ID3D12Resource>,
    items: &[[u32; 4]],
    (ring, bytes): (u64, u64),
) -> Option<(ID3D12Resource, u64)> {
    if !(2..=MAX).contains(&items.len()) {
        return None;
    }
    let c = pipeline()?;
    let budget = list.budget()?;
    let alloc = alloc_gpu()?;
    // SAFETY: the deferred commands retain both buffer resources.
    let (src_gpu, count_gpu) = unsafe {
        (
            src.GetGPUVirtualAddress(),
            count.unwrap_or(src).GetGPUVirtualAddress(),
        )
    };
    if (src_gpu | count_gpu | budget | alloc) & 3 != 0 {
        return None;
    }
    let (dst, at) = list.indirect_slot(items.len() as u64 * BATCH_RECORD_BYTES)?;
    // SAFETY: dst is this list's live indirect scratch buffer.
    let dst_gpu = unsafe { dst.GetGPUVirtualAddress() }.checked_add(at)?;
    if !dst_gpu.is_multiple_of(4) {
        return None;
    }
    let mut words = [0u32; WORDS];
    words[..4].copy_from_slice(&[
        ring as u32,
        (ring >> 32) as u32,
        bytes.min(u32::MAX as u64) as u32,
        items.len() as u32,
    ]);
    words[4..4 + items.len() * 4].copy_from_slice(items.as_flattened());
    #[cfg(feature = "diagnostics")]
    crate::copystat::add(crate::copystat::C::IndirectBounded, items.len() as u64);
    // SAFETY: same open list, buffer lifetimes and barriers as record_passes.
    // All root parameters are rebound on switching between the two pipelines.
    unsafe {
        let l = &list.list;
        l.SetComputeRootSignature(&c.root);
        l.SetPipelineState(&c.pso);
        l.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
        l.SetComputeRootShaderResourceView(1, src_gpu);
        l.SetComputeRootShaderResourceView(2, count_gpu);
        l.SetComputeRootUnorderedAccessView(3, dst_gpu);
        l.SetComputeRootUnorderedAccessView(4, budget);
        l.SetComputeRootUnorderedAccessView(5, alloc);
        l.Dispatch(1, 1, 1);
    }
    Some((dst, at))
}

#[cfg(test)]
mod tests;
