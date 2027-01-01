//! One player's walk of the tree, as Pio's algorithms do it: the values of the player's hands come back up, and at each decision of theirs the algorithm
//! learns from them. Three of the four are [`walk`] with their own [`Algorithm`]; `v4_large` (its walk carries the matchups too) shares the end of a hand
//! and the dealt cards.
//!
//! Every sum is taken in the order of the actions and of the cards, whichever core was first: the bits are those of a walk on one core.

use super::*;
use theta_postflop::tree::ChanceNode;

/// What does not change on the way down.
pub(crate) struct Pass<'a> {
    pub g: &'a Tables,
    pub pio: &'a PioNodes,
    pub dead: &'a DeadActions,
    /// The player who learns. The other one's reach goes down the tree.
    pub trav: usize,
    pub rake: Rake,
    /// Suits that play alike learn from their average.
    pub iso: bool,
}

/// An algorithm of Pio's: how it plays and learns at a decision.
pub(crate) trait Algorithm: Sync {
    /// Incentives are added to the values before the suits are averaged, or after.
    const INCENTIVES_BEFORE_SUITS: bool;
    /// A locked decision shows no frequency for an action that is taken out of the tree.
    const LOCKED_SHOWS_DEAD_AS_0: bool;

    /// The strategy that `n` hands play now; `learns`: at a decision of the player who learns.
    fn strategy(&self, pass: &Pass, a: &mut ActionNode, n: usize, learns: bool) -> Vec<f32>;

    /// The new strategy from the value of each action, of the decision, and the matchups (the other's reach that each hand meets).
    fn learn(&self, pass: &Pass, a: &mut ActionNode, actions: &[Vec<f64>], value: &[f64], matchups: &[f64]);
}

impl Pass<'_> {
    /// The values of the learning player's hands where the hand is over; None elsewhere.
    fn at_the_end(&self, node: &Node, reach: &[f32]) -> Option<Vec<f64>> {
        match node {
            Node::Fold { folder, pot, invested, .. } => Some(fold_values(self.g, self.trav, reach, self.fold_wins(*folder, *pot, *invested))),
            Node::Showdown { pot, invested, table, .. } => {
                Some(showdown_values(self.g, table, self.trav, reach, *pot - self.rake.taken(*pot, *invested), invested[self.trav]))
            }
            _ => None,
        }
    }

    /// What the learning player wins when `folder` folds.
    fn fold_wins(&self, folder: usize, pot: f64, invested: [f64; 2]) -> f64 {
        let taken = self.rake.taken(pot, invested);
        if folder == self.trav { -invested[self.trav] } else { pot + invested[1 - self.trav] - taken }
    }

    /// As [`Self::at_the_end`], with the matchups: `v4_large` takes a fold's values from them.
    pub fn at_the_end_with_matchups(&self, node: &Node, reach: &[f32], wanted: bool) -> Option<(Vec<f64>, Vec<f64>)> {
        if let Node::Fold { folder, pot, invested, .. } = node {
            let wins = self.fold_wins(*folder, *pot, *invested);
            let matchups = self.matchups(reach);
            return Some((matchups.iter().map(|x| x * wins).collect(), if wanted { matchups } else { Vec::new() }));
        }
        Some((self.at_the_end(node, reach)?, if wanted { self.matchups(reach) } else { Vec::new() }))
    }

    pub fn matchups(&self, reach: &[f32]) -> Vec<f64> {
        fold_values(self.g, self.trav, reach, 1.0)
    }

    /// The values over the cards that can come, each `below` with the other's reach without the hands it blocks.
    pub fn runouts(&self, ch: &mut ChanceNode, reach: &[f32], below: impl Fn(&mut Node, &[f32]) -> Vec<f64> + Sync) -> Vec<f64> {
        let (weight, cards) = (ch.weight, ch.cards.clone());
        let after = |(child, &card): (&mut Node, &Card)| {
            let blocked = |player: usize| self.g.card_hands[player][card as usize].iter().map(|&h| h as usize);
            let mut reach = reach.to_vec();
            blocked(1 - self.trav).for_each(|h| reach[h] = 0.0);
            let mut values = below(child, &reach);
            blocked(self.trav).for_each(|h| values[h] = 0.0);
            values
        };
        let parts: Vec<Vec<f64>> = ch.children_mut().par_iter_mut().zip(cards.par_iter()).map(after).collect();
        parts.into_iter().fold(vec![0.0; self.g.hands[self.trav].len()], add).into_iter().map(|x| x * weight).collect()
    }
}

/// `one` of every action's subtree (with its number), in their order: before the river on all cores.
pub(crate) fn each_action<T: Send>(a: &mut ActionNode, one: impl Fn(usize, &mut Node) -> T + Sync + Send) -> Vec<T> {
    if a.board.len() < 5 && a.children.len() > 1 {
        a.children.par_iter_mut().enumerate().map(|(i, child)| one(i, child)).collect()
    } else {
        a.children.iter_mut().enumerate().map(|(i, child)| one(i, child)).collect()
    }
}

/// The reach of a player whose strategy has the rows `strategy` after action `i`.
pub(crate) fn reach_after(reach: &[f32], strategy: &[f32], i: usize) -> Vec<f32> {
    let n = reach.len();
    reach.iter().zip(&strategy[i * n..][..n]).map(|(r, s)| r * s).collect()
}

/// The value of a decision: each action's by how often the hand takes it.
pub(crate) fn value_of(strategy: &[f32], actions: &[Vec<f64>], n: usize) -> Vec<f64> {
    let mut value = vec![0.0f64; n];
    for (i, action) in actions.iter().enumerate() {
        for h in 0..n {
            value[h] += f64::from(strategy[i * n + h]) * action[h];
        }
    }
    value
}

/// Walks `node` for the player who learns, with the other's `reach`; returns the values of their hands.
pub(crate) fn walk<A: Algorithm>(algorithm: &A, pass: &Pass, node: &mut Node, reach: &[f32]) -> Vec<f64> {
    let (g, trav) = (pass.g, pass.trav);
    if !matches!(node, Node::Action(a) if a.player == trav) && reach.iter().all(|&r| r == 0.0) {
        return vec![0.0; g.hands[trav].len()];
    }
    if let Some(values) = pass.at_the_end(node, reach) {
        return values;
    }
    let a = match node {
        Node::Chance(ch) => return pass.runouts(ch, reach, |child, reach| walk(algorithm, pass, child, reach)),
        Node::Action(a) => a,
        _ => unreachable!("the end of a hand is answered above"),
    };
    let (n_act, n) = (a.actions.len(), g.hands[a.player].len());
    if n_act <= 1 {
        // Nothing to choose.
        return a.children.first_mut().map_or_else(|| vec![0.0; g.hands[trav].len()], |child| walk(algorithm, pass, child, reach));
    }
    let learns = a.player == trav;
    let dead = dead_mask(pass.dead, a.id, n_act);
    let mut strategy = algorithm.strategy(pass, a, n, learns);
    if let Some(dead) = dead {
        mask_dead_rows(&mut strategy, dead, n);
    }
    if !learns {
        let parts = each_action(a, |i, child| walk(algorithm, pass, child, &reach_after(reach, &strategy, i)));
        return parts.into_iter().fold(vec![0.0; g.hands[trav].len()], add);
    }
    let mut actions = each_action(a, |_, child| walk(algorithm, pass, child, reach));
    let mut matchups = pass.matchups(reach);
    if A::INCENTIVES_BEFORE_SUITS {
        add_incentives(a, &mut actions, &matchups);
    }
    average_suit_class_rows(pass.iso, &a.board, &g.hands[trav], &mut actions, &mut matchups);
    if !A::INCENTIVES_BEFORE_SUITS {
        add_incentives(a, &mut actions, &matchups);
    }
    let value = value_of(&strategy, &actions, n);
    if !a.locked {
        if let Some(dead) = dead {
            penalise_dead(&mut actions, dead);
        }
        algorithm.learn(pass, a, &actions, &value, &matchups);
    }
    if let Some(dead) = dead.filter(|_| !a.locked || A::LOCKED_SHOWS_DEAD_AS_0) {
        mask_dead_strategy(a, dead, n);
    }
    value
}

/// Adds each action's incentive times the matchups to its values, in f32 as Pio does.
fn add_incentives(a: &ActionNode, actions: &mut [Vec<f64>], matchups: &[f64]) {
    let Some(incentives) = a.incentives().filter(|list| list.len() == actions.len()) else { return };
    for (action, &incentive) in actions.iter_mut().zip(incentives).filter(|(_, &incentive)| incentive != 0.0) {
        for (value, &matchup) in action.iter_mut().zip(matchups) {
            *value = f64::from((*value as f32) + incentive * (matchup as f32));
        }
    }
}

/// Learns hand by hand: `one(h, old, values, new)` gives hand `h`'s new strategy from its row and the values of its actions. A hand of a nodelock keeps its own.
pub(crate) fn learn_by_hand(
    a: &mut ActionNode,
    actions: &[Vec<f64>],
    n: usize,
    mut one: impl FnMut(&mut ActionNode, usize, &[f32], &mut [f32]),
) {
    let n_act = actions.len();
    let (mut values, mut new) = (vec![0.0f32; n_act], vec![0.0f32; n_act]);
    let held = a.frozen().map(<[bool]>::to_vec);
    for h in (0..n).filter(|&h| held.as_ref().is_none_or(|held| !held[h])) {
        values.iter_mut().zip(actions).for_each(|(value, action)| *value = action[h] as f32);
        one(a, h, &values, &mut new);
        new.iter().enumerate().for_each(|(i, &x)| a.strat_sum[i * n + h] = x);
    }
}
