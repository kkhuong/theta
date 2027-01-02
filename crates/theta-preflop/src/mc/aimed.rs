//! Deals aimed at decisions of a solved hand that too few deals reach by themselves (`docs/design/finish_rare_spots_2026-12-29.md`: aiming solves them, more
//! deals of the whole hand do not). Which decisions those are is for the caller to say: theta-study's `rarespots`.
//!
//! The decisions of a *group* learn together ([`super::together`] says why), in [`ROUNDS`] rounds, each from the top of a line down. Those that were
//! solved before learn on with them: they had their answer to a spot nobody had solved.
//!
//! **One group after the other, each whole or not at all.** In the middle of the rounds a decision that was solved before knows less than it
//! did, and plays against others who are half solved. So a group that is not finished when somebody stops is put back as it was, to the last
//! bit. Going on later then does what was left, and comes to the same as never having stopped (on one thread; several
//! never do the same twice).
//!
//! No other decision is dealt to: its strategy stays as it is, to the last bit.
//!
//! How many deals and rounds that takes is said here, and the note of a pass over a whole hand that its file keeps ([`AimedPass`]).

use super::branch::Stop;
pub use super::together::Before;
use super::together::Learner;
use super::McSolver;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use theta_runtime::control::Control;

/// A rare decision with fewer visits than this is not solved yet. Against the exact engine, 3 players, ChipEV and ICM, seeds 1 to 3: of the spots
/// with 10,000 to 30,000 visits 61 % and 39 % lose over 0.05 big blinds a hand, with 30,000 to 100,000 25 % and 15 %, with 100,000 to 300,000 2 % and 6 %.
/// (Measured with 3 players only.)
pub const SOLVED_VISITS: u64 = 100_000;
/// Deals aimed at each rare decision that learns. Four times [`SOLVED_VISITS`] because they learn against each other, from ranges that
/// move (results/rare_spots_2026-12-31, "Together": what 100,000, 200,000, 400,000 and 1,000,000 did).
pub const AIMED_DEALS: u64 = 400_000;
/// What a rare decision learnt before counts as so many visits when it learns on. It counts by the square of its visits: with 800,000 of them
/// it could not follow the others any more (the same place has 10,000, 30,000 and 100,000).
pub const OLD_COUNTS_AS: u64 = 30_000;
/// The deals come in so many rounds over all the decisions that learn together. 20 and 400 did alike; 1 did worse.
pub const ROUNDS: u64 = 20;

/// What the last pass over the rare spots of a hand did: kept with the hand and in its file.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AimedPass {
    /// Of its random numbers.
    pub seed: u64,
    /// Deals aimed at each decision.
    pub deals_each: u64,
    /// It took the decisions with fewer visits than this.
    pub under_visits: u64,
    /// Decisions it solved, refused (the ranges there never fit together), and did not get to (it was stopped).
    pub finished: usize,
    pub refused: usize,
    pub left: usize,
}

/// How the deals are aimed.
pub struct Aim<'a> {
    /// Every decision draws numbers of its own from it.
    pub seed: u64,
    pub threads: usize,
    /// Its cancel flag is looked at between two turns and in the middle of a deal.
    pub control: Control,
    /// Called before each decision's turn, and after each group.
    pub between: &'a mut dyn FnMut(&McSolver, Progress),
    /// What the hand then says of its players' EVs ([`McSolver::stale`]).
    pub evs_are_from_before: &'a str,
}

/// How far the deals are.
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    /// The decisions that learn, all groups together.
    pub learners: usize,
    /// The share of their turns that is done.
    pub done: f64,
    /// Whose turn is next. None between two groups: only then is the hand whole, and can be saved.
    pub next: Option<usize>,
}

/// What deals are to be aimed at.
pub struct Spots {
    /// The decisions to solve.
    wanted: HashSet<usize>,
    /// Who learns: the wanted decisions, and the others of their groups.
    groups: Vec<Vec<Learner>>,
    asked: Asked,
}

/// What somebody asked for.
pub enum Asked {
    /// The pass: every spot of the hand that is not solved. The hand keeps what it did ([`McSolver::rare_pass`]).
    All,
    /// One decision.
    One,
}

/// What became of a group.
enum GroupOutcome {
    /// All its rounds are done. No deal could be aimed at the decisions that were refused.
    All {
        refused: Vec<(usize, String)>,
    },
    Failed(String),
    Stopped,
}

impl Spots {
    /// `wanted`: the decisions to solve. `groups`: who learns together for that, each group below one decision, which is the first, and from the top of its
    /// lines down. `before`: of all of them.
    pub fn new(
        solver: &McSolver,
        wanted: HashSet<usize>,
        groups: &[Vec<usize>],
        before: Before,
        asked: Asked,
    ) -> Self {
        let learners_of = |group: &Vec<usize>| {
            let members: HashSet<usize> = group.iter().copied().collect();
            let learner = |&at: &usize| {
                let line = solver.nodes.line_to(at);
                let first = line.iter().position(|(above, _)| members.contains(above));
                let top_step = first.unwrap_or(line.len());
                Learner::new(at, line, top_step, before)
            };
            group.iter().map(learner).collect()
        };
        Spots {
            groups: groups.iter().map(learners_of).collect(),
            wanted,
            asked,
        }
    }

    /// How many decisions there are to solve.
    pub fn to_solve(&self) -> usize {
        self.wanted.len()
    }

    /// How many learn for that.
    pub fn learners(&self) -> usize {
        self.groups.iter().map(Vec::len).sum()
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

/// The groups that are timed at most to say how long all will take ([`McSolver::time_to_learn`]), and the time after which no other is begun.
const TIMED: usize = 5;
const TIMING: Duration = Duration::from_secs(1);

impl McSolver {
    /// Aims [`AIMED_DEALS`] deals at each decision that learns, group by group. After each group the hand is whole: it says that its players'
    /// EVs are from before, and of a pass over all spots what it did so far ([`McSolver::rare_pass`]).
    pub fn aim_at(&mut self, spots: Spots, aim: &mut Aim) -> Aimed {
        let Spots {
            wanted,
            groups,
            asked,
        } = spots;
        let learners = groups.iter().map(Vec::len).sum();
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
        for mut group in groups {
            let here = group.iter().map(|learner| learner.node);
            let here: Vec<usize> = here.filter(|at| wanted.contains(at)).collect();
            let size = group.len();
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
            match self.group_learns(&mut group, aim.seed, aim.threads, &stop, &mut before_a_turn) {
                GroupOutcome::All { refused } => {
                    let was_refused = |at: usize| refused.iter().any(|&(node, _)| node == at);
                    let learned = size - refused.len();
                    out.learned += learned;
                    out.finished
                        .extend(here.into_iter().filter(|&at| !was_refused(at)));
                    out.refused.extend(
                        refused
                            .into_iter()
                            .filter(|(node, _)| wanted.contains(node)),
                    );
                    if learned > 0 {
                        // (No common decision changed: how far they moved still holds.)
                        self.evs_are_from_before(aim.evs_are_from_before);
                    }
                }
                GroupOutcome::Failed(why) => out
                    .refused
                    .extend(here.into_iter().map(|at| (at, why.clone()))),
                GroupOutcome::Stopped => break,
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
        self.rare_pass = Some(AimedPass {
            seed,
            deals_each: AIMED_DEALS,
            under_visits: SOLVED_VISITS,
            finished: finished_before + finished,
            refused,
            left: wanted - finished - refused,
        });
    }

    /// All rounds of one group; stopped or failed, it is as it was before.
    fn group_learns(
        &mut self,
        group: &mut [Learner],
        seed: u64,
        threads: usize,
        stop: &Stop,
        before_a_turn: &mut dyn FnMut(&McSolver, f64, usize),
    ) -> GroupOutcome {
        if stop() {
            return GroupOutcome::Stopped;
        }
        let known = self.learnt_below(group[0].node);
        self.half_learnt = true;
        let outcome = self.all_rounds(group, seed, threads, stop, before_a_turn);
        if !matches!(outcome, GroupOutcome::All { .. }) {
            self.put_back(known);
        }
        self.half_learnt = false;
        outcome
    }

    fn all_rounds(
        &mut self,
        group: &mut [Learner],
        seed: u64,
        threads: usize,
        stop: &Stop,
        before_a_turn: &mut dyn FnMut(&McSolver, f64, usize),
    ) -> GroupOutcome {
        let mut refused: Vec<(usize, String)> = Vec::new();
        let (rounds, size) = (ROUNDS as usize, group.len());
        for turn in 0..rounds * size {
            let learner = &mut group[turn % size];
            before_a_turn(self, turn as f64 / (rounds * size) as f64, learner.node);
            // (Who is refused would be again: who can have which cards does not change above the top.)
            if !stop() && refused.iter().all(|&(node, _)| node != learner.node) {
                match self.take_turn(learner, seed, threads, stop) {
                    Ok(()) => {}
                    Err(why) if turn < size => refused.push((learner.node, why.to_string())),
                    Err(why) => return GroupOutcome::Failed(why.to_string()),
                }
            }
            if stop() {
                return GroupOutcome::Stopped;
            }
        }
        GroupOutcome::All { refused }
    }

    /// About how long [`Self::aim_at`] will take for `spots`: two rounds of a few groups, timed and taken back. (Whole groups: a decision needs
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
        // (Spread over the learners, not over the groups: a large one takes the larger part of the time.)
        let mut places = (0..TIMED).map(|place| (2 * place + 1) * spots.learners() / (2 * TIMED));
        let mut next = places.next();
        let mut before = 0;
        for group in &spots.groups {
            before += group.len();
            if next.is_none_or(|place| place >= before) || started.elapsed() > TIMING || stop() {
                continue;
            }
            next = places.find(|&place| place >= before);
            timed += group.len();
            let known = self.learnt_below(group[0].node);
            let mut group: Vec<Learner> = group.iter().map(Learner::anew).collect();
            let mut round = |solver: &mut McSolver| {
                let started = Instant::now();
                // (One that is refused takes its time in the first round only.)
                group.retain_mut(|learner| solver.take_turn(learner, seed, threads, stop).is_ok());
                started.elapsed()
            };
            all += round(self) + round(self) * (ROUNDS as u32 - 1);
            self.put_back(known);
        }
        all.mul_f64(spots.learners() as f64 / timed.max(1) as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::HandSetup;
    use crate::mc::{Rng, Sampling};
    use crate::nash::EquityModel;
    use crate::tree::{SimpleRules, Sizings, TreeRules};
    use std::collections::BTreeMap;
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

    /// What two actions into the hand and below it has too few deals, in groups.
    fn unsolved(hand: &McSolver) -> Spots {
        let is_solved = |at: &usize| hand.nodes[*at].decision().unwrap().visited_enough();
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (at, node) in hand.nodes.iter().enumerate() {
            if node.decision().is_some_and(|d| d.street == 0) && node.path.len() >= 2 {
                let top = format!("{:?}", &node.path[..2]);
                groups.entry(top).or_default().push(at);
            }
        }
        let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
        groups.retain(|group| !group.iter().all(is_solved));
        let wanted = groups.iter().flatten().copied();
        let wanted = wanted.filter(|at| !is_solved(at)).collect();
        Spots::new(hand, wanted, &groups, Before::CountsLess, Asked::All)
    }

    /// The pass on one thread, stopped once `until` of it is done.
    fn pass(hand: &mut McSolver, until: f64) -> Aimed {
        let control = Control::default();
        let evs_are_from_before = "from before";
        let cancel = control.cancel.clone();
        let mut between = |_: &McSolver, progress: Progress| {
            cancel.store(progress.done >= until, Ordering::Relaxed);
        };
        let spots = unsolved(hand);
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
        let store = &decision.own.store;
        let target = store.target.iter().flat_map(|target| {
            let cells = target.edge.iter().chain(&target.edge_played);
            cells.chain([&target.low, &target.high])
        });
        let cells = store.data.iter().chain(&store.written).chain(target);
        let warm = decision.own.warm_values.iter().copied();
        let numbers = cells.map(|cell| cell.get()).chain(warm);
        let counts = [
            store.visits.load(Ordering::Relaxed),
            decision.own.warm_up.into(),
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
        let spots = unsolved(&hand);
        assert!(hand.time_to_learn(&spots, 1, 1, &Control::default().stopped()) > Duration::ZERO);
        let after = (0..hand.nodes.len())
            .filter(|&at| hand.nodes[at].decision().is_some())
            .map(|at| bits(&hand, at));
        assert!(after.eq(before));
    }
}
