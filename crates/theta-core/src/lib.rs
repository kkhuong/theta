//! Core poker primitives ported from HoldemResources Calculator 4.1.0.
//!
//! Refactor phase 1: the foundations moved to theta-runtime, theta-cards and theta-payout; theta-core re-exports
//! them under their old paths (`theta_core::tuning`, `crate::cards`, ...) until phase 2 renames this crate.

pub use theta_runtime::{compat, interrupt, jmath, resources, sysinfo, tuning};

pub mod cards;
pub mod eval;
pub mod hands;
pub mod range;
pub mod range_warn;
pub mod equity;
pub mod preflop;
pub mod preflop3;
pub mod betting;
pub mod quad;
pub mod mtt;
pub mod mtt_de;
pub mod mttstacks;
pub mod tree;
pub mod fgs;
pub mod nash;
pub mod mc;
pub mod abstraction;
pub mod history;
pub mod rangetools;
pub mod spot;
pub mod bubble;
pub mod satellite;
pub mod continuation;
/// The data files compiled into the program (see build.rs, `write_embedded_data`).
pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_data.rs"));
}
pub mod native;
pub mod categories;
