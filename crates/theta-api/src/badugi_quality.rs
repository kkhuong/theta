//! How good Badugi's strategies are (`theta_runtime::quality`): the solves of two players measure it, training does not.

use theta_play::badugi::{JudgedBy, Reviewed};
use theta_runtime::gains::max64;
use theta_runtime::quality::{
    pct, Gain, GainOf, Help, Known, Limit, Measured, NotGood, Problem, Quality, ToDo,
};

/// Hands training never brought to a decision are worth a word from this share of the range on, as on the Study page.
const UNSEEN: f64 = 0.01;

/// Of a solve between two players of whom one could still win `off`, a share of the pot. The betting after the last draw is as one round of hold'em, and has
/// its limits.
pub(crate) fn of_a_solve(off: f64) -> Quality {
    Quality::of(Known::Gain(Gain::new(GainOf::Hand, Limit::TurnOrRiver, 100.0 * off)).into())
}

/// Of a solve of draw 1 alone: what it is off by goes by a net's word for all that follows.
pub(crate) fn by_the_net(off: f64) -> Quality {
    Quality::not_measured(&format!(
        "a net says what the play after draw 1 is worth, and is wrong by some tenths of a percent of the pot itself; by its word a player could still win {}",
        pct(100.0 * off)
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

/// Of a review: the betting after draw 3 is judged by a solve that says how good it is, what comes before by solves that take the rest as checked down, or by
/// training.
pub(crate) fn of_a_review(decisions: &[Reviewed]) -> Quality {
    let judged = decisions
        .iter()
        .filter(|decision| decision.source != JudgedBy::Nothing);
    let (measured, others): (Vec<_>, Vec<_>) = judged
        .map(|decision| decision.off)
        .partition(Option::is_some);
    let worst = measured.into_iter().flatten().reduce(max64);
    match worst {
        Some(off) if others.is_empty() => of_a_solve(off),
        Some(off) => Quality::not_measured(&format!(
            "the betting after draw 3 is solved (a player could still win {} of the pot there), how good the strategies before it are is not measured",
            pct(100.0 * off)
        )),
        None => Quality::not_measured("how far the strategies of this review are from the best is not measured"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_runtime::quality::Verdict;

    #[test]
    fn a_solve_has_the_limits_of_a_river() {
        for (off, verdict) in [
            (0.002, Verdict::Good),
            (0.003, Verdict::Rough),
            (0.03, Verdict::NotConverged),
        ] {
            let q = of_a_solve(off);
            assert_eq!(q.verdict, verdict, "{q:?}");
            assert!((q.gain.unwrap().pct - 100.0 * off).abs() < 1e-9);
        }
    }

    #[test]
    fn a_review_is_as_good_as_its_worst_solve() {
        let judged = |source, off| Reviewed {
            street: theta_draw::rules::Street::Draw3,
            draw: false,
            pot: 15,
            cards: String::new(),
            action: String::new(),
            source,
            options: vec![],
            loss: Some(0.0),
            error: 0.0,
            off,
            verdict: theta_play::badugi::Verdict::Good,
            outside_choices: false,
            rough: false,
        };
        let exact = |off| judged(JudgedBy::ExactRound, Some(off));
        let nothing = judged(JudgedBy::Nothing, None);
        let q = of_a_review(&[exact(0.001), exact(0.003), nothing]);
        assert_eq!(q.verdict, Verdict::Rough);
        assert!((q.gain.unwrap().pct - 0.3).abs() < 1e-9);
        // Trained play before it is not vouched for by the last round.
        let q = of_a_review(&[exact(0.001), judged(JudgedBy::Blueprint, None)]);
        assert_eq!((q.verdict, q.gain), (Verdict::NotMeasured, None));
        assert!(q.text.contains("0.1%"), "{q:?}");
    }

    #[test]
    fn what_nobody_measured_is_never_good() {
        for q in [of_training(0.0, false), by_the_net(0.0), of_a_review(&[])] {
            assert_eq!((q.verdict, q.gain), (Verdict::NotMeasured, None));
        }
        let q = of_training(0.2, true);
        assert!(
            q.not_good.iter().any(|n| n.what == Problem::Hands) && q.to_do.is_some(),
            "{q:?}"
        );
    }
}
