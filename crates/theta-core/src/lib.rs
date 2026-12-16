//! Core poker primitives ported from HoldemResources Calculator 4.1.0.
//!
//! Refactor phase 1: the foundations moved to theta-runtime, theta-cards and theta-payout; theta-core re-exports
//! them under their old paths (`theta_core::tuning`, `crate::cards`, ...) until phase 2 renames this crate.

pub use theta_cards::{categories, eval, hands, range, range_warn};
/// Cards (theta-cards). `parse_card` here is HRC's reading (the suit in lower case), as theta-core's was;
/// theta-cards' own `parse_card` is the hiros-rs reading (refactor phase 1 report).
pub mod cards {
    pub use theta_cards::cards::*;
    pub use theta_cards::cards::parse_card_hrc as parse_card;
}
pub use theta_payout::{bounty, equity, mtt, mtt_de, mttstacks, quad, satellite};
pub use theta_runtime::{compat, interrupt, jmath, resources, sysinfo, tuning};

pub mod preflop;
pub mod preflop3;
pub mod betting;
pub mod tree;
pub mod fgs;
pub mod nash;
pub mod mc;
pub mod abstraction;
pub mod history;
pub mod rangetools;
pub mod spot;
pub mod bubble;
pub mod continuation;
/// The data files compiled into the program (see build.rs, `write_embedded_data`).
pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_data.rs"));
}
pub mod native;
