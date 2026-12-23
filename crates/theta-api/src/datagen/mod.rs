//! The leaf-net data fleet (theta/datagen/README.md): many machines make leaf-net training records with no
//! collisions and upload them to one Hugging Face dataset.
//!
//! - [`mixes`]: frozen recipes (`theta/datagen/mixes.json`); [`blocks`]: who makes which numbers
//!   (`theta/datagen/blocks.json`) and the reserved test ranges.
//! - [`draw`]: spot number -> spot, integers only (the same spot on every chip); [`draw_v3`]: int-v3, the tournament
//!   around the spot (stage, field, live/online, table, ladder, stacks; datagen/README.md).
//! - [`inputs`]: the complete spot of a record; [`record`]: record v1 and the validator; [`shard`]: shard files,
//!   names and headers; [`arrays`]: base64 arrays and the combo order.
//! - [`solve`]: the solve and its raw per-combo outputs; [`worker`]: block/slot stride, skip and resume, shards,
//!   upload, status, STOP; [`check`]: the re-solve check; [`pilot`]: the target sweep.
//! - [`hub`]: the Hugging Face dataset (token from HF_TOKEN only) or a dry-run folder.

pub mod arrays;
pub mod blocks;
pub mod check;
pub mod cli;
pub mod draw;
pub mod draw_v3;
pub mod hub;
pub mod inputs;
pub mod mixes;
pub mod pilot;
pub mod preflight;
pub mod record;
pub mod shard;
pub mod solve;
pub mod worker;
