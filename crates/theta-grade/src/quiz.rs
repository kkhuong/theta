//! The quiz's verdict on a choice, the same before and after the flop. The EV decides: what the choice costs, as a share of the pot; how often the solve
//! makes it only orders what is as good as equal. (Play
//! and the hand review judge by another rule, [`crate::grade`].)

use serde::Serialize;

/// A choice that costs less than this share of the pot is as good as the best.
pub const CLOSE: f64 = 0.01;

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
    /// The decision is nodelocked, or its player plays as a model. Its mix is what was typed in, not an answer: the EV alone judges.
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
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Graded {
    pub verdict: Verdict,
    /// How often the solve makes the choice.
    pub frequency: f64,
    /// The action worth most; None: no EV is known.
    pub best: Option<usize>,
    /// What the choice costs against it; None: its EV is not known.
    pub ev_loss: Option<f64>,
    pub ev_loss_pct_pot: Option<f64>,
}

/// Judges a choice. An action without an EV is no free one: rarely played, it is a mistake.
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
    let loss = ev(choice.chosen).zip(best).map(|(own, best)| best.1 - own);
    let costs_less_than = |share: f64| loss.zip(pot).is_some_and(|(loss, pot)| loss < share * pot);
    let top = costs_less_than(SAME) || pot.is_none() && loss.is_some_and(|loss| loss < SAME) || loss == Some(0.0);
    let as_good = top || costs_less_than(CLOSE);
    let frequency = choice
        .strategy
        .get(choice.chosen)
        .copied()
        .filter(|share| share.is_finite())
        .unwrap_or(0.0);
    let played = |often: f64| !choice.fixed && frequency >= often;
    let verdict = if top || as_good && played(0.5) {
        Verdict::Best
    } else if as_good && played(0.25) {
        Verdict::Good
    } else if played(0.05) && (as_good || loss.is_none()) {
        // (Where its EV is not known, that it is played is all there is to say.)
        Verdict::Ok
    } else if as_good {
        Verdict::Close
    } else if played(0.05) {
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

    #[test]
    fn an_action_without_an_ev_is_no_free_one() {
        assert_eq!(
            verdict(&[0.0, 1.0], &[None, Some(200.0)], 0, 100.0, false),
            (Verdict::Mistake, None)
        );
        assert_eq!(
            verdict(&[0.0, 1.0], &[None, Some(200.0)], 1, 100.0, false),
            (Verdict::Best, Some(0.0))
        );
        assert_eq!(
            verdict(&[0.0, 1.0], &[None, None], 0, 100.0, true),
            (Verdict::Mistake, None)
        );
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
        let judged = |loss: f64| judge(&Choice { strategy: &[0.1, 0.9], evs: &[Some(10.0 - loss), Some(10.0)], chosen: 0, pot: None, fixed: false });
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
