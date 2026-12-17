//! theta-pio: PioSOLVER compatibility on top of theta's postflop engine (see the README): the UPI
//! interpreter (`Session`, the `theta-upi` program), `.cfr` files, PioSOLVER's walks (`walk`) and the
//! state Pio keeps beside theta's tree (`game::PioGame`). Was theta-upi plus the Pio code of
//! theta-postflop (refactor phase 3).
//!
//! Command behaviour that has been read from the named pseudocode lives in `session`. The
//! decompiled text stays in git-ignored `re/build/` and is not included here.

mod avx_approx;
mod cfr;
/// theta's `Game` with the Pio state beside it (`PioGame`).
pub mod game;
/// Pio's river showdown order (was theta-postflop's `river_order`).
pub mod river_order;
mod pio_cats;
mod os;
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
