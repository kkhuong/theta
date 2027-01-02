//! ICM EV units: the hand's prize money ($EV) written as GTO Wizard writes it, as chips
//! (chip-scaled tournament equity, CSTE), as a share of the pot (CSTE % of pot) and as a share of
//! the table's prize equity (table equity, TEQ). One function, [`ev_units`], every reader calls
//! (postflop node reports, the range viewer's units switch), so the units mean the same everywhere.
//!
//! Definitions (GTO Wizard's help, 2026-12-22; notes in the handoff `gtow-cste.md`), with $EV
//! measured against folding now (folding = 0 in every unit):
//!
//! $$\text{CSTE} = \$EV \times \frac{\text{chips in play}}{\text{prizes left}}$$
//!
//! $$\text{CSTE \% of pot} = \frac{\text{CSTE}}{\text{pot}} \qquad \text{TEQ} = \frac{\$EV}{\text{table } \$EV}$$
//!
//! - **Chips in play**: every chip still in the tournament: the stacks behind of all players left
//!   (at this table and, for a multi-table model, at the other tables) **plus the pot**. Chips are
//!   conserved, so the number is the same at every node of a hand (rake aside). GTO Wizard's own
//!   count on its K♠7♦2♣ example is 366.2bb ($205,000 ÷ $559.8 per bb), 12.45bb more than its 9 ×
//!   39.306bb average stack; what it adds is not documented. Theta counts stacks plus pot.
//! - **Prizes left**: the ladder's prizes still to be paid: places 1 to players left
//!   ([`prizes_left`]); places past the players left are already paid. Bounties are not in it.
//! - **Table $EV**: the prize equity of the players the solve values at this node (postflop: the
//!   two players in the hand, OOP's + IP's $EV, as GTO Wizard's custom solves count it).
//!
//! Example (GTO Wizard's help): a hand worth 5% of the prizes left with 1,000 chips in play has a
//! CSTE of 50 chips.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

/// The numbers one node's units divide by. Build it with [`UnitsBasis::new`], which checks them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitsBasis {
    /// Every stack behind of every player still in the tournament plus the pot (chips; theta's
    /// postflop spots count in bb).
    pub chips_in_play: f64,
    /// Prize money still to be paid (places 1 to players left), in the payouts' unit ($).
    pub prizes_left: f64,
    /// The pot at this node, in the same chips as `chips_in_play`. 0: no CSTE % of pot.
    pub pot: f64,
    /// The table's $EV at this node (OOP's + IP's prize equity postflop). 0 or less: no TEQ.
    pub table_ev: f64,
}

/// Why there are no ICM units, each with the number found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnitsError {
    ChipsInPlay(f64),
    PrizesLeft(f64),
    Pot(f64),
    TableEv(f64),
    /// The hand's own $EV.
    Ev(f64),
    NoPlayersLeft,
    Prize(f64),
}

impl fmt::Display for UnitsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use UnitsError::*;
        match self {
            ChipsInPlay(found) => write!(f, "ICM units: chips in play must be above 0, got {found}"),
            PrizesLeft(found) => write!(f, "ICM units: prizes left must be above 0, got {found}"),
            Pot(found) => write!(f, "ICM units: the pot must be at least 0, got {found}"),
            TableEv(found) => write!(f, "ICM units: the table $EV must be a number, got {found}"),
            Ev(found) => write!(f, "ICM units: $EV must be a number, got {found}"),
            NoPlayersLeft => f.write_str("ICM units: no players left"),
            Prize(found) => write!(f, "ICM units: a prize must be at least 0, got {found}"),
        }
    }
}

impl std::error::Error for UnitsError {}

impl Case for UnitsError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

/// One hand's (or one range's) EV in every ICM unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvUnits {
    /// $EV against folding now, as given.
    pub usd: f64,
    /// Chip-scaled tournament equity, in the chips of `chips_in_play` (bb).
    pub cste: f64,
    /// CSTE ÷ pot, a share (1.0 = 100%); `None` when the pot is 0.
    pub cste_pot: Option<f64>,
    /// $EV ÷ table $EV, a share (1.0 = 100%); `None` when the table $EV is not positive.
    pub teq: Option<f64>,
}

impl UnitsBasis {
    /// Checks the numbers: chips in play and prizes left finite and above 0 (an empty or all-zero
    /// ladder, or no chips, has no CSTE), pot finite and at least 0, table $EV finite.
    pub fn new(chips_in_play: f64, prizes_left: f64, pot: f64, table_ev: f64) -> Result<UnitsBasis, UnitsError> {
        if !(chips_in_play.is_finite() && chips_in_play > 0.0) {
            return Err(UnitsError::ChipsInPlay(chips_in_play));
        }
        if !(prizes_left.is_finite() && prizes_left > 0.0) {
            return Err(UnitsError::PrizesLeft(prizes_left));
        }
        if !(pot.is_finite() && pot >= 0.0) {
            return Err(UnitsError::Pot(pot));
        }
        if !table_ev.is_finite() {
            return Err(UnitsError::TableEv(table_ev));
        }
        Ok(UnitsBasis { chips_in_play, prizes_left, pot, table_ev })
    }

    /// Chips per unit of prize money: CSTE = $EV × this.
    pub fn chips_per_dollar(&self) -> f64 {
        self.chips_in_play / self.prizes_left
    }

    /// $EV (against folding) in every unit. A non-finite $EV is refused.
    pub fn units(&self, usd: f64) -> Result<EvUnits, UnitsError> {
        if !usd.is_finite() {
            return Err(UnitsError::Ev(usd));
        }
        let cste = usd * self.chips_per_dollar();
        Ok(EvUnits {
            usd,
            cste,
            cste_pot: (self.pot > 0.0).then(|| cste / self.pot),
            teq: (self.table_ev > 0.0).then(|| usd / self.table_ev),
        })
    }
}

/// The shared function: `usd` ($EV against folding), chips in play (stacks + pot), prizes left,
/// the pot and the table $EV → CSTE, CSTE % of pot and TEQ. Errors as [`UnitsBasis::new`] and
/// [`UnitsBasis::units`].
pub fn ev_units(usd: f64, chips_in_play: f64, prizes_left: f64, pot: f64, table_ev: f64) -> Result<EvUnits, UnitsError> {
    UnitsBasis::new(chips_in_play, prizes_left, pot, table_ev)?.units(usd)
}

/// Prize money still to be paid with `players_left` players in: the ladder's places 1 to
/// `players_left` (a ladder shorter than that pays nothing more). Refuses no players, a negative
/// or non-finite prize; an empty ladder gives 0 (which [`UnitsBasis::new`] then refuses).
pub fn prizes_left(payouts: &[f64], players_left: usize) -> Result<f64, UnitsError> {
    if players_left == 0 {
        return Err(UnitsError::NoPlayersLeft);
    }
    if let Some(&prize) = payouts.iter().find(|prize| !(prize.is_finite() && **prize >= 0.0)) {
        return Err(UnitsError::Prize(prize));
    }
    Ok(payouts.iter().take(players_left).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn gto_wizard_help_example() {
        // 5% of the prizes with 1,000 chips in play is 50.
        let u = ev_units(5.0, 1000.0, 100.0, 0.0, 0.0).unwrap();
        assert!(close(u.cste, 50.0, 1e-12), "{u:?}");
        assert_eq!(u.cste_pot, None);
        assert_eq!(u.teq, None);
    }

    /// GTO Wizard's K♠7♦2♣ spot (8-max 40bb ICM, BB at the flop root, pot 6.25bb, 9 left, $205,000
    /// left): its CSTE, $EV and TEQ per hand, read off its grid 2026-12-22.
    const GTOW: [(&str, f64, f64, f64); 6] = [
        ("AA", 12.57, 7038.16, 0.215),
        ("KK", 17.54, 9818.57, 0.2999),
        ("22", 17.21, 9632.83, 0.2942),
        ("K7o", 14.63, 8187.22, 0.2501),
        ("KQs", 5.67, 3172.03, 0.0969),
        ("88", 1.89, 1060.32, 0.0324),
    ];

    #[test]
    fn gto_wizard_k72_ratios() {
        // $EV ÷ CSTE is one number for every hand: $ per bb = prizes left ÷ chips in play.
        let per_bb: Vec<f64> = GTOW.iter().map(|&(_, c, d, _)| d / c).collect();
        for (k, r) in per_bb.iter().enumerate() {
            // CSTE is shown to 0.01bb: 88's 1.89 alone moves the ratio by ±0.3%.
            assert!(close(*r, 559.8, 559.8 * 0.003), "{}: {r}", GTOW[k].0);
        }
        // GTO Wizard's implied chips in play.
        let chips = 205_000.0 / 559.8;
        assert!(close(chips, 366.2, 0.05), "{chips}");
        // Our function with GTO Wizard's chip count gives its CSTE and CSTE / pot (AA 201.2%).
        let table_ev = GTOW[0].2 / GTOW[0].3;
        let basis = UnitsBasis::new(chips, 205_000.0, 6.25, table_ev).unwrap();
        for &(hand, cste, usd, teq) in &GTOW {
            let u = basis.units(usd).unwrap();
            assert!(close(u.cste, cste, 0.01 + cste * 0.003), "{hand}: {u:?}");
            // TEQ shown to 0.01% (AA to 0.1%): $EV ÷ TEQ is one table $EV.
            assert!(close(u.teq.unwrap(), teq, 0.0006), "{hand}: {u:?}");
        }
        let aa = basis.units(7038.16).unwrap();
        assert!(close(aa.cste_pot.unwrap(), 2.012, 0.002), "{aa:?}");
        // The table $EV is about $32,740 from every hand.
        for &(hand, _, usd, teq) in &GTOW {
            assert!(close(usd / teq, 32_740.0, 32_740.0 * 0.002), "{hand}: {}", usd / teq);
        }
        // Theta's chips in play is stacks + pot: 9 × 39.306bb = 353.75bb on GTO Wizard's average gives a
        // CSTE 3.5% higher than GTO Wizard's for the same $EV (its count is 12.45bb larger).
        let ours = ev_units(7038.16, 9.0 * 39.306, 205_000.0, 6.25, table_ev).unwrap();
        assert!(close(ours.cste, 12.15, 0.01), "{ours:?}");
    }

    #[test]
    fn folding_and_losing_hands() {
        let b = UnitsBasis::new(353.75, 205_000.0, 6.25, 32_740.0).unwrap();
        let zero = b.units(0.0).unwrap();
        assert_eq!((zero.cste, zero.cste_pot, zero.teq), (0.0, Some(0.0), Some(0.0)));
        // QJo: −$0.96 is a CSTE just under 0 (GTO Wizard shows 0.00).
        let qj = b.units(-0.96).unwrap();
        assert!(qj.cste < 0.0 && qj.cste > -0.002 && qj.teq.unwrap() < 0.0, "{qj:?}");
        // Linear: twice the $EV is twice every unit.
        let (a, c) = (b.units(1000.0).unwrap(), b.units(2000.0).unwrap());
        assert!(close(c.cste, 2.0 * a.cste, 1e-9) && close(c.teq.unwrap(), 2.0 * a.teq.unwrap(), 1e-12));
    }

    #[test]
    fn edges_refused_or_defined() {
        assert!(ev_units(1.0, 0.0, 100.0, 1.0, 1.0).is_err(), "no chips");
        assert!(ev_units(1.0, -5.0, 100.0, 1.0, 1.0).is_err(), "negative chips");
        assert!(ev_units(1.0, 100.0, 0.0, 1.0, 1.0).is_err(), "nothing left to pay");
        assert!(ev_units(1.0, 100.0, -1.0, 1.0, 1.0).is_err(), "negative prizes");
        assert!(ev_units(1.0, 100.0, 100.0, -1.0, 1.0).is_err(), "negative pot");
        assert!(ev_units(f64::NAN, 100.0, 100.0, 1.0, 1.0).is_err(), "NaN $EV");
        assert!(ev_units(f64::INFINITY, 100.0, 100.0, 1.0, 1.0).is_err(), "infinite $EV");
        assert!(ev_units(1.0, f64::NAN, 100.0, 1.0, 1.0).is_err(), "NaN chips");
        assert!(ev_units(1.0, 100.0, 100.0, 1.0, f64::NAN).is_err(), "NaN table $EV");
        // Defined: no pot → no CSTE % of pot; table $EV 0 or below → no TEQ.
        let u = ev_units(1.0, 100.0, 100.0, 0.0, 0.0).unwrap();
        assert_eq!((u.cste, u.cste_pot, u.teq), (1.0, None, None));
        assert_eq!(ev_units(1.0, 100.0, 100.0, 1.0, -3.0).unwrap().teq, None);
    }

    #[test]
    fn prizes_left_takes_the_places_still_in() {
        let ladder = [60_141.59, 53_715.41, 30_791.0, 21_709.5, 16_010.5, 12_443.5, 10_188.5];
        // 9 left, 7 paid: everything is still to be paid.
        assert!(close(prizes_left(&ladder, 9).unwrap(), 205_000.0, 1e-6));
        // 3 left: places 4-7 are paid already.
        assert!(close(prizes_left(&ladder, 3).unwrap(), 60_141.59 + 53_715.41 + 30_791.0, 1e-6));
        assert_eq!(prizes_left(&[], 5).unwrap(), 0.0);
        assert!(UnitsBasis::new(100.0, prizes_left(&[], 5).unwrap(), 1.0, 1.0).is_err(), "empty ladder");
        assert!(prizes_left(&ladder, 0).is_err());
        assert!(prizes_left(&[10.0, -1.0], 2).is_err());
        assert!(prizes_left(&[10.0, f64::NAN], 2).is_err());
    }
}
