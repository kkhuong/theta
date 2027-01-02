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
pub(super) fn write_best(a: &mut ActionNode, action_values: &[f32], hand_values: &mut [f32]) {
    let choice = best_actions(a, action_values, hand_values);
    let (n, k) = (hand_values.len(), a.children.len());
    let lock = a.strategy_lock().cloned();
    let held = |h: usize| lock.as_ref().is_some_and(|l| l.mask[h]);
    // The chosen action's entry: 1 in the sums; in the regrets the row's largest magnitude (at least 1), so a
    // 16-bit or 8-bit row (scaled to its largest entry) cannot round it to 0 beside a held hand's large regrets.
    let put = |row: &mut [f32]| {
        let top = row.iter().fold(1.0f32, |m, x| m.max(x.abs()));
        for h in (0..n).filter(|&h| !held(h)) {
            for i in 0..k {
                row[i * n + h] = if i == choice[h] { top } else { 0.0 };
            }
        }
    };
    let put_sums = |row: &mut [f32]| {
        for h in (0..n).filter(|&h| !held(h)) {
            for i in 0..k {
                row[i * n + h] = if i == choice[h] { 1.0 } else { 0.0 };
            }
        }
    };
    match a.packed.as_deref_mut() {
        Some(pk) => {
            let (mut r, mut s) = (vec![0f32; k * n], vec![0f32; k * n]);
            pk.load_regrets(&mut r);
            put(&mut r);
            pk.store_regrets(&r, n);
            // Sums where the body holds them (`store_strat` stores nothing otherwise; the regrets then stand for them).
            pk.load_strat(&mut s);
            put_sums(&mut s);
            pk.store_strat(&s);
        }
        None => {
            if a.regrets.len() == k * n {
                put(&mut a.regrets);
            }
            if a.strat_sum.len() == k * n {
                put_sums(&mut a.strat_sum);
            }
        }
    }
}
