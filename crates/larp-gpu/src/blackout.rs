//! The textures a compute pass the host refused would have written, cleared
//! to zero in its place.
//!
//! The host refuses some of the title's programs for good (the replacements
//! that trace rays, on a host without ray tracing): their dispatches are
//! dropped, and the textures they fill keep whatever memory they had. The
//! title's lighting reads those as light: patches of colour. Cleared, they
//! read as no light. `LARP_DROPPED_CLEAR=0` leaves them as they are.

// (Chimera: in this tree only the clears before a program runs are wired, `crate::draw`.)
#![allow(dead_code)]

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// Whether the clears are on (`LARP_DROPPED_CLEAR`, default on).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_DROPPED_CLEAR").map_or(true, |v| !matches!(v.trim(), "0" | "off" | "false"));
        tracing::info!(on, "dropped passes: their textures cleared to zero (LARP_DROPPED_CLEAR)");
        on
    })
}

/// A heap the shader cannot see, for the CPU half of a clear's view (read
/// when the clear is recorded, so its slots go round).
struct Cpu {
    _heap: ID3D12DescriptorHeap,
    start: usize,
    step: usize,
}

const CPU_SLOTS: u32 = 256;

fn cpu_heap() -> Option<&'static Cpu> {
    static HEAP: OnceLock<Option<Cpu>> = OnceLock::new();
    HEAP.get_or_init(|| {
        let host = crate::host::host()?;
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: CPU_SLOTS,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
            NodeMask: 0,
        };
        // SAFETY: a valid description.
        let heap: ID3D12DescriptorHeap = match unsafe { host.device.CreateDescriptorHeap(&desc) } {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!(error = %e, "dropped passes: no heap for clears");
                return None;
            }
        };
        // SAFETY: a live heap.
        let start = unsafe { heap.GetCPUDescriptorHandleForHeapStart() }.ptr;
        // SAFETY: a live device.
        let step =
            unsafe { host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) } as usize;
        Some(Cpu { _heap: heap, start, step })
    })
    .as_ref()
}

/// The typed format a texture of `format` is cleared as: its own, or for a
/// typeless one the unsigned integer format of its layout.
fn view_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R32G32B32A32_TYPELESS => DXGI_FORMAT_R32G32B32A32_UINT,
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_UINT,
        DXGI_FORMAT_R32G32_TYPELESS => DXGI_FORMAT_R32G32_UINT,
        DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UINT,
        DXGI_FORMAT_R8G8B8A8_TYPELESS => DXGI_FORMAT_R8G8B8A8_UINT,
        DXGI_FORMAT_R16G16_TYPELESS => DXGI_FORMAT_R16G16_UINT,
        DXGI_FORMAT_R32_TYPELESS => DXGI_FORMAT_R32_UINT,
        DXGI_FORMAT_R8G8_TYPELESS => DXGI_FORMAT_R8G8_UINT,
        DXGI_FORMAT_R16_TYPELESS => DXGI_FORMAT_R16_UINT,
        DXGI_FORMAT_R8_TYPELESS => DXGI_FORMAT_R8_UINT,
        DXGI_FORMAT_UNKNOWN => return None,
        f if format_typeless(f) => return None,
        f => f,
    })
}

/// Typeless formats [`view_format`] has no mapping for.
fn format_typeless(f: DXGI_FORMAT) -> bool {
    matches!(
        f,
        DXGI_FORMAT_R32G32B32_TYPELESS
            | DXGI_FORMAT_R32G8X24_TYPELESS
            | DXGI_FORMAT_R24G8_TYPELESS
            | DXGI_FORMAT_B8G8R8A8_TYPELESS
            | DXGI_FORMAT_B8G8R8X8_TYPELESS
    )
}

/// An unordered access view of all of mip 0 of `texture`, if it is one a
/// clear can reach: a 2D (or 2D array) or 3D texture with unordered access.
pub(crate) fn view_of(texture: &ID3D12Resource) -> Option<D3D12_UNORDERED_ACCESS_VIEW_DESC> {
    // SAFETY: a live resource.
    let desc = unsafe { texture.GetDesc() };
    if desc.Flags.0 & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 == 0 || desc.SampleDesc.Count != 1 {
        return None;
    }
    let format = view_format(desc.Format)?;
    let layers = u32::from(desc.DepthOrArraySize);
    let (dimension, view) = match desc.Dimension {
        D3D12_RESOURCE_DIMENSION_TEXTURE3D => (
            D3D12_UAV_DIMENSION_TEXTURE3D,
            D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture3D: D3D12_TEX3D_UAV { MipSlice: 0, FirstWSlice: 0, WSize: layers },
            },
        ),
        D3D12_RESOURCE_DIMENSION_TEXTURE2D if layers == 1 => (
            D3D12_UAV_DIMENSION_TEXTURE2D,
            D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
        ),
        D3D12_RESOURCE_DIMENSION_TEXTURE2D => (
            D3D12_UAV_DIMENSION_TEXTURE2DARRAY,
            D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2DArray: D3D12_TEX2D_ARRAY_UAV {
                    MipSlice: 0,
                    FirstArraySlice: 0,
                    ArraySize: layers,
                    PlaneSlice: 0,
                },
            },
        ),
        _ => return None,
    };
    Some(D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ViewDimension: dimension, Anonymous: view })
}

/// Textures cleared to zero just before a program that does run writes them,
/// on a host without ray tracing (`LARP_CLEAR_BEFORE_RUN=0` leaves them, `1`
/// clears them on any host): (program, root slot, table dword).
///
/// The water reflections' sky pass (`DeferredFallbacksWater_SkyProbe`)
/// writes the half-size reflection colour only where its tiles' rays ask for
/// sky, and the fill after it only where a neighbour can be copied; texels
/// next to the water (leaves, posts, the pier) get no write in a frame. The
/// water's temporal resolve (9a33a94e28209a2f) still reads them as
/// neighbours and takes whatever the memory held, which at some render sizes
/// is a huge green: streaks and glitter on the water. Cleared first, those
/// texels read as no light. (Measured on an RX 5700 XT, Series X profile, at
/// 2560x1440: green on the water from up to 455 to 0-3 per 100k sampled
/// pixels; clean at 1920x1080 before and after; the purple of 3440x1440 gone.)
const BEFORE_RUN: [(&str, u8, u32); 1] = [("8673201660135e58", 1, 48)];

/// A trial (`LARP_CLEAR_GLASS=1`, off otherwise): the same clear for the
/// alpha/glass chain's sky pass (b7953a05b189dfc1), whose half-size
/// reflection colour goes through the same fill to its own temporal resolve
/// (34992f2b65a789a5). Not yet measured.
const BEFORE_RUN_GLASS: [(&str, u8, u32); 1] = [("b7953a05b189dfc1", 1, 48)];

/// The textures cleared before a program runs, as switched on.
fn before_run_list() -> impl Iterator<Item = &'static (&'static str, u8, u32)> {
    let water = if before_run_on() { &BEFORE_RUN[..] } else { &[] };
    let glass = if glass_on() { &BEFORE_RUN_GLASS[..] } else { &[] };
    water.iter().chain(glass.iter())
}

/// Whether the texture at table dword `offset` of root `slot` of `hash` is
/// cleared before the program runs ([`BEFORE_RUN`]).
pub(crate) fn before_run(hash: &str, slot: u8, offset: u32) -> bool {
    before_run_list().any(|&(h, s, o)| h == hash && s == slot && o == offset)
}

/// Whether a dispatch of `hash` has textures to clear first.
pub(crate) fn clears_before_run(hash: &str) -> bool {
    before_run_list().any(|&(h, ..)| h == hash)
}

fn glass_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_CLEAR_GLASS").is_ok_and(|v| matches!(v.trim(), "1" | "on" | "true"));
        tracing::info!(on, "glass reflection colour cleared before its sky pass, a trial (LARP_CLEAR_GLASS)");
        on
    })
}

fn before_run_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = match std::env::var("LARP_CLEAR_BEFORE_RUN").ok().as_deref().map(str::trim) {
            Some("1" | "on" | "true") => true,
            Some("0" | "off" | "false") => false,
            _ => !crate::standin::host_traces(),
        };
        tracing::info!(on, "water reflection colour cleared before its sky pass (LARP_CLEAR_BEFORE_RUN)");
        on
    })
}

/// What a clear of one texture of a dropped program writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fill {
    /// Zero in every channel (no light).
    Zero,
    /// This 32-bit pattern into the first channel only, the others kept:
    /// by a clear where the texture has that one 32-bit channel, else by a
    /// pass of ours ([`set_first`]; a 2D texture of one layer only).
    One(u32),
    /// Left as it is: read by the program, not written, or no value known
    /// that reads as "nothing" to its readers.
    Keep,
}

/// The reflections' V-buffer traces (`RaytraceVBuffer_*`, shaders/replace):
/// their textures at root 1 from this dword on are lighting, hit distance,
/// shader bin and the ray control they read, 8 dwords apart.
const VBUFFER: [(&str, u32); 6] = [
    ("6d7fe7745ab9c6d8", 136),
    ("41d9434155880e8a", 136),
    ("08e50a381bf0a55d", 136),
    ("8e5d070d8d4793ea", 136),
    ("0fa0a1fcb90a8d21", 128),
    ("381ef16494cc782d", 128),
];

/// The hit distance a V-buffer trace writes for a ray that hit nothing
/// (`-1.0`).
const MISSED: u32 = 0xBF80_0000;

/// What clearing the texture at table dword `offset` of root `slot` of
/// the dropped program `hash` writes. The V-buffer traces' outputs take
/// what a miss writes; their ray control (an input) and their bins (no
/// verified "none" value) are kept. Every other program's textures are
/// zeroed.
pub(crate) fn fill_for(hash: &str, slot: u8, offset: u32) -> Fill {
    let Some(&(_, first)) = VBUFFER.iter().find(|(h, _)| *h == hash) else {
        return Fill::Zero;
    };
    if slot != 1 {
        return Fill::Keep;
    }
    match offset.checked_sub(first) {
        Some(0) => Fill::Zero,
        Some(8) => Fill::One(MISSED),
        _ => Fill::Keep,
    }
}

/// Whether a texture of `format` (as [`view_of`] views it) has one 32-bit
/// channel, and whether that channel is a float (cleared by its bits).
fn one_channel(format: DXGI_FORMAT) -> Option<bool> {
    match format {
        DXGI_FORMAT_R32_FLOAT => Some(true),
        DXGI_FORMAT_R32_UINT | DXGI_FORMAT_R32_SINT => Some(false),
        _ => None,
    }
}

/// Whether `fill` writes anything into a texture viewed as `desc` (a
/// pattern into one 32-bit channel, or by [`set_first`] into a 2D texture of
/// one layer).
pub(crate) fn writes(fill: Fill, desc: &D3D12_UNORDERED_ACCESS_VIEW_DESC) -> bool {
    match fill {
        Fill::Zero => true,
        Fill::One(_) => one_channel(desc.Format).is_some() || desc.ViewDimension == D3D12_UAV_DIMENSION_TEXTURE2D,
        Fill::Keep => false,
    }
}

/// Whether a texture of `format` (as [`view_of`] views it) holds integers.
fn integer(format: DXGI_FORMAT) -> bool {
    matches!(
        format,
        DXGI_FORMAT_R32G32B32A32_UINT
            | DXGI_FORMAT_R32G32B32A32_SINT
            | DXGI_FORMAT_R32G32B32_UINT
            | DXGI_FORMAT_R32G32B32_SINT
            | DXGI_FORMAT_R16G16B16A16_UINT
            | DXGI_FORMAT_R16G16B16A16_SINT
            | DXGI_FORMAT_R32G32_UINT
            | DXGI_FORMAT_R32G32_SINT
            | DXGI_FORMAT_R10G10B10A2_UINT
            | DXGI_FORMAT_R8G8B8A8_UINT
            | DXGI_FORMAT_R8G8B8A8_SINT
            | DXGI_FORMAT_R16G16_UINT
            | DXGI_FORMAT_R16G16_SINT
            | DXGI_FORMAT_R32_UINT
            | DXGI_FORMAT_R32_SINT
            | DXGI_FORMAT_R8G8_UINT
            | DXGI_FORMAT_R8G8_SINT
            | DXGI_FORMAT_R16_UINT
            | DXGI_FORMAT_R16_SINT
            | DXGI_FORMAT_R8_UINT
            | DXGI_FORMAT_R8_SINT
    )
}

/// The pass that sets the first channel of every texel of a 2D texture,
/// keeping the others: as integers or as floats, by the view's format.
const SET_FIRST: &str = r#"
#define RS "RootConstants(num32BitConstants=4, b0), DescriptorTable(UAV(u0))"
cbuffer C : register(b0) { uint width; uint height; uint bits; uint unused; };
#ifdef INTEGER
RWTexture2D<uint4> image : register(u0);
#else
RWTexture2D<float4> image : register(u0);
#endif
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height) return;
#ifdef INTEGER
    uint4 v = image[id.xy];
    v.x = bits;
#else
    float4 v = image[id.xy];
    v.x = asfloat(bits);
#endif
    image[id.xy] = v;
}
"#;

struct SetFirst {
    root: ID3D12RootSignature,
    /// Floats, integers.
    pso: [ID3D12PipelineState; 2],
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for SetFirst {}
// SAFETY: as above.
unsafe impl Sync for SetFirst {}

fn set_first_pass() -> Option<&'static SetFirst> {
    use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    use windows::core::s;
    static PASS: OnceLock<Option<SetFirst>> = OnceLock::new();
    PASS.get_or_init(|| {
        let host = crate::host::host()?;
        let compile = |integer: bool| -> Option<Vec<u8>> {
            let source = format!("{}{SET_FIRST}", if integer { "#define INTEGER\n" } else { "" });
            let mut code: Option<ID3DBlob> = None;
            let mut errors: Option<ID3DBlob> = None;
            // SAFETY: the source and names live through the call.
            let made = unsafe {
                D3DCompile(source.as_ptr().cast(), source.len(), s!("set-first"), None, None, s!("main"), s!("cs_5_1"), 0, 0, &mut code, Some(&mut errors))
            };
            let bytes = |b: &ID3DBlob| {
                // SAFETY: the blob's own bytes.
                unsafe { std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()) }.to_vec()
            };
            if made.is_err() {
                let text = errors.as_ref().map(|e| String::from_utf8_lossy(&bytes(e)).into_owned());
                tracing::warn!(?text, "dropped passes: the first-channel pass did not compile");
                return None;
            }
            code.as_ref().map(bytes)
        };
        let (floats, integers) = (compile(false)?, compile(true)?);
        // SAFETY: the root signature is inside the shader; plain creations.
        unsafe {
            let root: ID3D12RootSignature = host.device.CreateRootSignature(0, &floats).ok()?;
            let pso = |code: &[u8]| -> Option<ID3D12PipelineState> {
                let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                };
                host.device.CreateComputePipelineState(&desc).ok()
            };
            let pso = [pso(&floats)?, pso(&integers)?];
            Some(SetFirst { root, pso })
        }
    })
    .as_ref()
}

/// Records our pass that sets the first channel of every texel of the 2D
/// `texture` to `bits`, keeping the others, into `list`: `gpu`, a slot of
/// its bound view heap holding the view `desc` of it. It binds its own
/// compute root signature and pipeline: the caller forgets the list's.
/// Whether it was recorded.
pub(crate) fn set_first(
    list: &ID3D12GraphicsCommandList,
    gpu: D3D12_GPU_DESCRIPTOR_HANDLE,
    texture: &ID3D12Resource,
    desc: &D3D12_UNORDERED_ACCESS_VIEW_DESC,
    bits: u32,
) -> bool {
    let Some(pass) = set_first_pass() else {
        return false;
    };
    // SAFETY: a live texture.
    let d = unsafe { texture.GetDesc() };
    let (width, height) = (d.Width as u32, d.Height);
    let constants = [width, height, bits, 0u32];
    // SAFETY: an open list with the view heap of `gpu` set; our root
    // signature and pipeline.
    unsafe {
        list.SetComputeRootSignature(&pass.root);
        list.SetPipelineState(&pass.pso[usize::from(integer(desc.Format))]);
        list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(1, gpu);
        list.Dispatch(width.div_ceil(8), height.div_ceil(8), 1);
    }
    CLEARED.fetch_add(1, Ordering::Relaxed);
    true
}

static NEXT: AtomicU32 = AtomicU32::new(0);
/// Textures cleared since the last report.
static CLEARED: AtomicU64 = AtomicU64::new(0);

/// Records a clear of `texture` with `fill` into `list` (one [`writes`]
/// allows): `gpu`, a slot of the list's bound view heap holding the view
/// `desc` of it. The texture is in the state the dropped pass would have
/// written it in (the title's barriers put it there).
pub(crate) fn clear(
    list: &ID3D12GraphicsCommandList,
    gpu: D3D12_GPU_DESCRIPTOR_HANDLE,
    texture: &ID3D12Resource,
    desc: &D3D12_UNORDERED_ACCESS_VIEW_DESC,
    fill: Fill,
) {
    let (Some(cpu), Some(host)) = (cpu_heap(), crate::host::host()) else {
        return;
    };
    // (One clear at a time: lists recorded on several threads must not take
    // the same slot of the ring between its view's making and the clear.)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let at = D3D12_CPU_DESCRIPTOR_HANDLE {
        ptr: cpu.start + (NEXT.fetch_add(1, Ordering::Relaxed) % CPU_SLOTS) as usize * cpu.step,
    };
    // SAFETY: a slot of our heap, a live texture the description fits; an
    // open list with the view heap of `gpu` set.
    unsafe {
        host.device.CreateUnorderedAccessView(texture, None::<&ID3D12Resource>, Some(desc), at);
        match (fill, one_channel(desc.Format)) {
            (Fill::One(bits), None) => {
                drop(_one);
                set_first(list, gpu, texture, desc, bits);
                return;
            }
            (Fill::One(bits), Some(true)) => {
                list.ClearUnorderedAccessViewFloat(gpu, at, texture, &[f32::from_bits(bits); 4], &[]);
            }
            (Fill::One(bits), Some(false)) => list.ClearUnorderedAccessViewUint(gpu, at, texture, &[bits; 4], &[]),
            (Fill::Zero, _) => list.ClearUnorderedAccessViewUint(gpu, at, texture, &[0u32; 4], &[]),
            _ => return,
        }
    }
    CLEARED.fetch_add(1, Ordering::Relaxed);
}

/// For the frame report: textures cleared a frame.
pub(crate) fn report(frames: f64) {
    let cleared = CLEARED.swap(0, Ordering::Relaxed);
    if cleared > 0 {
        tracing::info!(
            "dropped passes: {:.1} textures a frame cleared to zero (LARP_DROPPED_CLEAR=0 leaves them)",
            cleared as f64 / frames.max(1.0)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first-channel pass compiles, for floats and integers, with
    /// `D3DCompile` as the run compiles it.
    #[test]
    fn set_first_compiles() {
        use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
        use windows::Win32::Graphics::Direct3D::ID3DBlob;
        use windows::core::s;
        for integer in [false, true] {
            let source = format!("{}{SET_FIRST}", if integer { "#define INTEGER\n" } else { "" });
            let mut code: Option<ID3DBlob> = None;
            let mut errors: Option<ID3DBlob> = None;
            // SAFETY: the source and names live through the call.
            let made = unsafe {
                D3DCompile(source.as_ptr().cast(), source.len(), s!("set-first"), None, None, s!("main"), s!("cs_5_1"), 0, 0, &mut code, Some(&mut errors))
            };
            let text = errors.map(|e| {
                // SAFETY: the blob's own bytes.
                let b = unsafe { std::slice::from_raw_parts(e.GetBufferPointer().cast::<u8>(), e.GetBufferSize()) };
                String::from_utf8_lossy(b).into_owned()
            });
            assert!(made.is_ok(), "{text:?}");
        }
    }

    #[test]
    fn vbuffer_fills() {
        assert_eq!(fill_for("6d7fe7745ab9c6d8", 1, 136), Fill::Zero);
        assert_eq!(fill_for("6d7fe7745ab9c6d8", 1, 144), Fill::One(MISSED));
        assert_eq!(fill_for("6d7fe7745ab9c6d8", 1, 152), Fill::Keep);
        assert_eq!(fill_for("6d7fe7745ab9c6d8", 1, 160), Fill::Keep);
        assert_eq!(fill_for("0fa0a1fcb90a8d21", 1, 136), Fill::One(MISSED));
        assert_eq!(fill_for("ffffffffffffffff", 1, 136), Fill::Zero);
    }
}
