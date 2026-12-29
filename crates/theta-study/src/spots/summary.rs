//! What a file's summary (`theta_runtime::stored::summary`) takes from a postflop spot's settings: who sits where, what happened before the flop, the stacks of the
//! table. For the spots of two players and of more; null where the spot does not say it, nothing is guessed from two ranges.

use super::Spot;
use serde_json::{json, Value};
pub(crate) use theta_postflop::bunching::SEATS_9MAX as SEATS;

/// `spec`: the settings (`seats`, `bunching`, `table`, `players`, the blinds).
pub fn of_settings(spec: &Value) -> Value {
    let (seats, bunching, table) = (&spec["seats"], &spec["bunching"], &spec["table"]);
    let is_seat = |s: &Value| s.as_str().is_some_and(|s| crate::models::preflop::is_seat_name(s) || SEATS.contains(&s));
    let list = |v: Vec<&Value>| if v.iter().all(|s| is_seat(s)) { json!(v) } else { Value::Null };
    // (Names typed into a spot of three and more that are no seats may be people's: not here.)
    let positions = match (spec["players"].as_array(), seats["in_pot"].as_array()) {
        (Some(players), _) => list(players.iter().map(|p| &p["name"]).collect()),
        (None, Some(pot)) => list(pot.iter().collect()),
        (None, None) => list(vec![&seats["oop"], &seats["ip"]]),
    };
    let line = &bunching["read_from"]["line"];
    // By the raises of the line; else by what the seats say.
    let raises = line.as_str().map(|l| l.split(['-', ' ', ',']).filter(|c| c.starts_with(['R', 'r'])).count());
    let said = |k: &str| [seats, bunching].iter().any(|v| v[k].is_string() || v[k] == true);
    let pot_type = match raises {
        Some(0) => json!("limped"),
        Some(1) => json!("single raised"),
        Some(n) => json!(format!("{}-bet", n + 1)),
        // (What the user chose; "auto" is read from what the seats became.)
        None if seats["pot_type"] == "limped" => json!("limped"),
        None if seats["pot_type"] == "raised" => json!("single raised"),
        None if seats["pot_type"] == "3bet" => json!("3-bet"),
        None if said("three_bettor") => json!("3-bet"),
        None if said("limped") => json!("limped"),
        None if said("raiser") => json!("single raised"),
        None => Value::Null,
    };
    let stacks = |k: &str| table[k].as_array().cloned();
    let all = stacks("table_stacks").or_else(|| Some([stacks("stacks")?, stacks("other_stacks").unwrap_or_default()].concat()));
    let blinds = super::blinds::Blinds::of(spec).ok();
    let (bb, ante) = (blinds.and_then(|b| b.big_if_named()), blinds.and_then(|b| b.ante));
    json!({"positions": positions, "line_before_the_flop": line, "pot_type": pot_type, "table_stacks": all, "stacks": stacks("stacks"), "big_blind": bb, "ante": ante})
}

/// Of an open spot, with how exact its solve is (null: not measured since a change).
pub(super) fn of_spot(spot: &Spot, spec: &Value) -> Value {
    let mut s = of_settings(spec);
    if let Some(i) = &spot.kept.inputs {
        (s["big_blind"], s["ante"]) = (json!(i.blinds().ok().and_then(|b| b.big_if_named())), json!(i.ante));
    }
    if spot.kept.iterations > 0 && spot.kept.stale.is_none() {
        let gains: Vec<f64> = spot.results.mes.iter().zip(&spot.results.ev).map(|(best, ev)| best - ev).collect();
        s["accuracy"] = json!({"gains": gains, "exploitability_pct_of_the_pot": 100.0 * spot.results.exploitability / spot.scale});
    }
    s
}
