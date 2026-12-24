//! The CubeCL kernel `pairs`: what the order of the two opponents' hands adds to a terminal's values when the payoff is
//! not chip EV (ICM, bounties, FGS). It runs after `term` / `term2` on the terminals of `Plan3::pair` and adds to their
//! value rows. The Metal twin is `pairs` in `gpu_multiway.metal`; the CPU's is `semi` and `folded_showdown`
//! (`multiway/showdown.rs`). Design: results/3way_icm_gpu_2026-12-24/README.md.
//!
//! For the traverser's hand h of strength s, b a hand of the first opponent j, c of the second, k (disjoint, both
//! avoiding h), the four masses of `gpu_multiway_plan::split_payoff` are
//!
//! ```text
//! ALL> = sum of rj(b) rk(c) over c < b,   ALL= over c = b,   LL> over c < b < h,   LL= over c = b < h
//! ALL> = sum_{b avoids h} rj(b) K<(b) - sum_{c touches h} rk(c) J>(c; h),    K<(b): k's mass below b avoiding b,
//!                                                                         J>(c; h): j's mass above c avoiding c and h
//! ```
//!
//! and the same with "=" for "<" and ">"; for LL, b runs over j's hands below h, so J> becomes j's mass strictly between c
//! and h. The first sum comes from prefix sums by card of rj K< and rj K= (as `term`'s of rj); the second runs over k's
//! hands holding a card of h, at most two per other card y, each O(1): J(c) avoiding c is stored per c, then the hands
//! holding h's other card go, and h itself and {y, that card}, taken out twice, come back.
//!
//! With bunching (`marg`; the marginal weights, `Plan3::mq`) every reach of an opponent above is its hand's reach times the
//! hand's weight on the terminal's board (`rd`, as in `term`), and what this kernel adds is multiplied by h's own weight and
//! the board's, which `term` has already put on the values it adds to: the CPU's `multiway::bunching::eval`.

use super::*;

/// Lanes of one prefix pass: 52 cards x 2 kinds, then 2 kinds x CHUNKS for every hand (card 52).
const PLANES: u32 = 104 + 2 * CHUNKS;

/// Exclusive prefix sums by card of two kinds of weights over the context's card segments, each segment followed by its
/// total (`term`'s phase A), into `tab[tb + (kind + 2 * second) * stride ..]`, the totals also into `ab[y * 4 + kind]`.
/// First pass: the reaches of j (kind 0) and k (kind 1), weights at `m0` and `m1` of `ptab`. Second: the per-hand values at `w0` and `w1` of the table, both
/// over j's segments (kinds 2 and 3).
#[cube]
#[allow(clippy::too_many_arguments)]
fn prefixes(
    tab: &mut [f32],
    ab: &mut Shared<[f32]>,
    cs: &mut Shared<[f32]>,
    reach: &[f32],
    seg: &[u32],
    sego: &[u32],
    seg0: u32,
    seg1: u32,
    w0: u32,
    w1: u32,
    ptab: &[f32],
    m0: u32,
    m1: u32,
    tb: u32,
    stride: u32,
    #[comptime] second: bool,
    #[comptime] df: bool,
    #[comptime] marg: bool,
) {
    let t = UNIT_POS_X;
    let tn = CUBE_DIM_X;
    let shift = comptime!(if second { 2u32 } else { 0u32 });
    let mut lane = t;
    while lane < PLANES {
        let mut y = lane % 52;
        let mut kd = lane / 52;
        let mut c = 0u32;
        if lane >= 104 {
            y = 52u32;
            kd = (lane - 104) / CHUNKS;
            c = (lane - 104) % CHUNKS;
        }
        let mut segoff = seg0;
        let mut w = w0;
        let mut m = m0;
        if kd == 1 {
            segoff = seg1;
            w = w1;
            m = m1;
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
        let pre = tb + (kd + shift) * stride + y;
        let mut run = rv(0.0f32);
        for q in q0..q1 {
            st(tab, pre + (q - first), acc_sum(Df { hi: run.hi, lo: run.lo }, df), df);
            let b = seg[q as usize] & 0xFFFF;
            if comptime!(second) {
                let x = ld(tab, w + b, df);
                acc_add(&mut run, x, df);
            } else {
                acc_add(&mut run, rv(rd(reach, ptab, w, m, b, marg)), df);
            }
        }
        let all = acc_sum(Df { hi: run.hi, lo: run.lo }, df);
        if y == 52 {
            sts(cs, kd * CHUNKS + c, Df { hi: all.hi, lo: all.lo }, df);
        } else {
            st(tab, pre + (s1 - first), Df { hi: all.hi, lo: all.lo }, df);
            sts(ab, y * 4 + kd + shift, all, df);
        }
        lane += tn;
    }
    sync_cube();
    // Each chunk of card 52 adds the mass of the chunks before it (by the unit that walked it); the last writes the total.
    let mut lane = t;
    while lane < PLANES {
        if lane >= 104 {
            let kd = (lane - 104) / CHUNKS;
            let c = (lane - 104) % CHUNKS;
            let mut segoff = seg0;
            if kd == 1 {
                segoff = seg1;
            }
            let first = sego[segoff as usize];
            let s0 = sego[(segoff + 52) as usize];
            let s1 = sego[(segoff + 53) as usize];
            let pre = tb + (kd + shift) * stride + 52;
            let mut run = rv(0.0f32);
            for i in 0..c {
                acc_add(&mut run, lds_mut(cs, kd * CHUNKS + i, df), df);
            }
            let before = acc_sum(Df { hi: run.hi, lo: run.lo }, df);
            for q in (s0 + (s1 - s0) * c / CHUNKS)..(s0 + (s1 - s0) * (c + 1) / CHUNKS) {
                let at = pre + (q - first);
                let x = ld(tab, at, df);
                st(tab, at, radd(x, Df { hi: before.hi, lo: before.lo }, df), df);
            }
            if c == CHUNKS - 1 {
                let all = radd(Df { hi: before.hi, lo: before.lo }, lds_mut(cs, kd * CHUNKS + c, df), df);
                st(tab, pre + (s1 - first), Df { hi: all.hi, lo: all.lo }, df);
                sts(ab, 208 + kd + shift, all, df);
            }
        }
        lane += tn;
    }
    sync_cube();
    sync_storage();
}

/// `lds` through a mutable borrow.
#[cube]
fn lds_mut(t: &mut Shared<[f32]>, at: u32, #[comptime] df: bool) -> Df {
    if comptime!(df) {
        Df { hi: t[(at * 2) as usize], lo: t[(at * 2 + 1) as usize] }
    } else {
        Df { hi: t[at as usize], lo: 0.0f32 }
    }
}

/// `x[52] - x[a] - x[b]` of a prefix table at the positions `r52`, `ra`, `rb`: the mass avoiding a hand's two cards
/// (short of the hand itself, taken out twice).
#[cube]
fn off(tab: &mut [f32], pre: u32, r52: u32, ra: u32, rb: u32, #[comptime] df: bool) -> Df {
    let all = ld(tab, pre + r52, df);
    let a = ld(tab, pre + ra, df);
    let b = ld(tab, pre + rb, df);
    rsub(rsub(all, a, df), b, df)
}

/// The same of the totals of kind `kd`.
#[cube]
fn off_tot(ab: &Shared<[f32]>, kd: u32, a: u32, b: u32, #[comptime] df: bool) -> Df {
    rsub(rsub(lds(ab, 208 + kd, df), lds(ab, a * 4 + kd, df), df), lds(ab, b * 4 + kd, df), df)
}

/// The combo index of two cards.
#[cube]
fn combo(a: u32, b: u32) -> u32 {
    let hi = max(a, b);
    let lo = min(a, b);
    hi * (hi - 1) / 2 + lo
}

/// `rd` of the hand with index `i` (0 for NO16).
#[cube]
fn reach_of(reach: &[f32], ptab: &[f32], at: u32, m: u32, i: u32, #[comptime] marg: bool) -> f32 {
    let mut r = 0.0f32;
    if i != NO16 {
        r = rd(reach, ptab, at, m, i, marg);
    }
    r
}

/// Values a slot's table holds: four prefix tables, four values per hand.
pub fn slot_values(tabg: u32, maxn: u32) -> usize {
    4 * (tabg as usize + 53) + 4 * maxn as usize
}

/// One cube per terminal of `tlist[lo .. lo + count)` (a range of `Plan3::pair[trav]`). `tabg`: entries per kind with
/// the totals (`Plan3::tabg` + 53), `mq0` where the bunching blocks start in `ptab` (after the pair weights), `maxn` the hands per player at most; tables and `rank` as for `term`.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn pairs(
    tlist: &[u32],
    tpay: &[u32],
    tctx: &[u32],
    rr: &[u32],
    nz: &[u32],
    nzi: &[u32],
    reach: &[f32],
    val: &mut [f32],
    vs: &[u32],
    ptab: &[f32],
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
    maxn: u32,
    snap: f32,
    mq0: u32,
    #[comptime] df: bool,
    #[comptime] marg: bool,
) {
    let mut ab = Shared::<[f32]>::new_slice(comptime!(if df { 424usize } else { 212usize }));
    let mut cs = Shared::<[f32]>::new_slice(comptime!(if df { 128usize } else { 64usize }));
    let t = UNIT_POS_X;
    let tn = CUBE_DIM_X;
    let tg = cube_lin();
    let ti = lo + tg;
    let v = tlist[ti as usize];
    // Uniform over the cube. A dead terminal's row is 0 already.
    if alive(nz, nzi, v, trav) {
        let mut j = 0u32;
        if trav == 0 {
            j = 1u32;
        }
        let mut k = 2u32;
        if trav == 2 {
            k = 1u32;
        }
        let ni = np(trav, n0, n1, n2);
        let nj = np(j, n0, n1, n2);
        let nk = np(k, n0, n1, n2);
        let out = vs[v as usize];
        // The river context, and with bunching the board's block in the high half (as `term` reads it).
        let cxw = tctx[ti as usize];
        let cx = cxw & 0xFFFF;
        let ci = (cx * 3 + trav) * 4;
        let cj = (cx * 3 + j) * 4;
        let ck = (cx * 3 + k) * 4;
        let rj = rr[(v * 3 + j) as usize];
        let rk = rr[(v * 3 + k) as usize];
        let hoi = hoff(trav, n0, n1);
        let hoj = hoff(j, n0, n1);
        let hok = hoff(k, n0, n1);
        let nall = n0 + n1 + n2;
        let mw = mq0 + (cxw >> 16) * (nall + 1);
        let wj = mw + hoj;
        let wk = mw + hok;
        let cidj = j * 1326;
        let cidk = k * 1326;
        let str0 = cx * 1326;
        let gi = ctxs[ci as usize];
        let gj = ctxs[cj as usize];
        let gk = ctxs[ck as usize];
        let rkj = ctxs[(cj + 1) as usize];
        let rkk = ctxs[(ck + 1) as usize];
        let hgi = ctxs[(ci + 2) as usize];
        let hgj = ctxs[(cj + 2) as usize];
        let hgk = ctxs[(ck + 2) as usize];
        let segj = ctxs[(cj + 3) as usize];
        let segk = ctxs[(ck + 3) as usize];
        // The slot: prefix sums of rj, rk, rj K<, rj K=; then per hand b of j those two, per hand c of k J> and J=.
        let tb = tg * (tabg * 4 + maxn * 4);
        let hlt = tb + tabg * 4;
        let heq = hlt + maxn;
        let hgt = heq + maxn;
        let hje = hgt + maxn;
        prefixes(tab, &mut ab, &mut cs, reach, seg, sego, segj, segk, rj, rk, ptab, wj, wk, tb, tabg, false, df, marg);
        let mut b = t;
        while b < nj {
            let w = rd(reach, ptab, rj, wj, b, marg);
            let mut lt = rv(0.0f32);
            let mut eq = rv(0.0f32);
            if w != 0.0f32 {
                let cb = hcombo[(hoj + b) as usize];
                let bc = cc[cb as usize];
                let at = rkk + (gstr[(gj + hg[(hgj + b) as usize]) as usize] >> 16) * 53;
                let r52 = rank[(at + 52) as usize];
                let r1 = rank[(at + (bc & 0xFF)) as usize];
                let r2 = rank[(at + (bc >> 8)) as usize];
                let below = off(tab, tb + tabg, r52 & 0xFFFF, r1 & 0xFFFF, r2 & 0xFFFF, df);
                let upto = off(tab, tb + tabg, r52 >> 16, r1 >> 16, r2 >> 16, df);
                let own = reach_of(reach, ptab, rk, wk, cidx[(cidk + cb) as usize], marg);
                let tied = radd(rsub(upto, Df { hi: below.hi, lo: below.lo }, df), rv(own), df);
                put(&mut lt, rmulf(below, w, df));
                put(&mut eq, rmulf(tied, w, df));
            }
            st(tab, hlt + b, lt, df);
            st(tab, heq + b, eq, df);
            b += tn;
        }
        let mut c = t;
        while c < nk {
            if reach[(rk + c) as usize] != 0.0f32 {
                let ch = hcombo[(hok + c) as usize];
                let hc = cc[ch as usize];
                let c1 = hc & 0xFF;
                let c2 = hc >> 8;
                let at = rkj + (gstr[(gk + hg[(hgk + c) as usize]) as usize] >> 16) * 53;
                let r52 = rank[(at + 52) as usize];
                let r1 = rank[(at + c1) as usize];
                let r2 = rank[(at + c2) as usize];
                let below = off(tab, tb, r52 & 0xFFFF, r1 & 0xFFFF, r2 & 0xFFFF, df);
                let upto = off(tab, tb, r52 >> 16, r1 >> 16, r2 >> 16, df);
                let own = reach_of(reach, ptab, rj, wj, cidx[(cidj + ch) as usize], marg);
                let above = rsub(off_tot(&ab, 0u32, c1, c2, df), Df { hi: upto.hi, lo: upto.lo }, df);
                let tied = radd(rsub(upto, below, df), rv(own), df);
                st(tab, hgt + c, above, df);
                st(tab, hje + c, tied, df);
            }
            c += tn;
        }
        sync_storage();
        prefixes(tab, &mut ab, &mut cs, reach, seg, sego, segj, segj, hlt, heq, ptab, wj, wk, tb, tabg, true, df, marg);
        let p0 = (tpay[ti as usize] * 3 + trav) * 5;
        let lg = ptab[p0 as usize];
        let le = ptab[(p0 + 1) as usize];
        let ag = ptab[(p0 + 2) as usize];
        let ae = ptab[(p0 + 3) as usize];
        let tol = snap * ptab[(p0 + 4) as usize] * fv(lds(&ab, 208u32, df), df) * fv(lds(&ab, 209u32, df), df);
        let mut h = t;
        while h < ni {
            let ch = hcombo[(hoi + h) as usize];
            let hc = cc[ch as usize];
            let h1 = hc & 0xFF;
            let h2 = hc >> 8;
            let sr = gstr[(gi + hg[(hgi + h) as usize]) as usize];
            let s = sr & 0xFFFF;
            let rj0 = rkj + (sr >> 16) * 53;
            let r52 = rank[(rj0 + 52) as usize];
            let r1 = rank[(rj0 + h1) as usize];
            let r2 = rank[(rj0 + h2) as usize];
            let jh = cidx[(cidj + ch) as usize];
            let rjh = reach_of(reach, ptab, rj, wj, jh, marg);
            let rkh = reach_of(reach, ptab, rk, wk, cidx[(cidk + ch) as usize], marg);
            // The sums over b with K(b) that do not see h's cards: every b avoiding h, and those below h.
            let q2 = tb + tabg * 2;
            let q3 = tb + tabg * 3;
            let mut gt = off_tot(&ab, 2u32, h1, h2, df);
            let mut eq = off_tot(&ab, 3u32, h1, h2, df);
            if jh != NO16 {
                let x = radd(Df { hi: gt.hi, lo: gt.lo }, ld(tab, hlt + jh, df), df);
                put(&mut gt, x);
                let x = radd(Df { hi: eq.hi, lo: eq.lo }, ld(tab, heq + jh, df), df);
                put(&mut eq, x);
            }
            let lgt = off(tab, q2, r52 & 0xFFFF, r1 & 0xFFFF, r2 & 0xFFFF, df);
            let leq = off(tab, q3, r52 & 0xFFFF, r1 & 0xFFFF, r2 & 0xFFFF, df);
            // j's mass at h's strength and above, avoiding h.
            let below = off(tab, tb, r52 & 0xFFFF, r1 & 0xFFFF, r2 & 0xFFFF, df);
            let upto = off(tab, tb, r52 >> 16, r1 >> 16, r2 >> 16, df);
            let totj = off_tot(&ab, 0u32, h1, h2, df);
            // c = h: b above h, b tied with h.
            if rkh != 0.0f32 {
                let above = rsub(Df { hi: totj.hi, lo: totj.lo }, Df { hi: upto.hi, lo: upto.lo }, df);
                let tied = radd(rsub(Df { hi: upto.hi, lo: upto.lo }, Df { hi: below.hi, lo: below.lo }, df), rv(rjh), df);
                let x = rsub(Df { hi: gt.hi, lo: gt.lo }, rmulf(above, rkh, df), df);
                put(&mut gt, x);
                let x = rsub(Df { hi: eq.hi, lo: eq.lo }, rmulf(tied, rkh, df), df);
                put(&mut eq, x);
            }
            let base = radd(rsub(totj, below, df), rv(rjh), df);
            // c = {hi, y}, hi a card of h, ho the other: j's hands avoiding c, less those holding ho, plus h and
            // q = {y, ho}, taken out twice.
            let mut sum = rv(0.0f32);
            for y in 0..52u32 {
                let aky = lds(&ab, y * 4 + 1, df);
                if y != h1 && y != h2 && aky.hi != 0.0f32 {
                    let c1 = combo(y, h1);
                    let c2 = combo(y, h2);
                    let k1 = cidx[(cidk + c1) as usize];
                    let k2 = cidx[(cidk + c2) as usize];
                    let w1 = reach_of(reach, ptab, rk, wk, k1, marg);
                    let w2 = reach_of(reach, ptab, rk, wk, k2, marg);
                    if w1 != 0.0f32 || w2 != 0.0f32 {
                        let atl = tb + (rank[(rj0 + y) as usize] & 0xFFFF);
                        let gey = rsub(lds(&ab, y * 4, df), ld(tab, atl, df), df);
                        #[unroll]
                        for e in 0..2u32 {
                            let mut w = w1;
                            let mut kq = k1;
                            let mut cq = c1;
                            let mut q = c2;
                            let mut ho = h2;
                            if comptime!(e == 1) {
                                w = w2;
                                kq = k2;
                                cq = c2;
                                q = c1;
                                ho = h1;
                            }
                            if w != 0.0f32 {
                                let sc = cstr[(str0 + cq) as usize];
                                let sq = cstr[(str0 + q) as usize];
                                let rjq = reach_of(reach, ptab, rj, wj, cidx[(cidj + q) as usize], marg);
                                let r = rank[(rkj + (gstr[(gk + hg[(hgk + kq) as usize]) as usize] >> 16) * 53 + ho) as usize];
                                let lo2 = ld(tab, tb + (r & 0xFFFF), df);
                                let up2 = ld(tab, tb + (r >> 16), df);
                                // j's h and q above c, tied with c, at least as strong as h.
                                let mut a1 = 0.0f32;
                                let mut e1 = 0.0f32;
                                if s > sc {
                                    a1 = rjh;
                                } else if s == sc {
                                    e1 = rjh;
                                }
                                let mut a2 = 0.0f32;
                                let mut e2 = 0.0f32;
                                if sq > sc {
                                    a2 = rjq;
                                } else if sq == sc {
                                    e2 = rjq;
                                }
                                let hold = rsub(lds(&ab, ho * 4, df), Df { hi: up2.hi, lo: up2.lo }, df);
                                let pgt = radd(rsub(ld(tab, hgt + kq, df), hold, df), radd(rv(a1), rv(a2), df), df);
                                let tied = rsub(up2, lo2, df);
                                let peq = radd(rsub(ld(tab, hje + kq, df), tied, df), radd(rv(e1), rv(e2), df), df);
                                let mut x = radd(rmulf(Df { hi: pgt.hi, lo: pgt.lo }, ag, df), rmulf(Df { hi: peq.hi, lo: peq.lo }, ae, df), df);
                                if sc < s {
                                    // b strictly between c and h: above c less at least h's strength.
                                    let mut g = 0.0f32;
                                    if sq >= s {
                                        g = rjq;
                                    }
                                    let pge = radd(rsub(Df { hi: base.hi, lo: base.lo }, Df { hi: gey.hi, lo: gey.lo }, df), rv(g), df);
                                    let z = radd(rmulf(rsub(pgt, pge, df), lg, df), rmulf(peq, le, df), df);
                                    let nx = radd(Df { hi: x.hi, lo: x.lo }, z, df);
                                    put(&mut x, nx);
                                }
                                acc_add(&mut sum, rmulf(x, w, df), df);
                            }
                        }
                    }
                }
            }
            let all = radd(rmulf(gt, ag, df), rmulf(eq, ae, df), df);
            let ll = radd(rmulf(lgt, lg, df), rmulf(leq, le, df), df);
            let mut add = rsub(radd(all, ll, df), acc_sum(sum, df), df);
            let mut tol = tol;
            if comptime!(marg) {
                let own = ptab[(mw + hoi + h) as usize];
                let board = ptab[(mw + nall) as usize];
                let x = rmulf(rmulf(Df { hi: add.hi, lo: add.lo }, own, df), board, df);
                put(&mut add, x);
                tol *= own * board;
            }
            let val0 = fv(radd(add, rv(val[(out + h) as usize]), df), df);
            let mut o = val0;
            if f32::abs(val0) <= tol {
                o = 0.0f32;
            }
            val[(out + h) as usize] = o;
            h += tn;
        }
    }
}

/// `gpu_multiway_pays`' checks on every CubeCL runtime built. `THETA_GPU3_DF=0` (software Vulkan): compensated f32, whose
/// bars are looser.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu_multiway_check::{check_twins, state_bits, TermEval};
    use crate::gpu_multiway_pays::*;

    fn clients() -> Vec<(&'static str, Client)> {
        let mut v = test_clients();
        v.retain(|(n, c)| match if df_off() { None } else { crate::gpu_df_cube::df_refusal(c) } {
            None => true,
            Some(why) => {
                eprintln!("CubeCL {n}: refused by the 3-way solver, skipped: {}", why.lines().next().unwrap_or(""));
                false
            }
        });
        v
    }

    fn bar() -> f64 {
        if df_off() { 3e-5 } else { 1e-6 }
    }

    #[test]
    fn gpu3_cubecl_pairs_terminals_match_the_cpu() {
        for (rt, c) in clients() {
            check_pair_terminals(&format!("cubecl-{rt}"), bar(), &|g| -> Box<dyn TermEval> { Box::new(GpuMultiwayCubecl::new(c.clone(), g).unwrap()) });
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_planted_faults_are_caught() {
        for (rt, c) in clients() {
            check_planted_faults(&format!("cubecl-{rt}"), bar(), &|g, p| -> Box<dyn TermEval> { Box::new(GpuMultiwayCubecl::from_plan(c.clone(), g, p).unwrap()) });
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_rivers_match_the_cpu() {
        for (rt, c) in clients() {
            check_pair_solves(&format!("cubecl-{rt}"), &RIVERS, &move |g, it| solve_to(c.clone(), g, it));
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_streets_match_the_cpu() {
        for (rt, c) in clients() {
            check_pair_solves(&format!("cubecl-{rt}"), &STREETS, &move |g, it| solve_to(c.clone(), g, it));
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_steps_match_the_cpu() {
        for (rt, c) in clients() {
            check_pair_steps(&format!("cubecl-{rt}"), if df_off() { 1e-3 } else { 1e-4 }, &STEPS, &move |g, it| solve_to(c.clone(), g, it));
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_bunching_steps_match_the_cpu() {
        for (rt, c) in clients() {
            check_pair_steps(&format!("cubecl-{rt}"), if df_off() { 1e-3 } else { 1e-4 }, &BUNCHED_STEPS, &|g, it| solve_to(c.clone(), g, it));
            check_16_bit_bunching(&format!("cubecl-{rt}"), &move |g, it| solve_to(c.clone(), g, it));
        }
    }

    /// A big tree's pair terminals take several launches (`pair_slots`): the same bits as in one.
    #[test]
    fn gpu3_cubecl_pairs_in_batches_give_the_same_bits() {
        for (rt, c) in clients() {
            let solve = |slots: Option<u32>| {
                let mut g = turn_mtt().game(false);
                let mut s = GpuMultiwayCubecl::with_options(c.clone(), &g, !df_off()).unwrap();
                assert!(s.pair_slots > 7, "{rt}: {} tables", s.pair_slots);
                s.pair_slots = slots.unwrap_or(s.pair_slots);
                s.iterate(3).unwrap();
                s.write_back(&mut g).unwrap();
                state_bits(&g)
            };
            let whole = solve(None);
            for slots in [1, 7] {
                assert!(solve(Some(slots)) == whole, "{rt}: {slots} tables in flight change the answer");
            }
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_bunching_matches_the_cpu() {
        for (rt, c) in clients() {
            let c2 = c.clone();
            check_pair_bunching(
                &format!("cubecl-{rt}"),
                bar(),
                &|g| -> Box<dyn TermEval> { Box::new(GpuMultiwayCubecl::new(c.clone(), g).unwrap()) },
                &move |g, it| solve_to(c2.clone(), g, it),
            );
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_planted_weights_are_caught() {
        for (rt, c) in clients() {
            check_planted_weights(&format!("cubecl-{rt}"), bar(), &|g, p| -> Box<dyn TermEval> { Box::new(GpuMultiwayCubecl::from_plan(c.clone(), g, p).unwrap()) });
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_bunching_solves_match_the_cpu() {
        for (rt, c) in clients() {
            check_pair_bunching_solves(&format!("cubecl-{rt}"), &move |g, it| solve_to(c.clone(), g, it));
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_suit_twins() {
        for (rt, c) in clients() {
            check_twins(&format!("turn_iso_icm_net cubecl-{rt}"), turn_iso_icm_net, 40, false, &move |g, it| solve_to(c.clone(), g, it), if df_off() { 1e-2 } else { 1e-4 }, 0.2);
        }
    }

    #[test]
    fn gpu3_cubecl_pairs_values_match_the_cpus() {
        for (rt, c) in clients() {
            check_pair_values(&format!("cubecl-{rt}"), &move |g| Box::new(GpuMultiwayCubecl::new(c.clone(), g).unwrap()));
        }
    }
}
