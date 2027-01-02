//! Rounds between two players, solved for the ranges the play before brings there: the rest of the hand from draw 2 on, and
//! draw 1 alone, where a net ([`super::net`]) says what follows.
//!
//! Nothing of them is merged, as it is in training: each line has its own strategy, by every bet and draw. Hands
//! count as their buckets, and a draw has the two choices of the training. After draw 3 [`super::draw_three`] goes on
//! from here hand by hand.

use super::error::SolveError;
use super::net::Net;
use super::spot::{Choice, Line, Walk};
use super::table::{solve, DrawOne, TableSpec, TableStrategy};
use theta_runtime::gains::Rule;

/// The most passes from draw 2 on. A hundred come to some 0.2% of the pot.
const PASSES: u32 = 1_000;
/// The most passes of draw 1, in each of which the net is asked twice about all that can follow.
const PASSES_WITH_NET: u32 = 200;

pub struct SolvedRounds {
    before: Vec<Choice>,
    start: Walk,
    strategy: TableStrategy,
    /// Whether the rest of the hand is solved, and not draw 1 alone.
    to_the_end: bool,
    /// What the player who could win more by leaving the strategy in these rounds still could, as a share of the pot. Of draw 1 the
    /// net says so, which is itself wrong by some tenths of a percent ([`super::draw_one`]).
    pub off: f64,
}

impl SolvedRounds {
    /// Solves what comes after `before`, which led to `start`, until it is `off` by no more than `target` of the pot. With a
    /// net `before` ends with the last card of draw 1, and draw 1 is solved; without, with that of draw 2, and the rest of
    /// the hand is. Takes some seconds, with a net up to a minute.
    pub(super) fn solve(
        spec: &TableSpec,
        before: &[Choice],
        start: Walk,
        net: Option<&Net>,
        target: f64,
    ) -> Result<Self, SolveError> {
        let at = &start.place;
        let (strategy, off) = match net {
            Some(net) => {
                let (one, off) =
                    DrawOne::solve(spec, at, net, (target, Rule::Worst), PASSES_WITH_NET)?;
                (one.strategy(), off)
            }
            None => solve(spec, at, (target, Rule::Worst), PASSES)?,
        };
        Ok(SolvedRounds {
            before: before.to_vec(),
            start,
            strategy,
            to_the_end: net.is_none(),
            off,
        })
    }

    /// Where `line` leads, which starts as the solved one does.
    pub(super) fn walk(&self, line: &[Choice]) -> Result<Walk, SolveError> {
        let rest = line.strip_prefix(&self.before[..]);
        let rest = rest.ok_or(SolveError::NoSuchLine)?;
        let mut walk = self.strategy.walk_from(self.start.place.clone(), rest)?;
        walk.steps.splice(0..0, self.start.steps.iter().cloned());
        Ok(walk)
    }

    /// With the `values` of its choices, unless a net says what follows: then nobody can count it here.
    pub fn line(&self, line: &[Choice], values: bool) -> Result<Line, SolveError> {
        self.strategy
            .arrive(self.walk(line)?, values && self.to_the_end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{BetAction, Street};
    use crate::solve::spot::Reached;
    use crate::solve::table::{gains, TableSpec, TableTrainer};
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    use std::sync::Arc;
    use BetAction::*;
    use Choice::{Bet as B, Draw as D};

    #[test]
    fn the_rest_is_played_better_than_it_was_trained() {
        let mut t = TableTrainer::new(TableSpec::whole_hand(2, 400, 1)).unwrap();
        t.train(200, 2);
        let s = t.strategy();
        let mut line = vec![
            B(Call),
            B(Check),
            D(2),
            D(2),
            B(Check),
            B(Check),
            D(1),
            D(1),
        ];
        let before = s.until(&line, Street::Draw2).unwrap().to_vec();
        assert_eq!(before, line);
        let start = s.walk(&before).unwrap();
        let solved = SolvedRounds::solve(s.spec(), &before, start, None, 0.05).unwrap();
        // The solver's own price of its answer, and that of the grader, which shares no walk with it.
        let graded = gains(&solved.strategy, &solved.start.place, Street::Draw3).unwrap();
        let graded = Rule::Worst.of(&graded) / f64::from(solved.start.place.hand.pot());
        assert!(
            (graded / solved.off - 1.0).abs() < 0.05,
            "{graded} {}",
            solved.off
        );
        let was = s.loss_after(&before, Street::Draw3).unwrap();
        assert!(
            solved.off <= 0.05 && solved.off < was,
            "{} {was}",
            solved.off
        );
        // A raise, a draw and a bet later the line is told from the deal on.
        line.extend([B(Bet), B(Raise), B(Call), D(1), D(1), B(Bet)]);
        let told = solved.line(&line, false).unwrap();
        assert_eq!(told.steps.len(), line.len());
        for (step, &choice) in told.steps.iter().zip(&line) {
            assert_eq!(step.choices[step.took], choice);
            assert!((step.mix.iter().sum::<f64>() - 1.0).abs() < 1e-4);
        }
        let Reached::Decision(spot) = told.reached else {
            panic!("a bet is to be answered");
        };
        assert_eq!(spot.choices, [B(Fold), B(Call), B(Raise)]);
        assert!(matches!(
            solved.line(&line[1..], false),
            Err(SolveError::NoSuchLine)
        ));
    }

    /// Draw 1 is solved with a net, draw 2 for the ranges that brings, and both are told from the deal on.
    #[test]
    fn a_solve_told_to_stop_leaves_off() {
        use crate::solve::draw_three::{tests::most_played, DrawThree};
        use crate::solve::hand_buckets::buckets_with;
        use crate::solve::net::silent;
        use theta_runtime::control::{under, Control};
        let mut spec = TableSpec::whole_hand(2, 400, 1);
        spec.max_bets = 1;
        let mut t = TableTrainer::new(spec.clone()).unwrap();
        t.train(400, 2);
        let s = t.strategy();
        let net = silent(buckets_with(&s.labels));
        let [one, two, three] =
            [Street::Draw1, Street::Draw2, Street::Draw3].map(|x| most_played(&s, x));
        // Nobody reaches a target of nothing: each goes on until the first word of how far it is brings the order to stop.
        let stops = |solve: &dyn Fn() -> Result<(), SolveError>| {
            let mut control = Control::default();
            let (stop, heard) = (control.cancel.clone(), Arc::new(AtomicU32::new(0)));
            let said = heard.clone();
            control.progress = Some(Arc::new(move |p| {
                assert!(p["off"].as_f64().unwrap() > 0.0 && p["status"].is_string());
                said.fetch_add(1, Relaxed);
                stop.store(true, Relaxed);
            }));
            assert!(matches!(under(control, solve), Err(SolveError::Stopped)));
            assert_eq!(heard.load(Relaxed), 1);
        };
        for (line, net) in [(&one[..], Some(&net)), (&two[..], None)] {
            let start = || s.walk(line).unwrap();
            stops(&|| SolvedRounds::solve(&spec, line, start(), net, 0.0).map(drop));
        }
        let start = || s.walk(&three).unwrap();
        stops(&|| DrawThree::after(&spec, &three, start(), 0.0).map(drop));
    }

    #[test]
    fn draw_two_goes_on_from_draw_one() {
        use crate::solve::hand_buckets::buckets_with;
        use crate::solve::net::silent;
        let mut t = TableTrainer::new(TableSpec::whole_hand(2, 400, 1)).unwrap();
        t.train(200, 2);
        let s = t.strategy();
        let mut line = vec![B(Call), B(Check), D(2), D(2)];
        let net = silent(buckets_with(&s.labels));
        let start = s.walk(&line).unwrap();
        let one = SolvedRounds::solve(s.spec(), &line, start, Some(&net), 0.05).unwrap();
        assert!(one.off <= 0.05, "{}", one.off);
        line.extend([B(Bet), B(Call), D(1), D(0)]);
        assert_eq!(s.until(&line, Street::Draw2), Some(&line[..]));
        let brought = one.walk(&line).unwrap();
        let (trained, ranges) = (
            s.walk(&line).unwrap().place.ranges,
            brought.place.ranges.clone(),
        );
        assert_ne!(ranges, trained);
        let two = SolvedRounds::solve(s.spec(), &line, brought, None, 0.1).unwrap();
        assert_eq!(two.start.place.ranges, ranges);
        line.push(B(Check));
        let told = two.line(&line, false).unwrap();
        assert_eq!(told.steps.len(), line.len());
        // The decisions of draw 1 are told as solved, not as trained.
        let solved = &one.line(&line[..5], false).unwrap().steps[4];
        assert_eq!(told.steps[4].mix, solved.mix);
        assert!(matches!(told.reached, Reached::Decision(_)));
    }
}
