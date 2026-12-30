//! **One of two kernels.** The 3-way kernels in CubeCL; their twin is native Metal's `gpu_multiway.metal` (`gpu_multiway.rs`). A change to one is made in the other too, or refused
//! there with the reason; a rule both need goes into `gpu_multiway_plan.rs`, which both use, wherever it can. The reference is the CPU engine
//! (`multiway`; for suit twins `ActionNode::tie`). `gpu_multiway_check` runs the same spots on both.
//!
//! 3-player postflop DCFR on the GPU through CubeCL (feature `gpu-cubecl`; CUDA on NVIDIA, wgpu elsewhere): the
//! kernels of the native Metal 3-way solver (`gpu_multiway.metal`; design: docs/design/gpu_multiway_2026-12-21.md)
//! written as `#[cube]` functions over the **same host plan** (`gpu_multiway`'s flattening, tables and buffers). Only
//! the kernels differ; the pass order, the tables and the arithmetic are the Metal kernels', in the same order:
//!
//! - `rm` / `avg`: regret matching (or the normalised strategy sums) of one list of decisions;
//! - `down`: reach rows down one depth (one cube per node);
//! - `term`: chip-EV terminal values of one depth for the traverser (one cube per terminal), the per-card class
//!   masses (phase A: one unit per (card, j / k / jk) walking that card's hands in strength order) then each hand
//!   O(1) plus the 52-card inclusion-exclusion (phase C), Neumaier-compensated in f32;
//! - `pairs` (module `pairs`): for payoffs that are not chip EV, what the order of the opponents' hands adds;
//! - `up`: values, regrets and strategy sums of the decisions and chance nodes of one depth.
//!
//! Differences from the Metal source, none in the arithmetic:
//! - 16-bit tables (combo, card, strength indices) are widened to u32 on upload: WGSL has no 16-bit integers.
//! - The terminal's per-card totals (`atab`, 159 floats) live in cube (shared) memory instead of device memory; the
//!   per-group table (`tab`) stays in device memory and is published to the cube with `sync_storage`.
//! - No early `return`s: every unit reaches every barrier.

use cubecl::prelude::*;

use crate::gpu_df_cube::{df_add, df_from, df_mul, df_mulf, df_value, Df};

mod pairs;

pub const ACTION: u32 = 0;
pub const CHANCE: u32 = 1;
pub const TERM: u32 = 2;
pub const NONE: u32 = 0xFFFF_FFFF;
/// The 16-bit tables' "none" (0xFFFF), kept as it is when they are widened.
pub const NO16: u32 = 0xFFFF;

/// This cube's index in a launch of `x * y` cubes (grids are split so no dimension passes 65,535).
#[cube]
fn cube_lin() -> u32 {
    CUBE_POS_Y * CUBE_COUNT_X + CUBE_POS_X
}

/// The hand count of player `q`.
#[cube]
fn np(q: u32, n0: u32, n1: u32, n2: u32) -> u32 {
    let mut n = n2;
    if q == 0 {
        n = n0;
    } else if q == 1 {
        n = n1;
    }
    n
}

/// Player `q`'s first entry in the per-player hand tables (`hcombo`).
#[cube]
fn hoff(q: u32, n0: u32, n1: u32) -> u32 {
    let mut o = n0 + n1;
    if q == 0 {
        o = 0;
    } else if q == 1 {
        o = n0;
    }
    o
}

/// Whether hand `h` of the player whose hands start at `ho` holds `card`.
#[cube]
fn holds(hcombo: &[u32], cc: &[u32], ho: u32, h: u32, card: u32) -> bool {
    let c = cc[hcombo[(ho + h) as usize] as usize];
    (c & 0xFF) == card || (c >> 8) == card
}

/// The decision's strategy from its regrets (regret matching) into `strat`.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn rm(
    list: &[u32],
    player: &[u32],
    nch: &[u32],
    soff: &[u32],
    reg: &[f32],
    strat: &mut [f32],
    lo: u32,
    count: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    hcubes: u32,
) {
    let cl = cube_lin();
    let y = cl / hcubes;
    let h = (cl % hcubes) * CUBE_DIM_X + UNIT_POS_X;
    if y < count {
        let v = list[(lo + y) as usize] as usize;
        let n = np(player[v], n0, n1, n2);
        if h < n {
            let na = nch[v];
            let o = soff[v];
            let mut d = 0.0f32;
            for a in 0..na {
                d += max(reg[(o + a * n + h) as usize], 0.0f32);
            }
            let uni = 1.0f32 / f32::cast_from(na);
            for a in 0..na {
                let x = max(reg[(o + a * n + h) as usize], 0.0f32);
                let mut s = uni;
                if d > 0.0f32 {
                    s = x / d;
                }
                strat[(o + a * n + h) as usize] = s;
            }
        }
    }
}

/// The average strategy (strategy sums normalised; `sums` 0: the regret match) into `strat`.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn avg(
    list: &[u32],
    player: &[u32],
    nch: &[u32],
    soff: &[u32],
    reg: &[f32],
    strat: &mut [f32],
    ssum: &[f32],
    lo: u32,
    count: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    sums: u32,
    hcubes: u32,
) {
    let cl = cube_lin();
    let y = cl / hcubes;
    let h = (cl % hcubes) * CUBE_DIM_X + UNIT_POS_X;
    if y < count {
        let v = list[(lo + y) as usize] as usize;
        let n = np(player[v], n0, n1, n2);
        if h < n {
            let na = nch[v];
            let o = soff[v];
            let uni = 1.0f32 / f32::cast_from(na);
            if sums != 0 {
                let mut s = 0.0f32;
                for a in 0..na {
                    s += ssum[(o + a * n + h) as usize];
                }
                for a in 0..na {
                    let mut x = uni;
                    if s > 0.0f32 {
                        x = ssum[(o + a * n + h) as usize] / s;
                    }
                    strat[(o + a * n + h) as usize] = x;
                }
            } else {
                let mut d = 0.0f32;
                for a in 0..na {
                    d += max(reg[(o + a * n + h) as usize], 0.0f32);
                }
                for a in 0..na {
                    let x = max(reg[(o + a * n + h) as usize], 0.0f32);
                    let mut s = uni;
                    if d > 0.0f32 {
                        s = x / d;
                    }
                    strat[(o + a * n + h) as usize] = s;
                }
            }
        }
    }
}

/// Suit twins' strategies made equal (`tree::Twins`): the decision at `list[lo + y]` copies each hand's entries from the
/// hand `perm[tpay[lo + y] + h]` names (itself: nothing to do; a hand copied from is never written).
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn tie(
    list: &[u32],
    tpay: &[u32],
    player: &[u32],
    nch: &[u32],
    soff: &[u32],
    perm: &[u32],
    strat: &mut [f32],
    lo: u32,
    count: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    hcubes: u32,
) {
    let cl = cube_lin();
    let y = cl / hcubes;
    let h = (cl % hcubes) * CUBE_DIM_X + UNIT_POS_X;
    if y < count {
        let v = list[(lo + y) as usize] as usize;
        let n = np(player[v], n0, n1, n2);
        if h < n {
            let from = perm[(tpay[(lo + y) as usize] + h) as usize];
            if from != h {
                let o = soff[v];
                for a in 0..nch[v] {
                    strat[(o + a * n + h) as usize] = strat[(o + a * n + from) as usize];
                }
            }
        }
    }
}

/// The nodelocks (`gpu_multiway_plan::locks`): the decision at `list[lo + y]` has an entry at `locks[tpay[lo + y]]`, a flag per hand
/// (0: it learns), then its rows; a locked hand's strategy is its row.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn hold(
    list: &[u32],
    tpay: &[u32],
    player: &[u32],
    nch: &[u32],
    soff: &[u32],
    locks: &[f32],
    strat: &mut [f32],
    lo: u32,
    count: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    hcubes: u32,
) {
    let cl = cube_lin();
    let y = cl / hcubes;
    let h = (cl % hcubes) * CUBE_DIM_X + UNIT_POS_X;
    if y < count {
        let v = list[(lo + y) as usize] as usize;
        let n = np(player[v], n0, n1, n2);
        if h < n {
            let at = tpay[(lo + y) as usize];
            if locks[(at + h) as usize] != 0.0f32 {
                let o = soff[v];
                for a in 0..nch[v] {
                    strat[(o + a * n + h) as usize] = locks[(at + n + a * n + h) as usize];
                }
            }
        }
    }
}

/// One locked number mixed with its place (`locks::word`).
#[cube]
fn lock_word(v: f32, at: u32) -> u32 {
    let mut x = u32::reinterpret(v) + at * 0x9E37_79B9u32;
    x = x ^ (x >> 16u32);
    x = x * 0x7feb_352du32;
    x = x ^ (x >> 15u32);
    x = x * 0x846c_a68bu32;
    x ^ (x >> 16u32)
}

/// After `up` in mode 2: a locked hand's best response is its locked row. The traverser's locked decisions of one depth; their
/// children's values are still there (depths two apart share memory). A dead node keeps the 0 `up` wrote. Each locked hand's row
/// goes into `proof[0]` as well (`locks::expected`).
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn hold_best(
    list: &[u32],
    tpay: &[u32],
    fc: &[u32],
    nch: &[u32],
    vs: &[u32],
    locks: &[f32],
    val: &mut [f32],
    nz: &[u32],
    nzi: &[u32],
    proof: &mut [Atomic<u32>],
    lo: u32,
    count: u32,
    trav: u32,
    n: u32,
    hcubes: u32,
) {
    let cl = cube_lin();
    let y = cl / hcubes;
    let h = (cl % hcubes) * CUBE_DIM_X + UNIT_POS_X;
    if y < count && h < n {
        let v = list[(lo + y) as usize];
        let at = tpay[(lo + y) as usize];
        if locks[(at + h) as usize] != 0.0f32 {
            let f0 = fc[v as usize];
            let mut acc = 0.0f32;
            let mut sum = 0u32;
            for a in 0..nch[v as usize] {
                let e = at + n + a * n + h;
                acc += locks[e as usize] * val[(vs[(f0 + a) as usize] + h) as usize];
                sum += lock_word(locks[e as usize], e);
            }
            if alive(nz, nzi, v, trav) {
                val[(vs[v as usize] + h) as usize] = acc;
            }
            proof[0].fetch_add(sum);
        }
    }
}

/// The proof that the strategy rows hold the nodelocks: one unit per decision adds what its locked hands' rows hold, mixed with
/// their place (`locks::word`), to `proof[0]`.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn held(
    list: &[u32],
    tpay: &[u32],
    player: &[u32],
    nch: &[u32],
    soff: &[u32],
    locks: &[f32],
    strat: &[f32],
    proof: &mut [Atomic<u32>],
    lo: u32,
    count: u32,
    n0: u32,
    n1: u32,
    n2: u32,
) {
    let y = cube_lin() * CUBE_DIM_X + UNIT_POS_X;
    if y < count {
        let v = list[(lo + y) as usize] as usize;
        let n = np(player[v], n0, n1, n2);
        let na = nch[v];
        let o = soff[v];
        let at = tpay[(lo + y) as usize];
        let mut sum = 0u32;
        for h in 0..n {
            if locks[(at + h) as usize] != 0.0f32 {
                for a in 0..na {
                    sum += lock_word(strat[(o + a * n + h) as usize], at + n + a * n + h);
                }
            }
        }
        proof[0].fetch_add(sum);
    }
}

/// One row down: `dst[h] = src[h] * w(h)` for this cube's units, with the "any nonzero" flag into `nz[at]`.
/// `mode` 0: w = `strat[so + h]`; 1: w = 0 where the hand holds `card`, else 1.
#[cube]
#[allow(clippy::too_many_arguments)]
fn row_down(
    reach: &mut [f32],
    strat: &[f32],
    nz: &mut [u32],
    hcombo: &[u32],
    cc: &[u32],
    flag: &mut Shared<[Atomic<u32>]>,
    src: u32,
    dst: u32,
    so: u32,
    n: u32,
    ho: u32,
    card: u32,
    mode: u32,
    at: u32,
) {
    let t = UNIT_POS_X;
    let tn = CUBE_DIM_X;
    if t == 0 {
        flag[0].store(0u32);
    }
    sync_cube();
    let mut any = 0u32;
    let mut h = t;
    while h < n {
        let mut x = 0.0f32;
        if mode == 0 {
            x = reach[(src + h) as usize] * strat[(so + h) as usize];
        } else if !holds(hcombo, cc, ho, h, card) {
            x = reach[(src + h) as usize];
        }
        reach[(dst + h) as usize] = x;
        if x != 0.0f32 {
            any = 1u32;
        }
        h += tn;
    }
    if any != 0 {
        flag[0].fetch_or(1u32);
    }
    sync_cube();
    if t == 0 {
        nz[at as usize] = flag[0].load();
    }
    sync_cube();
}

/// Reach rows down one depth: one cube per node of `list[lo .. lo + count)`. Below a decision of player q the child's
/// row of q is the parent's times the action's strategy; below a chance card every player's row is the parent's with
/// the card's hands zeroed. `only` (< 3): only that player's rows are recomputed.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn down(
    list: &[u32],
    kind: &[u32],
    par: &[u32],
    edge: &[u32],
    player: &[u32],
    soff: &[u32],
    rr: &[u32],
    nz: &mut [u32],
    strat: &[f32],
    reach: &mut [f32],
    hcombo: &[u32],
    cc: &[u32],
    lo: u32,
    count: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    only: u32,
) {
    let mut flag = Shared::<[Atomic<u32>]>::new_slice(1usize);
    // Cubes past `count` (the grid's rounding) do nothing; the test is uniform over the cube.
    let me = min(cube_lin(), count - 1);
    let live = cube_lin() < count;
    let v = list[(lo + me) as usize];
    let u = par[v as usize];
    if !live {
    } else if kind[u as usize] == ACTION {
        let q = player[u as usize];
        // Uniform over the cube: every unit skips or every unit runs (and reaches the barriers).
        if only >= 3 || q == only {
            let n = np(q, n0, n1, n2);
            let so = soff[u as usize] + edge[v as usize] * n;
            row_down(reach, strat, nz, hcombo, cc, &mut flag, rr[(u * 3 + q) as usize], rr[(v * 3 + q) as usize], so, n, 0u32, 0u32, 0u32, v * 3 + q);
        }
    } else {
        let card = edge[v as usize];
        for q in 0..3u32 {
            if only >= 3 || q == only {
                let n = np(q, n0, n1, n2);
                let ho = hoff(q, n0, n1);
                row_down(reach, strat, nz, hcombo, cc, &mut flag, rr[(u * 3 + q) as usize], rr[(v * 3 + q) as usize], 0u32, n, ho, card, 1u32, v * 3 + q);
            }
        }
    }
}

/// Tests: `dst[at + i] = src[i]` for `i < n` (one reach row or flag into a larger buffer).
#[cube(launch)]
pub fn put_f32(src: &[f32], dst: &mut [f32], at: u32, n: u32) {
    let i = ABSOLUTE_POS_X;
    if i < n {
        dst[(at + i) as usize] = src[i as usize];
    }
}

/// `dst[i] = src[at + i]` for `i < n`: one value row out of `val`, so that a read copies the row, not the buffer.
#[cube(launch)]
pub fn get_f32(src: &[f32], dst: &mut [f32], at: u32, n: u32) {
    let i = ABSOLUTE_POS_X;
    if i < n {
        dst[i as usize] = src[(at + i) as usize];
    }
}

#[cube(launch)]
pub fn put_u32(src: &[u32], dst: &mut [u32], at: u32, n: u32) {
    let i = ABSOLUTE_POS_X;
    if i < n {
        dst[(at + i) as usize] = src[i as usize];
    }
}

/// Whether node `v` is live for the traverser: every opponent's row at it has a nonzero entry (flags at the row's
/// owner, found through `nzi`).
#[cube]
fn alive(nz: &[u32], nzi: &[u32], v: u32, trav: u32) -> bool {
    let mut ok = true;
    for q in 0..3u32 {
        if q != trav && nz[nzi[(v * 3 + q) as usize] as usize] == 0 {
            ok = false;
        }
    }
    ok
}

// The terminal kernel's values are `gpu_df_cube::Df`: with `df` (comptime) double-floats (the shared helpers), without
// it plain f32 in `hi` (`lo` 0). These wrappers pick one at compile time (the Metal kernel's `DF` define).

#[cube]
fn rv(x: f32) -> Df {
    df_from(x)
}

#[cube]
fn fv(a: Df, #[comptime] df: bool) -> f32 {
    if comptime!(df) {
        df_value(a)
    } else {
        a.hi
    }
}

#[cube]
fn radd(a: Df, b: Df, #[comptime] df: bool) -> Df {
    if comptime!(df) {
        df_add(a, b)
    } else {
        Df { hi: a.hi + b.hi, lo: 0.0f32 }
    }
}

#[cube]
fn rsub(a: Df, b: Df, #[comptime] df: bool) -> Df {
    radd(a, Df { hi: -b.hi, lo: -b.lo }, df)
}

#[cube]
fn rmul(a: Df, b: Df, #[comptime] df: bool) -> Df {
    if comptime!(df) {
        df_mul(a, b)
    } else {
        Df { hi: a.hi * b.hi, lo: 0.0f32 }
    }
}

#[cube]
fn rmulf(a: Df, b: f32, #[comptime] df: bool) -> Df {
    if comptime!(df) {
        df_mulf(a, b)
    } else {
        Df { hi: a.hi * b, lo: 0.0f32 }
    }
}

/// Value `at` (W floats each) of a device table.
#[cube]
fn ld(t: &mut [f32], at: u32, #[comptime] df: bool) -> Df {
    if comptime!(df) {
        Df { hi: t[(at * 2) as usize], lo: t[(at * 2 + 1) as usize] }
    } else {
        Df { hi: t[at as usize], lo: 0.0f32 }
    }
}

#[cube]
fn st(t: &mut [f32], at: u32, a: Df, #[comptime] df: bool) {
    if comptime!(df) {
        t[(at * 2) as usize] = a.hi;
        t[(at * 2 + 1) as usize] = a.lo;
    } else {
        t[at as usize] = a.hi;
    }
}

#[cube]
fn lds(t: &Shared<[f32]>, at: u32, #[comptime] df: bool) -> Df {
    if comptime!(df) {
        Df { hi: t[(at * 2) as usize], lo: t[(at * 2 + 1) as usize] }
    } else {
        Df { hi: t[at as usize], lo: 0.0f32 }
    }
}

#[cube]
fn sts(t: &mut Shared<[f32]>, at: u32, a: Df, #[comptime] df: bool) {
    if comptime!(df) {
        t[(at * 2) as usize] = a.hi;
        t[(at * 2 + 1) as usize] = a.lo;
    } else {
        t[at as usize] = a.hi;
    }
}

/// Element `i` of a pair of local arrays (high and low parts).
#[cube]
fn get(h: &Array<f32>, l: &Array<f32>, i: usize) -> Df {
    Df { hi: h[i], lo: l[i] }
}

#[cube]
fn set(h: &mut Array<f32>, l: &mut Array<f32>, i: usize, a: Df) {
    h[i] = a.hi;
    l[i] = a.lo;
}

/// `k = x` field by field (CubeCL assigns structs only through their fields).
#[cube]
fn put(k: &mut Df, x: Df) {
    k.hi = x.hi;
    k.lo = x.lo;
}

/// A running sum: double-float with `df`, else Neumaier's compensated f32 sum (`hi` the sum, `lo` the compensation).
#[cube]
fn acc_add(k: &mut Df, x: Df, #[comptime] df: bool) {
    if comptime!(df) {
        let s = radd(Df { hi: k.hi, lo: k.lo }, x, df);
        put(k, s);
    } else {
        let t = k.hi + x.hi;
        if f32::abs(k.hi) >= f32::abs(x.hi) {
            k.lo += (k.hi - t) + x.hi;
        } else {
            k.lo += (x.hi - t) + k.hi;
        }
        k.hi = t;
    }
}

#[cube]
fn acc_sum(k: Df, #[comptime] df: bool) -> Df {
    if comptime!(df) {
        k
    } else {
        rv(k.hi + k.lo)
    }
}

/// An opponent's reach as the terminals read it: hand `b` of the row at `row`, with bunching (`marg`) times the hand's
/// weight on the terminal's board (at `w + b` of `utab`, which holds `Plan3::mq` after the payoffs).
#[cube]
fn rd(reach: &[f32], utab: &[f32], row: u32, w: u32, b: u32, #[comptime] marg: bool) -> f32 {
    let mut x = reach[(row + b) as usize];
    if comptime!(marg) {
        x *= utab[(w + b) as usize];
    }
    x
}

/// The weight of entry `b` (hand index of the walking player) in phase A: its reach, or for kind 2 (jk) the product
/// of j's and k's reach of the same combo.
#[cube]
#[allow(clippy::too_many_arguments)]
fn wt(reach: &[f32], utab: &[f32], hcombo: &[u32], cidx: &[u32], rw: u32, ww: u32, rk: u32, wk: u32, ho: u32, cidk: u32, b: u32, kd: u32, #[comptime] marg: bool) -> f32 {
    let mut w = rd(reach, utab, rw, ww, b, marg);
    if kd == 2 {
        let kb = cidx[(cidk + hcombo[(ho + b) as usize]) as usize];
        if kb == NO16 {
            w = 0.0f32;
        } else {
            w *= rd(reach, utab, rk, wk, kb, marg);
        }
    }
    w
}

/// Card y's hands of kind `kd` (0 j, 1 k, 2 j x k) by class against one strength: below, at, above, from the prefix
/// sums of phase A, into `(oh, ol)[base ..]`. `r` is the rank table's entry for (strength, y): the table positions of
/// the first hand at the strength and of the first above it (`rank_table`; the Metal kernel searches the segment
/// instead: on NVIDIA the one load beats the dependent loads of a search).
#[cube]
#[allow(clippy::too_many_arguments)]
fn classes(
    tab: &mut [f32],
    pre: u32,
    r: u32,
    tot: Df,
    oh: &mut Array<f32>,
    ol: &mut Array<f32>,
    base: usize,
    #[comptime] df: bool,
) {
    let b = ld(tab, pre + (r & 0xFFFF), df);
    let a = ld(tab, pre + (r >> 16), df);
    set(oh, ol, base, Df { hi: b.hi, lo: b.lo });
    set(oh, ol, base + 1, rsub(Df { hi: a.hi, lo: a.lo }, b, df));
    set(oh, ol, base + 2, rsub(tot, a, df));
}

/// Phase A's cuts of the all-cards walk, and its lanes: 52 cards x 3 kinds, then 3 kinds x CHUNKS.
const CHUNKS: u32 = 32;
const LANES: u32 = 156 + 3 * CHUNKS;

/// Terminal values with three hands live (it takes any; `term2` is the faster one below three): one cube per terminal of `tlist[lo .. lo + count)` (one depth), traverser `trav`. Table slot = the
/// cube's index; a slot's table holds per kind (j, k, jk) `tabg` exclusive prefix sums over the context's card
/// segments, each segment followed by its total (W = 2 floats each with `df`, else 1); the 159 card totals are also in
/// shared memory. `ctxs` holds 4 words per (context, player): goff, the player's base in `rank`, hgoff, segoff; `gstr`
/// holds each strength group's strength and, in the high half, its row in the context's `rank` tables.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn term(
    tlist: &[u32],
    tpay: &[u32],
    tctx: &[u32],
    rr: &[u32],
    nz: &[u32],
    nzi: &[u32],
    reach: &[f32],
    val: &mut [f32],
    vs: &[u32],
    utab: &[f32],
    ctxs: &[u32],
    gstr: &[u32],
    hg: &[u32],
    seg: &[u32],
    sego: &[u32],
    cstr: &[u32],
    hcombo: &[u32],
    cidx: &[u32],
    cc: &[u32],
    rank: &[u32],
    tab: &mut [f32],
    lo: u32,
    trav: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    tabg: u32,
    snap: f32,
    mq0: u32,
    #[comptime] df: bool,
    #[comptime] marg: bool,
) {
    let mut ab = Shared::<[f32]>::new_slice(comptime!(if df { 320usize } else { 160usize }));
    let t = UNIT_POS_X;
    let tn = CUBE_DIM_X;
    let tg = cube_lin();
    let ti = lo + tg;
    let v = tlist[ti as usize];
    let ni = np(trav, n0, n1, n2);
    let out = vs[v as usize];
    // Uniform over the cube.
    if !alive(nz, nzi, v, trav) {
        let mut h = t;
        while h < ni {
            val[(out + h) as usize] = 0.0f32;
            h += tn;
        }
    } else {
        let mut j = 0u32;
        if trav == 0 {
            j = 1u32;
        }
        let mut k = 2u32;
        if trav == 2 {
            k = 1u32;
        }
        // The river context, and with bunching the board's block (`Plan3::tbd`) in the high half.
        let cxw = tctx[ti as usize];
        let cx = cxw & 0xFFFF;
        let ci = (cx * 3 + trav) * 4;
        let cj = (cx * 3 + j) * 4;
        let ck = (cx * 3 + k) * 4;
        let ci_goff = ctxs[ci as usize];
        let ci_hgoff = ctxs[(ci + 2) as usize];
        let rj = rr[(v * 3 + j) as usize];
        let rk = rr[(v * 3 + k) as usize];
        let hoj = hoff(j, n0, n1);
        let hok = hoff(k, n0, n1);
        let hoi = hoff(trav, n0, n1);
        let nall = n0 + n1 + n2;
        let mw = mq0 + (cxw >> 16) * (nall + 1);
        let wj = mw + hoj;
        let wk = mw + hok;
        let cidk = k * 1326;
        let cidj = j * 1326;
        let str0 = cx * 1326;
        let segj = ctxs[(cj + 3) as usize];
        let segk = ctxs[(ck + 3) as usize];
        let rkj = ctxs[(cj + 1) as usize];
        let rkk = ctxs[(ck + 1) as usize];
        // Value index (not float index) of this slot's table: 3 kinds of `tabg` entries.
        let tb = tg * (tabg * 3);
        // Phase A: a unit walks one card's hands of one kind (0 j, 1 k, 2 jk) in strength order, writing before each the
        // mass of the hands before it (exclusive prefix sums; kind kd's entries at kd * tabg + the position in the
        // context's segments + y, as each segment ends with one more entry), then the card's total. Card 52 (every hand,
        // ~25 times a card's) is cut in CHUNKS, or the whole cube would wait for one unit's walk.
        let mut cs = Shared::<[f32]>::new_slice(comptime!(if df { 192usize } else { 96usize }));
        let mut lane = t;
        while lane < LANES {
            let mut y = lane % 52;
            let mut kd = lane / 52;
            let mut c = 0u32;
            if lane >= 156 {
                y = 52u32;
                kd = (lane - 156) / CHUNKS;
                c = (lane - 156) % CHUNKS;
            }
            let mut segoff = segj;
            let mut rw = rj;
            let mut ww = wj;
            let mut ho = hoj;
            if kd == 1 {
                segoff = segk;
                rw = rk;
                ww = wk;
                ho = hok;
            }
            let first = sego[segoff as usize];
            let s0 = sego[(segoff + y) as usize];
            let s1 = sego[(segoff + y + 1) as usize];
            let mut q0 = s0;
            let mut q1 = s1;
            if y == 52 {
                q0 = s0 + (s1 - s0) * c / CHUNKS;
                q1 = s0 + (s1 - s0) * (c + 1) / CHUNKS;
            }
            let pre = tb + kd * tabg + y;
            let mut run = rv(0.0f32);
            for q in q0..q1 {
                st(tab, pre + (q - first), acc_sum(Df { hi: run.hi, lo: run.lo }, df), df);
                let b = seg[q as usize] & 0xFFFF;
                acc_add(&mut run, rv(wt(reach, utab, hcombo, cidx, rw, ww, rk, wk, ho, cidk, b, kd, marg)), df);
            }
            let all = acc_sum(Df { hi: run.hi, lo: run.lo }, df);
            if y == 52 {
                sts(&mut cs, kd * CHUNKS + c, Df { hi: all.hi, lo: all.lo }, df);
            } else {
                st(tab, pre + (s1 - first), Df { hi: all.hi, lo: all.lo }, df);
                sts(&mut ab, y * 3 + kd, all, df);
            }
            lane += tn;
        }
        sync_cube();
        // Each chunk of card 52 adds the mass of the chunks before it; the last writes the total.
        let mut lane = t;
        while lane < LANES {
            if lane >= 156 {
                let kd = (lane - 156) / CHUNKS;
                let c = (lane - 156) % CHUNKS;
                let mut segoff = segj;
                if kd == 1 {
                    segoff = segk;
                }
                let first = sego[segoff as usize];
                let s0 = sego[(segoff + 52) as usize];
                let s1 = sego[(segoff + 53) as usize];
                let pre = tb + kd * tabg + 52;
                let mut run = rv(0.0f32);
                for i in 0..c {
                    acc_add(&mut run, lds(&cs, kd * CHUNKS + i, df), df);
                }
                let before = acc_sum(Df { hi: run.hi, lo: run.lo }, df);
                for q in (s0 + (s1 - s0) * c / CHUNKS)..(s0 + (s1 - s0) * (c + 1) / CHUNKS) {
                    let at = pre + (q - first);
                    let x = ld(tab, at, df);
                    st(tab, at, radd(x, Df { hi: before.hi, lo: before.lo }, df), df);
                }
                if c == CHUNKS - 1 {
                    let all = radd(Df { hi: before.hi, lo: before.lo }, lds(&cs, kd * CHUNKS + c, df), df);
                    st(tab, pre + (s1 - first), Df { hi: all.hi, lo: all.lo }, df);
                    sts(&mut ab, 156 + kd, all, df);
                }
            }
            lane += tn;
        }
        sync_storage();
        let u0 = (tpay[ti as usize] * 3 + trav) * 10;
        let umax = utab[(u0 + 9) as usize];
        let aj = fv(lds(&ab, 156u32, df), df);
        let ak = fv(lds(&ab, 157u32, df), df);
        let tol = snap * umax * aj * ak;
        let mut uh = Array::<f32>::new(9usize);
        #[unroll]
        for i in 0..9usize {
            uh[i] = utab[u0 as usize + i];
        }
        // Phase C: each of the traverser's hands.
        let mut h = t;
        while h < ni {
            let ch = hcombo[(hoi + h) as usize];
            let hc = cc[ch as usize];
            let h1 = hc & 0xFF;
            let h2 = hc >> 8;
            let g = hg[(ci_hgoff + h) as usize];
            let sr = gstr[(ci_goff + g) as usize];
            let s = sr & 0xFFFF;
            let rj0 = rkj + (sr >> 16) * 53;
            let rk0 = rkk + (sr >> 16) * 53;
            let jh = cidx[(cidj + ch) as usize];
            let kh = cidx[(cidk + ch) as usize];
            let mut rjh = 0.0f32;
            if jh != NO16 {
                rjh = rd(reach, utab, rj, wj, jh, marg);
            }
            let mut rkh = 0.0f32;
            if kh != NO16 {
                rkh = rd(reach, utab, rk, wk, kh, marg);
            }
            // Class masses at cards 52 (all), h1, h2 (i * 3 + class) of j, k and jk.
            let mut cjh = Array::<f32>::new(9usize);
            let mut cjl = Array::<f32>::new(9usize);
            let mut ckh = Array::<f32>::new(9usize);
            let mut ckl = Array::<f32>::new(9usize);
            let mut ceh = Array::<f32>::new(9usize);
            let mut cel = Array::<f32>::new(9usize);
            #[unroll]
            for i in 0..3usize {
                let mut y = 52u32;
                if comptime!(i == 1) {
                    y = h1;
                } else if comptime!(i == 2) {
                    y = h2;
                }
                let pj = rank[(rj0 + y) as usize];
                let pk = rank[(rk0 + y) as usize];
                classes(tab, tb, pj, lds(&ab, y * 3, df), &mut cjh, &mut cjl, i * 3, df);
                classes(tab, tb + tabg, pk, lds(&ab, y * 3 + 1, df), &mut ckh, &mut ckl, i * 3, df);
                classes(tab, tb + tabg * 2, pj, lds(&ab, y * 3 + 2, df), &mut ceh, &mut cel, i * 3, df);
            }
            let mut mjh = Array::<f32>::new(3usize);
            let mut mjl = Array::<f32>::new(3usize);
            let mut mkh = Array::<f32>::new(3usize);
            let mut mkl = Array::<f32>::new(3usize);
            let mut meh = Array::<f32>::new(3usize);
            let mut mel = Array::<f32>::new(3usize);
            #[unroll]
            for x in 0..3usize {
                set(&mut mjh, &mut mjl, x, rsub(rsub(get(&cjh, &cjl, x), get(&cjh, &cjl, 3 + x), df), get(&cjh, &cjl, 6 + x), df));
                set(&mut mkh, &mut mkl, x, rsub(rsub(get(&ckh, &ckl, x), get(&ckh, &ckl, 3 + x), df), get(&ckh, &ckl, 6 + x), df));
                set(&mut meh, &mut mel, x, rsub(rsub(get(&ceh, &cel, x), get(&ceh, &cel, 3 + x), df), get(&ceh, &cel, 6 + x), df));
            }
            let nv = radd(get(&mjh, &mjl, 1usize), rv(rjh), df);
            set(&mut mjh, &mut mjl, 1usize, nv);
            let nv = radd(get(&mkh, &mkl, 1usize), rv(rkh), df);
            set(&mut mkh, &mut mkl, 1usize, nv);
            let nv = radd(get(&meh, &mel, 1usize), rmul(rv(rjh), rv(rkh), df), df);
            set(&mut meh, &mut mel, 1usize, nv);
            let mut t1 = rv(0.0f32);
            #[unroll]
            for x in 0..3usize {
                let z = radd(
                    radd(rmulf(get(&mkh, &mkl, 0usize), uh[x * 3], df), rmulf(get(&mkh, &mkl, 1usize), uh[x * 3 + 1], df), df),
                    rmulf(get(&mkh, &mkl, 2usize), uh[x * 3 + 2], df),
                    df,
                );
                let nt = radd(Df { hi: t1.hi, lo: t1.lo }, rmul(get(&mjh, &mjl, x), z, df), df);
                put(&mut t1, nt);
            }
            let t3 = radd(
                radd(rmulf(get(&meh, &mel, 0usize), uh[0], df), rmulf(get(&meh, &mel, 1usize), uh[4], df), df),
                rmulf(get(&meh, &mel, 2usize), uh[8], df),
                df,
            );
            let mut t2 = rv(0.0f32);
            let mut djh = Array::<f32>::new(3usize);
            let mut djl = Array::<f32>::new(3usize);
            let mut dkh = Array::<f32>::new(3usize);
            let mut dkl = Array::<f32>::new(3usize);
            for y in 0..52u32 {
                let aty = lds(&ab, y * 3, df);
                let aky = lds(&ab, y * 3 + 1, df);
                // No hand of one opponent holds y (a board card, or blocked): its D row is 0, so is the term.
                if y != h1 && y != h2 && aty.hi != 0.0f32 && aky.hi != 0.0f32 {
                    classes(tab, tb, rank[(rj0 + y) as usize], aty, &mut djh, &mut djl, 0usize, df);
                    classes(tab, tb + tabg, rank[(rk0 + y) as usize], aky, &mut dkh, &mut dkl, 0usize, df);
                    // The combos {y, h1}, {y, h2} are not opponent hands avoiding h: take them out of their class.
                    #[unroll]
                    for e in 0..2u32 {
                        let mut hx = h1;
                        if comptime!(e == 1) {
                            hx = h2;
                        }
                        let mut hi = y;
                        let mut lo2 = hx;
                        if y < hx {
                            hi = hx;
                            lo2 = y;
                        }
                        let cq = hi * (hi - 1) / 2 + lo2;
                        let sq = cstr[(str0 + cq) as usize];
                        let mut cl = 2usize;
                        if sq < s {
                            cl = 0usize;
                        } else if sq == s {
                            cl = 1usize;
                        }
                        let jq = cidx[(cidj + cq) as usize];
                        let kq = cidx[(cidk + cq) as usize];
                        if jq != NO16 {
                            let nv = rsub(get(&djh, &djl, cl), rv(rd(reach, utab, rj, wj, jq, marg)), df);
                            set(&mut djh, &mut djl, cl, nv);
                        }
                        if kq != NO16 {
                            let nv = rsub(get(&dkh, &dkl, cl), rv(rd(reach, utab, rk, wk, kq, marg)), df);
                            set(&mut dkh, &mut dkl, cl, nv);
                        }
                    }
                    let mut w = rv(0.0f32);
                    #[unroll]
                    for x in 0..3usize {
                        let z = radd(
                            radd(rmulf(get(&dkh, &dkl, 0usize), uh[x * 3], df), rmulf(get(&dkh, &dkl, 1usize), uh[x * 3 + 1], df), df),
                            rmulf(get(&dkh, &dkl, 2usize), uh[x * 3 + 2], df),
                            df,
                        );
                        let nw = radd(Df { hi: w.hi, lo: w.lo }, rmul(get(&djh, &djl, x), z, df), df);
                        put(&mut w, nw);
                    }
                    acc_add(&mut t2, w, df);
                }
            }
            let val0 = fv(radd(rsub(t1, acc_sum(Df { hi: t2.hi, lo: t2.lo }, df), df), t3, df), df);
            let mut o = val0;
            if f32::abs(val0) <= tol {
                o = 0.0f32;
            }
            if comptime!(marg) {
                o = o * utab[(mw + hoi + h) as usize] * utab[(mw + nall) as usize];
            }
            val[(out + h) as usize] = o;
            h += tn;
        }
    }
}

/// `classes` weighted by the payoff per class: with b the mass below and a the mass up to the strength,
/// `b (u0 - u1) + a (u1 - u2) + tot u2` (`d01`, `d12`: the payoff differences, exact in double-float).
#[cube]
#[allow(clippy::too_many_arguments)]
fn weighted(tab: &mut [f32], pre: u32, r: u32, tot: Df, d01: Df, d12: Df, u2: f32, #[comptime] df: bool) -> Df {
    let b = rmul(ld(tab, pre + (r & 0xFFFF), df), d01, df);
    let a = rmul(ld(tab, pre + (r >> 16), df), d12, df);
    radd(radd(b, a, df), rmulf(tot, u2, df), df)
}

/// Terminals with at most two hands live (`term` takes three; same tables, slots and arguments). The payoff depends on
/// the class of at most one opponent, called j here; the other, k, only takes cards. k's mass avoiding the traverser's
/// hand h and j's hand b is, over their four cards,
///
///   K(h, b) = A[b] + B[h] + the sum of rk over the four combos of one card of h and one of b
///   A[b] = T - C[b1] - C[b2] + rk[b],  B[h] = -C[h1] - C[h2] + rk[h]   (C[y]: k's mass holding y, T: all of it)
///
/// so v(h) = sum_x u[x] (PA[x] + B P[x]) + sum_{y not in h} (rk[y h1] + rk[y h2]) sum_x u[x] Jy[x], with P and PA the
/// masses of rj and rj A over j's class-x hands avoiding h, and Jy those of rj also holding y. The Metal kernel walks
/// k's hands holding h1 or h2 instead (two per y), so it takes the smaller range as k; here nothing depends on k's size.
#[cube(launch)]
// `manual_swap`: the kernel DSL has no `std::mem::swap`.
#[allow(clippy::too_many_arguments, clippy::manual_swap)]
pub fn term2(
    tlist: &[u32],
    tpay: &[u32],
    tctx: &[u32],
    rr: &[u32],
    nz: &[u32],
    nzi: &[u32],
    reach: &[f32],
    val: &mut [f32],
    vs: &[u32],
    utab: &[f32],
    ctxs: &[u32],
    gstr: &[u32],
    hg: &[u32],
    seg: &[u32],
    sego: &[u32],
    cstr: &[u32],
    hcombo: &[u32],
    cidx: &[u32],
    cc: &[u32],
    rank: &[u32],
    tab: &mut [f32],
    lo: u32,
    trav: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    tabg: u32,
    snap: f32,
    mq0: u32,
    #[comptime] df: bool,
    #[comptime] marg: bool,
) {
    // Card y's masses: `y * 3` of rj, `+ 1` of rk, `+ 2` of rj A.
    let mut ab = Shared::<[f32]>::new_slice(comptime!(if df { 320usize } else { 160usize }));
    let t = UNIT_POS_X;
    let tn = CUBE_DIM_X;
    let tg = cube_lin();
    let ti = lo + tg;
    let v = tlist[ti as usize];
    let ni = np(trav, n0, n1, n2);
    let out = vs[v as usize];
    // Uniform over the cube.
    if !alive(nz, nzi, v, trav) {
        let mut h = t;
        while h < ni {
            val[(out + h) as usize] = 0.0f32;
            h += tn;
        }
    } else {
        let mut j = 0u32;
        if trav == 0 {
            j = 1u32;
        }
        let mut k = 2u32;
        if trav == 2 {
            k = 1u32;
        }
        // Whose class matters (exact comparisons of the host's table): the first opponent's (`by_j`), else the
        // second's, who is then j; `flat`: neither's (the traverser, or both opponents, folded).
        let u = (tpay[ti as usize] * 3 + trav) as usize * 10;
        let by_j = utab[u] != utab[u + 3] || utab[u] != utab[u + 6];
        let by_k = utab[u] != utab[u + 1] || utab[u] != utab[u + 2];
        let flat = !by_j && !by_k;
        let mut step = 3usize;
        if by_k {
            step = 1usize;
            let w = j;
            j = k;
            k = w;
        }
        let u0 = utab[u];
        let u1 = utab[u + step];
        let u2 = utab[u + 2 * step];
        let d01 = radd(rv(u0), rv(-u1), df);
        let d12 = radd(rv(u1), rv(-u2), df);
        // The river context, and with bunching the board's block (`Plan3::tbd`) in the high half.
        let cxw = tctx[ti as usize];
        let cx = cxw & 0xFFFF;
        let ci = (cx * 3 + trav) * 4;
        let cj = (cx * 3 + j) * 4;
        let ck = (cx * 3 + k) * 4;
        let ci_goff = ctxs[ci as usize];
        let ci_hgoff = ctxs[(ci + 2) as usize];
        let rj = rr[(v * 3 + j) as usize];
        let rk = rr[(v * 3 + k) as usize];
        let hoj = hoff(j, n0, n1);
        let hoi = hoff(trav, n0, n1);
        let hok = hoff(k, n0, n1);
        let nall = n0 + n1 + n2;
        let mw = mq0 + (cxw >> 16) * (nall + 1);
        let wj = mw + hoj;
        let wk = mw + hok;
        let cidk = k * 1326;
        let cidj = j * 1326;
        let str0 = cx * 1326;
        let segj = ctxs[(cj + 3) as usize];
        let segk = ctxs[(ck + 3) as usize];
        let rkj = ctxs[(cj + 1) as usize];
        // Value indices of this slot's prefix sums of rj and of rj A (`term`'s kinds 0 and 1).
        let tb = tg * (tabg * 3);
        let tba = tb + tabg;
        // k's mass by card. Its total T is half their sum, as every hand holds two cards.
        let mut y = t;
        while y < 52 {
            let mut run = rv(0.0f32);
            for q in sego[(segk + y) as usize]..sego[(segk + y + 1) as usize] {
                acc_add(&mut run, rv(rd(reach, utab, rk, wk, seg[q as usize] & 0xFFFF, marg)), df);
            }
            sts(&mut ab, y * 3 + 1, acc_sum(run, df), df);
            y += tn;
        }
        sync_cube();
        let mut run = rv(0.0f32);
        for y in 0..52u32 {
            acc_add(&mut run, lds(&ab, y * 3 + 1, df), df);
        }
        let twice = acc_sum(run, df);
        let tk = Df { hi: twice.hi * 0.5f32, lo: twice.lo * 0.5f32 };
        // j's masses, plain and times A, by card: prefix sums as in `term`'s phase A (card 52 in CHUNKS), for `flat`
        // the totals only.
        let mut cs = Shared::<[f32]>::new_slice(comptime!(if df { 128usize } else { 64usize }));
        let first = sego[segj as usize];
        let a0 = sego[(segj + 52) as usize];
        let an = sego[(segj + 53) as usize] - a0;
        let mut lane = t;
        while lane < 52 + CHUNKS {
            let y = u32::min(lane, 52u32);
            let mut q0 = sego[(segj + y) as usize];
            let mut q1 = sego[(segj + y + 1) as usize];
            if lane >= 52 {
                q0 = a0 + an * (lane - 52) / CHUNKS;
                q1 = a0 + an * (lane - 51) / CHUNKS;
            }
            let mut run = rv(0.0f32);
            let mut ra = rv(0.0f32);
            for q in q0..q1 {
                if !flat {
                    st(tab, tb + y + (q - first), acc_sum(Df { hi: run.hi, lo: run.lo }, df), df);
                    st(tab, tba + y + (q - first), acc_sum(Df { hi: ra.hi, lo: ra.lo }, df), df);
                }
                let b = seg[q as usize] & 0xFFFF;
                let w = rd(reach, utab, rj, wj, b, marg);
                if w != 0.0f32 {
                    let cb = hcombo[(hoj + b) as usize];
                    let bc = cc[cb as usize];
                    let kb = cidx[(cidk + cb) as usize];
                    let mut a = rsub(
                        rsub(Df { hi: tk.hi, lo: tk.lo }, lds(&ab, (bc & 0xFF) * 3 + 1, df), df),
                        lds(&ab, (bc >> 8) * 3 + 1, df),
                        df,
                    );
                    if kb != NO16 {
                        let na = radd(Df { hi: a.hi, lo: a.lo }, rv(rd(reach, utab, rk, wk, kb, marg)), df);
                        put(&mut a, na);
                    }
                    acc_add(&mut run, rv(w), df);
                    acc_add(&mut ra, rmulf(a, w, df), df);
                }
            }
            let all = acc_sum(run, df);
            let alla = acc_sum(ra, df);
            if lane >= 52 {
                sts(&mut cs, lane - 52, Df { hi: all.hi, lo: all.lo }, df);
                sts(&mut cs, lane - 52 + CHUNKS, Df { hi: alla.hi, lo: alla.lo }, df);
            } else {
                if !flat {
                    st(tab, tb + y + (q1 - first), Df { hi: all.hi, lo: all.lo }, df);
                    st(tab, tba + y + (q1 - first), Df { hi: alla.hi, lo: alla.lo }, df);
                }
                sts(&mut ab, y * 3, all, df);
                sts(&mut ab, y * 3 + 2, alla, df);
            }
            lane += tn;
        }
        sync_cube();
        // Each chunk of card 52 adds the mass of the chunks before it; the last writes the totals. The unit that walked
        // a chunk (lane 52 + c) also finishes it: its `tab` entries are device memory, which `sync_cube` orders only on
        // some runtimes (CUDA; not CubeCL-Metal or wgpu), so no other unit may read them yet.
        let mut lane = t;
        while lane < 52 + CHUNKS {
            if lane >= 52 {
                let c = lane - 52;
                let mut run = rv(0.0f32);
                let mut ra = rv(0.0f32);
                for i in 0..c {
                    acc_add(&mut run, lds(&cs, i, df), df);
                    acc_add(&mut ra, lds(&cs, i + CHUNKS, df), df);
                }
                let before = acc_sum(run, df);
                let beforea = acc_sum(ra, df);
                if !flat {
                    for q in (a0 + an * c / CHUNKS)..(a0 + an * (c + 1) / CHUNKS) {
                        let at = 52 + (q - first);
                        let x = ld(tab, tb + at, df);
                        st(tab, tb + at, radd(x, Df { hi: before.hi, lo: before.lo }, df), df);
                        let x = ld(tab, tba + at, df);
                        st(tab, tba + at, radd(x, Df { hi: beforea.hi, lo: beforea.lo }, df), df);
                    }
                }
                if c == CHUNKS - 1 {
                    let all = radd(before, lds(&cs, c, df), df);
                    let alla = radd(beforea, lds(&cs, c + CHUNKS, df), df);
                    if !flat {
                        let at = 52 + (a0 + an - first);
                        st(tab, tb + at, Df { hi: all.hi, lo: all.lo }, df);
                        st(tab, tba + at, Df { hi: alla.hi, lo: alla.lo }, df);
                    }
                    sts(&mut ab, 156u32, all, df);
                    sts(&mut ab, 158u32, alla, df);
                }
            }
            lane += tn;
        }
        sync_storage();
        let tol = snap * utab[u + 9] * fv(lds(&ab, 156u32, df), df) * fv(Df { hi: tk.hi, lo: tk.lo }, df);
        let mut h = t;
        while h < ni {
            let ch = hcombo[(hoi + h) as usize];
            let hc = cc[ch as usize];
            let h1 = hc & 0xFF;
            let h2 = hc >> 8;
            let sr = gstr[(ci_goff + hg[(ci_hgoff + h) as usize]) as usize];
            let s = sr & 0xFFFF;
            let rj0 = rkj + (sr >> 16) * 53;
            let jh = cidx[(cidj + ch) as usize];
            let kh = cidx[(cidk + ch) as usize];
            let mut bh = rsub(rv(0.0f32), radd(lds(&ab, h1 * 3 + 1, df), lds(&ab, h2 * 3 + 1, df), df), df);
            if kh != NO16 {
                let nb = radd(Df { hi: bh.hi, lo: bh.lo }, rv(rd(reach, utab, rk, wk, kh, marg)), df);
                put(&mut bh, nb);
            }
            // P and PA weighted by u: every card (52) less the cards h1 and h2, plus h itself (a tie), taken out twice.
            let mut p = rv(0.0f32);
            let mut pa = rv(0.0f32);
            #[unroll]
            for i in 0..3usize {
                let mut y = 52u32;
                if comptime!(i == 1) {
                    y = h1;
                } else if comptime!(i == 2) {
                    y = h2;
                }
                let tot = lds(&ab, y * 3, df);
                let tota = lds(&ab, y * 3 + 2, df);
                let mut x = rv(0.0f32);
                let mut xa = rv(0.0f32);
                if flat {
                    put(&mut x, rmulf(Df { hi: tot.hi, lo: tot.lo }, u0, df));
                    put(&mut xa, rmulf(Df { hi: tota.hi, lo: tota.lo }, u0, df));
                } else {
                    let r = rank[(rj0 + y) as usize];
                    put(&mut x, weighted(tab, tb, r, tot, Df { hi: d01.hi, lo: d01.lo }, Df { hi: d12.hi, lo: d12.lo }, u2, df));
                    put(&mut xa, weighted(tab, tba, r, tota, Df { hi: d01.hi, lo: d01.lo }, Df { hi: d12.hi, lo: d12.lo }, u2, df));
                }
                if comptime!(i == 0) {
                    put(&mut p, x);
                    put(&mut pa, xa);
                } else {
                    let np = rsub(Df { hi: p.hi, lo: p.lo }, x, df);
                    put(&mut p, np);
                    let npa = rsub(Df { hi: pa.hi, lo: pa.lo }, xa, df);
                    put(&mut pa, npa);
                }
            }
            if jh != NO16 {
                let w = rmulf(rv(rd(reach, utab, rj, wj, jh, marg)), u1, df);
                let a = radd(Df { hi: tk.hi, lo: tk.lo }, Df { hi: bh.hi, lo: bh.lo }, df);
                let npa = radd(Df { hi: pa.hi, lo: pa.lo }, rmul(a, Df { hi: w.hi, lo: w.lo }, df), df);
                put(&mut pa, npa);
                let np = radd(Df { hi: p.hi, lo: p.lo }, w, df);
                put(&mut p, np);
            }
            let mut sum = rv(0.0f32);
            for y in 0..52u32 {
                let aky = lds(&ab, y * 3 + 1, df);
                let ajy = lds(&ab, y * 3, df);
                // No hand of one opponent holds y: k's weight or j's row is 0.
                if y != h1 && y != h2 && aky.hi != 0.0f32 && ajy.hi != 0.0f32 {
                    let mut hi = y;
                    let mut lo2 = h1;
                    if y < h1 {
                        hi = h1;
                        lo2 = y;
                    }
                    let c1 = hi * (hi - 1) / 2 + lo2;
                    let mut hi = y;
                    let mut lo2 = h2;
                    if y < h2 {
                        hi = h2;
                        lo2 = y;
                    }
                    let c2 = hi * (hi - 1) / 2 + lo2;
                    let k1 = cidx[(cidk + c1) as usize];
                    let k2 = cidx[(cidk + c2) as usize];
                    let mut w1 = 0.0f32;
                    if k1 != NO16 {
                        w1 = rd(reach, utab, rk, wk, k1, marg);
                    }
                    let mut w2 = 0.0f32;
                    if k2 != NO16 {
                        w2 = rd(reach, utab, rk, wk, k2, marg);
                    }
                    if w1 != 0.0f32 || w2 != 0.0f32 {
                        let mut x = rv(0.0f32);
                        if flat {
                            put(&mut x, rmulf(Df { hi: ajy.hi, lo: ajy.lo }, u0, df));
                        } else {
                            let r = rank[(rj0 + y) as usize];
                            put(&mut x, weighted(tab, tb, r, ajy, Df { hi: d01.hi, lo: d01.lo }, Df { hi: d12.hi, lo: d12.lo }, u2, df));
                        }
                        // j's combos {y, h1} and {y, h2} share a card with h: take them out of their class.
                        #[unroll]
                        for e in 0..2u32 {
                            let mut cq = c1;
                            if comptime!(e == 1) {
                                cq = c2;
                            }
                            let jq = cidx[(cidj + cq) as usize];
                            if jq != NO16 {
                                let sq = cstr[(str0 + cq) as usize];
                                let mut uq = u2;
                                if sq < s {
                                    uq = u0;
                                } else if sq == s {
                                    uq = u1;
                                }
                                let nx = rsub(Df { hi: x.hi, lo: x.lo }, rmulf(rv(rd(reach, utab, rj, wj, jq, marg)), uq, df), df);
                                put(&mut x, nx);
                            }
                        }
                        acc_add(&mut sum, rmul(x, radd(rv(w1), rv(w2), df), df), df);
                    }
                }
            }
            let val0 = fv(radd(radd(pa, rmul(bh, p, df), df), acc_sum(sum, df), df), df);
            let mut o = val0;
            if f32::abs(val0) <= tol {
                o = 0.0f32;
            }
            if comptime!(marg) {
                o = o * utab[(mw + hoi + h) as usize] * utab[(mw + nall) as usize];
            }
            val[(out + h) as usize] = o;
            h += tn;
        }
    }
}

/// Values and updates of the decisions and chance nodes of one depth: x = the traverser's hand, y = node.
/// mode 0: CFR (the traverser's decisions update their regrets and strategy sums), 1: the strategy's value (`strat`
/// holds the average strategy), 2: the best response (max over the traverser's actions).
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn up(
    list: &[u32],
    kind: &[u32],
    player: &[u32],
    fc: &[u32],
    nch: &[u32],
    soff: &[u32],
    rr: &[u32],
    nz: &[u32],
    strat: &[f32],
    reg: &mut [f32],
    ssum: &mut [f32],
    reach: &[f32],
    val: &mut [f32],
    vs: &[u32],
    edge: &[u32],
    cf: &[f32],
    ioff: &[u32],
    iso: &[u32],
    perm: &[u32],
    hcombo: &[u32],
    cc: &[u32],
    nzi: &[u32],
    lo: u32,
    count: u32,
    trav: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    maxn: u32,
    pos: f32,
    neg: f32,
    gamma: f32,
    plus: u32,
    sums: u32,
    mode: u32,
    hcubes: u32,
) {
    let cl = cube_lin();
    let yy = cl / hcubes;
    let h = (cl % hcubes) * CUBE_DIM_X + UNIT_POS_X;
    let n = np(trav, n0, n1, n2);
    if yy < count && h < n {
        let v = list[(lo + yy) as usize];
        let out = (vs[v as usize] + h) as usize;
        // Dead for the traverser (an opponent without reach): worth 0, except that the traverser's own decisions
        // still update while its row has mass (children dead, worth 0): the CPU's `cfr` and the Metal `up`,
        // results/multiway_zero_reach_2026-12-23. Every index is in bounds for any node (no short-circuit needed).
        let own_decision = mode == 0 && kind[v as usize] == ACTION && player[v as usize] == trav && nz[nzi[(v * 3 + trav) as usize] as usize] != 0;
        if !alive(nz, nzi, v, trav) && !own_decision {
            val[out] = 0.0f32;
        } else {
            let f0 = fc[v as usize];
            let na = nch[v as usize];
            if kind[v as usize] == ACTION {
                let q = player[v as usize];
                if q == trav {
                    let o = soff[v as usize];
                    if mode == 2 {
                        let mut m = val[(vs[f0 as usize] + h) as usize];
                        for a in 1..na {
                            m = max(m, val[(vs[(f0 + a) as usize] + h) as usize]);
                        }
                        val[out] = m;
                    } else {
                        let mut acc = 0.0f32;
                        for a in 0..na {
                            acc += strat[(o + a * n + h) as usize] * val[(vs[(f0 + a) as usize] + h) as usize];
                        }
                        val[out] = acc;
                        if mode == 0 {
                            let own = reach[(rr[(v * 3 + trav) as usize] + h) as usize];
                            for a in 0..na {
                                let i = (o + a * n + h) as usize;
                                let mut r = reg[i];
                                let mut disc = neg;
                                if r > 0.0f32 {
                                    disc = pos;
                                }
                                r = r * disc + (val[(vs[(f0 + a) as usize] + h) as usize] - acc);
                                if plus != 0 && r < 0.0f32 {
                                    r = 0.0f32;
                                }
                                reg[i] = r;
                                if sums != 0 {
                                    ssum[i] = ssum[i] * gamma + own * strat[i];
                                }
                            }
                        }
                    }
                } else {
                    let mut acc = val[(vs[f0 as usize] + h) as usize];
                    for a in 1..na {
                        acc += val[(vs[(f0 + a) as usize] + h) as usize];
                    }
                    val[out] = acc;
                }
            } else {
                let ho = hoff(trav, n0, n1);
                let mut acc = 0.0f32;
                for i in 0..na {
                    let c = f0 + i;
                    let mut x = 0.0f32;
                    if !holds(hcombo, cc, ho, h, edge[c as usize]) {
                        x = val[(vs[c as usize] + h) as usize];
                    }
                    if i == 0 {
                        acc = x;
                    } else {
                        acc += x;
                    }
                }
                for e in ioff[v as usize]..ioff[(v + 1) as usize] {
                    let i = iso[e as usize] & 0xFFFF;
                    let sw = iso[e as usize] >> 16;
                    let qh = perm[((trav * 6 + sw) * maxn + h) as usize];
                    if qh != NONE {
                        let c = f0 + i;
                        if !holds(hcombo, cc, ho, qh, edge[c as usize]) {
                            acc += val[(vs[c as usize] + qh) as usize];
                        }
                    }
                }
                val[out] = acc * cf[v as usize];
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Host side: the shared plan (`gpu_multiway_plan`) uploaded through CubeCL, its passes dispatched as `#[cube]` launches.
// ---------------------------------------------------------------------------------------------------------------------


use crate::gpu_cubecl::CubeBuf as Buf;
use crate::gpu_multiway_plan::{self as plan, Dispatch, Params, PassState, Plan3};
use crate::multiway::solver::Game;
use theta_runtime::cubecl_memory::{self, GivesBack};

/// Every index of the kernels in range, before the first launch.
mod bounds;

/// Terminal tables in flight are capped at this many bytes (`slots`), as on Metal.
const SCRATCH_BYTES: usize = 256 << 20;
/// `pairs`' tables in flight: the storage binding size WebGPU guarantees, so that `pairs` never makes `tab`, which it
/// shares with the terminals (up to `SCRATCH_BYTES`), larger than that.
const PAIR_BYTES: usize = 128 << 20;
/// The largest grid dimension every runtime takes (CUDA's y and z, WebGPU's every dimension).
const GRID_MAX: u32 = 65_535;

struct Bufs {
    kind: Buf,
    player: Buf,
    par: Buf,
    edge: Buf,
    fc: Buf,
    nch: Buf,
    soff: Buf,
    rr: Buf,
    nz: Buf,
    nzi: Buf,
    vs: Buf,
    cf: Buf,
    ioff: Buf,
    iso: Buf,
    perm: Buf,
    list: Buf,
    tpay: Buf,
    tctx: Buf,
    utab: Buf,
    /// The pair weights (`Plan3::ptab`).
    ptab: Buf,
    ctxs: Buf,
    gstr: Buf,
    hg: Buf,
    seg: Buf,
    sego: Buf,
    cstr: Buf,
    hcombo: Buf,
    cidx: Buf,
    cc: Buf,
    rank: Buf,
    tab: Buf,
    reach: Buf,
    val: Buf,
    regrets: Buf,
    ssum: Buf,
    strat: Buf,
    /// The nodelocks' entries (one unread word without).
    locks: Buf,
    /// One value row (the largest range's hands): what `row` reads back; `marks` the proof-of-work marks
    /// (`gpu_fault::UNWRITTEN`) put on the root's row before a run.
    row: Buf,
    marks: Buf,
}

/// [`rank_table`]'s answer: the table, each (context, player)'s base in it, `gstr` with each group's row.
type RankTable = (Vec<u32>, Vec<u32>, Vec<u32>);

/// Per river context and player, for every strength any player holds there (a row) and card y (52: all), where that
/// strength's class starts and ends among the player's hands holding y: `lo | hi << 16`, positions in the terminal
/// table's kind (segment entries plus y). Returns the table, each (context, player)'s base in it, and `gstr` with each
/// group's row in the high half. The shared plan's `rank` (the Metal kernel's) has no card 52, whose positions pass its 8
/// bits: Metal searches there, while here one load beats a search (measured on NVIDIA).
fn rank_table(p: &Plan3) -> Result<RankTable, String> {
    if p.tabg + 53 > 0xFFFF {
        return Err(format!("the 3-way terminal table has {} entries a kind, above 16 bits", p.tabg));
    }
    let mut gstr: Vec<u32> = p.gstr.iter().map(|&s| s as u32).collect();
    let (mut rank, mut base) = (vec![], Vec::with_capacity(p.ctxs.len()));
    for cx in p.ctxs.as_chunks::<3>().0 {
        let groups = |c: &plan::CtxEntry| c.goff as usize..(c.goff + c.ng) as usize;
        let mut rows: Vec<u32> = cx.iter().flat_map(|c| p.gstr[groups(c)].iter().map(|&s| s as u32)).collect();
        rows.sort_unstable();
        rows.dedup();
        for c in cx {
            for g in &mut gstr[groups(c)] {
                *g |= (rows.partition_point(|r| r < g) as u32) << 16;
            }
            let b = rank.len();
            base.push(u32::try_from(b).map_err(|_| "the 3-way rank table passes 2^32 entries".to_string())?);
            rank.resize(b + rows.len() * 53, 0);
            let first = p.sego[c.segoff as usize];
            for y in 0..53usize {
                let (s0, s1) = (p.sego[c.segoff as usize + y], p.sego[c.segoff as usize + y + 1]);
                let st = |q: u32| p.seg[q as usize] >> 16;
                let mut q = s0;
                for (r, &s) in rows.iter().enumerate() {
                    while q < s1 && st(q) < s {
                        q += 1;
                    }
                    let lo = q;
                    while q < s1 && st(q) == s {
                        q += 1;
                    }
                    rank[b + r * 53 + y] = (lo - first + y as u32) | (q - first + y as u32) << 16;
                }
            }
        }
    }
    Ok((rank, base, gstr))
}

/// A 16-bit table widened to u32 (WGSL has no 16-bit integers; NO16 stays 0xFFFF).
fn up_u16(client: &Client, x: &[u16]) -> Buf {
    Buf::from_words(client, x.len(), |i| x[i] as u32)
}

fn up_u32(client: &Client, x: &[u32]) -> Buf {
    Buf::from_words(client, x.len(), |i| x[i])
}

pub(crate) fn up_f32(client: &Client, x: &[f32]) -> Buf {
    Buf::from_words(client, x.len(), |i| x[i].to_bits())
}

fn zeros(client: &Client, n: usize) -> Buf {
    Buf::from_words(client, n, |_| 0)
}

pub(crate) fn read_f32(client: &Client, b: &Buf, n: usize) -> Result<Vec<f32>, String> {
    let mut v = b.read_f32(client)?;
    v.truncate(n);
    Ok(v)
}

/// Grid of `total` cubes with no dimension past `GRID_MAX` (kernels read their index with `cube_lin`; cubes past
/// `total` test their index and do nothing).
fn grid(total: u32) -> CubeCount {
    let total = total.max(1);
    let x = total.min(GRID_MAX);
    CubeCount::Static(x, total.div_ceil(x), 1)
}

/// Polls a future that the runtimes resolve without an executor.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(x) = f.as_mut().poll(&mut cx) {
            return x;
        }
        std::thread::yield_now();
    }
}

fn sync(client: &Client) -> Result<(), String> {
    block_on(client.sync()).map_err(|e| crate::gpu_cubecl::device_error(&e))
}

/// `f`, with a panic of the runtime (a launch or compile failure: CubeCL's `launch` returns nothing) as an error.
pub(crate) fn no_panic<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        Err(format!("CubeCL: the runtime panicked ({})", msg.lines().next().unwrap_or("no message")))
    })
}

/// Seconds per kernel kind while profiling (`set_profile`): a sync before and after each launch.
#[derive(Clone, Copy, Debug, Default)]
pub struct Profile {
    pub rm: f64,
    pub down: f64,
    pub term: f64,
    /// `pairs` (0 for chip EV).
    pub pairs: f64,
    pub up: f64,
    pub dispatches: u64,
}

/// A 3-player game on a CubeCL device (the Metal solver's `GpuMultiway` over CubeCL).
pub struct GpuMultiwayCubecl {
    client: Client,
    b: Bufs,
    plan: Plan3,
    state: PassState,
    slots: u32,
    /// Tables of `pairs` in flight (they share `tab` with the terminals').
    pair_slots: u32,
    /// Units per cube: terminals, reach rows, the per-hand passes.
    tg: [u32; 3],
    /// Terminal launches of at most this many terminals run 512 units each (0: never).
    wide: u32,
    /// Terminals with at most two hands live go to their own kernel (`term2`).
    split: bool,
    profile: Option<Profile>,
    /// Last, so that the buffers above are gone when it asks for their pages.
    _back: GivesBack,
}

impl GpuMultiwayCubecl {
    /// Flatten `game` onto `client`'s device from its current regrets, strategy sums and iteration count.
    pub fn new(client: Client, game: &Game) -> Result<GpuMultiwayCubecl, String> {
        // As the Metal solver reads it: a number, 0 off, anything else (or unset) on.
        let df = std::env::var("THETA_GPU3_DF").map_or(1, |v| v.parse().unwrap_or(1)) > 0;
        Self::with_options(client, game, df)
    }

    /// `new` with the terminal kernel's sums in double-float (`df`, the default; `THETA_GPU3_DF=0` turns it off in
    /// `new`) or in compensated f32.
    pub fn with_options(client: Client, game: &Game, df: bool) -> Result<GpuMultiwayCubecl, String> {
        if let Some(why) = df.then(|| crate::gpu_df_cube::df_refusal(&client)).flatten() {
            return Err(why);
        }
        Self::build(client, game, df)
    }

    /// `new` on a client whose double-float the caller has already probed (`gpu_df_cube::df_refusal`; the router does
    /// once per process).
    pub(crate) fn new_probed(client: Client, game: &Game) -> Result<GpuMultiwayCubecl, String> {
        let df = std::env::var("THETA_GPU3_DF").map_or(1, |v| v.parse().unwrap_or(1)) > 0;
        Self::build(client, game, df)
    }

    fn build(client: Client, game: &Game, df: bool) -> Result<GpuMultiwayCubecl, String> {
        cubecl_memory::once_more(&client, || Self::on(client.clone(), game, df, plan::build(game)?))
    }

    /// The solver of `game` on its plan `p`.
    fn on(client: Client, game: &Game, df: bool, mut p: Plan3) -> Result<GpuMultiwayCubecl, String> {
        p.df = df;
        Self::from_plan(client, game, p)
    }

    /// `build` from a host plan already made (tests plant faults in it).
    pub(crate) fn from_plan(client: Client, game: &Game, p: Plan3) -> Result<GpuMultiwayCubecl, String> {
        // First, so that a set-up that fails gives back what it made.
        let back = GivesBack::new(&client);
        let table_floats = (p.tabg + 53) as usize * 3 * p.words();
        let per_slot = table_floats * 4;
        let (rank, rank_base, gstr) = rank_table(&p)?;
        // The largest launch: a depth's terminals, or the tree's.
        let terms = p.term.iter().chain(p.fused.iter().flatten()).map(|&(a, b)| b - a).max().unwrap_or(1).max(1) as usize;
        let slots = (SCRATCH_BYTES / per_slot.max(4)).clamp(1, terms).min(GRID_MAX as usize) as u32;
        let pair_values = pairs::slot_values(p.tabg, p.maxn);
        let pair_slots = (PAIR_BYTES / (pair_values * p.words() * 4)).max(1).min(p.pair_terminals() as usize).min(GRID_MAX as usize) as u32;
        let tab_floats = (slots as usize * table_floats).max(pair_slots as usize * pair_values * p.words());
        let len = p.state_len as usize;
        let maxn = p.n.iter().map(|&x| x as usize).max().unwrap_or(1).max(1);
        let mut regrets = vec![0f32; len];
        let mut sums = vec![0f32; if p.sums { len } else { 0 }];
        // Every runtime, release builds too: CubeCL's checked launch (0.11.4) checks no index on CUDA, nor in the SPIR-V it makes for
        // Vulkan (measured by `theta-no-wgsl`, 2026-12-24). A plan with one out of range is refused before any launch.
        // Bunching: the blocks of weights behind the payoffs (no binding more: the terminal kernels already have 21).
        let tctx = bounds::packed_boards(&p)?;
        let utab = [&p.utab[..], &p.mq[..]].concat();
        // (`pairs` reads its own copy; chip EV never runs it.)
        let ptab = [&p.ptab[..], if p.pair_terminals() > 0 { &p.mq[..] } else { &[] }].concat();
        let own = bounds::Own { rank: &rank, rank_base: &rank_base, gstr: &gstr, tctx: &tctx, utab: utab.len(), ptab: ptab.len(), slots: slots as usize, tab: tab_floats, pair_slots: pair_slots as usize, row: maxn, regrets: len, ssum: sums.len() };
        bounds::check(&p, &own)?;
        plan::gather_state(game, &p, &mut regrets, &mut sums);
        let mut reach = vec![0f32; p.reach_len as usize];
        for q in 0..3 {
            let o = p.rr[q] as usize;
            reach[o..o + p.init[q].len()].copy_from_slice(&p.init[q]);
        }
        let mut nz = vec![0u32; p.nodes as usize * 3];
        nz[..3].copy_from_slice(&p.root_nz());
        let ctx_words: Vec<u32> = p.ctxs.iter().zip(&rank_base).flat_map(|(c, &r)| [c.goff, r, c.hgoff, c.segoff]).collect();
        // A launch of fewer terminals than the device has multiprocessors waits for one terminal's hands, not for room: 512
        // units then, a hand each (a river 1.4x as fast; a flop's launches 1.5x slower, results/gpu_3way_cubecl_2026-12-21).
        let hw = &client.properties().hardware;
        let wide = if maxn > 256 && hw.max_units_per_cube >= 512 { hw.num_streaming_multiprocessors.unwrap_or(0) } else { 0 };
        let c = &client;
        cubecl_memory::make_room(c, p.bytes(slots as usize));
        let b = Bufs {
            kind: up_u32(c, &p.kind),
            player: up_u32(c, &p.player),
            par: up_u32(c, &p.par),
            edge: up_u32(c, &p.edge),
            fc: up_u32(c, &p.fc),
            nch: up_u32(c, &p.nch),
            soff: up_u32(c, &p.soff),
            rr: up_u32(c, &p.rr),
            nz: up_u32(c, &nz),
            nzi: up_u32(c, &p.nzi),
            vs: up_u32(c, &p.vs),
            cf: up_f32(c, &p.cf),
            ioff: up_u32(c, &p.ioff),
            iso: up_u32(c, &p.iso),
            perm: up_u32(c, &p.perm),
            list: up_u32(c, &p.list),
            tpay: up_u32(c, &p.tpay),
            tctx: up_u32(c, &tctx),
            utab: up_f32(c, &utab),
            ptab: up_f32(c, &ptab),
            ctxs: up_u32(c, &ctx_words),
            gstr: up_u32(c, &gstr),
            hg: up_u16(c, &p.hg),
            seg: up_u32(c, &p.seg),
            sego: up_u32(c, &p.sego),
            cstr: up_u16(c, &p.cstr),
            hcombo: up_u16(c, &p.hcombo),
            cidx: up_u16(c, &p.cidx),
            cc: up_u16(c, &p.cc),
            rank: up_u32(c, &rank),
            tab: zeros(c, tab_floats),
            reach: up_f32(c, &reach),
            val: zeros(c, p.value_len as usize),
            regrets: up_f32(c, &regrets),
            ssum: up_f32(c, &sums),
            strat: zeros(c, len),
            locks: up_f32(c, if p.locks.is_empty() { &[0.0] } else { &p.locks.table }),
            row: zeros(c, maxn),
            marks: up_f32(c, &vec![crate::gpu_fault::UNWRITTEN; maxn]),
        };
        // As the 2-way solver: a buffer without room is an error of the set-up, with what the game needs.
        let why = |e: String| format!("{e}; this game needs about {} MB there", p.bytes(slots as usize) >> 20);
        sync(&client).map_err(why)?;
        // CUDA tells of a buffer it had no room for only to who reads it: a word of each big one.
        for big in [&b.tab, &b.val, &b.regrets, &b.ssum, &b.strat] {
            big.read_u32(c, 1).map_err(why)?;
        }
        Ok(GpuMultiwayCubecl { client, b, state: PassState::new(game.iterations), plan: p, slots, pair_slots, tg: [256, 128, 64], wide, split: true, profile: None, _back: back })
    }

    /// The host plan (tables and lists).
    pub fn plan(&self) -> &Plan3 {
        &self.plan
    }

    /// Bytes of device buffers.
    pub fn bytes(&self) -> u64 {
        // The rank table and one more table entry per card segment are this backend's own.
        let table = self.slots as usize * (self.plan.tabg + 53) as usize * 3 * self.plan.words();
        // `pairs` shares the terminals' tables; what it needs past them is its own too (0 for chip EV).
        let weights = if self.plan.pair_terminals() > 0 { self.plan.mq.len() } else { 0 };
        let own = self.b.rank.len() + self.slots as usize * 53 * 3 * self.plan.words() + (self.b.tab.len() - table) + weights;
        self.plan.bytes(self.slots as usize) + own as u64 * 4
    }

    pub fn iteration(&self) -> u32 {
        self.state.iteration
    }

    /// Terminal tables in flight (one terminal launch's largest count).
    pub fn slots(&self) -> u32 {
        self.slots
    }

    /// Whether the terminal kernel sums in double-float.
    pub fn is_df(&self) -> bool {
        self.plan.df
    }

    /// Units per cube of the terminal, reach and per-hand kernels (tuning; 256, 128, 64 by default), at most what the
    /// device takes (wgpu: 256; a larger cube would fail every launch).
    pub fn set_threadgroups(&mut self, term: usize, down: usize, hand: usize) {
        let max = (self.client.properties().hardware.max_units_per_cube as usize).clamp(32, 1024);
        self.wide = 0;
        self.tg = [term.clamp(32, max) as u32, down.clamp(32, max) as u32, hand.clamp(1, max) as u32];
    }

    /// Off: `term` takes every terminal (tuning: what `term2` gains).
    pub fn set_split(&mut self, on: bool) {
        self.split = on;
    }

    /// Time each kernel kind (slower: a sync around every launch); `profile` reads the sums.
    pub fn set_profile(&mut self, on: bool) {
        self.profile = on.then(Profile::default);
    }

    pub fn profile(&self) -> Option<Profile> {
        self.profile
    }

    /// The passes of `f`, waited for. `last`: the traverser whose root values the passes end by writing (`None`: not
    /// checked); they are marked unwritten first and checked after (`gpu_fault`), so a launch that never ran or broke is
    /// an error even when the runtime reports nothing, as are the runtime's own errors and panics. One step of
    /// `gpu_fault::inject`.
    /// `n` values of `val` from `at`, through the one-row buffer: the read copies `n` floats, not the whole value
    /// buffer (every depth's rows; read whole once per iteration before 2026-12-22).
    fn row(&self, at: u32, n: u32) -> Result<Vec<f32>, String> {
        assert!(n as usize <= self.b.row.len(), "a value row of {n} hands, the row buffer holds {}", self.b.row.len());
        get_f32::launch(&self.client, grid(n.div_ceil(64)), CubeDim::new_1d(64), arg(&self.b.val), arg(&self.b.row), at, n);
        read_f32(&self.client, &self.b.row, n as usize)
    }

    /// `f`'s passes, waited for; with `last` (a traverser) the root's value row is marked unwritten first and returned,
    /// checked to be written, after.
    fn run(&mut self, last: Option<u32>, f: impl FnOnce(&Plan3, &mut dyn Dispatch, &mut PassState)) -> Result<Vec<f32>, String> {
        use crate::gpu_fault::{next, written, Fault, INJECTED};
        let fault = next();
        let root = last.map(|t| (self.plan.vs[0], self.plan.n[t as usize]));
        no_panic(|| {
            // `held`'s counter, a new one each time.
            let proof = (!self.plan.locks.is_empty()).then(|| up_u32(&self.client, &[0]));
            let mut expected = 0;
            if let Some((at, n)) = root {
                put_f32::launch(&self.client, grid(n.div_ceil(64)), CubeDim::new_1d(64), arg(&self.b.marks), arg(&self.b.val), at, n);
            }
            if !matches!(fault, Some(Fault::Error | Fault::Silent)) {
                let mut e = Enc {
                    b: &self.b,
                    client: &self.client,
                    slots: self.slots,
                    pair_slots: self.pair_slots,
                    tg: self.tg,
                    wide: self.wide,
                    df: self.plan.df,
                    split: self.split,
                    mq0: if self.plan.mq.is_empty() { 0 } else { self.plan.utab.len() as u32 },
                    pmq0: self.plan.ptab.len() as u32,
                    profile: self.profile.as_mut(),
                    failed: None,
                    proof: proof.as_ref(),
                    expected: 0,
                    locks: &self.plan.locks,
                };
                f(&self.plan, &mut e, &mut self.state);
                if let Some(why) = e.failed {
                    return Err(why);
                }
                expected = e.expected;
            }
            sync(&self.client)?;
            if matches!(fault, Some(Fault::Error | Fault::LateError)) {
                return Err(format!("CubeCL: {INJECTED}"));
            }
            match root {
                Some((at, n)) => {
                    let v = self.row(at, n)?;
                    written(&v, "the root's values")?;
                    if let Some(proof) = &proof {
                        plan::locks::proven(expected, proof.read_u32(&self.client, 1)?[0])?;
                    }
                    Ok(v)
                }
                None => Ok(vec![]),
            }
        })
    }

    /// `count` iterations (each: three traverser passes, as the CPU's `Game::iterate`), then waits for them. After an
    /// error the state is not to be used.
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
        if count == 0 {
            return Ok(());
        }
        // The passes end with the last traverser's `up` at the root.
        self.run(Some(2), |p, d, s| {
            for _ in 0..count {
                plan::iterate(p, d, s);
            }
        })
        .map(drop)
    }

    /// Each player's EV under the average strategies and best-response gain against the others' (the CPU's
    /// `exploitability`, from the GPU's f32 values; `norm[p]` = `Game::norm(p)`).
    pub fn exploitability(&mut self, game: &Game, norm: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String> {
        let ev = self.mode_values(1)?;
        let br = self.mode_values(2)?;
        let ev: Vec<f64> = (0..3).map(|p| plan::per_deal(game, &norm[p], p, &ev[p])).collect();
        let br: Vec<f64> = (0..3).map(|p| plan::per_deal(game, &norm[p], p, &br[p])).collect();
        let gain = br.iter().zip(&ev).map(|(b, e)| b - e).collect();
        Ok((game.reported(ev), gain))
    }

    /// The root value rows (net, `Ctx::add_back`) of every traverser under `mode` (1 average strategy, 2 best response).
    pub fn mode_values(&mut self, mode: u32) -> Result<[Vec<f32>; 3], String> {
        let mut out: [Vec<f32>; 3] = Default::default();
        for trav in 0..3u32 {
            // `run` returns the root's row, checked written.
            out[trav as usize] = self.run(Some(trav), |p, d, s| plan::values_one(p, d, s, mode, trav))?;
        }
        Ok(out)
    }

    /// One terminal's values for traverser `trav` under the given reaches (tests and kernel timing): the terminal at
    /// `list[at]` (an entry of a `term` range of the plan) gets the three rows, then the terminal kernel runs on it
    /// alone. Overwrites the reach rows the terminal shares with its ancestors (call `iterate` only on a new solver).
    pub fn eval_terminal(&mut self, at: u32, trav: u32, reach: [&[f32]; 3]) -> Result<Vec<f32>, String> {
        let v = self.plan.list[at as usize] as usize;
        assert!(self.plan.kind[v] == plan::TERM, "list entry {at} is not a terminal");
        for (q, row) in reach.iter().enumerate() {
            let n = row.len() as u32;
            let src = up_f32(&self.client, row);
            let o = self.plan.rr[v * 3 + q];
            put_f32::launch(&self.client, grid(n.div_ceil(64)), CubeDim::new_1d(64), arg(&src), arg(&self.b.reach), o, n);
            let flag = up_u32(&self.client, &[row.iter().any(|&x| x != 0.0) as u32]);
            let at = self.plan.nzi[v * 3 + q];
            put_u32::launch(&self.client, CubeCount::Static(1, 1, 1), CubeDim::new_1d(1), arg(&flag), arg(&self.b.nz), at, 1);
        }
        let base = Params { lo: at, count: 1, ..self.plan.params(trav) };
        let full = self.plan.term.iter().zip(&self.plan.term3).any(|(r, &m)| m <= at && at < r.1);
        let pair = self.plan.pair_entry(v as u32, trav);
        self.run(None, |_, d, _| {
            if full { d.term3(&base) } else { d.term(&base) }
            if let Some(lo) = pair {
                d.pairs(&Params { lo, ..base });
            }
        })?;
        self.row(self.plan.vs[v], self.plan.n[trav as usize])
    }

    /// Take `game`'s nodelocks again (`plan::Solver3::relock`): the next iteration matches every decision.
    pub fn relock(&mut self, game: &Game) -> Result<(), String> {
        self.plan.locks = plan::locks_again(game, &self.plan)?;
        if !self.plan.locks.is_empty() {
            self.b.locks = no_panic(|| Ok(up_f32(&self.client, &self.plan.locks.table)))?;
        }
        self.state.changed = 3;
        Ok(())
    }

    /// Copy the device's regrets, strategy sums and iteration count back into `game` (the game it was built from).
    pub fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
        crate::gpu_fault::copy_back()?;
        let len = self.plan.state_len as usize;
        let (r, s) = no_panic(|| {
            let r = read_f32(&self.client, &self.b.regrets, len)?;
            let s = if self.plan.sums { read_f32(&self.client, &self.b.ssum, len)? } else { vec![] };
            Ok((r, s))
        })?;
        plan::scatter_state(game, &self.plan, &r, &s);
        game.iterations = self.state.iteration;
        Ok(())
    }
}

/// One pass's launches (the Metal solver's encoder). CubeCL queues launches in order on the client's stream; `run`
/// waits once at the end.
struct Enc<'a> {
    b: &'a Bufs,
    client: &'a Client,
    slots: u32,
    pair_slots: u32,
    tg: [u32; 3],
    wide: u32,
    df: bool,
    split: bool,
    /// Where the bunching weights start in `Bufs::utab` (0: none).
    mq0: u32,
    /// And in `Bufs::ptab`, where `pairs` reads them.
    pmq0: u32,
    profile: Option<&'a mut Profile>,
    /// A profiling wait's error: `run` returns it.
    failed: Option<String>,
    /// The nodelocks' counter (with nodelocks), and what it must read (`locks::expected`).
    proof: Option<&'a Buf>,
    expected: u32,
    locks: &'a plan::locks::Locks,
}

pub(crate) fn arg(b: &Buf) -> BufferArg {
    b.arg()
}

impl Enc<'_> {
    /// The terminals of `p`: with three hands live (`full`, `term`), or at most two (`term2`).
    fn terminals(&mut self, p: &Params, full: bool) {
        let t0 = self.start();
        let b = self.b;
        let units = if p.count <= self.wide { 512 } else { self.tg[0] };
        // The two kernels take the same arguments.
        macro_rules! launch {
            ($kernel:ident) => {
                $kernel::launch(
                    self.client,
                    CubeCount::Static(p.count.max(1), 1, 1),
                    CubeDim::new_1d(units),
                    arg(&b.list),
                    arg(&b.tpay),
                    arg(&b.tctx),
                    arg(&b.rr),
                    arg(&b.nz),
                    arg(&b.nzi),
                    arg(&b.reach),
                    arg(&b.val),
                    arg(&b.vs),
                    arg(&b.utab),
                    arg(&b.ctxs),
                    arg(&b.gstr),
                    arg(&b.hg),
                    arg(&b.seg),
                    arg(&b.sego),
                    arg(&b.cstr),
                    arg(&b.hcombo),
                    arg(&b.cidx),
                    arg(&b.cc),
                    arg(&b.rank),
                    arg(&b.tab),
                    p.lo,
                    p.trav,
                    p.n0,
                    p.n1,
                    p.n2,
                    p.tabg + 53,
                    p.snap,
                    self.mq0,
                    self.df,
                    self.mq0 != 0,
                )
            };
        }
        if full || !self.split {
            launch!(term)
        } else {
            launch!(term2)
        }
        self.cut(2, t0);
    }

    /// Profiling: waits for the launches so far, keeping the first error.
    fn wait(&mut self) {
        if let Err(e) = sync(self.client) {
            self.failed.get_or_insert(e);
        }
    }

    fn start(&mut self) -> std::time::Instant {
        if self.profile.is_some() {
            self.wait();
        }
        std::time::Instant::now()
    }

    /// Profiling: wait for the launch and add its time to `kind`.
    fn cut(&mut self, kind: usize, t0: std::time::Instant) {
        if self.profile.is_none() {
            return;
        }
        self.wait();
        let t = t0.elapsed().as_secs_f64();
        let prof = self.profile.as_deref_mut().expect("profiling");
        match kind {
            0 => prof.rm += t,
            1 => prof.down += t,
            2 => prof.term += t,
            4 => prof.pairs += t,
            _ => prof.up += t,
        }
        prof.dispatches += 1;
    }

    /// Cubes for `count` nodes x `n` hands at the per-hand cube size, and the cubes per node.
    fn hand_grid(&self, n: u32, count: u32) -> (CubeCount, CubeDim, u32) {
        let tg = self.tg[2].min(n.max(1));
        let hc = n.max(1).div_ceil(tg);
        (grid(hc * count), CubeDim::new_1d(tg), hc)
    }
}

impl Dispatch for Enc<'_> {
    fn slots(&self) -> u32 {
        self.slots
    }

    fn rm(&mut self, p: &Params) {
        let t0 = self.start();
        let b = self.b;
        let (cnt, dim, hc) = self.hand_grid(p.maxn, p.count);
        rm::launch(self.client, cnt, dim, arg(&b.list), arg(&b.player), arg(&b.nch), arg(&b.soff), arg(&b.regrets), arg(&b.strat), p.lo, p.count, p.n0, p.n1, p.n2, hc);
        self.cut(0, t0);
    }

    fn avg(&mut self, p: &Params) {
        let t0 = self.start();
        let b = self.b;
        let (cnt, dim, hc) = self.hand_grid(p.maxn, p.count);
        avg::launch(self.client,
            cnt,
            dim,
            arg(&b.list),
            arg(&b.player),
            arg(&b.nch),
            arg(&b.soff),
            arg(&b.regrets),
            arg(&b.strat),
            arg(&b.ssum),
            p.lo,
            p.count,
            p.n0,
            p.n1,
            p.n2,
            p.sums,
            hc,
        );
        self.cut(0, t0);
    }

    fn tie(&mut self, p: &Params) {
        let t0 = self.start();
        let b = self.b;
        let (cnt, dim, hc) = self.hand_grid(p.maxn, p.count);
        tie::launch(self.client, cnt, dim, arg(&b.list), arg(&b.tpay), arg(&b.player), arg(&b.nch), arg(&b.soff), arg(&b.perm), arg(&b.strat), p.lo, p.count, p.n0, p.n1, p.n2, hc);
        self.cut(0, t0);
    }

    fn hold(&mut self, p: &Params) {
        let t0 = self.start();
        let b = self.b;
        let (cnt, dim, hc) = self.hand_grid(p.maxn, p.count);
        hold::launch(self.client, cnt, dim, arg(&b.list), arg(&b.tpay), arg(&b.player), arg(&b.nch), arg(&b.soff), arg(&b.locks), arg(&b.strat), p.lo, p.count, p.n0, p.n1, p.n2, hc);
        self.cut(0, t0);
    }

    fn hold_best(&mut self, p: &Params) {
        let Some(proof) = self.proof else {
            self.failed.get_or_insert("the nodelocks' proof has no counter".into());
            return;
        };
        let t0 = self.start();
        let b = self.b;
        let n = [p.n0, p.n1, p.n2][p.trav as usize];
        let (cnt, dim, hc) = self.hand_grid(n, p.count);
        hold_best::launch(self.client, cnt, dim, arg(&b.list), arg(&b.tpay), arg(&b.fc), arg(&b.nch), arg(&b.vs), arg(&b.locks), arg(&b.val), arg(&b.nz), arg(&b.nzi), arg(proof), p.lo, p.count, p.trav, n, hc);
        self.cut(3, t0);
    }

    fn held(&mut self, p: &Params) {
        let Some(proof) = self.proof else {
            self.failed.get_or_insert("the nodelocks' proof has no counter".into());
            return;
        };
        let t0 = self.start();
        let b = self.b;
        let tg = self.tg[2];
        held::launch(self.client, grid(p.count.div_ceil(tg)), CubeDim::new_1d(tg), arg(&b.list), arg(&b.tpay), arg(&b.player), arg(&b.nch), arg(&b.soff), arg(&b.locks), arg(&b.strat), arg(proof), p.lo, p.count, p.n0, p.n1, p.n2);
        self.expected = self.expected.wrapping_add(self.locks.expected(p));
        self.cut(0, t0);
    }

    fn down(&mut self, p: &Params) {
        let t0 = self.start();
        let b = self.b;
        down::launch(self.client,
            grid(p.count),
            CubeDim::new_1d(self.tg[1]),
            arg(&b.list),
            arg(&b.kind),
            arg(&b.par),
            arg(&b.edge),
            arg(&b.player),
            arg(&b.soff),
            arg(&b.rr),
            arg(&b.nz),
            arg(&b.strat),
            arg(&b.reach),
            arg(&b.hcombo),
            arg(&b.cc),
            p.lo,
            p.count,
            p.n0,
            p.n1,
            p.n2,
            p.only,
        );
        self.cut(1, t0);
    }

    fn term(&mut self, p: &Params) {
        self.terminals(p, false);
    }

    fn term3(&mut self, p: &Params) {
        self.terminals(p, true);
    }

    fn pair_slots(&self) -> u32 {
        self.pair_slots
    }

    fn pairs(&mut self, p: &Params) {
        let t0 = self.start();
        let b = self.b;
        pairs::pairs::launch(
            self.client,
            CubeCount::Static(p.count.max(1), 1, 1),
            CubeDim::new_1d(self.tg[0]),
            arg(&b.list),
            arg(&b.tpay),
            arg(&b.tctx),
            arg(&b.rr),
            arg(&b.nz),
            arg(&b.nzi),
            arg(&b.reach),
            arg(&b.val),
            arg(&b.vs),
            arg(&b.ptab),
            arg(&b.ctxs),
            arg(&b.gstr),
            arg(&b.hg),
            arg(&b.seg),
            arg(&b.sego),
            arg(&b.cstr),
            arg(&b.hcombo),
            arg(&b.cidx),
            arg(&b.cc),
            arg(&b.rank),
            arg(&b.tab),
            p.lo,
            p.trav,
            p.n0,
            p.n1,
            p.n2,
            p.tabg + 53,
            p.maxn,
            p.snap,
            self.pmq0,
            self.df,
            self.mq0 != 0,
        );
        self.cut(4, t0);
    }

    fn up(&mut self, p: &Params) {
        let t0 = self.start();
        let b = self.b;
        let n = [p.n0, p.n1, p.n2][p.trav as usize];
        let (cnt, dim, hc) = self.hand_grid(n, p.count);
        up::launch(self.client,
            cnt,
            dim,
            arg(&b.list),
            arg(&b.kind),
            arg(&b.player),
            arg(&b.fc),
            arg(&b.nch),
            arg(&b.soff),
            arg(&b.rr),
            arg(&b.nz),
            arg(&b.strat),
            arg(&b.regrets),
            arg(&b.ssum),
            arg(&b.reach),
            arg(&b.val),
            arg(&b.vs),
            arg(&b.edge),
            arg(&b.cf),
            arg(&b.ioff),
            arg(&b.iso),
            arg(&b.perm),
            arg(&b.hcombo),
            arg(&b.cc),
            arg(&b.nzi),
            p.lo,
            p.count,
            p.trav,
            p.n0,
            p.n1,
            p.n2,
            p.maxn,
            p.pos,
            p.neg,
            p.gamma,
            p.plus,
            p.sums,
            p.mode,
            hc,
        );
        self.cut(3, t0);
    }
}

impl plan::Solver3 for GpuMultiwayCubecl {
    fn iteration(&self) -> u32 {
        self.state.iteration
    }
    /// Every launch is a command of its own.
    fn most_per_call(&self) -> u32 {
        u32::MAX
    }
    fn iterate(&mut self, count: u32) -> Result<(), String> {
        GpuMultiwayCubecl::iterate(self, count)
    }
    fn exploitability(&mut self, game: &Game, norm: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String> {
        GpuMultiwayCubecl::exploitability(self, game, norm)
    }
    fn relock(&mut self, game: &Game) -> Result<(), String> {
        GpuMultiwayCubecl::relock(self, game)
    }
    fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
        GpuMultiwayCubecl::write_back(self, game)
    }
}

/// Solve `game` on `client`'s device up to `iterations` in total (from its own count), then write the state back
/// (the shared `gpu_multiway_plan::solve_to` on this backend). Refused games return the reason.
pub fn solve_to(client: Client, game: &mut Game, iterations: u32) -> Result<(), String> {
    let mut g = GpuMultiwayCubecl::new(client, game)?;
    plan::solve_to(&mut g, game, iterations)
}

/// `THETA_GPU3_DF=0`: compensated f32 sums, which need no probe, so software Vulkan can run the 3-way tests (looser bars).
#[cfg(test)]
pub(crate) fn df_off() -> bool {
    std::env::var("THETA_GPU3_DF").as_deref() == Ok("0")
}

/// The runtimes to test: (name, client). wgpu through Theta's minimal device request, as the solver uses it; not on a
/// Mac, whose build has CubeCL's Metal runtime only (wgpu's fast math on Metal broke the double-float sums too).
#[cfg(test)]
pub(crate) fn test_clients() -> Vec<(&'static str, Client)> {
    let mut v = vec![];
    let try_rt = |name: &'static str, f: &dyn Fn() -> Client, v: &mut Vec<(&'static str, Client)>| {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            Ok(c) => v.push((name, c)),
            Err(_) => eprintln!("CubeCL {name}: no device, skipped"),
        }
    };
    #[cfg(not(target_os = "macos"))]
    match crate::gpu_cubecl::wgpu_client_minimal() {
        Ok(c) => {
            crate::gpu_check::on_the_wanted_device(&c);
            v.push(("wgpu", c))
        }
        // (A CI job passed six 3-way tests this way on 2026-12-25: a job that names its device fails.)
        Err(e) => {
            assert_eq!(theta_runtime::cubecl_device::wanted_device(), None, "THETA_GPU_TEST_DEVICE is set and there is no device: {e}");
            eprintln!("{e}: skipped")
        }
    }
    #[cfg(target_os = "macos")]
    try_rt("metal", &|| <cubecl::metal::MetalRuntime as crate::gpu_cubecl::Runtime>::client(&Default::default()), &mut v);
    #[cfg(feature = "gpu-cubecl-cuda")]
    try_rt("cuda", &|| <cubecl::cuda::CudaRuntime as crate::gpu_cubecl::Runtime>::client(&Default::default()), &mut v);
    let _ = &try_rt;
    // `THETA_CUBECL_RUNTIME`: only that runtime (the CI's software adapters run wgpu alone).
    if let Some(only) = std::env::var("THETA_CUBECL_RUNTIME").ok().filter(|s| !s.is_empty()) {
        // Never a run of no tests: a Mac asked for the WGSL route fails with the reason.
        assert_eq!(theta_runtime::device::wgpu_refused_here(), None);
        v.retain(|(n, _)| *n == only.as_str());
    }
    v
}

/// The same checks as the Metal 3-way kernel (`gpu_multiway_check`) on every CubeCL runtime built: wgpu (Vulkan),
/// CubeCL's native Metal on a Mac, CUDA. Without a device the runtime's tests say so and pass.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::multiway::solver::Algorithm;
    use crate::gpu_multiway_check::*;

    impl TermEval for GpuMultiwayCubecl {
        fn plan(&self) -> &Plan3 {
            GpuMultiwayCubecl::plan(self)
        }
        fn eval(&mut self, at: u32, trav: u32, reach: [&[f32]; 3]) -> Vec<f32> {
            self.eval_terminal(at, trav, reach).unwrap()
        }
    }

    /// The runtimes the solver accepts: one that fails the double-float probe is refused by `new` and the router.
    /// With `THETA_GPU3_DF=0` (compensated f32, no probe) every runtime, software Vulkan too.
    fn solver_clients() -> Vec<(&'static str, Client)> {
        let mut v = test_clients();
        if df_off() {
            return v;
        }
        v.retain(|(n, c)| match crate::gpu_df_cube::df_refusal(c) {
            None => true,
            Some(why) => {
                eprintln!("CubeCL {n}: refused by the 3-way solver, skipped: {why}");
                false
            }
        });
        v
    }

    fn terminals(spot: fn() -> Spot, seed: u64) {
        for (name, c) in solver_clients() {
            let g = spot().game(false);
            let mut be = GpuMultiwayCubecl::new(c, &g).unwrap();
            let (worst, n) = check_terminals(&g, &mut be, seed, 1e-6);
            eprintln!("CubeCL {name}: terminals {n} checked, worst {worst:.2e} of the largest value");
            assert!(n > 10);
        }
    }

    fn solve(name: &str, spot: fn() -> Spot, iters: u32, low: bool, bar: f64) {
        for (rt, c) in solver_clients() {
            let f = move |g: &mut Game, it: u32| solve_to(c.clone(), g, it);
            check_solve(&format!("{name} cubecl-{rt}"), &|| spot().game(false), iters, low, &f, bar);
        }
    }

    /// Bunching (the marginal weights of the players who folded preflop) on the 3-way kernels against the CPU.
    #[test]
    fn gpu3_cubecl_matches_the_cpu_with_bunching() {
        for (rt, c) in test_clients() {
            eprintln!("CubeCL {rt}");
            // A device without exact double-float sums (lavapipe): the solver refuses it, but its f32 sums still show
            // whether the terminals read the right weights.
            if crate::gpu_df_cube::df_refusal(&c).is_some() {
                for (name, spot, k) in bunching_spots() {
                    let g = bunched(&spot, k);
                    let mut be = GpuMultiwayCubecl::with_options(c.clone(), &g, false).unwrap();
                    let (worst, n) = check_terminals(&g, &mut be, 77, 1e-4);
                    eprintln!("{name}: f32 sums, {n} terminals, worst {worst:.1e}");
                    // The solve reads the weights too: two iterations within rounding of the CPU's (from the third on f32 sums
                    // drift on the isomorphic turn, 0.002 % of the pot, without bunching as well).
                    let (mut cpu, mut gpu) = (bunched(&spot, k), g);
                    (0..2).for_each(|_| cpu.iterate());
                    plan::solve_to(&mut be, &mut gpu, 2).unwrap();
                    let d = cpu.exploitability().0.iter().zip(&gpu.exploitability().0).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
                    let pot = cpu.ctx.cfg.pot as f64 / crate::multiway::tree::UNIT as f64;
                    eprintln!("{name}: f32 sums, EVs {:.6} % of the pot apart after 2 iterations", d / pot * 100.0);
                    assert!(d / pot < 1e-5, "{name}: {d} of {pot}");
                }
                continue;
            }
            let on = c.clone();
            check_bunching(&mut |g| Box::new(GpuMultiwayCubecl::new(on.clone(), g).unwrap()), &move |g, it| solve_to(c.clone(), g, it));
        }
    }

    /// Terminals valued at once or depth by depth, 256 or 512 units each: the same bits, in f32 so that a device whose
    /// double-float is refused (lavapipe) runs it, and in double-float where it is not.
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu3_cubecl_fused_terminals_keep_the_bits() {
        use crate::gpu_multiway_check as check;
        for (name, client) in test_clients() {
            for df in [false, true] {
                if df && crate::gpu_df_cube::df_refusal(&client).is_some() {
                    continue;
                }
                let weighed = |name: &str| {
                    let (_, spot, k) = check::bunching_spots().into_iter().find(|s| s.0 == name).unwrap();
                    bunched(&spot, k)
                };
                // (Terminals at once, then `pairs`, both on the weights.)
                let paid = |name: &str| {
                    let (_, spot, k) = crate::gpu_multiway_pays::bunched_pairs().into_iter().find(|s| s.0.starts_with(name)).unwrap();
                    bunched(&spot, k)
                };
                type Make = Box<dyn Fn() -> Game>;
                let games: [(&str, Make); 6] = [
                    ("bunched river, ICM", Box::new(move || paid("river, ICM"))),
                    ("bunched turn, bounties", Box::new(move || paid("turn, bounties"))),
                    ("river", Box::new(|| check::river_growing().game(false))),
                    ("turn", Box::new(|| check::turn_small().game(false))),
                    ("bunched river", Box::new(move || weighed("river"))),
                    ("bunched isomorphic turn", Box::new(move || weighed("isomorphic turn"))),
                ];
                for (what, make) in games {
                    let run = |fuse: bool, wide: bool| {
                        let g = make();
                        let mut s = GpuMultiwayCubecl::on(client.clone(), &g, df, plan::build_with(&g, fuse).unwrap()).unwrap();
                        assert_eq!(s.plan.fused.is_some(), fuse, "{what}");
                        s.wide = if wide { u32::MAX } else { 0 };
                        s.iterate(3).unwrap();
                        s.iterate(2).unwrap();
                        let n = s.plan.state_len as usize;
                        let state = [&s.b.regrets, &s.b.ssum].map(|b| read_f32(&client, b, n).unwrap());
                        state.concat().iter().map(|x| x.to_bits()).collect::<Vec<u32>>()
                    };
                    let want = run(false, false);
                    assert!(want.iter().any(|&x| x != 0));
                    let most = client.properties().hardware.max_units_per_cube;
                    for (fuse, wide) in [(true, false), (false, true), (true, true)] {
                        if wide && most < 512 {
                            continue;
                        }
                        assert!(want == run(fuse, wide), "{name} {what} df {df} fused {fuse} wide {wide}");
                    }
                    eprintln!("{name} {what} df {df}: {} words the same", want.len());
                }
            }
        }
    }

    /// A plan with an index out of range never reaches the device, in any build (`cargo test --release` too).
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu3_cubecl_a_broken_plan_is_refused_before_a_launch() {
        use crate::gpu_multiway_check as check;
        for (name, client) in test_clients() {
            let g = check::river_growing().game(false);
            let plan = || plan::build(&g).unwrap();
            assert!(GpuMultiwayCubecl::on(client.clone(), &g, false, plan()).is_ok(), "{name}");
            let mut p = plan();
            *p.vs.last_mut().unwrap() = p.value_len as u32;
            let e = GpuMultiwayCubecl::on(client.clone(), &g, false, p).err().expect("a broken plan was taken");
            assert!(e.contains("the 3-way kernel's bounds"), "{name}: {e}");
            eprintln!("{name}, debug assertions {}: {e}", cfg!(debug_assertions));
        }
    }

    /// Every schedule the kernel takes (`plan::unsupported`) against the CPU's solve, on a river with rake-free chips.
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu3_cubecl_every_schedule_matches_the_cpu() {
        use crate::gpu_multiway_check as check;
        use crate::multiway::solver::Algorithm::*;
        for (name, client) in test_clients() {
            if let Some(why) = crate::gpu_df_cube::df_refusal(&client) {
                eprintln!("{name}: {why}: skipped");
                continue;
            }
            for alg in [Dcfr, DcfrPf, CfrPlus, Linear, Vanilla, DcfrPlus] {
                let make = || {
                    let mut g = check::river_growing().game(false);
                    g.algorithm = alg;
                    g
                };
                check::check_solve(&format!("cubecl-{name}-{alg:?}"), &make, 100, false, &|g, n| solve_to(client.clone(), g, n), 0.05);
            }
        }
    }

    /// A failed step (the runtime's error, work that never ran with no report, a failed copy back) is an error from
    /// `iterate`, `exploitability` and `write_back`, never values that pass for a solve (`gpu_fault`).
    #[test]
    fn gpu3_cubecl_failed_steps_are_errors() {
        use crate::gpu_fault::{inject, Fault::*};
        for (name, c) in solver_clients() {
            let g = river_growing().game(false);
            let norm: Vec<Vec<f64>> = (0..3).map(|p| g.norm(p)).collect();
            for fault in [Error, LateError, Silent] {
                let mut s = GpuMultiwayCubecl::new(c.clone(), &g).unwrap();
                s.iterate(2).unwrap();
                inject(Some((0, fault)));
                let e = s.iterate(1).unwrap_err();
                assert!(e.contains("injected") || e.contains("never written"), "{name} {fault:?}: {e}");
                inject(Some((1, fault)));
                let e = s.exploitability(&g, &norm).unwrap_err();
                assert!(e.contains("injected") || e.contains("never written"), "{name} {fault:?}: {e}");
                assert_eq!(inject(None), None);
            }
            let mut s = GpuMultiwayCubecl::new(c.clone(), &g).unwrap();
            s.iterate(1).unwrap();
            let mut h = river_growing().game(false);
            inject(Some((0, CopyBack)));
            assert!(s.write_back(&mut h).unwrap_err().contains("injected"), "{name}");
            assert!(s.write_back(&mut h).is_ok());
            eprintln!("CubeCL {name}: failed steps are errors");
        }
    }

    #[test]
    fn gpu3_cubecl_matches_the_cpu_below_lines_an_opponent_left() {
        for (rt, c) in solver_clients() {
            let f = move |g: &mut Game, it: u32| solve_to(c.clone(), g, it);
            check_zero_reach(&format!("river_zero_reach cubecl-{rt}"), &f);
        }
    }

    #[test]
    fn gpu3_cubecl_terminals_match_the_cpu_river() {
        terminals(river_wide, 0x9e3779b97f4a7c15);
        terminals(river_side_pot, 0x9e3779b97f4a7c17);
    }

    #[test]
    fn gpu3_cubecl_terminals_match_the_cpu_turn() {
        terminals(turn_small, 0x2545f4914f6cdd1d);
    }

    #[test]
    fn gpu3_cubecl_matches_the_cpu_second_opponent_wider() {
        let g = river_growing().game(false);
        let n: Vec<usize> = g.ctx.hands.iter().map(|h| h.len()).collect();
        assert!(n[0] < n[1] && n[1] < n[2], "{n:?}");
        terminals(river_growing, 0x6c62_272e_07bb_0142);
        solve("river_growing", river_growing, 60, false, 0.2);
    }

    /// Opponents' mass in a few heavy combos over near-zero weights (the case where f32 sums steered 2-way solves
    /// elsewhere): every terminal, then a solve judged by the shared check (with its CPU perturbation band).
    #[test]
    fn gpu3_cubecl_terminals_match_the_cpu_stress() {
        terminals(river_stress, 0x51_7cc1_b727_220a);
    }

    #[test]
    fn gpu3_cubecl_matches_the_cpu_stress() {
        solve("river_stress", river_stress, 60, false, 0.2);
    }

    /// Every kind of nodelock (`check_locks`).
    #[test]
    fn gpu3_cubecl_nodelocks_match_the_cpu() {
        for (rt, c) in solver_clients() {
            eprintln!("CubeCL {rt}");
            check_locks(&move |g: &mut Game, it: u32| solve_to(c.clone(), g, it));
        }
    }

    #[test]
    fn gpu3_cubecl_nodelock_steps_match_the_cpu() {
        for (_, c) in solver_clients() {
            check_lock_steps(if df_off() { 1e-4 } else { 2e-6 }, &move |g| Box::new(GpuMultiwayCubecl::new(c.clone(), g).unwrap()));
        }
    }

    #[test]
    fn gpu3_cubecl_nodelocked_solves_open_as_saved() {
        for (_, c) in solver_clients() {
            check_lock_saves(&move |g| Box::new(GpuMultiwayCubecl::new(c.clone(), g).unwrap()));
        }
    }

    #[test]
    fn gpu3_cubecl_timed_unlocks_match_the_cpu() {
        for (_, c) in solver_clients() {
            check_timed_unlocks(&move |g| Box::new(GpuMultiwayCubecl::new(c.clone(), g).unwrap()));
        }
    }

    #[test]
    fn gpu3_cubecl_an_ignored_nodelock_is_an_error() {
        for (_, c) in solver_clients() {
            check_ignored_locks(&move |g, mut p| {
                p.df = !df_off();
                Box::new(GpuMultiwayCubecl::from_plan(c.clone(), g, p).unwrap())
            });
        }
    }

    #[test]
    fn gpu3_cubecl_matches_the_cpu_river() {
        solve("river_wide", river_wide, 60, false, 0.2);
    }

    /// The averages weighted by t^3 and t^4 (`Algorithm::DcfrG3`, `DcfrG4`).
    #[test]
    fn gpu3_cubecl_matches_the_cpu_river_under_other_averaging_weights() {
        for a in [Algorithm::DcfrG3, Algorithm::DcfrG4] {
            for (rt, c) in solver_clients() {
                let f = move |g: &mut Game, it: u32| solve_to(c.clone(), g, it);
                let make = || {
                    let mut g = river_wide().game(false);
                    g.algorithm = a;
                    g
                };
                check_solve(&format!("river_wide {a:?} cubecl-{rt}"), &make, 60, false, &f, 0.2);
            }
        }
    }

    #[test]
    fn gpu3_cubecl_matches_the_cpu_turn() {
        solve("turn_small", turn_small, 40, false, 0.2);
    }

    #[test]
    fn gpu3_cubecl_matches_the_cpu_turn_isomorphic() {
        solve("turn_iso", turn_iso, 40, false, 0.2);
    }

    #[test]
    fn gpu3_cubecl_matches_the_cpu_flop_label_tree() {
        solve("flop_label_small", flop_label_small, 12, false, 0.2);
    }

    #[test]
    fn gpu3_cubecl_low_memory_steps_match_the_cpu() {
        for (_, c) in solver_clients() {
            check_low_memory_steps(if df_off() { 2e-4 } else { 1e-6 }, &|g, it| solve_to(c.clone(), g, it).unwrap());
        }
    }

    /// Suit twins keep one strategy and the reduced solve matches the full tree (`check_twins`, as on Metal).
    #[test]
    fn gpu3_cubecl_suit_twins_keep_one_strategy() {
        for (rt, c) in solver_clients() {
            let f = move |g: &mut Game, it: u32| solve_to(c.clone(), g, it);
            check_twins(&format!("turn_iso cubecl-{rt}"), turn_iso, 40, false, &f, 1e-4, 0.2);
            check_twins(&format!("turn_iso_low_memory cubecl-{rt}"), turn_iso, 40, true, &f, 1e-4, 0.2);
        }
    }

    /// The device keeps suit twins equal itself. In compensated f32, so that it runs on software Vulkan too: whether twins
    /// get the same bits does not depend on how the terminals sum.
    #[test]
    fn gpu3_cubecl_suit_twins_are_tied_on_the_device() {
        for (rt, c) in test_clients() {
            let g = turn_iso().game(false);
            let mut s = GpuMultiwayCubecl::with_options(c, &g, false).unwrap();
            s.iterate(12).unwrap();
            let len = s.plan.state_len as usize;
            let sums = read_f32(&s.client, &s.b.ssum, len).unwrap();
            check_device_twins(&format!("turn_iso cubecl-{rt}"), &s.plan, &sums);
        }
    }

    #[test]
    fn gpu3_cubecl_low_memory_matches_the_cpu() {
        solve("turn_small_low_memory", turn_small, 60, true, 0.5);
    }

    /// The device's own exploitability against the CPU's on the same written-back state; a measurement does not change
    /// the solve.
    #[test]
    fn gpu3_cubecl_exploitability_matches_the_cpus() {
        for (rt, c) in solver_clients() {
            let mut g = turn_small().game(false);
            let mut s = GpuMultiwayCubecl::new(c.clone(), &g).unwrap();
            s.iterate(30).unwrap();
            let norm: Vec<Vec<f64>> = (0..3).map(|p| g.norm(p)).collect();
            let (ev_g, gain_g) = s.exploitability(&g, &norm).unwrap();
            s.write_back(&mut g).unwrap();
            let (ev_c, gain_c) = g.exploitability();
            let pot = g.ctx.cfg.pot as f64 / crate::multiway::tree::UNIT as f64;
            for p in 0..3 {
                assert!((ev_g[p] - ev_c[p]).abs() * 100.0 / pot <= 0.01, "{rt} EV {p}: {} vs {}", ev_g[p], ev_c[p]);
                assert!((gain_g[p] - gain_c[p]).abs() * 100.0 / pot <= 0.01, "{rt} gain {p}: {} vs {}", gain_g[p], gain_c[p]);
            }
            s.iterate(5).unwrap();
            let mut h = turn_small().game(false);
            solve_to(c, &mut h, 35).unwrap();
            s.write_back(&mut g).unwrap();
            assert!(state_bits(&g) == state_bits(&h), "{rt}: a measurement changed the solve");
        }
    }
}
