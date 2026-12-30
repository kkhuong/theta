//! theta-preflop: theta's preflop engine (was theta-core; refactor phase 2, docs/REFACTOR_2026-12.md), first
//! ported from HoldemResources Calculator 4.1.0. Preflop trees and betting rules, equity tables, Nash solvers
//! (enumerated and Monte Carlo), FGS, MTT / satellite / bubble spots, continuation and realization
//! (`realize`, was theta-realize), Play's matrix DCFR and decision grading. Hand-history parsing moved to theta-history
//! (refactor phase 4); the FGS review of imported hands takes a [`fgs::review::ReviewHand`] built above.
//!
//! The foundations live in theta-runtime, theta-cards and theta-payout (refactor phase 1); this crate re-exports
//! them under their old paths (`theta_preflop::tuning`, `crate::cards`, ...).

pub use theta_cards::{categories, eval, hands, positions, range, range_warn};
/// Cards (theta-cards). `parse_card` here is HRC's reading (the suit in lower case), as theta-core's was;
/// theta-cards' own `parse_card` is the hiros-rs reading (refactor phase 1 report).
pub mod cards {
    pub use theta_cards::cards::*;
    pub use theta_cards::cards::parse_card_hrc as parse_card;
}
pub use theta_payout::{bounty, equity, evunits, mtt, mtt_de, mttstacks, quad, satellite};
pub use theta_runtime::{compat, interrupt, jmath, resources, sysinfo, tuning};

pub mod preflop;
pub mod preflop3;
pub mod betting;
pub mod table;
/// How finely the chips of a hand are counted: hundredths, or finer where its amounts need it.
pub mod grain;
pub mod tree;
pub mod fgs;
pub mod nash;
pub(crate) mod faults;
/// The enumerated engine's three-way updates on the GPU (class `preflop.nash`; Metal with feature `gpu`).
pub mod nash_gpu;
pub mod bunching;
pub mod mc;
pub mod mc_gpu;
/// A hand, its table and its prizes in words, for the files.
pub mod named;
pub mod abstraction;
pub mod rangetools;
pub mod spot;
pub mod bubble;
pub mod continuation;
/// The data files compiled into the program (see build.rs, `write_embedded_data`).
pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_data.rs"));
}
pub mod native;
/// Play vs theta's one-street matrix DCFR (preflop blueprint, depth-limited flop; was theta-api `play/matrix.rs`).
pub mod play_matrix;
/// Grading a decision against a solve: EV loss, the equilibrium mix, verdicts (Play vs theta and My Hands; was
/// theta-api `play/review.rs`; below both services, which may not use each other).
pub mod grade;
/// Memory estimates before a preflop build: per-node prices (was theta-api `preflop_memory.rs`).
pub mod memory;
/// Rare-line marking: how often a preflop decision is reached, the 0.1 % rule, the action that led off (was theta-api `nash/rare.rs`).
pub mod rare;
/// EV, EQ and EQR of the hand classes of a preflop decision (GTO Wizard's numbers).
pub mod eqr;
/// Equity realization: exact postflop values at the flop for the Monte Carlo solver (was theta-realize).
pub mod realize;
