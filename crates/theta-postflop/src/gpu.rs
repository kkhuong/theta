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
//! Node locks run too (2026-12-21, `subtree_plan::lock_entry`). Bunching: the marginal weights (`term_ps`) or the exact ones
//! (`term_bx`, the full tree: an isomorphic game is expanded first). Limits: no 16-bit storage. Unified memory: every buffer is shared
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
use crate::gpu_submit::{command_buffer, commit, CommandBuffer, Submitted};
use crate::tree::Node;
use crate::Game;

/// Threads per threadgroup of the prefix-sum terminal kernel (`PS_TG` in the shader).
const PS_TG: usize = 128;

/// The split terminal sums' Metal source (`XSUM` defined by the host), for both heads-up kernels.
pub(crate) const SPLIT_METAL: &str = concat!(include_str!("gpu_df.metal"), "\n", include_str!("gpu_split_sums.metal"));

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

// Locks (`subtree_plan::lock_entry`; LOCKS, defined by the host: 1 when the tree has one): node v's entry at
// `lk[lkoff[v]]` (NONE: no lock), a flag per hand (0 learns, 1 frozen, 2 plays the locked row) then the locked rows.
inline bool frozen(device const uint *lkoff, device const float *lk, uint v, uint h) {
    uint o = lkoff[v];
    return o != 0xFFFFFFFFu && lk[o + h] != 0.0f;
}
inline bool locked_row(device const uint *lkoff, device const float *lk, uint v, uint h) {
    uint o = lkoff[v];
    return o != 0xFFFFFFFFu && lk[o + h] == 2.0f;
}
inline void lock_strat(device const uint *lkoff, device const float *lk, uint v, uint n, uint na, uint off, uint h,
                       device float *strat) {
    uint o = lkoff[v] + n;
    for (uint i = 0; i < na; i++) strat[off + i * n + h] = lk[o + i * n + h];
}

// Regret matching of every decision: strat = positive regrets normalised (uniform if none).
kernel void rm(constant Params &p [[buffer(0)]], device const uint *act [[buffer(1)]],
               device const uint *player [[buffer(2)]], device const uint *nch [[buffer(3)]],
               device const uint *soff [[buffer(4)]], device const float *regrets [[buffer(5)]],
               device float *strat [[buffer(6)]], device const uint *lkoff [[buffer(28)]], device const float *lk [[buffer(29)]], uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = act[gid.y];
    uint q = player[v];
    uint n = nh(p, q);
    uint h = gid.x;
    if (h >= n) return;
    uint na = nch[v], off = soff[v];
    if (LOCKS && locked_row(lkoff, lk, v, h)) { lock_strat(lkoff, lk, v, n, na, off, h, strat); return; }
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
    if (q > 1 || (kind[v] >= FOLD && kind[u] == ACTION)) return;
    float r = 0.0f;
    if (h < nh(p, q)) {
        r = reach[roff(p, rslot[u], q) + h];
        if (kind[u] == ACTION) {
            if (player[u] == q) r *= strat[soff[u] + edge[v] * nh(p, q) + h];
        } else {
            uint c = card[v];
            uint hc = hands[(q == 0 ? 0 : p.n0) + h];
            if ((hc & 255) == c || (hc >> 8) == c) r = 0.0f;
        }
        reach[roff(p, rslot[v], q) + h] = r;
    }
    // Some player reaches the node with some hand: stamped for this pass (`up` updates the traverser's decisions
    // below stamped nodes only, as the CPU's walk, which returns at a node neither player reaches; without opponent
    // reach the values are 0 but the traverser's decisions below still learn: results/b200_stall_2026-12-23). With
    // `only` the other player's row is still current (its strategies did not change) and nobody writes it here.
    uint o = 1 - q;
    bool some = r != 0.0f || (p.only < 2 && h < nh(p, o) && reach[roff(p, rslot[v], o) + h] != 0.0f);
    if (some) atomic_store_explicit(&alive[v], p.stamp, memory_order_relaxed);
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
#if MARG
                    device const float *mq [[buffer(17)]], device const uint *mqoff [[buffer(18)]],
#endif
                    uint tg [[threadgroup_position_in_grid]], uint lid [[thread_position_in_threadgroup]],
                    uint sg [[simdgroup_index_in_threadgroup]], uint ln [[thread_index_in_simdgroup]]) {
    threadgroup SF S[PS_MAXH + 1];
    threadgroup SF C[2 * PS_MAXH + 52];
    threadgroup SF PRE[PS_NSG + 1];
    threadgroup float MS[PS_NSG];
    if (tg >= p.count) return;
    uint v = terms[tg];
    uint trav = p.trav, opp = 1 - trav;
    uint nt = nh(p, trav), no = nh(p, opp);
    uint u = parent[v];
    bool below_chance = kind[u] == CHANCE;
    bool mul = !below_chance && player[u] == opp;
    device const float *rp = reach + roff(p, rslot[below_chance ? v : u], opp);
    device const float *sp = strat + soff[u] + edge[v] * no;
#if MARG
    // Marginal bunching: both players' hand weights on the terminal's board (`subtree_plan::Plan::mq`; `rho(B)` is in
    // the coefficients).
    device const float *mwo = mq + mqoff[v] + (opp == 0 ? 0 : p.n0);
    device const float *mwt = mq + mqoff[v] + (trav == 0 ? 0 : p.n0);
    #define RO(j) ((mul ? rp[j] * sp[j] : rp[j]) * mwo[j])
#else
    #define RO(j) (mul ? rp[j] * sp[j] : rp[j])
#endif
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
    float mine = 0.0f;
    for (uint j = lid; j < no; j += PS_TG) {
        OH w = ohl[j];
        if (w.ps == PS_NONE) continue;
        float r = RO(j);
        S[w.ps] = SF(r);
        C[w.c0] = SF(r);
        C[w.c1] = SF(r);
        mine += r;
    }
    SPLIT_MASS(MS, sg, ln, mine);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float sigma = SPLIT_SIGMA(MS, PS_NSG);
    // The sorted row: one chunk per simdgroup, exclusive prefix within it, the chunk's total in PRE. The card
    // segments: one per simdgroup at a time, exclusive prefix within the segment, its total in the slot after it.
    uint chunk = (ns + PS_NSG - 1) / PS_NSG;
    {
        uint a0 = sg * chunk, a1 = min(ns, a0 + chunk);
        SF carry = SF(0.0f);
        for (uint b = a0; b < a1; b += 32) {
            uint i = b + ln;
            SF x = i < a1 ? SPLIT(S[i], sigma) : SF(0.0f);
            SF ex = simd_prefix_exclusive_sum(x);
            if (i < a1) S[i] = carry + ex;
            carry += simd_sum(x);
        }
        if (ln == 0) PRE[sg] = carry;
    }
    for (uint c = sg; c < 52; c += PS_NSG) {
        uint c0 = sgl[c], c1 = uint(sgl[c + 1]) - 1u;
        SF carry = SF(0.0f);
        for (uint b = c0; b < c1; b += 32) {
            uint i = b + ln;
            SF y = i < c1 ? SPLIT(C[i], sigma) : SF(0.0f);
            SF ex = simd_prefix_exclusive_sum(y);
            if (i < c1) C[i] = carry + ex;
            carry += simd_sum(y);
        }
        if (ln == 0) C[c1] = carry;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    // The chunks' offsets (exclusive) and the total.
    if (sg == 0) {
        SF x = ln < PS_NSG ? PRE[ln] : SF(0.0f);
        SF ex = simd_prefix_exclusive_sum(x);
        SF tot = simd_sum(x);
        simdgroup_barrier(mem_flags::mem_threadgroup);
        if (ln < PS_NSG) PRE[ln] = ex;
        if (ln == 0) PRE[PS_NSG] = tot;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    SF total = PRE[PS_NSG];
    for (uint h = lid; h < nt; h += PS_TG) {
        TH x = thl[h];
        float val = 0.0f;
        if (SVAL(total) != 0.0f && (fold || x.lo != PS_NONE)) {
            SF back = x.same >= 0 ? SPLIT(SF(RO(uint(x.same))), sigma) : SF(0.0f);
            SF matched = total - C[x.ena] - C[x.enb] + back;
            if (fold) {
                val = cf.x * SVAL(matched);
            } else {
                SF wlo = x.lo >= ns ? total : S[x.lo] + PRE[x.lo / chunk];
                SF whi = x.hi >= ns ? total : S[x.hi] + PRE[x.hi / chunk];
                SF wv = wlo - C[x.lta] - C[x.ltb];
                SF upto = whi - C[x.lea] - C[x.leb] + back;
                val = SPAY(cf, wv, matched - upto, matched);
            }
        }
#if MARG
        val *= mwt[h];
#endif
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
// Values of the nodes [lo, lo + count) from their children, and the traverser's DCFR update. `fuse`: then the
// traverser's new strategy too (`rm` of the next pass, which `up_rm` makes unneeded: the same arithmetic on the same
// regrets, so the same bits).
inline void up_body(constant Params &p, device const uint *kind, device const uint *player, device const uint *first,
                    device const uint *nch, device const uint *card, device const uint *soff, device float *strat,
                    device float *regrets, device float *ssum, device const float *reach, device float *cfv,
                    device const uint *hands, device const float *weight, device const uint *rslot,
                    device const uint *parent, device const uint *alive, device const uint *moff,
                    device const uint4 *mir, device const uint *perm, device const uint *lkoff, device const float *lk,
                    uint2 gid, bool fuse) {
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
        // Cards a reduced tree left out: the representative's row with the hands' suits swapped (7 rows per player,
        // `subtree_plan::PERM_ROWS`: pair 6 is a dead-card river's identity).
        for (uint m = moff[v]; m < moff[v + 1]; m++) {
            uint4 e = mir[m];
            if ((hc & 255) != e.z && (hc >> 8) != e.z) s += cfv[e.x * p.maxh + perm[(trav * 7u + e.y) * p.maxh + h]];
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
    // A hand that does not learn (frozen, locked: the CPU's mask, a locked node): regrets, sums and strategy unchanged.
    if (LOCKS && frozen(lkoff, lk, v, h)) return;
    float own = reach[roff(p, rslot[v], trav) + h];
    for (uint i = 0; i < na; i++) {
        uint e = off + i * n + h;
        float r = regrets[e];
        regrets[e] = r * (r > 0.0f ? p.pos : p.neg) + (cfv[(f + i) * p.maxh + h] - val);
        ssum[e] = ssum[e] * p.gamma + own * strat[e];
    }
    if (fuse) {
        // `rm`'s arithmetic, on the regrets just written (this thread's own entries).
        float s = 0.0f;
        for (uint i = 0; i < na; i++) s += max(regrets[off + i * n + h], 0.0f);
        for (uint i = 0; i < na; i++) strat[off + i * n + h] = s > 0.0f ? max(regrets[off + i * n + h], 0.0f) / s : 1.0f / float(na);
    }
}

#define UP_ARGS constant Params &p [[buffer(0)]], device const uint *kind [[buffer(1)]], \
    device const uint *player [[buffer(2)]], device const uint *first [[buffer(3)]], \
    device const uint *nch [[buffer(4)]], device const uint *card [[buffer(5)]], \
    device const uint *soff [[buffer(6)]], device float *strat [[buffer(7)]], \
    device float *regrets [[buffer(8)]], device float *ssum [[buffer(9)]], \
    device const float *reach [[buffer(10)]], device float *cfv [[buffer(11)]], \
    device const uint *hands [[buffer(12)]], device const float *weight [[buffer(13)]], \
    device const uint *rslot [[buffer(14)]], device const uint *parent [[buffer(15)]], \
    device const uint *alive [[buffer(16)]], device const uint *moff [[buffer(17)]], \
    device const uint4 *mir [[buffer(18)]], device const uint *perm [[buffer(19)]], \
    device const uint *lkoff [[buffer(28)]], device const float *lk [[buffer(29)]], \
    uint2 gid [[thread_position_in_grid]]
#define UP_CALL(fuse) up_body(p, kind, player, first, nch, card, soff, strat, regrets, ssum, reach, cfv, hands, weight, \
    rslot, parent, alive, moff, mir, perm, lkoff, lk, gid, fuse)
kernel void up(UP_ARGS) { UP_CALL(false); }
kernel void up_rm(UP_ARGS) { UP_CALL(true); }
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
fn shader_li(locks: bool) -> String {
    SHADER_LI.replacen("using namespace metal;\n", &format!("using namespace metal;\n#define LOCKS {}\n{FP8_METAL}", locks as u32), 1)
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

// Locks (`subtree_plan::lock_entry`; LOCKS, defined by the host: 1 when the tree has one): node v's entry at
// `lk[lkoff[v]]` (NONE: no lock), a flag per hand (0 learns, 1 frozen, 2 plays the locked row) then the locked rows.
inline bool frozen(device const uint *lkoff, device const float *lk, uint v, uint h) {
    uint o = lkoff[v];
    return o != 0xFFFFFFFFu && lk[o + h] != 0.0f;
}
inline bool locked_row(device const uint *lkoff, device const float *lk, uint v, uint h) {
    uint o = lkoff[v];
    return o != 0xFFFFFFFFu && lk[o + h] == 2.0f;
}
inline void lock_strat(device const uint *lkoff, device const float *lk, uint v, uint n, uint na, uint off, uint h,
                       device float *strat) {
    uint o = lkoff[v] + n;
    for (uint i = 0; i < na; i++) strat[off + i * n + h] = lk[o + i * n + h];
}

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
                  device const uint *loff [[buffer(10)]], device const uint *ltab [[buffer(11)]], device const uint *lkoff [[buffer(28)]], device const float *lk [[buffer(29)]],
                  uint2 gid [[thread_position_in_grid]]) {
    if (gid.y >= p.count) return;
    uint v = act[gid.y];
    uint n = nh(p, player[v]);
    uint h = gid.x;
    if (h >= n) return;
    uint na = nch[v], off = soff[v];
    if (LOCKS && locked_row(lkoff, lk, v, h)) { lock_strat(lkoff, lk, v, n, na, off, h, strat); return; }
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
                  device const uint *perm [[buffer(18)]], device const uint *lkoff [[buffer(28)]], device const float *lk [[buffer(29)]], uint2 gid [[thread_position_in_grid]]) {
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
        // Cards a reduced tree left out: the representative's row with the hands' suits swapped (7 rows per player,
        // `subtree_plan::PERM_ROWS`: pair 6 is a dead-card river's identity).
        for (uint m = moff[v]; m < moff[v + 1]; m++) {
            uint4 e = mir[m];
            if ((hc & 255) != e.z && (hc >> 8) != e.z) s += cfv[e.x * p.maxh + perm[(trav * 7u + e.y) * p.maxh + h]];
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
    if (LOCKS && frozen(lkoff, lk, v, h)) return;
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
    /// Split (double-float) terminal sums; false: f32 (asked for, or exact bunching's `term_bx`).
    split: bool,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    rm: Pipeline,
    down: Pipeline,
    term: Pipeline,
    up: Pipeline,
    /// `up` with the traverser's regret matching fused in (`set_fused_regret_matching`).
    up_rm: Pipeline,
    /// Regret matching in the values pass (`up_rm`) instead of its own `rm` pass at the start of the next one (DCFR
    /// with sums only; the same bits).
    fuse_rm: bool,
    term2: Pipeline,
    term_tg: Pipeline,
    term_ps: Pipeline,
    term_bx: Pipeline,
    symm: Pipeline,
    /// The tree is reduced (suit isomorphism): `symm` runs after each level's values.
    sym: bool,
    /// Exact bunching: terminals use `term_bx` with the matrices in `Bufs::bmat`.
    bunched: bool,
    /// Marginal bunching: terminals use `term_ps` with the weights in `Bufs::mq` (no other terminal kernel reads them).
    marginal: bool,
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
    /// The averaging weight's exponent (`solver::averaging`), the game's when the run started.
    averaging: u8,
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
    /// Threads per threadgroup along the hands of the per-node passes (`set_threadgroup_width`; 64).
    tg_width: usize,
    /// GPU seconds per phase (regret matching and reaches, terminals, values and updates) while profiling
    /// (`set_profile`), each phase then in a command buffer of its own.
    profile: Option<[f64; 3]>,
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
    /// Marginal bunching: per board both players' hand weights (`subtree_plan::Plan::mq`), and each terminal's block.
    mq: Buffer,
    mqoff: Buffer,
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
    /// Locks (`subtree_plan::lock_entry`): each node's entry in `lk` (u32::MAX: none), and the entries.
    lkoff: Buffer,
    lk: Buffer,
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
    // (What a run is counted by before the tree is built; the rest shows only here.)
    let rows = |n: &Node| if let Node::Action(a) = n { a.regrets.len() as u64 } else { 0 };
    if !crate::gpu_need::lendable(order.iter().map(|x| rows(x.0)).sum()) {
        return None;
    }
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
    let rows = |n: &Node| if let Node::Action(a) = n { a.regrets.len().max(a.strat_sum.len()) as u64 } else { 0 };
    let (mut ok_f, mut ok_q) = (crate::gpu_need::lendable(order.iter().map(|x| rows(x.0)).sum()), true);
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

// ---------------------------------------------------------------- the safe layer (2026-12-21)
//
// Buffers and command passes for kernels that need no `unsafe` of their own (gpu_multiway.rs). The CPU sees a
// `Shared` buffer's contents only through `&mut` (`view`); a `Pass` borrows every buffer it binds and has waited for
// the GPU whenever a borrow can end (`cut` and `finish` wait; a pass that never got there never committed anything).
// So no CPU view overlaps the GPU's use, by the borrow checker. What a kernel does inside its buffers is the
// shader's: a wrapper cannot check its indexing.

mod plain {
    /// Element types of [`super::Shared`]: numbers, any bit pattern valid. Sealed (this module is private).
    pub trait Plain: Copy + Default {}
    impl Plain for u16 {}
    impl Plain for u32 {}
    impl Plain for f32 {}
}
use plain::Plain;

/// A CPU-visible Metal buffer of ours holding `len` `T`s.
pub(crate) struct Shared<T: Plain> {
    b: Buffer,
    len: usize,
    _t: std::marker::PhantomData<T>,
}

impl<T: Plain> Shared<T> {
    pub(crate) fn new(dev: &ProtocolObject<dyn MTLDevice>, data: &[T]) -> Result<Self, String> {
        Ok(Shared { b: buffer(dev, data)?, len: data.len(), _t: std::marker::PhantomData })
    }

    /// `len` zeros.
    pub(crate) fn zeros(dev: &ProtocolObject<dyn MTLDevice>, len: usize) -> Result<Self, String> {
        let bytes = len.checked_mul(std::mem::size_of::<T>()).ok_or("Metal: buffer size overflow")?;
        Ok(Shared { b: zeros(dev, bytes)?, len, _t: std::marker::PhantomData })
    }

    /// The contents; every index is checked against the buffer's length by the slice.
    pub(crate) fn view(&mut self) -> &mut [T] {
        // SAFETY: `&mut self` excludes any other view and any `Pass` that bound the buffer (it holds a borrow until it
        // has waited for the GPU); `self.b` is private and never handed out; `T` is a sealed number type.
        unsafe { slice(&mut self.b, self.len) }
    }
}

/// A [`Shared`] buffer of any element type, to bind.
pub(crate) trait Bind {
    #[doc(hidden)]
    fn raw(&self) -> BindRef<'_>;
}

/// The Metal buffer behind a [`Bind`]; opaque outside this module.
pub(crate) struct BindRef<'b>(&'b Buffer);

impl<T: Plain> Bind for Shared<T> {
    fn raw(&self) -> BindRef<'_> {
        BindRef(&self.b)
    }
}

/// The GPU seconds of a completed command buffer (0 before it completed).
fn gpu_seconds(cb: &ProtocolObject<dyn MTLCommandBuffer>) -> f64 {
    // SAFETY: `GPUStartTime` is a `CFTimeInterval` (f64) property without arguments that every MTLCommandBuffer has,
    // readable at any time (objc2-metal declares it only behind a feature); `cb` is live.
    let start: f64 = unsafe { objc2::msg_send![cb, GPUStartTime] };
    // SAFETY: as above, `GPUEndTime`.
    let end: f64 = unsafe { objc2::msg_send![cb, GPUEndTime] };
    end - start
}

/// One command buffer and its compute encoder, borrowing what it binds until the GPU is done with it. Committed and
/// waited for through `gpu_submit` (`cut`, `finish`), which reads the command's status: a failed command is an error.
pub(crate) struct Pass<'a> {
    queue: &'a ProtocolObject<dyn MTLCommandQueue>,
    /// `None` once committed (after a failed `cut`, no new one).
    cb: Option<CommandBuffer>,
    enc: Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>,
    /// The encoder still takes commands (Metal aborts the process when an open one is released, or one is used after
    /// it ended).
    open: bool,
    /// The bound pipeline's largest threadgroup; `None`: nothing bound, no dispatch allowed.
    max_width: Option<usize>,
}

/// Metal's compute argument table: 31 buffer slots, the first ours for the parameters.
const PASS_BUFFERS: usize = 30;
/// The most bytes `setBytes` takes.
const PASS_PARAM_BYTES: usize = 4096;

impl<'a> Pass<'a> {
    pub(crate) fn new(queue: &'a ProtocolObject<dyn MTLCommandQueue>) -> Result<Pass<'a>, String> {
        let cb = command_buffer(queue)?;
        let enc = cb.computeCommandEncoder().ok_or("Metal: no compute encoder (out of memory, or the device is gone)")?;
        Ok(Pass { queue, cb: Some(cb), enc, open: true, max_width: None })
    }

    /// The next dispatches run `pipe` with `params` at index 0 and `bufs` from index 1.
    pub(crate) fn bind(&mut self, pipe: &Pipeline, params: &[u32], bufs: &[&'a dyn Bind]) {
        let bytes = std::mem::size_of_val(params);
        assert!((1..=PASS_PARAM_BYTES).contains(&bytes), "{bytes} bytes of kernel parameters (1 to {PASS_PARAM_BYTES})");
        assert!(bufs.len() <= PASS_BUFFERS, "{} buffers bound, at most {PASS_BUFFERS}", bufs.len());
        assert!(self.open, "a pass used after it was committed");
        self.enc.setComputePipelineState(pipe);
        self.max_width = Some(pipe.maxTotalThreadsPerThreadgroup());
        let at = NonNull::from(params).cast::<c_void>();
        // SAFETY: copies the live slice's own size into the command at once: 1 to 4096 bytes, asserted above, as
        // `setBytes` requires, at slot 0; the encoder is open (asserted).
        unsafe { self.enc.setBytes_length_atIndex(at, bytes, 0) };
        for (i, b) in bufs.iter().enumerate() {
            let BindRef(raw) = b.raw();
            // SAFETY: a live buffer of ours at offset 0, in slot 1 to 30 (`bufs.len()` asserted above; Metal has 31); the
            // pass borrows it for `'a` and the command buffer retains it.
            unsafe { self.enc.setBuffer_offset_atIndex(Some(raw), 0, i + 1) };
        }
    }

    /// The threadgroup width to use: `width`, within what the bound pipeline allows.
    fn width(&self, width: usize) -> usize {
        assert!(self.open, "a pass used after it was committed");
        let max = self.max_width.expect("a dispatch before any pipeline is bound");
        assert!(width > 0, "a threadgroup of no threads");
        width.min(max)
    }

    /// `x * y` threads in groups of `width` along x (none: nothing runs).
    pub(crate) fn threads(&self, x: usize, y: usize, width: usize) {
        let width = self.width(width);
        if x == 0 || y == 0 {
            return;
        }
        self.enc.dispatchThreads_threadsPerThreadgroup(
            MTLSize { width: x, height: y, depth: 1 },
            MTLSize { width: width.min(x), height: 1, depth: 1 },
        );
    }

    /// `count` threadgroups of `width` threads (none: nothing runs).
    pub(crate) fn groups(&self, count: usize, width: usize) {
        let width = self.width(width);
        if count == 0 {
            return;
        }
        self.enc.dispatchThreadgroups_threadsPerThreadgroup(MTLSize { width: count, height: 1, depth: 1 }, MTLSize { width, height: 1, depth: 1 });
    }

    /// Run what was dispatched so far, wait, and go on in a new command buffer; the GPU seconds it took. On an error
    /// the pass takes no more commands.
    pub(crate) fn cut(&mut self) -> Result<f64, String> {
        let done = self.run()?;
        let took = gpu_seconds(done.buffer());
        *self = Pass::new(self.queue)?;
        Ok(took)
    }

    /// Run what was dispatched and wait for it.
    pub(crate) fn finish(mut self) -> Result<(), String> {
        self.run().map(drop)
    }

    /// Commits the command buffer and waits for it (`Submitted::wait` reads its status and error).
    fn run(&mut self) -> Result<Submitted, String> {
        self.close();
        let cb = self.cb.take().ok_or("a pass committed twice")?;
        let mut done = commit(cb);
        done.wait()?;
        Ok(done)
    }

    fn close(&mut self) {
        if std::mem::take(&mut self.open) {
            self.enc.endEncoding();
        }
    }
}

/// A pass dropped before `finish` (a panic or an error while encoding) ends its encoder and commits nothing.
impl Drop for Pass<'_> {
    fn drop(&mut self) {
        self.close();
    }
}

const ACTION: u32 = 0;
const CHANCE: u32 = 1;
const FOLD: u32 = 2;
const SHOW: u32 = 3;

impl GpuSolver {
    /// Whether the terminal sums are split (double-float) rather than f32: only the prefix-sum terminal kernel
    /// (`term_ps`) has them, so a run forced onto `term_tg` or the direct kernel (`set_prefix_terminals(false)`,
    /// `set_direct_terminals(true)`) or onto exact bunching's `term_bx` reports f32.
    pub fn split_sums(&self) -> bool {
        self.split && !self.bunched && (self.marginal || (self.ps && !self.direct))
    }

    /// Whether this machine has a Metal device.
    pub fn available() -> bool {
        MTLCreateSystemDefaultDevice().is_some()
    }

    /// The Metal device's name ("Apple M3 Pro", "Apple Paravirtual device" in a virtual machine): theta tune's
    /// fingerprint and its software-GPU check.
    pub fn device_name() -> Option<String> {
        MTLCreateSystemDefaultDevice().map(|d| d.name().to_string())
    }

    /// Flatten `game` (node locks included) onto the GPU, starting from its current regrets and
    /// strategy sums and iteration count. A suit-isomorphic build stays reduced (its left-out cards are read through
    /// their twins, as the CPU does, `ChanceNode::mirrors`); with exact bunching it is expanded first.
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
        // The f32 terminal sums' guard (results/gpu_parity_2026-12-21): such spots solve on the CPU.
        if let Some(why) = crate::subtree_plan::tiny_compatible_mass(game) {
            return Err(why);
        }
        // Node locks need f32 rows, as on the CPU (kept apart from the storage refusal below).
        if game.is_compressed() && crate::locks::has_locks(game) {
            return Err("node locks need f32 storage (16-bit storage refuses them, as on the CPU)".into());
        }
        if game.is_compressed() {
            return Err("the GPU has f32 and compact storage only (16-bit runs on the CPU)".into());
        }
        if let Some(why) = crate::subtree_plan::bunching_refusal(game, true) {
            return Err(why);
        }
        let (exact, marginal) = (crate::subtree_plan::exact_bunching(game), game.bunching().is_some_and(|b| b.method == crate::bunching::BunchingMethod::Marginal));
        if game.trust().is_some() {
            return Err("the trust-the-read game runs on the CPU".into());
        }
        let li = last_iterate_mode(game)?;
        // A lock set or removed mid-solve restarts the averages before the GPU takes the sums, as the CPU's `iterate`:
        // unparked first (a parked last-iterate game keeps its regrets where the restart writes the sums).
        game.unpark_last_iterate();
        game.settle();
        // A reduced tree stays reduced (the chance nodes' mirrors below), except with exact bunching, whose weights the
        // terminal kernel reads per dealt board.
        if !keep_reduced || exact {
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
        // The lock path is compiled only for a tree that has a lock (`LOCKS`): the others run the plain kernels.
        let locks = crate::locks::has_locks(game);
        // The prefix-sum terminal kernel's threadgroup rows are sized by the larger range (`term_ps`).
        let source = |xsum: bool| {
            format!("#define PS_MAXH {}\n#define LOCKS {}\n#define MARG {}\n#define XSUM {}\n{SPLIT_METAL}\n{SHADER}", maxh.max(1), locks as u32, marginal as u32, xsum as u32)
        };
        let lib = dev
            .newLibraryWithSource_options_error(&NSString::from_str(&source(false)), None)
            .map_err(|e| format!("Metal shader: {}", e.localizedDescription()))?;
        // The split terminal sums need IEEE rounding: `term_ps` comes from a library compiled with fast math off.
        let exact_sums = crate::subtree_plan::split_sums();
        let safe = if exact_sums {
            let opts = MTLCompileOptions::new();
            #[allow(deprecated)] // `mathMode` needs macOS 15
            opts.setFastMathEnabled(false);
            dev.newLibraryWithSource_options_error(&NSString::from_str(&source(true)), Some(&opts))
                .map_err(|e| format!("Metal shader (split sums): {}", e.localizedDescription()))?
        } else {
            lib.clone()
        };
        let pipe = |name: &str| -> Result<Pipeline, String> {
            let lib = if name == "term_ps" { &safe } else { &lib };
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
        // Locks (`subtree_plan::lock_entry`): each decision's entry in `lk` (u32::MAX: none).
        let mut lkoff = vec![u32::MAX; nn];
        let mut lk: Vec<f32> = vec![];
        // Marginal bunching: each terminal's block of hand weights, its board's `rho(B)` in its coefficients.
        let mut marg = crate::subtree_plan::Marginals::new(game);
        let mut mqoff = vec![0u32; if marginal { nn } else { 0 }];
        for (v, &(node, par, e, c)) in order.iter().enumerate() {
            marg.enter(v, par, c);
            if marginal && matches!(node, Node::Fold { .. } | Node::Showdown { .. }) {
                let (at, rb) = marg.terminal(v)?;
                mqoff[v] = at;
                let k = terminal_coefs(game, node);
                for t in 0..2 {
                    coef[v * 2 + t] = k[t].map(|x| (x as f64 * rb) as f32);
                }
            }
            parent[v] = par;
            edge[v] = e;
            card[v] = c;
            match node {
                Node::Action(a) => {
                    kind[v] = ACTION;
                    player[v] = a.player as u32;
                    nch[v] = a.children.len() as u32;
                    if let Some(why) = crate::subtree_plan::decision_refusal(a) {
                        return Err(why);
                    }
                    if let Some(e) = crate::subtree_plan::lock_entry(a, n[a.player] as usize) {
                        if a.packed.is_some() {
                            return Err("a lock on an 8-bit row (the compact storage locks f32 rows only)".into());
                        }
                        lkoff[v] = u32::try_from(lk.len()).map_err(|_| "too many locked rows for the GPU".to_string())?;
                        lk.extend(e);
                    }
                    let row = a.actions.len() * game.t.hands[a.player].len();
                    if li {
                        // The current strategy packed breadth-first; the regrets at their own offsets.
                        soff[v] = crate::subtree_plan::row32("strategy rows", entries, row)?;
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
                        roff[v] = match a.packed.as_deref() {
                            Some(pk) => crate::subtree_plan::row32("8-bit rows", off, pk.regrets.len())?,
                            None => crate::subtree_plan::row32("rows", off, row)?,
                        };
                        act_roff.push(roff[v]);
                        act_soff.push(soff[v]);
                        act.push(v as u32);
                    } else {
                        // Shared: the row's own offset in the arena; else packed breadth-first.
                        // Checked: a row past 2^32 entries would wrap onto another (`subtree_plan::index32`).
                        soff[v] = crate::subtree_plan::row32(
                            "rows",
                            match &shared {
                                Some(_) => a.regrets.placement().map_or(0, |(_, o)| o),
                                None => entries,
                            },
                            row,
                        )?;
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
                    // A dead-card river's mirror (`tree::IDENTITY_PAIR`) reads it as it is (`perm`'s 7th row).
                    for m in ch.mirrors.iter() {
                        mirrors.push((v as u32, m.rep as u32, m.pair as u32, m.card as u32));
                    }
                }
                Node::Fold { .. } => {
                    kind[v] = FOLD;
                    terms.push(v as u32);
                    if !marginal {
                        let c = terminal_coefs(game, node);
                        coef[v * 2] = c[0];
                        coef[v * 2 + 1] = c[1];
                    }
                }
                Node::Showdown { table, .. } => {
                    kind[v] = SHOW;
                    terms.push(v as u32);
                    if !marginal {
                        let c = terminal_coefs(game, node);
                        coef[v * 2] = c[0];
                        coef[v * 2 + 1] = c[1];
                    }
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
        if let Some(bun) = game.bunching().filter(|_| exact) {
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
                            _ => return Err("exact bunching without its matrices".into()),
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
            for (v, &(node, par, ..)) in order.iter().enumerate() {
                nmask[v] = match node {
                    Node::Action(a) => crate::subtree_plan::board_sym_mask(&a.board, &game.t),
                    Node::Chance(c) => crate::subtree_plan::board_sym_mask(&c.board, &game.t),
                    _ => nmask[par as usize],
                };
            }
        }
        let orb = if reduced { crate::subtree_plan::orbit_table(game, maxh as usize) } else { vec![0u32] };
        // The shaders' stride is 7 rows per player (`perm[(trav * 7u + pair) * maxh + h]`).
        const _: () = assert!(crate::subtree_plan::PERM_ROWS == 7);
        let perm = crate::subtree_plan::hand_perms(game, maxh as usize);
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
        // The bounds layer (`gpu/bounds.rs`): every index the shaders compute from these tables stays inside its
        // buffer, value and reach rows in 32-bit indices included; checked before any buffer is made.
        {
            let (mut rlen, mut packed) = (vec![0u32; nn], vec![false; nn]);
            for (v, &(node, ..)) in order.iter().enumerate() {
                if let Node::Action(a) = node {
                    let (len, pk) = match a.packed.as_deref() {
                        Some(pk) => (pk.regrets.len(), true),
                        None => (a.regrets.len(), false),
                    };
                    rlen[v] = u32::try_from(len).map_err(|_| "a row past 2^32 entries".to_string())?;
                    packed[v] = pk;
                }
            }
            let regrets = match (&shared, &shared_li.0) {
                (Some([r, _]), _) | (None, Some(r)) => r.len(),
                (None, None) => if li { f32_len } else { entries },
            };
            bounds::check(&bounds::Tables {
                levels: &levels,
                kind: &kind,
                player: &player,
                parent: &parent,
                first: &first,
                nch: &nch,
                soff: &soff,
                roff: &roff,
                rlen: &rlen,
                packed: &packed,
                loff: &loff,
                lkoff: &lkoff,
                rslot: &rslot,
                board: &board,
                boff: &boff,
                moff: &moff,
                mir: &mir,
                perm: &perm,
                n,
                maxh,
                slots,
                li,
                bunching: exact,
                mqoff: &mqoff,
                mq: marg.mq.len(),
                strat: entries,
                regrets,
                ssum: match &shared {
                    Some([_, s]) => s.len(),
                    None => if li { 0 } else { entries },
                },
                fp8: shared_li.1.as_ref().map_or(fp8_len, |q| q.len()),
                ltab: ltab.len(),
                lk: lk.len(),
                boards: tables.len(),
                bmat: bmat.len(),
            })?;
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
            mq: buffer(&dev, &marg.mq)?,
            mqoff: buffer(&dev, &mqoff)?,
            ps_oh: buffer(&dev, &ps_oh)?,
            ps_th: buffer(&dev, &ps_th)?,
            ps_loff: buffer(&dev, &ps_loff)?,
            ps_seg: buffer(&dev, &ps_seg)?,
            moff: buffer(&dev, &moff)?,
            mir: buffer(&dev, &mir)?,
            perm: buffer(&dev, &perm)?,
            nmask: buffer(&dev, &nmask)?,
            orb: buffer(&dev, &orb)?,
            lkoff: buffer(&dev, &lkoff)?,
            lk: buffer(&dev, &lk)?,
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
                .newLibraryWithSource_options_error(&NSString::from_str(&shader_li(locks)), Some(&opts))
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
            split: crate::subtree_plan::split_sums() && !exact,
            queue: dev.newCommandQueue().ok_or("no Metal command queue")?,
            rm: pipe("rm")?,
            down: pipe("down")?,
            term: pipe("term")?,
            up: pipe("up")?,
            up_rm: pipe("up_rm")?,
            fuse_rm: false,
            term2: pipe("term2")?,
            term_tg: pipe("term_tg")?,
            term_ps: pipe("term_ps")?,
            term_bx: pipe("term_bx")?,
            symm: pipe("symm")?,
            sym: reduced && nmask.iter().any(|&m| m != 0),
            bunched: exact,
            marginal,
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
            tg_width: 64,
            profile: None,
            terms: terms.len() as u32,
            iteration: game.iteration,
            averaging: game.averaging(),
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

    /// Threads per threadgroup along the hands of the per-node passes (regret matching, reaches, values; default
    /// 64): for measuring (gpu_bench `GPU_TGW`); the answers do not depend on it.
    pub fn set_threadgroup_width(&mut self, w: usize) {
        self.tg_width = w.clamp(1, 1024);
    }

    /// Regret matching fused into the values pass (`up_rm`: the traverser's new strategy written where its regrets are
    /// updated, so the next pass needs no `rm`), DCFR with sums only (the last-iterate mode keeps `rm_li`). The same
    /// arithmetic on the same regrets: the same bits (`tests::fused_regret_matching_gives_the_same_bits`).
    pub fn set_fused_regret_matching(&mut self, on: bool) {
        self.fuse_rm = on;
        // The next pass matches every decision's regrets once (the last `up` may not have).
        self.primed = false;
    }

    /// Profiling on (`Some`) or off: each phase of an iteration in a command buffer of its own, its GPU time added to
    /// `profile()`. Slower (a command buffer per phase), for finding where the time goes; same answers.
    pub fn set_profile(&mut self, on: bool) {
        self.profile = on.then_some([0.0; 3]);
    }

    /// GPU seconds so far per phase: regret matching and reaches, terminals, values and updates (None: not profiling).
    pub fn profile(&self) -> Option<[f64; 3]> {
        self.profile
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
            + self.b.mq.length()
            + self.b.ps_oh.length()
            + self.b.ps_th.length()
            + self.b.ps_loff.length()
            + self.b.ps_seg.length()
    }

    /// The root's value row (node 0's, our own buffer), which every pass ends by writing.
    fn root_values(&mut self) -> &mut [f32] {
        let len = self.n[1] as usize;
        // SAFETY: `cfv` is our own shared buffer of a `maxh` row per node, node 0's first; `iterate` calls this before
        // it commits and after it waited, so no command runs while the slice lives.
        unsafe { slice(&mut self.b.cfv, len) }
    }

    /// `count` iterations in one command buffer: DCFR, or DCFR+ without sums in the last-iterate mode. An error (a
    /// command failed, or left no trace of having run: `crate::gpu_fault`) leaves the rows unusable.
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
        if count == 0 {
            return Ok(());
        }
        self.root_values().fill(crate::gpu_fault::UNWRITTEN);
        let mut cb = command_buffer(&self.queue)?;
        let mut enc = cb.computeCommandEncoder().ok_or("Metal: no command encoder")?;
        // Profiling (`set_profile`): each phase in a command buffer of its own, timed by the GPU.
        let mut marks: Vec<(Submitted, usize)> = vec![];
        let tgw = self.tg_width;
        macro_rules! set {
            ($i:expr, $b:expr) => {
                // SAFETY: binds a live buffer of ours at offset 0 to slot `i` of the encoder; every kernel reads its
                // slots within the lengths the flattening gave the buffers.
                unsafe { enc.setBuffer_offset_atIndex(Some($b), 0, $i) }
            };
        }
        macro_rules! params {
            ($p:expr) => {{
                let p: &Params = $p;
                // The pointer and the size are made outside the unsafe block: it holds the one unsafe call.
                let ptr = NonNull::from(p).cast::<c_void>();
                let size = std::mem::size_of::<Params>();
                // SAFETY: copies `size` (`size_of::<Params>()`) bytes from the live `p` into the command (setBytes
                // copies at once); `Params` is `repr(C)` plain numbers, as the shader declares it.
                unsafe { enc.setBytes_length_atIndex(ptr, size, 0) }
            }};
        }
        macro_rules! grid2 {
            ($x:expr, $y:expr) => {{
                let (x, y): (u32, u32) = ($x, $y);
                enc.dispatchThreads_threadsPerThreadgroup(
                    MTLSize { width: x as usize, height: y as usize, depth: 1 },
                    MTLSize { width: tgw.min(x as usize).max(1), height: 1, depth: 1 },
                )
            }};
        }
        // The end of a phase (0 regret matching and reaches, 1 terminals, 2 values and updates): when profiling, its
        // command buffer is committed and a new one begun.
        macro_rules! cut {
            ($ph:expr) => {
                if self.profile.is_some() {
                    enc.endEncoding();
                    marks.push((commit(cb), $ph));
                    cb = command_buffer(&self.queue)?;
                    enc = cb.computeCommandEncoder().ok_or("Metal: no command encoder")?;
                }
            };
        }
        for _ in 0..count {
            self.iteration += 1;
            let t = self.iteration as f64;
            let prev = t - 1.0;
            // DCFR+ (`CfrVariant::step`): the same positive discount, negative regrets clipped (neg 0), no sums.
            let pos = if prev > 0.0 { let q = prev * prev.sqrt(); (q / (q + 1.0)) as f32 } else { 0.0 };
            let neg = if prev > 0.0 && self.li.is_none() { 0.5 } else { 0.0 };
            let gamma = crate::solver::averaging::factor(self.iteration, self.averaging);
            for trav in 0..2u32 {
                let stamp = self.iteration.wrapping_mul(2).wrapping_add(trav + 1);
                let base = Params { lo: 0, count: 0, trav, maxh: self.maxh, n0: self.n[0], n1: self.n[1], pos, neg, gamma, only: 2, stamp };
                // Regret matching and reaches: only the player updated in the previous pass
                // (1 - trav) changed since, except on the first pass.
                let q = 1 - trav;
                let all = !self.primed;
                self.primed = true;
                let (list, count) = if all { (&self.b.act, self.act_nodes) } else { (&self.b.act_p[q as usize], self.act_of[q as usize]) };
                // Fused (DCFR with sums): the previous pass's `up_rm` already matched player q's regrets.
                let count = if self.fuse_rm && self.li.is_none() && !all { 0 } else { count };
                params!(&Params { count, ..base });
                match &self.li {
                    Some(l) => {
                        enc.setComputePipelineState(&l.rm);
                        set!(28, &self.b.lkoff);
                        set!(29, &self.b.lk);
                        for (i, b) in [list, &self.b.player, &self.b.nch, &self.b.soff, &self.b.regrets, &self.b.strat, &l.roff, &l.fp8, &l.scale, &l.loff, &l.ltab]
                            .into_iter()
                            .enumerate()
                        {
                            set!(i + 1, b);
                        }
                    }
                    None => {
                        enc.setComputePipelineState(&self.rm);
                        set!(28, &self.b.lkoff);
                        set!(29, &self.b.lk);
                        for (i, b) in [list, &self.b.player, &self.b.nch, &self.b.soff, &self.b.regrets, &self.b.strat].into_iter().enumerate() {
                            set!(i + 1, b);
                        }
                    }
                }
                if count > 0 {
                    grid2!(self.maxh, count);
                }
                // Reaches, root to leaves.
                enc.setComputePipelineState(&self.down);
                for (i, b) in
                    [&self.b.kind, &self.b.player, &self.b.parent, &self.b.edge, &self.b.card, &self.b.soff, &self.b.strat, &self.b.reach, &self.b.hands, &self.b.rslot, &self.b.alive]
                        .into_iter()
                    .enumerate()
                {
                    set!(i + 1, b);
                }
                for &(lo, hi) in &self.levels[1..] {
                    params!(&Params { lo, count: hi - lo, only: if all { 2 } else { q }, ..base });
                    grid2!(if all { 2 * self.maxh } else { self.maxh }, hi - lo);
                }
                cut!(0);
                // Terminals.
                if self.bunched {
                    enc.setComputePipelineState(&self.term_bx);
                    params!(&Params { count: self.terms, ..base });
                    for (i, b) in [
                        &self.b.terms, &self.b.kind, &self.b.coef, &self.b.reach, &self.b.cfv, &self.b.board, &self.b.strength, &self.b.parent,
                        &self.b.player, &self.b.edge, &self.b.soff, &self.b.strat, &self.b.rslot, &self.b.bmat, &self.b.boff,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        set!(i + 1, b);
                    }
                    grid2!(self.maxh, self.terms);
                } else if self.direct && !self.marginal {
                    enc.setComputePipelineState(&self.term2);
                    params!(&Params { count: self.terms, ..base });
                    for (i, b) in [
                        &self.b.terms, &self.b.kind, &self.b.coef, &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.board, &self.b.strength,
                        &self.b.parent, &self.b.player, &self.b.edge, &self.b.soff, &self.b.strat, &self.b.rslot,
                    ]
                        .into_iter()
                        .enumerate()
                    {
                        set!(i + 1, b);
                    }
                    grid2!(self.maxh, self.terms);
                } else if self.ps || self.marginal {
                    enc.setComputePipelineState(&self.term_ps);
                    if self.marginal {
                        set!(17, &self.b.mq);
                        set!(18, &self.b.mqoff);
                    }
                    params!(&Params { count: self.terms, ..base });
                    for (i, b) in [
                        &self.b.terms, &self.b.kind, &self.b.coef, &self.b.reach, &self.b.cfv, &self.b.board, &self.b.parent, &self.b.player,
                        &self.b.edge, &self.b.soff, &self.b.strat, &self.b.rslot, &self.b.ps_oh, &self.b.ps_th, &self.b.ps_loff, &self.b.ps_seg,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        set!(i + 1, b);
                    }
                    enc.dispatchThreadgroups_threadsPerThreadgroup(
                        MTLSize { width: self.terms as usize, height: 1, depth: 1 },
                        MTLSize { width: PS_TG, height: 1, depth: 1 },
                    );
                } else {
                    enc.setComputePipelineState(if self.tg { &self.term_tg } else { &self.term });
                    params!(&Params { count: self.terms, ..base });
                    for (i, b) in [
                        &self.b.terms, &self.b.kind, &self.b.coef, &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.same, &self.b.board, &self.b.items,
                        &self.b.item_off, &self.b.parent, &self.b.player, &self.b.edge, &self.b.soff, &self.b.strat, &self.b.strength,
                        &self.b.rslot, &self.b.scratch,
                    ]
                        .into_iter()
                        .enumerate()
                    {
                        set!(i + 1, b);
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
                cut!(1);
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
                        set!(28, &self.b.lkoff);
                        set!(29, &self.b.lk);
                        for (i, b) in up_li.into_iter().enumerate() {
                            set!(i + 1, b);
                        }
                        params!(&Params { lo, count: hi - lo, ..base });
                        grid2!(self.maxh, hi - lo);
                        let (a, z) = l.lvl8[lvl][trav as usize];
                        if z > a {
                            enc.setComputePipelineState(&l.up8);
                            for (i, b) in up8.into_iter().enumerate() {
                                set!(i + 1, b);
                            }
                            params!(&Params { lo: a, count: z - a, ..base });
                            enc.dispatchThreadgroups_threadsPerThreadgroup(
                                MTLSize { width: (z - a) as usize, height: 1, depth: 1 },
                                MTLSize { width: TG8, height: 1, depth: 1 },
                            );
                        }
                        if self.sym {
                            enc.setComputePipelineState(&self.symm);
                            for (i, b) in [&self.b.kind, &self.b.player, &self.b.parent, &self.b.cfv, &self.b.nmask, &self.b.orb].into_iter().enumerate() {
                                set!(i + 1, b);
                            }
                            params!(&Params { lo, count: hi - lo, ..base });
                            grid2!(self.maxh, hi - lo);
                        }
                    }
                    cut!(2);
                    continue;
                }
                let up = if self.fuse_rm { &self.up_rm } else { &self.up };
                enc.setComputePipelineState(up);
                set!(28, &self.b.lkoff);
                set!(29, &self.b.lk);
                for (i, b) in [
                    &self.b.kind, &self.b.player, &self.b.first, &self.b.nch, &self.b.card, &self.b.soff, &self.b.strat, &self.b.regrets, &self.b.ssum,
                    &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.weight, &self.b.rslot, &self.b.parent, &self.b.alive, &self.b.moff,
                    &self.b.mir, &self.b.perm,
                ]
                .into_iter()
                .enumerate()
                {
                    set!(i + 1, b);
                }
                let up_bufs = [
                    &self.b.kind, &self.b.player, &self.b.first, &self.b.nch, &self.b.card, &self.b.soff, &self.b.strat, &self.b.regrets, &self.b.ssum,
                    &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.weight, &self.b.rslot, &self.b.parent, &self.b.alive, &self.b.moff,
                    &self.b.mir, &self.b.perm,
                ];
                for &(lo, hi) in self.levels.iter().rev() {
                    params!(&Params { lo, count: hi - lo, ..base });
                    grid2!(self.maxh, hi - lo);
                    if self.sym {
                        enc.setComputePipelineState(&self.symm);
                        for (i, b) in [&self.b.kind, &self.b.player, &self.b.parent, &self.b.cfv, &self.b.nmask, &self.b.orb].into_iter().enumerate() {
                            set!(i + 1, b);
                        }
                        grid2!(self.maxh, hi - lo);
                        enc.setComputePipelineState(up);
                        for (i, b) in up_bufs.into_iter().enumerate() {
                            set!(i + 1, b);
                        }
                    }
                }
                cut!(2);
            }
        }
        enc.endEncoding();
        commit(cb).wait()?;
        if let Some(prof) = self.profile.as_mut() {
            for (c, ph) in &mut marks {
                c.wait()?;
                prof[*ph] += gpu_seconds(c.buffer());
            }
        }
        crate::gpu_fault::written(self.root_values(), "the root's values")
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
    pub fn finish(mut self, game: &mut Game) -> Result<(), String> {
        for b in [&mut self.b.cfv, &mut self.b.reach, &mut self.b.strat, &mut self.b.scratch, &mut self.b.bmat, &mut self.b.mq] {
            *b = zeros(&self.dev, 16)?;
        }
        self.copy_back(game, true);
        Ok(())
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

/// The breadth-first kernel's bounds layer: its tables against its buffers' lengths, before any command runs.
mod bounds;
#[cfg(test)]
pub(crate) mod tests;
/// The audit of 2026-12-22: every Metal kernel against the CPU row by row.
#[cfg(test)]
mod audit_tests;
