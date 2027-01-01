//! The reference's own CFR, strategy evaluation, best response and exploitability, over `RefGame`'s explicit nodes.
//!
//! No pruning of any kind: every pair of compatible hands walks the whole tree on every pass, zero reach included, so
//! a decision below a line nobody reaches is visited like any other. Regrets and strategy sums are plain
//! `Vec<f64>` per decision, action-major (`actions x hands` of the acting player). f64 everywhere, no SIMD, no
//! `unsafe`, no suit isomorphism, no chance sampling.
//!
//! Counterfactual value of a hand `h` of the traverser at a decision: the sum over the opponent's compatible hands
//! `j` of `weight[j] * reach_opp(j) * chance_prob * payoff-under-the-strategies`. The pass for a traverser (alternating
//! updates: player 0's pass, then player 1's, each reading the other's updated strategy) adds those into a delta
//! buffer and applies it, with the variant's discount, when the pass ends.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::game::{RNode, RefGame};
use crate::solver::Game;

/// A strategy profile: per node a table `actions x hands` (action-major) of the node's player, empty for non-decisions.
#[derive(Clone)]
pub struct Profile(pub Vec<Vec<f64>>);

impl Profile {
    /// The engine's average strategies at every decision (what `Game::strategy_at` reads; nodelocked hands play their
    /// locked rows).
    pub fn from_game(rg: &RefGame, g: &Game) -> Result<Profile, Error> {
        let mut out = vec![vec![]; rg.nodes.len()];
        for (i, n) in rg.nodes.iter().enumerate() {
            if let RNode::Act { player, kids, .. } = n {
                let (p, s) = g.strategy_at(&rg.paths[i])?;
                if p != *player || s.len() != kids.len() * rg.hands[p].len() {
                    return Err(err!("strategy shape mismatch at {}", rg.paths[i]));
                }
                out[i] = s.iter().map(|&x| x as f64).collect();
            }
        }
        Ok(Profile(out))
    }

    /// Every decision plays uniformly.
    pub fn uniform(rg: &RefGame) -> Profile {
        Profile(
            rg.nodes
                .iter()
                .map(|n| match n {
                    RNode::Act { player, kids, .. } => {
                        vec![1.0 / kids.len() as f64; kids.len() * rg.hands[*player].len()]
                    }
                    _ => vec![],
                })
                .collect(),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// Both players follow the profile.
    Play,
    /// The player being valued picks the best action at each of his decisions (except nodelocked hands).
    BestResponse,
}

/// Value of one hand of player `p`, summed over the opponent's hands (`reach_o` has each opponent hand's weight times
/// its probability of playing to `node`), under `profile`.
#[allow(clippy::too_many_arguments)]
fn hand_value(
    rg: &RefGame,
    profile: &Profile,
    mode: Mode,
    p: usize,
    ni: usize,
    board: &mut Vec<u8>,
    h: usize,
    reach_o: &[f64],
) -> f64 {
    match &rg.nodes[ni] {
        t @ (RNode::Fold { .. } | RNode::Show { .. }) => {
            let mut v = 0.0;
            for (j, &r) in reach_o.iter().enumerate() {
                if r == 0.0 {
                    // Adds nothing; this is a sum, not a branch on the game (no tree node is skipped here).
                    continue;
                }
                let hh = if p == 0 { [h, j] } else { [j, h] };
                v += r * rg.payoff(t, board, p, hh);
            }
            v
        }
        RNode::Chance { cards } => {
            let prob = 1.0 / rg.deck_after(board.len());
            let mut v = 0.0;
            for &(c, child) in cards {
                if rg.card_in(p, h, c) {
                    continue; // we hold it: it cannot come
                }
                let ro: Vec<f64> = reach_o
                    .iter()
                    .enumerate()
                    .map(|(j, &r)| if rg.card_in(1 - p, j, c) { 0.0 } else { r })
                    .collect();
                board.push(c);
                v += prob * hand_value(rg, profile, mode, p, child, board, h, &ro);
                board.pop();
            }
            v
        }
        RNode::Act { player, kids, lock } => {
            let q = *player;
            let n = rg.hands[q].len();
            let k = kids.len();
            if q == p {
                let vals: Vec<f64> = kids
                    .iter()
                    .map(|&c| hand_value(rg, profile, mode, p, c, board, h, reach_o))
                    .collect();
                let locked = lock.as_ref().filter(|(mask, _)| mask[h]);
                if mode == Mode::BestResponse && locked.is_none() {
                    vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
                } else if let (Mode::BestResponse, Some((_, row))) = (mode, locked) {
                    (0..k).map(|a| row[a * n + h] * vals[a]).sum()
                } else {
                    (0..k).map(|a| profile.0[ni][a * n + h] * vals[a]).sum()
                }
            } else {
                let mut v = 0.0;
                for (a, &c) in kids.iter().enumerate() {
                    let ro: Vec<f64> = reach_o
                        .iter()
                        .enumerate()
                        .map(|(j, &r)| r * profile.0[ni][a * n + j])
                        .collect();
                    v += hand_value(rg, profile, mode, p, c, board, h, &ro);
                }
                v
            }
        }
    }
}

fn player_value(rg: &RefGame, profile: &Profile, mode: Mode, p: usize) -> f64 {
    let z = rg.pair_weight();
    let mut total = 0.0;
    for h in 0..rg.hands[p].len() {
        let reach_o: Vec<f64> = (0..rg.hands[1 - p].len())
            .map(|j| {
                let ok = if p == 0 {
                    rg.compatible(h, j)
                } else {
                    rg.compatible(j, h)
                };
                if ok {
                    rg.weights[1 - p][j]
                } else {
                    0.0
                }
            })
            .collect();
        if reach_o.iter().all(|&r| r == 0.0) {
            continue; // this hand has no opponent: weight 0 in every sum
        }
        let mut board = rg.board.clone();
        total += rg.weights[p][h] * hand_value(rg, profile, mode, p, 0, &mut board, h, &reach_o);
    }
    rg.zero[p] + total / z
}

/// At decision `target`: per hand of `p`, the summed value under `profile` (his best response from there with
/// `best`), and the opponent weight it is summed over (compatible hands' reach, times the bunching weight of the board
/// there); and `p`'s own reach. Reaches: starting weights times the strategies along the way, dealt cards removed.
pub fn node_values(
    rg: &RefGame,
    profile: &Profile,
    p: usize,
    target: usize,
    best: bool,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let mut reach = [rg.weights[0].clone(), rg.weights[1].clone()];
    let mut board = rg.board.clone();
    let mut at = 0;
    let goal = &rg.paths[target];
    while at != target {
        let inside = |c: usize| {
            goal == &rg.paths[c] || goal.starts_with(&format!("{}:", rg.paths[c]))
        };
        match &rg.nodes[at] {
            RNode::Act { player, kids, .. } => {
                let a = kids.iter().position(|&c| inside(c)).expect("on the path");
                let n = rg.hands[*player].len();
                for h in 0..n {
                    reach[*player][h] *= profile.0[at][a * n + h];
                }
                at = kids[a];
            }
            RNode::Chance { cards } => {
                let &(c, k) = cards.iter().find(|x| inside(x.1)).expect("on the path");
                for q in 0..2 {
                    for h in 0..reach[q].len() {
                        if rg.card_in(q, h, c) {
                            reach[q][h] = 0.0;
                        }
                    }
                }
                board.push(c);
                at = k;
            }
            _ => unreachable!("a terminal on the path"),
        }
    }
    let mode = if best { Mode::BestResponse } else { Mode::Play };
    let nh = rg.hands[p].len();
    let (mut v, mut w) = (vec![0.0; nh], vec![0.0; nh]);
    for h in 0..nh {
        if rg.board.len() < board.len()
            && board[rg.board.len()..].iter().any(|&c| rg.card_in(p, h, c))
        {
            continue;
        }
        let pair = |j: usize| if p == 0 { [h, j] } else { [j, h] };
        let ro: Vec<f64> = (0..rg.hands[1 - p].len())
            .map(|j| {
                let hh = pair(j);
                if rg.compatible(hh[0], hh[1]) {
                    reach[1 - p][j]
                } else {
                    0.0
                }
            })
            .collect();
        w[h] = (0..ro.len())
            .filter(|&j| ro[j] > 0.0)
            .map(|j| ro[j] * rg.weight_of(&board, pair(j)))
            .sum();
        v[h] = rg.zero[p] * w[h] + hand_value(rg, profile, mode, p, target, &mut board, h, &ro);
    }
    (v, w, reach[p].clone())
}

/// Expected payoff of each player when both follow `profile`.
pub fn ev(rg: &RefGame, profile: &Profile) -> [f64; 2] {
    [
        player_value(rg, profile, Mode::Play, 0),
        player_value(rg, profile, Mode::Play, 1),
    ]
}

/// Each player's best-response value against the other's strategy in `profile`.
pub fn best_response(rg: &RefGame, profile: &Profile) -> [f64; 2] {
    [
        player_value(rg, profile, Mode::BestResponse, 0),
        player_value(rg, profile, Mode::BestResponse, 1),
    ]
}

/// Exploitability in chips: `(BR0 + BR1 - EV0 - EV1) / 2`, and the two best-response values.
pub fn exploitability(rg: &RefGame, profile: &Profile) -> (f64, [f64; 2]) {
    let br = best_response(rg, profile);
    let e = ev(rg, profile);
    ((br[0] + br[1] - e[0] - e[1]) / 2.0, br)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Variant {
    /// Plain CFR: regrets add up, the average weights every iteration the same.
    Vanilla,
    /// Linear averaging on top of regret flooring at 0 (CFR+): sums weighted by the iteration number.
    PlusLinear,
    /// DCFR with alpha 1.5, beta 0 (negative regrets halve), gamma 2: the discounts the engine's default kernel
    /// documents (`fast`), written out again here.
    Dcfr,
    /// DCFR with gamma 3 and 4.
    DcfrG3,
    DcfrG4,
    /// CFR+ as the 3-way solver keeps it: the same averages with the sums scaled down by `t` (`S (t-1)/t + reach sigma`).
    PlusScaled,
    /// Linear CFR: regrets and sums both discounted by a linear weight.
    Linear,
    /// DCFR+: positive regrets discounted with alpha 1.5, floored at 0, averaging gamma 4.
    DcfrPlus,
}

/// (positive regrets', negative regrets', sums') factor of iteration `t` (1-based) and whether regrets are floored at 0,
/// from the published definitions of the variants: DCFR(alpha, beta, gamma) multiplies positive regrets by
/// `(t-1)^alpha / ((t-1)^alpha + 1)`, negative ones by the same with beta, the sums by `((t-1) / t)^gamma`.
/// `Vanilla` and `PlusLinear` keep every factor at 1 (`PlusLinear` weights its increments by `t` instead).
pub fn discounts(v: Variant, t: f64) -> (f64, f64, f64, bool) {
    let prev = t - 1.0;
    let alpha = |a: f64| {
        if prev > 0.0 {
            prev.powf(a) / (prev.powf(a) + 1.0)
        } else {
            0.0
        }
    };
    match v {
        Variant::Vanilla => (1.0, 1.0, 1.0, false),
        Variant::PlusLinear => (1.0, 1.0, 1.0, true),
        Variant::PlusScaled => (1.0, 1.0, prev / t, true),
        Variant::Dcfr | Variant::DcfrG3 | Variant::DcfrG4 => (
            alpha(1.5),
            if prev > 0.0 { 0.5 } else { 0.0 },
            (prev / t).powi(match v {
                Variant::DcfrG3 => 3,
                Variant::DcfrG4 => 4,
                _ => 2,
            }),
            false,
        ),
        Variant::Linear => (alpha(1.0), alpha(1.0), prev / t, false),
        Variant::DcfrPlus => (alpha(1.5), 0.0, (prev / t).powi(4), true),
    }
}

pub struct Solver<'a> {
    pub rg: &'a RefGame,
    pub variant: Variant,
    pub iteration: u32,
    pub regrets: Vec<Vec<f64>>,
    pub sums: Vec<Vec<f64>>,
    cur: Vec<Vec<f64>>,
    delta_r: Vec<Vec<f64>>,
    delta_s: Vec<Vec<f64>>,
    /// How many times a pass visited each (decision, hand): the strategy-sum delta is divided by it (one add per hand).
    visits: Vec<Vec<f64>>,
    /// Entries (decision, action, hand) that the last iteration's pass gave a nonzero regret or strategy-sum increment: the
    /// engine skips a subtree nobody reaches (README), so step comparisons look at these only.
    pub touched: Vec<Vec<bool>>,
    /// Decisions some hand of either player came to in the last pass (the engine skips the others, README).
    pub reached: Vec<bool>,
}

impl<'a> Solver<'a> {
    pub fn new(rg: &'a RefGame, variant: Variant) -> Solver<'a> {
        let shape: Vec<Vec<f64>> = rg
            .nodes
            .iter()
            .map(|n| match n {
                RNode::Act { player, kids, .. } => vec![0.0; kids.len() * rg.hands[*player].len()],
                _ => vec![],
            })
            .collect();
        Solver {
            rg,
            variant,
            iteration: 0,
            regrets: shape.clone(),
            sums: shape.clone(),
            cur: shape.clone(),
            delta_r: shape.clone(),
            delta_s: shape.clone(),
            visits: shape.clone(),
            reached: vec![false; shape.len()],
            touched: shape.iter().map(|v| vec![false; v.len()]).collect(),
        }
    }

    /// The regret-matching strategy of every decision from the current regrets (nodelocked hands: their row).
    fn refresh(&mut self) {
        for (i, n) in self.rg.nodes.iter().enumerate() {
            if let RNode::Act { player, kids, lock } = n {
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

    /// Replace the state (regrets and sums per decision, the iteration count): used to compare one step at a time from the
    /// state the engine reached, so that an exact tie that f32 breaks the other way (a regret that is 0 in f64 and a
    /// rounding error in f32) cannot grow into a difference.
    pub fn load(&mut self, regrets: Vec<Vec<f64>>, sums: Vec<Vec<f64>>, iteration: u32) {
        self.regrets = regrets;
        self.sums = sums;
        self.iteration = iteration;
    }

    /// The current (last-iterate) strategy as a profile.
    pub fn current(&mut self) -> Profile {
        self.refresh();
        Profile(self.cur.clone())
    }

    /// The average strategy (per hand, normalised sums; uniform where a hand's sums are all zero).
    pub fn average(&self) -> Profile {
        let mut out = vec![vec![]; self.rg.nodes.len()];
        for (i, n) in self.rg.nodes.iter().enumerate() {
            if let RNode::Act { player, kids, lock } = n {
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
        Profile(out)
    }

    /// One iteration: a pass for player 0, then one for player 1.
    pub fn iterate(&mut self) {
        self.iteration += 1;
        for trav in 0..2 {
            self.pass(trav);
        }
    }

    pub fn run(&mut self, iterations: u32) {
        for _ in 0..iterations {
            self.iterate();
        }
    }

    /// One traverser's pass from the state held (iteration `self.iteration`): his regrets and sums change.
    pub fn pass(&mut self, trav: usize) {
        self.refresh();
        self.reached.iter_mut().for_each(|x| *x = false);
        for v in self
            .delta_r
            .iter_mut()
            .chain(self.delta_s.iter_mut())
            .chain(self.visits.iter_mut())
        {
            v.iter_mut().for_each(|x| *x = 0.0);
        }
        let rg = self.rg;
        for h0 in 0..rg.hands[0].len() {
            for h1 in 0..rg.hands[1].len() {
                if !rg.compatible(h0, h1) {
                    continue;
                }
                let mut board = rg.board.clone();
                walk(
                    rg,
                    &self.cur,
                    &mut self.delta_r,
                    &mut self.delta_s,
                    &mut self.visits,
                    &mut self.reached,
                    trav,
                    0,
                    &mut board,
                    [h0, h1],
                    [1.0, 1.0],
                    1.0,
                );
            }
        }
        // Apply the pass's deltas to the traverser's decisions with the variant's discount.
        let t = self.iteration as f64;
        let (pos, neg, strat, floor) = discounts(self.variant, t);
        for (i, n) in rg.nodes.iter().enumerate() {
            let RNode::Act { player, lock, .. } = n else {
                continue;
            };
            if *player != trav {
                continue;
            }
            let nh = rg.hands[trav].len();
            for x in 0..self.regrets[i].len() {
                let h = x % nh;
                if lock.as_ref().is_some_and(|(mask, _)| mask[h]) {
                    continue; // a locked hand does not learn
                }
                self.touched[i][x] = self.delta_r[i][x] != 0.0 || self.delta_s[i][x] != 0.0;
                let r = self.regrets[i][x];
                let mut r2 = r * if r > 0.0 { pos } else { neg } + self.delta_r[i][x];
                if floor {
                    r2 = r2.max(0.0);
                }
                let add = self.delta_s[i][x] / self.visits[i][x].max(1.0);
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

    /// Exploitability of the average strategy.
    pub fn exploitability(&self) -> f64 {
        exploitability(self.rg, &self.average()).0
    }
}

/// The traverser's utility at `ni` for the hand pair `h` (given both reach the node with `reach`, and the chance
/// events so far had probability `pc`), adding the counterfactual regrets and strategy sums of his decisions to the
/// deltas on the way. Visits every node below every node: nothing is skipped for any reach.
#[allow(clippy::too_many_arguments)]
fn walk(
    rg: &RefGame,
    cur: &[Vec<f64>],
    dr: &mut [Vec<f64>],
    ds: &mut [Vec<f64>],
    vis: &mut [Vec<f64>],
    seen: &mut [bool],
    trav: usize,
    ni: usize,
    board: &mut Vec<u8>,
    h: [usize; 2],
    reach: [f64; 2],
    pc: f64,
) -> f64 {
    match &rg.nodes[ni] {
        t @ (RNode::Fold { .. } | RNode::Show { .. }) => rg.payoff(t, board, trav, h),
        RNode::Chance { cards } => {
            let prob = 1.0 / rg.deck_after(board.len());
            let mut v = 0.0;
            for &(c, child) in cards {
                if rg.card_in(0, h[0], c) || rg.card_in(1, h[1], c) {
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
        RNode::Act { player, kids, .. } => {
            seen[ni] |= reach[0] > 0.0 || reach[1] > 0.0;
            let q = *player;
            let n = rg.hands[q].len();
            let k = kids.len();
            let hq = h[q];
            let sig = |a: usize| cur[ni][a * n + hq];
            let vals: Vec<f64> = (0..k)
                .map(|a| {
                    let mut r2 = reach;
                    r2[q] *= sig(a);
                    walk(rg, cur, dr, ds, vis, seen, trav, kids[a], board, h, r2, pc)
                })
                .collect();
            if q == trav {
                let v: f64 = (0..k).map(|a| sig(a) * vals[a]).sum();
                let opp = 1 - trav;
                let w = rg.weights[opp][h[opp]] * reach[opp] * pc;
                for a in 0..k {
                    dr[ni][a * n + hq] += w * (vals[a] - v);
                    ds[ni][a * n + hq] += rg.weights[trav][h[trav]] * reach[trav] * sig(a);
                    vis[ni][a * n + hq] += 1.0;
                }
                v
            } else {
                (0..k).map(|a| sig(a) * vals[a]).sum()
            }
        }
    }
}
