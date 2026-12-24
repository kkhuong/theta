//! The words of `postflop_why`'s lines: the name of each kind of hand (`theta_postflop::exploit::why_kind`) and of
//! each kind of bet (`theta_postflop::exploit::BetKind`). The engine returns the kinds as numbers and an enum; the
//! text is the service's (refactor phase 6, docs/ARCHITECTURE.md). The hand-category names come from theta-cards'
//! category vocabulary (`MADE_LABELS`, `DRAW_LABELS`), which the categories operation shows too.

use theta_postflop::exploit::BetKind;
use theta_preflop::categories::{DRAW_LABELS, MADE_LABELS};

/// The name of a kind of hand (`theta_postflop::exploit::WHY_KINDS` kinds): a made hand, else its best draw, else ace
/// high / king high / nothing; any number past them, the same hand (`theta_postflop::solver::why::SAME_HAND`).
pub fn kind_label(k: usize) -> &'static str {
    match k {
        0..=14 => MADE_LABELS[k],
        15 => DRAW_LABELS[4],
        16 => DRAW_LABELS[0],
        17 => DRAW_LABELS[2],
        18 => DRAW_LABELS[3],
        19 => MADE_LABELS[15],
        20 => MADE_LABELS[16],
        21 => MADE_LABELS[17],
        // Past the kinds (`WHY_KINDS` in `why_by_kind`, `why::SAME_HAND` per hand): the other player's hands
        // level with the hand, which split the pot with it.
        _ => "the same hand",
    }
}

/// The name of a kind of bet. On the river nobody has a card to come, so a bet that gains most by worse hands folding
/// (they no longer bluff, or give up their share of a split pot) denies no equity. `same`: most of that gain comes from the
/// same hand, which is no worse one (44 on a board straight folds out other hands that play the board).
pub fn bet_label(kind: BetKind, river: bool, same: bool) -> &'static str {
    match kind {
        BetKind::None => "none",
        BetKind::Value => "value bet",
        BetKind::EquityDenial if river && same => "folds out the same hand",
        BetKind::EquityDenial if river => "folds out worse",
        BetKind::EquityDenial => "equity denial",
        BetKind::SemiBluff => "semi-bluff",
        BetKind::Bluff => "bluff",
        BetKind::Block => "block bet",
        BetKind::Draw => "draw",
        BetKind::AgainstBetter => "gains against better hands",
        BetKind::Split => "splits the pot",
    }
}

/// The name of a kind of call (a call explained against the fold).
pub fn call_label(kind: theta_postflop::exploit::CallKind) -> &'static str {
    use theta_postflop::exploit::CallKind;
    match kind {
        CallKind::None => "none",
        CallKind::Catcher => "bluff-catcher",
        CallKind::ValueCall => "value call",
        CallKind::Drawing => "drawing call",
        CallKind::Float => "float",
        CallKind::Improve => "underdog call",
        CallKind::Split => "splits the pot",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_equity_to_deny_on_the_river() {
        assert_eq!(bet_label(BetKind::EquityDenial, false, false), "equity denial");
        assert_eq!(bet_label(BetKind::EquityDenial, true, false), "folds out worse");
        assert_eq!(bet_label(BetKind::EquityDenial, true, true), "folds out the same hand");
        // Before the river the same hand has equity to deny: half the pot.
        assert_eq!(bet_label(BetKind::EquityDenial, false, true), "equity denial");
        assert_eq!(bet_label(BetKind::Value, true, true), "value bet");
    }

    /// 22 on 9s8s6d calls mostly on its gain against open-enders it is ahead of now: it need not improve.
    #[test]
    fn a_made_hand_that_calls_as_the_underdog_need_not_improve() {
        assert_eq!(call_label(theta_postflop::exploit::CallKind::Improve), "underdog call");
    }
}
