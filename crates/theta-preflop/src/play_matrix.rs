//! A one-street betting game with matrix leaves, solved with Discounted CFR (alpha 1.5,
//! beta 0, gamma 2; alternating updates), as Play vs theta's preflop blueprint and its
//! depth-limited flop solver use it (theta-api `play`; moved here from theta-api in refactor phase 2).
//!
//! The game: one street of betting between player 0 and player 1 (either may act first),
//! each holding one of its `n[p]` hands with a starting weight. A pair of hands `(h, v)` has a
//! weight `W[h][v]` (0 when they share a card; combo-pair counts for hand classes) and player
//! 0's equity `E[h][v]`. Terminals:
//!
//! - a fold: the other player takes the pot;
//! - an all-in showdown: each player takes its equity of the pot;
//! - a leaf (the street ends with chips behind): the rest of the hand is not played out;
//!   the players share the pot by equity, except that the player out of position after this
//!   street keeps only `1 - d` of its equity share (the rest goes to the player in position).
//!   `d` is the leaf's realization discount, a model of the positional edge (docs/reference/play.md).
//!
//! Utilities are chips relative to the subgame's start: what a player takes from the pot minus
//! what it put in since the root. They sum to the dead pot at the root (zero-sum).

use rayon::prelude::*;
use theta_runtime::gains::{Gains, Reached, Rule};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Term {
    Fold { folder: usize },
    Showdown { allin: bool, discount: f32 },
    /// The gadget's "take the alternative" terminal: the gadget player's hand gets its value
    /// from the previous solve (`Gadget::alt`), the other player the rest of the dead pot.
    Alt,
}

/// Safe re-solving (Burch, Johanson & Bowling 2014; Moravcik et al. 2016; Brown & Sandholm 2017):
/// the opponent's (the human's) hands may get at least what the previous solve gave them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GadgetKind {
    /// The re-solve gadget: before the subgame each hand of the opponent, dealt by its reach,
    /// chooses to take its alternative value or to enter.
    Resolve,
    /// The max-margin gadget: the opponent's payoffs are shifted by its alternative values and
    /// it chooses which hand to play (its initial distribution, by regret matching).
    MaxMargin,
}

#[derive(Clone, Debug)]
pub struct Gadget {
    pub kind: GadgetKind,
    /// The opponent (the player whose values are protected).
    pub player: usize,
    /// Alternative value of each of its hands: EV per hand (chips relative to the subgame's root).
    pub alt: Vec<f32>,
    /// Refinement (resolve gadget): every hand enters with at least this probability, so the
    /// subgame strategy must also answer hands that would rather take their alternative (a
    /// trembling perturbation of the gadget game, in the spirit of Kubicek, Lisy & Sandholm
    /// 2026's sequential-equilibrium refinement). 0 = off.
    pub tremble: f32,
}

#[derive(Clone, Debug)]
pub struct MNode {
    /// Player to act; None for a terminal.
    pub player: Option<usize>,
    pub children: Vec<usize>,
    pub term: Option<Term>,
    /// Pot at this node (root's dead pot plus everything invested since).
    pub pot: f64,
    /// Chips each player put in since the root.
    pub inv: [f64; 2],
    /// A fixed strategy (actions x hands, action-major): the node does not learn.
    pub locked: Option<Vec<f32>>,
}

/// Pair weights and equities: row-major `[h * n1 + v]` and the transposes.
pub struct Matrix {
    pub n: [usize; 2],
    w: Vec<f32>,
    wt: Vec<f32>,
    m: Vec<f32>,
    mt: Vec<f32>,
}

impl Matrix {
    /// `w[h * n1 + v]` pair weights, `e[h * n1 + v]` player 0's equity.
    pub fn new(n0: usize, n1: usize, w: Vec<f32>, e: &[f32]) -> Matrix {
        let m: Vec<f32> = w.iter().zip(e).map(|(a, b)| a * b).collect();
        let tr = |x: &[f32]| {
            let mut t = vec![0.0f32; x.len()];
            for h in 0..n0 {
                for v in 0..n1 {
                    t[v * n0 + h] = x[h * n1 + v];
                }
            }
            t
        };
        let wt = tr(&w);
        let mt = tr(&m);
        Matrix { n: [n0, n1], w, wt, m, mt }
    }

    /// `out[h] = sum_v A[h][v] x[v]` for player `p`'s rows (`p` = 0: W / M; 1: their transposes).
    fn mul(&self, p: usize, equity: bool, x: &[f32]) -> Vec<f32> {
        let a = match (p, equity) {
            (0, false) => &self.w,
            (0, true) => &self.m,
            (_, false) => &self.wt,
            (_, true) => &self.mt,
        };
        let cols = self.n[1 - p];
        let rows = self.n[p];
        let row = |h: usize| -> f32 { dot(&a[h * cols..(h + 1) * cols], x) };
        if rows * cols > 40_000 {
            (0..rows).into_par_iter().with_min_len(16).map(row).collect()
        } else {
            (0..rows).map(row).collect()
        }
    }

    /// `(W x, M x)` for player `p`'s rows in one pass over both matrices.
    fn mul2(&self, p: usize, x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let (w, m) = if p == 0 { (&self.w, &self.m) } else { (&self.wt, &self.mt) };
        let cols = self.n[1 - p];
        let rows = self.n[p];
        let row = |h: usize| -> (f32, f32) {
            let r = h * cols..(h + 1) * cols;
            (dot(&w[r.clone()], x), dot(&m[r], x))
        };
        if rows * cols > 40_000 {
            (0..rows).into_par_iter().with_min_len(16).map(row).unzip()
        } else {
            (0..rows).map(row).unzip()
        }
    }
}

/// A dot product in eight independent lanes (vectorizes; the order of the sum is fixed).
#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    let n = a.len().min(b.len());
    let (ac, bc) = (a[..n].chunks_exact(8), b[..n].chunks_exact(8));
    let (ar, br) = (ac.remainder(), bc.remainder());
    for (x, y) in ac.zip(bc) {
        for k in 0..8 {
            acc[k] += x[k] * y[k];
        }
    }
    let mut s = ((acc[0] + acc[4]) + (acc[1] + acc[5])) + ((acc[2] + acc[6]) + (acc[3] + acc[7]));
    for (x, y) in ar.iter().zip(br) {
        s += x * y;
    }
    s
}

pub struct MGame {
    pub nodes: Vec<MNode>,
    pub mat: Matrix,
    pub init: [Vec<f32>; 2],
    /// The postflop out-of-position player (who pays the leaf discount).
    pub oop: usize,
    regrets: Vec<Vec<f32>>,
    ssum: Vec<Vec<f32>>,
    pub iteration: u32,
    pub gadget: Option<Gadget>,
    /// The subgame's root node (2 with a resolve gadget: node 0 chooses, node 1 is the
    /// alternative; else 0).
    pub sub_root: usize,
    /// Max-margin: the opponent's regrets and strategy sum over which hand to play.
    hand_regret: Vec<f32>,
    hand_sum: Vec<f32>,
    /// The opponent's initial reach before any gadget (what entered the subgame).
    pub entering: Vec<f32>,
}

#[derive(Clone, Copy)]
struct Discount {
    pos: f32,
    neg: f32,
    strat: f32,
}

impl MGame {
    pub fn new(nodes: Vec<MNode>, mat: Matrix, init: [Vec<f32>; 2], oop: usize) -> MGame {
        let regrets = nodes
            .iter()
            .map(|n| match n.player {
                Some(p) => vec![0.0; n.children.len() * mat.n[p]],
                None => vec![],
            })
            .collect::<Vec<_>>();
        let ssum = regrets.clone();
        MGame {
            nodes,
            mat,
            init,
            oop,
            regrets,
            ssum,
            iteration: 0,
            gadget: None,
            sub_root: 0,
            hand_regret: vec![],
            hand_sum: vec![],
            entering: vec![],
        }
    }

    /// A subgame with a safe re-solving gadget for `g.player`: `nodes` is the subgame (root
    /// first), `init` both players' reaches at its root.
    pub fn with_gadget(nodes: Vec<MNode>, mat: Matrix, init: [Vec<f32>; 2], oop: usize, g: Gadget) -> MGame {
        let p = g.player;
        let entering = init[p].clone();
        let mut game = match g.kind {
            GadgetKind::Resolve => {
                let root = &nodes[0];
                let dead = root.pot - root.inv[0] - root.inv[1];
                let shift = |i: usize| i + 2;
                let mut all = vec![
                    MNode { player: Some(p), children: vec![1, 2], term: None, pot: dead, inv: [0.0; 2], locked: None },
                    MNode { player: None, children: vec![], term: Some(Term::Alt), pot: dead, inv: [0.0; 2], locked: None },
                ];
                for n in nodes {
                    let mut n = n;
                    n.children = n.children.into_iter().map(shift).collect();
                    all.push(n);
                }
                let mut gm = MGame::new(all, mat, init, oop);
                gm.sub_root = 2;
                gm
            }
            GadgetKind::MaxMargin => {
                let mut gm = MGame::new(nodes, mat, init, oop);
                let n = gm.mat.n[p];
                gm.hand_regret = vec![0.0; n];
                gm.hand_sum = vec![0.0; n];
                gm
            }
        };
        game.entering = entering;
        game.gadget = Some(g);
        game
    }

    /// The opponent's distribution over its hands this iteration (max-margin): regret matching
    /// over the hands it holds with a positive reach.
    fn hand_choice(&self) -> Vec<f32> {
        let pos: f32 = self.hand_regret.iter().map(|x| x.max(0.0)).sum();
        let live = self.entering.iter().filter(|&&x| x > 0.0).count().max(1) as f32;
        self.hand_regret
            .iter()
            .zip(&self.entering)
            .map(|(r, e)| if *e <= 0.0 { 0.0 } else if pos > 0.0 { r.max(0.0) / pos } else { 1.0 / live })
            .collect()
    }

    pub fn dead(&self) -> f64 {
        self.nodes[0].pot - self.nodes[0].inv[0] - self.nodes[0].inv[1]
    }

    fn current(&self, i: usize) -> Vec<f32> {
        let node = &self.nodes[i];
        if let Some(l) = &node.locked {
            return l.clone();
        }
        let p = node.player.unwrap();
        let n = self.mat.n[p];
        let k = node.children.len();
        let r = &self.regrets[i];
        let mut s = vec![0.0f32; k * n];
        for h in 0..n {
            let sum: f32 = (0..k).map(|a| r[a * n + h].max(0.0)).sum();
            for a in 0..k {
                s[a * n + h] = if sum > 0.0 { r[a * n + h].max(0.0) / sum } else { 1.0 / k as f32 };
            }
        }
        self.tremble(i, &mut s);
        s
    }

    /// The refinement: at the resolve gadget's root every hand enters with probability at
    /// least `tremble`.
    fn tremble(&self, i: usize, s: &mut [f32]) {
        if let Some(g) = &self.gadget {
            if i == 0 && self.sub_root == 2 && g.tremble > 0.0 {
                let n = self.mat.n[g.player];
                for h in 0..n {
                    let e = s[n + h].max(g.tremble);
                    s[n + h] = e;
                    s[h] = 1.0 - e;
                }
            }
        }
    }

    /// The average strategy at a decision (actions x hands).
    pub fn average(&self, i: usize) -> Vec<f32> {
        let node = &self.nodes[i];
        if let Some(l) = &node.locked {
            return l.clone();
        }
        let p = node.player.expect("a decision");
        let n = self.mat.n[p];
        let k = node.children.len();
        let s = &self.ssum[i];
        let mut out = vec![0.0f32; k * n];
        for h in 0..n {
            let sum: f32 = (0..k).map(|a| s[a * n + h]).sum();
            for a in 0..k {
                out[a * n + h] = if sum > 0.0 { s[a * n + h] / sum } else { 1.0 / k as f32 };
            }
        }
        self.tremble(i, &mut out);
        out
    }

    /// Terminal counterfactual values of `t`'s hands against the opponent reach `ro`.
    fn terminal(&self, i: usize, t: usize, ro: &[f32]) -> Vec<f32> {
        let node = &self.nodes[i];
        let pot = node.pot as f32;
        let inv = node.inv[t] as f32;
        let term = node.term.unwrap();
        if term == Term::Alt {
            let g = self.gadget.as_ref().unwrap();
            let dead = pot;
            return if t == g.player {
                let wr = self.mat.mul(t, false, ro);
                wr.iter().zip(&g.alt).map(|(w, a)| w * a).collect()
            } else {
                let wr = self.mat.mul(t, false, ro);
                let ra: Vec<f32> = ro.iter().zip(&g.alt).map(|(r, a)| r * a).collect();
                let wa = self.mat.mul(t, false, &ra);
                wr.iter().zip(&wa).map(|(w, x)| dead * w - x).collect()
            };
        }
        let mut out = self.terminal_plain(term, pot, inv, t, ro);
        // Max-margin: the opponent's payoffs are its margin over its alternative (the other
        // player's shifted the other way, so the game stays constant-sum).
        if let Some(g) = &self.gadget {
            if g.kind == GadgetKind::MaxMargin {
                if t == g.player {
                    let wr = self.mat.mul(t, false, ro);
                    for ((o, w), a) in out.iter_mut().zip(&wr).zip(&g.alt) {
                        *o -= w * a;
                    }
                } else {
                    let ra: Vec<f32> = ro.iter().zip(&g.alt).map(|(r, a)| r * a).collect();
                    let wa = self.mat.mul(t, false, &ra);
                    for (o, x) in out.iter_mut().zip(&wa) {
                        *o += x;
                    }
                }
            }
        }
        out
    }

    fn terminal_plain(&self, term: Term, pot: f32, inv: f32, t: usize, ro: &[f32]) -> Vec<f32> {
        let (wr, mr) = match term {
            Term::Fold { .. } => (self.mat.mul(t, false, ro), vec![]),
            _ => self.mat.mul2(t, ro),
        };
        match term {
            Term::Alt => unreachable!(),
            Term::Fold { folder } => {
                let u = if folder == t { -inv } else { pot - inv };
                wr.into_iter().map(|x| x * u).collect()
            }
            Term::Showdown { allin, discount } => {
                let d = if allin { 0.0 } else { discount };
                // s0 = a + b * E0
                let (a, b) = if self.oop == 0 { (0.0, 1.0 - d) } else { (d, 1.0 - d) };
                if t == 0 {
                    wr.iter().zip(&mr).map(|(w, m)| (a * pot - inv) * w + b * pot * m).collect()
                } else {
                    wr.iter().zip(&mr).map(|(w, m)| ((1.0 - a) * pot - inv) * w - b * pot * m).collect()
                }
            }
        }
    }

    fn walk(&mut self, i: usize, t: usize, rt: &[f32], ro: &[f32], d: Discount) -> Vec<f32> {
        let Some(p) = self.nodes[i].player else {
            return self.terminal(i, t, ro);
        };
        let s = self.current(i);
        let children = self.nodes[i].children.clone();
        let k = children.len();
        let np = self.mat.n[p];
        if p == t {
            let mut vals = Vec::with_capacity(k);
            for (a, &c) in children.iter().enumerate() {
                let r: Vec<f32> = rt.iter().enumerate().map(|(h, x)| x * s[a * np + h]).collect();
                vals.push(self.walk(c, t, &r, ro, d));
            }
            let mut v = vec![0.0f32; np];
            for a in 0..k {
                for h in 0..np {
                    v[h] += s[a * np + h] * vals[a][h];
                }
            }
            if self.nodes[i].locked.is_none() {
                let reg = &mut self.regrets[i];
                for a in 0..k {
                    for h in 0..np {
                        let r = &mut reg[a * np + h];
                        *r *= if *r > 0.0 { d.pos } else { d.neg };
                        *r += vals[a][h] - v[h];
                    }
                }
                let ss = &mut self.ssum[i];
                for a in 0..k {
                    for h in 0..np {
                        ss[a * np + h] = ss[a * np + h] * d.strat + rt[h] * s[a * np + h];
                    }
                }
            }
            v
        } else {
            let mut v = vec![0.0f32; self.mat.n[t]];
            for (a, &c) in children.iter().enumerate() {
                let r: Vec<f32> = ro.iter().enumerate().map(|(h, x)| x * s[a * np + h]).collect();
                let cv = self.walk(c, t, rt, &r, d);
                for (x, y) in v.iter_mut().zip(cv) {
                    *x += y;
                }
            }
            v
        }
    }

    pub fn iterate(&mut self) {
        self.iteration += 1;
        let t = self.iteration as f64;
        let prev = t - 1.0;
        let d = Discount {
            pos: if prev > 0.0 {
                let p = prev * prev.sqrt();
                (p / (p + 1.0)) as f32
            } else {
                0.0
            },
            neg: if prev > 0.0 { 0.5 } else { 0.0 },
            strat: ((prev / t) * (prev / t)) as f32,
        };
        let mm = self.gadget.as_ref().filter(|g| g.kind == GadgetKind::MaxMargin).map(|g| g.player);
        if let Some(p) = mm {
            self.init[p] = self.hand_choice();
        }
        let init = self.init.clone();
        for trav in 0..2 {
            let v = self.walk(0, trav, &init[trav], &init[1 - trav], d);
            if mm == Some(trav) {
                // Regret over hands: each hand's margin (per opponent matchup) against the mix.
                let norm = self.mat.mul(trav, false, &init[1 - trav]);
                let u: Vec<f32> = v.iter().zip(&norm).map(|(x, n)| if *n > 0.0 { x / n } else { 0.0 }).collect();
                let sigma = &init[trav];
                let mean: f32 = u.iter().zip(sigma).map(|(a, b)| a * b).sum();
                for h in 0..u.len() {
                    if self.entering[h] > 0.0 {
                        let r = &mut self.hand_regret[h];
                        *r *= if *r > 0.0 { d.pos } else { d.neg };
                        *r += u[h] - mean;
                        self.hand_sum[h] = self.hand_sum[h] * d.strat + sigma[h];
                    }
                }
            }
        }
    }

    /// Counterfactual values under the average strategies; `best` makes `t` best-respond
    /// (locked nodes keep their strategy).
    fn values(&self, i: usize, t: usize, ro: &[f32], best: bool) -> Vec<f32> {
        let Some(p) = self.nodes[i].player else {
            return self.terminal(i, t, ro);
        };
        let s = self.average(i);
        let np = self.mat.n[p];
        let children = &self.nodes[i].children;
        if p == t {
            let vals: Vec<Vec<f32>> = children.iter().map(|&c| self.values(c, t, ro, best)).collect();
            let mut v = vec![if best && self.nodes[i].locked.is_none() { f32::NEG_INFINITY } else { 0.0 }; np];
            for (a, va) in vals.iter().enumerate() {
                for h in 0..np {
                    if best && self.nodes[i].locked.is_none() {
                        v[h] = theta_runtime::gains::max32(v[h], va[h]);
                    } else {
                        v[h] += s[a * np + h] * va[h];
                    }
                }
            }
            v
        } else {
            let mut v = vec![0.0f32; self.mat.n[t]];
            for (a, &c) in children.iter().enumerate() {
                let r: Vec<f32> = ro.iter().enumerate().map(|(h, x)| x * s[a * np + h]).collect();
                for (x, y) in v.iter_mut().zip(self.values(c, t, &r, best)) {
                    *x += y;
                }
            }
            v
        }
    }

    fn pair_weight(&self) -> f64 {
        let wr = self.mat.mul(0, false, &self.init[1]);
        wr.iter().zip(&self.init[0]).map(|(a, b)| (*a as f64) * (*b as f64)).sum()
    }

    /// Each player's expected value per hand pair (chips relative to the root).
    pub fn ev(&self) -> [f64; 2] {
        let n = self.pair_weight();
        [0, 1].map(|t| {
            let v = self.values(0, t, &self.init[1 - t], false);
            v.iter().zip(&self.init[t]).map(|(a, b)| (*a as f64) * (*b as f64)).sum::<f64>() / n
        })
    }

    /// What the average strategies give up now, in chips; the EVs (a second walk per player) only where the rule needs them.
    pub fn gains(&self, rule: Rule) -> Gains {
        let best = [0, 1].map(|t| self.best_response(t));
        let ev = if rule == Rule::Worst { self.ev().to_vec() } else { vec![] };
        let gain = ev.iter().zip(best).map(|(e, b)| b - e).collect();
        Gains { rule, ev, best: best.to_vec(), gain, average: (best[0] + best[1] - self.dead()) / 2.0, root: vec![], apart: 0 }
    }

    /// Exploitability in chips: half the sum of both best-response gains.
    pub fn exploitability(&self) -> f64 {
        self.gains(Rule::Average).average
    }

    /// `t`'s best-response value per hand pair against the other player's average strategies
    /// (chips relative to the root; locked nodes of `t` keep their strategy).
    pub fn best_response(&self, t: usize) -> f64 {
        let n = self.pair_weight();
        let v = self.values(0, t, &self.init[1 - t], true);
        v.iter().zip(&self.init[t]).map(|(a, b)| (*a as f64) * (*b as f64)).sum::<f64>() / n
    }

    /// Each hand's value (per opponent matchup) of `t` at node `i` given both reaches there.
    pub fn hand_values_at(&self, i: usize, t: usize, ro: &[f32]) -> Vec<f64> {
        let norm = self.mat.mul(t, false, ro);
        let v = self.values(i, t, ro, false);
        v.iter().zip(&norm).map(|(x, n)| if *n > 0.0 { (*x / *n) as f64 } else { f64::NAN }).collect()
    }

    /// The strategy sum of a decision (setting it to a strategy makes that the average).
    pub fn ssum_mut(&mut self, i: usize) -> &mut [f32] {
        &mut self.ssum[i]
    }

    /// Set a decision's average strategy (a stored blueprint).
    pub fn set_average(&mut self, i: usize, s: &[f32]) {
        self.ssum_mut(i).copy_from_slice(s);
    }

    /// Both players' reaches at node `i` along `path` (child positions from the root).
    pub fn reach(&self, path: &[usize]) -> [Vec<f32>; 2] {
        let mut r = self.init.clone();
        let mut i = 0;
        for &a in path {
            let p = self.nodes[i].player.expect("path through a terminal");
            let s = self.average(i);
            let n = self.mat.n[p];
            for h in 0..n {
                r[p][h] *= s[a * n + h];
            }
            i = self.nodes[i].children[a];
        }
        r
    }

    pub fn node_at(&self, path: &[usize]) -> usize {
        path.iter().fold(0, |i, &a| self.nodes[i].children[a])
    }

    /// At the decision reached by `path`: each action's EV per hand of the player to act
    /// (`[action][hand]`, chips relative to the root, NaN where no opponent hand is possible).
    pub fn action_evs(&self, path: &[usize]) -> Vec<Vec<f64>> {
        let i = self.node_at(path);
        let p = self.nodes[i].player.expect("a decision");
        let r = self.reach(path);
        let norm = self.mat.mul(p, false, &r[1 - p]);
        self.nodes[i]
            .children
            .iter()
            .map(|&c| {
                let v = self.values(c, p, &r[1 - p], false);
                v.iter().zip(&norm).map(|(x, n)| if *n > 0.0 { (*x / *n) as f64 } else { f64::NAN }).collect()
            })
            .collect()
    }

    /// Iterate until `rule`'s number is at most `target` chips, `max_iter` iterations or the
    /// deadline; checks every `every` iterations. Returns how exact the strategy is that it ends with; an error where that is not a number.
    pub fn solve(&mut self, target: f64, rule: Rule, max_iter: u32, deadline: Option<std::time::Instant>, every: u32) -> Result<Reached, String> {
        let mut now = Reached { average: f64::INFINITY, largest: None };
        let mut checked = None;
        while self.iteration < max_iter {
            self.iterate();
            if self.iteration % every == 0 || self.iteration == max_iter {
                let gains = self.gains(rule);
                let held = gains.held()?;
                (now, checked) = (gains.reached(), Some(self.iteration));
                if held <= target {
                    break;
                }
            }
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                break;
            }
        }
        // The deadline can fall between two checks: the answer's number is its own strategy's, not the last check's.
        if checked != Some(self.iteration) {
            let gains = self.gains(rule);
            gains.held()?;
            now = gains.reached();
        }
        Ok(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two hands each, player 0 bets or checks into a pot of 2, player 1 calls or folds.
    fn toy() -> MGame {
        // 0: check -> showdown; bet 1 -> 1 decides: fold / call -> showdown.
        let nodes = vec![
            MNode { player: Some(0), children: vec![1, 2], term: None, pot: 2.0, inv: [0.0, 0.0], locked: None },
            MNode { player: None, children: vec![], term: Some(Term::Showdown { allin: true, discount: 0.0 }), pot: 2.0, inv: [0.0; 2], locked: None },
            MNode { player: Some(1), children: vec![3, 4], term: None, pot: 3.0, inv: [1.0, 0.0], locked: None },
            MNode { player: None, children: vec![], term: Some(Term::Fold { folder: 1 }), pot: 3.0, inv: [1.0, 0.0], locked: None },
            MNode { player: None, children: vec![], term: Some(Term::Showdown { allin: true, discount: 0.0 }), pot: 4.0, inv: [1.0, 1.0], locked: None },
        ];
        // Player 0: nuts or air; player 1: a bluff catcher (beats air, loses to nuts).
        let w = vec![1.0; 2];
        let e = vec![1.0, 0.0];
        MGame::new(nodes, Matrix::new(2, 1, w, &e), [vec![1.0, 1.0], vec![1.0]], 0)
    }

    /// A deadline between two checks: the answer's exploitability is that of the strategy returned, not the last check's.
    #[test]
    fn a_deadline_between_checks_measures_the_answer() {
        let mut between = 0;
        for us in 1..400 {
            let mut g = toy();
            let ex = g.solve(0.0, Rule::Average, 100_000, Some(std::time::Instant::now() + std::time::Duration::from_micros(us)), 50).unwrap().average;
            between += (g.iteration > 50 && !g.iteration.is_multiple_of(50)) as u32;
            assert_eq!(ex.to_bits(), g.exploitability().to_bits(), "stopped at {}", g.iteration);
        }
        assert!(between > 0, "no stop fell between two checks");
    }

    #[test]
    fn toy_river_converges_to_the_known_equilibrium() {
        let mut g = toy();
        let ex = g.solve(1e-4, Rule::Average, 5000, None, 50).unwrap().average;
        assert!(ex < 1e-3, "exploitability {ex}");
        // Pot 2, bet 1: bluffs are 1/4 of the betting range -> air bets 1/3; the caller calls 2/3.
        let s0 = g.average(0);
        assert!((s0[1 * 2 + 0] - 1.0).abs() < 0.01, "nuts always bet");
        assert!((s0[1 * 2 + 1] - 1.0 / 3.0).abs() < 0.02, "air bets a third: {}", s0[3]);
        let s1 = g.average(2);
        assert!((s1[1] - 2.0 / 3.0).abs() < 0.02, "call 2/3: {}", s1[1]);
        // Values sum to the dead pot.
        let ev = g.ev();
        assert!((ev[0] + ev[1] - 2.0).abs() < 1e-4);
        // Action EVs at the caller: indifferent.
        let evs = g.action_evs(&[1]);
        assert!((evs[0][0] - evs[1][0]).abs() < 0.02, "{evs:?}");
    }
}
