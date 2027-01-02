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

/// A range typed for every hand but one: the one left out fills up by as much as it would beside all others, not by all that is missing, and the
/// folds cost no more against the typed range than the cheapest would.
#[test]
fn one_hand_left_out_of_a_typed_range_is_not_half_of_it() {
    let handle = "rare-left-out";
    solved(handle, "dcfr");
    let names: Vec<String> = hands(handle, "").into_keys().collect();
    let left_out = names
        .iter()
        .find(|hand| hand.starts_with("5d5") || hand.starts_with("5c5"))
        .unwrap()
        .as_str();
    let bets = |hand: &str| match hand.as_bytes() {
        [b'J', _, b'J', _] | [b'9', _, b'9', _] => 0.1,
        [b'K', _, b'T', _] | [b'T', _, b'K', _] => 0.04,
        _ => 0.0,
    };
    let mix = |hand: &str| json!([0.5, 0.5 - bets(hand), bets(hand)]);
    let typed: Map<String, Value> = names
        .iter()
        .filter(|hand| *hand != left_out)
        .map(|hand| (hand.clone(), mix(hand)))
        .collect();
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
    locked(handle, "", json!({"strategy": typed}));
    assert!(
        call_value(handle, TWICE_THE_POT).is_some(),
        "the hand left out fills up"
    );
    let but_one = folds();
    locked(
        handle,
        "",
        json!({"strategy": {(left_out): [0.5, 0.5, 0.0]}}),
    );
    assert!(
        call_value(handle, TWICE_THE_POT).is_none(),
        "every hand is named"
    );
    // What a call wins against the typed range, in shares of the pot; the folds of the cheapest 45 %.
    let scale = get(handle).unwrap().lock().unwrap().scale;
    let facing: Vec<(f64, f64, String)> = hands(handle, TWICE_THE_POT)
        .into_iter()
        .filter_map(|(hand, x)| {
            let (fold, call) = (x["action_ev"][0].as_f64()?, x["action_ev"][1].as_f64()?);
            Some(((call - fold) / scale, x["weight"].as_f64()?, hand))
        })
        .collect();
    let all: f64 = facing.iter().map(|hand| hand.1).sum();
    let given_up: f64 = facing
        .iter()
        .map(|(worth, weight, hand)| worth * weight * but_one[hand])
        .sum::<f64>()
        / all;
    let mut cheapest = facing.clone();
    cheapest.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut left = facing
        .iter()
        .map(|(_, weight, hand)| weight * but_one[hand])
        .sum::<f64>();
    let least: f64 = cheapest
        .iter()
        .map(|(worth, weight, _)| {
            let taken = weight.min(left);
            left -= taken;
            worth * taken
        })
        .sum::<f64>()
        / all;
    assert!(
        given_up - least < 0.005,
        "{} of the pot given up",
        given_up - least
    );
    close(&json!({"handle": handle})).unwrap();
}

/// Which hands count as set: those of the last nodelock with `partial`, which frees the others, and none of before an `unlock_all`.
#[test]
fn a_nodelock_forgets_the_hands_it_frees() {
    let handle = "rare-named";
    solved(handle, "dcfr");
    let value = json!({"strategy": {"all": [0.5, 0.5, 0.0], "JJ": [0.9, 0.0, 0.1]}});
    let deuces = json!({"2c2d": [1.0, 0.0, 0.0]});
    locked(handle, "", value.clone());
    assert!(call_value(handle, TWICE_THE_POT).is_none());
    locked(handle, "", json!({"strategy": deuces, "partial": true}));
    let named = |hand: &str| {
        let spot = get(handle).unwrap();
        let spot = spot.lock().unwrap();
        let (_, found) = lock::hands_named(&spot, hand);
        spot.kept.nodelocks.named("r:0").unwrap()[found[0]]
    };
    assert!(named("2c2d") && !named("JsJd"));
    locked(handle, "", value);
    lock::lock(&json!({"handle": handle, "unlock_all": true, "max_iterations": 0})).unwrap();
    locked(handle, "", json!({"strategy": deuces}));
    assert!(named("2c2d") && !named("JsJd"));
    close(&json!({"handle": handle})).unwrap();
}

/// A preview changes nothing, whatever stands beside it: each argument of `postflop_lock` is tried, and a new one has to be added here.
#[test]
fn a_preview_changes_nothing() {
    let handle = "preview-only";
    solved(handle, "dcfr");
    locked(handle, "", json!({"strategy": {"2c2d": [0.5, 0.5, 0.0]}}));
    let state = || {
        let spot = get(handle).unwrap();
        let spot = spot.lock().unwrap();
        let kept = (
            spot.kept.nodelocks.locked(),
            spot.kept.nodelocks.held(),
            spot.kept.stale.clone(),
            spot.kept.nodelocks.clone(),
        );
        (
            spot.engine.state().unwrap(),
            spot.engine.iteration().unwrap(),
            spot.results.ev.map(f64::to_bits),
            kept,
        )
    };
    let before = state();
    let tried = [
        ("strategy", json!({"all": [0.5, 0.4, 0.1]}), true),
        ("ranges", json!({"fold": "22"}), true),
        (
            "frequency",
            json!({"action": "fold", "frequency": 0.4}),
            true,
        ),
        ("frequencies", json!([0.4, null, 0.1]), true),
        (
            "painted",
            json!({"action": "fold", "hands": {"22": 0.5}}),
            true,
        ),
        ("partial", json!(true), true),
        ("unlock", json!(true), false),
        ("accuracy", json!(0.01), true),
        ("accuracy_of", json!("largest gain"), true),
        ("max_iterations", json!(100), true),
        ("check_every", json!(10), true),
        ("hands", json!(true), true),
        ("freeze_line", json!(true), true),
        ("earlier", json!("line"), true),
        ("all_runouts", json!(true), true),
        ("unlock_all", json!(true), false),
        ("undo", json!(true), false),
        ("undo_all", json!(true), false),
        ("fit", json!("exploit"), false),
        ("fit", json!("scale"), true),
    ];
    for (name, value, answered) in &tried {
        let mut args = json!({"handle": handle, "line": TWICE_THE_POT, "preview": true});
        if !["strategy", "ranges", "frequencies", "painted"].contains(name) {
            args["frequency"] = json!({"action": "fold", "frequency": 0.4});
        }
        args[*name] = value.clone();
        assert_eq!(
            lock::lock(&args).is_ok(),
            *answered,
            "{args}: {:?}",
            lock::lock(&args).err()
        );
        assert!(state() == before, "{args} changed the spot");
    }
    let schema = lock::lock_schema();
    for name in schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|name| !["handle", "line", "preview"].contains(&name.as_str()))
    {
        assert!(
            tried.iter().any(|(tried, ..)| tried == name),
            "{name} is not tried with preview"
        );
    }
    close(&json!({"handle": handle})).unwrap();
}

/// What there is to say stands in the preview as well as in the nodelock's own answer.
#[test]
fn a_preview_says_what_the_nodelock_would() {
    let handle = "preview-says";
    solved(handle, "dcfr");
    for (line, action) in [
        ("", TWICE_THE_POT),
        (TWICE_THE_POT, "fold"),
        ("bet 75", "fold"),
    ] {
        let asked = json!({"frequency": {"action": action, "frequency": 0.5}});
        let mut preview = json!({"handle": handle, "line": line, "preview": true});
        preview["frequency"] = asked["frequency"].clone();
        let shown = lock::lock(&preview).unwrap().json["warnings"].clone();
        assert_eq!(
            shown,
            locked(handle, line, asked).json["warnings"],
            "{line}"
        );
        assert_eq!(shown.is_null(), line == "bet 75", "{line}: {shown}");
        lock::lock(&json!({"handle": handle, "undo": true, "max_iterations": 20})).unwrap();
    }
    close(&json!({"handle": handle})).unwrap();
}

/// Of a bet that a file brings nodelocked nobody knows which hands were named: said.
#[test]
fn a_rare_bet_nodelocked_in_a_file_is_said() {
    let (handle, folder) = (
        "rare-file",
        theta_runtime::tempdir::TempDir::new("rare-file"),
    );
    solved(handle, "dcfr");
    locked(handle, "", json!({"strategy": {"2c2d": [1.0, 0.0, 0.0]}}));
    let fold = |handle: &str| {
        let asked = json!({"handle": handle, "line": TWICE_THE_POT, "preview": true, "frequency": {"action": "fold", "frequency": 0.45}});
        lock::lock(&asked).unwrap().json["warnings"]
            .to_string()
            .contains("the file does not say")
    };
    assert!(!fold(handle));
    let file = folder.join("x.theta").to_string_lossy().to_string();
    save(&json!({"handle": handle, "save": file})).unwrap();
    let opened = load(&json!({"file": file})).unwrap().json["handle"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(fold(&opened));
    [handle, &opened]
        .into_iter()
        .for_each(|handle| drop(close(&json!({"handle": handle}))));
}

/// On a board with interchangeable suits twins take the same, on a river too; a nodelock of one hand of a suit sets them apart (KhQh blocks AhKh), and they are then
/// ranked each by its own EV.
#[test]
fn twins_share_until_a_nodelock_sets_them_apart() {
    let handle = "twins";
    solve(&json!({"handle": handle, "board": "9s6s2cKc", "pot": 100, "ante": 0, "stack": 150, "oop_range": "AKs,QQ,99,66,A9s,T8s", "ip_range": "QJs,KQs,JJ,TT,K9s,87s,A5s",
        "bets": {"turn": {"bet": "75"}, "river": {"bet": "75"}}, "accuracy": 0.3, "max_iterations": 1500, "threads": 1, "device": "cpu"})).unwrap();
    let mixes = |line: &str| {
        lock::lock(&json!({"handle": handle, "line": line, "preview": true, "frequency": {"action": "fold", "frequency": 0.37}})).unwrap().json["strategy"].clone()
    };
    for line in [
        "bet 75",
        "bet 75, call, 2h, bet 75",
        "check, check, 3c, bet 75",
    ] {
        let mixes = mixes(line);
        let together = if line.contains("2h") {
            vec![]
        } else {
            vec![("QhJh", "QdJd"), ("JsJh", "JsJd"), ("KhQh", "KdQd")]
        };
        assert!(
            together.iter().all(|(x, y)| mixes[x] == mixes[y]),
            "{line}: {mixes}"
        );
    }
    let strategy = json!({"all": [1.0, 0.0], "AhKh": [0.0, 1.0], "QQ": [0.0, 1.0]});
    lock::lock(&json!({"handle": handle, "line": "", "strategy": strategy, "max_iterations": 300}))
        .unwrap();
    let first = {
        let spot = get(handle).unwrap();
        let mut spot = spot.lock().unwrap();
        let path = resolve(&mut spot, "bet 75").unwrap().0;
        let actions = spot.actions(&path).unwrap();
        let hands = lock::hands_to_set(&mut spot, &path, 1, &[], &actions).unwrap();
        ["KhQh", "KdQd"].map(|name| {
            hands
                .iter()
                .find(|hand| spot.hands[hand.at] == name)
                .map(|hand| hand.first_twin)
                .unwrap()
        })
    };
    assert_ne!(first[0], first[1]);
    close(&json!({"handle": handle})).unwrap();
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
