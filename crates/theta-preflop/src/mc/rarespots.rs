//! Deals aimed at the rare spots of a solved hand: decisions marked [`Mark::NotSolvedYet`].
//! (`docs/design/finish_rare_spots_2026-12-29.md`: aiming solves them, more deals of the whole hand do not.)
//!
//! Below a rare decision every decision is rare: a *family*, from its top down. Its decisions learn together ([`super::together`] says why),
//! in [`ROUNDS`] rounds, each from the top of a line down. Those that were solved before learn on with them: they had their answer to
//! a spot nobody had solved.
//!
//! **One family after the other, each whole or not at all.** In the middle of the rounds a decision that was solved before knows less than it
//! did, and plays against others who are half solved. So a family that is not finished when somebody stops is put back as it was, to the last
//! bit. Going on later then does what was left, and comes to the same as never having stopped (on one thread; several
//! never do the same twice).
//!
//! No common decision is dealt to. So the solve's own strategies stay as they are, to the last bit.

use super::branch::Stop;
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
    /// Called before each decision's turn, and after each family.
    pub between: &'a mut dyn FnMut(&McSolver, Progress),
    /// What the hand then says of its players' EVs ([`McSolver::stale`]).
    pub evs_are_from_before: &'a str,
}

/// How far the deals are.
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    /// The decisions that learn, all families together.
    pub learners: usize,
    /// The share of their turns that is done.
    pub done: f64,
    /// Whose turn is next. None between two families: only then is the hand whole, and can be saved.
    pub next: Option<usize>,
}

/// What deals are to be aimed at ([`McSolver::rare_spots_at`], [`McSolver::all_rare_spots`]).
pub struct Spots {
    /// The decisions to solve.
    wanted: HashSet<usize>,
    /// Who learns: the wanted decisions, and the solved ones of their families. Each family from the top of its lines down.
    families: Vec<Vec<Learner>>,
    asked: Asked,
}

/// What somebody asked for.
enum Asked {
    /// The pass: every rare spot of the hand.
    All,
    /// One decision.
    One,
}

/// What became of a family.
enum FamilyOutcome {
    /// All its rounds are done. No deal could be aimed at the decisions that were refused.
    All {
        refused: Vec<(usize, String)>,
    },
    Failed(String),
    Stopped,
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
            return Ok(Spots {
                wanted,
                families: Vec::new(),
                asked: Asked::One,
            });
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
            asked: Asked::One,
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
        Ok(Spots {
            wanted,
            families,
            asked: Asked::All,
        })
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

    /// Aims [`AIMED_DEALS`] deals at each decision that learns, family by family. After each family the hand is whole: it says that its players'
    /// EVs are from before, and of a pass over all rare spots what it did so far ([`McSolver::rare_pass`]).
    pub fn aim_at(&mut self, spots: Spots, aim: &mut Aim) -> Aimed {
        let Spots {
            wanted,
            families,
            asked,
        } = spots;
        let learners = families.iter().map(Vec::len).sum();
        let stop = aim.control.clone().stopped();
        // What the passes before this one finished. One that finds nothing to do leaves what they say.
        let finished_before = match asked {
            Asked::All if !wanted.is_empty() || self.rare_pass.is_none() => {
                Some(self.rare_pass.map_or(0, |pass| pass.finished))
            }
            _ => None,
        };
        let mut out = Aimed::default();
        let mut turned = 0;
        for mut family in families {
            let here = family.iter().map(|learner| learner.node);
            let here: Vec<usize> = here.filter(|at| wanted.contains(at)).collect();
            let size = family.len();
            let mut before_a_turn = |solver: &McSolver, rounds: f64, next: usize| {
                let done = (turned as f64 + rounds * size as f64) / learners as f64;
                (aim.between)(
                    solver,
                    Progress {
                        learners,
                        done,
                        next: Some(next),
                    },
                );
            };
            match self.family_learns(
                &mut family,
                aim.seed,
                aim.threads,
                &stop,
                &mut before_a_turn,
            ) {
                FamilyOutcome::All { refused } => {
                    let was_refused = |at: usize| refused.iter().any(|&(node, _)| node == at);
                    out.learned += size - refused.len();
                    out.finished
                        .extend(here.into_iter().filter(|&at| !was_refused(at)));
                    out.refused.extend(
                        refused
                            .into_iter()
                            .filter(|(node, _)| wanted.contains(node)),
                    );
                    self.changed_without_deals(aim.evs_are_from_before);
                }
                FamilyOutcome::Failed(why) => out
                    .refused
                    .extend(here.into_iter().map(|at| (at, why.clone()))),
                FamilyOutcome::Stopped => break,
            }
            turned += size;
            if let Some(before) = finished_before {
                self.note_the_pass(aim.seed, before, &out, wanted.len());
            }
            (aim.between)(
                self,
                Progress {
                    learners,
                    done: turned as f64 / learners as f64,
                    next: None,
                },
            );
        }
        let is_settled = |at: &usize| {
            out.finished.contains(at) || out.refused.iter().any(|(node, _)| node == at)
        };
        out.left = wanted
            .iter()
            .copied()
            .filter(|at| !is_settled(at))
            .collect();
        if let Some(before) = finished_before {
            self.note_the_pass(aim.seed, before, &out, wanted.len());
        }
        out
    }

    /// Whether decisions that learn together are in the middle of their rounds. They can be looked at, but not saved: who opened the file could not tell them
    /// from solved ones.
    pub fn is_half_learnt(&self) -> bool {
        self.half_learnt
    }

    /// Keeps with the hand what the passes over it did: how many decisions all of them finished, what this one refused and has left of `wanted`.
    fn note_the_pass(&mut self, seed: u64, finished_before: usize, done: &Aimed, wanted: usize) {
        let (finished, refused) = (done.finished.len(), done.refused.len());
        self.rare_pass = Some(RarePass {
            seed,
            deals_each: AIMED_DEALS,
            under_visits: SOLVED_VISITS,
            finished: finished_before + finished,
            refused,
            left: wanted - finished - refused,
        });
    }

    /// All rounds of one family; stopped or failed, it is as it was before.
    fn family_learns(
        &mut self,
        family: &mut [Learner],
        seed: u64,
        threads: usize,
        stop: &Stop,
        before_a_turn: &mut dyn FnMut(&McSolver, f64, usize),
    ) -> FamilyOutcome {
        if stop() {
            return FamilyOutcome::Stopped;
        }
        let known = self.learnt_below(family[0].node);
        self.half_learnt = true;
        let outcome = self.all_rounds(family, seed, threads, stop, before_a_turn);
        if !matches!(outcome, FamilyOutcome::All { .. }) {
            self.put_back(known);
        }
        self.half_learnt = false;
        outcome
    }

    fn all_rounds(
        &mut self,
        family: &mut [Learner],
        seed: u64,
        threads: usize,
        stop: &Stop,
        before_a_turn: &mut dyn FnMut(&McSolver, f64, usize),
    ) -> FamilyOutcome {
        let mut refused: Vec<(usize, String)> = Vec::new();
        let (rounds, size) = (ROUNDS as usize, family.len());
        for turn in 0..rounds * size {
            let learner = &mut family[turn % size];
            before_a_turn(self, turn as f64 / (rounds * size) as f64, learner.node);
            // (Who is refused would be again: who can have which cards does not change above the top.)
            if !stop() && refused.iter().all(|&(node, _)| node != learner.node) {
                match self.take_turn(learner, seed, threads, stop) {
                    Ok(()) => {}
                    Err(why) if turn < size => refused.push((learner.node, why.to_string())),
                    Err(why) => return FamilyOutcome::Failed(why.to_string()),
                }
            }
            if stop() {
                return FamilyOutcome::Stopped;
            }
        }
        FamilyOutcome::All { refused }
    }

    /// About how long [`Self::aim_at`] will take for `spots`: two rounds of a few families, timed and taken back. (Whole families: a decision needs
    /// the fewer deals of its own the more of them come down from those above it.)
    pub fn time_to_learn(
        &mut self,
        spots: &Spots,
        seed: u64,
        threads: usize,
        stop: &Stop,
    ) -> Duration {
        let (mut timed, mut all) = (0, Duration::ZERO);
        let started = Instant::now();
        // (Spread over the learners, not over the families: a large one takes the larger part of the time.)
        let mut places = (0..TIMED).map(|place| (2 * place + 1) * spots.learners() / (2 * TIMED));
        let mut next = places.next();
        let mut before = 0;
        for family in &spots.families {
            before += family.len();
            if next.is_none_or(|place| place >= before) || started.elapsed() > TIMING || stop() {
                continue;
            }
            next = places.find(|&place| place >= before);
            timed += family.len();
            let known = self.learnt_below(family[0].node);
            let mut family: Vec<Learner> = family.iter().map(Learner::anew).collect();
            let mut round = |solver: &mut McSolver| {
                let started = Instant::now();
                // (One that is refused takes its time in the first round only.)
                family.retain_mut(|learner| solver.take_turn(learner, seed, threads, stop).is_ok());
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
        let evs_are_from_before = "from before";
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
            evs_are_from_before,
        };
        hand.aim_at(spots, &mut aim)
    }

    /// All a decision keeps, to the last bit.
    fn bits(hand: &McSolver, node: usize) -> Vec<u64> {
        let decision = hand.nodes[node].decision().unwrap();
        let store = &decision.store;
        let target = store.target.iter().flat_map(|target| {
            let cells = target.edge.iter().chain(&target.edge_played);
            cells.chain([&target.low, &target.high])
        });
        let cells = store.data.iter().chain(&store.written).chain(target);
        let warm = decision.warm_values.iter().copied();
        let numbers = cells.map(|cell| cell.get()).chain(warm);
        let counts = [
            store.visits.load(Ordering::Relaxed),
            decision.warm_up.into(),
        ];
        numbers.map(f64::to_bits).chain(counts).collect()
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
        assert!(hand.time_to_learn(&spots, 1, 1, &Control::default().stopped()) > Duration::ZERO);
        let after = (0..hand.nodes.len())
            .filter(|&at| hand.nodes[at].decision().is_some())
            .map(|at| bits(&hand, at));
        assert!(after.eq(before));
    }
}
