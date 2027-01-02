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

use serde::{Deserialize, Serialize};
use theta_runtime::quality::{Limit, Quality};
use crate::flop_report::Row;
use theta_preflop::pot::PotScale;
use serde_json::{json, Value};

/// The seats of a spot's two players, OOP and IP.
pub type Seats = Option<[String; 2]>;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Oop,
    Ip,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Worst {
    pub player: Who,
    pub gain: f64,
    pub gain_pct: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Weaker {
    pub player: Who,
    pub gain_pct: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<String>,
}

/// Both null where a gain is not a number.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Sides {
    pub worst_gain: Option<Worst>,
    pub weaker_side: Option<Weaker>,
}

impl Sides {
    /// `gain`: OOP's and IP's, the two whose average is the exploitability; `worth`: what the pot is worth in that unit. Neither side where a gain is no share of it.
    pub fn of(gain: [f64; 2], worth: PotScale, seats: &Seats) -> Sides {
        if !gain.iter().all(|x| x.is_finite()) {
            return Sides::default();
        }
        let p = usize::from(gain[1] > gain[0]);
        // (A gain is never below 0; rounding can put it there.)
        let g = gain[p].max(0.0);
        let Some(gain_pct) = worth.pct(g) else { return Sides::default() };
        let players = [Who::Oop, Who::Ip];
        let seat = |p: usize| seats.as_ref().map(|s| s[p].clone());
        Sides { worst_gain: Some(Worst { player: players[p], gain: g, gain_pct, seat: seat(p) }), weaker_side: Some(Weaker { player: players[1 - p], gain_pct, seat: seat(1 - p) }) }
    }

    /// Both into the answer `out`.
    pub fn put(&self, out: &mut Value) {
        out["worst_gain"] = json!(self.worst_gain);
        out["weaker_side"] = json!(self.weaker_side);
    }

    /// "weaker side: BB, 0.55%" behind the average `mean` (%), `digits` as that number is shown. None where both sides are as exact to those digits.
    /// **The one place of the words** (the app's: `weakerSide` in web/app/js/problem.js).
    pub fn words(&self, mean: f64, digits: usize) -> Option<String> {
        let side = self.weaker_side.as_ref().filter(|s| s.gain_pct.is_finite())?;
        let who = side.seat.as_deref().unwrap_or(match side.player {
            Who::Ip => "in position",
            Who::Oop => "out of position",
        });
        let shown = |x: f64| format!("{x:.digits$}");
        let pct = shown(side.gain_pct);
        (!mean.is_finite() || shown(mean) != pct).then(|| format!("weaker side: {who}, {pct}%"))
    }

    /// The same in brackets behind the average, or nothing: " (weaker side: BB, 0.55%)".
    pub fn beside(&self, mean: f64, digits: usize) -> String {
        self.words(mean, digits).map_or(String::new(), |w| format!(" ({w})"))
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

/// How exact one flop of a report is.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LeastExact {
    pub flop: String,
    pub exploitability_pct: Option<f64>,
    #[serde(flatten)]
    pub sides: Sides,
    /// The numbers are of the solve against a player model.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub against_model: bool,
}

/// The least exact flop of a report, by the larger gain. Against a player model the answer is the solve against it, so its numbers are meant, not the
/// row's own from before the model.
pub fn least_exact(rows: &[Row]) -> Option<LeastExact> {
    let of = |r: &Row| {
        let again = r.villain_model.as_ref().map(|m| &m.solved_again).filter(|a| a.sides.worst_gain.is_some());
        let (exploitability_pct, sides) = match again {
            Some(a) => (a.exploitability_pct, a.sides.clone()),
            None => (r.exploitability_pct, Sides { worst_gain: r.worst_gain.clone(), weaker_side: r.weaker_side.clone() }),
        };
        let gain = sides.worst_gain.as_ref()?.gain_pct;
        Some((gain, LeastExact { flop: r.flop.clone(), exploitability_pct, sides, against_model: again.is_some() }))
    };
    rows.iter().filter_map(of).filter(|x| x.0.is_finite()).max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// How good a report is: as good as its least exact flop; not measured where one of them was not.
pub fn quality(rows: &[Row]) -> Quality {
    Quality::worst_of(rows.iter().map(|row| (row.flop.clone(), Quality::of_gain(Limit::Flop, least_exact(std::slice::from_ref(row)).and_then(|least| Some(least.sides.worst_gain?.gain_pct))))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spots::as_model::{Against, SolvedAgain};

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
        Sides::of(gain, PotScale::chips(scale), &seats).put(&mut v);
        v
    }

    fn words(v: &Value, digits: usize) -> Option<String> {
        Sides::deserialize(v).unwrap().words(v["exploitability_pct"].as_f64().unwrap_or(f64::NAN), digits)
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
        assert_eq!(words(&v, 2).unwrap(), "weaker side: BB, 0.55%");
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
                words(&json!({"exploitability_pct": 0.3}), 2)
            ),
            (None, None)
        );
    }

    #[test]
    fn the_least_exact_flop() {
        let row = |flop: &str, gain: [f64; 2]| {
            let Sides { worst_gain, weaker_side } = Sides::of(gain, PotScale::chips(1.0), &None);
            Row { flop: flop.into(), exploitability_pct: Some((gain[0] + gain[1]) * 50.0), worst_gain, weaker_side, ..Row::default() }
        };
        let rows = [row("a", [0.1, 0.2]), row("b", [0.4, 0.2]), Row { flop: "c".into(), ..Row::default() }];
        let l = least_exact(&rows).unwrap();
        assert_eq!((l.flop.as_str(), l.sides.weaker_side.unwrap().player, l.against_model), ("b", Who::Ip, false));
        assert!(least_exact(&rows[2..]).is_none());
        // Against a model: the solve against it counts, whatever the one before it left open.
        let solved_again = SolvedAgain { exploitability_pct: Some(5.0), sides: Sides::of([0.0, 0.1], PotScale::chips(1.0), &None), ..SolvedAgain::default() };
        let model = Row { villain_model: Some(Against { solved_again, ..Against::default() }), ..row("a", [0.9, 0.2]) };
        let l = least_exact(&[model]).unwrap();
        assert_eq!((l.sides.weaker_side.unwrap().player, l.against_model, l.exploitability_pct), (Who::Oop, true, Some(5.0)));
    }
}
