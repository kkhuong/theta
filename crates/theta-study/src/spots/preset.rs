//! `tree_preset`: whole tree settings by name, filled into a solve's arguments where they do not give them.
//!
//! `"gtow_library"`: GTO Wizard's library trees for heads-up single-raised pots (8-max MTT library, BTN vs BB at
//! 40bb, read 2026-12-17..19; `results/gtow_suite_2026-12-20/`, `fixtures/gtow/README.md`):
//!
//! - flop: OOP checks, donks b33 or all-in; IP bets b20 / b33 / b55 / b83 / b125 / all-in; OOP raises 33 % / 55 %
//!   of the pot after calling or all-in, IP raises all-in only;
//! - turn: OOP leads b20 / b50 / all-in; IP bets b20 / b33 / b55 / b83 / b125 / b200 / all-in; raises 33 % / 55 % /
//!   all-in, then 33 % / 55 % / all-in, then all-in;
//! - all-in threshold 0.65 on the flop and turn (`allin_commit`: b200 becomes all-in at low SPR, as in GTO Wizard),
//!   cap 4 (a bet and three raises), no-limit's min-raise (`caps.min_bet` 1 chip);
//! - river: GTO Wizard picks **one** size per player and runout from b20 / b33 / b50 / b75 / b100. Which one follows
//!   the river's starting SPR more than the card (Ks7d2c4h, 48 rivers x 26 turn lines read; the six library
//!   flops' rivers agree): the preset offers the two sizes GTO Wizard uses most in each SPR band (below), so the
//!   solver picks per runout, plus the all-in. Measured against GTO Wizard's exact per-runout tree in
//!   `results/gtow_suite_2026-12-20/`.
//!
//! | river SPR | OOP lead | IP bet | OOP raise | IP raise |
//! |---|---|---|---|---|
//! | 3.5 and up | b20, b75 | b50, b100 | 33 % / 75 % / all-in | 75 % / 75 % / all-in |
//! | 2 to 3.5 | b20, b50 | b75, b100 | 33 % / 75 % / all-in | 75 % / 75 % / all-in |
//! | 1.2 to 2 | b20, b33 | b75, b100 | 33 % / all-in | 33 % / all-in |
//! | 0.5 to 1.2 | b33, b50 | b50, b75 | all-in | all-in |
//! | below 0.5 | b20, b33 | all-in only | all-in | all-in |
//!
//! Every setting the call gives wins over the preset's (`bets` as a whole, `cap`, `allin_commit`, `caps.min_bet`);
//! `runout_bets` rules the call gives come first (the first matching rule wins), the preset's river rules after.
//! Amounts: GTO Wizard rounds to 0.05bb; at 100 chips per bb add `chip_unit: 5` to match its chips.

use serde_json::{json, Value};

/// The preset names.
pub const NAMES: [&str; 1] = ["gtow_library"];

/// GTO Wizard's library river menus by the river's starting SPR: (low, high, OOP lead, IP bet, OOP raise, IP raise).
const GTOW_RIVER: [(f64, Option<f64>, &str, &str, &str, &str); 5] = [
    (3.5, None, "20,75,a", "50,100,a", "33,a | 75,a | a", "75,a | 75,a | a"),
    (2.0, Some(3.5), "20,50,a", "75,100,a", "33,a | 75,a | a", "75,a | 75,a | a"),
    (1.2, Some(2.0), "20,33,a", "75,100,a", "33,a | a", "33,a | a"),
    (0.5, Some(1.2), "33,50,a", "50,75,a", "a", "a"),
    (0.0, Some(0.5), "20,33,a", "a", "a", "a"),
];

/// The preset's river rules (`runout_bets`).
pub fn gtow_river_rules() -> Vec<Value> {
    GTOW_RIVER
        .iter()
        .map(|&(lo, hi, oop, ip, oop_r, ip_r)| {
            json!({"street": "river", "spr": [lo, hi], "note": "tree_preset gtow_library",
                   "oop": {"bet": oop, "donk": oop, "raise": oop_r}, "ip": {"bet": ip, "raise": ip_r}})
        })
        .collect()
}

/// The preset's flop and turn menus (`bets`); the river's are the rules' (these are the menus no rule matches).
pub fn gtow_bets() -> Value {
    json!({
        "oop": {"flop": {"bet": "33,a", "donk": "33,a", "raise": "33,55,a"},
                "turn": {"bet": "20,50,a", "donk": "20,50,a", "raise": "33,55,a | 33,55,a | a"},
                "river": {"bet": "20,75,a", "donk": "20,75,a", "raise": "33,a | 75,a | a"}},
        "ip": {"flop": {"bet": "20,33,55,83,125,a", "raise": "a"},
               "turn": {"bet": "20,33,55,83,125,200,a", "raise": "33,55,a | 33,55,a | a"},
               "river": {"bet": "50,100,a", "raise": "75,a | 75,a | a"}}
    })
}

fn absent(args: &Value, k: &str) -> bool {
    args.get(k).is_none_or(Value::is_null)
}

/// Fills `args` from its `tree_preset` (nothing without one).
pub fn apply(args: &mut Value) -> Result<(), String> {
    let name = match args.get("tree_preset") {
        None | Some(Value::Null) => return Ok(()),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(format!("tree_preset: a name ({})", NAMES.join(", "))),
    };
    if name != "gtow_library" {
        return Err(format!("tree_preset \"{name}\": unknown (presets: {})", NAMES.join(", ")));
    }
    if !args.is_object() {
        return Err("invalid arguments: an object".into());
    }
    // A river root: no river is dealt, so no rules; the river menus are the band's of the root's own SPR.
    let cards = args.get("board").and_then(Value::as_str).map_or(0, |b| b.split_whitespace().collect::<String>().len() / 2);
    let river_root = cards == 5;
    if absent(args, "bets") {
        let mut b = gtow_bets();
        if river_root {
            let (pot, stack) = (args.get("pot").and_then(Value::as_f64), args.get("stack").and_then(Value::as_f64));
            if let (Some(pot), Some(stack)) = (pot, stack) {
                if pot > 0.0 {
                    let spr = stack / pot;
                    if let Some(&(_, _, oop, ip, oop_r, ip_r)) = GTOW_RIVER.iter().find(|x| spr >= x.0 && x.1.is_none_or(|h| spr < h)) {
                        b["oop"]["river"] = json!({"bet": oop, "donk": oop, "raise": oop_r});
                        b["ip"]["river"] = json!({"bet": ip, "raise": ip_r});
                    }
                }
            }
        }
        args["bets"] = b;
    }
    if absent(args, "cap") {
        args["cap"] = json!(4);
    }
    if absent(args, "allin_commit") {
        args["allin_commit"] = json!({"flop": 0.65, "turn": 0.65});
    }
    if absent(args, "caps") {
        args["caps"] = json!({});
    }
    if args["caps"].get("min_bet").is_none_or(Value::is_null) {
        args["caps"]["min_bet"] = json!(1);
    }
    let mut rules = match args.get("runout_bets") {
        None | Some(Value::Null) => vec![],
        Some(v) => super::runout::rules_json(v)?,
    };
    if !river_root {
        rules.extend(gtow_river_rules());
    }
    if !rules.is_empty() {
        args["runout_bets"] = Value::Array(rules);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_only_what_the_call_leaves_out() {
        let mut a = json!({"tree_preset": "gtow_library", "cap": 3, "runout_bets": [{"street": "river", "cards": "9s", "oop": {"bet": "100"}}]});
        apply(&mut a).unwrap();
        assert_eq!(a["cap"], 3, "the call's cap wins");
        assert_eq!(a["bets"], gtow_bets());
        assert_eq!(a["allin_commit"], json!({"flop": 0.65, "turn": 0.65}));
        assert_eq!(a["caps"]["min_bet"], 1);
        let r = a["runout_bets"].as_array().unwrap();
        assert_eq!(r.len(), 6);
        assert_eq!(r[0]["cards"], "9s", "the call's rules come first");
        assert_eq!(r[1]["spr"], json!([3.5, null]));
        // The rules parse, and the bands cover every SPR once.
        let mut lows: Vec<f64> = GTOW_RIVER.iter().map(|x| x.0).collect();
        lows.sort_by(f64::total_cmp);
        for (i, w) in GTOW_RIVER.iter().enumerate() {
            let next = GTOW_RIVER.iter().find(|x| Some(x.0) == w.1);
            assert!(w.1.is_none() || next.is_some(), "band {i} ends where another begins");
        }
        assert_eq!(lows[0], 0.0);
        let mut b = json!({"tree_preset": "nope"});
        assert!(apply(&mut b).is_err());
        // A river root: no rules, the river menus of its own SPR's band (850 / 1300 = SPR 1.53: b20 / b33, b75 / b100).
        let mut r = json!({"tree_preset": "gtow_library", "board": "Ks7d2c4h9s", "pot": 850, "stack": 1300});
        apply(&mut r).unwrap();
        assert!(r.get("runout_bets").is_none());
        assert_eq!(r["bets"]["oop"]["river"]["bet"], "20,33,a");
        assert_eq!(r["bets"]["ip"]["river"]["bet"], "75,100,a");
        let mut c = json!({"board": "Ks7d2c"});
        apply(&mut c).unwrap();
        assert!(c.get("bets").is_none(), "no preset: nothing filled");
    }
}
