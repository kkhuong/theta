//! The worst player's gain beside a 2-way solve's accuracy (docs/design/two_way_accuracy_2026-12-25.md): the solve stops on the average of the two gains, and the
//! average can hide an uneven solve. An answer names it `worst_gain`: `{player, gain, gain_pct}`.
//!
//! **Whose gain:** `player` could still win `gain` by switching to the best counter-strategy. It is the *other* player's strategy that leaves it open. A label
//! that called `player`'s own strategy the weak one would say the opposite of what is true.

use serde_json::{json, Value};

/// `gain`: OOP's and IP's, the two whose average is the exploitability shown beside it; `scale`: what the pot is worth in that unit. Null where a gain is not a number.
pub fn json(gain: [f64; 2], scale: f64) -> Value {
    if !gain.iter().all(|x| x.is_finite()) {
        return Value::Null;
    }
    let p = usize::from(gain[1] > gain[0]);
    // (A gain is never below 0; rounding can put it there.)
    let g = gain[p].max(0.0);
    json!({"player": (["oop", "ip"][p]), "gain": g, "gain_pct": g / scale * 100.0})
}

/// "worst: in position 0.55%", with `digits` as the number beside it; None without the field (answers from before 2026-12-25).
pub fn words(worst: &Value, digits: usize) -> Option<String> {
    let who = if worst["player"].as_str()? == "ip" { "in position" } else { "out of position" };
    Some(format!("worst: {who} {:.digits$}%", worst["gain_pct"].as_f64()?))
}

/// Of a report's rows, the one with the largest gain, with its flop.
pub fn of_flops(rows: &[Value]) -> Value {
    let pct = |r: &Value| r["worst_gain"]["gain_pct"].as_f64().filter(|x| x.is_finite());
    let worst = rows.iter().filter(|r| pct(r).is_some()).max_by(|a, b| pct(a).partial_cmp(&pct(b)).expect("finite"));
    worst.map_or(Value::Null, |r| {
        let mut w = r["worst_gain"].clone();
        w["flop"] = r["flop"].clone();
        w
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The player named is the one who could gain, whichever seat it is.
    #[test]
    fn names_the_player_who_could_gain() {
        let w = json([0.05, 0.55], 100.0);
        assert_eq!((&w["player"], words(&w, 2).unwrap().as_str()), (&json!("ip"), "worst: in position 0.55%"));
        assert_eq!(words(&json([1.1, 0.1], 200.0), 3).unwrap(), "worst: out of position 0.550%");
        assert_eq!(json([-1e-9, -2e-9], 100.0)["gain"], 0.0);
        assert_eq!((json([f64::NAN, 1.0], 100.0), words(&Value::Null, 2)), (Value::Null, None));
        let rows = [json!({"flop": "a", "worst_gain": json([0.1, 0.2], 1.0)}), json!({"flop": "b", "worst_gain": json([0.4, 0.2], 1.0)}), json!({"flop": "c"})];
        assert_eq!((&of_flops(&rows)["flop"], &of_flops(&rows)["player"]), (&json!("b"), &json!("oop")));
        assert_eq!(of_flops(&rows[2..]), Value::Null);
    }
}
