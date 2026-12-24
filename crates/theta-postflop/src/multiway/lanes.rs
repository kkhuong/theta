//! Several 3-player terminals of one river board in one sweep, one per SIMD lane: `K` terminals with the same kernel
//! (`showdown::Route`), traverser and opponents, which differ in the opponents' reaches and the payoff. Each lane
//! does the f64 operations of `Terminal::two_way` / `Terminal::sweep_u` in the same order, so it has the same bits as
//! its own call (test `lanes_give_the_single_bits`). A single sweep cannot use a vector register: its sums depend on
//! each other, and each of a hand's ~12 row entries waits for the last.
//!
//! What the scalar kernels skip per terminal (an opponent's hand without reach) is here skipped only when no lane
//! has reach; a lane without it adds +-0, which changes no sum but the sign of a zero, and no zero's sign shows: the
//! kernels only add and multiply, and a value of zero leaves through `snap` as +0.0.
//!
//! Safe code only.

use super::showdown::{combo_cards_table, combo_table, SNAP};
use crate::simd::v::{add, mul, sub, wide, V};

/// What the terminals of one call share: a river's (or, for folds, any board's) tables and the traverser.
#[derive(Clone, Copy)]
pub(super) struct Board<'a> {
    pub hands: &'a [Vec<u16>],
    /// Strength of every combo; all 0 for a fold.
    pub strength: &'a [u16],
    /// Each player's hands sorted by strength.
    pub order: &'a [Vec<u32>],
    pub trav: usize,
}

/// `showdown::DeadRows` and `SameCombo` with `K` reaches per entry: per card, the hands holding it that have reach in
/// some lane (the other card, the reaches, the other opponent's reaches of the same combo, the combo's strength).
struct Rows<const K: usize> {
    len: [u8; 52],
    y: [[u8; 52]; 52],
    s: [[u16; 52]; 52],
    r: [[[f32; K]; 52]; 52],
    same: [[[f32; K]; 52]; 52],
}

/// One thread's buffers for `K` lanes. `rj` / `rk` / `wt` are zero between calls, by combo.
pub(super) struct Scratch<const K: usize> {
    rj: Vec<V<K>>,
    rk: Vec<V<K>>,
    wt: Vec<V<K>>,
    tj: Vec<u32>,
    tk: Vec<u32>,
    jrow: Box<Rows<K>>,
    krow: Box<Rows<K>>,
}

impl<const K: usize> Scratch<K> {
    pub(super) fn new() -> Scratch<K> {
        let rows = || Box::new(Rows { len: [0; 52], y: [[0; 52]; 52], s: [[0; 52]; 52], r: [[[0.0; K]; 52]; 52], same: [[[0.0; K]; 52]; 52] });
        let combos = || vec![[0.0; K]; 1326];
        Scratch { rj: combos(), rk: combos(), wt: combos(), tj: vec![], tk: vec![], jrow: rows(), krow: rows() }
    }
}

#[inline(always)]
fn dead<const K: usize>(r: &[f32; K]) -> bool {
    r.iter().all(|&x| x == 0.0)
}

#[inline(always)]
fn neg<const K: usize>(a: V<K>, b: V<K>, c: V<K>) -> V<K> {
    sub(sub(a, b), c)
}

/// `x` to the card sums of combo cards `(a, b)` and the total.
#[inline(always)]
fn put<const K: usize>(acc: &mut [V<K>; 53], (a, b): (u8, u8), x: V<K>) {
    for y in [a as usize, b as usize, 52] {
        acc[y] = add(acc[y], x);
    }
}

#[inline(always)]
fn snapped<const K: usize>(v: V<K>, tol: V<K>) -> [f32; K] {
    std::array::from_fn(|k| if v[k].abs() <= tol[k] { 0.0 } else { v[k] as f32 })
}

/// The positions of `hands` in strength order that some lane reaches.
fn live<const K: usize>(order: &[u32], reach: &[[f32; K]], out: &mut Vec<u32>) {
    out.clear();
    out.extend(order.iter().copied().filter(|&i| !dead(&reach[i as usize])));
}

/// `Terminal::two_way`: `reach_l` / `reach_d` are the live and the other opponent's reaches (`[hand][lane]`), `om[c]`
/// the lanes' payoffs by class, `flat` whether they are constant (in every lane), and `out[hand][lane]` the values.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn two_way<const K: usize>(b: &Board<'_>, sc: &mut Scratch<K>, (l, reach_l): (usize, &[[f32; K]]), (d, reach_d): (usize, &[[f32; K]]), om: [V<K>; 3], flat: bool, out: &mut [[f32; K]]) {
    let cc = combo_cards_table();
    let st = |c: usize| b.strength[c];
    let Scratch { rj: rl, rk: rd, wt, tj: tl, jrow: rows, .. } = sc;
    let mut ad = [[0.0; K]; 53];
    for (&c, r) in b.hands[d].iter().zip(reach_d) {
        if dead(r) {
            continue;
        }
        let r = wide(r);
        rd[c as usize] = r;
        put(&mut ad, cc[c as usize], r);
    }
    let (mut lm, mut lt) = ([[0.0; K]; 53], [[0.0; K]; 53]);
    let mut ltot = [0.0; K];
    for (&c, r) in b.hands[l].iter().zip(reach_l) {
        if dead(r) {
            continue;
        }
        let r = wide(r);
        let (x, y) = cc[c as usize];
        let t = sub(add(ad[x as usize], ad[y as usize]), rd[c as usize]);
        rl[c as usize] = r;
        wt[c as usize] = mul(r, t);
        ltot = add(ltot, r);
        put(&mut lm, (x, y), mul(om[2], r));
        put(&mut lt, (x, y), mul(mul(om[2], r), t));
    }
    let tol: V<K> = std::array::from_fn(|k| SNAP * om.iter().fold(0f64, |m, x| m.max(x[k].abs())) * ltot[k] * ad[52][k]);
    rows.len = [0; 52];
    for (&c, r) in b.hands[d].iter().zip(reach_d) {
        if dead(r) {
            continue;
        }
        let (x, y) = cc[c as usize];
        for (x, y) in [(x as usize, y), (y as usize, x)] {
            let n = rows.len[x] as usize;
            rows.y[x][n] = y;
            rows.s[x][n] = st(c as usize);
            rows.r[x][n] = *r;
            rows.same[x][n] = rl[c as usize].map(|x| x as f32);
            rows.len[x] += 1;
        }
    }
    {
        let (rl, rd, wt): (&[V<K>], &[V<K>], &[V<K>]) = (rl, rd, wt);
        let rows = TwoWay { ad: &ad, rd, rl, wt, rows, strength: b.strength, om, tol };
        let hands = &b.hands[b.trav];
        if flat {
            for (o, &ch) in out.iter_mut().zip(hands.iter()) {
                *o = rows.value::<true>(ch as usize, 0, &lm, &lt);
            }
        } else {
            live(&b.order[l], reach_l, tl);
            let ti = &b.order[b.trav];
            let lh = &b.hands[l];
            let shift = |lm: &mut [V<K>; 53], lt: &mut [V<K>; 53], c: usize, old: usize, new: usize| {
                let dm = sub(om[new], om[old]);
                put(lm, cc[c], mul(dm, rl[c]));
                put(lt, cc[c], mul(dm, wt[c]));
            };
            let at = |i: usize| lh[tl[i] as usize] as usize;
            let (mut pl, mut pe) = (0usize, 0usize);
            for group in ti.chunk_by(|&x, &y| st(hands[x as usize] as usize) == st(hands[y as usize] as usize)) {
                let s = st(hands[group[0] as usize] as usize);
                while pl < tl.len() && st(at(pl)) < s {
                    shift(&mut lm, &mut lt, at(pl), if pl < pe { 1 } else { 2 }, 0);
                    pl += 1;
                }
                pe = pl;
                while pe < tl.len() && st(at(pe)) == s {
                    shift(&mut lm, &mut lt, at(pe), 2, 1);
                    pe += 1;
                }
                for &h in group {
                    out[h as usize] = rows.value::<false>(hands[h as usize] as usize, s, &lm, &lt);
                }
            }
        }
    }
    for &c in b.hands[l].iter() {
        rl[c as usize] = [0.0; K];
        wt[c as usize] = [0.0; K];
    }
    for &c in b.hands[d].iter() {
        rd[c as usize] = [0.0; K];
    }
}

/// `showdown::TwoWayRows`.
struct TwoWay<'a, const K: usize> {
    ad: &'a [V<K>; 53],
    rd: &'a [V<K>],
    rl: &'a [V<K>],
    wt: &'a [V<K>],
    rows: &'a Rows<K>,
    strength: &'a [u16],
    om: [V<K>; 3],
    tol: V<K>,
}

/// Class of strength `x` against `s`: 0 weaker, 1 tied, 2 stronger.
#[inline(always)]
fn cls(x: u16, s: u16) -> usize {
    (x >= s) as usize + (x > s) as usize
}

impl<const K: usize> TwoWay<'_, K> {
    #[inline(always)]
    fn value<const FLAT: bool>(&self, ch: usize, s: u16, lm: &[V<K>; 53], lt: &[V<K>; 53]) -> [f32; K] {
        let ct = combo_table();
        let &TwoWay { ad, rd, rl, wt, rows, om, .. } = self;
        let (h1, h2) = combo_cards_table()[ch];
        let (h1, h2) = (h1 as usize, h2 as usize);
        let kh = add(neg(ad[52], ad[h1], ad[h2]), rd[ch]);
        let m = add(neg(lm[52], lm[h1], lm[h2]), mul(om[1], rl[ch]));
        let t = add(neg(lt[52], lt[h1], lt[h2]), mul(om[1], wt[ch]));
        let mut v = sub(mul(kh, m), t);
        for (hi, ho) in [(h1, h2), (h2, h1)] {
            let n = rows.len[hi] as usize;
            let row = rows.y[hi][..n].iter().zip(&rows.s[hi][..n]).zip(rows.r[hi][..n].iter().zip(&rows.same[hi][..n]));
            for ((&y, &sc), (r, same)) in row {
                let y = y as usize;
                if y == ho {
                    continue;
                }
                let q = ct[y][ho] as usize;
                let own = mul(if FLAT { om[2] } else { om[cls(sc, s)] }, wide(same));
                let other = mul(if FLAT { om[2] } else { om[cls(self.strength[q], s)] }, rl[q]);
                v = add(v, mul(wide(r), neg(lm[y], own, other)));
            }
        }
        snapped(v, self.tol)
    }
}

/// `Terminal::sweep_u`: the reaches of the opponents `j` and `k` (`[hand][lane]`), `u[a][c]` the lanes' payoffs by
/// the classes of j's and k's hands, `out[hand][lane]` the values.
#[inline(never)]
pub(super) fn sweep_u<const K: usize>(b: &Board<'_>, sc: &mut Scratch<K>, (j, reach_j): (usize, &[[f32; K]]), (k, reach_k): (usize, &[[f32; K]]), u: &[[V<K>; 3]; 3], out: &mut [[f32; K]]) {
    let cc = combo_cards_table();
    let ct = combo_table();
    let st = |c: usize| b.strength[c];
    let Scratch { rj, rk, tj, tk, jrow, krow, .. } = sc;
    live(&b.order[j], reach_j, tj);
    live(&b.order[k], reach_k, tk);
    let ti = &b.order[b.trav];
    let (mut jt, mut kt) = ([[0.0; K]; 53], [[0.0; K]; 53]);
    for (p, list, reach, dense, rows, tot) in [(j, &*tj, reach_j, &mut *rj, &mut **jrow, &mut jt), (k, &*tk, reach_k, &mut *rk, &mut **krow, &mut kt)] {
        rows.len = [0; 52];
        for &i in list {
            let c = b.hands[p][i as usize] as usize;
            let r = reach[i as usize];
            dense[c] = wide(&r);
            put(tot, cc[c], wide(&r));
            let (x, y) = cc[c];
            for (x, y) in [(x as usize, y), (y as usize, x)] {
                let n = rows.len[x] as usize;
                rows.y[x][n] = y;
                rows.s[x][n] = st(c);
                rows.r[x][n] = r;
                rows.len[x] += 1;
            }
        }
    }
    for (rows, other) in [(&mut **jrow, &*rk), (&mut **krow, &*rj)] {
        for x in 0..52 {
            for i in 0..rows.len[x] as usize {
                rows.same[x][i] = other[ct[x][rows.y[x][i] as usize] as usize].map(|x| x as f32);
            }
        }
    }
    {
        let (rj, rk, jrow, krow): (&[V<K>], &[V<K>], &Rows<K>, &Rows<K>) = (rj, rk, jrow, krow);
        let mut psi = [[[0.0; K]; 53]; 3];
        let mut phi = [[[0.0; K]; 53]; 3];
        for y in 0..52 {
            for a in 0..3 {
                psi[a][y] = mul(u[a][2], kt[y]);
                phi[a][y] = mul(u[2][a], jt[y]);
            }
        }
        let mut diag = [0.0; K];
        for &i in tj.iter() {
            let c = b.hands[j][i as usize] as usize;
            diag = add(diag, mul(rj[c], rk[c]));
        }
        diag = mul(diag, u[2][2]);
        let jmove = |phi: &mut [[V<K>; 53]; 3], diag: &mut V<K>, c: usize, old: usize, new: usize| {
            let (x, y) = cc[c];
            for z in 0..3 {
                let d = mul(rj[c], sub(u[new][z], u[old][z]));
                phi[z][x as usize] = add(phi[z][x as usize], d);
                phi[z][y as usize] = add(phi[z][y as usize], d);
            }
            *diag = add(*diag, mul(mul(rj[c], rk[c]), sub(u[new][old], u[old][old])));
        };
        let kmove = |psi: &mut [[V<K>; 53]; 3], diag: &mut V<K>, c: usize, old: usize, new: usize| {
            let (x, y) = cc[c];
            for z in 0..3 {
                let d = mul(rk[c], sub(u[z][new], u[z][old]));
                psi[z][x as usize] = add(psi[z][x as usize], d);
                psi[z][y as usize] = add(psi[z][y as usize], d);
            }
            *diag = add(*diag, mul(mul(rj[c], rk[c]), sub(u[new][new], u[new][old])));
        };
        let (mut jl, mut kl) = ([[0.0; K]; 53], [[0.0; K]; 53]);
        let (mut jpl, mut jpe, mut kpl, mut kpe) = (0usize, 0usize, 0usize, 0usize);
        let hands = &b.hands[b.trav];
        let jat = |i: usize| b.hands[j][tj[i] as usize] as usize;
        let kat = |i: usize| b.hands[k][tk[i] as usize] as usize;
        let tol: V<K> = std::array::from_fn(|q| SNAP * u.iter().flatten().fold(0f64, |m, x| m.max(x[q].abs())) * jt[52][q] * kt[52][q]);
        let (mut jg, mut kg, mut sw) = ([[0.0; K]; 53], [[0.0; K]; 53], [0.0; K]);
        let mut last = (usize::MAX, 0, 0, 0);
        for group in ti.chunk_by(|&x, &y| st(hands[x as usize] as usize) == st(hands[y as usize] as usize)) {
            let s = st(hands[group[0] as usize] as usize);
            while jpl < tj.len() && st(jat(jpl)) < s {
                let c = jat(jpl);
                jmove(&mut phi, &mut diag, c, if jpl < jpe { 1 } else { 2 }, 0);
                put(&mut jl, cc[c], rj[c]);
                jpl += 1;
            }
            let mut je = [[0.0; K]; 53];
            jpe = jpl;
            while jpe < tj.len() && st(jat(jpe)) == s {
                let c = jat(jpe);
                jmove(&mut phi, &mut diag, c, 2, 1);
                put(&mut je, cc[c], rj[c]);
                jpe += 1;
            }
            while kpl < tk.len() && st(kat(kpl)) < s {
                let c = kat(kpl);
                kmove(&mut psi, &mut diag, c, if kpl < kpe { 1 } else { 2 }, 0);
                put(&mut kl, cc[c], rk[c]);
                kpl += 1;
            }
            let mut ke = [[0.0; K]; 53];
            kpe = kpl;
            while kpe < tk.len() && st(kat(kpe)) == s {
                let c = kat(kpe);
                kmove(&mut psi, &mut diag, c, 2, 1);
                put(&mut ke, cc[c], rk[c]);
                kpe += 1;
            }
            // As in `sweep_u`: a group's sums stand while no opponent hand changes class.
            let at = (jpl, jpe, kpl, kpe);
            if at != last {
                last = at;
                sw = [0.0; K];
                for y in 0..53 {
                    jg[y] = neg(jt[y], jl[y], je[y]);
                    kg[y] = neg(kt[y], kl[y], ke[y]);
                }
                for y in 0..52 {
                    sw = add(sw, add(add(mul(jl[y], psi[0][y]), mul(je[y], psi[1][y])), mul(jg[y], psi[2][y])));
                }
                sw = sub(sw, diag);
            }
            for &h in group {
                let ch = hands[h as usize] as usize;
                let (h1, h2) = cc[ch];
                let (h1, h2) = (h1 as usize, h2 as usize);
                let (rjh, rkh) = (rj[ch], rk[ch]);
                let mj = [neg(jl[52], jl[h1], jl[h2]), add(neg(je[52], je[h1], je[h2]), rjh), neg(jg[52], jg[h1], jg[h2])];
                let mk = [neg(kl[52], kl[h1], kl[h2]), add(neg(ke[52], ke[h1], ke[h2]), rkh), neg(kg[52], kg[h1], kg[h2])];
                let mut v = [0.0; K];
                for a in 0..3 {
                    v = add(v, mul(mj[a], add(add(mul(u[a][0], mk[0]), mul(u[a][1], mk[1])), mul(u[a][2], mk[2]))));
                }
                v = sub(v, sw);
                v = add(v, mul(rjh, sub(add(psi[1][h1], psi[1][h2]), mul(rkh, u[1][1]))));
                for (hi, ho) in [(h1, h2), (h2, h1)] {
                    let n = jrow.len[hi] as usize;
                    let row = jrow.y[hi][..n].iter().zip(&jrow.s[hi][..n]).zip(jrow.r[hi][..n].iter().zip(&jrow.same[hi][..n]));
                    for ((&y, &sb), (r, o)) in row {
                        let y = y as usize;
                        if y == ho {
                            continue;
                        }
                        let a = cls(sb, s);
                        v = add(v, mul(wide(r), sub(add(psi[a][hi], psi[a][y]), mul(wide(o), u[a][a]))));
                    }
                    let n = krow.len[hi] as usize;
                    let row = krow.y[hi][..n].iter().zip(&krow.s[hi][..n]).zip(krow.r[hi][..n].iter().zip(&krow.same[hi][..n]));
                    for ((&y, &sc), (r, o)) in row {
                        let y = y as usize;
                        if y == ho {
                            continue;
                        }
                        let c = cls(sc, s);
                        let q = ct[y][ho] as usize;
                        let same = mul(u[c][c], wide(o));
                        let other = mul(u[cls(st(q), s)][c], rj[q]);
                        let (t1, t2) = if hi == h1 { (same, other) } else { (other, same) };
                        v = add(v, mul(wide(r), neg(phi[c][y], t1, t2)));
                    }
                }
                out[h as usize] = snapped(v, tol);
            }
        }
    }
    for &c in b.hands[j].iter() {
        rj[c as usize] = [0.0; K];
    }
    for &c in b.hands[k].iter() {
        rk[c as usize] = [0.0; K];
    }
}
