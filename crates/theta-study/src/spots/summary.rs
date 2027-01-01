//! What a file's summary (`theta_runtime::stored::summary`) takes from a postflop spot's settings: who sits where, what happened before the flop, the stacks of the
//! table. For the spots of two players and of more; null where the spot does not say it, nothing is guessed from two ranges.

use super::bunching::{PotType, Seats};
use super::Spot;
use serde_json::{json, Value};
use theta_runtime::stored::SpotSummary;

/// What a spot's settings say of its table.
#[derive(Default)]
pub struct Table<'a> {
    pub seats: Option<&'a Seats>,
    pub bunching: Option<&'a Value>,
    /// Three and more players: their names.
    pub names: Option<Vec<Option<&'a str>>>,
    /// Everybody's stacks, and the two players' own.
    pub all: Option<Vec<f64>>,
    pub stacks: Option<Vec<f64>>,
    pub blinds: Option<super::blinds::Blinds>,
}

pub fn of(t: Table) -> SpotSummary {
    let none = Seats::default();
    let seats = t.seats.unwrap_or(&none);
    let is_seat = |s: &str| crate::models::preflop::is_seat_name(s) || theta_preflop::positions::NAMES.contains(&s);
    let list = |v: Vec<Option<&str>>| v.into_iter().map(|s| s.filter(|s| is_seat(s)).map(String::from)).collect();
    // (Names typed into a spot of three and more that are no seats may be people's: not here.)
    let positions = match (t.names, &seats.in_pot) {
        (Some(names), _) => list(names),
        (None, Some(pot)) => list(pot.iter().map(|s| Some(s.as_str())).collect()),
        (None, None) => list(vec![seats.oop.as_deref(), seats.ip.as_deref()]),
    };
    let before = t.bunching.map(super::bunching::before_the_flop).unwrap_or_default();
    // By the raises of the line; else by what the seats say.
    let raises = before.line.as_ref().map(|l| l.split(['-', ' ', ',']).filter(|c| c.starts_with(['R', 'r'])).count());
    let pot_type = match (raises, seats.pot_type) {
        (Some(0), _) => Some("limped".to_string()),
        (Some(1), _) => Some("single raised".into()),
        (Some(n), _) => Some(format!("{}-bet", n + 1)),
        // (What the user chose; "auto" is read from what the seats became.)
        (None, Some(PotType::Limped)) => Some("limped".into()),
        (None, Some(PotType::Raised)) => Some("single raised".into()),
        (None, Some(PotType::ThreeBet)) => Some("3-bet".into()),
        _ if seats.three_bettor.is_some() || before.three_bet => Some("3-bet".into()),
        _ if before.limped => Some("limped".into()),
        _ if seats.raiser.is_some() || before.raised => Some("single raised".into()),
        _ => None,
    };
    SpotSummary {
        positions, line_before_the_flop: before.line, pot_type, table_stacks: t.all, stacks: t.stacks,
        big_blind: t.blinds.and_then(|b| b.big_if_named()), ante: t.blinds.and_then(|b| b.ante), accuracy: None,
    }
}

fn of_two(a: &super::SolveArgs) -> SpotSummary {
    let table = a.table.as_ref();
    let stacks = table.and_then(|t| t.stacks).map(|s| s.to_vec());
    let all = table.and_then(|t| t.table_stacks.clone()).or_else(|| Some([stacks.clone()?, table?.other_stacks.clone()].concat()));
    of(Table { seats: a.seats.as_ref(), bunching: a.bunching.as_ref(), names: None, all, stacks, blinds: super::blinds::Blinds::of(&json!({"small_blind": a.small_blind, "big_blind": a.big_blind, "ante": a.ante, "ante_type": a.ante_type, "cash": a.cash})).ok() })
}

/// Of a report's spot, a call without a board.
pub(crate) fn of_a_report(spot: &Value) -> SpotSummary {
    let mut call = spot.clone();
    call["board"] = json!("");
    crate::parse(&call).map_or_else(|_| of(Table::default()), |a| of_two(&a))
}

/// Of an open spot, with how exact its solve is.
pub(super) fn of_spot(spot: &Spot) -> SpotSummary {
    let mut s = spot.kept.typed.as_ref().map_or_else(|| of(Table::default()), |a| of_two(a));
    if let Some(i) = &spot.kept.inputs {
        (s.big_blind, s.ante) = (i.blinds().ok().and_then(|b| b.big_if_named()), i.ante);
    }
    if spot.kept.iterations > 0 && spot.kept.stale.is_none() {
        let gains: Vec<f64> = spot.results.mes.iter().zip(&spot.results.ev).map(|(best, ev)| best - ev).collect();
        s.accuracy = Some(json!({"gains": gains, "exploitability_pct_of_the_pot": 100.0 * spot.results.exploitability / spot.scale}));
    }
    s
}
