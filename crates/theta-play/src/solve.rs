//! Play's solves, by the one solve loop (`theta_postflop::run`): the street solved exactly, the flop's matrix game, the preflop
//! blueprint. A check every so many iterations, a deadline looked at after every one of them, and the settled-root check.

use theta_runtime::error::Error;
use std::time::Instant;

use theta_postflop::run::{self, Grid, Limits, Solve};
use theta_postflop::settle::Settle;
use theta_preflop::play_matrix::MGame;
use theta_runtime::gains::{Reached, Rule};

/// A game Play solves.
pub trait Game {
    fn iteration(&self) -> u32;
    fn iterate(&mut self);
    /// `rule`'s number in the unit of this game's target, and both numbers; an error where it is not a number.
    fn check(&self, rule: Rule) -> Result<(f64, Reached), Error>;
    /// The frequencies of the decisions the settled-root check looks at.
    fn first_decisions(&self) -> Vec<Vec<f64>> {
        vec![]
    }
}

/// A target in chips.
impl Game for MGame {
    fn iteration(&self) -> u32 {
        self.iteration
    }
    fn iterate(&mut self) {
        MGame::iterate(self);
    }
    fn check(&self, rule: Rule) -> Result<(f64, Reached), Error> {
        let gains = self.gains(rule);
        Ok((gains.held()?, gains.reached()))
    }
}

struct Run<'a, G> {
    game: &'a mut G,
    rule: Rule,
    every: u32,
    most: u32,
    /// The last check.
    now: Option<Reached>,
}

impl<G: Game> Solve for Run<'_, G> {
    type Fault = Error;
    fn iterations(&self) -> u64 {
        self.game.iteration() as u64
    }
    fn iterate(&mut self, n: u64, _: bool) -> Result<(), Error> {
        (0..n).for_each(|_| self.game.iterate());
        Ok(())
    }
    fn measure(&mut self) -> Result<f64, Error> {
        let (held, now) = self.game.check(self.rule)?;
        self.now = Some(now);
        Ok(held)
    }
    /// On the default check spacing (`Settle::due`), and not at a check only the deadline made.
    fn frequencies(&mut self, settle: &Settle) -> Option<Vec<Vec<f64>>> {
        let it = self.game.iteration();
        let regular = it.is_multiple_of(self.every) || it == self.most;
        (regular && settle.due(it as u64)).then(|| self.game.first_decisions())
    }
}

/// Iterates `game` until `rule`'s number is at most `target` and `settle` says that the first decisions have settled, or `most`
/// iterations, or the deadline; a check every `every` iterations. Returns how exact the strategy is that it ends with; an error
/// where that is not a number.
pub fn run<G: Game>(game: &mut G, target: f64, rule: Rule, most: u32, deadline: Option<Instant>, every: u32, settle: &mut Settle) -> Result<Reached, Error> {
    let clock = deadline.map(|d| d.saturating_duration_since(Instant::now()).as_secs_f64());
    let mut s = Run { game, rule, every, most, now: None };
    run::solve(&mut s, &Limits { clock, stretch: 1, ..Limits::new(most as u64, Some(target), Grid::Multiples(every as u64)) }, settle)?;
    Ok(s.now.expect("the loop measures what it returns"))
}
