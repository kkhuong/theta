//! The rare spots of a solved hand that deals are to be aimed at: decisions marked [`Mark::NotSolvedYet`], one or all of them.
//! The solver then deals to them ([`theta_preflop::mc::aimed`]).
//!
//! Below a rare decision every decision is rare: a *family*, from its top down. Its decisions learn together, the solved ones too. No common
//! decision is among them, so the solve's own strategies stay as they are.

pub mod lines;

use lines::{line_reach, Mark, McLines};
use std::collections::HashSet;
use theta_preflop::mc::aimed::{Asked, Before, Spots};
use theta_preflop::mc::McSolver;
use theta_runtime::error::Error;

/// A decision the solution hardly ever gets to.
struct Rare {
    node: usize,
    mark: Mark,
    /// The decisions above it, from the root down.
    above: Vec<usize>,
}

impl Rare {
    fn is_unsolved(&self) -> bool {
        self.mark == Mark::NotSolvedYet
    }
}

/// What to aim at for decision `to`. To solve are the decisions marked as not solved yet on the way to it, and `to` if it is one or has hands
/// without a strategy. (Then a common decision can be dealt to, alone: somebody asked for just that.) With them learn the other rare
/// ones on the way, and those below `to`, whose answers it plays against. An error for a calculation without decisions before the flop.
pub fn at(solver: &McSolver, to: usize) -> Result<Spots, Error> {
    let rare = rare_decisions(solver)?;
    let line = solver.nodes.line_to(to);
    let on_the_way = |at: usize| at == to || line.iter().any(|&(above, _)| above == at);
    let unsolved = rare.iter().filter(|rare| rare.is_unsolved());
    let mut wanted: HashSet<usize> = unsolved
        .map(|rare| rare.node)
        .filter(|&at| on_the_way(at))
        .collect();
    if leaves_hands_out(solver, to) {
        wanted.insert(to);
    }
    let (family, before) = if rare.iter().any(|rare| rare.node == to) {
        let learns = |rare: &&Rare| on_the_way(rare.node) || rare.above.contains(&to);
        let family = rare.iter().filter(learns).map(|rare| rare.node).collect();
        (family, Before::CountsLess)
    } else {
        (vec![to], Before::CountsInFull)
    };
    let families = if wanted.is_empty() {
        Vec::new()
    } else {
        vec![family]
    };
    Ok(Spots::new(solver, wanted, &families, before, Asked::One))
}

/// Every decision marked as not solved yet, and the families they are in.
pub fn all(solver: &McSolver) -> Result<Spots, Error> {
    let rare = rare_decisions(solver)?;
    let is_rare: HashSet<usize> = rare.iter().map(|rare| rare.node).collect();
    let top_of = |rare: &Rare| {
        let first = rare.above.iter().find(|above| is_rare.contains(above));
        first.copied().unwrap_or(rare.node)
    };
    let mut tops: Vec<usize> = Vec::new();
    for top in rare.iter().filter(|rare| rare.is_unsolved()).map(top_of) {
        if !tops.contains(&top) {
            tops.push(top);
        }
    }
    let family = |&top: &usize| {
        let members = rare.iter().filter(|rare| top_of(rare) == top);
        members.map(|rare| rare.node).collect()
    };
    let families: Vec<Vec<usize>> = tops.iter().map(family).collect();
    let unsolved = rare.iter().filter(|rare| rare.is_unsolved());
    let wanted = unsolved.map(|rare| rare.node).collect();
    Ok(Spots::new(
        solver,
        wanted,
        &families,
        Before::CountsLess,
        Asked::All,
    ))
}

/// Whether a decision before the flop has no strategy for a hand that gets there.
fn leaves_hands_out(solver: &McSolver, at: usize) -> bool {
    let Some(d) = solver.nodes[at].decision().filter(|d| d.street == 0) else {
        return false;
    };
    let reach = solver.reach_classes(at, d.actor);
    reach
        .iter()
        .enumerate()
        .any(|(hand, &weight)| weight > 0.0 && !d.solved(hand))
}

/// The rare decisions, the fewest actions into the hand first: so each one comes after those above it.
fn rare_decisions(solver: &McSolver) -> Result<Vec<Rare>, Error> {
    let lines = McLines::new(solver)
        .ok_or("rare spots are decisions before the flop: this calculation starts after it")?;
    let players = solver.setup.players();
    let mut before_the_flop: Vec<usize> = lines.decisions.values().copied().collect();
    before_the_flop.sort_by_key(|&at| (solver.nodes[at].path.len(), at));
    let rare = before_the_flop.into_iter().filter_map(|at| {
        let solved = solver.nodes[at].decision()?.visited_enough();
        let mark = line_reach(&lines.line(at)?, players).mark(solved)?;
        let above = lines.way(at).into_iter().map(|(above, _)| above).collect();
        Some(Rare {
            node: at,
            mark,
            above,
        })
    });
    Ok(rare.collect())
}
