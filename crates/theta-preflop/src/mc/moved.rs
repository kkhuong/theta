//! How far a sampled hand's strategies still moved over the last half of its deals: what its frequencies and EVs are worth as they stand.
//!
//! A gain ([`super::accuracy`]) is of the whole hand: one decision, and far more one hand, can still be off. Measured against solves of many more deals
//! (results/answer_quality_2027-01-01): the gap between the EVs of a hand's two best actions is off by a constant of the decision over the square root of the
//! deals in which somebody held that hand there. The constant shows in how far the gaps moved ([`Moved::ev_noise`]).
//!
//! (`theta_postflop::settle` is the other question: whether a counted solve's first decisions still move, which tells it to go on.)
//!
//! The solver remembers its strategies at every power of two of its deals ([`Halves`]), the last two of them. The newest from before the last half is then
//! from half to a quarter of the deals, so what moved since is given for each doubling: what the last half alone would have moved, whatever the count.
//! Nothing of the deals or of what they teach changes by it.

use super::*;
use crate::hands::class_weight;
use crate::reach::{share_of_all_hands, LEAST_REACH};
use serde::{Deserialize, Serialize};

/// The first time the strategies are remembered, deals.
const FIRST: u64 = 1 << 12;
/// A stretch tells how far the strategies move when it began at this share of the deals or before.
const SHORTEST: f64 = 0.8;
/// A decision the hand comes to at least this often is a common one.
pub const COMMON: f64 = 0.01;
/// The noise of a decision holds for this share of its hands. (Beyond it the better action was the worse one in truth for 0.3 % of the hands of a good
/// solve, without it for 4.5 %.)
const NOISE_OF: f64 = 0.95;

/// One decision of the hand's first street as it was.
struct Was {
    /// The deals that had come by.
    visits: f64,
    /// `bucket * actions + action`: how often, and worth how much more than the first action.
    plays: Vec<f32>,
    values: Vec<f32>,
}

/// The strategies at the last two powers of two of the deals.
#[derive(Default)]
pub(super) struct Halves {
    kept: Vec<(u64, Vec<Option<Was>>)>,
}

impl Halves {
    pub(super) fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// Whether the strategies are to be remembered somewhere in the deals after `from`, up to `to`.
    pub(super) fn due(from: u64, to: u64) -> bool {
        to >= FIRST && from < 1 << to.ilog2()
    }

    fn keep(&mut self, dealt: u64, was: Vec<Option<Was>>) {
        self.kept.retain(|(at, _)| *at < dealt);
        self.kept.push((dealt, was));
        if self.kept.len() > 2 {
            self.kept.remove(0);
        }
    }

    pub(super) fn clear(&mut self) {
        self.kept.clear();
    }

    /// The newest from before the last half of `dealt`; for a hand that came out of its file and dealt less than it had, where it began.
    fn before_the_last_half(&self, dealt: u64) -> Option<&(u64, Vec<Option<Was>>)> {
        let first = || {
            self.kept
                .first()
                .filter(|(at, _)| *at as f64 <= dealt as f64 * SHORTEST)
        };
        self.kept
            .iter()
            .rev()
            .find(|(at, _)| at * 2 <= dealt)
            .or_else(first)
    }
}

/// How far one decision moved for each doubling of the deals.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moved {
    /// The largest change of how often the range takes an action, points.
    pub points: f64,
    /// The gap between the EVs of a hand's two best actions is off by less than this, for the hands with the fewest deals of their own too (a suited one);
    /// in the unit of the hand's EVs. None: no hand has two.
    pub ev_noise: Option<f64>,
}

/// What is known of how good one decision is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Learnt {
    /// The decision's path.
    pub line: String,
    /// How often the hand comes here.
    pub reached: f64,
    /// Enough deals came by ([`Decision::visited_enough`]).
    pub visited_enough: bool,
    /// None: too few deals, or none since the hand came out of its file or its strategies were changed otherwise.
    pub moved: Option<Moved>,
}

impl McSolver {
    /// The deals the strategies were learnt from, those before the hand came out of its file too: the first decision counts every one.
    pub(super) fn learnt_from(&self) -> u64 {
        self.nodes[0]
            .decision()
            .map_or(0, |first| first.store.visits.load(Ordering::Relaxed))
    }

    /// Before a run: a hand that has learnt and remembers nothing (out of its file, after a lock) begins here.
    pub(super) fn remember_the_start(&self) {
        let learnt = self.learnt_from();
        if learnt >= FIRST
            && self
                .halves
                .lock()
                .expect("no panic while it is held")
                .is_empty()
        {
            self.remember(learnt);
        }
    }

    /// Remembers the strategies as they are after `dealt` deals. (Other threads may go on meanwhile.)
    pub(super) fn remember(&self, dealt: u64) {
        let street = self.nodes[0].decision().map_or(0, |first| first.street);
        let was = self
            .nodes
            .iter()
            .map(|node| {
                let decision = node
                    .decision()
                    .filter(|decision| decision.street == street)?;
                let flat = |of: &dyn Fn(usize) -> Vec<f64>| {
                    (0..decision.buckets())
                        .flat_map(of)
                        .map(|number| number as f32)
                        .collect()
                };
                Some(Was {
                    visits: decision.visits() as f64,
                    plays: flat(&|bucket| decision.average(bucket)),
                    values: flat(&|bucket| {
                        decision
                            .action_values(bucket)
                            .unwrap_or_else(|| vec![f64::NAN; decision.children.len()])
                    }),
                })
            })
            .collect();
        self.halves
            .lock()
            .expect("no panic while it is held")
            .keep(dealt, was);
    }

    /// The decisions of the hand's first street that the hands reach often enough ([`LEAST_REACH`]), and how far they moved over the last half of the deals.
    pub fn learnt(&self) -> Vec<Learnt> {
        let deals = self.learnt_from();
        let halves = self.halves.lock().expect("no panic while it is held");
        // (Another number of decisions: a branch was added since.)
        let before = halves
            .before_the_last_half(deals)
            .filter(|(_, was)| was.len() == self.nodes.len());
        let street = self.nodes[0].decision().map_or(0, |first| first.street);
        let by_class = self.subtree().is_none() && self.buckets_are_classes(0);
        let parents = by_class.then(|| self.parents());
        let first_street = self.nodes.iter().enumerate().filter_map(|(i, node)| {
            Some((
                i,
                node.decision()
                    .filter(|decision| decision.street == street)?,
            ))
        });
        first_street
            .filter_map(|(index, decision)| {
                let (reached, range) = self.comes_here(index, decision, parents.as_deref(), deals);
                let moved = before.and_then(|(at, was)| {
                    Some(decision.moved_since(
                        was[index].as_ref()?,
                        &range,
                        |bucket| self.share_of_deals(index, bucket),
                        (deals as f64 / *at as f64).log2(),
                    ))
                });
                (reached >= LEAST_REACH).then(|| Learnt {
                    line: self.nodes[index].path_string(),
                    reached,
                    visited_enough: decision.visited_enough(),
                    moved,
                })
            })
            .collect()
    }

    /// How often the hand comes to a decision, and the weight of each of the player's buckets there. By hand class the range is known; else every bucket
    /// counts the same, and how often the deals came by stands for the reach.
    fn comes_here(
        &self,
        index: usize,
        decision: &Decision,
        parents: Option<&[Option<usize>]>,
        deals: u64,
    ) -> (f64, Vec<f64>) {
        let by_class = |way: &Vec<(usize, usize)>| {
            way.iter().all(|&(at, _)| {
                self.nodes[at]
                    .decision()
                    .is_some_and(|decision| decision.buckets() == NUM_CLASSES)
            })
        };
        let way = parents
            .map(|parents| self.line_by(parents, index))
            .filter(by_class);
        let Some(way) = way else {
            return (
                decision.visits() as f64 / deals.max(1) as f64,
                vec![1.0; decision.buckets()],
            );
        };
        let reached = (0..self.setup.players())
            .map(|player| share_of_all_hands(&self.reach_along(&way, player)))
            .product();
        let mut range = self.reach_along(&way, decision.actor);
        (range.iter_mut().enumerate())
            .for_each(|(class, weight)| *weight *= f64::from(class_weight(class)));
        (reached, range)
    }
}

impl Decision {
    /// How far the play of `range` moved since `was`, `doublings` of the deals ago. `share_of_deals`: [`McSolver::share_of_deals`] here.
    fn moved_since(
        &self,
        was: &Was,
        range: &[f64],
        share_of_deals: impl Fn(usize) -> f64,
        doublings: f64,
    ) -> Moved {
        let (actions, all) = (self.children.len(), range.iter().sum::<f64>());
        // A mean of n deals is 1 / n as uncertain (squared), and what it moved since n0 of them is 1 / n0 - 1 / n: as if it had been so few deals.
        let now_visits = self.visits() as f64;
        let between = 1.0 / was.visits.max(1.0) - 1.0 / now_visits.max(1.0);
        let now: Vec<Vec<f64>> = (0..self.buckets()).map(|b| self.average(b)).collect();
        let change = |action: usize| {
            (0..self.buckets())
                .map(|bucket| {
                    range[bucket]
                        * (now[bucket][action] - f64::from(was.plays[bucket * actions + action]))
                })
                .sum::<f64>()
                .abs()
        };
        let points = if all > 0.0 {
            100.0 * (0..actions).map(change).fold(0.0, f64::max) / all
        } else {
            0.0
        };
        let mut gaps: Vec<(f64, f64)> = (0..self.buckets())
            .filter(|&bucket| range[bucket] > 0.0)
            .filter_map(|bucket| {
                let values = self.action_values(bucket)?;
                let (best, second) = two_best(&values)?;
                let moved = (values[best] - values[second])
                    - f64::from(
                        was.values[bucket * actions + best] - was.values[bucket * actions + second],
                    );
                (moved.is_finite() && between > 0.0).then(|| {
                    (
                        moved.abs() * (share_of_deals(bucket) / between).sqrt(),
                        range[bucket],
                    )
                })
            })
            .collect();
        gaps.sort_by(|one, other| one.0.total_cmp(&other.0));
        let (counted, mut so_far) = (gaps.iter().map(|gap| gap.1).sum::<f64>(), 0.0);
        let of_one_deal = gaps
            .iter()
            .find(|gap| {
                so_far += gap.1;
                so_far >= NOISE_OF * counted
            })
            .map(|gap| gap.0);
        let ev_noise = of_one_deal.map(|noise| {
            noise
                / (now_visits * (0..self.buckets()).map(&share_of_deals).fold(1.0, f64::min)).sqrt()
        });
        Moved {
            points: points / doublings,
            ev_noise,
        }
    }
}

/// The places of the largest and the second largest value.
fn two_best(values: &[f64]) -> Option<(usize, usize)> {
    let best = (0..values.len()).max_by(|&one, &other| values[one].total_cmp(&values[other]))?;
    let second = (0..values.len())
        .filter(|&place| place != best)
        .max_by(|&one, &other| values[one].total_cmp(&values[other]))?;
    Some((best, second))
}
