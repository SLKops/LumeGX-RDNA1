//! A stand-in for the indirect light the title traces rays for, on a host
//! without ray tracing (no tier 1.1: AMD RDNA1, e.g. the RX 5700 XT).
//!
//! Ported from VIctory-RDNA1-Hybrid (`crates/victory-gpu/src/ambient.rs`,
//! GPL-3.0-or-later), whose notes follow. Where the stand-in can go, and in
//! which of the program's images, is beloooo's find (VIctory-Belobug-AMD,
//! 06031237, 4f45ab88, cd9f78ce, GPL-3.0-or-later), which puts a constant
//! there, shaded in creases from the scene's depth; the estimate from the
//! frame is VIctory-RDNA1-Hybrid's.
//!
//! Without host ray tracing the title's rays find nothing (`crate::rt`: its
//! programs with host queries are dropped). Its program that resolves the
//! diffuse light of its screen probes (`CS_ScreenProbes_TemporalResolve_*`)
//! then leaves the sky's light outdoors, nothing indoors (walls are black
//! where no lamp or sun reaches) and, in blocks of the picture's tiles, what
//! the probes' memory held. Right after that program the light is raised to
//! an estimate and bounded by a multiple of it.
//!
//! The estimate is worked out from the frame, so it follows the hour, the
//! room and its lamps by itself: the light the visible surfaces send out
//! (the title keeps it for its own screen traces:
//! `CS_CacheScreenSpaceRadiance`, the frame before) is averaged in 64x36
//! cells, and every point gets the mean of the cells weighted by the share
//! of its surroundings they cover, as a directional value (first-order
//! harmonics at 160x90 points, taken between them by depth).
//!
//! What it assumes: what is not on screen sends out what is (with a slow
//! mean of the last seconds, so that turning into a dark corner is not black
//! at once). No occlusion but the creases'.
//!
//! `LARP_AMBIENT`:
//! - unset: 0.12 of the estimate on a host without ray tracing (also when the
//!   title picks its own lighting without rays), off on one with it.
//! - `0`/`off`: the title's own output.
//! - a number: that share of the estimate (1: all of it).
//! - `constant:<level>`: the constant, as beloooo's fork has it.
//!
//! `LARP_AMBIENT_SHADE=<strength>,<radius in metres>` sets the creases.
//!
//! The air of a room is lit by the same probes: without rays they hold the
//! sky's light indoors too, a brown veil at sunset. `LARP_AMBIENT_AIR`
//! bounds what the air scatters by a multiple of the light around (unset:
//! as the title has it; VIctory-RDNA1-Hybrid's notes found 1.5 clears a
//! milky haze indoors).

use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use crate::host::{HostList, host};

/// Programs of the title the stand-in follows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    /// Resolves the diffuse light.
    Resolve,
    /// Keeps the light visible surfaces send out.
    Radiance,
    /// Adds the lamps' light to what the air scatters (the last program
    /// that writes that volume before it is summed up along the view).
    Air,
}

/// The program's part in this, by its name in the container.
pub(crate) fn role(container: &[u8]) -> Option<Role> {
    let has = |name: &[u8]| container.windows(name.len()).any(|w| w == name);
    if has(b"CS_ScreenProbes_TemporalResolve") {
        Some(Role::Resolve)
    } else if has(b"CS_CacheScreenSpaceRadiance") {
        Some(Role::Radiance)
    } else if has(b"CS_AccumulateLocalLightInscatteringVolume") {
        Some(Role::Air)
    } else {
        None
    }
}

/// Where the resolve writes the diffuse light (R9G9B9E5 as 32-bit integers)
/// and reads the scene's depth, and where the other writes the light of
/// visible surfaces: root parameter and place in its table, in dwords.
pub(crate) const LIGHT: (u8, u32) = (1, 176);
pub(crate) const DEPTH: (u8, u32) = (0, 464);
pub(crate) const RADIANCE: (u8, u32) = (1, 16);
/// Where the light the air scatters is.
pub(crate) const AIR: (u8, u32) = (1, 32);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Set {
    Off,
    Estimate(f32),
    Constant(f32),
}

/// `LARP_AMBIENT`; `unset` is what it is when it is not set.
fn parse(set: &str, unset: Set) -> Set {
    let set = set.trim();
    if set.is_empty() {
        return unset;
    }
    let number = |t: &str| t.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0);
    match set.strip_prefix("constant:") {
        Some(level) => number(level).map_or(Set::Off, Set::Constant),
        None => number(set).map_or(Set::Off, Set::Estimate),
    }
}

fn set() -> Set {
    static SET: OnceLock<Set> = OnceLock::new();
    *SET.get_or_init(|| {
        // (Until 2026-12-13 also off when the title picked its own lighting
        // without rays. On an RX 5700 XT, Series X profile: the bedroom at
        // 09:08 was then dark under a glare veil from the curtains and the
        // character near black; at 0.8 walls, bed and character were lit and
        // the veil gone. Shadows at noon downtown were filled instead of
        // black; the night deck kept its darks; a night terrace after a jump
        // from noon kept its lamps' contrast once a cut starts the means
        // again, `CUT`.)
        // 0.12 since 2026-12-15: at 0.8 the bedroom at 09:08 stood at an exposure
        // of 0.0012, a quarter of the view outdoors, and the phone's screen, a
        // fixed light, was black; at 0.1 the exposure is 0.014, the room lit as
        // before on screen and the phone read. A night terrace looks the same.
        let unset = if host_traces() { Set::Off } else { Set::Estimate(0.12) };
        let set = parse(&std::env::var("LARP_AMBIENT").unwrap_or_default(), unset);
        tracing::info!(
            ?set,
            "indirect light stand-in (LARP_AMBIENT: 0 off, a share of the estimate, or constant:<level>; on by \
             default where the host has no ray tracing)"
        );
        set
    })
}

/// Set when the title was made to pick its own lighting without rays
/// (the loader's `rt_fallback`). The stand-in no longer turns off for it:
/// the title's own indirect light was far too dark indoors (see [`set`]).
pub(crate) static TITLE_WITHOUT_RAYS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the host has ray tracing tier 1.1, which the title's rays need
/// (`crate::rt`).
pub(crate) fn host_traces() -> bool {
    let Some(host) = host() else {
        return false;
    };
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
    // SAFETY: a plain query into a struct of its size.
    let asked = unsafe {
        host.device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS5,
            (&raw mut options).cast(),
            size_of_val(&options) as u32,
        )
    };
    asked.is_ok() && options.RaytracingTier.0 >= D3D12_RAYTRACING_TIER_1_1.0
}

/// Whether the stand-in is on.
pub(crate) fn on() -> bool {
    set() != Set::Off
}

/// The most the air scatters, as a multiple of the light around
/// (`LARP_AMBIENT_AIR=<multiple>`; unset or 0: what the title has).
fn air() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = std::env::var("LARP_AMBIENT_AIR").unwrap_or_default();
        set.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0).unwrap_or(0.0)
    })
}

/// The limits on the room's light (`LARP_AMBIENT_LIMITS=<low>,<high>,<floor>`):
/// between `low` and `high` times its mean over about a minute, and no lower
/// than `floor` times the brightest that mean was lately. Defaults 0.6, 1.6,
/// 0.25; `0` turns the limits off.
fn limits() -> [f32; 3] {
    static SET: OnceLock<[f32; 3]> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = std::env::var("LARP_AMBIENT_LIMITS").unwrap_or_default();
        let mut limits = [0.6f32, 1.6, 0.25];
        if set.trim() == "0" {
            limits = [0.0, f32::MAX, 0.0];
        } else {
            for (to, v) in limits.iter_mut().zip(set.split(',')) {
                if let Ok(v) = v.trim().parse::<f32>() && v.is_finite() && v >= 0.0 {
                    *to = v;
                }
            }
        }
        tracing::info!(low = limits[0], high = limits[1], floor = limits[2], "indirect light stand-in: limits on the room's light (LARP_AMBIENT_LIMITS)");
        limits
    })
}

/// The most of what the title's program left that stays, as a multiple of
/// the stand-in's light there (`LARP_AMBIENT_MOST`, default 4; `0`: all of
/// it stays).
fn most() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = std::env::var("LARP_AMBIENT_MOST").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.0);
        let most = match set {
            Some(v) if v == 0.0 => f32::MAX,
            Some(v) => v,
            None => 4.0,
        };
        tracing::info!(most, "indirect light stand-in: the most of the title's own light kept, times the stand-in's (LARP_AMBIENT_MOST)");
        most
    })
}

/// The pixel program that draws the phone's screen (its G-buffer pass).
pub(crate) const PHONE_SHADER: &str = "909d7b7af414d9e0";
/// The phone's screen was drawn since the stand-in last measured (`crate::draw`).
pub(crate) static PHONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `screen=<x>` of the live settings: a trial factor for the phone's screen.
pub(crate) fn screen() -> Option<f32> {
    live().screen
}

/// Settings given while the game runs (`LARP_AMBIENT_LIVE=<file>`, read again every
/// quarter second): words of `key=value` on any lines, `level` (the share of the estimate),
/// `true` (`LARP_AMBIENT_TRUE`; 0 off), `own` (`LARP_AMBIENT_OWN`), `limits=<low>,<high>,<floor>`
/// (`0`: none) and `restart=<any number>`, which starts everything kept again when the
/// number changes. For trying settings without a start of the game each (2026-12-15:
/// four settings took four starts, eight minutes).
#[derive(Clone, Copy, Default)]
struct Live {
    level: Option<f32>,
    units: Option<f32>,
    own: Option<f32>,
    screen: Option<f32>,
    hold: bool,
    limits: Option<[f32; 3]>,
    restart: u32,
}

static LIVE_RESTART: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn live() -> Live {
    static PATH: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    let Some(path) = PATH.get_or_init(|| std::env::var_os("LARP_AMBIENT_LIVE").map(Into::into)) else {
        return Live::default();
    };
    static READ: Mutex<Option<(std::time::Instant, Live)>> = Mutex::new(None);
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, live)) = *read
        && at.elapsed() < std::time::Duration::from_millis(250)
    {
        return live;
    }
    let mut live = read.map(|r| r.1).unwrap_or_default();
    if let Ok(text) = std::fs::read_to_string(path) {
        live = Live::default();
        for word in text.split_whitespace() {
            let Some((key, value)) = word.split_once('=') else { continue };
            let number = value.parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0);
            match key {
                "level" => live.level = number.filter(|v| *v > 0.0),
                "true" => live.units = number,
                "own" => live.own = number,
                "screen" => live.screen = number.filter(|v| *v > 0.0),
                "hold" => live.hold = value != "0",
                "restart" => live.restart = value.parse().unwrap_or(0),
                "limits" if value == "0" => live.limits = Some([0.0, f32::MAX, 0.0]),
                "limits" => {
                    let v: Vec<f32> = value.split(',').filter_map(|v| v.parse().ok()).collect();
                    if let [low, high, floor] = v[..] {
                        live.limits = Some([low, high, floor]);
                    }
                }
                _ => {}
            }
        }
    }
    *read = Some((std::time::Instant::now(), live));
    live
}

/// The exposure the title last read back (`crate::copyback`), as bits; 0 none yet.
pub(crate) static EXPOSURE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// What the kept light is multiplied by to be in the scene's own units: with
/// `LARP_AMBIENT_TRUE=<units>`, 1 / (the title's exposure x units); unset, 1.
fn unexpose() -> f32 {
    static UNITS: OnceLock<f32> = OnceLock::new();
    let units = *UNITS.get_or_init(|| {
        std::env::var("LARP_AMBIENT_TRUE").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0)
    });
    let units = live().units.unwrap_or(units);
    let exposure = f32::from_bits(EXPOSURE.load(std::sync::atomic::Ordering::Relaxed));
    if units > 0.0 && exposure > 0.0 { 1.0 / (exposure.clamp(1e-5, 64.0) * units) } else { 1.0 }
}

/// How much of the stand-in's own light of the frame before is taken out of what it
/// measures, as the share of it a surface sends back (`LARP_AMBIENT_OWN`, default 0: none).
fn own() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        std::env::var("LARP_AMBIENT_OWN").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
    })
}

/// Strength and radius of the creases' shade.
fn shade() -> [f32; 2] {
    static SET: OnceLock<[f32; 2]> = OnceLock::new();
    *SET.get_or_init(|| {
        let mut shade = [1.0, 0.6];
        let set = std::env::var("LARP_AMBIENT_SHADE").unwrap_or_default();
        for (to, v) in shade.iter_mut().zip(set.split(',')) {
            if let Ok(v) = v.trim().parse() {
                *to = v;
            }
        }
        shade
    })
}

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=16, b0), DescriptorTable(SRV(t0)), DescriptorTable(UAV(u0)), UAV(u1), UAV(u2)"
#define CX 64
#define CY 36
#define CELLS (CX * CY)
#define PX 160
#define PY 90
#define CUT 8.0
// Frames the light around must stay past CUT before it counts as a new place.
#define CUT_FRAMES 240.0
cbuffer Set : register(b0) {
    float level; float constant; float strength; float radius;
    float near; float tan_y; uint width; uint height;
    float follow; float most; float air; float own;
    float swing_low; float swing_high; float floor_share; float unexpose;
};
Texture2D<float> depth : register(t0);
// Cells: the light they send out (then, at CELLS, the slow mean), from
// CELLS + 1 on where they are.
RWStructuredBuffer<float4> cells : register(u1);
// Three a point: red, green and blue, each a mean and a direction.
RWStructuredBuffer<float4> points : register(u2);
static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

// The point seen at a texel, in metres from the eye (x right, y up, z away).
float3 seen(int2 p, float2 size) {
    float d = depth.Load(int3(clamp(p, int2(0, 0), int2(size) - 1), 0));
    float z = min(near / max(d, 1e-7), 1000.0);
    float2 ndc = (float2(p) + 0.5) / size * 2.0 - 1.0;
    return float3(ndc.x * tan_y * size.x / size.y * z, -ndc.y * tan_y * z, z);
}

#ifdef KEEP
RWTexture2D<float3> radiance : register(u0);
[RootSignature(RS)]
[numthreads(8, 4, 1)]
void keep(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    radiance.GetDimensions(w, h);
    float3 sum = 0;
    float raw = 0;
    for (uint y = 0; y < 5; y++) for (uint x = 0; x < 5; x++) {
        uint2 p = uint2((float2(at.xy) + (float2(x, y) + 0.5) / 5.0) * float2(w, h) / float2(CX, CY));
        float3 c = max(radiance[p], 0.0);
        c = any(isnan(c)) || any(isinf(c)) ? 0.0 : c;
        // The title keeps this light times its exposure: back to the scene's own units
        // (LARP_AMBIENT_TRUE, a trial of 2026-12-15; 1 leaves it as kept).
        c *= unexpose;
        raw += dot(c / max(1.0, dot(c, LUMA) / 20.0), LUMA);
        // Less what the stand-in itself lit there the frame before (LARP_AMBIENT_OWN, a trial
        // of 2026-12-15: whether the light it adds raises the light it measures).
        c = max(c - own * level * cells[CELLS].rgb, 0.0);
        // Lamps and glints count, but not for everything.
        sum += c / max(1.0, dot(c, LUMA) / 20.0);
    }
    // (The fourth: what it sent out before the stand-in's own light was taken off, for the readout.)
    cells[at.y * CX + at.x] = float4(sum / 25.0, raw / 25.0);
}
[RootSignature(RS)]
[numthreads(1, 1, 1)]
void mean() {
    float3 sum = 0;
    float raw = 0;
    for (uint i = 0; i < CELLS; i++) { sum += cells[i].rgb; raw += cells[i].a; }
    // For the readout: this frame's mean as measured, and its brightness before the stand-in's own was taken off.
    cells[2 * CELLS + 3] = float4(sum / CELLS, raw / CELLS);
    float4 was = cells[CELLS];
    // A negative `follow`: everything kept starts again from this frame (LARP_AMBIENT_LIVE restart).
    bool restart = follow < 0.0;
    float f = abs(follow);
    if (restart) was.a = 0.0;
    float3 now = sum / CELLS;
    // Up as fast as it follows, down a quarter as fast: a look at the
    // floor or a wall for a while leaves the room as lit as it was.
    float rate = dot(now, LUMA) >= dot(was.rgb, LUMA) ? f : f * 0.25;
    float3 room = was.a > 0.0 ? lerp(was.rgb, now, rate) : now;
    // The limits (LARP_AMBIENT_LIMITS): the room's light stays between
    // `swing_low` and `swing_high` times its slow mean (about a minute), so
    // turning to the sky or to a dark wall moves it little; and no lower
    // than `floor_share` of the brightest the slow mean was lately (fading
    // over many minutes), so night and deep shade keep some light.
    float4 slow = cells[2 * CELLS + 1];
    float4 lately = cells[2 * CELLS + 2];
    if (restart) { slow.a = 0.0; lately.a = 0.0; }
    // A cut: the light around more than CUT times brighter or darker than
    // its slow mean is a new place or time (a jump from noon to night is some
    // hundred times; a turn to the sky or a dark wall a few), not a look
    // away: everything kept starts again from now. (2026-12-13: after the
    // clock jumped from 12:00 to 22:00 the floor below, a quarter of noon,
    // lit a night terrace like an overcast day.)
    float ln = dot(now, LUMA);
    float lw = slow.a > 0.0 ? dot(slow.rgb, LUMA) : ln;
    // Only when it stays so for CUT_FRAMES: at night one lit sign entering or
    // leaving the picture is more than CUT times, and cut at once it left
    // the same spot lit with the sign in view and black without it
    // (recording of 2026-12-14). Until then the limits below hold the light
    // near its slow mean. The count rides in the room cell's fourth value.
    bool past = max(ln, 1e-6) > CUT * max(lw, 1e-6) || max(lw, 1e-6) > CUT * max(ln, 1e-6);
    // (`follow` 0: held as it is, the count too.)
    float held = f == 0.0 ? max(was.a - 1.0, 0.0) : (past ? max(was.a - 1.0, 0.0) + 1.0 : 0.0);
    if (held > CUT_FRAMES) {
        held = 0.0;
        room = now;
        slow.a = 0.0;
        lately.a = 0.0;
    }
    float3 s = slow.a > 0.0 ? lerp(slow.rgb, room, f * 0.03) : room;
    float ls = dot(s, LUMA);
    float3 r = lately.a > 0.0 ? lately.rgb : s;
    r = ls >= dot(r, LUMA) ? lerp(r, s, f * 0.25) : lerp(r, s, f * 0.002);
    cells[2 * CELLS + 1] = float4(s, 1.0);
    cells[2 * CELLS + 2] = float4(r, 1.0);
    float lr = dot(room, LUMA);
    float lo = max(swing_low * ls, floor_share * dot(r, LUMA));
    float hi = max(swing_high * ls, lo);
    if (lr < lo) {
        // Too dark: as bright as the floor, in the room's own colour where
        // it has one, else in the slow mean's.
        float3 tint = lr > 1e-6 ? room : (ls > 1e-6 ? s : r);
        room = tint * (lo / max(dot(tint, LUMA), 1e-6));
    } else if (lr > hi) {
        room *= hi / lr;
    }
    cells[CELLS] = float4(room, 1.0 + held);
}
#endif

#ifdef PLACE
[RootSignature(RS)]
[numthreads(8, 4, 1)]
void place(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    float3 p = seen(int2((float2(at.xy) + 0.5) * size / float2(CX, CY)), size);
    cells[CELLS + 1 + at.y * CX + at.x] = float4(p, p.z * p.z);
}
#endif

#ifdef GATHER
[RootSignature(RS)]
[numthreads(8, 2, 1)]
void gather(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    float3 p = seen(int2((float2(at.xy) + 0.5) * size / float2(PX, PY)), size);
    float r2 = 0.25 + 0.0025 * p.z * p.z;
    float whole = 0;
    float3 toward = 0, light = 0, red = 0, green = 0, blue = 0;
    for (uint i = 0; i < CELLS; i++) {
        float4 c = cells[CELLS + 1 + i];
        float3 L = cells[i].rgb;
        float3 d = c.xyz - p;
        float dd = dot(d, d);
        float w = c.w / (dd + r2);
        float3 dir = d / sqrt(dd + 0.25 * r2);
        whole += w;
        toward += w * dir;
        light += w * L;
        red += w * L.r * dir;
        green += w * L.g * dir;
        blue += w * L.b * dir;
    }
    whole = max(whole, 1e-6);
    light /= whole;
    toward /= whole;
    uint at0 = (at.y * PX + at.x) * 3;
    points[at0] = float4(red / whole - light.r * toward, light.r);
    points[at0 + 1] = float4(green / whole - light.g * toward, light.g);
    points[at0 + 2] = float4(blue / whole - light.b * toward, light.b);
}
#endif

#ifdef AIR
RWTexture3D<float3> scattered : register(u0);
// No more than a multiple of the light around: of the room as the last
// seconds showed it, and of the surface seen in this direction (towards a
// window the air outside may be as bright as the sky is).
[RootSignature(RS)]
[numthreads(8, 8, 2)]
void clear_air(uint3 at : SV_DispatchThreadID) {
    uint w, h, d;
    scattered.GetDimensions(w, h, d);
    if (at.x >= w || at.y >= h || at.z >= d) return;
    uint2 q = min(uint2((float2(at.xy) + 0.5) / float2(w, h) * float2(PX, PY)), uint2(PX - 1, PY - 1));
    uint at0 = (q.y * PX + q.x) * 3;
    float3 seen_there = float3(points[at0].w, points[at0 + 1].w, points[at0 + 2].w);
    float far = float(at.z) / float(d);
    float cap = air * lerp(dot(cells[CELLS].rgb, LUMA), dot(seen_there, LUMA), far);
    float3 c = scattered[at];
    float has = dot(c, LUMA);
    if (has > cap) scattered[at] = c * (cap / has);
}
#endif

#ifdef RAISE
RWTexture2D<uint> light : register(u0);
float3 unpack(uint v) {
    return float3(v & 511, (v >> 9) & 511, (v >> 18) & 511) * exp2(float(v >> 27) - 24.0);
}
uint pack(float3 c) {
    c = clamp(c, 0.0, 65408.0);
    float top = max(c.r, max(c.g, c.b));
    int e = clamp(int(floor(log2(max(top, 1e-9)))) + 16, 0, 31);
    float scale = exp2(float(24 - e));
    if (top * scale >= 511.5) { e = min(e + 1, 31); scale = exp2(float(24 - e)); }
    uint3 m = min(uint3(c * scale + 0.5), 511u);
    return m.r | (m.g << 9) | (m.b << 18) | (uint(e) << 27);
}
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void raise(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    if (at.x >= width || at.y >= height) return;
    int2 p = int2(at.xy);
    float3 c = seen(p, size);
    float3 l = seen(p + int2(-1, 0), size), r = seen(p + int2(1, 0), size);
    float3 u = seen(p + int2(0, -1), size), d = seen(p + int2(0, 1), size);
    float3 dx = abs(l.z - c.z) < abs(r.z - c.z) ? c - l : r - c;
    float3 dy = abs(u.z - c.z) < abs(d.z - c.z) ? c - u : d - c;
    float3 n = normalize(cross(dy, dx) + float3(0, 0, -1e-9));
    if (dot(n, c) > 0.0) n = -n;
    // How open it is (as in beloooo's cd9f78ce).
    float open = 1.0;
    float px = min(radius * size.y / (2.0 * tan_y * c.z), 128.0);
    float noise = frac(52.9829189 * frac(dot(float2(p), float2(0.06711056, 0.00583715))));
    if (strength > 0.0 && px >= 1.5 && c.z < 400.0) {
        float sum = 0.0;
        const int N = 12;
        for (int i = 0; i < N; i++) {
            float a = i * 2.399963 + noise * 6.2831853;
            float2 o = float2(cos(a), sin(a)) * (sqrt((i + 0.5) / N) * px);
            float3 v = seen(p + int2(round(o)), size) - c;
            float vv = dot(v, v);
            float over = dot(v, n) - 0.004 * c.z - 0.005;
            sum += max(over, 0.0) / sqrt(vv + 1e-6) * saturate(1.0 - vv / (radius * radius));
        }
        open = saturate(1.0 - strength * 2.0 * sum / N);
    }
    float3 found;
    if (constant > 0.0) {
        found = float3(1.0, 0.98, 0.94) * constant * open;
        light[p] = pack(found);
        return;
    }
    // Between the four points around, those at its own depth first; which
    // four is dithered a little.
    float2 g = (float2(p) + 0.5) / size * float2(PX, PY) - 0.5 + (noise - 0.5) * 0.5;
    int2 g0 = int2(floor(g));
    float2 f = g - float2(g0);
    float4 sr = 0, sg = 0, sb = 0;
    float sum = 0;
    for (int k = 0; k < 4; k++) {
        int2 q = clamp(g0 + int2(k & 1, k >> 1), int2(0, 0), int2(PX, PY) - 1);
        float z = seen(int2((float2(q) + 0.5) * size / float2(PX, PY)), size).z;
        float2 b = float2(k & 1 ? f.x : 1 - f.x, k >> 1 ? f.y : 1 - f.y);
        float w = (b.x * b.y + 1e-3) / (0.02 + abs(z - c.z) / c.z);
        uint at0 = (q.y * PX + q.x) * 3;
        sr += w * points[at0];
        sg += w * points[at0 + 1];
        sb += w * points[at0 + 2];
        sum += w;
    }
    float3 all = float3(sr.w, sg.w, sb.w) / sum;
    found = all + 1.2 * float3(dot(sr.xyz, n), dot(sg.xyz, n), dot(sb.xyz, n)) / sum;
    found = clamp(found, 0.2 * all, 2.5 * all);
    // No darker than most of the room's light as the last seconds showed
    // it: what is on screen alone is all floor when looking down.
    float3 room = cells[CELLS].rgb;
    found = max(lerp(found, room, ROOM_SHARE), 0.6 * room) * level * open;
    float3 was = unpack(light[p]);
    // What the program left counts as far as it can be true: the sky's light
    // outdoors, not the blocks of other memory.
    float top = max(dot(found, LUMA) * most, 1e-6);
    float has = dot(was, LUMA);
    was *= min(1.0, top / max(has, 1e-6));
    light[p] = pack(max(was, found));
}
#endif
"#;

/// Bytes of the cells' buffer and of the points'.
const CELLS: u64 = 64 * 36;
const CELL_BYTES: u64 = (2 * CELLS + 4) * 16;
const POINT_BYTES: u64 = 160 * 90 * 48;

struct Pass {
    root: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    mean: ID3D12PipelineState,
    place: ID3D12PipelineState,
    gather: ID3D12PipelineState,
    raise: ID3D12PipelineState,
    air: ID3D12PipelineState,
    cells: ID3D12Resource,
    points: ID3D12Resource,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

/// `source` compiled by `D3DCompile` at `entry` for `target`.
fn compile(source: &str, entry: windows::core::PCSTR, target: windows::core::PCSTR) -> windows::core::Result<Vec<u8>> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call; out pointers ours.
    let compiled = unsafe {
        D3DCompile(source.as_ptr().cast(), source.len(), s!("ambient"), None, None, entry, target, 0, 0, &mut code, Some(&mut errors))
    };
    let bytes = |b: &ID3DBlob| {
        // SAFETY: the blob's own bytes.
        unsafe { std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()) }.to_vec()
    };
    if let Err(e) = compiled {
        if let Some(errors) = &errors {
            tracing::warn!("indirect light stand-in: a pass did not compile: {}", String::from_utf8_lossy(&bytes(errors)));
        }
        return Err(e);
    }
    code.as_ref().map(bytes).ok_or_else(windows::core::Error::empty)
}

/// How much of a place's light is the room's, as the last seconds showed
/// it, rather than of the surfaces on screen around it (`LARP_AMBIENT_ROOM`,
/// 0 to 1, default 0.9): more holds the light steadier as the view turns.
/// (2026-12-14, bedroom with the camera turning: the character's brightness
/// varied by 22% at 0.2, 13% at 0.9; 42% without the stand-in.)
fn room_share() -> f32 {
    static SHARE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SHARE.get_or_init(|| {
        let share = std::env::var("LARP_AMBIENT_ROOM")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map_or(0.9, |v| v.clamp(0.0, 1.0));
        tracing::info!(share, "ambient: the room's share of the light (LARP_AMBIENT_ROOM)");
        share
    })
}

fn make(device: &ID3D12Device, buffer: impl Fn(u64) -> Option<ID3D12Resource>) -> windows::core::Result<Pass> {
    let mut root: Option<ID3D12RootSignature> = None;
    let mut pipeline = |part: &str, entry| -> windows::core::Result<ID3D12PipelineState> {
        let code = compile(&format!("#define {part}\n#define ROOM_SHARE {:.3}\n{SOURCE}", room_share()), entry, s!("cs_5_1"))?;
        // SAFETY: the root signature is inside the shader; plain creations.
        unsafe {
            if root.is_none() {
                root = Some(device.CreateRootSignature(0, &code)?);
            }
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            device.CreateComputePipelineState(&desc)
        }
    };
    let keep = pipeline("KEEP", s!("keep"))?;
    let mean = pipeline("KEEP", s!("mean"))?;
    let place = pipeline("PLACE", s!("place"))?;
    let gather = pipeline("GATHER", s!("gather"))?;
    let raise = pipeline("RAISE", s!("raise"))?;
    let air = pipeline("AIR", s!("clear_air"))?;
    let made = |bytes| buffer(bytes).ok_or_else(windows::core::Error::empty);
    Ok(Pass {
        root: root.ok_or_else(windows::core::Error::empty)?,
        keep,
        mean,
        place,
        gather,
        raise,
        air,
        cells: made(CELL_BYTES)?,
        points: made(POINT_BYTES)?,
    })
}

fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        let host = host()?;
        make(&host.device, |bytes| host.uav_buffer(crate::hostmem::Pool::Bind, bytes))
            .inspect_err(|e| tracing::warn!(error = %e, "no stand-in for the indirect light"))
            .ok()
    })
    .as_ref()
}

fn uav_barrier(list: &ID3D12GraphicsCommandList) {
    let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
    // SAFETY: an open list; the barrier names no resource.
    unsafe { list.ResourceBarrier(&[barrier]) };
}

/// Whether the light of a frame has been kept: the estimate has something
/// to begin with.
static KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the passes read and write, as views in the heap the list has set.
pub(crate) struct Views {
    /// The image the title's program just wrote.
    pub(crate) image: D3D12_GPU_DESCRIPTOR_HANDLE,
    /// The scene's depth, for [`Role::Resolve`].
    pub(crate) depth: D3D12_GPU_DESCRIPTOR_HANDLE,
    /// The size of the image, and how many slices it has.
    pub(crate) size: [u32; 2],
    pub(crate) slices: u32,
}

/// After the title's program of that role, in `list` with the program's view
/// heap set. Replaces the list's compute root signature and pipeline; false
/// if it recorded nothing.
pub(crate) fn after(list: &HostList, role: Role, views: &Views) -> bool {
    use std::sync::atomic::Ordering;
    let Some(pass) = pass() else {
        return false;
    };
    let (level, constant) = match set() {
        Set::Off => return false,
        Set::Estimate(level) => (live().level.unwrap_or(level), 0.0f32),
        Set::Constant(level) => (0.0, level),
    };
    if role != Role::Radiance && constant == 0.0 && !KEPT.load(Ordering::Relaxed) {
        return false;
    }
    if role == Role::Air && (constant > 0.0 || air() == 0.0) {
        return false;
    }
    static SAID: Mutex<u32> = Mutex::new(0);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if *said < 4 {
            *said += 1;
            tracing::info!(?role, size = ?views.size, level, constant, "a stand-in for the indirect light");
        }
    }
    list.keep(&pass.cells);
    list.keep(&pass.points);
    let [strength, radius] = shade();
    let floats = [level, constant, strength, radius, 0.1, 0.45];
    let mut words = [0u32; 16];
    for (to, v) in words.iter_mut().zip(floats) {
        *to = v.to_bits();
    }
    words[6] = views.size[0];
    words[7] = views.size[1];
    // Negative for one frame when a restart is asked for ([`live`]).
    // Also through the first frames the stand-in runs in: what a load shows (6 to 7 where the
    // room then reads 0.5, 2026-12-15) began the slow means and held the room up.
    static FRAMES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let early = role == Role::Radiance && FRAMES.fetch_add(1, Ordering::Relaxed) < 120;
    let restart = role == Role::Radiance && (LIVE_RESTART.swap(live().restart, Ordering::Relaxed) != live().restart || early);
    // With the phone up (`hold=1` of the live settings, a trial of 2026-12-15) nothing kept
    // moves: its close-up of a hand and a wall is not the room.
    let phone = role == Role::Radiance && PHONE.swap(false, Ordering::Relaxed) && live().hold;
    words[8] = (if restart { -0.04f32 } else if phone { 0.0 } else { 0.04f32 }).to_bits();
    words[9] = most().to_bits();
    words[10] = air().to_bits();
    words[11] = live().own.unwrap_or_else(own).to_bits();
    let [low, high, floor] = live().limits.unwrap_or_else(limits);
    words[12] = low.to_bits();
    words[13] = high.to_bits();
    words[14] = floor.to_bits();
    words[15] = unexpose().to_bits();
    let l = &list.list;
    // SAFETY: an open list with the heap of the views set; the title's
    // program has just used both views, so their textures are in the states
    // these views need; buffers the list keeps.
    unsafe {
        uav_barrier(l);
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, 16, words.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, views.depth);
        l.SetComputeRootDescriptorTable(2, views.image);
        l.SetComputeRootUnorderedAccessView(3, pass.cells.GetGPUVirtualAddress());
        l.SetComputeRootUnorderedAccessView(4, pass.points.GetGPUVirtualAddress());
        let run = |pso: &ID3D12PipelineState, x, y, z| {
            l.SetPipelineState(pso);
            l.Dispatch(x, y, z);
            uav_barrier(l);
        };
        match role {
            Role::Radiance => {
                run(&pass.keep, 8, 9, 1);
                run(&pass.mean, 1, 1, 1);
                KEPT.store(true, Ordering::Relaxed);
                said(list, pass, level);
            }
            Role::Air => run(&pass.air, views.size[0].div_ceil(8), views.size[1].div_ceil(8), views.slices.div_ceil(2)),
            Role::Resolve => {
                if constant == 0.0 {
                    run(&pass.place, 8, 9, 1);
                    run(&pass.gather, 20, 45, 1);
                }
                run(&pass.raise, views.size[0].div_ceil(8), views.size[1].div_ceil(8), 1);
            }
        }
    }
    true
}

/// The stand-in's own numbers, said once in `LARP_SAY_AMBIENT=<frames>` frames
/// (2026-12-15: whether the light it adds raises the light it measures, which
/// the exposure the title settles on only shows from afar): the room's light
/// as it is used, its slow mean, the brightest that was lately, and this
/// frame's measure with its brightness before the stand-in's own light was
/// taken off. Read back from the copy the call before made, so some frames old.
fn said(list: &HostList, pass: &Pass, level: f32) {
    static EVERY: OnceLock<u64> = OnceLock::new();
    let every = *EVERY.get_or_init(|| std::env::var("LARP_SAY_AMBIENT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0));
    if every == 0 {
        return;
    }
    struct Read(ID3D12Resource, u64);
    // SAFETY: D3D12 objects are free-threaded.
    unsafe impl Send for Read {}
    static READ: Mutex<Option<Read>> = Mutex::new(None);
    const BYTES: u64 = 5 * 16;
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    if read.is_none() {
        let Some(host) = host() else { return };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: BYTES,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let mut buffer: Option<ID3D12Resource> = None;
        // SAFETY: plain creation.
        let made = unsafe {
            host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer)
        };
        let Some(buffer) = buffer.filter(|_| made.is_ok()) else { return };
        *read = Some(Read(buffer, 0));
    }
    let Some(Read(buffer, calls)) = read.as_mut() else { return };
    *calls += 1;
    if *calls % every != 0 {
        return;
    }
    if *calls > every {
        let mut at = std::ptr::null_mut();
        // SAFETY: a readback buffer of ours, read whole; what a list still to run copies
        // into it meanwhile is only a newer value.
        unsafe {
            if buffer.Map(0, None, Some(&mut at)).is_ok() && !at.is_null() {
                let v: [[f32; 4]; 5] = std::ptr::read_unaligned(at.cast());
                buffer.Unmap(0, None);
                let luma = |c: &[f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                tracing::info!(
                    level,
                    room = luma(&v[0]),
                    slow = luma(&v[1]),
                    lately = luma(&v[2]),
                    measured = luma(&v[3]),
                    before_own = v[3][3],
                    "indirect light stand-in: its own numbers (brightness; LARP_SAY_AMBIENT)"
                );
            }
        }
    }
    list.keep(&*buffer);
    let l = &list.list;
    let turn = |from, to| D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer the barrier does not release (ManuallyDrop).
                pResource: unsafe { std::mem::transmute_copy(&pass.cells) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
        ..Default::default()
    };
    // SAFETY: an open list that keeps both buffers; the cells are in unordered access
    // from the dispatches just recorded, and are put back.
    unsafe {
        l.ResourceBarrier(&[turn(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        l.CopyBufferRegion(&*buffer, 0, &pass.cells, CELLS * 16, 16);
        l.CopyBufferRegion(&*buffer, 16, &pass.cells, (2 * CELLS + 1) * 16, 48);
        l.ResourceBarrier(&[turn(D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings() {
        let unset = Set::Estimate(0.8);
        assert_eq!(parse("", unset), unset);
        assert_eq!(parse("", Set::Off), Set::Off);
        assert_eq!(parse("off", unset), Set::Off);
        assert_eq!(parse("0", unset), Set::Off);
        assert_eq!(parse("0.8", Set::Off), Set::Estimate(0.8));
        assert_eq!(parse("constant:0.3", unset), Set::Constant(0.3));
        assert_eq!(parse("constant:nan", unset), Set::Off);
    }

    #[test]
    fn roles_by_name() {
        assert_eq!(role(b"..CS_ScreenProbes_TemporalResolve_a911b49c_Wrapped.."), Some(Role::Resolve));
        assert_eq!(role(b"..CS_CacheScreenSpaceRadiance_eed2fc35.."), Some(Role::Radiance));
        assert_eq!(role(b"CS_AccumulateLocalLightInscatteringVolume_7e2f5eef"), Some(Role::Air));
        assert_eq!(role(b"CS_TemporalResolve"), None);
    }

    /// Every pass compiles with the system's compiler.
    #[test]
    fn the_passes_compile() {
        for (part, entry) in [
            ("KEEP", s!("keep")),
            ("KEEP", s!("mean")),
            ("PLACE", s!("place")),
            ("GATHER", s!("gather")),
            ("RAISE", s!("raise")),
            ("AIR", s!("clear_air")),
        ] {
            compile(&format!("#define {part}\n#define ROOM_SHARE 0.9\n{SOURCE}"), entry, s!("cs_5_1")).expect(part);
        }
    }
}
