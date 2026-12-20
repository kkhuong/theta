//! Memory estimates before a preflop build (was theta-api `preflop_memory.rs`; refactor phase 2): the RAM a
//! game needs, from counts of its tree. theta-api's `preflop_memory` operation counts the tree (`nash`
//! `estimate_only`, `tree_preview`) and prices it here.
//!
//! - Monte Carlo engine: the tree is counted, not built: its bytes as this program holds them, plus the
//!   lookup tables of the run ([`mc_tables_peak`]), plus the program itself ([`BASE_BYTES`]).
//! - Enumerated engine: the decisions, their actions and the end nodes are counted and priced per node
//!   ([`exact_bytes`]: strategy, regrets and the EVs of each action per hand class; reach and outcome
//!   tables per end), plus the program and its equity tables (2wh, and 3wh when three players can see a
//!   showdown): [`exact_tree`].
//!
//! The per-node prices were checked against the peak resident memory of real builds
//! (results/reports_2026-12-15/README.md). The check before a build follows GTOpen's Preflop Lab
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0, docs/using_gtopen.md, "Memory, GPU and CPU"); this is
//! theta's own code.

/// The program before any tree (code, heap, the 7-card lookup), measured: peak RSS of a heads-up
/// push/fold solve (7.5 MB) and a Monte Carlo run without postflop play (8.1 MB), 2026-12-15.
pub const BASE_BYTES: u64 = 8 << 20;
/// Equity tables of the enumerated engine as loaded (2wh: heads-up; 3wh: three-way showdowns, read
/// and expanded: a three-handed push/fold solve peaks at 227 MB against 7.5 MB heads-up).
pub const TABLE_2WH: u64 = 1 << 20;
pub const TABLE_3WH: u64 = 220 << 20;
/// Monte Carlo with postflop play: the peak is the counted tables times this (the abstraction
/// files are read whole before they are parsed; measured 1.51 to 1.55 on three trees).
pub const MC_TABLES_PEAK: f64 = 1.53;

/// Bytes of an enumerated-engine tree: per action of a decision the strategy, the CFR+ regrets
/// and the action's EV and weight per hand class (4 x 169 doubles); per end node the reach of
/// each player in it and, for a showdown, the outcome table per player (169 x outcomes doubles).
pub fn exact_bytes(actions: u64, ends_2way: u64, ends_3way: u64, ends_other: u64) -> u64 {
    let row = 169 * 8;
    let per_action = 4 * row + 64;
    // Two players: reach 2 rows, outcome tables 2 x 3 outcomes; three: 3 rows, 3 x 7 outcomes.
    let per_end2 = 2 * row + 2 * 3 * row + 256;
    let per_end3 = 3 * row + 3 * 7 * row + 384;
    let per_end_other = 2 * row + 128;
    actions * per_action + ends_2way * per_end2 + ends_3way * per_end3 + ends_other * per_end_other
}

/// An enumerated-engine game of `players` seats with `actions` actions and `ends` end nodes: its
/// tree's bytes and its equity tables' bytes. End nodes are split by how many players can see a
/// showdown there: an estimate from the seats (a third of the ends of a 3+-handed tree are
/// three-way showdowns at most).
pub fn exact_tree(actions: u64, ends: u64, players: usize) -> (u64, u64) {
    let (e3, e2) = if players >= 3 { (ends / 3, ends - ends / 3) } else { (0, ends) };
    let tables = TABLE_2WH + if players >= 3 { TABLE_3WH } else { 0 };
    (exact_bytes(actions, e2, e3, 0), tables)
}

/// The peak bytes of a Monte Carlo run's lookup tables from their counted bytes: small tables (no
/// postflop abstraction) as counted, nothing read whole beside them; larger ones times
/// [`MC_TABLES_PEAK`].
pub fn mc_tables_peak(counted: u64) -> u64 {
    if counted > 64 << 20 {
        (counted as f64 * MC_TABLES_PEAK) as u64
    } else {
        counted
    }
}

/// The RAM a build needs: the program, the tree and the tables.
pub fn needed_bytes(tree: u64, tables: u64) -> u64 {
    BASE_BYTES + tree + tables
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices() {
        assert_eq!(exact_bytes(0, 0, 0, 0), 0);
        assert!(exact_bytes(10, 0, 0, 0) == 10 * (4 * 1352 + 64));
        assert_eq!(exact_tree(10, 9, 2), (exact_bytes(10, 9, 0, 0), TABLE_2WH));
        assert_eq!(exact_tree(10, 9, 3), (exact_bytes(10, 6, 3, 0), TABLE_2WH + TABLE_3WH));
        assert_eq!(mc_tables_peak(1000), 1000);
        assert_eq!(mc_tables_peak(100 << 20), ((100u64 << 20) as f64 * 1.53) as u64);
        assert_eq!(needed_bytes(1, 2), BASE_BYTES + 3);
    }
}
