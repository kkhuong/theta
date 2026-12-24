//! The settings a spot's tree is built or counted from, in one place: a solve, its time estimate and a report's memory plan
//! must count the same tree.

use super::*;

/// Every setting of a spot before `build_tree`, in a fresh engine. Returns the board as set.
pub(super) fn configure(e: &mut Engine, a: &SolveArgs) -> Result<String, String> {
    // Pio's walks run on UPI's threads; theta's kernel on its own pool (engine.rs), each with the
    // threads tuned for it unless the call gives `threads`.
    let fast = a.algorithm.as_deref().is_none_or(|x| x == "theta");
    let w = if fast { theta_preflop::tuning::Workload::Postflop } else { theta_preflop::tuning::Workload::Pio };
    let threads = theta_preflop::resources::resolve_threads_for(w, a.threads.unwrap_or(0) as usize);
    e.cmd(&format!("set_threads {threads}"))?;
    let board: String = a.board.split_whitespace().collect::<Vec<_>>().join("");
    e.cmd(&format!("set_board {board}")).map_err(|m| format!("board \"{}\": {m}", a.board))?;
    let cards = board.len() / 2;
    set_range(e, "OOP", &a.oop_range)?;
    set_range(e, "IP", &a.ip_range)?;
    e.cmd(&format!("set_pot 0 0 {}", a.pot))?;
    e.cmd(&format!("set_eff_stack {}", a.stack))?;
    // UPI's set_eff_stack reads whole chips (`%lld`: 97.5 is 97). theta's kernel builds the exact stack, so a 97.5bb
    // stack's all-in is 97.5 (before 2026-12-22: 97, silently, a smaller SPR); Pio's walks keep UPI's whole chips
    // (and the solve warns: `tree_stack_of`).
    if fast {
        e.set_eff_stack_exact(a.stack);
    }
    for line in bet_commands(&a.bets, cards)? {
        e.cmd(&line)?;
    }
    // A bet and max_raises_per_street raises: Pio's cap counts the bet.
    if let Some(c) = a.cap.or(a.caps.as_ref().and_then(|c| c.max_raises_per_street).map(|r| r + 1)) {
        e.cmd(&format!("set_cap {c}"))?;
    }
    if let Some(t) = a.allin_threshold {
        e.cmd(&format!("set_allin_threshold {t}"))?;
    }
    allin_commit(&a.allin_commit)?; // checked here; set with the caps (apply_caps)
    if a.chip_unit.is_some_and(|u| !(u > 0.0 && u.is_finite())) {
        return Err("chip_unit: a positive number of chips".into());
    }
    if let Some(alg) = a.algorithm.as_deref().filter(|x| *x != "theta") {
        e.cmd(&format!("set_algorithm {alg}"))?;
    }
    Ok(board)
}

/// What [`set_up_tree`] settled: the board as set, and whether the build is the suit-isomorphic one.
pub(super) struct TreeSetup {
    pub board: String,
    pub isomorphic: bool,
}

/// Every setting the tree of `a` is built (or counted) from, in a fresh engine.
pub(super) fn set_up_tree(e: &mut Engine, a: &SolveArgs, fast: bool) -> Result<TreeSetup, String> {
    let board = configure(e, a)?;
    // theta's kernel builds the suit-isomorphic tree (the Pio algorithms need the full one).
    let isomorphic = fast && a.isomorphic.unwrap_or(true);
    e.set_isomorphic_build(isomorphic);
    // Dead-card rivers: as the device asked for allows, or as the save being opened has them (its rows only fit that
    // tree; a kernel that does not take them builds them out when it starts, so the estimate counts that tree. So do
    // bunching and a player model put on afterwards (`storage::After`), which build them out too).
    let merges = device::merges_dead_rivers(&device::requested_device(a.device.as_deref()));
    e.set_dead_rivers(Some(a.dead_rivers.unwrap_or(merges)));
    e.set_unmerged_estimate(
        !merges
            || a.bunching.as_ref().is_some_and(|b| bunching::method(b).is_ok_and(|m| m.is_some()))
            || storage::after() != storage::After::Any,
    );
    e.set_defer_v4_payload(fast);
    // Whole chips would move a size (75% of a 10-chip pot is 7.5): bet in hundredths instead.
    if !rounding_warnings(a)?.is_empty() {
        e.set_chip_unit(0.01);
    }
    apply_caps(e, a);
    runout::apply(e, a)?;
    // Every way in (a solve, an estimate, a model's memory) refuses a spot no hands can be dealt in.
    e.check_deals(None)?;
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
