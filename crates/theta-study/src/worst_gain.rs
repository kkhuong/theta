//! The weaker side beside a 2-way solve's accuracy, "0.30% (weaker side: BB, 0.55%)" (docs/design/two_way_accuracy_2026-12-25.md): the solve stops on the average of the
//! two gains, and the average can hide an uneven solve.
//!
//! **Whose is what.** BTN could still win 0.55 % by switching: that is BTN's *gain*, and it is **BB's strategy** that leaves it open. So an answer has both, opposite players:
//!
//! - `worst_gain` `{player, gain, gain_pct}`: the player who could still gain most.
//! - `weaker_side` `{player, gain_pct}`: the other one, whose strategy is the less exact. This is the one people are told.
//!
//! Each has `seat` too where the spot knows its seats. Nodelocks are kept: a gain is what the player could win with his nodelocked hands as they are, against the other's play
//! with its nodelocks. With "trust the read" the two sides are the hero and the villain, the villain being his read and his free play weighed by the trust: the hero could still
//! gain -> the villain's side is the weaker one, and the other way round.

use serde_json::{json, Value};

/// The seats of a spot's two players, OOP and IP.
pub type Seats = Option<[String; 2]>;

/// Puts `worst_gain` and `weaker_side` into `out`. `gain`: OOP's and IP's, the two whose average is the exploitability in `out`; `scale`: what the pot is worth in that unit.
/// Both null where a gain is not a number.
pub fn put(out: &mut Value, gain: [f64; 2], scale: f64, seats: &Seats) {
    (out["worst_gain"], out["weaker_side"]) = (Value::Null, Value::Null);
    if !gain.iter().all(|x| x.is_finite()) {
        return;
    }
    let p = usize::from(gain[1] > gain[0]);
    // (A gain is never below 0; rounding can put it there.)
    let g = gain[p].max(0.0);
    let pct = g / scale * 100.0;
    out["worst_gain"] = json!({"player": (["oop", "ip"][p]), "gain": g, "gain_pct": pct});
    out["weaker_side"] = json!({"player": (["oop", "ip"][1 - p]), "gain_pct": pct});
    if let Some(s) = seats {
        (out["worst_gain"]["seat"], out["weaker_side"]["seat"]) = (json!(s[p]), json!(s[1 - p]));
    }
}

/// Whether a solve's numbers can be of one strategy: a best response is never worth less than what the player has (`gain` = `best` - `ev`, each for OOP
/// and IP). Rounding can put a gain a little below 0; more than that means that the EVs and the best responses were read from different rows
/// (2026-12-26: an exploitability of -6.4 % was shown, and taken for solved). `depth`: the largest pot over the first. An error then, not an answer.
pub fn one_strategy(ev: [f64; 2], best: [f64; 2], gain: [f64; 2], depth: f64) -> Result<(), String> {
    // Sums of 32-bit numbers as large as the largest pot, some hundred steps of the last bit.
    let largest = ev.iter().chain(&best).fold(0.0f64, |m, x| m.max(x.abs())) * depth;
    let rounding = largest / 65536.0;
    let Some(p) = (0..2).find(|&p| gain[p] < -rounding) else { return Ok(()) };
    Err(theta_runtime::fault::said::broke_down().text(format!(
        "{}'s best response is worth less than what he has ({} against {}): the EVs and the best responses are not of one strategy, so none is shown",
        ["OOP", "IP"][p], best[p], ev[p]
    )))
}

/// The same two of `from` into `out`.
pub fn copy(out: &mut Value, from: &Value) {
    for k in ["worst_gain", "weaker_side"] {
        out[k] = from[k].clone();
    }
}

/// "weaker side: BB, 0.55%" for an answer `v` with its `exploitability_pct`, `digits` as that number is shown. None for an answer from before 2026-12-25, and where both
/// sides are as exact to those digits. **The one place of the words** (the app's: `weakerSide` in web/app/js/problem.js).
pub fn words(v: &Value, digits: usize) -> Option<String> {
    let side = &v["weaker_side"];
    let who = match side["seat"].as_str() {
        Some(seat) => seat,
        None if side["player"].as_str()? == "ip" => "in position",
        None => "out of position",
    };
    let shown = |x: f64| format!("{x:.digits$}");
    let pct = shown(side["gain_pct"].as_f64()?);
    (v["exploitability_pct"].as_f64().map(shown).as_ref() != Some(&pct))
        .then(|| format!("weaker side: {who}, {pct}%"))
}

/// The same in brackets behind the average, or nothing: " (weaker side: BB, 0.55%)".
pub fn beside(v: &Value, digits: usize) -> String {
    words(v, digits).map_or(String::new(), |w| format!(" ({w})"))
}

/// The least exact flop of a report, by the larger gain: `{flop, exploitability_pct, worst_gain, weaker_side}`. Against a player model the answer is the solve against it, so
/// its numbers are meant (`against_model`), not the row's own from before the model.
pub fn least_exact(rows: &[Value]) -> Value {
    let of = |r: &Value| {
        let again = &r["villain_model"]["solved_again"];
        let model = again["worst_gain"].is_object();
        let from = if model { again } else { r };
        let mut v = json!({"flop": r["flop"], "exploitability_pct": from["exploitability_pct"]});
        copy(&mut v, from);
        if model {
            v["against_model"] = json!(true);
        }
        v
    };
    let pct = |v: &Value| {
        v["worst_gain"]["gain_pct"]
            .as_f64()
            .filter(|x| x.is_finite())
    };
    let all = rows.iter().map(of).filter(|v| pct(v).is_some());
    all.max_by(|a, b| pct(a).partial_cmp(&pct(b)).expect("finite"))
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gain below 0 is rounding or an error; a number that is none is another check's.
    #[test]
    fn a_best_response_under_the_ev_is_an_error() {
        let of = |ev: [f64; 2], best: [f64; 2]| one_strategy(ev, best, [best[0] - ev[0], best[1] - ev[1]], 7.0);
        assert_eq!(of([60.0, 40.0], [60.2, 40.3]), Ok(()));
        assert_eq!(of([60.0, 40.0], [59.9999, 39.9995]), Ok(()), "rounding");
        let e = of([63.65, 36.35], [50.7, 36.5]).unwrap_err();
        assert!(e.contains("OOP's best response") && e.contains("not of one strategy"), "{e}");
        assert!(of([60.0, 40.0], [60.0, 39.9]).unwrap_err().contains("IP's"));
        assert_eq!(of([f64::NAN, 40.0], [60.0, 40.0]), Ok(()));
    }

    fn answer(gain: [f64; 2], scale: f64, seats: Seats) -> Value {
        let mut v = json!({"exploitability_pct": (gain[0] + gain[1]) / 2.0 / scale * 100.0});
        put(&mut v, gain, scale, &seats);
        v
    }

    /// The owner's example: BTN, in position, could still gain 0.55 %, so BB's strategy is the weaker side.
    #[test]
    fn names_the_side_that_leaves_the_gain_open() {
        let seats = Some(["BB".to_string(), "BTN".to_string()]);
        let v = answer([0.05, 0.55], 100.0, seats);
        assert_eq!(
            (&v["worst_gain"]["seat"], &v["weaker_side"]["seat"]),
            (&json!("BTN"), &json!("BB"))
        );
        assert_eq!(
            (&v["worst_gain"]["player"], &v["weaker_side"]["player"]),
            (&json!("ip"), &json!("oop"))
        );
        assert_eq!(beside(&v, 2), " (weaker side: BB, 0.55%)");
        // Without seats, and the other way round.
        assert_eq!(
            words(&answer([1.1, 0.1], 200.0, None), 3).unwrap(),
            "weaker side: in position, 0.550%"
        );
        assert_eq!(
            words(&answer([0.1, 1.1], 200.0, None), 1).unwrap(),
            "weaker side: out of position, 0.6%"
        );
    }

    #[test]
    fn says_nothing_where_the_sides_are_equal_or_not_known() {
        let near = answer([0.301, 0.303], 100.0, None);
        assert_eq!(
            (words(&near, 2), words(&near, 3).as_deref()),
            (None, Some("weaker side: out of position, 0.303%"))
        );
        assert_eq!(
            answer([-1e-9, -2e-9], 100.0, None)["worst_gain"]["gain"],
            0.0
        );
        assert_eq!(
            (
                words(&answer([f64::NAN, 1.0], 100.0, None), 2),
                words(&Value::Null, 2),
                words(&json!({"exploitability_pct": 0.3}), 2)
            ),
            (None, None, None)
        );
    }

    #[test]
    fn the_least_exact_flop() {
        let row = |flop: &str, gain: [f64; 2]| {
            let mut v = answer(gain, 1.0, None);
            v["flop"] = json!(flop);
            v
        };
        let rows = [
            row("a", [0.1, 0.2]),
            row("b", [0.4, 0.2]),
            json!({"flop": "c"}),
        ];
        let v = least_exact(&rows);
        assert_eq!(
            (&v["flop"], &v["weaker_side"]["player"]),
            (&json!("b"), &json!("ip"))
        );
        assert_eq!(least_exact(&rows[2..]), Value::Null);
        // Against a model: the solve against it counts, whatever the one before it left open.
        let mut model = row("a", [0.9, 0.2]);
        model["villain_model"] = json!({"solved_again": answer([0.0, 0.1], 1.0, None)});
        let v = least_exact(&[model]);
        assert_eq!(
            (
                &v["weaker_side"]["player"],
                &v["against_model"],
                v["exploitability_pct"].as_f64()
            ),
            (&json!("oop"), &json!(true), Some(5.0))
        );
    }
}
