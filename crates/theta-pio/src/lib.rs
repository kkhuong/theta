//! UPI session for the `hiros` command.
//!
//! Command behaviour that has been read from the named pseudocode lives in `session`. The
//! decompiled text stays in git-ignored `re/build/` and is not included here.

mod avx_approx;
mod cfr;
mod pio_cats;
mod preflop;
mod session;
mod street0;
/// Byte size of Pio's nodes (was theta-postflop's `pio_mem`).
pub mod pio_mem;
/// Pio's preflop count tables (was theta-postflop's `pf_tables`).
pub mod pf_tables;
/// PioSOLVER's solving walks and their per-node helpers (were in theta-postflop's solver).
pub mod walk;

pub use session::{eq_node_rows, Outcome, Session};
/// The engine crate, so callers of `Session::with_game` name the same types.
pub use theta_postflop;
