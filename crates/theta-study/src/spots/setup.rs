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
    e.set_pio_rounding(!fast);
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

/// What a solve only runs with: threads, and which of Pio's algorithms.
fn configure_run(e: &mut Engine, a: &SolveArgs) -> Result<(), String> {
    // Pio's walks run on UPI's threads; theta's kernel on its own pool (engine.rs), each with the
    // threads tuned for it unless the call gives `threads`.
    let fast = a.algorithm.as_deref().is_none_or(|x| x == "theta");
    let w = if fast { theta_preflop::tuning::Workload::Postflop } else { theta_preflop::tuning::Workload::Pio };
    let threads = theta_preflop::resources::resolve_threads_for(w, a.threads.unwrap_or(0) as usize);
    e.cmd(&format!("set_threads {threads}"))?;
    if let Some(alg) = a.algorithm.as_deref().filter(|x| *x != "theta") {
        e.cmd(&format!("set_algorithm {alg}"))?;
    }
    Ok(())
}

pub(super) fn configure(e: &mut Engine, a: &SolveArgs) -> Result<String, String> {
    configure_run(e, a)?;
    let fast = a.algorithm.as_deref().is_none_or(|x| x == "theta");
    let board: String = a.board.split_whitespace().collect::<Vec<_>>().join("");
    e.cmd(&format!("set_board {board}")).map_err(|m| faults::board(&a.board, &m))?;
    let cards = board.len() / 2;
    set_range(e, "OOP", &a.oop_range)?;
    set_range(e, "IP", &a.ip_range)?;
    e.cmd(&format!("set_pot 0 0 {}", a.pot))?;
    // UPI's set_eff_stack reads whole chips (`%lld`: 97.5 is 97), 65,535 at most (13 big blinds of 5,000: until 2026-12-26 more was refused). theta's kernel builds the exact stack, so a 97.5bb
    // stack's all-in is 97.5 (before 2026-12-22: 97, silently, a smaller SPR); Pio's walks keep UPI's whole chips
    // (and the solve warns: `tree_stack_of`).
    if fast {
        e.set_eff_stack_exact(a.stack);
    } else {
        e.cmd(&format!("set_eff_stack {}", a.stack))?;
    }
    for line in bet_commands(&a.bets, cards)? {
        e.cmd(&line)?;
    }
    // A bet and max_raises_per_street raises: Pio's cap counts the bet.
    let cap = a.cap.or(a.caps.as_ref().and_then(|c| c.max_raises_per_street).map(|r| r + 1)).unwrap_or(crate::defaults::now().cap);
    e.cmd(&format!("set_cap {cap}"))?;
    if let Some(t) = a.allin_threshold {
        e.cmd(&format!("set_allin_threshold {t}"))?;
    }
    e.set_pio_rounding(a.algorithm.as_deref().is_some_and(|x| x != "theta"));
    allin_commit(&a.allin_commit)?; // checked here; set with the caps (apply_caps)
    if a.chip_unit.is_some_and(|u| !(u > 0.0 && u.is_finite())) {
        return Err("chip_unit: a positive number of chips".into());
    }
    if let Some(u) = a.chip_unit.filter(|u| resolved::too_fine(*u)) {
        return Err(resolved::least_unit(u));
    }
    Ok(board)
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
