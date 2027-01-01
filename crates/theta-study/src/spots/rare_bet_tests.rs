//! Nodelocks to a frequency where the solve hardly ever bets: who folds (`call_value`) and what the answer says of a bet set up from nearly
//! nothing (`rarely_played`). The spot is the worst of results/lock_frequency_2027-01-01: OOP bets twice the pot 0.06 % of the time.

use super::*;
use std::collections::HashMap;

const TWICE_THE_POT: &str = "bet 200";

fn solved(handle: &str, variant: &str) {
    let range =
        "QQ-22,AJs-A2s,KJs-K7s,QTs-Q8s,JTs-J8s,T9s-T8s,98s,87s,76s,65s,AJo-A9o,KJo-KTo,QJo-QTo,JTo";
    solve(&json!({"handle": handle, "board": "Jh9h7h5s4s", "pot": 100, "ante": 0, "stack": 400, "oop_range": range, "ip_range": range,
        "bets": {"river": {"bet": "75,200", "raise": "100"}}, "cap": 2, "cfr_variant": variant, "accuracy": 0.02, "max_iterations": 20000,
        "threads": 1, "device": "cpu", "isomorphic": false,
        "equity": {"model": "icm", "payouts": [50, 25, 15, 10]}, "table": {"stacks": [400, 600], "other_stacks": [200, 800]}}))
    .unwrap();
}

/// A nodelock put on without a solve.
fn locked(handle: &str, line: &str, more: Value) -> Output {
    let mut args = json!({"handle": handle, "line": line, "max_iterations": 0});
    args.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    lock::lock(&args).unwrap()
}

/// Per hand of a decision that is there: its name, and what `postflop_node` says of it.
fn hands(handle: &str, line: &str) -> HashMap<String, Value> {
    let answer = node(&json!({"handle": handle, "line": line, "hands": true}))
        .unwrap()
        .json;
    let hands = answer["hands"].as_array().unwrap().iter();
    hands
        .filter(|hand| hand["weight"].as_f64().unwrap() > 0.0)
        .map(|hand| (hand["hand"].as_str().unwrap().to_string(), hand.clone()))
        .collect()
}

/// QsQh folded and AhTc called: ranked against the few hands that the solve had left behind the bet.
#[test]
fn who_folds_to_a_bet_hardly_ever_made_does_not_hang_on_the_solve() {
    let folds = ["dcfr", "dcfr+"].map(|variant| {
        let handle = format!("rare-bet-{variant}");
        solved(&handle, variant);
        locked(
            &handle,
            TWICE_THE_POT,
            json!({"frequency": {"action": "fold", "frequency": 0.45}}),
        );
        let folds: HashMap<String, f64> = hands(&handle, TWICE_THE_POT)
            .into_iter()
            .map(|(hand, x)| (hand, x["strategy"][0].as_f64().unwrap()))
            .collect();
        close(&json!({"handle": handle})).unwrap();
        folds
    });
    for folds in &folds {
        assert!(
            folds["QsQh"] < 0.01 && folds["AhTc"] > 0.99,
            "QsQh folds {}, AhTc {}",
            folds["QsQh"],
            folds["AhTc"]
        );
    }
    let differ = folds[0]
        .iter()
        .filter(|(hand, fold)| (*fold - folds[1][*hand]).abs() > 0.5)
        .count();
    assert!(
        differ * 20 < folds[0].len(),
        "{differ} of {} hands fold in one solve and not in the other",
        folds[0].len()
    );
}

/// Only against a bet hardly ever made does anything stand in for the EVs of the solve; the fold of one it makes is as it was.
#[test]
fn a_bet_the_solve_makes_keeps_its_own_evs() {
    let handle = "usual-bet";
    solved(handle, "dcfr");
    let of = |line: &str| {
        lock::locks(&json!({"handle": handle, "line": line}))
            .unwrap()
            .json["call_value"]
            .clone()
    };
    assert!(
        of("bet 75").is_null() && of("").is_null(),
        "{}",
        of("bet 75")
    );
    let call_value = of(TWICE_THE_POT);
    let worth = |hand: &str| call_value[hand].as_f64().unwrap();
    assert!(
        worth("QsQh") > worth("AhTc"),
        "QsQh {}, AhTc {}",
        worth("QsQh"),
        worth("AhTc")
    );
    close(&json!({"handle": handle})).unwrap();
}

/// One sentence, with how rarely, for a bet locked up from nearly nothing; none for what the solve does play, and none for a range set by hand.
#[test]
fn a_bet_locked_up_from_nearly_nothing_is_said() {
    let handle = "rare-bet-up";
    solved(handle, "dcfr");
    let half = |action: &str| json!({"frequency": {"action": action, "frequency": 0.5}});
    for (more, warned) in [
        (half(TWICE_THE_POT), true),
        // (Again on the nodelocked play, which makes the bet half the time.)
        (
            json!({"frequency": {"action": TWICE_THE_POT, "frequency": 0.6}}),
            true,
        ),
        (
            json!({"strategy": {"all": [0.3, 0.2, 0.5]}, "filled": [0.3, 0.2, 0.5]}),
            true,
        ),
        (half("bet 75"), false),
        (half("check"), false),
        (json!({"strategy": {"all": [0.3, 0.2, 0.5]}}), false),
    ] {
        let answer = locked(handle, "", more.clone());
        let warnings = answer.json["warnings"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(warnings.len(), warned as usize, "{more}: {warnings:?}");
        for warning in &warnings {
            let warning = warning.as_str().unwrap();
            assert!(
                warning.contains("only 0.0")
                    && warning.contains("by hand")
                    && answer.text.contains(warning),
                "{warning}"
            );
        }
    }
    close(&json!({"handle": handle})).unwrap();
}

/// The call of such a bet, where he could also raise: said too. Not its fold, which has a rule, and not the call of a bet the solve makes.
#[test]
fn a_call_of_a_bet_hardly_ever_made_is_said() {
    let handle = "rare-bet-call";
    solved(handle, "dcfr");
    for (line, action, warned) in [
        (TWICE_THE_POT, "call", true),
        (TWICE_THE_POT, "fold", false),
        ("bet 75", "call", false),
    ] {
        let answer = locked(
            handle,
            line,
            json!({"frequency": {"action": action, "frequency": 0.55}}),
        );
        let said = answer.text.contains("better set the fold")
            && answer.json["warnings"]
                .to_string()
                .contains("better set the fold");
        assert_eq!(
            said, warned,
            "{line}, {action}: {}",
            answer.json["warnings"]
        );
    }
    close(&json!({"handle": handle})).unwrap();
}
