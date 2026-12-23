// The enumerated preflop engine's three-way updates (theta-preflop src/nash_gpu.rs): one thread per (task, class x).
// Double-float arithmetic throughout; every operation in the order of `nash_gpu::reference` (the checked twin), which
// must give the same bits. Compiled with fast math off (the two-sums need IEEE rounding and no reassociation).
#include <metal_stdlib>
using namespace metal;

#define N 169u
#define OUT 13u

struct Head {
    uint kind;      // 0 table, 1 triple
    uint changed;   // idx[changed .. changed + n_changed]: the changing player's classes with a change
    uint n_changed;
    uint present;   // idx[present .. present + n_present]: table: other != 0; triple: reach_c or reach_d > 0
    uint n_present;
    uint hands;     // hands[hands ..]: delta, other (table) or delta, reach_c, reach_d (triple), N each
    uint out;       // out[out ..]: N * OUT (table) or N * 2 (triple)
    uint member;    // triple: idx[member + x] is 1 when x is in the present list
};

constant uchar PERMS[6][13] = {
    {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12},
    {0, 2, 1, 3, 5, 4, 7, 6, 9, 8, 10, 12, 11},
    {0, 1, 10, 6, 8, 11, 3, 7, 4, 12, 2, 5, 9},
    {0, 2, 10, 7, 9, 12, 3, 6, 5, 11, 1, 4, 8},
    {0, 10, 1, 6, 11, 8, 7, 3, 12, 4, 2, 9, 5},
    {0, 10, 2, 7, 12, 9, 6, 3, 11, 5, 1, 8, 4},
};

static inline float2 two_sum(float a, float b) {
    float s = a + b;
    float v = s - a;
    return float2(s, (a - (s - v)) + (b - v));
}

static inline float2 quick_two_sum(float a, float b) {
    float s = a + b;
    return float2(s, b - (s - a));
}

static inline float2 df_mul(float2 a, float2 b) {
    float p = a.x * b.x;
    float e = fma(a.x, b.x, -p);
    e = fma(a.x, b.y, e);
    e = fma(a.y, b.x, e);
    return quick_two_sum(p, e);
}

static inline float2 df_add(float2 a, float2 b) {
    float2 s = two_sum(a.x, b.x);
    float2 t = two_sum(a.y, b.y);
    float2 r = quick_two_sum(s.x, s.y + t.x);
    return quick_two_sum(r.x, r.y + t.y);
}

// The sorted triple's row and its renumbering's number (`preflop3::sorted_id`, `nash_gpu::row_of`).
static inline uint row_of(uint h1, uint h2, uint h3, thread uint &perm) {
    uint h, m, l;
    if (h1 >= h2) {
        if (h2 >= h3) { h = h1; m = h2; l = h3; perm = 0; }
        else if (h1 >= h3) { h = h1; m = h3; l = h2; perm = 1; }
        else { h = h3; m = h1; l = h2; perm = 4; }
    } else if (h2 < h3) { h = h3; m = h2; l = h1; perm = 5; }
    else if (h1 < h3) { h = h2; m = h3; l = h1; perm = 3; }
    else { h = h2; m = h1; l = h3; perm = 2; }
    return h * (h + 1) * (h + 2) / 6 + m * (m + 1) / 2 + l;
}

kernel void nash3(
    device const Head *heads [[buffer(0)]],
    device const uint *idx [[buffer(1)]],
    device const float2 *hands [[buffer(2)]],
    device const float2 *results [[buffer(3)]],
    device const float2 *freq [[buffer(4)]],
    device float2 *out [[buffer(5)]],
    constant uint &tasks [[buffer(6)]],
    uint2 gid [[thread_position_in_grid]])
{
    uint x = gid.x;
    if (x >= N || gid.y >= tasks) {
        return;
    }
    Head h = heads[gid.y];
    device const float2 *hd = hands + h.hands;
    device const uint *changed = idx + h.changed;
    device const uint *present = idx + h.present;
    if (h.kind == 0u) {
        float2 acc[13];
        for (uint k = 0; k < OUT; k++) {
            acc[k] = float2(0.0f, 0.0f);
        }
        for (uint i = 0; i < h.n_changed; i++) {
            uint a = changed[i];
            float2 da = hd[a];
            for (uint j = 0; j < h.n_present; j++) {
                uint b = present[j];
                float2 w = df_mul(da, hd[N + b]);
                if (w.x == 0.0f && w.y == 0.0f) {
                    continue;
                }
                uint perm;
                uint row = row_of(a, x, b, perm);
                device const float2 *r = results + row * OUT;
                for (uint k = 0; k < OUT; k++) {
                    acc[k] = df_add(acc[k], df_mul(w, r[PERMS[perm][k]]));
                }
            }
        }
        device float2 *o = out + h.out + x * OUT;
        for (uint k = 0; k < OUT; k++) {
            o[k] = acc[k];
        }
    } else {
        device const float2 *rc = hd + N;
        device const float2 *rd = hd + 2u * N;
        bool every = idx[h.member + x] != 0u;
        uint n = every ? N : h.n_present;
        float2 wc = float2(0.0f, 0.0f);
        float2 wd = float2(0.0f, 0.0f);
        for (uint i = 0; i < h.n_changed; i++) {
            uint a = changed[i];
            float2 da = hd[a];
            for (uint j = 0; j < n; j++) {
                uint y = every ? j : present[j];
                uint perm;
                uint row = row_of(a, x, y, perm);
                float2 w = df_mul(da, freq[row]);
                wc = df_add(wc, df_mul(w, rd[y]));
                wd = df_add(wd, df_mul(w, rc[y]));
            }
        }
        out[h.out + x * 2u] = wc;
        out[h.out + x * 2u + 1u] = wd;
    }
}
