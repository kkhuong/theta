//! Core poker primitives ported from HoldemResources Calculator 4.1.0.

pub mod cards;
pub mod compat;
pub mod eval;
pub mod hands;
pub mod range;
pub mod range_warn;
pub mod equity;
pub mod preflop;
pub mod preflop3;
pub mod betting;
pub mod jmath;
pub mod quad;
pub mod mtt;
pub mod mtt_de;
pub mod mttstacks;
pub mod tree;
pub mod fgs;
pub mod interrupt;
pub mod nash;
pub mod mc;
pub mod abstraction;
pub mod history;
pub mod rangetools;
pub mod spot;
pub mod bubble;
pub mod satellite;
pub mod continuation;
/// The data files compiled into the program (see build.rs, `write_embedded_data`).
pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_data.rs"));
}
pub mod native;
pub mod resources;
pub mod tuning;
pub mod categories;
pub mod sysinfo;
