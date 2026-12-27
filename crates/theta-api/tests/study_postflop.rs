//! Hand categories, the node study, the quiz and flop reports through the API (refactor phase 4: they were theta-api unit tests; the feature is theta-study's
//! `postflop` now, the operations stay theta-api's).

use serde_json::json;

fn river_spot() -> String {
    let r = theta_api::call(
        "postflop_solve",
        &json!({"board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 100, "oop_range": "KK,QQ,AK,65s,A5s", "ip_range": "QQ,AQ,KJ,T9s",
                "bets": {"river": {"bet": "50,100", "raise": ""}}, "accuracy": 0.5, "max_iterations": 300}),
    )
    .unwrap();
    r.json["handle"].as_str().unwrap().to_string()
}

#[test]
fn categories_operation_and_range_breakdown() {
    let r = theta_api::call("hand_categories", &json!({"board": "Kh7d2c", "range": "KK,AK,QQ,87s", "combos": true})).unwrap().json;
    assert_eq!(r["combos"].as_array().unwrap().len(), 49 * 48 / 2);
    let made = r["range"]["made"].as_array().unwrap();
    let get = |n: &str| made.iter().find(|x| x["name"] == n).map(|x| x["combos"].as_f64().unwrap()).unwrap_or(0.0);
    assert_eq!(get("set"), 3.0);
    assert_eq!(get("top_pair_top_kicker"), 12.0);
    assert_eq!(get("pocket_below_top"), 6.0);
    assert_eq!(get("middle_pair"), 3.0, "87s without the 7d");
    let total: f64 = made.iter().map(|x| x["combos"].as_f64().unwrap()).sum();
    assert_eq!(total, r["range"]["combos"].as_f64().unwrap());
    assert!(theta_api::call("hand_categories", &json!({"board": "Kh7d"})).is_err());
}

#[test]
fn study_node_quiz() {
    let h = river_spot();
    let s = theta_api::call("postflop_study", &json!({"handle": h, "line": ""})).unwrap().json;
    assert_eq!(s["player"], "OOP");
    for who in ["oop", "ip"] {
        let p = &s["players"][who];
        let share: f64 = p["buckets"].as_array().unwrap().iter().map(|b| b["share"].as_f64().unwrap()).sum();
        assert!((share - 1.0).abs() < 1e-3, "{who} buckets add to {share}");
        let curve = p["curve"].as_array().unwrap();
        assert!(curve.windows(2).all(|w| w[0]["equity"].as_f64() >= w[1]["equity"].as_f64()));
        assert!(curve.last().unwrap()["x"].as_f64().unwrap() < 1.0);
        let made: f64 = p["categories"]["made"].as_array().unwrap().iter().map(|b| b["share"].as_f64().unwrap()).sum();
        assert!((made - 1.0).abs() < 1e-3);
    }
    // The actor's strategy per bucket is a distribution; the other player's has none.
    for b in s["players"]["oop"]["buckets"].as_array().unwrap() {
        if b["combos"].as_f64().unwrap() > 0.0 {
            let t: f64 = b["strategy"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum();
            assert!((t - 1.0).abs() < 1e-3);
        }
    }
    assert!(s["players"]["ip"]["buckets"][0].get("strategy").is_none());
    // The ranges' EQ and EV are the node's: the equities add up to 100 %, the EVs to the pot (no rake here), also where the
    // ranges block each other (KK and QQ against QQ, AQ and KJ).
    let n = theta_api::call("postflop_node", &json!({"handle": h, "line": ""})).unwrap().json;
    let of = |v: &serde_json::Value, k: &str| ["oop", "ip"].map(|who| v[who][k].as_f64().unwrap());
    let (eq, ev) = (of(&s["players"], "equity"), of(&s["players"], "ev"));
    assert!((eq[0] + eq[1] - 1.0).abs() < 2e-4, "{eq:?}");
    assert!((ev[0] + ev[1] - 100.0).abs() < 2e-2, "{ev:?}");
    for (k, who) in ["oop", "ip"].iter().enumerate() {
        let v = &n["players"][who]["values"];
        assert!((v["eq"].as_f64().unwrap() - eq[k]).abs() < 1e-4 && (v["ev"].as_f64().unwrap() - ev[k]).abs() < 1e-2, "{who}");
        assert_eq!(s["advantage"]["equity"][who], s["players"][who]["equity"]);
    }
    // KK on KcQd7h4s2c: a set, the top of OOP's range.
    assert!(s["players"]["oop"]["categories"]["made"].as_array().unwrap().iter().any(|x| x["name"] == "set"));
    assert!(!s["summary"].as_array().unwrap().is_empty());
    // At IP's decision after a check.
    let s2 = theta_api::call("postflop_study", &json!({"handle": h, "line": "check", "buckets": [0.8, 0.2]})).unwrap().json;
    assert_eq!(s2["player"], "IP");
    assert_eq!(s2["players"]["ip"]["buckets"].as_array().unwrap().len(), 3);

    // Quiz: deal (repeatable with a seed), then grade the solver's favourite action as best.
    let q = theta_api::call("postflop_quiz", &json!({"handle": h, "line": "", "seed": 42})).unwrap().json;
    let q2 = theta_api::call("postflop_quiz", &json!({"handle": h, "line": "", "seed": 42})).unwrap().json;
    assert_eq!(q["hand"], q2["hand"]);
    let g = theta_api::call("postflop_quiz", &json!({"handle": h, "line": "", "hand": "KdKh", "action": 0})).unwrap().json;
    let st: Vec<f64> = g["strategy"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let top = (0..st.len()).max_by(|&a, &b| st[a].partial_cmp(&st[b]).unwrap()).unwrap();
    let g2 = theta_api::call("postflop_quiz", &json!({"handle": h, "line": "", "hand": "KdKh", "action": top})).unwrap().json;
    assert!(matches!(g2["grade"]["verdict"].as_str(), Some("best" | "good")), "{g2}");
    assert!(g2["grade"]["ev_loss"].as_f64().unwrap() < 1.0);
    assert!(theta_api::call("postflop_quiz", &json!({"handle": h, "line": "", "hand": "2h3h"})).is_err());
    theta_api::call("postflop_close", &json!({"handle": h})).unwrap();
}

/// The study answer carries the range values (EV, EQ, EQR) of its own node, a card (chance) node included: the app
/// showed the decision before the card there (2026-12-17 audit: the turn card read EV 1.92 / 4.08 while the node's own
/// ranges were 3.57 / 2.43). And a call/fold node whose raise nobody makes says which hands go on, not "most
/// aggressive with ... 0%".
#[test]
fn study_values_at_a_card_node_and_a_call_fold_node() {
    let node = |h: &str, line: &str| theta_api::call("postflop_node", &json!({"handle": h, "line": line})).unwrap().json;
    let study = |h: &str, line: &str| theta_api::call("postflop_study", &json!({"handle": h, "line": line, "curve": false})).unwrap().json;
    let turn = theta_api::call(
        "postflop_solve",
        &json!({"board": "KcQd7h4s", "pot": 100, "ante": 0, "stack": 150, "oop_range": "KK,77,AK,65s,J9s", "ip_range": "AQ,KJ,QJs,T9s",
                "bets": {"turn": {"bet": "50", "raise": ""}, "river": {"bet": "100", "raise": ""}}, "accuracy": 0.5, "max_iterations": 500}),
    )
    .unwrap()
    .json["handle"]
    .as_str()
    .unwrap()
    .to_string();
    let root = study(&turn, "");
    let card = study(&turn, "check, check");
    assert_eq!(card["type"], "chance", "the turn checked through: the river card");
    for who in ["oop", "ip"] {
        for (s, line) in [(&root, ""), (&card, "check, check")] {
            let n = node(&turn, line);
            assert_eq!(s["players"][who]["values"], n["players"][who]["values"], "{who} at {line:?}: the study's values are postflop_node's");
            assert!(s["players"][who]["values"]["ev"].is_number(), "{who} at {line:?}");
        }
        // The card's values are its own, not the turn decision's.
        assert_ne!(card["players"][who]["values"]["ev"], root["players"][who]["values"]["ev"], "{who}");
    }
    // The two ranges' EVs at the card add up to the pot (Pio EVs: nothing was put in on the turn).
    let sum = card["players"]["oop"]["values"]["ev"].as_f64().unwrap() + card["players"]["ip"]["values"]["ev"].as_f64().unwrap();
    assert!((sum - 100.0).abs() < 0.5, "{sum}");
    theta_api::call("postflop_close", &json!({"handle": turn})).unwrap();

    // River: OOP polar (sets and air), IP bluff-catchers facing a pot-size bet with an all-in raise it never uses.
    let river = theta_api::call(
        "postflop_solve",
        &json!({"board": "KcQd7h4s2c", "pot": 100, "ante": 0, "stack": 150, "oop_range": "KK,77,65s,J9s,T9s", "ip_range": "AQ,KJ,QJs,QT",
                "bets": {"river": {"bet": "100", "raise": "a"}}, "accuracy": 0.2, "max_iterations": 1000}),
    )
    .unwrap()
    .json["handle"]
    .as_str()
    .unwrap()
    .to_string();
    let s = study(&river, "bet 100");
    assert_eq!(s["player"], "IP");
    let freq = |kind: &str| s["actions"].as_array().unwrap().iter().filter(|a| a["action"] == kind).map(|a| a["frequency"].as_f64().unwrap()).sum::<f64>();
    assert!(freq("raise") < 0.005, "IP raises {}: the spot no longer tests a raise nobody makes", freq("raise"));
    assert!(freq("fold") > 0.005 && freq("call") > 0.005, "IP folds {} and calls {}", freq("fold"), freq("call"));
    let lines: Vec<&str> = s["summary"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert!(!lines.iter().any(|l| l.starts_with("Most aggressive") || l.starts_with("Polarised") || l.starts_with("Linear")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("Continues (calls or raises) most with")), "{lines:?}");
    theta_api::call("postflop_close", &json!({"handle": river})).unwrap();
}

/// A tiny report over two river-like... flops with narrow ranges: rows, aggregates, cache.
#[test]
fn report_over_two_flops() {
    let spot = json!({"pot": 10, "ante": 0, "stack": 10, "oop_range": "AA,KK,76s", "ip_range": "QQ,JJ,AK",
                      "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}},
                      "accuracy": 5, "max_iterations": 30, "threads": 2});
    let e = theta_api::call("postflop_report", &json!({"spot": spot, "flops": ["Kh7d2c", "9c8c7c"], "estimate_only": true})).unwrap().json;
    assert_eq!(e["flops"], 2);
    let r = theta_api::call("postflop_report", &json!({"spot": spot, "flops": [["Kh7d2c", 3], "9c8c7c"]})).unwrap().json;
    assert_eq!(r["flops"].as_array().unwrap().len(), 2);
    assert_eq!(r["overall"]["weight"], 4.0);
    let oop: f64 = r["overall"]["oop"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum();
    assert!((oop - 1.0).abs() < 1e-3, "{oop}");
    assert!(r["groups"].as_array().unwrap().iter().any(|g| g["value"] == "monotone"));
    let again = theta_api::call("postflop_report", &json!({"spot": spot, "flops": [["Kh7d2c", 3], "9c8c7c"]})).unwrap().json;
    assert_eq!(again["cached"], true);
    assert!(theta_api::call("postflop_report", &json!({"spot": {"board": "Kh7d2c"}})).is_err());
}
