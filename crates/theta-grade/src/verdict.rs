//! The verdict on a choice: one rule for every feature that judges a play, before and after the flop.
//!
//! 1. What a choice costs is the EV of the best action less its own, as a share of what the pot is worth to the player at the decision.
//! 2. Under 1 % of the pot ([`CLOSE`]) it is as good as the best, and how often the solve plays it orders it: best, good, ok, close. The action
//!    worth most is best, however rarely it is played.
//! 3. From 1 % on it is costly where the solve plays it 5 % or more (a pure strategy too, with a better action elsewhere), else a mistake.
//! 4. Without its own EV, or that of another action which the solve plays 5 % or more, it is not judged: no loss, and no part of a score.
//! 5. Where the mix was typed in (a nodelock, a player who plays as a model) how often an action is played says nothing: the EV alone judges, and
//!    without the EV of any action it is not judged.

use serde::Serialize;

/// A choice that costs less than this share of the pot is as good as the best.
pub const CLOSE: f64 = 0.01;

/// How often the solve plays what is best, good, or part of its mix at all.
const PLAYED_MOSTLY: f64 = 0.5;
const PLAYED_OFTEN: f64 = 0.25;
const PLAYED_AT_ALL: f64 = 0.05;

/// A difference of sampled EVs under this many standard errors is none.
const STANDARD_ERRORS: f64 = 2.0;

/// EVs this near, as a share of the pot, are the same; of a pot worth nothing, in their own unit: what doubles are off by, and no prize.
const SAME: f64 = 1e-9;

/// A choice, and what the solve says at the decision. All EVs in one unit, whatever it is.
pub struct Choice<'a> {
    /// How often the solve takes each action with the hand.
    pub strategy: &'a [f64],
    /// What each action is worth to the hand; None: not known.
    pub evs: &'a [Option<f64>],
    pub chosen: usize,
    /// What the pot is worth in the unit of the EVs; None: nothing, or not known, and then nothing is close.
    pub pot: Option<f64>,
    /// The standard error of what the choice costs, where the EVs are sampled; 0: they are not.
    pub standard_error: f64,
    /// The mix is no answer: the EV alone judges. The decision is nodelocked, its player plays as a model, or the strategy was hardly trained.
    pub fixed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The action worth most, or as good as it ([`CLOSE`]) and played half the time or more.
    Best,
    /// As good as the best, and played 25 % or more.
    Good,
    /// As good as the best, and played 5 % or more.
    Ok,
    /// As good as the best, and played less.
    Close,
    /// It costs more, though the solve plays it 5 % or more.
    Costly,
    Mistake,
    /// An EV is missing that the verdict needs ([`Graded::without_ev`]).
    NotJudged,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Best => "best",
            Verdict::Good => "good",
            Verdict::Ok => "ok",
            Verdict::Close => "close",
            Verdict::Costly => "costly",
            Verdict::Mistake => "mistake",
            Verdict::NotJudged => "not judged",
        }
    }

    /// What a player reads.
    pub fn words(self) -> &'static str {
        match self {
            Verdict::Best => "Best",
            Verdict::Good => "Good: the solver mixes it",
            Verdict::Ok => "OK: the solver plays it sometimes",
            Verdict::Close => "Close: it costs little",
            Verdict::Costly => "Costly, though the solver plays it",
            Verdict::Mistake => "Mistake",
            Verdict::NotJudged => "Not judged",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Graded {
    pub verdict: Verdict,
    /// How often the solve makes the choice.
    pub frequency: f64,
    /// The action worth most; None: not judged.
    pub best: Option<usize>,
    /// What the choice costs against it; None: not judged.
    pub ev_loss: Option<f64>,
    /// None: not judged, or a pot worth nothing.
    pub ev_loss_pct_pot: Option<f64>,
    /// Why the choice is not judged: this action, itself or another that may be the best, has no EV.
    pub without_ev: Option<usize>,
}

/// Judges a choice by the rule above.
pub fn judge(choice: &Choice) -> Graded {
    let ev = |action: usize| {
        choice
            .evs
            .get(action)
            .copied()
            .flatten()
            .filter(|ev| ev.is_finite())
    };
    let best = (0..choice.evs.len())
        .filter_map(|action| Some((action, ev(action)?)))
        .reduce(|most, next| if next.1 > most.1 { next } else { most });
    let pot = choice.pot.filter(|pot| *pot > 0.0 && pot.is_finite());
    let often = |action: usize| {
        choice
            .strategy
            .get(action)
            .copied()
            .filter(|share| share.is_finite())
            .unwrap_or(0.0)
    };
    let frequency = often(choice.chosen);
    let without_ev = std::iter::once(choice.chosen)
        .chain((0..choice.evs.len()).filter(|action| choice.fixed || often(*action) >= PLAYED_AT_ALL))
        .find(|action| ev(*action).is_none());
    if without_ev.is_some() {
        return Graded {
            verdict: Verdict::NotJudged,
            frequency,
            best: None,
            ev_loss: None,
            ev_loss_pct_pot: None,
            without_ev,
        };
    }
    let loss = ev(choice.chosen).zip(best).map(|(own, best)| best.1 - own);
    let costs_less_than = |share: f64| loss.zip(pot).is_some_and(|(loss, pot)| loss < share * pot);
    let top = costs_less_than(SAME) || pot.is_none() && loss.is_some_and(|loss| loss < SAME) || loss == Some(0.0);
    let sampled_alike = loss.is_some_and(|loss| loss < STANDARD_ERRORS * choice.standard_error);
    let as_good = top || costs_less_than(CLOSE) || sampled_alike;
    let played = |often: f64| !choice.fixed && frequency >= often;
    let verdict = if top || as_good && played(PLAYED_MOSTLY) {
        Verdict::Best
    } else if as_good && played(PLAYED_OFTEN) {
        Verdict::Good
    } else if as_good && played(PLAYED_AT_ALL) {
        Verdict::Ok
    } else if as_good {
        Verdict::Close
    } else if played(PLAYED_AT_ALL) {
        Verdict::Costly
    } else {
        Verdict::Mistake
    };
    Graded {
        verdict,
        frequency,
        best: best.map(|best| best.0),
        ev_loss: loss,
        ev_loss_pct_pot: loss.zip(pot).map(|(loss, pot)| loss / pot * 100.0),
        without_ev: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(
        strategy: &[f64],
        evs: &[Option<f64>],
        chosen: usize,
        pot: f64,
        fixed: bool,
    ) -> (Verdict, Option<f64>) {
        let graded = judge(&Choice {
            strategy,
            evs,
            chosen,
            pot: Some(pot),
            standard_error: 0.0,
            fixed,
        });
        (graded.verdict, graded.ev_loss)
    }

    #[test]
    fn how_often_and_what_it_costs() {
        let evs = [Some(199.5), Some(200.0)];
        assert_eq!(
            verdict(&[0.01, 0.99], &evs, 0, 100.0, false),
            (Verdict::Close, Some(0.5))
        );
        assert_eq!(
            verdict(&[0.01, 0.99], &evs, 0, 40.0, false),
            (Verdict::Mistake, Some(0.5))
        );
        // As good as the best: how often it is played orders it. It costs more: it is no good one, however often.
        let played = |often: f64, pot: f64| verdict(&[often, 1.0 - often], &evs, 0, pot, false).0;
        assert_eq!(
            [0.04, 0.1, 0.3, 0.6].map(|often| played(often, 100.0)),
            [Verdict::Close, Verdict::Ok, Verdict::Good, Verdict::Best]
        );
        assert_eq!(
            [0.04, 0.1, 0.3, 0.6].map(|often| played(often, 40.0)),
            [
                Verdict::Mistake,
                Verdict::Costly,
                Verdict::Costly,
                Verdict::Costly
            ]
        );
        // What is worth most is the best, however rarely it is played.
        assert_eq!(
            verdict(&[0.99, 0.01], &evs, 1, 40.0, false),
            (Verdict::Best, Some(0.0))
        );
    }

    /// Never "best" and never a mistake: it is not judged, and the answer names the action without an EV.
    #[test]
    fn without_an_ev_it_is_not_judged() {
        let judged = |strategy: &[f64], evs: &[Option<f64>], chosen: usize| {
            let graded = judge(&Choice {
                strategy,
                evs,
                chosen,
                pot: Some(100.0),
                standard_error: 0.0,
                fixed: false,
            });
            assert_eq!(
                graded.verdict == Verdict::NotJudged,
                graded.ev_loss.is_none()
            );
            (graded.verdict, graded.without_ev)
        };
        // Its own EV, however often it is played.
        for often in [0.0, 0.4, 1.0] {
            for missing in [None, Some(f64::NAN)] {
                assert_eq!(
                    judged(&[often, 1.0 - often], &[missing, Some(200.0)], 0),
                    (Verdict::NotJudged, Some(0))
                );
            }
        }
        // Another action's: only where the solve plays it, for then it may be the best.
        assert_eq!(
            judged(&[0.05, 0.95], &[None, Some(200.0)], 1),
            (Verdict::NotJudged, Some(0))
        );
        assert_eq!(
            judged(&[0.04, 0.96], &[None, Some(200.0)], 1),
            (Verdict::Best, None)
        );
        assert_eq!(
            judged(&[0.5, 0.5], &[None, None], 1),
            (Verdict::NotJudged, Some(1))
        );
        // Where the mix was typed in, how often says nothing: any action's.
        let typed_in = judge(&Choice {
            strategy: &[0.0, 1.0],
            evs: &[None, Some(200.0)],
            chosen: 1,
            pot: Some(100.0),
            standard_error: 0.0,
            fixed: true,
        });
        assert_eq!(
            (typed_in.verdict, typed_in.without_ev, typed_in.best),
            (Verdict::NotJudged, Some(0), None)
        );
    }

    /// The solve always plays it, and another action is worth more: as good under 1 % of the pot, costly from there on, never a mistake.
    #[test]
    fn a_pure_strategy_with_a_better_action_elsewhere() {
        let pure = |loss: f64| {
            verdict(
                &[1.0, 0.0],
                &[Some(50.0 - loss), Some(50.0)],
                0,
                100.0,
                false,
            )
            .0
        };
        assert_eq!(
            [0.5, 1.0, 30.0].map(pure),
            [Verdict::Best, Verdict::Costly, Verdict::Costly]
        );
    }

    /// Sampled EVs: a cost under two standard errors is none, where that is more than 1 % of the pot.
    #[test]
    fn what_sampling_cannot_tell_apart_is_as_good() {
        let sampled = |loss: f64, standard_error: f64, pot: Option<f64>| {
            judge(&Choice {
                strategy: &[0.0, 1.0],
                evs: &[Some(-loss), Some(0.0)],
                chosen: 0,
                pot,
                standard_error,
                fixed: false,
            })
            .verdict
        };
        assert_eq!(sampled(3.0, 2.0, Some(100.0)), Verdict::Close);
        assert_eq!(sampled(4.5, 2.0, Some(100.0)), Verdict::Mistake);
        assert_eq!(sampled(0.9, 0.1, Some(100.0)), Verdict::Close);
        assert_eq!(sampled(3.0, 2.0, None), Verdict::Close);
    }

    #[test]
    fn where_the_mix_is_typed_in_the_ev_alone_judges() {
        let evs = [Some(0.0), Some(-5.0), Some(7.0)];
        assert_eq!(
            verdict(&[0.0, 1.0, 0.0], &evs, 1, 15.0, true),
            (Verdict::Mistake, Some(12.0))
        );
        assert_eq!(
            verdict(&[1.0, 0.0, 0.0], &evs, 2, 15.0, true),
            (Verdict::Best, Some(0.0))
        );
    }

    /// A seat that is safe, or every place paid the same: what doubles are off by is no loss, and a loss is no share of nothing.
    #[test]
    fn a_pot_worth_nothing() {
        let judged = |loss: f64| judge(&Choice { strategy: &[0.1, 0.9], evs: &[Some(10.0 - loss), Some(10.0)], chosen: 0, pot: None, standard_error: 0.0, fixed: false });
        assert_eq!((judged(3.6e-15).verdict, judged(3.6e-15).ev_loss_pct_pot), (Verdict::Best, None));
        assert_eq!((judged(0.3).verdict, judged(0.3).ev_loss_pct_pot), (Verdict::Costly, None));
    }

    /// Big blinds, dollars or a share of the prizes: one hand, one verdict.
    #[test]
    fn the_unit_does_not_matter() {
        for loss in [0.0, 0.014, 0.016, 2.0] {
            let of = |unit: f64| {
                verdict(
                    &[0.02, 0.98],
                    &[Some((3.0 - loss) * unit), Some(3.0 * unit)],
                    0,
                    1.5 * unit,
                    false,
                )
                .0
            };
            let expected = if loss == 0.0 {
                Verdict::Best
            } else if loss < 0.015 {
                Verdict::Close
            } else {
                Verdict::Mistake
            };
            for unit in [1e-6, 0.01, 1.0, 1000.0] {
                assert_eq!(of(unit), expected, "{loss} at {unit}");
            }
        }
    }
}
