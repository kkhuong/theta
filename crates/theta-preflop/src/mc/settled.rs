//! When a sampled solve before the flop stops by itself: once its hand has settled.
//!
//! The rule (the owner, 2027-01-01) has three parts, and all three must hold:
//!
//! 1. at least [`MIN_DEALS`] hands are dealt;
//! 2. all seats together can gain less than [`SETTLED_GAIN_BB`] by playing otherwise;
//! 3. no common decision's frequencies moved by [`SETTLED_MOVE_POINTS`] or more the last time the number of hands doubled.
//!
//! The solve looks at [`MIN_DEALS`] hands and at every doubling of it. A look measures nothing of its own: the gain is [`McSolver::measure`]'s, how far
//! the decisions moved is [`McSolver::learnt`]'s. The loop that asks is [`McSolver::sample_until`].
//!
//! **Which gain.** What can be won is measured on new deals and lies between two bounds (`mc/accuracy.rs`). The lower one reads too small: up to a
//! third without play after the flop, five times with it (results/preflop_stop_2027-01-01). So a hand passes only when even the upper one, [`Gain::at_most`](super::Gain::at_most), is small enough. With few new deals the upper one is mostly their
//! noise: while the limit lies between the two, the measure deals more of them ([`AllSeats::undecided`]).
//!
//! **Which decisions.** Those the hand comes to at least [`COMMON`](super::COMMON) of the time, and of them how often the whole range takes an action.

use super::{Accuracy, Care, Gain, McSolver};
use theta_runtime::error::Error;

/// A solve that stops by itself deals at least this many hands, and looks whether it has settled here and at every doubling.
pub const MIN_DEALS: u64 = 30_000_000;
/// All seats together can gain less than this, big blinds.
pub const SETTLED_GAIN_BB: f64 = 0.01;
/// No common decision's frequencies moved this far over the last doubling of the hands, points.
pub const SETTLED_MOVE_POINTS: f64 = 2.0;

/// The common decision whose frequencies moved the most.
#[derive(Clone, Debug, PartialEq)]
pub struct Farthest {
    /// Its path.
    pub line: String,
    pub points: f64,
}

/// What all seats together can still gain, big blinds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AllSeats {
    pub at_least: f64,
    /// The standard error of `at_least`.
    pub error: f64,
    pub at_most: f64,
}

impl AllSeats {
    /// `big_blind`: what one is worth in the unit of the gains.
    pub(super) fn of(gains: &[Gain], big_blind: f64) -> AllSeats {
        let sum = |of: fn(&Gain) -> f64| gains.iter().map(of).sum::<f64>();
        AllSeats { at_least: sum(|g| g.at_least) / big_blind, error: sum(|g| g.error * g.error).sqrt() / big_blind, at_most: sum(|g| g.at_most) / big_blind }
    }

    pub fn is_small(&self) -> bool {
        self.at_most < SETTLED_GAIN_BB
    }

    /// The limit lies between the two bounds: more new deals may tell.
    pub(super) fn undecided(&self) -> bool {
        !self.is_small() && self.at_least - 2.0 * self.error < SETTLED_GAIN_BB
    }
}

/// What was found when the solve looked whether its hand has settled.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The hands dealt so far, those before the hand came out of its file too.
    pub deals: u64,
    pub gain: AllSeats,
    /// None: of some common decision nobody knows how far it moved.
    pub farthest: Option<Farthest>,
}

impl Look {
    /// `big_blind`: what one is worth in the unit of the gains.
    pub fn of(accuracy: &Accuracy, big_blind: f64) -> Look {
        Look {
            deals: accuracy.learnt_from,
            gain: AllSeats::of(&accuracy.gains, big_blind),
            farthest: accuracy.farthest().map(|(d, points)| Farthest { line: d.line.clone(), points }),
        }
    }

    pub fn enough_deals(&self) -> bool {
        self.deals >= MIN_DEALS
    }

    pub fn stands_still(&self) -> bool {
        self.farthest.as_ref().is_some_and(|f| f.points < SETTLED_MOVE_POINTS)
    }

    /// All three parts of the rule hold.
    pub fn settled(&self) -> bool {
        self.enough_deals() && self.gain.is_small() && self.stands_still()
    }

    /// The look at which the hand should have settled, hands: an estimate. A gain falls about as the hands grow, a movement about as their square root.
    pub fn expected_deals(&self) -> u64 {
        let too_far = self.farthest.as_ref().map_or(1.0, |f| f.points / SETTLED_MOVE_POINTS);
        let times = (too_far * too_far).max(self.gain.at_least / SETTLED_GAIN_BB).max(1.0);
        let needed = (self.deals as f64 * times) as u64;
        next_look(needed.saturating_sub(1).max(self.deals))
    }
}

/// The first look after `dealt` hands.
pub fn next_look(dealt: u64) -> u64 {
    (0..u64::BITS - MIN_DEALS.ilog2()).map(|doublings| MIN_DEALS << doublings).find(|&at| at > dealt).unwrap_or(u64::MAX)
}

impl McSolver {
    /// Whether the hand has settled. What was measured of it is used when it still holds, else it is measured now.
    /// None: nothing is learnt yet, or a number of the measure is none. An error when it was stopped.
    pub fn look(&mut self, threads: usize) -> Result<Option<Look>, Error> {
        if self.accuracy.is_none() {
            self.measure(threads, Care::UntilDecided)?;
        }
        let big_blind = self.big_blind_value()?;
        Ok(self.accuracy.as_ref().map(|a| Look::of(a, big_blind)))
    }

    /// What a big blind is worth in the unit of the hand's EVs.
    pub fn big_blind_value(&self) -> Result<f64, Error> {
        Ok(value_of_chips(&self.setup, &self.start_equity()?, self.setup.big_blind))
    }
}

/// What `amount` (as the setup counts chips) is worth in the unit of `start`, the players' equities before the hand: each of the table's chips is worth the
/// same. Under prizes that is the payouts' average.
pub fn value_of_chips(setup: &crate::betting::HandSetup, start: &[f64], amount: i64) -> f64 {
    amount as f64 * start.iter().sum::<f64>() / setup.stacks.iter().sum::<i64>() as f64
}

#[cfg(test)]
mod tests {
    use super::super::{Learnt, Moved, Rng, Sampling, COMMON};
    use super::*;
    use crate::betting::HandSetup;
    use crate::nash::EquityModel;
    use crate::tree::TreeRules;

    fn measured(deals: u64, at_most: &[f64], decisions: &[(f64, Option<f64>)]) -> Accuracy {
        let decision = |&(reached, points): &(f64, Option<f64>)| Learnt { line: format!("[{reached}]"), reached, visited_enough: true, moved: points.map(|points| Moved { points, ev_noise: None }) };
        Accuracy {
            learnt_from: deals,
            deals_each: 20_000,
            plays_on: false,
            gains: at_most.iter().map(|&at_most| Gain { at_least: at_most, error: 0.0, at_most }).collect(),
            decisions: decisions.iter().map(decision).collect(),
        }
    }

    /// Each part of the rule alone keeps a hand from being settled, at its limit too.
    #[test]
    fn all_three_parts_must_hold() {
        let still = [(1.0, Some(1.9)), (COMMON / 2.0, Some(40.0))];
        let settled = |deals, gains: &[f64], decisions: &[_]| Look::of(&measured(deals, gains, decisions), 100.0).settled();
        assert!(settled(MIN_DEALS, &[0.4, 0.5], &still), "a rare decision has no say");
        assert!(!settled(MIN_DEALS - 1, &[0.4, 0.5], &still));
        assert!(!settled(MIN_DEALS, &[0.5, 0.5], &still), "0.005bb each are 0.01bb in all");
        assert!(!settled(MIN_DEALS, &[0.4, 0.5], &[(1.0, Some(0.1)), (COMMON, Some(2.0))]));
        assert!(!settled(MIN_DEALS, &[0.4, 0.5], &[(1.0, Some(0.1)), (0.5, None)]), "nobody knows how far it moved");
    }

    #[test]
    fn it_looks_at_every_doubling() {
        let looks: Vec<u64> = std::iter::successors(Some(next_look(0)), |&at| Some(next_look(at))).take(4).map(|x| x / 1_000_000).collect();
        assert_eq!(looks, [30, 60, 120, 240]);
        assert_eq!(next_look(45_000_000), 2 * MIN_DEALS);
        let expected = |points, gain| Look::of(&measured(MIN_DEALS, &[gain], &[(1.0, Some(points))]), 1.0).expected_deals() / MIN_DEALS;
        assert_eq!([expected(2.0, 0.0), expected(3.9, 0.0), expected(4.1, 0.0), expected(0.0, 0.07)], [2, 4, 8, 8]);
    }

    /// A big blind in chips is its chips (the setup counts hundredths, the EVs do not); under prizes those chips at the payouts' average.
    #[test]
    fn what_a_big_blind_is_worth() {
        let setup = || HandSetup::new(vec![100_000, 300_000], 10_000, 5_000, 0);
        let new = |model| McSolver::new(setup(), model, 2, &TreeRules::PushFold, Sampling::Pruned, Rng::for_worker(1, 0)).unwrap().big_blind_value().unwrap();
        assert!((new(EquityModel::ChipEv { rake: None }) - 100.0).abs() < 1e-9);
        assert!((new(EquityModel::Icm { payouts: vec![70.0, 30.0], bounty: None }) - 2.5).abs() < 1e-9);
    }

    /// More new deals are worth their time only while the limit lies between the bounds.
    #[test]
    fn when_more_new_deals_may_tell() {
        let undecided = |at_least, error, at_most| AllSeats { at_least, error, at_most }.undecided();
        assert!(undecided(0.004, 0.001, 0.02) && undecided(0.011, 0.001, 0.02));
        assert!(!undecided(0.004, 0.001, 0.009), "it is small");
        assert!(!undecided(0.013, 0.001, 0.02), "it is not");
    }
}
