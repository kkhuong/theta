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

use super::game::{RNode, RefGame};
use crate::solver::Game;

/// A strategy profile: per node a table `actions x hands` (action-major) of the node's player, empty for non-decisions.
#[derive(Clone)]
pub struct Profile(pub Vec<Vec<f64>>);

impl Profile {
    /// The engine's average strategies at every decision (what `Game::strategy_at` reads; nodelocked hands play their
    /// locked rows).
    pub fn from_game(rg: &RefGame, g: &Game) -> Result<Profile, String> {
        let mut out = vec![vec![]; rg.nodes.len()];
        for (i, n) in rg.nodes.iter().enumerate() {
            if let RNode::Act { player, kids, .. } = n {
                let (p, s) = g.strategy_at(&rg.paths[i])?;
                if p != *player || s.len() != kids.len() * rg.hands[p].len() {
                    return Err(format!("strategy shape mismatch at {}", rg.paths[i]));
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
    total / z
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

    fn pass(&mut self, trav: usize) {
        self.refresh();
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
        let (pos, neg, strat) = match self.variant {
            Variant::Dcfr => {
                let prev = t - 1.0;
                let p = if prev > 0.0 {
                    prev.powf(1.5) / (prev.powf(1.5) + 1.0)
                } else {
                    0.0
                };
                (
                    p,
                    if prev > 0.0 { 0.5 } else { 0.0 },
                    (prev / t) * (prev / t),
                )
            }
            _ => (1.0, 1.0, 1.0),
        };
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
                match self.variant {
                    Variant::PlusLinear => {
                        r2 = r2.max(0.0);
                        self.sums[i][x] += t * self.delta_s[i][x] / self.visits[i][x].max(1.0);
                    }
                    Variant::Vanilla => {
                        self.sums[i][x] += self.delta_s[i][x] / self.visits[i][x].max(1.0)
                    }
                    Variant::Dcfr => {
                        self.sums[i][x] = self.sums[i][x] * strat
                            + self.delta_s[i][x] / self.visits[i][x].max(1.0)
                    }
                }
                self.regrets[i][x] = r2;
            }
        }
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
            let q = *player;
            let n = rg.hands[q].len();
            let k = kids.len();
            let hq = h[q];
            let sig = |a: usize| cur[ni][a * n + hq];
            let vals: Vec<f64> = (0..k)
                .map(|a| {
                    let mut r2 = reach;
                    r2[q] *= sig(a);
                    walk(rg, cur, dr, ds, vis, trav, kids[a], board, h, r2, pc)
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
