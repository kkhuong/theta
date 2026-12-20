//! Subtree-major Metal kernel (ROADMAP item 4, 2026-12-18; feature `gpu`, macOS): the DCFR iteration as a depth-first
//! walk per threadgroup instead of the breadth-first levels of `crate::gpu`.
//!
//! The tree is cut into **units**: subtrees of about equal work (terminal count), found by splitting the largest unit
//! at its root until there are enough to fill the GPU; the nodes above the cut are the **top** nodes. One pass (one
//! traverser) is two dispatches:
//!
//! 1. `walk` with one threadgroup per unit: the threadgroup computes its unit root's reaches from the root ranges along
//!    the path (regret matching of the top nodes on the way), then walks the unit depth-first, exactly as the CPU's
//!    `fast::walk`: regret matching on entry, reaches to the children, terminal values (fold and showdown sweeps fused
//!    in), values back up, and the regret and strategy-sum updates of the traverser's decisions on the way out. Every
//!    thread owns one or two hands (`HPT`) of each player; the per-depth reach and value rows of the path live in the
//!    threads' own registers / stack (a hand's numbers never leave its thread), and only the opponent's reach row at a
//!    terminal goes into threadgroup memory, where the sweep's prefix sums run: the strength-sorted row (`S`, `n`
//!    floats), the per-card segments (`C`, `2n + 52`) and the raw row for the same-combo term (`Rj`, `n`): `4n + 52`
//!    floats, 21.4 KB at 1326 hands, under the 32 KB a threadgroup has. Nothing per node is streamed through device
//!    memory: the regrets and strategy sums are read and written once per visit, the unit root's value row is written
//!    once.
//! 2. `walk` in top mode, one threadgroup: the same walk over the top nodes, a unit root read back as a leaf value.
//!
//! The working memory beyond the game's own rows is the node table, the sweep tables (per showdown board) and one
//! value row per unit root and top node: bounded by the batch of units, not by the tree's rows.
//!
//! Same rules as the CPU walk, so the answers agree with it to f32 noise (`tests::subtree_matches_the_cpu_kernel*`):
//! a node that is not the traverser's decision and that no opponent hand reaches is worth 0 and is not walked (no
//! update below it); regret matching `max(R, 0) / sum`, uniform if none; DCFR `R = R * (R > 0 ? pos : neg) + (c - v)`,
//! `S = S * gamma + reach * s`; DCFR+ last iterate `R = max(R * pos + (c - v), 0)`. f32 (the CPU's terminal sums are
//! f64): compiled with fast math off. Kept beside `crate::gpu` (the reference); used only where measured faster.
//!
//! Unsafe gate (safety/unsafe_sites.toml): the Metal calls objc2-metal marks `unsafe` and the views of shared buffers,
//! one per block with a `SAFETY` note, as in `crate::gpu`, whose helpers (`buffer`, `zeros`, `wrap`, `slice`) this
//! module uses. The safe variant is the CPU kernel (fast.rs), which the differential tests compare with.
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompileOptions, MTLComputeCommandEncoder,
    MTLComputePipelineState, MTLCreateSystemDefaultDevice, MTLDevice, MTLLibrary, MTLSize,
};

use crate::arena::BlockRef;
use crate::gpu::{buffer, shareable, slice, terminal_coefs, wrap, zeros, Buffer, Pipeline};
use crate::tree::Node;
use crate::Game;

const SHADER: &str = r#"
#include <metal_stdlib>
using namespace metal;
// Defined by the host: DREL (most levels below a unit root + 1), AMAX (most actions of a decision), HPT (hands per
// thread), TG (threads per threadgroup, a multiple of 32), MAXH (most hands of a player), NCAP (node records a
// threadgroup caches), LI (1: DCFR+ last iterate, no sums), NB (sets of sweep rows), SWEEP (floats per set), DMAX
// (tree depth + 2).
constant uint ACTION = 0, CHANCE = 1, FOLD = 2, SHOW = 3;
constant ushort NONE = 0xFFFF;
#define NSG (TG / 32)
#define NCB ((52 + NSG - 1) / NSG + 1)

struct Params { uint trav; uint n0; uint n1; float pos; float neg; float gamma; uint top; uint pad; };

// One node of a pre-order table (the whole tree, or the top tree: top nodes and unit roots). kp: kind | player << 8 |
// unit root << 12 | children << 16; parent: index in the same table; de: depth | edge << 16 (edge: index among the
// parent's children); size: nodes in the subtree (in this table), so the next sibling of v is v + size; lc: sweep layout
// | dealt card << 24; vslot: value row (unit roots and top nodes); aux: a terminal's coefficient index, a chance node's
// weight (f32 bits).
struct GNode { uint kp; uint parent; uint roff; uint de; uint size; uint lc; uint vslot; uint aux; };

// A sweep layout's entry for an opponent hand: its place in the strength-sorted row and in the two card segments.
struct OH { ushort ps; ushort c0; ushort c1; ushort pad; };
// For a traverser hand: the sorted-row positions of the first opponent at least as strong (lo) and stronger (hi),
// the same per card segment (lt*, le*), each card segment's total slot (en*), and the identical combo's index.
struct TH { ushort lo; ushort hi; ushort lta; ushort lea; ushort ena; ushort ltb; ushort leb; ushort enb; short same; ushort pad; };

// A row of this thread's hands (HPT of them): registers.
struct Row { float x[HPT]; };

inline Row zero_row() { Row r; for (uint q = 0; q < HPT; q++) r.x[q] = 0.0f; return r; }

// One sweep layout as this thread needs it: its hands' entries and its simdgroup's card segment bounds (registers).
struct Lay { TH e[HPT]; OH w[HPT]; ushort cb[NCB]; ushort cbn[NCB]; uint ns; };

// What every level of the walk reads.
struct Ctx {
    constant Params *p;
    device const GNode *tab; threadgroup GNode *tn; bool cached; uint s0;
    device float *regrets; device float *ssum; device float *vrow;
    device const uint *hands; device const OH *oh; device const TH *th; device const uint *loff; device const ushort *seg;
    device const float4 *coefs;
    threadgroup float *W; threadgroup float *red; threadgroup float4 *cf;
    uint t, o, nt, no, toff, ooff, lid, sg, ln, par, tb;
    bool top;
    // The fold layout and the unit's showdown layout (`lh`, 0: none), loaded once per threadgroup.
    Lay l0, lhl;
    uint lh;
};

inline Lay load_lay(thread Ctx &c, uint L) {
    Lay x;
    device const OH *ohl = c.oh + c.loff[(L * 2 + c.o) * 2];
    device const TH *thl = c.th + c.loff[(L * 2 + c.t) * 2 + 1];
    device const ushort *sgl = c.seg + (L * 2 + c.o) * 54;
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        x.e[q] = h < c.nt ? thl[h] : TH{0, 0, 0, 0, 0, 0, 0, 0, -1, 0};
        x.w[q] = h < c.no ? ohl[h] : OH{NONE, NONE, NONE, 0};
    }
    #pragma unroll
    for (uint k = 0; k < NCB; k++) {
        uint y = c.sg + k * NSG;
        x.cb[k] = y <= 52 ? sgl[y] : ushort(0);
        x.cbn[k] = y < 52 ? sgl[y + 1] : ushort(0);
    }
    x.ns = sgl[53];
    return x;
}

inline GNode node_at(thread Ctx &c, uint v) { return c.cached ? c.tn[v - c.s0] : c.tab[v]; }

// Whether some opponent hand has reach (a threadgroup reduction; `red` alternates halves, so two checks in a row need
// no second barrier: the second's barrier comes after every thread's reads of the first).
inline bool any_reach(thread Ctx &c, Row ro) {
    float m = 0.0f;
    for (uint q = 0; q < HPT; q++) m = max(m, ro.x[q]);
    m = simd_max(m);
    threadgroup float *r = c.red + c.par * 32;
    if (c.ln == 0) r[c.sg] = m;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float x = 0.0f;
    for (uint i = 0; i < NSG; i++) x = max(x, r[i]);
    c.par ^= 1u;
    return x > 0.0f;
}

// Whether hand `hc` (two cards, 8 bits each) holds card `card`.
inline bool holds(uint hc, uint card) { return (hc & 255u) == card || (hc >> 8) == card; }

// A terminal's values for the traverser's hands: the opponent's reach row into threadgroup memory, prefix sums of the
// strength-sorted row and of each card's segment, then per hand W, L and matched (fast.rs's sweep, in f32). Every
// table read is issued before the first barrier.
inline Row sweep(thread Ctx &c, uint v, GNode vn, uint kind, Row ro) {
    threadgroup float *Rj = c.W + c.tb * SWEEP;
    threadgroup float *S = Rj + MAXH;
    threadgroup float *C = S + MAXH + 1;
    threadgroup float *ST = C + 2 * MAXH + 52;
    uint L = vn.lc & 0xFFFFFFu;
    // The layout from registers (the fold layout, the unit's showdown layout), else from memory.
    Lay ly;
    if (L == 0) ly = c.l0;
    else if (L == c.lh) ly = c.lhl;
    else ly = load_lay(c, L);
    float4 cf = c.cached ? c.cf[v - c.s0] : c.coefs[vn.aux * 2 + c.t];
    uint ns = ly.ns;
#if NB == 1
    threadgroup_barrier(mem_flags::mem_threadgroup);
#endif
    for (uint q = 0; q < HPT; q++) {
        uint j = c.lid + q * TG;
        if (j < c.no) {
            float x = ro.x[q];
            Rj[j] = x;
            OH w = ly.w[q];
            if (w.ps != NONE) S[w.ps] = x;
            if (w.c0 != NONE) { C[w.c0] = x; C[w.c1] = x; }
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    // Sorted row: one chunk per simdgroup, exclusive prefix within the chunk, the chunk's total in ST; card segments:
    // one per simdgroup at a time, exclusive prefix within the segment, its total in the slot after it.
    uint chunk = (ns + NSG - 1) / NSG;
    {
        uint a0 = c.sg * chunk, a1 = min(ns, a0 + chunk);
        float carry = 0.0f;
        for (uint b = a0; b < a1; b += 32) {
            uint i = b + c.ln;
            float x = i < a1 ? S[i] : 0.0f;
            float ex = simd_prefix_exclusive_sum(x);
            if (i < a1) S[i] = carry + ex;
            carry += simd_sum(x);
        }
        if (c.ln == 0) ST[c.sg] = carry;
    }
    #pragma unroll
    for (uint k = 0; k < NCB; k++) {
        if (c.sg + k * NSG >= 52) break;
        uint c0 = ly.cb[k], c1 = ly.cbn[k] - 1u;
        float carry = 0.0f;
        for (uint b = c0; b < c1; b += 32) {
            uint i = b + c.ln;
            float y = i < c1 ? C[i] : 0.0f;
            float ex = simd_prefix_exclusive_sum(y);
            if (i < c1) C[i] = carry + ex;
            carry += simd_sum(y);
        }
        if (c.ln == 0) C[c1] = carry;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    // The chunks' offsets: every simdgroup scans the NSG chunk totals itself (no barrier).
    float stv = c.ln < NSG ? ST[c.ln] : 0.0f;
    float pre = simd_prefix_exclusive_sum(stv);
    float total = simd_sum(stv);
    Row out;
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        TH x = ly.e[q];
        bool ok = h < c.nt && total != 0.0f && (kind == FOLD || x.lo != NONE);
        uint klo = ok && kind == SHOW && x.lo < ns ? x.lo / chunk : 0u;
        uint khi = ok && kind == SHOW && x.hi < ns ? x.hi / chunk : 0u;
        float plo = simd_shuffle(pre, ushort(klo));
        float phi = simd_shuffle(pre, ushort(khi));
        float v = 0.0f;
        if (ok) {
            float back = x.same >= 0 ? Rj[x.same] : 0.0f;
            if (kind == FOLD) {
                v = cf.x * (total - C[x.ena] - C[x.enb] + back);
            } else {
                float wlo = x.lo == ns ? total : S[x.lo] + plo;
                float whi = x.hi == ns ? total : S[x.hi] + phi;
                float wv = wlo - C[x.lta] - C[x.ltb];
                float upto = whi - C[x.lea] - C[x.leb] + back;
                float matched = total - C[x.ena] - C[x.enb] + back;
                v = cf.y * wv + cf.z * (matched - upto) + cf.w * matched;
            }
        }
        out.x[q] = v;
    }
#if NB == 2
    c.tb ^= 1u;
#endif
    return out;
}

// Regret-matching denominators of the decision at `roff` (`na` actions, `np` hands) for this thread's hands.
inline Row denominators(thread Ctx &c, uint roff, uint na, uint np) {
    device const float *r = c.regrets + roff;
    Row den;
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        float s = 0.0f;
        if (h < np) {
            for (uint i = 0; i < na; i++) { float y = r[i * np + h]; s += y > 0.0f ? y : 0.0f; }
        }
        den.x[q] = s;
    }
    return den;
}

// The strategy of action `a` for this thread's hands, from its regrets and the denominators.
inline Row strategy(thread Ctx &c, uint roff, uint na, uint np, uint a, Row den) {
    device const float *r = c.regrets + roff + a * np;
    Row s;
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        float y = h < np ? r[h] : 0.0f;
        y = y > 0.0f ? y : 0.0f;
        s.x[q] = h < np ? (den.x[q] > 0.0f ? y / den.x[q] : 1.0f / float(na)) : 0.0f;
    }
    return s;
}

// The walk below a node, D levels under the unit root: the node's values for the traverser's hands (the CPU's
// `fast::walk`), updating the traverser's decisions on the way out. One function per level, so every level's reaches
// and children's values are registers.
template <uint D> Row visit(thread Ctx &c, uint v, Row ro, Row rt);

template <> Row visit<DREL>(thread Ctx &c, uint v, Row ro, Row rt) { return zero_row(); }

template <uint D> Row visit(thread Ctx &c, uint v, Row ro, Row rt) {
    GNode vn = node_at(c, v);
    uint kind = vn.kp & 15u;
    bool travdec = kind == ACTION && ((vn.kp >> 8) & 15u) == c.t;
    // A node that is not the traverser's decision and that no opponent hand reaches is worth 0 (a terminal needs no
    // check: no opponent reach gives a total of 0 and the CPU's zeros).
    if (!travdec && kind < FOLD && !any_reach(c, ro)) return zero_row();
    if (c.top && v != c.s0 && (vn.kp & 0x1000u)) {
        // A unit root in the top walk: its value row, prefetched into the sweep rows (`walk`) when it fits.
        uint li = vn.aux;
        Row r;
        for (uint q = 0; q < HPT; q++) {
            uint h = c.lid + q * TG;
            r.x[q] = h >= c.nt ? 0.0f : li < (NB * SWEEP) / MAXH ? c.W[li * MAXH + h] : c.vrow[vn.vslot * MAXH + h];
        }
        return r;
    }
    if (kind >= FOLD) return sweep(c, v, vn, kind, ro);
    // A decision or a chance node: one loop over the children with one call of the next level (one call site per
    // level, so inlining stays linear in the depth).
    uint na = vn.kp >> 16;
    uint ch = v + 1;
    bool chance = kind == CHANCE;
    uint np = travdec ? c.nt : c.no;
    Row den = chance ? zero_row() : denominators(c, vn.roff, na, np);
    Row acc = zero_row();
    float buf[AMAX][HPT];
    for (uint k = 0; k < AMAX; k++) for (uint q = 0; q < HPT; q++) buf[k][q] = 0.0f;
    for (uint a = 0; a < na; a++) {
        GNode cn = node_at(c, ch);
        uint card = cn.lc >> 24;
        Row ro2 = ro, rt2 = rt;
        if (chance) {
            for (uint q = 0; q < HPT; q++) {
                uint h = c.lid + q * TG;
                uint ht = h < c.nt ? c.hands[c.toff + h] : 0xFFFFu, ho = h < c.no ? c.hands[c.ooff + h] : 0xFFFFu;
                if (holds(ht, card)) rt2.x[q] = 0.0f;
                if (holds(ho, card)) ro2.x[q] = 0.0f;
            }
        } else {
            Row s = strategy(c, vn.roff, na, np, a, den);
            for (uint q = 0; q < HPT; q++) {
                if (travdec) rt2.x[q] = rt.x[q] * s.x[q];
                else ro2.x[q] = ro.x[q] * s.x[q];
            }
        }
        Row cv = visit<D + 1>(c, ch, ro2, rt2);
        if (travdec) {
            #pragma unroll
            for (uint k = 0; k < AMAX; k++) {
                if (k == a) for (uint q = 0; q < HPT; q++) buf[k][q] = cv.x[q];
            }
        } else {
            for (uint q = 0; q < HPT; q++) {
                float x = cv.x[q];
                if (chance) {
                    // The CPU zeroes the rows of our hands that hold the card dealt, then sums.
                    uint h = c.lid + q * TG;
                    uint ht = h < c.nt ? c.hands[c.toff + h] : 0xFFFFu;
                    if (holds(ht, card)) x = 0.0f;
                }
                acc.x[q] = a == 0 ? x : acc.x[q] + x;
            }
        }
        ch += cn.size;
    }
    if (chance) {
        float wgt = as_type<float>(vn.aux);
        for (uint q = 0; q < HPT; q++) acc.x[q] *= wgt;
        return acc;
    }
    if (!travdec) return acc;
    // The traverser's decision: the node's value from the children's values, then the update.
    device float *r = c.regrets + vn.roff;
    device float *ss = c.ssum + vn.roff;
    Row val;
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        if (h >= np) { val.x[q] = 0.0f; continue; }
        float x[AMAX], s[AMAX];
        float vv = 0.0f;
        #pragma unroll
        for (uint k = 0; k < AMAX; k++) {
            if (k < na) {
                x[k] = r[k * np + h];
                float xp = x[k] > 0.0f ? x[k] : 0.0f;
                s[k] = den.x[q] > 0.0f ? xp / den.x[q] : 1.0f / float(na);
                vv = k == 0 ? buf[k][q] * s[k] : vv + buf[k][q] * s[k];
            }
        }
        #pragma unroll
        for (uint k = 0; k < AMAX; k++) {
            if (k < na) {
                uint e = k * np + h;
#if LI
                r[e] = max(x[k] * (x[k] > 0.0f ? c.p->pos : c.p->neg) + (buf[k][q] - vv), 0.0f);
#else
                r[e] = x[k] * (x[k] > 0.0f ? c.p->pos : c.p->neg) + (buf[k][q] - vv);
                ss[e] = ss[e] * c.p->gamma + s[k] * rt.x[q];
#endif
            }
        }
        val.x[q] = vv;
    }
    return val;
}

kernel void walk(constant Params &p [[buffer(0)]], device const GNode *nodes [[buffer(1)]], device const GNode *topt [[buffer(2)]],
                 device float *regrets [[buffer(3)]], device float *ssum [[buffer(4)]], device float *vrow [[buffer(5)]],
                 device const uint *hands [[buffer(6)]], device const float *weights [[buffer(7)]],
                 device const OH *oh [[buffer(8)]], device const TH *th [[buffer(9)]], device const uint *loff [[buffer(10)]],
                 device const ushort *seg [[buffer(11)]], device const uint *units [[buffer(12)]], device const float4 *coefs [[buffer(13)]],
                 device const uint *ulay [[buffer(14)]],
                 uint tg [[threadgroup_position_in_grid]], uint lid [[thread_position_in_threadgroup]],
                 uint sg [[simdgroup_index_in_threadgroup]], uint ln [[thread_index_in_simdgroup]]) {
    // The sweep's rows (NB = 2: two sets, used by alternate terminals, so a terminal needs no barrier before it
    // writes: the next terminal's barriers come after every thread's reads of this one), the reductions, the node
    // records of this threadgroup's range.
    threadgroup float W[NB * SWEEP];
    threadgroup float red[64];
    threadgroup GNode TN[NCAP];
    threadgroup float4 CF[NCAP];
    Ctx c;
    c.p = &p;
    c.t = p.trav; c.o = 1 - p.trav;
    c.nt = c.t == 0 ? p.n0 : p.n1; c.no = c.t == 0 ? p.n1 : p.n0;
    c.toff = c.t == 0 ? 0 : p.n0; c.ooff = c.o == 0 ? 0 : p.n0;
    c.lid = lid; c.sg = sg; c.ln = ln; c.par = 0; c.tb = 0;
    c.top = p.top != 0;
    c.regrets = regrets; c.ssum = ssum; c.vrow = vrow; c.hands = hands; c.oh = oh; c.th = th; c.loff = loff; c.seg = seg;
    c.coefs = coefs; c.W = W; c.red = red; c.tn = TN; c.cf = CF;
    // This threadgroup's range of a table: a unit [u, u + size) of the whole tree, or the top tree.
    c.tab = c.top ? topt : nodes;
    c.s0 = c.top ? 0 : units[tg % NUNITS];
    GNode un = c.tab[c.s0];
    uint du = un.de & 0xFFFFu;
    c.cached = un.size <= NCAP;
    #define TN_OR_TAB(I) (c.cached ? TN[I] : c.tab[c.s0 + (I)])
    if (c.cached) {
        for (uint i = lid; i < un.size; i += TG) {
            GNode x = c.tab[c.s0 + i];
            TN[i] = x;
            if ((x.kp & 15u) >= FOLD) CF[i] = coefs[x.aux * 2 + c.t];
        }
    }
    c.lh = c.top ? 0 : ulay[tg % NUNITS];
    c.l0 = load_lay(c, 0);
    c.lhl = c.lh != 0 ? load_lay(c, c.lh) : c.l0;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (c.top) {
        // The top walk reads every unit root's value row once: all of them into the sweep rows now (the top tree has
        // no terminals to sweep), one parallel read instead of one wait per unit root on the walk. After the barrier
        // that publishes TN; each thread reads back only its own hands' entries, so W needs no barrier of its own.
        for (uint i = 0; i < un.size; i++) {
            GNode x = TN_OR_TAB(i);
            if ((x.kp & 0x1000u) && x.aux < (NB * SWEEP) / MAXH) {
                for (uint q = 0; q < HPT; q++) {
                    uint h = lid + q * TG;
                    if (h < c.nt) W[x.aux * MAXH + h] = vrow[x.vslot * MAXH + h];
                }
            }
        }
    }
    // The root's reaches: the ranges.
    Row ro, rt;
    for (uint q = 0; q < HPT; q++) {
        uint h = lid + q * TG;
        rt.x[q] = h < c.nt ? weights[c.toff + h] : 0.0f;
        ro.x[q] = h < c.no ? weights[c.ooff + h] : 0.0f;
    }
    // A unit: the reaches along the path from the root (the CPU's rule: a node above that is not the traverser's
    // decision and that no opponent hand reaches stops the walk, and the unit is worth 0).
    bool cut = false;
    if (!c.top && du > 0) {
        uint path[DMAX];
        uint x = c.s0;
        for (uint i = du; i > 0; i--) { path[i] = x; x = nodes[x].parent; }
        path[0] = 0;
        for (uint i = 0; i < du; i++) {
            GNode an = nodes[path[i]];
            uint ak = an.kp & 15u;
            bool atrav = ak == ACTION && ((an.kp >> 8) & 15u) == c.t;
            if (!atrav && !any_reach(c, ro)) { cut = true; break; }
            GNode cn = nodes[path[i + 1]];
            uint e = cn.de >> 16;
            if (ak == ACTION) {
                uint na = an.kp >> 16, np = atrav ? c.nt : c.no;
                Row s = strategy(c, an.roff, na, np, e, denominators(c, an.roff, na, np));
                for (uint q = 0; q < HPT; q++) { if (atrav) rt.x[q] *= s.x[q]; else ro.x[q] *= s.x[q]; }
            } else {
                uint card = cn.lc >> 24;
                for (uint q = 0; q < HPT; q++) {
                    uint h = lid + q * TG;
                    uint ht = h < c.nt ? hands[c.toff + h] : 0xFFFFu, ho = h < c.no ? hands[c.ooff + h] : 0xFFFFu;
                    if (holds(ht, card)) rt.x[q] = 0.0f;
                    if (holds(ho, card)) ro.x[q] = 0.0f;
                }
            }
        }
    }
    Row val = cut ? zero_row() : visit<0>(c, c.s0, ro, rt);
    for (uint q = 0; q < HPT; q++) {
        uint h = lid + q * TG;
        if (h < c.nt) vrow[un.vslot * MAXH + h] = val.x[q];
    }
}
"#;

/// One node of a pre-order table (`GNode` in the shader).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GNode {
    kp: u32,
    parent: u32,
    roff: u32,
    de: u32,
    size: u32,
    lc: u32,
    vslot: u32,
    aux: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Oh {
    ps: u16,
    c0: u16,
    c1: u16,
    pad: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Th {
    lo: u16,
    hi: u16,
    lta: u16,
    lea: u16,
    ena: u16,
    ltb: u16,
    leb: u16,
    enb: u16,
    same: i16,
    pad: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    trav: u32,
    n0: u32,
    n1: u32,
    pos: f32,
    neg: f32,
    gamma: f32,
    top: u32,
    pad: u32,
}

const NONE: u16 = 0xFFFF;
const ACTION: u32 = 0;
const CHANCE: u32 = 1;
const FOLD: u32 = 2;
const SHOW: u32 = 3;
/// Threadgroup memory of one threadgroup (Apple GPUs: 32 KB).
const TG_MEMORY: usize = 32 << 10;

/// The subtree-major solver (see the module comment). Same interface as `crate::gpu::GpuSolver`.
pub struct SubtreeSolver {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    walk: Pipeline,
    tg: usize,
    n: [u32; 2],
    li: bool,
    cut: Cut,
    /// The whole tree is one unit (no top dispatch).
    single: bool,
    iteration: u32,
    nodes: Buffer,
    topt: Buffer,
    regrets: Buffer,
    ssum: Buffer,
    vrow: Buffer,
    hands: Buffer,
    weights: Buffer,
    oh: Buffer,
    th: Buffer,
    loff: Buffer,
    seg: Buffer,
    unit_list: Buffer,
    coefs: Buffer,
    ulay: Buffer,
    /// The regret / sum buffers wrap the game's arenas (`None`: copies).
    shared: Option<[BlockRef<f32>; 2]>,
    shared_li: Option<BlockRef<f32>>,
    entries: usize,
    /// Each decision's row offset, in pre-order (the write-back's order).
    act_roff: Vec<u32>,
    /// The cut, for the GPU split (`crate::gpu_split`): the unit roots (pre-order node indices, the dispatch's order),
    /// their sweep layouts and terminal counts, each node's subtree size and whether it is a top node or a unit root.
    unit_roots: Vec<u32>,
    unit_lay: Vec<u32>,
    unit_terms: Vec<usize>,
    node_size: Vec<u32>,
    node_top: Vec<bool>,
    node_vslot: Vec<u32>,
    maxh: usize,
    _dev: Retained<ProtocolObject<dyn MTLDevice>>,
}

/// How the tree was cut into units (for reports and tests).
#[derive(Clone, Debug, Default)]
pub struct Cut {
    /// Nodes of the tree, units, top nodes.
    pub nodes: usize,
    pub units: usize,
    pub top: usize,
    /// Terminals of the largest unit, and of the tree.
    pub largest: usize,
    pub terminals: usize,
    /// Node records a threadgroup caches in its threadgroup memory.
    pub cache: usize,
}

/// Unit roots (largest first) and, per node, whether it is a top node.
type Units = (Vec<u32>, Vec<bool>);

/// The cut: units (subtree roots, largest first) and the top nodes. Splits the unit with the most terminals at its root
/// until there are `target` units (or the largest has under half a share of the terminals), then any unit with more
/// nodes than `cap` (its records must fit in threadgroup memory).
fn cut(kids: &[Vec<u32>], terms: &[usize], size: &[u32], target: usize, cap: usize) -> Units {
    let nn = kids.len();
    let mut units: Vec<u32> = vec![0];
    let mut top = vec![false; nn];
    let split = |units: &mut Vec<u32>, top: &mut Vec<bool>, i: usize| {
        let u = units.swap_remove(i);
        top[u as usize] = true;
        units.extend(&kids[u as usize]);
    };
    while units.len() < target {
        let Some((i, &u)) = units.iter().enumerate().filter(|&(_, &u)| !kids[u as usize].is_empty()).max_by_key(|&(_, &u)| terms[u as usize]) else { break };
        if terms[u as usize] * 2 * target < terms[0] {
            break;
        }
        split(&mut units, &mut top, i);
    }
    while let Some(i) = units.iter().position(|&u| size[u as usize] as usize > cap && !kids[u as usize].is_empty()) {
        split(&mut units, &mut top, i);
    }
    units.sort_by_key(|&u| std::cmp::Reverse(terms[u as usize]));
    (units, top)
}

/// The cut with the least estimated time per pass: the units run side by side, so the largest unit's terminals, then
/// the top walk, one threadgroup visiting every top node and unit root (half a terminal each; measured on the river
/// spots, results/gpu_subtree_2026-12-18). Targets 1 to 256 units.
fn best_cut(kids: &[Vec<u32>], terms: &[usize], size: &[u32], cap: usize) -> Units {
    let mut best: Option<(f64, Units)> = None;
    let mut last = 0;
    for target in 1..=256usize {
        let c = cut(kids, terms, size, target, cap);
        if c.0.len() == last {
            continue;
        }
        last = c.0.len();
        let largest = c.0.iter().map(|&u| terms[u as usize]).max().unwrap_or(0) as f64;
        let top = c.1.iter().filter(|&&x| x).count() as f64;
        let cost = largest + 0.5 * (top + c.0.len() as f64);
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, c));
        }
    }
    best.map(|b| b.1).unwrap_or_else(|| cut(kids, terms, size, 1, cap))
}

impl SubtreeSolver {
    pub fn available() -> bool {
        MTLCreateSystemDefaultDevice().is_some()
    }

    /// Flatten `game` onto the GPU (chip EV or a utility table, no bunching, no locks, f32 storage with or without
    /// strategy sums), starting from its current regrets, sums and iteration count.
    pub fn new(game: &mut Game) -> Result<SubtreeSolver, String> {
        Self::build(game, true, None)
    }

    /// `new` with copies of the rows instead of the game's own arenas (`share` false, tests), and an explicit unit
    /// target (default: the cut that minimises the estimated time per pass, `best_cut`).
    pub fn with_options(game: &mut Game, share: bool, units: Option<usize>) -> Result<SubtreeSolver, String> {
        Self::build(game, share, units)
    }

    fn build(game: &mut Game, share: bool, unit_target: Option<usize>) -> Result<SubtreeSolver, String> {
        // f32 rows only. This also keeps out the compact storage's shared river subtrees (`crate::rivers`, lever 2 of
        // `THETA_COMPACT_LEVERS`), which exist only in compact builds: the unit cut needs every river node of its own.
        if game.is_compressed() || game.is_compact() {
            return Err("the subtree kernel has f32 storage only".into());
        }
        if game.bunching().is_some() {
            return Err("the subtree kernel has no bunching yet".into());
        }
        if !game.strategy_locks().is_empty() || game.trust().is_some() {
            return Err("the subtree kernel: no locks".into());
        }
        let li = crate::gpu::last_iterate_mode(game)?;
        game.expand_isomorphic();
        game.unpark_last_iterate();
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let n = [game.t.hands[0].len() as u32, game.t.hands[1].len() as u32];
        let maxh = n[0].max(n[1]) as usize;
        if maxh > 1326 || maxh == 0 {
            return Err(format!("{maxh} hands: 1 to 1326"));
        }
        // Pre-order flattening: node, parent, edge, card dealt, depth.
        type Flat<'a> = (&'a Node, u32, u32, u32, u32);
        let mut order: Vec<Flat> = vec![];
        let mut stack: Vec<Flat> = vec![(&game.root, u32::MAX, 0, 255, 0)];
        while let Some(x) = stack.pop() {
            let v = order.len() as u32;
            order.push(x);
            let (node, .., d) = x;
            match node {
                Node::Action(a) => {
                    for (i, c) in a.children.iter().enumerate().rev() {
                        stack.push((c, v, i as u32, 255, d + 1));
                    }
                }
                Node::Chance(ch) => {
                    for (i, (c, &card)) in ch.children().iter().zip(ch.cards.iter()).enumerate().rev() {
                        stack.push((c, v, i as u32, card as u32, d + 1));
                    }
                }
                _ => {}
            }
        }
        let nn = order.len();
        let mut kids_of: Vec<Vec<u32>> = vec![vec![]; nn];
        for (v, x) in order.iter().enumerate().skip(1) {
            kids_of[x.1 as usize].push(v as u32);
        }
        let mut terms = vec![0usize; nn];
        let mut size = vec![1u32; nn];
        for v in (0..nn).rev() {
            if kids_of[v].is_empty() {
                terms[v] = 1;
            } else {
                terms[v] = kids_of[v].iter().map(|&c| terms[c as usize]).sum();
                size[v] = 1 + kids_of[v].iter().map(|&c| size[c as usize]).sum::<u32>();
            }
        }
        let depth = order.iter().map(|x| x.4).max().unwrap_or(0) as usize;
        let amax = order
            .iter()
            .map(|x| match x.0 {
                Node::Action(a) => a.children.len(),
                _ => 1,
            })
            .max()
            .unwrap_or(1);
        if amax > 4095 || nn > (1 << 30) {
            return Err("the tree is too big for the subtree kernel".into());
        }
        // Threadgroup memory: the sweep rows, the reductions, then node records.
        // One set of sweep rows: Rj (maxh), S (maxh + 1), C (2 maxh + 52), ST (32); two sets when 128+ node records
        // still fit beside them.
        let sweep = 4 * maxh + 53 + 32;
        let fixed = 64 * 4 + 512;
        let nb = if TG_MEMORY >= 2 * sweep * 4 + fixed + 128 * (std::mem::size_of::<GNode>() + 16) { 2 } else { 1 };
        // Each cached node: its record and a terminal's coefficients.
        let ncap = (TG_MEMORY - nb * sweep * 4 - fixed) / (std::mem::size_of::<GNode>() + 16);
        let (units, top) = match unit_target {
            Some(t) => cut(&kids_of, &terms, &size, t, ncap),
            None => best_cut(&kids_of, &terms, &size, ncap),
        };
        let single = units == [0];
        // Levels the kernel's walk can go below its start: the deepest node under a unit root, or in the top tree.
        let mut below = vec![0u32; nn];
        for v in (1..nn).rev() {
            let p = order[v].1 as usize;
            below[p] = below[p].max(below[v] + 1);
        }
        let top_depth = (0..nn).filter(|&v| top[v]).map(|v| order[v].4 + 1).max().unwrap_or(0);
        let drel = units.iter().map(|&u| below[u as usize]).max().unwrap_or(0).max(top_depth) as usize + 1;
        let mut is_unit = vec![false; nn];
        for &u in &units {
            is_unit[u as usize] = true;
        }
        let mut vslot = vec![0u32; nn];
        let mut slots = 0u32;
        for v in 0..nn {
            if is_unit[v] || top[v] {
                vslot[v] = slots;
                slots += 1;
            }
        }
        let cut_info = Cut {
            nodes: nn,
            units: units.len(),
            top: top.iter().filter(|&&x| x).count(),
            largest: units.iter().map(|&u| terms[u as usize]).max().unwrap_or(0),
            terminals: terms[0],
            cache: ncap,
        };
        // Rows: shared arenas or copies (pre-order).
        let order4: Vec<(&Node, u32, u32, u32)> = order.iter().map(|x| (x.0, x.1, x.2, x.3)).collect();
        let shared = if share && !li { shareable(&order4) } else { None };
        let shared_li = if share && li { crate::gpu::shareable_li(&order4).0 } else { None };
        let mut entries = 0usize;
        let mut act_roff = vec![];
        let mut gn = vec![GNode::default(); nn];
        let mut coefs: Vec<[f32; 4]> = vec![];
        // Sweep layouts: 0 = folds (every hand), then one per showdown table.
        let mut tables: Vec<&crate::tree::Showdown> = vec![];
        let mut keys: Vec<u64> = vec![];
        for (v, &(node, par, e, c, d)) in order.iter().enumerate() {
            let g = &mut gn[v];
            g.parent = par;
            g.de = d | e << 16;
            g.size = size[v];
            g.lc = c << 24;
            g.vslot = vslot[v];
            let nk = kids_of[v].len() as u32;
            match node {
                Node::Action(a) => {
                    if a.strategy_lock().is_some() || a.locked || a.frozen().is_some() {
                        return Err("the subtree kernel: no locks".into());
                    }
                    if a.packed.is_some() {
                        return Err("the subtree kernel has f32 rows only".into());
                    }
                    if a.player > 1 {
                        return Err("the subtree kernel: two players".into());
                    }
                    g.kp = ACTION | (a.player as u32) << 8 | nk << 16;
                    let row = if li && a.regrets.is_empty() { &a.strat_sum } else { &a.regrets };
                    let off = match (&shared, &shared_li) {
                        (Some(_), _) | (None, Some(_)) => row.placement().map_or(0, |(_, o)| o),
                        _ => entries,
                    };
                    entries += row.len();
                    g.roff = u32::try_from(off).map_err(|_| "the tree is too big for the GPU (2^32 entries)".to_string())?;
                    act_roff.push(g.roff);
                }
                Node::Chance(ch) => {
                    g.kp = CHANCE | nk << 16;
                    g.aux = (ch.weight as f32).to_bits();
                }
                Node::Fold { .. } | Node::Showdown { .. } => {
                    g.aux = (coefs.len() / 2) as u32;
                    coefs.extend(terminal_coefs(game, node));
                    if let Node::Showdown { table, .. } = node {
                        g.kp = SHOW;
                        let key = std::sync::Arc::as_ptr(table) as u64;
                        let l = 1 + match keys.iter().position(|&k| k == key) {
                            Some(b) => b,
                            None => {
                                keys.push(key);
                                tables.push(table);
                                keys.len() - 1
                            }
                        } as u32;
                        if l >= 1 << 24 {
                            return Err("too many showdown boards for the subtree kernel".into());
                        }
                        g.lc |= l;
                    } else {
                        g.kp = FOLD;
                    }
                }
            }
            if is_unit[v] {
                g.kp |= 0x1000;
            }
        }
        match (&shared, &shared_li) {
            (Some([r, _]), _) => entries = r.len(),
            (None, Some(r)) => entries = r.len(),
            _ => {}
        }
        // The top tree: the top nodes and the unit roots, pre-order, with its own parents and sizes.
        let mut topt: Vec<GNode> = vec![];
        if !single {
            let mut local = vec![u32::MAX; nn];
            let mut leaves = 0u32;
            let mut st = vec![0u32];
            while let Some(v) = st.pop() {
                let v = v as usize;
                local[v] = topt.len() as u32;
                let mut g = gn[v];
                g.parent = if v == 0 { u32::MAX } else { local[order[v].1 as usize] };
                if is_unit[v] {
                    // A leaf of the top walk (never expanded there): `aux` is its ordinal, its value row's place in the
                    // top walk's prefetch.
                    g.aux = leaves;
                    leaves += 1;
                }
                topt.push(g);
                if top[v] {
                    st.extend(kids_of[v].iter().rev().copied());
                }
            }
            for i in (0..topt.len()).rev() {
                topt[i].size = 1;
            }
            for i in (1..topt.len()).rev() {
                let p = topt[i].parent as usize;
                topt[p].size += topt[i].size;
            }
        }
        // Sweep tables.
        let hands_of = |q: usize| &game.t.hands[q];
        let nl = 1 + tables.len();
        if nl * 2 * 54 > u32::MAX as usize {
            return Err("too many showdown boards for the subtree kernel".into());
        }
        let mut oh: Vec<Oh> = vec![];
        let mut th: Vec<Th> = vec![];
        let mut loff = vec![0u32; nl * 2 * 2];
        let mut seg = vec![0u16; nl * 2 * 54];
        // A layout's valid hands of player q (strength, index), weakest first (folds: every hand, strength 0).
        let valid_of = |l: usize, q: usize| -> Vec<(u32, usize)> {
            if l == 0 {
                (0..n[q] as usize).map(|j| (0, j)).collect()
            } else {
                let it = &tables[l - 1].items[q];
                it[1..it.len() - 1].iter().map(|x| (x.strength, x.index as usize)).collect()
            }
        };
        for l in 0..nl {
            for q in 0..2 {
                // q as the opponent: its place in the sorted row and the card segments.
                let valid = valid_of(l, q);
                let mut e = vec![Oh { ps: NONE, c0: NONE, c1: NONE, pad: 0 }; n[q] as usize];
                for (i, &(_, j)) in valid.iter().enumerate() {
                    e[j].ps = i as u16;
                }
                let mut s = vec![0u16; 54];
                let mut at = 0usize;
                let mut held: Vec<Vec<usize>> = vec![vec![]; 52];
                for &(_, j) in &valid {
                    let (a, b) = hands_of(q)[j];
                    held[a as usize].push(j);
                    held[b as usize].push(j);
                }
                for c in 0..52 {
                    s[c] = at as u16;
                    for (k, &j) in held[c].iter().enumerate() {
                        if hands_of(q)[j].0 as usize == c {
                            e[j].c0 = (at + k) as u16;
                        } else {
                            e[j].c1 = (at + k) as u16;
                        }
                    }
                    at += held[c].len() + 1;
                }
                s[52] = at as u16;
                s[53] = valid.len() as u16;
                seg[(l * 2 + q) * 54..(l * 2 + q + 1) * 54].copy_from_slice(&s);
                loff[(l * 2 + q) * 2] = oh.len() as u32;
                oh.extend(e);
                // q as the traverser against o = 1 - q: its positions in o's sorted row and card segments.
                let o = 1 - q;
                let ovalid = valid_of(l, o);
                let mut ocard: Vec<Vec<u32>> = vec![vec![]; 52];
                for &(st, j) in &ovalid {
                    let (a, b) = hands_of(o)[j];
                    ocard[a as usize].push(st);
                    ocard[b as usize].push(st);
                }
                let mut oseg = vec![0usize; 53];
                let mut at = 0usize;
                for c in 0..52 {
                    oseg[c] = at;
                    at += ocard[c].len() + 1;
                }
                oseg[52] = at;
                let ostr: Vec<u32> = ovalid.iter().map(|x| x.0).collect();
                let mut mystr: Vec<Option<u32>> = vec![if l == 0 { Some(0) } else { None }; n[q] as usize];
                if l > 0 {
                    for &(st, h) in &valid {
                        mystr[h] = Some(st);
                    }
                }
                let mut t = vec![Th { lo: NONE, ..Default::default() }; n[q] as usize];
                for (h, x) in t.iter_mut().enumerate() {
                    let (a, b) = (hands_of(q)[h].0 as usize, hands_of(q)[h].1 as usize);
                    x.same = game.t.same[q][h] as i16;
                    x.ena = (oseg[a + 1] - 1) as u16;
                    x.enb = (oseg[b + 1] - 1) as u16;
                    if l == 0 {
                        x.lo = 0;
                        continue;
                    }
                    let Some(sh) = mystr[h] else { continue };
                    let lt = |v: &[u32]| v.partition_point(|&y| y < sh);
                    let le = |v: &[u32]| v.partition_point(|&y| y <= sh);
                    x.lo = lt(&ostr) as u16;
                    x.hi = le(&ostr) as u16;
                    x.lta = (oseg[a] + lt(&ocard[a])) as u16;
                    x.lea = (oseg[a] + le(&ocard[a])) as u16;
                    x.ltb = (oseg[b] + lt(&ocard[b])) as u16;
                    x.leb = (oseg[b] + le(&ocard[b])) as u16;
                }
                loff[(l * 2 + q) * 2 + 1] = th.len() as u32;
                th.extend(t);
            }
        }
        // Each unit's showdown layout when all its showdowns share one (a river subtree: one board), else 0.
        let ulay: Vec<u32> = units
            .iter()
            .map(|&u| {
                let (u, e) = (u as usize, u as usize + size[u as usize] as usize);
                let mut l = None;
                for g in &gn[u..e] {
                    if g.kp & 15 == SHOW {
                        let x = g.lc & 0xFF_FFFF;
                        match l {
                            None => l = Some(x),
                            Some(y) if y != x => return 0,
                            _ => {}
                        }
                    }
                }
                l.unwrap_or(0)
            })
            .collect();
        let hands: Vec<u32> = (0..2).flat_map(|p| game.t.hands[p].iter().map(|&(a, b)| a as u32 | (b as u32) << 8)).collect();
        let weights: Vec<f32> = (0..2).flat_map(|p| game.t.weights[p].iter().copied()).collect();
        // Threads: one hand per thread up to the pipeline's limit, else more.
        let compile = |tg: usize, hpt: usize| -> Result<Pipeline, String> {
            let src = format!(
                "#define DMAX {}\n#define DREL {}\n#define AMAX {}\n#define HPT {}\n#define TG {}\n#define MAXH {}\n#define NCAP {}\n#define LI {}\n#define NB {}\n#define SWEEP {}\n{}",
                depth + 2,
                drel,
                amax,
                hpt,
                tg,
                maxh,
                ncap,
                li as u32,
                nb,
                sweep,
                format!("#define NUNITS {}\n", units.len())
                    + SHADER
            );
            let opts = MTLCompileOptions::new();
            #[allow(deprecated)]
            opts.setFastMathEnabled(false);
            let lib = dev
                .newLibraryWithSource_options_error(&NSString::from_str(&src), Some(&opts))
                .map_err(|e| format!("Metal shader (subtree): {}", e.localizedDescription()))?;
            let f = lib.newFunctionWithName(&NSString::from_str("walk")).ok_or("no kernel walk")?;
            dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline walk: {}", e.localizedDescription()))
        };
        // One hand per thread, or the fewest per thread a 1024-thread group allows (1081 hands: 544 threads x 2).
        let hpt = maxh.div_ceil(1024);
        let mut tg = maxh.div_ceil(hpt).div_ceil(32) * 32;
        let mut walk = compile(tg, hpt)?;
        if walk.maxTotalThreadsPerThreadgroup() < tg {
            tg = (walk.maxTotalThreadsPerThreadgroup() / 32 * 32).max(32);
            let hpt = maxh.div_ceil(tg);
            if hpt > 4 {
                return Err(format!("Metal: {tg} threads per threadgroup is too few for {maxh} hands"));
            }
            walk = compile(tg, hpt)?;
            if walk.maxTotalThreadsPerThreadgroup() < tg {
                return Err("Metal: the subtree kernel's threadgroup does not fit".into());
            }
        }
        let regrets = match (&shared, &shared_li) {
            (Some([r, _]), _) => wrap(&dev, r).ok_or("Metal: no-copy buffer failed")?,
            (None, Some(r)) => wrap(&dev, r).ok_or("Metal: no-copy buffer failed")?,
            _ => zeros(&dev, entries * 4)?,
        };
        let mut s = SubtreeSolver {
            queue: dev.newCommandQueue().ok_or("no Metal command queue")?,
            walk,
            tg,
            n,
            li,
            cut: cut_info,
            single,
            iteration: game.iteration,
            nodes: buffer(&dev, &gn)?,
            topt: buffer(&dev, &topt)?,
            regrets,
            ssum: match &shared {
                Some([_, s]) => wrap(&dev, s).ok_or("Metal: no-copy buffer failed")?,
                None => zeros(&dev, if li { 0 } else { entries * 4 })?,
            },
            vrow: zeros(&dev, slots as usize * maxh * 4)?,
            hands: buffer(&dev, &hands)?,
            weights: buffer(&dev, &weights)?,
            oh: buffer(&dev, &oh)?,
            th: buffer(&dev, &th)?,
            loff: buffer(&dev, &loff)?,
            seg: buffer(&dev, &seg)?,
            unit_list: buffer(&dev, &units)?,
            coefs: buffer(&dev, &coefs)?,
            ulay: buffer(&dev, &ulay)?,
            shared,
            shared_li,
            entries,
            act_roff,
            unit_terms: units.iter().map(|&u| terms[u as usize]).collect(),
            unit_roots: units.clone(),
            unit_lay: ulay.clone(),
            node_size: size.clone(),
            node_top: top.clone(),
            node_vslot: vslot.clone(),
            maxh,
            _dev: dev,
        };
        // Copies: the rows in pre-order.
        if s.shared.is_none() && s.shared_li.is_none() {
            // SAFETY: not shared, so `regrets` is a new buffer of ours of `entries` floats, used by no command yet;
            // this slice is its only reference until the block ends.
            let r: &mut [f32] = unsafe { slice(&mut s.regrets, entries) };
            let mut ss: Option<&mut [f32]> = None;
            if !li {
                // SAFETY: as above, the sum buffer (`entries` floats, not shared, distinct from `regrets`).
                ss = Some(unsafe { slice(&mut s.ssum, entries) });
            }
            let mut k = 0usize;
            for &(node, ..) in &order {
                let Node::Action(a) = node else { continue };
                let off = s.act_roff[k] as usize;
                k += 1;
                let row = if li && a.regrets.is_empty() { &a.strat_sum } else { &a.regrets };
                r[off..off + row.len()].copy_from_slice(row);
                if let Some(ss) = ss.as_mut() {
                    ss[off..off + a.strat_sum.len()].copy_from_slice(&a.strat_sum);
                }
            }
        }
        Ok(s)
    }

    /// How the tree was cut.
    pub fn cut(&self) -> &Cut {
        &self.cut
    }

    /// Units (threadgroups of the first dispatch of a pass).
    pub fn units(&self) -> usize {
        self.cut.units
    }

    /// Threads per threadgroup.
    pub fn threads(&self) -> usize {
        self.tg
    }

    pub fn is_shared(&self) -> bool {
        self.shared.is_some() || self.shared_li.is_some()
    }

    /// Bytes held on the GPU beyond the game's own rows.
    pub fn bytes(&self) -> usize {
        let copies = if self.is_shared() { 0 } else { self.entries * if self.li { 4 } else { 8 } };
        copies
            + [&self.nodes, &self.topt, &self.vrow, &self.hands, &self.weights, &self.oh, &self.th, &self.loff, &self.seg, &self.unit_list, &self.coefs, &self.ulay]
                .iter()
                .map(|b| b.length())
                .sum::<usize>()
    }

    /// The DCFR parameters of iteration `t` for traverser `trav` (`top`: the top walk).
    fn params(&self, t: u32, trav: u32, top: bool) -> Params {
        let t = t as f64;
        let prev = t - 1.0;
        let pos = if prev > 0.0 { let q = prev * prev.sqrt(); (q / (q + 1.0)) as f32 } else { 0.0 };
        let neg = if prev > 0.0 && !self.li { 0.5 } else { 0.0 };
        let gamma = { let r = prev / t; (r * r) as f32 };
        Params { trav, n0: self.n[0], n1: self.n[1], pos, neg, gamma, top: top as u32, pad: 0 }
    }

    /// An encoder on `cb` with the walk's pipeline and every buffer bound.
    fn encoder(&self, cb: &ProtocolObject<dyn MTLCommandBuffer>) -> Retained<ProtocolObject<dyn MTLComputeCommandEncoder>> {
        let enc = cb.computeCommandEncoder().expect("Metal encoder");
        enc.setComputePipelineState(&self.walk);
        let bufs = [
            &self.nodes, &self.topt, &self.regrets, &self.ssum, &self.vrow, &self.hands, &self.weights, &self.oh, &self.th, &self.loff, &self.seg,
            &self.unit_list, &self.coefs, &self.ulay,
        ];
        for (i, b) in bufs.into_iter().enumerate() {
            // SAFETY: binds a live buffer of ours at offset 0 to slot `i + 1`; the kernel reads within the lengths the
            // flattening gave each buffer (node indices < nodes, row offsets + rows < entries, value slots < slots).
            unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, i + 1) };
        }
        enc
    }

    /// Encodes one pass: the first `units` units of the dispatch order, then (`top`) the top walk.
    fn encode_pass(&self, enc: &ProtocolObject<dyn MTLComputeCommandEncoder>, t: u32, trav: u32, units: usize, top: bool) {
        let tgs = MTLSize { width: self.tg, height: 1, depth: 1 };
        let params = |p: &Params| {
            // SAFETY: copies `size_of::<Params>()` bytes from the live `p` into the command at once; `Params` is
            // `repr(C)` plain numbers, as the shader declares it.
            unsafe { enc.setBytes_length_atIndex(NonNull::from(p).cast::<c_void>(), std::mem::size_of::<Params>(), 0) }
        };
        if units > 0 {
            params(&self.params(t, trav, false));
            enc.dispatchThreadgroups_threadsPerThreadgroup(MTLSize { width: units, height: 1, depth: 1 }, tgs);
        }
        if top && !self.single {
            params(&self.params(t, trav, true));
            enc.dispatchThreadgroups_threadsPerThreadgroup(MTLSize { width: 1, height: 1, depth: 1 }, tgs);
        }
    }

    /// `count` iterations in one command buffer.
    pub fn iterate(&mut self, count: u32) {
        let cb = self.queue.commandBuffer().expect("Metal command buffer");
        let enc = self.encoder(&cb);
        for _ in 0..count {
            self.iteration += 1;
            for trav in 0..2u32 {
                self.encode_pass(&enc, self.iteration, trav, self.cut.units, true);
            }
        }
        enc.endEncoding();
        cb.commit();
        cb.waitUntilCompleted();
    }

    // ------------------------------------------------------------------ the GPU split's hooks (crate::gpu_split)

    /// The units (pre-order node index of each root, its terminal count), in the dispatch order.
    pub(crate) fn split_units(&self) -> (&[u32], &[usize]) {
        (&self.unit_roots, &self.unit_terms)
    }

    /// Each node's subtree size, whether it is a top node, and the value slot of every unit root (pre-order).
    pub(crate) fn split_tree(&self) -> (&[u32], &[bool], &[u32]) {
        (&self.node_size, &self.node_top, &self.node_vslot)
    }

    /// Puts the units in the dispatch order `order` (a permutation of 0..units), so a pass over the first k units
    /// walks `order[..k]`.
    pub(crate) fn set_unit_order(&mut self, order: &[usize]) -> Result<(), String> {
        assert!(order.len() == self.unit_roots.len(), "a permutation of the units");
        let roots: Vec<u32> = order.iter().map(|&i| self.unit_roots[i]).collect();
        let lay: Vec<u32> = order.iter().map(|&i| self.unit_lay[i]).collect();
        let terms: Vec<usize> = order.iter().map(|&i| self.unit_terms[i]).collect();
        self.unit_list = buffer(&self._dev, &roots)?;
        self.ulay = buffer(&self._dev, &lay)?;
        (self.unit_roots, self.unit_lay, self.unit_terms) = (roots, lay, terms);
        Ok(())
    }

    /// Starts traverser `trav`'s pass of iteration `t` over the first `units` units of the dispatch order (committed,
    /// not waited for, no top walk); the caller walks the others and the top tree on the CPU (`crate::gpu_split`).
    pub(crate) fn split_units_start(&self, t: u32, trav: u32, units: usize) -> Retained<ProtocolObject<dyn MTLCommandBuffer>> {
        let cb = self.queue.commandBuffer().expect("Metal command buffer");
        let enc = self.encoder(&cb);
        self.encode_pass(&enc, t, trav, units, false);
        enc.endEncoding();
        cb.commit();
        cb
    }

    /// Waits for a pass `split_units_start` committed.
    pub(crate) fn split_wait(&self, units_cb: &ProtocolObject<dyn MTLCommandBuffer>) {
        units_cb.waitUntilCompleted();
    }

    /// Hands of player `p`, and the most hands of either (a value row's stride).
    pub(crate) fn hands(&self, p: usize) -> (usize, usize) {
        (self.n[p] as usize, self.maxh)
    }

    /// The value slots (slot k's row at `k * maxh`), for the CPU's top walk of a split pass: read only after the pass
    /// that wrote the GPU's slots was waited for and before the next pass starts (the borrow of `self` keeps any other
    /// call of ours out meanwhile).
    pub(crate) fn value_slots(&self) -> &[f32] {
        let len = self.vrow.length() / 4;
        let base = self.vrow.contents().as_ptr() as *const f32;
        // SAFETY: `len` floats are the buffer's whole length; `vrow` is our own shared buffer (never an arena), aligned
        // for f32; no command of ours runs while the slice lives (`split_wait` returned before the caller asks, and
        // starting the next pass needs `&self` methods called only after this borrow ends in `gpu_split`), so nothing
        // writes these floats while they are read.
        unsafe { std::slice::from_raw_parts(base, len) }
    }

    /// Sets the iteration count `write_back` gives the game (the split counts its own iterations).
    pub(crate) fn set_iteration(&mut self, t: u32) {
        self.iteration = t;
    }

    /// Whether the GPU's rows are the game's own arenas, all of them (what the split needs: the CPU walks the game's
    /// rows in place).
    pub(crate) fn wraps_the_game(&self) -> bool {
        self.shared.is_some() || (self.li && self.shared_li.is_some())
    }

    /// The regrets, sums and iteration count back into `game` (the game this solver was built from).
    pub fn write_back(&self, game: &mut Game) {
        game.unpark_last_iterate();
        let (rb, sb) = match (&self.shared, &self.shared_li) {
            (Some([r, s]), _) => (r.ptr() as usize, s.ptr() as usize),
            (None, Some(r)) => (r.ptr() as usize, 0),
            _ => (0, 0),
        };
        let rbase = self.regrets.contents().as_ptr() as *const f32;
        let sbase = self.ssum.contents().as_ptr() as *const f32;
        let (rlen, slen) = (self.regrets.length() / 4, self.ssum.length() / 4);
        let row = |base: *const f32, len: usize, off: usize, m: usize| -> &[f32] {
            assert!(off + m <= len, "GPU row out of range");
            // SAFETY: `off + m <= len`, the floats the buffer holds (asserted); the command buffers have finished
            // (`iterate` waits), and a row the game owns in a shared buffer is skipped below, so nothing writes these
            // floats while the slice is read.
            unsafe { std::slice::from_raw_parts(base.wrapping_add(off), m) }
        };
        let mut stack: Vec<&mut Node> = vec![&mut game.root];
        let mut k = 0usize;
        while let Some(node) = stack.pop() {
            match node {
                Node::Action(a) => {
                    let off = self.act_roff[k] as usize;
                    k += 1;
                    if self.li {
                        let m = a.regrets.len();
                        if a.regrets.placement() != Some((rb, off)) {
                            a.regrets.copy_from_slice(row(rbase, rlen, off, m));
                        }
                    } else {
                        let m = a.strat_sum.len();
                        if a.regrets.placement() != Some((rb, off)) {
                            a.regrets.copy_from_slice(row(rbase, rlen, off, m));
                        }
                        if a.strat_sum.placement() != Some((sb, off)) {
                            a.strat_sum.copy_from_slice(row(sbase, slen, off, m));
                        }
                    }
                    stack.extend(a.children.iter_mut().rev());
                }
                Node::Chance(c) => stack.extend(c.children_mut().iter_mut().rev()),
                _ => {}
            }
        }
        debug_assert_eq!(k, self.act_roff.len());
        game.iteration = self.iteration;
    }

    /// During a run (the solve loop reads the game between chunks): the same as `write_back` (shared rows are the
    /// game's already; copies are copied).
    pub fn sync_strategy_sums(&self, game: &mut Game) {
        self.write_back(game);
    }

    /// Whether this solver runs the last-iterate mode (DCFR+ without sums: low_memory).
    pub fn is_last_iterate(&self) -> bool {
        self.li
    }

    /// The end of a run: the state back into the game.
    pub fn finish(self, game: &mut Game) {
        self.write_back(game);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    fn game(board: &str, bets: &[f64], cap: u32, wide: bool) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = bets.to_vec();
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let (a, b) = if wide {
            let all = "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";
            (all, all)
        } else {
            ("AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s", "AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s")
        };
        let mut g = Game::new(cfg, [&Range::parse(a).unwrap(), &Range::parse(b).unwrap()]).unwrap();
        g.rake_fraction = 0.05;
        g.rake_cap = 3.0;
        g
    }

    /// Average strategies entry by entry (the strategy sums normalised per hand), and each entry's sum total (the
    /// hand's reach summed over iterations, the weight of that entry in the answer).
    fn averages(n: &Node, out: &mut Vec<(f32, f32)>) {
        match n {
            Node::Action(a) => {
                let nh = a.strat_sum.len() / a.children.len();
                for h in 0..nh {
                    let tot: f32 = (0..a.children.len()).map(|i| a.strat_sum[i * nh + h]).sum();
                    out.extend((0..a.children.len()).map(|i| (if tot > 0.0 { a.strat_sum[i * nh + h] / tot } else { 0.0 }, tot)));
                }
                a.children.iter().for_each(|c| averages(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| averages(c, out)),
            _ => {}
        }
    }

    /// Largest and reach-weighted mean difference of the average strategies of two games.
    fn strategy_gaps(a: &Game, b: &Game) -> (f32, f64) {
        let (mut x, mut y) = (vec![], vec![]);
        averages(&a.root, &mut x);
        averages(&b.root, &mut y);
        assert_eq!(x.len(), y.len());
        let worst = x.iter().zip(&y).map(|(p, q)| (p.0 - q.0).abs()).fold(0.0f32, f32::max);
        let w: f64 = x.iter().map(|p| p.1 as f64).sum();
        let mean = x.iter().zip(&y).map(|(p, q)| ((p.0 - q.0).abs() * p.1) as f64).sum::<f64>() / w;
        (worst, mean)
    }

    /// 60 iterations on the CPU and on the subtree kernel: exploitability and EVs within 0.2 % of the pot, and the
    /// average strategies: every entry within 0.01 (`strict`, rivers), else the reach-weighted mean gap no larger than
    /// the breadth-first GPU path's (`crate::gpu`, the reference) plus 1e-3. Turns have exact ties (two actions worth
    /// the same in exact arithmetic) that the CPU's f64 sums keep and any f32 GPU splits, so single low-reach entries
    /// differ on both GPU paths (results/gpu_compact_2026-12-18, "Agreement").
    fn compare(make: &dyn Fn() -> Game, units: Option<usize>, share: bool, strict: bool, what: &str) {
        let (mut cpu, mut g) = (make(), make());
        for _ in 0..60 {
            cpu.iterate();
        }
        let mut s = SubtreeSolver::with_options(&mut g, share, units).unwrap();
        let cut = s.cut().clone();
        assert!(share || !s.is_shared(), "{what}");
        s.iterate(25);
        s.iterate(35);
        s.finish(&mut g);
        assert_eq!(g.iteration, 60);
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        let tol = 2e-3 * cpu.cfg.pot;
        let (worst, mean) = strategy_gaps(&cpu, &g);
        eprintln!("{what}: {cut:?}; exploitability {ec:.6} vs {eg:.6}, OOP EV {:.6} vs {:.6}, strategy gap largest {worst:.2e} mean {mean:.2e}", vc[0], vg[0]);
        assert!((ec - eg).abs() < tol, "{what}: exploitability {ec} vs {eg}");
        assert!((vc[0] - vg[0]).abs() < tol && (vc[1] - vg[1]).abs() < tol, "{what}: {vc:?} vs {vg:?}");
        if strict {
            assert!(worst < 1e-2, "{what}: strategy gap {worst}");
        } else {
            let mut old = make();
            let mut o = crate::gpu::GpuSolver::new(&mut old).unwrap();
            o.iterate(60);
            o.finish(&mut old);
            let (ow, om) = strategy_gaps(&cpu, &old);
            eprintln!("  breadth-first GPU: strategy gap largest {ow:.2e} mean {om:.2e}");
            assert!(mean < om + 1e-3, "{what}: mean strategy gap {mean} (breadth-first GPU {om})");
        }
    }

    /// Race detector: the kernel's arithmetic does not depend on the cut or on scheduling (each hand's sums run in a
    /// fixed order in one thread, the prefix sums in fixed simdgroup order), so every cut and every repeat must give
    /// the same bits: rivers (with two sets of sweep rows), a 1081-hand river (two hands per thread) and a turn (chance
    /// nodes, the top walk's prefetch), 1, 4 and 48 units, each twice.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_is_bit_identical_across_cuts_and_runs() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        fn bits(n: &Node, out: &mut Vec<u32>) {
            match n {
                Node::Action(a) => {
                    out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                    a.children.iter().for_each(|c| bits(c, out));
                }
                Node::Chance(c) => c.children().iter().for_each(|c| bits(c, out)),
                _ => {}
            }
        }
        let spots: [(&str, Vec<f64>, u32, bool, u32); 3] =
            [("Qh Jd 4c 4s 9h", vec![33.0, 75.0, 150.0], 3, false, 40), ("Ks 7d 2c 5h 9s", vec![50.0], 2, true, 20), ("Ks 7d 2c 5h", vec![50.0], 2, false, 6)];
        for (board, bets, cap, wide, iters) in spots {
            let mut first: Option<Vec<u32>> = None;
            for units in [1, 4, 48] {
                for _ in 0..2 {
                    let mut g = game(board, &bets, cap, wide);
                    let mut s = SubtreeSolver::with_options(&mut g, true, Some(units)).unwrap();
                    s.iterate(iters);
                    s.finish(&mut g);
                    let mut b = vec![];
                    bits(&g.root, &mut b);
                    match &first {
                        None => first = Some(b),
                        Some(f) => assert!(f == &b, "{board}: units {units} gave other bits"),
                    }
                }
            }
        }
    }

    /// ICM (a utility table, general-sum) on the subtree kernel: per-player gains, values and every hand's EV at the
    /// root agree with the CPU kernel as closely as the breadth-first GPU path's do (its test's bars), river and turn;
    /// the strategy sums read between chunks as the solve loop does.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_matches_the_cpu_kernel_under_icm() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        const ITERS: u32 = 300;
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
            let make = || {
                let mut g = game(board, &[50.0], 2, false);
                g.rake_fraction = 0.0;
                g.set_icm([150.0, 220.0], &[300.0, 80.0], &[50.0, 30.0, 20.0]).unwrap();
                g
            };
            let (mut cpu, mut g) = (make(), make());
            for _ in 0..ITERS {
                cpu.iterate();
            }
            let mut s = SubtreeSolver::new(&mut g).unwrap();
            s.iterate(ITERS / 2);
            s.sync_strategy_sums(&mut g);
            let mid = g.exploitability_per_player();
            assert!(mid[0].is_finite() && mid[1].is_finite());
            s.iterate(ITERS / 2);
            s.finish(&mut g);
            let (gc, gg) = (cpu.exploitability_per_player(), g.exploitability_per_player());
            let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
            eprintln!("{board} ICM: gains {gc:?} vs {gg:?}, values {vc:?} vs {vg:?}");
            let tol = 0.01 + 0.1 * (gc[0] + gc[1]);
            for p in 0..2 {
                assert!((gc[p] - gg[p]).abs() < tol, "{board}: gains {gc:?} vs {gg:?}");
                assert!((vc[p] - vg[p]).abs() < tol, "{board}: values {vc:?} vs {vg:?}");
                let (ec, wc) = cpu.node_hand_evs("r:0", p).unwrap();
                let (eg, _) = g.node_hand_evs("r:0", p).unwrap();
                for h in 0..ec.len() {
                    if wc[h] > 0.0 && ec[h].is_finite() {
                        assert!((ec[h] - eg[h]).abs() < 0.05 + 0.1 * (gc[0] + gc[1]), "{board} player {p} hand {h}: {} vs {}", ec[h], eg[h]);
                    }
                }
            }
        }
    }

    /// low_memory (DCFR+ last iterate, no sums) on the subtree kernel: regrets stay >= 0 and finite, exploitability
    /// and EVs agree with the CPU kernel within the breadth-first GPU path's bars (a last iterate swings between
    /// equally correct runs: exploitability within a quarter plus 0.02, EVs within the sum of the exploitabilities),
    /// river and turn, over the game's own regret arena.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_low_memory_matches_the_cpu_kernel() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        use crate::kernel::{CfrVariant, KernelOptions};
        const ITERS: u32 = 200;
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
            let make = || {
                let mut g = crate::tree::build_without_sums(|| game(board, &[50.0], 2, false));
                g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
                g
            };
            let (mut cpu, mut g) = (make(), make());
            for _ in 0..ITERS {
                cpu.iterate();
            }
            let mut s = SubtreeSolver::new(&mut g).unwrap();
            // (The river's arena is under a 16 KB page: copies.)
            assert!(s.is_last_iterate() && (s.is_shared() || board.len() > 12), "{board}: the f32 regret arena is shared");
            s.iterate(ITERS / 2);
            s.sync_strategy_sums(&mut g);
            assert!(g.exploitability_fast().0.is_finite());
            s.iterate(ITERS / 2);
            s.finish(&mut g);
            assert_eq!(g.iteration, ITERS);
            fn rows(n: &Node, out: &mut Vec<f32>) {
                match n {
                    Node::Action(a) => {
                        out.extend(a.regrets.iter().chain(a.strat_sum.iter()).copied());
                        a.children.iter().for_each(|c| rows(c, out));
                    }
                    Node::Chance(c) => c.children().iter().for_each(|c| rows(c, out)),
                    _ => {}
                }
            }
            let mut r = vec![];
            rows(&g.root, &mut r);
            assert!(r.iter().all(|&x| x >= 0.0 && x.is_finite()), "{board}: a regret below 0 or not finite");
            let answer = |g: &Game| {
                let e = g.exploitability_per_player();
                (e[0] + e[1], g.ev_fast())
            };
            let ((ec, vc), (eg, vg)) = (answer(&cpu), answer(&g));
            eprintln!("{board} low_memory: exploitability {ec:.5} vs {eg:.5}, EV {vc:?} vs {vg:?}");
            assert!((ec - eg).abs() <= 0.25 * ec + 0.02, "{board}: exploitability {ec} vs {eg}");
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?}");
            }
        }
    }

    /// Debugging aid: the first decision (pre-order) whose regrets or sums differ after `SUBTREE_ITERS` iterations.
    #[test]
    #[ignore = "debugging aid"]
    fn subtree_first_difference() {
        let iters: u32 = std::env::var("SUBTREE_ITERS").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let units: usize = std::env::var("SUBTREE_UNITS").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let make = || game("Ks 7d 2c 5h", &[50.0], 2, false);
        let (mut cpu, mut g) = (make(), make());
        for _ in 0..iters {
            cpu.iterate();
        }
        if std::env::var("SUBTREE_OLD").is_ok() {
            let mut s = crate::gpu::GpuSolver::new(&mut g).unwrap();
            s.iterate(iters);
            s.finish(&mut g);
        } else {
            let mut s = SubtreeSolver::with_options(&mut g, true, Some(units)).unwrap();
            eprintln!("{:?}", s.cut());
            s.iterate(iters);
            s.finish(&mut g);
        }
        fn rows(n: &Node, d: usize, path: String, out: &mut Vec<(String, usize, Vec<f32>, Vec<f32>)>) {
            match n {
                Node::Action(a) => {
                    out.push((path.clone(), d, a.regrets.to_vec(), a.strat_sum.to_vec()));
                    for (i, c) in a.children.iter().enumerate() {
                        rows(c, d + 1, format!("{path} a{i}"), out);
                    }
                }
                Node::Chance(c) => {
                    for (i, (ch, card)) in c.children().iter().zip(c.cards.iter()).enumerate() {
                        let _ = i;
                        rows(ch, d + 1, format!("{path} c{card}"), out);
                    }
                }
                _ => {}
            }
        }
        let (mut rc, mut rg) = (vec![], vec![]);
        rows(&cpu.root, 0, String::new(), &mut rc);
        rows(&g.root, 0, String::new(), &mut rg);
        let mut shown = 0;
        for (x, y) in rc.iter().zip(&rg) {
            let dr = x.2.iter().zip(&y.2).map(|(a, b)| (a - b).abs() / (1.0 + a.abs())).fold(0.0f32, f32::max);
            let ds = x.3.iter().zip(&y.3).map(|(a, b)| (a - b).abs() / (1.0 + a.abs())).fold(0.0f32, f32::max);
            if dr > 1e-3 || ds > 1e-3 {
                let nh = x.2.len() / 2;
                let k = (0..x.2.len()).max_by(|&i, &j| ((x.2[i] - y.2[i]).abs()).partial_cmp(&(x.2[j] - y.2[j]).abs()).unwrap()).unwrap();
                eprintln!("{} depth {}: regrets {dr:.3e} sums {ds:.3e}; worst entry {k} (hand {}): cpu r {} s {}, gpu r {} s {}", x.0, x.1, k % nh.max(1), x.2[k], x.3[k], y.2[k], y.3[k]);
                shown += 1;
                if shown > 12 {
                    break;
                }
            }
        }
        eprintln!("{} decisions, {shown} shown", rc.len());
    }

    /// The subtree kernel tracks the CPU's DCFR (with rake) on rivers, cut into one unit, a few and many, over the
    /// game's own arenas and over copies; with every hand in both ranges (1081 combos: two hands per thread when the
    /// GPU allows fewer than 1081 threads, else one); on a turn (chance nodes in the units and in the top tree).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_matches_the_cpu_kernel() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        for (board, bets, cap) in [("Ks 7d 2c 5h 9s", vec![50.0], 2u32), ("Qh Jd 4c 4s 9h", vec![33.0, 75.0, 150.0], 3)] {
            let make = || game(board, &bets, cap, false);
            for units in [1, 4, 48] {
                for share in [true, false] {
                    compare(&make, Some(units), share, true, &format!("{board} units {units} share {share}"));
                }
            }
        }
        compare(&|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true), None, true, true, "wide river");
        for units in [1, 6, 48] {
            compare(&|| game("Ks 7d 2c 5h", &[50.0], 2, false), Some(units), true, false, &format!("turn units {units}"));
        }
    }
}
