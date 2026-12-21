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
//! - `up`: values, regrets and strategy sums of the decisions and chance nodes of one depth.
//!
//! Differences from the Metal source, none in the arithmetic:
//! - 16-bit tables (combo, card, strength indices) are widened to u32 on upload: WGSL has no 16-bit integers.
//! - The terminal's per-card totals (`atab`, 159 floats) live in cube (shared) memory instead of device memory; the
//!   per-group table (`tab`) stays in device memory and is published to the cube with `sync_storage`.
//! - No early `return`s: every unit reaches every barrier.

use cubecl::prelude::*;

pub const ACTION: u32 = 0;
pub const CHANCE: u32 = 1;
pub const TERM: u32 = 2;
pub const NONE: u32 = 0xFFFF_FFFF;
/// The 16-bit tables' "none" (0xFFFF), kept as it is when they are widened.
pub const NO16: u32 = 0xFFFF;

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
) {
    let y = CUBE_POS_Y * CUBE_DIM_Y + UNIT_POS_Y;
    let h = ABSOLUTE_POS_X;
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
) {
    let y = CUBE_POS_Y * CUBE_DIM_Y + UNIT_POS_Y;
    let h = ABSOLUTE_POS_X;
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
    n0: u32,
    n1: u32,
    n2: u32,
    only: u32,
) {
    let mut flag = Shared::<[Atomic<u32>]>::new_slice(1usize);
    let v = list[(lo + CUBE_POS_X) as usize];
    let u = par[v as usize];
    if kind[u as usize] == ACTION {
        let q = player[u as usize];
        if UNIT_POS_X == 0 {
            for r in 0..3u32 {
                if r != q {
                    nz[(v * 3 + r) as usize] = nz[(u * 3 + r) as usize];
                }
            }
        }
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

/// Whether node `v` is live for the traverser: every opponent's row at it has a nonzero entry.
#[cube]
fn alive(nz: &[u32], v: u32, trav: u32) -> bool {
    let mut ok = true;
    for q in 0..3u32 {
        if q != trav && nz[(v * 3 + q) as usize] == 0 {
            ok = false;
        }
    }
    ok
}

/// Neumaier's compensated sum: `s + c` is the sum so far.
#[derive(CubeType)]
struct Kahan {
    s: f32,
    c: f32,
}

#[cube]
fn kadd(k: &mut Kahan, x: f32) {
    let t = k.s + x;
    if f32::abs(k.s) >= f32::abs(x) {
        k.c += (k.s - t) + x;
    } else {
        k.c += (x - t) + k.s;
    }
    k.s = t;
}

/// The weight of entry `b` (hand index of the walking player) in phase A: its reach, or for kind 2 (jk) the product
/// of j's and k's reach of the same combo.
#[cube]
#[allow(clippy::too_many_arguments)]
fn wt(reach: &[f32], hcombo: &[u32], cidx: &[u32], rw: u32, rk: u32, ho: u32, cidk: u32, b: u32, kd: u32) -> f32 {
    let mut w = reach[(rw + b) as usize];
    if kd == 2 {
        let kb = cidx[(cidk + hcombo[(ho + b) as usize]) as usize];
        if kb == NO16 {
            w = 0.0f32;
        } else {
            w *= reach[(rk + kb) as usize];
        }
    }
    w
}

/// Terminal values: one cube per terminal of `tlist[lo .. lo + count)` (one depth), traverser `trav`. Table slot = the
/// cube's index. `ctxs` holds 4 words per (context, player): goff, ng, hgoff, segoff.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn term(
    tlist: &[u32],
    tpay: &[u32],
    tctx: &[u32],
    rr: &[u32],
    nz: &[u32],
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
    tab: &mut [f32],
    lo: u32,
    trav: u32,
    n0: u32,
    n1: u32,
    n2: u32,
    tabg: u32,
    snap: f32,
) {
    let mut ab = Shared::<[f32]>::new_slice(160usize);
    let t = UNIT_POS_X;
    let tn = CUBE_DIM_X;
    let tg = CUBE_POS_X;
    let ti = lo + tg;
    let v = tlist[ti as usize];
    let ni = np(trav, n0, n1, n2);
    let out = vs[v as usize];
    // Uniform over the cube.
    if !alive(nz, v, trav) {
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
        let cx = tctx[ti as usize];
        let ci = (cx * 3 + trav) * 4;
        let cj = (cx * 3 + j) * 4;
        let ck = (cx * 3 + k) * 4;
        let ci_goff = ctxs[ci as usize];
        let ci_ng = ctxs[(ci + 1) as usize];
        let ci_hgoff = ctxs[(ci + 2) as usize];
        let rj = rr[(v * 3 + j) as usize];
        let rk = rr[(v * 3 + k) as usize];
        let hoj = hoff(j, n0, n1);
        let hok = hoff(k, n0, n1);
        let hoi = hoff(trav, n0, n1);
        let cidk = k * 1326;
        let cidj = j * 1326;
        let str0 = cx * 1326;
        let tb = tg * (tabg * 53 * 6);
        // Phase A: unit (card y, kind: 0 j, 1 k, 2 jk) walks its card's hands in strength order against the
        // traverser's strength groups.
        let mut lane = t;
        while lane < 159 {
            let y = lane % 53;
            let kd = lane / 53;
            let mut segoff = ctxs[(cj + 3) as usize];
            let mut rw = rj;
            let mut ho = hoj;
            if kd == 1 {
                segoff = ctxs[(ck + 3) as usize];
                rw = rk;
                ho = hok;
            }
            let s0 = sego[(segoff + y) as usize];
            let s1 = sego[(segoff + y + 1) as usize];
            let mut ptr = s0;
            let mut acc = Kahan { s: 0.0f32, c: 0.0f32 };
            for g in 0..ci_ng {
                let s = gstr[(ci_goff + g) as usize];
                while ptr < s1 && (seg[ptr as usize] >> 16) < s {
                    let b = seg[ptr as usize] & 0xFFFF;
                    kadd(&mut acc, wt(reach, hcombo, cidx, rw, rk, ho, cidk, b, kd));
                    ptr += 1;
                }
                let mut e = Kahan { s: 0.0f32, c: 0.0f32 };
                let mut q2 = ptr;
                while q2 < s1 && (seg[q2 as usize] >> 16) == s {
                    let b = seg[q2 as usize] & 0xFFFF;
                    kadd(&mut e, wt(reach, hcombo, cidx, rw, rk, ho, cidk, b, kd));
                    q2 += 1;
                }
                let o = tb + (g * 53 + y) * 6 + kd * 2;
                tab[o as usize] = acc.s + acc.c;
                tab[(o + 1) as usize] = e.s + e.c;
            }
            while ptr < s1 {
                let b = seg[ptr as usize] & 0xFFFF;
                kadd(&mut acc, wt(reach, hcombo, cidx, rw, rk, ho, cidk, b, kd));
                ptr += 1;
            }
            ab[(y * 3 + kd) as usize] = acc.s + acc.c;
            lane += tn;
        }
        sync_storage();
        let u0 = (tpay[ti as usize] * 3 + trav) * 10;
        let umax = utab[(u0 + 9) as usize];
        let aj = ab[156usize];
        let ak = ab[157usize];
        let tol = snap * umax * aj * ak;
        let mut uu = Array::<f32>::new(9usize);
        #[unroll]
        for i in 0..9 {
            uu[i] = utab[u0 as usize + i];
        }
        // Phase C: each of the traverser's hands.
        let mut h = t;
        while h < ni {
            let ch = hcombo[(hoi + h) as usize];
            let hc = cc[ch as usize];
            let h1 = hc & 0xFF;
            let h2 = hc >> 8;
            let g = hg[(ci_hgoff + h) as usize];
            let s = gstr[(ci_goff + g) as usize];
            let row = tb + g * 53 * 6;
            let jh = cidx[(cidj + ch) as usize];
            let kh = cidx[(cidk + ch) as usize];
            let mut rjh = 0.0f32;
            if jh != NO16 {
                rjh = reach[(rj + jh) as usize];
            }
            let mut rkh = 0.0f32;
            if kh != NO16 {
                rkh = reach[(rk + kh) as usize];
            }
            // Class masses (0 below, 1 at, 2 above) at cards 52 (all), h1, h2: 3 x 3 each of j, k, jk.
            let mut cj3 = Array::<f32>::new(9usize);
            let mut ck3 = Array::<f32>::new(9usize);
            let mut ce3 = Array::<f32>::new(9usize);
            #[unroll]
            for i in 0..3u32 {
                let mut y = 52u32;
                if i == 1 {
                    y = h1;
                } else if i == 2 {
                    y = h2;
                }
                let r = (row + y * 6) as usize;
                let a = (y * 3) as usize;
                let b = (i * 3) as usize;
                cj3[b] = tab[r];
                cj3[b + 1] = tab[r + 1];
                cj3[b + 2] = ab[a] - tab[r] - tab[r + 1];
                ck3[b] = tab[r + 2];
                ck3[b + 1] = tab[r + 3];
                ck3[b + 2] = ab[a + 1] - tab[r + 2] - tab[r + 3];
                ce3[b] = tab[r + 4];
                ce3[b + 1] = tab[r + 5];
                ce3[b + 2] = ab[a + 2] - tab[r + 4] - tab[r + 5];
            }
            let mut mj = Array::<f32>::new(3usize);
            let mut mk = Array::<f32>::new(3usize);
            let mut me = Array::<f32>::new(3usize);
            #[unroll]
            for x in 0..3usize {
                let mut add = 0.0f32;
                if comptime!(x == 1) {
                    add = 1.0f32;
                }
                mj[x] = cj3[x] - cj3[3 + x] - cj3[6 + x] + add * rjh;
                mk[x] = ck3[x] - ck3[3 + x] - ck3[6 + x] + add * rkh;
                me[x] = ce3[x] - ce3[3 + x] - ce3[6 + x] + add * (rjh * rkh);
            }
            let mut t1 = 0.0f32;
            #[unroll]
            for x in 0..3usize {
                let mut z = 0.0f32;
                #[unroll]
                for c in 0..3usize {
                    z += uu[x * 3 + c] * mk[c];
                }
                t1 += mj[x] * z;
            }
            let mut t3 = 0.0f32;
            #[unroll]
            for x in 0..3usize {
                t3 += uu[x * 3 + x] * me[x];
            }
            let mut t2 = Kahan { s: 0.0f32, c: 0.0f32 };
            let mut dj = Array::<f32>::new(3usize);
            let mut dk = Array::<f32>::new(3usize);
            for y in 0..52u32 {
                let a = (y * 3) as usize;
                // No hand of one opponent holds y (a board card, or blocked): its D row is 0, so is the term.
                if y != h1 && y != h2 && ab[a] != 0.0f32 && ab[a + 1] != 0.0f32 {
                    let r = (row + y * 6) as usize;
                    dj[0] = tab[r];
                    dj[1] = tab[r + 1];
                    dj[2] = ab[a] - tab[r] - tab[r + 1];
                    dk[0] = tab[r + 2];
                    dk[1] = tab[r + 3];
                    dk[2] = ab[a + 1] - tab[r + 2] - tab[r + 3];
                    // The combos {y, h1}, {y, h2} are not opponent hands avoiding h: take them out of their class.
                    #[unroll]
                    for e in 0..2u32 {
                        let mut hx = h1;
                        if e == 1 {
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
                            dj[cl] -= reach[(rj + jq) as usize];
                        }
                        if kq != NO16 {
                            dk[cl] -= reach[(rk + kq) as usize];
                        }
                    }
                    let mut w = 0.0f32;
                    #[unroll]
                    for x in 0..3usize {
                        let z = uu[x * 3] * dk[0] + uu[x * 3 + 1] * dk[1] + uu[x * 3 + 2] * dk[2];
                        w += dj[x] * z;
                    }
                    kadd(&mut t2, w);
                }
            }
            let val0 = (t1 - (t2.s + t2.c)) + t3;
            let mut o = val0;
            if f32::abs(val0) <= tol {
                o = 0.0f32;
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
) {
    let yy = CUBE_POS_Y * CUBE_DIM_Y + UNIT_POS_Y;
    let h = ABSOLUTE_POS_X;
    let n = np(trav, n0, n1, n2);
    if yy < count && h < n {
        let v = list[(lo + yy) as usize];
        let out = (vs[v as usize] + h) as usize;
        if !alive(nz, v, trav) {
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
