//! An ambient fill on a host without ray tracing: the light the title's
//! global illumination would have bounced into what the sun does not reach,
//! estimated from the surfaces in view, times each pixel's colour.
//!
//! The title's indirect light comes from rays (its screen probes, primary
//! probes and irradiance cache trace them through its structures). On a
//! host without ray queries nothing builds a structure and every walk is a
//! walk of an empty one (`larp_shader` `empty_walks`): every ray misses, the
//! irradiance cache stays black and the final gather nearly so, and a room
//! is lit by its direct light alone. In the prologue's interview room on an
//! RX 5700 XT everything the sun from the window did not reach was black
//! (a coat rack, the clothes on it, the frames and the painting, all drawn:
//! the G-buffer's colour has them).
//!
//! So after the pass that writes the lit scene's colour
//! (`CS_ApplyCombinedDeferred`, [`COMBINE`]), a pass of ours adds to each
//! pixel its colour from the G-buffer (squared, near enough to linear for a
//! fill) times the fill times its ambient occlusion, into the
//! shadows only (a pixel already as bright as the fill gets less of it, one
//! twice as bright none: a constant added everywhere made the whole room a
//! flat grey-green, the sun's patch through the window included). The
//! occlusion is the title's own, made without rays: its screen-space bent
//! cones (`CS_ScreenSpaceBentConesCheckerboard`, written before the combine),
//! whose bent normal is shorter where less of the hemisphere is open
//! (crevices, corners, behind things: in the interview room 0.9 on open
//! walls and down to a few hundredths in the creases), raised to
//! [`ao_power`] for contrast. The colour is the texture the final gather
//! reads ([`GATHER`]: the only one of its format there), the bent cones the
//! one their pass writes ([`BENT_CONES`]); all are known by the views those
//! programs bind ([`seen`]) and held
//! weakly (a frame reset makes them anew, and the old ones must go with their
//! pool, `crate::poolheap`). Root signature, pipeline and views are ours; the
//! title's next draw or dispatch sets its own again
//! (`crate::draw::State::after_foreign`).
//!
//! The fill is a share ([`fill`]) of the mean light of the surfaces in view,
//! which a first dispatch of ours works out ([`AVERAGE`]) with their mean
//! colour: the light a room bounces follows the light that comes into it,
//! and a white room bounces it again and again, so the share is divided by
//! 1 - the mean colour (at most 0.8: five times). It was a constant once, in
//! the scene's own units, and the title's auto exposure, which does not see
//! it, opened over it in rooms the sun lights through a window: any fill
//! blew such a room out white, none left it dark but for the sun's patch
//! (play49, RX 5700 XT).
//!
//! A sunlit surface with a valid G-buffer colour can dominate that mean.
//! The same samples also give us a logarithmic mean. Where the arithmetic
//! mean exceeds twice that estimate, roll it off towards three times the
//! estimate. Only the bounced light is metered this way. No history is
//! carried across rooms, camera cuts or resolution changes.
//!
//! A share of the light in view alone left a room without light wherever
//! the camera held no lit surface (the user's house, RX 5700 XT, 1.0.3): the
//! title's exposure then opened as far as it goes, 6 EV there, over nothing
//! but the haze, which filled the picture blue. So the exposure's upper
//! bound is held down on such a host (`crate::exposure`, 3 EV), and the fill
//! has a floor ([`floor`], `LARP_AMBIENT_FLOOR`) given as what it shows on
//! the screen with the exposure that far open: the floor over 2 ^ that
//! bound, in the scene's units. The exposure cannot open over it (which is
//! what blew the constant fill out), and in a scene lit enough for the
//! exposure to close the floor fades to nothing: the street has none of it.
//! (Dividing by the float the title keeps its exposure in, or by a mean of
//! the scene, were tried the same day: the first blew the street out white,
//! the second left a corridor dark with a sunlit door in view.)
//!
//! `LARP_AMBIENT_FILL=<value>` sets the share (0: off); by default it is on
//! where the walks are empty, at [`DEFAULT_FILL`] (chosen by eye in the
//! interview room, against the console's picture). With
//! `LARP_AMBIENT_FILL_SWEEP=1` the fill steps through [`SWEEP`] every few
//! seconds, shown in the window's title, for finding one by eye.
//! `LARP_AMBIENT_AO=<power>` sets the occlusion's power (0: no occlusion).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, Weak};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::host::HostList;
use crate::resource::HostTexture;

/// `CS_ApplyCombinedDeferred_1e5750b4`: writes the lit scene's colour (its
/// unordered view of a 16-bit float RGBA texture).
const COMBINE: &str = "577248728544d74b";
/// `CS_FinalGather_1_1_1_0_a1d0fa7d`: reads the G-buffer's colour (its one
/// view of an RGBA8 typeless texture; the RGBA8 unorm ones it reads are
/// normals and material values: added, they tinted faces blue) and the
/// screen-space bent cones (its one view of an R10G10B10A2 texture).
const GATHER: &str = "940c2635dc1312f4";
/// `CS_ScreenSpaceBentConesCheckerboard_d66945e6`: writes the bent cones
/// (its unordered view of an R10G10B10A2 texture). Known where written: the
/// final gather's view of them is one the list resolved already, which the
/// layer does not resolve again.
const BENT_CONES: &str = "117143a278e9a631";
/// `CS_RayMiss_de6b91a6`: writes the colour of the opaque reflections (its
/// unordered view of an R11G11B10 texture), which the spatial filter reads.
const RAY_MISS: &str = "06bb6e728c7c99bf";
/// `CS_SpatialFilter_be0b86ce`: the last reader of that colour in a frame.
/// Behind it the colour is cleared on a host without ray queries
/// ([`reflections_cleared`]): with the hit shading left out
/// (`crate::pipeline::make` `rt_resolve_left_out`) what no pass writes in a
/// frame would otherwise keep what an earlier one left.
const SPATIAL_FILTER: &str = "ff6fdf23ce0b9048";

/// What the misses' reflection keeps on a host without ray queries
/// ([`miss_scale`]): every reflected ray misses there, and a miss reflects
/// the sky, so eyes and glass in a room's shadow shone with the sky where on
/// the console they reflect the room. Behind `CS_RayMiss` (and ahead of the
/// screen-space pass, which writes its own hits at full strength) the colour
/// is scaled by this.
const DEFAULT_MISS_SCALE: f32 = 0.25;
/// The scales a sweep of it steps through (`LARP_RT_MISS_SWEEP=1`).
const MISS_SWEEP: [f32; 4] = [0.0, 0.25, 0.5, 1.0];

/// The fill's share of the surfaces' mean light where nothing asks for
/// another: 0.15 was right in a kitchen and a bathroom with the opaque
/// screen-space reflections on (play51); with them left out (they held the
/// title's exposure down) the user picked 0.1 (play63)
/// (`LARP_AMBIENT_FILL_SWEEP` to pick one by eye).
const DEFAULT_FILL: f32 = 0.1;
/// A little more light in deep shade when bright outliers no longer light
/// the whole room. An explicit floor (including zero) wins in either mode.
const DEFAULT_FLOOR: f32 = 0.15;
const LEGACY_FLOOR: f32 = 0.1;
/// The floors a sweep steps through (`LARP_AMBIENT_FLOOR_SWEEP=1`).
const FLOOR_SWEEP: [f32; 5] = [0.0, 0.05, 0.1, 0.2, 0.4];
/// The occlusion's power where `LARP_AMBIENT_AO` asks for no other.
const DEFAULT_AO_POWER: f32 = 2.0;
/// The fills a sweep steps through, one every [`SWEEP_SECONDS`].
const SWEEP: [f32; 5] = [0.0, 0.1, 0.15, 0.2, 0.3];
const SWEEP_SECONDS: u64 = 4;

/// 8 by 8 pixels to a group.
const BLOCK: u32 = 8;
/// Three SRVs and one UAV per slot, also for the mask and clear passes.
const STRIDE: u32 = 4;
const VIEWS: u32 = 33 * STRIDE;

/// The stencil bits the title marks a pixel inside a room with, where
/// `LARP_RT_INTERIOR_BITS` names no others: bit 3 (Old Wolf v0.3.3,
/// bymsec/victory-rx580 6f69333, reads it so; the lighting takes the bit
/// from the stencil plane, `crate::descriptor::host`).
const DEFAULT_INTERIOR_BITS: u32 = 0x08;
/// Bytes of the interior mask ([`make_mask`]): a byte a cell of 2 x 2
/// stencil texels, so a stencil of up to 4096 x 4096.
const MASK_BYTES: u64 = 2048 * 2048;

thread_local! {
    /// The program of the stage whose views are being bound now (`crate::draw`).
    static CURRENT: std::cell::Cell<u8> = const { std::cell::Cell::new(NONE) };
    /// Whether the program whose views are being bound reads the stencil
    /// plane of [`STENCIL`]'s texture ([`stencil_read`]); taken by the
    /// dispatch that follows ([`dispatched`]), cleared as the next program's
    /// views are bound.
    static READS_STENCIL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
const NONE: u8 = 0;
const IS_COMBINE: u8 = 1;
const IS_GATHER: u8 = 2;
const IS_BENT_CONES: u8 = 3;
const IS_RAY_MISS: u8 = 4;
const IS_PROBES: u8 = 5;

/// The screen probes' temporal resolves (`CS_ScreenProbes_TemporalResolve`,
/// its `_ReflectiveCaustics` and `_CB` forms, of both its source versions):
/// with empty walks every probe ray misses and brings the sky's light, also
/// the rough specular light rough floors indoors show (Old Wolf v0.3.3).
const PROBES: [&str; 6] = [
    "2fc5d11ece80c884",
    "34fb51b8a0312e82",
    "5053352ac4370ca1",
    "2bed88a03a2f5558",
    "cf76630573822d04",
    "3b4f6eb5edb79848",
];

/// The images the probes' resolves write as unordered access, in the order
/// first seen ([`seen`]), each with its format: what [`probe_sweeping`]
/// clears one at a time. At most [`PROBE_OUTS_MOST`].
static PROBE_OUTS: Mutex<Vec<(Weak<HostTexture>, DXGI_FORMAT)>> = Mutex::new(Vec::new());
const PROBE_OUTS_MOST: usize = 8;

/// `LARP_RT_PROBE_SWEEP=1`: behind the screen probes' resolve, its images
/// cleared one at a time, four seconds each (none first), shown in the
/// window's title: for finding the one that holds the light rough floors
/// indoors shine with. An image of the frame before that is read again
/// (its history) only dips while cleared.
fn probe_sweeping() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_RT_PROBE_SWEEP").is_ok_and(|v| v.trim() == "1"))
}

/// The probes' image the sweep clears now (none: `None`).
fn probe_step() -> Option<usize> {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    let n = PROBE_OUTS.lock().unwrap_or_else(|e| e.into_inner()).len().max(1);
    let step = (START.get_or_init(std::time::Instant::now).elapsed().as_secs() / SWEEP_SECONDS) as usize % (n + 1);
    step.checked_sub(1)
}

/// The textures the pass works on: the scene's colour and the G-buffer's.
static SCENE: Mutex<Option<Weak<HostTexture>>> = Mutex::new(None);
static ALBEDO: Mutex<Option<Weak<HostTexture>>> = Mutex::new(None);
static BENT: Mutex<Option<Weak<HostTexture>>> = Mutex::new(None);
static DEPTH: Mutex<Option<Weak<HostTexture>>> = Mutex::new(None);
static REFLECTIONS: Mutex<Option<Weak<HostTexture>>> = Mutex::new(None);
/// The scene's depth-stencil texture, the largest whose stencil plane a
/// program reads, and the format the title viewed that plane in
/// (`X32_TYPELESS_G8X24_UINT` or `X24_TYPELESS_G8_UINT`).
static STENCIL: Mutex<Option<(Weak<HostTexture>, DXGI_FORMAT)>> = Mutex::new(None);
/// The frame the interior mask was last made in, plus one (0: never).
static MASKED: AtomicU64 = AtomicU64::new(0);
/// The size of the stencil the mask was made of, width and height in the
/// low and high halves (0: no mask made yet).
static MASK_SIZE: AtomicU64 = AtomicU64::new(0);
/// Misses' scalings recorded without a mask (for the line that says so).
static UNMASKED: AtomicU64 = AtomicU64::new(0);
/// Passes recorded since the start.
static PASSES: AtomicU64 = AtomicU64::new(0);
static GIVEN_UP: OnceLock<String> = OnceLock::new();

fn give_up(why: String) {
    if GIVEN_UP.set(why.clone()).is_ok() {
        tracing::warn!("ambient fill: given up for the run: {why}");
    }
}

/// Whether the fill is asked for at all (`LARP_AMBIENT_FILL`, the sweep, or
/// the default on a host whose walks are empty).
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| sweeping() || asked().map_or(DEFAULT_FILL > 0.0 && !larp_shader::emit::host_ray_queries(), |f| f > 0.0))
}

fn asked() -> Option<f32> {
    static ASKED: OnceLock<Option<f32>> = OnceLock::new();
    *ASKED.get_or_init(|| std::env::var("LARP_AMBIENT_FILL").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|f| f.is_finite()))
}

fn sweeping() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_AMBIENT_FILL_SWEEP").is_ok_and(|v| v.trim() == "1"))
}

/// The fill now.
pub(crate) fn fill() -> f32 {
    if sweeping() {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        let step = START.get_or_init(std::time::Instant::now).elapsed().as_secs() / SWEEP_SECONDS;
        return SWEEP[(step as usize) % SWEEP.len()];
    }
    asked().unwrap_or(DEFAULT_FILL)
}

fn floor_sweeping() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_AMBIENT_FLOOR_SWEEP").is_ok_and(|v| v.trim() == "1"))
}

/// `LARP_AMBIENT_ADAPTIVE=0` restores the arithmetic mean and the old floor.
fn adaptive() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("LARP_AMBIENT_ADAPTIVE").is_ok_and(|v| v.trim() == "0"))
}

pub(crate) fn uses_default_fill() -> bool {
    adaptive() && !sweeping() && !floor_sweeping() && asked().is_none()
        && std::env::var_os("LARP_AMBIENT_AO").is_none()
        && std::env::var_os("LARP_AMBIENT_FLOOR").is_none()
}

/// The fill's floor now, as shown on the screen (`LARP_AMBIENT_FLOOR`, the
/// sweep, or [`DEFAULT_FLOOR`]; 0: none).
fn floor() -> f32 {
    if floor_sweeping() {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        let step = START.get_or_init(std::time::Instant::now).elapsed().as_secs() / SWEEP_SECONDS;
        return FLOOR_SWEEP[(step as usize) % FLOOR_SWEEP.len()];
    }
    static ASKED: OnceLock<f32> = OnceLock::new();
    *ASKED.get_or_init(|| {
        std::env::var("LARP_AMBIENT_FLOOR")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|f| f.is_finite() && *f >= 0.0)
            .unwrap_or(if adaptive() { DEFAULT_FLOOR } else { LEGACY_FLOOR })
    })
}

/// The floor in the scene's units: `floor` over 2 ^ `upper`, the upper bound
/// of the title's exposure (log2), held to 0 .. 6 EV (a bound read wrong
/// must not make a floor of light).
fn floor_at_ceiling(floor: f32, upper: f32) -> f32 {
    floor * (-upper.clamp(0.0, 6.0)).exp2()
}

/// The last two root constants of AVERAGE. Keep the logarithmic reference
/// independent of the floor, including during a sweep through zero.
fn meter_levels(floor: f32, upper: f32, adaptive: bool) -> (f32, f32) {
    let unit = floor_at_ceiling(1.0, upper);
    (floor * unit, if adaptive { unit } else { 0.0 })
}

/// Keep the normal scene floor while the cap is above the room's measured
/// exposure. Below it, compensate each further EV with twice the fill,
/// up to the daylight cap. Retain the meter's log reference.
fn daylight_levels(upper: f32) -> (f32, f32) {
    let normal = floor_at_ceiling(DEFAULT_FLOOR, 3.0);
    let ev = upper.clamp(crate::exposure::DAYLIGHT_CAP, 3.0);
    let low = normal.max(0.44 * (crate::exposure::DAYLIGHT_CAP - ev).exp2());
    let power = DEFAULT_AO_POWER - 0.25 * (low - normal) / (0.44 - normal);
    (low, power)
}

/// Fade in local lighting only as the daylight preset takes over the fill.
fn local_weight(upper: f32, strength: f32) -> f32 {
    let t = ((-upper - 2.5) / (-crate::exposure::DAYLIGHT_CAP - 2.5)).clamp(0.0, 1.0);
    strength * t * t * (3.0 - 2.0 * t)
}

pub(crate) fn daylight_weight() -> f32 {
    if crate::exposure::daylight() {
        local_weight(crate::exposure::upper(), local_strength())
    } else {
        0.0
    }
}

/// The optional room fallback only raises reflected light on nearby surfaces.
/// It never changes the title's exposure. Keep explicit tuning and the
/// starting house's calibrated daylight path in control.
fn rooms() -> f32 {
    static MODE: OnceLock<f32> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = match std::env::var("LARP_AMBIENT_ROOMS").as_deref().map(str::trim) {
            Ok("1") => 1.0,
            Ok("show") => -1.0,
            _ => return 0.0,
        };
        if !crate::exposure::daylight() {
            tracing::warn!("ambient rooms: requires the daylight preset and default exposure and ambient settings");
            return 0.0;
        }
        mode
    })
}

fn room_weight(mode: f32, upper: f32) -> f32 {
    if !upper.is_finite() {
        return 0.0;
    }
    // The daylight floor and local lighting take over near -2.5 EV.
    let t = ((upper + 2.5) / 2.5).clamp(0.0, 1.0);
    mode * t * t * (3.0 - 2.0 * t)
}

fn usable_depth(d: &D3D12_RESOURCE_DESC, width: u64, height: u32) -> bool {
    d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && d.Format == DXGI_FORMAT_R32G8X24_TYPELESS
        && d.DepthOrArraySize == 1 && d.SampleDesc.Count == 1
        && d.Width == width && d.Height == height
        && d.Flags.0 & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE.0 == 0
}

fn local_strength() -> f32 {
    static VALUE: OnceLock<f32> = OnceLock::new();
    *VALUE.get_or_init(|| {
        std::env::var("LARP_AMBIENT_LOCAL")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| (0.0..=1.0).contains(v))
            .unwrap_or(1.0)
    })
}

fn contact_strength() -> f32 {
    static VALUE: OnceLock<f32> = OnceLock::new();
    *VALUE.get_or_init(|| {
        std::env::var("LARP_AMBIENT_CONTACT")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| (0.0..=1.0).contains(v))
            .unwrap_or(0.55)
    })
}

fn glow_strength() -> f32 {
    static VALUE: OnceLock<f32> = OnceLock::new();
    *VALUE.get_or_init(|| {
        std::env::var("LARP_AMBIENT_GLOW")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| (0.0..=2.0).contains(v))
            .unwrap_or(1.0)
    })
}

fn reflection_strength() -> f32 {
    static VALUE: OnceLock<f32> = OnceLock::new();
    *VALUE.get_or_init(|| {
        // Never layer two opaque reflection paths on the same surface.
        if std::env::var("LARP_SSR").is_ok_and(|v| v.trim() == "1") {
            return 0.0;
        }
        std::env::var("LARP_AMBIENT_REFLECTION")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| (0.0..=1.0).contains(v))
            .unwrap_or(0.65)
    })
}

/// The power the occlusion is raised to (`LARP_AMBIENT_AO`; 0: none).
fn ao_power() -> f32 {
    static POWER: OnceLock<f32> = OnceLock::new();
    *POWER.get_or_init(|| {
        std::env::var("LARP_AMBIENT_AO")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|p| p.is_finite() && *p >= 0.0)
            .unwrap_or(DEFAULT_AO_POWER)
    })
}

fn miss_sweeping() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_RT_MISS_SWEEP").is_ok_and(|v| v.trim() == "1"))
}

/// The scale of the misses' reflection now (`LARP_RT_MISS_SCALE`, the sweep,
/// or [`DEFAULT_MISS_SCALE`]).
fn miss_scale() -> f32 {
    if miss_sweeping() {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        let step = START.get_or_init(std::time::Instant::now).elapsed().as_secs() / SWEEP_SECONDS;
        return MISS_SWEEP[(step as usize) % MISS_SWEEP.len()];
    }
    static ASKED: OnceLock<f32> = OnceLock::new();
    *ASKED.get_or_init(|| {
        std::env::var("LARP_RT_MISS_SCALE")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|f| f.is_finite() && *f >= 0.0)
            .unwrap_or(DEFAULT_MISS_SCALE)
    })
}

/// Whether the misses' scaling also turns what is not a number black
/// (`LARP_RT_FINITE`, on unless `0`): a texel of the reflections' colour
/// holding an infinity or a NaN is written as zero instead of scaled. A NaN
/// times the scale stays a NaN, and the spatial filter behind it and the
/// temporal resolve after it would carry it on into blocks that stay. Old
/// Wolf v0.3.3 (bymsec/victory-rx580 6f69333, 7def546) guards the lighting
/// images it writes so. Finite texels are scaled as before.
fn finite_only() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("LARP_RT_FINITE").is_ok_and(|v| v.trim() == "0"))
}

/// Whether the misses' reflection is scaled inside rooms only
/// (`LARP_RT_MISS_INTERIOR=1`, or `show`, where the reflections are cleared
/// at all, [`reflections_cleared`]). The title marks a pixel inside a room
/// in its stencil ([`interior_bits`], as Old Wolf reads it); [`make_mask`]
/// keeps that as a mask, and the scaling behind `CS_RayMiss` blends from the
/// scale inside to none outside. Outside, a reflected ray that misses
/// reflects the sky on the console too (wet roads, car paint, windows);
/// inside, it shone where the console reflects the room (eyes, floors).
///
/// Off unless asked for: in the second game test (play26, the prologue's
/// interview room) the mask was made of the scene's stencil, and still the
/// eyes shone and the glasses showed a beach, so bit 3 is not set on the
/// faces there (or is not "inside"). Off, and until a mask is made, the
/// misses are scaled everywhere, as before.
fn interior_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| reflections_cleared() && interior_asked() != Interior::Off)
}

/// What `LARP_RT_MISS_INTERIOR` asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Interior {
    Off,
    On,
    /// On, and the mask shown over the scene ([`show_mask`]).
    Show,
}

fn interior_asked() -> Interior {
    static ASKED: OnceLock<Interior> = OnceLock::new();
    *ASKED.get_or_init(|| match std::env::var("LARP_RT_MISS_INTERIOR").as_deref().map(str::trim) {
        Ok("1") => Interior::On,
        Ok("show") => Interior::Show,
        _ => Interior::Off,
    })
}

/// The stencil bits that mark a pixel inside a room (`LARP_RT_INTERIOR_BITS`,
/// decimal or `0x` hex, else [`DEFAULT_INTERIOR_BITS`]).
fn interior_bits() -> u32 {
    static BITS: OnceLock<u32> = OnceLock::new();
    *BITS.get_or_init(|| {
        std::env::var("LARP_RT_INTERIOR_BITS")
            .ok()
            .and_then(|v| {
                let v = v.trim();
                match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => v.parse::<u32>().ok(),
                }
            })
            .filter(|b| (1..=255).contains(b))
            .unwrap_or(DEFAULT_INTERIOR_BITS)
    })
}

/// The format a view of the stencil plane takes for a depth-stencil
/// texture of `texture`'s format, if the title's view of it is `view`
/// (both as the host has them, `crate::resource::pc_format`): 32-bit depth
/// and its stencil, or 24-bit.
fn stencil_view(texture: DXGI_FORMAT, view: u32) -> Option<DXGI_FORMAT> {
    match (texture, view) {
        (DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT, 22) => Some(DXGI_FORMAT_X32_TYPELESS_G8X24_UINT),
        (DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_D24_UNORM_S8_UINT, 47) => Some(DXGI_FORMAT_X24_TYPELESS_G8_UINT),
        _ => None,
    }
}

/// Whether a stencil of `width` x `height` is the screen's for reflections
/// traced at `reflections` (width, height): at least as large and of the
/// same shape within 2 % (the reflections are traced at the render size or
/// a fraction of it: 560 x 312 for a scene of 1120 x 624). The title reads
/// stencil planes of other textures too: a 1024 x 1024 one in the menus,
/// which a choice by size alone took for the screen's (play25).
fn screen_shaped(width: u32, height: u32, reflections: (u32, u32)) -> bool {
    let (rw, rh) = reflections;
    if rw == 0 || rh == 0 || width < rw || height < rh {
        return false;
    }
    let a = u64::from(width) * u64::from(rh);
    let b = u64::from(height) * u64::from(rw);
    a.abs_diff(b) * 50 <= a.max(b)
}

/// The size of the reflections' colour now (`CS_RayMiss`'s image), if known.
fn reflections_size() -> Option<(u32, u32)> {
    let target = REFLECTIONS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Weak::upgrade)?;
    // SAFETY: a live resource.
    let d = unsafe { target.texture.GetDesc() };
    Some((d.Width as u32, d.Height))
}

/// A shader view of `copy` in the title's format `format` is bound
/// (`crate::draw` `readable`). A view of the stencil plane of a
/// depth-stencil texture of the screen's shape ([`screen_shaped`]) makes the
/// texture [`STENCIL`] if none is kept (or the one kept is gone or no
/// longer of that shape), and marks the program as one that reads it: the
/// title has the plane readable for it, so the mask is made behind its
/// dispatch ([`dispatched`]). Each texture of another size or format whose
/// plane is read is said once (up to 16), with whether it is taken.
pub(crate) fn stencil_read(copy: &std::sync::Arc<HostTexture>, format: u32) {
    let format = crate::resource::pc_format(format);
    if !matches!(format, 22 | 47) || !interior_on() || GIVEN_UP.get().is_some() {
        return;
    }
    // SAFETY: a live resource.
    let d = unsafe { copy.texture.GetDesc() };
    let Some(view) = stencil_view(d.Format, format) else { return };
    if d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || d.DepthOrArraySize != 1 {
        return;
    }
    // Until the reflections are known, no stencil is the screen's.
    let Some(reflections) = reflections_size() else { return };
    let (width, height) = (d.Width as u32, d.Height);
    let fits = screen_shaped(width, height, reflections);
    {
        static SAID: Mutex<Vec<(u32, u32, i32, bool)>> = Mutex::new(Vec::new());
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let key = (width, height, d.Format.0, fits);
        if said.len() < 16 && !said.contains(&key) {
            said.push(key);
            tracing::info!(
                size = format_args!("{width}x{height}"),
                format = d.Format.0,
                view = view.0,
                reflections = format_args!("{}x{}", reflections.0, reflections.1),
                screen_shaped = fits,
                "interior mask: a program reads a stencil plane (LARP_RT_MISS_INTERIOR)"
            );
        }
    }
    if !fits {
        return;
    }
    let mut kept = STENCIL.lock().unwrap_or_else(|e| e.into_inner());
    let alive = kept.as_ref().and_then(|(k, _)| k.upgrade());
    let take = match &alive {
        Some(k) if std::sync::Arc::ptr_eq(k, copy) => false,
        Some(k) => {
            // SAFETY: a live resource.
            let kd = unsafe { k.texture.GetDesc() };
            !screen_shaped(kd.Width as u32, kd.Height, reflections)
        }
        None => true,
    };
    if take {
        *kept = Some((std::sync::Arc::downgrade(copy), view));
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 8 {
            tracing::info!(
                size = format_args!("{}x{}", d.Width, d.Height),
                format = d.Format.0,
                view = view.0,
                bits = interior_bits(),
                "interior mask: the stencil plane it is made from found (LARP_RT_MISS_INTERIOR)"
            );
        }
    }
    if take || alive.is_some_and(|k| std::sync::Arc::ptr_eq(&k, copy)) {
        READS_STENCIL.set(true);
    }
}

/// Whether an image in `format` can be cleared by the scaling pass (a typed
/// unordered view it stores four floats through).
fn clearable(format: DXGI_FORMAT) -> bool {
    whole_number(format)
        || matches!(
        format,
        DXGI_FORMAT_R16G16B16A16_FLOAT
            | DXGI_FORMAT_R8G8_UNORM
            | DXGI_FORMAT_R11G11B10_FLOAT
            | DXGI_FORMAT_R32G32B32A32_FLOAT
            | DXGI_FORMAT_R16G16_FLOAT
            | DXGI_FORMAT_R32_FLOAT
            | DXGI_FORMAT_R16_FLOAT
            | DXGI_FORMAT_R8G8B8A8_UNORM
            | DXGI_FORMAT_R10G10B10A2_UNORM
    )
}

/// Whether `format` is one of whole numbers the scaling pass clears
/// ([`CLEAR_UINT`]): light packed as R9G9B9E5 into R32_UINT, counters.
fn whole_number(format: DXGI_FORMAT) -> bool {
    matches!(format, DXGI_FORMAT_R32_UINT | DXGI_FORMAT_R16_UINT | DXGI_FORMAT_R8_UINT)
}

/// For the window's title: the fill and the misses' scale while sweeping.
pub(crate) fn title() -> String {
    let mut t = String::new();
    if sweeping() {
        t += &format!(" | ambient {}", fill());
    }
    if floor_sweeping() {
        t += &format!(" | piso {}", floor());
    }
    if miss_sweeping() {
        t += &format!(" | reflexo {}", miss_scale());
    }
    if probe_sweeping() {
        t += &match probe_step() {
            Some(k) => format!(" | sondas: imagem {} zerada", k + 1),
            None => " | sondas: nenhuma zerada".to_owned(),
        };
    }
    t
}

/// The stage of program `hash` has its views bound now (`crate::draw`);
/// `None` when that is over.
pub(crate) fn binding(hash: Option<&str>) {
    if !on() && !reflections_cleared() && !probe_sweeping() {
        return;
    }
    if hash.is_some() {
        READS_STENCIL.set(false);
    }
    let now = match hash {
        Some(COMBINE) if on() => IS_COMBINE,
        Some(GATHER) if on() => IS_GATHER,
        Some(BENT_CONES) if on() => IS_BENT_CONES,
        Some(RAY_MISS) if reflections_cleared() => IS_RAY_MISS,
        Some(h) if probe_sweeping() && PROBES.contains(&h) => IS_PROBES,
        _ => NONE,
    };
    CURRENT.set(now);
}

/// An image the probes' resolve writes ([`PROBE_OUTS`]), kept if new and said.
fn probe_out(copy: &std::sync::Arc<HostTexture>) {
    let mut outs = PROBE_OUTS.lock().unwrap_or_else(|e| e.into_inner());
    outs.retain(|(w, _)| w.strong_count() > 0);
    if outs.iter().any(|(w, _)| w.upgrade().is_some_and(|k| std::sync::Arc::ptr_eq(&k, copy))) || outs.len() >= PROBE_OUTS_MOST {
        return;
    }
    // SAFETY: a live resource.
    let d = unsafe { copy.texture.GetDesc() };
    outs.push((std::sync::Arc::downgrade(copy), d.Format));
    tracing::info!(
        image = outs.len(),
        size = format_args!("{}x{}", d.Width, d.Height),
        format = d.Format.0,
        levels = d.MipLevels,
        layers = d.DepthOrArraySize,
        "screen probes: an image their resolve writes (LARP_RT_PROBE_SWEEP)"
    );
}

/// A view of `copy` is bound (`crate::draw` `readable`): `unordered`, an
/// unordered access view. Kept if it is one the pass works on.
pub(crate) fn seen(copy: &std::sync::Arc<HostTexture>, unordered: bool) {
    let now = CURRENT.get();
    if now == NONE {
        return;
    }
    if now == IS_PROBES {
        if unordered {
            probe_out(copy);
        }
        return;
    }
    // SAFETY: a live resource.
    let format = unsafe { copy.texture.GetDesc() }.Format;
    let slot = match (now, unordered, format) {
        (IS_COMBINE, true, DXGI_FORMAT_R16G16B16A16_FLOAT) => &SCENE,
        (IS_GATHER, false, DXGI_FORMAT_R8G8B8A8_TYPELESS) => &ALBEDO,
        // The full-resolution depth-stencil shared by both lighting passes.
        // Gather also reads a separate D24 surface. Do not take that one.
        (IS_COMBINE | IS_GATHER, false, DXGI_FORMAT_R32G8X24_TYPELESS) => &DEPTH,
        (IS_BENT_CONES, true, DXGI_FORMAT_R10G10B10A2_TYPELESS | DXGI_FORMAT_R10G10B10A2_UNORM) => &BENT,
        (IS_RAY_MISS, true, DXGI_FORMAT_R11G11B10_FLOAT) => &REFLECTIONS,
        _ => return,
    };
    let mut kept = slot.lock().unwrap_or_else(|e| e.into_inner());
    if kept.as_ref().and_then(Weak::upgrade).is_some_and(|k| std::sync::Arc::ptr_eq(&k, copy)) {
        return;
    }
    *kept = Some(std::sync::Arc::downgrade(copy));
    drop(kept);
    // Said once a texture: the title swaps two or three reflection textures every frame, which
    // made some 30 lines a second of the log.
    static SAID: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let raw = copy.texture.as_raw() as usize;
        if said.contains(&raw) || said.len() >= 64 {
            return;
        }
        said.push(raw);
    }
    // SAFETY: a live resource.
    let d = unsafe { copy.texture.GetDesc() };
    tracing::info!(
        what = if std::ptr::eq(slot, &DEPTH) {
            "the scene's depth"
        } else if now == IS_BENT_CONES {
            "the bent cones"
        } else if now == IS_RAY_MISS {
            "the reflections' colour"
        } else if unordered {
            "the scene's colour"
        } else {
            "the G-buffer's colour"
        },
        size = format_args!("{}x{}", d.Width, d.Height),
        format = d.Format.0,
        texture = ?copy.texture.as_raw(),
        "ambient fill: a texture of its pass found"
    );
}

/// A dispatch of program `hash` was recorded into `list` (`crate::draw`):
/// behind the first in a frame that reads the scene's stencil plane, the
/// interior mask; behind the one that writes the scene's colour, the fill.
pub(crate) fn dispatched(list: &HostList, state: &mut crate::draw::State, hash: &str) {
    if READS_STENCIL.replace(false) && GIVEN_UP.get().is_none() {
        make_mask(list, state);
    }
    if probe_sweeping() && PROBES.contains(&hash) && GIVEN_UP.get().is_none() {
        if let Some(k) = probe_step() {
            let out = PROBE_OUTS.lock().unwrap_or_else(|e| e.into_inner()).get(k).cloned();
            if let Some((weak, format)) = out
                && let Some(target) = weak.upgrade()
                && clearable(format)
            {
                scale_pass(list, state, &target, format, 0.0, false);
            }
        }
        return;
    }
    if hash == SPATIAL_FILTER && reflections_cleared() && GIVEN_UP.get().is_none() {
        scale_reflections(list, state, 0.0);
        return;
    }
    if hash == RAY_MISS && reflections_cleared() && GIVEN_UP.get().is_none() {
        let scale = miss_scale();
        if scale < 1.0 {
            scale_reflections(list, state, scale);
        }
        return;
    }
    if hash == COMBINE && interior_asked() == Interior::Show && interior_on() && GIVEN_UP.get().is_none() {
        show_mask(list, state);
    }
    if hash != COMBINE || !on() || GIVEN_UP.get().is_some() {
        return;
    }
    let fill = fill();
    if fill <= 0.0 {
        return;
    }
    let upgrade = |m: &Mutex<Option<Weak<HostTexture>>>| m.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Weak::upgrade);
    let (Some(scene), Some(albedo)) = (upgrade(&SCENE), upgrade(&ALBEDO)) else { return };
    // SAFETY: live resources.
    let (sd, ad) = unsafe { (scene.texture.GetDesc(), albedo.texture.GetDesc()) };
    if (sd.Width, sd.Height) != (ad.Width, ad.Height) {
        return;
    }
    // The occlusion where its texture is there at the same size; else none
    // (the colour stands in its view, read with a power of 0).
    let bent = upgrade(&BENT).filter(|b| {
        // SAFETY: a live resource.
        let bd = unsafe { b.texture.GetDesc() };
        (bd.Width, bd.Height) == (sd.Width, sd.Height)
    });
    let upper = crate::exposure::upper();
    let floor = floor();
    let (mut ceiling, reference) = meter_levels(floor, upper, adaptive());
    let mut power = ao_power();
    let mut local = 0.0;
    if crate::exposure::daylight() && upper < 3.0 {
        (ceiling, power) = daylight_levels(upper);
        local = local_weight(upper, local_strength());
    }
    if bent.is_none() {
        power = 0.0;
    }
    let Some(host) = crate::host::host() else { return };
    let Some(pass) = pass(&host.device) else { return };
    let (width, height) = (sd.Width as u32, sd.Height);
    let mut room = room_weight(rooms(), upper);
    let depth = if room != 0.0 || (local > 0.0 && contact_strength() > 0.0) {
        upgrade(&DEPTH).filter(|tex| {
            // SAFETY: the upgraded texture is held through command recording.
            let d = unsafe { tex.texture.GetDesc() };
            usable_depth(&d, sd.Width, sd.Height)
        })
    } else {
        None
    };
    if room != 0.0 {
        if depth.is_some() {
            static FIRST_ROOM: std::sync::Once = std::sync::Once::new();
            FIRST_ROOM.call_once(|| tracing::info!(width, height, show = room < 0.0,
                "ambient rooms: GPU metering enabled, per-pixel weight varies (LARP_AMBIENT_ROOMS)"));
        } else {
            static NO_DEPTH: std::sync::Once = std::sync::Once::new();
            NO_DEPTH.call_once(|| tracing::info!("ambient rooms: no matching depth, skipping room fill for this pass"));
            room = 0.0;
        }
    }
    let slot = (PASSES.fetch_add(1, Relaxed) % u64::from(VIEWS / STRIDE)) as u32 * STRIDE;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    let read = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
        },
    };
    let write = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
    };
    let bent_read = D3D12_SHADER_RESOURCE_VIEW_DESC { Format: DXGI_FORMAT_R10G10B10A2_UNORM, ..read };
    let contact = if depth.is_some() { local * contact_strength() } else { 0.0 };
    let glow = local * glow_strength();
    let reflection = if contact > 0.0 { local * reflection_strength() } else { 0.0 };
    let constants = [
        fill.to_bits(), width, height, power.to_bits(), ceiling.to_bits(), reference.to_bits(),
        local.to_bits(), contact.to_bits(), glow.to_bits(), room.to_bits(), reflection.to_bits(),
    ];
    // The title's pass wrote the scene's colour as unordered access: its
    // writes before ours, ours before what follows.
    let barrier = |before: D3D12_BARRIER_SYNC, after: D3D12_BARRIER_SYNC| D3D12_GLOBAL_BARRIER {
        SyncBefore: before,
        SyncAfter: after,
        AccessBefore: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
        AccessAfter: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS | D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
    };
    let into = barrier(D3D12_BARRIER_SYNC_ALL_SHADING, D3D12_BARRIER_SYNC_COMPUTE_SHADING);
    let out = barrier(D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_SYNC_ALL_SHADING);
    // Finish metering before the fill reads the result.
    let between = barrier(D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_SYNC_COMPUTE_SHADING);
    let group = |g: &D3D12_GLOBAL_BARRIER| D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_GLOBAL,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: g },
    };
    let Ok(list7) = list.list.cast::<ID3D12GraphicsCommandList7>() else { return };
    crate::cardzones::own(list, "layer: ambient fill");
    let l = &list.list;
    // SAFETY: an open list; slots of our heap; live textures the list's uses
    // hold; our heap, root signature and pipeline, live for the process.
    unsafe {
        host.device.CreateShaderResourceView(&albedo.texture, Some(&read), cpu(0));
        match &bent {
            Some(b) => host.device.CreateShaderResourceView(&b.texture, Some(&bent_read), cpu(1)),
            None => host.device.CreateShaderResourceView(&albedo.texture, Some(&read), cpu(1)),
        }
        if let Some(z) = &depth {
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC { Format: DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS, ..read };
            host.device.CreateShaderResourceView(&z.texture, Some(&view), cpu(2));
        } else {
            host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&NULL_TEXTURE), cpu(2));
        }
        host.device.CreateUnorderedAccessView(&scene.texture, None::<&ID3D12Resource>, Some(&write), cpu(3));
        list7.Barrier(&[group(&into)]);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        l.SetComputeRootUnorderedAccessView(2, pass.level.GetGPUVirtualAddress());
        // Meter the scene once, then apply the result to shadows.
        l.SetPipelineState(&pass.average);
        l.Dispatch(1, 1, 1);
        list7.Barrier(&[group(&between)]);
        l.SetPipelineState(&pass.pipeline);
        l.Dispatch(width.div_ceil(BLOCK), height.div_ceil(BLOCK), 1);
        list7.Barrier(&[group(&out)]);
    }
    list.keep(&scene.texture);
    if let Some(z) = &depth {
        list.keep(&z.texture);
    }
    if contact > 0.0 {
        static FIRST_CONTACT: std::sync::Once = std::sync::Once::new();
        FIRST_CONTACT.call_once(|| tracing::info!(width, height, "ambient fill: depth contact shadows active (LARP_AMBIENT_CONTACT)"));
    }
    if reflection > 0.0 {
        static FIRST_REFLECTION: std::sync::Once = std::sync::Once::new();
        FIRST_REFLECTION.call_once(|| tracing::info!(width, height, reflection, glow,
            "ambient fill: reflected highlights active (LARP_AMBIENT_REFLECTION)"));
    }
    list.keep(&albedo.texture);
    if let Some(b) = &bent {
        list.keep(&b.texture);
    }
    state.after_foreign(list);
    // Mask and reflection passes share the descriptor ring and can run first.
    static FIRST_FILL: std::sync::Once = std::sync::Once::new();
    FIRST_FILL.call_once(|| {
        tracing::info!(
            size = format_args!("{width}x{height}"),
            fill,
            floor,
            floor_in_scene_units = ceiling,
            adaptive = adaptive(),
            occlusion_power = power,
            sweep = sweeping(),
            "ambient fill: the scene's colour gets the G-buffer's colour times the fill behind CS_ApplyCombinedDeferred \
             (LARP_AMBIENT_FILL)"
        );
    });
}

/// Whether the reflections' colour is cleared behind its filter each frame
/// ([`SPATIAL_FILTER`]): on a host without ray queries, unless
/// `LARP_RT_RESOLVES=1` keeps the hit shading.
fn reflections_cleared() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !larp_shader::emit::host_ray_queries() && !std::env::var("LARP_RT_RESOLVES").is_ok_and(|v| v.trim() == "1")
    })
}

/// The global barrier around a pass of ours that reads and writes what the
/// title's passes do as unordered access and shader resources.
fn our_barrier(before: D3D12_BARRIER_SYNC, after: D3D12_BARRIER_SYNC) -> D3D12_GLOBAL_BARRIER {
    D3D12_GLOBAL_BARRIER {
        SyncBefore: before,
        SyncAfter: after,
        AccessBefore: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS | D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
        AccessAfter: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS | D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
    }
}

fn barrier_group(g: &D3D12_GLOBAL_BARRIER) -> D3D12_BARRIER_GROUP {
    D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_GLOBAL,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: g },
    }
}

/// A null view of a 2D texture of floats, for a slot a pass does not read.
const NULL_TEXTURE: D3D12_SHADER_RESOURCE_VIEW_DESC = D3D12_SHADER_RESOURCE_VIEW_DESC {
    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
        Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, PlaneSlice: 0, ResourceMinLODClamp: 0.0 },
    },
};

/// The mask's buffer as raw dwords, read ([`scale_reflections`]).
const MASK_READ: D3D12_SHADER_RESOURCE_VIEW_DESC = D3D12_SHADER_RESOURCE_VIEW_DESC {
    Format: DXGI_FORMAT_R32_TYPELESS,
    ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
        Buffer: D3D12_BUFFER_SRV {
            FirstElement: 0,
            NumElements: (MASK_BYTES / 4) as u32,
            StructureByteStride: 0,
            Flags: D3D12_BUFFER_SRV_FLAG_RAW,
        },
    },
};

/// The reflections' colour times `scale`: 0 behind the spatial filter (cleared
/// for the next frame), the misses' scale behind `CS_RayMiss` (the same root
/// signature, the scaling pipeline), which writes a texel that is not a
/// number as zero ([`finite_only`]) and, once the interior mask is made
/// ([`interior_on`]), scales inside rooms only: `t1` is the mask, the
/// constants say the stencil's size it was made at.
fn scale_reflections(list: &HostList, state: &mut crate::draw::State, scale: f32) {
    let target = REFLECTIONS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Weak::upgrade);
    let Some(target) = target else { return };
    scale_pass(list, state, &target, DXGI_FORMAT_R11G11B10_FLOAT, scale, false);
}

/// `LARP_RT_MISS_INTERIOR=show`: behind `CS_ApplyCombinedDeferred` the
/// scene's colour is tinted green where the interior mask says inside, for
/// seeing which pixels the title's stencil marks (the scaling pass, its
/// colour left whole elsewhere).
fn show_mask(list: &HostList, state: &mut crate::draw::State) {
    let target = SCENE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Weak::upgrade);
    let Some(target) = target else { return };
    static SAID: OnceLock<()> = OnceLock::new();
    SAID.get_or_init(|| {
        tracing::info!("interior mask: shown over the scene, green inside (LARP_RT_MISS_INTERIOR=show)");
    });
    scale_pass(list, state, &target, DXGI_FORMAT_R16G16B16A16_FLOAT, 1.0, true);
}

/// The scaling pass ([`CLEAR`]) over `target`, an image the title's last
/// pass wrote as unordered access, viewed in `format`: times `scale`, or
/// with `show` the mask's tint ([`show_mask`]).
fn scale_pass(
    list: &HostList,
    state: &mut crate::draw::State,
    target: &std::sync::Arc<HostTexture>,
    format: DXGI_FORMAT,
    scale: f32,
    show: bool,
) {
    let Some(host) = crate::host::host() else { return };
    let Some(pass) = pass(&host.device) else { return };
    // Whole numbers are only cleared ([`CLEAR_UINT`]).
    let whole = whole_number(format);
    if whole && (scale > 0.0 || show) {
        return;
    }
    // SAFETY: a live resource.
    let d = unsafe { target.texture.GetDesc() };
    // A view of one 2D image only: an array's or a volume's view of that
    // kind is an invalid call, which removes the device (play62: a filter
    // taken for the transparent reflections' wrote 32x16 arrays of 64).
    if d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || d.DepthOrArraySize != 1 {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(layers = d.DepthOrArraySize, "scaling pass: an image of several layers is left as it is (said once)");
        });
        return;
    }
    let (width, height) = (d.Width as u32, d.Height);
    // The mask, where one is made of a stencil of these reflections' shape
    // (not one of an earlier render size) and the scale is one to blend.
    let size = MASK_SIZE.load(Relaxed);
    let shaped = size != 0 && screen_shaped(size as u32, (size >> 32) as u32, (width, height));
    let mask = (scale > 0.0 && interior_on() && shaped).then(|| mask_buffer(&host.device)).flatten();
    if scale > 0.0 && interior_on() && mask.is_none() && UNMASKED.fetch_add(1, Relaxed) == 600 {
        tracing::warn!(
            "interior mask: none made yet (no program read the scene's stencil plane, or no buffer for it): the \
             misses' reflection is scaled everywhere (LARP_RT_MISS_INTERIOR)"
        );
    }
    let (stencil_width, stencil_height) = (size as u32, (size >> 32) as u32);
    let flags = u32::from(scale > 0.0 && finite_only() && !show)
        | (u32::from(mask.is_some()) << 1)
        | (u32::from(show && mask.is_some()) << 2);
    let constants = [
        scale.to_bits(),
        width,
        height,
        flags,
        stencil_width,
        stencil_height,
        mask_words(stencil_width),
        0,
    ];
    let slot = (PASSES.fetch_add(1, Relaxed) % u64::from(VIEWS / STRIDE)) as u32 * STRIDE;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    let write = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
    };
    let into = our_barrier(D3D12_BARRIER_SYNC_ALL_SHADING, D3D12_BARRIER_SYNC_COMPUTE_SHADING);
    let out = our_barrier(D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_SYNC_ALL_SHADING);
    let Ok(list7) = list.list.cast::<ID3D12GraphicsCommandList7>() else { return };
    crate::cardzones::own(list, if show { "layer: interior mask shown" } else { "layer: reflections scaled" });
    let l = &list.list;
    // SAFETY: an open list; slots of our heap; a live texture the list's
    // uses hold and our own buffer; our heap, root signature and pipeline,
    // live for the process.
    unsafe {
        host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&NULL_TEXTURE), cpu(0));
        // The mask's view, or a null one of its kind.
        host.device.CreateShaderResourceView(mask, Some(&MASK_READ), cpu(1));
        host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&NULL_TEXTURE), cpu(2));
        host.device.CreateUnorderedAccessView(&target.texture, None::<&ID3D12Resource>, Some(&write), cpu(3));
        list7.Barrier(&[barrier_group(&into)]);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(if whole { &pass.clear_uint } else { &pass.clear });
        l.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        l.Dispatch(width.div_ceil(BLOCK), height.div_ceil(BLOCK), 1);
        list7.Barrier(&[barrier_group(&out)]);
    }
    list.keep(&target.texture);
    if let Some(mask) = mask {
        list.keep(mask);
    }
    state.after_foreign(list);
}

/// The mask's dwords to a row for a stencil `width` texels wide: a byte a
/// cell of 2 x 2 texels, four cells to a dword.
fn mask_words(width: u32) -> u32 {
    width.div_ceil(2).div_ceil(4)
}

/// The interior mask's buffer, made on first use (none if the host gives no
/// memory for it, said once): [`MASK_BYTES`] on the card, as unordered
/// access for [`make_mask`] and read by [`scale_reflections`].
fn mask_buffer(device: &ID3D12Device) -> Option<&'static ID3D12Resource> {
    static MADE: OnceLock<Option<ID3D12Resource>> = OnceLock::new();
    MADE.get_or_init(|| {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: MASK_BYTES,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain creation of a buffer (buffers start common and are
        // promoted at their first use in a list).
        let r = unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
        };
        match (r, made) {
            (Ok(()), Some(buffer)) => {
                crate::hostmem::committed(crate::hostmem::Pool::Bind, &heap, &buffer);
                Some(buffer)
            }
            (r, _) => {
                tracing::warn!(error = ?r.err(), "interior mask: no buffer for it, the misses are scaled everywhere");
                None
            }
        }
    })
    .as_ref()
}

/// The interior mask from [`STENCIL`]'s stencil plane, once a frame, behind
/// a dispatch of the title's that read that plane (so the title has it in a
/// layout shaders read; [`stencil_read`]): for each cell of 2 x 2 stencil
/// texels, how many have one of [`interior_bits`] (0 to 4, a byte a cell).
fn make_mask(list: &HostList, state: &mut crate::draw::State) {
    let Some((stencil, view)) = STENCIL
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|(k, view)| Some((k.upgrade()?, *view)))
    else {
        return;
    };
    // SAFETY: a live resource.
    let d = unsafe { stencil.texture.GetDesc() };
    let (width, height) = (d.Width as u32, d.Height);
    let (words, rows) = (mask_words(width), height.div_ceil(2));
    if width == 0 || height == 0 || u64::from(words) * 4 * u64::from(rows) > MASK_BYTES {
        static SAID: OnceLock<()> = OnceLock::new();
        SAID.get_or_init(|| {
            tracing::warn!(size = format_args!("{width}x{height}"), "interior mask: the stencil is too large for its buffer");
        });
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let Some(pass) = pass(&host.device) else { return };
    let Some(pipeline) = &pass.mask else { return };
    let Some(mask) = mask_buffer(&host.device) else { return };
    // Once a frame: the first list to get here in it makes it.
    let frame = crate::frame::current() + 1;
    if MASKED.swap(frame, Relaxed) == frame {
        return;
    }
    let read = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: view,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            // The stencil is plane 1.
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, PlaneSlice: 1, ResourceMinLODClamp: 0.0 },
        },
    };
    let write = D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_R32_TYPELESS,
        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D12_BUFFER_UAV {
                FirstElement: 0,
                NumElements: (MASK_BYTES / 4) as u32,
                StructureByteStride: 0,
                CounterOffsetInBytes: 0,
                Flags: D3D12_BUFFER_UAV_FLAG_RAW,
            },
        },
    };
    let constants = [interior_bits(), width, height, words, rows, 0, 0, 0];
    let slot = (PASSES.fetch_add(1, Relaxed) % u64::from(VIEWS / STRIDE)) as u32 * STRIDE;
    let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((slot + at) * pass.step) as usize };
    let into = our_barrier(D3D12_BARRIER_SYNC_ALL_SHADING, D3D12_BARRIER_SYNC_COMPUTE_SHADING);
    let out = our_barrier(D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_SYNC_ALL_SHADING);
    let Ok(list7) = list.list.cast::<ID3D12GraphicsCommandList7>() else { return };
    crate::cardzones::own(list, "layer: interior mask");
    let l = &list.list;
    // SAFETY: an open list; slots of our heap; a live texture the list's
    // uses hold, whose stencil plane the title's dispatch just read; our own
    // buffer; our heap, root signature and pipeline, live for the process.
    unsafe {
        host.device.CreateShaderResourceView(&stencil.texture, Some(&read), cpu(0));
        host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&NULL_TEXTURE), cpu(1));
        host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&NULL_TEXTURE), cpu(2));
        host.device.CreateUnorderedAccessView(mask, None::<&ID3D12Resource>, Some(&write), cpu(3));
        list7.Barrier(&[barrier_group(&into)]);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(pipeline);
        l.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) });
        l.Dispatch(words.div_ceil(BLOCK), rows.div_ceil(BLOCK), 1);
        list7.Barrier(&[barrier_group(&out)]);
    }
    list.keep(&stencil.texture);
    list.keep(mask);
    state.after_foreign(list);
    let size = u64::from(width) | u64::from(height) << 32;
    static SAID: AtomicU64 = AtomicU64::new(0);
    if MASK_SIZE.swap(size, Relaxed) != size && SAID.fetch_add(1, Relaxed) < 8 {
        tracing::info!(
            size = format_args!("{width}x{height}"),
            bits = interior_bits(),
            "interior mask: made from the scene's stencil; the misses' reflection is scaled inside rooms only \
             (LARP_RT_MISS_INTERIOR)"
        );
    }
}

const SOURCE: &str = r"
RWTexture2D<float4> scene : register(u0);
Texture2D<float4> albedo : register(t0);
Texture2D<float4> bent : register(t1);
Texture2D<float> depth : register(t2);
RWByteAddressBuffer level : register(u1);
cbuffer C : register(b0) {
    float factor; uint width; uint height; float power;
    float low; float reference; float localWeight; float contactWeight;
    float glow; float roomMode; float reflection;
};
// Reversed device depth is affine over a flat surface. Opposite slopes
// cancel even on an inclined floor. Ignore sky and distant silhouettes.
float horizonPair(int2 p, int2 offset, float z, float scale) {
    int2 hi = int2(width, height) - 1;
    float2 taps = float2(depth[clamp(p + offset, 0, hi)], depth[clamp(p - offset, 0, hi)]);
    float2 delta = taps / z - 1.0;
    float2 slope = delta * scale;
    float2 horizon = slope * rsqrt(1.0 + slope * slope);
    float2 weight = saturate(1.25 - abs(delta) * 6.0);
    // Do not create a dark border at the edge of the viewport.
    float occ = saturate((horizon.x + horizon.y - 0.06) * min(weight.x, weight.y));
    return any(p < abs(offset)) || any(p + abs(offset) > hi) ? 0.0 : occ;
}
// Use the one-sided gradient least affected by a depth discontinuity.
float3 surfaceNormal(int2 p) {
    int2 hi = int2(width, height) - 1;
    float z = max(depth[p], 0.00001);
    float2 a = float2(depth[min(p + int2(1,0), hi)], depth[min(p + int2(0,1), hi)]) - z;
    float2 b = z - float2(depth[max(p - int2(1,0), 0)], depth[max(p - int2(0,1), 0)]);
    float2 slope = float2(abs(a.x) < abs(b.x) ? a.x : b.x, abs(a.y) < abs(b.y) ? a.y : b.y);
    return normalize(float3(-slope * (0.75 * height / z), 1.0));
}
float contacts(int2 p) {
    float raw = depth[p];
    float z = max(raw, 0.00001);
    float sum = 0.0;
    [unroll] for (int ring = 0; ring < 3; ++ring) {
        float radius = ring == 0 ? 0.0055 : (ring == 1 ? 0.021 : 0.052);
        int r = max(1, (int)round(height * radius));
        int d = max(1, (int)round(0.7071 * r));
        float s = 0.75 * height / r;
        float t = 0.53 * height / d;
        float a = horizonPair(p, int2(r, 0), z, s) + horizonPair(p, int2(0, r), z, s);
        a += horizonPair(p, int2(d, d), z, t) + horizonPair(p, int2(d, -d), z, t);
        sum += a * (ring == 0 ? 0.15 : (ring == 1 ? 0.11 : 0.075));
    }
    // Preserve a penumbra in tight creases instead of saturating to an ink line.
    return raw > 0.00001 && raw <= 1.0 ? 1.0 - contactWeight * (1.0 - exp2(-2.3 * sum)) : 1.0;
}
// Trace a short fan toward the visible daylight. Reversed device depth
// increases toward the eye. Fade distant silhouettes and the ray ends.
float castShadow(int2 p, float3 key) {
    float raw = depth[p];
    float z = max(raw, 0.00001);
    float2 dir = normalize(key.xy);
    float2 spread = float2(-dir.y, dir.x) * 0.16;
    float3 blocked = 0.0;
    float slope = key.z / (length(key.xy) * 0.75 * height);
    // The endpoint at t = 1 has zero weight for all three rays.
    [unroll] for (int i = 1; i < 12; ++i) {
        float t = i / 12.0;
        float distancePx = max(1.0, height * (0.028 + 0.088 * t) * t);
        float ray = 1.0 + distancePx * slope;
        [unroll] for (int j = 0; j < 3; ++j) {
            int2 q = p + int2(round((dir + (j - 1) * spread) * distancePx));
            // Out-of-range texture loads return zero (unoccluded).
            float gap = depth.Load(int3(q, 0)) / z - ray;
            float hit = smoothstep(0.002, 0.009, gap) * (1.0 - smoothstep(0.065, 0.20, gap));
            blocked[j] = max(blocked[j], hit * (1.0 - t * t));
        }
    }
    return raw > 0.00001 && raw <= 1.0 ? dot(blocked, float3(0.25, 0.50, 0.25)) : 0.0;
}
// Interpolate the blurred HDR highlights stored beyond the daylight grid.
float gridAt(float2 pixel, uint base) {
    float2 uv = (float2(pixel) + 0.5) / float2(width, height);
    float2 p = clamp(uv * float2(64, 36) - 0.5, 0.0, float2(63, 35));
    uint2 cell = min(uint2(p), uint2(62, 34));
    float2 f = p - cell;
    uint addr = base + (cell.y * 64 + cell.x) * 4;
    float2 row = lerp(asfloat(level.Load2(addr)), asfloat(level.Load2(addr + 256)), f.y);
    return lerp(row.x, row.y, f.x);
}
// Approximate the camera focal length as in surfaceNormal. Project a
// reflected view ray into screen space. Reciprocal depth is linear along
// that line. Only use the immutable metering snapshot, never a nearby UAV
// pixel which another group could already have modified.
float reflectedLight(int2 p, float3 n) {
    float2 size = float2(width, height);
    float focal = 0.75 * height;
    float2 xy = (float2(p) + 0.5 - 0.5 * size) / focal;
    float3 view = normalize(float3(xy, -1.0));
    float cosine = saturate(-dot(view, n));
    float3 ray = reflect(view, n);
    float2 direction = ray.xy + xy * ray.z;
    float z = depth[p];
    float visibility = 0.0;
    float2 hit = float2(p);
    int steps = z > 0.00001 && z <= 1.0 && cosine > 0.02 ? 12 : 0;
    [loop] for (int i = 1; i <= steps; ++i) {
        float t = 0.025 * i + 0.004 * i * i;
        float2 q = p + direction * (focal * t);
        float expected = z * (1.0 + ray.z * t);
        if (any(q < 0.0) || any(q >= size - 1.0) || expected < 0.00001) break;
        float delta = depth[int2(q + 0.5)] / expected - 1.0;
        if (delta > 0.002) {
            float2 edge = min(q, size - q) / size;
            visibility = saturate(18.0 * min(edge.x, edge.y)) *
                         (1.0 - smoothstep(0.09, 0.32, delta)) * (1.0 - t * t);
            hit = q;
            break;
        }
    }
    float grazing = 1.0 - cosine;
    return gridAt(hit, 256 + 64 * 36 * 4) * visibility * (0.065 + 0.26 * grazing * grazing);
}
// The metering dispatch leaves four rows of eight floats after the fill.
float windowLight(uint2 pixel) {
    float2 p = clamp((float2(pixel) + 0.5) * float2(8, 4) / float2(width, height) - 0.5,
                     0.0, float2(7, 3));
    uint2 cell = min(uint2(p), uint2(6, 2));
    float2 f = p - cell;
    uint addr = 4 + (cell.y * 8 + cell.x) * 4;
    float2 row = lerp(asfloat(level.Load2(addr)), asfloat(level.Load2(addr + 32)), f.y);
    return lerp(row.x, row.y, f.x);
}
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= width || id.y >= height) return;
    float fill = asfloat(level.Load(0));
    if (!(fill > 0.0)) return;
    float3 a = albedo[id.xy].rgb;
    float ao = 1.0;
    float3 cone = 0.0;
    // Some checkerboard cone tiles contain stale data. With depth available
    // fade them out early and light the actual surface instead.
    float geometric = contactWeight > 0.0 ? saturate(localWeight * 2.0) : 0.0;
    if (power > 0.0 && geometric < 1.0) {
        cone = bent[id.xy].rgb * 2.0 - 1.0;
        ao = lerp(pow(saturate(length(cone)), power), 1.0, geometric);
    }
    float4 c = scene[id.xy];
    // Into the shadows only: a pixel already as bright as the fill gets
    // less of it, one twice as bright none (the sun's patches, the window,
    // the light the title has stay as it made them).
    float lit = dot(c.rgb, float3(0.2126, 0.7152, 0.0722));
    float marker = 0.0;
    if (roomMode != 0.0) {
        // The window grid supplies direction, never an exposure multiplier.
        // Exclude the sky, distant scenery through doors and already lit pixels.
        float weight = asfloat(level.Load(136));
        if (weight > 0.0 && lit >= 0.0 && lit < 0.16 && max(a.r, max(a.g, a.b)) >= 0.02) {
            float z = depth[id.xy];
            float nearSurface = (z > 0.0 && z <= 1.0) ? smoothstep(0.001, 0.006, z) : 0.0;
            weight *= nearSurface * (1.0 - smoothstep(0.015, 0.16, lit));
            if (roomMode < 0.0) {
                marker = weight;
            } else {
                // A bounded floor in scene units. Do not couple the -8 EV
                // daylight preset's much stronger fill to normal auto exposure.
                float target = 0.05 + 0.08 * windowLight(id.xy);
                fill = lerp(fill, max(fill, target), weight);
                ao = lerp(ao, max(ao, 0.55), weight);
            }
        }
    }
    // Let the original lighting retain its gradients. A dark material needs
    // much less incident light than a white wall to leave the fill regime.
    float reflectance = dot(a * a, float3(0.2126, 0.7152, 0.0722));
    float original = saturate(1.0 - lit / (2.0 * fill));
    float response = exp2(-max(lit, 0.0) / (fill * (0.10 + reflectance)));
    float into = original * lerp(1.0, response, localWeight);
    float3 bounce = a * a * (fill * ao * into);
    float specular = 0.0;
    if (localWeight > 0.0) {
        // A broad skylight lobe and a warmer, weaker return from below.
        // Use the bent vector directly so the key softens in creases.
        float facing = clamp(dot(cone, float3(-0.46, 0.32, 0.83)), -1.0, 1.0);
        if (geometric > 0.0) {
            float3 n = surfaceNormal(int2(id.xy));
            if (reflection > 0.0 && -n.y > 0.65 && into > 0.0 && reflectance > 0.005) {
                specular = reflection * smoothstep(0.65, 0.95, -n.y) * reflectedLight(int2(id.xy), n);
            }
            float3 key = normalize(float3(asfloat(level.Load(132)), -0.82, 0.24));
            float incidence = dot(n, key);
            facing = lerp(facing, incidence - 0.32, geometric);
            if (into > 0.0 && incidence > 0.0) {
                float shadow = castShadow(int2(id.xy), key);
                bounce *= 1.0 - contactWeight * shadow * smoothstep(0.0, 0.75, incidence);
            }
        }
        float open = saturate(0.5 + 0.5 * facing);
        float3 tint = lerp(float3(1.11, 0.96, 0.83), float3(0.99, 1.01, 1.06), open);
        float light = windowLight(id.xy);
        float shape = (0.54 + 0.68 * open) * (0.46 + 1.18 * light);
        // Recover diffuse detail in enclosed views without boosting glass,
        // bloom or the original light. The meter fades this out near openings.
        shape *= 1.0 + 1.35 * asfloat(level.Load(140));
        shape *= 0.72 + 0.28 * ao;
        bounce *= lerp(1.0, tint * shape, localWeight);
        // Compress HDR peaks after metering so windows still drive the halo.
        c.rgb /= 1.0 + localWeight * 0.26 * max(lit - 1.5, 0.0);
    }
    if (contactWeight > 0.0 && into > 0.0) {
        float visibility = contacts(int2(id.xy));
        bounce *= visibility;
        specular *= visibility;
    }
    c.rgb += bounce;
    c.rgb += (0.72 + 0.28 * a) * (specular * fill * into);
    if (glow > 0.0)
        c.rgb += float3(1.0, 0.91, 0.76) * (glow * gridAt(id.xy, 256) * into);
    if (marker > 0.0)
        c.rgb = lerp(c.rgb, float3(0.0, 0.5, 0.0), marker);
    scene[id.xy] = c;
}
";

/// One group samples every eighth texel in each axis. Omit black G-buffer
/// colours (sky, missing surfaces) and invalid luminance. Write the final
/// shadow fill to byte 0 of `u1` once for the whole image.
const AVERAGE: &str = r"
RWTexture2D<float4> scene : register(u0);
Texture2D<float4> albedo : register(t0);
Texture2D<float> depth : register(t2);
RWByteAddressBuffer level : register(u1);
cbuffer C : register(b0) {
    float factor; uint width; uint height; float power;
    float low; float reference; float localWeight; float contactWeight;
    float glow; float roomMode; float reflection;
};
// 9 KiB of shared storage. The original HDR image is still immutable
// here. Finish filtering before the next dispatch writes any shadows.
groupshared float highlights[2304];
groupshared float horizontal[2304];
float brightTap(float2 p) {
    uint2 q = min(uint2(p * float2(width, height) / float2(64, 36)), uint2(width - 1, height - 1));
    float y = dot(scene[q].rgb, float3(0.2126, 0.7152, 0.0722));
    return y > 1.5 && y < 65504.0 ? saturate((y - 1.5) / (y + 6.0)) : 0.0;
}
float highlight(int2 p) {
    p = clamp(p, int2(0, 0), int2(63, 35));
    return highlights[p.y * 64 + p.x];
}
groupshared uint energy[32];
groupshared uint samples[32];
groupshared float field[32];
groupshared float sums[256];
groupshared float logs[256];
groupshared float colours[256];
groupshared float counts[256];
// Dark, nearby material across the image and nearby material above the
// horizon. A dark road alone should not light the whole street.
groupshared float2 enclosure[256];
[numthreads(16, 16, 1)]
void main(uint3 t : SV_GroupThreadID)
{
    uint i = t.y * 16 + t.x;
    if (glow > 0.0 || reflection > 0.0) {
        [loop] for (uint j = i; j < 2304; j += 256) {
            float2 p = float2(j % 64, j / 64);
            highlights[j] = 0.25 * (brightTap(p + float2(0.25, 0.25)) + brightTap(p + float2(0.75, 0.25))
                + brightTap(p + float2(0.25, 0.75)) + brightTap(p + float2(0.75, 0.75)));
            if (reflection > 0.0) level.Store(256 + (64 * 36 + j) * 4, asuint(highlights[j]));
        }
    }
    if (glow > 0.0) {
        GroupMemoryBarrierWithGroupSync();
        // The triangular 5x5 kernel is separable. Keep the original samples
        // for the lens streak and share the intermediate rows within the group.
        [loop] for (uint k = i; k < 2304; k += 256) {
            int2 p = int2(k % 64, k / 64);
            float row = 0.0;
            [unroll] for (int u = -2; u <= 2; ++u)
                row += highlight(p + int2(u, 0)) * (3 - abs(u));
            horizontal[k] = row;
        }
        GroupMemoryBarrierWithGroupSync();
        [loop] for (uint k0 = i; k0 < 2304; k0 += 256) {
            int2 p = int2(k0 % 64, k0 / 64);
            float halo = 0.0;
            [unroll] for (int v = -2; v <= 2; ++v)
                halo += horizontal[clamp(p.y + v, 0, 35) * 64 + p.x] * (3 - abs(v));
            // A short horizontal streak for the hottest sources only.
            float streak = 0.0;
            [unroll] for (int k1 = 1; k1 <= 6; ++k1) {
                float2 pair = float2(highlight(p + int2(k1, 0)), highlight(p - int2(k1, 0)));
                streak += dot(smoothstep(0.36, 0.94, pair), float2(1, 1)) * (7 - k1);
            }
            level.Store(256 + k0 * 4, asuint(halo * (0.105 / 81.0) + streak * (0.043 / 42.0)));
        }
    }
    bool grid = localWeight > 0.0 || roomMode != 0.0;
    if (grid) {
        if (i < 32) {
            energy[i] = 0;
            samples[i] = 0;
        }
        GroupMemoryBarrierWithGroupSync();
    }
    float s = 0.0;
    float log_sum = 0.0;
    float r = 0.0;
    float n = 0.0;
    float2 enclosed = 0.0;
    for (uint y = t.y * 8 + 4; y < height; y += 128) {
        for (uint x = t.x * 8 + 4; x < width; x += 128) {
            float3 a = albedo[uint2(x, y)].rgb;
            float lit = dot(scene[uint2(x, y)].rgb, float3(0.2126, 0.7152, 0.0722));
            // Black is a valid shadow. Exclude negative or non-finite light.
            if (!(lit >= 0.0 && lit < 65504.0)) continue;
            if (grid) {
                // Include openings in the spatial estimate only. Limit each
                // tap so that a single hot pixel cannot light its whole tile.
                uint tile = (y * 4 / height) * 8 + x * 8 / width;
                InterlockedAdd(energy[tile], (uint)(256.0 * lit / (lit + 0.5)));
                InterlockedAdd(samples[tile], 1);
            }
            if (max(a.r, max(a.g, a.b)) < 0.02) continue;
            if (roomMode != 0.0) {
                float z = depth[uint2(x, y)];
                float nearby = (z > 0.0 && z <= 1.0) ? smoothstep(0.001, 0.006, z) : 0.0;
                enclosed.x += nearby * (1.0 - smoothstep(0.015, 0.16, lit));
                if (y < height / 3) enclosed.y += nearby;
            }
            s += lit;
            if (reference > 0.0) log_sum += log2(1.0 + lit / reference);
            // The colour squared, near enough to linear (as the fill takes it).
            r += dot(a * a, float3(0.2126, 0.7152, 0.0722));
            n += 1.0;
        }
    }
    sums[i] = s;
    logs[i] = log_sum;
    colours[i] = r;
    counts[i] = n;
    if (roomMode != 0.0) enclosure[i] = enclosed;
    GroupMemoryBarrierWithGroupSync();
    if (grid) {
        if (i < 32) {
            float e = float(energy[i]) / (256.0 * max(1u, samples[i]));
            field[i] = e / (e + 0.065);
        }
        GroupMemoryBarrierWithGroupSync();
        // Weighted horizontal position of strong lights above the floor.
        // Byte 132 follows the 32 light cells and precedes the glow grid.
        if (i == 0) {
            float moment = -0.34;
            float mass = 0.75;
            float strongest = 0.0;
            [unroll] for (uint j = 0; j < 24; ++j) {
                strongest = max(strongest, field[j]);
                float w = max(field[j] - 0.25, 0.0);
                w *= w * (1.0 - 0.25 * (j / 8));
                moment += w * ((float(j % 8) - 3.5) / 3.5);
                mass += w;
            }
            level.Store(132, asuint(clamp(1.45 * moment / mass, -0.9, 0.9)));
            // Byte 136 belongs to room mode. A bright tile in the upper
            // three rows is enough to preserve the normal doorway exposure.
            level.Store(140, asuint(1.0 - smoothstep(0.12, 0.64, strongest)));
        }
        if (i < 32) {
            uint left = i % 8 == 0 ? i : i - 1;
            uint right = i % 8 == 7 ? i : i + 1;
            uint up = i < 8 ? i : i - 8;
            uint down = i >= 24 ? i : i + 8;
            float blurred = 0.5 * field[i] + 0.125 * (field[left] + field[right] + field[up] + field[down]);
            level.Store(4 + 4 * i, asuint(blurred));
        }
    }
    for (uint k = 128; k > 0; k >>= 1) {
        if (i < k) {
            sums[i] += sums[i + k];
            logs[i] += logs[i + k];
            colours[i] += colours[i + k];
            counts[i] += counts[i + k];
            if (roomMode != 0.0) enclosure[i] += enclosure[i + k];
        }
        GroupMemoryBarrierWithGroupSync();
    }
    if (i == 0) {
        float count = max(counts[0], 1.0);
        float mean = sums[0] / count;
        if (reference > 0.0) {
            // The offset in log space keeps black samples meaningful.
            // Leave ordinary contrast alone. Above twice the typical light
            // the slope starts at one and falls smoothly towards zero.
            float typical = max(0.0, exp2(logs[0] / count) - 1.0) * reference;
            float extra = max(0.0, mean - 2.0 * typical);
            mean = min(mean, 2.0 * typical + typical * extra / max(typical + extra, 1e-8));
        }
        // White rooms bounce light again and again, up to five times.
        float colour = min(colours[0] / count, 0.8);
        float fill = factor * mean / (1.0 - colour);
        level.Store(0, asuint(max(low, fill)));
        if (roomMode != 0.0) {
            // Include empty sky in the denominator. The sampling lattice
            // starts at (4,4) with a stride of eight even on odd sizes.
            uint columns = (width + 3) / 8;
            uint total = columns * ((height + 3) / 8);
            uint top = columns * ((height / 3 + 3) / 8);
            float dark = enclosure[0].x / max(1u, total);
            float overhead = enclosure[0].y / max(1u, top);
            float room = smoothstep(0.40, 0.72, dark) * smoothstep(0.38, 0.76, overhead);
            // Spare dword between the direction at 132 and the glow at 256.
            level.Store(136, asuint(abs(roomMode) * room));
        }
    }
}
";

/// Scales every texel of `u0` (the reflections' colour, [`scale_reflections`];
/// 0 clears it without reading it). With `finite` a texel whose colour holds
/// an infinity or a NaN is written as zero ([`finite_only`]); the test is on
/// the bits, every exponent bit set, as the compiler may take `isnan` and
/// `isfinite` for false. With `masked` (flag 2) the scale is blended from
/// itself inside rooms to 1 outside by the interior mask ([`make_mask`]):
/// the stencil texel under the pixel's centre (the stencil may be larger
/// than the reflections' image), its cell of 2 x 2, the share of them
/// inside. With `show` (flag 4, [`show_mask`]) the colour is left whole and
/// tinted green by that share.
const CLEAR: &str = r"
RWTexture2D<float4> target : register(u0);
ByteAddressBuffer mask : register(t1);
cbuffer C : register(b0) {
    float scale; uint width; uint height; uint flags;
    uint stencil_width; uint stencil_height; uint words; uint unused;
};
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= width || id.y >= height) return;
    if (scale <= 0.0) {
        target[id.xy] = float4(0.0, 0.0, 0.0, 0.0);
        return;
    }
    float4 c = target[id.xy];
    if ((flags & 1u) != 0 && any((asuint(c.rgb) & 0x7f800000u) == 0x7f800000u))
        c = float4(0.0, 0.0, 0.0, 0.0);
    float k = scale;
    if ((flags & 2u) != 0) {
        float2 at = (float2(id.xy) + 0.5) * float2(stencil_width, stencil_height) / float2(width, height);
        uint2 s = min(uint2(at), uint2(stencil_width - 1, stencil_height - 1));
        uint2 cell = s / 2;
        uint word = mask.Load((cell.y * words + cell.x / 4) * 4);
        float inside = saturate(float((word >> (8 * (cell.x & 3))) & 0xffu) / 4.0);
        if ((flags & 4u) != 0) {
            target[id.xy] = float4(c.rgb * lerp(float3(1.0, 1.0, 1.0), float3(0.3, 1.6, 0.3), inside), c.a);
            return;
        }
        k = lerp(1.0, scale, inside);
    }
    target[id.xy] = c * k;
}
";

/// [`CLEAR`] for an image of whole numbers (light the title packs as
/// R9G9B9E5 into R32_UINT, its R16 and R8 counters): zeros, with the same
/// root signature and constants.
const CLEAR_UINT: &str = r"
RWTexture2D<uint> target : register(u0);
cbuffer C : register(b0) {
    float scale; uint width; uint height; uint flags;
    uint stencil_width; uint stencil_height; uint words; uint unused;
};
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= width || id.y >= height) return;
    target[id.xy] = 0u;
}
";

/// The interior mask ([`make_mask`]): a thread a dword of the mask, four
/// cells of 2 x 2 stencil texels, each cell's byte the count of its texels
/// with one of `bits` (the stencil is in the green channel of both views of
/// the plane; texels past the edge repeat the last).
const MASK: &str = r"
Texture2D<uint2> stencil : register(t0);
RWByteAddressBuffer mask : register(u0);
cbuffer C : register(b0) {
    uint bits; uint width; uint height; uint words;
    uint rows; uint unused0; uint unused1; uint unused2;
};
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= words || id.y >= rows) return;
    uint2 last = uint2(width - 1, height - 1);
    uint word = 0;
    for (uint k = 0; k < 4; k++) {
        uint2 cell = uint2(id.x * 4 + k, id.y) * 2;
        uint n = 0;
        for (uint j = 0; j < 4; j++) {
            uint2 p = min(cell + uint2(j & 1, j >> 1), last);
            n += (stencil.Load(int3(int2(p), 0)).g & bits) != 0 ? 1u : 0u;
        }
        word |= n << (8 * k);
    }
    mask.Store((id.y * words + id.x) * 4, word);
}
";

/// What the pass records with: the heap of its views, the root signature
/// and the pipeline.
struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    /// [`AVERAGE`]'s, with the same root signature, and the buffer it writes
    /// the metered fill into.
    average: ID3D12PipelineState,
    level: ID3D12Resource,
    /// [`CLEAR_UINT`]'s, with the same root signature.
    clear_uint: ID3D12PipelineState,
    /// [`CLEAR`]'s, with the same root signature.
    clear: ID3D12PipelineState,
    /// [`MASK`]'s, with the same root signature; none where it could not be
    /// made (said once: the misses are scaled everywhere, the rest goes on).
    mask: Option<ID3D12PipelineState>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| Pass::new(device).map_err(|e| give_up(format!("its heap, root signature or pipeline ({e})"))).ok())
        .as_ref()
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Pass> {
        use windows::core::s;
        if !usable(device) {
            return Err(windows::core::Error::new(
                windows::Win32::Foundation::E_NOTIMPL,
                "16-bit float RGBA cannot be loaded and stored through a typed unordered access view on this host",
            ));
        }
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let range = |kind, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: at,
        };
        // t0, t1, t2, then u0.
        let srvs = D3D12_DESCRIPTOR_RANGE { NumDescriptors: 3, ..range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0) };
        let ranges = [srvs, range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 3)];
        let params = [
            crate::host::root_param_constants(0, 11),
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            // u1: the metered fill ([`AVERAGE`]), a buffer of ours.
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 1, RegisterSpace: 0 },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 0,
            pStaticSamplers: std::ptr::null(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = crate::host::compile(SOURCE, s!("main"), s!("cs_5_1"))?;
        let average_code = crate::host::compile(AVERAGE, s!("main"), s!("cs_5_1"))?;
        let clear_code = crate::host::compile(CLEAR, s!("main"), s!("cs_5_1"))?;
        let clear_uint_code = crate::host::compile(CLEAR_UINT, s!("main"), s!("cs_5_1"))?;
        // SAFETY: the descriptions point at live parameters, ranges and code;
        // the blob's bytes are used before it is dropped; plain creations
        // and queries.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let pipeline: ID3D12PipelineState = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })?;
            let average: ID3D12PipelineState = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: average_code.as_ptr().cast(), BytecodeLength: average_code.len() },
                ..Default::default()
            })?;
            // Meter, then 64x36 floats each for bloom and reflection sources.
            let mut level: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: 256 + 2 * 64 * 36 * 4,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut level,
            )?;
            let level = level.ok_or_else(windows::core::Error::empty)?;
            let clear_uint: ID3D12PipelineState = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: clear_uint_code.as_ptr().cast(),
                    BytecodeLength: clear_uint_code.len(),
                },
                ..Default::default()
            })?;
            let clear: ID3D12PipelineState = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: clear_code.as_ptr().cast(), BytecodeLength: clear_code.len() },
                ..Default::default()
            })?;
            let mask = interior_on()
                .then(|| {
                    let code = crate::host::compile(MASK, s!("main"), s!("cs_5_1"))?;
                    device.CreateComputePipelineState::<ID3D12PipelineState>(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                        pRootSignature: std::mem::transmute_copy(&root),
                        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                        ..Default::default()
                    })
                })
                .and_then(|made| {
                    made.map_err(|e| tracing::warn!(error = %e, "interior mask: no pipeline for it, the misses are scaled everywhere"))
                        .ok()
                });
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            Ok(Pass {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                root,
                pipeline,
                average,
                level,
                clear,
                clear_uint,
                mask,
            })
        }
    }
}

/// Whether shaders on the host can load and store 16-bit float RGBA through
/// a typed unordered access view.
fn usable(device: &ID3D12Device) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: DXGI_FORMAT_R16G16B16A16_FLOAT, ..Default::default() };
    // SAFETY: a plain query into a struct of its size.
    let asked = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut support).cast(), size_of_val(&support) as u32)
    };
    asked.is_ok()
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
        && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD.0 != 0
        && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0
}

#[cfg(test)]
mod tests {
    use windows::core::s;

    /// The fill's, the scaling's and the interior mask's programs compile
    /// for the profile the pass makes them with (a program that does not
    /// compile gives the pass up for the run, only in a game).
    #[test]
    fn the_passes_programs_compile() {
        for (what, source) in [("fill", super::SOURCE), ("mean", super::AVERAGE), ("scale", super::CLEAR), ("mask", super::MASK)] {
            let code = crate::host::compile(source, s!("main"), s!("cs_5_1"));
            assert!(code.is_ok_and(|c| !c.is_empty()), "{what} did not compile");
        }
    }

    /// The floor shows as the floor asked for where the exposure is as far
    /// open as it goes, and a bound read wrong makes no floor of light.
    #[test]
    fn the_floor_follows_the_exposures_ceiling() {
        use super::floor_at_ceiling;
        assert_eq!(floor_at_ceiling(0.04, 3.0), 0.005);
        assert_eq!(floor_at_ceiling(0.0, 3.0), 0.0);
        assert_eq!(floor_at_ceiling(0.04, -100.0), 0.04);
        assert_eq!(floor_at_ceiling(0.04, 100.0), floor_at_ceiling(0.04, 6.0));
    }

    #[test]
    fn local_light_tracks_the_daylight_preset() {
        use super::local_weight;
        assert_eq!(local_weight(3.0, 1.0), 0.0);
        assert_eq!(local_weight(-2.5, 1.0), 0.0);
        assert_eq!(local_weight(-5.25, 1.0), 0.5);
        assert_eq!(local_weight(-8.0, 1.0), 1.0);
        assert_eq!(local_weight(-7.0, 0.0), 0.0);
        assert_eq!(local_weight(-12.0, 0.75), 0.75);
    }

    #[test]
    fn room_fill_yields_to_daylight_and_preserves_the_debug_sign() {
        for mode in [-1.0, 0.0, 1.0] {
            assert_eq!(super::room_weight(mode, 3.0), mode);
            assert_eq!(super::room_weight(mode, 0.0), mode);
            assert_eq!(super::room_weight(mode, -1.25), 0.5 * mode);
            for ev in [-2.5, -5.0, -8.0, f32::NAN, f32::INFINITY] {
                assert_eq!(super::room_weight(mode, ev), 0.0);
            }
        }
    }

    #[test]
    fn rooms_need_a_matching_readable_depth_plane() {
        use super::*;
        let d = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Format: DXGI_FORMAT_R32G8X24_TYPELESS,
            Width: 1120, Height: 624, DepthOrArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        assert!(usable_depth(&d, 1120, 624));
        assert!(!usable_depth(&d, 1280, 720));
        for bad in [
            D3D12_RESOURCE_DESC { DepthOrArraySize: 2, ..d },
            D3D12_RESOURCE_DESC { Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE3D, ..d },
            D3D12_RESOURCE_DESC { Format: DXGI_FORMAT_R24G8_TYPELESS, ..d },
            D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE, ..d },
            D3D12_RESOURCE_DESC { SampleDesc: DXGI_SAMPLE_DESC { Count: 2, Quality: 0 }, ..d },
        ] {
            assert!(!usable_depth(&bad, 1120, 624));
        }
    }

    #[test]
    fn daylight_compensates_dimmed_shadows_without_lifting_the_transition() {
        use super::daylight_levels;
        for ev in [3.0, 1.0, 0.0, -2.0] {
            assert_eq!(daylight_levels(ev), (0.01875, 2.0));
        }
        assert_eq!(daylight_levels(-6.0).0, 0.11);
        assert_eq!(daylight_levels(-7.0).0, 0.22);
        assert_eq!(daylight_levels(-8.0), (0.44, 1.75));
        assert_eq!(daylight_levels(-12.0), (0.44, 1.75));
    }

    #[test]
    fn metering_is_independent_of_the_floor_and_can_be_disabled() {
        use super::{DEFAULT_FLOOR, LEGACY_FLOOR, meter_levels};
        assert_eq!(meter_levels(DEFAULT_FLOOR, 3.0, true), (0.01875, 0.125));
        assert_eq!(meter_levels(0.0, 3.0, true), (0.0, 0.125));
        assert_eq!(meter_levels(LEGACY_FLOOR, 3.0, false), (0.0125, 0.0));
        assert_eq!(meter_levels(0.2, 2.0, false), (0.05, 0.0));
        assert_eq!(meter_levels(0.2, 2.0, true), (0.05, 0.25));
    }

    /// A mask row holds every cell of 2 x 2 stencil texels, four to a
    /// dword, and the largest stencil the buffer is for fits.
    #[test]
    fn mask_rows_cover_the_stencil() {
        for width in [1u32, 2, 7, 8, 9, 960, 1280, 1920, 2560, 3840, 4096] {
            let cells = width.div_ceil(2);
            assert!(super::mask_words(width) * 4 >= cells, "width {width}");
            assert!((super::mask_words(width) - 1) * 4 < cells, "width {width}");
        }
        let largest = u64::from(super::mask_words(4096)) * 4 * u64::from(4096u32.div_ceil(2));
        assert!(largest <= super::MASK_BYTES);
    }

    /// The screen's stencil is the one of the reflections' shape: play25's
    /// scene (1120 x 624, reflections 560 x 312) is, the 1024 x 1024 stencil
    /// read in the menus is not, nor one smaller than the reflections.
    #[test]
    fn the_screens_stencil_has_the_reflections_shape() {
        use super::screen_shaped;
        assert!(screen_shaped(1120, 624, (560, 312)));
        assert!(screen_shaped(1120, 624, (1120, 624)));
        assert!(screen_shaped(1921, 1081, (960, 540)));
        assert!(screen_shaped(3840, 2160, (1920, 1080)));
        assert!(!screen_shaped(1024, 1024, (560, 312)));
        assert!(!screen_shaped(560, 312, (1120, 624)));
        assert!(!screen_shaped(1120, 624, (0, 0)));
        assert!(!screen_shaped(2560, 1080, (960, 540)));
    }

    /// The stencil plane is viewed in the format of the texture's family,
    /// and only where the title's view is of the plane.
    #[test]
    fn stencil_views_by_family() {
        use windows::Win32::Graphics::Dxgi::Common::*;
        assert_eq!(
            super::stencil_view(DXGI_FORMAT_R32G8X24_TYPELESS, 22),
            Some(DXGI_FORMAT_X32_TYPELESS_G8X24_UINT)
        );
        assert_eq!(super::stencil_view(DXGI_FORMAT_R24G8_TYPELESS, 47), Some(DXGI_FORMAT_X24_TYPELESS_G8_UINT));
        assert_eq!(super::stencil_view(DXGI_FORMAT_R32G8X24_TYPELESS, 21), None);
        assert_eq!(super::stencil_view(DXGI_FORMAT_R24G8_TYPELESS, 22), None);
        assert_eq!(super::stencil_view(DXGI_FORMAT_R32_TYPELESS, 22), None);
    }
}
