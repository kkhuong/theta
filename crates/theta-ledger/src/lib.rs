//! The shared spot ledger (the owner, 2026-12-21): which spot numbers of which dataset are claimed, done, failed or skipped,
//! so several machines split the leaf-net training-data work without duplicates or gaps. See `ledger` (the file),
//! `state` (the events), `feed` (the worker's side), `reconcile` (output files back into the ledger) and docs/USAGE.md.

pub mod feed;
pub mod intervals;
pub mod ledger;
pub mod reconcile;
pub mod state;

pub use feed::Feed;
pub use ledger::{now, Ledger, Worker};
