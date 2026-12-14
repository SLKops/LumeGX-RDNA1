// Light type 1 (console 0x1fc0-0x2418): a disc source along D, cone, projector and second texture.
{
    float kk = U(ub(r40.x, 3) * K255);
    const float3 Cs = U3(float3(C.x + D.x * kk, C.y + D.y * kk, C.z + D.z * kk));
    const float3 Lp = Cs - P;
    float l2 = mad(Lp.z, Lp.z, mad(Lp.x, Lp.x, Lp.y * Lp.y));
    float u = sgn_sqrt_u(NL);
    float ppy = mad(D.y, dDL, -Lv.y), ppx = mad(D.x, dDL, -Lv.x), ppz = mad(D.z, dDL, -Lv.z);
    float pp = sqrt(mad(ppz, ppz, mad(ppx, ppx, ppy * ppy)));
    float dLp = mad(D.z, Lp.z, mad(D.x, Lp.x, D.y * Lp.y));
    float ratio = r2l * rcp(r2l + l2);
    float cosL = saturate(mad(-D.z, Ln.z, mad(D.x, -Ln.x, -(D.y * Ln.y))));
    float h44l = U(h_lo(r40.y)), h44h = U(h_hi(r40.y));
    float lutv = tex2(ta, 0xc80).SampleLevel(s_clamp_lin, float2(u, lut_v(ratio)), 0).x;
    Raw lp = raw_view(ta, A_LIGHTPROJ);
    bool nearok = -dDL <= ldf(lp, L << 3);
    float dR = asfloat(0x3a83126fu) + saturate(mad(R.z, D.z, mad(D.x, R.x, D.y * R.y)));
    float3 Rp = float3(mad(D.x, -dR, R.x), mad(D.y, -dR, R.y), mad(D.z, -dR, R.z));
    float tR = dLp * rcp(mad(D.z, Rp.z, mad(D.x, Rp.x, D.y * Rp.y)));
    float h5c = h_hi(r50.w);
    float e2 = -dDL - kk;
    const float3 Pc = float3(mad(Rp.x, tR, P.x - Cs.x), mad(Rp.y, tR, P.y - Cs.y), mad(Rp.z, tR, P.z - Cs.z));
    float e1c = saturate(max(0.0f, -dDL - h5c) * h_lo(r50.w));
    float win = f0c * d2;
    win = saturate(mad(-win, win, 1.0f));
    float pc2 = mad(Pc.z, Pc.z, mad(Pc.x, Pc.x, Pc.y * Pc.y));
    float cone = saturate(mad(cosL, h_lo(r10.w), h_hi(r10.w)));
    float e1s = (h44l - h44h) * (e1c * e1c);
    win = win * win;
    float nearf = (nearok ? 1.0f : 0.0f) * vis2;
    float e1t = mad(e1c, -2.0f, 3.0f);
    float c3 = mad(-cone, cone, mad(-cone, cone, 3.0f));
    float ipc = rsqrt(pc2);
    win = win * nearf;
    float fall2 = saturate(mad(f3c, d2, s42));
    e1s = saturate(mad(e1s, e1t, h44h) * pp);
    float cc = cone * cone;
    float cpoly = mad(cc * cc, c3, mad(cone, -cone, cone));
    float kpc = saturate(s70 * ipc);
    float af = win * fall2;
    float3 Ls = float3(mad(kpc, Pc.x, Lp.x), mad(kpc, Pc.y, Lp.y), mad(kpc, Pc.z, Lp.z));
    float A = (af * cone) * cpoly;
    float e1u = mad(e1s, -2.0f, 3.0f);
    float ls2 = mad(Ls.z, Ls.z, mad(Ls.x, Ls.x, Ls.y * Ls.y));
    A = A * mad(-(e1s * e1s), e1u, 1.0f);
    float il1 = rsqrt(l2);
    lo_.ld = float3(Lp.x * il1, Lp.y * il1, Lp.z * il1);
    float il2 = rsqrt(asfloat(0x358637bdu) + ls2);
    float dI = (inten0 * ratio) * A;
    lo_.ls = float3(Ls.x * il2, Ls.y * il2, Ls.z * il2);
    lo_.sa = (il2 * il2) * A;
    lo_.df = dI * lutv;
    lo_.gate = dI;
    lo_.invls = il2;
    if (texA != 0u) {
        float pD = h_hi(r20.z) * mad(D.z, Ln.z, mad(D.x, Ln.x, D.y * Ln.y));
        float pB = h_lo(r20.z) * mad(Bv.z, Ln.z, mad(Bv.x, Ln.x, Bv.y * Ln.y));
        float pT = h_lo(r20.z) * mad(T.z, Ln.z, mad(T.x, Ln.x, T.y * Ln.y));
        float ipD = rcp(pD);
        float2 uv = float2(mad(0.5f * h_lo(r70.x), pB * ipD, 0.5f), mad(-(0.5f * h_hi(r70.x)), pT * ipD, 0.5f));
        Texture2D<float4> tx = ResourceDescriptorHeap[title_slot(texA)];
        lo_.ta = tx.SampleLevel(s_border_tri, uv, 0).xyz;
    }
    if (texB != 0u) {
        float qB = mad(-Lp.z, Bv.z, mad(-Lp.x, Bv.x, -(Bv.y * Lp.y)));
        float qT = mad(-Lp.z, T.z, mad(-Lp.x, T.x, -(T.y * Lp.y)));
        float ie = rcp(1.0f + e2);
        float lodB = lodk * saturate(e2 * s75);
        Texture2D<float4> tx = ResourceDescriptorHeap[title_slot(texB)];
        lo_.tbd = tx.SampleLevel(s_clamp_tri, float2(mad(p50 * qB, ie, p36), mad(-(p51 * qT), ie, p49)), lodB).xyz;
        float uB = mad(Bv.z, Pc.z, mad(Bv.x, Pc.x, Bv.y * Pc.y));
        float uT = mad(T.z, Pc.z, mad(T.x, Pc.x, T.y * Pc.y));
        lo_.tbs = tx.SampleLevel(s_clamp_tri, float2(mad(uB, p50, p36), mad(-uT, p51, p49)), lodS).xyz;
    }
}
