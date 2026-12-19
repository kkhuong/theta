//! The tracked decisions of the settled-root check (crate::settle) on an open spot and their range-weighted
//! frequencies, read at every exploitability check of `run_solver_loop`.

use super::{row, NodeKind, Spot};

/// The decisions of the settled-root check that the spot has (crate::settle::DECISIONS: the root and the
/// in-position player's first decision after a check).
pub(super) fn tracked_decisions(spot: &mut Spot) -> Vec<String> {
    crate::settle::DECISIONS.iter().filter(|p| matches!(spot.node(p), Ok(NodeKind::Decision { .. }))).map(|p| p.to_string()).collect()
}

/// The range-weighted action frequencies of the decision at `path` now (theta_postflop::settle::range_frequencies;
/// empty when they cannot be read).
pub(super) fn decision_frequencies(spot: &mut Spot, path: &str) -> Vec<f64> {
    let Ok(NodeKind::Decision { player, .. }) = spot.node(path) else { return vec![] };
    let (Ok(rows), Some(range)) = (spot.strategy(path), row(&spot.range(player, path), 0)) else { return vec![] };
    let strategy: Vec<f32> = rows.iter().flat_map(|r| r.iter().map(|&x| x as f32)).collect();
    let range: Vec<f32> = range.iter().map(|&x| x as f32).collect();
    theta_postflop::settle::range_frequencies(&strategy, &range)
}
