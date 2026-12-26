//! The units HRC shows results in (`lm`): big blinds for chip EV, and for the
//! tournament models a percentage of the regular prizes or of the table's
//! equity. Also the small number formats of `pM` and `pN`.
//!
//! The engine's numbers are in its own unit: hundredths of a chip for chip
//! EV, prize money otherwise. A [`Unit`] carries the factor that converts
//! them and the labels HRC puts on its columns.

use crate::jfmt::{fixed, DecimalFormat};
use crate::structure::stream_sum;

/// `ln`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    Chips,
    BigBlinds,
    Dollars,
    RegularPrizes,
    TableEquity,
}

/// A display unit (`lm`).
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub kind: UnitKind,
    /// Written after a value: `"BB"`, `"%"`, `"$"` or nothing.
    pub symbol: &'static str,
    /// `"Regular Prizes"`, `"Table Equity"`, `"Chips"` or nothing.
    pub title: &'static str,
    /// Name of a difference in this unit: `"Diff"` or `"EQDiff"`.
    pub diff: &'static str,
    /// Engine value times this is the shown value.
    pub factor: f64,
    /// Column titles: before the hand, after it, the difference, the exploitability.
    pub pre: &'static str,
    pub post: &'static str,
    pub diff_column: &'static str,
    pub exploit: &'static str,
    /// The unit the same results have without conversion (chips or dollars).
    pub base: Option<Box<Unit>>,
}

impl Unit {
    /// `lm.b`: plain chips.
    pub fn chips() -> Unit {
        Unit {
            kind: UnitKind::Chips,
            symbol: "",
            title: "Chips",
            diff: "Diff",
            factor: 1.0,
            pre: "Pre",
            post: "Post",
            diff_column: "Diff",
            exploit: "Exploit",
            base: None,
        }
    }

    /// `lm.c`: prize money.
    pub fn dollars() -> Unit {
        Unit {
            kind: UnitKind::Dollars,
            symbol: "$",
            title: "",
            diff: "Diff",
            factor: 1.0,
            pre: "EQPre$",
            post: "EQPost$",
            diff_column: "EQDiff$",
            exploit: "Exploit$",
            base: None,
        }
    }

    /// Big blinds (`lm.a(double, lm)`).
    pub fn big_blinds(factor: f64, base: Option<Unit>) -> Unit {
        Unit {
            kind: UnitKind::BigBlinds,
            symbol: "BB",
            title: "",
            diff: "Diff",
            factor,
            pre: "Pre[BB]",
            post: "Post[BB]",
            diff_column: "Diff[BB]",
            exploit: "Exploit[BB]",
            base: base.map(Box::new),
        }
    }

    /// Percent of the regular prizes (`lm.b(double, lm)`); `share` is one
    /// over their sum.
    pub fn regular_prizes(share: f64, base: Option<Unit>) -> Unit {
        Unit {
            kind: UnitKind::RegularPrizes,
            symbol: "%",
            title: "Regular Prizes",
            diff: "EQDiff",
            factor: share * 100.0,
            pre: "EQPre%",
            post: "EQPost%",
            diff_column: "EQDiff%",
            exploit: "Exploit%",
            base: base.map(Box::new),
        }
    }

    /// Percent of the table's equity before the hand (`lm.c(double, lm)`);
    /// `share` is one over the sum of the players' equities.
    pub fn table_equity(share: f64, base: Option<Unit>) -> Unit {
        Unit {
            kind: UnitKind::TableEquity,
            title: "Table Equity",
            ..Unit::regular_prizes(share, base)
        }
    }

    /// `lm.a`, the unit of views without a hand: percent, factor 100.
    pub fn percent() -> Unit {
        Unit::regular_prizes(1.0, None)
    }

    /// The unit HRC picks for a chip EV hand (`bH.c`): big blinds, over
    /// chips, or over dollars if the pot is raked. `big_blind` is in the
    /// engine's hundredths of a chip.
    pub fn for_chip_ev(big_blind: i64, raked: bool) -> Unit {
        Unit::big_blinds(
            100.0 / big_blind as f64,
            Some(if raked {
                Unit::dollars()
            } else {
                Unit::chips()
            }),
        )
    }

    /// The unit HRC picks for a tournament hand (`bH.c`) with its "equity
    /// display" preference at the default, Table Equity: the players'
    /// equities before the hand add up to 100%.
    pub fn for_table_equity(start_equities: &[f64]) -> Unit {
        Unit::table_equity(1.0 / stream_sum(start_equities), Some(Unit::dollars()))
    }

    /// The same with the preference at "Total Regular Prizes": the prizes
    /// (as [`crate::structure::StructureEditor::payouts`] lists them) are 100%.
    pub fn for_regular_prizes(payouts: &[f64]) -> Unit {
        Unit::regular_prizes(1.0 / stream_sum(payouts), Some(Unit::dollars()))
    }

    /// A value in this unit (`lm.a(double, boolean)`): signed, with two
    /// decimals up to 10, one up to 100 and none above.
    pub fn format(&self, value: f64, with_symbol: bool) -> String {
        let shown = value * self.factor;
        let digits = if shown.abs() > 100.0 {
            0
        } else if shown.abs() > 10.0 {
            1
        } else {
            2
        };
        format!(
            "{}{}",
            fixed(shown, digits, true),
            if with_symbol { self.symbol } else { "" }
        )
    }

    /// `toString`: symbol and title, as in HRC's unit selector.
    pub fn label(&self) -> String {
        format!("{} {}", self.symbol, self.title)
    }
}

/// `pM.a(double)`: two decimals below 10, else one.
pub fn short_number(x: f64) -> String {
    if x < 10.0 {
        DecimalFormat::new("0.00").format(x)
    } else {
        fixed(x, 1, false)
    }
}

/// `pN.a`: a blind level as `"small/big"` or `"small/big/ante"`, from
/// `[big, small, ante]` in hundredths of a chip.
pub fn blinds_text(blinds: [i64; 3]) -> String {
    let f = DecimalFormat::new("0.##");
    let mut s = format!(
        "{}/{}",
        f.format(blinds[1] as f64 / 100.0),
        f.format(blinds[0] as f64 / 100.0)
    );
    if blinds[2] > 0 {
        s.push('/');
        s.push_str(&f.format(blinds[2] as f64 / 100.0));
    }
    s
}

/// HRC's names of the seats in action order (`pJ`), with the small blind
/// (`skip_sb` false) or without. `None` outside 1 to 10 players, where HRC
/// has no names. `theta-api` names seats differently (`LJ`, `UTG+1`).
pub fn position_names(players: usize, skip_sb: bool) -> Option<Vec<&'static str>> {
    const WITH_SB: [&str; 10] = [
        "BB",
        "SB,BB",
        "BU,SB,BB",
        "CO,BU,SB,BB",
        "HJ,CO,BU,SB,BB",
        "UTG,HJ,CO,BU,SB,BB",
        "UTG,MP,HJ,CO,BU,SB,BB",
        "UTG,EP,MP,HJ,CO,BU,SB,BB",
        "UTG,EP,MP1,MP2,HJ,CO,BU,SB,BB",
        "UTG,EP1,EP2,MP1,MP2,HJ,CO,BU,SB,BB",
    ];
    const WITHOUT_SB: [&str; 10] = [
        "BB",
        "BU,BB",
        "CO,BU,BB",
        "HJ,CO,BU,BB",
        "UTG,HJ,CO,BU,BB",
        "UTG,MP,HJ,CO,BU,BB",
        "UTG,EP,MP,HJ,CO,BU,BB",
        "UTG,EP,MP1,MP2,HJ,CO,BU,BB",
        "UTG,EP1,EP2,MP1,MP2,HJ,CO,BU,BB",
        "UTG,EP1,EP2,MP1,MP2,MP3,HJ,CO,BU,BB",
    ];
    let table = if skip_sb { &WITHOUT_SB } else { &WITH_SB };
    Some(table.get(players.checked_sub(1)?)?.split(',').collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions() {
        assert_eq!(position_names(3, false).unwrap(), ["BU", "SB", "BB"]);
        assert_eq!(position_names(3, true).unwrap(), ["CO", "BU", "BB"]);
        assert_eq!(position_names(10, true).unwrap().len(), 10);
        assert!(position_names(0, false).is_none() && position_names(11, false).is_none());
    }
}
