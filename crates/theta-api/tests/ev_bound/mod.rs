//! How far apart the EVs of two solves of one 2-way spot may be, by how exact each is.
//!
//! Solve A leaves the players the gains a1 and a2 (what each could still win by a best response), and v is what the game is worth to the first. The
//! first player's best response wins at least v against anybody: EV(A) + a1 >= v. The second's likewise: EV(A) - a2 <= v. So EV(A) lies in
//! [v - a1, v + a2], EV(B) in [v - b1, v + b2], and the two are at most max(a1 + b2, a2 + b1) apart: **the larger gain of each, added up**. The averages do
//! not bound it: a1 + b2 can be twice their sum. (By the rule until 2026-12-28 they were near enough; a solve that stops when the larger gain is within the
//! accuracy says the right number itself.) Exact for chips without rake and for a player whose play is given; rake and tournament prizes are nearly
//! so, and the callers' allowance for f32 takes that up.
#![allow(dead_code)]

use serde_json::Value;

/// The larger gain of an answer or a report's row, % of the pot's worth.
pub fn worse(r: &Value) -> f64 {
    r["worst_gain"]["gain_pct"].as_f64().unwrap_or_else(|| panic!("no worst_gain: {r}"))
}

/// Of a report's row: of the flop's solve, which decides how a player model's numbers are fitted, and of the solve against the model.
pub fn of_a_row(r: &Value) -> f64 {
    let again = &r["villain_model"]["solved_again"];
    worse(r) + if again.is_object() { worse(again) } else { 0.0 }
}
