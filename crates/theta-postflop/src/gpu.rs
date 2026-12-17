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
    MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLComputeCommandEncoder, MTLComputePipelineState,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLLibrary, MTLResourceOptions, MTLSize,
};

use crate::arena::BlockRef;
use crate::tree::Node;
use crate::Game;

const SHADER: &str = r#"
#include <metal_stdlib>
using namespace metal;

constant uint ACTION = 0, CHANCE = 1, FOLD = 2, SHOW = 3;

struct Params {
    uint lo; uint count; uint trav; uint maxh;
    uint n0; uint n1; float pos; float neg; float gamma; uint only;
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
                 device const uint *rslot [[buffer(10)]], uint2 gid [[thread_position_in_grid]]) {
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
               device const uint *rslot [[buffer(14)]], uint2 gid [[thread_position_in_grid]]) {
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
    float own = reach[roff(p, rslot[v], trav) + h];
    for (uint i = 0; i < na; i++) {
        uint e = off + i * n + h;
        float r = regrets[e];
        regrets[e] = r * (r > 0.0f ? p.pos : p.neg) + (cfv[(f + i) * p.maxh + h] - val);
        ssum[e] = ssum[e] * p.gamma + own * strat[e];
    }
}
"#;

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
}

type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;
type Pipeline = Retained<ProtocolObject<dyn MTLComputePipelineState>>;

/// A game flattened onto the GPU (see the module comment).
pub struct GpuSolver {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    rm: Pipeline,
    down: Pipeline,
    term: Pipeline,
    up: Pipeline,
    term2: Pipeline,
    term_tg: Pipeline,
    term_bx: Pipeline,
    /// Exact bunching: terminals use `term_bx` with the matrices in `Bufs::bmat`.
    bunched: bool,
    /// Terminal kernel: `term_tg` (a threadgroup per terminal, default) or `term` (8 threads per
    /// terminal, each a sequential sweep). `GpuSolver::set_threadgroup_terminals`.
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
    /// The sequential-sweep terminal kernel's "upto" rows (allocated when that kernel is chosen).
    scratch: Buffer,
    /// Exact bunching: every board's weight matrix (natural hand order, OOP rows), and each
    /// terminal's offset into it.
    bmat: Buffer,
    boff: Buffer,
}

fn buffer<T: Copy>(dev: &ProtocolObject<dyn MTLDevice>, data: &[T]) -> Result<Buffer, String> {
    let len = (std::mem::size_of_val(data)).max(16);
    let b = dev
        .newBufferWithLength_options(len, MTLResourceOptions::StorageModeShared)
        .ok_or("Metal: buffer allocation failed")?;
    // SAFETY: a new shared buffer of at least `size_of_val(data)` bytes (`len` above), CPU-visible
    // (`StorageModeShared`) and used by no command yet, so nothing else reads or writes it; `T: Copy`.
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr() as *const u8, b.contents().as_ptr() as *mut u8, std::mem::size_of_val(data)) };
    Ok(b)
}

fn zeros(dev: &ProtocolObject<dyn MTLDevice>, bytes: usize) -> Result<Buffer, String> {
    let b = dev
        .newBufferWithLength_options(bytes.max(16), MTLResourceOptions::StorageModeShared)
        .ok_or("Metal: buffer allocation failed")?;
    // SAFETY: a new shared buffer of `bytes.max(16)` bytes, CPU-visible and used by no command yet.
    unsafe { std::ptr::write_bytes(b.contents().as_ptr() as *mut u8, 0, bytes.max(16)) };
    Ok(b)
}

/// A shared buffer over an arena block (no copy). The block is page-aligned and a whole number of
/// pages (`arena::Block`); the caller keeps it allocated while the buffer lives.
fn wrap(dev: &ProtocolObject<dyn MTLDevice>, block: &BlockRef<f32>) -> Option<Buffer> {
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
fn shareable(order: &[(&Node, u32, u32, u32)]) -> Option<[BlockRef<f32>; 2]> {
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

/// The first `len` `T`s of a shared buffer, writable.
///
/// # Safety
/// No other reference to the buffer's contents is alive while the slice is (`&mut Buffer` rules out a second slice
/// of the same handle, not the GPU or a no-copy arena behind it), and no command buffer using it runs;
/// `T` is a plain number type (any bit pattern valid). The length is checked against the buffer's here. (Before
/// the unsafe gate this was a safe function, unchecked, handing out `&mut` from `&Buffer`.)
unsafe fn slice<T: Copy>(b: &mut Buffer, len: usize) -> &mut [T] {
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

    /// Flatten `game` (chip EV, no locks) onto the GPU, starting from its current regrets and
    /// strategy sums and iteration count. An isomorphic build is expanded first.
    pub fn new(game: &mut Game) -> Result<GpuSolver, String> {
        Self::build(game, true)
    }

    /// `new` with copies of the regrets and sums even where the arenas could be shared (the old
    /// path, for tests, which check the two give the same bits, and for measuring the difference).
    pub fn new_with_copies(game: &mut Game) -> Result<GpuSolver, String> {
        Self::build(game, false)
    }

    fn build(game: &mut Game, share: bool) -> Result<GpuSolver, String> {
        if game.is_compressed() {
            return Err("GPU prototype: f32 storage only".into());
        }
        if let Some(b) = game.bunching() {
            if b.method != crate::bunching::BunchingMethod::Exact {
                return Err(format!("the GPU has exact bunching only (method {:?} runs on the CPU)", b.method));
            }
        }
        if !game.strategy_locks().is_empty() {
            return Err("GPU prototype: no locks".into());
        }
        game.expand_isomorphic();
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let lib = dev
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), None)
            .map_err(|e| format!("Metal shader: {}", e.localizedDescription()))?;
        let pipe = |name: &str| -> Result<Pipeline, String> {
            let f = lib.newFunctionWithName(&NSString::from_str(name)).ok_or(format!("no kernel {name}"))?;
            dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline {name}: {}", e.localizedDescription()))
        };
        let n = [game.t.hands[0].len() as u32, game.t.hands[1].len() as u32];
        let maxh = n[0].max(n[1]);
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
                        for (c, &card) in ch.children.iter().zip(&ch.cards) {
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
        let shared = if share { shareable(&order) } else { None };
        let mut act_soff = vec![];
        let mut boards: Vec<u64> = vec![];
        let mut items: Vec<[u32; 4]> = vec![];
        let mut item_off: Vec<u32> = vec![];
        let mut tables: Vec<&crate::tree::Showdown> = vec![];
        let rake = |pot: f64, inv: [f64; 2]| ((2.0 * inv[0].min(inv[1]) + pot) * game.rake_fraction).min(game.rake_cap);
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
                    // Shared: the row's own offset in the arena; else packed breadth-first.
                    soff[v] = match &shared {
                        Some(_) => a.regrets.placement().map_or(0, |(_, o)| o) as u32,
                        None => entries as u32,
                    };
                    act_soff.push(soff[v]);
                    entries += a.strat_sum.len();
                    act.push(v as u32);
                }
                Node::Chance(ch) => {
                    kind[v] = CHANCE;
                    nch[v] = ch.children.len() as u32;
                    weight[v] = ch.weight as f32;
                }
                Node::Fold { folder, pot, invested, .. } => {
                    kind[v] = FOLD;
                    terms.push(v as u32);
                    for trav in 0..2 {
                        // A utility table (ICM, bounties, ...): the traverser's value of this fold.
                        let u = if let Some(t) = &game.payoff {
                            t.fold(trav, *folder, *pot, *invested)
                        } else if *folder == trav {
                            -invested[trav]
                        } else {
                            let paid = if game.rake_folds { rake(*pot, *invested) } else { 0.0 };
                            pot + invested[1 - trav] - paid
                        };
                        coef[v * 2 + trav] = [u as f32, 0.0, 0.0, 0.0];
                    }
                }
                Node::Showdown { pot, invested, table, .. } => {
                    kind[v] = SHOW;
                    terms.push(v as u32);
                    // value = cw * W + cl * L + cm * matched (fast.rs's `Pay::showdown`).
                    for trav in 0..2 {
                        coef[v * 2 + trav] = match &game.payoff {
                            Some(t) => {
                                let [w, l, tie] = t.showdown(trav, *pot, *invested);
                                [0.0, (w - tie) as f32, (l - tie) as f32, tie as f32]
                            }
                            None => {
                                let pot = pot - rake(*pot, *invested);
                                let a = pot / 2.0 + invested[trav];
                                [0.0, a as f32, -a as f32, (pot / 2.0) as f32]
                            }
                        };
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
            regrets: match &shared {
                Some([r, _]) => wrap(&dev, r).ok_or("Metal: no-copy buffer failed")?,
                None => zeros(&dev, entries * 4)?,
            },
            ssum: match &shared {
                Some([_, s]) => wrap(&dev, s).ok_or("Metal: no-copy buffer failed")?,
                None => zeros(&dev, entries * 4)?,
            },
            reach,
            cfv,
            rslot: buffer(&dev, &rslot)?,
            scratch: zeros(&dev, 16)?,
            bmat: buffer(&dev, &bmat)?,
            boff: buffer(&dev, &boff)?,
        };
        // Copied: the regrets and strategy sums, decision by decision in the flattened
        // (breadth-first) order, into the buffers. Shared: already there.
        if shared.is_none() {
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
                    Node::Chance(c) => queue.extend(c.children.iter_mut()),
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
            term_bx: pipe("term_bx")?,
            bunched: game.bunching().is_some(),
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
        })
    }

    /// Whether the regret and strategy-sum buffers are the game's own arenas (no copies).
    pub fn is_shared(&self) -> bool {
        self.shared.is_some()
    }

    /// Terminal kernel: `false` (default) the CPU's sequential sweep, 8 threads per terminal;
    /// `true` one thread per terminal and hand, a direct loop over the opponent's hands (n^2;
    /// measured 2.6x slower on the turn benchmark).
    pub fn set_direct_terminals(&mut self, on: bool) {
        self.direct = on;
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

    /// Bytes held on the GPU (shared memory) beyond the game's own: the current strategy, and
    /// copies of the regrets and sums unless they are shared.
    pub fn bytes(&self) -> usize {
        let nn = self.nodes as usize;
        self.entries * if self.shared.is_some() { 4 } else { 12 } + self.slots as usize * (self.n[0] + self.n[1]) as usize * 4 + nn * self.maxh as usize * 4 + nn * 48
            + self.b.scratch.length()
            + self.b.bmat.length()
    }

    /// `count` DCFR iterations in one command buffer.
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
            let pos = if prev > 0.0 { let q = prev * prev.sqrt(); (q / (q + 1.0)) as f32 } else { 0.0 };
            let neg = if prev > 0.0 { 0.5 } else { 0.0 };
            let gamma = { let r = prev / t; (r * r) as f32 };
            for trav in 0..2u32 {
                let base = Params { lo: 0, count: 0, trav, maxh: self.maxh, n0: self.n[0], n1: self.n[1], pos, neg, gamma, only: 2 };
                // Regret matching and reaches: only the player updated in the previous pass
                // (1 - trav) changed since, except on the first pass.
                let q = 1 - trav;
                let all = !self.primed;
                self.primed = true;
                enc.setComputePipelineState(&self.rm);
                let (list, count) = if all { (&self.b.act, self.act_nodes) } else { (&self.b.act_p[q as usize], self.act_of[q as usize]) };
                params(&Params { count, ..base });
                for (i, b) in [list, &self.b.player, &self.b.nch, &self.b.soff, &self.b.regrets, &self.b.strat].into_iter().enumerate() {
                    set(i + 1, b);
                }
                if count > 0 {
                    grid2(self.maxh, count);
                }
                // Reaches, root to leaves.
                enc.setComputePipelineState(&self.down);
                for (i, b) in [&self.b.kind, &self.b.player, &self.b.parent, &self.b.edge, &self.b.card, &self.b.soff, &self.b.strat, &self.b.reach, &self.b.hands, &self.b.rslot]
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
                enc.setComputePipelineState(&self.up);
                for (i, b) in [
                    &self.b.kind, &self.b.player, &self.b.first, &self.b.nch, &self.b.card, &self.b.soff, &self.b.strat, &self.b.regrets, &self.b.ssum,
                    &self.b.reach, &self.b.cfv, &self.b.hands, &self.b.weight, &self.b.rslot,
                ]
                .into_iter()
                .enumerate()
                {
                    set(i + 1, b);
                }
                for &(lo, hi) in self.levels.iter().rev() {
                    params(&Params { lo, count: hi - lo, ..base });
                    grid2(self.maxh, hi - lo);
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
    /// strategies, exploitability, EVs), during a run whose regrets stay on the GPU.
    pub fn sync_strategy_sums(&self, game: &mut Game) {
        self.copy_back(game, false);
    }

    fn copy_back(&self, game: &mut Game, regrets_too: bool) {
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
                Node::Chance(c) => queue.extend(c.children.iter_mut()),
                _ => {}
            }
        }
        game.iteration = self.iteration;
    }
}

#[cfg(test)]
mod tests {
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
                Node::Chance(c) => c.children.iter().for_each(|c| bits(c, out)),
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
        for (direct, tg) in [(false, true), (false, false), (true, false)] {
            let (mut cpu, mut g) = (game(), game());
            for _ in 0..60 {
                cpu.iterate();
            }
            let mut gpu = GpuSolver::new(&mut g).unwrap();
            gpu.set_direct_terminals(direct);
            gpu.set_threadgroup_terminals(tg);
            gpu.iterate(25);
            gpu.iterate(35);
            gpu.write_back(&mut g);
            assert_eq!(g.iteration, 60);
            let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
            let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
            let tol = 2e-3 * cpu.cfg.pot;
            assert!((ec - eg).abs() < tol, "direct {direct} tg {tg}: exploitability {ec} vs {eg}");
            assert!((vc[0] - vg[0]).abs() < tol && (vc[1] - vg[1]).abs() < tol, "direct {direct} tg {tg}: {vc:?} vs {vg:?}");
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
}