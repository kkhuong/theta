//! Deals aimed at the rare spots of a solved hand: decisions marked [`Mark::NotSolvedYet`], each dealt from the ranges that lead
//! to it ([`McSolver::branch`]), from the top of a line down. (`docs/design/finish_rare_spots_2026-12-29.md`: aiming solves them,
//! more deals of the whole hand do not; a spot solved before the one above it would answer the wrong range.)
//!
//! Nothing at or above a common decision is touched: below a rare one every decision is rare, and only decisions below one are
//! dealt to. So the solve's own strategies stay as they are, to the last bit.

use super::progress::RunControl;
use super::{McSolver, SeedOf};
use crate::rare::{line_reach, Mark, McLines, RarePass, AIMED_DEALS, SOLVED_VISITS};
use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering;
use theta_runtime::control::Control;
use theta_runtime::error::Error;

/// How the deals are aimed.
pub struct Aim<'a> {
    /// Every decision draws numbers of its own from it ([`SeedOf::RareSpot`]).
    pub seed: u64,
    pub threads: usize,
    /// Its cancel flag is looked at between decisions and in the middle of a deal; what was dealt stays.
    pub control: Control,
    /// Called before each decision, and after each part of its deals: the hand as it is, how many decisions are done, of how many, and which is next.
    pub between: &'a mut dyn FnMut(&McSolver, usize, usize, usize),
}

/// What became of the decisions.
#[derive(Debug, Default)]
pub struct Aimed {
    /// Solved: they got their deals, or enough of those aimed above them.
    pub finished: Vec<usize>,
    /// The decisions no deal could be aimed at, and why.
    pub refused: Vec<(usize, String)>,
    /// Not come to, or not to the end: it was stopped.
    pub left: Vec<usize>,
}

impl McSolver {
    /// The decisions to solve for decision `to`, from the top down: those marked as not solved yet on the way to it, and `to` if it is one or
    /// has hands without a strategy. (Then an ordinary decision can be dealt to: somebody asked for just that.) An error for a
    /// calculation without decisions before the flop.
    pub fn unsolved_spots(&self, to: usize) -> Result<Vec<usize>, Error> {
        let line: Vec<usize> = self.line_to(to).into_iter().map(|(at, _)| at).chain([to]).collect();
        let mut spots = self.unsolved_among(line)?;
        if spots.last() != Some(&to) && self.leaves_hands_out(to) {
            spots.push(to);
        }
        Ok(spots)
    }

    /// Whether a decision before the flop has no strategy for a hand that gets there.
    fn leaves_hands_out(&self, at: usize) -> bool {
        let Some(d) = self.nodes[at].decision().filter(|d| d.street == 0) else { return false };
        self.reach_classes(at, d.actor).iter().enumerate().any(|(hand, &w)| w > 0.0 && !d.solved(hand))
    }

    /// Every decision marked as not solved yet, the fewest actions into the hand first: so each one comes after those above it, and what
    /// is reached the least is what a stop leaves.
    pub fn all_unsolved_spots(&self) -> Result<Vec<usize>, Error> {
        let mut spots = self.unsolved_among((0..self.nodes.len()).collect())?;
        spots.sort_by_key(|&at| self.nodes[at].path.len());
        Ok(spots)
    }

    /// Those of the decisions `among` that are marked as not solved yet, in their order.
    fn unsolved_among(&self, among: Vec<usize>) -> Result<Vec<usize>, Error> {
        let lines = McLines::new(self).ok_or("rare spots are decisions before the flop: this calculation starts after it")?;
        let players = self.setup.players();
        let unsolved = |&at: &usize| {
            let d = self.nodes[at].decision().filter(|d| d.street == 0);
            let line = d.and_then(|_| lines.line(at));
            line.is_some_and(|l| line_reach(&l, players).mark(d.is_some_and(|d| d.visited_enough())) == Some(Mark::NotSolvedYet))
        };
        Ok(among.into_iter().filter(unsolved).collect())
    }

    /// The pass: [`Self::aim_at`] every decision marked as not solved yet. The hand and its file keep that it ran ([`McSolver::rare_pass`]).
    pub fn finish_rare_spots(&mut self, aim: &mut Aim) -> Result<Aimed, Error> {
        let spots = self.all_unsolved_spots()?;
        let done = self.aim_at(&spots, aim);
        let [finished, refused, left] = [done.finished.len(), done.refused.len(), done.left.len()];
        self.rare_pass = Some(RarePass { seed: aim.seed, deals_each: AIMED_DEALS, under_visits: SOLVED_VISITS, finished, refused, left });
        Ok(done)
    }

    /// Aims [`AIMED_DEALS`] deals at each of `spots` ([`Self::unsolved_spots`]: from the top of a line down).
    pub fn aim_at(&mut self, spots: &[usize], aim: &mut Aim) -> Aimed {
        let mut out = Aimed::default();
        if !spots.is_empty() {
            self.changed_without_deals("rare spots were solved after the last deals of the whole hand: the players' EVs are from before them; deal over the whole tree");
        }
        let enough = |solver: &McSolver, at: usize| solver.nodes[at].decision().is_some_and(|d| d.visited_enough());
        let enough_before: Vec<bool> = spots.iter().map(|&at| enough(self, at)).collect();
        for (done, &node) in spots.iter().enumerate() {
            (aim.between)(self, done, spots.len(), node);
            if aim.control.cancel.load(Ordering::Relaxed) {
                out.left.extend(&spots[done..]);
                break;
            }
            // (Deals aimed at a decision above can have been enough. One that had enough before is here for its hands left out.)
            if !enough_before[done] && enough(self, node) {
                out.finished.push(node);
                continue;
            }
            match self.deal_to(node, (done, spots.len()), aim) {
                Ok(true) => out.finished.push(node),
                Ok(false) => {
                    out.left.extend(&spots[done..]);
                    break;
                }
                Err(why) => out.refused.push((node, why.to_string())),
            }
        }
        out
    }

    /// [`AIMED_DEALS`] deals below one decision, the one after `done` of `of`, in the parts [`Self::sample_until`] deals in. False: it was stopped.
    fn deal_to(&mut self, node: usize, (done, of): (usize, usize), aim: &mut Aim) -> Result<bool, Error> {
        let mut branch = self.branch(node)?;
        branch.stop_when(aim.control.clone().stopped());
        let (seed, threads) = (Self::seed_after(aim.seed, node as u64, SeedOf::RareSpot), aim.threads);
        let (cut_short, between) = (Cell::new(false), RefCell::new(&mut aim.between));
        let step = |solver: &mut McSolver, deals: u64, _: u64| {
            cut_short.set(solver.run_branch_parallel(&branch, deals, threads, seed)? < deals);
            (between.borrow_mut())(solver, done, of, node);
            Ok(())
        };
        // (Watched, so that the parts are the same whether somebody is there or not: each draws numbers by the updates before it.)
        let mut watched = RunControl { cancel: Some(&aim.control.cancel), ..RunControl::default() };
        let run = self.sample_until(node, AIMED_DEALS, None, 0, &step, &mut watched)?;
        Ok(!run.cancelled && !cut_short.get())
    }
}
