#![recursion_limit = "256"]
//! theta-study: the study services (layer 3, docs/ARCHITECTURE.md; refactor phase 4 moved them out of
//! theta-api). They depend on the engines, the compatibility crates, theta-library and theta-runtime, never on
//! theta-api or theta-play; theta-api's operations name them, list their schemas and wrap their results. The
//! postflop solves they study run on the API's postflop sessions, through [`host`].
//!
//! - [`postflop`]: hand categories, the node study, the quiz and flop reports (sets, by class, compare,
//!   standard sizes, villain model); [`report_summary`] (In short), [`flopsets`] (the flop subsets),
//!   [`best_size`], [`turn_cards`], [`report_queue`] (the queue runner), [`patterns`] (study patterns by texture,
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
//! - [`why`]: the words of the WHY lines (kinds of hand and of bet; the engine returns them as numbers).

pub mod accuracy;
pub mod best_size;
pub mod cash;
pub mod defaults;
pub mod equity;
pub mod flop_report;
pub mod flopsets;
pub mod gtow;
pub mod host;
pub mod inputs;
pub mod linestats;
pub mod mode;
pub mod models;
pub mod objects;
pub mod myhands;
pub mod named;
pub mod packs;
/// `postflop_patterns`: study patterns by flop texture, then turn and river card (agents' sweep over a spot family).
pub mod patterns;
pub mod plots;
/// Report files (postflop_report_save / _load) and file kinds (file_kind).
pub mod report_file;
pub mod postflop;
pub mod practice;
mod progress;
pub mod rangeev;
pub mod report_queue;
pub mod report_summary;
pub mod spots;
pub(crate) mod tolerances;
/// The spike guard's arguments, JSON and text (theta-postflop `convergence`).
pub mod spike_guard;
/// The settled-root check's argument and JSON (theta-postflop `settle`).
pub mod settle;
pub mod review;
pub mod rules;
pub mod turn_cards;
pub mod why;
pub mod worst_gain;

use serde_json::Value;

/// What a study service returns for an operation: the JSON for programs and a rendering for people.
#[derive(Debug, Clone)]
pub struct Output {
    pub json: Value,
    pub text: String,
}

/// An operation's arguments into their type (`invalid arguments: ...` as theta-api says it).
pub(crate) fn parse<T: serde::de::DeserializeOwned>(args: &Value) -> Result<T, String> {
    objects::held(args).map_err(|e| invalid(e.to_string()))
}

/// Said of an operation's arguments: what asks for the reason, the plain words and the way out goes by this beginning.
pub(crate) fn invalid(e: String) -> String {
    format!("invalid arguments: {e}")
}
