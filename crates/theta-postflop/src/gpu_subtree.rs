//! **One of two kernels.** This is the native Metal subtree kernel; its twin is `gpu_cubecl.rs` (CubeCL: CUDA, Vulkan), with a second walk in `gpu_cubecl/flat.rs`. A change to one is
//! made in the other too, or refused there with the reason. A rule both need (which games run, which trees stay reduced, the cut, the tables, the
//! bounds) goes into `subtree_plan.rs`, which both use, wherever it can. The reference is the CPU (`fast.rs`; for suit twins
//! `symmetry.rs::tie_suit_twins`). What holds the two together: `bunching_spots` (`agrees_with_the_cpu`, `sixteen_bit_twins_stay_alike`),
//! `gpu_check::all_kernels` and `gpu_feature_pairs_tests` run the same spots on both.
//!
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
//! a node that is not the traverser's decision and that no opponent hand reaches is worth 0, and is not walked (no
//! update below it) when the traverser does not reach it either; regret matching `max(R, 0) / sum`, uniform if none; DCFR `R = R * (R > 0 ? pos : neg) + (c - v)`,
//! `S = S * gamma + reach * s`; DCFR+ last iterate `R = max(R * pos + (c - v), 0)`. f32 (the CPU's terminal sums are
//! f64): compiled with fast math off. Kept beside `crate::gpu` (the reference); used only where measured faster.
//!
//! Host side: `crate::subtree_plan` (which games, the pre-order tree, the cut, the sweep layouts, the coefficients),
//! shared with the CubeCL kernel (`crate::gpu_cubecl`), so a support is added there once; this module adds Metal's
//! threadgroup-memory budget (the unit cap), the buffers and the dispatches.
//!
//! Unsafe gate (safety/unsafe_sites.toml): the Metal calls objc2-metal marks `unsafe` and the views of shared buffers,
//! one per block with a `SAFETY` note, as in `crate::gpu`, whose helpers (`buffer`, `zeros`, `wrap`, `slice`) this
//! module uses. The safe variant is the CPU kernel (fast.rs), which the differential tests compare with.
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::c_void;
use theta_runtime::error::Error;
use theta_runtime::err;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompileOptions, MTLComputeCommandEncoder,
    MTLComputePipelineState, MTLCreateSystemDefaultDevice, MTLDevice, MTLLibrary, MTLSize,
};

use crate::arena::BlockRef;
use crate::gpu_submit::{command_buffer, commit, Submitted};
use crate::gpu::{buffer, shareable, slice, wrap, zeros, Buffer, Pipeline};
use crate::subtree_plan::{self, Plan, PlanOptions, FOLD};
use crate::support::Solver;
pub use crate::subtree_plan::Cut;
use crate::tree::Node;
use crate::Game;

/// The 16-bit storage's rounding in Metal (`tree::Packed::store_regrets` / `store_strat`, 2026-12-21): the row seed
/// (`dither_seed`), the per-entry uniform number (`dither`) and one code from a value and the row's encoding factor
/// (32767 / scale, 65535 / scale): to nearest (`round`, half away from zero as Rust's) or `floor(x + dither)`, clamped
/// as Rust's saturating cast. Contraction off in these helpers only (`x * f + d` must round the product first, as the
/// CPU does); the kernels around them compile as before. Twin: `gpu_cubecl.rs::code16`; a change here is made there too. Needs `rotl64` (`crate::gpu::FP8_METAL`) before it.
pub(crate) const FP16_METAL: &str = r#"
// The bits of the row's largest, first and last value: where one of the three moves by a unit in the last place (a sum added up with a fused
// product, `visit`), the whole row is rounded again.
inline ulong seed16(float scale, float first, float last) {
    ulong z = (ulong(as_type<uint>(scale)) << 32) ^ ulong(as_type<uint>(first)) ^ rotl64(ulong(as_type<uint>(last)), 17)
            ^ 0x9E3779B97F4A7C15ul;
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ul;
    return z ^ (z >> 27);
}
inline float dither16(ulong seed, uint i) {
    ulong z = (seed + ulong(i) * 0x9E3779B97F4A7C15ul) * 0xD1B54A32D192ED03ul;
    return float(uint(z >> 40)) * (1.0f / 16777216.0f);
}
// tree.rs's `sr16_exact` (`THETA_EXACT_DITHER`): floor(x f + u) with x f's remainder from `fma` (exact on the GPU's
// fused multiply-add) and the step decided with exact f32 operations: the CPU's bits.
inline float sr16x(float x, float f, float u) {
    #pragma clang fp contract(off)
    float y = x * f;
    float r = fma(x, f, -y);
    float fl = floor(y);
    float fr = y - fl;
    float d = fr - (1.0f - u);
    return fl + (d >= -r ? 1.0f : 0.0f) - ((fr == 0.0f && u < -r) ? 1.0f : 0.0f);
}
inline short code16r(float y, float f, ulong seed, uint e, bool stoch, bool exact) {
    #pragma clang fp contract(off)
    float u = y * f;
    float c = stoch ? (exact ? sr16x(y, f, dither16(seed, e)) : floor(u + dither16(seed, e))) : round(u);
    return short(clamp(c, -32768.0f, 32767.0f));
}
inline ushort code16s(float z, float f, ulong seed, uint e, bool stoch, bool exact) {
    #pragma clang fp contract(off)
    float u = z * f;
    float c = stoch ? (exact ? sr16x(z, f, dither16(seed, e)) : floor(u + dither16(seed, e))) : round(u);
    return ushort(clamp(c, 0.0f, 65535.0f));
}
"#;

const SHADER: &str = r#"
#include <metal_stdlib>
using namespace metal;
// Defined by the host: DREL (most levels below a unit root + 1), AMAX (most actions of a decision), HPT (hands per
// thread), TG (threads per threadgroup, a multiple of 32), MAXH (most hands of a player), NCAP (node records a
// threadgroup caches), LI (1: DCFR+ last iterate, no sums), NB (sets of sweep rows), SWEEP (floats per set), DMAX
// (tree depth + 2). The 8-bit helpers (`code8`, `dec8`, `seed8`, `bits8`, `enc8`) come from `crate::gpu::FP8_METAL`.
constant uint ACTION = 0, CHANCE = 1, FOLD = 2, SHOW = 3;
constant ushort NONE = 0xFFFF;
// An 8-bit row's left-out hand (`lt8`), and a row that keeps every hand (`lo8`).
constant uint NONE32 = 0xFFFFFFFFu;
// kp bit: the decision's regrets are an 8-bit row of the compact storage (`roff` its first word in `fp8`, `aux` its
// index in `sc8` / `lo8`).
constant uint R8 = 0x2000u;
// kp bit: the decision has a lock (`subtree_plan::lock_entry` at `lk[aux]`: a flag per hand, 0 learns, 1 frozen, 2
// plays the locked row; then the locked rows). The host compiles the lock path only for a tree that has one (LOCKS).
constant uint LOCK = 0x4000u;
// Floats per half of the reductions (`red`): one per simdgroup (at most 32), and with 8-bit rows (R8ROWS: the host
// compiles the 8-bit path only for a tree that has them, so f32 trees run the plain code) the encoder's first and last
// entries.
#if R8ROWS
constant uint RH = 40;
#elif R16ROWS
// 16-bit rows: two maxima per simdgroup and both rows' first and last entries (`encode16`).
constant uint RH = 72;
#else
constant uint RH = 32;
#endif
#define NSG (TG / 32)
#define NCB ((52 + NSG - 1) / NSG + 1)

struct Params { uint trav; uint n0; uint n1; float pos; float neg; float gamma; uint top; uint first; };

// One node of a pre-order table (the whole tree, or the top tree: top nodes and unit roots). kp: kind | player << 8 |
// unit root << 12 | children << 16; parent: index in the same table; de: depth | edge << 16 (edge: index among the
// parent's children); size: nodes in the subtree (in this table), so the next sibling of v is v + size; lc: sweep layout
// | dealt card << 24; vslot: value row (unit roots and top nodes); aux: a terminal's coefficient index, a chance node's
// weight (f32 bits), an 8-bit decision's row index (`R8`).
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
    // The compact storage's 8-bit rows: words, each row's scale and its left-out hands' table (`lt8`).
    device ushort *fp8; device float *sc8; device const uint *lo8; device const uint *lt8;
    // The 16-bit storage's rows and scales (R16ROWS).
    device short *r16; device ushort *s16; device float *sc16; device float *ss16;
    // A reduced tree's left-out cards (`subtree_plan::Plan::mir`, `perm`) and the row their twins' values pass
    // through (MIRRORS).
    device const uint *mir; device const uint *perm; device const uint *orb; threadgroup float *MR;
    // The locked decisions' entries (`subtree_plan::Plan::lk`; LOCKS).
    device const float *lk;
    // Marginal bunching's hand weights (`subtree_plan::Plan::mq`; MARG).
    device const float *mq;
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
    threadgroup float *r = c.red + c.par * RH;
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
    // The set's rows (SWEEP floats, 8-byte aligned): the SF rows first.
    threadgroup SF *S = (threadgroup SF *)(c.W + c.tb * SWEEP);
    threadgroup SF *C = S + MAXH + 1;
    threadgroup SF *ST = C + 2 * MAXH + 52;
    threadgroup float *Rj = (threadgroup float *)(ST + 32);
#if XSUM
    threadgroup float *MS = Rj + MAXH;
#endif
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
    float mine = 0.0f;
    for (uint q = 0; q < HPT; q++) {
        uint j = c.lid + q * TG;
        if (j < c.no) {
            float x = ro.x[q];
            Rj[j] = x;
            OH w = ly.w[q];
            if (w.ps != NONE) { S[w.ps] = SF(x); mine += x; }
            if (w.c0 != NONE) { C[w.c0] = SF(x); C[w.c1] = SF(x); }
        }
    }
    SPLIT_MASS(MS, c.sg, c.ln, mine);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float sigma = SPLIT_SIGMA(MS, NSG);
    // Sorted row: one chunk per simdgroup, exclusive prefix within the chunk, the chunk's total in ST; card segments:
    // one per simdgroup at a time, exclusive prefix within the segment, its total in the slot after it.
    uint chunk = (ns + NSG - 1) / NSG;
    {
        uint a0 = c.sg * chunk, a1 = min(ns, a0 + chunk);
        SF carry = SF(0.0f);
        for (uint b = a0; b < a1; b += 32) {
            uint i = b + c.ln;
            SF x = i < a1 ? SPLIT(S[i], sigma) : SF(0.0f);
            SF ex = simd_prefix_exclusive_sum(x);
            if (i < a1) S[i] = carry + ex;
            carry += simd_sum(x);
        }
        if (c.ln == 0) ST[c.sg] = carry;
    }
    #pragma unroll
    for (uint k = 0; k < NCB; k++) {
        if (c.sg + k * NSG >= 52) break;
        uint c0 = ly.cb[k], c1 = ly.cbn[k] - 1u;
        SF carry = SF(0.0f);
        for (uint b = c0; b < c1; b += 32) {
            uint i = b + c.ln;
            SF y = i < c1 ? SPLIT(C[i], sigma) : SF(0.0f);
            SF ex = simd_prefix_exclusive_sum(y);
            if (i < c1) C[i] = carry + ex;
            carry += simd_sum(y);
        }
        if (c.ln == 0) C[c1] = carry;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    // The chunks' offsets: every simdgroup scans the NSG chunk totals itself (no barrier).
    SF stv = c.ln < NSG ? ST[c.ln] : SF(0.0f);
    SF pre = simd_prefix_exclusive_sum(stv);
    SF total = simd_sum(stv);
    Row out;
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        TH x = ly.e[q];
        bool ok = h < c.nt && SVAL(total) != 0.0f && (kind == FOLD || x.lo != NONE);
        uint klo = ok && kind == SHOW && x.lo < ns ? x.lo / chunk : 0u;
        uint khi = ok && kind == SHOW && x.hi < ns ? x.hi / chunk : 0u;
        SF plo = simd_shuffle(pre, ushort(klo));
        SF phi = simd_shuffle(pre, ushort(khi));
        float v = 0.0f;
        if (ok) {
            SF back = x.same >= 0 ? SPLIT(SF(Rj[x.same]), sigma) : SF(0.0f);
            if (kind == FOLD) {
                v = cf.x * SVAL(total - C[x.ena] - C[x.enb] + back);
            } else {
                SF wlo = x.lo == ns ? total : S[x.lo] + plo;
                SF whi = x.hi == ns ? total : S[x.hi] + phi;
                SF wv = wlo - C[x.lta] - C[x.ltb];
                SF upto = whi - C[x.lea] - C[x.leb] + back;
                SF matched = total - C[x.ena] - C[x.enb] + back;
                v = SPAY(cf, wv, matched - upto, matched);
            }
        }
        out.x[q] = v;
    }
#if NB == 2
    c.tb ^= 1u;
#endif
    return out;
}

// Where this thread's hands are in a decision's row: `k` hands per action row and each hand's index in it (`j`,
// NONE32: a left-out hand of an 8-bit row, whose regrets are 0). An f32 row, or an 8-bit row of every hand: k = np,
// j = h. An 8-bit row without the hands its board blocks (`lt8`: kept count, each hand's kept index, the kept hands):
// the CPU's `Packed::store_regrets` stores the kept hands' regrets as a row of that many hands.
#if R8ROWS
struct Keep { uint k; uint j[HPT]; float sc; bool r8; };

inline Keep keep_of(thread Ctx &c, GNode n, uint np) {
    Keep x;
    x.r8 = (n.kp & R8) != 0;
    x.k = np;
    x.sc = x.r8 ? c.sc8[n.aux] : 0.0f;
    uint lo = x.r8 ? c.lo8[n.aux] : NONE32;
    if (lo != NONE32) x.k = c.lt8[lo];
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        x.j[q] = h >= np ? NONE32 : lo != NONE32 ? c.lt8[lo + 1 + h] : h;
    }
    return x;
}

// Regret `i` (action) of this thread's hand q: an f32 row's entry, or an 8-bit row's decoded code (0 for a left-out
// hand).
inline float reg(thread Ctx &c, GNode n, thread const Keep &kk, uint i, uint q) {
    uint j = kk.j[q];
    if (j == NONE32) return 0.0f;
    return kk.r8 ? dec8(code8(c.fp8 + n.roff, i * kk.k + j), kk.sc) : c.regrets[n.roff + i * kk.k + j];
}
#elif R16ROWS
// The 16-bit storage (every decision): i16 regrets at `r16 + roff`, u16 strategy sums at `s16 + roff`, each row with
// its scale (`sc16`, `ss16` at `aux`), decoded as the CPU's `Packed::load_regrets` / `load_strat`: the value times
// scale / 32767 (65535 for the sums), the quotient rounded once per row.
struct Keep { uint k; bool r8; float sc; float sd; };

inline Keep keep_of(thread Ctx &c, GNode n, uint np) {
    Keep x;
    x.k = np;
    x.r8 = false;
    x.sc = c.sc16[n.aux] / 32767.0f;
    x.sd = c.ss16[n.aux] / 65535.0f;
    return x;
}

inline float reg(thread Ctx &c, GNode n, thread const Keep &kk, uint i, uint q) {
    uint h = c.lid + q * TG;
    return h < kk.k ? float(c.r16[n.roff + i * kk.k + h]) * kk.sc : 0.0f;
}
#else
// f32 rows only: a row of `np` hands, this thread's hand q at its own index.
struct Keep { uint k; bool r8; };

inline Keep keep_of(thread Ctx &c, GNode n, uint np) {
    Keep x;
    x.k = np;
    x.r8 = false;
    return x;
}

inline float reg(thread Ctx &c, GNode n, thread const Keep &kk, uint i, uint q) {
    uint h = c.lid + q * TG;
    return h < kk.k ? c.regrets[n.roff + i * kk.k + h] : 0.0f;
}
#endif

// Regret-matching denominators of the decision `n` (`na` actions) for this thread's hands.
inline Row denominators(thread Ctx &c, GNode n, uint na, thread const Keep &kk) {
    Row den;
    for (uint q = 0; q < HPT; q++) {
        float s = 0.0f;
        for (uint i = 0; i < na; i++) { float y = reg(c, n, kk, i, q); s += y > 0.0f ? y : 0.0f; }
        den.x[q] = s;
    }
    return den;
}

#if LOCKS
// A locked decision's flag of hand h (0 learns, 1 frozen, 2 the locked row; 0 without a lock).
inline float lock_flag(thread Ctx &c, GNode n, uint h) { return (n.kp & LOCK) ? c.lk[n.aux + h] : 0.0f; }
// The locked row's entry of action a, hand h (flag 2).
inline float lock_row(thread Ctx &c, GNode n, uint np, uint a, uint h) { return c.lk[n.aux + np + a * np + h]; }
#endif

// The strategy of action `a` for this thread's hands (`np` of the acting player), from its regrets and the
// denominators (a locked hand: its locked row).
inline Row strategy(thread Ctx &c, GNode n, uint na, uint np, uint a, Row den, thread const Keep &kk) {
    Row s;
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        float y = reg(c, n, kk, a, q);
        y = y > 0.0f ? y : 0.0f;
        s.x[q] = h < np ? (den.x[q] > 0.0f ? y / den.x[q] : 1.0f / float(na)) : 0.0f;
#if LOCKS
        if (h < np && lock_flag(c, n, h) == 2.0f) s.x[q] = lock_row(c, n, np, a, h);
#endif
    }
    return s;
}

#if LI && R8ROWS
// An 8-bit decision of the traverser on the way out: the new regrets `y` (DCFR+, this thread's hands, every action)
// encoded as `crate::fp8::encode_words` does: the row's maximum over the kept hands, the scale, the seed from the
// row's first and last entries, the codes with the per-hand guard (a hand whose codes all round to 0 but has a
// positive regret keeps the smallest code at its largest one; a thread holds all of a hand's actions, so the guard
// is its own), written one byte per entry (entry e is byte e of the word array: code 2j is the low byte of word j).
// One barrier (the reduction); every thread reads the old codes and scale before it, so the scale is written after.
inline void encode8(thread Ctx &c, GNode n, uint na, uint np, thread const Keep &kk, float y[AMAX][HPT]) {
    float m = 0.0f;
    threadgroup float *r = c.red + c.par * RH;
    uint len = na * kk.k;
    for (uint q = 0; q < HPT; q++) {
        uint j = kk.j[q];
        if (j == NONE32) continue;
        #pragma unroll
        for (uint a = 0; a < AMAX; a++) if (a < na) m = max(m, y[a][q]);
        if (j == 0) r[NSG] = y[0][q];
        if (j == kk.k - 1) r[NSG + 1] = y[na - 1][q];
    }
    m = simd_max(m);
    if (c.ln == 0) r[c.sg] = m;
    // (`mem_device`: every thread has read the row's old scale, which lane 0 overwrites below.)
    threadgroup_barrier(mem_flags::mem_threadgroup | mem_flags::mem_device);
    float mx = 0.0f;
    for (uint i = 0; i < NSG; i++) mx = max(mx, r[i]);
    float first = r[NSG], last = r[NSG + 1];
    c.par ^= 1u;
    device uchar *b = (device uchar *)(c.fp8 + n.roff);
    if (!(mx > 0.0f) || isinf(mx)) {
        for (uint q = 0; q < HPT; q++) {
            uint j = kk.j[q];
            if (j == NONE32) continue;
            for (uint a = 0; a < na; a++) b[a * kk.k + j] = 0;
        }
        if (c.lid == 0) c.sc8[n.aux] = 0.0f;
        return;
    }
    float sc = mx / 1.875f;
    float inv = 1.0f / sc;
    ulong seed = seed8(sc, first, last, len);
    for (uint q = 0; q < HPT; q++) {
        uint j = kk.j[q];
        if (j == NONE32) continue;
        uint code[AMAX];
        uint any = 0, arg = 255;
        float best = 0.0f;
        #pragma unroll
        for (uint a = 0; a < AMAX; a++) {
            if (a < na) {
                uint e = a * kk.k + j;
                code[a] = enc8(y[a][q] * inv, bits8(seed, e));
                any |= code[a];
                if (y[a][q] > best) { best = y[a][q]; arg = a; }
            }
        }
        #pragma unroll
        for (uint a = 0; a < AMAX; a++) {
            if (a < na) b[a * kk.k + j] = uchar(code[a] | ((any == 0 && arg == a) ? 1u : 0u));
        }
    }
    if (c.lid == 0) c.sc8[n.aux] = sc;
}
#endif

#if R16ROWS

// A 16-bit decision of the traverser on the way out: the new regrets `y` and sums `z` (this thread's hands, every
// action) encoded as `Packed::store_regrets` / `store_strat` do: each row's scale (the largest |regret|, the largest
// sum, from 0), the codes regrets to nearest (`round`: half away from zero, as Rust's) or stochastically
// (STOCH 1: `THETA_STOCHASTIC_ROUNDING=1`), the sums stochastically (STOCH 1 and 2, the default) or to nearest
// (STOCH 0), with the CPU's seed from the row's scale and its first and last entries (action 0's first hand, the last
// action's last hand) and the entry's index: the CPU's bits given the same new values. One barrier (the reductions);
// every thread read the old scales in `keep_of`, so lane 0 writes the new ones after.
//
// Twin: `gpu_cubecl.rs::encode16`; a change here is made there too. The reference is `tree.rs::Packed::store_regrets` / `store_strat` and then
// `symmetry.rs::tie_suit_twins`, which gives suit twins the first twin's code. Here each hand is rounded at its first twin's place (`MIRRORS`):
// twins come in with equal numbers, so that is the same code, without another wait.
inline void encode16(thread Ctx &c, GNode n, uint na, uint np, float y[AMAX][HPT], float z[AMAX][HPT]) {
    float mr = 0.0f, ms = 0.0f;
    threadgroup float *r = c.red + c.par * RH;
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        if (h >= np) continue;
        #pragma unroll
        for (uint a = 0; a < AMAX; a++) if (a < na) { mr = max(mr, fabs(y[a][q])); ms = max(ms, z[a][q]); }
        if (h == 0) { r[2 * NSG] = y[0][q]; r[2 * NSG + 1] = z[0][q]; }
        if (h == np - 1) { r[2 * NSG + 2] = y[na - 1][q]; r[2 * NSG + 3] = z[na - 1][q]; }
    }
    mr = simd_max(mr);
    ms = simd_max(ms);
    if (c.ln == 0) { r[c.sg] = mr; r[NSG + c.sg] = ms; }
    // (`mem_device`: every thread has read the row's old scale, which lane 0 overwrites below.)
    threadgroup_barrier(mem_flags::mem_threadgroup | mem_flags::mem_device);
    float sr = 0.0f, ss = 0.0f;
    for (uint i = 0; i < NSG; i++) { sr = max(sr, r[i]); ss = max(ss, r[NSG + i]); }
    float rf = r[2 * NSG], sf = r[2 * NSG + 1], rl = r[2 * NSG + 2], sl = r[2 * NSG + 3];
    c.par ^= 1u;
    float er = sr > 0.0f ? 32767.0f / sr : 0.0f;
    float es = ss > 0.0f ? 65535.0f / ss : 0.0f;
    ulong kr = STOCH == 1 ? seed16(sr, rf, rl) : 0ul;
    ulong ks = STOCH != 0 ? seed16(ss, sf, sl) : 0ul;
    device short *rw = c.r16 + n.roff;
    device ushort *sw = c.s16 + n.roff;
#if MIRRORS
    uint swaps = n.lc & 63u;
    device const uint *ob = c.orb + (c.t * 64u + swaps) * MAXH;
#endif
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        if (h >= np) continue;
        uint first = h;
#if MIRRORS
        if (swaps != 0u) first = ob[h];
#endif
        for (uint a = 0; a < na; a++) {
            uint e = a * np + h, d = a * np + first;
            rw[e] = code16r(y[a][q], er, kr, d, STOCH == 1, EXACT16 != 0);
            sw[e] = code16s(z[a][q], es, ks, d, STOCH != 0, EXACT16 != 0);
        }
    }
    if (c.lid == 0) { c.sc16[n.aux] = sr; c.ss16[n.aux] = ss; }
}
#endif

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
    // check: no opponent reach gives a total of 0 and the CPU's zeros). It is still walked while the traverser reaches
    // it: its decisions below learn (the CPU's `fast::zero_opponent`, results/b200_stall_2026-12-23).
    // With tiers (`TIERS`) a leaf of an upper walk is read without asking its reach, as on CubeCL: the walk below it wrote 0
    // where no hand reaches it.
    bool leaf = c.top && v != c.s0 && (vn.kp & 0x1000u);
    if (!(TIERS && leaf) && !travdec && kind < FOLD && !any_reach(c, ro) && !any_reach(c, rt)) return zero_row();
    if (leaf) {
        // A unit root in the top walk: its value row, prefetched into the sweep rows (`walk`) when it fits.
        uint li = vn.aux;
        Row r;
        for (uint q = 0; q < HPT; q++) {
            uint h = c.lid + q * TG;
            r.x[q] = h >= c.nt ? 0.0f : li < (NB * SWEEP) / MAXH ? c.W[li * MAXH + h] : c.vrow[vn.vslot * MAXH + h];
        }
        return r;
    }
#if MARG
    // Marginal bunching: the opponent's reach and our values times the hands' weights on this board (`roff`: its block
    // in `mq`; 0 for a hand touching the board; `rho(B)` is in the coefficients).
    if (kind >= FOLD) {
        device const float *mw = c.mq + vn.roff;
        for (uint q = 0; q < HPT; q++) {
            uint h = c.lid + q * TG;
            ro.x[q] = h < c.no ? ro.x[q] * mw[c.ooff + h] : 0.0f;
        }
        Row w = sweep(c, v, vn, kind, ro);
        for (uint q = 0; q < HPT; q++) {
            uint h = c.lid + q * TG;
            if (h < c.nt) w.x[q] *= mw[c.toff + h];
        }
        return w;
    }
#endif
    if (kind >= FOLD) return sweep(c, v, vn, kind, ro);
    // A decision or a chance node: one loop over the children with one call of the next level (one call site per
    // level, so inlining stays linear in the depth).
    uint na = vn.kp >> 16;
    uint ch = v + 1;
    bool chance = kind == CHANCE;
    uint np = travdec ? c.nt : c.no;
    Keep kk;
    if (!chance) kk = keep_of(c, vn, np);
    Row den = chance ? zero_row() : denominators(c, vn, na, kk);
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
            Row s = strategy(c, vn, na, np, a, den, kk);
            for (uint q = 0; q < HPT; q++) {
                if (travdec) rt2.x[q] = rt.x[q] * s.x[q];
                else ro2.x[q] = ro.x[q] * s.x[q];
            }
        }
        Row cv = visit<D + 1>(c, ch, ro2, rt2);
#if MIRRORS
        // A reduced tree: each hand takes its orbit representative's value under the swaps this board keeps, so the
        // strategy stays symmetric (`subtree_plan::orbit_table`). Uniform: the mask is the node's.
        if (travdec && (vn.lc & 63u) != 0u) {
            threadgroup_barrier(mem_flags::mem_threadgroup);
            for (uint q = 0; q < HPT; q++) {
                uint h = c.lid + q * TG;
                if (h < c.nt) c.MR[h] = cv.x[q];
            }
            threadgroup_barrier(mem_flags::mem_threadgroup);
            device const uint *ob = c.orb + (c.t * 64u + (vn.lc & 63u)) * MAXH;
            for (uint q = 0; q < HPT; q++) {
                uint h = c.lid + q * TG;
                if (h < c.nt) cv.x[q] = c.MR[ob[h]];
            }
        }
#endif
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
#if MIRRORS
        // The cards a reduced tree left out whose representative is this child: its values with the traverser's hands'
        // suits swapped (the CPU's `chance_sum` mirrors; pair 6, a dead-card river, reads the identity row), through
        // threadgroup memory (the permuted hands are other threads'). Uniform: every thread reads the same list.
        if (chance && (vn.lc & 0xFFFFFFu) != 0u) {
            uint ms = (vn.lc & 0xFFFFFFu) - 1u;
            uint mc = c.mir[ms];
            for (uint j = 0; j < mc; j++) {
                uint e = c.mir[ms + 1u + j];
                if ((e & 255u) != a) continue;
                uint pair = (e >> 8) & 255u, mcard = e >> 16;
                threadgroup_barrier(mem_flags::mem_threadgroup);
                for (uint q = 0; q < HPT; q++) {
                    uint h = c.lid + q * TG;
                    if (h < c.nt) c.MR[h] = cv.x[q];
                }
                threadgroup_barrier(mem_flags::mem_threadgroup);
                device const uint *pm = c.perm + (c.t * PERM_ROWS + pair) * MAXH;
                for (uint q = 0; q < HPT; q++) {
                    uint h = c.lid + q * TG;
                    if (h < c.nt && !holds(c.hands[c.toff + h], mcard)) acc.x[q] += c.MR[pm[h]];
                }
            }
        }
#endif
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
#if R16ROWS
    float sb[AMAX][HPT];
#endif
    for (uint q = 0; q < HPT; q++) {
        uint h = c.lid + q * TG;
        if (h >= np) { val.x[q] = 0.0f; continue; }
        float x[AMAX], s[AMAX];
        float vv = 0.0f;
#if LOCKS
        float lf = lock_flag(c, vn, h);
#endif
        #pragma unroll
        for (uint k = 0; k < AMAX; k++) {
            if (k < na) {
                x[k] = reg(c, vn, kk, k, q);
                float xp = x[k] > 0.0f ? x[k] : 0.0f;
                s[k] = den.x[q] > 0.0f ? xp / den.x[q] : 1.0f / float(na);
#if LOCKS
                if (lf == 2.0f) s[k] = lock_row(c, vn, np, k, h);
#endif
                vv = k == 0 ? buf[k][q] * s[k] : vv + buf[k][q] * s[k];
            }
        }
#if LOCKS
        // A hand that does not learn (frozen, locked): its regrets and sums stay as they are (the CPU's mask).
        if (lf != 0.0f) { val.x[q] = vv; continue; }
#endif
        #pragma unroll
        for (uint k = 0; k < AMAX; k++) {
            if (k < na) {
                uint e = k * np + h;
#if LI
                // An 8-bit row: the new regret in place of the child's value (encoded below, after the loop).
                float y = max(x[k] * (x[k] > 0.0f ? c.p->pos : c.p->neg) + (buf[k][q] - vv), 0.0f);
                if (kk.r8) buf[k][q] = y;
                else r[e] = y;
#elif R16ROWS
                // A 16-bit row: the new regret in place of the child's value, the new sum beside it (encoded below).
                float y = x[k] * (x[k] > 0.0f ? c.p->pos : c.p->neg) + (buf[k][q] - vv);
                // Metal fuses the decay into the addition; the CPU rounds the product first. Both are right, a unit in the last place apart, but the row's rounding is
                // seeded by its sums (`seed16`), so the codes part from the CPU's (up to a quarter of a tree's, each by one). As CubeCL's `flat::close`, whose compiler
                // decides. Change it in both or not at all: `bunching_spots::Way` holds the codes to one way.
                sb[k][q] = float(c.s16[vn.roff + e]) * kk.sd * c.p->gamma + s[k] * rt.x[q];
                buf[k][q] = y;
#else
                r[e] = x[k] * (x[k] > 0.0f ? c.p->pos : c.p->neg) + (buf[k][q] - vv);
                ss[e] = ss[e] * c.p->gamma + s[k] * rt.x[q];
#endif
            }
        }
        val.x[q] = vv;
    }
#if LI && R8ROWS
    if (kk.r8) encode8(c, vn, na, np, kk, buf);
#endif
#if R16ROWS
    encode16(c, vn, na, np, buf, sb);
#endif
    return val;
}

kernel void walk(constant Params &p [[buffer(0)]], device const GNode *nodes [[buffer(1)]], device const GNode *topt [[buffer(2)]],
                 device float *regrets [[buffer(3)]], device float *ssum [[buffer(4)]], device float *vrow [[buffer(5)]],
                 device const uint *hands [[buffer(6)]], device const float *weights [[buffer(7)]],
                 device const OH *oh [[buffer(8)]], device const TH *th [[buffer(9)]], device const uint *loff [[buffer(10)]],
                 device const ushort *seg [[buffer(11)]], device const uint *units [[buffer(12)]], device const float4 *coefs [[buffer(13)]],
                 device const uint *ulay [[buffer(14)]], device ushort *fp8 [[buffer(15)]], device float *sc8 [[buffer(16)]],
                 device const uint *lo8 [[buffer(17)]], device const uint *lt8 [[buffer(18)]],
                 device const uint *mir [[buffer(19)]], device const uint *perm [[buffer(20)]], device const uint *orb [[buffer(21)]],
                 device const float *lk [[buffer(22)]],
                 device short *r16 [[buffer(23)]], device ushort *s16 [[buffer(24)]], device float *sc16 [[buffer(25)]],
                 device float *ss16 [[buffer(26)]], device const float *mq [[buffer(27)]],
                 uint tg [[threadgroup_position_in_grid]], uint lid [[thread_position_in_threadgroup]],
                 uint sg [[simdgroup_index_in_threadgroup]], uint ln [[thread_index_in_simdgroup]]) {
    // The sweep's rows (NB = 2: two sets, used by alternate terminals, so a terminal needs no barrier before it
    // writes: the next terminal's barriers come after every thread's reads of this one), the reductions, the node
    // records of this threadgroup's range.
    threadgroup float2 W2[NB * SWEEP / 2];
    threadgroup float *W = (threadgroup float *)W2;
    threadgroup float red[2 * RH];
    threadgroup GNode TN[NCAP];
    threadgroup float4 CF[NCAP];
    threadgroup float MRrow[MIRRORS ? MAXH : 1];
    Ctx c;
    c.mir = mir; c.perm = perm; c.orb = orb; c.MR = MRrow; c.lk = lk; c.mq = mq;
    c.p = &p;
    c.t = p.trav; c.o = 1 - p.trav;
    c.nt = c.t == 0 ? p.n0 : p.n1; c.no = c.t == 0 ? p.n1 : p.n0;
    c.toff = c.t == 0 ? 0 : p.n0; c.ooff = c.o == 0 ? 0 : p.n0;
    c.lid = lid; c.sg = sg; c.ln = ln; c.par = 0; c.tb = 0;
    c.top = p.top != 0;
    c.regrets = regrets; c.ssum = ssum; c.vrow = vrow; c.hands = hands; c.oh = oh; c.th = th; c.loff = loff; c.seg = seg;
    c.coefs = coefs; c.fp8 = fp8; c.sc8 = sc8; c.lo8 = lo8; c.lt8 = lt8; c.r16 = r16; c.s16 = s16; c.sc16 = sc16; c.ss16 = ss16; c.W = W; c.red = red; c.tn = TN; c.cf = CF;
    // This threadgroup's range of a table: a unit [u, u + size) of the whole tree, or the top tree.
    c.tab = c.top ? topt : nodes;
    // The units' list, then the upper walks' starts in the top table (one, at 0, without tiers).
    c.s0 = c.top ? units[NUNITS + p.first + tg] : units[tg % NUNITS];
    GNode un = c.tab[c.s0];
    uint du = un.de & 0xFFFFu;
    c.cached = un.size <= NCAP;
    #define TN_OR_TAB(I) (c.cached ? TN[I] : c.tab[c.s0 + (I)])
    if (c.cached) {
        for (uint i = lid; i < un.size; i += TG) {
            GNode x = c.tab[c.s0 + i];
            TN[i] = x;
            // (A leaf of an upper walk: `aux` is its ordinal, not a coefficient's index.)
            if ((x.kp & 15u) >= FOLD && !(c.top && (x.kp & 0x1000u))) CF[i] = coefs[x.aux * 2 + c.t];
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
    // decision and that neither player reaches stops the walk, and the unit is worth 0).
    bool cut = false;
    if (du > 0) {
        uint path[DMAX];
        // An upper walk's root names its node in the whole tree.
        uint x = c.top ? un.parent : c.s0;
        for (uint i = du; i > 0; i--) { path[i] = x; x = nodes[x].parent; }
        path[0] = 0;
        for (uint i = 0; i < du; i++) {
            GNode an = nodes[path[i]];
            uint ak = an.kp & 15u;
            bool atrav = ak == ACTION && ((an.kp >> 8) & 15u) == c.t;
            if (!atrav && !any_reach(c, ro) && !any_reach(c, rt)) { cut = true; break; }
            GNode cn = nodes[path[i + 1]];
            uint e = cn.de >> 16;
            if (ak == ACTION) {
                uint na = an.kp >> 16, np = atrav ? c.nt : c.no;
                Keep kk = keep_of(c, an, np);
                Row s = strategy(c, an, na, np, e, denominators(c, an, na, kk), kk);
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
    /// The first upper walk of the pass (`Plan::tops`; tiers).
    first: u32,
}

/// The subtree-major solver (see the module comment). Same interface as `crate::gpu::GpuSolver`.
pub struct SubtreeSolver {
    /// The split (double-float) terminal sums, or f32 (`subtree_plan::split_sums`, the range's width).
    split: bool,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    walk: Pipeline,
    tg: usize,
    n: [u32; 2],
    li: bool,
    cut: Cut,
    /// The whole tree is one unit (no top dispatch).
    single: bool,
    /// The upper walks (`Plan::tops`, `passes`): each pass one dispatch, after the units'.
    tops: Vec<u32>,
    passes: Vec<(u32, u32)>,
    iteration: u32,
    /// The averaging weight's exponent (`solver::averaging`), the game's when the run started.
    averaging: u8,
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
    /// Each decision's row offset, in pre-order (the write-back's order): f32 entries, or an 8-bit row's first word.
    act_roff: Vec<u32>,
    /// The compact storage's 8-bit rows: the words (the game's arena when `shared_fp8`, else a copy), each row's scale
    /// and left-out-hands offset, the left-out-hands tables (`subtree_plan::Plan::sc8` ...); per decision in pre-order,
    /// its row index or u32::MAX.
    fp8: Buffer,
    sc8: Buffer,
    lo8: Buffer,
    lt8: Buffer,
    /// The 16-bit storage's rows (copies, pre-order at their `roff`: i16 regrets, u16 sums) and their scales, and the
    /// number of such rows (0: none).
    r16: Buffer,
    s16: Buffer,
    sc16: Buffer,
    ss16: Buffer,
    rows16: usize,
    fp16_len: usize,
    /// A reduced tree's left-out cards and the hand permutations (`subtree_plan::Plan::mir`, `perm`).
    mir: Buffer,
    perm: Buffer,
    orb: Buffer,
    /// The locked decisions' entries (`subtree_plan::Plan::lk`).
    lk: Buffer,
    /// Marginal bunching's hand weights per board (`subtree_plan::Plan::mq`).
    mq: Buffer,
    shared_fp8: Option<BlockRef<i16>>,
    act_r8: Vec<u32>,
    rows8: usize,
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

impl SubtreeSolver {
    /// Whether the terminal sums are split (double-float) rather than f32.
    pub fn split_sums(&self) -> bool {
        self.split
    }

    pub fn available() -> bool {
        MTLCreateSystemDefaultDevice().is_some()
    }

    /// Flatten `game` onto the GPU (chip EV or a utility table; marginal bunching; locks as the CPU's; f32 storage with or
    /// without strategy sums, the compact storage's 8-bit river rows or (2026-12-21) the 16-bit storage's rows), starting
    /// from its current regrets, sums and iteration count. A suit-isomorphic (reduced) tree stays reduced, its left-out
    /// cards read through their twins (`subtree_plan::Plan::mir`) as the CPU does.
    pub fn new(game: &mut Game) -> Result<SubtreeSolver, Error> {
        Self::build(game, true, None, true, None)
    }

    /// `new` with `room` bytes left beside the game under the memory limit (None: no limit): a plan that takes more is refused before a
    /// buffer is made.
    pub fn new_within(game: &mut Game, room: Option<u64>) -> Result<SubtreeSolver, Error> {
        Self::build(game, true, None, true, room)
    }

    /// `new`, a reduced tree expanded to the full one first when `keep_reduced` is false (the path before 2026-12-20,
    /// for the differential tests and the A/B).
    pub fn with_isomorphism(game: &mut Game, keep_reduced: bool) -> Result<SubtreeSolver, Error> {
        Self::build(game, true, None, keep_reduced, None)
    }

    /// `new` with copies of the rows instead of the game's own arenas (`share` false, tests), and an explicit unit
    /// target (default: the cut that minimises the estimated time per pass, `best_cut`).
    pub fn with_options(game: &mut Game, share: bool, units: Option<usize>) -> Result<SubtreeSolver, Error> {
        Self::build(game, share, units, true, None)
    }

    /// `new` with the cut CubeCL uses (`subtree_plan::tiers`: many small units, the upper walks side by side) for a GPU of
    /// `cores` cores. `new`'s cut since a Mac measured it (M3 Pro, 2026-12-24, results/gpu_speed_2026-12-24: flops 1.6-1.8x,
    /// turns 1.1-1.2x, rivers even, the same bits). `THETA_METAL_TIERS=0` is the old cut, `=CORES` another core count.
    pub fn with_tiers(game: &mut Game, cores: usize) -> Result<SubtreeSolver, Error> {
        Self::build_on(game, true, None, true, Some(cores), None)
    }

    fn build(game: &mut Game, share: bool, unit_target: Option<usize>, keep_reduced: bool, room: Option<u64>) -> Result<SubtreeSolver, Error> {
        // The CPU+GPU split (`keep_reduced` false) walks the one top tree on the CPU.
        // The core count only shapes the cut, never the answer: 10 (an M3's) where the system does not say.
        let tiers = (keep_reduced && unit_target.is_none())
            .then(|| theta_runtime::environment::METAL_TIERS.get().map(|n| n as usize).unwrap_or_else(|| theta_runtime::sysinfo::gpu_cores().unwrap_or(10)))
            .filter(|&n| n > 0);
        Self::build_on(game, share, unit_target, keep_reduced, tiers, room)
    }

    fn build_on(game: &mut Game, share: bool, unit_target: Option<usize>, keep_reduced: bool, tiers: Option<usize>, room: Option<u64>) -> Result<SubtreeSolver, Error> {
        // Which games, the pre-order tree, the cut and every table: the host side shared with the CubeCL kernel
        // (`crate::subtree_plan`); this module adds Metal's threadgroup-memory budget and its buffers.
        // The compact storage's 8-bit rows and (2026-12-21) the 16-bit storage's rows too.
        let li = subtree_plan::prepare(game, Solver::MetalSubtree, keep_reduced)?;
        // A reduced tree: the twins' rows pass through one more threadgroup row (`MRrow`).
        let mirrors = game.is_isomorphic();
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let order = subtree_plan::preorder(game);
        let maxh = game.t.hands[0].len().max(game.t.hands[1].len());
        // Threadgroup memory: the sweep rows, the reductions, then node records (`gpu_need::threadgroup`, which the memory check counts with too).
        let r8rows = game.is_compact();
        let r16rows = game.is_compressed();
        let crate::gpu_need::Threadgroup { split, sweep, sets: nb, nodes: ncap } = crate::gpu_need::threadgroup(maxh, r8rows, r16rows, mirrors, subtree_plan::split_sums());
        // Rows: shared arenas or copies (pre-order).
        let order4: Vec<(&Node, u32, u32, u32)> = order.iter().map(|x| (x.0, x.1, x.2, x.3)).collect();
        let shared = if share && !li { shareable(&order4) } else { None };
        let (shared_li, shared_fp8) = if share && li { crate::gpu::shareable_li(&order4) } else { (None, None) };
        let plan = Plan::build(
            game,
            &order,
            PlanOptions {
                units: unit_target,
                cap: ncap,
                arena_offsets: shared.is_some() || shared_li.is_some(),
                li,
                rows8: true,
                fp8_arena_offsets: shared_fp8.is_some(),
                rows16: true,
                parallel: tiers,
                tier: None,
                row: 0,
            },
        )?;
        let lent = shared.is_some() || shared_li.is_some();
        crate::gpu_need::left(plan.lens(None).metal_beside(lent, shared_fp8.is_some()), room)
            .map_err(|e| if lent || plan.entries == 0 { e } else { e.reworded(|e| format!("{e} (the tree's rows cannot be lent to the GPU here and would be copied)")) })?;
        // Tests break one table entry here, to see the bounds check refuse the plan before any launch.
        #[cfg(test)]
        let plan = tests::tamper(plan);
        let fp8_len = shared_fp8.as_ref().map_or(plan.fp8_len, |q| q.len());
        let rows8 = plan.sc8.len();
        let rows16 = plan.sc16.len();
        let entries = match (&shared, &shared_li) {
            (Some([r, _]), _) => r.len(),
            (None, Some(r)) => r.len(),
            _ => plan.entries,
        };
        let (units, nn) = (&plan.units, plan.nodes.len());
        let (depth, drel, amax, slots) = (plan.depth, plan.drel, plan.amax, plan.slots);
        // For the CPU+GPU split: each unit's terminals, and the top nodes (every ancestor of a unit root).
        let unit_terms: Vec<usize> = units
            .iter()
            .map(|&u| plan.nodes[u as usize..u as usize + plan.nodes[u as usize].size as usize].iter().filter(|g| g.kp & 15 >= FOLD).count())
            .collect();
        let mut node_top = vec![false; nn];
        for &u in units {
            let mut p = plan.nodes[u as usize].parent;
            while p != u32::MAX && !node_top[p as usize] {
                node_top[p as usize] = true;
                p = plan.nodes[p as usize].parent;
            }
        }
        // Threads: one hand per thread up to the pipeline's limit, else more.
        let compile = |tg: usize, hpt: usize| -> Result<Pipeline, Error> {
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
                format!(
                    "#define NUNITS {}\n#define TIERS {}\n#define R8ROWS {}\n#define MIRRORS {}\n#define PERM_ROWS {}u\n#define LOCKS {}\n#define MARG {}\n#define R16ROWS {}\n#define STOCH {}\n#define EXACT16 {}\n",
                    units.len(),
                    tiers.is_some() as u32,
                    r8rows as u32,
                    mirrors as u32,
                    subtree_plan::PERM_ROWS,
                    !plan.lk.is_empty() as u32,
                    !plan.mq.is_empty() as u32,
                    r16rows as u32,
                    crate::tree::stochastic_mode(),
                    crate::tree::exact_dither() as u32
                )
                    + &SHADER.replacen("using namespace metal;\n", &format!("using namespace metal;\n#define XSUM {}\n{}{}{}", split as u32, crate::gpu::SPLIT_METAL, crate::gpu::FP8_METAL, FP16_METAL), 1)
            );
            let opts = MTLCompileOptions::new();
            #[allow(deprecated)]
            opts.setFastMathEnabled(false);
            let lib = dev
                .newLibraryWithSource_options_error(&NSString::from_str(&src), Some(&opts))
                .map_err(|e| err!("Metal shader (subtree): {}", e.localizedDescription()))?;
            let f = lib.newFunctionWithName(&NSString::from_str("walk")).ok_or("no kernel walk")?;
            dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| err!("Metal pipeline walk: {}", e.localizedDescription()))
        };
        // One hand per thread, or the fewest per thread a 1024-thread group allows (1081 hands: 544 threads x 2).
        let mut hpt = maxh.div_ceil(1024);
        let mut tg = maxh.div_ceil(hpt).div_ceil(32) * 32;
        let mut walk = compile(tg, hpt)?;
        if walk.maxTotalThreadsPerThreadgroup() < tg {
            tg = (walk.maxTotalThreadsPerThreadgroup() / 32 * 32).max(32);
            hpt = maxh.div_ceil(tg);
            if hpt > 4 {
                return Err(err!("Metal: {tg} threads per threadgroup is too few for {maxh} hands"));
            }
            walk = compile(tg, hpt)?;
            if walk.maxTotalThreadsPerThreadgroup() < tg {
                return Err("Metal: the subtree kernel's threadgroup does not fit".into());
            }
        }
        // The bounds layer (`subtree_plan::bounds`, shared with CubeCL; Metal's buffer layout): every index the
        // shader computes from the plan stays inside its buffer, checked before any buffer is made, reduced trees
        // included (`bounds::mirrors`: the orbit table `orb`, the suit permutations `perm`, the mirror lists `mir`,
        // which the MIRRORS shader indexes as CubeCL's kernel does).
        #[cfg(test)]
        let checked = !tests::UNCHECKED.get();
        #[cfg(not(test))]
        let checked = true;
        if checked {
            use crate::subtree_plan::bounds;
            let limits = bounds::Limits {
                tg,
                hpt,
                maxh,
                amax,
                dmax: depth + 2,
                levels: drel,
                li,
                r8: r8rows,
                r16: r16rows,
                bx: false,
                mq: !plan.mq.is_empty(),
                locks: !plan.lk.is_empty(),
                metal_layout: true,
            };
            let lens = bounds::Lens {
                regrets: entries,
                ssum: match &shared {
                    Some([_, s]) => s.len(),
                    None => if li { 0 } else { entries },
                },
                vrow: slots as usize * maxh,
                fp8: if r16rows { plan.fp16_len } else { fp8_len },
                sc8: if r16rows { rows16 } else { rows8 },
                bmat: plan.mq.len(),
            };
            bounds::check(&plan, &limits, None, lens)?;
        }
        let regrets = match (&shared, &shared_li) {
            (Some([r, _]), _) => wrap(&dev, r).ok_or("Metal: no-copy buffer failed")?,
            (None, Some(r)) => wrap(&dev, r).ok_or("Metal: no-copy buffer failed")?,
            _ => zeros(&dev, entries * 4)?,
        };
        let mut s = SubtreeSolver {
            split,
            queue: dev.newCommandQueue().ok_or("no Metal command queue")?,
            walk,
            tg,
            n: plan.n,
            li,
            cut: plan.cut.clone(),
            single: plan.single,
            iteration: game.iteration,
            averaging: game.averaging(),
            nodes: buffer(&dev, &plan.nodes)?,
            topt: buffer(&dev, &plan.topt)?,
            regrets,
            ssum: match &shared {
                Some([_, s]) => wrap(&dev, s).ok_or("Metal: no-copy buffer failed")?,
                None => zeros(&dev, if li { 0 } else { entries * 4 })?,
            },
            vrow: zeros(&dev, slots as usize * maxh * 4)?,
            hands: buffer(&dev, &plan.hands)?,
            weights: buffer(&dev, &plan.weights)?,
            oh: buffer(&dev, &plan.oh)?,
            th: buffer(&dev, &plan.th)?,
            loff: buffer(&dev, &plan.loff)?,
            seg: buffer(&dev, &plan.seg)?,
            unit_list: buffer(&dev, &units.iter().chain(&plan.tops).copied().collect::<Vec<u32>>())?,
            tops: plan.tops.clone(),
            passes: plan.passes.clone(),
            coefs: buffer(&dev, &plan.coefs)?,
            ulay: buffer(&dev, &plan.ulay)?,
            fp8: match &shared_fp8 {
                Some(q) => wrap(&dev, q).ok_or("Metal: no-copy buffer failed")?,
                None => zeros(&dev, fp8_len * 2)?,
            },
            sc8: buffer(&dev, &plan.sc8)?,
            lo8: buffer(&dev, &plan.lo8)?,
            lt8: buffer(&dev, &plan.lt8)?,
            r16: zeros(&dev, plan.fp16_len * 2)?,
            s16: zeros(&dev, plan.fp16_len * 2)?,
            sc16: buffer(&dev, &plan.sc16)?,
            ss16: buffer(&dev, &plan.ss16)?,
            rows16,
            fp16_len: plan.fp16_len,
            mir: buffer(&dev, &plan.mir)?,
            perm: buffer(&dev, &plan.perm)?,
            orb: buffer(&dev, &plan.orb)?,
            lk: buffer(&dev, &plan.lk)?,
            mq: buffer(&dev, &plan.mq)?,
            shared_fp8,
            act_r8: plan.act_r8.clone(),
            rows8,
            shared,
            shared_li,
            entries,
            act_roff: plan.act_roff.clone(),
            unit_terms,
            unit_roots: units.clone(),
            unit_lay: plan.ulay.clone(),
            node_size: plan.nodes.iter().map(|g| g.size).collect(),
            node_top,
            node_vslot: plan.nodes.iter().map(|g| g.vslot).collect(),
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
                if a.packed.is_some() {
                    continue;
                }
                let row = if li && a.regrets.is_empty() { &a.strat_sum } else { &a.regrets };
                r[off..off + row.len()].copy_from_slice(row);
                if let Some(ss) = ss.as_mut() {
                    ss[off..off + a.strat_sum.len()].copy_from_slice(&a.strat_sum);
                }
            }
        }
        if rows16 > 0 {
            // The 16-bit rows: copies (pre-order, at their `roff`).
            // SAFETY: `r16` is a new buffer of ours of `fp16_len` i16s, used by no command yet; this slice is its only
            // reference until the block ends.
            let r = unsafe { slice::<i16>(&mut s.r16, s.fp16_len) };
            // SAFETY: as above, the u16 sums' buffer (`s16`, distinct from `r16`).
            let w = unsafe { slice::<u16>(&mut s.s16, s.fp16_len) };
            plan.gather_fp16_into(&order, r, w);
        }
        if s.shared_fp8.is_none() && fp8_len > 0 {
            // SAFETY: not shared, so `fp8` is a new buffer of ours of `fp8_len` words, used by no command yet; this
            // slice is its only reference until the block ends.
            let w: &mut [i16] = unsafe { slice(&mut s.fp8, fp8_len) };
            let mut k = 0usize;
            for &(node, ..) in &order {
                let Node::Action(a) = node else { continue };
                let off = s.act_roff[k] as usize;
                k += 1;
                if let Some(pk) = a.packed.as_deref() {
                    w[off..off + pk.regrets.len()].copy_from_slice(&pk.regrets);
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
        (self.shared.is_some() || self.shared_li.is_some() || self.entries == 0) && (self.rows8 == 0 || self.shared_fp8.is_some())
    }

    /// Bytes held on the GPU beyond the game's own rows.
    pub fn bytes(&self) -> usize {
        let f32_copies = if self.shared.is_some() || self.shared_li.is_some() { 0 } else { self.entries * if self.li { 4 } else { 8 } };
        let fp8_copies = if self.shared_fp8.is_some() { 0 } else { self.fp8.length() };
        f32_copies
            + fp8_copies
            + if self.rows16 > 0 { self.r16.length() + self.s16.length() + self.sc16.length() + self.ss16.length() } else { 0 }
            + [&self.sc8, &self.lo8, &self.lt8, &self.mir, &self.perm, &self.orb, &self.lk, &self.mq, &self.nodes, &self.topt, &self.vrow, &self.hands, &self.weights, &self.oh, &self.th, &self.loff, &self.seg, &self.unit_list, &self.coefs, &self.ulay]
                .iter()
                .map(|b| b.length())
                .sum::<usize>()
    }

    /// The DCFR parameters of iteration `t` for traverser `trav` (`top`: the top walk).
    fn params(&self, t: u32, trav: u32, top: bool) -> Params {
        let gamma = crate::solver::averaging::factor(t, self.averaging);
        let t = t as f64;
        let prev = t - 1.0;
        let pos = if prev > 0.0 { let q = prev * prev.sqrt(); (q / (q + 1.0)) as f32 } else { 0.0 };
        let neg = if prev > 0.0 && !self.li { 0.5 } else { 0.0 };
        Params { trav, n0: self.n[0], n1: self.n[1], pos, neg, gamma, top: top as u32, first: 0 }
    }

    /// An encoder on `cb` with the walk's pipeline and every buffer bound.
    fn encoder(&self, cb: &ProtocolObject<dyn MTLCommandBuffer>) -> Retained<ProtocolObject<dyn MTLComputeCommandEncoder>> {
        let enc = cb.computeCommandEncoder().expect("Metal encoder");
        enc.setComputePipelineState(&self.walk);
        let bufs = [
            &self.nodes, &self.topt, &self.regrets, &self.ssum, &self.vrow, &self.hands, &self.weights, &self.oh, &self.th, &self.loff, &self.seg,
            &self.unit_list, &self.coefs, &self.ulay, &self.fp8, &self.sc8, &self.lo8, &self.lt8, &self.mir, &self.perm, &self.orb,
            &self.lk,
            &self.r16, &self.s16, &self.sc16, &self.ss16, &self.mq,
        ];
        for (i, b) in bufs.into_iter().enumerate() {
            // SAFETY: binds a live buffer of ours at offset 0 to slot `i + 1`; the kernel reads within the lengths the
            // flattening gave each buffer (node indices < nodes, row offsets + rows < entries, value slots < slots).
            unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, i + 1) };
        }
        enc
    }

    /// Encodes one pass: the first `units` units of the dispatch order, then (`top`) the upper walks, pass by pass.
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
            for &(a, b) in &self.passes {
                params(&Params { first: a, ..self.params(t, trav, true) });
                enc.dispatchThreadgroups_threadsPerThreadgroup(MTLSize { width: (b - a) as usize, height: 1, depth: 1 }, tgs);
            }
        }
    }

    /// The value slots the last pass of a step must write: the first `units` units' roots in the dispatch order and
    /// (`top`) the tree's root.
    fn must_write(&self, units: usize, top: bool) -> Vec<usize> {
        let roots = self.unit_roots[..units].iter().map(|&u| self.node_vslot[u as usize] as usize);
        roots.chain((top && !self.single).then(|| self.node_vslot[0] as usize)).collect()
    }

    /// Marks those slots before a step (`crate::gpu_fault`).
    fn mark_unwritten(&mut self, units: usize, top: bool) {
        let (slots, maxh, len) = (self.must_write(units, top), self.maxh, self.vrow.length() / 4);
        // SAFETY: `vrow` is our own shared buffer (never an arena), viewed at its whole length; called before a step is
        // committed and after the one before it was waited for, so no command runs while the slice lives.
        let rows: &mut [f32] = unsafe { slice(&mut self.vrow, len) };
        for s in slots {
            rows[s * maxh..(s + 1) * maxh].fill(crate::gpu_fault::UNWRITTEN);
        }
    }

    /// Checks them after it, for the traverser `trav` of its last pass.
    fn check_written(&self, units: usize, top: bool, trav: usize) -> Result<(), Error> {
        let rows = self.value_slots();
        self.must_write(units, top).into_iter().try_for_each(|s| {
            crate::gpu_fault::written(&rows[s * self.maxh..][..self.n[trav] as usize], "the subtrees' values")
        })
    }

    /// Seconds one step's marks and check take (the timing test's figure).
    #[cfg(test)]
    pub(crate) fn mark_seconds(&mut self) -> f64 {
        let t = std::time::Instant::now();
        self.mark_unwritten(self.cut.units, true);
        let _ = std::hint::black_box(self.check_written(self.cut.units, true, 1));
        // The check stops at the first mark: read every slot, as a good step's check does.
        let rows = self.value_slots();
        let n: usize = self.must_write(self.cut.units, true).iter().map(|&s| rows[s * self.maxh..][..self.maxh].iter().filter(|x| x.is_finite()).count()).sum();
        std::hint::black_box(n);
        t.elapsed().as_secs_f64()
    }

    /// `count` iterations in one command buffer, [`crate::gpu_commands::MOST_IN_A_COMMAND`] at most ([`crate::gpu_commands::in_commands`]). An error (a command failed, or left no trace of having run:
    /// `crate::gpu_fault`) leaves the rows unusable.
    pub fn iterate(&mut self, count: u32) -> Result<(), Error> {
        if count == 0 {
            return Ok(());
        }
        debug_assert!(count <= crate::gpu_commands::MOST_IN_A_COMMAND, "{count} iterations in one command: gpu_commands::in_commands");
        self.mark_unwritten(self.cut.units, true);
        let cb = command_buffer(&self.queue)?;
        let enc = self.encoder(&cb);
        for _ in 0..count {
            self.iteration += 1;
            for trav in 0..2u32 {
                self.encode_pass(&enc, self.iteration, trav, self.cut.units, true);
            }
        }
        enc.endEncoding();
        commit(cb).wait()?;
        self.check_written(self.cut.units, true, 1)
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
    pub(crate) fn set_unit_order(&mut self, order: &[usize]) -> Result<(), Error> {
        assert!(order.len() == self.unit_roots.len(), "a permutation of the units");
        let roots: Vec<u32> = order.iter().map(|&i| self.unit_roots[i]).collect();
        let lay: Vec<u32> = order.iter().map(|&i| self.unit_lay[i]).collect();
        let terms: Vec<usize> = order.iter().map(|&i| self.unit_terms[i]).collect();
        self.unit_list = buffer(&self._dev, &roots.iter().chain(&self.tops).copied().collect::<Vec<u32>>())?;
        self.ulay = buffer(&self._dev, &lay)?;
        (self.unit_roots, self.unit_lay, self.unit_terms) = (roots, lay, terms);
        Ok(())
    }

    /// Starts traverser `trav`'s pass of iteration `t` over the first `units` units of the dispatch order (committed,
    /// not waited for, no top walk); the caller walks the others and the top tree on the CPU (`crate::gpu_split`).
    pub(crate) fn split_units_start(&mut self, t: u32, trav: u32, units: usize) -> Result<Submitted, Error> {
        self.mark_unwritten(units, false);
        let cb = command_buffer(&self.queue)?;
        let enc = self.encoder(&cb);
        self.encode_pass(&enc, t, trav, units, false);
        enc.endEncoding();
        Ok(commit(cb))
    }

    /// Waits for a pass `split_units_start` committed, and checks that it ran.
    pub(crate) fn split_wait(&self, mut pass: Submitted, trav: u32, units: usize) -> Result<(), Error> {
        pass.wait()?;
        self.check_written(units, false, trav as usize)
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
        (self.shared.is_some() || (self.li && (self.shared_li.is_some() || self.entries == 0))) && (self.rows8 == 0 || self.shared_fp8.is_some())
    }

    /// The game's rows of the decisions `which` marks (pre-order; `None`: all) into the GPU's buffers where they are
    /// copies (a shared arena is the game's already), and every marked 8-bit row's scale (which lives in the node):
    /// the CPU+GPU split, after the CPU updated rows the GPU reads or will walk. Only between passes.
    pub(crate) fn load_from_game(&mut self, game: &Game, which: Option<&[bool]>) {
        let (rb, sb) = match (&self.shared, &self.shared_li) {
            (Some([r, s]), _) => (r.ptr() as usize, s.ptr() as usize),
            (None, Some(r)) => (r.ptr() as usize, 0),
            _ => (0, 0),
        };
        let qb = self.shared_fp8.as_ref().map_or(0, |b| b.ptr() as usize);
        let (rlen, slen, qlen) = (self.regrets.length() / 4, self.ssum.length() / 4, self.fp8.length() / 2);
        // SAFETY: (this view and the three below) our own buffers' whole lengths, aligned for their types; no command runs
        // between passes (each pass is waited for); `&mut self` keeps every other view of them out; where a buffer
        // wraps a game arena, its rows are skipped (their placement is the buffer's), so the game's rows read here are
        // never the floats written.
        let regrets: &mut [f32] = unsafe { slice(&mut self.regrets, rlen) };
        // SAFETY: as above.
        let ssum: &mut [f32] = unsafe { slice(&mut self.ssum, slen) };
        // SAFETY: as above.
        let fp8: &mut [i16] = unsafe { slice(&mut self.fp8, qlen) };
        // SAFETY: as above (`sc8` is never an arena).
        let sc8: &mut [f32] = unsafe { slice(&mut self.sc8, self.rows8) };
        let n16 = if self.rows16 > 0 { self.fp16_len } else { 0 };
        // SAFETY: as above (the 16-bit rows' and scales' buffers are never arenas).
        let r16: &mut [i16] = unsafe { slice(&mut self.r16, n16) };
        // SAFETY: as above.
        let s16: &mut [u16] = unsafe { slice(&mut self.s16, n16) };
        // SAFETY: as above.
        let sc16: &mut [f32] = unsafe { slice(&mut self.sc16, self.rows16) };
        // SAFETY: as above.
        let ss16: &mut [f32] = unsafe { slice(&mut self.ss16, self.rows16) };
        let mut stack: Vec<&Node> = vec![&game.root];
        let (mut k, mut v) = (0usize, 0usize);
        while let Some(node) = stack.pop() {
            let marked = which.is_none_or(|w| w[v]);
            v += 1;
            match node {
                Node::Action(a) => {
                    let off = self.act_roff[k] as usize;
                    let r8 = self.act_r8[k];
                    k += 1;
                    if marked {
                        if let Some(pk) = a.packed.as_deref().filter(|pk| !pk.is_fp8()) {
                            let m = pk.regrets.len();
                            r16[off..off + m].copy_from_slice(&pk.regrets);
                            s16[off..off + m].copy_from_slice(&pk.strat);
                            sc16[r8 as usize] = pk.regret_scale;
                            ss16[r8 as usize] = pk.strat_scale;
                        } else if let Some(pk) = a.packed.as_deref() {
                            sc8[r8 as usize] = pk.regret_scale;
                            if pk.regrets.placement() != Some((qb, off)) {
                                fp8[off..off + pk.regrets.len()].copy_from_slice(&pk.regrets);
                            }
                        } else {
                            let row = if self.li && a.regrets.is_empty() { &a.strat_sum } else { &a.regrets };
                            if row.placement() != Some((rb, off)) {
                                regrets[off..off + row.len()].copy_from_slice(row);
                            }
                            if !self.li && a.strat_sum.placement() != Some((sb, off)) {
                                ssum[off..off + a.strat_sum.len()].copy_from_slice(&a.strat_sum);
                            }
                        }
                    }
                    stack.extend(a.children.iter().rev());
                }
                Node::Chance(c) => stack.extend(c.children().iter().rev()),
                _ => {}
            }
        }
    }

    /// The regrets, sums and iteration count back into `game` (the game this solver was built from).
    pub fn write_back(&self, game: &mut Game) {
        self.write_back_keeping(game, None)
    }

    /// `write_back`, but the rows of the nodes `cpu_owned` marks (pre-order) stay as the game has them: the CPU+GPU
    /// split's rows the CPU updates (its units and the top tree), which the GPU's copies and scale buffer do not have.
    pub(crate) fn write_back_keeping(&self, game: &mut Game, cpu_owned: Option<&[bool]>) {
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
        // SAFETY: `sc8` is our own buffer (never an arena) of one f32 per 8-bit row (`rows8`); the command buffers have
        // finished (`iterate` waits), so nothing writes it while this slice lives.
        let sc8: &[f32] = unsafe { std::slice::from_raw_parts(self.sc8.contents().as_ptr() as *const f32, self.rows8) };
        let n16 = if self.rows16 > 0 { self.fp16_len } else { 0 };
        // SAFETY: (this view and the three below) our own buffers (never arenas) of `fp16_len` i16s / u16s and `rows16`
        // f32s (0 without 16-bit rows); the command buffers have finished (`iterate` waits), so nothing writes them
        // while the slices live.
        let r16: &[i16] = unsafe { std::slice::from_raw_parts(self.r16.contents().as_ptr() as *const i16, n16) };
        // SAFETY: as above.
        let s16: &[u16] = unsafe { std::slice::from_raw_parts(self.s16.contents().as_ptr() as *const u16, n16) };
        // SAFETY: as above.
        let sc16: &[f32] = unsafe { std::slice::from_raw_parts(self.sc16.contents().as_ptr() as *const f32, self.rows16) };
        // SAFETY: as above.
        let ss16: &[f32] = unsafe { std::slice::from_raw_parts(self.ss16.contents().as_ptr() as *const f32, self.rows16) };
        let qb = self.shared_fp8.as_ref().map_or(0, |b| b.ptr() as usize);
        let (qbase, qlen) = (self.fp8.contents().as_ptr() as *const i16, self.fp8.length() / 2);
        let qrow = |off: usize, m: usize| -> &[i16] {
            assert!(off + m <= qlen, "GPU row out of range");
            // SAFETY: `off + m <= qlen`, the words the buffer holds (asserted); the command buffers have finished, and a
            // row the game owns in the shared arena is skipped below, so nothing writes these words while read.
            unsafe { std::slice::from_raw_parts(qbase.wrapping_add(off), m) }
        };
        let mut stack: Vec<&mut Node> = vec![&mut game.root];
        let (mut k, mut v) = (0usize, 0usize);
        while let Some(node) = stack.pop() {
            // Popped in pre-order (children pushed in reverse), so `v` is the node's pre-order index.
            let owned = cpu_owned.is_some_and(|o| o[v]);
            v += 1;
            match node {
                Node::Action(a) => {
                    let off = self.act_roff[k] as usize;
                    let r8 = self.act_r8[k];
                    k += 1;
                    if owned {
                        // The CPU's row (the split): the game has it.
                    } else if let Some(pk) = a.packed.as_deref_mut().filter(|pk| !pk.is_fp8()) {
                        // A 16-bit row: the GPU's copies and both scales.
                        let m = pk.regrets.len();
                        pk.regrets.copy_from_slice(&r16[off..off + m]);
                        pk.strat.copy_from_slice(&s16[off..off + m]);
                        pk.regret_scale = sc16[r8 as usize];
                        pk.strat_scale = ss16[r8 as usize];
                    } else if let Some(pk) = a.packed.as_deref_mut() {
                        // A shared row is the GPU's already; a row the game replaced since (or every row, when copied)
                        // gets the GPU's words. The scale lives in the node: always copied.
                        if pk.regrets.placement() != Some((qb, off)) {
                            let m = pk.regrets.len();
                            pk.regrets.copy_from_slice(qrow(off, m));
                        }
                        pk.regret_scale = sc8[r8 as usize];
                    } else if self.li {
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

    /// Whether this solver runs the last-iterate mode (DCFR+ without sums: low_memory, the compact storage).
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
    use std::cell::{Cell, RefCell};

    /// A change to a plan, made once.
    type Tamper = Box<dyn FnOnce(&mut Plan)>;

    thread_local! {
        /// Skip the bounds check (`build`): the path before reduced trees were checked, for the same-bits test.
        pub(super) static UNCHECKED: Cell<bool> = const { Cell::new(false) };
        /// A change to the next plan `build` makes (one entry out of range), taken by that build.
        static TAMPER: RefCell<Option<Tamper>> = RefCell::new(None);
    }

    pub(super) fn tamper(mut plan: Plan) -> Plan {
        if let Some(f) = TAMPER.with(|t| t.borrow_mut().take()) {
            f(&mut plan);
        }
        plan
    }

    fn reduced_game(board: &str, li: bool) -> Game {
        let flop = board.len() == 6;
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: if flop { 80.0 } else { 150.0 }, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
        let build = || Game::with_options(cfg.clone(), [&r, &r], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap();
        let g = if li {
            let mut g = crate::tree::build_without_sums(build);
            g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        } else {
            build()
        };
        assert!(g.is_isomorphic(), "{board}: not a reduced tree");
        g
    }

    /// A reduced tree's plan with one orbit, permutation or mirror entry out of range is refused by the bounds check
    /// before any buffer is made or any command runs (before 2026-12-22 the native Metal kernel skipped the check for
    /// reduced trees and launched them unchecked: the shader would have read past `MRrow`, `orb`, `perm` or `mir`).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn reduced_plans_with_bad_mirror_tables_are_refused_before_launch() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        use crate::subtree_plan::{ACTION, CHANCE};
        fn masked(p: &Plan) -> Option<usize> {
            p.nodes.iter().position(|g| g.kp & 15 == ACTION && g.lc & 63 != 0)
        }
        fn listed(p: &Plan) -> Option<usize> {
            p.nodes.iter().position(|g| g.kp & 15 == CHANCE && g.lc & 0xFF_FFFF != 0)
        }
        // The first mirror list with an entry: its start.
        fn entry(p: &Plan) -> Option<usize> {
            let v = listed(p)?;
            let ms = (p.nodes[v].lc & 0xFF_FFFF) as usize - 1;
            (p.mir[ms] > 0).then_some(ms + 1)
        }
        type Breaker = fn(&mut Plan) -> bool;
        // A dead-card river's mirror (pair 6, the identity row), if the plan has one.
        fn identity(p: &Plan) -> Option<usize> {
            let pair = crate::tree::IDENTITY_PAIR as u32;
            p.nodes
                .iter()
                .filter(|g| g.kp & 15 == CHANCE && g.lc & 0xFF_FFFF != 0)
                .find_map(|g| {
                    let ms = (g.lc & 0xFF_FFFF) as usize - 1;
                    (ms + 1..ms + 1 + p.mir[ms] as usize).find(|&e| (p.mir[e] >> 8) & 255 == pair)
                })
        }
        let cases: [(&str, Breaker); 10] = [
            ("an orbit entry past the row", |p| {
                if masked(p).is_none() || p.orb.is_empty() {
                    return false;
                }
                let i = p.orb.len() - 1;
                p.orb[i] = p.maxh as u32;
                true
            }),
            ("an orbit table too short for a decision's mask", |p| {
                if masked(p).is_none() {
                    return false;
                }
                p.orb.truncate(64 * p.maxh);
                true
            }),
            ("a suit permutation entry past the row", |p| {
                if listed(p).is_none() {
                    return false;
                }
                p.perm[0] = p.maxh as u32;
                true
            }),
            ("a permutation table too short", |p| {
                if listed(p).is_none() {
                    return false;
                }
                p.perm.truncate(6 * p.maxh);
                true
            }),
            (
                "a permutation table of the six suit swaps only (no identity row)",
                |p| {
                    if identity(p).is_none() {
                        return false;
                    }
                    p.perm.truncate(2 * 6 * p.maxh);
                    true
                },
            ),
            ("an identity row entry past the row", |p| {
                if identity(p).is_none() {
                    return false;
                }
                p.perm[(crate::subtree_plan::PERM_ROWS + crate::tree::IDENTITY_PAIR as usize)
                    * p.maxh] = p.maxh as u32;
                true
            }),
            ("a mirror list past the table", |p| {
                let Some(v) = listed(p) else { return false };
                p.nodes[v].lc = (p.nodes[v].lc & !0xFF_FFFF) | (p.mir.len() as u32 + 1);
                true
            }),
            ("a mirror list's count past the table", |p| {
                let Some(v) = listed(p) else { return false };
                let ms = (p.nodes[v].lc & 0xFF_FFFF) as usize - 1;
                p.mir[ms] = p.mir.len() as u32;
                true
            }),
            ("a mirror entry's suit pair", |p| {
                let Some(e) = entry(p) else { return false };
                p.mir[e] = (p.mir[e] & !0xFF00) | ((crate::subtree_plan::PERM_ROWS as u32) << 8);
                true
            }),
            ("a mirror entry's card", |p| {
                let Some(e) = entry(p) else { return false };
                p.mir[e] = (p.mir[e] & 0xFFFF) | (52 << 16);
                true
            }),
        ];
        // A reduced turn (orbits and mirror lists), on f32 and low_memory rows, a paired flop, and a turn with
        // dead-card rivers (identity mirrors).
        let mut seen = [false; 10];
        let reduced_game = |board: &str, li: bool| match board.strip_prefix("dead ") {
            Some(b) => crate::gpu_dead_rivers_tests::dead_game(b, li, true),
            None => reduced_game(board, li),
        };
        for (board, li) in [
            ("Kh9h5d2d", false),
            ("Kh9h5d2d", true),
            ("7c7dAh", false),
            ("dead Ks7d2c4h", false),
        ] {
            // The unbroken plan builds (and passes the check).
            SubtreeSolver::with_options(&mut reduced_game(board, li), false, Some(5)).unwrap_or_else(|e| panic!("{board} li {li}: {e}"));
            for (k, (what, f)) in cases.iter().enumerate() {
                let broke = std::rc::Rc::new(Cell::new(false));
                let (b, f) = (broke.clone(), *f);
                TAMPER.with(|t| *t.borrow_mut() = Some(Box::new(move |p: &mut Plan| b.set(f(p)))));
                let r = SubtreeSolver::with_options(&mut reduced_game(board, li), false, Some(5));
                TAMPER.with(|t| t.borrow_mut().take());
                if !broke.get() {
                    continue;
                }
                seen[k] = true;
                match r {
                    Ok(_) => panic!("{board} li {li}: {what}: a broken plan was accepted"),
                    Err(e) => assert!(e.to_string().contains("kernel's bounds"), "{board} li {li}: {what}: refused for another reason: {e}"),
                }
            }
        }
        for (k, (what, _)) in cases.iter().enumerate() {
            assert!(seen[k], "{what}: nothing to break in any plan");
        }
    }

    /// The check reads the plan only: a reduced tree solved with it gives the same bits as without it (the path before),
    /// regrets and strategy sums after 30 iterations, on f32 and low_memory rows, a turn and a flop.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn checked_reduced_runs_give_the_same_bits() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        for (board, li) in [("Kh9h5d2d", false), ("Kh9h5d2d", true), ("7c7dAh", false)] {
            let run = |unchecked: bool| {
                UNCHECKED.set(unchecked);
                let mut g = reduced_game(board, li);
                let s = SubtreeSolver::with_options(&mut g, false, Some(5));
                UNCHECKED.set(false);
                let mut s = s.unwrap();
                s.iterate(30).unwrap();
                s.finish(&mut g);
                let Node::Action(a) = &g.root else { panic!("{board}: the root is no decision") };
                let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                (bits(&a.regrets), bits(&a.strat_sum), g.exploitability_fast().0.to_bits())
            };
            assert!(run(false) == run(true), "{board} li {li}: the checked run differs");
        }
    }

    /// The tiered cut (`with_tiers`, `new`'s) changes no bit against the one top walk: a river, turns, a
    /// reduced tree, f32 and low_memory. To run on a Mac (MAC_CHECKS.md).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn tiers_keep_the_bits() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let mut tiered = 0;
        type Make = Box<dyn Fn() -> Game>;
        let mut makes: Vec<(String, Make)> = vec![];
        for (board, li) in [("Kh9h5d2d", false), ("Kh9h5d2d", true), ("7c7dAh", false)] {
            makes.push((format!("{board} li {li}"), Box::new(move || reduced_game(board, li))));
        }
        // Marginal bunching, the default where the folds are known: every storage, a reduced turn, ICM, a nodelock.
        for s in crate::bunching_spots::spots(false) {
            makes.push((format!("marginal bunching, {}", s.name), Box::new(move || s.make(true))));
        }
        for (what, make) in &makes {
            let run = |cores: Option<usize>| {
                let mut g = make();
                let mut s = match cores {
                    Some(n) => SubtreeSolver::with_tiers(&mut g, n),
                    None => SubtreeSolver::with_options(&mut g, false, Some(8)),
                }
                .unwrap();
                let walks = s.cut().walks.len();
                s.iterate(30).unwrap();
                s.iterate(5).unwrap();
                s.finish(&mut g);
                let mut bits: Vec<u32> = vec![];
                let mut st = vec![&g.root];
                while let Some(n) = st.pop() {
                    match n {
                        Node::Action(a) => {
                            bits.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                            if let Some(p) = a.packed.as_deref() {
                                // (The packed rows of 16 bits and of compact, decoded.)
                                let mut row = vec![0f32; a.actions.len() * g.t.hands[a.player].len()];
                                p.load_regrets(&mut row);
                                bits.extend(row.iter().map(|x| x.to_bits()));
                            }
                            st.extend(a.children.iter());
                        }
                        Node::Chance(c) => st.extend(c.built_children().iter()),
                        _ => {}
                    }
                }
                (bits, walks)
            };
            let (want, _) = run(None);
            for cores in [1, 14, 256] {
                let (got, walks) = run(Some(cores));
                tiered += (walks > 1) as u32;
                assert!(want == got, "{what}, cores {cores}: the tiered cut changed the bits");
            }
        }
        assert!(tiered > 0, "no cut had tiers: the test tests nothing");
    }

    /// The reduced (suit-isomorphic) tree on the subtree kernel (the owner 2026-12-20: "let gpu have these savings too"):
    /// solved as it is, left-out cards read through their twins (`Plan::mir`) as the CPU does, it tracks the CPU's
    /// reduced solve, the CPU's full solve and the expanded GPU solve (exploitability and EVs within 0.2 % of the pot)
    /// and holds less GPU memory. Paired rainbow and trips flops, a paired flop of other ranks, two-tone turns; f32 and
    /// low_memory; one unit, a few and the best cut (chance nodes in the units and in the top tree).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn reduced_trees_match_the_cpu_and_the_full_tree() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        use crate::solver::BuildOptions;
        let make = |board: &str, isomorphic: bool, li: bool| {
            let flop = board.len() == 6;
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: if flop { 80.0 } else { 150.0 }, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
            let build = || Game::with_options(cfg.clone(), [&r, &r], BuildOptions { compressed: false, isomorphic }).unwrap();
            if li {
                let mut g = crate::tree::build_without_sums(build);
                g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
                g
            } else {
                build()
            }
        };
        for board in ["7c7dAh", "7c7d7h", "KsKd5h", "Kh9h5d2d", "Ah9h5d2d"] {
            for li in [false, true] {
                let mut cpu_red = make(board, true, li);
                let mut cpu_full = make(board, false, li);
                // The path before: the full tree built as such (what postflop_solve built for the GPU).
                let mut full = make(board, false, li);
                let mut t = SubtreeSolver::new(&mut full).unwrap();
                let fb = t.bytes();
                let cpu_best = if li {
                    Some(crate::li_best(&mut cpu_red, |g, n| (0..n).for_each(|_| g.iterate())))
                } else {
                    for _ in 0..40 {
                        cpu_red.iterate();
                        cpu_full.iterate();
                    }
                    t.iterate(40).unwrap();
                    None
                };
                t.finish(&mut full);
                for units in [Some(1), Some(5), None] {
                    let mut g = make(board, true, li);
                    let mut s = SubtreeSolver::with_options(&mut g, true, units).unwrap();
                    assert!(g.is_isomorphic(), "{board}: expanded");
                    let rb = s.bytes();
                    eprintln!("{board} li {li} units {units:?}: bytes reduced {rb} vs full {fb}");
                    assert!(rb < fb, "{board} li {li}: {rb} vs {fb}");
                    if let Some((cb, cl)) = cpu_best {
                        // The last iterate: the best of the checkpoints (`crate::li_best`).
                        let (gb, gl) = crate::li_best(&mut g, |g, n| {
                            crate::gpu_commands::in_commands(n, |n| s.iterate(n)).unwrap();
                            s.sync_strategy_sums(g);
                            g.park_last_iterate();
                        });
                        s.finish(&mut g);
                        eprintln!("  best exploitability: GPU reduced {gb:.5}, CPU reduced {cb:.5}");
                        assert!(gb <= 1.5 * cb + 2e-4 * cpu_red.cfg.pot, "{board} units {units:?}: GPU reduced best {gb} vs CPU best {cb}");
                        let (vg, vc) = (g.ev_fast(), cpu_red.ev_fast());
                        assert!((0..2).all(|p| (vg[p] - vc[p]).abs() <= gl + cl), "{board} units {units:?}: EV {vg:?} vs {vc:?}");
                        continue;
                    }
                    s.iterate(40).unwrap();
                    s.finish(&mut g);
                    for (name, x) in [("CPU reduced", &cpu_red), ("CPU full", &cpu_full), ("GPU full", &full)] {
                        match crate::gpu_answer_agrees(&g, x) {
                            Ok(w) => eprintln!("  vs {name}: {w}"),
                            Err(w) => panic!("{board} units {units:?}: GPU reduced vs {name}: {w}"),
                        }
                    }
                }
            }
        }
    }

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
        s.iterate(25).unwrap();
        s.iterate(35).unwrap();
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
            crate::gpu_commands::in_commands(60, |n| o.iterate(n)).unwrap();
            o.finish(&mut old).unwrap();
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
                    crate::gpu_commands::in_commands(iters, |n| s.iterate(n)).unwrap();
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
            crate::gpu_commands::in_commands(ITERS / 2, |n| s.iterate(n)).unwrap();
            s.sync_strategy_sums(&mut g);
            let mid = g.exploitability_per_player();
            assert!(mid[0].is_finite() && mid[1].is_finite());
            crate::gpu_commands::in_commands(ITERS / 2, |n| s.iterate(n)).unwrap();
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
            crate::gpu_commands::in_commands(ITERS / 2, |n| s.iterate(n)).unwrap();
            s.sync_strategy_sums(&mut g);
            assert!(g.exploitability_fast().0.is_finite());
            crate::gpu_commands::in_commands(ITERS / 2, |n| s.iterate(n)).unwrap();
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
            crate::gpu_commands::in_commands(iters, |n| s.iterate(n)).unwrap();
            s.finish(&mut g).unwrap();
        } else {
            let mut s = SubtreeSolver::with_options(&mut g, true, Some(units)).unwrap();
            eprintln!("{:?}", s.cut());
            crate::gpu_commands::in_commands(iters, |n| s.iterate(n)).unwrap();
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

    /// Marginal bunching on the subtree kernel against the CPU, every storage (`bunching_spots`).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_matches_the_cpu_kernel_with_marginal_bunching() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        crate::bunching_spots::agrees_with_the_cpu(&crate::bunching_spots::spots(true), &mut |g, iters| {
            let mut s = SubtreeSolver::new(g)?;
            crate::gpu_commands::in_commands(iters, |n| s.iterate(n))?;
            s.finish(g);
            Ok(())
        });
    }

    /// The kernel compiles for every storage, with and without bunching, on a rainbow and a reduced turn. CI's macOS job runs this: no
    /// other job compiles it.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_kernel_compiles() {
        let Some(dev) = MTLCreateSystemDefaultDevice() else {
            assert!(!theta_runtime::environment::GPU_TEST.on(), "THETA_GPU_TEST=1 and no Metal device");
            return;
        };
        for s in crate::bunching_spots::spots(false) {
            for bunched in [false, true] {
                SubtreeSolver::new(&mut s.make(bunched)).unwrap_or_else(|e| panic!("{}, bunching {bunched}: {e}", s.name));
                println!("subtree kernel compiled on {}: {}, bunching {bunched}", dev.name(), s.name);
            }
        }
    }

    /// 16-bit rows of every spot of `bunching_spots`: suit twins play alike in what the kernel gives back.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_16bit_suit_twins_stay_alike_on_every_spot() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        crate::bunching_spots::sixteen_bit_twins_stay_alike(true, &mut |g, iters| {
            let mut s = SubtreeSolver::new(g)?;
            crate::gpu_commands::in_commands(iters, |n| s.iterate(n))?;
            s.finish(g);
            Ok(())
        });
    }

    /// Their codes are the CPU's from the same rows: rounded at the first twin's place, with the tiers and without.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_16bit_codes_are_the_cpus() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        // (An explicit unit target: one top walk, no tiers.)
        for units in [None, Some(48)] {
            crate::bunching_spots::sixteen_bit_codes_are_the_cpus(true, &mut crate::bunching_spots::exact_division, &mut |g| {
                let mut s = SubtreeSolver::with_options(g, false, units)?;
                s.iterate(1)?;
                s.finish(g);
                Ok(())
            });
        }
    }

    /// Rounding at the second twin's place is caught, though twins get one code.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_16bit_rounding_at_the_second_twin_is_caught() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let said = std::panic::catch_unwind(|| {
            crate::bunching_spots::sixteen_bit_codes_are_the_cpus(false, &mut crate::bunching_spots::exact_division, &mut |g| {
                TAMPER.with(|t| *t.borrow_mut() = Some(Box::new(crate::bunching_spots::round_at_the_second_twin)));
                let mut s = SubtreeSolver::new(g)?;
                s.iterate(1)?;
                s.finish(g);
                assert_eq!(g.check_twin_codes(), Ok(()));
                Ok(())
            })
        });
        assert!(said.unwrap_err().downcast::<String>().unwrap().contains("however the sum is added up"));
    }

    /// A device that treats suit twins each on its own (every hand its own first twin) is an error when the rows come back.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_16bit_twins_that_come_back_apart_are_an_error() {
        use crate::gpu_kernel::{Family, GpuRun};
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        for broken in [false, true] {
            let mut g = crate::bunching_spots::spots(false).into_iter().find(|s| s.name == "two-tone turn 16bit").unwrap().make(false);
            if broken {
                let own: Tamper = Box::new(|p| {
                    let maxh = p.maxh;
                    p.orb.iter_mut().enumerate().for_each(|(i, x)| *x = (i % maxh) as u32);
                });
                TAMPER.with(|t| *t.borrow_mut() = Some(own));
            }
            let mut run = GpuRun::start_with(&mut g, Family::Metal).unwrap();
            run.iterate(5).unwrap();
            for back in [run.sync_strategy_sums(&mut g), run.write_back(&mut g), run.finish(&mut g)] {
                assert_eq!(back.is_err(), broken);
                assert!(back.err().is_none_or(|e| e.to_string().contains("suit twins")));
            }
        }
    }

    /// The compact storage (DCFR+ last iterate, 8-bit river rows encoded in the kernel) on the subtree kernel tracks
    /// the CPU kernel as closely as the breadth-first GPU path's test requires (`gpu::tests::
    /// gpu_compact_matches_the_cpu_kernel`'s bars: exploitability, EVs within the epsilon-equilibrium bound, action
    /// frequencies against the CPU's own rounding noise), river and turn, with every set of compact levers (trimmed
    /// rows read in place through `lt8`, shared rivers built for good), the scales read back between chunks.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_compact_matches_the_cpu_kernel() {
        use crate::gpu::tests::{answer, li_game_rounded, li_game_with, regrets_of, strategy_gap};
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        const ITERS: u32 = 200;
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
            let mut other = li_game_rounded(board, true);
            for _ in 0..ITERS {
                other.iterate();
            }
            for levers in crate::tree::CompactLevers::ALL {
                let (mut cpu, mut g) = (li_game_with(board, true, levers), li_game_with(board, true, levers));
                for _ in 0..ITERS {
                    cpu.iterate();
                }
                let mut s = SubtreeSolver::new(&mut g).unwrap();
                assert!(s.is_last_iterate() && s.rows8 > 0, "{board}");
                crate::gpu_commands::in_commands(ITERS / 2, |n| s.iterate(n)).unwrap();
                s.sync_strategy_sums(&mut g);
                assert!(g.exploitability_fast().0.is_finite());
                crate::gpu_commands::in_commands(ITERS / 2, |n| s.iterate(n)).unwrap();
                s.finish(&mut g);
                assert_eq!(g.iteration, ITERS);
                let (rg, rows8) = regrets_of(&g);
                assert!(rows8 > 0 && rg.iter().all(|&x| x >= 0.0 && x.is_finite()), "{board}: 8-bit rows {rows8}");
                let ((eo, _), (ec, vc), (eg, vg)) = (answer(&other), answer(&cpu), answer(&g));
                let (ref_gap, gap) = (strategy_gap(&cpu, &other), strategy_gap(&cpu, &g));
                println!(
                    "{board} {levers:?}: compact exploitability CPU {ec:.5}, other rounding {eo:.5}, subtree {eg:.5}; EV OOP {:.5} / {:.5}; \
                     action frequencies CPU-vs-other {ref_gap:.3} points, subtree-vs-CPU {gap:.3}",
                    vc[0], vg[0]
                );
                assert!((ec - eg).abs() <= 2.0 * (ec - eo).abs() + 0.25 * ec + 0.02, "{board}: exploitability {ec} vs {eg} (other rounding {eo})");
                for p in 0..2 {
                    assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?} (exploitability {ec} + {eg})");
                }
                assert!(gap <= 2.0 * ref_gap + 1.0, "{board}: action frequencies differ by {gap} points (other rounding {ref_gap})");
            }
        }
    }

    /// The compact storage on the subtree kernel gives the same bits for every cut and every repeat (the race detector
    /// for the 8-bit encoder's byte writes and its scale), over the game's arenas and over copies.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_compact_is_bit_identical_across_cuts_and_runs() {
        use crate::gpu::tests::li_game;
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        fn bits(n: &Node, out: &mut Vec<u32>) {
            match n {
                Node::Action(a) => {
                    match a.packed.as_deref() {
                        Some(pk) => {
                            out.extend(pk.regrets.iter().map(|&w| w as u16 as u32));
                            out.push(pk.regret_scale.to_bits());
                        }
                        None => out.extend(a.regrets.iter().map(|x| x.to_bits())),
                    }
                    a.children.iter().for_each(|c| bits(c, out));
                }
                Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| bits(x, out))),
                _ => {}
            }
        }
        for (board, iters) in [("Ks 7d 2c 5h 9s", 40), ("Ks 7d 2c 5h", 8)] {
            let mut first: Option<Vec<u32>> = None;
            for units in [1, 4, 48] {
                for share in [true, false] {
                    let mut g = li_game(board, true);
                    let mut s = SubtreeSolver::with_options(&mut g, share, Some(units)).unwrap();
                    crate::gpu_commands::in_commands(iters, |n| s.iterate(n)).unwrap();
                    s.finish(&mut g);
                    let mut b = vec![];
                    bits(&g.root, &mut b);
                    assert!(b.iter().any(|&x| x != 0));
                    match &first {
                        None => first = Some(b),
                        Some(f) => assert!(f == &b, "{board}: units {units}, share {share} gave other bits"),
                    }
                }
            }
        }
    }
}

/// The 16-bit storage on the subtree kernel (2026-12-21): its rounding helpers against the CPU's bits, and solves
/// against a CPU 16-bit solve.
#[cfg(test)]
mod tests16 {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::{Packed, TreeConfig};
    use objc2_metal::{MTLCommandBuffer, MTLCommandEncoder, MTLComputeCommandEncoder, MTLCreateSystemDefaultDevice};

    /// One thread per row: the row's scales (the largest |regret|, the largest sum), then every entry through
    /// `code16r` / `code16s` with the seeds `encode16` takes. `desc`: (first entry, entries) per row; `flags` bit 0:
    /// regrets stochastic, bit 1: sums stochastic.
    const ENC16: &str = r#"
kernel void enc16_rows(device const float *src [[buffer(0)]], device const uint2 *desc [[buffer(1)]],
                       device short *rw [[buffer(2)]], device ushort *sw [[buffer(3)]], device float *sc [[buffer(4)]],
                       constant uint &flags [[buffer(5)]], uint row [[thread_position_in_grid]]) {
    uint2 d = desc[row];
    device const float *x = src + d.x;
    float sr = 0.0f, ss = 0.0f;
    for (uint i = 0; i < d.y; i++) { sr = max(sr, fabs(x[i])); ss = max(ss, x[i]); }
    float er = sr > 0.0f ? 32767.0f / sr : 0.0f;
    float es = ss > 0.0f ? 65535.0f / ss : 0.0f;
    ulong kr = seed16(sr, x[0], x[d.y - 1]), ks = seed16(ss, x[0], x[d.y - 1]);
    for (uint i = 0; i < d.y; i++) {
        rw[d.x + i] = code16r(x[i], er, kr, i, (flags & 1u) != 0, (flags & 4u) != 0);
        sw[d.x + i] = code16s(x[i], es, ks, i, (flags & 2u) != 0, (flags & 4u) != 0);
    }
    sc[2 * row] = sr;
    sc[2 * row + 1] = ss;
}
"#;

    /// The Metal codes of `rows` (regrets, sums, scales per row) with `flags`.
    fn metal16(rows: &[Vec<f32>], flags: u32) -> (Vec<i16>, Vec<u16>, Vec<f32>) {
        let dev = MTLCreateSystemDefaultDevice().expect("Metal device");
        let opts = MTLCompileOptions::new();
        #[allow(deprecated)]
        opts.setFastMathEnabled(false);
        let src = format!("#include <metal_stdlib>\nusing namespace metal;\n{}{}{}", crate::gpu::FP8_METAL, FP16_METAL, ENC16);
        let lib = dev.newLibraryWithSource_options_error(&NSString::from_str(&src), Some(&opts)).expect("shader");
        let f = lib.newFunctionWithName(&NSString::from_str("enc16_rows")).expect("enc16_rows");
        let pipe = dev.newComputePipelineStateWithFunction_error(&f).expect("pipeline");
        let (mut flat, mut desc) = (vec![], vec![]);
        for r in rows {
            desc.push([flat.len() as u32, r.len() as u32]);
            flat.extend_from_slice(r);
        }
        let n = flat.len();
        let (sb, db, fb) = (buffer(&dev, &flat).unwrap(), buffer(&dev, &desc).unwrap(), buffer(&dev, &[flags]).unwrap());
        let (mut rb, mut wb, mut cb8) = (zeros(&dev, n * 2).unwrap(), zeros(&dev, n * 2).unwrap(), zeros(&dev, rows.len() * 8).unwrap());
        let queue = dev.newCommandQueue().unwrap();
        let cb = command_buffer(&queue).unwrap();
        let enc = cb.computeCommandEncoder().unwrap();
        enc.setComputePipelineState(&pipe);
        for (i, b) in [&sb, &db, &rb, &wb, &cb8, &fb].into_iter().enumerate() {
            // SAFETY: binds a live buffer of ours at offset 0; the kernel reads and writes within the rows `desc`
            // describes and two scales per row.
            unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, i) };
        }
        enc.dispatchThreads_threadsPerThreadgroup(
            MTLSize { width: rows.len(), height: 1, depth: 1 },
            MTLSize { width: 32, height: 1, depth: 1 },
        );
        enc.endEncoding();
        commit(cb).wait().unwrap();
        // SAFETY: our own buffers of `n` i16s / u16s and `2 * rows` floats; the command buffer has finished.
        let r = unsafe { slice::<i16>(&mut rb, n) }.to_vec();
        // SAFETY: as above.
        let w = unsafe { slice::<u16>(&mut wb, n) }.to_vec();
        // SAFETY: as above.
        let s = unsafe { slice::<f32>(&mut cb8, rows.len() * 2) }.to_vec();
        (r, w, s)
    }

    /// The Metal 16-bit rounding gives the CPU's codes and scales bit for bit (`Packed::store_regrets` /
    /// `store_strat` in the default mode: regrets to nearest, sums stochastic; the other modes against `dither_seed`
    /// / `dither` directly): rows of 1 to 6630 entries, signed and positive, ties at .5 of a code, 40 binades.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn metal_16bit_rounding_is_the_cpus_bits() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut rows: Vec<Vec<f32>> = vec![];
        for &n in &[1usize, 2, 7, 64, 300, 1081, 6630] {
            for kind in 0..5 {
                rows.push(
                    (0..n)
                        .map(|_| {
                            let u = rnd();
                            match kind {
                                0 => ((u - 0.5) * 200.0) as f32,
                                1 => (u * 1e4) as f32,
                                2 => ((2f64.powf(-40.0 * u)) * if rnd() < 0.5 { -1e3 } else { 1e3 }) as f32,
                                // Half-code ties: k + 0.5 codes of a row whose largest entry is 32767 (scale 1).
                                3 => (((u * 32766.0).floor() + 0.5) * if rnd() < 0.5 { -1.0 } else { 1.0 }) as f32,
                                _ => (u * 4.0).floor() as f32,
                            }
                        })
                        .collect(),
                );
            }
        }
        for r in rows.iter_mut().filter(|r| r.len() > 1) {
            if r.iter().any(|v| v.fract().abs() == 0.5) {
                r[0] = 32767.0;
            }
        }
        rows.push(vec![0.0; 50]);
        let mut entries = 0;
        // flags 4..8: the same with `THETA_EXACT_DITHER`'s rounding (`tree::sr16_exact`).
        for flags in 0..8u32 {
            let (mr, mw, ms) = metal16(&rows, flags);
            let mut at = 0;
            for (i, r) in rows.iter().enumerate() {
                let n = r.len();
                let (gr, gw) = (&mr[at..at + n], &mw[at..at + n]);
                at += n;
                let mut pk = Packed::new16(vec![0i16; n].into(), vec![0u16; n].into());
                pk.store_regrets(r, 0);
                pk.store_strat(r);
                // The CPU's other modes, from its own helpers.
                let stoch = |scale: f32, f: f32, lo: f32, hi: f32| -> Vec<f32> {
                    let seed = crate::tree::dither_seed(scale, r);
                    let u = |k| crate::tree::dither(seed, k);
                    let c = |k, v: f32| if flags & 4 != 0 { crate::tree::sr16_exact(v, f, u(k)) } else { (v * f + u(k)).floor() };
                    r.iter().enumerate().map(|(k, &v)| c(k, v).clamp(lo, hi)).collect()
                };
                let near = |f: f32, lo: f32, hi: f32| -> Vec<f32> { r.iter().map(|&v| (v * f).round().clamp(lo, hi)).collect() };
                let (sr, ss) = (pk.regret_scale, pk.strat_scale);
                assert_eq!((ms[2 * i].to_bits(), ms[2 * i + 1].to_bits()), (sr.to_bits(), ss.to_bits()), "row {i}: scales");
                let er = if sr > 0.0 { 32767.0 / sr } else { 0.0 };
                let es = if ss > 0.0 { 65535.0 / ss } else { 0.0 };
                let want_r: Vec<i16> = if flags & 1 != 0 {
                    stoch(sr, er, -32768.0, 32767.0).iter().map(|&v| v as i16).collect()
                } else {
                    near(er, -32768.0, 32767.0).iter().map(|&v| v as i16).collect()
                };
                let want_w: Vec<u16> = if flags & 2 != 0 {
                    stoch(ss, es, 0.0, 65535.0).iter().map(|&v| v as u16).collect()
                } else {
                    near(es, 0.0, 65535.0).iter().map(|&v| v as u16).collect()
                };
                // The default mode (flags 2) is the CPU's own store, bit for bit.
                if flags == 2 {
                    assert_eq!(&pk.regrets[..], &want_r[..], "row {i}: the reference is the CPU's store");
                    assert_eq!(&pk.strat[..], &want_w[..], "row {i}: the reference is the CPU's store");
                }
                assert_eq!(gr, &want_r[..], "row {i} ({n} entries, flags {flags}): regret codes");
                assert_eq!(gw, &want_w[..], "row {i} ({n} entries, flags {flags}): sum codes");
                entries += n;
            }
        }
        assert!(entries > 100_000);
    }

    /// A DCFR game in the 16-bit storage (`Game::set_compression`): `li_game`'s spot with strategy sums.
    fn game16(board: &str, rounded: bool) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,A8o+,KTo+,QTo+,JTo").unwrap();
        let ip = Range::parse("99-22,A9s-A2s,K9s-K5s,QTs+,JTs,T9s,98s,87s,76s,ATo+,KJo+,QJo").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        if rounded {
            for w in g.t.weights[0].iter_mut() {
                *w *= 1.0 + 1.0 / (1u32 << 20) as f32;
            }
        }
        g.set_compression(true);
        assert!(g.is_compressed());
        g
    }

    /// The 16-bit storage on the subtree kernel tracks a CPU 16-bit solve as closely as a second CPU 16-bit solve
    /// with other rounding does (principle 8's bar for a storage whose rounding is not reproduced bit for bit: the
    /// GPU's sums are summed in another order, so its rows, scales and seeds part from the CPU's after the first
    /// update): exploitability, EVs, and the action frequencies near the root; on a river and a turn, one unit and the
    /// best cut, read back mid-run. The rows are i16 / u16 with finite scales.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_16bit_matches_a_cpu_16bit_solve() {
        use crate::gpu::tests::strategy_gap;
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        const ITERS: u32 = 200;
        let small = theta_runtime::environment::GPU_TEST_SPOTS.get() == Some(theta_runtime::environment::TestSpots::Small);
        let boards: &[&str] = if small { &["Ks 7d 2c 5h 9s"] } else { &["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] };
        let plain = |g: &mut Game| {
            g.set_compression(false);
            let e = g.exploitability_per_player();
            (e[0] + e[1], g.ev_fast())
        };
        for &board in boards {
            let (mut cpu, mut other) = (game16(board, false), game16(board, true));
            for _ in 0..ITERS {
                cpu.iterate();
                other.iterate();
            }
            for units in [Some(1), None] {
                let mut g = game16(board, false);
                let mut s = SubtreeSolver::with_options(&mut g, false, units).unwrap();
                assert!(!s.is_last_iterate() && s.rows16 > 0, "{board}");
                crate::gpu_commands::in_commands(ITERS / 2, |n| s.iterate(n)).unwrap();
                s.sync_strategy_sums(&mut g);
                assert!(g.exploitability_fast().0.is_finite());
                crate::gpu_commands::in_commands(ITERS / 2, |n| s.iterate(n)).unwrap();
                s.finish(&mut g);
                assert_eq!(g.iteration, ITERS);
                let (mut c, mut o) = (game16(board, false), game16(board, true));
                std::mem::swap(&mut c, &mut cpu);
                std::mem::swap(&mut o, &mut other);
                let ((ec, vc), (eo, _), (eg, vg)) = (plain(&mut c), plain(&mut o), plain(&mut g));
                let (ref_gap, gap) = (strategy_gap(&c, &o), strategy_gap(&c, &g));
                println!(
                    "{board} units {units:?}: 16-bit exploitability CPU {ec:.5}, other rounding {eo:.5}, subtree {eg:.5}; EV OOP {:.5} / \
                     {:.5}; action frequencies CPU-vs-other {ref_gap:.3} points, subtree-vs-CPU {gap:.3}",
                    vc[0], vg[0]
                );
                assert!((ec - eg).abs() <= 2.0 * (ec - eo).abs() + 0.1 * ec + 0.02, "{board}: exploitability {ec} vs {eg} (other rounding {eo})");
                for p in 0..2 {
                    assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?} (exploitability {ec} + {eg})");
                }
                assert!(gap <= 2.0 * ref_gap + 1.0, "{board}: action frequencies differ by {gap} points (other rounding {ref_gap})");
                // Back to the 16-bit games for the next cut.
                c.set_compression(true);
                o.set_compression(true);
                cpu = c;
                other = o;
            }
        }
    }

    /// The 16-bit subtree kernel gives the same bits for every repeat and cut (no race between the encoder's
    /// reductions and the sweeps, nor between the threads' writes).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn subtree_16bit_is_bit_identical_across_cuts_and_runs() {
        if !SubtreeSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        fn bits(n: &Node, out: &mut Vec<u32>) {
            if let Node::Action(a) = n {
                let pk = a.packed.as_deref().expect("16-bit rows");
                out.extend(pk.regrets.iter().map(|&w| w as u16 as u32));
                out.extend(pk.strat.iter().map(|&w| w as u32));
                out.push(pk.regret_scale.to_bits());
                out.push(pk.strat_scale.to_bits());
                a.children.iter().for_each(|c| bits(c, out));
            } else if let Node::Chance(c) = n {
                c.children_iter().for_each(|(_, ch)| ch.with(|x| bits(x, out)));
            }
        }
        for (board, iters) in [("Ks 7d 2c 5h 9s", 30), ("Ks 7d 2c 5h", 6)] {
            let mut first: Option<Vec<u32>> = None;
            for units in [1, 4, 48] {
                for _ in 0..2 {
                    let mut g = game16(board, false);
                    let mut s = SubtreeSolver::with_options(&mut g, false, Some(units)).unwrap();
                    crate::gpu_commands::in_commands(iters, |n| s.iterate(n)).unwrap();
                    s.finish(&mut g);
                    let mut b = vec![];
                    bits(&g.root, &mut b);
                    assert!(b.iter().any(|&x| x != 0));
                    match &first {
                        None => first = Some(b),
                        Some(f) => assert!(f == &b, "{board}: units {units}: other bits"),
                    }
                }
            }
        }
    }
}
