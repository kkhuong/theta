//! Push/fold solves: a nodelock to shares of the range (`frequency_locks`, the step `frequency_lock`) goes by the rule of `postflop_lock`, and the quiz's
//! verdict (`quiz_grade`) does not depend on the unit that the EVs are shown in.

use serde_json::{json, Value};
use theta_preflop::hands::{class_weight, NUM_CLASSES};

fn nash(more: Value) -> Result<Value, String> {
    let mut args = json!({
        "stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "tree": {"type": "push_fold"},
        "iterations": 300, "full": true, "detail": ["evs", "reach", "locks", "table"], "cache": false,
    });
    args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    theta_api::call("nash", &args).map(|answer| answer.json)
}

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

/// How often the hands that get to `node` take its action.
fn share(node: &Value, action: usize) -> f64 {
    let (reach, played) = (numbers(&node["reach"]), numbers(&node["actions"][action]["strategy"]));
    let of = |weight: &dyn Fn(usize) -> f64| (0..NUM_CLASSES).map(|class| reach[class] * f64::from(class_weight(class)) * weight(class)).sum::<f64>();
    of(&|class| played[class]) / of(&|_| 1.0)
}

fn push(node: &Value) -> usize {
    node["actions"].as_array().unwrap().iter().position(|action| action["action"] != "F").unwrap()
}

#[test]
fn the_hands_that_lose_least_take_the_share() {
    let solved = nash(json!({})).unwrap();
    let action = push(&solved["nodes"][0]);
    let targets = |share: f64| (0..2).map(|k| if k == action { share } else { -1.0 }).collect::<Vec<_>>();
    for wanted in [0.2, 0.8] {
        let lock = json!({"node": 0, "targets": targets(wanted)});
        let by_step = nash(json!({"steps": [{"frequency_lock": lock}]})).unwrap();
        let node = &by_step["nodes"][0];
        assert!((share(node, action) - wanted).abs() < 1e-9, "{wanted}: {}", share(node, action));
        assert!(node["actions"][action]["locked"] == true && node["actions"][1 - action]["locked"] == false);
        // No hand left out gains more by the action than one that takes it.
        let (ev, played) = (numbers(&solved["nodes"][0]["actions"][action]["ev"]), numbers(&node["actions"][action]["strategy"]));
        let least_in = (0..NUM_CLASSES).filter(|&class| played[class] > 0.0).map(|class| ev[class]).fold(f64::INFINITY, f64::min);
        let most_out = (0..NUM_CLASSES).filter(|&class| played[class] < 1.0).map(|class| ev[class]).fold(f64::NEG_INFINITY, f64::max);
        assert!(least_in >= most_out - 1e-9, "{wanted}: {least_in} in, {most_out} out");
        // Solved on, the share stays and the other player answers it.
        let on = nash(json!({"steps": [{"frequency_lock": lock}, {"iterate": {"iterations": 300}}]})).unwrap();
        assert!((share(&on["nodes"][0], action) - wanted).abs() < 1e-9);
        let calls = |answer: &Value| {
            let node = answer["nodes"].as_array().unwrap().iter().find(|node| node["path"] == "[R10]").unwrap();
            share(node, push(node))
        };
        assert!((calls(&on) > calls(&solved)) == (wanted > share(&solved["nodes"][0], action)), "{wanted}: {} and {}", calls(&on), calls(&solved));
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
        assert!(nash(json!({"steps": [{"frequency_lock": lock}]})).is_err(), "{lock}");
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
        let rows: Vec<(Vec<f64>, Vec<f64>)> = (0..2).map(|action| (numbers(&node["actions"][action]["strategy"]), numbers(&node["actions"][action]["ev"]))).collect();
        (0..NUM_CLASSES)
            .flat_map(|class| (0..2).map(move |action| (class, action)))
            .map(|(class, action)| {
                let of = |k: usize| (rows[k].0[class], rows[k].1[class]);
                let graded = theta_api::call(
                    "quiz_grade",
                    &json!({"strategy": [of(0).0, of(1).0], "evs": [of(0).1, of(1).1], "action": action, "pot_value": node["table"]["pot_value"]}),
                );
                let graded = graded.unwrap().json;
                (graded["verdict"].as_str().unwrap().to_string(), graded["ev_loss_pct_pot"].as_f64().unwrap())
            })
            .collect()
    };
    let first = verdicts(&answers[0]);
    for name in ["best", "close", "mistake"] {
        assert!(first.iter().any(|(verdict, _)| verdict == name), "no {name} to compare");
    }
    for other in &answers[1..] {
        for ((verdict, loss), (same, as_much)) in first.iter().zip(verdicts(other)) {
            assert!((loss - as_much).abs() < 1e-6 * loss.max(1.0), "{loss} and {as_much} % of the pot");
            assert!(*verdict == same || (loss - 1.0).abs() < 1e-6, "{verdict} and {same} at {loss} %");
        }
    }
    // 1.5 big blinds of 30, of $100,000.
    assert!((answers[0]["nodes"][0]["table"]["pot_value"].as_f64().unwrap() - 5000.0).abs() < 1e-6);
    let chips = nash(json!({})).unwrap();
    assert_eq!(chips["nodes"][0]["table"]["pot_value"], 1.5);
}
