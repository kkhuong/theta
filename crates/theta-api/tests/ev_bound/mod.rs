//! How far apart the EVs of two solves of one 2-way spot may be, by how exact each is: **for chips only**.
//!
//! Solve A leaves the players the gains a1 and a2 (what each could still win by a best response), and v is what the game is worth to the first. The
//! first player's best response wins at least v against anybody: EV(A) + a1 >= v. What one wins the other loses, so the second's says
//! EV(A) - a2 <= v. EV(A) lies in [v - a1, v + a2], EV(B) in [v - b1, v + b2], and the two are at most max(a1 + b2, a2 + b1) apart: the **larger
//! gain of each, added up**. The averages do not bound it: a1 + b2 can be twice their sum. (Rake is nearly so.)
//!
//! **Under tournament prizes no gain bounds it.** A player can be indifferent between two plays that are worth very different prizes to the other: what
//! the two lose in a clash goes to the rest of the table. Measured (`feature_pairs`, `two_stops_of_one_solve`): one solve under FGS stopped after 50 and
//! after 62 iterations, on the CPU both times, has IP's EV 0.88 % of the pot apart with the larger gains adding up to 0.30 %. There devices are compared
//! after the same number of iterations, where only the rounding of f32 is between them.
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

/// Every solve of a report stopped with each player within `accuracy`.
pub fn arrived(report: &Value, accuracy: f64, what: &str) {
    for r in report["flops"].as_array().unwrap() {
        for solve in [r, &r["villain_model"]["solved_again"]].into_iter().filter(|s| s.is_object()) {
            assert!(worse(solve) <= accuracy, "{what} {}: each player within {accuracy} %: {r}", r["flop"]);
        }
    }
}
