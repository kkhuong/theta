//! The tracked decisions of the settled-root check (crate::settle) on an open spot and their range-weighted
//! frequencies, read at every exploitability check of `run_solver_loop`.

use super::{row, NodeKind, Spot};

/// The decisions of the settled-root check that the spot has (crate::settle::DECISIONS: the root and the
/// in-position player's first decision after a check). `early` (the early policy, the app's Sims solves): also the
/// decisions one step after each of those (the answers to the first bets: what the Sims screen shows first), in
/// tree order, at most [`EARLY_MAX`] in all.
pub(super) fn tracked_decisions(spot: &mut Spot, early: bool) -> Vec<String> {
    let is_decision = |spot: &mut Spot, p: &str| matches!(spot.node(p), Ok(NodeKind::Decision { .. }));
    let first: Vec<String> = crate::settle::DECISIONS.iter().filter(|p| is_decision(spot, p)).map(|p| p.to_string()).collect();
    if !early {
        return first;
    }
    let mut out = first.clone();
    for p in &first {
        for c in spot.children(p).unwrap_or_default() {
            let child = format!("{p}:{c}");
            if out.len() < EARLY_MAX && !out.contains(&child) && is_decision(spot, &child) {
                out.push(child);
            }
        }
    }
    out
}

/// The early policy reads at most this many decisions at a check (a wide bet menu has a few more nodes there).
pub(super) const EARLY_MAX: usize = 12;

/// The range-weighted action frequencies of the decision at `path` now (theta_postflop::settle::range_frequencies;
/// empty when they cannot be read).
pub(super) fn decision_frequencies(spot: &mut Spot, path: &str) -> Vec<f64> {
    let Ok(NodeKind::Decision { player, .. }) = spot.node(path) else { return vec![] };
    let (Ok(rows), Some(range)) = (spot.strategy(path), row(&spot.range(player, path), 0)) else { return vec![] };
    let strategy: Vec<f32> = rows.iter().flat_map(|r| r.iter().map(|&x| x as f32)).collect();
    let range: Vec<f32> = range.iter().map(|&x| x as f32).collect();
    theta_postflop::settle::range_frequencies(&strategy, &range)
}
