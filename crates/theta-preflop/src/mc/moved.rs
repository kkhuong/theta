//! How far a sampled hand's strategies still moved over the last half of its deals: what its frequencies and EVs are worth as they stand.
//!
//! A gain ([`super::accuracy`]) is of the whole hand: one decision, and far more one hand, can still be off. Measured against solves of many more deals
//! (results/answer_quality_2027-01-01): the gap between the EVs of a hand's two best actions is off by a constant of the decision over the square root of the
//! deals in which somebody held that hand there. The constant shows in how far the gaps moved ([`Moved::ev_noise`]).
//!
//! (`theta_postflop::settle` is the other question: whether a counted solve's first decisions still move, which tells it to go on.)
//!
//! The solver remembers its strategies at [`MIN_DEALS`], its doublings and its halvings ([`Halves`]), the last two of them: where a solve looks whether it
//! has settled ([`super::settled`]), they are those of half the deals. In between the newest from before the last half is from half to a quarter of the
//! deals, so what moved since is given for each doubling: what the last half alone would have moved, whatever the count.
//! Nothing of the deals or of what they teach changes by it.

use super::settled::MIN_DEALS;
use super::*;
use crate::hands::class_weight;
use crate::reach::{share_of_all_hands, LEAST_REACH};
use serde::{Deserialize, Serialize};

/// The strategies are remembered at [`MIN_DEALS`], at twice and at half of it, and so on, down to this many halvings.
const HALVINGS: u32 = 12;
/// A stretch tells how far the strategies move when it began at this share of the deals or before.
const SHORTEST: f64 = 0.8;
/// A decision the hand comes to at least this often is a common one.
pub const COMMON: f64 = 0.01;
/// A frequency that changed by less did not move: what was remembered is rounded ([`Was`]).
const ROUNDING: f64 = 1e-6;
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

/// The strategies at the last two of the times they are remembered ([`Halves::next_after`]).
#[derive(Default)]
pub(super) struct Halves {
    kept: Vec<(u64, Vec<Option<Was>>)>,
}

impl Halves {
    pub(super) fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// The strategies are remembered next once this many deals are dealt.
    pub(super) fn next_after(dealt: u64) -> u64 {
        (0..u64::BITS - MIN_DEALS.ilog2()).map(|doublings| (MIN_DEALS << doublings) >> HALVINGS).find(|&at| at > dealt).unwrap_or(u64::MAX)
    }

    /// Whether the strategies are to be remembered somewhere in the deals after `from`, up to `to`.
    pub(super) fn due(from: u64, to: u64) -> bool {
        Self::next_after(from) <= to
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
    /// What the earlier play loses against the newer one by the newer EVs: the mean over the hands that come here, a hand whose earlier play was the better one
    /// counting as 0; in the unit of the hand's EVs. None: the EV of a play that moved is not known.
    pub worth: Option<f64>,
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

impl super::Accuracy {
    /// The decisions the hand comes to often ([`COMMON`]).
    pub fn common(&self) -> impl Iterator<Item = &Learnt> {
        self.decisions.iter().filter(|decision| decision.reached >= COMMON)
    }

    /// The common decision that moved the most, and how far, points. None: of some nobody knows how far it moved.
    pub fn farthest(&self) -> Option<(&Learnt, f64)> {
        let moved: Vec<(&Learnt, f64)> = self.common().map(|decision| Some((decision, decision.moved?.points))).collect::<Option<_>>()?;
        moved.into_iter().max_by(|one, other| one.1.total_cmp(&other.1))
    }
}

impl McSolver {
    /// The deals the strategies were learnt from, those before the hand came out of its file too: the first decision counts every one.
    pub(super) fn learnt_from(&self) -> u64 {
        self.nodes[0]
            .decision()
            .map_or(0, |d| d.store.visits.load(Ordering::Relaxed))
    }

    /// Before a run: a hand that has learnt and remembers nothing (out of its file, after a lock) begins here.
    pub(super) fn remember_the_start(&self) {
        let learnt = self.learnt_from();
        if learnt >= Halves::next_after(0) && self.halves.lock().expect("no panic while it is held").is_empty() {
            self.remember(learnt);
        }
    }

    /// Remembers the strategies as they are after `dealt` deals. (Other threads may go on meanwhile.)
    pub(super) fn remember(&self, dealt: u64) {
        let street = self.nodes[0].decision().map_or(0, |d| d.street);
        let was = self
            .nodes
            .iter()
            .map(|n| {
                let d = n.decision().filter(|d| d.street == street)?;
                let flat = |of: &dyn Fn(usize) -> Vec<f64>| {
                    (0..d.buckets()).flat_map(of).map(|x| x as f32).collect()
                };
                Some(Was {
                    visits: d.visits() as f64,
                    plays: flat(&|b| d.average(b)),
                    values: flat(&|b| {
                        d.action_values(b)
                            .unwrap_or_else(|| vec![f64::NAN; d.children.len()])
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
        let street = self.nodes[0].decision().map_or(0, |d| d.street);
        let by_class = self.subtree().is_none() && self.buckets_are_classes(0);
        let parents = by_class.then(|| self.parents());
        let first_street = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| Some((i, n.decision().filter(|d| d.street == street)?)));
        first_street
            .filter_map(|(i, d)| {
                let (reached, range) = self.comes_here(i, d, parents.as_deref(), deals);
                let moved = before.and_then(|(at, was)| {
                    Some(d.moved_since(
                        was[i].as_ref()?,
                        &range,
                        |bucket| self.share_of_deals(i, bucket),
                        (deals as f64 / *at as f64).log2(),
                    ))
                });
                (reached >= LEAST_REACH).then(|| Learnt {
                    line: self.nodes[i].path_string(),
                    reached,
                    visited_enough: d.visited_enough(),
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
        d: &Decision,
        parents: Option<&[Option<usize>]>,
        deals: u64,
    ) -> (f64, Vec<f64>) {
        let by_class = |way: &Vec<(usize, usize)>| {
            way.iter().all(|&(at, _)| {
                self.nodes[at]
                    .decision()
                    .is_some_and(|d| d.buckets() == NUM_CLASSES)
            })
        };
        let way = parents.map(|p| self.line_by(p, index)).filter(by_class);
        let Some(way) = way else {
            return (
                d.visits() as f64 / deals.max(1) as f64,
                vec![1.0; d.buckets()],
            );
        };
        let reached = (0..self.setup.players())
            .map(|player| share_of_all_hands(&self.reach_along(&way, player)))
            .product();
        let mut range = self.reach_along(&way, d.actor);
        (range.iter_mut().enumerate()).for_each(|(class, w)| *w *= f64::from(class_weight(class)));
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
        let change = |a: usize| {
            (0..self.buckets())
                .map(|b| range[b] * (now[b][a] - f64::from(was.plays[b * actions + a])))
                .sum::<f64>()
                .abs()
        };
        let points = if all > 0.0 {
            100.0 * (0..actions).map(change).fold(0.0, f64::max) / all
        } else {
            0.0
        };
        let lost = |bucket: usize| -> Option<f64> {
            let change = |action: usize| now[bucket][action] - f64::from(was.plays[bucket * actions + action]);
            let moved: Vec<usize> = (0..actions).filter(|&action| change(action).abs() > ROUNDING).collect();
            if moved.is_empty() {
                return Some(0.0);
            }
            let values = self.action_values(bucket)?;
            let won = moved.iter().map(|&action| change(action) * values[action]).sum::<f64>();
            won.is_finite().then(|| won.max(0.0))
        };
        let worth = (0..self.buckets())
            .filter(|&bucket| range[bucket] > 0.0)
            .map(|bucket| Some(range[bucket] * lost(bucket)?))
            .sum::<Option<f64>>()
            .map(|lost| if all > 0.0 { lost / all } else { 0.0 });
        let mut gaps: Vec<(f64, f64)> = (0..self.buckets())
            .filter(|&b| range[b] > 0.0)
            .filter_map(|b| {
                let values = self.action_values(b)?;
                let (best, second) = two_best(&values)?;
                let moved = (values[best] - values[second])
                    - f64::from(was.values[b * actions + best] - was.values[b * actions + second]);
                (moved.is_finite() && between > 0.0)
                    .then(|| (moved.abs() * (share_of_deals(b) / between).sqrt(), range[b]))
            })
            .collect();
        gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (counted, mut so_far) = (gaps.iter().map(|g| g.1).sum::<f64>(), 0.0);
        let of_one_deal = gaps
            .iter()
            .find(|g| {
                so_far += g.1;
                so_far >= NOISE_OF * counted
            })
            .map(|g| g.0);
        let ev_noise = of_one_deal.map(|x| {
            x / (now_visits * (0..self.buckets()).map(&share_of_deals).fold(1.0, f64::min)).sqrt()
        });
        Moved {
            points: points / doublings,
            worth: worth.map(|worth| worth / doublings),
            ev_noise,
        }
    }
}

/// The places of the largest and the second largest value.
fn two_best(values: &[f64]) -> Option<(usize, usize)> {
    let best = (0..values.len()).max_by(|&a, &b| values[a].total_cmp(&values[b]))?;
    let second = (0..values.len())
        .filter(|&a| a != best)
        .max_by(|&a, &b| values[a].total_cmp(&values[b]))?;
    Some((best, second))
}
