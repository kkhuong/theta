//! The settings a spot's tree is built or counted from, in one place: a solve, its time estimate and a report's memory plan
//! must count the same tree.

use super::*;

/// What [`set_up_tree`] settled: the board as set, and whether the build is the suit-isomorphic one.
pub(super) struct TreeSetup {
    pub board: String,
    pub isomorphic: bool,
}

/// Every setting the tree of `a` is built (or counted) from, in a fresh engine.
pub(super) fn set_up_tree(e: &mut Engine, a: &SolveArgs, fast: bool) -> Result<TreeSetup, String> {
    let board = match &a.inputs {
        None => configure(e, a)?,
        Some(i) => {
            configure_run(e, a)?;
            let (tree, ranges) = i.tree()?;
            let board = tree.board.iter().map(|&c| theta_postflop::cards::card_str(c)).collect();
            e.set_tree_inputs(tree, ranges);
            board
        }
    };
    // theta's kernel builds the suit-isomorphic tree (the Pio algorithms need the full one).
    let isomorphic = fast && a.isomorphic.unwrap_or(true);
    e.set_isomorphic_build(isomorphic);
    // Dead-card rivers: as the device asked for allows, or as the save being opened has them (its rows only fit that
    // tree; a kernel that does not take them builds them out when it starts, so the estimate counts that tree). With
    // bunching (on by default where the folds are known) and for a player model put on afterwards (`storage::After`) the
    // tree is built without the merge at once: both build the rivers out beside the merged tree, the two held at the same time.
    let bunching = a.bunching.as_ref().is_some_and(|b| !matches!(bunching::method(b), Ok(None)));
    let merges = device::merges_dead_rivers(&device::requested_device(a.device.as_deref())) && storage::after() == storage::After::Any && !bunching;
    e.set_dead_rivers(Some(a.dead_rivers.unwrap_or(merges)));
    e.set_unmerged_estimate(!merges);
    e.set_defer_v4_payload(fast);
    if a.inputs.is_some() {
        e.check_deals(&bunching::folded_hands(a.bunching.as_ref())?)?;
        return Ok(TreeSetup { board, isomorphic });
    }
    // Whole chips would move a size (75% of a 10-chip pot is 7.5): bet in hundredths instead.
    if !rounding_warnings(a)?.is_empty() {
        e.set_chip_unit(crate::defaults::now().fine_chip_unit);
    }
    apply_caps(e, a);
    runout::apply(e, a)?;
    // Every way in (a solve, an estimate, a model's memory) refuses a spot no hands can be dealt in, by the cards alone: before the
    // folds are measured, exact is tried or a table is counted.
    e.check_deals(&bunching::folded_hands(a.bunching.as_ref())?)?;
    Ok(TreeSetup { board, isomorphic })
}

/// What a player model on every decision of `player` (0 OOP, 1 IP) adds to the full tree of the solve `args`, counted
/// without building it (theta-postflop `estimate::model_lock_bytes`).
pub fn model_lock_bytes(
    args: &Value,
    player: usize,
) -> Result<theta_postflop::estimate::ModelLockBytes, String> {
    let a: SolveArgs = crate::parse(args)?;
    let mut e = Engine::new();
    set_up_tree(&mut e, &a, true)?;
    let est = e.estimate(1, 1.0)?;
    Ok(theta_postflop::estimate::model_lock_bytes(
        &est.count, est.hands, player,
    ))
}
