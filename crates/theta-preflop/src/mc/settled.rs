//! When a sampled solve before the flop stops by itself: once its hand has settled.
//!
//! The rule is the owner's (2027-01-01). Its numbers are the five constants below, and nowhere else: to change the rule, change them. All three must hold:
//!
//! 1. at least [`MIN_DEALS`] hands are dealt;
//! 2. all seats together can gain less than [`gain_limit_bb`] by playing otherwise;
//! 3. no common decision's frequencies moved by [`SETTLED_MOVE_POINTS`] or more the last time the number of hands doubled, unless the move is worth less than
//!    [`SETTLED_MOVE_WORTH_BB`] there ([`Farthest::stands_still`]).
//!
//! The solve looks at [`MIN_DEALS`] hands and at every doubling of it, and only there a hand can settle: between two looks nobody knows how far its play moves
//! over a whole doubling ([`Look::just_doubled`]). A look measures nothing of its own: the gain is [`McSolver::measure`]'s, how far
//! the decisions moved is [`McSolver::learnt`]'s. The loop that asks is [`McSolver::sample_until`].
//!
//! **Which gain.** What can be won is measured on new deals and lies between two bounds (`mc/accuracy.rs`). The lower one reads too small: up to a third
//! without play after the flop, five times with it (results/preflop_stop_2027-01-01). So a hand passes only when even the upper one,
//! [`Gain::at_most`], with a margin for its error ([`ERRORS_TO_STOP`]), is small enough. It is what can be won *before the flop*: the play after it stays. With few new deals the upper one is mostly their noise: once the play stands still and while the limit lies
//! between the two, the measure deals more of them ([`AllSeats::undecided`]).
//!
//! **Which decisions.** Those the hand comes to at least [`COMMON`](super::COMMON) of the time, and of them how often the whole range takes an action. The rarer
//! ones have no say: one the hand comes to less often than that may still move when the hand has settled, though nothing marks it as rare. How far it did stands
//! at the decision itself ([`Learnt::moved`]).

use super::{Accuracy, Care, Gain, Learnt, McSolver};
use theta_runtime::error::Error;

/// A solve that stops by itself deals at least this many hands, and looks whether it has settled here and at every doubling.
pub const MIN_DEALS: u64 = 35_000_000;
/// All seats together can gain less than this, big blinds: a hand that is checked down after its first street.
pub const SETTLED_GAIN_BB: f64 = 0.01;
/// The same for a hand that is played on after the flop. Its gain only halves for four times the hands: 0.01 would take days.
pub const SETTLED_GAIN_PLAYED_ON_BB: f64 = 0.1;
/// No common decision's frequencies moved this far over the last doubling of the hands, points.
pub const SETTLED_MOVE_POINTS: f64 = 1.5;
/// A decision that moved further still passes when the move is worth less than this there, big blinds: what its earlier play loses against the newer, by the
/// newer EVs, a hand on average. Only hands that lose count: with gains set off against losses, a game passed whose chart was still improving.
pub const SETTLED_MOVE_WORTH_BB: f64 = 0.01;

/// Standard errors a bound of the gain that is looked at once is taken with, to be sure of it.
pub const ERRORS_TO_BE_SURE: f64 = 2.0;
/// The same for a solve that looks at every doubling and stops at the first good look: one measure can lie below the truth.
/// With three that would be one in 700 if the error were known. It comes from [`FOLDS`](super::accuracy::FOLDS) parts of the new deals, so for one seat it is nearer to one in 100.
pub const ERRORS_TO_STOP: f64 = 3.0;

/// What all seats together may still gain in a hand that has settled, big blinds.
pub fn gain_limit_bb(plays_on: bool) -> f64 {
    if plays_on {
        SETTLED_GAIN_PLAYED_ON_BB
    } else {
        SETTLED_GAIN_BB
    }
}

/// So many times the new deals at each further try, at least and at most.
const LEAST_MORE: u64 = 4;
const MOST_MORE: u64 = 64;

/// The common decision that is farthest from standing still: of those that do not, else of all, the one whose frequencies moved the most.
#[derive(Clone, Debug, PartialEq)]
pub struct Farthest {
    /// Its path.
    pub line: String,
    pub points: f64,
    /// What the move is worth there ([`SETTLED_MOVE_WORTH_BB`]). None: nobody knows.
    pub worth_bb: Option<f64>,
}

impl Farthest {
    fn moved_little(&self) -> bool {
        self.points < SETTLED_MOVE_POINTS
    }

    /// It moved too far, but for next to nothing.
    pub fn only_its_worth_is_small(&self) -> bool {
        !self.moved_little()
            && self
                .worth_bb
                .is_some_and(|worth| worth < SETTLED_MOVE_WORTH_BB)
    }

    pub fn stands_still(&self) -> bool {
        self.moved_little() || self.only_its_worth_is_small()
    }

    /// One decision. None: nobody knows how far it moved.
    pub fn at(decision: &Learnt, big_blind: f64) -> Option<Farthest> {
        let moved = decision.moved?;
        Some(Farthest {
            line: decision.line.clone(),
            points: moved.points,
            worth_bb: moved.worth.map(|worth| worth / big_blind),
        })
    }

    /// None: of some common decision nobody knows how far it moved.
    fn of(accuracy: &Accuracy, big_blind: f64) -> Option<Farthest> {
        let common: Vec<Farthest> = accuracy
            .common()
            .map(|decision| Farthest::at(decision, big_blind))
            .collect::<Option<_>>()?;
        common.into_iter().max_by(|one, other| {
            let still = (!one.stands_still()).cmp(&!other.stands_still());
            still.then(one.points.total_cmp(&other.points))
        })
    }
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
    /// What is surely less than the truth, and what is surely more: each bound is a number of its own deals and has their noise, `errors` standard errors of it
    /// at most ([`ERRORS_TO_BE_SURE`], [`ERRORS_TO_STOP`]).
    pub fn surely_between(&self, errors: f64) -> (f64, f64) {
        (
            self.at_least - errors * self.error,
            self.at_most + errors * self.error,
        )
    }

    /// The upper bound a solve stops by.
    pub fn surely_at_most(&self) -> f64 {
        self.surely_between(ERRORS_TO_STOP).1
    }

    /// `big_blind`: what one is worth in the unit of the gains.
    pub fn of(gains: &[Gain], big_blind: f64) -> AllSeats {
        let sum = |of: fn(&Gain) -> f64| gains.iter().map(of).sum::<f64>();
        AllSeats {
            at_least: sum(|gain| gain.at_least) / big_blind,
            error: sum(|gain| gain.error * gain.error).sqrt() / big_blind,
            at_most: sum(|gain| gain.at_most) / big_blind,
        }
    }

    /// The limit (big blinds) lies between the two bounds: more new deals may tell.
    pub(super) fn undecided(&self, limit_bb: f64) -> bool {
        let (at_least, at_most) = self.surely_between(ERRORS_TO_STOP);
        at_most >= limit_bb && at_least < limit_bb
    }

    /// How many times the new deals should bring the upper bound under the limit, if it ever comes there: the distance of the two bounds is mostly the
    /// noise of the deals, and falls about as they grow.
    pub(super) fn times_the_deals(&self, limit_bb: f64) -> u64 {
        let (distance, room) = (
            self.surely_at_most() - self.at_least,
            limit_bb - self.at_least,
        );
        if room <= 0.0 {
            LEAST_MORE
        } else {
            ((distance / room) as u64).clamp(LEAST_MORE, MOST_MORE)
        }
    }
}

/// What was found when the solve looked whether its hand has settled.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The hands dealt so far, those before the hand came out of its file too.
    pub deals: u64,
    /// The hands at which they had last doubled: [`Self::farthest`] is of then.
    pub doubled_at: Option<u64>,
    pub gain: AllSeats,
    /// Whether the hand is played on after the flop. The gain is only what can be won before it: the play after it stays as it is.
    pub plays_on: bool,
    /// None: of some common decision nobody knows how far it moved.
    pub farthest: Option<Farthest>,
}

impl Look {
    /// `big_blind`: what one is worth in the unit of the gains.
    pub fn of(accuracy: &Accuracy, big_blind: f64) -> Look {
        Look {
            deals: accuracy.learnt_from,
            doubled_at: accuracy.doubled_at,
            gain: AllSeats::of(&accuracy.gains, big_blind),
            plays_on: accuracy.plays_on,
            farthest: Farthest::of(accuracy, big_blind),
        }
    }

    pub fn enough_deals(&self) -> bool {
        self.deals >= MIN_DEALS
    }

    pub fn gain_is_small(&self) -> bool {
        self.gain.surely_at_most() < gain_limit_bb(self.plays_on)
    }

    pub fn stands_still(&self) -> bool {
        self.farthest.as_ref().is_some_and(Farthest::stands_still)
    }

    /// How far the play moved is known up to now.
    pub fn just_doubled(&self) -> bool {
        self.doubled_at == Some(self.deals)
    }

    /// All three parts of the rule hold, where the hands have just doubled.
    pub fn settled(&self) -> bool {
        self.just_doubled() && self.enough_deals() && self.gain_is_small() && self.stands_still()
    }

    /// The look at which the hand should have settled, hands: an estimate. A gain falls about as the hands grow, a movement and its worth about as their
    /// square root.
    pub fn expected_deals(&self) -> u64 {
        let too_far = self.farthest.as_ref().map_or(1.0, |farthest| {
            let worth = farthest
                .worth_bb
                .map_or(f64::INFINITY, |worth| worth / SETTLED_MOVE_WORTH_BB);
            (farthest.points / SETTLED_MOVE_POINTS).min(worth)
        });
        let times = (too_far * too_far)
            .max(self.gain.at_least / gain_limit_bb(self.plays_on))
            .max(1.0);
        let needed = (self.deals as f64 * times) as u64;
        // (The hands double from here: the looks to come.)
        std::iter::successors(self.deals.checked_mul(2), |&at| at.checked_mul(2)).find(|&at| at >= needed).unwrap_or(u64::MAX)
    }
}

impl McSolver {
    /// Whether the hand has settled. What was measured of it is used when it still holds, else it is measured now.
    /// None: nothing is learnt yet, or a number of the measure is none. An error when it was stopped.
    pub fn look(&mut self, threads: usize) -> Result<Option<Look>, Error> {
        if self.accuracy.is_none() {
            self.measure(threads, Care::UntilDecided)?;
        }
        let big_blind = self.big_blind_value()?;
        Ok(self.accuracy.as_ref().map(|accuracy| Look::of(accuracy, big_blind)))
    }

    /// What a big blind is worth in the unit of the hand's EVs.
    pub fn big_blind_value(&self) -> Result<f64, Error> {
        Ok(value_of_chips(
            &self.setup,
            &self.start_equity()?,
            self.setup.big_blind,
        ))
    }
}

/// What `amount` (as the setup counts chips) is worth in the unit of `start`, the players' equities before the hand: each of the table's chips is worth the
/// same. Under prizes that is the payouts' average.
pub fn value_of_chips(setup: &crate::betting::HandSetup, start: &[f64], amount: i64) -> f64 {
    amount as f64 * start.iter().sum::<f64>() / setup.stacks.iter().sum::<i64>() as f64
}

#[cfg(test)]
mod tests {
    use super::super::{Moved, Rng, Sampling, COMMON};
    use super::*;
    use crate::betting::HandSetup;
    use crate::nash::EquityModel;
    use crate::tree::TreeRules;

    fn measured(deals: u64, at_most: &[f64], decisions: &[(f64, Option<f64>)]) -> Accuracy {
        let decision = |&(reached, points): &(f64, Option<f64>)| Learnt {
            line: format!("[{reached}]"),
            reached,
            visited_enough: true,
            moved: points.map(|points| Moved {
                points,
                worth: None,
                ev_noise: None,
            }),
        };
        Accuracy {
            learnt_from: deals,
            deals_each: 20_000,
            doubled_at: Some(deals),
            plays_on: false,
            holds_a_frequency: false,
            gains: at_most
                .iter()
                .map(|&at_most| Gain {
                    at_least: at_most,
                    error: 0.0,
                    at_most,
                })
                .collect(),
            decisions: decisions.iter().map(decision).collect(),
        }
    }

    /// Each part of the rule alone keeps a hand from being settled, at its limit too.
    #[test]
    fn all_three_parts_must_hold() {
        let still = [
            (1.0, Some(0.9 * SETTLED_MOVE_POINTS)),
            (COMMON / 2.0, Some(40.0)),
        ];
        // (In units of which a big blind is worth 100: two seats under the limit together, and at it.)
        let (under, at_the_limit) = (
            [40.0 * SETTLED_GAIN_BB, 50.0 * SETTLED_GAIN_BB],
            [50.0 * SETTLED_GAIN_BB; 2],
        );
        let settled = |deals, gains: &[f64], decisions: &[_]| {
            Look::of(&measured(deals, gains, decisions), 100.0).settled()
        };
        assert!(
            settled(MIN_DEALS, &under, &still),
            "a rare decision has no say"
        );
        assert!(!settled(MIN_DEALS - 1, &under, &still));
        for doubled_at in [None, Some(MIN_DEALS)] {
            let between = Accuracy { doubled_at, ..measured(2 * MIN_DEALS - 1, &under, &still) };
            assert!(!Look::of(&between, 100.0).settled(), "how far it moves over a doubling is not known here");
        }
        assert!(
            !settled(MIN_DEALS, &at_the_limit, &still),
            "the seats' gains count together"
        );
        let played_on = Accuracy {
            plays_on: true,
            ..measured(MIN_DEALS, &at_the_limit, &still)
        };
        assert!(
            Look::of(&played_on, 100.0).settled(),
            "a hand with play after the flop has a limit of its own"
        );
        assert!(!settled(
            MIN_DEALS,
            &under,
            &[(1.0, Some(0.1)), (COMMON, Some(SETTLED_MOVE_POINTS))]
        ));
        assert!(
            !settled(MIN_DEALS, &under, &[(1.0, Some(0.1)), (0.5, None)]),
            "nobody knows how far it moved"
        );
    }

    /// A decision that moved far passes by what the move is worth there, and the one named is the one that does not pass.
    #[test]
    fn a_move_worth_next_to_nothing_does_not_count() {
        // (In units of which a big blind is worth 100.)
        let look = |decisions: &[(f64, Option<f64>)]| {
            let mut accuracy = measured(MIN_DEALS, &[0.0], &[]);
            accuracy.decisions = decisions
                .iter()
                .map(|&(points, worth_bb)| Learnt {
                    line: format!("[{points}]"),
                    reached: 1.0,
                    visited_enough: true,
                    moved: Some(Moved {
                        points,
                        worth: worth_bb.map(|worth| 100.0 * worth),
                        ev_noise: None,
                    }),
                })
                .collect();
            Look::of(&accuracy, 100.0)
        };
        let (far, little, much) = (
            4.0 * SETTLED_MOVE_POINTS,
            Some(0.9 * SETTLED_MOVE_WORTH_BB),
            Some(1.1 * SETTLED_MOVE_WORTH_BB),
        );
        let passes = look(&[(far, little), (0.1, much)]);
        assert!(passes.settled());
        assert!(passes.farthest.unwrap().only_its_worth_is_small());
        assert!(!look(&[(far, much)]).settled(), "it costs something");
        assert!(
            !look(&[(far, None)]).settled(),
            "nobody knows what it costs"
        );
        let blocked = look(&[(far, little), (1.1 * SETTLED_MOVE_POINTS, much)]);
        assert!(!blocked.settled());
        assert_eq!(
            blocked.farthest.unwrap().line,
            format!("[{}]", 1.1 * SETTLED_MOVE_POINTS)
        );
    }

    #[test]
    fn it_expects_to_settle_at_a_doubling() {
        let expected = |points, gain| {
            Look::of(&measured(MIN_DEALS, &[gain], &[(1.0, Some(points))]), 1.0).expected_deals()
                / MIN_DEALS
        };
        let (moved, gain) = (SETTLED_MOVE_POINTS, SETTLED_GAIN_BB);
        assert_eq!(
            [
                expected(moved, 0.0),
                expected(1.9 * moved, 0.0),
                expected(2.1 * moved, 0.0),
                expected(0.0, 7.0 * gain)
            ],
            [2, 4, 8, 8]
        );
    }

    /// A big blind in chips is its chips (the setup counts hundredths, the EVs do not); under prizes those chips at the payouts' average.
    #[test]
    fn what_a_big_blind_is_worth() {
        let setup = || HandSetup::new(vec![100_000, 300_000], 10_000, 5_000, 0);
        let new = |model| {
            McSolver::new(
                setup(),
                model,
                2,
                &TreeRules::PushFold,
                Sampling::Pruned,
                Rng::for_worker(1, 0),
            )
            .unwrap()
            .big_blind_value()
            .unwrap()
        };
        assert!((new(EquityModel::ChipEv { rake: None }) - 100.0).abs() < 1e-9);
        assert!(
            (new(EquityModel::Icm {
                payouts: vec![70.0, 30.0],
                bounty: None
            }) - 2.5)
                .abs()
                < 1e-9
        );
    }

    /// More new deals are worth their time only while the limit lies between the bounds.
    #[test]
    fn when_more_new_deals_may_tell() {
        let undecided = |at_least, error, at_most| {
            AllSeats {
                at_least,
                error,
                at_most,
            }
            .undecided(1.0)
        };
        assert!(undecided(0.4, 0.01, 2.0) && undecided(1.1, 0.1, 2.0));
        assert!(!undecided(0.4, 0.01, 0.9), "it is small");
        assert!(undecided(0.4, 0.1, 0.9), "it may be small by luck");
        assert!(!undecided(1.4, 0.1, 2.0), "it is not small");
    }
}
