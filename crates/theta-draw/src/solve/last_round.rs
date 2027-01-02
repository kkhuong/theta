//! Vector CFR for one heads-up Badugi betting round.
//!
//! After the third draw there is no more chance and the leaves are exact showdowns. Earlier
//! streets reuse the same tree with an approximate leaf (see [`crate::hands::draw_value`]).
//!
//! Every walk carries counterfactual sums: value times compatible opponent reach. At the
//! acting player's node the sums are mixed by that hand's strategy; at the other player's node
//! they are added, because the opponent's reach is already inside them.

use super::error::SolveError;
use crate::hands::draw_value::DrawTable;
use crate::hands::{combo_index, range, Combo};
use crate::solve::showdown::Kernel;
use std::sync::{Arc, Mutex};
use theta_cards::badugi::{evaluate, hand_text};
use theta_cards::cards::Card;
use theta_runtime::gains::Rule;

/// A betting round: `pot` is already in the middle, half from each player.
#[derive(Clone, Debug)]
pub struct LastRoundSpot {
    pub pot: f64,
    pub bet: f64,
    pub stack0: f64,
    pub stack1: f64,
    /// None: no cap. Some(5): one bet and four raises.
    pub cap: Option<u8>,
}

impl LastRoundSpot {
    pub fn small() -> Self {
        Self {
            pot: 8.0,
            bet: 2.0,
            stack0: 20.0,
            stack1: 20.0,
            cap: Some(5),
        }
    }

    pub fn play(pot: f64, bet: f64, stack0: f64, stack1: f64, cap: bool) -> Self {
        Self {
            pot,
            bet,
            stack0,
            stack1,
            cap: if cap { Some(5) } else { None },
        }
    }
}

#[derive(Clone, Debug)]
enum Node {
    Decision {
        player: usize,
        actions: Vec<Action>,
        children: Vec<usize>,
    },
    Fold {
        winner: usize,
        win: f64,
    },
    Showdown {
        half: f64,
    },
}

use crate::rules::BetAction as Action;

/// Regrets and strategy sums of one decision, `[action * n + hand]`.
struct Store {
    regret: Vec<f32>,
    sum: Vec<f32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Train,
    Average,
    Best,
}

#[derive(Clone, Copy)]
struct Step {
    pos: f32,
    neg: f32,
    avg: f32,
    scale: f64,
    /// Opponent reach below which a branch is skipped while training.
    prune: f64,
}

/// A hand list prepared for solving.
pub struct Hands {
    combos: Vec<Combo>,
    kernel: Kernel,
}

impl Hands {
    pub fn new(combos: Vec<Combo>) -> Arc<Self> {
        let kernel = Kernel::new(&combos);
        Arc::new(Self { combos, kernel })
    }

    /// All 270,725 hands, prepared once per process.
    pub fn all() -> Arc<Self> {
        static ALL: std::sync::OnceLock<Arc<Hands>> = std::sync::OnceLock::new();
        ALL.get_or_init(|| Hands::new(crate::hands::all_combos()))
            .clone()
    }

    pub fn kernel(&self) -> &Kernel {
        &self.kernel
    }

    pub fn len(&self) -> usize {
        self.combos.len()
    }

    pub fn is_empty(&self) -> bool {
        self.combos.is_empty()
    }
}

/// One solved betting round.
pub struct LastRound {
    hands: Arc<Hands>,
    leaf: Option<Kernel>,
    nodes: Vec<Node>,
    stores: Vec<Mutex<Store>>,
    root: usize,
    reach: [Vec<f64>; 2],
    /// Compatible opponent reach at the root, per player.
    mass: [Vec<f64>; 2],
    pot: f64,
    iters: usize,
}

impl LastRound {
    pub fn new(combos: Vec<Combo>, spot: LastRoundSpot) -> Self {
        Self::new_first(combos, spot, 1).expect("first actor 1")
    }

    /// Same tree, with `first` (0 or 1) acting first.
    pub fn new_first(
        combos: Vec<Combo>,
        spot: LastRoundSpot,
        first: usize,
    ) -> Result<Self, SolveError> {
        let hands = Hands::new(combos);
        let ones = vec![1.0; hands.len()];
        Self::build(hands, None, spot, first, [0.0, 0.0], [ones.clone(), ones])
    }

    /// Build a round. `blinds` are chips each player has already put in on this round, on top
    /// of `spot.pot`; nonzero blinds make it a pre-draw round. `leaf` replaces the exact showdown.
    pub fn build(
        hands: Arc<Hands>,
        leaf: Option<Kernel>,
        spot: LastRoundSpot,
        first: usize,
        blinds: [f64; 2],
        reach: [Vec<f64>; 2],
    ) -> Result<Self, SolveError> {
        if first > 1 {
            return Err(SolveError::FirstActor(first));
        }
        let n = hands.len();
        if let Some(r) = reach.iter().find(|r| r.len() != n) {
            return Err(SolveError::RangeLength {
                found: r.len(),
                want: n,
            });
        }
        let avail = (blinds[0] + spot.stack0).min(blinds[1] + spot.stack1);
        let put = [blinds[0].min(avail), blinds[1].min(avail)];
        let bet_to = put[0].max(put[1]);
        let state = State {
            put,
            bet_to,
            bets: if bet_to > 0.0 { 1 } else { 0 },
            acted: [false, false],
        };
        Ok(Self::from_state(
            hands, leaf, &spot, first, state, avail, reach,
        ))
    }

    fn from_state(
        hands: Arc<Hands>,
        leaf: Option<Kernel>,
        spot: &LastRoundSpot,
        first: usize,
        state: State,
        avail: f64,
        reach: [Vec<f64>; 2],
    ) -> Self {
        let n = hands.len();
        let mut nodes = Vec::new();
        let root = build(&mut nodes, first, state, spot, avail);
        let stores = nodes
            .iter()
            .map(|nd| {
                let a = match nd {
                    Node::Decision { actions, .. } => actions.len(),
                    _ => 0,
                };
                Mutex::new(Store {
                    regret: vec![0.0; a * n],
                    sum: vec![0.0; a * n],
                })
            })
            .collect();
        let mass = [
            hands.kernel.masses(&reach[1]),
            hands.kernel.masses(&reach[0]),
        ];
        Self {
            hands,
            leaf,
            nodes,
            stores,
            root,
            reach,
            mass,
            pot: spot.pot + state.put[0] + state.put[1],
            iters: 0,
        }
    }

    pub fn hands(&self) -> usize {
        self.hands.len()
    }

    pub fn iterations(&self) -> usize {
        self.iters
    }

    /// Pot at the start of the round, blinds included.
    pub fn pot(&self) -> f64 {
        self.pot
    }

    pub fn iterate(&mut self, times: usize) {
        let total: f64 = (0..self.hands.len())
            .map(|i| self.reach[0][i] * self.mass[0][i])
            .sum();
        let scale = if total > 0.0 {
            self.hands.len() as f64 / total
        } else {
            1.0
        };
        let root_reach = [
            self.reach[0].iter().sum::<f64>(),
            self.reach[1].iter().sum::<f64>(),
        ];
        let threads = if self.hands.len() > 20_000 {
            theta_runtime::resources::threads().min(8)
        } else {
            1
        };
        for _ in 0..times {
            let t = (self.iters + 1) as f64;
            let ta = t.powf(1.5);
            for p in 0..2 {
                let prune = 1e-6 * root_reach[1 - p];
                let step = Step {
                    pos: (ta / (ta + 1.0)) as f32,
                    neg: 0.5,
                    avg: ((t / (t + 1.0)).powi(2)) as f32,
                    scale,
                    prune,
                };
                self.walk(
                    self.root,
                    p,
                    &self.reach[p],
                    &self.reach[1 - p],
                    Mode::Train,
                    step,
                    threads,
                );
            }
            self.iters += 1;
        }
    }

    /// Solve until neither player could win more than `target` (a share of the pot) by playing otherwise, or `max` iterations; what one still could, in chips.
    pub fn solve(&mut self, max: usize, target: f64) -> f64 {
        let mut done = 0;
        let chunk = (max / 2).max(1);
        loop {
            let k = chunk.min(max - done);
            self.iterate(k);
            done += k;
            let gain = self.largest_gain();
            if done >= max || gain <= target * self.pot.max(1e-9) {
                return gain;
            }
        }
    }

    fn eval(&self, p: usize, mode: Mode) -> Vec<f64> {
        let threads = if self.hands.len() > 20_000 {
            theta_runtime::resources::threads().min(8)
        } else {
            1
        };
        let step = Step {
            pos: 1.0,
            neg: 1.0,
            avg: 1.0,
            scale: 1.0,
            prune: 0.0,
        };
        self.walk(
            self.root,
            p,
            &self.reach[p],
            &self.reach[1 - p],
            mode,
            step,
            threads,
        )
    }

    fn mean(&self, p: usize, v: &[f64]) -> f64 {
        let mut s = 0.0;
        let mut m = 0.0;
        for i in 0..v.len() {
            s += self.reach[p][i] * v[i];
            m += self.reach[p][i] * self.mass[p][i];
        }
        if m > 0.0 {
            s / m
        } else {
            0.0
        }
    }

    /// Average-strategy exploitability in chips: half the sum of best-response gains.
    pub fn exploitability(&self) -> f64 {
        Rule::Average.of(&self.gains())
    }

    /// What the player who could win more by playing otherwise still could, in chips: what an answer says, and what a solve stops by.
    pub fn largest_gain(&self) -> f64 {
        Rule::Worst.of(&self.gains())
    }

    /// What each player could still win by a best response to the average strategy, in chips.
    fn gains(&self) -> [f64; 2] {
        [0, 1].map(|player| {
            self.mean(player, &self.eval(player, Mode::Best))
                - self.mean(player, &self.eval(player, Mode::Average))
        })
    }

    /// Root EVs per hand of the average strategy, player 0 then player 1.
    pub fn root_ev(&self) -> (Vec<f64>, Vec<f64>) {
        let per = |p: usize| -> Vec<f64> {
            self.eval(p, Mode::Average)
                .into_iter()
                .zip(&self.mass[p])
                .map(|(v, &m)| if m > 0.0 { v / m } else { 0.0 })
                .collect()
        };
        (per(0), per(1))
    }

    pub fn root(&self) -> usize {
        self.root
    }

    /// How much of each hand both players bring, player 0 then player 1.
    pub fn ranges(&self) -> &[Vec<f64>; 2] {
        &self.reach
    }

    /// Follow a public action line of action indices from the root.
    pub fn follow(&self, line: &[usize]) -> Result<usize, SolveError> {
        let mut node = self.root;
        for (step, &ai) in line.iter().enumerate() {
            match &self.nodes[node] {
                Node::Decision {
                    children, actions, ..
                } => {
                    if ai >= children.len() {
                        return Err(SolveError::IllegalStep {
                            step,
                            action: ai,
                            choices: actions.len(),
                        });
                    }
                    node = children[ai];
                }
                _ => return Err(SolveError::LineTooLong { step }),
            }
        }
        Ok(node)
    }

    /// Both ranges after `line`, under the average strategy.
    pub fn reach_after(&self, line: &[usize]) -> Result<[Vec<f64>; 2], SolveError> {
        self.follow(line)?;
        let n = self.hands.len();
        let mut r = self.reach.clone();
        let mut node = self.root;
        for &ai in line {
            if let Node::Decision {
                player,
                actions,
                children,
            } = &self.nodes[node]
            {
                let sig = self.strategy(node, actions.len(), true);
                for h in 0..n {
                    r[*player][h] *= sig[ai * n + h] as f64;
                }
                node = children[ai];
            }
        }
        Ok(r)
    }

    /// How often every hand takes action `ai` at `node`.
    pub fn action_freq(&self, node: usize, ai: usize) -> Vec<f32> {
        let n = self.hands.len();
        let a = self.actions(node).len();
        self.strategy(node, a, true)[ai * n..(ai + 1) * n].to_vec()
    }

    pub fn actor_at(&self, node: usize) -> Option<usize> {
        match &self.nodes[node] {
            Node::Decision { player, .. } => Some(*player),
            _ => None,
        }
    }

    /// The actions of a decision, in the order of its rows. None where the hand is over.
    pub fn actions(&self, node: usize) -> &[Action] {
        match &self.nodes[node] {
            Node::Decision { actions, .. } => actions,
            _ => &[],
        }
    }

    pub fn action_index(&self, node: usize, action: Action) -> Option<usize> {
        self.actions(node).iter().position(|&a| a == action)
    }

    /// Replace the average strategy everywhere with an outside one. `f` gets the line from
    /// the root and the actor, and returns how often each hand takes each action, by name.
    /// An action `f` leaves out is never taken.
    pub fn load_strategy(
        &mut self,
        mut f: impl FnMut(&[Action], usize) -> Result<Vec<(Action, Vec<f64>)>, SolveError>,
    ) -> Result<(), SolveError> {
        let n = self.hands.len();
        let mut todo = vec![(self.root, Vec::new())];
        while let Some((node, line)) = todo.pop() {
            let Node::Decision {
                player,
                actions,
                children,
            } = &self.nodes[node]
            else {
                continue;
            };
            let given = f(&line, *player)?;
            if let Some((a, _)) = given
                .iter()
                .find(|(a, v)| !actions.contains(a) && v.iter().any(|&x| x > 1e-6))
            {
                return Err(SolveError::OtherActions(format!(
                    "{} after {line:?}",
                    a.word()
                )));
            }
            let st = self.stores[node].get_mut().unwrap();
            st.sum.fill(0.0);
            st.regret.fill(0.0);
            for (ai, &a) in actions.iter().enumerate() {
                if let Some((_, v)) = given.iter().find(|g| g.0 == a) {
                    if v.len() != n {
                        return Err(SolveError::RangeLength {
                            found: v.len(),
                            want: n,
                        });
                    }
                    for (x, &y) in st.sum[ai * n..(ai + 1) * n].iter_mut().zip(v) {
                        *x = y as f32;
                    }
                }
                let mut l = line.clone();
                l.push(a);
                todo.push((children[ai], l));
            }
        }
        Ok(())
    }

    /// Average strategy for one 4-card hand at `node`.
    pub fn strategy_for(
        &self,
        node: usize,
        cards: [u8; 4],
    ) -> Result<Vec<(Action, f64)>, SolveError> {
        let hand = self.index(cards)?;
        match &self.nodes[node] {
            Node::Decision { actions, .. } => {
                let sig = self.average(node, hand);
                Ok(actions.iter().copied().zip(sig).collect())
            }
            _ => Err(SolveError::NotADecision),
        }
    }

    /// Net chips of each action after `line` for the actor holding `cards`, against the
    /// opponent range `opp` that reaches that decision. Both follow the average strategy after.
    pub fn action_values(
        &self,
        line: &[usize],
        cards: [u8; 4],
        opp: &[f64],
    ) -> Result<Vec<(Action, f64)>, SolveError> {
        let node = self.follow(line)?;
        let hand = self.index(cards)?;
        let all = self.values_at(node, opp)?;
        if all.iter().any(|v| v[hand].is_nan()) {
            return Err(SolveError::RangeEmpty);
        }
        let of = all.iter().map(|v| v[hand]);
        Ok(self.actions(node).iter().copied().zip(of).collect())
    }

    /// The same for every hand: a row for each action of `node`. Not a number for a hand that `opp` leaves no room for.
    pub fn values_at(&self, node: usize, opp: &[f64]) -> Result<Vec<Vec<f64>>, SolveError> {
        let Node::Decision {
            player, children, ..
        } = &self.nodes[node]
        else {
            return Err(SolveError::NotADecision);
        };
        let n = self.hands.len();
        if opp.len() != n {
            return Err(SolveError::RangeLength {
                found: opp.len(),
                want: n,
            });
        }
        let met = self.hands.kernel.masses(opp);
        let own = vec![1.0; n];
        let step = Step {
            pos: 1.0,
            neg: 1.0,
            avg: 1.0,
            scale: 1.0,
            prune: 0.0,
        };
        let threads = if n > 20_000 {
            theta_runtime::resources::threads().min(8)
        } else {
            1
        };
        let of = |&child: &usize| {
            let v = self.walk(child, *player, &own, opp, Mode::Average, step, threads);
            let each = v.into_iter().zip(&met);
            each.map(|(v, &m)| if m > 1e-12 { v / m } else { f64::NAN })
                .collect()
        };
        Ok(children.iter().map(of).collect())
    }

    fn index(&self, cards: [u8; 4]) -> Result<usize, SolveError> {
        let mut sorted = cards;
        sorted.sort_unstable();
        let combos = &self.hands.combos;
        Ok(if combos.len() == theta_cards::badugi::NUM_HANDS {
            let i = combo_index(sorted);
            if combos[i].cards != sorted {
                return Err(SolveError::HandNotInSolve);
            }
            i
        } else {
            combos
                .iter()
                .position(|h| h.cards == sorted)
                .ok_or(SolveError::HandNotInSolve)?
        })
    }

    fn average(&self, node: usize, hand: usize) -> Vec<f64> {
        let n = self.hands.len();
        let a = self.actions(node).len();
        let st = self.stores[node].lock().unwrap();
        let pick = |src: &[f32]| -> Option<Vec<f64>> {
            let v: Vec<f64> = (0..a).map(|i| src[i * n + hand].max(0.0) as f64).collect();
            let s: f64 = v.iter().sum();
            (s > 0.0).then(|| v.into_iter().map(|x| x / s).collect())
        };
        pick(&st.sum)
            .or_else(|| pick(&st.regret))
            .unwrap_or_else(|| vec![1.0 / a as f64; a])
    }

    /// Strategy of every hand, `[action * n + hand]`.
    fn strategy(&self, node: usize, a: usize, avg: bool) -> Vec<f32> {
        let n = self.hands.len();
        let st = self.stores[node].lock().unwrap();
        let mut out = vec![0.0f32; a * n];
        let mut total = vec![0.0f32; n];
        let fill = |src: &[f32], out: &mut [f32], total: &mut [f32]| {
            for (i, row) in src.chunks(n).enumerate() {
                for h in 0..n {
                    let x = row[h].max(0.0);
                    out[i * n + h] = x;
                    total[h] += x;
                }
            }
        };
        if avg {
            fill(&st.sum, &mut out, &mut total);
            for h in 0..n {
                if total[h] <= 0.0 {
                    for i in 0..a {
                        let x = st.regret[i * n + h].max(0.0);
                        out[i * n + h] = x;
                        total[h] += x;
                    }
                }
            }
        } else {
            fill(&st.regret, &mut out, &mut total);
        }
        let even = 1.0 / a as f32;
        for row in out.chunks_mut(n.max(1)) {
            for (x, &t) in row.iter_mut().zip(&total) {
                *x = if t > 0.0 { *x / t } else { even };
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(
        &self,
        node: usize,
        p: usize,
        own: &[f64],
        opp: &[f64],
        mode: Mode,
        step: Step,
        threads: usize,
    ) -> Vec<f64> {
        let n = self.hands.len();
        match &self.nodes[node] {
            Node::Fold { winner, win } => self
                .hands
                .kernel
                .fold_sums(opp, if *winner == p { *win } else { -*win }),
            Node::Showdown { half } => self
                .leaf
                .as_ref()
                .unwrap_or(&self.hands.kernel)
                .showdown_sums(opp, *half),
            Node::Decision {
                player, children, ..
            } => {
                let a = children.len();
                let mine = *player == p;
                let sig = if mine && mode == Mode::Best {
                    Vec::new()
                } else {
                    self.strategy(node, a, mode != Mode::Train)
                };
                let child = |ai: usize, th: usize| -> Vec<f64> {
                    if mine && mode == Mode::Best {
                        return self.walk(children[ai], p, own, opp, mode, step, th);
                    }
                    let s = &sig[ai * n..(ai + 1) * n];
                    let from = if mine { own } else { opp };
                    let r: Vec<f64> = from.iter().zip(s).map(|(r, &s)| r * s as f64).collect();
                    if mine {
                        self.walk(children[ai], p, &r, opp, mode, step, th)
                    } else if r.iter().sum::<f64>() <= step.prune {
                        vec![0.0; n]
                    } else {
                        self.walk(children[ai], p, own, &r, mode, step, th)
                    }
                };
                let vals: Vec<Vec<f64>> = if threads > 1 && a > 1 {
                    // The last child (bet or raise) holds the deep subtree; the others are leaves or short.
                    std::thread::scope(|sc| {
                        let hs: Vec<_> = (0..a - 1)
                            .map(|ai| sc.spawn(move || child(ai, 1)))
                            .collect();
                        let last = child(a - 1, threads.saturating_sub(a - 1).max(1));
                        let mut v: Vec<Vec<f64>> = hs
                            .into_iter()
                            .map(|h| h.join().expect("solver thread"))
                            .collect();
                        v.push(last);
                        v
                    })
                } else {
                    (0..a).map(|ai| child(ai, 1)).collect()
                };
                let mut v = vec![0.0; n];
                if !mine {
                    for c in &vals {
                        for (x, y) in v.iter_mut().zip(c) {
                            *x += y;
                        }
                    }
                    return v;
                }
                if mode == Mode::Best {
                    v.copy_from_slice(&vals[0]);
                    for c in &vals[1..] {
                        for (x, &y) in v.iter_mut().zip(c) {
                            *x = x.max(y);
                        }
                    }
                    return v;
                }
                for (ai, c) in vals.iter().enumerate() {
                    let s = &sig[ai * n..(ai + 1) * n];
                    for h in 0..n {
                        v[h] += s[h] as f64 * c[h];
                    }
                }
                if mode == Mode::Train {
                    let mut st = self.stores[node].lock().unwrap();
                    let Store { regret, sum } = &mut *st;
                    for (ai, c) in vals.iter().enumerate() {
                        let o = ai * n;
                        let (reg, sm, sg) =
                            (&mut regret[o..o + n], &mut sum[o..o + n], &sig[o..o + n]);
                        for h in 0..n {
                            let r = reg[h];
                            let d = if r > 0.0 { step.pos } else { step.neg };
                            reg[h] = r * d + ((c[h] - v[h]) * step.scale) as f32;
                            sm[h] = sm[h] * step.avg + (own[h] as f32) * sg[h];
                        }
                    }
                }
                v
            }
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    put: [f64; 2],
    bet_to: f64,
    bets: u8,
    acted: [bool; 2],
}

const EPS: f64 = 1e-9;

fn leaf_showdown(nodes: &mut Vec<Node>, st: &State, spot: &LastRoundSpot) -> usize {
    nodes.push(Node::Showdown {
        half: (spot.pot + st.put[0] + st.put[1]) * 0.5,
    });
    nodes.len() - 1
}

/// Next node after `actor` acted, following the order rules of `hand.rs`.
fn next(nodes: &mut Vec<Node>, actor: usize, st: State, spot: &LastRoundSpot, avail: f64) -> usize {
    let o = 1 - actor;
    let can = |p: usize| avail - st.put[p] > EPS;
    let owes = |p: usize| st.put[p] < st.bet_to - EPS;
    if can(o) && (owes(o) || (!st.acted[o] && can(actor))) {
        build(nodes, o, st, spot, avail)
    } else {
        leaf_showdown(nodes, &st, spot)
    }
}

fn build(
    nodes: &mut Vec<Node>,
    actor: usize,
    st: State,
    spot: &LastRoundSpot,
    avail: f64,
) -> usize {
    let o = 1 - actor;
    let left = avail - st.put[actor];
    let facing = (st.bet_to - st.put[actor]).max(0.0);
    let other_can = avail - st.put[o] > EPS;
    if left <= EPS || (facing <= EPS && !other_can) {
        return leaf_showdown(nodes, &st, spot);
    }
    let raise_ok =
        left > facing + EPS && other_can && spot.cap.map(|c| st.bets < c).unwrap_or(true);
    let mut actions = if facing > EPS {
        vec![Action::Fold, Action::Call]
    } else {
        vec![Action::Check]
    };
    if raise_ok {
        actions.push(if facing > EPS || st.bet_to > EPS {
            Action::Raise
        } else {
            Action::Bet
        });
    }
    let idx = nodes.len();
    nodes.push(Node::Decision {
        player: actor,
        actions: actions.clone(),
        children: Vec::new(),
    });
    let mut children = Vec::new();
    for act in actions {
        let mut s = st;
        s.acted[actor] = true;
        children.push(match act {
            Action::Fold => {
                nodes.push(Node::Fold {
                    winner: o,
                    win: spot.pot * 0.5 + st.put[actor],
                });
                nodes.len() - 1
            }
            Action::Check => next(nodes, actor, s, spot, avail),
            Action::Call => {
                s.put[actor] = st.bet_to;
                next(nodes, actor, s, spot, avail)
            }
            Action::Bet | Action::Raise => {
                s.put[actor] = (st.bet_to + spot.bet).min(avail);
                s.bet_to = s.put[actor];
                s.bets = s.bets.saturating_add(1);
                s.acted = [false, false];
                s.acted[actor] = true;
                next(nodes, actor, s, spot, avail)
            }
        });
    }
    if let Node::Decision { children: ch, .. } = &mut nodes[idx] {
        *ch = children;
    }
    idx
}

/// The solver for the rest of the betting round `h` is in, from its start or mid-round.
/// Solver player = seat. `max_bets` limits the bets in this round below what the rules allow.
pub fn for_hand(
    h: &crate::rules::Hand,
    hands: Arc<Hands>,
    leaf: Option<Kernel>,
    reach: [Vec<f64>; 2],
    max_bets: Option<u8>,
) -> Result<LastRound, SolveError> {
    use crate::rules::Phase;
    if h.n() != 2 {
        return Err(SolveError::PlayersLeft {
            found: h.n(),
            want: 2,
        });
    }
    if let Some(r) = reach.iter().find(|r| r.len() != hands.len()) {
        return Err(SolveError::RangeLength {
            found: r.len(),
            want: hands.len(),
        });
    }
    let first = match (h.phase(), h.actor()) {
        (Phase::Betting, Some(a)) => a,
        _ => return Err(SolveError::NotADecision),
    };
    let put = [h.street_put(0) as f64, h.street_put(1) as f64];
    let before = (h.contrib(0) - h.street_put(0)) as f64 * 2.0;
    let bet = h.stakes().bet(h.street());
    let mut spot = LastRoundSpot::play(
        before,
        bet as f64,
        h.stacks()[0] as f64,
        h.stacks()[1] as f64,
        h.cap_on(),
    );
    if let Some(m) = max_bets {
        spot.cap = Some(spot.cap.map_or(m, |c| c.min(m)));
    }
    let avail = (put[0] + spot.stack0).min(put[1] + spot.stack1);
    let state = State {
        put: [put[0].min(avail), put[1].min(avail)],
        bet_to: (h.bet_to() as f64).min(avail),
        bets: h.bets_made(),
        acted: [h.has_acted(0), h.has_acted(1)],
    };
    Ok(LastRound::from_state(
        hands, leaf, &spot, first, state, avail, reach,
    ))
}

/// A small hand list for tests: every k-th combo, `n` of them.
pub fn sample_combos(n: usize) -> Vec<Combo> {
    let all = crate::hands::combos();
    all.iter()
        .step_by((all.len() / n.max(1)).max(1))
        .take(n)
        .copied()
        .collect()
}

/// Solve the last round between two ranges that drew three times from a random deal, and
/// return the strategy of one hand at the first action.
pub fn solve_last_round_hand(
    cards: [Card; 4],
    iterations: usize,
    cap: bool,
) -> Result<LastRoundReport, SolveError> {
    let spot = if cap {
        LastRoundSpot::small()
    } else {
        LastRoundSpot::play(8.0, 2.0, 20.0, 20.0, false)
    };
    let mut r = DrawTable::get().final_range().to_vec();
    range::scale(&mut r);
    let mut lr = LastRound::build(Hands::all(), None, spot, 1, [0.0; 2], [r.clone(), r])?;
    lr.iterate(iterations.clamp(1, 500));
    let strat = lr.strategy_for(lr.root(), cards)?;
    Ok(LastRoundReport {
        cards: hand_text(cards),
        name: evaluate(cards).name(),
        iterations: lr.iterations(),
        largest_gain: lr.largest_gain(),
        pot: lr.pot(),
        actions: strat,
        hands: lr.hands(),
    })
}

#[derive(Clone, Debug)]
pub struct LastRoundReport {
    pub cards: String,
    pub name: String,
    pub iterations: usize,
    /// [`LastRound::largest_gain`].
    pub largest_gain: f64,
    pub pot: f64,
    pub actions: Vec<(Action, f64)>,
    pub hands: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{BetAction, Hand, Phase, Setup, Street};

    fn combo(s: &str) -> Combo {
        Combo::new(theta_cards::badugi::parse_hand(s).unwrap())
    }

    /// Clairvoyance game: player 1 holds half nuts, half air; player 0 holds a bluff catcher.
    /// One pot-sized bet, no raise. Air bluffs half the time, the catcher calls half the time,
    /// and the bettor wins a quarter of the pot.
    #[test]
    fn polarised_spot_matches_the_textbook_answer() {
        let combos = vec![combo("As2h3d4c"), combo("KcKdKhKs"), combo("7s8h9dTc")];
        for first in [1usize, 0] {
            let spot = LastRoundSpot {
                pot: 10.0,
                bet: 10.0,
                stack0: 10.0,
                stack1: 10.0,
                cap: Some(1),
            };
            let mut reach = [vec![0.0, 0.0, 1.0], vec![1.0, 1.0, 0.0]];
            if first == 0 {
                reach.swap(0, 1);
            }
            let mut game = LastRound::build(
                Hands::new(combos.clone()),
                None,
                spot,
                first,
                [0.0; 2],
                reach,
            )
            .unwrap();
            game.iterate(2000);
            let root = game.root();
            let bet = game.action_index(root, Action::Bet).unwrap();
            let node = game.follow(&[bet]).unwrap();
            let call = game.action_index(node, Action::Call).unwrap();
            let value = game.average(root, 0)[bet];
            let bluff = game.average(root, 1)[bet];
            let catch = game.average(node, 2)[call];
            assert!(value > 0.98, "value bets {value}");
            assert!((bluff - 0.5).abs() < 0.03, "air bluffs {bluff}");
            assert!((catch - 0.5).abs() < 0.03, "catcher calls {catch}");
            let ev = game.mean(first, &game.eval(first, Mode::Average));
            assert!((ev - 2.5).abs() < 0.1, "bettor EV {ev}");
        }
    }

    #[test]
    fn a_loaded_strategy_grades_the_same() {
        let combos = sample_combos(40);
        let mut g = LastRound::new(combos.clone(), LastRoundSpot::small());
        g.iterate(15);
        let mut o = LastRound::new(combos, LastRoundSpot::small());
        o.load_strategy(|line, p| {
            let mut node = g.root();
            for a in line {
                let Node::Decision { children, .. } = &g.nodes[node] else {
                    panic!()
                };
                node = children[g.action_index(node, *a).unwrap()];
            }
            let Node::Decision {
                player, actions, ..
            } = &g.nodes[node]
            else {
                panic!()
            };
            assert_eq!(*player, p);
            Ok(actions
                .iter()
                .enumerate()
                .map(|(i, &a)| {
                    (
                        a,
                        g.action_freq(node, i).into_iter().map(f64::from).collect(),
                    )
                })
                .collect())
        })
        .unwrap();
        assert!((g.exploitability() - o.exploitability()).abs() < 1e-5);
    }

    #[test]
    fn action_values_mix_back_to_the_root_value() {
        let combos = sample_combos(40);
        let mut g = LastRound::new(combos.clone(), LastRoundSpot::small());
        g.iterate(50);
        let ev = g.root_ev().1;
        let opp = vec![1.0; combos.len()];
        for (i, c) in combos.iter().enumerate() {
            let v = g.action_values(&[], c.cards, &opp).unwrap();
            let mixed: f64 = v
                .iter()
                .zip(g.average(g.root(), i))
                .map(|(x, p)| x.1 * p)
                .sum();
            assert!((mixed - ev[i]).abs() < 1e-6, "{mixed} vs {}", ev[i]);
            let v = g.action_values(&[1], c.cards, &opp).unwrap();
            assert_eq!(v[0].0, Action::Fold);
            assert!((v[0].1 + 4.0).abs() < 1e-9);
        }
    }

    /// Pair-by-pair value of one deal for `p`, written apart from the vector walk.
    fn deal_value(g: &LastRound, node: usize, p: usize, h: [usize; 2]) -> f64 {
        match &g.nodes[node] {
            Node::Fold { winner, win } => {
                if *winner == p {
                    *win
                } else {
                    -*win
                }
            }
            Node::Showdown { half } => {
                let (a, b) = (g.hands.combos[h[p]].key, g.hands.combos[h[1 - p]].key);
                if a > b {
                    *half
                } else if a < b {
                    -*half
                } else {
                    0.0
                }
            }
            Node::Decision {
                player, children, ..
            } => {
                let s = g.average(node, h[*player]);
                children
                    .iter()
                    .zip(s)
                    .map(|(&c, s)| s * deal_value(g, c, p, h))
                    .sum()
            }
        }
    }

    /// Best response for one hero hand against a weighted list of opponent hands.
    fn deal_best(g: &LastRound, node: usize, p: usize, hero: usize, opp: &[(usize, f64)]) -> f64 {
        match &g.nodes[node] {
            Node::Decision {
                player, children, ..
            } => {
                if *player == p {
                    children
                        .iter()
                        .map(|&c| deal_best(g, c, p, hero, opp))
                        .fold(f64::NEG_INFINITY, f64::max)
                } else {
                    children
                        .iter()
                        .enumerate()
                        .map(|(ai, &c)| {
                            let sub: Vec<_> = opp
                                .iter()
                                .map(|&(o, w)| (o, w * g.average(node, o)[ai]))
                                .collect();
                            deal_best(g, c, p, hero, &sub)
                        })
                        .sum()
                }
            }
            _ => opp
                .iter()
                .map(|&(o, w)| {
                    let mut h = [0; 2];
                    h[p] = hero;
                    h[1 - p] = o;
                    w * deal_value(g, node, p, h)
                })
                .sum(),
        }
    }

    #[test]
    fn values_and_exploitability_match_a_pair_by_pair_checker() {
        let combos = sample_combos(14);
        let n = combos.len();
        let r0: Vec<f64> = (0..n).map(|i| 0.2 + (i % 3) as f64 * 0.4).collect();
        let r1: Vec<f64> = (0..n).map(|i| 0.3 + (i % 5) as f64 * 0.2).collect();
        let spot = LastRoundSpot {
            pot: 4.0,
            bet: 2.0,
            stack0: 8.0,
            stack1: 8.0,
            cap: Some(3),
        };
        let mut g = LastRound::build(
            Hands::new(combos.clone()),
            None,
            spot,
            1,
            [1.0, 0.5],
            [r0, r1],
        )
        .unwrap();
        g.iterate(15);
        let (e0, e1) = g.root_ev();
        let ev = [e0, e1];
        let mut gain = 0.0;
        for p in 0..2 {
            let (mut avg, mut best, mut mass) = (0.0, 0.0, 0.0);
            for i in 0..n {
                let opp: Vec<(usize, f64)> = (0..n)
                    .filter(|&j| combos[i].mask & combos[j].mask == 0)
                    .map(|j| (j, g.reach[1 - p][j]))
                    .collect();
                let m: f64 = opp.iter().map(|x| x.1).sum();
                let v: f64 = opp
                    .iter()
                    .map(|&(j, w)| {
                        let mut h = [0; 2];
                        h[p] = i;
                        h[1 - p] = j;
                        w * deal_value(&g, g.root, p, h)
                    })
                    .sum();
                assert!(
                    (v / m - ev[p][i]).abs() < 1e-4,
                    "p{p} hand {i}: {} vs {}",
                    v / m,
                    ev[p][i]
                );
                avg += g.reach[p][i] * v;
                best += g.reach[p][i] * deal_best(&g, g.root, p, i, &opp);
                mass += g.reach[p][i] * m;
            }
            gain += (best - avg) / mass;
        }
        assert!((0.5 * gain - g.exploitability()).abs() < 1e-4);
    }

    #[test]
    fn root_values_sum_to_zero() {
        let mut game = LastRound::new(sample_combos(60), LastRoundSpot::small());
        game.iterate(20);
        let total =
            game.mean(0, &game.eval(0, Mode::Average)) + game.mean(1, &game.eval(1, Mode::Average));
        assert!(total.abs() < 1e-9, "values sum to {total}");
    }

    #[test]
    fn exploitability_falls_near_zero() {
        let mut game = LastRound::new(sample_combos(80), LastRoundSpot::small());
        game.iterate(5);
        let early = game.exploitability();
        game.iterate(300);
        let late = game.exploitability();
        assert!(
            late < early,
            "exploitability {late} should fall from {early}"
        );
        assert!(late < 0.01 * 8.0, "late {late} on a pot of 8");
    }

    fn word(a: BetAction) -> &'static str {
        match a {
            BetAction::Fold => "fold",
            BetAction::Check => "check",
            BetAction::Call => "call",
            BetAction::Bet => "bet",
            BetAction::Raise => "raise",
        }
    }

    /// Walk every line of the solver tree beside the rules engine.
    fn compare(
        g: &LastRound,
        node: usize,
        h: &Hand,
        street: Street,
        base: [f64; 2],
        lines: &mut usize,
    ) {
        let live = h.phase() == Phase::Betting && h.street() == street;
        match &g.nodes[node] {
            Node::Decision {
                player,
                actions,
                children,
            } => {
                assert!(live, "rules closed the round early");
                assert_eq!(h.actor(), Some(*player));
                let legal = h.legal_bets();
                let names: Vec<_> = legal.iter().map(|&a| word(a)).collect();
                let tree: Vec<_> = actions.iter().map(|a| a.word()).collect();
                assert_eq!(names, tree);
                for (a, &c) in legal.iter().zip(children) {
                    let mut h2 = h.clone();
                    h2.bet(*a).unwrap();
                    compare(g, c, &h2, street, base, lines);
                }
            }
            Node::Fold { winner, win } => {
                assert_eq!(h.phase(), Phase::Over);
                let loser = 1 - winner;
                assert!((h.contrib(loser) as f64 - base[loser] - win).abs() < 1e-9);
                *lines += 1;
            }
            Node::Showdown { half } => {
                assert!(!live, "tree closed the round early");
                let matched = h.contrib(0).min(h.contrib(1)) as f64;
                assert!(
                    (matched - base[0] - half).abs() < 1e-9,
                    "{matched} vs {half}"
                );
                *lines += 1;
            }
        }
    }

    #[test]
    fn tree_matches_the_rules_engine() {
        for (stacks, left) in [
            ([60u32, 60], 2usize),
            ([200, 200], 6),
            ([35, 80], 2),
            ([80, 35], 2),
            ([10, 50], 2),
            ([50, 10], 2),
            ([12, 90], 2),
        ] {
            for button in 0..2 {
                let mut s = Setup::heads_up(3);
                s.stacks = stacks.to_vec();
                s.button = button;
                s.players_left_in_event = left;
                let mut h = Hand::start(s).unwrap();
                while matches!(h.phase(), Phase::Betting | Phase::Drawing) {
                    if h.phase() == Phase::Drawing {
                        h.draw(0).unwrap();
                        continue;
                    }
                    let g = for_hand(
                        &h,
                        Hands::new(sample_combos(4)),
                        None,
                        [vec![1.0; 4], vec![1.0; 4]],
                        None,
                    )
                    .unwrap();
                    let mut lines = 0;
                    compare(&g, g.root(), &h, h.street(), [0.0; 2], &mut lines);
                    assert!(lines > 1);
                    // Rebuilt mid-round, after the first action.
                    for a in h.legal_bets() {
                        let mut mid = h.clone();
                        mid.bet(a).unwrap();
                        if mid.phase() == Phase::Betting {
                            let g = for_hand(
                                &mid,
                                Hands::new(sample_combos(4)),
                                None,
                                [vec![1.0; 4], vec![1.0; 4]],
                                None,
                            )
                            .unwrap();
                            compare(&g, g.root(), &mid, mid.street(), [0.0; 2], &mut lines);
                        }
                    }
                    while h.phase() == Phase::Betting {
                        let l = h.legal_bets();
                        h.bet(if l.contains(&BetAction::Check) {
                            BetAction::Check
                        } else {
                            BetAction::Call
                        })
                        .unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn nuts_folds_less_than_trash_facing_a_bet() {
        let mut game = LastRound::new(sample_combos(2000), LastRoundSpot::small());
        game.iterate(60);
        let bet = game.action_index(game.root(), Action::Bet).unwrap();
        let node = game.follow(&[bet]).unwrap();
        let mut order: Vec<usize> = (0..game.hands()).collect();
        order.sort_by_key(|&i| game.hands.combos[i].key);
        let fold = |hs: &[usize]| {
            hs.iter().map(|&i| game.average(node, i)[0]).sum::<f64>() / hs.len() as f64
        };
        assert!(fold(&order[1900..]) < 0.05);
        assert!(fold(&order[..200]) > 0.8);
    }

    #[test]
    #[ignore]
    fn full_last_round_timing() {
        let ones = vec![1.0; theta_cards::badugi::NUM_HANDS];
        let mut game = LastRound::build(
            Hands::all(),
            None,
            LastRoundSpot::small(),
            1,
            [0.0; 2],
            [ones.clone(), ones.clone()],
        )
        .unwrap();
        let t = std::time::Instant::now();
        game.iterate(10);
        eprintln!("full last round: {:?} per iteration", t.elapsed() / 10);
        for _ in 0..4 {
            game.iterate(10);
            eprintln!(
                "{} iterations: exploitability {:.4} ({:.2}% pot)",
                game.iterations(),
                game.exploitability(),
                100.0 * game.exploitability() / 8.0
            );
        }
    }

    #[test]
    fn last_round_solve_returns_a_mix() {
        let cards = theta_cards::badugi::parse_hand("As2h3d4c").unwrap();
        let r = solve_last_round_hand(cards, 3, true).unwrap();
        assert_eq!(r.hands, 270_725);
        let sum: f64 = r.actions.iter().map(|(_, p)| p).sum();
        assert!((sum - 1.0).abs() < 1e-6);
    }
}
