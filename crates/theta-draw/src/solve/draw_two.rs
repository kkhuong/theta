//! The rest of the hand from draw 2 on between two players, solved for the ranges a trained strategy brings there.
//!
//! Nothing of that rest is merged, as it is in training: each line has its own strategy, by every bet and draw. Hands
//! count as their buckets, and a draw has the two choices of the training. After draw 3 [`super::draw_three`] goes on
//! from here hand by hand.

use super::error::SolveError;
use super::spot::{Choice, Line, Walk};
use super::table::{solve, TableStrategy};

/// The most passes this takes. A hundred come to some 0.2% of the pot.
const PASSES: u32 = 1_000;

pub struct DrawTwo {
    before: Vec<Choice>,
    start: Walk,
    strategy: TableStrategy,
    /// What a perfect opponent wins on average, as a share of the pot.
    pub off: f64,
}

impl DrawTwo {
    /// Solves what comes after `before`, which ends with the last card of draw 2, until it is `off` by no more than
    /// `target` of the pot. Takes some seconds.
    pub fn solve(
        trained: &TableStrategy,
        before: &[Choice],
        target: f64,
    ) -> Result<DrawTwo, SolveError> {
        let start = trained.walk(before)?;
        let (strategy, off) = solve(trained.spec(), &start.place, target, PASSES)?;
        Ok(DrawTwo {
            before: before.to_vec(),
            start,
            strategy,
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

    pub fn line(&self, line: &[Choice]) -> Result<Line, SolveError> {
        self.strategy.arrive(self.walk(line)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{BetAction, Street};
    use crate::solve::spot::Reached;
    use crate::solve::table::{loss, TableSpec, TableTrainer};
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
        let solved = DrawTwo::solve(&s, &before, 0.05).unwrap();
        // The solver's own price of its answer, and that of the grader, which shares no walk with it.
        let graded = loss(&solved.strategy, &solved.start.place, Street::Draw3).unwrap();
        let graded = graded / f64::from(solved.start.place.hand.pot());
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
        let told = solved.line(&line).unwrap();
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
            solved.line(&line[1..]),
            Err(SolveError::NoSuchLine)
        ));
    }
}
