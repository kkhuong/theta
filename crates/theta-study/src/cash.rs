//! Live cash games: presets of blinds, straddle, bet caps and rake (port
//! only, not in HRC), for `theta nash --cash NAME` and `postflop_solve`'s `cash`. Moved from theta-api in refactor
//! phase 6 with the postflop sessions; theta-api re-exports it as `theta_api::cash`.
//!
//! To add a game, add an entry to [`PRESETS`]: the name is what `--cash`
//! takes, amounts are in chips (dollars). Everything a preset sets can
//! still be given on the command line, which then wins.

use serde::Deserialize;
use serde_json::{json, Value};

/// Rake of a preset: a share of the pot up to a cap per hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RakePreset {
    /// Share of the pot, e.g. 0.10.
    pub fraction: f64,
    /// Largest rake per hand, in chips.
    pub cap: f64,
    /// `no_flop_no_drop`, `gg_network` or `full` (the `rake.type` of `nash`).
    pub kind: &'static str,
}

/// One game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CashPreset {
    pub name: &'static str,
    pub description: &'static str,
    pub small_blind: f64,
    pub big_blind: f64,
    /// The blinds' straddle setting (the `straddle` of `nash`): `off`; `single`, the first
    /// seat posts two big blinds; `double`, the second seat also four; `button`.
    pub straddle: &'static str,
    /// The same with the game's optional straddle on (`--cash-straddle`); `None` if it has none.
    pub with_straddle: Option<&'static str>,
    /// Largest single bet, and largest raise over the street's largest bet, in chips.
    pub max_bet: Option<f64>,
    /// Raises allowed after the opening bet on every street (preflop the blinds are the opening bet).
    pub max_raises_per_street: Option<u32>,
    /// Bets and raises are multiples of this, in chips.
    pub bet_increment: Option<f64>,
    /// Smallest bet and raise increment, in chips (where more than the largest blind / a full raise).
    pub min_bet: Option<f64>,
    pub rake: Option<RakePreset>,
}

/// Washington card rooms: no single wager over $300 (the house-banked
/// limit of WAC 230-15-140 in its 2021 text; check your room), a bet and
/// at most three raises per betting round (WAC 230-15-135), rake as a
/// share of the pot with a cap, none on hands that end before the flop.
/// The rake shown is a typical one, not any one room's: edit it here.
///
/// $3-$5-$10 is three blinds: the engine's single straddle is exactly a
/// third blind of two big blinds posted by the first seat, and it sets the
/// smallest bet and raise ($10) and the base of `x` sizings; `bb` sizings
/// still count in $5. Its optional $20 straddle is the engine's double
/// straddle (the second seat posts four big blinds). The engine's straddles
/// are fixed at these sizes.
pub const PRESETS: &[CashPreset] = &[
    CashPreset {
        name: "wa-1-3",
        description: "Washington $1-$3 ($6 straddle optional): $1 steps, $300 max bet, bet + 3 raises, 10% rake up to $5, no flop no drop",
        small_blind: 1.0,
        big_blind: 3.0,
        straddle: "off",
        with_straddle: Some("single"),
        max_bet: Some(300.0),
        max_raises_per_street: Some(3),
        bet_increment: Some(1.0),
        min_bet: Some(3.0),
        rake: Some(RakePreset { fraction: 0.10, cap: 5.0, kind: "no_flop_no_drop" }),
    },
    CashPreset {
        name: "wa-3-5-10",
        description: "Washington $3-$5-$10 ($20 straddle optional): $5 steps from $10, $300 max bet, bet + 3 raises, 10% rake up to $6, no flop no drop",
        small_blind: 3.0,
        big_blind: 5.0,
        straddle: "single",
        with_straddle: Some("double"),
        max_bet: Some(300.0),
        max_raises_per_street: Some(3),
        bet_increment: Some(5.0),
        min_bet: Some(10.0),
        rake: Some(RakePreset { fraction: 0.10, cap: 6.0, kind: "no_flop_no_drop" }),
    },
];

pub fn find(name: &str) -> Option<&'static CashPreset> {
    PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(name))
}

/// `name` or an error that lists the presets.
pub fn require(name: &str) -> Result<&'static CashPreset, String> {
    find(name).ok_or_else(|| {
        let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
        format!("unknown cash game {name:?}; the presets are {}", names.join(", "))
    })
}

fn fill(object: &mut Value, key: &str, value: Value) {
    if object.get(key).is_none_or(Value::is_null) {
        object[key] = value;
    }
}

/// The same in the object `part` of the arguments, which is made where there is none.
pub(crate) fn fill_in(args: &mut Value, part: &str, key: &str, value: Value) {
    fill(args, part, json!({}));
    fill(&mut args[part], key, value);
}

/// What the call says already of the rake and of the trees.
#[derive(Deserialize)]
struct Given {
    equity: Option<Paid>,
    tree: Option<Kind>,
    postflop: Option<Kind>,
}

#[derive(Deserialize)]
struct Paid {
    model: Option<String>,
    rake: Option<Value>,
}

#[derive(Deserialize)]
struct Kind {
    r#type: Option<String>,
}

impl CashPreset {
    /// Fills in the `nash` arguments what they do not give already: blinds,
    /// straddle (the optional one with `straddle`), chip-EV rake (unless
    /// another model or a rake is given) and the caps, increment and minimum
    /// in `tree` and `postflop` (in `tree` for a script). A push-or-fold tree
    /// has no caps: give a simple, general or script tree.
    pub fn apply(&self, args: &mut Value, straddle: bool) -> Result<(), String> {
        let blinds = if straddle {
            self.with_straddle.ok_or_else(|| format!("the cash game {} has no optional straddle", self.name))?
        } else {
            self.straddle
        };
        let given: Given = crate::parse(args)?;
        fill(args, "big_blind", json!(self.big_blind));
        fill(args, "small_blind", json!(self.small_blind));
        fill(args, "ante", json!(0));
        fill(args, "straddle", json!(blinds));
        if let Some(rake) = self.rake {
            if given.equity.is_none_or(|e| e.model.as_deref() == Some("chip_ev") && e.rake.is_none()) {
                args["equity"] = json!({"model": "chip_ev", "rake": {"fraction": rake.fraction, "cap": rake.cap, "type": rake.kind}});
            }
        }
        let caps = |prefix: &str| -> Vec<(String, Value)> {
            let mut list = Vec::new();
            let mut add = |name: &str, value: Option<Value>| {
                if let Some(value) = value {
                    list.push((format!("{prefix}{name}"), value));
                }
            };
            add("max_bet", self.max_bet.map(|x| json!(x)));
            add("max_raises_per_street", self.max_raises_per_street.map(|x| json!(x)));
            add("bet_increment", self.bet_increment.map(|x| json!(x)));
            add("min_bet", self.min_bet.map(|x| json!(x)));
            list
        };
        let tree_type = given.tree.and_then(|t| t.r#type).unwrap_or_else(|| "push_fold".into());
        if tree_type == "push_fold" {
            return Err(format!("the cash game {} caps bets: give a simple, general or script tree, not push or fold", self.name));
        }
        for (key, value) in caps("") {
            fill_in(args, "tree", &key, value);
        }
        if tree_type == "script" {
            for (key, value) in caps("postflop_") {
                fill_in(args, "tree", &key, value);
            }
        } else if given.postflop.and_then(|p| p.r#type).is_some_and(|t| t != "off") {
            for (key, value) in caps("postflop_") {
                fill_in(args, "postflop", &key, value);
            }
        }
        Ok(())
    }
}

impl CashPreset {
    /// Fills in the `postflop_solve` arguments what they do not give already: `rake`
    /// (`{fraction, cap, type}`), the blinds, no ante and `caps` (`max_bet`, `max_raises_per_street`, `bet_increment`,
    /// `min_bet`). Straddles are preflop matters and do not apply.
    pub fn apply_postflop(&self, args: &mut Value) {
        if args.get("big_blind").is_none_or(Value::is_null) && args.get("small_blind").is_none_or(Value::is_null) {
            (args["small_blind"], args["big_blind"]) = (json!(self.small_blind), json!(self.big_blind));
        }
        fill(args, "ante", json!(0));
        // (`equity.rake` is the same rake: given, it wins over the game's too.)
        if let Some(rake) = self.rake.filter(|_| args["equity"]["rake"].is_null()) {
            fill(args, "rake", json!({"fraction": rake.fraction, "cap": rake.cap, "type": rake.kind}));
        }
        if args.get("caps").is_none_or(Value::is_null) {
            args["caps"] = json!({});
        }
        let caps = &mut args["caps"];
        if let Some(x) = self.max_bet {
            fill(caps, "max_bet", json!(x));
        }
        if let Some(x) = self.max_raises_per_street {
            fill(caps, "max_raises_per_street", json!(x));
        }
        if let Some(x) = self.bet_increment {
            fill(caps, "bet_increment", json!(x));
        }
        if let Some(x) = self.min_bet {
            fill(caps, "min_bet", json!(x));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_fill_the_arguments() {
        let mut args = json!({"stacks": [300, 300], "tree": {"type": "simple"}, "postflop": {"type": "basic"}});
        require("wa-3-5-10").unwrap().apply(&mut args, false).unwrap();
        assert_eq!(args["big_blind"], json!(5.0));
        assert_eq!(args["small_blind"], json!(3.0));
        assert_eq!(args["straddle"], "single");
        assert_eq!(args["equity"], json!({"model": "chip_ev", "rake": {"fraction": 0.10, "cap": 6.0, "type": "no_flop_no_drop"}}));
        assert_eq!(
            args["tree"],
            json!({"type": "simple", "max_bet": 300.0, "max_raises_per_street": 3, "bet_increment": 5.0, "min_bet": 10.0})
        );
        assert_eq!(
            args["postflop"],
            json!({"type": "basic", "postflop_max_bet": 300.0, "postflop_max_raises_per_street": 3,
                   "postflop_bet_increment": 5.0, "postflop_min_bet": 10.0})
        );
        // The optional straddle: $20 on top of the $10 blind.
        let mut args = json!({"tree": {"type": "simple"}});
        require("wa-3-5-10").unwrap().apply(&mut args, true).unwrap();
        assert_eq!(args["straddle"], "double");
        let mut args = json!({"tree": {"type": "simple"}});
        require("wa-1-3").unwrap().apply(&mut args, true).unwrap();
        assert_eq!(args["straddle"], "single");
        // What is given wins.
        let mut args = json!({
            "big_blind": 2, "tree": {"type": "general", "max_bet": 100},
            "equity": {"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 3}},
        });
        require("WA-1-3").unwrap().apply(&mut args, false).unwrap();
        assert_eq!((args["big_blind"].clone(), args["small_blind"].clone()), (json!(2), json!(1.0)));
        assert_eq!(args["tree"]["max_bet"], json!(100));
        assert_eq!(args["equity"]["rake"]["cap"], json!(3));
        assert!(args.get("postflop").is_none());
        let mut push_fold = json!({});
        assert!(require("wa-1-3").unwrap().apply(&mut push_fold, false).is_err());
        assert!(require("nowhere").unwrap_err().contains("wa-1-3"));
    }

    #[test]
    fn presets_fill_postflop_arguments() {
        let mut args = json!({"caps": {"max_bet": 100}});
        require("wa-1-3").unwrap().apply_postflop(&mut args);
        assert_eq!(args["rake"], json!({"fraction": 0.10, "cap": 5.0, "type": "no_flop_no_drop"}));
        assert_eq!(args["caps"], json!({"max_bet": 100, "max_raises_per_street": 3, "bet_increment": 1.0, "min_bet": 3.0}));
    }
}
