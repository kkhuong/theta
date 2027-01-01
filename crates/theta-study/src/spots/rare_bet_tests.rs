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

/// What the call is worth at `line`, for IP. None: the EVs of the solve say who folds.
fn call_value(handle: &str, line: &str) -> Option<[f64; 2]> {
    let spot = get(handle).unwrap();
    let mut spot = spot.lock().unwrap();
    let path = resolve(&mut spot, line).unwrap().0;
    let actions = spot.actions(&path).unwrap();
    let call = call_value::CallValue::at(&spot, &path, 1, &actions).unwrap()?;
    assert!(
        !spot.engine.holds_threads(),
        "an open spot keeps no threads between calls"
    );
    Some(["QsQh", "AhTc"].map(|hand| {
        call.over_the_fold(spot.hands.iter().position(|h| h == hand).unwrap())
            .unwrap()
    }))
}

/// Only a bet hardly ever made is filled up: not one the solve makes, and not one that somebody nodelocked, however rare. Play that is only held as
/// solved is, and so are the others where one hand was nodelocked.
#[test]
fn only_a_bet_hardly_ever_made_is_filled_up() {
    let handle = "usual-bet";
    solved(handle, "dcfr");
    assert_eq!(call_value(handle, "bet 75"), None);
    let [queens, ten] = call_value(handle, TWICE_THE_POT).unwrap();
    assert!(queens > ten, "QsQh {queens}, AhTc {ten}");
    let set = |line: &str, more: Value| {
        close(&json!({"handle": handle})).unwrap();
        solved(handle, "dcfr");
        locked(handle, line, more);
        call_value(handle, TWICE_THE_POT)
    };
    assert_eq!(
        set("", json!({"strategy": {"all": [0.5, 0.499, 0.001]}})),
        None
    );
    assert!(set(
        "",
        json!({"strategy": {"2c2d": [0.5, 0.5, 0.0]}, "partial": true})
    )
    .is_some());
    assert!(set(
        TWICE_THE_POT,
        json!({"strategy": {"all": [0.5, 0.4, 0.1]}, "earlier": "line"})
    )
    .is_some());
    close(&json!({"handle": handle})).unwrap();
}

/// Nodelocking one hand of the range that hardly ever bets, or none by name, leaves who folds to its bet as it was; also after an undo.
#[test]
fn one_nodelocked_hand_does_not_change_who_folds() {
    let handle = "rare-one-hand";
    solved(handle, "dcfr");
    let folds = || {
        let asked = json!({"handle": handle, "line": TWICE_THE_POT, "preview": true, "frequency": {"action": "fold", "frequency": 0.45}});
        let strategy = lock::lock(&asked).unwrap().json["strategy"]
            .as_object()
            .unwrap()
            .clone();
        strategy
            .into_iter()
            .map(|(hand, mix)| (hand, mix[0].as_f64().unwrap()))
            .collect::<HashMap<String, f64>>()
    };
    let apart = |x: &HashMap<String, f64>, y: &HashMap<String, f64>| {
        x.iter()
            .map(|(hand, fold)| (fold - y[hand]).abs())
            .sum::<f64>()
            / x.len() as f64
    };
    let before = folds();
    let hand = json!({"strategy": {"2c2d": [1.0, 0.0, 0.0]}});
    for more in [json!({}), hand.clone()] {
        locked(handle, "", more.clone());
        assert!(
            apart(&before, &folds()) < 0.01,
            "{more}: {}",
            apart(&before, &folds())
        );
    }
    locked(
        handle,
        "",
        json!({"strategy": {"all": [0.5, 0.5, 0.0], "JJ": [0.9, 0.0, 0.1]}}),
    );
    assert!(apart(&before, &folds()) > 0.05);
    lock::lock(&json!({"handle": handle, "undo": true, "max_iterations": 0})).unwrap();
    assert!(
        apart(&before, &folds()) < 0.01,
        "after the undo: {}",
        apart(&before, &folds())
    );
    close(&json!({"handle": handle})).unwrap();
}

/// All the frequencies typed at once: the same hands fold as with the fold alone.
#[test]
fn all_frequencies_at_once_fold_the_same_hands() {
    let handle = "rare-bet-all";
    solved(handle, "dcfr");
    let strategy = |more: Value| {
        let mut args = json!({"handle": handle, "line": TWICE_THE_POT, "preview": true});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        lock::lock(&args).unwrap().json["strategy"]
            .as_object()
            .unwrap()
            .clone()
    };
    let one = strategy(json!({"frequency": {"action": "fold", "frequency": 0.45}}));
    let all = strategy(json!({"frequencies": [0.45, 0.5, 0.05]}));
    for (hand, mix) in &one {
        let (one, all) = (mix[0].as_f64().unwrap(), all[hand][0].as_f64().unwrap());
        assert!((one - all).abs() < 1e-6, "{hand} folds {one} and {all}");
    }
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
        (json!({"frequencies": [0.3, 0.2, 0.5]}), true),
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

/// Any frequency against such a bet, where he could also raise: said too. Not against a bet the solve makes.
#[test]
fn a_call_of_a_bet_hardly_ever_made_is_said() {
    let handle = "rare-bet-call";
    solved(handle, "dcfr");
    for (line, action, warned) in [
        (TWICE_THE_POT, "call", true),
        (TWICE_THE_POT, "fold", true),
        ("bet 75", "call", false),
    ] {
        let answer = locked(
            handle,
            line,
            json!({"frequency": {"action": action, "frequency": 0.55}}),
        );
        let said = answer.text.contains("which hands call and which raise")
            && answer.json["warnings"]
                .to_string()
                .contains("which hands call and which raise");
        assert_eq!(
            said, warned,
            "{line}, {action}: {}",
            answer.json["warnings"]
        );
    }
    close(&json!({"handle": handle})).unwrap();
}

/// Only the bet faced counts: a turn bet hardly ever made and called, then a river bet that the solve makes, and nothing is filled up.
#[test]
fn a_rare_bet_before_does_not_fill_up_the_usual_one_faced() {
    let (handle, range) = (
        "rare-before",
        "AA-77,AKs-ATs,A5s-A4s,KQs-KJs,QJs,JTs,AKo-AQo",
    );
    solve(&json!({"handle": handle, "board": "Ks9d5c2h", "pot": 100, "ante": 0, "stack": 200, "oop_range": range, "ip_range": "JJ-66,AQs-ATs,KQs-KTs,QJs-QTs,JTs,T9s,98s,AQo-AJo,KQo",
        "bets": {"turn": {"bet": "75"}, "river": {"bet": "75"}}, "accuracy": 0.3, "max_iterations": 1000, "threads": 1, "device": "cpu"}))
    .unwrap();
    // (The bet on the turn is made rare by hand; the range that made it is then the one on the river.)
    locked(handle, "", json!({"strategy": {"all": [0.999, 0.001]}}));
    let at = |line: &str| {
        let spot = get(handle).unwrap();
        let mut spot = spot.lock().unwrap();
        let path = resolve(&mut spot, line).unwrap().0;
        let bets = read_node(&mut spot, path.rsplit_once(':').unwrap().0, vec![], false)
            .unwrap()
            .actions[1]
            .frequency
            .unwrap();
        let actions = spot.actions(&path).unwrap();
        (
            bets,
            call_value::CallValue::at(&spot, &path, 1, &actions)
                .unwrap()
                .is_some(),
        )
    };
    let (bets, filled) = at("bet 75, call, 3h, bet 75");
    assert!(bets > 0.05 && !filled, "made {bets} of the time");
    close(&json!({"handle": handle})).unwrap();
}
