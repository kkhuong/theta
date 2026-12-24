// Double-float arithmetic for theta's Metal kernels: a header (no kernels) the host prepends to a library's source
// (`include_str!`), compiled with fast math off (the error terms need IEEE rounding; wgpu on Metal compiles with fast
// math and is expected to fail `gpu_df_tests`). Shared by the 3-way kernels (gpu_multiway.metal) and, later, the
// heads-up ones; one copy, edited by one branch at a time.
//
// `DF` (a host define, default 1): 1 = a value `R` is an unevaluated sum hi + lo of two f32 (about 48 bits): TwoSum
// additions, FMA products; 0 = `R` is a plain f32 and running sums (`Acc`) are compensated (Neumaier). Either way:
// rv (f32 -> R), fv (R -> f32), mulf (R x f32), is0, ld / st (DF_W floats in device memory), Acc with acc0, add (an f32), addr (an R),
// sum.

#include <metal_stdlib>
using namespace metal;

#ifndef THETA_GPU_DF
#define THETA_GPU_DF

// Neumaier's compensated sum.
inline void kadd(thread float &s, thread float &c, float x) {
    float t = s + x;
    if (fabs(s) >= fabs(x)) c += (s - t) + x; else c += (x - t) + s;
    s = t;
}

// TwoSum (Knuth; 6 ops): s + e == a + b exactly, any magnitudes.
inline float2 two_sum2(float a, float b) {
    float s = a + b;
    float bb = s - a;
    return float2(s, (a - (s - bb)) + (b - bb));
}

// Fast TwoSum (Dekker; 3 ops): exact only when |a| >= |b| (or a == 0); use only where that is guaranteed.
inline float2 fast_two_sum2(float a, float b) {
    float s = a + b;
    return float2(s, b - (s - a));
}

#ifndef DF
#define DF 1
#endif
#if DF
struct R { float hi; float lo; };
inline R rv(float x) { return R{x, 0.0f}; }
inline R fast_two_sum(float a, float b) {
    float2 r = fast_two_sum2(a, b);
    return R{r.x, r.y};
}
inline R two_sum(float a, float b) {
    float s = a + b;
    float bb = s - a;
    return R{s, (a - (s - bb)) + (b - bb)};
}
inline R operator+(R a, R b) {
    R s = two_sum(a.hi, b.hi);
    float lo = s.lo + (a.lo + b.lo);
    float hi = s.hi + lo;
    return R{hi, lo - (hi - s.hi)};
}
inline R operator-(R a) { return R{-a.hi, -a.lo}; }
inline R operator-(R a, R b) { return a + (-b); }
inline R operator*(R a, R b) {
    #pragma clang fp contract(off) // hi = p + e must not fuse with p's product (e would count twice)
    float p = a.hi * b.hi;
    float e = fma(a.hi, b.hi, -p) + (a.hi * b.lo + a.lo * b.hi);
    float hi = p + e;
    return R{hi, e - (hi - p)};
}
// A double-float times an f32.
inline R mulf(R a, float b) {
    #pragma clang fp contract(off) // hi = p + e must not fuse with p's product (e would count twice)
    float p = a.hi * b;
    float e = fma(a.hi, b, -p) + a.lo * b;
    float hi = p + e;
    return R{hi, e - (hi - p)};
}
inline float fv(R a) { return a.hi + a.lo; }
inline bool is0(R a) { return a.hi == 0.0f; }
#define DF_W 2u
inline R ld(device const float *p) { return R{p[0], p[1]}; }
inline void st(device float *p, R a) { p[0] = a.hi; p[1] = a.lo; }
struct Acc { R s; };
inline Acc acc0() { return Acc{rv(0.0f)}; }
inline void add(thread Acc &a, float x) { a.s = a.s + rv(x); }
inline void addr(thread Acc &a, R x) { a.s = a.s + x; }
inline R sum(Acc a) { return a.s; }
#else
typedef float R;
inline R rv(float x) { return x; }
inline R mulf(R a, float b) { return a * b; }
inline float fv(R a) { return a; }
inline bool is0(R a) { return a == 0.0f; }
#define DF_W 1u
inline R ld(device const float *p) { return p[0]; }
inline void st(device float *p, R a) { p[0] = a; }
struct Acc { float s; float c; };
inline Acc acc0() { return Acc{0.0f, 0.0f}; }
inline void add(thread Acc &a, float x) { kadd(a.s, a.c, x); }
inline void addr(thread Acc &a, R x) { kadd(a.s, a.c, x); }
inline R sum(Acc a) { return a.s + a.c; }
#endif

#endif
