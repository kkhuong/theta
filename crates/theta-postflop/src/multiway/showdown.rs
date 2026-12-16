//! Terminal evaluation with exact card removal.
//!
//! For the traverser `i` with hand `h`, the counterfactual value at a terminal is
//!
//! ```text
//! cfv(h) = sum over opponents' hands (b, c, ...) pairwise disjoint and disjoint from h
//!          of reach_j(b) * reach_k(c) * ... * u_i(order of h, b, c, ...)
//! ```
//!
//! where `u_i` depends only on the weak order of the hands of the players still in (who beats whom).
//! Three evaluators:
//!
//! - `brute`: the sum as written, any number of players: O(n^(N-1)) per hand. Tests and 4-way spots.
//! - `fast` (2 or 3 players): when `u_i` depends only on how `h` compares with each opponent (always
//!   true for chip EV, with side pots and rake: a player's winnings only depend on the pots they win),
//!   the value is `sum_{X,Y} W[X][Y] * G(X, Y)` with `X, Y` in {weaker than h, not stronger, all} and
//!   `G(X, Y)` the reach mass of disjoint pairs `(b in X, c in Y)` avoiding h. By inclusion-exclusion
//!   over shared cards, `G = mu_j(X) mu_k(Y) - sum_y A_j(X, y) A_k(Y, y) + D(min(X, Y))`, with
//!   `mu` the masses avoiding h, `A(., y)` the masses of hands holding card y (avoiding h) and `D` the
//!   mass of identical combos (counted twice in the sum over y). Every term comes from prefix tables
//!   over strength x card, so a hand costs O(52), a terminal O(n * 52 + strengths * 53).
//! - `general` (3 players): any `u_i` (ICM, bounties: who busts whom changes everyone's value). For each
//!   pair (h, b), the third player's mass in each strength interval relative to h and b, avoiding the
//!   four cards, comes from the same prefix tables (inclusion-exclusion over 4 cards and their 6 pairs):
//!   O(n^2) per terminal.

use crate::multiway::payoff::code_of;

/// Everything a terminal evaluation needs.
pub struct Terminal<'a> {
    pub trav: usize,
    /// Combo index of every hand, per player.
    pub hands: &'a [Vec<u16>],
    /// Strength (dense rank, bigger wins) of every combo on this river; all 0 for a fold.
    pub strength: &'a [u16],
    pub n_strength: usize,
    /// Reach per player over its hands (the traverser's is not read).
    pub reach: &'a [&'a [f32]],
    /// `[code * n + player]` payoff table (see `payoff`).
    pub table: &'a [f32],
    pub folded: &'a [bool],
    /// Cards on the board (bit mask).
    pub board: u64,
    /// Each player's hands sorted by strength on this river (None: sorted here).
    pub order: Option<&'a [Vec<u32>]>,
}

/// Per card `c`, per card `y`: the reach of the combo {c, y} for the two opponents of the fast
/// path and its strength (0 where no hand is {c, y}). One per thread, refilled per terminal.
struct CardTable {
    rows: Vec<CardRow>,
}

#[derive(Clone)]
struct CardRow {
    /// The cards y with reach on {c, y} (either opponent).
    ys: Vec<u8>,
    rj: [f64; 52],
    rk: [f64; 52],
    /// Strength of the combo as f64 (compared in the vector loop).
    st: [f64; 52],
}

/// The e-term corrections of the fast path for hand {h1, h2} at group strength `s`, for the
/// cells `[x * 3 + z]` in `cells`: sum over y not in h of `aj[x][y] ek[z][y] + ej[x][y] (ak[z][y]
/// - ek[z][y])`, `ej[x][y]` = reach of j's combos {h1, y}, {h2, y} in class x (weaker than `s`,
/// not stronger, all). Only the cards y where one of those combos has reach (`CardRow::ys`)
/// contribute.
#[inline(always)]
fn correction(aj: &[[f64; 53]; 3], ak: &[[f64; 53]; 3], r1: &CardRow, r2: &CardRow, s: f64, h1: usize, h2: usize, cells: &[(usize, usize)]) -> [f64; 9] {
    let mut out = [0f64; 9];
    let mut one = |y: usize| {
        let (a1, a2, b1, b2) = (r1.rj[y], r2.rj[y], r1.rk[y], r2.rk[y]);
        let (s1, s2) = (r1.st[y], r2.st[y]);
        let w1 = if s1 < s { 1.0 } else { 0.0 };
        let w2 = if s2 < s { 1.0 } else { 0.0 };
        let t1 = if s1 < s + 1.0 { 1.0 } else { 0.0 };
        let t2 = if s2 < s + 1.0 { 1.0 } else { 0.0 };
        let ej = [w1 * a1 + w2 * a2, t1 * a1 + t2 * a2, a1 + a2];
        let ek = [w1 * b1 + w2 * b2, t1 * b1 + t2 * b2, b1 + b2];
        for &(x, z) in cells {
            out[x * 3 + z] += aj[x][y] * ek[z] + ej[x] * (ak[z][y] - ek[z]);
        }
    };
    // y = h1 and y = h2 are left out: the combo {h1, h2} is h itself, not an opponent hand.
    for &y in &r1.ys {
        let y = y as usize;
        if y != h2 {
            one(y);
        }
    }
    for &y in &r2.ys {
        let y = y as usize;
        if y != h1 && r1.rj[y] == 0.0 && r1.rk[y] == 0.0 {
            one(y);
        }
    }
    out
}

impl CardTable {
    fn new() -> CardTable {
        CardTable { rows: vec![CardRow { ys: Vec::with_capacity(52), rj: [0.0; 52], rk: [0.0; 52], st: [0.0; 52] }; 52] }
    }

    fn fill(&mut self, t: &Terminal<'_>, j: usize, k: usize, rj: &[f64], rk: &[f64]) {
        let cc = combo_cards_table();
        for r in self.rows.iter_mut() {
            for &y in &r.ys {
                r.rj[y as usize] = 0.0;
                r.rk[y as usize] = 0.0;
            }
            r.ys.clear();
        }
        for p in [j, k] {
            for &c in t.hands[p].iter() {
                let (a, b) = cc[c as usize];
                let (a, b) = (a as usize, b as usize);
                let st = t.strength[c as usize] as f64;
                let (x, y) = (rj[c as usize], rk[c as usize]);
                if x == 0.0 && y == 0.0 {
                    continue;
                }
                if self.rows[a].rj[b] == 0.0 && self.rows[a].rk[b] == 0.0 {
                    self.rows[a].ys.push(b as u8);
                    self.rows[b].ys.push(a as u8);
                }
                self.rows[a].rj[b] = x;
                self.rows[b].rj[a] = x;
                self.rows[a].rk[b] = y;
                self.rows[b].rk[a] = y;
                self.rows[a].st[b] = st;
                self.rows[b].st[a] = st;
            }
        }
    }
}

/// Per-thread buffers of the fast path (no allocation per terminal).
struct Scratch {
    tab: CardTable,
    rj: Vec<f64>,
    rk: Vec<f64>,
    tj: Vec<u32>,
    tk: Vec<u32>,
    ti: Vec<u32>,
}

impl Scratch {
    fn new() -> Scratch {
        Scratch { tab: CardTable::new(), rj: vec![0.0; 1326], rk: vec![0.0; 1326], tj: vec![], tk: vec![], ti: vec![] }
    }
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Option<Box<Scratch>>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Fast,
    General,
    Brute,
}

pub fn combo_table() -> &'static [[u16; 52]; 52] {
    static T: std::sync::OnceLock<Box<[[u16; 52]; 52]>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new([[u16::MAX; 52]; 52]);
        for a in 0..52u8 {
            for b in 0..52u8 {
                if a != b {
                    t[a as usize][b as usize] = crate::cards::combo_index(a, b) as u16;
                }
            }
        }
        t
    })
}

pub fn combo_cards_table() -> &'static [(u8, u8); 1326] {
    static T: std::sync::OnceLock<Box<[(u8, u8); 1326]>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new([(0u8, 0u8); 1326]);
        for (i, x) in t.iter_mut().enumerate() {
            *x = crate::cards::combo_cards(i);
        }
        t
    })
}

impl Terminal<'_> {
    fn n(&self) -> usize {
        self.hands.len()
    }

    fn u(&self, strength: &[Option<u32>]) -> f64 {
        self.table[code_of(strength) * self.n() + self.trav] as f64
    }

    fn opponents(&self) -> Vec<usize> {
        (0..self.n()).filter(|&p| p != self.trav).collect()
    }

    /// Whether `u_i` depends only on the traverser's comparisons with each opponent (the fast path
    /// applies). Always true with two players.
    pub fn separable(&self) -> bool {
        let n = self.n();
        if n == 2 {
            return true;
        }
        if n != 3 {
            return false;
        }
        let opp = self.opponents();
        let me = if self.folded[self.trav] { None } else { Some(2u32) };
        // Opponent classes: weaker {0, 1}, tie {2}, stronger {3, 4}.
        let class: [&[u32]; 3] = [&[0, 1], &[2], &[3, 4]];
        for x in 0..3 {
            for y in 0..3 {
                let mut first = None;
                for &sb in class[x] {
                    for &sc in class[y] {
                        let mut s = [None; 3];
                        s[self.trav] = me;
                        s[opp[0]] = (!self.folded[opp[0]]).then_some(sb);
                        s[opp[1]] = (!self.folded[opp[1]]).then_some(sc);
                        let v = self.u(&s);
                        match first {
                            None => first = Some(v),
                            Some(f) => {
                                if f != v {
                                    return false;
                                }
                            }
                        }
                    }
                }
            }
        }
        true
    }

    pub fn eval(&self, kind: Kind, out: &mut [f32]) {
        match kind {
            Kind::Brute => self.brute(out),
            Kind::Fast if self.n() == 4 && self.separable4() => self.four(out),
            _ if self.n() > 3 => self.brute(out),
            Kind::Fast if self.separable() => self.fast(out),
            Kind::Fast if self.n() == 3 && self.folded.iter().all(|f| !f) => self.semi(out),
            Kind::Fast | Kind::General => {
                if self.n() == 2 {
                    self.fast(out)
                } else {
                    self.general(out)
                }
            }
        }
    }

    /// Brute force over all opponents' hands.
    pub fn brute(&self, out: &mut [f32]) {
        let n = self.n();
        let cc = combo_cards_table();
        let opp = self.opponents();
        for (h, o) in out.iter_mut().enumerate() {
            let ch = self.hands[self.trav][h] as usize;
            let (a, b) = cc[ch];
            let used = 1u64 << a | 1u64 << b;
            let mut s = vec![None; n];
            if !self.folded[self.trav] {
                s[self.trav] = Some(self.strength[ch] as u32);
            }
            *o = self.brute_rec(&opp, 0, used, &mut s) as f32;
        }
    }

    fn brute_rec(&self, opp: &[usize], k: usize, used: u64, s: &mut Vec<Option<u32>>) -> f64 {
        if k == opp.len() {
            return self.u(s);
        }
        let p = opp[k];
        let cc = combo_cards_table();
        let mut total = 0.0;
        for (i, &c) in self.hands[p].iter().enumerate() {
            let r = self.reach[p][i];
            if r == 0.0 {
                continue;
            }
            let (a, b) = cc[c as usize];
            let m = 1u64 << a | 1u64 << b;
            if used & m != 0 {
                continue;
            }
            s[p] = if self.folded[p] { None } else { Some(self.strength[c as usize] as u32) };
            total += r as f64 * self.brute_rec(opp, k + 1, used | m, s);
        }
        s[p] = None;
        total
    }

    /// Prefix table over strength x card: `[t * 53 + y]` = reach of hands weaker than strength `t`
    /// holding card y (y = 52: all of them).
    fn prefix(&self, weight: impl Iterator<Item = (u16, f64)>) -> Vec<f64> {
        let ns = self.n_strength;
        let cc = combo_cards_table();
        let mut t = vec![0f64; (ns + 1) * 53];
        for (c, w) in weight {
            if w == 0.0 {
                continue;
            }
            let s = self.strength[c as usize] as usize + 1;
            let (a, b) = cc[c as usize];
            t[s * 53 + a as usize] += w;
            t[s * 53 + b as usize] += w;
            t[s * 53 + 52] += w;
        }
        for s in 1..=ns {
            let (lo, hi) = t.split_at_mut(s * 53);
            for (x, y) in hi[..53].iter_mut().zip(&lo[(s - 1) * 53..]) {
                *x += y;
            }
        }
        t
    }

    fn scatter(&self, p: usize) -> Vec<f64> {
        let mut v = vec![0f64; 1326];
        for (i, &c) in self.hands[p].iter().enumerate() {
            v[c as usize] = self.reach[p][i] as f64;
        }
        v
    }

    /// Weights `W[X][Y]` of `G(X, Y)` (2D difference of the payoff by comparison class).
    fn weights(&self, opp: &[usize]) -> [[f64; 3]; 3] {
        let n = self.n();
        let me = if self.folded[self.trav] { None } else { Some(2u32) };
        let rep = [1u32, 2, 3]; // weaker, tie, stronger
        let mut u = [[0f64; 4]; 4];
        for x in 0..3 {
            for y in 0..3 {
                let mut s = vec![None; n];
                s[self.trav] = me;
                s[opp[0]] = (!self.folded[opp[0]]).then_some(rep[x]);
                if opp.len() > 1 {
                    s[opp[1]] = (!self.folded[opp[1]]).then_some(rep[y]);
                }
                u[x][y] = self.u(&s);
            }
        }
        let mut w = [[0f64; 3]; 3];
        for x in 0..3 {
            for y in 0..3 {
                w[x][y] = u[x][y] - u[x + 1][y] - u[x][y + 1] + u[x + 1][y + 1];
            }
        }
        if opp.len() == 1 {
            // Only Y = all matters.
            for x in 0..3 {
                let col: f64 = u[x][0] - u[x + 1][0];
                w[x] = [0.0, 0.0, col];
            }
        }
        w
    }

    /// The fast path as a sweep in strength order: the per-card masses of the opponents' hands weaker
    /// than (L) / not stronger than (T) the current strength are 53 running sums each, so no table is
    /// built; the totals (A) are static.
    pub fn fast(&self, out: &mut [f32]) {
        let opp = self.opponents();
        let w = self.weights(&opp);
        let cc = combo_cards_table();
        let two = opp.len() == 2;
        let j = opp[0];
        let k = if two { opp[1] } else { opp[0] };
        // Per-thread scratch: the opponents' reach by combo, the sorted hand lists, the card table.
        let mut scratch = SCRATCH.with(|t| t.borrow_mut().take()).unwrap_or_else(|| Box::new(Scratch::new()));
        let Scratch { tab, rj, rk, tj, tk, ti } = &mut *scratch;
        for (&c, &r) in self.hands[j].iter().zip(self.reach[j]) {
            rj[c as usize] = r as f64;
        }
        if two {
            for (&c, &r) in self.hands[k].iter().zip(self.reach[k]) {
                rk[c as usize] = r as f64;
            }
        }
        let (rj, rk): (&[f64], &[f64]) = (rj, rk);
        let st = |c: u16| self.strength[c as usize];
        let sorted = |p: usize, v: &mut Vec<u32>| {
            v.clear();
            let keep = |i: &u32| p == self.trav || self.reach[p][*i as usize] != 0.0;
            match self.order {
                Some(o) => v.extend(o[p].iter().copied().filter(keep)),
                None => {
                    v.extend((0..self.hands[p].len() as u32).filter(keep));
                    v.sort_unstable_by_key(|&i| st(self.hands[p][i as usize]));
                }
            }
        };
        sorted(j, tj);
        if two {
            sorted(k, tk);
        } else {
            tk.clear();
        }
        sorted(self.trav, ti);
        let (tj, tk, ti): (&[u32], &[u32], &[u32]) = (tj, tk, ti);
        let need: [[bool; 3]; 3] = std::array::from_fn(|x| std::array::from_fn(|y| w[x][y] != 0.0));
        let mut cells = [(0usize, 0usize); 9];
        let mut n_cells = 0;
        for x in 0..3 {
            for z in 0..3 {
                if need[x][z] {
                    cells[n_cells] = (x, z);
                    n_cells += 1;
                }
            }
        }
        let cells = &cells[..n_cells];
        if two {
            tab.fill(self, j, k, rj, rk);
        }
        // Running sums: [class][card or 52], class 0 = weaker (L), 1 = not stronger (T), 2 = all (A).
        let mut aj = [[0f64; 53]; 3];
        let mut ak = [[0f64; 53]; 3];
        let mut ajk = [[0f64; 53]; 3];
        let add = |acc: &mut [f64; 53], c: u16, x: f64| {
            let (a, b) = cc[c as usize];
            acc[a as usize] += x;
            acc[b as usize] += x;
            acc[52] += x;
        };
        for &i in tj {
            let c = self.hands[j][i as usize];
            let r = self.reach[j][i as usize] as f64;
            add(&mut aj[2], c, r);
            if two {
                add(&mut ajk[2], c, r * rk[c as usize]);
            }
        }
        for &i in tk {
            let c = self.hands[k][i as usize];
            add(&mut ak[2], c, self.reach[k][i as usize] as f64);
        }
        let (mut pj, mut pk) = (0usize, 0usize);
        let mut g0 = 0;
        let hands = &self.hands[self.trav];
        while g0 < ti.len() {
            let s = st(hands[ti[g0] as usize]);
            let mut g1 = g0;
            while g1 < ti.len() && st(hands[ti[g1] as usize]) == s {
                g1 += 1;
            }
            // L: opponents' hands weaker than s.
            while pj < tj.len() && st(self.hands[j][tj[pj] as usize]) < s {
                let c = self.hands[j][tj[pj] as usize];
                let r = self.reach[j][tj[pj] as usize] as f64;
                add(&mut aj[0], c, r);
                if two {
                    add(&mut ajk[0], c, r * rk[c as usize]);
                }
                pj += 1;
            }
            while two && pk < tk.len() && st(self.hands[k][tk[pk] as usize]) < s {
                let c = self.hands[k][tk[pk] as usize];
                add(&mut ak[0], c, self.reach[k][tk[pk] as usize] as f64);
                pk += 1;
            }
            // T = L + ties.
            aj[1] = aj[0];
            ak[1] = ak[0];
            ajk[1] = ajk[0];
            let (mut qj, mut qk) = (pj, pk);
            while qj < tj.len() && st(self.hands[j][tj[qj] as usize]) == s {
                let c = self.hands[j][tj[qj] as usize];
                let r = self.reach[j][tj[qj] as usize] as f64;
                add(&mut aj[1], c, r);
                if two {
                    add(&mut ajk[1], c, r * rk[c as usize]);
                }
                qj += 1;
            }
            while two && qk < tk.len() && st(self.hands[k][tk[qk] as usize]) == s {
                let c = self.hands[k][tk[qk] as usize];
                add(&mut ak[1], c, self.reach[k][tk[qk] as usize] as f64);
                qk += 1;
            }
            let s = s as usize;
            let mut dot = [[0f64; 3]; 3];
            if two {
                // Only the cells the payoff needs; board cards hold no reach (aj, ak are 0 there).
                for &(x, z) in cells {
                    let (ajx, akz) = (&aj[x], &ak[z]);
                    let mut acc = [0f64; 4];
                    for c in 0..13 {
                        for l in 0..4 {
                            acc[l] += ajx[c * 4 + l] * akz[c * 4 + l];
                        }
                    }
                    dot[x][z] = (acc[0] + acc[1]) + (acc[2] + acc[3]);
                }
            }
            for &hi in &ti[g0..g1] {
                let ch = hands[hi as usize] as usize;
                let (h1, h2) = cc[ch];
                let (h1, h2) = (h1 as usize, h2 as usize);
                let mut muj = [0.0; 3];
                for x in 0..3 {
                    muj[x] = aj[x][52] - aj[x][h1] - aj[x][h2] + if x >= 1 { rj[ch] } else { 0.0 };
                }
                if !two {
                    out[hi as usize] = (0..3).map(|x| w[x][2] * muj[x]).sum::<f64>() as f32;
                    continue;
                }
                let mut muk = [0.0; 3];
                let mut dd = [0.0; 3];
                for x in 0..3 {
                    muk[x] = ak[x][52] - ak[x][h1] - ak[x][h2] + if x >= 1 { rk[ch] } else { 0.0 };
                    dd[x] = ajk[x][52] - ajk[x][h1] - ajk[x][h2] + if x >= 1 { rj[ch] * rk[ch] } else { 0.0 };
                }
                // sum[x][z] = sum over y not in h, not on the board, of (aj - ej)(ak - ek), where e are
                // the combos {y, h1}, {y, h2} of each class: the group's dot products minus the h
                // cards' terms, minus the corrections of the e terms. The corrections run over all 52
                // cards as straight dot products (vectorised) on the per-card tables `tab` (reach of
                // j and k and the strength of the combo {c, y}; 0 off the ranges and on the board),
                // then the two cards y = h1, h2 (where {h1, h2} = h itself) are taken back out.
                let (r1, r2) = (&tab.rows[h1], &tab.rows[h2]);
                let corr = correction(&aj, &ak, r1, r2, s as f64, h1, h2, cells);
                let mut v = 0.0;
                for &(x, z) in cells {
                    let sum = dot[x][z] - aj[x][h1] * ak[z][h1] - aj[x][h2] * ak[z][h2] - corr[x * 3 + z];
                    v += w[x][z] * (muj[x] * muk[z] - sum + dd[x.min(z)]);
                }
                out[hi as usize] = v as f32;
            }
            g0 = g1;
        }
        // Leave the reach tables zero for the next terminal.
        for &c in self.hands[j].iter() {
            scratch.rj[c as usize] = 0.0;
        }
        if two {
            for &c in self.hands[k].iter() {
                scratch.rk[c as usize] = 0.0;
            }
        }
        SCRATCH.with(|t| *t.borrow_mut() = Some(scratch));
    }

    /// Any payoff, three players: O(n_i * n_j) with prefix tables for the third player.
    pub fn general(&self, out: &mut [f32]) {
        use rayon::prelude::*;
        let n = self.n();
        assert_eq!(n, 3);
        let opp = self.opponents();
        let (j, k) = (opp[0], opp[1]);
        let ns = self.n_strength;
        let ct = combo_table();
        let cc = combo_cards_table();
        let pk = self.prefix(self.hands[k].iter().zip(self.reach[k]).map(|(&c, &r)| (c, r as f64)));
        let rk = self.scatter(k);
        let hands = &self.hands[self.trav];
        let me_in = !self.folded[self.trav];
        let j_in = !self.folded[j];
        let k_in = !self.folded[k];
        // u for doubled strengths (so intervals between two strengths have a representative).
        let u3 = |sh: u32, sb: u32, sc: u32| -> f64 {
            let mut s = [None; 3];
            s[self.trav] = me_in.then_some(sh);
            s[j] = j_in.then_some(sb);
            s[k] = k_in.then_some(sc);
            self.u(&s)
        };
        if !me_in && j_in && k_in {
            return self.folded_showdown(out, j, k, &pk, &rk, &u3);
        }
        let jh: Vec<(u16, f32)> = self.hands[j].iter().copied().zip(self.reach[j].iter().copied()).filter(|x| x.1 != 0.0).collect();
        let body = |h: usize| -> f32 {
            let ch = hands[h] as usize;
            let (h1, h2) = cc[ch];
            let sh = self.strength[ch] as usize;
            let hm = 1u64 << h1 | 1u64 << h2;
            let mut total = 0.0f64;
            for &(cb, rb) in &jh {
                let (b1, b2) = cc[cb as usize];
                if hm & (1u64 << b1 | 1u64 << b2) != 0 {
                    continue;
                }
                let sb = self.strength[cb as usize] as usize;
                let (lo, hi) = (sh.min(sb), sh.max(sb));
                let (dh, db) = (2 * sh as u32 + 2, 2 * sb as u32 + 2);
                // Intervals [t0, t1) of the third player's strength, with a representative.
                let mut iv: [(usize, usize, u32); 5] = [(0, 0, 0); 5];
                let mut m = 0;
                iv[m] = (0, lo, 2 * lo as u32 + 1);
                m += 1;
                iv[m] = (lo, lo + 1, 2 * lo as u32 + 2);
                m += 1;
                if hi > lo {
                    iv[m] = (lo + 1, hi, 2 * lo as u32 + 3);
                    m += 1;
                    iv[m] = (hi, hi + 1, 2 * hi as u32 + 2);
                    m += 1;
                }
                iv[m] = (hi + 1, ns, 2 * hi as u32 + 3);
                m += 1;
                let cards = [h1 as usize, h2 as usize, b1 as usize, b2 as usize];
                let mut acc = 0.0;
                for &(t0, t1, rep) in &iv[..m] {
                    if t1 <= t0 {
                        continue;
                    }
                    let (a0, a1) = (t0 * 53, t1 * 53);
                    let mut mass = pk[a1 + 52] - pk[a0 + 52];
                    for &y in &cards {
                        mass -= pk[a1 + y] - pk[a0 + y];
                    }
                    if mass != 0.0 {
                        acc += mass * u3(dh, db, rep);
                    }
                }
                // Add back the six combos made of two of the four cards (removed twice).
                let pairs = [
                    ch as u16,
                    cb,
                    ct[cards[0]][cards[2]],
                    ct[cards[0]][cards[3]],
                    ct[cards[1]][cards[2]],
                    ct[cards[1]][cards[3]],
                ];
                for q in pairs {
                    let r = rk[q as usize];
                    if r != 0.0 {
                        let sq = self.strength[q as usize] as u32;
                        acc += r * u3(dh, db, 2 * sq + 2);
                    }
                }
                total += rb as f64 * acc;
            }
            total as f32
        };
        if out.len() >= 64 {
            out.par_iter_mut().enumerate().for_each(|(h, o)| *o = body(h));
        } else {
            for (h, o) in out.iter_mut().enumerate() {
                *o = body(h);
            }
        }
    }

    /// The traverser has folded; j and k go to showdown and the traverser's value depends only on who
    /// wins (ICM: the other stacks change). Per hand: the total over all (b, c) minus the pairs where c
    /// touches h (about 100 combos, each priced from j's prefix table): O(n * 100).
    fn folded_showdown(&self, out: &mut [f32], j: usize, _k: usize, pk: &[f64], rk: &[f64], u3: &dyn Fn(u32, u32, u32) -> f64) {
        let ns = self.n_strength;
        let ct = combo_table();
        let cc = combo_cards_table();
        let pj = self.prefix(self.hands[j].iter().zip(self.reach[j]).map(|(&c, &r)| (c, r as f64)));
        let rj = self.scatter(j);
        // U by the order of b (j) vs c (k): [b wins, tie, c wins].
        let u = [u3(0, 2, 1), u3(0, 2, 2), u3(0, 1, 2)];
        // Mass of `p` in strength interval [t0, t1) avoiding `cards`, plus add-backs of the combos made
        // of two of them (counted with the payoff of their own class, `class_of`).
        let interval = |p: &[f64], t0: usize, t1: usize, cards: &[usize]| -> f64 {
            if t1 <= t0 {
                return 0.0;
            }
            let (a0, a1) = (t0 * 53, t1 * 53);
            let mut m = p[a1 + 52] - p[a0 + 52];
            for &y in cards {
                m -= p[a1 + y] - p[a0 + y];
            }
            m
        };
        // F(b) = sum over c disjoint from b of rk(c) u(b vs c).
        let mut f = vec![0f64; 1326];
        let mut g = [0f64; 53];
        for (i, &cb) in self.hands[j].iter().enumerate() {
            let r = self.reach[j][i] as f64;
            if r == 0.0 {
                continue;
            }
            let sb = self.strength[cb as usize] as usize;
            let (b1, b2) = cc[cb as usize];
            let cards = [b1 as usize, b2 as usize];
            let v = u[0] * interval(pk, 0, sb, &cards) + u[1] * interval(pk, sb, sb + 1, &cards) + u[2] * interval(pk, sb + 1, ns, &cards)
                + rk[cb as usize] * u[1];
            f[cb as usize] = v;
            g[b1 as usize] += r * v;
            g[b2 as usize] += r * v;
            g[52] += r * v;
        }
        let hands = &self.hands[self.trav];
        let body = |h: usize| -> f32 {
            let ch = hands[h] as usize;
            let (h1, h2) = cc[ch];
            let (h1, h2) = (h1 as usize, h2 as usize);
            let mut v = g[52] - g[h1] - g[h2] + rj[ch] * f[ch];
            // Pairs where c touches h: c = {h1, y}, {h2, y} (y not in h), and c = h.
            let mut sub = |c: usize, other: Option<usize>| {
                let r = rk[c];
                if r == 0.0 {
                    return;
                }
                let sc = self.strength[c] as usize;
                let mut cards = [h1, h2, 0];
                let n = if let Some(o) = other {
                    cards[2] = o;
                    3
                } else {
                    2
                };
                let cards = &cards[..n];
                // b weaker than c: c wins (u[2]); tie u[1]; b stronger u[0].
                let mut m = u[2] * interval(&pj, 0, sc, cards) + u[1] * interval(&pj, sc, sc + 1, cards) + u[0] * interval(&pj, sc + 1, ns, cards);
                for x in 0..n {
                    for y in x + 1..n {
                        let q = ct[cards[x]][cards[y]] as usize;
                        let rq = rj[q];
                        if rq != 0.0 {
                            let sq = self.strength[q] as usize;
                            m += rq * if sq < sc { u[2] } else if sq == sc { u[1] } else { u[0] };
                        }
                    }
                }
                v -= r * m;
            };
            sub(ch, None);
            for y in 0..52usize {
                if y == h1 || y == h2 || self.board >> y & 1 != 0 {
                    continue;
                }
                sub(ct[h1][y] as usize, Some(y));
                sub(ct[h2][y] as usize, Some(y));
            }
            v as f32
        };
        for (h, o) in out.iter_mut().enumerate() {
            *o = body(h);
        }
    }

    /// Three players in, any payoff (ICM, bounties): O(n x 100) per hand. The payoff depends on how h
    /// compares with b and with c, and on b vs c only when b and c are on the same side of h. So the
    /// value is the separable part (masses `M[x][y]` of the 9 comparison cells, as in `fast`, with the
    /// payoff for b < c) plus corrections for b > c and b = c inside the "both weaker" (LL) and "both
    /// stronger" (WW) cells. Those masses come from prefix tables of `reach_j(b) * K(b)`, with `K(b)`
    /// the mass of k's hands weaker than / tied with b and disjoint from it, minus the ~100 pairs where
    /// c touches h; the WW masses are the totals minus LL and the cells between.
    pub fn semi(&self, out: &mut [f32]) {
        let opp = self.opponents();
        let (j, k) = (opp[0], opp[1]);
        let ns = self.n_strength;
        let ct = combo_table();
        let cc = combo_cards_table();
        let uu = |sh: u32, sb: u32, sc: u32| -> f64 {
            let mut s = [None; 3];
            s[self.trav] = Some(sh);
            s[j] = Some(sb);
            s[k] = Some(sc);
            self.u(&s)
        };
        // Representatives: h = 3; weaker 1 / 2, tie 3, stronger 4 / 5.
        let rep = [1u32, 3, 5];
        let mut ubase = [[0f64; 3]; 3];
        for x in 0..3 {
            for y in 0..3 {
                ubase[x][y] = match (x, y) {
                    (0, 0) => uu(3, 1, 2),
                    (2, 2) => uu(3, 4, 5),
                    _ => uu(3, rep[x], rep[y]),
                };
            }
        }
        let ll = [uu(3, 2, 1) - ubase[0][0], uu(3, 1, 1) - ubase[0][0]]; // b > c, b = c
        let ww = [uu(3, 5, 4) - ubase[2][2], uu(3, 4, 4) - ubase[2][2]];
        let rj = self.scatter(j);
        let rk = self.scatter(k);
        let wj = |c: u16, r: f32| (c, r as f64);
        let pj = self.prefix(self.hands[j].iter().zip(self.reach[j]).map(|(&c, &r)| wj(c, r)));
        let pk = self.prefix(self.hands[k].iter().zip(self.reach[k]).map(|(&c, &r)| wj(c, r)));
        let pjk = self.prefix(self.hands[j].iter().zip(self.reach[j]).map(|(&c, &r)| (c, r as f64 * rk[c as usize])));
        // K_lt(b), K_eq(b) for j's hands; weights rj * K.
        let mut wlt = vec![0f64; 1326];
        let mut weq = vec![0f64; 1326];
        for (&cb, &r) in self.hands[j].iter().zip(self.reach[j]) {
            if r == 0.0 {
                continue;
            }
            let sb = self.strength[cb as usize] as usize;
            let (b1, b2) = cc[cb as usize];
            let (b1, b2) = (b1 as usize, b2 as usize);
            let (a0, a1) = (sb * 53, (sb + 1) * 53);
            let klt = pk[a0 + 52] - pk[a0 + b1] - pk[a0 + b2];
            let keq = (pk[a1 + 52] - pk[a0 + 52]) - (pk[a1 + b1] - pk[a0 + b1]) - (pk[a1 + b2] - pk[a0 + b2]) + rk[cb as usize];
            wlt[cb as usize] = r as f64 * klt;
            weq[cb as usize] = r as f64 * keq;
        }
        let qlt = self.prefix(self.hands[j].iter().map(|&c| (c, wlt[c as usize])));
        let qeq = self.prefix(self.hands[j].iter().map(|&c| (c, weq[c as usize])));
        let hands = &self.hands[self.trav];
        let body = |h: usize| -> f32 {
            let ch = hands[h] as usize;
            let (h1, h2) = cc[ch];
            let (h1, h2) = (h1 as usize, h2 as usize);
            let s = self.strength[ch] as usize;
            let ts = [s, s + 1, ns];
            // Separable part: G(X, Y) for cumulative classes, as in `fast`.
            let mut muj = [0.0; 3];
            let mut muk = [0.0; 3];
            let mut dd = [0.0; 3];
            for x in 0..3 {
                let t = ts[x] * 53;
                let own = if x >= 1 { 1.0 } else { 0.0 };
                muj[x] = pj[t + 52] - pj[t + h1] - pj[t + h2] + own * rj[ch];
                muk[x] = pk[t + 52] - pk[t + h1] - pk[t + h2] + own * rk[ch];
                dd[x] = pjk[t + 52] - pjk[t + h1] - pjk[t + h2] + own * rj[ch] * rk[ch];
            }
            let mut sum = [[0f64; 3]; 3];
            for y in 0..52usize {
                if y == h1 || y == h2 || self.board >> y & 1 != 0 {
                    continue;
                }
                let q1 = ct[y][h1] as usize;
                let q2 = ct[y][h2] as usize;
                let (s1, s2) = (self.strength[q1] as usize, self.strength[q2] as usize);
                let mut aj = [0f64; 3];
                let mut ak = [0f64; 3];
                for x in 0..3 {
                    let t = ts[x];
                    let c1 = (s1 < t) as u8 as f64;
                    let c2 = (s2 < t) as u8 as f64;
                    aj[x] = pj[t * 53 + y] - c1 * rj[q1] - c2 * rj[q2];
                    ak[x] = pk[t * 53 + y] - c1 * rk[q1] - c2 * rk[q2];
                }
                for x in 0..3 {
                    for z in 0..3 {
                        sum[x][z] += aj[x] * ak[z];
                    }
                }
            }
            let mut g = [[0f64; 3]; 3];
            for x in 0..3 {
                for z in 0..3 {
                    g[x][z] = muj[x] * muk[z] - sum[x][z] + dd[x.min(z)];
                }
            }
            let gg = |x: isize, z: isize| if x < 0 || z < 0 { 0.0 } else { g[x as usize][z as usize] };
            let mut m = [[0f64; 3]; 3];
            let mut v = 0.0;
            for x in 0..3 {
                for z in 0..3 {
                    let (xi, zi) = (x as isize, z as isize);
                    m[x][z] = gg(xi, zi) - gg(xi - 1, zi) - gg(xi, zi - 1) + gg(xi - 1, zi - 1);
                    v += ubase[x][z] * m[x][z];
                }
            }
            // Masses of ordered pairs b > c and b = c: all, and both weaker than h.
            let avoid = |q: &[f64], w: &[f64], t: usize| -> f64 {
                let a = t * 53;
                q[a + 52] - q[a + h1] - q[a + h2] + if s < t { w[ch] } else { 0.0 }
            };
            let mut all_gt = avoid(&qlt, &wlt, ns);
            let mut all_eq = avoid(&qeq, &weq, ns);
            let mut ll_gt = avoid(&qlt, &wlt, s);
            let mut ll_eq = avoid(&qeq, &weq, s);
            // Remove the pairs where c touches h (b avoids h and c).
            let mut fix = |c: usize, other: Option<usize>| {
                let r = rk[c];
                if r == 0.0 {
                    return;
                }
                let sc = self.strength[c] as usize;
                let mut cards = [h1, h2, 0];
                let n = if let Some(o) = other {
                    cards[2] = o;
                    3
                } else {
                    2
                };
                let cards = &cards[..n];
                let mass = |t0: usize, t1: usize| -> f64 {
                    if t1 <= t0 {
                        return 0.0;
                    }
                    let (a0, a1) = (t0 * 53, t1 * 53);
                    let mut x = pj[a1 + 52] - pj[a0 + 52];
                    for &y in cards {
                        x -= pj[a1 + y] - pj[a0 + y];
                    }
                    for p in 0..n {
                        for q in p + 1..n {
                            let cq = ct[cards[p]][cards[q]] as usize;
                            let sq = self.strength[cq] as usize;
                            if sq >= t0 && sq < t1 {
                                x += rj[cq];
                            }
                        }
                    }
                    x
                };
                all_gt -= r * mass(sc + 1, ns);
                all_eq -= r * mass(sc, sc + 1);
                if sc < s {
                    ll_gt -= r * mass(sc + 1, s);
                    ll_eq -= r * mass(sc, sc + 1);
                }
            };
            fix(ch, None);
            for y in 0..52usize {
                if y == h1 || y == h2 || self.board >> y & 1 != 0 {
                    continue;
                }
                fix(ct[h1][y] as usize, Some(y));
                fix(ct[h2][y] as usize, Some(y));
            }
            let ww_gt = all_gt - ll_gt - m[2][0] - m[2][1] - m[1][0];
            let ww_eq = all_eq - ll_eq - m[1][1];
            v += ll[0] * ll_gt + ll[1] * ll_eq + ww[0] * ww_gt + ww[1] * ww_eq;
            v as f32
        };
        if out.len() >= 256 {
            use rayon::prelude::*;
            out.par_iter_mut().enumerate().for_each(|(h, o)| *o = body(h));
        } else {
            for (h, o) in out.iter_mut().enumerate() {
                *o = body(h);
            }
        }
    }

    /// Four players: whether the traverser's payoff depends only on how its hand compares with each
    /// opponent's (chip EV), checked on every weak order.
    pub fn separable4(&self) -> bool {
        let opp = self.opponents();
        let me = if self.folded[self.trav] { None } else { Some(4u32) };
        // Opponent classes: weaker {1, 2, 3}, tie {4}, stronger {5, 6, 7}.
        let class: [&[u32]; 3] = [&[1, 2, 3], &[4], &[5, 6, 7]];
        for x in 0..3 {
            for y in 0..3 {
                for z in 0..3 {
                    let mut first = None;
                    for &a in class[x] {
                        for &b in class[y] {
                            for &c in class[z] {
                                let mut st = [None; 4];
                                st[self.trav] = me;
                                for (o, v) in opp.iter().zip([a, b, c]) {
                                    st[*o] = (!self.folded[*o]).then_some(v);
                                }
                                let v = self.u(&st);
                                match first {
                                    None => first = Some(v),
                                    Some(f) if f != v => return false,
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
        true
    }

    /// Four players, separable payoff: condition on the last opponent's hand d. For each d, the other two
    /// opponents' reaches lose the hands touching d, and the 3-player fast path runs once per class of d
    /// relative to h (d weaker, tied, stronger: the payoff table sliced accordingly); each hand takes the
    /// slice of its own class. O(n_d x 3 x n x 52) per terminal.
    pub fn four(&self, out: &mut [f32]) {
        let opp = self.opponents();
        // Condition on the opponent with the fewest live hands.
        let l = *opp.iter().min_by_key(|&&p| self.reach[p].iter().filter(|&&x| x != 0.0).count()).unwrap();
        let rest: Vec<usize> = opp.iter().copied().filter(|&p| p != l).collect();
        let view = [self.trav, rest[0], rest[1]];
        let hands3: Vec<Vec<u16>> = view.iter().map(|&p| self.hands[p].clone()).collect();
        let folded3: Vec<bool> = view.iter().map(|&p| self.folded[p]).collect();
        let order3: Option<Vec<Vec<u32>>> = self.order.map(|o| view.iter().map(|&p| o[p].clone()).collect());
        // Three tables for the 3-player view (players 0 = traverser, 1, 2), d weaker / tied / stronger than h.
        let n4 = 4;
        let mut tables = vec![vec![0f32; crate::multiway::payoff::codes(3) * 3]; 3];
        let reps: [Option<u32>; 4] = [None, Some(1), Some(2), Some(3)];
        for (cls, table) in tables.iter_mut().enumerate() {
            for &a in &reps {
                for &b in &reps {
                    for &c in &reps {
                        let s3 = [a, b, c];
                        // Consistent with folds; the traverser's strength (when in) decides d's.
                        if (0..3).any(|i| folded3[i] != s3[i].is_none()) {
                            continue;
                        }
                        let mut st = [None; 4];
                        for i in 0..3 {
                            st[view[i]] = s3[i].map(|v| 2 * v);
                        }
                        let base = a.map_or(4, |v| 2 * v);
                        st[l] = (!self.folded[l]).then_some(match cls {
                            0 => base - 1,
                            1 => base,
                            _ => base + 1,
                        });
                        let code3 = code_of(&s3);
                        for i in 0..3 {
                            table[code3 * 3 + i] = self.table[code_of(&st) * n4 + view[i]];
                        }
                    }
                }
            }
        }
        use rayon::prelude::*;
        let cc = combo_cards_table();
        let n_out = out.len();
        let trav_hands = &self.hands[self.trav];
        let classes = if self.folded[l] { 1 } else { 3 };
        // One conditioning hand d: its contribution to every traverser hand.
        let one = |di: usize, acc: &mut Vec<f64>, tmp: &mut Vec<Vec<f32>>| {
            let cd = self.hands[l][di];
            let rd = self.reach[l][di];
            if rd == 0.0 {
                return;
            }
            let (d1, d2) = cc[cd as usize];
            let dm = 1u64 << d1 | 1u64 << d2;
            let masked: Vec<Vec<f32>> = rest
                .iter()
                .map(|&p| {
                    self.hands[p]
                        .iter()
                        .zip(self.reach[p])
                        .map(|(&c, &r)| {
                            let (a, b) = cc[c as usize];
                            if dm & (1u64 << a | 1u64 << b) != 0 { 0.0 } else { r }
                        })
                        .collect()
                })
                .collect();
            if masked.iter().any(|m| m.iter().all(|&x| x == 0.0)) {
                return;
            }
            let empty: Vec<f32> = vec![];
            let refs: Vec<&[f32]> = vec![&empty, &masked[0], &masked[1]];
            for (cls, t) in tmp.iter_mut().enumerate().take(classes) {
                let term = Terminal {
                    trav: 0,
                    hands: &hands3,
                    strength: self.strength,
                    n_strength: self.n_strength,
                    reach: &refs,
                    table: &tables[cls],
                    folded: &folded3,
                    board: self.board | dm,
                    order: order3.as_deref(),
                };
                term.fast(t);
            }
            let sd = self.strength[cd as usize];
            for (h, a) in acc.iter_mut().enumerate() {
                let ch = trav_hands[h] as usize;
                let (h1, h2) = cc[ch];
                if dm & (1u64 << h1 | 1u64 << h2) != 0 {
                    continue;
                }
                let cls = if classes == 1 {
                    0
                } else {
                    let sh = self.strength[ch];
                    if sd < sh { 0 } else if sd == sh { 1 } else { 2 }
                };
                *a += rd as f64 * tmp[cls][h] as f64;
            }
        };
        let nd = self.hands[l].len();
        let acc: Vec<f64> = (0..nd)
            .into_par_iter()
            .with_min_len(8)
            .fold(
                || (vec![0f64; n_out], vec![vec![0f32; n_out]; 3]),
                |(mut acc, mut tmp), di| {
                    one(di, &mut acc, &mut tmp);
                    (acc, tmp)
                },
            )
            .map(|(acc, _)| acc)
            .reduce(|| vec![0f64; n_out], |mut a, b| {
                for (x, y) in a.iter_mut().zip(b) {
                    *x += y;
                }
                a
            });
        for (o, a) in out.iter_mut().zip(acc) {
            *o = a as f32;
        }
    }
}
