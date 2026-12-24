// The terminal sums' precision (results/gpu_df_2026-12-21): shared by both Metal heads-up kernels (`gpu.rs` term_ps,
// `gpu_subtree.rs` sweep), after gpu_df.metal. XSUM 1: a mass is an unevaluated pair (hi, lo) split at a power of two
// above the terminal's total mass T (the extraction of Rump, Ogita & Oishi's AccSum, 2008): sigma = 2^(e + 1) with
// T < 2^e, hi = (sigma + x) - sigma, lo = x - hi, both exact. Every hi is a multiple of 2^(e - 22) and no sum of them
// passes 2^(e + 1), so the hardware's f32 prefix sums and the card-removal differences of the hi parts are exact; the
// lo parts (each at most 2^(e - 23)) carry f32's rounding. A mass left after card removal is then right to about
// 2^-40 of T, where plain f32 (XSUM 0) keeps 2^-22. Needs fast math off (a compiler may cancel sigma).
#ifndef THETA_GPU_SPLIT_SUMS
#define THETA_GPU_SPLIT_SUMS
#if XSUM
typedef float2 SF;
inline float split_sigma(float t) { int e; frexp(t, e); return t > 0.0f ? ldexp(1.0f, e + 1) : 0.0f; }
inline SF split_at(float x, float sigma) { float hi = (sigma + x) - sigma; return SF(hi, x - hi); }
inline float SVAL(SF x) { return x.x + x.y; }
// cf.y w + cf.z l + cf.w m with each product's and each sum's rounding error kept (a near-balanced hand). Contraction
// off: Metal may fuse a product into the sum after it even with fast math off, and its error would count twice.
inline float SPAY(float4 cf, SF w, SF l, SF m) {
    #pragma clang fp contract(off)
    float a = cf.y * w.x, b = cf.z * l.x, c = cf.w * m.x;
    float ea = fma(cf.y, w.x, -a) + cf.y * w.y, eb = fma(cf.z, l.x, -b) + cf.z * l.y, ec = fma(cf.w, m.x, -c) + cf.w * m.y;
    float2 s = two_sum2(a, b), t = two_sum2(s.x, c);
    return t.x + (t.y + s.y + ea + eb + ec);
}
// The terminal's mass: each simdgroup's sum in its own slot (MS, n of them) before the barrier that publishes the
// rows, sigma from all of them after it. The slots are not reused in the terminal, so no barrier more.
#define SPLIT_MASS(MS, sg, ln, x) { float t_ = simd_sum(x); if (ln == 0) MS[sg] = t_; }
inline float split_sigma_of(threadgroup const float *ms, uint n) { float t = 0.0f; for (uint i = 0; i < n; i++) t += ms[i]; return split_sigma(t); }
#define SPLIT_SIGMA(MS, n) split_sigma_of(MS, n)
#define SPLIT(v, sigma) split_at((v).x, sigma)
#else
typedef float SF;
#define SPLIT_MASS(MS, sg, ln, x)
#define SPLIT_SIGMA(MS, n) 0.0f
#define SPLIT(v, sigma) (v)
inline float SVAL(SF x) { return x; }
inline float SPAY(float4 cf, SF w, SF l, SF m) { return cf.y * w + cf.z * l + cf.w * m; }
#endif
#endif
