//! Rules of the game that were a choice, one switch each, for every engine.

/// All-ins for less than a full raise by the TDA rules (2026: 45-A, 49-A): a player who has acted may raise again only when
/// facing at least the last full raise, and the next raise is by at least that size over the largest bet. The owner's
/// decision of 2026-12-24.
///
/// `false` brings back the rules of before, which are still in the code: before the flop HRC's (an all-in is measured against
/// the last full raise), in 3-way pots after the flop any raise reopens the betting. HRC mode has HRC's rule either way.
/// How to undo it for good, and which tests describe it: `results/tda_raises_2026-12-24/README.md`.
pub const TDA_RAISES: bool = true;
