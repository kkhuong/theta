//! Rare decisions that learn together.
//!
//! **Why together.** A player's decision cannot be solved by itself. Take BTN's raise that SB re-raises, and BTN's answer to it: all in or
//! fold. If only SB's call of that all-in gets deals, against the range BTN had there on average, SB finds the best answer to
//! that one range and may fold far too much. BTN would then have to go all in with everything, and is not asked. With more deals for SB it
//! gets worse, not better. (Measured against the exact engine, 3 players, ChipEV: BTN lost up to 5 big blinds a hand there, and about 0.1
//! when both learn together; results/rare_spots_2026-12-31, "Together".)
//!
//! **How.** The decisions take turns, each gets a part of its deals, then the next one. A turn is dealt from what the decisions above
//! play *now* ([`Play::Now`]), not from their average, and a deal counts as often as the others bring it there now. So each decision learns what it
//! would learn in a walk from the top of the line, only from more deals.
//!
//! **Nobody comes there now** is no reason to learn nothing: a few deals ([`SLIPS`]) come from the average ranges ([`Play::OnAverage`]).
//!
//! **What was learnt before counts less** ([`OLD_COUNTS_AS`]). An update counts as often as there were updates before it, so what 800,000
//! visits learnt outweighs 400,000 new deals. When SB begins to call better, BTN has to change too, and cannot while the old visits hold it.

use super::branch::{Branch, Stop};
use super::{McSolver, NodeKind, SeedOf};
use crate::hands::{class_weight, NUM_CLASSES};
use crate::rare::{AIMED_DEALS, OLD_COUNTS_AS, ROUNDS};
use theta_runtime::error::Error;

/// How much the average ranges count beside those of the moment. (2 % and 10 % did alike.)
const SLIPS: f64 = 0.02;

/// What the decisions above a learner do.
#[derive(Clone, Copy)]
enum Play {
    Now,
    OnAverage,
}

/// The hands that come to a learner.
struct Arrivals {
    branch: Branch,
    /// For every player, the share of the hands at the top of the line that come on to the learner.
    come_on: Vec<f64>,
}

impl Arrivals {
    fn chance(&self) -> f64 {
        self.come_on.iter().product()
    }

    /// Lets a deal count `times` as often as the other players bring it here: what the player who learns does comes on top.
    fn count(&mut self, times: f64) {
        let others = |player: usize| {
            self.come_on
                .iter()
                .enumerate()
                .filter(move |&(other, _)| other != player)
                .map(|(_, share)| share)
                .product::<f64>()
        };
        self.branch.counts = (0..self.come_on.len())
            .map(|player| times * others(player))
            .collect();
    }
}

/// Whether what a decision learnt before the turns counts less ([`OLD_COUNTS_AS`]).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Before {
    CountsLess,
    CountsInFull,
}

/// A decision that learns.
pub(super) struct Learner {
    pub(super) node: usize,
    /// The way to it from the root ([`McSolver::line_to`]).
    line: Vec<(usize, usize)>,
    /// The step of the way from which on the decisions learn too; the length of the way for the top one itself.
    top: usize,
    before: Before,
    /// Who comes here on average, as it was at the first turn.
    on_average: Option<Arrivals>,
    /// Its visits after its last turn.
    visits: u64,
}

impl Learner {
    pub(super) fn new(node: usize, line: Vec<(usize, usize)>, top: usize, before: Before) -> Self {
        Learner {
            node,
            line,
            top,
            before,
            on_average: None,
            visits: 0,
        }
    }

    /// The first decision of its line that learns.
    pub(super) fn top(&self) -> usize {
        self.line.get(self.top).map_or(self.node, |&(at, _)| at)
    }

    /// Whether decision `at` is above it.
    pub(super) fn is_below(&self, at: usize) -> bool {
        self.line.iter().any(|&(above, _)| above == at)
    }

    /// A learner asked for though its decision is common ([`Before::CountsInFull`]).
    pub(super) fn is_common(&self) -> bool {
        self.before == Before::CountsInFull
    }
}

impl McSolver {
    /// Every player's range at a learner when the decisions above it that learn too play as `play` says, and the share of the player's hands
    /// at the top that this is. Above the top all play as the solution does.
    fn ranges_of_arrivals(&self, learner: &Learner, play: Play) -> (Vec<Vec<f64>>, Vec<f64>) {
        let (solution, learning) = learner.line.split_at(learner.top);
        let hands = |range: &[f64]| {
            (0..NUM_CLASSES)
                .map(|class| range[class] * f64::from(class_weight(class)))
                .sum::<f64>()
        };
        let of_player = |player: usize| {
            let start = self.reach_along(solution, player);
            let all = hands(&start);
            let range = self.play_along(start, learning, player, |at, action| match play {
                Play::Now => self.strategy_now(at, action),
                Play::OnAverage => self.action_strategy(at, action),
            });
            let share = hands(&range) / all;
            (range, share)
        };
        (0..self.setup.players()).map(of_player).unzip()
    }

    /// Who comes to a learner on average. An error where nobody does, or the ranges (nearly) never fit together.
    fn arrivals_on_average(&self, learner: &Learner) -> Result<Arrivals, Error> {
        self.can_branch(learner.node, &learner.line)?;
        let (ranges, come_on) = self.ranges_of_arrivals(learner, Play::OnAverage);
        Ok(Arrivals {
            branch: self.ready(self.branch_with(learner.node, ranges)?)?,
            come_on,
        })
    }

    /// Who comes to a learner now. None: nobody, or the ranges seldom fit together, which is as good as nobody.
    fn arrivals_now(&self, learner: &Learner) -> Result<Option<Arrivals>, Error> {
        let (ranges, come_on) = self.ranges_of_arrivals(learner, Play::Now);
        if come_on.contains(&0.0) {
            return Ok(None);
        }
        let mut branch = self.branch_with(learner.node, ranges)?;
        Ok(branch
            .deals_readily()
            .then_some(Arrivals { branch, come_on }))
    }

    /// One turn of a learner: its deals of one round, less the updates it had from the others' turns since its last one (every deal goes on to the
    /// decisions below). An error when no deal can be aimed at it.
    pub(super) fn take_turn(
        &mut self,
        learner: &mut Learner,
        seed: u64,
        threads: usize,
        stop: &Stop,
    ) -> Result<(), Error> {
        if learner.on_average.is_none() {
            learner.on_average = Some(self.arrivals_on_average(learner)?);
            if let (Before::CountsLess, NodeKind::Decision(d)) =
                (learner.before, &mut self.nodes[learner.node].kind)
            {
                d.count_at_most(OLD_COUNTS_AS);
            }
            learner.visits = self.visits_at(learner.node);
        }
        let had = self.visits_at(learner.node).saturating_sub(learner.visits);
        let deals = (AIMED_DEALS / ROUNDS).saturating_sub(had);
        if deals > 1 {
            self.deal_a_turn(learner, deals, seed, threads, stop)?;
        }
        learner.visits = self.visits_at(learner.node);
        Ok(())
    }

    fn visits_at(&self, node: usize) -> u64 {
        self.nodes[node].decision().map_or(0, |d| d.visits())
    }

    fn deal_a_turn(
        &mut self,
        learner: &mut Learner,
        deals: u64,
        seed: u64,
        threads: usize,
        stop: &Stop,
    ) -> Result<(), Error> {
        // (Above the top nobody learns: who comes there now are those who do on average.)
        let is_top = learner.top == learner.line.len();
        let now = if is_top {
            None
        } else {
            self.arrivals_now(learner)?
        };
        let Some(on_average) = &mut learner.on_average else {
            return Ok(());
        };
        let seed = Self::seed_after(seed, learner.node as u64, SeedOf::RareSpot);
        let Some(mut now) = now else {
            on_average.count(if is_top { 1.0 } else { SLIPS });
            return self.deal_to(on_average, deals, threads, seed, stop);
        };
        // (As many deals of each as they count: then all deals count about the same.)
        let (slips, moment) = (SLIPS * on_average.chance(), (1.0 - SLIPS) * now.chance());
        let slipped = ((deals as f64 * slips / (slips + moment)).ceil() as u64).clamp(1, deals - 1);
        on_average.count(SLIPS * deals as f64 / slipped as f64);
        now.count((1.0 - SLIPS) * deals as f64 / (deals - slipped) as f64);
        self.deal_to(on_average, slipped, threads, seed, stop)?;
        self.deal_to(&mut now, deals - slipped, threads, seed, stop)
    }

    fn deal_to(
        &mut self,
        arrivals: &mut Arrivals,
        deals: u64,
        threads: usize,
        seed: u64,
        stop: &Stop,
    ) -> Result<(), Error> {
        arrivals.branch.stop_when(stop.clone());
        self.run_branch_parallel(&arrivals.branch, deals, threads, seed)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::betting::HandSetup;
    use crate::mc::{McSolver, NodeKind, Rng, Sampling};
    use crate::nash::EquityModel;
    use crate::tree::TreeRules;

    /// Counting for less changes how much new deals move a decision, not what it says.
    #[test]
    fn what_was_learnt_stays_when_it_counts_less() {
        let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
        let mut hand = McSolver::new(
            setup,
            EquityModel::ChipEv { rake: None },
            2,
            &TreeRules::PushFold,
            Sampling::Explore,
            Rng::new([3, 1, 4, 1]),
        )
        .unwrap();
        hand.run(20_000);
        let NodeKind::Decision(root) = &mut hand.nodes[0].kind else {
            panic!("the root decides")
        };
        let says = |d: &super::super::Decision| {
            (0..169)
                .flat_map(|hand| [d.average(hand), d.action_values(hand).unwrap()].concat())
                .collect::<Vec<f64>>()
        };
        let (visits, before) = (root.visits(), says(root));
        root.count_at_most(1_000);
        assert!(
            visits > 10_000 && root.visits() == 1_000,
            "{visits}, then {}",
            root.visits()
        );
        for (was, is) in before.iter().zip(says(root)) {
            assert!(
                (was.is_nan() && is.is_nan()) || (was - is).abs() <= 1e-9 * was.abs().max(1.0),
                "{was}, then {is}"
            );
        }
        root.count_at_most(5_000);
        assert_eq!(root.visits(), 1_000, "never more than there were");
    }
}
