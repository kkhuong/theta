//! Several 3-player terminals of one river board in one sweep, one per SIMD lane: `K` terminals with the same kernel
//! (`showdown::Route`), traverser and opponents, which differ in the opponents' reaches and the payoff. Each lane
//! does the f64 operations of `Terminal`'s `two_way`, `sweep_u`, `semi` or `folded_showdown` in the same order, so it has the same bits as
//! its own call (test `lanes_give_the_single_bits`). A single sweep cannot use a vector register: its sums depend on
//! each other, and each of a hand's ~12 row entries waits for the last.
//!
//! What the scalar kernels skip per terminal (an opponent's hand without reach) is here skipped only when no lane
//! has reach; a lane without it adds +-0, which changes no sum but the sign of a zero, and no zero's sign shows: the
//! kernels only add and multiply, and a value of zero leaves through `snap` as +0.0.
//!
//! Safe code only.

use super::showdown::{combo_cards_table, combo_table, SemiWeights, SNAP};
use crate::simd::v::{add, mul, sub, wide, V};

/// What the terminals of one call share: a river's (or, for folds, any board's) tables and the traverser.
#[derive(Clone, Copy)]
pub(super) struct Shared<'a> {
    pub hands: &'a [Vec<u16>],
    /// Strength of every combo; all 0 for a fold.
    pub strength: &'a [u16],
    /// Each player's hands sorted by strength.
    pub order: &'a [Vec<u32>],
    pub trav: usize,
}

/// `showdown::DeadRows` and `SameCombo` with `K` reaches per entry: per card, the hands holding it that have reach in
/// some lane (the other card, the combo's strength, the reaches).
struct Rows<const K: usize> {
    len: [u8; 52],
    y: [[u8; 52]; 52],
    s: [[u16; 52]; 52],
    r: [[[f32; K]; 52]; 52],
}

/// One thread's buffers for `K` lanes. `rj` / `rk` / `wt` are zero between calls, by combo.
pub(super) struct Scratch<const K: usize> {
    rj: Vec<V<K>>,
    rk: Vec<V<K>>,
    wt: Vec<V<K>>,
    /// `two_way`: the live opponent's reach times its payoff in its class now, by combo. Zero between calls.
    ol: Vec<V<K>>,
    /// `sweep_u`, by combo: j's reach times `u[j's class now][z]` for each `z`. Zero between calls.
    uj: Vec<[V<K>; 3]>,
    /// `sweep_u`, by combo: k's reach times `u[a][a]`, `a` the class of j's hand, and j's reach times `u[c][c]`, `c` that of
    /// k's hand. Stale but for the live hands of j and of k, the only ones read.
    both: Vec<[V<K>; 2]>,
    tj: Vec<u32>,
    tk: Vec<u32>,
    jrow: Box<Rows<K>>,
    krow: Box<Rows<K>>,
    pairs: Pairs<K>,
    /// `semi`: the separable part per traverser hand.
    sep: Vec<V<K>>,
}

/// `showdown::PairSweep`: per combo, of j's hands b k's mass weaker than / tied with / stronger than b avoiding b, of
/// k's hands c the strength group and j's mass weaker / tied / stronger avoiding c; per group j's mass by card
/// stronger / tied (`semi`) or its mixture (`folded_showdown`); both totals by card. Entries of hands no lane reaches are stale (finite, and always weighted by a
/// reach of 0).
struct Pairs<const K: usize> {
    klt: Vec<V<K>>,
    keq: Vec<V<K>>,
    kgt: Vec<V<K>>,
    group: Vec<u32>,
    alt: Vec<V<K>>,
    aeq: Vec<V<K>>,
    agt: Vec<V<K>>,
    rows: Vec<[[V<K>; 53]; 2]>,
    held: Vec<[V<K>; 53]>,
    /// `folded_showdown`: the mixture of `alt`, `aeq`, `agt`.
    mixed: Vec<V<K>>,
    jtot: [V<K>; 53],
    ktot: [V<K>; 53],
}

impl<const K: usize> Scratch<K> {
    pub(super) fn new() -> Scratch<K> {
        let rows = || {
            Box::new(Rows {
                len: [0; 52],
                y: [[0; 52]; 52],
                s: [[0; 52]; 52],
                r: [[[0.0; K]; 52]; 52],
            })
        };
        let combos = || vec![[0.0; K]; 1326];
        Scratch {
            rj: combos(),
            rk: combos(),
            wt: combos(),
            ol: combos(),
            uj: vec![[[0.0; K]; 3]; 1326],
            both: vec![[[0.0; K]; 2]; 1326],
            tj: vec![],
            tk: vec![],
            jrow: rows(),
            krow: rows(),
            pairs: Pairs::new(),
            sep: vec![],
        }
    }
}

impl<const K: usize> Pairs<K> {
    fn new() -> Pairs<K> {
        let v = || vec![[0.0; K]; 1326];
        Pairs {
            klt: v(),
            keq: v(),
            kgt: v(),
            group: vec![0; 1326],
            alt: v(),
            aeq: v(),
            agt: v(),
            rows: vec![],
            held: vec![],
            mixed: v(),
            jtot: [[0.0; K]; 53],
            ktot: [[0.0; K]; 53],
        }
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
fn snapped<const K: usize>(v: V<K>, tol: V<K>) -> V<K> {
    std::array::from_fn(|k| if v[k].abs() <= tol[k] { 0.0 } else { v[k] })
}

#[inline(always)]
fn narrow<const K: usize>(v: V<K>) -> [f32; K] {
    v.map(|x| x as f32)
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
pub(super) fn two_way<const K: usize>(
    b: &Shared<'_>,
    sc: &mut Scratch<K>,
    (l, reach_l): (usize, &[[f32; K]]),
    (d, reach_d): (usize, &[[f32; K]]),
    om: [V<K>; 3],
    flat: bool,
    out: &mut [[f32; K]],
) {
    let cc = combo_cards_table();
    let st = |c: usize| b.strength[c];
    let Scratch {
        rj: rl,
        rk: rd,
        wt,
        ol,
        tj: tl,
        jrow: rows,
        ..
    } = sc;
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
        ol[c as usize] = mul(om[2], r);
        ltot = add(ltot, r);
        put(&mut lm, (x, y), mul(om[2], r));
        put(&mut lt, (x, y), mul(mul(om[2], r), t));
    }
    let tol: V<K> = std::array::from_fn(|k| {
        SNAP * om.iter().fold(0f64, |m, x| m.max(x[k].abs())) * ltot[k] * ad[52][k]
    });
    rows.len = [0; 52];
    for (&c, r) in b.hands[d].iter().zip(reach_d) {
        if dead(r) {
            continue;
        }
        let (x, y) = cc[c as usize];
        for (x, y) in [(x as usize, y), (y as usize, x)] {
            let n = rows.len[x] as usize;
            rows.y[x][n] = y;
            rows.r[x][n] = *r;
            rows.len[x] += 1;
        }
    }
    {
        let (rl, rd, wt): (&[V<K>], &[V<K>], &[V<K>]) = (rl, rd, wt);
        let rows = TwoWay {
            ad: &ad,
            rd,
            rl,
            wt,
            rows,
            om,
            tol,
        };
        let hands = &b.hands[b.trav];
        if flat {
            for (o, &ch) in out.iter_mut().zip(hands.iter()) {
                *o = rows.value(ch as usize, &lm, &lt, ol);
            }
        } else {
            live(&b.order[l], reach_l, tl);
            let ti = &b.order[b.trav];
            let lh = &b.hands[l];
            let shift = |lm: &mut [V<K>; 53],
                         lt: &mut [V<K>; 53],
                         ol: &mut [V<K>],
                         c: usize,
                         old: usize,
                         new: usize| {
                let dm = sub(om[new], om[old]);
                put(lm, cc[c], mul(dm, rl[c]));
                put(lt, cc[c], mul(dm, wt[c]));
                ol[c] = mul(om[new], rl[c]);
            };
            let at = |i: usize| lh[tl[i] as usize] as usize;
            let (mut pl, mut pe) = (0usize, 0usize);
            for group in ti
                .chunk_by(|&x, &y| st(hands[x as usize] as usize) == st(hands[y as usize] as usize))
            {
                let s = st(hands[group[0] as usize] as usize);
                while pl < tl.len() && st(at(pl)) < s {
                    shift(&mut lm, &mut lt, ol, at(pl), if pl < pe { 1 } else { 2 }, 0);
                    pl += 1;
                }
                pe = pl;
                while pe < tl.len() && st(at(pe)) == s {
                    shift(&mut lm, &mut lt, ol, at(pe), 2, 1);
                    pe += 1;
                }
                for &h in group {
                    out[h as usize] = rows.value(hands[h as usize] as usize, &lm, &lt, ol);
                }
            }
        }
    }
    for &c in b.hands[l].iter() {
        rl[c as usize] = [0.0; K];
        wt[c as usize] = [0.0; K];
        ol[c as usize] = [0.0; K];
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
    om: [V<K>; 3],
    tol: V<K>,
}

/// Class of strength `x` against `s`: 0 weaker, 1 tied, 2 stronger.
#[inline(always)]
fn cls(x: u16, s: u16) -> usize {
    (x >= s) as usize + (x > s) as usize
}

impl<const K: usize> TwoWay<'_, K> {
    /// The value of combo `ch`. `ol`: per combo of the live opponent, reach times payoff in its class against `ch`'s
    /// strength (`TwoWayRows` works both products of a row entry out again for every hand; a combo changes class twice
    /// in a sweep, so `two_way` keeps them: half the instructions, the same products).
    #[inline(always)]
    fn value(&self, ch: usize, lm: &[V<K>; 53], lt: &[V<K>; 53], ol: &[V<K>]) -> [f32; K] {
        let ct = combo_table();
        let &TwoWay {
            ad,
            rd,
            rl,
            wt,
            rows,
            om,
            ..
        } = self;
        let (h1, h2) = combo_cards_table()[ch];
        let (h1, h2) = (h1 as usize, h2 as usize);
        let kh = add(neg(ad[52], ad[h1], ad[h2]), rd[ch]);
        let m = add(neg(lm[52], lm[h1], lm[h2]), mul(om[1], rl[ch]));
        let t = add(neg(lt[52], lt[h1], lt[h2]), mul(om[1], wt[ch]));
        let mut v = sub(mul(kh, m), t);
        for (hi, ho) in [(h1, h2), (h2, h1)] {
            let n = rows.len[hi] as usize;
            for (&y, r) in rows.y[hi][..n].iter().zip(&rows.r[hi][..n]) {
                let y = y as usize;
                if y == ho {
                    continue;
                }
                let of = &ct[y];
                let (own, other) = (ol[of[hi] as usize], ol[of[ho] as usize]);
                v = add(v, mul(wide(r), neg(lm[y], own, other)));
            }
        }
        narrow(snapped(v, self.tol))
    }
}

/// `Terminal::sweep_u`: the reaches of the opponents `j` and `k` (`[hand][lane]`), `u[a][c]` the lanes' payoffs by
/// the classes of j's and k's hands, `emit(hand, values)`.
#[inline]
pub(super) fn sweep_u<const K: usize>(
    b: &Shared<'_>,
    sc: &mut Scratch<K>,
    (j, reach_j): (usize, &[[f32; K]]),
    (k, reach_k): (usize, &[[f32; K]]),
    u: &[[V<K>; 3]; 3],
    mut emit: impl FnMut(usize, V<K>),
) {
    let cc = combo_cards_table();
    let ct = combo_table();
    let st = |c: usize| b.strength[c];
    let Scratch {
        rj,
        rk,
        uj,
        both,
        tj,
        tk,
        jrow,
        krow,
        ..
    } = sc;
    live(&b.order[j], reach_j, tj);
    live(&b.order[k], reach_k, tk);
    let ti = &b.order[b.trav];
    let (mut jt, mut kt) = ([[0.0; K]; 53], [[0.0; K]; 53]);
    for (p, list, reach, dense, rows, tot) in [
        (j, &*tj, reach_j, &mut *rj, &mut **jrow, &mut jt),
        (k, &*tk, reach_k, &mut *rk, &mut **krow, &mut kt),
    ] {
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
    // Every opponent hand starts stronger (class 2); `jmove` and `kmove` keep these with the classes.
    for &i in tj.iter() {
        let c = b.hands[j][i as usize] as usize;
        uj[c] = u[2].map(|u| mul(u, rj[c]));
        both[c][0] = mul(rk[c], u[2][2]);
    }
    for &i in tk.iter() {
        let c = b.hands[k][i as usize] as usize;
        both[c][1] = mul(u[2][2], rj[c]);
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
        let jmove = |phi: &mut [[V<K>; 53]; 3],
                     diag: &mut V<K>,
                     uj: &mut [[V<K>; 3]],
                     both: &mut [[V<K>; 2]],
                     c: usize,
                     old: usize,
                     new: usize| {
            let (x, y) = cc[c];
            uj[c] = u[new].map(|u| mul(u, rj[c]));
            both[c][0] = mul(rk[c], u[new][new]);
            for z in 0..3 {
                let d = mul(rj[c], sub(u[new][z], u[old][z]));
                phi[z][x as usize] = add(phi[z][x as usize], d);
                phi[z][y as usize] = add(phi[z][y as usize], d);
            }
            *diag = add(*diag, mul(mul(rj[c], rk[c]), sub(u[new][old], u[old][old])));
        };
        let kmove = |psi: &mut [[V<K>; 53]; 3],
                     diag: &mut V<K>,
                     both: &mut [[V<K>; 2]],
                     c: usize,
                     old: usize,
                     new: usize| {
            let (x, y) = cc[c];
            both[c][1] = mul(u[new][new], rj[c]);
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
        let tol: V<K> = std::array::from_fn(|q| {
            SNAP * u.iter().flatten().fold(0f64, |m, x| m.max(x[q].abs())) * jt[52][q] * kt[52][q]
        });
        let (mut jg, mut kg, mut sw) = ([[0.0; K]; 53], [[0.0; K]; 53], [0.0; K]);
        let mut last = (usize::MAX, 0, 0, 0);
        for group in
            ti.chunk_by(|&x, &y| st(hands[x as usize] as usize) == st(hands[y as usize] as usize))
        {
            let s = st(hands[group[0] as usize] as usize);
            while jpl < tj.len() && st(jat(jpl)) < s {
                let c = jat(jpl);
                jmove(
                    &mut phi,
                    &mut diag,
                    uj,
                    both,
                    c,
                    if jpl < jpe { 1 } else { 2 },
                    0,
                );
                put(&mut jl, cc[c], rj[c]);
                jpl += 1;
            }
            let mut je = [[0.0; K]; 53];
            jpe = jpl;
            while jpe < tj.len() && st(jat(jpe)) == s {
                let c = jat(jpe);
                jmove(&mut phi, &mut diag, uj, both, c, 2, 1);
                put(&mut je, cc[c], rj[c]);
                jpe += 1;
            }
            while kpl < tk.len() && st(kat(kpl)) < s {
                let c = kat(kpl);
                kmove(
                    &mut psi,
                    &mut diag,
                    both,
                    c,
                    if kpl < kpe { 1 } else { 2 },
                    0,
                );
                put(&mut kl, cc[c], rk[c]);
                kpl += 1;
            }
            let mut ke = [[0.0; K]; 53];
            kpe = kpl;
            while kpe < tk.len() && st(kat(kpe)) == s {
                let c = kat(kpe);
                kmove(&mut psi, &mut diag, both, c, 2, 1);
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
                    sw = add(
                        sw,
                        add(
                            add(mul(jl[y], psi[0][y]), mul(je[y], psi[1][y])),
                            mul(jg[y], psi[2][y]),
                        ),
                    );
                }
                sw = sub(sw, diag);
            }
            for &h in group {
                let ch = hands[h as usize] as usize;
                let (h1, h2) = cc[ch];
                let (h1, h2) = (h1 as usize, h2 as usize);
                let (rjh, rkh) = (rj[ch], rk[ch]);
                let mj = [
                    neg(jl[52], jl[h1], jl[h2]),
                    add(neg(je[52], je[h1], je[h2]), rjh),
                    neg(jg[52], jg[h1], jg[h2]),
                ];
                let mk = [
                    neg(kl[52], kl[h1], kl[h2]),
                    add(neg(ke[52], ke[h1], ke[h2]), rkh),
                    neg(kg[52], kg[h1], kg[h2]),
                ];
                let mut v = [0.0; K];
                for a in 0..3 {
                    v = add(
                        v,
                        mul(
                            mj[a],
                            add(
                                add(mul(u[a][0], mk[0]), mul(u[a][1], mk[1])),
                                mul(u[a][2], mk[2]),
                            ),
                        ),
                    );
                }
                v = sub(v, sw);
                v = add(
                    v,
                    mul(rjh, sub(add(psi[1][h1], psi[1][h2]), mul(rkh, u[1][1]))),
                );
                for (hi, ho) in [(h1, h2), (h2, h1)] {
                    let n = jrow.len[hi] as usize;
                    let row = jrow.y[hi][..n]
                        .iter()
                        .zip(&jrow.s[hi][..n])
                        .zip(&jrow.r[hi][..n]);
                    for ((&y, &sb), r) in row {
                        let y = y as usize;
                        if y == ho {
                            continue;
                        }
                        let psi = &psi[cls(sb, s)];
                        let own = both[ct[y][hi] as usize][0];
                        v = add(v, mul(wide(r), sub(add(psi[hi], psi[y]), own)));
                    }
                    let n = krow.len[hi] as usize;
                    let row = krow.y[hi][..n]
                        .iter()
                        .zip(&krow.s[hi][..n])
                        .zip(&krow.r[hi][..n]);
                    for ((&y, &sc), r) in row {
                        let y = y as usize;
                        if y == ho {
                            continue;
                        }
                        let c = cls(sc, s);
                        let of = &ct[y];
                        let same = both[of[hi] as usize][1];
                        let other = uj[of[ho] as usize][c];
                        let (t1, t2) = if hi == h1 {
                            (same, other)
                        } else {
                            (other, same)
                        };
                        v = add(v, mul(wide(r), neg(phi[c][y], t1, t2)));
                    }
                }
                emit(h as usize, snapped(v, tol));
            }
        }
    }
    for &c in b.hands[j].iter() {
        rj[c as usize] = [0.0; K];
        uj[c as usize] = [[0.0; K]; 3];
    }
    for &c in b.hands[k].iter() {
        rk[c as usize] = [0.0; K];
    }
}

/// `PairSweep::fill`: `sc.pairs`, the live hands `sc.tj` / `sc.tk`, the reaches by combo `sc.rj` / `sc.rk` and k's
/// hands by card `sc.krow`. `group(pairs, lt, eq)` keeps what the kernel needs of j's mass by card weaker and tied, at each
/// strength group with a hand of k. `unfill` zeroes the reaches again.
#[inline(always)]
fn fill<const K: usize>(
    b: &Shared<'_>,
    sc: &mut Scratch<K>,
    (j, reach_j): (usize, &[[f32; K]]),
    (k, reach_k): (usize, &[[f32; K]]),
    group: impl Fn(&mut Pairs<K>, &[V<K>; 53], &[V<K>; 53]),
) {
    let cc = combo_cards_table();
    let st = |c: usize| b.strength[c];
    let Scratch {
        rj,
        rk,
        tj,
        tk,
        krow,
        pairs: p,
        ..
    } = sc;
    live(&b.order[j], reach_j, tj);
    live(&b.order[k], reach_k, tk);
    p.jtot = [[0.0; K]; 53];
    p.ktot = [[0.0; K]; 53];
    for &i in tj.iter() {
        let c = b.hands[j][i as usize] as usize;
        rj[c] = wide(&reach_j[i as usize]);
        put(&mut p.jtot, cc[c], rj[c]);
    }
    krow.len = [0; 52];
    for &i in tk.iter() {
        let c = b.hands[k][i as usize] as usize;
        rk[c] = wide(&reach_k[i as usize]);
        put(&mut p.ktot, cc[c], rk[c]);
        let (x, y) = cc[c];
        for (x, y) in [(x as usize, y), (y as usize, x)] {
            let n = krow.len[x] as usize;
            krow.y[x][n] = y;
            krow.s[x][n] = st(c);
            krow.r[x][n] = reach_k[i as usize];
            krow.len[x] += 1;
        }
    }
    p.rows.clear();
    p.held.clear();
    let mut groups = 0;
    let (mut jl, mut kl) = ([[0.0; K]; 53], [[0.0; K]; 53]);
    let (jat, kat) = (
        |i: usize| b.hands[j][tj[i] as usize] as usize,
        |i: usize| b.hands[k][tk[i] as usize] as usize,
    );
    let (mut a, mut z) = (0usize, 0usize);
    while a < tj.len() || z < tk.len() {
        let sa = if a < tj.len() { st(jat(a)) } else { u16::MAX };
        let sz = if z < tk.len() { st(kat(z)) } else { u16::MAX };
        let s = sa.min(sz);
        let (mut a1, mut z1) = (a, z);
        let (mut je, mut ke) = ([[0.0; K]; 53], [[0.0; K]; 53]);
        while a1 < tj.len() && st(jat(a1)) == s {
            put(&mut je, cc[jat(a1)], rj[jat(a1)]);
            a1 += 1;
        }
        while z1 < tk.len() && st(kat(z1)) == s {
            put(&mut ke, cc[kat(z1)], rk[kat(z1)]);
            z1 += 1;
        }
        for i in a..a1 {
            let c = jat(i);
            let (x, y) = (cc[c].0 as usize, cc[c].1 as usize);
            let above = |y: usize| neg(p.ktot[y], kl[y], ke[y]);
            p.klt[c] = neg(kl[52], kl[x], kl[y]);
            p.keq[c] = add(neg(ke[52], ke[x], ke[y]), rk[c]);
            p.kgt[c] = neg(above(52), above(x), above(y));
        }
        if z1 > z {
            let g = groups;
            groups += 1;
            group(p, &jl, &je);
            for i in z..z1 {
                let c = kat(i);
                let (x, y) = (cc[c].0 as usize, cc[c].1 as usize);
                let above = |y: usize| neg(p.jtot[y], jl[y], je[y]);
                p.group[c] = g;
                p.alt[c] = neg(jl[52], jl[x], jl[y]);
                p.aeq[c] = add(neg(je[52], je[x], je[y]), rj[c]);
                p.agt[c] = neg(above(52), above(x), above(y));
            }
        }
        for y in 0..53 {
            jl[y] = add(jl[y], je[y]);
            kl[y] = add(kl[y], ke[y]);
        }
        (a, z) = (a1, z1);
    }
}

fn unfill<const K: usize>(b: &Shared<'_>, sc: &mut Scratch<K>, j: usize, k: usize) {
    b.hands[j]
        .iter()
        .for_each(|&c| sc.rj[c as usize] = [0.0; K]);
    b.hands[k]
        .iter()
        .for_each(|&c| sc.rk[c as usize] = [0.0; K]);
}

/// `r` in every lane where `on`, else 0.
#[inline(always)]
fn when<const K: usize>(on: bool, r: V<K>) -> V<K> {
    if on {
        r
    } else {
        [0.0; K]
    }
}

/// `Terminal::folded_showdown`: the traverser folded, `u` the lanes' payoffs when j's hand wins, ties, loses.
#[inline(never)]
pub(super) fn folded_showdown<const K: usize>(
    b: &Shared<'_>,
    sc: &mut Scratch<K>,
    (j, reach_j): (usize, &[[f32; K]]),
    (k, reach_k): (usize, &[[f32; K]]),
    u: [V<K>; 3],
    out: &mut [[f32; K]],
) {
    let mix = |x: V<K>, y: V<K>, z: V<K>, (a, c): (V<K>, V<K>)| {
        add(add(mul(a, x), mul(u[1], y)), mul(c, z))
    };
    // A row entry of k's hand c needs j's mixture avoiding c, and the mixture holding the traverser's other card at c's
    // strength: a few hundred of the first and 52 per group of the second, each read many times, so worked out once.
    fill(b, sc, (j, reach_j), (k, reach_k), |p, lt, eq| {
        let held =
            std::array::from_fn(|y| mix(lt[y], eq[y], neg(p.jtot[y], lt[y], eq[y]), (u[2], u[0])));
        p.held.push(held);
    });
    for &i in &sc.tk {
        let c = b.hands[k][i as usize] as usize;
        let p = &mut sc.pairs;
        p.mixed[c] = mix(p.alt[c], p.aeq[c], p.agt[c], (u[2], u[0]));
    }
    {
        let Scratch {
            rj,
            rk,
            tj,
            krow,
            pairs: p,
            ..
        } = &*sc;
        let (cc, ct) = (combo_cards_table(), combo_table());
        let st = |c: usize| b.strength[c];
        let mut g = [[0.0; K]; 53];
        for &i in tj {
            let c = b.hands[j][i as usize] as usize;
            put(
                &mut g,
                cc[c],
                mul(rj[c], mix(p.klt[c], p.keq[c], p.kgt[c], (u[0], u[2]))),
            );
        }
        let ucls = |sb: u16, sc: u16| {
            if sb < sc {
                u[2]
            } else if sb == sc {
                u[1]
            } else {
                u[0]
            }
        };
        let tol: V<K> = std::array::from_fn(|q| {
            SNAP * u.iter().fold(0f64, |m, x| m.max(x[q].abs())) * p.jtot[52][q] * p.ktot[52][q]
        });
        for (o, &ch) in out.iter_mut().zip(b.hands[b.trav].iter()) {
            let ch = ch as usize;
            let (h1, h2) = (cc[ch].0 as usize, cc[ch].1 as usize);
            let (rjh, rkh, sh) = (rj[ch], rk[ch], st(ch));
            let fh = mix(p.klt[ch], p.keq[ch], p.kgt[ch], (u[0], u[2]));
            let mut v = add(neg(g[52], g[h1], g[h2]), mul(rjh, fh));
            v = sub(v, mul(rkh, p.mixed[ch]));
            for (hi, ho) in [(h1, h2), (h2, h1)] {
                let n = krow.len[hi] as usize;
                for ((&y, &sc), r) in krow.y[hi][..n]
                    .iter()
                    .zip(&krow.s[hi][..n])
                    .zip(&krow.r[hi][..n])
                {
                    let y = y as usize;
                    if y == ho {
                        continue;
                    }
                    let of = &ct[y];
                    let (c, q) = (of[hi] as usize, of[ho] as usize);
                    let held = p.held[p.group[c] as usize][ho];
                    let m = add(
                        add(sub(p.mixed[c], held), mul(rjh, ucls(sh, sc))),
                        mul(rj[q], ucls(st(q), sc)),
                    );
                    v = sub(v, mul(wide(r), m));
                }
            }
            *o = narrow(snapped(v, tol));
        }
    }
    unfill(b, sc, j, k);
}

/// `Terminal::semi`: three players in, any payoff; `w[lane]` its weights.
#[inline(never)]
pub(super) fn semi<const K: usize>(
    b: &Shared<'_>,
    sc: &mut Scratch<K>,
    (j, reach_j): (usize, &[[f32; K]]),
    (k, reach_k): (usize, &[[f32; K]]),
    w: [SemiWeights; K],
    out: &mut [[f32; K]],
) {
    let mut sep = std::mem::take(&mut sc.sep);
    sep.clear();
    sep.resize(out.len(), [0.0; K]);
    let ub = std::array::from_fn(|a| std::array::from_fn(|c| w.map(|w| w.ub[a][c])));
    sweep_u(b, sc, (j, reach_j), (k, reach_k), &ub, |h, v| sep[h] = v);
    fill(b, sc, (j, reach_j), (k, reach_k), |p, lt, eq| {
        let gt = std::array::from_fn(|y| neg(p.jtot[y], lt[y], eq[y]));
        p.rows.push([gt, *eq]);
    });
    {
        let Scratch {
            rj,
            rk,
            tj,
            krow,
            pairs: p,
            ..
        } = &*sc;
        let (cc, ct) = (combo_cards_table(), combo_table());
        let st = |c: usize| b.strength[c];
        let (lg, le, ag, ae) = (
            w.map(|w| w.lg),
            w.map(|w| w.le),
            w.map(|w| w.ag),
            w.map(|w| w.ae),
        );
        let tol: V<K> = std::array::from_fn(|q| SNAP * w[q].max() * p.jtot[52][q] * p.ktot[52][q]);
        let jat = |i: usize| b.hands[j][tj[i] as usize] as usize;
        let (mut qa_lt, mut qa_eq) = ([[0.0; K]; 53], [[0.0; K]; 53]);
        for i in 0..tj.len() {
            let c = jat(i);
            put(&mut qa_lt, cc[c], mul(rj[c], p.klt[c]));
            put(&mut qa_eq, cc[c], mul(rj[c], p.keq[c]));
        }
        let (mut ql_lt, mut ql_eq, mut jl) = ([[0.0; K]; 53], [[0.0; K]; 53], [[0.0; K]; 53]);
        let hands = &b.hands[b.trav];
        let mut pj = 0usize;
        for group in b.order[b.trav]
            .chunk_by(|&x, &y| st(hands[x as usize] as usize) == st(hands[y as usize] as usize))
        {
            let s = st(hands[group[0] as usize] as usize);
            while pj < tj.len() && st(jat(pj)) < s {
                let c = jat(pj);
                put(&mut jl, cc[c], rj[c]);
                put(&mut ql_lt, cc[c], mul(rj[c], p.klt[c]));
                put(&mut ql_eq, cc[c], mul(rj[c], p.keq[c]));
                pj += 1;
            }
            let mut je = [[0.0; K]; 53];
            let mut qj = pj;
            while qj < tj.len() && st(jat(qj)) == s {
                put(&mut je, cc[jat(qj)], rj[jat(qj)]);
                qj += 1;
            }
            let ge: [V<K>; 53] = std::array::from_fn(|y| sub(p.jtot[y], jl[y]));
            for &h in group {
                let ch = hands[h as usize] as usize;
                let (h1, h2) = (cc[ch].0 as usize, cc[ch].1 as usize);
                let (rjh, rkh) = (rj[ch], rk[ch]);
                let mut all_gt = add(neg(qa_lt[52], qa_lt[h1], qa_lt[h2]), mul(rjh, p.klt[ch]));
                let mut all_eq = add(neg(qa_eq[52], qa_eq[h1], qa_eq[h2]), mul(rjh, p.keq[ch]));
                let mut ll_gt = neg(ql_lt[52], ql_lt[h1], ql_lt[h2]);
                let mut ll_eq = neg(ql_eq[52], ql_eq[h1], ql_eq[h2]);
                let gt = neg(
                    sub(ge[52], je[52]),
                    sub(ge[h1], je[h1]),
                    sub(ge[h2], je[h2]),
                );
                let eq = add(neg(je[52], je[h1], je[h2]), rjh);
                all_gt = sub(all_gt, mul(rkh, gt));
                all_eq = sub(all_eq, mul(rkh, eq));
                let base_ge = add(neg(ge[52], ge[h1], ge[h2]), rjh);
                for (hi, ho) in [(h1, h2), (h2, h1)] {
                    let n = krow.len[hi] as usize;
                    for ((&y, &sc), r) in krow.y[hi][..n]
                        .iter()
                        .zip(&krow.s[hi][..n])
                        .zip(&krow.r[hi][..n])
                    {
                        let y = y as usize;
                        if y == ho {
                            continue;
                        }
                        let r = wide(r);
                        let of = &ct[y];
                        let (c, q) = (of[hi] as usize, of[ho] as usize);
                        let [gt, eq] = &p.rows[p.group[c] as usize];
                        let (rjq, sq) = (rj[q], st(q));
                        let pgt = add(
                            add(sub(p.agt[c], gt[ho]), when(s > sc, rjh)),
                            when(sq > sc, rjq),
                        );
                        let peq = add(
                            add(sub(p.aeq[c], eq[ho]), when(s == sc, rjh)),
                            when(sq == sc, rjq),
                        );
                        all_gt = sub(all_gt, mul(r, pgt));
                        all_eq = sub(all_eq, mul(r, peq));
                        if sc < s {
                            let pge = add(sub(base_ge, ge[y]), when(sq >= s, rjq));
                            ll_gt = sub(ll_gt, mul(r, sub(pgt, pge)));
                            ll_eq = sub(ll_eq, mul(r, peq));
                        }
                    }
                }
                let v = add(
                    add(
                        add(add(sep[h as usize], mul(lg, ll_gt)), mul(le, ll_eq)),
                        mul(ag, all_gt),
                    ),
                    mul(ae, all_eq),
                );
                out[h as usize] = narrow(snapped(v, tol));
            }
        }
    }
    unfill(b, sc, j, k);
    sc.sep = sep;
}
