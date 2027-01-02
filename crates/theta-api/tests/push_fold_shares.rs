//! Push/fold solves: a nodelock to shares of the range (`frequency_locks`, the step `frequency_lock`) goes by the rule of `postflop_lock`, and the quiz's
//! verdict (`quiz_grade`) does not depend on the unit that the EVs are shown in.

use serde_json::{json, Value};
use theta_preflop::hands::{class_weight, NUM_CLASSES};

fn nash(more: Value) -> Result<Value, String> {
    let mut args = json!({
        "stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "tree": {"type": "push_fold"},
        "iterations": 300, "full": true, "detail": ["evs", "reach", "locks", "table"], "cache": false,
    });
    args.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    theta_api::call("nash", &args).map(|answer| answer.json)
}

fn numbers(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap_or(f64::NAN))
        .collect()
}

/// How often the hands that get to `node` take its action.
fn share(node: &Value, action: usize) -> f64 {
    let (reach, played) = (
        numbers(&node["reach"]),
        numbers(&node["actions"][action]["strategy"]),
    );
    let of = |weight: &dyn Fn(usize) -> f64| {
        (0..NUM_CLASSES)
            .map(|class| reach[class] * f64::from(class_weight(class)) * weight(class))
            .sum::<f64>()
    };
    of(&|class| played[class]) / of(&|_| 1.0)
}

fn push(node: &Value) -> usize {
    node["actions"]
        .as_array()
        .unwrap()
        .iter()
        .position(|action| action["action"] != "F")
        .unwrap()
}

#[test]
fn the_hands_that_lose_least_take_the_share() {
    let solved = nash(json!({})).unwrap();
    let action = push(&solved["nodes"][0]);
    let targets = |share: f64| {
        (0..2)
            .map(|k| if k == action { share } else { -1.0 })
            .collect::<Vec<_>>()
    };
    for wanted in [0.2, 0.8] {
        let lock = json!({"node": 0, "targets": targets(wanted)});
        let by_step = nash(json!({"steps": [{"frequency_lock": lock}]})).unwrap();
        let node = &by_step["nodes"][0];
        assert!(
            (share(node, action) - wanted).abs() < 1e-9,
            "{wanted}: {}",
            share(node, action)
        );
        assert!(
            node["actions"][action]["locked"] == true
                && node["actions"][1 - action]["locked"] == false
        );
        // No hand left out gains more by the action than one that takes it.
        let (ev, played) = (
            numbers(&solved["nodes"][0]["actions"][action]["ev"]),
            numbers(&node["actions"][action]["strategy"]),
        );
        let least_in = (0..NUM_CLASSES)
            .filter(|&class| played[class] > 0.0)
            .map(|class| ev[class])
            .fold(f64::INFINITY, f64::min);
        let most_out = (0..NUM_CLASSES)
            .filter(|&class| played[class] < 1.0)
            .map(|class| ev[class])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            least_in >= most_out - 1e-9,
            "{wanted}: {least_in} in, {most_out} out"
        );
        // Solved on, the share stays and the other player answers it.
        let on =
            nash(json!({"steps": [{"frequency_lock": lock}, {"iterate": {"iterations": 300}}]}))
                .unwrap();
        assert!((share(&on["nodes"][0], action) - wanted).abs() < 1e-9);
        let calls = |answer: &Value| {
            let node = answer["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["path"] == "[R10]")
                .unwrap();
            share(node, push(node))
        };
        assert!(
            (calls(&on) > calls(&solved)) == (wanted > share(&solved["nodes"][0], action)),
            "{wanted}: {} and {}",
            calls(&on),
            calls(&solved)
        );
        // As an argument of the call.
        let by_call = nash(json!({"frequency_locks": [lock], "lock_after": 300})).unwrap();
        assert!((share(&by_call["nodes"][0], action) - wanted).abs() < 1e-9);
    }
}

#[test]
fn minus_one_everywhere_unlocks_and_nonsense_is_refused() {
    let steps = json!([{"frequency_lock": {"node": 0, "targets": [0.7, 0.3]}}, {"frequency_lock": {"node": 0, "targets": [-1, -1]}}]);
    let node = nash(json!({"steps": steps})).unwrap()["nodes"][0].clone();
    assert!((0..2).all(|action| node["actions"][action]["locked"] == false));
    for lock in [
        json!({"node": 0, "targets": [0.5]}),
        json!({"node": 0, "targets": [0.5, 0.7]}),
        json!({"node": 0, "targets": [0.5, 0.2]}),
        json!({"node": 0, "targets": [1.5, -1]}),
        json!({"node": 0, "targets": [-1, -1], "edge": [0, 0.5]}),
    ] {
        assert!(
            nash(json!({"steps": [{"frequency_lock": lock}]})).is_err(),
            "{lock}"
        );
        assert!(nash(json!({"frequency_locks": [lock]})).is_err(), "{lock}");
    }
}

/// Under $100,000 in prizes a loss of $0.06 was a mistake, and of 0.05 % of them ($50) none: the app held the loss against 0.05 of whatever was shown.
#[test]
fn a_verdict_is_the_same_in_every_unit() {
    let prizes = json!({"stacks": [10, 10, 10], "equity": {"model": "icm", "payouts": [50000, 30000, 20000]}});
    let answers: Vec<Value> = [None, Some("table_equity"), Some("regular_prizes")]
        .into_iter()
        .map(|display| {
            let mut args = prizes.clone();
            if let Some(display) = display {
                args["display"] = json!(display);
            }
            nash(args).unwrap()
        })
        .collect();
    let verdicts = |answer: &Value| -> Vec<(String, f64)> {
        let node = &answer["nodes"][0];
        let rows: Vec<(Vec<f64>, Vec<f64>)> = (0..2)
            .map(|action| {
                (
                    numbers(&node["actions"][action]["strategy"]),
                    numbers(&node["actions"][action]["ev"]),
                )
            })
            .collect();
        (0..NUM_CLASSES)
            .flat_map(|class| (0..2).map(move |action| (class, action)))
            .map(|(class, action)| {
                let of = |k: usize| (rows[k].0[class], rows[k].1[class]);
                let graded = theta_api::call(
                    "quiz_grade",
                    &json!({"strategy": [of(0).0, of(1).0], "evs": [of(0).1, of(1).1], "action": action, "pot_swing": node["table"]["pot_swing"]}),
                );
                let graded = graded.unwrap().json;
                (graded["verdict"].as_str().unwrap().to_string(), graded["ev_loss_pct_pot"].as_f64().unwrap())
            })
            .collect()
    };
    let first = verdicts(&answers[0]);
    for name in ["best", "close", "mistake"] {
        assert!(
            first.iter().any(|(verdict, _)| verdict == name),
            "no {name} to compare"
        );
    }
    for other in &answers[1..] {
        for ((verdict, loss), (same, as_much)) in first.iter().zip(verdicts(other)) {
            assert!(
                (loss - as_much).abs() < 1e-6 * loss.max(1.0),
                "{loss} and {as_much} % of the pot"
            );
            assert!(
                *verdict == same || (loss - 1.0).abs() < 1e-6,
                "{verdict} and {same} at {loss} %"
            );
        }
    }
    let chips = nash(json!({})).unwrap();
    assert_eq!(chips["nodes"][0]["table"]["pot_swing"], 1.5);
}

/// ICM written out: who comes first by his share of the chips, and so on for the places after it.
fn icm_by_hand(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    let Some((first, later)) = payouts.split_first() else {
        return vec![0.0; stacks.len()];
    };
    let all: f64 = stacks.iter().sum();
    let mut equity = vec![0.0; stacks.len()];
    for winner in (0..stacks.len()).filter(|&seat| stacks[seat] > 0.0) {
        let chance = stacks[winner] / all;
        let mut others = stacks.to_vec();
        others[winner] = 0.0;
        equity[winner] += chance * first;
        if others.iter().any(|&stack| stack > 0.0) {
            let after = icm_by_hand(&others, later);
            equity
                .iter_mut()
                .zip(after)
                .for_each(|(equity, after)| *equity += chance * after);
        }
    }
    equity
}

/// The quiz held a loss against the pot's share of the chips, of all the equities: up to 4.3 times what the pot is worth there by ICM, and a fold that
/// loses 4 % of it was close.
#[test]
fn the_pot_is_worth_what_icm_says() {
    // The first decision of BTN, SB and BB: the blinds are posted.
    let behind = [40.0, 9.5, 4.0];
    let by_hand = |payouts: &[f64]| {
        let has = |winner: usize| {
            let mut stacks = behind;
            stacks[winner] += 1.5;
            icm_by_hand(&stacks, payouts)[0]
        };
        has(0) - (has(1) + has(2)) / 2.0
    };
    let first = |payouts: Value| {
        nash(json!({"stacks": [40, 10, 5], "equity": {"model": "icm", "payouts": payouts}}))
            .unwrap()["nodes"][0]
            .clone()
    };
    let swing = |node: &Value| node["table"]["pot_swing"].as_f64().unwrap();
    let ladder = first(json!([50, 30, 20]));
    assert!(
        (swing(&ladder) - by_hand(&[50.0, 30.0, 20.0])).abs() < 1e-9,
        "{} and {}",
        swing(&ladder),
        by_hand(&[50.0, 30.0, 20.0])
    );
    // Of the chips the pot is 1.5 / 55 of 100: several times as much.
    assert!(swing(&ladder) * 3.0 < 150.0 / 55.0, "{}", swing(&ladder));
    let verdict = |node: &Value, part_of_the_pot: f64| {
        let asked = json!({"strategy": [0, 1], "evs": [0, part_of_the_pot * swing(node)], "action": 0, "pot_swing": swing(node)});
        theta_api::call("quiz_grade", &asked).unwrap().json["verdict"].clone()
    };
    assert_eq!(
        [0.009, 0.011, 0.04].map(|part| verdict(&ladder, part)),
        ["close", "mistake", "mistake"]
    );
    // Winner takes all: chips are the prize, and the pot is worth its share of them.
    let one_prize = first(json!([100]));
    assert!(
        (swing(&one_prize) - 150.0 / 55.0).abs() < 1e-9,
        "{}",
        swing(&one_prize)
    );
}

/// Three-handed with a call and a raise: the SB's decision after the button's fold.
fn three_actions(more: Value) -> Value {
    let mut args = json!({"stacks": [20, 20, 20], "tree": {"type": "general", "sizes_open_bu": "2bb", "sizes_open_sb": "2.5bb"}, "iterations": 400});
    args.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    nash(args).unwrap()
}

fn at<'a>(answer: &'a Value, path: &str) -> &'a Value {
    answer["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["path"] == path)
        .unwrap()
}

#[test]
fn of_three_actions_the_range_gives_up_least_and_the_free_ones_share_the_rest() {
    let solved = three_actions(json!({}));
    let worth: Vec<Vec<f64>> = (0..3)
        .map(|action| numbers(&at(&solved, "[F]")["actions"][action]["ev"]))
        .collect();
    let before: Vec<Vec<f64>> = (0..3)
        .map(|action| numbers(&at(&solved, "[F]")["actions"][action]["strategy"]))
        .collect();
    let locked = |targets: [f64; 3]| {
        let answer = three_actions(
            json!({"steps": [{"frequency_lock": {"node": "F", "targets": targets}}]}),
        );
        let node = at(&answer, "[F]").clone();
        for (action, target) in targets
            .into_iter()
            .enumerate()
            .filter(|(_, target)| *target >= 0.0)
        {
            assert!(
                (share(&node, action) - target).abs() < 1e-9,
                "{targets:?}: {}",
                share(&node, action)
            );
            assert_eq!(node["actions"][action]["locked"], true);
        }
        (0..3)
            .map(|action| numbers(&node["actions"][action]["strategy"]))
            .collect::<Vec<_>>()
    };
    // The fold alone: the hands that lose least against the best of the others; call and raise share what is left as they did.
    let fold = locked([0.5, -1.0, -1.0]);
    let gain = |class: usize| worth[0][class] - worth[1][class].max(worth[2][class]);
    let of = |does: &dyn Fn(usize) -> bool| {
        (0..NUM_CLASSES)
            .filter(|&class| does(class))
            .map(gain)
            .collect::<Vec<_>>()
    };
    let (folds, goes_on) = (
        of(&|class| fold[0][class] > 0.0),
        of(&|class| fold[0][class] < 1.0),
    );
    assert!(
        folds.iter().copied().fold(f64::INFINITY, f64::min)
            >= goes_on.iter().copied().fold(f64::NEG_INFINITY, f64::max) - 1e-9
    );
    for class in (0..NUM_CLASSES)
        .filter(|&class| fold[0][class] < 1.0 && before[1][class] + before[2][class] > 0.01)
    {
        let part = |rows: &[Vec<f64>]| rows[1][class] / (rows[1][class] + rows[2][class]);
        assert!(
            (part(&fold) - part(&before)).abs() < 1e-9,
            "class {class}: {} and {}",
            part(&fold),
            part(&before)
        );
    }
    // Two at once: no two hands could change places and give up less.
    let two = locked([0.4, -1.0, 0.3]);
    for (one, other) in (0..3)
        .flat_map(|one| (0..3).map(move |other| (one, other)))
        .filter(|(one, other)| one != other)
    {
        for first in (0..NUM_CLASSES).filter(|&class| two[one][class] > 1e-9) {
            for second in (0..NUM_CLASSES).filter(|&class| two[other][class] > 1e-9) {
                let (is, would_be) = (
                    worth[one][first] + worth[other][second],
                    worth[other][first] + worth[one][second],
                );
                assert!(
                    is >= would_be - 1e-7,
                    "classes {first} and {second}, actions {one} and {other}: {is} and {would_be}"
                );
            }
        }
    }
}

#[test]
fn another_nodelock_stays_or_is_said_to_go() {
    let raise = json!({"lock": {"node": "F", "action": 2, "range": "AA,KK"}});
    let fold = json!({"frequency_lock": {"node": "F", "targets": [0.5, -1, -1]}});
    let answer = three_actions(json!({"steps": [raise, fold]}));
    let node = at(&answer, "[F]");
    assert!((share(node, 0) - 0.5).abs() < 1e-9);
    assert_eq!(
        [0, 1, 2].map(|action| node["actions"][action]["locked"].clone()),
        [true, false, true]
    );
    assert_eq!(node["actions"][2]["range"], "KK+");
    assert!(answer["warnings"].is_null(), "{}", answer["warnings"]);
    // No room is left: the call is nodelocked too.
    let call = json!({"lock": {"node": "F", "action": 1, "range": "22+"}});
    let answer = three_actions(json!({"steps": [raise, call, fold]}));
    assert_eq!(answer["warnings"][0]["code"], "nodelock_replaced");
    assert_eq!(
        [0, 1, 2].map(|action| at(&answer, "[F]")["actions"][action]["locked"].clone()),
        [true, false, false]
    );
}

#[test]
fn a_decision_nobody_gets_to_says_so() {
    let never = json!({"frequency_lock": {"node": 0, "targets": [1, 0]}});
    let fold = json!({"frequency_lock": {"node": "R10", "targets": [0.5, -1]}});
    let answer = nash(json!({"steps": [never, {"iterate": {"iterations": 10}}, fold]})).unwrap();
    assert_eq!(
        answer["warnings"][0]["code"], "no_ev_here",
        "{}",
        answer["warnings"]
    );
    assert!((share(at(&answer, "[R10]"), 0) - 0.5).abs() < 1e-9);
}

/// A lock that is given with the call picked its hands before the EVs meant anything: the small blind jammed 72o and folded aces.
#[test]
fn the_hands_are_chosen_once_the_evs_say_which() {
    let call = |more: Value| {
        let mut args = json!({"stacks": [25, 25, 25], "iterations": 400, "frequency_locks": [{"node": "[F]", "targets": [-1, 0.25]}]});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        nash(args)
    };
    let jams = |answer: &Value| numbers(&at(answer, "[F]")["actions"][1]["strategy"]);
    let class = |name: &str| {
        (0..NUM_CLASSES)
            .find(|&class| theta_preflop::hands::class_name(class) == name)
            .unwrap()
    };
    for given in [json!({}), json!({"lock_after": 400})] {
        let answer = call(given).unwrap();
        assert!((share(at(&answer, "[F]"), 1) - 0.25).abs() < 1e-9);
        assert_eq!(
            ["AA", "AKs", "A9s", "72o", "73o"].map(|name| jams(&answer)[class(name)]),
            [1.0, 1.0, 1.0, 0.0, 0.0]
        );
    }
    let refused = call(json!({"lock_after": 1})).unwrap_err();
    assert!(
        refused.contains("do not say yet which hands to choose"),
        "{refused}"
    );
    // After another nodelock too: that one says nothing of the EVs.
    let both = json!([{"lock": {"node": 0, "action": 1, "range": "22+"}}, {"frequency_lock": {"node": "[F]", "targets": [-1, 0.25]}}]);
    assert!(
        call(json!({"frequency_locks": [], "iterations": 1, "steps": both}))
            .unwrap_err()
            .contains("do not say yet which hands to choose")
    );
    let step = json!({"frequency_locks": [], "iterations": 1, "steps": [{"frequency_lock": {"node": "[F]", "targets": [-1, 0.25]}}]});
    assert!(call(step)
        .unwrap_err()
        .contains("do not say yet which hands to choose"));
}

/// Shares that add up to more than all: refused by both engines. The full tree said it was set, and ended at other numbers.
#[test]
fn shares_over_one_are_refused_by_both_engines() {
    for engine in ["enumerated", "monte_carlo"] {
        let lock = json!([{"node": 0, "targets": [0.6, 0.6]}]);
        let refused = nash(json!({"engine": engine, "iterations": 1000, "frequency_locks": lock}))
            .unwrap_err();
        assert!(refused.contains("adding up to 1"), "{engine}: {refused}");
    }
}

/// How exact a solve is goes by what the pot before the first action is worth to each player. It went by the pot's share of the chips: 3.6 times too
/// good on this table.
#[test]
fn the_accuracy_is_a_share_of_what_the_pot_is_worth() {
    let solved = |payouts: Value, more: Value| {
        let mut args = json!({"stacks": [20, 10, 15], "ante": 1, "ante_type": "bb_blind_first", "equity": {"model": "icm", "payouts": payouts}, "iterations": 20, "mode": "default"});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        nash(args).unwrap()
    };
    let ladder = solved(json!([50, 30, 20]), json!({}));
    // The blinds and the ante are posted; who wins them has them, and the others what they have left.
    let by_hand = |payouts: &[f64], player: usize| {
        let has = |winner: usize| {
            let mut stacks = [20.0, 9.5, 13.0];
            stacks[winner] += 2.5;
            icm_by_hand(&stacks, payouts)[player]
        };
        has(player)
            - (0..3)
                .filter(|&winner| winner != player)
                .map(has)
                .sum::<f64>()
                / 2.0
    };
    let swings = numbers(&ladder["pot_swings"]);
    assert!(
        (0..3).all(|player| (swings[player] - by_hand(&[50.0, 30.0, 20.0], player)).abs() < 1e-9),
        "{swings:?}"
    );
    let shares = numbers(&ladder["exploitability"])
        .into_iter()
        .zip(&swings)
        .map(|(gain, pot)| gain / pot * 100.0);
    let said = |answer: &Value| answer["accuracy"]["exploitability_pct"].as_f64().unwrap();
    assert!(
        (said(&ladder) - shares.fold(0.0, f64::max)).abs() < 1e-9 && said(&ladder) > 0.1,
        "{}",
        ladder["accuracy"]
    );
    // In another unit it says the same.
    let percent = solved(json!([50, 30, 20]), json!({"display": "regular_prizes"}));
    assert!(
        (said(&percent) - said(&ladder)).abs() < 1e-6,
        "{} and {}",
        said(&percent),
        said(&ladder)
    );
    // Winner takes all: chips are the prize, and the pot is its share of them.
    let one_prize = solved(json!([100]), json!({}));
    assert!(
        numbers(&one_prize["pot_swings"])
            .into_iter()
            .all(|swing| (swing - 2.5 / 45.0 * 100.0).abs() < 1e-9),
        "{}",
        one_prize["pot_swings"]
    );
    // Every place pays the same: the pot is worth nothing, and nobody gains anything.
    let nothing = solved(json!([10, 10, 10]), json!({}));
    assert_eq!(
        (&nothing["pot_swings"], said(&nothing)),
        (&json!([null, null, null]), 0.0)
    );
}

/// A decision hardly anybody gets to is not solved as well as the hand: more iterations hardly help, so the nodelock is done and the answer says so.
#[test]
fn rough_evs_at_a_rare_decision_are_said_and_not_refused() {
    let folder = theta_runtime::tempdir::TempDir::new("rough-evs");
    let file = folder.join("hand.theta").to_string_lossy().into_owned();
    let solved = three_actions(json!({"save": file}));
    let (mut said, mut silent) = (0, 0);
    for node in solved["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["type"] == "decision")
    {
        let actions = node["actions"].as_array().unwrap().len();
        if actions < 2 {
            continue;
        }
        let targets: Vec<f64> = (0..actions)
            .map(|action| if action == 0 { 0.5 } else { -1.0 })
            .collect();
        let asked = json!({"path": file, "full": true, "detail": ["reach"], "steps": [{"frequency_lock": {"node": node["path"], "targets": targets}}]});
        let answer = theta_api::call("load", &asked).unwrap().json;
        let path = node["path"].as_str().unwrap();
        assert!((share(at(&answer, path), 0) - 0.5).abs() < 1e-9, "{path}");
        let codes: Vec<&str> = answer["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|warning| warning["code"].as_str())
            .collect();
        if codes.contains(&"rough_evs") {
            assert!(
                node["rare"].as_str().is_some()
                    || node["reached"]
                        .as_f64()
                        .is_none_or(|reached| reached < 0.05),
                "{path}: {node}"
            );
            said += 1;
        } else {
            silent += 1;
        }
    }
    assert!(said > 0 && silent > said, "{said} rough, {silent} not");
}

/// A milestone satellite in which a player has his seat already: the pot is worth nothing to him. Gains were divided by a trillionth of what he has:
/// "accurate to 47566662305.9 % of the pot", and a nodelock refused for ever.
#[test]
fn a_player_whose_pot_is_worth_nothing_has_no_share_of_it() {
    let satellite = |stacks: Value, target: f64, more: Value| {
        let mut args = json!({"stacks": stacks, "big_blind": 200, "small_blind": 100, "iterations": 150, "mode": "default",
            "equity": {"model": "satellite", "seats": 2, "seat_value": 100, "milestone": {"target": target}}});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        nash(args).unwrap()
    };
    let said = |answer: &Value| answer["accuracy"]["exploitability_pct"].as_f64().unwrap();
    let solved = satellite(json!([3000, 900, 1600]), 2900.0, json!({}));
    assert!(
        solved["pot_swings"][0].is_null() && solved["pot_swings"][1].as_f64().unwrap() > 0.1,
        "{}",
        solved["pot_swings"]
    );
    assert!(said(&solved) < 5.0, "{}", solved["accuracy"]);
    let lock = json!([{"frequency_lock": {"node": "[F]", "targets": [-1, 0.5]}}]);
    let locked = satellite(json!([3000, 900, 1600]), 2900.0, json!({"steps": lock}));
    assert!((share(at(&locked, "[F]"), 1) - 0.5).abs() < 1e-9);
    let early = satellite(
        json!([2600, 900, 1500, 1200]),
        2500.0,
        json!({"iterations": 3}),
    );
    assert!(said(&early) < 1000.0, "{}", early["accuracy"]);
}

/// Iterations after a nodelock: the others have begun to answer it, and whether the EVs carry is asked again.
#[test]
fn what_carried_before_iterations_is_asked_again() {
    let jam_trash = json!({"lock": {"node": 0, "action": 1, "range": "72o,83o,92o"}});
    let one_more = json!({"iterate": {"iterations": 1, "reset": true}});
    let share = json!({"frequency_lock": {"node": "R10", "targets": [0.5, -1]}});
    assert!(nash(json!({"steps": [jam_trash, share]})).is_ok());
    assert!(nash(json!({"steps": [jam_trash, one_more, share]}))
        .unwrap_err()
        .contains("do not say yet which hands to choose"));
}

/// A player with 900,000 chips beside 900 and 1,600, two seats: his pot is worth next to nothing and the others' a good part of a seat. With everybody's
/// gains held against the pot of one of them a nodelock at the second decision was refused ("495.5 % of the pot").
#[test]
fn each_gain_goes_by_the_players_own_pot() {
    let lock = json!([{"frequency_lock": {"node": "[F]", "targets": [-1, 0.5]}}]);
    let satellite = json!({"model": "satellite", "seats": 2, "seat_value": 100});
    let answer = nash(
        json!({"stacks": [900000, 900, 1600], "big_blind": 200, "small_blind": 100, "equity": satellite, "iterations": 150, "steps": lock}),
    );
    let answer = answer.unwrap();
    let swings = numbers(&answer["pot_swings"]);
    assert!(swings[0] < 0.01 * swings[1], "{swings:?}");
    assert!((share(at(&answer, "[F]"), 1) - 0.5).abs() < 1e-9);
}

/// Two equal prizes, three stacks of 10 bb: everybody has something to win when the hand begins, but for the big blind who faces two all-ins a fold is as
/// good as the pot won. A call there lost "40,882,730,750,790 % of the pot".
#[test]
fn a_pot_that_is_worth_nothing_inside_the_hand() {
    let asked = |more: Value| {
        let mut args = json!({"stacks": [10, 10, 10], "max_active": 3, "equity": {"model": "icm", "payouts": [50, 50]}, "mode": "default"});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        nash(args).unwrap()
    };
    let solved = asked(json!({}));
    assert!(
        numbers(&solved["pot_swings"])
            .into_iter()
            .all(|swing| swing > 1.0),
        "{}",
        solved["pot_swings"]
    );
    let accuracy = solved["accuracy"]["exploitability_pct"].as_f64().unwrap();
    assert!(accuracy > 0.0 && accuracy < 1.0, "{accuracy}");
    let node = at(&solved, "[R10, C9.5]");
    assert!(node["table"]["pot_swing"].is_null(), "{}", node["table"]);
    let of = |action: usize, what: &str| node["actions"][action][what][12].clone();
    let graded = |action: usize| {
        let args = json!({"strategy": [of(0, "strategy"), of(1, "strategy")], "evs": [of(0, "ev"), of(1, "ev")], "action": action, "pot_swing": node["table"]["pot_swing"]});
        theta_api::call("quiz_grade", &args).unwrap().json
    };
    let (fold, call) = (graded(0), graded(1));
    assert_eq!(
        [&fold["verdict"], &fold["ev_loss_pct_pot"]],
        [&json!("best"), &Value::Null]
    );
    assert_eq!(
        [&call["verdict"], &call["ev_loss_pct_pot"]],
        [&json!("mistake"), &Value::Null]
    );
    assert!(call["ev_loss"].as_f64().unwrap() > 1.0, "{call}");
    let locked = asked(
        json!({"steps": [{"frequency_lock": {"node": "[R10, C9.5]", "targets": [-1, 0.5]}}]}),
    );
    assert!((share(at(&locked, "[R10, C9.5]"), 1) - 0.5).abs() < 1e-9);
}

/// Of a pot worth nothing there is no share, after the flop as before it: 0 % where nobody gains (it was what doubles are off by over a trillionth).
#[test]
fn a_pot_worth_nothing_says_the_same_before_and_after_the_flop() {
    let spot = |payouts: Value| {
        let args = json!({"board": "KsQd7h4s2c", "pot": 6, "stack": 10, "small_blind": 0.5, "big_blind": 1, "ante": 0, "bunching": "none", "oop_range": "AA,KJ,JTs", "ip_range": "QQ,AK,T9s",
            "bets": {"river": {"bet": "50,a", "raise": ""}}, "equity": {"model": "icm", "payouts": payouts}, "table": {"stacks": [10, 10]},
            "accuracy": 0.5, "max_iterations": 50, "device": "cpu", "mode": "default"});
        let solved = theta_api::call("postflop_solve", &args).unwrap().json;
        let node = theta_api::call(
            "postflop_node",
            &json!({"handle": solved["handle"], "line": ""}),
        )
        .unwrap()
        .json;
        (solved, node)
    };
    let (solved, node) = spot(json!([10, 10]));
    assert_eq!(
        [&solved["pot_value"], &node["pot_value"], &node["pot_swing"]],
        [&Value::Null; 3]
    );
    assert_eq!(
        [
            &solved["exploitability_pct"],
            &solved["worst_gain"]["gain_pct"],
            &solved["accuracy"]["exploitability_pct"]
        ],
        [&json!(0.0); 3],
        "{}",
        solved["accuracy"]
    );
    let (solved, node) = spot(json!([10, 5]));
    assert!(
        [&solved["pot_value"], &node["pot_value"], &node["pot_swing"]]
            .iter()
            .all(|worth| worth.as_f64().unwrap() > 0.1),
        "{node}"
    );
    assert!(
        solved["exploitability_pct"].as_f64().unwrap() < 5.0,
        "{}",
        solved["exploitability_pct"]
    );
}

/// A seat that is safe, at the first decision and where hands are raised and called.
#[test]
fn a_safe_seat_in_every_tree() {
    for tree in [json!({"type": "push_fold"}), json!({"type": "general"})] {
        let equity = json!({"model": "satellite", "seats": 2, "seat_value": 100, "milestone": {"target": 2900}});
        let lock = json!([{"frequency_lock": {"node": 0, "targets": [0.5]}}]);
        let hand = json!({"stacks": [3000, 900, 1600], "big_blind": 200, "small_blind": 100, "equity": equity, "tree": tree, "iterations": 300, "mode": "default"});
        let solved = nash(hand.clone()).unwrap();
        let actions = solved["nodes"][0]["actions"].as_array().unwrap().len();
        let said = solved["accuracy"]["exploitability_pct"].as_f64().unwrap();
        assert!(
            solved["pot_swings"][0].is_null() && said < 20.0,
            "{tree}: {}",
            solved["accuracy"]
        );
        let mut locked = hand;
        locked["steps"] = lock;
        locked["steps"][0]["frequency_lock"]["targets"] = json!((0..actions)
            .map(|action| if action == 0 { 0.5 } else { -1.0 })
            .collect::<Vec<_>>());
        match nash(locked) {
            Ok(answer) => assert!((share(&answer["nodes"][0], 0) - 0.5).abs() < 1e-9, "{tree}"),
            // (Only ever by a share a person can read.)
            Err(why) => assert!(
                said > 1.0 && why.contains("can still gain"),
                "{tree}: {why}"
            ),
        }
    }
}
