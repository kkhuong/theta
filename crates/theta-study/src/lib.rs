#![recursion_limit = "256"]
//! theta-study: the study services (layer 3, docs/ARCHITECTURE.md; refactor phase 4 moved them out of
//! theta-api). They depend on the engines, the compatibility crates, theta-library and theta-runtime, never on
//! theta-api or theta-play; theta-api's operations name them, list their schemas and wrap their results. The
//! postflop solves they study run on the API's postflop sessions, through [`host`].
//!
//! - [`postflop`]: hand categories, the node study, the quiz and flop reports (sets, by class, compare,
//!   standard sizes, villain model); [`report_summary`] (In short), [`flopsets`] (the flop subsets),
//!   [`best_size`], [`street_cards`], [`report_queue`] (the queue runner), [`patterns`] (study patterns by texture,
//!   turn and river card);
//! - [`myhands`]: My Hands, the review of the hero's imported hands; [`practice`]: Practice, its decisions dealt again;
//! - [`linestats`]: line stats of a saved Monte Carlo hand (the sampling, its sessions and text);
//! - [`models`]: player models (profiles, presets, raise corrections, the VAULT builder, models on preflop
//!   seats, play as model postflop);
//! - [`review`]: the review of imported hands against push/fold Nash ranges (HRC's Quick Analyze);
//! - [`plots`]: HRC's node plots of a preflop hand as data; [`rangeev`]: Filter by Edge and Quick Graph;
//! - [`equity`]: the `equity` argument (nash and postflop), [`cash`]: the live cash-game presets, [`gtow`]: GTO Wizard
//!   ranges as 1326 weights (`gtow_range`);
//! - [`mode`]: Fast mode and Default mode (the study modes of `postflop_solve` and `nash`); [`packs`]: fast packs,
//!   spots solved ahead of time into the solve cache;
//! - [`why`]: why a hand bets: the gain of an action taken apart, its kinds and their words.

pub mod accuracy;
pub mod best_size;
pub mod cash;
pub mod defaults;
pub mod equity;
/// EV, EQ and EQR of the hand classes of a preflop decision (GTO Wizard's numbers).
pub mod eqr;
pub mod flop_report;
pub mod flopsets;
pub mod gtow;
pub mod host;
/// The ICM calculator (`icm`, `icm_bust_outs`).
pub mod icm_tool;
pub mod inputs;
pub mod linestats;
pub mod mode;
pub mod models;
pub mod myhands;
pub mod named;
pub mod packs;
/// `postflop_patterns`: study patterns by flop texture, then turn and river card (agents' sweep over a spot family).
pub mod patterns;
pub mod plots;
/// Report files (postflop_report_save / _load) and file kinds (file_kind).
pub mod rare_words;
pub mod report_file;
pub mod postflop;
pub mod practice;
/// What the pot of a decision before the flop is worth to the player to act.
pub mod pot;
pub mod preflop_lock;
pub mod progress;
/// The quiz's verdict on a choice (`quiz_grade`).
pub mod quiz;
pub mod rangeev;
/// All-in equity of two or three ranges, and a range filled to a share of hands.
pub mod rangetools;
pub mod rarespots;
pub mod report_queue;
pub mod report_summary;
pub mod spots;
pub mod street_cards;
pub(crate) mod tolerances;
/// The spike guard's arguments, JSON and text (theta-postflop `convergence`).
pub mod spike_guard;
/// The settled-root check's argument and JSON (theta-postflop `settle`).
pub mod settle;
pub mod review;
pub(crate) mod unbeaten;
pub mod why;
pub mod worst_gain;

use serde_json::Value;

/// What a study service returns for an operation: the JSON for programs and a rendering for people.
#[derive(Debug, Clone)]
pub struct Output {
    pub json: Value,
    pub text: String,
}

pub(crate) use theta_runtime::objects::call as parse;

/// The example of the page on the solver and its features, compiled and run.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/reference/solver-and-features.md")]
mod solver_and_features {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// The operations read their arguments so.
    #[test]
    fn a_call_is_no_list() {
        for (name, refused) in [
            ("postflop_save", crate::spots::save(&json!(["x", "/x.theta"])).err()),
            ("postflop_close", crate::spots::close(&json!(["x"])).err()),
            ("report_queue", crate::report_queue::run(&json!(["list", null, null, null, false])).err()),
            ("postflop_solve", crate::spots::solve(&json!({"board": "Kh7d2c5s9h", "pot": 6, "stack": 7, "ante": 0, "oop_range": "AA", "ip_range": "KK", "caps": [2]})).err()),
        ] {
            assert!(refused.as_ref().is_some_and(|e| e.contains("an object with names is needed")), "{name}: {refused:?}");
        }
    }
}
