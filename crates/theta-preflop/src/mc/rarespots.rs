//! Deals aimed at the rare spots of a solved hand: decisions marked [`Mark::NotSolvedYet`].
//! (`docs/design/finish_rare_spots_2026-12-29.md`: aiming solves them, more deals of the whole hand do not.)
//!
//! Below a rare decision every decision is rare: a *family*, from its top down. Its decisions learn together ([`super::together`] says why),
//! in [`ROUNDS`] rounds, each from the top of a line down. Those that were solved before learn on with them: they had their answer to
//! a spot nobody had solved.
//!
//! **One family after the other, each whole or not at all.** In the middle of the rounds a decision that was solved before knows less than it
//! did, and plays against others who are half solved. So a family that is not finished when somebody stops is put back as it was, to the last
//! bit. Going on later then does what was left, and comes to the same as never having stopped.
//!
//! No common decision is dealt to. So the solve's own strategies stay as they are, to the last bit.

use super::together::{Before, Learner};
use super::McSolver;
use crate::rare::{line_reach, Mark, McLines, RarePass, AIMED_DEALS, ROUNDS, SOLVED_VISITS};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use theta_runtime::control::Control;
use theta_runtime::error::Error;

/// How the deals are aimed.
pub struct Aim<'a> {
    /// Every decision draws numbers of its own from it.
    pub seed: u64,
    pub threads: usize,
    /// Its cancel flag is looked at between two turns and in the middle of a deal.
    pub control: Control,
    /// Called before each decision's turn.
    pub between: &'a mut dyn FnMut(&McSolver, Progress),
}

/// How far the deals are.
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    /// The decisions that learn, all families together.
    pub learners: usize,
    /// The share of their turns that is done.
    pub done: f64,
    /// Whose turn is next.
    pub next: usize,
}

/// What deals are to be aimed at ([`McSolver::rare_spots_at`], [`McSolver::all_rare_spots`]).
#[derive(Default)]
pub struct Spots {
    /// The decisions to solve.
    wanted: HashSet<usize>,
    /// Who learns: the wanted decisions, and the solved ones of their families. Each family from the top of its lines down.
    families: Vec<Vec<Learner>>,
}

impl Spots {
    /// How many decisions there are to solve.
    pub fn to_solve(&self) -> usize {
        self.wanted.len()
    }

    /// How many learn for that.
    pub fn learners(&self) -> usize {
        self.families.iter().map(Vec::len).sum()
    }
}

/// What became of the decisions.
#[derive(Debug, Default)]
pub struct Aimed {
    /// How many decisions learnt: those to solve, and the rare ones that were solved and learnt on with them.
    pub learned: usize,
    /// Of the decisions to solve, those that are solved now.
    pub finished: Vec<usize>,
    /// Those no deal could be aimed at, and why.
    pub refused: Vec<(usize, String)>,
    /// Those that are as they were, because it was stopped.
    pub left: Vec<usize>,
}

/// The families that are timed at most to say how long all will take ([`McSolver::time_to_learn`]), and the time after which no other is begun.
const TIMED: usize = 5;
const TIMING: Duration = Duration::from_secs(1);

impl McSolver {
    /// What to aim at for decision `to`. To solve are the decisions marked as not solved yet on the way to it, and `to` if it is one or has hands
    /// without a strategy. (Then a common decision can be dealt to, alone: somebody asked for just that.) With them learn the other rare
    /// ones on the way, and those below `to`, whose answers it plays against. An error for a calculation without decisions before the flop.
    pub fn rare_spots_at(&self, to: usize) -> Result<Spots, Error> {
        let rare = self.rare_decisions()?;
        let line = self.line_to(to);
        let on_the_way = |at: usize| at == to || line.iter().any(|&(above, _)| above == at);
        let mut wanted: HashSet<usize> = not_solved(&rare)
            .map(|learner| learner.node)
            .filter(|&at| on_the_way(at))
            .collect();
        if self.leaves_hands_out(to) {
            wanted.insert(to);
        }
        if wanted.is_empty() {
            return Ok(Spots::default());
        }
        let family = if rare.iter().any(|(learner, _)| learner.node == to) {
            rare.into_iter()
                .map(|(learner, _)| learner)
                .filter(|learner| on_the_way(learner.node) || learner.is_below(to))
                .collect()
        } else {
            let top_step = line.len();
            vec![Learner::new(to, line, top_step, Before::CountsInFull)]
        };
        Ok(Spots {
            wanted,
            families: vec![family],
        })
    }

    /// Every decision marked as not solved yet, and the families they are in.
    pub fn all_rare_spots(&self) -> Result<Spots, Error> {
        let rare = self.rare_decisions()?;
        let wanted = not_solved(&rare).map(|learner| learner.node).collect();
        let mut tops: Vec<usize> = Vec::new();
        for top in not_solved(&rare).map(Learner::top) {
            if !tops.contains(&top) {
                tops.push(top);
            }
        }
        let mut families: Vec<Vec<Learner>> = tops.iter().map(|_| Vec::new()).collect();
        for (learner, _) in rare {
            if let Some(family) = tops.iter().position(|&top| top == learner.top()) {
                families[family].push(learner);
            }
        }
        Ok(Spots { wanted, families })
    }

    /// Whether a decision before the flop has no strategy for a hand that gets there.
    fn leaves_hands_out(&self, at: usize) -> bool {
        let Some(d) = self.nodes[at].decision().filter(|d| d.street == 0) else {
            return false;
        };
        let reach = self.reach_classes(at, d.actor);
        reach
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
            let top_step = line
                .iter()
                .position(|(above, _)| seen.contains(above))
                .unwrap_or(line.len());
            seen.insert(at);
            rare.push((Learner::new(at, line, top_step, Before::CountsLess), mark));
        }
        Ok(rare)
    }

    /// The pass: [`Self::aim_at`] every decision marked as not solved yet. The hand and its file keep what the passes over it did
    /// ([`McSolver::rare_pass`]): how many decisions all of them finished, and what the last one that had something to do refused and left.
    pub fn finish_rare_spots(&mut self, spots: Spots, aim: &mut Aim) -> Aimed {
        if spots.wanted.is_empty() && self.rare_pass.is_some() {
            return Aimed::default();
        }
        let done = self.aim_at(spots, aim);
        let before = self.rare_pass.map_or(0, |pass| pass.finished);
        self.rare_pass = Some(RarePass {
            seed: aim.seed,
            deals_each: AIMED_DEALS,
            under_visits: SOLVED_VISITS,
            finished: before + done.finished.len(),
            refused: done.refused.len(),
            left: done.left.len(),
        });
        done
    }

    /// Aims [`AIMED_DEALS`] deals at each decision that learns, family by family.
    pub fn aim_at(&mut self, spots: Spots, aim: &mut Aim) -> Aimed {
        let (learners, mut before) = (spots.learners(), 0);
        let Spots { wanted, families } = spots;
        let mut out = Aimed::default();
        for mut family in families {
            let here: Vec<usize> = family
                .iter()
                .map(|learner| learner.node)
                .filter(|at| wanted.contains(at))
                .collect();
            let of_family = family.len();
            let mut between = |solver: &McSolver, rounds: f64, next: usize| {
                let done = (before as f64 + rounds * of_family as f64) / learners as f64;
                (aim.between)(
                    solver,
                    Progress {
                        learners,
                        done,
                        next,
                    },
                );
            };
            let refused = self.family_learns(
                &mut family,
                (aim.seed, aim.threads, &aim.control),
                &mut between,
            );
            before += of_family;
            let Some(refused) = refused else {
                out.left.extend(here);
                continue;
            };
            out.learned += of_family - refused.len();
            let was_refused = |at: usize| refused.iter().any(|&(node, _)| node == at);
            out.finished
                .extend(here.into_iter().filter(|&at| !was_refused(at)));
            out.refused.extend(
                refused
                    .into_iter()
                    .filter(|(node, _)| wanted.contains(node)),
            );
        }
        out
    }

    /// All rounds of one family; who was refused, and why. None when it was stopped: then the family is as it was before.
    fn family_learns(
        &mut self,
        family: &mut [Learner],
        (seed, threads, control): (u64, usize, &Control),
        between: &mut dyn FnMut(&McSolver, f64, usize),
    ) -> Option<Vec<(usize, String)>> {
        let stop = control.clone().stopped();
        let known = self.learnt_below(family.first()?.node);
        let mut refused: Vec<(usize, String)> = Vec::new();
        let learners = family.len();
        let turns = ROUNDS as usize * learners;
        for turn in 0..turns {
            let learner = &mut family[turn % learners];
            between(self, turn as f64 / turns as f64, learner.node);
            // (Who is refused once would be again: who can have which cards does not change above the top.)
            if !stop() && refused.iter().all(|&(node, _)| node != learner.node) {
                if let Err(why) = self.take_turn(learner, seed, threads, &stop) {
                    refused.push((learner.node, why.to_string()));
                }
            }
            if stop() {
                self.put_back(known);
                return None;
            }
        }
        Some(refused)
    }

    /// About how long [`Self::aim_at`] will take for `spots`: two rounds of a few families, timed and taken back. (Whole families: a decision needs
    /// the fewer deals of its own the more of them come down from those above it.)
    pub fn time_to_learn(&mut self, spots: &Spots, seed: u64, threads: usize) -> Duration {
        let never: super::branch::Stop = std::sync::Arc::new(|| false);
        let (mut timed, mut all) = (0, Duration::ZERO);
        let started = Instant::now();
        // (Spread over the learners, not over the families: a large one takes the larger part of the time.)
        let mut places = (0..TIMED).map(|place| (2 * place + 1) * spots.learners() / (2 * TIMED));
        let mut next = places.next();
        let mut before = 0;
        for family in &spots.families {
            before += family.len();
            if next.is_none_or(|place| place >= before) || started.elapsed() > TIMING {
                continue;
            }
            next = places.find(|&place| place >= before);
            timed += family.len();
            let known = self.learnt_below(family[0].node);
            let mut family: Vec<Learner> = family.iter().map(Learner::anew).collect();
            let mut round = |solver: &mut McSolver| {
                let started = Instant::now();
                // (One that is refused takes its time in the first round only.)
                family
                    .retain_mut(|learner| solver.take_turn(learner, seed, threads, &never).is_ok());
                started.elapsed()
            };
            all += round(self) + round(self) * (ROUNDS as u32 - 1);
            self.put_back(known);
        }
        all.mul_f64(spots.learners() as f64 / timed.max(1) as f64)
    }
}

/// The decisions to solve among the rare ones.
fn not_solved(rare: &[(Learner, Mark)]) -> impl Iterator<Item = &Learner> {
    rare.iter()
        .filter(|(_, mark)| *mark == Mark::NotSolvedYet)
        .map(|(learner, _)| learner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::HandSetup;
    use crate::mc::{Rng, Sampling};
    use crate::nash::EquityModel;
    use crate::tree::{SimpleRules, Sizings, TreeRules};
    use std::sync::atomic::Ordering;

    /// Three players, raises and all-ins, few deals: many rare spots, some of them solved.
    fn solved_hand(deals: u64) -> McSolver {
        let sizes = vec![
            Some(Sizings::parse("2.2bb").unwrap()),
            Some(Sizings::parse("2.5x").unwrap()),
            None,
            None,
        ];
        let rules = TreeRules::Simple(SimpleRules {
            sizes,
            sb_complete: true,
            flats: vec![1, 1, 0, 0, 0],
            ..SimpleRules::default()
        });
        let setup = HandSetup::new(vec![250_000, 200_000, 180_000], 10_000, 5_000, 1_250);
        let model = EquityModel::ChipEv { rake: None };
        let rng = Rng::new([3, 1, 4, 1]);
        let mut hand = McSolver::new(setup, model, 3, &rules, Sampling::Pruned, rng).unwrap();
        hand.run(deals);
        hand
    }

    /// The pass on one thread, stopped once `until` of it is done.
    fn pass(hand: &mut McSolver, until: f64) -> Aimed {
        let control = Control::default();
        let cancel = control.cancel.clone();
        let mut between = |_: &McSolver, progress: Progress| {
            cancel.store(progress.done >= until, Ordering::Relaxed);
        };
        let spots = hand.all_rare_spots().unwrap();
        let mut aim = Aim {
            seed: 1,
            threads: 1,
            control,
            between: &mut between,
        };
        hand.finish_rare_spots(spots, &mut aim)
    }

    /// All a decision keeps, to the last bit.
    fn bits(hand: &McSolver, node: usize) -> Vec<u64> {
        let store = &hand.nodes[node].decision().unwrap().store;
        let visits = store.visits.load(Ordering::Relaxed);
        store
            .data
            .iter()
            .map(|cell| cell.get().to_bits())
            .chain([visits])
            .collect()
    }

    #[test]
    fn a_stopped_pass_leaves_each_spot_as_it_was_or_finished_and_going_on_comes_to_the_same() {
        let mut hand = solved_hand(20_000_000);
        let decisions: Vec<usize> = (0..hand.nodes.len())
            .filter(|&at| hand.nodes[at].decision().is_some())
            .collect();
        let all_bits = |hand: &McSolver| -> Vec<Vec<u64>> {
            decisions.iter().map(|&at| bits(hand, at)).collect()
        };
        let (solved, plain) = (hand.learnt_below(0), all_bits(&hand));
        let all = pass(&mut hand, 2.0);
        assert!(all.left.is_empty() && all.refused.is_empty());
        assert!(
            all.learned > all.finished.len(),
            "one that was solved learns on: {all:?}"
        );
        let (whole, whole_pass) = (all_bits(&hand), hand.rare_pass);
        hand.put_back(solved);
        for until in [0.04, 0.16, 0.5] {
            hand.rare_pass = None;
            let solved = hand.learnt_below(0);
            let first = pass(&mut hand, until);
            assert!(!first.left.is_empty(), "{until}");
            for (now, (plain, whole)) in all_bits(&hand).iter().zip(plain.iter().zip(&whole)) {
                assert!(now == plain || now == whole, "{until}");
            }
            let rest = pass(&mut hand, 2.0);
            assert_eq!(rest.finished.len(), first.left.len());
            assert_eq!(hand.rare_pass, whole_pass, "{until}");
            assert!(all_bits(&hand) == whole, "{until}");
            hand.put_back(solved);
        }
    }

    #[test]
    fn asking_how_long_it_takes_changes_nothing() {
        let mut hand = solved_hand(1_000_000);
        let before: Vec<Vec<u64>> = (0..hand.nodes.len())
            .filter(|&at| hand.nodes[at].decision().is_some())
            .map(|at| bits(&hand, at))
            .collect();
        let spots = hand.all_rare_spots().unwrap();
        assert!(hand.time_to_learn(&spots, 1, 1) > Duration::ZERO);
        let after = (0..hand.nodes.len())
            .filter(|&at| hand.nodes[at].decision().is_some())
            .map(|at| bits(&hand, at));
        assert!(after.eq(before));
    }
}
