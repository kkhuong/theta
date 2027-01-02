//! What an answer from the solve cache says of the question is this call's own, in the words a solve would say: the same call is asked with the cache
//! off and, after another wording of it was kept, with the cache on. One test: it turns the cache on for this process.

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

/// The answer without what says that it was kept, and what tells of the solve that ran: how long it took, its threads and memory (`estimate`) and its machine.
fn as_solved(operation: &str, args: &Value) -> (Value, bool) {
    let mut answer = theta_api::call(operation, args)
        .unwrap_or_else(|e| panic!("{operation}: {e}"))
        .json;
    let kept = answer["cached"] == true;
    without_times(&mut answer);
    (answer, kept)
}

fn without_times(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.retain(|name, _| {
                ![
                    "cached",
                    "cache",
                    "handle",
                    "check_times",
                    "estimate",
                    "solved_with",
                ]
                .contains(&name.as_str())
                    && !name.contains("seconds")
                    && !name.ends_with("_ms")
            });
            fields.values_mut().for_each(without_times);
        }
        Value::Array(values) => values.iter_mut().for_each(without_times),
        _ => {}
    }
}

fn with(args: &Value, more: Value) -> Value {
    let mut all = args.clone();
    for (name, value) in more.as_object().unwrap() {
        all[name] = value.clone();
    }
    all
}

#[test]
fn a_kept_answer_says_what_this_call_asks() {
    let dir = TempDir::new("kept-answers");
    std::env::set_var("THETA_CACHE", "on");
    std::env::set_var("THETA_TUNE", "off");
    std::env::set_var("THETA_CACHE_DIR", &*dir);

    let hand = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 40});
    let fgs = with(
        &hand,
        json!({"equity": {"model": "fgs", "payouts": [50, 30, 20]}}),
    );
    let river = json!({"board": "Kh7d2c5s3h", "pot": 20, "ante": 0, "stack": 80, "oop_range": "AA,KK,QQ,AK,76s", "ip_range": "AA,KK,JJ,AQ,98s",
                       "bets": {"river": {"bet": "75", "raise": "a"}}, "threads": 1, "max_iterations": 50});
    let three = json!({"board": "QsJd6c3h2s", "pot": 20, "ante": 0, "iterations": 20, "small_blind": 1, "big_blind": 2, "bets": {"bet": [50], "raise": [60]}, "cap": 2,
        "players": [{"name": "SB", "stack": 30, "range": "QQ,AKs"}, {"name": "BB", "stack": 30, "range": "JJ,98s"}, {"name": "BTN", "stack": 30, "range": "AA,KTs"}]});
    let flops = json!({"flops": ["Kh7d2c"], "spot": {"pot": 5, "stack": 10, "oop_range": "QQ,JJ", "ip_range": "AA,TT", "ante": 0, "bunching": "none", "max_iterations": 4,
        "bets": {"flop": {"bet": "75"}, "turn": {"bet": "75"}, "river": {"bet": "75"}}}});
    let flops_named = with(&flops["spot"], json!({"accuracy_of": "largest gain"}));
    let modelled = |name: &str| json!({"models": {"seats": {"SB": {"name": name, "preflop": {"any": {"any": {"call": 0.3, "allin": 0.3}}}}}, "hero": "BB", "equilibrium_iterations": 10}});
    let against_ann = with(&hand, modelled("Ann"));
    // (the operation, a question, the same one in other words)
    let pairs = [
        ("nash", &hand, json!({"mode": "default"})),
        ("nash", &hand, json!({"mode": "fast"})),
        (
            "nash",
            &hand,
            json!({"threads": 1, "ante_type": "regular", "small_blind": 50.0}),
        ),
        (
            "nash",
            &fgs,
            json!({"equity": {"model": "fgs", "payouts": [50, 30, 20], "depth_rules": "auto"}}),
        ),
        ("postflop_solve", &river, json!({"mode": "default"})),
        (
            "postflop_solve",
            &river,
            json!({"oop_range": "AA, KK, QQ, AK, 76s", "stack": 80.0}),
        ),
        (
            "postflop_solve",
            &river,
            json!({"accuracy_of": "largest gain", "threads": 2}),
        ),
        ("nash", &against_ann, modelled("Bob")),
        (
            "postflop_solve_multiway",
            &three,
            json!({"players": [{"name": "SB", "stack": 30.0, "range": "QQ, AKs"}, {"name": "BB", "stack": 30, "range": "JJ, 98s"}, {"name": "BTN", "stack": 30, "range": "AA,KTs"}]}),
        ),
        ("postflop_report", &flops, json!({"spot": flops_named})),
        ("postflop_patterns", &flops, json!({"spot": flops_named})),
    ];
    let mut wrong = Vec::new();
    for (operation, question, words) in pairs {
        let call = with(question, words.clone());
        let (solved, _) = as_solved(operation, &with(&call, json!({"cache": false})));
        as_solved(operation, question);
        let (kept, was_kept) = as_solved(operation, &call);
        if !was_kept {
            wrong.push(format!("{operation} {words}: solved again"));
        } else if kept != solved {
            wrong.push(format!(
                "{operation} {words}: {}",
                differences("", &kept, &solved)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Where two answers differ, for the one who reads the failure.
fn differences(place: &str, kept: &Value, solved: &Value) -> String {
    match (kept, solved) {
        (Value::Object(kept), Value::Object(solved)) => {
            let names = kept
                .keys()
                .chain(solved.keys().filter(|name| !kept.contains_key(*name)));
            names
                .map(|name| {
                    differences(
                        &format!("{place}/{name}"),
                        kept.get(name).unwrap_or(&Value::Null),
                        solved.get(name).unwrap_or(&Value::Null),
                    )
                })
                .collect()
        }
        _ if kept == solved => String::new(),
        _ => format!("{place}: kept {kept}, solved {solved}; "),
    }
}
