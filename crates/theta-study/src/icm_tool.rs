//! The ICM calculator's operations: what every stack is worth (`icm`), and what it is worth to a player who folds that
//! somebody else goes out (`icm_bust_outs`). Start at [`bust_outs`].
//!
//! A player who goes out loses his chips to somebody, and who that is decides what it is worth to the others. Three players
//! with 10 each, prizes 50/30/20: each is worth 33.33. One goes out and the third has his chips: the one who folded is
//! worth 36.67. (Taking the busted stack away, as if nobody had won it, says 40: the same as sharing it out with the folder
//! among the winners.)

use crate::Output;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_preflop::equity::{icm as icm_equities, icm_method, icm_with_busted, TABLES_MOST};
use theta_preflop::positions::our_names;
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_runtime::fault::said;

/// A stack is under this many chips: beyond it a number no longer counts single ones.
const CHIPS_LIMIT: f64 = 1e15;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IcmArgs {
    stacks: Vec<f64>,
    payouts: Vec<f64>,
}

pub fn icm_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["stacks", "payouts"],
        "properties": {"stacks": stacks_schema(), "payouts": payouts_schema()},
    })
}

fn stacks_schema() -> Value {
    json!({"type": "array", "items": {"type": "number"}, "description": format!("Stacks in chips (at most {TABLES_MOST}).")})
}

fn payouts_schema() -> Value {
    json!({"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down."})
}

fn check(stacks: &[f64], payouts: &[f64]) -> Result<(), Error> {
    if stacks.is_empty() || stacks.len() > TABLES_MOST {
        return Err(err!("between 1 and {TABLES_MOST} stacks are supported"));
    }
    if stacks
        .iter()
        .any(|&stack| !(stack > 0.0 && stack < CHIPS_LIMIT))
    {
        return Err(said::seat_stacks().error("stacks must be positive numbers below 1e15"));
    }
    if payouts.is_empty()
        || payouts
            .iter()
            .any(|prize| !prize.is_finite() || *prize < 0.0)
    {
        return Err(said::payouts("payouts").error("payouts must be non-negative numbers"));
    }
    Ok(())
}

pub fn equities(args: &Value) -> Result<Output, Error> {
    let asked: IcmArgs = crate::parse(args)?;
    check(&asked.stacks, &asked.payouts)?;
    let equities = icm_equities(&asked.stacks, &asked.payouts);
    let rows = equities.iter().zip(&asked.stacks);
    let mut text = rows
        .map(|(equity, stack)| format!("{stack:>12} -> {equity:.4}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut json = json!({ "equities": equities });
    if let Some(method) = icm_method(asked.stacks.len()) {
        json["icm_method"] = json!(method);
        text.push_str("\n(by DE-ICM: the same values as the exact count, to about 1e-13)");
    }
    Ok(Output { json, text })
}

/// Who gets the chips of a player who goes out.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(untagged)]
enum ChipsTo {
    /// This one, by his place in `stacks`.
    Stack(usize),
    Rule(Rule),
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Rule {
    /// One player: the biggest stack beside him, who is the likeliest to have him covered.
    Biggest,
    /// The player who is asked about.
    Player,
    /// Everybody who sits with him but the player who is asked about, in proportion to their stacks.
    Others,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BustOutArgs {
    stacks: Vec<f64>,
    payouts: Vec<f64>,
    player: usize,
    #[serde(default = "biggest")]
    chips_to: ChipsTo,
    /// Everybody, left out.
    #[serde(default)]
    at_table: Option<usize>,
}

fn biggest() -> ChipsTo {
    ChipsTo::Rule(Rule::Biggest)
}

pub fn bust_outs_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["stacks", "payouts", "player"],
        "properties": {
            "stacks": stacks_schema(), "payouts": payouts_schema(),
            "player": {"type": "integer", "minimum": 0, "description": "Who folds while somebody else goes out: a place in stacks, from 0."},
            "chips_to": {
                "anyOf": [{"type": "string", "enum": ["biggest", "player", "others"]}, {"type": "integer", "minimum": 0}], "default": "biggest",
                "description": "Who gets the chips of the one who goes out. \"biggest\": the biggest stack beside him that is not player's (the first of equals). \"player\": player himself. \"others\": everybody who sits with the one who goes out but player, in proportion to their stacks. A number: that place in stacks, whose own bust-out is then left out.",
            },
            "at_table": {"type": "integer", "minimum": 1, "description": "How many of the stacks, from the first on, sit at one table, in the order they act before the flop (the big blind last: the answer names their seats); the rest sit at others. The chips stay at the table of the one who goes out: with nobody there but player, \"biggest\" and \"others\" give them to player. Default: all at one table."},
        },
    })
}

#[derive(Serialize)]
struct BustOut {
    /// Who goes out, and his seat where he sits at the table.
    player: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    seat: Option<String>,
    /// Who has his chips; None: shared by the others.
    chips_to: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chips_to_seat: Option<String>,
    /// Whether the winner, or the biggest of those who share, has him covered: nobody busts in one hand against fewer chips.
    in_one_hand: bool,
    /// What the one asked about is worth then, and how much more that is than now.
    equity: f64,
    gain: f64,
}

/// The stacks at the start, and who of them is asked about.
struct Field<'a> {
    stacks: &'a [f64],
    payouts: &'a [f64],
    player: usize,
    at_table: usize,
}

impl Field<'_> {
    /// The seat of a stack of the table; None: at another table.
    fn seat(&self, who: usize) -> Option<String> {
        our_names(self.at_table, false)?.get(who).cloned()
    }

    /// A player as a person names him.
    fn name(&self, who: usize) -> String {
        self.seat(who).unwrap_or_else(|| format!("stack {who}"))
    }

    /// Who can win the chips of `out`: those who sit with him, but not `player`, who folds; `player` where nobody else sits there. The
    /// other tables where nobody at all does (a field of which one stack was given).
    fn beside(&self, out: usize) -> Vec<usize> {
        let others = || (0..self.stacks.len()).filter(|&who| who != out && who != self.player);
        let with_him = |who: usize| (who < self.at_table) == (out < self.at_table);
        let here: Vec<usize> = others().filter(|&who| with_him(who)).collect();
        if !here.is_empty() {
            return here;
        }
        let elsewhere: Vec<usize> = others().collect();
        if with_him(self.player) || elsewhere.is_empty() {
            vec![self.player]
        } else {
            elsewhere
        }
    }

    /// Who gets the chips of `out`, in proportion to their stacks.
    fn winners(&self, out: usize, chips_to: ChipsTo) -> Vec<usize> {
        match chips_to {
            ChipsTo::Stack(who) => vec![who],
            ChipsTo::Rule(Rule::Player) => vec![self.player],
            ChipsTo::Rule(Rule::Others) => self.beside(out),
            ChipsTo::Rule(Rule::Biggest) => {
                let bigger = |most: usize, who: usize| {
                    if self.stacks[who] > self.stacks[most] {
                        who
                    } else {
                        most
                    }
                };
                self.beside(out)
                    .into_iter()
                    .reduce(bigger)
                    .into_iter()
                    .collect()
            }
        }
    }

    /// What `player` is worth once `out` is out and `winners` have his chips.
    fn worth_without(&self, out: usize, winners: &[usize]) -> f64 {
        let mut after = self.stacks.to_vec();
        let won = std::mem::take(&mut after[out]);
        let had: f64 = winners.iter().map(|&who| self.stacks[who]).sum();
        for &who in winners {
            after[who] += won * self.stacks[who] / had;
        }
        icm_with_busted(&after, self.payouts)[self.player]
    }

    fn bust_out(&self, out: usize, chips_to: ChipsTo, now: f64) -> BustOut {
        let winners = self.winners(out, chips_to);
        let equity = self.worth_without(out, &winners);
        let in_one_hand = winners
            .iter()
            .any(|&who| self.stacks[who] >= self.stacks[out]);
        let winner = <[usize; 1]>::try_from(winners).ok().map(|[only]| only);
        BustOut {
            player: out,
            seat: self.seat(out),
            chips_to: winner,
            chips_to_seat: winner.and_then(|who| self.seat(who)),
            in_one_hand,
            equity,
            gain: equity - now,
        }
    }
}

pub fn bust_outs(args: &Value) -> Result<Output, Error> {
    let asked: BustOutArgs = crate::parse(args)?;
    check(&asked.stacks, &asked.payouts)?;
    let players = asked.stacks.len();
    let place = |name: &str, who: usize| {
        if who < players {
            Ok(())
        } else {
            Err(err!(
                "{name} {who}: a place in stacks, 0 to {}",
                players - 1
            ))
        }
    };
    place("player", asked.player)?;
    if let ChipsTo::Stack(who) = asked.chips_to {
        place("chips_to", who)?;
    }
    let field = Field {
        stacks: &asked.stacks,
        payouts: &asked.payouts,
        player: asked.player,
        at_table: asked.at_table.unwrap_or(players).min(players),
    };
    let now = icm_equities(&asked.stacks, &asked.payouts)[asked.player];
    let busts: Vec<BustOut> = (0..players)
        .filter(|&out| out != asked.player && asked.chips_to != ChipsTo::Stack(out))
        .map(|out| field.bust_out(out, asked.chips_to, now))
        .collect();
    let mut text = format!("{} is worth {now:.4} now", field.name(asked.player));
    for bust in &busts {
        let winner = bust
            .chips_to
            .map_or("the others".to_string(), |who| field.name(who));
        text.push_str(&format!(
            "\n{} out, the chips to {winner}: {:.4} ({:+.4})",
            field.name(bust.player),
            bust.equity,
            bust.gain
        ));
    }
    let mut json = json!({"player": asked.player, "equity": now, "busts": busts});
    if let Some(seat) = field.seat(asked.player) {
        json["seat"] = json!(seat);
    }
    Ok(Output { json, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gains of `player`'s bust-out rows.
    fn gains(mut args: Value, chips_to: Value) -> Vec<f64> {
        args["chips_to"] = chips_to;
        let answer = bust_outs(&args).unwrap().json;
        let rows = answer["busts"].as_array().unwrap();
        rows.iter()
            .map(|row| row["gain"].as_f64().unwrap())
            .collect()
    }

    fn close(got: &[f64], want: &[f64]) {
        let near =
            got.len() == want.len() && got.iter().zip(want).all(|(x, y)| (x - y).abs() < 1e-9);
        assert!(near, "{got:?}, not {want:?}");
    }

    /// Three players with 10 each, 50/30/20, by hand. The winner has 20 of 30 chips: the folder wins 50 a third of the time
    /// and 30 otherwise, 36.67. Has he the chips himself: 2/3 x 50 + 1/3 x 30 = 43.33.
    #[test]
    fn the_chips_of_a_busted_player_go_to_somebody() {
        let even = json!({"stacks": [10, 10, 10], "payouts": [50, 30, 20], "player": 0});
        close(&gains(even.clone(), json!("biggest")), &[10.0 / 3.0; 2]);
        close(&gains(even.clone(), json!("others")), &[10.0 / 3.0; 2]);
        close(&gains(even.clone(), json!(2)), &[10.0 / 3.0]);
        close(&gains(even, json!("player")), &[10.0; 2]);
    }

    /// A seat each for two of three: whoever is left has one.
    #[test]
    fn a_bust_out_on_the_bubble_is_a_seat() {
        let seats = json!({"stacks": [10, 10, 10], "payouts": [1, 1], "player": 0});
        close(&gains(seats, json!("biggest")), &[1.0 / 3.0; 2]);
    }

    /// Shared by the others, the chips keep their proportions: 10, 20, 30 and 40, the 40 out, 10 of 100 chips left to the folder.
    #[test]
    fn shared_chips_keep_the_proportions() {
        let args = json!({"stacks": [10, 20, 30, 40], "payouts": [1], "player": 0});
        close(&gains(args.clone(), json!("others")), &[0.0; 3]); // the winner's prize alone: a share of the chips
        let second = json!({"stacks": [10, 20, 30, 40], "payouts": [0, 1], "player": 0});
        let now = icm_equities(&[10.0, 20.0, 30.0, 40.0], &[0.0, 1.0])[0];
        let after = icm_equities(&[10.0, 36.0, 54.0], &[0.0, 1.0])[0];
        close(&gains(second, json!("others"))[2..], &[after - now]);
    }

    #[test]
    fn the_biggest_beside_him_wins_his_chips() {
        let winners = |args: Value| -> Vec<Value> {
            let answer = bust_outs(&args).unwrap().json;
            let rows = answer["busts"].as_array().unwrap();
            rows.iter().map(|row| row["chips_to"].clone()).collect()
        };
        let field = json!({"stacks": [10, 20, 30, 40, 50], "payouts": [3, 2, 1], "player": 0, "at_table": 3});
        // 20 and 30 sit with the folder, 40 and 50 at another table.
        assert_eq!(winners(field.clone()), [2, 1, 4, 3]);
        let answer = bust_outs(&field).unwrap().json;
        assert_eq!(
            [
                &answer["seat"],
                &answer["busts"][0]["seat"],
                &answer["busts"][0]["chips_to_seat"]
            ],
            ["BTN", "SB", "BB"]
        );
        assert!(answer["busts"][2].get("seat").is_none(), "at another table");
        let two_at_the_table =
            json!({"stacks": [10, 20, 40, 50], "payouts": [3, 2], "player": 0, "at_table": 2});
        assert_eq!(winners(two_at_the_table), [0, 3, 2]);
        let heads_up =
            json!({"stacks": [10, 20], "payouts": [3, 2], "player": 1, "chips_to": "others"});
        assert_eq!(winners(heads_up), [1]);
    }

    /// 9 cannot bust 30 in one hand; 30 can bust 9, and equal stacks each other.
    #[test]
    fn who_does_not_cover_him_cannot_bust_him_in_one_hand() {
        let covered = |stacks: Value| -> Vec<Value> {
            let args = json!({"stacks": stacks, "payouts": [3, 2], "player": 0});
            let answer = bust_outs(&args).unwrap().json;
            let rows = answer["busts"].as_array().unwrap();
            rows.iter().map(|row| row["in_one_hand"].clone()).collect()
        };
        assert_eq!(covered(json!([20, 9, 30])), [true, false]);
        assert_eq!(covered(json!([20, 15, 15])), [true, true]);
    }

    #[test]
    fn a_place_nobody_has_is_refused() {
        for (name, at) in [("player", 3), ("chips_to", 7)] {
            let mut args = json!({"stacks": [10, 10, 10], "payouts": [1], "player": 0});
            args[name] = json!(at);
            let refused = bust_outs(&args).unwrap_err().to_string();
            assert!(refused.contains(&format!("{name} {at}")), "{refused}");
        }
    }
}
