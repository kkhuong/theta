//! hiros engine: a heads-up postflop solver. See the README for the plan and `re/NOTES.md` for
//! what has been learned about PioSOLVER's behaviour.

mod avx_approx;

pub mod arena;
pub mod bunching;
pub mod cards;
pub mod equity;
pub mod estimate;
pub mod eval;
pub mod payoff;
pub mod pf_tables;
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod gpu;
pub mod iso;
pub mod kernel;
pub mod pio_mem;
pub mod range;
pub mod save;
pub mod simd;
pub mod solver;
pub mod tree;

pub use avx_approx::rcp_unfused_scale;
pub use solver::Game;
pub use tree::{Action, Node, StreetSizes, TreeConfig, IP, OOP};
