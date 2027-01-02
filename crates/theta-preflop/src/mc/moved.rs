//! How far a sampled hand's strategies moved when its deals last doubled: what its frequencies and EVs are worth as they stand.
//!
//! A gain ([`super::accuracy`]) is of the whole hand: one decision, and far more one hand, can still be off. Measured against solves of many more deals
//! (results/answer_quality_2027-01-01): the gap between the EVs of a hand's two best actions is off by a constant of the decision over the square root of the
//! deals in which somebody held that hand there. The constant shows in how far the gaps moved ([`Moved::ev_noise`]).
//!
//! (`theta_postflop::settle` is the other question: whether a counted solve's first decisions still move, which tells it to go on.)
//!
//! The solver remembers its strategies ([`Remembered`]) at [`MIN_DEALS`], its doublings and its halvings, and where a hand began that came out of its file, and
//! at doublings of that. How far a decision moved is always what it moved while the hands doubled, from one of those times to another: never a part of a
//! doubling, nor two of them divided by two, which read too small (a decision that swings is back where it was). Between two such times the last doubling is
//! what is known, and [`super::Accuracy::doubled_at`] says when that was.
//! Nothing of the deals or of what they teach changes by it.

use super::settled::MIN_DEALS;
use super::*;
use crate::hands::class_weight;
use crate::reach::{share_of_all_hands, LEAST_REACH};
use serde::{Deserialize, Serialize};

/// The strategies are remembered at [`MIN_DEALS`], at twice and at half of it, and so on, down to this many halvings.
const HALVINGS: u32 = 12;
/// The times kept: one of each doubling under way (a hand out of its file has two), and the end of the last.
const KEPT: usize = 3;
/// A GPU deals in batches, a 32nd of the hands so far at most, and is asked only after one: two times count as a doubling when they are this near to it.
const NEARLY_TWICE: std::ops::RangeInclusive<f64> = 1.9..=2.1;
/// A decision the hand comes to at least this often is a common one.
pub const COMMON: f64 = 0.01;
/// A frequency that changed by less did not move: what was remembered is rounded ([`Was`]).
const ROUNDING: f64 = 1e-6;
/// The noise of a decision holds for this share of its hands. (Beyond it the better action was the worse one in truth for 0.3 % of the hands of a good
/// solve, without it for 4.5 %.)
const NOISE_OF: f64 = 0.95;
/// A decision that so many times fewer deals came by than [`LEAST_REACH`] asks for is surely reached less often than that.
const SURELY_BELOW: f64 = 10.0;
const NO_PANIC: &str = "no panic while it is held";

/// One decision of the hand's first street as it was.
struct Was {
    /// The deals that had come by.
    visits: f64,
    /// `bucket * actions + action`: how often, and worth how much more than the first action.
    plays: Vec<f32>,
    values: Vec<f32>,
}

impl Was {
    fn of(decision: &Decision) -> Was {
        let flat = |of: &dyn Fn(usize) -> Vec<f64>| (0..decision.buckets()).flat_map(of).map(|number| number as f32).collect();
        let unknown = vec![f64::NAN; decision.children.len()];
        Was {
            visits: decision.visits() as f64,
            plays: flat(&|bucket| decision.average(bucket)),
            values: flat(&|bucket| decision.action_values(bucket).unwrap_or_else(|| unknown.clone())),
        }
    }
}

/// The strategies of the first street after so many deals, by node.
struct Then {
    dealt: u64,
    decisions: Vec<Option<Was>>,
}

/// The strategies at the last of the times they are to be remembered.
#[derive(Default)]
pub(super) struct Remembered {
    /// Where the hand began, if it came out of a file or its strategies were changed: its doublings count too.
    began: Option<u64>,
    kept: Vec<Then>,
}

fn is_a_doubling(from: u64, to: u64) -> bool {
    NEARLY_TWICE.contains(&(to as f64 / from as f64))
}

impl Remembered {
    /// All the times there are, from the first.
    fn times(&self) -> Vec<u64> {
        let from_the_rule = (0..u64::BITS - MIN_DEALS.ilog2()).map(|doublings| (MIN_DEALS << doublings) >> HALVINGS);
        let from_the_start = self.began.into_iter().flat_map(|began| (1..began.leading_zeros()).map(move |doublings| began << doublings));
        let mut times: Vec<u64> = from_the_rule.chain(from_the_start).collect();
        times.sort_unstable();
        times
    }

    /// The times in the deals after `from`, up to `to`.
    pub(super) fn times_in(&self, from: u64, to: u64) -> Vec<u64> {
        self.times().into_iter().filter(|&at| at > from && at <= to).collect()
    }

    /// The first time after `dealt` deals, and not before `least` of them, at which the hands will have doubled since another one.
    pub(super) fn next_doubling(&self, dealt: u64, least: u64) -> u64 {
        let ahead = self.times_in(dealt, u64::MAX);
        let is_known = |half: u64| self.kept.iter().any(|then| is_a_doubling(then.dealt, 2 * half)) || ahead.contains(&half);
        ahead.iter().copied().find(|&at| at >= least && is_known(at / 2)).unwrap_or(u64::MAX)
    }

    fn keep(&mut self, then: Then) {
        self.kept.retain(|other| other.dealt < then.dealt);
        self.kept.push(then);
        if self.kept.len() > KEPT {
            self.kept.remove(0);
        }
    }

    pub(super) fn clear(&mut self) {
        *self = Remembered::default();
    }

    /// The last doubling of the hands: as it was before, and after it.
    fn last_doubling(&self) -> Option<(&Then, &Then)> {
        let pairs = self.kept.iter().enumerate().rev().flat_map(|(at, after)| self.kept[..at].iter().map(move |before| (before, after)));
        pairs.into_iter().find(|(before, after)| is_a_doubling(before.dealt, after.dealt))
    }
}

/// How far one decision moved while the hands last doubled.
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
    /// None: the hands have not doubled yet since they were enough to tell, or since the hand came out of its file or was changed otherwise.
    pub moved: Option<Moved>,
}

impl super::Accuracy {
    /// The decisions the hand comes to often ([`COMMON`]).
    pub fn common(&self) -> impl Iterator<Item = &Learnt> {
        self.decisions.iter().filter(|decision| decision.reached >= COMMON)
    }
}

impl McSolver {
    /// The deals the strategies were learnt from, those before the hand came out of its file too: the first decision counts every one.
    pub(super) fn learnt_from(&self) -> u64 {
        self.nodes[0]
            .decision()
            .map_or(0, |first| first.own.store.visits.load(Ordering::Relaxed))
    }

    /// Before a run: a hand that has learnt and remembers nothing of what it is now (out of its file, after a lock, with another branch) begins here.
    pub(super) fn remember_the_start(&mut self) {
        let learnt = self.learnt_from();
        let (remembered, first) = (self.remembered.get_mut().expect(NO_PANIC), MIN_DEALS >> HALVINGS);
        if remembered.kept.iter().any(|then| then.decisions.len() != self.nodes.len()) {
            remembered.clear();
        }
        if learnt >= first && remembered.kept.is_empty() {
            remembered.began = Some(learnt);
            self.remember(learnt);
        }
    }

    /// Remembers the strategies as they are after `dealt` deals, but for decisions hardly any deal came by: [`Self::learnt`] asks for none of them. (Other threads
    /// may go on meanwhile.)
    pub(super) fn remember(&self, dealt: u64) {
        let street = self.nodes[0].decision().map_or(0, |first| first.street);
        let least = (dealt as f64 * LEAST_REACH / SURELY_BELOW) as u64;
        let was = |node: &Node| node.decision().filter(|decision| decision.street == street && decision.visits() >= least).map(Was::of);
        let decisions = self.nodes.iter().map(was).collect();
        self.remembered.lock().expect(NO_PANIC).keep(Then { dealt, decisions });
    }

    /// The times in the deals after `from`, up to `to`, at which the strategies are to be remembered.
    pub(super) fn times_to_remember(&self, from: u64, to: u64) -> Vec<u64> {
        self.remembered.lock().expect(NO_PANIC).times_in(from, to)
    }

    /// The next look whether the hand has settled: where the hands will have doubled, not before [`MIN_DEALS`].
    pub fn next_look(&self, dealt: u64) -> u64 {
        self.remembered.lock().expect(NO_PANIC).next_doubling(dealt, MIN_DEALS)
    }

    /// The deals at which the hands had last doubled: what [`Self::learnt`] says of how far decisions moved is of then.
    pub(super) fn doubled_at(&self) -> Option<u64> {
        self.remembered.lock().expect(NO_PANIC).last_doubling().map(|(_, after)| after.dealt)
    }

    /// The decisions of the hand's first street that the hands reach often enough ([`LEAST_REACH`]), and how far they moved while the hands last doubled.
    pub fn learnt(&self) -> Vec<Learnt> {
        let deals = self.learnt_from();
        let remembered = self.remembered.lock().expect(NO_PANIC);
        // (Another number of decisions: a branch was added since.)
        let doubling = remembered.last_doubling().filter(|(before, _)| before.decisions.len() == self.nodes.len());
        let street = self.nodes[0].decision().map_or(0, |first| first.street);
        let by_class = self.subtree().is_none() && self.buckets_are_classes(0);
        let first_street = self.nodes.iter().enumerate().filter_map(|(i, node)| {
            Some((
                i,
                node.decision()
                    .filter(|decision| decision.street == street)?,
            ))
        });
        // (What comes after a rare decision is as rare: most of a large tree is not looked at.)
        let mut rare = vec![false; self.nodes.len()];
        first_street
            .filter_map(|(index, decision)| {
                if by_class && self.nodes[index].parent().is_some_and(|(above, _)| rare[above]) {
                    rare[index] = true;
                    return None;
                }
                let (reached, range) = self.comes_here(index, decision, by_class, deals);
                rare[index] = reached < LEAST_REACH;
                let moved = doubling.filter(|_| !rare[index]).and_then(|(before, after)| {
                    let doubling = (before.decisions[index].as_ref()?, after.decisions[index].as_ref()?);
                    Some(decision.moved(doubling, &range, |bucket| self.share_of_deals(index, bucket)))
                });
                (!rare[index]).then(|| Learnt {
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
        by_class: bool,
        deals: u64,
    ) -> (f64, Vec<f64>) {
        let all_by_class = |way: &Vec<(usize, usize)>| {
            way.iter().all(|&(at, _)| {
                self.nodes[at]
                    .decision()
                    .is_some_and(|decision| decision.buckets() == NUM_CLASSES)
            })
        };
        let way = by_class.then(|| self.nodes.line_to(index)).filter(all_by_class);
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
    /// How far the play of `range` moved over a doubling of the hands, from before it to after it. `share_of_deals`: [`McSolver::share_of_deals`] here.
    fn moved(&self, (before, after): (&Was, &Was), range: &[f64], share_of_deals: impl Fn(usize) -> f64) -> Moved {
        let (actions, all) = (self.children.len(), range.iter().sum::<f64>());
        // A mean of n deals is 1 / n as uncertain (squared), and what it moved since n0 of them is 1 / n0 - 1 / n: as if it had been so few deals.
        let between = 1.0 / before.visits.max(1.0) - 1.0 / after.visits.max(1.0);
        let change = |bucket: usize, action: usize| {
            let at = bucket * actions + action;
            f64::from(after.plays[at]) - f64::from(before.plays[at])
        };
        let of_the_range = |action: usize| (0..self.buckets()).map(|bucket| range[bucket] * change(bucket, action)).sum::<f64>().abs();
        let points = if all > 0.0 {
            100.0 * (0..actions).map(of_the_range).fold(0.0, f64::max) / all
        } else {
            0.0
        };
        let values = |was: &Was, bucket: usize| was.values[bucket * actions..(bucket + 1) * actions].iter().map(|&value| f64::from(value)).collect::<Vec<f64>>();
        let lost = |bucket: usize| -> Option<f64> {
            let moved = (0..actions).filter(|&action| change(bucket, action).abs() > ROUNDING);
            let worth = values(after, bucket);
            let won = moved.map(|action| change(bucket, action) * worth[action]).sum::<f64>();
            won.is_finite().then(|| won.max(0.0))
        };
        let worth = (0..self.buckets())
            .filter(|&bucket| range[bucket] > 0.0)
            .map(|bucket| Some(range[bucket] * lost(bucket)?))
            .sum::<Option<f64>>()
            .map(|lost| if all > 0.0 { lost / all } else { 0.0 });
        let mut gaps: Vec<(f64, f64)> = (0..self.buckets())
            .filter(|&bucket| range[bucket] > 0.0)
            .filter_map(|bucket| {
                let (old, new) = (values(before, bucket), values(after, bucket));
                let (best, second) = two_best(&new)?;
                let moved = (new[best] - new[second]) - (old[best] - old[second]);
                (moved.is_finite() && between > 0.0)
                    .then(|| (moved.abs() * (share_of_deals(bucket) / between).sqrt(), range[bucket]))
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
            noise / (self.visits() as f64 * (0..self.buckets()).map(&share_of_deals).fold(1.0, f64::min)).sqrt()
        });
        Moved {
            points,
            worth,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// What is remembered by a hand that began with `began` deals and was dealt up to `dealt`.
    fn after(began: Option<u64>, dealt: u64) -> Remembered {
        let mut remembered = Remembered { began, kept: vec![] };
        let times = began.into_iter().chain(remembered.times_in(began.unwrap_or(0), dealt));
        times.for_each(|dealt| remembered.keep(Then { dealt, decisions: vec![] }));
        remembered
    }

    fn doubled(remembered: &Remembered) -> Option<(u64, u64)> {
        remembered.last_doubling().map(|(before, after)| (before.dealt, after.dealt))
    }

    /// However many hands there are, a movement is taken from a count to the double of it, and never further back or nearer than that.
    #[test]
    fn a_movement_is_over_a_true_doubling() {
        const M: u64 = 1_000_000;
        for (began, dealt, doubling) in [
            (None, 35 * M, (17_500_000, 35 * M)),
            (None, 69 * M, (17_500_000, 35 * M)),
            (None, 70 * M, (35 * M, 70 * M)),
            (None, 139 * M, (35 * M, 70 * M)),
            // Out of its file: its own doublings too.
            (Some(69 * M), 138 * M, (69 * M, 138 * M)),
            (Some(69 * M), 140 * M, (70 * M, 140 * M)),
            (Some(10 * M), 30 * M, (10 * M, 20 * M)),
        ] {
            assert_eq!(doubled(&after(began, dealt)), Some(doubling), "{began:?} {dealt}");
        }
        assert_eq!(doubled(&after(Some(69 * M), 137 * M)), None);
    }

    /// It looks at every doubling of the rule's number, and a hand out of its file where its own hands have doubled.
    #[test]
    fn the_next_look_is_at_a_doubling() {
        let looks = std::iter::successors(Some(0), |&at| Some(after(None, at).next_doubling(at, MIN_DEALS)));
        assert_eq!(looks.skip(1).take(4).map(|at| at / MIN_DEALS).collect::<Vec<_>>(), [1, 2, 4, 8]);
        let began = MIN_DEALS * 3 / 2;
        assert_eq!(after(Some(began), began).next_doubling(began, MIN_DEALS), 2 * began);
        assert_eq!(after(Some(1_000), 1_000).next_doubling(1_000, MIN_DEALS), MIN_DEALS);
    }
}
