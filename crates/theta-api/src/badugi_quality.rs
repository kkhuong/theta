//! How good Badugi's strategies are (`theta_runtime::quality`): the solves of two players measure it, training does not.

use theta_runtime::quality::{
    pct, Gain, GainOf, Help, Known, Limit, Measured, NotGood, Problem, Quality, ToDo,
    ROUGH_GAIN_PCT,
};

/// A solve says half of what its two players could still win together, as a share of the pot.
const BOTH: f64 = 2.0;
/// Hands training never brought to a decision are worth a word from this share of the range on, as on the Study page.
const UNSEEN: f64 = 0.01;

/// Of a solve between two players that is `off` by this share of the pot on average. The betting after the last draw is as one round of hold'em: its limits
/// for each player, twice for both.
pub(crate) fn of_a_solve(off: f64) -> Quality {
    Quality::of(Known::Gain(both(off)).into())
}

fn both(off: f64) -> Gain {
    Gain {
        good_pct: BOTH * Limit::TurnOrRiver.good(),
        rough_pct: BOTH * ROUGH_GAIN_PCT,
        ..Gain::new(GainOf::AllSeats, Limit::TurnOrRiver, BOTH * off * 100.0)
    }
}

/// Of a solve of draw 1 alone: what it is off by goes by a net's word for all that follows.
pub(crate) fn by_the_net(off: f64) -> Quality {
    Quality::not_measured(&format!(
        "a net says what the play after draw 1 is worth, and is wrong by some tenths of a percent of the pot itself; by its word both players together could still win {}",
        pct(BOTH * off * 100.0)
    ))
}

/// Of the trained strategy of a whole hand, at a decision where training never saw `unseen` of the range. `solvable`: the rest can be solved from there.
pub(crate) fn of_training(unseen: f64, solvable: bool) -> Quality {
    let never = (unseen > UNSEEN).then(|| {
        let share = pct(100.0 * unseen);
        NotGood::new(
            Problem::Hands,
            format!("training never saw {share} of the hands here: their chances mean nothing"),
        )
    });
    Quality::of(Measured {
        not_good: never.into_iter().collect(),
        to_do: solvable.then(|| ToDo {
            what: Help::SolveSpot,
            text: "Solve the rest of the hand (exact)".into(),
            accuracy: None,
            iterations: None,
        }),
        ..Known::NotMeasured(
            "the strategy is trained, and how much a player could still win is not measured".into(),
        )
        .into()
    })
}

/// Of a review: the strategies it judges by are solves of one round, or trained.
pub(crate) fn of_a_review() -> Quality {
    Quality::not_measured("how far the strategies of this review are from the best is not measured")
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_runtime::quality::Verdict;

    #[test]
    fn a_solve_goes_by_what_both_could_win() {
        for (off, verdict) in [
            (0.002, Verdict::Good),
            (0.003, Verdict::Rough),
            (0.03, Verdict::NotConverged),
        ] {
            let q = of_a_solve(off);
            assert_eq!(q.verdict, verdict, "{q:?}");
            assert!((q.gain.unwrap().pct - 200.0 * off).abs() < 1e-9);
        }
    }

    #[test]
    fn what_nobody_measured_is_never_good() {
        for q in [of_training(0.0, false), by_the_net(0.0), of_a_review()] {
            assert_eq!((q.verdict, q.gain), (Verdict::NotMeasured, None));
        }
        let q = of_training(0.2, true);
        assert!(
            q.not_good.iter().any(|n| n.what == Problem::Hands) && q.to_do.is_some(),
            "{q:?}"
        );
    }
}
