//! A failed GPU step never passes for one that ran: theta-runtime's `gpu_fault` (the proof-of-work marks and the
//! injected failures of the tests), shared with theta-preflop's Metal kernel since 2026-12-22, under the name this
//! crate and the layers above (`theta_postflop::gpu_fault::inject`) use.

pub use theta_runtime::gpu_fault::*;
