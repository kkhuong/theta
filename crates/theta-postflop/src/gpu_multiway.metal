// theta's 3-player postflop DCFR on Metal (`gpu_multiway.rs`; design: docs/design/gpu_multiway_2026-12-21.md).
//
// The tree (`multiway::Node`) is flattened breadth-first. Per traverser pass: regret matching of the player updated
// last (`rm`), reach rows down one dispatch per depth (`down`, only that player's rows), then from the deepest depth
// up: the terminals of the depth (`term`, one threadgroup each) and the decisions and chance nodes of the depth (`up`:
// values, regret and strategy-sum updates); payoffs that are not chip EV add `pairs` after `term`. The same passes with the average strategy (`avg`) give the EVs and the
// best responses (`up` modes 1 and 2).
//
// Reach rows are shared down the tree: a node has a row per player (`rr[v * 3 + q]`, offsets into `reach`); only the
// acting player's row is new below a decision, every player's below a chance card. `nz[v * 3 + q]` says whether the
// row has a nonzero entry: a node where an opponent of the traverser has none is worth 0 and skipped, except the
// traverser's own decisions while its row there has mass (they still update, as in the CPU's `street::nodes`). A dead node's
// descendants are dead (rows only lose mass going down). `down` writes a row's flag at its owner (the node where it
// is new); readers look it up through `nzi`.
//
// Terminal values, chip EV, three players (any of them folded): for the traverser's hand h with strength s, the
// opponents j, k (the other two players in order) and the payoff U[x][z] by the classes of their hands (0 weaker
// than h, 1 tied, 2 stronger; a folded player's class does not change U):
//
//   v(h) = sum_{x,z} U[x][z] Mj[x] Mk[z] - sum_{y not in h} sum_{x,z} U[x][z] Dj[x][y] Dk[z][y] + sum_x U[x][x] E[x]
//
// with Mj[x] j's class-x mass avoiding h, Dj[x][y] j's class-x mass holding card y and avoiding h, E[x] the mass of
// rj * rk over the combos both could hold, class x, avoiding h (inclusion-exclusion over the opponents' shared cards:
// pairs sharing one card are counted once over y, the same combo twice). The class masses by card come from a table
// per terminal (`tab`): for each card y (52 = every card) and j / k / jk, prefix sums over the card's hands in strength
// order, built by one lane each; a hand's classes are a binary search away.
// Sums are compensated (Neumaier) in f32; fast math is off for this library.

#include <metal_stdlib>
using namespace metal;

#define ACTION 0u
#define CHANCE 1u
#define TERM 2u
#define NONE 0xFFFFFFFFu
#define NO16 0xFFFFu

struct P {
    uint lo; uint count; uint trav; uint only;
    uint maxn; uint n0; uint n1; uint n2;
    float pos; float neg; float gamma; uint plus;
    uint sums; float snap; uint tabg; uint mode;
};

inline uint np(constant P &p, uint q) { return q == 0 ? p.n0 : (q == 1 ? p.n1 : p.n2); }
inline uint hoff(constant P &p, uint q) { return q == 0 ? 0 : (q == 1 ? p.n0 : p.n0 + p.n1); }

inline bool alive(device const uint *nz, device const uint *nzi, uint v, uint trav) {
    for (uint q = 0; q < 3; q++) if (q != trav && nz[nzi[v * 3 + q]] == 0) return false;
    return true;
}

// Regret matching of the decisions in `list[lo .. lo + count)`: x = hand, y = decision.
kernel void rm(constant P &p [[buffer(0)]], device const uint *list [[buffer(1)]], device const uint *player [[buffer(2)]],
               device const uint *nch [[buffer(3)]], device const uint *soff [[buffer(4)]],
               device const float *reg [[buffer(5)]], device float *strat [[buffer(6)]],
               uint2 id [[thread_position_in_grid]]) {
    if (id.y >= p.count) return;
    uint v = list[p.lo + id.y];
    uint n = np(p, player[v]);
    uint h = id.x;
    if (h >= n) return;
    uint na = nch[v], o = soff[v];
    float d = 0.0f;
    for (uint a = 0; a < na; a++) d += max(reg[o + a * n + h], 0.0f);
    float uni = 1.0f / float(na);
    for (uint a = 0; a < na; a++) {
        float x = max(reg[o + a * n + h], 0.0f);
        strat[o + a * n + h] = d > 0.0f ? x / d : uni;
    }
}

// Average strategy (strategy sums normalised; without sums, `sums` 0: the regret match).
kernel void avg(constant P &p [[buffer(0)]], device const uint *list [[buffer(1)]], device const uint *player [[buffer(2)]],
                device const uint *nch [[buffer(3)]], device const uint *soff [[buffer(4)]],
                device const float *reg [[buffer(5)]], device float *strat [[buffer(6)]], device const float *ssum [[buffer(7)]],
                uint2 id [[thread_position_in_grid]]) {
    if (id.y >= p.count) return;
    uint v = list[p.lo + id.y];
    uint n = np(p, player[v]);
    uint h = id.x;
    if (h >= n) return;
    uint na = nch[v], o = soff[v];
    float uni = 1.0f / float(na);
    if (p.sums != 0) {
        float s = 0.0f;
        for (uint a = 0; a < na; a++) s += ssum[o + a * n + h];
        for (uint a = 0; a < na; a++) strat[o + a * n + h] = s > 0.0f ? ssum[o + a * n + h] / s : uni;
    } else {
        float d = 0.0f;
        for (uint a = 0; a < na; a++) d += max(reg[o + a * n + h], 0.0f);
        for (uint a = 0; a < na; a++) {
            float x = max(reg[o + a * n + h], 0.0f);
            strat[o + a * n + h] = d > 0.0f ? x / d : uni;
        }
    }
}

// Suit twins' strategies made equal (`tree::Twins`): the decision at `list[lo + y]` copies each hand's entries from the
// hand `perm[tpay[lo + y] + h]` names (itself: nothing to do; a hand copied from is never written).
kernel void tie(constant P &p [[buffer(0)]], device const uint *list [[buffer(1)]], device const uint *tpay [[buffer(2)]],
                device const uint *player [[buffer(3)]], device const uint *nch [[buffer(4)]], device const uint *soff [[buffer(5)]],
                device const uint *perm [[buffer(6)]], device float *strat [[buffer(7)]],
                uint2 id [[thread_position_in_grid]]) {
    if (id.y >= p.count) return;
    uint v = list[p.lo + id.y];
    uint n = np(p, player[v]);
    uint h = id.x;
    if (h >= n) return;
    uint from = perm[tpay[p.lo + id.y] + h];
    if (from == h) return;
    uint na = nch[v], o = soff[v];
    for (uint a = 0; a < na; a++) strat[o + a * n + h] = strat[o + a * n + from];
}

// The nodelocks (`gpu_multiway_plan::locks`): the decision at `list[lo + y]` has an entry at `locks[tpay[lo + y]]`, a flag per hand
// (0: it learns), then its rows; a locked hand's strategy is its row.
kernel void hold(constant P &p [[buffer(0)]], device const uint *list [[buffer(1)]], device const uint *tpay [[buffer(2)]],
                 device const uint *player [[buffer(3)]], device const uint *nch [[buffer(4)]], device const uint *soff [[buffer(5)]],
                 device const float *locks [[buffer(6)]], device float *strat [[buffer(7)]],
                 uint2 id [[thread_position_in_grid]]) {
    if (id.y >= p.count) return;
    uint v = list[p.lo + id.y];
    uint n = np(p, player[v]);
    uint h = id.x;
    if (h >= n) return;
    uint at = tpay[p.lo + id.y];
    if (locks[at + h] == 0.0f) return;
    uint na = nch[v], o = soff[v];
    for (uint a = 0; a < na; a++) strat[o + a * n + h] = locks[at + n + a * n + h];
}

// One locked number mixed with its place (`locks::word`).
inline uint lock_word(float x, uint at) {
    uint w = as_type<uint>(x) + at * 0x9E3779B9u;
    w ^= w >> 16;
    w *= 0x7feb352du;
    w ^= w >> 15;
    w *= 0x846ca68bu;
    return w ^ (w >> 16);
}

// After `up` in mode 2: a locked hand's best response is its locked row. The traverser's locked decisions of one depth; their
// children's values are still there (depths two apart share memory). A dead node keeps the 0 `up` wrote. Each locked hand's row
// goes into `proof[0]` as well (`locks::expected`).
kernel void hold_best(constant P &p [[buffer(0)]], device const uint *list [[buffer(1)]], device const uint *tpay [[buffer(2)]],
                      device const uint *fc [[buffer(3)]], device const uint *nch [[buffer(4)]], device const uint *vs [[buffer(5)]],
                      device const float *locks [[buffer(6)]], device float *val [[buffer(7)]], device const uint *nz [[buffer(8)]],
                      device const uint *nzi [[buffer(9)]], device atomic_uint *proof [[buffer(10)]], uint2 id [[thread_position_in_grid]]) {
    if (id.y >= p.count) return;
    uint v = list[p.lo + id.y];
    uint n = np(p, p.trav);
    uint h = id.x;
    if (h >= n) return;
    uint at = tpay[p.lo + id.y];
    if (locks[at + h] == 0.0f) return;
    float acc = 0.0f;
    uint sum = 0;
    for (uint a = 0; a < nch[v]; a++) {
        uint e = at + n + a * n + h;
        acc += locks[e] * val[vs[fc[v] + a] + h];
        sum += lock_word(locks[e], e);
    }
    if (alive(nz, nzi, v, p.trav)) val[vs[v] + h] = acc;
    atomic_fetch_add_explicit(&proof[0], sum, memory_order_relaxed);
}

// The proof that the strategy rows hold the nodelocks: one thread per decision adds what its locked hands' rows hold, mixed with
// their place (`locks::word`), to `proof[0]`.
kernel void held(constant P &p [[buffer(0)]], device const uint *list [[buffer(1)]], device const uint *tpay [[buffer(2)]],
                 device const uint *player [[buffer(3)]], device const uint *nch [[buffer(4)]], device const uint *soff [[buffer(5)]],
                 device const float *locks [[buffer(6)]], device const float *strat [[buffer(7)]],
                 device atomic_uint *proof [[buffer(8)]], uint2 id [[thread_position_in_grid]]) {
    uint y = id.x;
    if (y >= p.count) return;
    uint v = list[p.lo + y];
    uint n = np(p, player[v]), na = nch[v], o = soff[v], at = tpay[p.lo + y];
    uint sum = 0;
    for (uint h = 0; h < n; h++) {
        if (locks[at + h] == 0.0f) continue;
        for (uint a = 0; a < na; a++) sum += lock_word(strat[o + a * n + h], at + n + a * n + h);
    }
    atomic_fetch_add_explicit(&proof[0], sum, memory_order_relaxed);
}

inline bool holds(device const ushort *hcombo, device const ushort *cc, uint ho, uint h, uint card) {
    uint c = cc[hcombo[ho + h]];
    return (c & 0xFFu) == card || (c >> 8) == card;
}

// Reach rows down: one threadgroup per node of `list[lo .. lo + count)` (one depth). Below a decision of player q
// the child's row of q is the parent's times the action's strategy; below a chance card every player's row is the
// parent's with the card's hands zeroed. `only` (< 3): only that player's rows are recomputed (the others' strategies
// did not change since the last pass).
kernel void down(constant P &p [[buffer(0)]], device const uint *list [[buffer(1)]], device const uint *kind [[buffer(2)]],
                 device const uint *par [[buffer(3)]], device const uint *edge [[buffer(4)]], device const uint *player [[buffer(5)]],
                 device const uint *soff [[buffer(6)]], device const uint *rr [[buffer(7)]], device uint *nz [[buffer(8)]],
                 device const float *strat [[buffer(9)]], device float *reach [[buffer(10)]],
                 device const ushort *hcombo [[buffer(11)]], device const ushort *cc [[buffer(12)]],
                 uint tg [[threadgroup_position_in_grid]], uint t [[thread_index_in_threadgroup]],
                 uint tn [[threads_per_threadgroup]]) {
    threadgroup atomic_uint flag;
    uint v = list[p.lo + tg];
    uint u = par[v];
    if (kind[u] == ACTION) {
        uint q = player[u];
        if (p.only < 3 && q != p.only) return;
        uint n = np(p, q);
        device const float *src = reach + rr[u * 3 + q];
        device float *dst = reach + rr[v * 3 + q];
        device const float *s = strat + soff[u] + edge[v] * n;
        if (t == 0) atomic_store_explicit(&flag, 0u, memory_order_relaxed);
        threadgroup_barrier(mem_flags::mem_threadgroup);
        uint any = 0;
        for (uint h = t; h < n; h += tn) {
            float x = src[h] * s[h];
            dst[h] = x;
            any |= (x != 0.0f) ? 1u : 0u;
        }
        if (any) atomic_fetch_or_explicit(&flag, 1u, memory_order_relaxed);
        threadgroup_barrier(mem_flags::mem_threadgroup);
        if (t == 0) nz[v * 3 + q] = atomic_load_explicit(&flag, memory_order_relaxed);
    } else {
        uint card = edge[v];
        for (uint q = 0; q < 3; q++) {
            if (p.only < 3 && q != p.only) continue;
            uint n = np(p, q), ho = hoff(p, q);
            device const float *src = reach + rr[u * 3 + q];
            device float *dst = reach + rr[v * 3 + q];
            if (t == 0) atomic_store_explicit(&flag, 0u, memory_order_relaxed);
            threadgroup_barrier(mem_flags::mem_threadgroup);
            uint any = 0;
            for (uint h = t; h < n; h += tn) {
                float x = holds(hcombo, cc, ho, h, card) ? 0.0f : src[h];
                dst[h] = x;
                any |= (x != 0.0f) ? 1u : 0u;
            }
            if (any) atomic_fetch_or_explicit(&flag, 1u, memory_order_relaxed);
            threadgroup_barrier(mem_flags::mem_threadgroup);
            if (t == 0) nz[v * 3 + q] = atomic_load_explicit(&flag, memory_order_relaxed);
            threadgroup_barrier(mem_flags::mem_threadgroup);
        }
    }
}

struct Ctx { uint goff; uint ng; uint hgoff; uint segoff; };

// The terminal kernel's arithmetic (`R`, `Acc`, `DF_W`): gpu_df.metal, prepended by the host.

// Card y's hands of kind kd (0 j, 1 k, 2 j x k; `co` j's or k's context) by class against strength s: below, at,
// above, from the prefix sums of phase A (binary search for the first hand at s, then past the ties).
inline void classes(device const uint *seg, device const uint *sego, device const float *tb, device const float *ab,
                    Ctx co, uint tabg, uint kd, uint y, uint s, thread R *c) {
    uint base = sego[co.segoff];
    uint s0 = sego[co.segoff + y], s1 = sego[co.segoff + y + 1];
    uint lo = s0, hi = s1;
    while (lo < hi) {
        uint m = (lo + hi) / 2;
        if ((seg[m] >> 16) < s) lo = m + 1; else hi = m;
    }
    uint e = lo;
    while (e < s1 && (seg[e] >> 16) == s) e++;
    device const float *pre = tb + kd * tabg * DF_W;
    R tot = ld(ab + (y * 3 + kd) * DF_W);
    R b = lo < s1 ? ld(pre + (lo - base) * DF_W) : tot;
    R a = e < s1 ? ld(pre + (e - base) * DF_W) : tot;
    c[0] = b;
    c[1] = a - b;
    c[2] = tot - a;
}

// The same for a card y < 52 without a search: `rk2` the traverser's strength group's entry of `rank` (Plan3::rank).
inline void ranked(device const uint *sego, device const float *tb, device const float *ab, Ctx co, uint tabg, uint kd,
                   uint y, uint rk2, thread R *c) {
    uint s0 = sego[co.segoff + y], n = sego[co.segoff + y + 1] - s0;
    uint lo = rk2 & 0xFFu, e = rk2 >> 8;
    device const float *pre = tb + (kd * tabg + s0 - sego[co.segoff]) * DF_W;
    R tot = ld(ab + (y * 3 + kd) * DF_W);
    R b = lo < n ? ld(pre + lo * DF_W) : tot;
    R a = e < n ? ld(pre + e * DF_W) : tot;
    c[0] = b;
    c[1] = a - b;
    c[2] = tot - a;
}

// Class masses weighted by the payoff per class (`rj`: the row of `rank` of the traverser's strength group).
inline R weighted(device const uint *seg, device const uint *sego, device const float *tb, device const float *ab,
                  device const ushort *rj, Ctx co, uint tabg, uint kd, uint y, uint s, thread const float *ux) {
    R c[3];
    if (y < 52) ranked(sego, tb, ab, co, tabg, kd, y, rj[y], c);
    else classes(seg, sego, tb, ab, co, tabg, kd, y, s, c);
    return mulf(c[0], ux[0]) + mulf(c[1], ux[1]) + mulf(c[2], ux[2]);
}

// An opponent's reach row as the terminals read it: plain, or with bunching (MARG, set by the host) each hand's reach
// times its weight on the terminal's board (`Plan3::mq`). Contraction off: a product fused into the sum it goes to would
// not cancel against the same product subtracted later.
#if MARG
struct RowP {
    device const float *r;
    device const float *w;
    float operator[](uint i) const {
        #pragma clang fp contract(off)
        float x = r[i] * w[i];
        return x;
    }
};
#define ROWP(R_, W_) RowP{R_, W_}
#else
typedef device const float *RowP;
#define ROWP(R_, W_) (R_)
#endif

// Terminal values: one threadgroup per terminal of `tlist[lo .. lo + count)` (one depth), traverser `trav`.
// Table slot = the threadgroup's index (`count` <= the slots allocated). A slot's table: per kind (j, k, jk) `tabg`
// prefix masses, one per entry of the kind's card segments (DF_W floats each); then 159 totals (card x kind).
template <bool FULL>
kernel void term_t(constant P &p [[buffer(0)]], device const uint *tlist [[buffer(1)]], device const uint *tpay [[buffer(2)]],
                 device const uint *tctx [[buffer(3)]], device const uint *rr [[buffer(4)]], device const uint *nz [[buffer(5)]],
                 device const float *reach [[buffer(6)]], device float *val [[buffer(7)]], device const uint *vs [[buffer(8)]],
                 device const float *utab [[buffer(9)]], device const Ctx *ctxs [[buffer(10)]],
                 device const ushort *gstr [[buffer(11)]], device const ushort *hg [[buffer(12)]],
                 device const uint *seg [[buffer(13)]], device const uint *sego [[buffer(14)]],
                 device const ushort *cstr [[buffer(15)]], device const ushort *hcombo [[buffer(16)]],
                 device const ushort *cidx [[buffer(17)]], device const ushort *cc [[buffer(18)]],
                 device float *tab [[buffer(19)]], device float *atab [[buffer(20)]], device const uint *nzi [[buffer(21)]],
                 device const ushort *rank [[buffer(22)]], device const uint *rofs [[buffer(23)]],
#if MARG
                 device const uint *tbd [[buffer(24)]], device const float *mq [[buffer(25)]],
#endif
                 uint tg [[threadgroup_position_in_grid]], uint t [[thread_index_in_threadgroup]],
                 uint tn [[threads_per_threadgroup]]) {
    uint ti = p.lo + tg;
    uint v = tlist[ti];
    uint trav = p.trav;
    uint ni = np(p, trav);
    device float *out = val + vs[v];
    if (!alive(nz, nzi, v, trav)) {
        for (uint h = t; h < ni; h += tn) out[h] = 0.0f;
        return;
    }
    uint j = trav == 0 ? 1 : 0;
    uint k = trav == 2 ? 1 : 2;
    device const float *U = utab + (tpay[ti] * 3 + trav) * 10;
    // The payoff's shape (exact comparisons of the host's table): `noz`: k's class does not matter (k folded), `nox`:
    // j's does not. Both: a constant (the traverser, or both opponents, folded). `FULL` 0 (`term`: at most two hands
    // live) is one of the three, with j the opponent whose class matters; 1 (`term3`) sums over the class pairs.
    bool noz = !FULL, nox = !FULL;
    if (!FULL) for (uint i = 0; i < 3; i++) {
        noz = noz && U[i * 3] == U[i * 3 + 1] && U[i * 3] == U[i * 3 + 2];
        nox = nox && U[i] == U[3 + i] && U[i] == U[6 + i];
    }
    bool flat = noz && nox;
    float ux[3] = {U[0], U[3], U[6]};
    // (flat: k, whose hands touching h are walked, the smaller range.)
    // (Never with three live: U is not transposed.)
    if (!FULL && nox && (!noz || np(p, k) > np(p, j))) {
        uint w = j; j = k; k = w;
        ux[0] = U[0]; ux[1] = U[1]; ux[2] = U[2];
    }
    uint cx = tctx[ti];
    Ctx ci = ctxs[cx * 3 + trav];
    Ctx cj = ctxs[cx * 3 + j];
    Ctx ck = ctxs[cx * 3 + k];
    uint hoj = hoff(p, j), hok = hoff(p, k), hoi = hoff(p, trav);
#if MARG
    uint nall = p.n0 + p.n1 + p.n2;
    device const float *mw = mq + tbd[ti] * (nall + 1);
#endif
    RowP rj = ROWP(reach + rr[v * 3 + j], mw + hoj);
    RowP rk = ROWP(reach + rr[v * 3 + k], mw + hok);
    device const ushort *cidk = cidx + k * 1326;
    device const ushort *cidj = cidx + j * 1326;
    device const ushort *str = cstr + cx * 1326;
    device float *tb = tab + tg * (p.tabg * 3 * DF_W);
    device float *ab = atab + tg * (159 * DF_W);
    if (!FULL) {
        // Two live hands at most: k only takes cards. Its mass avoiding h and j's hand b is, over the four cards,
        //   K(h, b) = A[b] + B[h] + sum of rk over the four combos of one card of h and one of b,
        //   A[b] = T - C[b1] - C[b2] + rk[b],  B[h] = -C[h1] - C[h2] + rk[h]   (C[y] k's mass holding y, T all of it)
        // so v(h) = sum_x ux[x] (PA[x] + B P[x]) + sum over k's hands {h1 or h2, y} of rk sum_x ux[x] Jy[x], with P, PA
        // the masses of rj, rj A over j's class-x hands avoiding h and Jy those of rj holding y.
        for (uint y = t; y < 53; y += tn) {
            Acc run = acc0();
            for (uint q = sego[ck.segoff + y]; q < sego[ck.segoff + y + 1]; q++) add(run, rk[seg[q] & 0xFFFFu]);
            st(ab + (y * 3 + 1) * DF_W, sum(run));
        }
        threadgroup_barrier(mem_flags::mem_device);
        R T = ld(ab + (52 * 3 + 1) * DF_W);
        uint jb = sego[cj.segoff];
        for (uint y = t; y < 53; y += tn) {
            Acc run = acc0(), ra = acc0();
            for (uint q = sego[cj.segoff + y]; q < sego[cj.segoff + y + 1]; q++) {
                if (!flat) {
                    st(tb + (q - jb) * DF_W, sum(run));
                    st(tb + (2 * p.tabg + q - jb) * DF_W, sum(ra));
                }
                uint b = seg[q] & 0xFFFFu;
                float w = rj[b];
                if (w == 0.0f) continue;
                uint cb = hcombo[hoj + b], bc = cc[cb], kb = cidk[cb];
                R a = T - ld(ab + ((bc & 0xFFu) * 3 + 1) * DF_W) - ld(ab + ((bc >> 8) * 3 + 1) * DF_W);
                if (kb != NO16) a = a + rv(rk[kb]);
                add(run, w);
                addr(ra, mulf(a, w));
            }
            st(ab + (y * 3 + 0) * DF_W, sum(run));
            st(ab + (y * 3 + 2) * DF_W, sum(ra));
        }
        threadgroup_barrier(mem_flags::mem_device);
        float tol2 = p.snap * U[9] * fv(ld(ab + (52 * 3) * DF_W)) * fv(T);
        uint ord2 = sego[ci.segoff + 52];
        for (uint i = t; i < ni; i += tn) {
            uint e0 = seg[ord2 + i];
            uint h = e0 & 0xFFFFu, s = e0 >> 16;
            device const ushort *rkj = rank + rofs[cx * 9 + trav * 3 + j] + hg[ci.hgoff + h] * 52;
            uint ch = hcombo[hoi + h];
            uint hs[2] = {uint(cc[ch] & 0xFFu), uint(cc[ch] >> 8)};
            uint jh = cidj[ch], kh = cidk[ch];
            float rjh = jh == NO16 ? 0.0f : rj[jh], rkh = kh == NO16 ? 0.0f : rk[kh];
            R B = rv(rkh) - ld(ab + (hs[0] * 3 + 1) * DF_W) - ld(ab + (hs[1] * 3 + 1) * DF_W);
            // P and PA weighted by ux: card 52 less the cards h1, h2, plus h itself (tied).
            R P = rv(0.0f), PA = rv(0.0f);
            for (uint i3 = 0; i3 < 3; i3++) {
                uint y = i3 == 0 ? 52u : hs[i3 - 1];
                R a, b;
                if (flat) {
                    a = mulf(ld(ab + (y * 3) * DF_W), ux[0]);
                    b = mulf(ld(ab + (y * 3 + 2) * DF_W), ux[0]);
                } else {
                    a = weighted(seg, sego, tb, ab, rkj, cj, p.tabg, 0, y, s, ux);
                    b = weighted(seg, sego, tb, ab, rkj, cj, p.tabg, 2, y, s, ux);
                }
                P = i3 == 0 ? a : P - a;
                PA = i3 == 0 ? b : PA - b;
            }
            if (rjh != 0.0f) {
                R a = T - ld(ab + (hs[0] * 3 + 1) * DF_W) - ld(ab + (hs[1] * 3 + 1) * DF_W) + rv(rkh);
                P = P + mulf(rv(rjh), ux[1]);
                PA = PA + mulf(mulf(a, rjh), ux[1]);
            }
            Acc x = acc0();
            for (uint c = 0; c < 2; c++) {
                for (uint q = sego[ck.segoff + hs[c]]; q < sego[ck.segoff + hs[c] + 1]; q++) {
                    uint b = seg[q] & 0xFFFFu;
                    float w = rk[b];
                    uint bc = cc[hcombo[hok + b]];
                    uint y = (bc & 0xFFu) == hs[c] ? bc >> 8 : bc & 0xFFu;
                    if (w == 0.0f || y == hs[1 - c]) continue;
                    R J = flat ? mulf(ld(ab + (y * 3) * DF_W), ux[0]) : weighted(seg, sego, tb, ab, rkj, cj, p.tabg, 0, y, s, ux);
                    for (uint e = 0; e < 2; e++) {
                        uint cq = y < hs[e] ? (hs[e] * (hs[e] - 1) / 2 + y) : (y * (y - 1) / 2 + hs[e]);
                        uint jq = cidj[cq];
                        if (jq == NO16) continue;
                        uint sq = flat ? s : uint(str[cq]);
                        J = J - rv(rj[jq]) * rv(ux[sq < s ? 0 : (sq == s ? 1 : 2)]);
                    }
                    addr(x, mulf(J, w));
                }
            }
            float val0 = fv((PA + B * P) + sum(x));
#if MARG
            val0 = fabs(val0) <= tol2 ? 0.0f : val0 * mw[hoi + h] * mw[nall];
            out[h] = val0;
#else
            out[h] = fabs(val0) <= tol2 ? 0.0f : val0;
#endif
        }
        return;
    }
    // Phase A: lane (card y, kind: 0 j, 1 k, 2 jk) walks its card's hands in strength order, writing before each the
    // mass of the hands before it (exclusive prefix sums; kind kd's entries at kd * tabg + the position in the
    // context's segments), then the card's total.
    for (uint lane = t; lane < 159; lane += tn) {
        uint y = lane % 53, kd = lane / 53;
        Ctx co = kd == 1 ? ck : cj;
        uint base = sego[co.segoff];
        uint s0 = sego[co.segoff + y], s1 = sego[co.segoff + y + 1];
        RowP rw = kd == 1 ? rk : rj;
        uint ho = kd == 1 ? hok : hoj;
        device float *pre = tb + kd * p.tabg * DF_W;
        Acc run = acc0();
        for (uint q = s0; q < s1; q++) {
            st(pre + (q - base) * DF_W, sum(run));
            uint b = seg[q] & 0xFFFFu;
            float w = rw[b];
            if (kd == 2) {
                uint kb = cidk[hcombo[ho + b]];
                w = kb == NO16 ? 0.0f : w * rk[kb];
            }
            add(run, w);
        }
        st(ab + (y * 3 + kd) * DF_W, sum(run));
    }
    threadgroup_barrier(mem_flags::mem_device);
    float umax = U[9];
    float aj = fv(ld(ab + (52 * 3 + 0) * DF_W)), ak = fv(ld(ab + (52 * 3 + 1) * DF_W));
    float tol = p.snap * umax * aj * ak;
    // Phase C: each of the traverser's hands, taken in strength order (its card-52 segment) so that neighbouring
    // threads search the same places.
    uint ord = sego[ci.segoff + 52];
    for (uint i = t; i < ni; i += tn) {
        uint e0 = seg[ord + i];
        uint h = e0 & 0xFFFFu, s = e0 >> 16;
        uint g = hg[ci.hgoff + h];
        device const ushort *rkj = rank + rofs[cx * 9 + trav * 3 + j] + g * 52;
        device const ushort *rkk = rank + rofs[cx * 9 + trav * 3 + k] + g * 52;
        uint ch = hcombo[hoi + h];
        uint hc = cc[ch];
        uint h1 = hc & 0xFFu, h2 = hc >> 8;
        // Class masses at card y: 0 below, 1 at, 2 above (total minus the two).
        R mj[3], mk[3], me[3];
        {
            uint jh = cidj[ch], kh = cidk[ch];
            float rjh = jh == NO16 ? 0.0f : rj[jh];
            float rkh = kh == NO16 ? 0.0f : rk[kh];
            R cj3[3][3], ck3[3][3], ce3[3][3];
            uint ys[3] = {52u, h1, h2};
            for (uint i = 0; i < 3; i++) {
                uint y = ys[i];
                if (y == 52) {
                    classes(seg, sego, tb, ab, cj, p.tabg, 0, y, s, cj3[i]);
                    classes(seg, sego, tb, ab, ck, p.tabg, 1, y, s, ck3[i]);
                    classes(seg, sego, tb, ab, cj, p.tabg, 2, y, s, ce3[i]);
                } else {
                    ranked(sego, tb, ab, cj, p.tabg, 0, y, rkj[y], cj3[i]);
                    ranked(sego, tb, ab, ck, p.tabg, 1, y, rkk[y], ck3[i]);
                    ranked(sego, tb, ab, cj, p.tabg, 2, y, rkj[y], ce3[i]);
                }
            }
            for (uint x = 0; x < 3; x++) {
                mj[x] = cj3[0][x] - cj3[1][x] - cj3[2][x];
                mk[x] = ck3[0][x] - ck3[1][x] - ck3[2][x];
                me[x] = ce3[0][x] - ce3[1][x] - ce3[2][x];
            }
            mj[1] = mj[1] + rv(rjh);
            mk[1] = mk[1] + rv(rkh);
            me[1] = me[1] + rv(rjh) * rv(rkh);
        }
        R t1 = rv(0.0f);
        for (uint x = 0; x < 3; x++) t1 = t1 + mj[x] * (mulf(mk[0], U[x * 3]) + mulf(mk[1], U[x * 3 + 1]) + mulf(mk[2], U[x * 3 + 2]));
        R t3 = mulf(me[0], U[0]) + mulf(me[1], U[4]) + mulf(me[2], U[8]);
        Acc t2 = acc0();
        for (uint y = 0; y < 52; y++) {
            if (y == h1 || y == h2) continue;
            R aty = ld(ab + (y * 3 + 0) * DF_W), aky = ld(ab + (y * 3 + 1) * DF_W);
            // No hand of one opponent holds y (a board card, or blocked): its D row is 0, so is the term.
            if (is0(aty) || is0(aky)) continue;
            R dj[3], dk[3];
            ranked(sego, tb, ab, cj, p.tabg, 0, y, rkj[y], dj);
            ranked(sego, tb, ab, ck, p.tabg, 1, y, rkk[y], dk);
            // The combos {y, h1}, {y, h2} are not opponent hands avoiding h: take them out of their class.
            for (uint e = 0; e < 2; e++) {
                uint hx = e == 0 ? h1 : h2;
                uint cq = y < hx ? (hx * (hx - 1) / 2 + y) : (y * (y - 1) / 2 + hx);
                uint sq = str[cq];
                uint cl = sq < s ? 0u : (sq == s ? 1u : 2u);
                uint jq = cidj[cq], kq = cidk[cq];
                if (jq != NO16) dj[cl] = dj[cl] - rv(rj[jq]);
                if (kq != NO16) dk[cl] = dk[cl] - rv(rk[kq]);
            }
            R w = dj[0] * (mulf(dk[0], U[0]) + mulf(dk[1], U[1]) + mulf(dk[2], U[2]))
                + dj[1] * (mulf(dk[0], U[3]) + mulf(dk[1], U[4]) + mulf(dk[2], U[5]))
                + dj[2] * (mulf(dk[0], U[6]) + mulf(dk[1], U[7]) + mulf(dk[2], U[8]));
            addr(t2, w);
        }
        float val0 = fv((t1 - sum(t2)) + t3);
#if MARG
        val0 = fabs(val0) <= tol ? 0.0f : val0 * mw[hoi + h] * mw[nall];
        out[h] = val0;
#else
        out[h] = fabs(val0) <= tol ? 0.0f : val0;
#endif
    }
}

typedef decltype(term_t<false>) term_fn;
template [[host_name("term")]] kernel term_fn term_t<false>;
template [[host_name("term3")]] kernel term_fn term_t<true>;

// ---- Payoffs that are not chip EV (ICM, bounties, FGS): what the order of the opponents' hands adds ----
//
// The CubeCL kernel `pairs` (gpu_multiway_cubecl/pairs.rs, where the sums are written out) with this file's tables: `rank`
// by (traverser, opponent) for y < 52, a search for card 52, no chunks. Runs after `term` / `term3` on the terminals of
// `Plan3::pair` and adds to their value rows. With ptab = (w0, w1, w2, w3, largest) per (payoff, traverser)
// (`split_payoff`), b of the first opponent j, c of the second, k, disjoint and avoiding h:
//
//   v(h) += w0 [c < b < h] + w1 [c = b < h] + w2 [c < b] + w3 [c = b]      (masses of rj(b) rk(c))
//
// With bunching (MARG) a reach is weighted as `term` reads it (`RowP`), and what is added by h's weight and the board's.
//
// A slot of `tab` (values of DF_W floats): prefix sums by card of rj, rk, rj K<, rj K= (`tabg` each), their totals
// (card * 4 + kind), then per hand b of j rj K< and rj K= and per hand c of k J> and J= (`maxn` each).
#define PTOT 212u

// Card y's mass of one kind (`pre` its prefix sums, `tot` its total) below, at and above strength s; `rk2` the entry of
// `rank` for y < 52.
inline void pclasses(device const uint *seg, device const uint *sego, device const float *pre, R tot, Ctx co, uint y, uint s,
                     uint rk2, thread R *c) {
    uint base = sego[co.segoff], s0 = sego[co.segoff + y], s1 = sego[co.segoff + y + 1];
    uint lo, e;
    if (y < 52) {
        lo = s0 + (rk2 & 0xFFu);
        e = s0 + (rk2 >> 8);
    } else {
        lo = s0;
        uint hi = s1;
        while (lo < hi) {
            uint m = (lo + hi) / 2;
            if ((seg[m] >> 16) < s) lo = m + 1; else hi = m;
        }
        e = lo;
        hi = s1;
        while (e < hi) {
            uint m = (e + hi) / 2;
            if ((seg[m] >> 16) <= s) e = m + 1; else hi = m;
        }
    }
    R b = lo < s1 ? ld(pre + (lo - base) * DF_W) : tot;
    R a = e < s1 ? ld(pre + (e - base) * DF_W) : tot;
    c[0] = b;
    c[1] = a - b;
    c[2] = tot - a;
}

// The same less the hands holding card a or b (a hand {a, b} itself is taken out twice).
inline void pavoid(device const uint *seg, device const uint *sego, device const float *tb, device const float *tt, uint tabg,
                   uint kd, Ctx co, uint a, uint b, uint s, device const ushort *rk, thread R *c) {
    device const float *pre = tb + kd * tabg * DF_W;
    R x[3], y[3];
    pclasses(seg, sego, pre, ld(tt + (52 * 4 + kd) * DF_W), co, 52, s, 0, c);
    pclasses(seg, sego, pre, ld(tt + (a * 4 + kd) * DF_W), co, a, s, rk[a], x);
    pclasses(seg, sego, pre, ld(tt + (b * 4 + kd) * DF_W), co, b, s, rk[b], y);
    for (uint i = 0; i < 3; i++) c[i] = c[i] - x[i] - y[i];
}

inline float reach_of(RowP r, uint i) { return i == NO16 ? 0.0f : r[i]; }

kernel void pairs(constant P &p [[buffer(0)]], device const uint *tlist [[buffer(1)]], device const uint *tpay [[buffer(2)]],
                  device const uint *tctx [[buffer(3)]], device const uint *rr [[buffer(4)]], device const uint *nz [[buffer(5)]],
                  device const float *reach [[buffer(6)]], device float *val [[buffer(7)]], device const uint *vs [[buffer(8)]],
                  device const float *ptab [[buffer(9)]], device const Ctx *ctxs [[buffer(10)]],
                  device const ushort *hg [[buffer(11)]], device const uint *seg [[buffer(12)]],
                  device const uint *sego [[buffer(13)]], device const ushort *cstr [[buffer(14)]],
                  device const ushort *hcombo [[buffer(15)]], device const ushort *cidx [[buffer(16)]],
                  device const ushort *cc [[buffer(17)]], device float *tab [[buffer(18)]], device const uint *nzi [[buffer(19)]],
                  device const ushort *rank [[buffer(20)]], device const uint *rofs [[buffer(21)]],
#if MARG
                  device const uint *tbd [[buffer(22)]], device const float *mq [[buffer(23)]],
#endif
                  uint tg [[threadgroup_position_in_grid]], uint t [[thread_index_in_threadgroup]],
                  uint tn [[threads_per_threadgroup]]) {
    uint ti = p.lo + tg;
    uint v = tlist[ti];
    uint trav = p.trav;
    // A dead terminal's row is 0 already.
    if (!alive(nz, nzi, v, trav)) return;
    uint j = trav == 0 ? 1 : 0;
    uint k = trav == 2 ? 1 : 2;
    uint ni = np(p, trav), nj = np(p, j), nk = np(p, k);
    device float *out = val + vs[v];
    uint cx = tctx[ti];
    Ctx ci = ctxs[cx * 3 + trav];
    Ctx cj = ctxs[cx * 3 + j];
    Ctx ck = ctxs[cx * 3 + k];
    uint hoi = hoff(p, trav), hoj = hoff(p, j), hok = hoff(p, k);
#if MARG
    uint nall = p.n0 + p.n1 + p.n2;
    device const float *mw = mq + tbd[ti] * (nall + 1);
#endif
    RowP rj = ROWP(reach + rr[v * 3 + j], mw + hoj);
    RowP rk = ROWP(reach + rr[v * 3 + k], mw + hok);
    device const ushort *cidj = cidx + j * 1326;
    device const ushort *cidk = cidx + k * 1326;
    device const ushort *str = cstr + cx * 1326;
    // Where a hand of i falls among o's: i's strength group's row of `rank`.
    device const ushort *rjk = rank + rofs[cx * 9 + j * 3 + k];
    device const ushort *rkj = rank + rofs[cx * 9 + k * 3 + j];
    device const ushort *rij = rank + rofs[cx * 9 + trav * 3 + j];
    device float *tb = tab + tg * ((p.tabg * 4 + PTOT + p.maxn * 4) * DF_W);
    device float *tt = tb + p.tabg * 4 * DF_W;
    device float *hlt = tt + PTOT * DF_W;
    device float *heq = hlt + p.maxn * DF_W;
    device float *hgt = heq + p.maxn * DF_W;
    device float *hje = hgt + p.maxn * DF_W;
    // Prefix sums of rj and rk by card, in strength order.
    for (uint lane = t; lane < 106; lane += tn) {
        uint y = lane % 53, kd = lane / 53;
        Ctx co = kd == 1 ? ck : cj;
        RowP rw = kd == 1 ? rk : rj;
        uint base = sego[co.segoff];
        device float *pre = tb + kd * p.tabg * DF_W;
        Acc run = acc0();
        for (uint q = sego[co.segoff + y]; q < sego[co.segoff + y + 1]; q++) {
            st(pre + (q - base) * DF_W, sum(run));
            add(run, rw[seg[q] & 0xFFFFu]);
        }
        st(tt + (y * 4 + kd) * DF_W, sum(run));
    }
    threadgroup_barrier(mem_flags::mem_device);
    // Per hand b of j: rj(b) x k's mass below and tied with b, avoiding b.
    for (uint b = t; b < nj; b += tn) {
        float w = rj[b];
        R lt = rv(0.0f), eq = rv(0.0f);
        if (w != 0.0f) {
            uint cb = hcombo[hoj + b], bc = cc[cb];
            R c[3];
            pavoid(seg, sego, tb, tt, p.tabg, 1, ck, bc & 0xFFu, bc >> 8, str[cb], rjk + hg[cj.hgoff + b] * 52, c);
            lt = mulf(c[0], w);
            eq = mulf(c[1] + rv(reach_of(rk, cidk[cb])), w);
        }
        st(hlt + b * DF_W, lt);
        st(heq + b * DF_W, eq);
    }
    // Per hand c of k: j's mass above and tied with c, avoiding c.
    for (uint c = t; c < nk; c += tn) {
        if (rk[c] == 0.0f) continue;
        uint ch = hcombo[hok + c], hc = cc[ch];
        R m[3];
        pavoid(seg, sego, tb, tt, p.tabg, 0, cj, hc & 0xFFu, hc >> 8, str[ch], rkj + hg[ck.hgoff + c] * 52, m);
        st(hgt + c * DF_W, m[2]);
        st(hje + c * DF_W, m[1] + rv(reach_of(rj, cidj[ch])));
    }
    threadgroup_barrier(mem_flags::mem_device);
    // Prefix sums of the first two by j's cards.
    for (uint lane = t; lane < 106; lane += tn) {
        uint y = lane % 53, kd = lane / 53;
        uint base = sego[cj.segoff];
        device const float *w = kd == 1 ? heq : hlt;
        device float *pre = tb + (kd + 2) * p.tabg * DF_W;
        Acc run = acc0();
        for (uint q = sego[cj.segoff + y]; q < sego[cj.segoff + y + 1]; q++) {
            st(pre + (q - base) * DF_W, sum(run));
            addr(run, ld(w + (seg[q] & 0xFFFFu) * DF_W));
        }
        st(tt + (y * 4 + kd + 2) * DF_W, sum(run));
    }
    threadgroup_barrier(mem_flags::mem_device);
    device const float *W = ptab + (tpay[ti] * 3 + trav) * 5;
    float lg = W[0], le = W[1], ag = W[2], ae = W[3];
    float tol = p.snap * W[4] * fv(ld(tt + (52 * 4 + 0) * DF_W)) * fv(ld(tt + (52 * 4 + 1) * DF_W));
    for (uint h = t; h < ni; h += tn) {
        uint ch = hcombo[hoi + h], hc = cc[ch];
        uint h1 = hc & 0xFFu, h2 = hc >> 8;
        uint s = str[ch];
        device const ushort *rh = rij + hg[ci.hgoff + h] * 52;
        uint jh = cidj[ch];
        float rjh = reach_of(rj, jh), rkh = reach_of(rk, cidk[ch]);
        // The sums over b with K(b) that do not see h's cards: every b avoiding h, and those below h.
        R lt[3], eq[3], mj[3];
        pavoid(seg, sego, tb, tt, p.tabg, 2, cj, h1, h2, s, rh, lt);
        pavoid(seg, sego, tb, tt, p.tabg, 3, cj, h1, h2, s, rh, eq);
        pavoid(seg, sego, tb, tt, p.tabg, 0, cj, h1, h2, s, rh, mj);
        R gt = lt[0] + lt[1] + lt[2], tie = eq[0] + eq[1] + eq[2];
        if (jh != NO16) {
            gt = gt + ld(hlt + jh * DF_W);
            tie = tie + ld(heq + jh * DF_W);
        }
        mj[1] = mj[1] + rv(rjh);
        // c = h: b above h, b tied with h.
        if (rkh != 0.0f) {
            gt = gt - mulf(mj[2], rkh);
            tie = tie - mulf(mj[1], rkh);
        }
        R base = mj[1] + mj[2]; // j's mass at h's strength and above
        // c = {hi, y}, hi a card of h, ho the other: j's hands avoiding c, less those holding ho, plus h and
        // q = {y, ho}, taken out twice.
        Acc x2 = acc0();
        for (uint y = 0; y < 52; y++) {
            if (y == h1 || y == h2 || is0(ld(tt + (y * 4 + 1) * DF_W))) continue;
            uint cs[2] = {y < h1 ? h1 * (h1 - 1) / 2 + y : y * (y - 1) / 2 + h1, y < h2 ? h2 * (h2 - 1) / 2 + y : y * (y - 1) / 2 + h2};
            uint ks[2] = {cidk[cs[0]], cidk[cs[1]]};
            float ws[2] = {reach_of(rk, ks[0]), reach_of(rk, ks[1])};
            if (ws[0] == 0.0f && ws[1] == 0.0f) continue;
            R my[3];
            pclasses(seg, sego, tb, ld(tt + (y * 4) * DF_W), cj, y, s, rh[y], my);
            R gey = my[1] + my[2];
            for (uint e = 0; e < 2; e++) {
                float w = ws[e];
                if (w == 0.0f) continue;
                uint ho = e == 0 ? h2 : h1, kq = ks[e], q = cs[1 - e];
                uint sc = str[cs[e]], sq = str[q];
                float rjq = reach_of(rj, cidj[q]);
                R mo[3];
                pclasses(seg, sego, tb, ld(tt + (ho * 4) * DF_W), cj, ho, sc, (rkj + hg[ck.hgoff + kq] * 52)[ho], mo);
                R pgt = ld(hgt + kq * DF_W) - mo[2] + (rv(s > sc ? rjh : 0.0f) + rv(sq > sc ? rjq : 0.0f));
                R peq = ld(hje + kq * DF_W) - mo[1] + (rv(s == sc ? rjh : 0.0f) + rv(sq == sc ? rjq : 0.0f));
                R x = mulf(pgt, ag) + mulf(peq, ae);
                if (sc < s) {
                    // b strictly between c and h: above c less at least h's strength.
                    R pge = base - gey + rv(sq >= s ? rjq : 0.0f);
                    x = x + (mulf(pgt - pge, lg) + mulf(peq, le));
                }
                addr(x2, mulf(x, w));
            }
        }
        R all = mulf(gt, ag) + mulf(tie, ae);
        R ll = mulf(lt[0], lg) + mulf(eq[0], le);
        R more = all + ll - sum(x2);
        float tolh = tol;
#if MARG
        // `term` has put h's own weight and the board's on the values this adds to.
        more = mulf(mulf(more, mw[hoi + h]), mw[nall]);
        tolh = tol * mw[hoi + h] * mw[nall];
#endif
        float val0 = fv(more + rv(out[h]));
        out[h] = fabs(val0) <= tolh ? 0.0f : val0;
    }
}

// Values and updates of the decisions and chance nodes of one depth: x = the traverser's hand, y = node.
// mode 0: CFR (the traverser's decisions update their regrets and strategy sums), 1: the strategy's value (`strat`
// holds the average strategy), 2: the best response (max over the traverser's actions).
kernel void up(constant P &p [[buffer(0)]], device const uint *list [[buffer(1)]], device const uint *kind [[buffer(2)]],
               device const uint *player [[buffer(3)]], device const uint *fc [[buffer(4)]], device const uint *nch [[buffer(5)]],
               device const uint *soff [[buffer(6)]], device const uint *rr [[buffer(7)]], device const uint *nz [[buffer(8)]],
               device const float *strat [[buffer(9)]], device float *reg [[buffer(10)]], device float *ssum [[buffer(11)]],
               device const float *reach [[buffer(12)]], device float *val [[buffer(13)]], device const uint *vs [[buffer(14)]],
               device const uint *edge [[buffer(15)]], device const float *cf [[buffer(16)]],
               device const uint *ioff [[buffer(17)]], device const uint *iso [[buffer(18)]], device const uint *perm [[buffer(19)]],
               device const ushort *hcombo [[buffer(20)]], device const ushort *cc [[buffer(21)]],
               device const uint *nzi [[buffer(22)]],
               uint2 id [[thread_position_in_grid]]) {
    if (id.y >= p.count) return;
    uint v = list[p.lo + id.y];
    uint trav = p.trav;
    uint n = np(p, trav);
    uint h = id.x;
    if (h >= n) return;
    device float *out = val + vs[v];
    // A node where an opponent has no reach is worth 0, but the traverser's own decisions there still update (regret
    // discount, own reach into the strategy sums) while its row has mass: their children are dead too, so worth 0
    // (the CPU's `street::nodes`, results/multiway_zero_reach_2026-12-23). Uniform over the node: no divergence within a row.
    if (!alive(nz, nzi, v, trav)
        && !(p.mode == 0 && kind[v] == ACTION && player[v] == trav && nz[nzi[v * 3 + trav]] != 0)) {
        out[h] = 0.0f;
        return;
    }
    uint f0 = fc[v], na = nch[v];
    if (kind[v] == ACTION) {
        uint q = player[v];
        if (q == trav) {
            uint o = soff[v];
            if (p.mode == 2) {
                float m = -INFINITY;
                for (uint a = 0; a < na; a++) m = max(m, val[vs[f0 + a] + h]);
                out[h] = m;
                return;
            }
            float acc = 0.0f;
            for (uint a = 0; a < na; a++) acc += strat[o + a * n + h] * val[vs[f0 + a] + h];
            out[h] = acc;
            if (p.mode != 0) return;
            float own = reach[rr[v * 3 + trav] + h];
            for (uint a = 0; a < na; a++) {
                uint i = o + a * n + h;
                float r = reg[i];
                float disc = r > 0.0f ? p.pos : p.neg;
                r = r * disc + (val[vs[f0 + a] + h] - acc);
                if (p.plus != 0 && r < 0.0f) r = 0.0f;
                reg[i] = r;
                if (p.sums != 0) ssum[i] = ssum[i] * p.gamma + own * strat[i];
            }
        } else {
            float acc = val[vs[f0] + h];
            for (uint a = 1; a < na; a++) acc += val[vs[f0 + a] + h];
            out[h] = acc;
        }
    } else {
        uint ho = hoff(p, trav);
        float acc = 0.0f;
        for (uint i = 0; i < na; i++) {
            uint c = f0 + i;
            float x = holds(hcombo, cc, ho, h, edge[c]) ? 0.0f : val[vs[c] + h];
            acc = i == 0 ? x : acc + x;
        }
        for (uint e = ioff[v]; e < ioff[v + 1]; e++) {
            uint i = iso[e] & 0xFFFFu, sw = iso[e] >> 16;
            uint qh = perm[(trav * 6 + sw) * p.maxn + h];
            if (qh == NONE) continue;
            uint c = f0 + i;
            acc += holds(hcombo, cc, ho, qh, edge[c]) ? 0.0f : val[vs[c] + qh];
        }
        out[h] = acc * cf[v];
    }
}
