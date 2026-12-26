//! CFR, expected values, best responses and gains for `RefGame3`. As `solve.rs`: no pruning, nothing skipped for any
//! reach, `Vec<f64>` storage, every deal of disjoint hands enumerated.

use super::multi::{Profile3, RNode3, RefGame3};
use super::solve::{discounts, Variant};

fn walk_value(
    rg: &RefGame3,
    cur: &Profile3,
    p: usize,
    ni: usize,
    board: &mut Vec<u8>,
    h: &[usize],
) -> f64 {
    // Value of `p` for the deal `h` under the profile (used for the expected values).
    match &rg.nodes[ni] {
        RNode3::Term { key } => rg.values(key, board, h)[p],
        RNode3::Chance { cards } => {
            let prob = 1.0 / rg.deck_after(board.len());
            let mut v = 0.0;
            for &(c, child) in cards {
                if (0..rg.n).any(|q| {
                    let (a, b) = rg.hands[q][h[q]];
                    a == c || b == c
                }) {
                    continue;
                }
                board.push(c);
                v += prob * walk_value(rg, cur, p, child, board, h);
                board.pop();
            }
            v
        }
        RNode3::Act { player, kids, .. } => {
            let nh = rg.hands[*player].len();
            (0..kids.len())
                .map(|a| cur.0[ni][a * nh + h[*player]] * walk_value(rg, cur, p, kids[a], board, h))
                .sum()
        }
    }
}

/// Expected value of every player under the profile (units).
pub fn ev(rg: &RefGame3, prof: &Profile3) -> Vec<f64> {
    let deals = rg.deals();
    let z: f64 = deals.iter().map(|h| rg.deal_weight(h)).sum();
    (0..rg.n)
        .map(|p| {
            deals
                .iter()
                .map(|h| {
                    let mut board = rg.board.clone();
                    rg.prior(h) * walk_value(rg, prof, p, 0, &mut board, h)
                })
                .sum::<f64>()
                / z
        })
        .collect()
}

/// Best-response value of one hand of `p`: `rho[q][i]` is opponent q's weight times his probability of playing to the
/// node with hand i (`rho[p]` unused).
#[allow(clippy::too_many_arguments)]
fn br_value(
    rg: &RefGame3,
    prof: &Profile3,
    honour: bool,
    p: usize,
    ni: usize,
    board: &mut Vec<u8>,
    hp: usize,
    rho: &[Vec<f64>],
) -> f64 {
    match &rg.nodes[ni] {
        RNode3::Term { key } => {
            let others: Vec<usize> = (0..rg.n).filter(|&q| q != p).collect();
            let mut total = 0.0;
            let mut h = vec![0usize; rg.n];
            h[p] = hp;
            fn rec(
                rg: &RefGame3,
                key: &super::super::multiway::tree::EndKey,
                board: &[u8],
                others: &[usize],
                k: usize,
                h: &mut Vec<usize>,
                rho: &[Vec<f64>],
                w: f64,
                p: usize,
                total: &mut f64,
            ) {
                if k == others.len() {
                    *total += w * rg.values(key, board, h)[p];
                    return;
                }
                let q = others[k];
                for i in 0..rg.hands[q].len() {
                    if rho[q][i] == 0.0 {
                        continue; // contributes exactly nothing to this sum
                    }
                    h[q] = i;
                    // Disjoint from every hand already placed (own hand and earlier opponents).
                    let mut ok = true;
                    let (a, b) = rg.hands[q][i];
                    for &r in std::iter::once(&p).chain(others[..k].iter()) {
                        let (c, d) = rg.hands[r][h[r]];
                        if a == c || a == d || b == c || b == d {
                            ok = false;
                        }
                    }
                    if ok {
                        rec(
                            rg,
                            key,
                            board,
                            others,
                            k + 1,
                            h,
                            rho,
                            w * rho[q][i],
                            p,
                            total,
                        );
                    }
                }
            }
            rec(rg, key, board, &others, 0, &mut h, rho, 1.0, p, &mut total);
            total
        }
        RNode3::Chance { cards } => {
            let prob = 1.0 / rg.deck_after(board.len());
            let mut v = 0.0;
            for &(c, child) in cards {
                let (a, b) = rg.hands[p][hp];
                if a == c || b == c {
                    continue;
                }
                let r2: Vec<Vec<f64>> = (0..rg.n)
                    .map(|q| {
                        if q == p {
                            rho[q].clone()
                        } else {
                            rho[q]
                                .iter()
                                .enumerate()
                                .map(|(i, &x)| {
                                    let (a, b) = rg.hands[q][i];
                                    if a == c || b == c {
                                        0.0
                                    } else {
                                        x
                                    }
                                })
                                .collect()
                        }
                    })
                    .collect();
                board.push(c);
                v += prob * br_value(rg, prof, honour, p, child, board, hp, &r2);
                board.pop();
            }
            v
        }
        RNode3::Act { player, kids, lock } => {
            let q = *player;
            let nh = rg.hands[q].len();
            if q == p {
                let vals: Vec<f64> = kids
                    .iter()
                    .map(|&c| br_value(rg, prof, honour, p, c, board, hp, rho))
                    .collect();
                match lock.as_ref().filter(|(mask, _)| honour && mask[hp]) {
                    Some((_, row)) => (0..kids.len()).map(|a| row[a * nh + hp] * vals[a]).sum(),
                    None => vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                }
            } else {
                let mut v = 0.0;
                for (a, &c) in kids.iter().enumerate() {
                    let mut r2 = rho.to_vec();
                    r2[q] = rho[q]
                        .iter()
                        .enumerate()
                        .map(|(i, &x)| x * prof.0[ni][a * nh + i])
                        .collect();
                    v += br_value(rg, prof, honour, p, c, board, hp, &r2);
                }
                v
            }
        }
    }
}

/// Each player's best-response value (units) against the others' strategies in `prof`.
/// `honour_locks`: a nodelocked hand plays its locked row in its own best response (as every engine does); false lets
/// every hand deviate (what the 3-way engine did until 2026-12-25: a locked player's gain then counts what the lock costs).
pub fn best_response(rg: &RefGame3, prof: &Profile3, honour_locks: bool) -> Vec<f64> {
    let honour = honour_locks;
    let deals = rg.deals();
    let z: f64 = deals.iter().map(|h| rg.deal_weight(h)).sum();
    (0..rg.n)
        .map(|p| {
            let mut total = 0.0;
            for hp in 0..rg.hands[p].len() {
                // Opponent weights, zeroed where the hand shares a card with ours.
                let rho: Vec<Vec<f64>> = (0..rg.n)
                    .map(|q| {
                        if q == p {
                            vec![]
                        } else {
                            (0..rg.hands[q].len())
                                .map(|i| {
                                    let (a, b) = rg.hands[q][i];
                                    let (c, d) = rg.hands[p][hp];
                                    if a == c || a == d || b == c || b == d {
                                        0.0
                                    } else {
                                        rg.weights[q][i]
                                    }
                                })
                                .collect()
                        }
                    })
                    .collect();
                let mut board = rg.board.clone();
                total += rg.weights[p][hp] * br_value(rg, prof, honour, p, 0, &mut board, hp, &rho);
            }
            total / z
        })
        .collect()
}

/// Per hand of `p` at the root: the value summed over the others' deals (his best response with `best`, his locked hands
/// keeping their rows), and the weight it is summed over.
pub fn hand_values(rg: &RefGame3, prof: &Profile3, p: usize, best: bool) -> (Vec<f64>, Vec<f64>) {
    let nh = rg.hands[p].len();
    let (mut v, mut w) = (vec![0.0; nh], vec![0.0; nh]);
    for h in rg.deals() {
        let others: f64 = (0..rg.n)
            .filter(|&q| q != p)
            .map(|q| rg.weights[q][h[q]])
            .product();
        w[h[p]] += others * rg.weight_of(&rg.board, &h);
        if !best {
            v[h[p]] += others * walk_value(rg, prof, p, 0, &mut rg.board.clone(), &h);
        }
    }
    if best {
        for (hp, x) in v.iter_mut().enumerate() {
            let rho: Vec<Vec<f64>> = (0..rg.n)
                .map(|q| if q == p { vec![] } else { rg.weights[q].clone() })
                .collect();
            *x = br_value(rg, prof, true, p, 0, &mut rg.board.clone(), hp, &rho);
        }
    }
    (v, w)
}

/// Each player's best-response gain (best response minus value) under the profile, and the values.
pub fn gains(rg: &RefGame3, prof: &Profile3, honour_locks: bool) -> (Vec<f64>, Vec<f64>) {
    let e = ev(rg, prof);
    let b = best_response(rg, prof, honour_locks);
    (b.iter().zip(&e).map(|(b, e)| b - e).collect(), e)
}

pub struct Solver3<'a> {
    pub rg: &'a RefGame3,
    pub variant: Variant,
    pub iteration: u32,
    pub regrets: Vec<Vec<f64>>,
    pub sums: Vec<Vec<f64>>,
    cur: Vec<Vec<f64>>,
    dr: Vec<Vec<f64>>,
    ds: Vec<Vec<f64>>,
    visits: Vec<Vec<f64>>,
    /// As `Solver::touched`.
    pub touched: Vec<Vec<bool>>,
    /// Decisions the last pass's traverser came to with some hand, or every other player did (the engine skips the rest).
    pub reached: Vec<bool>,
    deals: Vec<Vec<usize>>,
}

impl<'a> Solver3<'a> {
    pub fn new(rg: &'a RefGame3, variant: Variant) -> Solver3<'a> {
        let shape: Vec<Vec<f64>> = rg
            .nodes
            .iter()
            .map(|n| match n {
                RNode3::Act { player, kids, .. } => vec![0.0; kids.len() * rg.hands[*player].len()],
                _ => vec![],
            })
            .collect();
        let mut s = Solver3 {
            rg,
            variant,
            iteration: 0,
            regrets: shape.clone(),
            sums: shape.clone(),
            cur: shape.clone(),
            dr: shape.clone(),
            ds: shape.clone(),
            visits: shape.clone(),
            reached: vec![false; shape.len()],
            touched: shape.iter().map(|v| vec![false; v.len()]).collect(),
            deals: rg.deals(),
        };
        s.refresh();
        s
    }

    fn refresh(&mut self) {
        for (i, n) in self.rg.nodes.iter().enumerate() {
            if let RNode3::Act { player, kids, lock } = n {
                let nh = self.rg.hands[*player].len();
                let k = kids.len();
                for h in 0..nh {
                    if let Some((mask, row)) = lock {
                        if mask[h] {
                            for a in 0..k {
                                self.cur[i][a * nh + h] = row[a * nh + h];
                            }
                            continue;
                        }
                    }
                    let pos: f64 = (0..k).map(|a| self.regrets[i][a * nh + h].max(0.0)).sum();
                    for a in 0..k {
                        self.cur[i][a * nh + h] = if pos > 0.0 {
                            self.regrets[i][a * nh + h].max(0.0) / pos
                        } else {
                            1.0 / k as f64
                        };
                    }
                }
            }
        }
    }

    /// Replace the state (see `Solver::load`).
    pub fn load(&mut self, regrets: Vec<Vec<f64>>, sums: Vec<Vec<f64>>, iteration: u32) {
        self.regrets = regrets;
        self.sums = sums;
        self.iteration = iteration;
    }

    /// The current (regret-matching) strategy.
    pub fn current(&mut self) -> Profile3 {
        self.refresh();
        Profile3(self.cur.clone())
    }

    pub fn average(&self) -> Profile3 {
        let mut out = vec![vec![]; self.rg.nodes.len()];
        for (i, n) in self.rg.nodes.iter().enumerate() {
            if let RNode3::Act { player, kids, lock } = n {
                let nh = self.rg.hands[*player].len();
                let k = kids.len();
                out[i] = vec![0.0; k * nh];
                for h in 0..nh {
                    if let Some((mask, row)) = lock {
                        if mask[h] {
                            for a in 0..k {
                                out[i][a * nh + h] = row[a * nh + h];
                            }
                            continue;
                        }
                    }
                    let s: f64 = (0..k).map(|a| self.sums[i][a * nh + h]).sum();
                    for a in 0..k {
                        out[i][a * nh + h] = if s > 0.0 {
                            self.sums[i][a * nh + h] / s
                        } else {
                            1.0 / k as f64
                        };
                    }
                }
            }
        }
        Profile3(out)
    }

    pub fn iterate(&mut self) {
        self.iteration += 1;
        for trav in 0..self.rg.n {
            self.pass(trav);
        }
    }

    pub fn run(&mut self, n: u32) {
        for _ in 0..n {
            self.iterate();
        }
    }

    /// One traverser's pass from the state held (iteration `self.iteration`): his regrets and sums change.
    pub fn pass(&mut self, trav: usize) {
        self.refresh();
        self.reached.iter_mut().for_each(|x| *x = false);
        for v in self
            .dr
            .iter_mut()
            .chain(self.ds.iter_mut())
            .chain(self.visits.iter_mut())
        {
            v.iter_mut().for_each(|x| *x = 0.0);
        }
        let rg = self.rg;
        let deals = std::mem::take(&mut self.deals);
        for h in &deals {
            let mut board = rg.board.clone();
            let reach = vec![1.0; rg.n];
            walk(
                rg,
                &self.cur,
                &mut self.dr,
                &mut self.ds,
                &mut self.visits,
                &mut self.reached,
                trav,
                0,
                &mut board,
                h,
                &reach,
                1.0,
            );
        }
        self.deals = deals;
        let t = self.iteration as f64;
        let (pos, neg, strat, floor) = discounts(self.variant, t);
        for (i, n) in rg.nodes.iter().enumerate() {
            let RNode3::Act { player, lock, .. } = n else {
                continue;
            };
            if *player != trav {
                continue;
            }
            let nh = rg.hands[trav].len();
            for x in 0..self.regrets[i].len() {
                let h = x % nh;
                if lock.as_ref().is_some_and(|(mask, _)| mask[h]) {
                    continue;
                }
                self.touched[i][x] = self.dr[i][x] != 0.0 || self.ds[i][x] != 0.0;
                let r = self.regrets[i][x];
                let mut r2 = r * if r > 0.0 { pos } else { neg } + self.dr[i][x];
                if floor {
                    r2 = r2.max(0.0);
                }
                let add = self.ds[i][x] / self.visits[i][x].max(1.0);
                let weight = if self.variant == Variant::PlusLinear {
                    t
                } else {
                    1.0
                };
                self.sums[i][x] = self.sums[i][x] * strat + weight * add;
                self.regrets[i][x] = r2;
            }
        }
    }

    /// Whether any deal brought this decision's hand here in the last pass.
    pub fn visited(&self, node: usize, entry: usize) -> bool {
        self.visits[node][entry] > 0.0
    }

    /// Best-response gain of every player against the average strategies.
    pub fn gains(&self) -> Vec<f64> {
        gains(self.rg, &self.average(), true).0
    }
}

#[allow(clippy::too_many_arguments)]
fn walk(
    rg: &RefGame3,
    cur: &[Vec<f64>],
    dr: &mut [Vec<f64>],
    ds: &mut [Vec<f64>],
    vis: &mut [Vec<f64>],
    seen: &mut [bool],
    trav: usize,
    ni: usize,
    board: &mut Vec<u8>,
    h: &[usize],
    reach: &[f64],
    pc: f64,
) -> f64 {
    match &rg.nodes[ni] {
        RNode3::Term { key } => rg.values(key, board, h)[trav],
        RNode3::Chance { cards } => {
            let prob = 1.0 / rg.deck_after(board.len());
            let mut v = 0.0;
            for &(c, child) in cards {
                if (0..rg.n).any(|q| {
                    let (a, b) = rg.hands[q][h[q]];
                    a == c || b == c
                }) {
                    continue;
                }
                board.push(c);
                v += prob
                    * walk(
                        rg,
                        cur,
                        dr,
                        ds,
                        vis,
                        seen,
                        trav,
                        child,
                        board,
                        h,
                        reach,
                        pc * prob,
                    );
                board.pop();
            }
            v
        }
        RNode3::Act { player, kids, .. } => {
            let q = *player;
            let nh = rg.hands[q].len();
            let k = kids.len();
            let hq = h[q];
            seen[ni] |= reach[trav] > 0.0 || (0..rg.n).all(|o| o == trav || reach[o] > 0.0);
            let sig = |a: usize| cur[ni][a * nh + hq];
            let vals: Vec<f64> = (0..k)
                .map(|a| {
                    let mut r2 = reach.to_vec();
                    r2[q] *= sig(a);
                    walk(rg, cur, dr, ds, vis, seen, trav, kids[a], board, h, &r2, pc)
                })
                .collect();
            if q == trav {
                let v: f64 = (0..k).map(|a| sig(a) * vals[a]).sum();
                // Weight of the other players: their prior weights times their reach, and the chance probability.
                let w: f64 = (0..rg.n)
                    .filter(|&o| o != trav)
                    .map(|o| rg.weights[o][h[o]] * reach[o])
                    .product::<f64>()
                    * pc;
                for a in 0..k {
                    dr[ni][a * nh + hq] += w * (vals[a] - v);
                    ds[ni][a * nh + hq] += rg.weights[trav][h[trav]] * reach[trav] * sig(a);
                    vis[ni][a * nh + hq] += 1.0;
                }
                v
            } else {
                (0..k).map(|a| sig(a) * vals[a]).sum()
            }
        }
    }
}
