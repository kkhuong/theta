//! Deals aimed at the rare spots of a solved hand: decisions marked [`Mark::NotSolvedYet`].
//! (`docs/design/finish_rare_spots_2026-12-29.md`: aiming solves them, more deals of the whole hand do not.)
//!
//! Below a rare decision every decision is rare: a *family*, from its top down. Its decisions learn together ([`super::together`] says why),
//! in [`ROUNDS`] rounds, each from the top of a line down. Those that were solved before learn on with them: they had their answer to
//! a spot nobody had solved.
//!
//! No common decision is dealt to. So the solve's own strategies stay as they are, to the last bit.

use super::together::{Before, Learner};
use super::McSolver;
use crate::rare::{line_reach, Mark, McLines, RarePass, AIMED_DEALS, ROUNDS, SOLVED_VISITS};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use theta_runtime::control::Control;
use theta_runtime::error::Error;

/// How the deals are aimed.
pub struct Aim<'a> {
    /// Every decision draws numbers of its own from it.
    pub seed: u64,
    pub threads: usize,
    /// Its cancel flag is looked at between two turns and in the middle of a deal; what was dealt stays.
    pub control: Control,
    /// Called before each decision's turn: the hand as it is, the share of the turns that is done, and whose turn is next.
    pub between: &'a mut dyn FnMut(&McSolver, f64, usize),
}

/// What deals are to be aimed at ([`McSolver::rare_spots_at`], [`McSolver::all_rare_spots`]).
#[derive(Default)]
pub struct Spots {
    /// The decisions to solve, from the top of each line down.
    wanted: Vec<usize>,
    /// Those that learn, in the same order: the wanted ones, and the solved ones of their families.
    learners: Vec<Learner>,
}

impl Spots {
    /// Nothing is left to solve.
    pub fn is_empty(&self) -> bool {
        self.wanted.is_empty()
    }
}

/// What became of the decisions.
#[derive(Debug, Default)]
pub struct Aimed {
    /// How many decisions got deals: those to solve, and the rare ones that learnt on with them.
    pub learned: usize,
    /// Of the decisions to solve, those that are solved now.
    pub finished: Vec<usize>,
    /// Those no deal could be aimed at, and why.
    pub refused: Vec<(usize, String)>,
    /// Stopped before they had enough deals: decisions to solve, and solved ones that had begun to learn on.
    pub left: Vec<usize>,
}

impl McSolver {
    /// What to aim at for decision `to`. To solve are the decisions marked as not solved yet on the way to it, and `to` if it is one or has hands
    /// without a strategy. (Then a common decision can be dealt to, alone: somebody asked for just that.) With them learn the other rare
    /// ones on the way, and those below `to`, whose answers it plays against. An error for a calculation without decisions before the flop.
    pub fn rare_spots_at(&self, to: usize) -> Result<Spots, Error> {
        let rare = self.rare_decisions()?;
        let line = self.line_to(to);
        let on_the_way = |at: usize| at == to || line.iter().any(|&(above, _)| above == at);
        let mut wanted: Vec<usize> = not_solved(&rare)
            .map(|learner| learner.node)
            .filter(|&at| on_the_way(at))
            .collect();
        if wanted.last() != Some(&to) && self.leaves_hands_out(to) {
            wanted.push(to);
        }
        if wanted.is_empty() {
            return Ok(Spots::default());
        }
        let learners = if rare.iter().any(|(learner, _)| learner.node == to) {
            rare.into_iter()
                .map(|(learner, _)| learner)
                .filter(|l| on_the_way(l.node) || l.is_below(to))
                .collect()
        } else {
            let top = line.len();
            vec![Learner::new(to, line, top, Before::CountsInFull)]
        };
        Ok(Spots { wanted, learners })
    }

    /// Every decision marked as not solved yet, and the families they are in.
    pub fn all_rare_spots(&self) -> Result<Spots, Error> {
        let rare = self.rare_decisions()?;
        let wanted = not_solved(&rare).map(|learner| learner.node).collect();
        let families: HashSet<usize> = not_solved(&rare).map(Learner::top).collect();
        let learners = rare
            .into_iter()
            .map(|(learner, _)| learner)
            .filter(|l| families.contains(&l.top()))
            .collect();
        Ok(Spots { wanted, learners })
    }

    /// Whether a decision before the flop has no strategy for a hand that gets there.
    fn leaves_hands_out(&self, at: usize) -> bool {
        let Some(d) = self.nodes[at].decision().filter(|d| d.street == 0) else {
            return false;
        };
        self.reach_classes(at, d.actor)
            .iter()
            .enumerate()
            .any(|(hand, &weight)| weight > 0.0 && !d.solved(hand))
    }

    /// The rare decisions with their marks, the fewest actions into the hand first: so each one comes after those above it.
    fn rare_decisions(&self) -> Result<Vec<(Learner, Mark)>, Error> {
        let lines = McLines::new(self)
            .ok_or("rare spots are decisions before the flop: this calculation starts after it")?;
        let players = self.setup.players();
        let mut before_the_flop: Vec<usize> = lines.decisions.values().copied().collect();
        before_the_flop.sort_by_key(|&at| (self.nodes[at].path.len(), at));
        let (mut rare, mut seen) = (Vec::new(), HashSet::new());
        for at in before_the_flop {
            let (Some(d), Some(steps)) = (self.nodes[at].decision(), lines.line(at)) else {
                continue;
            };
            let Some(mark) = line_reach(&steps, players).mark(d.visited_enough()) else {
                continue;
            };
            let line = lines.way(at);
            let top = line
                .iter()
                .position(|(above, _)| seen.contains(above))
                .unwrap_or(line.len());
            seen.insert(at);
            rare.push((Learner::new(at, line, top, Before::CountsLess), mark));
        }
        Ok(rare)
    }

    /// The pass: [`Self::aim_at`] every decision marked as not solved yet. The hand and its file keep that it ran ([`McSolver::rare_pass`]). One
    /// that finds nothing to do leaves what they say, and one that goes on with a stopped one adds what that had finished.
    pub fn finish_rare_spots(&mut self, aim: &mut Aim) -> Result<Aimed, Error> {
        let spots = self.all_rare_spots()?;
        if spots.is_empty() && self.rare_pass.is_some() {
            return Ok(Aimed::default());
        }
        let done = self.aim_at(spots, aim);
        let before = self
            .rare_pass
            .filter(|pass| pass.left > 0)
            .map_or(0, |pass| pass.finished);
        self.rare_pass = Some(RarePass {
            seed: aim.seed,
            deals_each: AIMED_DEALS,
            under_visits: SOLVED_VISITS,
            finished: before + done.finished.len(),
            refused: done.refused.len(),
            left: done.left.len(),
        });
        Ok(done)
    }

    /// Aims [`AIMED_DEALS`] deals at each decision that learns, in [`ROUNDS`] rounds.
    pub fn aim_at(&mut self, spots: Spots, aim: &mut Aim) -> Aimed {
        let Spots {
            wanted,
            mut learners,
        } = spots;
        let mut out = Aimed::default();
        if learners.is_empty() {
            return out;
        }
        self.changed_without_deals("rare spots were solved after the last deals of the whole hand: the players' EVs are from before them; deal over the whole tree");
        let stop = aim.control.clone().stopped();
        let mut refused = HashSet::new();
        for turn in 0..ROUNDS as usize * learners.len() {
            let (share, place) = (
                turn as f64 / (ROUNDS as usize * learners.len()) as f64,
                turn % learners.len(),
            );
            let learner = &mut learners[place];
            (aim.between)(self, share, learner.node);
            if stop() {
                break;
            }
            // (Who is refused once, in the first round, would be again: the ranges above do not change who can have which cards.)
            if refused.contains(&learner.node) {
                continue;
            }
            if let Err(why) = self.take_turn(learner, aim.seed, aim.threads, &stop) {
                refused.insert(learner.node);
                if wanted.contains(&learner.node) {
                    out.refused.push((learner.node, why.to_string()));
                }
            }
        }
        let stopped = aim.control.cancel.load(Ordering::Relaxed);
        for learner in learners
            .iter()
            .filter(|learner| !refused.contains(&learner.node))
        {
            out.learned += 1;
            // (A common one has enough visits whatever it was asked for.)
            let enough = !learner.is_common()
                && self.nodes[learner.node]
                    .decision()
                    .is_some_and(|d| d.visited_enough());
            if stopped && !enough {
                out.left.push(learner.node);
            } else if wanted.contains(&learner.node) {
                out.finished.push(learner.node);
            }
        }
        out
    }
}

/// The decisions to solve among the rare ones.
fn not_solved(rare: &[(Learner, Mark)]) -> impl Iterator<Item = &Learner> {
    rare.iter()
        .filter(|(_, mark)| *mark == Mark::NotSolvedYet)
        .map(|(learner, _)| learner)
}
