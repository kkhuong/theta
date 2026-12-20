//! Metal (Apple GPU) prototype of the fast DCFR loop: regret matching, reach propagation,
//! terminal values (fold and showdown) and the regret / strategy-sum update, for a whole
//! river, turn or small flop tree per command buffer. Feature `gpu` (off by default), macOS only.
//!
//! Same algorithm as `Game::iterate` (fast.rs): DCFR alpha 1.5, beta 0.5, gamma 2, strategy sums
//! weighted by own reach, OOP then IP each iteration. The tree is flattened breadth-first, so
//! each depth is a contiguous range of nodes and one dispatch per depth moves reaches down
//! (root to leaves) and values up (leaves to root). f32 everywhere (Metal has no f64): the
//! showdown and fold sums, which the CPU kernel keeps in f64, are f32 here, so results agree
//! with the CPU to float noise, not bit for bit (`GpuSolver::write_back` puts the state back into
//! the `Game`, whose exploitability readers then check it).
//!
//! Payoffs: chip EV (with rake) or a utility table (`Game::payoff`: ICM, bounties, any per-terminal
//! win / lose / split values, which enter the terminal coefficients exactly as in fast.rs).
//! Limits: no locks, no bunching, f32 storage, the
//! full tree (an isomorphic game is expanded first). Unified memory: every buffer is shared
//! (`StorageModeShared`). The regrets and strategy sums are not copied at all when the game's
//! arenas allow it (`crate::arena`: one block each, page-aligned, the usual case after a build):
//! the GPU's two buffers then wrap the game's own arenas (`newBufferWithBytesNoCopy`), each
//! decision's offset is its row's offset in the arena, and the GPU's updates are the game's.
//! Otherwise (a tree whose rows were replaced piecemeal, or one too small for a page) they are
//! copied in and out as before. `GpuSolver::is_shared` says which.
//!
//! Unsafe gate (safety/unsafe_sites.toml): the Metal calls objc2-metal marks `unsafe` and the views of shared
//! buffers' contents, one per block with a `SAFETY` note (clippy lints denied here). There is no safe form of a
//! GPU buffer's contents; the safe variant is the CPU kernel (fast.rs), which the agreement tests compare with.
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompileOptions, MTLComputeCommandEncoder,
    MTLComputePipelineState, MTLCreateSystemDefaultDevice, MTLDevice, MTLLibrary, MTLResourceOptions, MTLSize,
};

use crate::arena::BlockRef;
use crate::tree::Node;
use crate::Game;

/// Threads per threadgroup of the prefix-sum terminal kernel (`PS_TG` in the shader).
const PS_TG: usize = 128;

const SHADER: &str = r#"
#include <metal_stdlib>
using namespace metal;

constant uint ACTION = 0, CHANCE = 1, FOLD = 2, SHOW = 3;

struct Params {
    uint lo; uint count; uint trav; uint maxh;
    uint n0; uint n1; float pos; float neg; float gamma; uint only; uint stamp;
};

inline uint nh(constant Params &p, uint q) { return q == 0 ? p.n0 : p.n1; }
inline uint roff(constant Params &p, uint v, uint q) { return v * (p.n0 + p.n1) + (q == 0 ? 0 : p.n0); }

// Regret matching of every decision: strat = positive regrets normalised (uniform if none).
kernel void rm(constant Params &p [[buffer(0)]], device const uint *act [[buffer(1)]],
               device const uint *player [[buffer(2)]], device const uint *nch [[buffer(3)]],
               device const uint *soff [[buffer(4)]], device const float *regrets [[buffer(5)]],
               device float *strat [[buffer(6)]], uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = act[gid.y];
    uint q = player[v];
    uint n = nh(p, q);
    uint h = gid.x;
    if (h >= n) return;
    uint na = nch[v], off = soff[v];
    float s = 0.0f;
    for (uint i = 0; i < na; i++) s += max(regrets[off + i * n + h], 0.0f);
    for (uint i = 0; i < na; i++) strat[off + i * n + h] = s > 0.0f ? max(regrets[off + i * n + h], 0.0f) / s : 1.0f / float(na);
}

// Reaches of the nodes [lo, lo + count) from their parents.
kernel void down(constant Params &p [[buffer(0)]], device const uint *kind [[buffer(1)]],
                 device const uint *player [[buffer(2)]], device const uint *parent [[buffer(3)]],
                 device const uint *edge [[buffer(4)]], device const uint *card [[buffer(5)]],
                 device const uint *soff [[buffer(6)]], device const float *strat [[buffer(7)]],
                 device float *reach [[buffer(8)]], device const uint *hands [[buffer(9)]],
                 device const uint *rslot [[buffer(10)]], device atomic_uint *alive [[buffer(11)]],
                 uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = p.lo + gid.y;
    // `only` < 2: the reach of that player only (the other's strategies did not change).
    uint q = p.only < 2 ? p.only : gid.x / p.maxh, h = gid.x % p.maxh;
    uint u = parent[v];
    // A terminal below a decision reads its reach from the parent (`term`, `term2`).
    if (q > 1 || h >= nh(p, q) || (kind[v] >= FOLD && kind[u] == ACTION)) return;
    float r = reach[roff(p, rslot[u], q) + h];
    if (kind[u] == ACTION) {
        if (player[u] == q) r *= strat[soff[u] + edge[v] * nh(p, q) + h];
    } else {
        uint c = card[v];
        uint hc = hands[(q == 0 ? 0 : p.n0) + h];
        if ((hc & 255) == c || (hc >> 8) == c) r = 0.0f;
    }
    reach[roff(p, rslot[v], q) + h] = r;
    // The traverser's opponent reaches the node with some hand: stamped for this pass (`up` updates the traverser's
    // decisions below stamped nodes only, as the CPU's walk, which returns at a node no opponent hand reaches).
    if (q != p.trav && r != 0.0f) atomic_store_explicit(&alive[v], p.stamp, memory_order_relaxed);
}

// Terminal values of the traverser: CHUNKS threads per terminal. Each runs the CPU's sequential
// sweep over all the opponent's hands (sorted by strength on the terminal's board) and writes the
// values of its slice of the traverser's hands (a fold: its slice of the hand list).
constant uint CHUNKS = 8;
kernel void term(constant Params &p [[buffer(0)]], device const uint *terms [[buffer(1)]],
                 device const uint *kind [[buffer(2)]], device const float4 *coef [[buffer(3)]],
                 device const float *reach [[buffer(4)]], device float *cfv [[buffer(5)]],
                 device const uint *hands [[buffer(6)]], device const int *same [[buffer(7)]],
                 device const uint *board [[buffer(8)]], device const uint4 *items [[buffer(9)]],
                 device const uint *item_off [[buffer(10)]], device const uint *parent [[buffer(11)]],
                 device const uint *player [[buffer(12)]], device const uint *edge [[buffer(13)]],
                 device const uint *soff [[buffer(14)]], device const float *strat [[buffer(15)]],
                 device const uint *strength [[buffer(16)]], device const uint *rslot [[buffer(17)]],
                 device float *scratch [[buffer(18)]], uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count || gid.x >= CHUNKS) return;
    uint v = terms[gid.y];
    uint chunk = gid.x;
    uint trav = p.trav, opp = 1 - trav;
    uint nt = nh(p, trav), no = nh(p, opp);
    // Terminals below a decision hold no reach (`down` skips them): the opponent's reach is the
    // parent's, times the parent's strategy when the opponent acted there. Below a chance node
    // (all-in runouts) the terminal holds its own reach.
    uint u = parent[v];
    bool below_chance = kind[u] == CHANCE;
    bool mul = !below_chance && player[u] == opp;
    device const float *rp = reach + roff(p, rslot[below_chance ? v : u], opp);
    device const float *sp = strat + soff[u] + edge[v] * no;
    #define RO(j) (mul ? rp[j] * sp[j] : rp[j])
    device float *out = cfv + v * p.maxh;
    device float *upto = scratch + v * p.maxh;
    device const uint *ht = hands + (trav == 0 ? 0 : p.n0);
    device const uint *hopp = hands + (opp == 0 ? 0 : p.n0);
    device const int *sm = same + (trav == 0 ? 0 : p.n0);
    float4 cf = coef[v * 2 + trav];
    float card[52];
    for (uint c = 0; c < 52; c++) card[c] = 0.0f;
    if (kind[v] == FOLD) {
        float total = 0.0f;
        for (uint j = 0; j < no; j++) {
            float r = RO(j);
            if (r != 0.0f) { uint hc = hopp[j]; total += r; card[hc & 255] += r; card[hc >> 8] += r; }
        }
        uint h0 = nt * chunk / CHUNKS, h1 = nt * (chunk + 1) / CHUNKS;
        for (uint h = h0; h < h1; h++) {
            if (total == 0.0f) { out[h] = 0.0f; continue; }
            uint hc = ht[h];
            int s = sm[h];
            float back = s >= 0 ? RO(s) : 0.0f;
            out[h] = cf.x * (total - card[hc & 255] - card[hc >> 8] + back);
        }
        return;
    }
    // Showdown: items are (strength + 1, index, cards) with sentinels 0 and 0xffffffff.
    uint b = board[v];
    device const uint4 *mine = items + item_off[b * 2 + trav];
    device const uint4 *theirs = items + item_off[b * 2 + opp];
    uint nm = item_off[b * 2 + trav + 1] - item_off[b * 2 + trav];
    // Hands touching the board are not in `mine`: 0 (each chunk its slice of the hand list).
    device const uint *st = strength + b * (p.n0 + p.n1) + (trav == 0 ? 0 : p.n0);
    for (uint h = nt * chunk / CHUNKS; h < nt * (chunk + 1) / CHUNKS; h++) {
        if (st[h] == 0) out[h] = 0.0f;
    }
    uint valid = nm - 2;
    uint i0 = 1 + valid * chunk / CHUNKS, i1 = 1 + valid * (chunk + 1) / CHUNKS;
    // `out` takes W (opponent reach strictly weaker), `upto` weaker or equal.
    uint j = 1;
    float cum = 0.0f;
    uint i = i0;
    while (i < i1) {
        uint s = mine[i].x;
        uint k = i + 1;
        while (k < i1 && mine[k].x == s) k++;
        while (theirs[j].x < s) {
            float r = RO(theirs[j].y);
            if (r != 0.0f) { uint hc = theirs[j].z; cum += r; card[hc & 255] += r; card[hc >> 8] += r; }
            j++;
        }
        for (uint m = i; m < k; m++) { uint hc = mine[m].z; out[mine[m].y] = cum - card[hc & 255] - card[hc >> 8]; }
        // Equal opponents join the sums for good: every later group of this chunk is stronger.
        while (theirs[j].x == s) {
            float r = RO(theirs[j].y);
            if (r != 0.0f) { uint hc = theirs[j].z; cum += r; card[hc & 255] += r; card[hc >> 8] += r; }
            j++;
        }
        for (uint m = i; m < k; m++) {
            uint hc = mine[m].z; int sm2 = sm[mine[m].y];
            float back = sm2 >= 0 ? RO(sm2) : 0.0f;
            upto[mine[m].y] = cum - card[hc & 255] - card[hc >> 8] + back;
        }
        i = k;
    }
    while (theirs[j].x != 0xffffffffu) {
        float r = RO(theirs[j].y);
        if (r != 0.0f) { uint hc = theirs[j].z; cum += r; card[hc & 255] += r; card[hc >> 8] += r; }
        j++;
    }
    for (uint m = i0; m < i1; m++) {
        uint h = mine[m].y; uint hc = mine[m].z; int sm2 = sm[h];
        float back = sm2 >= 0 ? RO(sm2) : 0.0f;
        if (cum == 0.0f) { out[h] = 0.0f; continue; }
        float matched = cum - card[hc & 255] - card[hc >> 8] + back;
        float w = out[h];
        float lose = matched - upto[h];
        out[h] = cf.y * w + cf.z * lose + cf.w * matched;
    }
    #undef RO
}

// Terminal values with one threadgroup of TG threads per terminal: each thread sums its slice of
// the opponent's strength-sorted hands (total and per card), 53 threads turn the slices into
// exclusive prefix sums (one card column each), then every hand of the traverser finds its place
// in the sorted list by binary search and adds the few hands of its slice before it.
constant uint TG = 64;
kernel void term_tg(constant Params &p [[buffer(0)]], device const uint *terms [[buffer(1)]],
                 device const uint *kind [[buffer(2)]], device const float4 *coef [[buffer(3)]],
                 device const float *reach [[buffer(4)]], device float *cfv [[buffer(5)]],
                 device const uint *hands [[buffer(6)]], device const int *same [[buffer(7)]],
                 device const uint *board [[buffer(8)]], device const uint4 *items [[buffer(9)]],
                 device const uint *item_off [[buffer(10)]], device const uint *parent [[buffer(11)]],
                 device const uint *player [[buffer(12)]], device const uint *edge [[buffer(13)]],
                 device const uint *soff [[buffer(14)]], device const float *strat [[buffer(15)]],
                 device const uint *strength [[buffer(16)]], device const uint *rslot [[buffer(17)]],
                 uint tg [[threadgroup_position_in_grid]], uint lid [[thread_position_in_threadgroup]]) {
    threadgroup float P[TG][53];
    threadgroup float T[53];
    if (tg >= p.count) return;
    uint v = terms[tg];
    uint trav = p.trav, opp = 1 - trav;
    uint nt = nh(p, trav), no = nh(p, opp);
    uint u = parent[v];
    bool below_chance = kind[u] == CHANCE;
    bool mul = !below_chance && player[u] == opp;
    device const float *rp = reach + roff(p, rslot[below_chance ? v : u], opp);
    device const float *sp = strat + soff[u] + edge[v] * no;
    #define RO(j) (mul ? rp[j] * sp[j] : rp[j])
    device float *out = cfv + v * p.maxh;
    device const uint *ht = hands + (trav == 0 ? 0 : p.n0);
    device const uint *hopp = hands + (opp == 0 ? 0 : p.n0);
    device const int *sm = same + (trav == 0 ? 0 : p.n0);
    float4 cf = coef[v * 2 + trav];
    bool fold = kind[v] == FOLD;
    uint b = board[v];
    device const uint4 *mine = items + item_off[b * 2 + trav];
    device const uint4 *theirs = items + item_off[b * 2 + opp];
    uint nm = item_off[b * 2 + trav + 1] - item_off[b * 2 + trav];
    uint nth = item_off[b * 2 + opp + 1] - item_off[b * 2 + opp];
    // Opponent entries: a fold walks the hand list, a showdown the sorted items 1 .. nth - 2.
    uint ne = fold ? no : nth - 2;
    uint e0 = ne * lid / TG, e1 = ne * (lid + 1) / TG;
    for (uint c = 0; c < 53; c++) P[lid][c] = 0.0f;
    for (uint e = e0; e < e1; e++) {
        uint idx = fold ? e : theirs[1 + e].y;
        uint hc = fold ? hopp[e] : theirs[1 + e].z;
        float r = RO(idx);
        P[lid][52] += r; P[lid][hc & 255] += r; P[lid][hc >> 8] += r;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint c = lid; c < 53; c += TG) {
        float run = 0.0f;
        for (uint q = 0; q < TG; q++) { float x = P[q][c]; P[q][c] = run; run += x; }
        T[c] = run;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float total = T[52];
    if (fold) {
        for (uint h = lid; h < nt; h += TG) {
            if (total == 0.0f) { out[h] = 0.0f; continue; }
            uint hc = ht[h];
            int s = sm[h];
            float back = s >= 0 ? RO(s) : 0.0f;
            out[h] = cf.x * (total - T[hc & 255] - T[hc >> 8] + back);
        }
        return;
    }
    device const uint *st = strength + b * (p.n0 + p.n1) + (trav == 0 ? 0 : p.n0);
    for (uint h = lid; h < nt; h += TG) {
        if (st[h] == 0) out[h] = 0.0f;
    }
    for (uint m = 1 + lid; m + 1 < nm; m += TG) {
        uint h = mine[m].y, hc = mine[m].z;
        uint a = hc & 255, bb = hc >> 8;
        int sm2 = sm[h];
        float back = sm2 >= 0 ? RO(sm2) : 0.0f;
        if (total == 0.0f) { out[h] = 0.0f; continue; }
        uint s = mine[m].x;
        // Sums over the entries e < k (entry e is item 1 + e): the prefix of k's slice plus the
        // entries of that slice before k.
        float res[2][3];
        for (uint pass = 0; pass < 2; pass++) {
            // pass 0: first entry with strength >= s (W); pass 1: first with strength > s (upto).
            uint lo = 0, hi = ne;
            while (lo < hi) {
                uint mid = (lo + hi) / 2;
                uint x = theirs[1 + mid].x;
                bool before = pass == 0 ? x < s : x <= s;
                if (before) lo = mid + 1; else hi = mid;
            }
            uint k = lo;
            uint q = k == ne ? TG - 1 : (k * TG) / ne;
            while (q > 0 && ne * q / TG > k) q--;
            while (q + 1 < TG && ne * (q + 1) / TG <= k) q++;
            float cum = P[q][52], ca = P[q][a], cb = P[q][bb];
            for (uint e = ne * q / TG; e < k; e++) {
                float r = RO(theirs[1 + e].y);
                uint oc = theirs[1 + e].z;
                cum += r;
                if ((oc & 255) == a || (oc >> 8) == a) ca += r;
                if ((oc & 255) == bb || (oc >> 8) == bb) cb += r;
            }
            res[pass][0] = cum; res[pass][1] = ca; res[pass][2] = cb;
        }
        float w = res[0][0] - res[0][1] - res[0][2];
        float upto = res[1][0] - res[1][1] - res[1][2] + back;
        float matched = total - T[a] - T[bb] + back;
        out[h] = cf.y * w + cf.z * (matched - upto) + cf.w * matched;
    }
    #undef RO
}

// A reduced tree's symmetry (`subtree_plan::orbit_table`): every node of the level below a traverser's decision gives
// each hand its orbit representative's value, so the decision's strategy stays symmetric under the suit swaps its board
// keeps (the twins' subtrees are read through each other). The representative's own entry is never written.
kernel void symm(constant Params &p [[buffer(0)]], device const uint *kind [[buffer(1)]], device const uint *player [[buffer(2)]],
                 device const uint *parent [[buffer(3)]], device float *cfv [[buffer(4)]], device const uint *nmask [[buffer(5)]],
                 device const uint *orb [[buffer(6)]], uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = p.lo + gid.y;
    uint h = gid.x;
    if (h >= nh(p, p.trav)) return;
    uint m = nmask[v];
    if (m == 0) return;
    uint u = parent[v];
    if (u == 0xFFFFFFFFu || kind[u] != ACTION || player[u] != p.trav) return;
    uint r = orb[(p.trav * 64 + m) * p.maxh + h];
    if (r != h) cfv[v * p.maxh + h] = cfv[v * p.maxh + r];
}

// Terminal values in O(m_o + m_p) per terminal with prefix sums (the default; GTOpen 1.55.3's per-card prefix
// sums, PR 265, re-implemented on the subtree kernel's sweep layouts, `crate::subtree_plan::layouts`): one
// threadgroup of PS_TG threads per terminal puts the opponent's reach into threadgroup memory twice, by strength
// (`S`, ns entries) and in every card's segment (`C`, 2 ns + 52: each card's hands, then the segment's total
// slot), takes exclusive prefix sums of both (a chunk of `S` per simdgroup, one card segment per simdgroup at a
// time), and then every traverser hand reads its W, upto and matched sums from a handful of precomputed positions
// (`TH`): no search, no scan of the opponent's hands per hand. PS_MAXH (the larger range) is set by the host.
struct OH { ushort ps; ushort c0; ushort c1; ushort pad; };
struct TH { ushort lo; ushort hi; ushort lta; ushort lea; ushort ena; ushort ltb; ushort leb; ushort enb; short same; ushort pad; };
constant ushort PS_NONE = 0xFFFF;
constant uint PS_TG = 128;
constant uint PS_NSG = PS_TG / 32;
kernel void term_ps(constant Params &p [[buffer(0)]], device const uint *terms [[buffer(1)]],
                    device const uint *kind [[buffer(2)]], device const float4 *coef [[buffer(3)]],
                    device const float *reach [[buffer(4)]], device float *cfv [[buffer(5)]],
                    device const uint *board [[buffer(6)]], device const uint *parent [[buffer(7)]],
                    device const uint *player [[buffer(8)]], device const uint *edge [[buffer(9)]],
                    device const uint *soff [[buffer(10)]], device const float *strat [[buffer(11)]],
                    device const uint *rslot [[buffer(12)]], device const OH *oh [[buffer(13)]],
                    device const TH *th [[buffer(14)]], device const uint *loff [[buffer(15)]],
                    device const ushort *seg [[buffer(16)]],
                    uint tg [[threadgroup_position_in_grid]], uint lid [[thread_position_in_threadgroup]],
                    uint sg [[simdgroup_index_in_threadgroup]], uint ln [[thread_index_in_simdgroup]]) {
    threadgroup float S[PS_MAXH + 1];
    threadgroup float C[2 * PS_MAXH + 52];
    threadgroup float PRE[PS_NSG + 1];
    if (tg >= p.count) return;
    uint v = terms[tg];
    uint trav = p.trav, opp = 1 - trav;
    uint nt = nh(p, trav), no = nh(p, opp);
    uint u = parent[v];
    bool below_chance = kind[u] == CHANCE;
    bool mul = !below_chance && player[u] == opp;
    device const float *rp = reach + roff(p, rslot[below_chance ? v : u], opp);
    device const float *sp = strat + soff[u] + edge[v] * no;
    #define RO(j) (mul ? rp[j] * sp[j] : rp[j])
    device float *out = cfv + v * p.maxh;
    float4 cf = coef[v * 2 + trav];
    bool fold = kind[v] == FOLD;
    // Layout 0: folds (every hand); 1 + b: showdown board b.
    uint L = fold ? 0u : board[v] + 1u;
    device const OH *ohl = oh + loff[(L * 2 + opp) * 2];
    device const TH *thl = th + loff[(L * 2 + trav) * 2 + 1];
    device const ushort *sgl = seg + (L * 2 + opp) * 54;
    uint ns = sgl[53];
    // A hand touching the board is in no row (its reach is 0 there).
    for (uint j = lid; j < no; j += PS_TG) {
        OH w = ohl[j];
        if (w.ps == PS_NONE) continue;
        float r = RO(j);
        S[w.ps] = r;
        C[w.c0] = r;
        C[w.c1] = r;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    // The sorted row: one chunk per simdgroup, exclusive prefix within it, the chunk's total in PRE. The card
    // segments: one per simdgroup at a time, exclusive prefix within the segment, its total in the slot after it.
    uint chunk = (ns + PS_NSG - 1) / PS_NSG;
    {
        uint a0 = sg * chunk, a1 = min(ns, a0 + chunk);
        float carry = 0.0f;
        for (uint b = a0; b < a1; b += 32) {
            uint i = b + ln;
            float x = i < a1 ? S[i] : 0.0f;
            float ex = simd_prefix_exclusive_sum(x);
            if (i < a1) S[i] = carry + ex;
            carry += simd_sum(x);
        }
        if (ln == 0) PRE[sg] = carry;
    }
    for (uint c = sg; c < 52; c += PS_NSG) {
        uint c0 = sgl[c], c1 = uint(sgl[c + 1]) - 1u;
        float carry = 0.0f;
        for (uint b = c0; b < c1; b += 32) {
            uint i = b + ln;
            float y = i < c1 ? C[i] : 0.0f;
            float ex = simd_prefix_exclusive_sum(y);
            if (i < c1) C[i] = carry + ex;
            carry += simd_sum(y);
        }
        if (ln == 0) C[c1] = carry;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    // The chunks' offsets (exclusive) and the total.
    if (sg == 0) {
        float x = ln < PS_NSG ? PRE[ln] : 0.0f;
        float ex = simd_prefix_exclusive_sum(x);
        float tot = simd_sum(x);
        simdgroup_barrier(mem_flags::mem_threadgroup);
        if (ln < PS_NSG) PRE[ln] = ex;
        if (ln == 0) PRE[PS_NSG] = tot;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float total = PRE[PS_NSG];
    for (uint h = lid; h < nt; h += PS_TG) {
        TH x = thl[h];
        float val = 0.0f;
        if (total != 0.0f && (fold || x.lo != PS_NONE)) {
            float back = x.same >= 0 ? RO(uint(x.same)) : 0.0f;
            float matched = total - C[x.ena] - C[x.enb] + back;
            if (fold) {
                val = cf.x * matched;
            } else {
                float wlo = x.lo >= ns ? total : S[x.lo] + PRE[x.lo / chunk];
                float whi = x.hi >= ns ? total : S[x.hi] + PRE[x.hi / chunk];
                float wv = wlo - C[x.lta] - C[x.ltb];
                float upto = whi - C[x.lea] - C[x.leb] + back;
                val = cf.y * wv + cf.z * (matched - upto) + cf.w * matched;
            }
        }
        out[h] = val;
    }
    #undef RO
}

// Terminal values, one thread per (terminal, traverser hand): a direct loop over the opponent's
// hands (n^2 per terminal, but every thread of a threadgroup reads the same opponent hand at the
// same time). `strength` is strength + 1 per board and hand, 0 for a hand touching the board.
kernel void term2(constant Params &p [[buffer(0)]], device const uint *terms [[buffer(1)]],
                  device const uint *kind [[buffer(2)]], device const float4 *coef [[buffer(3)]],
                  device const float *reach [[buffer(4)]], device float *cfv [[buffer(5)]],
                  device const uint *hands [[buffer(6)]], device const uint *board [[buffer(7)]],
                  device const uint *strength [[buffer(8)]], device const uint *parent [[buffer(9)]],
                  device const uint *player [[buffer(10)]], device const uint *edge [[buffer(11)]],
                  device const uint *soff [[buffer(12)]], device const float *strat [[buffer(13)]],
                  device const uint *rslot [[buffer(14)]], uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = terms[gid.y];
    uint trav = p.trav, opp = 1 - trav;
    uint nt = nh(p, trav), no = nh(p, opp);
    uint h = gid.x;
    if (h >= nt) return;
    uint u = parent[v];
    // Below a chance node (all-in runouts) the terminal holds its own reach.
    bool below_chance = kind[u] == CHANCE;
    bool mul = !below_chance && player[u] == opp;
    device const float *rp = reach + roff(p, rslot[below_chance ? v : u], opp);
    device const float *sp = strat + soff[u] + edge[v] * no;
    uint hc = hands[(trav == 0 ? 0 : p.n0) + h];
    uint a = hc & 255, b = hc >> 8;
    device const uint *hopp = hands + (opp == 0 ? 0 : p.n0);
    float4 cf = coef[v * 2 + trav];
    float out = 0.0f;
    if (kind[v] == FOLD) {
        float m = 0.0f;
        for (uint j = 0; j < no; j++) {
            uint oc = hopp[j];
            uint c = oc & 255, d = oc >> 8;
            float r = mul ? rp[j] * sp[j] : rp[j];
            if (c != a && c != b && d != a && d != b) m += r;
        }
        out = cf.x * m;
    } else {
        device const uint *st = strength + board[v] * (p.n0 + p.n1);
        uint me = st[(trav == 0 ? 0 : p.n0) + h];
        device const uint *so = st + (opp == 0 ? 0 : p.n0);
        if (me != 0) {
            float w = 0.0f, l = 0.0f, m = 0.0f;
            for (uint j = 0; j < no; j++) {
                uint oc = hopp[j];
                uint c = oc & 255, d = oc >> 8;
                uint s = so[j];
                float r = mul ? rp[j] * sp[j] : rp[j];
                bool ok = s != 0 && c != a && c != b && d != a && d != b;
                r = ok ? r : 0.0f;
                m += r;
                w += s < me ? r : 0.0f;
                l += s > me ? r : 0.0f;
            }
            out = cf.y * w + cf.z * l + cf.w * m;
        }
    }
    cfv[v * p.maxh + h] = out;
}

// Terminal values under exact bunching: one thread per (terminal, traverser hand), a direct loop
// over the opponent's hands weighted by the terminal board's matrix `m[h * n1 + g] = rho(B + h +
// g)` (OOP rows, IP columns; 0 for overlapping hands or hands touching the board), as the CPU's
// `bunching::exact_terminal`: value = sum_g m * r_g * (cm + cw if we win, cl if we lose).
kernel void term_bx(constant Params &p [[buffer(0)]], device const uint *terms [[buffer(1)]],
                    device const uint *kind [[buffer(2)]], device const float4 *coef [[buffer(3)]],
                    device const float *reach [[buffer(4)]], device float *cfv [[buffer(5)]],
                    device const uint *board [[buffer(6)]], device const uint *strength [[buffer(7)]],
                    device const uint *parent [[buffer(8)]], device const uint *player [[buffer(9)]],
                    device const uint *edge [[buffer(10)]], device const uint *soff [[buffer(11)]],
                    device const float *strat [[buffer(12)]], device const uint *rslot [[buffer(13)]],
                    device const float *bmat [[buffer(14)]], device const ulong *boff [[buffer(15)]],
                    uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = terms[gid.y];
    uint trav = p.trav, opp = 1 - trav;
    uint nt = nh(p, trav), no = nh(p, opp);
    uint h = gid.x;
    if (h >= nt) return;
    uint u = parent[v];
    bool below_chance = kind[u] == CHANCE;
    bool mul = !below_chance && player[u] == opp;
    device const float *rp = reach + roff(p, rslot[below_chance ? v : u], opp);
    device const float *sp = strat + soff[u] + edge[v] * no;
    // Row h of OOP (stride 1 over g), or column h of IP (stride n1 over g).
    device const float *mh = bmat + boff[v] + (trav == 0 ? h * p.n1 : h);
    uint cs = trav == 0 ? 1 : p.n1;
    float4 cf = coef[v * 2 + trav];
    float out = 0.0f;
    if (kind[v] == FOLD) {
        float m = 0.0f;
        for (uint g = 0; g < no; g++) {
            float x = mh[g * cs];
            if (x != 0.0f) m += x * (mul ? rp[g] * sp[g] : rp[g]);
        }
        out = cf.x * m;
    } else {
        device const uint *st = strength + board[v] * (p.n0 + p.n1);
        uint me = st[(trav == 0 ? 0 : p.n0) + h];
        device const uint *so = st + (opp == 0 ? 0 : p.n0);
        if (me != 0) {
            float w = 0.0f, l = 0.0f, m = 0.0f;
            for (uint g = 0; g < no; g++) {
                float x = mh[g * cs];
                if (x == 0.0f) continue;
                x *= mul ? rp[g] * sp[g] : rp[g];
                uint s = so[g];
                m += x;
                w += s < me ? x : 0.0f;
                l += s > me ? x : 0.0f;
            }
            out = cf.y * w + cf.z * l + cf.w * m;
        }
    }
    cfv[v * p.maxh + h] = out;
}

// Values of the decisions and chance nodes [lo, lo + count) from their children, and the regret
// and strategy-sum update at the traverser's decisions.
kernel void up(constant Params &p [[buffer(0)]], device const uint *kind [[buffer(1)]],
               device const uint *player [[buffer(2)]], device const uint *first [[buffer(3)]],
               device const uint *nch [[buffer(4)]], device const uint *card [[buffer(5)]],
               device const uint *soff [[buffer(6)]], device const float *strat [[buffer(7)]],
               device float *regrets [[buffer(8)]], device float *ssum [[buffer(9)]],
               device const float *reach [[buffer(10)]], device float *cfv [[buffer(11)]],
               device const uint *hands [[buffer(12)]], device const float *weight [[buffer(13)]],
               device const uint *rslot [[buffer(14)]], device const uint *parent [[buffer(15)]],
               device const uint *alive [[buffer(16)]], device const uint *moff [[buffer(17)]],
               device const uint4 *mir [[buffer(18)]], device const uint *perm [[buffer(19)]],
               uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = p.lo + gid.y;
    uint trav = p.trav;
    uint n = nh(p, trav), h = gid.x;
    if (h >= n) return;
    uint k = kind[v];
    if (k == FOLD || k == SHOW) return;
    uint f = first[v], na = nch[v];
    if (k == CHANCE) {
        uint hc = hands[(trav == 0 ? 0 : p.n0) + h];
        float s = 0.0f;
        for (uint i = 0; i < na; i++) {
            uint c = card[f + i];
            if ((hc & 255) != c && (hc >> 8) != c) s += cfv[(f + i) * p.maxh + h];
        }
        // Cards a reduced tree left out: the representative's row with the hands' suits swapped.
        for (uint m = moff[v]; m < moff[v + 1]; m++) {
            uint4 e = mir[m];
            if ((hc & 255) != e.z && (hc >> 8) != e.z) s += cfv[e.x * p.maxh + perm[(trav * 6 + e.y) * p.maxh + h]];
        }
        cfv[v * p.maxh + h] = s * weight[v];
        return;
    }
    if (player[v] != trav) {
        float s = 0.0f;
        for (uint i = 0; i < na; i++) s += cfv[(f + i) * p.maxh + h];
        cfv[v * p.maxh + h] = s;
        return;
    }
    uint off = soff[v];
    float val = 0.0f;
    for (uint i = 0; i < na; i++) val += strat[off + i * n + h] * cfv[(f + i) * p.maxh + h];
    cfv[v * p.maxh + h] = val;
    // Below a node no opponent hand reaches, the CPU's walk does not come here: no update (and no discount). The root
    // (node 0) holds the ranges: reached.
    if (v != 0 && parent[v] != 0 && alive[parent[v]] != p.stamp) return;
    float own = reach[roff(p, rslot[v], trav) + h];
    for (uint i = 0; i < na; i++) {
        uint e = off + i * n + h;
        float r = regrets[e];
        regrets[e] = r * (r > 0.0f ? p.pos : p.neg) + (cfv[(f + i) * p.maxh + h] - val);
        ssum[e] = ssum[e] * p.gamma + own * strat[e];
    }
}
"#;

/// The compact storage's 8-bit codes in Metal (`crate::fp8`), shared by the breadth-first kernels (`SHADER_LI`) and
/// the subtree kernel (`crate::gpu_subtree`), each library compiled with fast math off: decode (`code8`, `dec8`) and
/// the encoder's pieces (`bits8`, `seed8`, `enc8`), the CPU's arithmetic bit for bit
/// (`tests::gpu_encoder_matches_the_cpu_bit_for_bit`). Prepended to a shader's source after its `#include`.
pub(crate) const FP8_METAL: &str = r#"
// crate::fp8: code c of entry e of a row starting at word w (two codes per 16-bit word, entry 2j in the low byte of
// word j); its value is 0 for code 0, else the f32 with bits (1791 + c) << 19, times the row's scale.
inline uint code8(device const ushort *w, uint e) { return (uint(w[e >> 1]) >> (8 * (e & 1))) & 255u; }
inline float dec8(uint c, float s) { return c == 0 ? 0.0f : as_type<float>((1791u + c) << 19) * s; }

// fp8::bits: 32 random bits of entry e from the row's seed.
inline uint bits8(ulong seed, uint e) {
    uint z = uint(seed) ^ (e * 0x9E3779B9u);
    z = (z ^ (z >> 16)) * 0x85EBCA6Bu;
    z = (z ^ (z >> 13)) * 0xC2B2AE35u;
    return z ^ (z >> 16);
}

inline ulong rotl64(ulong x, uint k) { return (x << k) | (x >> (64 - k)); }

// fp8::seed_of: from the row's scale, first and last values and length.
inline ulong seed8(float scale, float first, float last, uint len) {
    ulong z = (ulong(as_type<uint>(scale)) << 32) ^ ulong(as_type<uint>(first)) ^ rotl64(ulong(as_type<uint>(last)), 17)
            ^ rotl64(ulong(len), 41) ^ 0xA0761D6478BD642Ful;
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ul;
    return z ^ (z >> 27);
}

// fp8::encode_one: x in scale units, unbiased stochastic rounding with the random bits r.
inline uint enc8(float x, uint r) {
    x = max(x, 0.0f);
    uint k = (as_type<uint>(x) + (r & 0x7FFFFu)) >> 19;
    uint normal = min((k > 1792u ? k - 1792u : 0u) + 1u, 255u);
    bool sub = float(r >> 8) * (1.0f / 16777216.0f) < x * 32768.0f;
    return x >= (1.0f / 32768.0f) ? normal : (sub ? 1u : 0u);
}

"#;

/// `SHADER_LI` with `FP8_METAL` (the library's whole source).
fn shader_li() -> String {
    SHADER_LI.replacen("using namespace metal;\n", &format!("using namespace metal;\n{FP8_METAL}"), 1)
}

/// The last-iterate kernels (low_memory and the compact storage: DCFR+, no strategy sums), compiled with fast math
/// off so the 8-bit encoder's arithmetic is IEEE's, as the CPU's (`crate::fp8`): given the same new regrets, a row
/// gets the same codes and scale bit for bit (`tests::gpu_encoder_matches_the_cpu_bit_for_bit`).
const SHADER_LI: &str = r#"
#include <metal_stdlib>
using namespace metal;

constant uint CHANCE = 1, FOLD = 2, SHOW = 3;
// `loff`: an 8-bit row that keeps every hand; `ltab`: a left-out hand.
constant uint NONE = 0xFFFFFFFFu;

struct Params {
    uint lo; uint count; uint trav; uint maxh;
    uint n0; uint n1; float pos; float neg; float gamma; uint only; uint stamp;
};

inline uint nh(constant Params &p, uint q) { return q == 0 ? p.n0 : p.n1; }

constant uint TG8 = 256;

// The new regrets of an 8-bit row at a decision of the traverser (DCFR+: max(R * pos + (c - v), 0)), from its old
// codes, its children's values and its own value. A row of `n` kept hands: entry e is action e / n, kept hand
// e % n, the hand `list[e % n]` (`list` null: every hand, in order).
struct Upd {
    device const ushort *w; float sc; float pos; device const float *cfv; uint f; uint maxh; device const float *val; uint n;
    device const uint *list;
    float operator()(uint e) const {
        uint a = e / n, j = e - a * n;
        uint h = list ? list[j] : j;
        float r = dec8(code8(w, e), sc);
        return max(r * pos + (cfv[(f + a) * maxh + h] - val[h]), 0.0f);
    }
};

// Given values (the encoder's test).
struct Given {
    device const float *s;
    float operator()(uint e) const { return s[e]; }
};

// fp8::encode_words of one row by a threadgroup of TG8 threads: the row's maximum, the scale and seed, the per-hand
// guard (a hand whose codes all round to 0 but has a positive regret keeps the smallest code at its largest one),
// then the codes, two per word. Every thread writes only its own words, from values it computes itself, so the old
// codes `src` reads are never read after they are overwritten.
template <typename S>
void encode_row(S src, uint len, uint n, device ushort *w, device float *scale_out, threadgroup float *red,
                threadgroup uchar *fix, uint lid) {
    float mx = 0.0f;
    for (uint e = lid; e < len; e += TG8) mx = max(mx, src(e));
    red[lid] = mx;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint s = TG8 / 2; s > 0; s >>= 1) {
        if (lid < s) red[lid] = max(red[lid], red[lid + s]);
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
    float m = red[0];
    uint nw = (len + 1) / 2;
    if (!(m > 0.0f) || isinf(m)) {
        threadgroup_barrier(mem_flags::mem_device | mem_flags::mem_threadgroup);
        for (uint j = lid; j < nw; j += TG8) w[j] = 0;
        if (lid == 0) *scale_out = 0.0f;
        return;
    }
    float sc = m / 1.875f;
    float inv = 1.0f / sc;
    ulong seed = seed8(sc, src(0), src(len - 1), len);
    uint na = len / n;
    for (uint h = lid; h < n; h += TG8) {
        uint any = 0;
        float best = 0.0f;
        uint arg = 255;
        for (uint a = 0; a < na; a++) {
            uint e = a * n + h;
            float y = src(e);
            any |= enc8(y * inv, bits8(seed, e));
            if (y > best) { best = y; arg = a; }
        }
        fix[h] = (any == 0 && arg != 255) ? uchar(arg + 1) : uchar(0);
    }
    threadgroup_barrier(mem_flags::mem_device | mem_flags::mem_threadgroup);
    for (uint j = lid; j < nw; j += TG8) {
        uint c[2] = {0, 0};
        for (uint k = 0; k < 2; k++) {
            uint e = 2 * j + k;
            if (e >= len) break;
            uint a = e / n, h = e - a * n;
            c[k] = enc8(src(e) * inv, bits8(seed, e));
            if (uint(fix[h]) == a + 1) c[k] |= 1u;
        }
        w[j] = ushort(c[0] | (c[1] << 8));
    }
    if (lid == 0) *scale_out = sc;
}

// Regret matching of the decisions in `act`: f32 rows (scale < 0; `roff` into `regrets`) or 8-bit rows (`roff` the
// first word in `fp8`, `scale` the row's).
kernel void rm_li(constant Params &p [[buffer(0)]], device const uint *act [[buffer(1)]],
                  device const uint *player [[buffer(2)]], device const uint *nch [[buffer(3)]],
                  device const uint *soff [[buffer(4)]], device const float *regrets [[buffer(5)]],
                  device float *strat [[buffer(6)]], device const uint *roff [[buffer(7)]],
                  device const ushort *fp8 [[buffer(8)]], device const float *scale [[buffer(9)]],
                  device const uint *loff [[buffer(10)]], device const uint *ltab [[buffer(11)]],
                  uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = act[gid.y];
    uint n = nh(p, player[v]);
    uint h = gid.x;
    if (h >= n) return;
    uint na = nch[v], off = soff[v];
    float sc = scale[v];
    float s = 0.0f;
    if (sc < 0.0f) {
        device const float *r = regrets + roff[v];
        for (uint i = 0; i < na; i++) s += max(r[i * n + h], 0.0f);
        for (uint i = 0; i < na; i++) strat[off + i * n + h] = s > 0.0f ? max(r[i * n + h], 0.0f) / s : 1.0f / float(na);
    } else {
        // A row without the hands its board blocks (`ltab`): entry i * kept + j for kept hand j; a left-out hand's
        // regrets are 0 (the uniform strategy), as the CPU decodes them.
        device const ushort *w = fp8 + roff[v];
        uint k = n, j = h, lo = loff[v];
        if (lo != NONE) { k = ltab[lo]; j = ltab[lo + 1 + h]; }
        if (j == NONE) {
            for (uint i = 0; i < na; i++) strat[off + i * n + h] = 1.0f / float(na);
            return;
        }
        for (uint i = 0; i < na; i++) s += dec8(code8(w, i * k + j), sc);
        for (uint i = 0; i < na; i++) strat[off + i * n + h] = s > 0.0f ? dec8(code8(w, i * k + j), sc) / s : 1.0f / float(na);
    }
}

// Values of the nodes [lo, lo + count) from their children, and the DCFR+ update of the traverser's f32 rows
// (its 8-bit rows: `up8`, dispatched after this one for the same level).
kernel void up_li(constant Params &p [[buffer(0)]], device const uint *kind [[buffer(1)]],
                  device const uint *player [[buffer(2)]], device const uint *first [[buffer(3)]],
                  device const uint *nch [[buffer(4)]], device const uint *card [[buffer(5)]],
                  device const uint *soff [[buffer(6)]], device const float *strat [[buffer(7)]],
                  device float *regrets [[buffer(8)]], device const uint *roff [[buffer(9)]],
                  device const float *scale [[buffer(10)]], device float *cfv [[buffer(11)]],
                  device const uint *hands [[buffer(12)]], device const float *weight [[buffer(13)]],
                  device const uint *parent [[buffer(14)]], device const uint *alive [[buffer(15)]],
                  device const uint *moff [[buffer(16)]], device const uint4 *mir [[buffer(17)]],
                  device const uint *perm [[buffer(18)]], uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = p.lo + gid.y;
    uint trav = p.trav;
    uint n = nh(p, trav), h = gid.x;
    if (h >= n) return;
    uint k = kind[v];
    if (k == FOLD || k == SHOW) return;
    uint f = first[v], na = nch[v];
    if (k == CHANCE) {
        uint hc = hands[(trav == 0 ? 0 : p.n0) + h];
        float s = 0.0f;
        for (uint i = 0; i < na; i++) {
            uint c = card[f + i];
            if ((hc & 255) != c && (hc >> 8) != c) s += cfv[(f + i) * p.maxh + h];
        }
        // Cards a reduced tree left out: the representative's row with the hands' suits swapped.
        for (uint m = moff[v]; m < moff[v + 1]; m++) {
            uint4 e = mir[m];
            if ((hc & 255) != e.z && (hc >> 8) != e.z) s += cfv[e.x * p.maxh + perm[(trav * 6 + e.y) * p.maxh + h]];
        }
        cfv[v * p.maxh + h] = s * weight[v];
        return;
    }
    if (player[v] != trav) {
        float s = 0.0f;
        for (uint i = 0; i < na; i++) s += cfv[(f + i) * p.maxh + h];
        cfv[v * p.maxh + h] = s;
        return;
    }
    if (scale[v] >= 0.0f) return;
    uint off = soff[v];
    float val = 0.0f;
    for (uint i = 0; i < na; i++) val += strat[off + i * n + h] * cfv[(f + i) * p.maxh + h];
    cfv[v * p.maxh + h] = val;
    // Below a node no opponent hand reaches, the CPU's walk does not come here: no update (and no discount). The root
    // (node 0) holds the ranges: reached.
    if (v != 0 && parent[v] != 0 && alive[parent[v]] != p.stamp) return;
    device float *r = regrets + roff[v];
    for (uint i = 0; i < na; i++) {
        float x = r[i * n + h];
        float y = x * (x > 0.0f ? p.pos : p.neg) + (cfv[(f + i) * p.maxh + h] - val);
        r[i * n + h] = max(y, 0.0f);
    }
}

// The traverser's 8-bit decisions of one level, a threadgroup each (`list[lo + tg]`): the node's values, then the
// row's new regrets encoded as `crate::fp8::encode_words` does.
kernel void up8(constant Params &p [[buffer(0)]], device const uint *list [[buffer(1)]],
                device const uint *first [[buffer(2)]], device const uint *nch [[buffer(3)]],
                device const uint *soff [[buffer(4)]], device const float *strat [[buffer(5)]],
                device float *cfv [[buffer(6)]], device const uint *roff [[buffer(7)]],
                device ushort *fp8 [[buffer(8)]], device float *scale [[buffer(9)]],
                device const uint *parent [[buffer(10)]], device const uint *alive [[buffer(11)]],
                device const uint *loff [[buffer(12)]], device const uint *ltab [[buffer(13)]],
                uint tg [[threadgroup_position_in_grid]], uint lid [[thread_position_in_threadgroup]]) {
    threadgroup float red[TG8];
    threadgroup uchar fix[1328];
    if (tg >= p.count) return;
    uint v = list[p.lo + tg];
    uint n = nh(p, p.trav);
    uint f = first[v], na = nch[v], off = soff[v];
    device float *val = cfv + v * p.maxh;
    for (uint h = lid; h < n; h += TG8) {
        float x = 0.0f;
        for (uint i = 0; i < na; i++) x += strat[off + i * n + h] * cfv[(f + i) * p.maxh + h];
        val[h] = x;
    }
    // Below a node no opponent hand reaches, the CPU's walk does not come here: no update (and no discount). The root
    // (node 0) holds the ranges: reached.
    if (v != 0 && parent[v] != 0 && alive[parent[v]] != p.stamp) return;
    threadgroup_barrier(mem_flags::mem_device);
    device ushort *w = fp8 + roff[v];
    // Without the hands the board blocks (`ltab`: kept count, each hand's kept index, the kept hands): the CPU's
    // `Packed::store_regrets` encodes the kept hands' regrets as a row of that many hands.
    uint k = n, lo = loff[v];
    device const uint *kl = nullptr;
    if (lo != NONE) { k = ltab[lo]; kl = ltab + lo + 1 + n; }
    Upd src = {w, scale[v], p.pos, cfv, f, p.maxh, val, k, kl};
    encode_row(src, na * k, k, w, scale + v, red, fix, lid);
}

// The encoder alone (tests): row `tg` (`rows[tg]`: first entry in `src`, length, hands, first word in `words`).
kernel void enc8_rows(device const float *src [[buffer(0)]], device const uint4 *rows [[buffer(1)]],
                      device ushort *words [[buffer(2)]], device float *scales [[buffer(3)]],
                      uint tg [[threadgroup_position_in_grid]], uint lid [[thread_position_in_threadgroup]]) {
    threadgroup float red[TG8];
    threadgroup uchar fix[1328];
    uint4 r = rows[tg];
    Given s = {src + r.x};
    encode_row(s, r.y, r.z, words + r.w, scales + tg, red, fix, lid);
}
"#;

/// Threads per threadgroup of the 8-bit encoder (`TG8` in `SHADER_LI`).
const TG8: usize = 256;

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    lo: u32,
    count: u32,
    trav: u32,
    maxh: u32,
    n0: u32,
    n1: u32,
    pos: f32,
    neg: f32,
    gamma: f32,
    only: u32,
    /// This pass's mark of the nodes the traverser's opponent reaches (`alive`): `iteration * 2 + trav + 1`.
    stamp: u32,
}

pub(crate) type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;
pub(crate) type Pipeline = Retained<ProtocolObject<dyn MTLComputePipelineState>>;

/// A game flattened onto the GPU (see the module comment).
pub struct GpuSolver {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    rm: Pipeline,
    down: Pipeline,
    term: Pipeline,
    up: Pipeline,
    term2: Pipeline,
    term_tg: Pipeline,
    term_ps: Pipeline,
    term_bx: Pipeline,
    symm: Pipeline,
    /// The tree is reduced (suit isomorphism): `symm` runs after each level's values.
    sym: bool,
    /// Exact bunching: terminals use `term_bx` with the matrices in `Bufs::bmat`.
    bunched: bool,
    /// Terminal kernel: `term_ps` (prefix sums over the sweep layouts, O(m_o + m_p) per terminal; the default),
    /// else `term_tg` / `term` / `term2` as below. `GpuSolver::set_prefix_terminals`.
    ps: bool,
    /// Terminal kernel without `ps`: `term_tg` (a threadgroup per terminal, binary searches) or `term` (8 threads
    /// per terminal, each a sequential sweep). `GpuSolver::set_threadgroup_terminals`.
    tg: bool,
    /// The terminal kernel: `term` (sequential sweep, 8 threads per terminal) or `term2`
    /// (one thread per terminal and hand). `GpuSolver::set_direct_terminals`.
    direct: bool,
    /// [lo, hi) of each depth.
    levels: Vec<(u32, u32)>,
    n: [u32; 2],
    maxh: u32,
    nodes: u32,
    act_nodes: u32,
    /// Decisions of each player, and whether `strat` / reaches have been computed once.
    act_of: [u32; 2],
    primed: bool,
    terms: u32,
    iteration: u32,
    b: Bufs,
    dev: Retained<ProtocolObject<dyn MTLDevice>>,
    /// Reach rows.
    slots: u32,
    /// Entries of regrets / strategy sums.
    entries: usize,
    /// The regret and strategy-sum buffers wrap the game's arenas (kept allocated by these
    /// handles even if the game drops its rows); `None`: the GPU has copies.
    shared: Option<[BlockRef<f32>; 2]>,
    /// Each decision's offset into the regret / sum buffers, breadth-first (the write-back's
    /// order).
    act_soff: Vec<u32>,
    /// The last-iterate mode (low_memory, the compact storage), `None` for DCFR with sums.
    li: Option<Li>,
}

/// The last-iterate mode (`KernelOptions::last_iterate` with DCFR+: `postflop_solve`'s low_memory and storage
/// compact). No strategy sums; each decision's regrets are an f32 row (`regrets`, indexed by `roff`: the f32 arena's
/// offset when shared) or an 8-bit row of the compact storage's river (`fp8`, two codes per 16-bit word, `roff` its
/// first word; its scale in `scale`). The current strategy `strat` is packed breadth-first (`soff`), separate from
/// the regrets' offsets.
struct Li {
    rm: Pipeline,
    up: Pipeline,
    up8: Pipeline,
    /// Per node: the row's offset (f32 entries or 16-bit words).
    roff: Buffer,
    /// Per node: an 8-bit row's scale (at least 0), -1 for an f32 row (and for nodes without regrets).
    scale: Buffer,
    /// The 8-bit rows' words (the game's fp8 arena when shared).
    fp8: Buffer,
    /// Per node: where its 8-bit row's left-out hands are in `ltab` (`tree::Live`), u32::MAX for a row of every hand.
    loff: Buffer,
    /// Per river board and player with left-out hands: the kept count, each hand's kept index (u32::MAX: left out),
    /// and the kept hands in order.
    ltab: Buffer,
    /// The 8-bit decisions, by level and player: `lvl8[level][player]` is a [lo, hi) of `list8`.
    list8: Buffer,
    lvl8: Vec<[(u32, u32); 2]>,
    /// The f32 regret arena and the 8-bit word arena wrapped in place (no copy), when their layout allows.
    shared_f32: Option<BlockRef<f32>>,
    shared_fp8: Option<BlockRef<i16>>,
    /// Entries of the f32 buffer and words of the 8-bit buffer.
    f32_len: usize,
    fp8_len: usize,
    /// Rows of each kind (the tree has them or not).
    f32_rows: usize,
    fp8_rows: usize,
    /// Breadth-first decisions: node index and row offset (the write-back's order).
    act_node: Vec<u32>,
    act_roff: Vec<u32>,
}

struct Bufs {
    kind: Buffer,
    player: Buffer,
    parent: Buffer,
    edge: Buffer,
    card: Buffer,
    first: Buffer,
    nch: Buffer,
    soff: Buffer,
    act: Buffer,
    act_p: [Buffer; 2],
    terms: Buffer,
    coef: Buffer,
    weight: Buffer,
    board: Buffer,
    items: Buffer,
    item_off: Buffer,
    strength: Buffer,
    hands: Buffer,
    same: Buffer,
    regrets: Buffer,
    ssum: Buffer,
    strat: Buffer,
    reach: Buffer,
    cfv: Buffer,
    /// Reach row of each node (u32::MAX: a terminal below a decision, which reads its parent's).
    rslot: Buffer,
    /// Per node: the last pass's stamp (`Params::stamp`) when the traverser's opponent reaches it with some hand.
    alive: Buffer,
    /// The sequential-sweep terminal kernel's "upto" rows (allocated when that kernel is chosen).
    scratch: Buffer,
    /// Exact bunching: every board's weight matrix (natural hand order, OOP rows), and each
    /// terminal's offset into it.
    bmat: Buffer,
    boff: Buffer,
    /// The prefix-sum terminal kernel's sweep layouts (`subtree_plan::layouts`): opponent entries, traverser
    /// entries, each layout's offsets into both, each layout's card segment bounds and valid count.
    ps_oh: Buffer,
    ps_th: Buffer,
    ps_loff: Buffer,
    ps_seg: Buffer,
    /// A reduced (suit-isomorphic) tree's left-out cards: each chance node's range in `mir` (`moff`, one entry per
    /// node and one more), each entry (representative's node, suit pair, card, 0), and `perm`, each player's hand
    /// permutation per suit pair (maxh entries each).
    moff: Buffer,
    mir: Buffer,
    perm: Buffer,
    /// A reduced tree's symmetry: each node's mask of the swaps its board keeps, the orbit representatives (`symm`).
    nmask: Buffer,
    orb: Buffer,
}

pub(crate) fn buffer<T: Copy>(dev: &ProtocolObject<dyn MTLDevice>, data: &[T]) -> Result<Buffer, String> {
    let len = (std::mem::size_of_val(data)).max(16);
    let b = dev
        .newBufferWithLength_options(len, MTLResourceOptions::StorageModeShared)
        .ok_or("Metal: buffer allocation failed")?;
    // SAFETY: a new shared buffer of at least `size_of_val(data)` bytes (`len` above), CPU-visible
    // (`StorageModeShared`) and used by no command yet, so nothing else reads or writes it; `T: Copy`.
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr() as *const u8, b.contents().as_ptr() as *mut u8, std::mem::size_of_val(data)) };
    Ok(b)
}

pub(crate) fn zeros(dev: &ProtocolObject<dyn MTLDevice>, bytes: usize) -> Result<Buffer, String> {
    let b = dev
        .newBufferWithLength_options(bytes.max(16), MTLResourceOptions::StorageModeShared)
        .ok_or("Metal: buffer allocation failed")?;
    // SAFETY: a new shared buffer of `bytes.max(16)` bytes, CPU-visible and used by no command yet.
    unsafe { std::ptr::write_bytes(b.contents().as_ptr() as *mut u8, 0, bytes.max(16)) };
    Ok(b)
}

/// A shared buffer over an arena block (no copy). The block is page-aligned and a whole number of
/// pages (`arena::Block`); the caller keeps it allocated while the buffer lives.
pub(crate) fn wrap<T>(dev: &ProtocolObject<dyn MTLDevice>, block: &BlockRef<T>) -> Option<Buffer> {
    let ptr = NonNull::new(block.ptr() as *mut c_void)?;
    debug_assert!(block.ptr() as usize % (16 << 10) == 0 && block.bytes() % (16 << 10) == 0);
    // SAFETY: `ptr` / `bytes` are one whole arena block, page-aligned and whole pages (`shareable` checked it), as
    // the no-copy call requires; no deallocator: the `GpuSolver` holds the `BlockRef` for as long as the buffer, so
    // the block outlives it. The CPU touches the rows only between command buffers (`iterate` waits for each).
    unsafe { dev.newBufferWithBytesNoCopy_length_options_deallocator(ptr, block.bytes(), MTLResourceOptions::StorageModeShared, None) }
}

/// The game's regret and sum arenas, when the GPU can use them in place: every decision's rows
/// in one block each, at the same offset in both, blocks page-aligned and whole pages. `None`:
/// copy.
pub(crate) fn shareable(order: &[(&Node, u32, u32, u32)]) -> Option<[BlockRef<f32>; 2]> {
    const PAGE: usize = 16 << 10;
    let mut blocks: Option<(usize, usize)> = None;
    let mut first = None;
    for &(node, ..) in order {
        let Node::Action(a) = node else { continue };
        let (Some((rb, ro)), Some((sb, so))) = (a.regrets.placement(), a.strat_sum.placement()) else {
            return None;
        };
        if ro != so || a.regrets.len() != a.strat_sum.len() || *blocks.get_or_insert((rb, sb)) != (rb, sb) {
            return None;
        }
        if first.is_none() {
            first = Some([a.regrets.block_ref()?, a.strat_sum.block_ref()?]);
        }
    }
    let f = first?;
    let ok = |b: &BlockRef<f32>| b.ptr() as usize % PAGE == 0 && b.bytes() % PAGE == 0 && b.bytes() >= PAGE;
    (ok(&f[0]) && ok(&f[1]) && f[0].len() == f[1].len()).then_some(f)
}

/// The last-iterate mode's arenas, when the GPU can use them in place: every f32 row in one block, every 8-bit row
/// in one block (each kind on its own), page-aligned and whole pages. `None` for a kind: copy it (or the tree has
/// no row of that kind).
pub(crate) fn shareable_li(order: &[(&Node, u32, u32, u32)]) -> (Option<BlockRef<f32>>, Option<BlockRef<i16>>) {
    const PAGE: usize = 16 << 10;
    fn add<T>(slot: &mut Option<(usize, BlockRef<T>)>, ok: &mut bool, row: &crate::arena::Row<T>) {
        match (row.placement(), slot.as_ref()) {
            (Some((b, _)), None) => match row.block_ref() {
                Some(r) => *slot = Some((b, r)),
                None => *ok = false,
            },
            (Some((b, _)), Some((s, _))) if b == *s => {}
            _ => *ok = false,
        }
    }
    let (mut f, mut q) = (None, None);
    let (mut ok_f, mut ok_q) = (true, true);
    for &(node, ..) in order {
        let Node::Action(a) = node else { continue };
        match a.packed.as_deref() {
            Some(pk) => add(&mut q, &mut ok_q, &pk.regrets),
            None => add(&mut f, &mut ok_f, if a.regrets.is_empty() { &a.strat_sum } else { &a.regrets }),
        }
    }
    fn page<T>(b: &BlockRef<T>) -> bool {
        (b.ptr() as usize).is_multiple_of(PAGE) && b.bytes().is_multiple_of(PAGE) && b.bytes() >= PAGE
    }
    (f.filter(|(_, b)| ok_f && page(b)).map(|x| x.1), q.filter(|(_, b)| ok_q && page(b)).map(|x| x.1))
}

/// The first `len` `T`s of a shared buffer, writable.
///
/// # Safety
/// No other reference to the buffer's contents is alive while the slice is (`&mut Buffer` rules out a second slice
/// of the same handle, not the GPU or a no-copy arena behind it), and no command buffer using it runs;
/// `T` is a plain number type (any bit pattern valid). The length is checked against the buffer's here. (Before
/// the unsafe gate this was a safe function, unchecked, handing out `&mut` from `&Buffer`.)
pub(crate) unsafe fn slice<T: Copy>(b: &mut Buffer, len: usize) -> &mut [T] {
    assert!(len.checked_mul(std::mem::size_of::<T>()).is_some_and(|n| n <= b.length()), "slice past the Metal buffer");
    // SAFETY: `len` `T`s fit in the buffer (asserted); its contents are CPU-visible shared memory, aligned for any
    // `T` (Metal buffers are page-aligned); the caller guarantees exclusive access.
    unsafe { std::slice::from_raw_parts_mut(b.contents().as_ptr() as *mut T, len) }
}

const ACTION: u32 = 0;
const CHANCE: u32 = 1;
const FOLD: u32 = 2;
const SHOW: u32 = 3;

impl GpuSolver {
    /// Whether this machine has a Metal device.
    pub fn available() -> bool {
        MTLCreateSystemDefaultDevice().is_some()
    }

    /// The Metal device's name ("Apple M3 Pro", "Apple Paravirtual device" in a virtual machine): theta tune's
    /// fingerprint and its software-GPU check.
    pub fn device_name() -> Option<String> {
        MTLCreateSystemDefaultDevice().map(|d| d.name().to_string())
    }

    /// Flatten `game` (chip EV, no locks) onto the GPU, starting from its current regrets and
    /// strategy sums and iteration count. A suit-isomorphic build stays reduced (its left-out cards are read through
    /// their twins, as the CPU does, `ChanceNode::mirrors`); with bunching it is expanded first.
    pub fn new(game: &mut Game) -> Result<GpuSolver, String> {
        Self::build(game, true, true)
    }

    /// `new` with copies of the regrets and sums even where the arenas could be shared (the old
    /// path, for tests, which check the two give the same bits, and for measuring the difference).
    pub fn new_with_copies(game: &mut Game) -> Result<GpuSolver, String> {
        Self::build(game, false, true)
    }

    /// `new`, with a suit-isomorphic build expanded to the full tree first when `keep_reduced` is false (the path
    /// before 2026-12-20, for the differential tests and the A/B).
    pub fn with_isomorphism(game: &mut Game, keep_reduced: bool) -> Result<GpuSolver, String> {
        Self::build(game, true, keep_reduced)
    }

    fn build(game: &mut Game, share: bool, keep_reduced: bool) -> Result<GpuSolver, String> {
        if game.is_compressed() {
            return Err("the GPU has f32 and compact storage only (16-bit runs on the CPU)".into());
        }
        if let Some(b) = game.bunching() {
            if b.method != crate::bunching::BunchingMethod::Exact {
                return Err(format!("the GPU has exact bunching only (method {:?} runs on the CPU)", b.method));
            }
        }
        if !game.strategy_locks().is_empty() {
            return Err("GPU prototype: no locks".into());
        }
        if game.trust().is_some() {
            return Err("the trust-the-read game runs on the CPU".into());
        }
        let li = last_iterate_mode(game)?;
        // A reduced tree stays reduced (the chance nodes' mirrors below), except with bunching, whose weights the
        // terminal kernel reads per dealt board.
        if !keep_reduced || game.bunching().is_some() {
            game.expand_isomorphic();
        }
        // The GPU flattens the tree node by node: the compact storage's shared river subtrees are built for good (the
        // river's node metadata again; the GPU's working buffers are several times the rows anyway).
        game.unshare_rivers();
        // The regrets in `regrets` (a parked last-iterate game keeps them in `strat_sum`).
        game.unpark_last_iterate();
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let n = [game.t.hands[0].len() as u32, game.t.hands[1].len() as u32];
        let maxh = n[0].max(n[1]);
        // The prefix-sum terminal kernel's threadgroup rows are sized by the larger range (`term_ps`).
        let lib = dev
            .newLibraryWithSource_options_error(&NSString::from_str(&format!("#define PS_MAXH {}\n{SHADER}", maxh.max(1))), None)
            .map_err(|e| format!("Metal shader: {}", e.localizedDescription()))?;
        let pipe = |name: &str| -> Result<Pipeline, String> {
            let f = lib.newFunctionWithName(&NSString::from_str(name)).ok_or(format!("no kernel {name}"))?;
            dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline {name}: {}", e.localizedDescription()))
        };
        if li && maxh as usize > 1326 {
            return Err(format!("{maxh} hands: at most 1326"));
        }
        // Breadth-first order: each depth is contiguous, and children of a node are contiguous.
        let mut order: Vec<(&Node, u32, u32, u32)> = vec![(&game.root, u32::MAX, 0, 255)];
        let mut levels = vec![];
        let mut first = vec![];
        let mut lo = 0usize;
        while lo < order.len() {
            let hi = order.len();
            levels.push((lo as u32, hi as u32));
            for v in lo..hi {
                first.push(order.len() as u32);
                let node = order[v].0;
                match node {
                    Node::Action(a) => {
                        for (i, c) in a.children.iter().enumerate() {
                            order.push((c, v as u32, i as u32, 255));
                        }
                    }
                    Node::Chance(ch) => {
                        for (c, &card) in ch.children().iter().zip(&ch.cards) {
                            order.push((c, v as u32, 0, card as u32));
                        }
                    }
                    _ => {}
                }
            }
            lo = hi;
        }
        let nn = order.len();
        let mut kind = vec![0u32; nn];
        let mut player = vec![0u32; nn];
        let mut parent = vec![0u32; nn];
        let mut edge = vec![0u32; nn];
        let mut card = vec![255u32; nn];
        let mut nch = vec![0u32; nn];
        let mut soff = vec![0u32; nn];
        let mut weight = vec![0f32; nn];
        let mut board = vec![0u32; nn];
        let mut coef = vec![[0f32; 4]; nn * 2];
        let mut act = vec![];
        let mut terms = vec![];
        // Entries of regrets / strategy sums so far (the numbers are copied below, straight into
        // the shared buffers).
        let mut entries = 0usize;
        let shared = if share && !li { shareable(&order) } else { None };
        let mut act_soff = vec![];
        // The last-iterate mode: each row's offset, an 8-bit row's scale (-1: an f32 row), the 8-bit decisions.
        let shared_li = if share && li { shareable_li(&order) } else { (None, None) };
        let mut roff = vec![0u32; nn];
        let mut rscale = vec![-1f32; nn];
        // Each 8-bit row's left-out hands (one table per `Live`, shared by its board's decisions).
        let mut loff = vec![u32::MAX; nn];
        let mut ltab: Vec<u32> = vec![];
        let mut lseen: std::collections::HashMap<*const crate::tree::Live, u32> = std::collections::HashMap::new();
        let mut act_roff = vec![];
        let mut fp8_at: Vec<u32> = vec![];
        let (mut f32_len, mut fp8_len) = (0usize, 0usize);
        let mut boards: Vec<u64> = vec![];
        // (chance node, representative's child index, suit pair, the left-out card) of every left-out card.
        let mut mirrors: Vec<(u32, u32, u32, u32)> = vec![];
        let mut items: Vec<[u32; 4]> = vec![];
        let mut item_off: Vec<u32> = vec![];
        let mut tables: Vec<&crate::tree::Showdown> = vec![];
        for (v, &(node, par, e, c)) in order.iter().enumerate() {
            parent[v] = par;
            edge[v] = e;
            card[v] = c;
            match node {
                Node::Action(a) => {
                    kind[v] = ACTION;
                    player[v] = a.player as u32;
                    nch[v] = a.children.len() as u32;
                    if a.strategy_lock().is_some() || a.locked || a.frozen().is_some() {
                        return Err("GPU prototype: no locks".into());
                    }
                    if li {
                        // The current strategy packed breadth-first; the regrets at their own offsets.
                        let too_big = || "the tree is too big for the GPU (2^32 entries)".to_string();
                        soff[v] = u32::try_from(entries).map_err(|_| too_big())?;
                        let off = match a.packed.as_deref() {
                            Some(pk) => {
                                rscale[v] = pk.regret_scale;
                                if let Some(l) = pk.live.as_deref() {
                                    loff[v] = *lseen.entry(l as *const _).or_insert_with(|| {
                                        let at = ltab.len() as u32;
                                        let mut idx = vec![0u32; l.n];
                                        let mut list = Vec::with_capacity(l.kept());
                                        let mut b = l.blocked.iter().peekable();
                                        for (h, x) in idx.iter_mut().enumerate() {
                                            if b.peek().is_some_and(|&&q| q as usize == h) {
                                                b.next();
                                                *x = u32::MAX;
                                            } else {
                                                *x = list.len() as u32;
                                                list.push(h as u32);
                                            }
                                        }
                                        ltab.push(l.kept() as u32);
                                        ltab.extend(idx);
                                        ltab.extend(list);
                                        at
                                    });
                                }
                                let off = match &shared_li.1 {
                                    Some(_) => pk.regrets.placement().map_or(0, |(_, o)| o),
                                    None => fp8_len,
                                };
                                fp8_len += pk.regrets.len();
                                fp8_at.push(v as u32);
                                entries += pk.entries();
                                off
                            }
                            None => {
                                let off = match &shared_li.0 {
                                    Some(_) => a.regrets.placement().map_or(0, |(_, o)| o),
                                    None => f32_len,
                                };
                                f32_len += a.regrets.len();
                                entries += a.regrets.len();
                                off
                            }
                        };
                        roff[v] = u32::try_from(off).map_err(|_| too_big())?;
                        act_roff.push(roff[v]);
                        act_soff.push(soff[v]);
                        act.push(v as u32);
                    } else {
                        // Shared: the row's own offset in the arena; else packed breadth-first.
                        soff[v] = match &shared {
                            Some(_) => a.regrets.placement().map_or(0, |(_, o)| o) as u32,
                            None => entries as u32,
                        };
                        act_soff.push(soff[v]);
                        entries += a.strat_sum.len();
                        act.push(v as u32);
                    }
                }
                Node::Chance(ch) => {
                    kind[v] = CHANCE;
                    nch[v] = ch.children().len() as u32;
                    weight[v] = ch.weight as f32;
                    // The cards left out (suit isomorphism): each reads its representative's value row with the
                    // traverser's hands permuted (`fast::chance_sum`'s mirrors).
                    for m in ch.mirrors.iter() {
                        mirrors.push((v as u32, m.rep as u32, m.pair as u32, m.card as u32));
                    }
                }
                Node::Fold { .. } => {
                    kind[v] = FOLD;
                    terms.push(v as u32);
                    let c = terminal_coefs(game, node);
                    coef[v * 2] = c[0];
                    coef[v * 2 + 1] = c[1];
                }
                Node::Showdown { table, .. } => {
                    kind[v] = SHOW;
                    terms.push(v as u32);
                    let c = terminal_coefs(game, node);
                    coef[v * 2] = c[0];
                    coef[v * 2 + 1] = c[1];
                    let key = std::sync::Arc::as_ptr(table) as u64;
                    let b = match boards.iter().position(|&k| k == key) {
                        Some(b) => b,
                        None => {
                            boards.push(key);
                            tables.push(table);
                            boards.len() - 1
                        }
                    };
                    board[v] = b as u32;
                }
            }
        }
        // Exact bunching: each terminal's board (root board and the cards dealt on its path) and
        // that board's matrix, in the natural hand order (an `ExactRiver` board is stored by
        // strength: put back).
        let mut bmat: Vec<f32> = vec![];
        let mut boff = vec![0u64; nn];
        if let Some(bun) = game.bunching() {
            let root_mask = game.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
            let mut mask = vec![root_mask; nn];
            let mut at: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
            let (n0, n1) = (n[0] as usize, n[1] as usize);
            for v in 1..nn {
                let par = parent[v] as usize;
                mask[v] = mask[par] | if card[v] != 255 { 1u64 << card[v] } else { 0 };
                if kind[v] < FOLD {
                    continue;
                }
                let key = mask[v];
                let off = match at.get(&key) {
                    Some(&o) => o,
                    None => {
                        let o = bmat.len() as u64;
                        let mut nat = vec![0f32; n0 * n1];
                        match bun.at(key) {
                            crate::bunching::BoardWeights::Exact { m } => nat.copy_from_slice(&m[..n0 * n1]),
                            crate::bunching::BoardWeights::ExactRiver { ord, m, .. } => {
                                let k1 = ord[1].len();
                                for (i, &h) in ord[0].iter().enumerate() {
                                    for (j, &g) in ord[1].iter().enumerate() {
                                        nat[h as usize * n1 + g as usize] = m[i * k1 + j];
                                    }
                                }
                            }
                            _ => return Err("the GPU has exact bunching only".into()),
                        }
                        bmat.extend(nat);
                        at.insert(key, o);
                        o
                    }
                };
                boff[v] = off;
            }
        }
        let act_p: [Vec<u32>; 2] = [0, 1].map(|q| act.iter().copied().filter(|&v| player[v as usize] == q).collect());
        for t in &tables {
            for p in 0..2 {
                item_off.push(items.len() as u32);
                for it in &t.items[p] {
                    items.push([it.strength, it.index as u32, it.cards[0] as u32 | (it.cards[1] as u32) << 8, 0]);
                }
            }
        }
        item_off.push(items.len() as u32);
        // Mirrors by chance node: node v's are mir[moff[v]..moff[v + 1]], each (representative's node, suit pair, card,
        // 0); `perm` the hand permutation of each player and suit pair (the identity where a range is not symmetric).
        let mut moff = vec![0u32; nn + 1];
        let mut mir: Vec<[u32; 4]> = Vec::with_capacity(mirrors.len());
        {
            let mut k = 0;
            for v in 0..nn {
                moff[v] = mir.len() as u32;
                while k < mirrors.len() && mirrors[k].0 as usize == v {
                    let (_, rep, pair, card) = mirrors[k];
                    mir.push([first[v] + rep, pair, card, 0]);
                    k += 1;
                }
            }
            moff[nn] = mir.len() as u32;
            debug_assert_eq!(k, mirrors.len());
        }
        // A reduced tree's symmetry per node (`symm`): the swaps its board keeps (a terminal: its parent's board), and
        // each player's orbit representatives per mask.
        let reduced = game.is_isomorphic();
        let mut nmask = vec![0u32; nn];
        if reduced {
            let sym = game.t.sym_pairs();
            for (v, &(node, par, ..)) in order.iter().enumerate() {
                nmask[v] = match node {
                    Node::Action(a) => crate::subtree_plan::board_sym_mask(&a.board, &sym),
                    Node::Chance(c) => crate::subtree_plan::board_sym_mask(&c.board, &sym),
                    _ => nmask[par as usize],
                };
            }
        }
        let orb = if reduced { crate::subtree_plan::orbit_table(game, maxh as usize) } else { vec![0u32] };
        let mut perm = vec![0u32; 2 * 6 * maxh as usize];
        for q in 0..2 {
            for pair in 0..6 {
                let row = &mut perm[(q * 6 + pair) * maxh as usize..(q * 6 + pair + 1) * maxh as usize];
                match game.t.suit_perm[q].get(pair).and_then(|x| x.as_ref()) {
                    Some(pm) => row[..pm.len()].copy_from_slice(pm),
                    None => row.iter_mut().enumerate().for_each(|(h, x)| *x = h as u32),
                }
            }
        }
        // The prefix-sum terminal kernel's sweep layouts (the subtree kernel's): 0 = folds, 1 + b = showdown board b.
        let (ps_oh, ps_th, ps_loff, ps_seg) = crate::subtree_plan::layouts(game, n, &tables)?;
        let mut strength: Vec<u32> = vec![];
        for t in &tables {
            for p in 0..2 {
                let mut row = vec![0u32; n[p] as usize];
                for it in &t.items[p][1..t.items[p].len() - 1] {
                    row[it.index as usize] = it.strength;
                }
                strength.extend(row);
            }
        }
        let hands: Vec<u32> = (0..2).flat_map(|p| game.t.hands[p].iter().map(|&(a, b)| a as u32 | (b as u32) << 8)).collect();
        let same: Vec<i32> = (0..2).flat_map(|p| game.t.same[p].iter().copied()).collect();
        let rs = (n[0] + n[1]) as usize;
        let mut reach0 = vec![0f32; rs];
        reach0[..n[0] as usize].copy_from_slice(&game.t.weights[0]);
        reach0[n[0] as usize..].copy_from_slice(&game.t.weights[1]);
        // Reach rows only for decisions, chance nodes and terminals below a chance node (the
        // other terminals read their parent's).
        let mut rslot = vec![u32::MAX; nn];
        let mut slots = 0u32;
        for v in 0..nn {
            if kind[v] < FOLD || parent[v] == u32::MAX || kind[parent[v] as usize] == CHANCE {
                rslot[v] = slots;
                slots += 1;
            }
        }
        if let Some([r, _]) = &shared {
            // Indexed by arena offsets: the whole block.
            entries = r.len();
        }
        let mut reach = zeros(&dev, slots as usize * rs * 4)?;
        // SAFETY: `reach` was just made (`slots * rs` floats, slots >= 1) and nothing else refers to it.
        unsafe { slice::<f32>(&mut reach, rs) }.copy_from_slice(&reach0);
        // cfv: one row of maxh per node.
        let cfv = zeros(&dev, nn * maxh as usize * 4)?;
        let mut b = Bufs {
            kind: buffer(&dev, &kind)?,
            player: buffer(&dev, &player)?,
            parent: buffer(&dev, &parent)?,
            edge: buffer(&dev, &edge)?,
            card: buffer(&dev, &card)?,
            first: buffer(&dev, &first)?,
            nch: buffer(&dev, &nch)?,
            soff: buffer(&dev, &soff)?,
            act: buffer(&dev, &act)?,
            act_p: [buffer(&dev, &act_p[0])?, buffer(&dev, &act_p[1])?],
            terms: buffer(&dev, &terms)?,
            coef: buffer(&dev, &coef)?,
            weight: buffer(&dev, &weight)?,
            board: buffer(&dev, &board)?,
            items: buffer(&dev, &items)?,
            item_off: buffer(&dev, &item_off)?,
            strength: buffer(&dev, &strength)?,
            hands: buffer(&dev, &hands)?,
            same: buffer(&dev, &same)?,
            strat: zeros(&dev, entries * 4)?,
            regrets: match (&shared, &shared_li.0) {
                (Some([r, _]), _) => wrap(&dev, r).ok_or("Metal: no-copy buffer failed")?,
                (None, Some(r)) => wrap(&dev, r).ok_or("Metal: no-copy buffer failed")?,
                (None, None) => zeros(&dev, if li { f32_len } else { entries } * 4)?,
            },
            // No sums in the last-iterate mode.
            ssum: match &shared {
                Some([_, s]) => wrap(&dev, s).ok_or("Metal: no-copy buffer failed")?,
                None => zeros(&dev, if li { 0 } else { entries } * 4)?,
            },
            reach,
            cfv,
            rslot: buffer(&dev, &rslot)?,
            alive: zeros(&dev, nn * 4)?,
            scratch: zeros(&dev, 16)?,
            bmat: buffer(&dev, &bmat)?,
            boff: buffer(&dev, &boff)?,
            ps_oh: buffer(&dev, &ps_oh)?,
            ps_th: buffer(&dev, &ps_th)?,
            ps_loff: buffer(&dev, &ps_loff)?,
            ps_seg: buffer(&dev, &ps_seg)?,
            moff: buffer(&dev, &moff)?,
            mir: buffer(&dev, &mir)?,
            perm: buffer(&dev, &perm)?,
            nmask: buffer(&dev, &nmask)?,
            orb: buffer(&dev, &orb)?,
        };
        // The last-iterate mode: copies of the rows the arenas could not lend (f32 rows, 8-bit words), the 8-bit
        // decisions by level and player, the kernels (fast math off).
        let li = if li {
            let mut fp8 = match &shared_li.1 {
                Some(q) => wrap(&dev, q).ok_or("Metal: no-copy buffer failed")?,
                None => zeros(&dev, fp8_len * 2)?,
            };
            {
                // SAFETY: each is a new buffer of ours when not shared (`f32_len` floats / `fp8_len` words), used by
                // no command yet, and these slices are the only references to them until the block ends; a shared one
                // is not touched (`None`).
                let mut r: Option<&mut [f32]> = if shared_li.0.is_none() { Some(unsafe { slice(&mut b.regrets, f32_len) }) } else { None };
                // SAFETY: as above.
                let mut q: Option<&mut [i16]> = if shared_li.1.is_none() { Some(unsafe { slice(&mut fp8, fp8_len) }) } else { None };
                let mut k = 0usize;
                for &(node, ..) in &order {
                    let Node::Action(a) = node else { continue };
                    let off = act_roff[k] as usize;
                    k += 1;
                    match (a.packed.as_deref(), &mut r, &mut q) {
                        (Some(pk), _, Some(q)) => q[off..off + pk.regrets.len()].copy_from_slice(&pk.regrets),
                        (None, Some(r), _) => r[off..off + a.regrets.len()].copy_from_slice(&a.regrets),
                        _ => {}
                    }
                }
            }
            // Level of each node, then each level's 8-bit decisions by player.
            let mut level_of = vec![0u32; nn];
            for (l, &(lo, hi)) in levels.iter().enumerate() {
                level_of[lo as usize..hi as usize].fill(l as u32);
            }
            let mut list8 = vec![];
            let mut lvl8 = vec![[(0u32, 0u32); 2]; levels.len()];
            for (l, slot) in lvl8.iter_mut().enumerate() {
                for (q, s) in slot.iter_mut().enumerate() {
                    let lo = list8.len() as u32;
                    list8.extend(fp8_at.iter().copied().filter(|&v| level_of[v as usize] == l as u32 && player[v as usize] == q as u32));
                    *s = (lo, list8.len() as u32);
                }
            }
            let opts = MTLCompileOptions::new();
            #[allow(deprecated)]
            opts.setFastMathEnabled(false);
            let lib = dev
                .newLibraryWithSource_options_error(&NSString::from_str(&shader_li()), Some(&opts))
                .map_err(|e| format!("Metal shader (last iterate): {}", e.localizedDescription()))?;
            let pipe = |name: &str| -> Result<Pipeline, String> {
                let f = lib.newFunctionWithName(&NSString::from_str(name)).ok_or(format!("no kernel {name}"))?;
                dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline {name}: {}", e.localizedDescription()))
            };
            let up8 = pipe("up8")?;
            if up8.maxTotalThreadsPerThreadgroup() < TG8 {
                return Err(format!("Metal: the 8-bit update needs {TG8} threads per threadgroup, the GPU allows {}", up8.maxTotalThreadsPerThreadgroup()));
            }
            Some(Li {
                rm: pipe("rm_li")?,
                up: pipe("up_li")?,
                up8,
                roff: buffer(&dev, &roff)?,
                scale: buffer(&dev, &rscale)?,
                fp8,
                loff: buffer(&dev, &loff)?,
                ltab: buffer(&dev, &ltab)?,
                list8: buffer(&dev, &list8)?,
                lvl8,
                shared_f32: shared_li.0,
                shared_fp8: shared_li.1,
                f32_len,
                fp8_len,
                f32_rows: act.len() - fp8_at.len(),
                fp8_rows: fp8_at.len(),
                act_node: act.clone(),
                act_roff,
            })
        } else {
            None
        };
        // Copied: the regrets and strategy sums, decision by decision in the flattened
        // (breadth-first) order, into the buffers. Shared: already there.
        if shared.is_none() && li.is_none() {
            // SAFETY: not shared, so both are new buffers of `entries` floats of ours, distinct, used by no command
            // yet; these two slices are the only references to them until the loop ends.
            let r: &mut [f32] = unsafe { slice(&mut b.regrets, entries) };
            // SAFETY: as above.
            let ss: &mut [f32] = unsafe { slice(&mut b.ssum, entries) };
            let mut queue: std::collections::VecDeque<&mut Node> = std::collections::VecDeque::new();
            queue.push_back(&mut game.root);
            let mut off = 0usize;
            while let Some(node) = queue.pop_front() {
                match node {
                    Node::Action(a) => {
                        let m = a.strat_sum.len();
                        r[off..off + m].copy_from_slice(&a.regrets);
                        ss[off..off + m].copy_from_slice(&a.strat_sum);
                        off += m;
                        queue.extend(a.children.iter_mut());
                    }
                    Node::Chance(c) => queue.extend(c.children_mut().iter_mut()),
                    _ => {}
                }
            }
        }
        Ok(GpuSolver {
            queue: dev.newCommandQueue().ok_or("no Metal command queue")?,
            rm: pipe("rm")?,
            down: pipe("down")?,
            term: pipe("term")?,
            up: pipe("up")?,
            term2: pipe("term2")?,
            term_tg: pipe("term_tg")?,
            term_ps: pipe("term_ps")?,
            term_bx: pipe("term_bx")?,
            symm: pipe("symm")?,
            sym: reduced && nmask.iter().any(|&m| m != 0),
            bunched: game.bunching().is_some(),
            ps: true,
            tg: true,
            direct: false,
            levels,
            n,
            maxh,
            nodes: nn as u32,
            act_nodes: act.len() as u32,
            act_of: [act_p[0].len() as u32, act_p[1].len() as u32],
            primed: false,
            terms: terms.len() as u32,
            iteration: game.iteration,
            b,
            dev,
            slots,
            entries,
            shared,
            act_soff,
            li,
        })
    }

    /// Whether the regret and strategy-sum buffers are the game's own arenas (no copies). In the last-iterate mode:
    /// every kind of row the tree has (f32, 8-bit) is the game's own arena.
    pub fn is_shared(&self) -> bool {
        match &self.li {
            Some(l) => (l.f32_rows == 0 || l.shared_f32.is_some()) && (l.fp8_rows == 0 || l.shared_fp8.is_some()),
            None => self.shared.is_some(),
        }
    }

    /// Whether this solver runs the last-iterate mode (DCFR+ without sums: low_memory, the compact storage).
    pub fn is_last_iterate(&self) -> bool {
        self.li.is_some()
    }

    /// Terminal kernel: `false` (default) the CPU's sequential sweep, 8 threads per terminal;
    /// `true` one thread per terminal and hand, a direct loop over the opponent's hands (n^2;
    /// measured 2.6x slower on the turn benchmark).
    pub fn set_direct_terminals(&mut self, on: bool) {
        self.direct = on;
    }

    /// Terminal kernel: `true` (default) prefix sums over the sweep layouts (`term_ps`, O(m_o + m_p) per terminal,
    /// GTOpen 1.55.3's idea; results/gtopen_port_2026-12-20); `false` the kernel before it (`term_tg`, or the others
    /// by `set_threadgroup_terminals` / `set_direct_terminals`), for the agreement tests and the A/B.
    pub fn set_prefix_terminals(&mut self, on: bool) {
        self.ps = on;
    }

    /// Terminal kernel of the default (non-direct) path: `true` (default) a threadgroup of 64
    /// threads per terminal with prefix sums; `false` 8 threads per terminal, each a sequential
    /// sweep.
    pub fn set_threadgroup_terminals(&mut self, on: bool) {
        self.tg = on;
        if !on && self.b.scratch.length() < self.nodes as usize * self.maxh as usize * 4 {
            self.b.scratch = zeros(&self.dev, self.nodes as usize * self.maxh as usize * 4).expect("Metal: scratch buffer");
        }
    }

    /// Bytes of the prefix-sum terminal kernel's sweep layouts (`term_ps`), part of `bytes`.
    pub fn layout_bytes(&self) -> usize {
        self.b.ps_oh.length() + self.b.ps_th.length() + self.b.ps_loff.length() + self.b.ps_seg.length()
    }

    /// Bytes held on the GPU (shared memory) beyond the game's own: the current strategy, and
    /// copies of the regrets and sums unless they are shared.
    pub fn bytes(&self) -> usize {
        let nn = self.nodes as usize;
        let rows = match &self.li {
            // The current strategy (4 bytes per entry), each row's offset and scale, and copies of the rows the
            // arenas could not lend.
            Some(l) => {
                self.entries * 4
                    + nn * 8
                    + if l.shared_f32.is_some() { 0 } else { l.f32_len * 4 }
                    + if l.shared_fp8.is_some() { 0 } else { l.fp8_len * 2 }
                    + l.list8.length()
            }
            None => self.entries * if self.shared.is_some() { 4 } else { 12 },
        };
        rows + self.slots as usize * (self.n[0] + self.n[1]) as usize * 4 + nn * self.maxh as usize * 4 + nn * 48
            + self.b.scratch.length()
            + self.b.bmat.length()
            + self.b.ps_oh.length()
            + self.b.ps_th.length()
            + self.b.ps_loff.length()
            + self.b.ps_seg.length()
    }

    /// `count` iterations in one command buffer: DCFR, or DCFR+ without sums in the last-iterate mode.
    pub fn iterate(&mut self, count: u32) {
        let cb = self.queue.commandBuffer().expect("Metal command buffer");
        let enc = cb.computeCommandEncoder().expect("Metal encoder");
        // SAFETY: binds a live buffer of ours at offset 0 to slot `i` of the encoder; every kernel reads its slots
        // within the lengths the flattening gave the buffers.
        let set = |i: usize, b: &Buffer| unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, i) };
        // SAFETY: copies `size_of::<Params>()` bytes from the live `p` into the command (setBytes copies at once);
        // `Params` is `repr(C)` plain numbers, as the shader declares it.
        let params = |p: &Params| unsafe { enc.setBytes_length_atIndex(NonNull::from(p).cast::<c_void>(), std::mem::size_of::<Params>(), 0) };
        let grid2 = |x: u32, y: u32| {
            enc.dispatchThreads_threadsPerThreadgroup(
                MTLSize { width: x as usize, height: y as usize, depth: 1 },
                MTLSize { width: 64.min(x as usize).max(1), height: 1, depth: 1 },
            )
        };
        for _ in 0..count {
            self.iteration += 1;
            let t = self.iteration as f64;
            let prev = t - 1.0;
            // DCFR+ (`CfrVariant::step`): the same positive discount, negative regrets clipped (neg 0), no sums.
            let pos = if prev > 0.0 { let q = prev * prev.sqrt(); (q / (q + 1.0)) as f32 } else { 0.0 };
            let neg = if prev > 0.0 && self.li.is_none() { 0.5 } else { 0.0 };
            let gamma = { let r = prev / t; (r * r) as f32 };
            for trav in 0..2u32 {
                let stamp = self.iteration.wrapping_mul(2).wrapping_add(trav + 1);
                let base = Params { lo: 0, count: 0, trav, maxh: self.maxh, n0: self.n[0], n1: self.n[1], pos, neg, gamma, only: 2, stamp };
                // Regret matching and reaches: only the player updated in the previous pass
                // (1 - trav) changed since, except on the first pass.
                let q = 1 - trav;
                let all = !self.primed;
                self.primed = true;
                let (list, count) = if all { (&self.b.act, self.act_nodes) } else { (&self.b.act_p[q as usize], self.act_of[q as usize]) };
                params(&Params { count, ..base });
                match &self.li {
                    Some(l) => {
                        enc.setComputePipelineState(&l.rm);
                        for (i, b) in [list, &self.b.player, &self.b.nch, &self.b.soff, &self.b.regrets, &self.b.strat, &l.roff, &l.fp8, &l.scale, &l.loff, &l.ltab]
                            .into_iter()
                            .enumerate()
                        {
                            set(i + 1, b);
                        }
                    }
                    None => {
                        enc.setComputePipelineState(&self.rm);
                        for (i, b) in [list, &self.b.player, &self.b.nch, &self.b.soff, &self.b.regrets, &self.b.strat].into_iter().enumerate() {
                            set(i + 1, b);
                        }
                    }
                }
                if count > 0 {
                    grid2(self.maxh, count);
                }
                // Reaches, root to leaves.
                enc.setComputePipelineState(&self.down);
                for (i, b) in
                    [&self.b.kind, &self.b.player, &self.b.parent, &self.b.edge, &self.b.card, &self.b.soff, &self.b.strat, &self.b.reach, &self.b.hands, &self.b.rslot, &self.b.alive]
                        .into_iter()
                    .enumerate()
                {
                    set(i + 1, b);
                }
                for &(lo, hi) in &self.levels[1..] {
                    params(&Params { lo, count: hi - lo, only: if all { 2 } else { q }, ..base });
                    grid2(if all { 2 * self.maxh } else { self.maxh }, hi - lo);
                }
                // Terminals.
                if self.bunched {
                    enc.setComputePipelineState(&self.term_bx);
                    params(&Params { count: self.terms, ..base });
                    for (i, b) in [
                        &self.b.terms, &self.b.kind, &self.b.coef, &self.b.reach, &self.b.cfv, &self.b.board, &self.b.strength, &self.b.parent,
                        &self.b.player, &self.b.edge, &self.b.soff, &self.b.strat, &self.b.rslot, &self.b.bmat, &self.b.boff,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        set(i + 1, b);
                    }
                    grid2(self.maxh, self.terms);
                } else if self.direct {
                    enc.setComputePipelineState(&self.term2);
                    params(&Params { count: self.terms, ..base });
                    for (i, b) in [
                        &self.b.terms, &self.b.kind, &self.b.coef, &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.board, &self.b.strength,
                        &self.b.parent, &self.b.player, &self.b.edge, &self.b.soff, &self.b.strat, &self.b.rslot,
                    ]
                        .into_iter()
                        .enumerate()
                    {
                        set(i + 1, b);
                    }
                    grid2(self.maxh, self.terms);
                } else if self.ps {
                    enc.setComputePipelineState(&self.term_ps);
                    params(&Params { count: self.terms, ..base });
                    for (i, b) in [
                        &self.b.terms, &self.b.kind, &self.b.coef, &self.b.reach, &self.b.cfv, &self.b.board, &self.b.parent, &self.b.player,
                        &self.b.edge, &self.b.soff, &self.b.strat, &self.b.rslot, &self.b.ps_oh, &self.b.ps_th, &self.b.ps_loff, &self.b.ps_seg,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        set(i + 1, b);
                    }
                    enc.dispatchThreadgroups_threadsPerThreadgroup(
                        MTLSize { width: self.terms as usize, height: 1, depth: 1 },
                        MTLSize { width: PS_TG, height: 1, depth: 1 },
                    );
                } else {
                    enc.setComputePipelineState(if self.tg { &self.term_tg } else { &self.term });
                    params(&Params { count: self.terms, ..base });
                    for (i, b) in [
                        &self.b.terms, &self.b.kind, &self.b.coef, &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.same, &self.b.board, &self.b.items,
                        &self.b.item_off, &self.b.parent, &self.b.player, &self.b.edge, &self.b.soff, &self.b.strat, &self.b.strength,
                        &self.b.rslot, &self.b.scratch,
                    ]
                        .into_iter()
                        .enumerate()
                    {
                        set(i + 1, b);
                    }
                    if self.tg {
                        enc.dispatchThreadgroups_threadsPerThreadgroup(
                            MTLSize { width: self.terms as usize, height: 1, depth: 1 },
                            MTLSize { width: 64, height: 1, depth: 1 },
                        );
                    } else {
                        enc.dispatchThreads_threadsPerThreadgroup(
                            MTLSize { width: 8, height: self.terms as usize, depth: 1 },
                            MTLSize { width: 8, height: 4, depth: 1 },
                        );
                    }
                }
                // Values and updates, leaves to root.
                if let Some(l) = &self.li {
                    // Each level: values and the f32 rows' updates, then the traverser's 8-bit rows (a threadgroup
                    // each), which read the values of the level below only.
                    let up_li = [
                        &self.b.kind, &self.b.player, &self.b.first, &self.b.nch, &self.b.card, &self.b.soff, &self.b.strat, &self.b.regrets, &l.roff,
                        &l.scale, &self.b.cfv, &self.b.hands, &self.b.weight, &self.b.parent, &self.b.alive, &self.b.moff, &self.b.mir,
                        &self.b.perm,
                    ];
                    let up8 = [
                        &l.list8, &self.b.first, &self.b.nch, &self.b.soff, &self.b.strat, &self.b.cfv, &l.roff, &l.fp8, &l.scale, &self.b.parent,
                        &self.b.alive, &l.loff, &l.ltab,
                    ];
                    for (lvl, &(lo, hi)) in self.levels.iter().enumerate().rev() {
                        enc.setComputePipelineState(&l.up);
                        for (i, b) in up_li.into_iter().enumerate() {
                            set(i + 1, b);
                        }
                        params(&Params { lo, count: hi - lo, ..base });
                        grid2(self.maxh, hi - lo);
                        let (a, z) = l.lvl8[lvl][trav as usize];
                        if z > a {
                            enc.setComputePipelineState(&l.up8);
                            for (i, b) in up8.into_iter().enumerate() {
                                set(i + 1, b);
                            }
                            params(&Params { lo: a, count: z - a, ..base });
                            enc.dispatchThreadgroups_threadsPerThreadgroup(
                                MTLSize { width: (z - a) as usize, height: 1, depth: 1 },
                                MTLSize { width: TG8, height: 1, depth: 1 },
                            );
                        }
                        if self.sym {
                            enc.setComputePipelineState(&self.symm);
                            for (i, b) in [&self.b.kind, &self.b.player, &self.b.parent, &self.b.cfv, &self.b.nmask, &self.b.orb].into_iter().enumerate() {
                                set(i + 1, b);
                            }
                            params(&Params { lo, count: hi - lo, ..base });
                            grid2(self.maxh, hi - lo);
                        }
                    }
                    continue;
                }
                enc.setComputePipelineState(&self.up);
                for (i, b) in [
                    &self.b.kind, &self.b.player, &self.b.first, &self.b.nch, &self.b.card, &self.b.soff, &self.b.strat, &self.b.regrets, &self.b.ssum,
                    &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.weight, &self.b.rslot, &self.b.parent, &self.b.alive, &self.b.moff,
                    &self.b.mir, &self.b.perm,
                ]
                .into_iter()
                .enumerate()
                {
                    set(i + 1, b);
                }
                let up_bufs = [
                    &self.b.kind, &self.b.player, &self.b.first, &self.b.nch, &self.b.card, &self.b.soff, &self.b.strat, &self.b.regrets, &self.b.ssum,
                    &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.weight, &self.b.rslot, &self.b.parent, &self.b.alive, &self.b.moff,
                    &self.b.mir, &self.b.perm,
                ];
                for &(lo, hi) in self.levels.iter().rev() {
                    params(&Params { lo, count: hi - lo, ..base });
                    grid2(self.maxh, hi - lo);
                    if self.sym {
                        enc.setComputePipelineState(&self.symm);
                        for (i, b) in [&self.b.kind, &self.b.player, &self.b.parent, &self.b.cfv, &self.b.nmask, &self.b.orb].into_iter().enumerate() {
                            set(i + 1, b);
                        }
                        grid2(self.maxh, hi - lo);
                        enc.setComputePipelineState(&self.up);
                        for (i, b) in up_bufs.into_iter().enumerate() {
                            set(i + 1, b);
                        }
                    }
                }
            }
        }
        enc.endEncoding();
        cb.commit();
        cb.waitUntilCompleted();
    }

    /// Copy the GPU's regrets, strategy sums and iteration count back into `game` (the same
    /// game this solver was built from).
    pub fn write_back(&self, game: &mut Game) {
        self.copy_back(game, true);
    }

    /// The end of a run: the GPU's working buffers (values, reaches, current strategy, bunching
    /// matrices) are released first, then the regrets and strategy sums go back into the game, so
    /// the game's regrets come back in the room those buffers held (the peak stays at the
    /// solve's own).
    pub fn finish(mut self, game: &mut Game) {
        for b in [&mut self.b.cfv, &mut self.b.reach, &mut self.b.strat, &mut self.b.scratch, &mut self.b.bmat] {
            *b = zeros(&self.dev, 16).expect("Metal: buffer allocation failed");
        }
        self.copy_back(game, true);
    }

    /// Only the strategy sums and the iteration count (what the CPU's readers use: average
    /// strategies, exploitability, EVs), during a run whose regrets stay on the GPU. In the last-iterate mode the
    /// regrets are the answer: the rows the arenas could not lend and every 8-bit row's scale (which lives in the
    /// node, so it is always copied; one f32 per river decision).
    pub fn sync_strategy_sums(&self, game: &mut Game) {
        self.copy_back(game, false);
    }

    fn copy_back(&self, game: &mut Game, regrets_too: bool) {
        if let Some(l) = &self.li {
            return self.copy_back_li(l, game);
        }
        // Raw pointers, not slices over the whole buffers: shared buffers are the game's own
        // rows, which `game` may borrow; only rows outside them are read here.
        let regrets = self.b.regrets.contents().as_ptr() as *const f32;
        let ssum = self.b.ssum.contents().as_ptr() as *const f32;
        let row = |base: *const f32, off: usize, m: usize| -> &[f32] {
            assert!(off + m <= self.entries, "GPU row out of range");
            let at = base.wrapping_add(off);
            // SAFETY: `off + m <= entries`, the floats the buffer holds (asserted); the command buffers have finished
            // (`iterate` waits), and a shared buffer's rows the game also owns are skipped by the caller, so nothing
            // writes these floats while the slice is read.
            unsafe { std::slice::from_raw_parts(at, m) }
        };
        let (rb, sb) = match &self.shared {
            Some([r, s]) => (r.ptr() as usize, s.ptr() as usize),
            None => (0, 0),
        };
        let mut queue: std::collections::VecDeque<&mut Node> = std::collections::VecDeque::new();
        queue.push_back(&mut game.root);
        let mut k = 0usize;
        while let Some(node) = queue.pop_front() {
            match node {
                Node::Action(a) => {
                    let m = a.strat_sum.len();
                    let off = self.act_soff[k] as usize;
                    k += 1;
                    // Shared rows are the GPU's numbers already; a row the game replaced since
                    // (or every row, when copied) gets them copied.
                    if regrets_too && a.regrets.placement() != Some((rb, off)) {
                        if a.regrets.len() == m {
                            a.regrets.copy_from_slice(row(regrets, off, m));
                        } else {
                            a.regrets = row(regrets, off, m).into();
                        }
                    }
                    if a.strat_sum.placement() != Some((sb, off)) {
                        a.strat_sum.copy_from_slice(row(ssum, off, m));
                    }
                    queue.extend(a.children.iter_mut());
                }
                Node::Chance(c) => queue.extend(c.children_mut().iter_mut()),
                _ => {}
            }
        }
        game.iteration = self.iteration;
    }

    /// The last-iterate mode's write-back: rows the GPU holds copies of, every 8-bit row's scale, the iteration count.
    fn copy_back_li(&self, l: &Li, game: &mut Game) {
        game.unpark_last_iterate();
        let nn = self.nodes as usize;
        // SAFETY: `scale` is our own buffer (never an arena) of one f32 per node (made from `rscale`, `nn` long); the
        // command buffers have finished (`iterate` waits for each), so nothing writes it while this slice lives.
        let scale: &[f32] = unsafe { std::slice::from_raw_parts(l.scale.contents().as_ptr() as *const f32, nn) };
        // Raw pointers, not slices over the whole buffers: a shared buffer is the game's own arena, whose rows `game`
        // borrows; only rows outside it are read here.
        let (fbase, flen) = (self.b.regrets.contents().as_ptr() as *const f32, self.b.regrets.length() / 4);
        let (qbase, qlen) = (l.fp8.contents().as_ptr() as *const i16, l.fp8.length() / 2);
        let frow = |off: usize, m: usize| -> &[f32] {
            assert!(off + m <= flen, "GPU row out of range");
            // SAFETY: `off + m <= flen`, the floats the buffer holds (asserted); the command buffers have finished, and
            // a row the game owns in a shared buffer is skipped by the caller, so nothing writes these while read.
            unsafe { std::slice::from_raw_parts(fbase.wrapping_add(off), m) }
        };
        let qrow = |off: usize, m: usize| -> &[i16] {
            assert!(off + m <= qlen, "GPU row out of range");
            // SAFETY: as `frow`, for the 16-bit words of the 8-bit rows.
            unsafe { std::slice::from_raw_parts(qbase.wrapping_add(off), m) }
        };
        let fb = l.shared_f32.as_ref().map_or(0, |b| b.ptr() as usize);
        let qb = l.shared_fp8.as_ref().map_or(0, |b| b.ptr() as usize);
        let mut queue: std::collections::VecDeque<&mut Node> = std::collections::VecDeque::new();
        queue.push_back(&mut game.root);
        let mut k = 0usize;
        while let Some(node) = queue.pop_front() {
            match node {
                Node::Action(a) => {
                    let (v, off) = (l.act_node[k] as usize, l.act_roff[k] as usize);
                    k += 1;
                    match a.packed.as_deref_mut() {
                        Some(pk) => {
                            // A shared row is the GPU's already; a row the game replaced since (or every row, when
                            // copied) gets the GPU's words.
                            if pk.regrets.placement() != Some((qb, off)) {
                                let m = pk.regrets.len();
                                pk.regrets.copy_from_slice(qrow(off, m));
                            }
                            debug_assert!(scale[v] >= 0.0, "an 8-bit row's scale");
                            pk.regret_scale = scale[v];
                        }
                        None => {
                            if a.regrets.placement() != Some((fb, off)) {
                                let m = a.regrets.len();
                                a.regrets.copy_from_slice(frow(off, m));
                            }
                        }
                    }
                    queue.extend(a.children.iter_mut());
                }
                Node::Chance(c) => queue.extend(c.children_mut().iter_mut()),
                _ => {}
            }
        }
        debug_assert_eq!(k, l.act_node.len());
        game.iteration = self.iteration;
    }
}

// A terminal's coefficients (`terminal_coefs`) and which mode the GPU runs (`last_iterate_mode`): the subtree
// kernels' host side, shared by every GPU kernel (`subtree_plan`).
pub(crate) use crate::subtree_plan::{last_iterate_mode, terminal_coefs};

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    /// The GPU over the game's own arenas (no copies) gives the same bits as over copies, and the
    /// game's rows are the GPU's without a write-back of the regrets.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn shared_arenas_match_copies_bit_for_bit() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let game = || {
            let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![50.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
            Game::with_options(cfg, [&r, &r], crate::solver::BuildOptions::default()).unwrap()
        };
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
        let (mut a, mut b) = (game(), game());
        let mut sa = GpuSolver::new(&mut a).unwrap();
        let mut sb = GpuSolver::new_with_copies(&mut b).unwrap();
        assert!(sa.is_shared() && !sb.is_shared());
        sa.iterate(30);
        sb.iterate(30);
        // Shared: the game already holds the GPU's numbers (only the iteration count is copied).
        let mut before = vec![];
        bits(&a.root, &mut before);
        sa.finish(&mut a);
        let mut after = vec![];
        bits(&a.root, &mut after);
        assert_eq!(before, after);
        sb.finish(&mut b);
        let mut copied = vec![];
        bits(&b.root, &mut copied);
        assert_eq!(after, copied);
        assert_eq!(a.exploitability_fast().0.to_bits(), b.exploitability_fast().0.to_bits());
        assert!(after.iter().any(|&x| x != 0));
    }

    /// The GPU loop tracks the CPU's fast DCFR: same exploitability and EV to float noise, on a
    /// turn tree (chance node, all-in runouts) with rake.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_matches_the_cpu_kernel() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let game = || {
            let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![50.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
            let mut g = Game::new(cfg, [&r, &r]).unwrap();
            g.rake_fraction = 0.05;
            g.rake_cap = 3.0;
            g
        };
        for (ps, direct, tg) in [(true, false, true), (false, false, true), (false, false, false), (false, true, false)] {
            let (mut cpu, mut g) = (game(), game());
            for _ in 0..60 {
                cpu.iterate();
            }
            let mut gpu = GpuSolver::new(&mut g).unwrap();
            gpu.set_prefix_terminals(ps);
            gpu.set_direct_terminals(direct);
            gpu.set_threadgroup_terminals(tg);
            gpu.iterate(25);
            gpu.iterate(35);
            gpu.write_back(&mut g);
            assert_eq!(g.iteration, 60);
            let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
            let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
            let tol = 2e-3 * cpu.cfg.pot;
            assert!((ec - eg).abs() < tol, "ps {ps} direct {direct} tg {tg}: exploitability {ec} vs {eg}");
            assert!((vc[0] - vg[0]).abs() < tol && (vc[1] - vg[1]).abs() < tol, "ps {ps} direct {direct} tg {tg}: {vc:?} vs {vg:?}");
        }
    }

    /// The suit-isomorphic (reduced) tree on the GPU (Kevin 2026-12-20: "let gpu have these savings too"): solved as
    /// it is, the left-out cards read through their twins as the CPU does, it agrees with the CPU's reduced solve, the
    /// CPU's full solve and the GPU's expanded solve (exploitability and both players' EVs within the GPU tolerance,
    /// 2e-3 of the pot), and holds less GPU memory than the expanded tree. Paired rainbow and trips flops (all-in
    /// runouts and a river bet), a paired rainbow flop of other ranks and a two-tone turn; f32 with sums and the
    /// last-iterate mode (low_memory).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn reduced_trees_match_the_cpu_and_the_full_tree() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        use crate::solver::BuildOptions;
        let cfg = |board: &str| {
            let flop = board.len() == 6;
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: if flop { 80.0 } else { 150.0 }, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            cfg
        };
        let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
        let make = |board: &str, isomorphic: bool, li: bool| {
            let build = || Game::with_options(cfg(board), [&range, &range], BuildOptions { compressed: false, isomorphic }).unwrap();
            let mut g = if li { crate::tree::build_without_sums(build) } else { build() };
            if li {
                use crate::kernel::{CfrVariant, KernelOptions};
                g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            }
            g
        };
        for board in ["7c7dAh", "7c7d7h", "KsKd5h", "Kh9h5d2d"] {
            for li in [false, true] {
                let mut gpu_red = make(board, true, li);
                let mut s = GpuSolver::new(&mut gpu_red).unwrap();
                assert!(gpu_red.is_isomorphic(), "{board}: the GPU expanded the reduced tree");
                let red_bytes = s.bytes();
                // The path before: the full tree built as such (what postflop_solve built for the GPU).
                let mut gpu_full = make(board, false, li);
                let mut t = GpuSolver::new(&mut gpu_full).unwrap();
                let full_bytes = t.bytes();
                eprintln!("{board} li {li}: GPU bytes reduced {red_bytes} vs full {full_bytes}");
                assert!(red_bytes < full_bytes, "{board} li {li}: reduced {red_bytes} >= full {full_bytes}");
                let mut cpu_red = make(board, true, li);
                let mut cpu_full = make(board, false, li);
                assert!(cpu_red.is_isomorphic(), "{board}");
                if li {
                    // The last iterate: the best of the checkpoints (`crate::li_best`).
                    let cpu = |g: &mut Game, n: u32| (0..n).for_each(|_| g.iterate());
                    let (cb, cl) = crate::li_best(&mut cpu_red, cpu);
                    let (gb, gl) = crate::li_best(&mut gpu_red, |g, n| {
                        s.iterate(n);
                        s.sync_strategy_sums(g);
                        g.park_last_iterate();
                    });
                    let (fb, _) = crate::li_best(&mut gpu_full, |g, n| {
                        t.iterate(n);
                        t.sync_strategy_sums(g);
                        g.park_last_iterate();
                    });
                    s.finish(&mut gpu_red);
                    t.finish(&mut gpu_full);
                    eprintln!("  best exploitability: GPU reduced {gb:.5}, CPU reduced {cb:.5}, GPU full {fb:.5}");
                    assert!(gb <= 1.5 * cb + 2e-4 * cpu_red.cfg.pot, "{board}: GPU reduced best {gb} vs CPU best {cb}");
                    let (vg, vc) = (gpu_red.ev_fast(), cpu_red.ev_fast());
                    assert!((0..2).all(|p| (vg[p] - vc[p]).abs() <= gl + cl), "{board}: EV {vg:?} vs {vc:?} (exploitability {gl} + {cl})");
                    continue;
                }
                for _ in 0..40 {
                    cpu_red.iterate();
                    cpu_full.iterate();
                }
                s.iterate(40);
                s.finish(&mut gpu_red);
                t.iterate(40);
                t.finish(&mut gpu_full);
                // Against the CPU's reduced and full solves (the same numbers: the CPU's reduction is exact) and the
                // GPU's full solve.
                for (name, x) in [("CPU reduced", &cpu_red), ("CPU full", &cpu_full), ("GPU full", &gpu_full)] {
                    match crate::gpu_answer_agrees(&gpu_red, x) {
                        Ok(w) => eprintln!("  vs {name}: {w}"),
                        Err(w) => panic!("{board}: GPU reduced vs {name}: {w}"),
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "experiment"]
    fn li_reduced_first_difference() {
        use crate::solver::BuildOptions;
        let mut cfg = TreeConfig { board: parse_board("KsKd5h").unwrap(), pot: 100.0, eff_stack: 80.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = if st < 2 { vec![] } else { vec![50.0] };
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
        for li in [false, true] {
            let make = || {
                let b = || Game::with_options(cfg.clone(), [&range, &range], BuildOptions { compressed: false, isomorphic: true }).unwrap();
                let mut g = if li { crate::tree::build_without_sums(b) } else { b() };
                if li {
                    use crate::kernel::{CfrVariant, KernelOptions};
                    g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
                }
                g
            };
            for iters in [1u32, 2, 3, 5] {
                let (mut c, mut g) = (make(), make());
                for _ in 0..iters { c.iterate(); }
                let mut s = GpuSolver::new(&mut g).unwrap();
                s.iterate(iters);
                s.finish(&mut g);
                c.unpark_last_iterate();
                g.unpark_last_iterate();
                let rows = |g: &Game| {
                    let mut v: Vec<(usize, Vec<f32>)> = vec![];
                    fn walk(n: &Node, d: usize, v: &mut Vec<(usize, Vec<f32>)>) {
                        match n {
                            Node::Action(a) => { v.push((d, a.regrets.to_vec())); a.children.iter().for_each(|c| walk(c, d + 1, v)); }
                            Node::Chance(c) => c.children().iter().for_each(|c| walk(c, d + 1, v)),
                            _ => {}
                        }
                    }
                    walk(&g.root, 0, &mut v);
                    v
                };
                let (x, y) = (rows(&c), rows(&g));
                let mut worst = (0f32, 0usize, 0usize);
                for (k, ((d, a), (_, b))) in x.iter().zip(&y).enumerate() {
                    let sc = a.iter().fold(1e-3f32, |m, v| m.max(v.abs()));
                    for (p, q) in a.iter().zip(b) {
                        let r = (p - q).abs() / sc;
                        if r > worst.0 { worst = (r, k, *d); }
                    }
                }
                eprintln!("li {li} after {iters}: worst relative regret difference {:.3e} at decision {} (depth {}) of {}", worst.0, worst.1, worst.2, x.len());
            }
        }
    }

    #[test]
    #[ignore = "experiment"]
    fn li_reduced_symmetry() {
        use crate::solver::BuildOptions;
        let mut cfg = TreeConfig { board: parse_board("KsKd5h").unwrap(), pot: 100.0, eff_stack: 80.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = if st < 2 { vec![] } else { vec![50.0] };
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
        let make = || {
            let mut g = crate::tree::build_without_sums(|| Game::with_options(cfg.clone(), [&range, &range], BuildOptions { compressed: false, isomorphic: true }).unwrap());
            use crate::kernel::{CfrVariant, KernelOptions};
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        };
        for iters in [10u32, 50, 200, 600] {
            let (mut c, mut g) = (make(), make());
            for _ in 0..iters { c.iterate(); }
            let mut s = GpuSolver::new(&mut g).unwrap();
            s.iterate(iters);
            s.finish(&mut g);
            c.unpark_last_iterate();
            g.unpark_last_iterate();
            let sym = c.t.sym_pairs();
            let asym = |g: &Game| {
                let Node::Action(a) = &g.root else { panic!() };
                let n = g.t.hands[a.player].len();
                let sc = a.regrets.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
                let mut w = 0f32;
                for k in 0..6 {
                    if !sym[k] { continue; }
                    let pm = g.t.suit_perm[a.player][k].as_ref().unwrap();
                    for act in 0..a.actions.len() {
                        for h in 0..n {
                            w = w.max((a.regrets[act * n + h] - a.regrets[act * n + pm[h] as usize]).abs() / sc);
                        }
                    }
                }
                w
            };
            eprintln!("after {iters}: root regret asymmetry CPU {:.3e} GPU {:.3e}; exploitability CPU {:.5} GPU {:.5}", asym(&c), asym(&g), c.exploitability_fast().0, g.exploitability_fast().0);
        }
    }

    #[test]
    #[ignore = "experiment"]
    fn li_reduced_turn_over_time() {
        use crate::solver::BuildOptions;
        let mut cfg = TreeConfig { board: parse_board("Kh9h5d2d").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
        let make = |iso: bool| {
            let mut g = crate::tree::build_without_sums(|| Game::with_options(cfg.clone(), [&range, &range], BuildOptions { compressed: false, isomorphic: iso }).unwrap());
            use crate::kernel::{CfrVariant, KernelOptions};
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        };
        let (mut cpu, mut red, mut full) = (make(true), make(true), make(false));
        let mut sr = GpuSolver::new(&mut red).unwrap();
        let mut sf = GpuSolver::new(&mut full).unwrap();
        let mut done = 0;
        for step in [1u32, 2, 5, 10, 25, 50, 100, 200, 300, 400, 600, 800] {
            while done < step {
                cpu.iterate();
                done += 1;
            }
            sr.iterate(if step == 1 { 1 } else { step - [1u32, 2, 5, 10, 25, 50, 100, 200, 300, 400, 600, 800][[1u32, 2, 5, 10, 25, 50, 100, 200, 300, 400, 600, 800].iter().position(|&x| x == step).unwrap() - 1] });
            sf.iterate(if step == 1 { 1 } else { step - [1u32, 2, 5, 10, 25, 50, 100, 200, 300, 400, 600, 800][[1u32, 2, 5, 10, 25, 50, 100, 200, 300, 400, 600, 800].iter().position(|&x| x == step).unwrap() - 1] });
            sr.sync_strategy_sums(&mut red);
            sf.sync_strategy_sums(&mut full);
            red.park_last_iterate();
            full.park_last_iterate();
            let e = |g: &Game| g.exploitability_fast().0;
            eprintln!("{step}: CPU {:.5} GPU reduced {:.5} GPU full {:.5}", e(&cpu), e(&red), e(&full));
            red.unpark_last_iterate();
            full.unpark_last_iterate();
        }
    }

    /// The prefix-sum terminal kernel (`term_ps`, GTOpen 1.55.3's idea) against the binary-search one (`term_tg`)
    /// from the same state: after one iteration every regret and strategy sum agrees to f32 noise (the two sum the same
    /// numbers in other orders), on a 1081-hand river (the largest threadgroup rows), a turn (a
    /// showdown table per river card, folds below chance nodes) and a flop with all-in runouts; after 40, the solves agree
    /// (exploitability, EVs) as the CPU and the GPU do.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn prefix_terminals_match_the_threadgroup_kernel() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let game = |board: &str, range: &str, flop: bool| {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: if flop { 60.0 } else { 150.0 }, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse(range).unwrap();
            Game::new(cfg, [&r, &r]).unwrap()
        };
        let rows = |g: &Game| {
            let mut v: Vec<f32> = vec![];
            fn walk(n: &Node, v: &mut Vec<f32>) {
                match n {
                    Node::Action(a) => {
                        v.extend(a.regrets.iter());
                        v.extend(a.strat_sum.iter());
                        a.children.iter().for_each(|c| walk(c, v));
                    }
                    Node::Chance(c) => c.children().iter().for_each(|c| walk(c, v)),
                    _ => {}
                }
            }
            walk(&g.root, &mut v);
            v
        };
        let cases = [
            ("Ks 7d 2c 5h 9s", "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32", false),
            ("Ks 7d 2c 5h", "AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s", false),
            ("Ks 7d 2c", "AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s", true),
        ];
        for (board, range, flop) in cases {
            for iters in [1u32, 40] {
                let (mut a, mut b) = (game(board, range, flop), game(board, range, flop));
                let mut ga = GpuSolver::new(&mut a).unwrap();
                let mut gb = GpuSolver::new(&mut b).unwrap();
                gb.set_prefix_terminals(false);
                ga.iterate(iters);
                gb.iterate(iters);
                ga.finish(&mut a);
                gb.finish(&mut b);
                let (x, y) = (rows(&a), rows(&b));
                // The CPU's rows from the same start, for scale: both GPU kernels are as far from them as from each
                // other (after 40 iterations on the turn and flop all three have drifted apart alike; measured).
                let mut c = game(board, range, flop);
                for _ in 0..iters {
                    c.iterate();
                }
                let z = rows(&c);
                let off = |u: &[f32]| u.iter().zip(&z).fold(0f32, |m, (p, q)| m.max((p - q).abs()));
                let (dps, dtg) = (off(&x), off(&y));
                eprintln!("  from the CPU: prefix {dps:e}, threadgroup {dtg:e}");
                assert_eq!(x.len(), y.len());
                let scale = y.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-6);
                let worst = x.iter().zip(&y).fold(0f32, |m, (p, q)| m.max((p - q).abs()));
                eprintln!("{board} ({} hands) after {iters}: worst {worst:e} of {scale:e}", a.t.hands[0].len());
                // One iteration: the same numbers summed in other orders. Later, an entry whose regrets sit near 0 can
                // tip either way and follow another (equally good) path, so the check is the solve's: exploitability and
                // the players' EVs.
                if iters == 1 {
                    assert!(worst <= 2e-4 * scale, "{board} after {iters}: worst difference {worst} (largest entry {scale})");
                    assert!(dps <= 2e-4 * scale, "{board} after {iters}: {dps} from the CPU (largest entry {scale})");
                }
                let (ea, eb) = (a.exploitability_fast().0, b.exploitability_fast().0);
                let (va, vb) = (a.ev_fast(), b.ev_fast());
                eprintln!("  exploitability {ea} vs {eb}, EV {va:?} vs {vb:?}");
                let tol = 2e-3 * a.cfg.pot;
                assert!((ea - eb).abs() < tol, "{board}: exploitability {ea} vs {eb}");
                assert!((va[0] - vb[0]).abs() < tol && (va[1] - vb[1]).abs() < tol, "{board}: EV {va:?} vs {vb:?}");
            }
        }
    }

    /// ICM (a utility table, general-sum) on the GPU: per-player gains, values and every hand's
    /// EV at the root agree with the CPU kernel, on a river and a turn.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_matches_the_cpu_kernel_under_icm() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        const ITERS: u32 = 300;
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
            let game = || {
                let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
                for p in 0..2 {
                    for st in 0..3 {
                        cfg.sizes[p][st].bet = vec![50.0];
                        cfg.sizes[p][st].raise = vec![100.0];
                        cfg.sizes[p][st].allin = true;
                    }
                }
                let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
                let mut g = Game::new(cfg, [&r, &r]).unwrap();
                g.set_icm([150.0, 220.0], &[300.0, 80.0], &[50.0, 30.0, 20.0]).unwrap();
                g
            };
            let (mut cpu, mut g) = (game(), game());
            for _ in 0..ITERS {
                cpu.iterate();
            }
            // As theta-api runs it: the strategy sums read between chunks, `finish` at the end.
            let mut gpu = GpuSolver::new(&mut g).unwrap();
            gpu.iterate(ITERS / 2);
            gpu.sync_strategy_sums(&mut g);
            let mid = g.exploitability_per_player();
            assert!(mid[0].is_finite() && mid[1].is_finite());
            gpu.iterate(ITERS / 2);
            gpu.finish(&mut g);
            let (gc, gg) = (cpu.exploitability_per_player(), g.exploitability_per_player());
            let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
            // A $ scale: what the pot moves is a few $ of the 100 in payouts.
            let tol = 0.01 + 0.1 * (gc[0] + gc[1]);
            for p in 0..2 {
                assert!((gc[p] - gg[p]).abs() < tol, "{board}: gains {gc:?} vs {gg:?}");
                assert!((vc[p] - vg[p]).abs() < tol, "{board}: values {vc:?} vs {vg:?}");
                let (ec, wc) = cpu.node_hand_evs("r:0", p).unwrap();
                let (eg, _) = g.node_hand_evs("r:0", p).unwrap();
                for h in 0..ec.len() {
                    if wc[h] > 0.0 && ec[h].is_finite() {
                        assert!((ec[h] - eg[h]).abs() < 0.05 + 0.1 * (gc[0] + gc[1]), "{board} player {p} hand {h}: {} vs {} (gains {gc:?})", ec[h], eg[h]);
                    }
                }
            }
        }
    }

    /// Exact bunching (a weight per hand pair and board) on the GPU: values, exploitability and
    /// per-hand EVs at the root agree with the CPU kernel, on a river and a turn.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_matches_the_cpu_kernel_with_exact_bunching() {
        use crate::bunching::{Bunching, BunchingMethod};
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo"].iter().map(|r| Range::parse(r).unwrap()).collect();
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
            let game = || {
                let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
                for p in 0..2 {
                    for st in 0..3 {
                        cfg.sizes[p][st].bet = vec![50.0];
                        cfg.sizes[p][st].raise = vec![100.0];
                        cfg.sizes[p][st].allin = true;
                    }
                }
                let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
                let mut g = Game::new(cfg, [&r, &r]).unwrap();
                let b = Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap();
                g.set_bunching(&b).unwrap();
                g
            };
            let (mut cpu, mut g) = (game(), game());
            for _ in 0..80 {
                cpu.iterate();
            }
            let mut gpu = GpuSolver::new(&mut g).unwrap();
            gpu.iterate(80);
            gpu.write_back(&mut g);
            let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
            let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
            let tol = 2e-3 * cpu.cfg.pot + 0.1 * ec;
            assert!((ec - eg).abs() < tol, "{board}: exploitability {ec} vs {eg}");
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() < tol, "{board}: values {vc:?} vs {vg:?}");
                let (hc, wc) = cpu.node_hand_evs("r:0", p).unwrap();
                let (hg, _) = g.node_hand_evs("r:0", p).unwrap();
                for h in 0..hc.len() {
                    if wc[h] > 0.0 && hc[h].is_finite() {
                        assert!((hc[h] - hg[h]).abs() < 0.5 + ec, "{board} player {p} hand {h}: {} vs {}", hc[h], hg[h]);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ the last-iterate mode (low_memory, compact)

    /// Rows encoded by the GPU's 8-bit encoder (`enc8_rows`: the `encode_row` of `up8`): (words, scale) per row.
    fn gpu_encode(rows: &[(Vec<f32>, usize)]) -> Vec<(Vec<i16>, f32)> {
        let dev = MTLCreateSystemDefaultDevice().expect("Metal device");
        let opts = MTLCompileOptions::new();
        #[allow(deprecated)]
        opts.setFastMathEnabled(false);
        let lib = dev.newLibraryWithSource_options_error(&NSString::from_str(&shader_li()), Some(&opts)).expect("shader");
        let f = lib.newFunctionWithName(&NSString::from_str("enc8_rows")).expect("enc8_rows");
        let pipe = dev.newComputePipelineStateWithFunction_error(&f).expect("pipeline");
        let (mut src, mut desc, mut words) = (vec![], vec![], 0usize);
        for (r, n) in rows {
            desc.push([src.len() as u32, r.len() as u32, *n as u32, words as u32]);
            src.extend_from_slice(r);
            words += crate::fp8::words(r.len());
        }
        let sb = buffer(&dev, &src).unwrap();
        let db = buffer(&dev, &desc).unwrap();
        let mut wb = zeros(&dev, words * 2).unwrap();
        let mut scb = zeros(&dev, rows.len() * 4).unwrap();
        let queue = dev.newCommandQueue().unwrap();
        let cb = queue.commandBuffer().unwrap();
        let enc = cb.computeCommandEncoder().unwrap();
        enc.setComputePipelineState(&pipe);
        for (i, b) in [&sb, &db, &wb, &scb].into_iter().enumerate() {
            // SAFETY: binds a live buffer of ours at offset 0; the kernel reads within the rows `desc` describes.
            unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, i) };
        }
        enc.dispatchThreadgroups_threadsPerThreadgroup(
            MTLSize { width: rows.len(), height: 1, depth: 1 },
            MTLSize { width: TG8, height: 1, depth: 1 },
        );
        enc.endEncoding();
        cb.commit();
        cb.waitUntilCompleted();
        // SAFETY: our own buffers of `words` words and `rows.len()` floats; the command buffer has finished.
        let w: Vec<i16> = unsafe { slice::<i16>(&mut wb, words) }.to_vec();
        // SAFETY: as above.
        let sc: Vec<f32> = unsafe { slice::<f32>(&mut scb, rows.len()) }.to_vec();
        let mut at = 0;
        rows.iter()
            .zip(sc)
            .map(|((r, _), s)| {
                let k = crate::fp8::words(r.len());
                at += k;
                (w[at - k..at].to_vec(), s)
            })
            .collect()
    }

    /// The GPU's 8-bit encoder gives the CPU's codes and scale bit for bit (`crate::fp8::encode_words`): stochastic
    /// rounding from the same hash, the per-hand guard, two codes per word, an odd row's last word, all-zero and
    /// infinite rows, rows of 1 to 1326 hands and 1 to 6 actions with values spread over 40 binades.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_encoder_matches_the_cpu_bit_for_bit() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let mut rnd = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut rows: Vec<(Vec<f32>, usize)> = vec![];
        for &n in &[1usize, 2, 7, 64, 255, 300, 1081, 1326] {
            for &na in &[1usize, 2, 3, 6] {
                for kind in 0..5 {
                    let r: Vec<f32> = (0..n * na)
                        .map(|_| {
                            let u = rnd();
                            match kind {
                                // Uniform.
                                0 => (u * 100.0) as f32,
                                // Mostly zero (clipped regrets).
                                1 => if u < 0.7 { 0.0 } else { (rnd() * 3.0) as f32 },
                                // 40 binades: many below the smallest code (2^-15 of the max): the guard's case.
                                2 => (2f64.powf(-40.0 * u) * 1e3) as f32,
                                // One huge entry, the rest tiny.
                                3 => if u < 0.01 { 1e6 } else { (rnd() * 1e-3) as f32 },
                                // Small integers (exact ties of the argmax).
                                _ => (u * 4.0).floor() as f32,
                            }
                        })
                        .collect();
                    rows.push((r, n));
                }
            }
        }
        rows.push((vec![0.0; 3 * 50], 50));
        rows.push((vec![1.0, f32::INFINITY, 2.0, 0.0], 2));
        rows.push((vec![0.0, 1e-30, 0.0, 2e-30, 0.0, 0.0], 3));
        let gpu = gpu_encode(&rows);
        let mut codes = 0usize;
        for (i, ((r, n), (gw, gs))) in rows.iter().zip(&gpu).enumerate() {
            let mut cw = vec![0i16; crate::fp8::words(r.len())];
            let cs = crate::fp8::encode_words(r, *n, &mut cw);
            assert_eq!(gs.to_bits(), cs.to_bits(), "row {i} ({} hands, {} entries): scale {gs} vs {cs}", n, r.len());
            assert_eq!(gw, &cw, "row {i} ({} hands, {} entries): codes", n, r.len());
            codes += r.len();
        }
        assert!(codes > 100_000);
    }

    const LI: crate::kernel::KernelOptions =
        crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true };

    const LI_OOP: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,A8o+,KTo+,QTo+,JTo";
    const LI_IP: &str = "99-22,A9s-A2s,K9s-K5s,QTs+,JTs,T9s,98s,87s,76s,ATo+,KJo+,QJo";

    /// A turn (chance node, all-in runouts, river decisions) or river spot with ranges of a few hundred hands, in
    /// the f32 low-memory storage or the compact one, solving DCFR+ for the last iterate.
    pub(crate) fn li_game(board: &str, compact: bool) -> Game {
        li_game_with(board, compact, crate::tree::CompactLevers::ON)
    }

    /// `li_game` with the compact storage's levers given (trim: rows without the board's blocked hands; share: one
    /// river subtree shape per river deal).
    pub(crate) fn li_game_with(board: &str, compact: bool, levers: crate::tree::CompactLevers) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse(LI_OOP).unwrap();
        let ip = Range::parse(LI_IP).unwrap();
        let build = || Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        // Both memory levers (the river rows without blocked hands: the GPU's hand tables).
        let mut g = if compact { crate::tree::build_compact_with(levers, build) } else { crate::tree::build_without_sums(build) };
        g.set_kernel_options(LI);
        assert_eq!(g.is_compact(), compact);
        g
    }

    /// Every regret of the game: f32 rows, and the 8-bit rows decoded (their codes and scale checked).
    pub(crate) fn regrets_of(g: &Game) -> (Vec<f32>, usize) {
        fn go(n: &Node, out: &mut Vec<f32>, rows8: &mut usize) {
            match n {
                Node::Action(a) => {
                    match a.packed.as_deref() {
                        Some(pk) => {
                            assert!(pk.is_fp8() && pk.regret_scale >= 0.0 && pk.regret_scale.is_finite(), "scale {}", pk.regret_scale);
                            let mut d = vec![0f32; pk.entries()];
                            pk.load_regrets(&mut d);
                            out.extend(d);
                            *rows8 += 1;
                        }
                        None => out.extend(a.regrets.iter().copied()),
                    }
                    a.children.iter().for_each(|c| go(c, out, rows8));
                }
                // Shared river subtrees (a CPU compact game) as instances.
                Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| go(x, out, rows8))),
                _ => {}
            }
        }
        let (mut out, mut rows8) = (vec![], 0);
        go(&g.root, &mut out, &mut rows8);
        (out, rows8)
    }

    /// Largest difference of two games' action frequencies at the root and the decisions one action below it, in
    /// points: each action's frequency over the actor's range at the node, weighted by the first game's reach times
    /// matchups (`node_hand_evs`), as results/compact_accuracy_2026-12-18 measures it. Nodes reached by under 2 % of
    /// the root's weight are left out.
    pub(crate) fn strategy_gap(a: &Game, b: &Game) -> f64 {
        let mut worst = 0.0f64;
        let mut paths = vec!["r:0".to_string()];
        for k in ["c", "b50", "b150"] {
            paths.push(format!("r:0:{k}"));
        }
        let root_w: f64 = a.node_hand_evs("r:0", 0).map(|(_, w)| w.iter().sum()).unwrap_or(0.0);
        for path in paths {
            let (Ok((p, x)), Ok((_, y))) = (a.strategy_at(&path), b.strategy_at(&path)) else { continue };
            let Ok((_, w)) = a.node_hand_evs(&path, p) else { continue };
            let total: f64 = w.iter().sum();
            if total.is_nan() || total <= 0.02 * root_w {
                continue;
            }
            let n = w.len();
            for act in 0..x.len() / n {
                let f = |s: &[f32]| (0..n).map(|h| w[h] * s[act * n + h] as f64).sum::<f64>() / total;
                worst = worst.max(100.0 * (f(&x) - f(&y)).abs());
            }
        }
        worst
    }

    /// `li_game` whose inputs differ by rounding only (OOP's range weights times 1 + 2^-20: the same game, scaled):
    /// a CPU run with other rounding. For the compact storage this draws other random bits for every 8-bit row, an
    /// independent stream of its stochastic rounding.
    pub(crate) fn li_game_rounded(board: &str, compact: bool) -> Game {
        let mut g = li_game(board, compact);
        for w in g.t.weights[0].iter_mut() {
            *w *= 1.0 + 1.0 / (1u32 << 20) as f32;
        }
        g
    }

    /// Exploitability (sum of both players' gains, chips) and EVs.
    pub(crate) fn answer(g: &Game) -> (f64, [f64; 2]) {
        let e = g.exploitability_per_player();
        (e[0] + e[1], g.ev_fast())
    }

    /// low_memory (f32 regrets, no sums, DCFR+ last iterate) on the GPU tracks the CPU kernel on a turn and a river:
    /// regrets stay at or above 0 and finite (the invariant of DCFR+), exploitability and EVs agree, and the
    /// strategies near the root agree as closely as two CPU storages do.
    ///
    /// Tolerances. The two differ only in float rounding (the GPU sums the showdown in f32, the CPU in f64 and in
    /// another order), but regret matching is discontinuous at zero regret: an exact tie the CPU's f64 sums keep (on
    /// the turn spot at iteration 1, A9s facing a river bet values fold and call the same) is broken by an ulp on
    /// the GPU, that hand plays a pure action instead of a mix, and from there the last iterates take different paths
    /// (a CPU run whose inputs differ by rounding only, one range's weights times 1 + 2^-20, stays within 0.01 points:
    /// the CPU keeps the tie). So: (1) each answer is an epsilon-equilibrium of a zero-sum game, so each player's EV
    /// is within the answer's exploitability (both gains summed) of the game's value: |EV_gpu - EV_cpu| <= E_gpu +
    /// E_cpu, whatever the rounding. (2) Exploitability within 25 % of the CPU's plus 0.02 % of the pot. (3)
    /// Strategies within twice the CPU's own compact-vs-low_memory difference on the same spot plus 1 point: the
    /// 8-bit storage is a perturbation the product already treats as the same answer (results/compact_accuracy_
    /// 2026-12-18); measured: river 0.0007 points, turn 3.7 (CPU compact vs low_memory on that turn: 3.3).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_low_memory_matches_the_cpu_kernel() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        const ITERS: u32 = 200;
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
            let (mut cpu, mut g, mut compact) = (li_game(board, false), li_game(board, false), li_game(board, true));
            for _ in 0..ITERS {
                cpu.iterate();
                compact.iterate();
            }
            let ref_gap = strategy_gap(&cpu, &compact);
            let mut gpu = GpuSolver::new(&mut g).unwrap();
            assert!(gpu.is_last_iterate() && gpu.is_shared(), "{board}: the f32 regret arena is shared");
            gpu.iterate(ITERS / 2);
            gpu.sync_strategy_sums(&mut g);
            assert!(g.exploitability_fast().0.is_finite());
            gpu.iterate(ITERS / 2);
            gpu.finish(&mut g);
            assert_eq!(g.iteration, ITERS);
            let (rg, _) = regrets_of(&g);
            assert!(rg.iter().all(|&x| x >= 0.0 && x.is_finite()), "{board}: a regret below 0 or not finite");
            let ((ec, vc), (eg, vg)) = (answer(&cpu), answer(&g));
            let gap = strategy_gap(&cpu, &g);
            println!(
                "{board}: low_memory exploitability CPU {ec:.5} GPU {eg:.5} (pot 100); EV OOP {:.5} vs {:.5}; action frequencies {gap:.4} \
                 points (CPU compact vs low_memory {ref_gap:.4})",
                vc[0], vg[0]
            );
            assert!((ec - eg).abs() <= 0.25 * ec + 0.02, "{board}: exploitability {ec} vs {eg}");
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?} (exploitability {ec} + {eg})");
            }
            assert!(gap <= 2.0 * ref_gap + 1.0, "{board}: action frequencies differ by {gap} points (CPU compact vs low_memory {ref_gap})");
        }
    }

    /// The compact storage (f32 turn rows, 8-bit river rows) on the GPU tracks the CPU's compact solve as closely as
    /// two CPU compact solves with independent rounding do (same tree, same iterations).
    ///
    /// Tolerances: the 8-bit rows round stochastically from a hash of the row's numbers, so any difference in an
    /// input (the GPU's f32 showdown sums) draws other random bits and the two runs take different, equally unbiased
    /// roundings from then on; the encoder itself is the CPU's bit for bit (`gpu_encoder_matches_the_cpu_bit_for_bit`).
    /// The reference is the CPU against itself with other random bits (`li_game_rounded`): the GPU must differ from
    /// the CPU by no more than twice that, plus a floor (25 % of the exploitability and 0.02 % of the pot; 1 point of
    /// action frequency), and EVs stay inside the epsilon-equilibrium bound E_gpu + E_cpu.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_compact_matches_the_cpu_kernel() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        const ITERS: u32 = 200;
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
            let (mut other, mut cpu, mut g) = (li_game_rounded(board, true), li_game(board, true), li_game(board, true));
            for _ in 0..ITERS {
                other.iterate();
                cpu.iterate();
            }
            let mut gpu = GpuSolver::new(&mut g).unwrap();
            // The river's 8-bit arena is under a page (16 KB): copied; the turn's are shared.
            assert!(gpu.is_last_iterate() && (gpu.is_shared() || board.len() > 11), "{board}: the arenas are shared");
            gpu.iterate(ITERS / 2);
            gpu.sync_strategy_sums(&mut g);
            assert!(g.exploitability_fast().0.is_finite());
            gpu.iterate(ITERS / 2);
            gpu.finish(&mut g);
            assert_eq!(g.iteration, ITERS);
            let (rg, rows8) = regrets_of(&g);
            assert!(rows8 > 0 && rg.iter().all(|&x| x >= 0.0 && x.is_finite()), "{board}: 8-bit rows {rows8}");
            let ((eo, vo), (ec, vc), (eg, vg)) = (answer(&other), answer(&cpu), answer(&g));
            let (ref_gap, gap) = (strategy_gap(&cpu, &other), strategy_gap(&cpu, &g));
            println!(
                "{board}: compact exploitability CPU {ec:.5}, CPU other rounding {eo:.5}, GPU {eg:.5} (pot 100); EV OOP {:.5} / {:.5} / {:.5}; \
                 action frequencies CPU-vs-other {ref_gap:.3} points, GPU-vs-CPU {gap:.3}",
                vc[0], vo[0], vg[0]
            );
            assert!((ec - eg).abs() <= 2.0 * (ec - eo).abs() + 0.25 * ec + 0.02, "{board}: exploitability {ec} vs {eg} (other rounding {eo})");
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?} (exploitability {ec} + {eg})");
            }
            assert!(gap <= 2.0 * ref_gap + 1.0, "{board}: action frequencies differ by {gap} points (other rounding {ref_gap})");
        }
    }

    /// The last-iterate mode over the game's own arenas (no copies) gives the same bits as over copies, for both
    /// storages, and a game parked between chunks (as theta-study leaves it) iterates on.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_last_iterate_shared_matches_copies_bit_for_bit() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        for compact in [false, true] {
            let (mut a, mut b) = (li_game("Ks 7d 2c 5h", compact), li_game("Ks 7d 2c 5h", compact));
            let mut sa = GpuSolver::new(&mut a).unwrap();
            let mut sb = GpuSolver::new_with_copies(&mut b).unwrap();
            assert!(sa.is_shared() && !sb.is_shared());
            sa.iterate(20);
            sa.sync_strategy_sums(&mut a);
            a.park_last_iterate();
            sa.iterate(20);
            sb.iterate(40);
            sa.finish(&mut a);
            sb.finish(&mut b);
            let (ra, _) = regrets_of(&a);
            let (rb, _) = regrets_of(&b);
            assert_eq!(ra.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), rb.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), "compact {compact}");
            assert!(ra.iter().any(|&x| x > 0.0));
            assert_eq!(a.exploitability_fast().0.to_bits(), b.exploitability_fast().0.to_bits());
        }
    }

    /// Kernel options the GPU does not run are refused with the reason (the caller solves on the CPU).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_refuses_other_kernel_options() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        use crate::kernel::{CfrVariant, KernelOptions, Pruning};
        let mut g = li_game("Ks 7d 2c 5h 9s", false);
        g.set_kernel_options(KernelOptions { variant: CfrVariant::PcfrPlus, prune: None, last_iterate: true });
        assert!(GpuSolver::new(&mut g).err().unwrap().contains("pcfr+"));
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: Some(Pruning::default()), last_iterate: true });
        assert!(GpuSolver::new(&mut g).err().unwrap().contains("pruning"));
        g.set_kernel_options(KernelOptions { variant: CfrVariant::Linear, prune: None, last_iterate: false });
        assert!(GpuSolver::new(&mut g).is_err());
    }

    /// `estimate::gpu_working_bytes` bounds what the GPU holds (`GpuSolver::bytes`) in the last-iterate mode, within
    /// 1.6x (the reach rows of the showdowns are an upper bound), on a river and a turn.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn gpu_working_bytes_bound_the_solver() {
        if !GpuSolver::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
            for compact in [false, true] {
                let mut g = li_game(board, compact);
                let r = [Range::parse(LI_OOP).unwrap(), Range::parse(LI_IP).unwrap()];
                let est = crate::estimate::estimate(&g.cfg, [&r[0], &r[1]], 1, 0.3).unwrap();
                let want = crate::estimate::gpu_working_bytes(&est.count, est.hands, g.cfg.board.len());
                let gpu = GpuSolver::new(&mut g).unwrap();
                let got = gpu.bytes() as u64;
                println!("{board} compact {compact}: estimate {want} bytes, solver {got}");
                assert!(want >= got && want < got * 16 / 10, "{board}: estimate {want}, solver {got}");
            }
        }
    }
}
