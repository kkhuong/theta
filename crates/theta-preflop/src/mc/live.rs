//! The Monte Carlo side of a live session (theta-api `nash/live/mc.rs` keeps the session itself:
//! registry, channels, autosave, files and JSON; refactor phase 2 moved this part here).
//!
//! A live session keeps a hand in memory instead of reading it from its working file and writing it
//! again for every operation, under the rule that the hand between two runs is as it would be read
//! back from that file ([`read_back`]), and that a look at the hand while it is sampled (between
//! two chunks of deals) is undone afterwards ([`look`]), so the run goes on as it would have
//! without it.

use theta_runtime::error::Error;
use super::{McSolver, NodeKind};

/// The hand as it is read back from the file it was just written to (`Save::of_solver`, then
/// `Save::solver`), without the file: every number in single precision, locks put back in their
/// order, and no deals counted.
pub fn read_back(solver: &mut McSolver) -> Result<(), Error> {
    solver.round_as_saved()?;
    // The flags the builder gives a decision (which a pruned decision may have kept) are not in
    // the file; nor is the room a changed tree kept for nodes and actions.
    solver.relink();
    solver.nodes.shrink_to_fit();
    for node in &mut solver.nodes {
        node.edge.shrink_to_fit();
        node.path.shrink_to_fit();
        if let NodeKind::Decision(decision) = &mut node.kind {
            decision.children.shrink_to_fit();
        }
    }
    solver.restart_count();
    // Nor are the deals before a restart of the count (a file has none).
    solver.warm_up = 0;
    // Nor is where they were dealt: the next run decides its device anew, and a look at the hand names none.
    solver.forget_device();
    Ok(())
}

/// The deals the hand has seen: those through its first decision.
pub fn deals(solver: &McSolver) -> u64 {
    solver.nodes.iter().find_map(|node| node.decision()).map_or(0, |decision| decision.visits())
}

/// A look at the hand in the middle of a run (a view, a write): `f` sees the hand, and what
/// showing or saving it changes besides (the counters a node writes out) is put back afterwards
/// ([`McSolver::counters`], [`McSolver::put_counters`]).
pub fn look<R>(solver: &McSolver, read: impl FnOnce(&McSolver) -> R) -> R {
    let kept = solver.counters();
    let out = read(solver);
    solver.put_counters(&kept);
    out
}
