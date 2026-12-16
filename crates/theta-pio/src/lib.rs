//! UPI session for the `hiros` command.
//!
//! Command behaviour that has been read from the named pseudocode lives in `session`. The
//! decompiled text stays in git-ignored `re/build/` and is not included here.

mod cfr;
mod pio_cats;
mod preflop;
mod session;
mod street0;

pub use session::{eq_node_rows, Outcome, Session};
/// The engine crate, so callers of `Session::with_game` name the same types.
pub use theta_postflop;
