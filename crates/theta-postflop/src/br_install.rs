//! The exact best response written into one player's strategy, in one walk (`Game::install_best_response`).
//!
//! Against a player whose every decision is locked (`Game::lock_decisions`), the other player's best response is the answer: no iterations, nothing
//! to converge. This is the one loop (`street.rs`) with a rule of its own: the opponent plays his average, and at each of the
//! player's decisions is written the action with the highest value for each hand as a pure row (the lowest
//! action index on a tie, as `install_exploitative`), so the player's EV afterwards equals the
//! best-response value `exploitability` reports, to f32 rounding. Hands the player's own lock fixes
//! (`strategy_lock`, by mask) keep their rows and are valued by them, as `br_walk` does.
//!
//! What is written, by storage: the strategy sums (the average strategy) and the regrets (the current
//! strategy) both get the pure row, so the answer is the same whichever a reader looks at, and further
//! iterations against the same locked player stay on it (the other actions' regrets only fall). 16-bit
//! rows (`packed`) through `PackedRows::store`; last-iterate games (no sums) the regrets alone.
//!
//! Every subtree is walked (no isomorphic skipping: the caller turns `fast_iso` off).

use crate::street::measure::best_actions;
use crate::tree::ActionNode;

/// At a decision of the player: per hand the action of highest value (`action_values`), written as a pure row where no lock holds the hand; its value
/// into `hand_values` (a locked hand: that of its locked mix).
pub(super) fn write_best(decision: &mut ActionNode, action_values: &[f32], hand_values: &mut [f32]) {
    let choice = best_actions(decision, action_values, hand_values);
    let (hands, actions) = (hand_values.len(), decision.children.len());
    let lock = decision.strategy_lock().cloned();
    let held = |hand: usize| lock.as_ref().is_some_and(|lock| lock.mask[hand]);
    // The chosen action's entry: 1 in the sums; in the regrets the row's largest magnitude (at least 1), so a
    // 16-bit or 8-bit row (scaled to its largest entry) cannot round it to 0 beside a held hand's large regrets.
    let put = |row: &mut [f32]| {
        let top = row.iter().fold(1.0f32, |most, number| most.max(number.abs()));
        for hand in (0..hands).filter(|&hand| !held(hand)) {
            for action in 0..actions {
                row[action * hands + hand] = if action == choice[hand] { top } else { 0.0 };
            }
        }
    };
    let put_sums = |row: &mut [f32]| {
        for hand in (0..hands).filter(|&hand| !held(hand)) {
            for action in 0..actions {
                row[action * hands + hand] = if action == choice[hand] { 1.0 } else { 0.0 };
            }
        }
    };
    match decision.packed.as_deref_mut() {
        Some(packed) => {
            let (mut regrets, mut sums) = (vec![0f32; actions * hands], vec![0f32; actions * hands]);
            packed.load_regrets(&mut regrets);
            put(&mut regrets);
            packed.store_regrets(&regrets, hands);
            // Sums where the body holds them (`store_strat` stores nothing otherwise; the regrets then stand for them).
            packed.load_strat(&mut sums);
            put_sums(&mut sums);
            packed.store_strat(&sums);
        }
        None => {
            if decision.regrets.len() == actions * hands {
                put(&mut decision.regrets);
            }
            if decision.strat_sum.len() == actions * hands {
                put_sums(&mut decision.strat_sum);
            }
        }
    }
}
