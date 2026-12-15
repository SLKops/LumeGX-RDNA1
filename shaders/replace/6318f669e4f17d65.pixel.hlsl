// 6318f669e4f17d65, pixel: PS_CompositeNMB, the full-screen composite (vertex 7affbd5bbaa830f3). Scene over
// a premultiplied layer, two screen-space colour gradients, an optional blurred blend, exposure, tint,
// then either the LUT tone path (local tone scale, jittered bloom, curve, four 3-D LUTs) or the filmic
// curve with eye adaptation, then vignette, sRGB encode, a rod-response tint, a lens texture and dither.
// Written from the console listing; byte offsets in comments are its constants (C = table B +0x540).
//
// Interface (the translation's): user data b0 space0, 12 dwords (dword 8 table A, dword 9 table B);
// t252 and t253 space1; immediate samplers s0 (point), s1 (linear, mip point), s2 (trilinear), clamped.
// In: SV_Position (xy), TEXCOORD0 (xy uv, z exposure), TEXCOORD1 (x adapted level). Out: SV_Target0.

#include "view_heap_layout.hlsli"

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };

ByteAddressBuffer t_lists  : register(t252, space1);
ByteAddressBuffer t_shifts : register(t253, space1);

SamplerState s_point  : register(s0, space0);
SamplerState s_linear : register(s1, space0);
SamplerState s_tri    : register(s2, space0);

// A table's list starts on a dword of t252 (the table dword is its byte offset times 8), so the word of the
// view at byte o of table B is dword (tb >> 5) + (o >> 5): table B's 43 words are read once, in a block.
static uint4 lb[11];
void read_lists(uint tb)
{
    [unroll] for (uint k = 0; k < 10; k++) lb[k] = t_lists.Load4(((tb >> 5) + 4 * k) << 2);
    lb[10] = uint4(t_lists.Load3(((tb >> 5) + 40) << 2), 0);   // words 40-42, the last of the table
}
static const uint TB = 0xffffffffu;   // names table B in the view helpers
uint list_word(uint t, uint o)
{
    if (t == TB) return lb[o >> 7][(o >> 5) & 3];
    return t_lists.Load(((t + o) >> 5) << 2);
}
uint view_slot(uint t, uint o) { return min(list_word(t, o), NULL_SLOT); }

struct Raw { ByteAddressBuffer b; uint base; };

// A raw view: base is the slot's shift, or the heap view's byte offset.
Raw raw_view(uint t, uint o)
{
    uint w = list_word(t, o);
    bool heap = (w >> 31) != 0;
    Raw r;
    r.b = ResourceDescriptorHeap[min(heap ? HEAP_VIEW_SLOT : w, NULL_SLOT)];
    r.base = heap ? (w << 4) : t_shifts.Load(min(w, 2097151u) << 2);
    return r;
}
// A constant view: base 0 of its slot, or the heap view's byte offset.
Raw cb_view(uint t, uint o)
{
    uint w = list_word(t, o);
    bool heap = (w >> 31) != 0;
    Raw r;
    r.b = ResourceDescriptorHeap[min(heap ? HEAP_VIEW_SLOT : w, NULL_SLOT)];
    r.base = heap ? (w << 4) : 0u;
    return r;
}
uint   ld1(Raw r, uint off) { return r.b.Load(r.base + off); }
float  ldf(Raw r, uint off) { return asfloat(r.b.Load(r.base + off)); }
float2 ldf2(Raw r, uint off) { return asfloat(r.b.Load2(r.base + off)); }
float4 ldf4(Raw r, uint off) { return asfloat(r.b.Load4(r.base + off)); }

Texture1D<float4>      tex1(uint t, uint o) { return ResourceDescriptorHeap[view_slot(t, o)]; }
Texture2D<float4>      tex2(uint t, uint o) { return ResourceDescriptorHeap[view_slot(t, o)]; }
Texture3D<float4>      tex3(uint t, uint o) { return ResourceDescriptorHeap[view_slot(t, o)]; }
Texture2DArray<float4> tex2a(uint t, uint o) { return ResourceDescriptorHeap[view_slot(t, o)]; }
Buffer<float4>         tbuf(uint t, uint o) { return ResourceDescriptorHeap[view_slot(t, o)]; }

float med3(float a, float b, float c) { return max(min(a, b), min(max(a, b), c)); }
float sgn(float x) { return (x < 0.0f || x > 0.0f) ? (x < 0.0f ? -1.0f : 1.0f) : 0.0f; }
float luma(float3 c) { return mad(asfloat(0x3d93a92au), c.b, mad(asfloat(0x3e59999au), c.r, asfloat(0x3f372474u) * c.g)); }

// Table B offsets.
#define B_EXPOBUF  0x000u   // typed: x, y adaptation weights
#define B_FILMIC   0x020u   // typed: two curve rows
#define B_DOFCB    0x060u   // raw: depth LUT blend
#define B_GRADTEX  0x080u   // 5x1 texels: gradient and tone keys
#define B_VIGTEX   0x0a0u
#define B_LUT2     0x0c0u
#define B_BLOOM    0x100u
#define B_OVER     0x140u
#define B_EVLUT    0x1c0u
#define B_LUT0     0x240u
#define B_CURVE    0x2c0u
#define B_LUT1     0x300u
#define B_LOCAL2D  0x3a0u
#define B_LUT3     0x3e0u
#define B_DEPTH    0x400u
#define B_LENS     0x420u
#define B_DOFMASK  0x460u
#define B_BLUR     0x480u
#define B_LOCAL3D  0x4a0u
#define B_SCENE    0x4c0u
#define B_JITTER   0x4e0u
#define B_OUTCB    0x500u
#define B_JITCB    0x520u
#define B_CONST    0x540u
// Table A offsets.
#define A_EXPO     0x080u   // raw: exposure scale
#define A_FRAME    0x0c0u   // raw: +0x5f0 frame index
#define A_NOISE    0x2a0u   // 64x64x32 blue noise

// Radial falloff (0x250-0x28c): an ease curve of the scaled squared distance.
float falloff(Raw c, float2 uv)
{
    float4 k0 = ldf4(c, 0x250);
    float4 m = ldf4(c, 0x270);
    float4 k1 = ldf4(c, 0x280);
    float2 d = uv - k0.xy;
    float a = mad(m.y, d.y, m.x * d.x) * k0.z;
    float b = mad(m.w, d.y, m.z * d.x) * k0.w;
    float s = max(0.0f, k1.w * mad(a, a, mad(b, b, -k1.x)));
    float e;
    if (1.0f > s) e = 1.0f - exp2(-10.0f * s);
    else e = ((s - 1.0f) > 0.0f ? exp2(10.0f * (s - 2.0f)) : 0.0f) + asfloat(0x3f7f8034u);
    return e;
}

// The exposure value of a luminance (0x380-0x40c).
float ev_of(Raw c, uint tb, bool measured, float l)
{
    float v;
    if (measured) {
        v = log2(ldf(c, 0x400) * (1.0f / max(asfloat(0x358637bdu), l)));
        float t;
        if (ld1(c, 0x40c) != 0u) {
            t = ldf(c, 0x408);
        } else {
            float4 r = ldf4(c, 0x3f0);
            float u = (med3(v, r.x, r.y) - r.x) * (1.0f / (r.y - r.x));
            t = med3(tex1(tb, B_EVLUT).SampleLevel(s_linear, u, 0).x, r.z, r.w);
        }
        v = mad(ldf(c, 0x404), t, v);
    } else {
        float4 k = ldf4(c, 0x380);
        float k3 = ldf(c, 0x390);
        v = mad(k.y, log2(k.w + l) * asfloat(0x3f317218u), k.z + mad(k3, l, -10.0f));
    }
    float4 r = ldf4(c, 0x420);
    v = med3(v, r.x, r.y);
    v = mad(r.w * abs(v), sgn(v), v) + r.z;
    return med3(v, r.x, r.y);
}

// One channel of the output curve (0x500-0x544): linear outside [lo, hi], a 1-D texture inside.
float out_curve(Raw c, Texture1D<float4> t, float4 r, float2 k, float x)
{
    if (x < r.x) return mad(ldf(c, 0x540), x - r.x, r.z);
    if (x > r.y) return mad(ldf(c, 0x544), x - r.y, r.w);
    return t.SampleLevel(s_linear, mad(k.x, x, k.y), 0).x;
}

// Gradient key colours: max(floor, scale * texel channel + base) per key.
float3 key(float s, float t, float3 base, float fl) { return max(fl, mad(s, t, base)); }

float4 main(float4 pos : SV_Position, float4 tc0 : TEXCOORD0, float tc1 : TEXCOORD1) : SV_Target0
{
    uint ta = ud[2].x, tb = ud[2].y;
    read_lists(tb);
    float2 uv = tc0.xy;
    float expo = tc0.z;
    Raw c = cb_view(TB, B_CONST);

    bool lut_path = ld1(c, 0x514) != 0u;
    bool measured = ld1(c, 0x410) != 0u;

    float depth = tex2(TB, B_DEPTH).SampleLevel(s_point, uv, 0).x;
    float4 dz = ldf4(c, 0x000);
    float lin = dz.z * (1.0f / (dz.w + 1.0f - depth));

    float3 scene = tex2(TB, B_SCENE).Sample(s_linear, uv).rgb;
    float4 over = tex2(TB, B_OVER).SampleLevel(s_tri, uv, 0);
    float3 col = mad(1.0f - over.a, scene, over.rgb);

    // Two three-key gradients, along y then along x (0x290-0x31c, texels 2 and 3).
    Texture2D<float4> keys = tex2(TB, B_GRADTEX);

    float fl = ldf(c, 0x320);
    float4 g0 = ldf4(c, 0x290), g1 = ldf4(c, 0x2a0), g2 = ldf4(c, 0x2b0), g3 = ldf4(c, 0x2c0);
    float4 g4 = ldf4(c, 0x2d0), g5 = ldf4(c, 0x2e0), g6 = ldf4(c, 0x2f0), g7 = ldf4(c, 0x300);
    float4 g8 = ldf4(c, 0x310);

    float3 t2 = keys.Load(int3(2, 0, 0)).rgb;
    float ya = saturate(g0.w + saturate(g3.y * uv.y));
    float yb = saturate(saturate(g3.x * saturate(uv.y - g1.w)) - g2.w);
    float3 p = key(g3.z, t2.x, g0.xyz, fl);
    float3 q = key(g3.w, t2.y, g1.xyz, fl);
    float3 r = key(g4.x, t2.z, g2.xyz, fl);
    q = mad(g8.z, mad(r + p, 0.5f, -q), q);
    float3 lo = mad(q - p, ya, p);
    float3 hi = mad(r - q, yb, q);
    float3 gy = mad(hi - lo, uv.y, lo);

    float3 t3 = keys.Load(int3(3, 0, 0)).rgb;
    float xa = saturate(g5.x + saturate(g7.z * uv.x));
    float xb = saturate(saturate(g7.y * saturate(uv.x - g6.x)) - g7.x);
    p = key(g7.w, t3.x, g4.yzw, fl);
    q = key(g8.x, t3.y, g5.yzw, fl);
    r = key(g8.y, t3.z, g6.yzw, fl);
    q = mad(g8.w, mad(r + p, 0.5f, -q), q);
    lo = mad(q - p, xa, p);
    hi = mad(r - q, xb, q);
    float3 gx = mad(hi - lo, uv.x, lo);

    col = ((gy * col) * gx);

    // Radial falloff, shared by the blur blend and the tint.
    float4 tint = ldf4(c, 0x260);
    bool radial = asuint(tint.w) != 0u;
    float fall = radial ? tint.w * falloff(c, uv) : 0.0f;

    float2 bl = ldf2(c, 0x050);
    if (asuint(bl.x) != 0u) {
        float w = saturate(mad(saturate(fall), bl.y, bl.x));
        float3 blur = tex2(TB, B_BLUR).Sample(s_linear, uv).rgb;
        col = mad(blur - col, w, col);
    }

    float ex = ldf(raw_view(ta, A_EXPO), 0);
    col *= ex;
    float lum = luma(col);
    float dim = 0.04f * (1.0f / (lum + 0.04f));

    float3 tcol = col;
    if (radial) tcol = mad(mad(tint.xyz, col, -col), fall, col);

    // Blue noise (table A): the texel at (x, y) feeds the bloom jitter and the dither (pixel centres are
    // positive, so the console's signed and unsigned conversions agree).
    uint slice = ld1(raw_view(ta, A_FRAME), 0x5f0) & 31u;
    uint2 ip = uint2(pos.xy) & 63u;
    Texture2DArray<float4> noise = tex2a(ta, A_NOISE);
    float n = mad(noise.Load(int4(ip.x, ip.y, slice, 0)).x, 2.0f, -1.0f);

    float3 o;
    if (lut_path) {
        // Local tone scale (0x3c0-0x3d0): a bilateral grid in log luminance.
        float scale = 1.0f;
        float4 lt = ldf4(c, 0x3c0);
        if (asuint(lt.x) != 0u) {
            float2 kz = keys.Load(int3(4, 0, 0)).yz;
            float le = log2(expo);
            float ll = log2(lum + 1e-8f);
            float k0 = log2(kz.x + 1e-8f);
            float k1 = log2(kz.y + 1e-8f);
            float z = mad(0.96875f * (ll - k0), 1.0f / max(1e-8f, k1 - k0), 0.015625f);
            float2 gr = tex3(TB, B_LOCAL3D).Sample(s_linear, float3(uv, z)).xy;
            float base = tex2(TB, B_LOCAL2D).Sample(s_linear, uv).x;
            float m = 0.001f > gr.y ? base : gr.x * (1.0f / gr.y);
            float b = mad(ldf(c, 0x3d0), base - m, m + le);
            float y = le + ll;
            float tp = asfloat(0x401e54e3u) + b;
            scale = exp2(mad(tp > 0.0f ? lt.z : lt.y, tp, mad(lt.w, y - b, asfloat(0xc01e54e3u) - y)));
        }

        // Jittered bloom (0x40, table B +0x520 +0x40), noise from table A.
        float n0 = n;
        float n1 = mad(noise.Load(int4(ip.y, ip.x, slice, 0)).x, 2.0f, -1.0f);
        float2 jb = ldf2(c, 0x040);
        float2 js = ldf2(cb_view(TB, B_JITCB), 0x40) * jb.y;
        float2 juv = mad(js, float2(n0, n1), uv);
        float3 bloom = tex2(TB, B_JITTER).Sample(s_tri, juv).rgb * ex;
        float3 v = max(0.0f, mad(jb.x, bloom, scale * tcol) * expo);

        float4 pw = ldf4(c, 0x51c);   // x power, y scale, z switch, w LUT size
        if (asuint(pw.z) != 0u) v = pw.y * exp2(pw.x * log2(v * (1.0f / pw.y)));

        if (ld1(c, 0x500) != 0u) {
            float4 cr = ldf4(c, 0x530);
            float2 ck = ldf2(c, 0x504);
            Texture1D<float4> ct = tex1(TB, B_CURVE);
            v = float3(out_curve(c, ct, cr, ck, v.x), out_curve(c, ct, cr, ck, v.y), out_curve(c, ct, cr, ck, v.z));
        }

        float3 lc = mad(asfloat(0x3d8dda53u), log2(v + asfloat(0x3b4b7e21u)), asfloat(0x3f179ac4u));
        float3 g = tex3(TB, B_LUT0).SampleLevel(s_linear, lc, 0).rgb;

        Raw dc = raw_view(TB, B_DOFCB);
        if (int(ld1(dc, 0)) >= 1) {
            float4 d1 = ldf4(dc, 0x10), d2 = ldf4(dc, 0x20);
            float2 d3 = ldf2(dc, 0x30);
            float3 g1v = tex3(TB, B_LUT1).SampleLevel(s_linear, mad(asfloat(0x3f783e10u), g, asfloat(0x3c783e10u)), 0).rgb;
            float w1 = saturate((d1.z > lin ? saturate((lin - d1.x) * d1.y) : saturate(mad(-d1.w, lin - d1.z, 1.0f))) + d2.x);
            g = mad(g1v - g, w1, g);
            float3 g2v = tex3(TB, B_LUT2).SampleLevel(s_linear, mad(asfloat(0x3f783e10u), g, asfloat(0x3c783e10u)), 0).rgb;
            float3 mk = tex2(TB, B_DOFMASK).Sample(s_linear, uv).rgb;
            float ml = mad(asfloat(0x3d93dd98u), mk.b, mad(asfloat(0x3e59b3d0u), mk.r, asfloat(0x3f371759u) * mk.g));
            float w2 = saturate((d2.w > lin ? saturate((lin - d2.y) * d2.z) : saturate(mad(-d3.x, lin - d2.w, 1.0f))) + d3.y);
            g = mad((g2v - g) * w2, ml, g);
        }

        float3 e = mad(asfloat(0x3d924925u), log2(mad(asfloat(0x3e3851ecu), exp2(14.0f * (g + asfloat(0xbed6358du))), asfloat(0x33d6bf95u))), asfloat(0x3f18579au));
        float ir = 1.0f / pw.w;
        o = tex3(TB, B_LUT3).SampleLevel(s_linear, mad((pw.w - 1.0f) * ir, e, 0.5f * ir), 0).rgb;
    } else {
        // Eye adaptation (0x3e8-0x438): two weights blend the adapted level toward the bloom's and the
        // scene's exposure values.
        float2 aw;
        if (measured) aw = tbuf(TB, B_EXPOBUF).Load(0).xy;
        else aw = ldf2(c, 0x3e8);
        aw = saturate(aw);
        float adapt = expo;
        if ((asuint(aw.x) | asuint(aw.y)) != 0u) {
            float3 b = tex2(TB, B_BLOOM).Sample(s_linear, uv).rgb * ex;
            float2 bc = ldf2(c, 0x434);
            float a0 = ev_of(c, TB, measured, med3(luma(b), bc.x, bc.y));
            a0 = mad(aw.x, a0 - tc1, tc1);
            float a1 = ev_of(c, TB, measured, lum);
            adapt = exp2(mad(aw.y, a1 - a0, a0));
        }
        // Filmic curve: ((Ax + D)x + E) / ((Ax + B)x + F) - W, times the scale; rows of the typed buffer.
        Buffer<float4> fb = tbuf(TB, B_FILMIC);
        float3 f0 = fb.Load(0).xyz;
        float4 f1 = fb.Load(1);
        float3 x = max(0.0f, tcol * adapt);
        float3 num = mad(mad(x, f0.x, f1.x), x, f1.y);
        float3 den = mad(mad(x, f0.x, f0.y), x, f1.z);
        o = saturate(mad(num, 1.0f / den, -f1.w) * f0.z);
    }

    // Vignette (0x210-0x24c, 1-D texture alpha), in a compressed range when 0x248 > 1.
    float4 vg = ldf4(c, 0x220);
    if (asuint(vg.w) != 0u) {
        float4 v0 = ldf4(c, 0x210), m = ldf4(c, 0x230), k = ldf4(c, 0x240);
        float2 d = uv - v0.xy;
        float a = mad(m.y, d.y, m.x * d.x) * v0.z;
        float b = mad(m.w, d.y, m.z * d.x) * v0.w;
        float u = saturate(mad(a, a, mad(b, b, -k.x)) * k.w);
        float w = vg.w * tex1(TB, B_VIGTEX).Sample(s_linear, u).w;
        bool hdr = k.z > 1.0f;
        if (!(k.z <= 1.0f)) o = o * (1.0f / (k.z + o));
        float3 tg = hdr ? float3(med3(vg.x, 0.0f, 0.5f), med3(vg.y, 0.0f, 0.5f), med3(vg.z, 0.0f, 0.5f)) : vg.xyz;
        o = mad(tg - o, w, o);
        if (hdr) o = (k.z * o) * (1.0f / max(asfloat(0x358637bdu), 1.0f - o));
    }

    Raw oc = cb_view(TB, B_OUTCB);
    if (!lut_path) {
        float lin_k = ldf(oc, 0x2c);
        float3 sk = ldf4(oc, 0x30).xyz;
        float3 enc = mad(exp2(sk.x * log2(o)), sk.y, -sk.z);
        o = float3(asfloat(0x3b4d2e1cu) > o.x ? o.x * lin_k : enc.x,
                   asfloat(0x3b4d2e1cu) > o.y ? o.y * lin_k : enc.y,
                   asfloat(0x3b4d2e1cu) > o.z ? o.z * lin_k : enc.z);
    }

    // Rod response (0x450-0x464): tint toward a scotopic colour in the dark.
    float4 rt = ldf4(c, 0x450);
    float2 rk = ldf2(c, 0x460);
    float l0 = mad(asfloat(0x3e248e8au), o.b, mad(asfloat(0x3ea617c2u), o.g, asfloat(0x3f03d07du) * o.r));
    float l1 = max(0.0f, mad(asfloat(0x3d837b4au), o.b, mad(asfloat(0x3f2b9f56u), o.g, asfloat(0x3e87e282u) * o.r)));
    float l2 = max(0.0f, mad(asfloat(0x3f59b3d0u), o.b, mad(asfloat(0x3dff9724u), o.g, asfloat(0x3ccb295fu) * o.r)));
    float rod = rt.w * (mad(mad(l2 + l1, 1.0f / max(0.01f, l0), 1.0f), asfloat(0x3faa3d71u), asfloat(0xbfd70a3du)) * l1);
    float rw = saturate(mad(dim, rk.x, rk.y));
    o = mad(mad(float3(rod, rod, rod), rt.xyz, -o), rw, o);

    // Lens texture (0x480-0x49c), with a keystone of the coordinates.
    float4 ln = ldf4(c, 0x480);
    if (asuint(ln.w) != 0u) {
        float4 lk = ldf4(c, 0x490);
        float2 luv;
        luv.x = mad(ln.z * (uv.x - 0.5f), 1.0f / mad(lk.z - lk.w, uv.y, lk.w), 0.5f - ln.x);
        luv.y = mad(ln.z * (uv.y - 0.5f), 1.0f / mad(lk.y - lk.x, uv.x, lk.x), 0.5f - ln.y);
        float3 lt = tex2(TB, B_LENS).Sample(s_linear, luv).rgb;
        o = mad(ln.w, lt - o, o);
    }

    // Dither (0x180): blue noise, triangular unless the output is clamped (table B +0x500 +0xc == 0).
    float a = luma(o);
    bool clampd = ld1(oc, 0x0c) == 0u;
    if (!clampd) n = (1.0f - sqrt(1.0f - abs(n))) * sgn(n);
    o = mad(ldf4(c, 0x180).xyz, n, o);
    if (clampd) { o = saturate(o); a = saturate(a); }
    return float4(o, a);
}
