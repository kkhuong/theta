//! theta-cards: the card foundation (layer 0, docs/ARCHITECTURE.md). One implementation of each concept, used by
//! every engine and tool; depends only on theta-runtime.
//!
//! - [`cards`]: cards, card sets, boards, the 1326 combos and their order, card text;
//! - [`hands`]: combo tables and the 169 hand classes (HRC's class index);
//! - [`range`] (HRC's 169-class syntax and its 1326-combo syntax), [`range_warn`], [`ranked`] (filling a range
//!   by a ranking), [`combo_range`] (the Pio / hiros-rs combo syntax and the 13x13 grid order);
//! - [`eval`]: the 5-7-card evaluator (table lookup) with its category and packed views;
//! - [`badugi`]: WSOP Badugi ranking of a 4-card hand, deal and draw (not a solver);
//! - [`iso`]: suit isomorphism of card sets (HRC's canonical forms, preflop and boards; Pio's board combo maps
//!   are theta-pio's `iso`);
//! - [`categories`]: made hands and draws on a board;
//! - [`positions`]: the names of the positions, their order and who sits where;
//! - [`deal`]: whether every player can be dealt a hand at once;
//! - [`bunching`]: card removal by the players who folded (exact counting and sampling), and HRC's bunching
//!   panel.


theta_runtime::as_text!(
    bunching::BunchingError, bunching::FoldTableError, combo_range::ComboRangeError, positions::UnknownSeat, range::RangeError
);

pub mod badugi;
pub mod bunching;
pub mod cards;
pub mod categories;
pub mod combo_range;
pub mod deal;
pub mod eval;
pub mod hands;
pub mod iso;
pub mod positions;
pub mod pots;
pub mod range;
pub mod range_warn;
pub mod ranked;
