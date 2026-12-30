//! The leaf-net data fleet (theta/datagen/README.md): many machines make leaf-net training records with no
//! collisions and upload them to one Hugging Face dataset.
//!
//! - [`mixes`]: recipes, frozen once a mix is open (`theta/datagen/mixes.json`); [`blocks`]: who makes which numbers
//!   (`theta/datagen/blocks.json`) and the reserved test ranges.
//! - [`draw`]: spot number -> spot, integers only (the same spot on every chip); [`draw_v3`]: int-v3, the tournament
//!   around the spot (stage, field, live/online, table, ladder, stacks; datagen/README.md); [`draw_v4`]: int-v4, any number
//!   of players, street, payoff, ante, rake and folded players; [`draw_list`]: real situations from a file.
//! - [`drawn`]: what a draw hands over, [`call`]: the same as the call a user would make, [`form`]: the complete spot of a record,
//!   the list that came of the call and what stands beside it; [`record`]: the record and the validator, [`facts`] the rules its outputs
//!   keep, [`labels`] which solvers made the labels of a mix; [`shard`]: shard files, names and headers;
//!   [`arrays`]: base64 arrays and the combo order.
//! - [`solve`]: the solve and its raw per-combo outputs; [`export`]: what the nets train on, worked out
//!   from a record without solving; [`worker`]: block/slot stride, skip and resume, shards,
//!   upload, status, STOP; [`check`]: the re-solve check; [`pilot`]: the target sweep.
//! - [`hub`]: the Hugging Face dataset (token from HF_TOKEN only) or a dry-run folder.

pub mod arrays;
pub mod blocks;
pub mod call;
pub mod check;
pub mod cli;
pub mod draw;
pub mod draw_list;
pub mod draw_v3;
pub mod draw_v4;
pub mod drawn;
pub mod export;
pub mod facts;
pub mod form;
pub mod hub;
pub mod labels;
pub mod mixes;
pub mod pilot;
pub mod preflight;
pub mod record;
pub mod shard;
pub mod solve;
pub mod source_id;
pub mod worker;
