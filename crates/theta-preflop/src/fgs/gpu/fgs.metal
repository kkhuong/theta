// FGS's threshold rounds (theta-preflop src/fgs/gpu.rs) for Apple GPUs: `cubecl_backend.rs`'s kernels in MSL, in
// double-float (a pair of f32, about 48 bits: Metal has no double), operation for operation as its mode 1. Compiled with
// fast math off: the error terms need IEEE rounding in this order. Checked as C++ against the CPU's f64 on any machine
// (`metal_shim`, `the_metal_source_run_as_cpp_matches_the_cpu`).
//
// A round is three passes over the elements `search * hands + hand`: `fgs_choose` lists the searches whose inputs moved,
// `fgs_search` does them, `fgs_settle` averages the answers into the thresholds; `fgs_values` gives the hands' values.
#include <metal_stdlib>
using namespace metal;

// The device's table: pair table, cumulative weights, triple table (`TAB_CUM`, `TAB_TRIPLE`); hands side by side (`LANES`).
#define TAB_CUM 57460u
#define TAB_TRIPLE 57629u
#define LANES 32u
#define FIXED 256u
#define MOVED 512u

struct Params {
    uint n;
    uint pairs;
    uint size;
    uint hands;
    uint searches;
};
struct Round {
    uint windows;
    uint first;
    float step;
    float keep;
};

struct V { float hi; float lo; };

static inline V mk(float hi, float lo) { V v; v.hi = hi; v.lo = lo; return v; }
static inline V quick(float a, float b) {
    float s = a + b;
    return mk(s, b - (s - a));
}
static inline V add(V a, V b) {
    float s = a.hi + b.hi;
    float bb = s - a.hi;
    float e = (a.hi - (s - bb)) + (b.hi - bb);
    return quick(s, e + (a.lo + b.lo));
}
static inline V mul(V a, V b) {
    float p = a.hi * b.hi;
    float e = fma(a.hi, b.hi, -p) + (a.hi * b.lo + a.lo * b.hi);
    return quick(p, e);
}
static inline V over(V a, V b) {
    float q1 = a.hi / b.hi;
    V r = add(a, mul(b, mk(-q1, 0.0f)));
    float q2 = r.hi / b.hi;
    V r2 = add(r, mul(b, mk(-q2, 0.0f)));
    float q3 = r2.hi / b.hi;
    return add(quick(q1, q2), mk(q3, 0.0f));
}
// `x * q + rest * (1 - q)`.
static inline V mix(V x, V q, V rest) {
    V no = add(mk(1.0f, 0.0f), mk(-q.hi, -q.lo));
    return add(mul(x, q), mul(rest, no));
}
static inline bool greater(V a, V b) { return a.hi > b.hi || (a.hi == b.hi && a.lo > b.lo); }

// What every function reads: the arrays, the sizes, the hand.
struct Ctx {
    device const uint *ix;
    device const float *tab;
    device const float *eq;
    device const uint *thr;
    uint hand;
    uint hands;
    uint n;
    uint pairs;
    uint size;
};

static inline V num(device const float *x, uint i) { return mk(x[2u * i], x[2u * i + 1u]); }
static inline V tab(thread const Ctx &c, uint i) { return num(c.tab, i); }
static inline V end(thread const Ctx &c, uint o) { return num(c.eq, (c.hand / LANES * c.size + o) * LANES + c.hand % LANES); }
static inline uint limit(thread const Ctx &c, uint s) { return c.thr[s * c.hands + c.hand] & 255u; }
static inline uint pair_row(uint a, uint b) {
    uint h = max(a, b);
    uint l = min(a, b);
    return 4u * (h * (h + 1u) / 2u + l);
}

// The value once the overcaller of search `slot` decides with threshold `z`: the three-way showdown with its
// frequency, else `rest`.
static V three_way(thread const Ctx &c, uint player, uint slot, uint a, uint b, uint z, V both, V rest) {
    uint n = c.n;
    uint x = max(max(a, b), z);
    uint w = min(min(a, b), z);
    uint y = a + b + z - x - w;
    uint perm;
    if (a >= b) {
        perm = b >= z ? 0u : (a >= z ? 1u : 4u);
    } else {
        perm = b < z ? 5u : (a < z ? 3u : 2u);
    }
    uint row = TAB_TRIPLE + 14u * (x * (x + 1u) * (x + 2u) / 6u + y * (y + 1u) / 2u + w);
    V total = tab(c, row + 13u);
    V q = over(total, both);
    if (!(q.hi > 0.0f)) {
        return rest;
    }
    uint e = (n + 3u * c.pairs + 13u * (slot - n - c.pairs)) * n + player * 13u;
    uint map = 2u * n * n + perm * 13u;
    V sum = mk(0.0f, 0.0f);
    for (uint m = 0u; m < 13u; m++) {
        sum = add(sum, mul(tab(c, row + c.ix[map + m]), end(c, e + m)));
    }
    return mix(over(sum, total), q, rest);
}

static V after_call(thread const Ctx &c, uint player, uint i, uint jj, uint skip, uint push, uint call) {
    uint n = c.n;
    uint j = i + jj + 1u;
    uint row = pair_row(push, call);
    uint pair = c.ix[i * n + jj] - n;
    uint e2 = (n + 3u * pair) * n + player * 3u;
    uint k1 = push < call ? 2u : 1u;
    uint k2 = push < call ? 1u : 2u;
    V s = mul(tab(c, row), end(c, e2));
    s = add(s, mul(tab(c, row + k1), end(c, e2 + 1u)));
    s = add(s, mul(tab(c, row + k2), end(c, e2 + 2u)));
    V both = tab(c, row + 3u);
    V acc = over(s, both);
    uint first = c.ix[n * n + i * n + jj];
    for (uint k = n; k > j + skip + 1u;) {
        k--;
        uint slot = first + (k - j - 1u);
        acc = three_way(c, player, slot, push, call, limit(c, slot), both, acc);
    }
    return acc;
}

static V after_push(thread const Ctx &c, uint player, uint i, uint skip, uint push) {
    uint n = c.n;
    V acc = end(c, i * n + player);
    V pushed = tab(c, TAB_CUM + push);
    for (uint jj = n - i - 1u; jj > skip;) {
        jj--;
        uint call = limit(c, c.ix[i * n + jj]);
        V q = over(tab(c, pair_row(push, call) + 3u), pushed);
        if (q.hi > 0.0f) {
            acc = mix(after_call(c, player, i, jj, 0u, push, call), q, acc);
        }
    }
    return acc;
}

static V value(thread const Ctx &c, uint player, uint seat) {
    V acc = end(c, (c.n - 1u) * c.n + player);
    for (uint s = c.n - 1u; s > seat;) {
        s--;
        uint push = limit(c, s);
        acc = mix(after_push(c, player, s, 0u, push), tab(c, TAB_CUM + push), acc);
    }
    return acc;
}

static V candidate(thread const Ctx &c, uint kind, uint i, uint jj, uint kk, uint t, V folded) {
    if (kind == 0u) {
        return mix(after_push(c, i, i, 0u, t), tab(c, TAB_CUM + t), folded);
    }
    uint push = limit(c, i);
    if (kind == 1u) {
        V q = over(tab(c, pair_row(push, t) + 3u), tab(c, TAB_CUM + push));
        if (!(q.hi > 0.0f)) {
            return folded;
        }
        return mix(after_call(c, i + jj + 1u, i, jj, 0u, push, t), q, folded);
    }
    uint call = limit(c, c.ix[i * c.n + jj]);
    V both = tab(c, pair_row(push, call) + 3u);
    return three_way(c, i + jj + kk + 2u, c.ix[c.n * c.n + i * c.n + jj] + kk, push, call, t, both, folded);
}

// Whether a threshold the search reads moved in the last round.
static bool moved(thread const Ctx &c, uint kind, uint i, uint jj, uint kk) {
    uint n = c.n;
    uint any = c.thr[i * c.hands + c.hand];
    if (kind == 2u) {
        any |= c.thr[c.ix[i * n + jj] * c.hands + c.hand];
        uint first = c.ix[n * n + i * n + jj];
        for (uint k = kk; k < n - i - jj - 2u; k++) {
            any |= c.thr[(first + k) * c.hands + c.hand];
        }
        return (any & MOVED) != 0u;
    }
    uint last = kind == 0u ? n - 1u : i + 1u;
    for (uint r = i; r < last; r++) {
        any |= c.thr[r * c.hands + c.hand];
        for (uint q = kind == 1u ? jj : 0u; q < n - r - 1u && (any & MOVED) == 0u; q++) {
            any |= c.thr[c.ix[r * n + q] * c.hands + c.hand];
            uint first = c.ix[n * n + r * n + q];
            for (uint k = 0u; k < n - r - q - 2u; k++) {
                any |= c.thr[(first + k) * c.hands + c.hand];
            }
        }
    }
    return (any & MOVED) != 0u;
}

static inline Ctx ctx(device const uint *ix, device const float *t, device const float *eq, device const uint *thr, uint hand, constant Params &p) {
    Ctx c;
    c.ix = ix; c.tab = t; c.eq = eq; c.thr = thr;
    c.hand = hand; c.hands = p.hands; c.n = p.n; c.pairs = p.pairs; c.size = p.size;
    return c;
}

kernel void fgs_choose(
    device const uint *ix [[buffer(0)]],
    device const uint *thr [[buffer(3)]],
    device uint *list [[buffer(4)]],
    device atomic_uint *count [[buffer(5)]],
    constant Params &p [[buffer(8)]],
    constant Round &r [[buffer(9)]],
    uint pos [[thread_position_in_grid]])
{
    if (pos >= p.hands * p.searches || (thr[pos] & FIXED) != 0u) {
        return;
    }
    uint s = pos / p.hands;
    uint hand = pos % p.hands;
    uint def = ix[2u * p.n * p.n + 78u + s];
    uint kind = def & 3u;
    bool need = ((r.windows >> (24u + kind)) & 1u) == 0u;
    if (!need) {
        Ctx c = ctx(ix, 0, 0, thr, hand, p);
        need = moved(c, kind, (def >> 2u) & 15u, (def >> 6u) & 15u, (def >> 10u) & 15u);
    }
    if (need) {
        uint k = atomic_fetch_add_explicit(&count[r.first + s], 1u, memory_order_relaxed);
        list[s * p.hands + k] = hand;
    }
}

kernel void fgs_search(
    device const uint *ix [[buffer(0)]],
    device const float *t [[buffer(1)]],
    device const float *eq [[buffer(2)]],
    device const uint *thr [[buffer(3)]],
    device const uint *list [[buffer(4)]],
    device const uint *count [[buffer(5)]],
    device uint *answer [[buffer(6)]],
    constant Params &p [[buffer(8)]],
    constant Round &r [[buffer(9)]],
    uint pos [[thread_position_in_grid]])
{
    uint s = pos / p.hands;
    if (s >= p.searches || pos % p.hands >= count[r.first + s]) {
        return;
    }
    Ctx c = ctx(ix, t, eq, thr, list[pos], p);
    uint element = s * p.hands + c.hand;
    uint original = thr[element] & 255u;
    uint def = ix[2u * p.n * p.n + 78u + s];
    uint kind = def & 3u, i = (def >> 2u) & 15u, jj = (def >> 6u) & 15u, kk = (def >> 10u) & 15u;
    uint window = (r.windows >> (8u * kind)) & 255u;
    V folded;
    if (kind == 0u) {
        folded = value(c, i, i + 1u);
    } else if (kind == 1u) {
        folded = after_push(c, i + jj + 1u, i, jj + 1u, limit(c, i));
    } else {
        folded = after_call(c, i + jj + kk + 2u, i, jj, kk + 1u, limit(c, i), limit(c, ix[i * p.n + jj]));
    }
    // Down from the current threshold, then up; the window follows the best one found (pushes and calls).
    uint best = original;
    V top = mk(0.0f, 0.0f);
    uint at = original;
    bool down = true;
    while (true) {
        V v = candidate(c, kind, i, jj, kk, at, folded);
        if (greater(v, top)) {
            top = v;
            best = at;
        }
        uint anchor = kind < 2u ? best : original;
        if (down) {
            if (at == 0u || at + window <= anchor) {
                down = false;
                at = original + 1u;
            } else {
                at--;
            }
        } else {
            at++;
        }
        if (!down && (at >= anchor + window || at >= 169u)) {
            break;
        }
    }
    answer[element] = (kind == 0u && best == 0u) ? 1u : best;
}

kernel void fgs_settle(
    device uint *thr [[buffer(3)]],
    device float *avg [[buffer(4)]],
    device const uint *answer [[buffer(6)]],
    constant Params &p [[buffer(8)]],
    constant Round &r [[buffer(9)]],
    uint pos [[thread_position_in_grid]])
{
    // Each product rounded on its own, as the CPU does: Metal may fuse one into the sum even with fast math off, and an average
    // at a half then rounds to another threshold.
    #pragma clang fp contract(off)
    if (pos >= p.hands * p.searches) {
        return;
    }
    uint was = thr[pos];
    float fresh = fma(float(answer[pos]), r.step, 0.0f);
    float old = fma(avg[pos], r.keep, 0.0f);
    float a = fresh + old;
    avg[pos] = a;
    float f = floor(a);
    // The next round indexes the tables with it (`bounds.rs`): inside, whatever the device's f32 made of the average.
    uint next = min(uint(f) + (a - f >= 0.5f ? 1u : 0u), 168u);
    thr[pos] = next | (was & FIXED) | (next != (was & 255u) ? MOVED : 0u);
}

kernel void fgs_values(
    device const uint *ix [[buffer(0)]],
    device const float *t [[buffer(1)]],
    device const float *eq [[buffer(2)]],
    device const uint *thr [[buffer(3)]],
    device float *out [[buffer(7)]],
    constant Params &p [[buffer(8)]],
    uint pos [[thread_position_in_grid]])
{
    if (pos >= p.hands * p.n) {
        return;
    }
    uint player = pos / p.hands;
    Ctx c = ctx(ix, t, eq, thr, pos % p.hands, p);
    V v = value(c, player, 0u);
    uint o = c.hand * p.n + player;
    out[2u * o] = v.hi;
    out[2u * o + 1u] = v.lo;
}
