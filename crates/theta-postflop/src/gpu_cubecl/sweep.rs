//! The CubeCL kernel's terminal sweep (prefix sums with card removal), in f32 or, with `Shape::split`, in the split
//! sums of `gpu_split_sums.metal` (its twin; results/gpu_df_2026-12-21): a mass is a pair (hi, lo) split at a power of
//! two above the terminal's total mass, so the hi parts' sums and differences are exact in f32 and the lo parts carry
//! the rounding. A pair's lo half lives a fixed distance after its hi half in the same workgroup array. Every split
//! reads the mass from workgroup memory, so no compiler sees the product that made it and one hand splits the same way
//! everywhere. Without `split` the lo halves are not compiled in: the f32 kernel exactly.
//!
//! Rump, Ogita and Oishi, "Accurate floating-point summation" (2008).

// `#[cube]` code in the kernel's own forms, as gpu_cubecl.rs's: every variable initialised before a branch assigns it,
// integer division written out (`(a + b - 1) / b`, `% 32 == 0`) as the DSL expands it.
#![allow(unused_assignments, clippy::manual_div_ceil, clippy::manual_is_multiple_of)]

use super::*;
use crate::gpu_df_cube::{df_add, df_from, df_mulf, df_two_sum, df_value, Df};

/// A copy of `x` (CubeCL moves a struct passed by value, and assigns one only through its fields: `set`).
#[cube]
fn cp(x: &Df) -> Df {
    Df { hi: x.hi, lo: x.lo }
}

/// `k = x`, field by field.
#[cube]
fn set(k: &mut Df, x: Df) {
    k.hi = x.hi;
    k.lo = x.lo;
}

/// The pair at `i`, its lo half `lo` floats after it.
#[cube]
fn get(a: &Shared<[f32]>, i: usize, #[comptime] lo: usize, #[comptime] split: bool) -> Df {
    let mut r = df_from(a[i]);
    if comptime!(split) {
        r.lo = a[i + lo];
    }
    r
}

#[cube]
fn put(a: &mut Shared<[f32]>, i: usize, #[comptime] lo: usize, x: Df, #[comptime] split: bool) {
    a[i] = x.hi;
    if comptime!(split) {
        a[i + lo] = x.lo;
    }
}

/// The parts' sums (no carry between them: the hi sum is exact, the lo sum small).
#[cube]
fn add(a: Df, b: Df, #[comptime] split: bool) -> Df {
    let mut r = df_from(a.hi + b.hi);
    if comptime!(split) {
        r.lo = a.lo + b.lo;
    }
    r
}

#[cube]
fn sub(a: Df, b: Df, #[comptime] split: bool) -> Df {
    let mut r = df_from(a.hi - b.hi);
    if comptime!(split) {
        r.lo = a.lo - b.lo;
    }
    r
}

/// `a - b - c`.
#[cube]
fn sub2(a: Df, b: Df, c: Df, #[comptime] split: bool) -> Df {
    let x = sub(a, b, split);
    sub(x, c, split)
}

#[cube]
fn value(a: Df, #[comptime] split: bool) -> f32 {
    let mut r = a.hi;
    if comptime!(split) {
        r = df_value(a);
    }
    r
}

#[cube]
fn scan(x: Df, #[comptime] split: bool) -> Df {
    let mut r = df_from(plane_exclusive_sum(x.hi));
    if comptime!(split) {
        r.lo = plane_exclusive_sum(x.lo);
    }
    r
}

#[cube]
fn reduce(x: Df, #[comptime] split: bool) -> Df {
    let mut r = df_from(plane_sum(x.hi));
    if comptime!(split) {
        r.lo = plane_sum(x.lo);
    }
    r
}

/// `x` split at `sigma`: hi = (sigma + x) - sigma, lo = x - hi, both exact.
#[cube]
fn split_at(x: f32, sigma: f32, #[comptime] split: bool) -> Df {
    let mut r = df_from(x);
    if comptime!(split) {
        let up = sigma + x;
        r.hi = up - sigma;
        r.lo = x - r.hi;
    }
    r
}

/// `split_unit`'s power of two for a total mass `t`: 2^(e + 1) with t < 2^e (0 for t = 0).
#[cube]
pub(super) fn sigma_of(t: f32) -> f32 {
    let mut r = 0.0f32;
    // Finite totals below 2^125 only: above, the exponent would carry into the sign bit (Metal's `ldexp` gives
    // infinity there); 0 then, the f32 sum.
    if t > 0.0 && (u32::reinterpret(t) >> 23u32) < 252u32 {
        r = f32::reinterpret(((u32::reinterpret(t) >> 23u32) + 2u32) << 23u32);
    }
    r
}

/// The barrier that publishes the terminal's rows and, with `split`, the terminal's splitting point from its total mass
/// (`mine`: this thread's part). By planes: each plane's part in its slot of `g` (free on that path) before the
/// barrier (after one more: a slower plane may still be reading `g`); else each thread's part in the sorted row's lo half (unused until the prefix sums; `t1` may still be read
/// by the terminal before, `Shape::nb`), then the groups' parts in `g`, one barrier more.
#[cube]
fn split_unit(c: &mut Ctx, wg: &mut Wg, sb: usize, mine: f32, #[comptime] s: Shape) -> f32 {
    let mut sigma = 0.0f32;
    if comptime!(s.split) {
        if comptime!(s.plane) {
            let part = plane_sum(mine);
            // `g` may still be read by a slower plane (the 8/16-bit encoders end reading it after their last
            // barrier, and a terminal can follow with no barrier between): written only after one.
            sync_cube();
            if c.lid % 32 == 0 {
                wg.g[c.lid / 32] = part;
            }
            sync_cube();
        } else {
            let slots = sb + comptime!(s.lo_at());
            wg.w[slots + c.lid] = mine;
            sync_cube();
            if c.lid < s.ng {
                let a0 = c.lid * 32;
                let a1 = min(a0 + 32, s.tg);
                let mut part = 0.0f32;
                for i in a0..a1 {
                    part += wg.w[slots + i];
                }
                wg.g[c.lid] = part;
            }
            sync_cube();
        }
        let mut t = 0.0f32;
        for i in 0..s.ng {
            t += wg.g[i];
        }
        sigma = sigma_of(t);
    } else {
        sync_cube();
    }
    sigma
}

/// `a w + b l + m matched` with the products' and the sum's rounding errors kept.
#[cube]
fn payoff(a: f32, b: f32, m: f32, w: Df, l: Df, matched: Df, #[comptime] split: bool) -> f32 {
    let mut r = a * w.hi + b * l.hi + m * matched.hi;
    if comptime!(split) {
        // The halves renormalised first: a cancelled hi may be smaller than its lo.
        let x = df_mulf(df_two_sum(w.hi, w.lo), a);
        let y = df_mulf(df_two_sum(l.hi, l.lo), b);
        let z = df_mulf(df_two_sum(matched.hi, matched.lo), m);
        r = df_value(df_add(df_add(x, y), z));
    }
    r
}

/// The sorted row's exclusive prefix sum at `i` without planes: its chunk's part, the chunk's offset, the groups before.
#[cube]
fn prefix_s(wg: &mut Wg, sb: usize, i: usize, k1: usize, #[comptime] s: Shape) -> Df {
    let ch = i / k1;
    let gi = ch / 32;
    let mut acc = df_from(0.0f32);
    for g in 0..gi {
        let t = add(cp(&acc), get(&wg.g, g, s.ng, s.split), s.split);
        set(&mut acc, t);
    }
    let x = add(get(&wg.w, sb + i, comptime!(s.lo_at()), s.split), get(&wg.t1, ch, s.tg, s.split), s.split);
    add(x, cp(&acc), s.split)
}

/// A terminal's values for the traverser's hands (the WGSL kernel's `sweep`). The fold layout and the unit's showdown
/// layout come from registers and the coefficients from the cube's cache (the native Metal kernel's design). With
/// `Shape::split` every mass is a pair (the module's doc).
#[cube]
#[allow(clippy::too_many_arguments)]
pub(super) fn sweep(tab: &[u32], c: &mut Ctx, wg: &mut Wg, lays: &Lays, v: u32, lc: u32, aux: u32, kind: u32, ro: &Array<f32>, out: &mut Array<f32>, #[comptime] s: Shape) {
    let at = comptime!(s.lo_at());
    let rb = c.tb * s.sweep;
    let sb = rb + s.maxh;
    let cb = sb + s.maxh + 1;
    let l = (lc & 0xFFFFFF) as usize;
    let co = c.co as usize;
    let ct = c.ct as usize;
    let sgb = c.off_seg + (l * 2 + co) * 54;
    let mut which = 2u32;
    let mut ohb = 0usize;
    let mut thb = 0usize;
    let mut ns = 0usize;
    if l == 0 {
        which = 0u32;
        ns = lays.l0.ns as usize;
    } else if l as u32 == c.lh {
        which = 1u32;
        ns = lays.lh.ns as usize;
    } else {
        ohb = c.off_oh + tab[c.off_loff + (l * 2 + co) * 2] as usize * 2;
        thb = c.off_th + tab[c.off_loff + (l * 2 + ct) * 2 + 1] as usize * 5;
        ns = tab[sgb + 53] as usize;
    }
    let mut cf0 = 0.0f32;
    let mut cf1 = 0.0f32;
    let mut cf2 = 0.0f32;
    let mut cf3 = 0.0f32;
    if c.cached {
        let ci = (v - c.s0) as usize * 4;
        cf0 = wg.cf[ci];
        cf1 = wg.cf[ci + 1];
        cf2 = wg.cf[ci + 2];
        cf3 = wg.cf[ci + 3];
    } else {
        let ci = c.off_coef + (aux as usize * 2 + ct) * 4;
        cf0 = f32::reinterpret(tab[ci]);
        cf1 = f32::reinterpret(tab[ci + 1]);
        cf2 = f32::reinterpret(tab[ci + 2]);
        cf3 = f32::reinterpret(tab[ci + 3]);
    }
    if comptime!(s.nb == 1) {
        sync_cube();
    }
    let mut mine = 0.0f32;
    #[unroll]
    for q in 0..s.hpt {
        let j = c.lid + q * s.tg;
        if j < c.no {
            let x = ro[q];
            wg.w[rb + j] = x;
            let w0 = ow(tab, lays, which, ohb, j, q, 0usize);
            let ps = w0 & 0xFFFF;
            let c0 = w0 >> 16;
            if ps != NONE {
                wg.w[sb + ps as usize] = x;
                if comptime!(s.split) {
                    mine += x;
                }
            }
            if c0 != NONE {
                wg.w[cb + c0 as usize] = x;
                wg.w[cb + (ow(tab, lays, which, ohb, j, q, 1usize) & 0xFFFF) as usize] = x;
            }
        }
    }
    let sigma = split_unit(c, wg, sb, mine, s);
    let mut total = df_from(0.0f32);
    let mut k1 = 1usize;
    let mut pre = df_from(0.0f32);
    if comptime!(s.plane) {
        // The native Metal kernel's sweep: one chunk of the sorted row per plane, exclusive prefix by plane scans,
        // the chunk's total in t1; card segments one per plane at a time, each segment's total in the slot after it.
        let sg = c.lid / 32;
        let ln = c.lid % 32;
        k1 = (ns + s.nsg - 1) / s.nsg;
        {
            let a0 = sg * k1;
            let a1 = min(ns, a0 + k1);
            let mut carry = df_from(0.0f32);
            let mut b = a0;
            while b < a1 {
                let i = b + ln;
                let mut x = df_from(0.0f32);
                if i < a1 {
                    set(&mut x, split_at(wg.w[sb + i], sigma, s.split));
                }
                let ex = scan(cp(&x), s.split);
                if i < a1 {
                    put(&mut wg.w, sb + i, at, add(cp(&carry), ex, s.split), s.split);
                }
                let t = add(cp(&carry), reduce(cp(&x), s.split), s.split);
                set(&mut carry, t);
                b += 32;
            }
            if ln == 0 {
                put(&mut wg.t1, sg, s.tg, cp(&carry), s.split);
            }
        }
        #[unroll]
        for k in 0..s.ncb {
            let seg = sg + k * s.nsg;
            if seg < 52 {
                let (c0, c1n) = segb(tab, lays, which, sgb, seg, k);
                let c1 = c1n - 1;
                let mut carry = df_from(0.0f32);
                let mut b = c0;
                while b < c1 {
                    let i = b + ln;
                    let mut y = df_from(0.0f32);
                    if i < c1 {
                        set(&mut y, split_at(wg.w[cb + i], sigma, s.split));
                    }
                    let ex = scan(cp(&y), s.split);
                    if i < c1 {
                        put(&mut wg.w, cb + i, at, add(cp(&carry), ex, s.split), s.split);
                    }
                    let t = add(cp(&carry), reduce(cp(&y), s.split), s.split);
                    set(&mut carry, t);
                    b += 32;
                }
                if ln == 0 {
                    put(&mut wg.w, cb + c1, at, cp(&carry), s.split);
                }
            }
        }
        sync_cube();
        let mut stv = df_from(0.0f32);
        if ln < s.nsg {
            set(&mut stv, get(&wg.t1, ln, s.tg, s.split));
        }
        set(&mut pre, scan(cp(&stv), s.split));
        set(&mut total, reduce(cp(&stv), s.split));
    } else {
        k1 = max((ns + s.tg - 1) / s.tg, 1usize);
        {
            let a0 = min(c.lid * k1, ns);
            let a1 = min(a0 + k1, ns);
            let mut carry = df_from(0.0f32);
            for i in a0..a1 {
                let x = split_at(wg.w[sb + i], sigma, s.split);
                put(&mut wg.w, sb + i, at, cp(&carry), s.split);
                let t = add(cp(&carry), x, s.split);
                set(&mut carry, t);
            }
            put(&mut wg.t1, c.lid, s.tg, cp(&carry), s.split);
        }
        let mut j = c.lid;
        while j < s.nct {
            let sg = j / s.parts;
            let part = j % s.parts;
            let c0 = tab[sgb + sg] as usize;
            let c1 = tab[sgb + sg + 1] as usize - 1;
            let pl = (c1 - c0 + s.parts - 1) / s.parts;
            let a0 = min(c0 + part * pl, c1);
            let a1 = min(a0 + pl, c1);
            let mut carry = df_from(0.0f32);
            for i in a0..a1 {
                let x = split_at(wg.w[cb + i], sigma, s.split);
                put(&mut wg.w, cb + i, at, cp(&carry), s.split);
                let t = add(cp(&carry), x, s.split);
                set(&mut carry, t);
            }
            put(&mut wg.ctot, j, s.nct, cp(&carry), s.split);
            j += s.tg;
        }
        sync_cube();
        if c.lid < s.ng {
            let a0 = c.lid * 32;
            let a1 = min(a0 + 32, s.tg);
            let mut carry = df_from(0.0f32);
            for i in a0..a1 {
                let x = get(&wg.t1, i, s.tg, s.split);
                put(&mut wg.t1, i, s.tg, cp(&carry), s.split);
                let t = add(cp(&carry), x, s.split);
                set(&mut carry, t);
            }
            put(&mut wg.g, c.lid, s.ng, cp(&carry), s.split);
        }
        let mut j = c.lid;
        while j < s.nct {
            let sg = j / s.parts;
            let part = j % s.parts;
            let c0 = tab[sgb + sg] as usize;
            let c1 = tab[sgb + sg + 1] as usize - 1;
            let pl = (c1 - c0 + s.parts - 1) / s.parts;
            let a0 = min(c0 + part * pl, c1);
            let a1 = min(a0 + pl, c1);
            let mut off = df_from(0.0f32);
            for k in sg * s.parts..j {
                let t = add(cp(&off), get(&wg.ctot, k, s.nct, s.split), s.split);
                set(&mut off, t);
            }
            if part > 0 {
                for i in a0..a1 {
                    let x = get(&wg.w, cb + i, at, s.split);
                    put(&mut wg.w, cb + i, at, add(x, cp(&off), s.split), s.split);
                }
            }
            if part == s.parts - 1 {
                let x = get(&wg.ctot, j, s.nct, s.split);
                put(&mut wg.w, cb + c1, at, add(cp(&off), x, s.split), s.split);
            }
            j += s.tg;
        }
        sync_cube();
        for g in 0..s.ng {
            let t = add(cp(&total), get(&wg.g, g, s.ng, s.split), s.split);
            set(&mut total, t);
        }

    }
    let mut plo = Array::<f32>::new(s.hpt);
    let mut phi = Array::<f32>::new(s.hpt);
    let mut plo_lo = Array::<f32>::new(s.hpt);
    let mut phi_lo = Array::<f32>::new(s.hpt);
    if comptime!(s.plane) {
        #[unroll]
        for q in 0..s.hpt {
            let h = c.lid + q * s.tg;
            let mut klo = 0u32;
            let mut khi = 0u32;
            if h < c.nt && kind != FOLD {
                let t0 = tw(tab, lays, which, thb, h, q, 0usize);
                let lo = (t0 & 0xFFFF) as usize;
                let hi = (t0 >> 16) as usize;
                if lo < ns {
                    klo = (lo / k1) as u32;
                }
                if hi < ns {
                    khi = (hi / k1) as u32;
                }
            }
            plo[q] = plane_shuffle(pre.hi, klo);
            phi[q] = plane_shuffle(pre.hi, khi);
            if comptime!(s.split) {
                plo_lo[q] = plane_shuffle(pre.lo, klo);
                phi_lo[q] = plane_shuffle(pre.lo, khi);
            }
        }
    }
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut v = 0.0f32;
        if h < c.nt && value(cp(&total), s.split) != 0.0 {
            let t0 = tw(tab, lays, which, thb, h, q, 0usize);
            let t1 = tw(tab, lays, which, thb, h, q, 1usize);
            let t2 = tw(tab, lays, which, thb, h, q, 2usize);
            let t3 = tw(tab, lays, which, thb, h, q, 3usize);
            let t4 = tw(tab, lays, which, thb, h, q, 4usize);
            let lo = t0 & 0xFFFF;
            let hi = t0 >> 16;
            let ena = (t2 & 0xFFFF) as usize;
            let enb = (t3 >> 16) as usize;
            let same = i32::reinterpret(t4 << 16) >> 16;
            if kind == FOLD || lo != NONE {
                let mut back = df_from(0.0f32);
                if same >= 0 {
                    set(&mut back, split_at(wg.w[rb + same as usize], sigma, s.split));
                }
                let all = sub2(cp(&total), get(&wg.w, cb + ena, at, s.split), get(&wg.w, cb + enb, at, s.split), s.split);
                let matched = add(all, cp(&back), s.split);
                if kind == FOLD {
                    v = cf0 * value(cp(&matched), s.split);
                } else {
                    let lta = (t1 & 0xFFFF) as usize;
                    let lea = (t1 >> 16) as usize;
                    let ltb = (t2 >> 16) as usize;
                    let leb = (t3 & 0xFFFF) as usize;
                    let mut wlo = cp(&total);
                    let mut whi = cp(&total);
                    if comptime!(s.plane) {
                        // (the shuffles run below, outside the hand's branch, in uniform control flow)
                        if (lo as usize) < ns {
                            let mut off = df_from(plo[q]);
                            if comptime!(s.split) {
                                off.lo = plo_lo[q];
                            }
                            set(&mut wlo, add(get(&wg.w, sb + lo as usize, at, s.split), off, s.split));
                        }
                        if (hi as usize) < ns {
                            let mut off = df_from(phi[q]);
                            if comptime!(s.split) {
                                off.lo = phi_lo[q];
                            }
                            set(&mut whi, add(get(&wg.w, sb + hi as usize, at, s.split), off, s.split));
                        }
                    } else {
                        if (lo as usize) < ns {
                            set(&mut wlo, prefix_s(wg, sb, lo as usize, k1, s));
                        }
                        if (hi as usize) < ns {
                            set(&mut whi, prefix_s(wg, sb, hi as usize, k1, s));
                        }
                    }
                    let wv = sub2(cp(&wlo), get(&wg.w, cb + lta, at, s.split), get(&wg.w, cb + ltb, at, s.split), s.split);
                    let below = sub2(cp(&whi), get(&wg.w, cb + lea, at, s.split), get(&wg.w, cb + leb, at, s.split), s.split);
                    let upto = add(below, cp(&back), s.split);
                    v = payoff(cf1, cf2, cf3, wv, sub(cp(&matched), upto, s.split), cp(&matched), s.split);
                }
            }
        }
        out[q] = v;
    }
    if comptime!(s.nb == 2) {
        c.tb ^= 1;
    }
}
