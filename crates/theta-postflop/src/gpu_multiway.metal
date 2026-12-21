// theta's 3-player postflop DCFR on Metal (`gpu_multiway.rs`; design: docs/design/gpu_multiway_2026-12-21.md).
//
// The tree (`multiway::Node`) is flattened breadth-first. Per traverser pass: regret matching of the player updated
// last (`rm`), reach rows down one dispatch per depth (`down`, only that player's rows), then from the deepest depth
// up: the terminals of the depth (`term`, one threadgroup each) and the decisions and chance nodes of the depth (`up`:
// values, regret and strategy-sum updates). The same passes with the average strategy (`avg`) give the EVs and the
// best responses (`up` modes 1 and 2).
//
// Reach rows are shared down the tree: a node has a row per player (`rr[v * 3 + q]`, offsets into `reach`); only the
// acting player's row is new below a decision, every player's below a chance card. `nz[v * 3 + q]` says whether the
// row has a nonzero entry: a node where an opponent of the traverser has none is skipped (value 0, no update), as the
// CPU's `cfr` returns early there. A dead node's descendants are dead (rows only lose mass going down). `down` writes
// a row's flag at its owner (the node where it is new); readers look it up through `nzi`.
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
// per terminal (`tab`): for each of the traverser's strength groups and card y (52 = every card), the mass below and
// at the group's strength, built by one lane per (card, j / k / jk) walking that card's hands in strength order.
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

inline bool alive(device const uint *nz, device const uint *nzi, uint v, uint trav) {
    for (uint q = 0; q < 3; q++) if (q != trav && nz[nzi[v * 3 + q]] == 0) return false;
    return true;
}

// Neumaier's compensated sum.
inline void kadd(thread float &s, thread float &c, float x) {
    float t = s + x;
    if (fabs(s) >= fabs(x)) c += (s - t) + x; else c += (x - t) + s;
    s = t;
}

struct Ctx { uint goff; uint ng; uint hgoff; uint segoff; };

// The terminal kernel's arithmetic: `DF` 1 (the host's define) double-float (a value as an unevaluated sum hi + lo of
// two f32, about 48 bits: TwoSum additions, FMA products), else f32 with compensated running sums. W: floats per value.
#ifndef DF
#define DF 1
#endif
#if DF
struct R { float hi; float lo; };
inline R rv(float x) { return R{x, 0.0f}; }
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
    float p = a.hi * b.hi;
    float e = fma(a.hi, b.hi, -p) + (a.hi * b.lo + a.lo * b.hi);
    float hi = p + e;
    return R{hi, e - (hi - p)};
}
inline float fv(R a) { return a.hi + a.lo; }
inline bool is0(R a) { return a.hi == 0.0f; }
#define W 2u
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
inline float fv(R a) { return a; }
inline bool is0(R a) { return a == 0.0f; }
#define W 1u
inline R ld(device const float *p) { return p[0]; }
inline void st(device float *p, R a) { p[0] = a; }
struct Acc { float s; float c; };
inline Acc acc0() { return Acc{0.0f, 0.0f}; }
inline void add(thread Acc &a, float x) { kadd(a.s, a.c, x); }
inline void addr(thread Acc &a, R x) { kadd(a.s, a.c, x); }
inline R sum(Acc a) { return a.s + a.c; }
#endif

// Terminal values: one threadgroup per terminal of `tlist[lo .. lo + count)` (one depth), traverser `trav`.
// Table slot = the threadgroup's index (`count` <= the slots allocated). A slot's table: per strength group g and card
// y, per kind (j, k, jk), the mass below and at the group's strength (W floats each); then 159 totals (W each).
kernel void term(constant P &p [[buffer(0)]], device const uint *tlist [[buffer(1)]], device const uint *tpay [[buffer(2)]],
                 device const uint *tctx [[buffer(3)]], device const uint *rr [[buffer(4)]], device const uint *nz [[buffer(5)]],
                 device const float *reach [[buffer(6)]], device float *val [[buffer(7)]], device const uint *vs [[buffer(8)]],
                 device const float *utab [[buffer(9)]], device const Ctx *ctxs [[buffer(10)]],
                 device const ushort *gstr [[buffer(11)]], device const ushort *hg [[buffer(12)]],
                 device const uint *seg [[buffer(13)]], device const uint *sego [[buffer(14)]],
                 device const ushort *cstr [[buffer(15)]], device const ushort *hcombo [[buffer(16)]],
                 device const ushort *cidx [[buffer(17)]], device const ushort *cc [[buffer(18)]],
                 device float *tab [[buffer(19)]], device float *atab [[buffer(20)]], device const uint *nzi [[buffer(21)]],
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
    uint cx = tctx[ti];
    Ctx ci = ctxs[cx * 3 + trav];
    Ctx cj = ctxs[cx * 3 + j];
    Ctx ck = ctxs[cx * 3 + k];
    device const float *rj = reach + rr[v * 3 + j];
    device const float *rk = reach + rr[v * 3 + k];
    uint hoj = hoff(p, j), hok = hoff(p, k), hoi = hoff(p, trav);
    device const ushort *cidk = cidx + k * 1326;
    device const ushort *cidj = cidx + j * 1326;
    device const ushort *str = cstr + cx * 1326;
    device float *tb = tab + tg * (p.tabg * 53 * 6 * W);
    device float *ab = atab + tg * (159 * W);
    // Phase A: lane (card y, kind: 0 j, 1 k, 2 jk) walks its card's hands in strength order against the traverser's
    // strength groups.
    for (uint lane = t; lane < 159; lane += tn) {
        uint y = lane % 53, kd = lane / 53;
        Ctx co = kd == 1 ? ck : cj;
        uint s0 = sego[co.segoff + y], s1 = sego[co.segoff + y + 1];
        device const float *rw = kd == 1 ? rk : rj;
        uint ho = kd == 1 ? hok : hoj;
        uint ptr = s0;
        Acc below = acc0();
        for (uint g = 0; g < ci.ng; g++) {
            uint s = gstr[ci.goff + g];
            while (ptr < s1 && (seg[ptr] >> 16) < s) {
                uint b = seg[ptr] & 0xFFFFu;
                float w = rw[b];
                if (kd == 2) {
                    uint kb = cidk[hcombo[ho + b]];
                    w = kb == NO16 ? 0.0f : w * rk[kb];
                }
                add(below, w);
                ptr++;
            }
            Acc at = acc0();
            uint q2 = ptr;
            while (q2 < s1 && (seg[q2] >> 16) == s) {
                uint b = seg[q2] & 0xFFFFu;
                float w = rw[b];
                if (kd == 2) {
                    uint kb = cidk[hcombo[ho + b]];
                    w = kb == NO16 ? 0.0f : w * rk[kb];
                }
                add(at, w);
                q2++;
            }
            uint o = ((g * 53 + y) * 6 + kd * 2) * W;
            st(tb + o, sum(below));
            st(tb + o + W, sum(at));
        }
        while (ptr < s1) {
            uint b = seg[ptr] & 0xFFFFu;
            float w = rw[b];
            if (kd == 2) {
                uint kb = cidk[hcombo[ho + b]];
                w = kb == NO16 ? 0.0f : w * rk[kb];
            }
            add(below, w);
            ptr++;
        }
        st(ab + (y * 3 + kd) * W, sum(below));
    }
    threadgroup_barrier(mem_flags::mem_device);
    device const float *U = utab + (tpay[ti] * 3 + trav) * 10;
    float umax = U[9];
    float aj = fv(ld(ab + (52 * 3 + 0) * W)), ak = fv(ld(ab + (52 * 3 + 1) * W));
    float tol = p.snap * umax * aj * ak;
    R u[9];
    for (uint i = 0; i < 9; i++) u[i] = rv(U[i]);
    // Phase C: each of the traverser's hands.
    for (uint h = t; h < ni; h += tn) {
        uint ch = hcombo[hoi + h];
        uint hc = cc[ch];
        uint h1 = hc & 0xFFu, h2 = hc >> 8;
        uint g = hg[ci.hgoff + h];
        uint s = gstr[ci.goff + g];
        device const float *row = tb + g * 53 * 6 * W;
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
                device const float *r = row + y * 6 * W;
                cj3[i][0] = ld(r); cj3[i][1] = ld(r + W); cj3[i][2] = ld(ab + (y * 3 + 0) * W) - cj3[i][0] - cj3[i][1];
                ck3[i][0] = ld(r + 2 * W); ck3[i][1] = ld(r + 3 * W); ck3[i][2] = ld(ab + (y * 3 + 1) * W) - ck3[i][0] - ck3[i][1];
                ce3[i][0] = ld(r + 4 * W); ce3[i][1] = ld(r + 5 * W); ce3[i][2] = ld(ab + (y * 3 + 2) * W) - ce3[i][0] - ce3[i][1];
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
        for (uint x = 0; x < 3; x++) t1 = t1 + mj[x] * (u[x * 3] * mk[0] + u[x * 3 + 1] * mk[1] + u[x * 3 + 2] * mk[2]);
        R t3 = u[0] * me[0] + u[4] * me[1] + u[8] * me[2];
        Acc t2 = acc0();
        for (uint y = 0; y < 52; y++) {
            if (y == h1 || y == h2) continue;
            R aty = ld(ab + (y * 3 + 0) * W), aky = ld(ab + (y * 3 + 1) * W);
            // No hand of one opponent holds y (a board card, or blocked): its D row is 0, so is the term.
            if (is0(aty) || is0(aky)) continue;
            device const float *r = row + y * 6 * W;
            R dj[3], dk[3];
            dj[0] = ld(r); dj[1] = ld(r + W); dj[2] = aty - dj[0] - dj[1];
            dk[0] = ld(r + 2 * W); dk[1] = ld(r + 3 * W); dk[2] = aky - dk[0] - dk[1];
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
            R w = dj[0] * (u[0] * dk[0] + u[1] * dk[1] + u[2] * dk[2])
                + dj[1] * (u[3] * dk[0] + u[4] * dk[1] + u[5] * dk[2])
                + dj[2] * (u[6] * dk[0] + u[7] * dk[1] + u[8] * dk[2]);
            addr(t2, w);
        }
        float val0 = fv((t1 - sum(t2)) + t3);
        out[h] = fabs(val0) <= tol ? 0.0f : val0;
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
    if (!alive(nz, nzi, v, trav)) {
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
