//! Lines the solution never plays (was theta-api `nash/rare.rs`; refactor phase 2): how often the
//! hands reach a preflop decision, and a decision reached less than [`RARE`] (0.1 %) of the time is
//! marked ([`Mark`]), with the action that led off the solution. theta-api writes the result into the
//! `nash` / `load` JSON (`reached`, `mark`, `led_off`, `study`).
//!
//! The Monte Carlo solver works on a spot in proportion to how often hands reach it. Behind an action
//! the solution almost never takes a decision gets too few deals to be solved, and two solves can
//! disagree completely. With enough deals (aimed at it, [`RarePass`]) it is solved, but against ranges
//! that hardly ever come: the right answer to them, no proof of what they should be.
//!
//! How often a decision is reached: the product over the players of the share of their hands that
//! take every action of theirs on the way (hand classes weighted by their combos; card removal
//! between the players is left out). The idea and the 0.1 % line come from GTOpen
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0, docs/using_gtopen.md); this is theta's own code.

use crate::betting::format_path;
use crate::hands::{class_weight, NUM_CLASSES, NUM_COMBOS};
use std::collections::HashMap;

/// A decision reached less often than this is marked ([`Mark`]).
pub const RARE: f64 = 0.001;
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

/// What there is to say of a rare decision. [`Mark::of`] decides it, and nothing else does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// Too few deals came by, or nobody gets there: its numbers are not a strategy.
    NotSolvedYet,
    /// Solved, for ranges that hardly ever get there.
    RareLine,
}

/// What a mark means where nobody gets to the decision: in a sampled, an enumerated and a postflop solve alike.
pub const NOBODY_GETS_HERE: &str = "Nobody gets here, so there is nothing to solve it against: the numbers here are not a strategy.";
/// What [`Mark::RareLine`] means where the solver looks at every hand (enumerated, postflop).
pub const FOR_UNLIKELY_RANGES: &str = "This spot is solved, but for ranges that hardly ever get here: another solve can have other ranges on the way, and then another answer.";

impl Mark {
    /// The mark of a decision the hand comes to `reached` of the time; None: it is no rare one. Where nobody gets there is nothing to solve it against,
    /// whatever `solved` says.
    pub fn of(reached: f64, solved: bool) -> Option<Mark> {
        match (reached < RARE, solved && reached > 0.0) {
            (false, _) => None,
            (true, false) => Some(Mark::NotSolvedYet),
            (true, true) => Some(Mark::RareLine),
        }
    }
}

/// What the last pass over the rare spots of a hand did: kept with the hand and in its file.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RarePass {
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

/// One step of a line: the decision, the action taken there, its actor and the action's
/// strategy per hand class.
#[derive(Clone, Debug)]
pub struct Step {
    pub parent: usize,
    pub actor: usize,
    pub label: String,
    pub strategy: Vec<f64>,
}

/// The step where a line left the solution: before it the line was reached at least [`RARE`] of
/// the time, after it less.
#[derive(Clone, Debug, PartialEq)]
pub struct LedOff {
    pub actor: usize,
    pub label: String,
    /// The decision (the step's `parent`).
    pub at: usize,
    /// The action's frequency among the actor's hands that reach that decision.
    pub frequency: f64,
}

/// How often a line is reached and where it left the solution.
#[derive(Clone, Debug, PartialEq)]
pub struct LineReach {
    pub reached: f64,
    pub led_off: Option<LedOff>,
}

impl LineReach {
    /// The mark of the decision at the end of the line; None: it is no rare one. `solved`: enough deals came by
    /// ([`crate::mc::Decision::visited_enough`]; always in the enumerated engine, which counts every deal). Where nobody gets there is nothing
    /// to solve it against, whatever the count.
    pub fn mark(&self, solved: bool) -> Option<Mark> {
        Mark::of(self.reached, solved)
    }
}

/// "<0.1%" below [`RARE`], else the share with one decimal.
pub fn reached_text(p: f64) -> String {
    if p < RARE { "<0.1%".into() } else { format!("{:.1}%", p * 100.0) }
}

/// A player's range, by hand class, once its hands have taken an action as often as `strategy` says.
pub fn play_on(range: &mut [f64], strategy: &[f64]) {
    range.iter_mut().zip(strategy).for_each(|(r, s)| *r *= s);
}

/// The share of all hands that a range by hand class holds.
pub fn share_of_all_hands(range: &[f64]) -> f64 {
    (0..NUM_CLASSES).map(|class| range[class] * f64::from(class_weight(class))).sum::<f64>() / NUM_COMBOS as f64
}

/// How often `players` players' hands reach the end of `steps` (from the root), and the step that
/// led off the solution.
pub fn line_reach(steps: &[Step], players: usize) -> LineReach {
    let mut reach = vec![vec![1.0f64; NUM_CLASSES]; players];
    let mut p = 1.0;
    let mut led: Option<LedOff> = None;
    for s in steps {
        let before = p;
        // The action's frequency among the hands that reach this decision.
        let m0 = share_of_all_hands(&reach[s.actor]);
        play_on(&mut reach[s.actor], &s.strategy);
        let m1 = share_of_all_hands(&reach[s.actor]);
        p = reach.iter().map(|r| share_of_all_hands(r)).product();
        if led.is_none() && before >= RARE && p < RARE {
            led = Some(LedOff { actor: s.actor, label: s.label.clone(), at: s.parent, frequency: if m0 > 0.0 { m1 / m0 } else { 0.0 } });
        }
    }
    LineReach { reached: p, led_off: led }
}

/// An edge as a step's label: the action without the path's brackets.
pub fn step_label(edge: &[crate::betting::Action]) -> String {
    let edge = format_path(edge);
    edge.trim_start_matches('[').trim_end_matches(']').to_string()
}

/// The decisions of the enumerated engine's tree by their path.
pub fn exact_decisions(solver: &crate::nash::Solver) -> HashMap<String, usize> {
    let mut by_path: HashMap<String, usize> = HashMap::new();
    for (i, n) in solver.nodes.iter().enumerate() {
        if n.decision().is_some() {
            by_path.insert(n.path_string(), i);
        }
    }
    by_path
}

/// The line from the root to decision `at` of the enumerated engine.
pub fn exact_line(solver: &crate::nash::Solver, at: usize) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut i = at;
    while let Some((parent, k)) = solver.nodes[i].parent {
        let d = solver.nodes[parent].decision().expect("a parent decides");
        steps.push(Step { parent, actor: d.actor, label: step_label(&solver.nodes[i].edge), strategy: d.strategy[k].to_vec() });
        i = parent;
    }
    steps.reverse();
    steps
}

/// The lines of the Monte Carlo engine's preflop decisions, when they are by hand class (a whole
/// hand; a postflop calculation has no preflop decision).
pub struct McLines<'a> {
    solver: &'a crate::mc::McSolver,
    parents: Vec<Option<usize>>,
    /// The preflop decisions by their path.
    pub decisions: HashMap<String, usize>,
}

impl<'a> McLines<'a> {
    /// `None` when the solver's decisions are not by hand class (a subtree, buckets).
    pub fn new(solver: &'a crate::mc::McSolver) -> Option<McLines<'a>> {
        use crate::mc::NodeKind;
        if solver.subtree().is_some() || !solver.buckets_are_classes(0) {
            return None;
        }
        let parents = solver.parents();
        let mut decisions: HashMap<String, usize> = HashMap::new();
        for (i, n) in solver.nodes.iter().enumerate() {
            if matches!(&n.kind, NodeKind::Decision(d) if d.street == 0) {
                decisions.insert(n.path_string(), i);
            }
        }
        Some(McLines { solver, parents, decisions })
    }

    /// The line from the root to decision `at`; `None` when a decision on the way is not by hand
    /// class (no line of this tree can be marked then).
    pub fn line(&self, at: usize) -> Option<Vec<Step>> {
        let (solver, way) = (self.solver, self.way(at));
        let step = |(parent, action): (usize, usize)| {
            let d = solver.nodes[parent].decision()?;
            Some(Step { parent, actor: d.actor, label: step_label(&solver.nodes[d.children[action]].edge), strategy: solver.action_strategy(parent, action) })
        };
        if !self.by_class(&way) {
            return None;
        }
        way.into_iter().map(step).collect()
    }

    /// [`crate::mc::McSolver::line_to`] decision `at`.
    pub fn way(&self, at: usize) -> Vec<(usize, usize)> {
        self.solver.line_by(&self.parents, at)
    }

    /// The range the player to act has at decision `at`, every hand where its line is not by hand class. ([`crate::mc::McSolver::reach_classes`]
    /// for one decision; here the parents are known, for all of them.)
    pub fn range_at(&self, at: usize) -> Vec<f64> {
        match self.solver.nodes[at].decision() {
            Some(d) if self.by_class(&self.way(at)) => self.solver.reach_along(&self.way(at), d.actor),
            _ => vec![1.0; NUM_CLASSES],
        }
    }

    fn by_class(&self, way: &[(usize, usize)]) -> bool {
        way.iter().all(|&(at, _)| self.solver.nodes[at].decision().is_some_and(|d| d.buckets() == NUM_CLASSES))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_frequency_and_the_action_that_led_off() {
        // Two players: the first raises with AA only (6/1326 = 0.45 %), the second then calls half
        // of that range. 0.45 % x 50 % = 0.23 %: reached. A further raise by the first player that
        // AA takes 10 % of the time: 0.023 %: not a strategy.
        let only_aa = |w: f64| {
            let mut s = vec![0.0; NUM_CLASSES];
            s[crate::hands::class_index("AA").unwrap()] = w;
            s
        };
        let steps = vec![
            Step { parent: 0, actor: 0, label: "R300".into(), strategy: only_aa(1.0) },
            Step { parent: 1, actor: 1, label: "R900".into(), strategy: vec![0.5; NUM_CLASSES] },
        ];
        let r = line_reach(&steps, 2);
        assert!((r.reached - 6.0 / 1326.0 * 0.5).abs() < 1e-12);
        assert_eq!(reached_text(r.reached), "0.2%");
        assert_eq!((r.mark(false), r.mark(true)), (None, None), "no rare line, however few deals");
        assert_eq!(r.led_off, None);
        let mut deeper = steps;
        deeper.push(Step { parent: 2, actor: 0, label: "R2500".into(), strategy: only_aa(0.1) });
        let r = line_reach(&deeper, 2);
        assert_eq!((r.mark(false), r.mark(true)), (Some(Mark::NotSolvedYet), Some(Mark::RareLine)));
        assert_eq!(reached_text(r.reached), "<0.1%");
        let l = r.led_off.unwrap();
        assert_eq!((l.actor, l.label.as_str(), l.at), (0, "R2500", 2));
        assert!((l.frequency - 0.1).abs() < 1e-12, "AA takes it 10 % of the time");
        assert_eq!(reached_text(0.000999), "<0.1%");
        assert_eq!(reached_text(0.001), "0.1%");
    }
}
