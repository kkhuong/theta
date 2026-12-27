//! `postflop_patterns` against direct solves: a small sweep (four flops, a few iterations) read again by hand with
//! `postflop_solve` and `postflop_node`, so the grouping (which flop and which card is in which class) and the
//! aggregation (weights, frequencies, EV, EQ and EQR) are checked against the solver's own numbers. No ante: a
//! synthetic heads-up spot, pot 10, stack 20.

use serde_json::{json, Value};

const FLOPS: [(&str, f64); 4] = [
    ("Kh7d2c", 1.0),
    ("Kc9c5d", 2.0),
    ("As8s3d", 3.0),
    ("9h8h4c", 4.0),
];

fn spot() -> Value {
    json!({"pot": 10, "ante": 0, "stack": 20, "oop_range": "AA,KK,QQ,AK,KQs,98s,76s", "ip_range": "QQ,JJ,TT,AK,AQs,KQs,T9s,65s",
           "accuracy": 0, "max_iterations": 8, "settle": false, "threads": 2,
           "bets": {"flop": {"bet": "33,75", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "", "raise": ""}}})
}

fn args(extra: Value) -> Value {
    let mut a = json!({"spot": spot(), "flops": FLOPS.iter().map(|(f, w)| json!([f, w])).collect::<Vec<_>>(), "lead_raise": "", "device": "cpu"});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn call(op: &str, a: &Value) -> Value {
    theta_api::call(op, a)
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .json
}

/// The flop solved directly with the report's settings, under `handle`.
fn solve(flop: &str, handle: &str) -> Value {
    let mut s = spot();
    s["board"] = json!(flop);
    s["handle"] = json!(handle);
    s["device"] = json!("cpu");
    call("postflop_solve", &s)
}

fn node(handle: &str, line: &str) -> Value {
    call("postflop_node", &json!({"handle": handle, "line": line}))
}

/// A decision's frequency of the action with this key ("check", "b33", ...).
fn freq(n: &Value, key: &str) -> f64 {
    n["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| {
            let k = match a["action"].as_str().unwrap() {
                "bet" => format!("b{:.0}", a["pct_pot"].as_f64().unwrap()),
                x => x.to_string(),
            };
            k == key
        })
        .map_or(0.0, |a| a["frequency"].as_f64().unwrap())
}

fn class<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["class"] == name)
        .unwrap_or_else(|| panic!("no class {name}"))
}

/// A flop solved directly: the flop, its weight, OOP's root node and IP's node after OOP checks.
type Direct<'a> = (&'a str, f64, Value, Value);

fn close(x: &Value, want: f64, what: &str) {
    let got = x.as_f64().unwrap_or_else(|| panic!("{what}: {x}"));
    assert!((got - want).abs() < 2e-4, "{what}: {got} vs {want}");
}

#[test]
fn flop_level_groups_and_weights_the_direct_solves() {
    let v = call("postflop_patterns", &args(json!({})));
    assert_eq!(v["level"], "flop");
    assert_eq!(v["flops"], 4);
    // Grouping: each flop's classes.
    let rows = v["flop_rows"].as_array().unwrap();
    let classes_of = |f: &str| rows.iter().find(|r| r["flop"] == f).unwrap()["classes"].clone();
    assert_eq!(
        classes_of("Kh7d2c"),
        json!(["K-high", "unpaired", "rainbow", "disconnected"])
    );
    // 9-8-4: no five-rank window holds all three, so no straight is possible: disconnected.
    assert_eq!(
        classes_of("9h8h4c"),
        json!(["low", "unpaired", "two-tone", "disconnected"])
    );
    assert_eq!(class(&v, "K-high")["flops"], 2);
    assert_eq!(class(&v, "two-tone")["flops"], 3);
    assert_eq!(class(&v, "K-high two-tone")["flops"], 1);
    assert_eq!(class(&v, "low disconnected")["flops"], 1);
    assert!(
        v["classes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["class"] != "connected"),
        "no connected flop here"
    );

    // Aggregation against the solves: by flop weight; EQR as Σ w EQ EQR / Σ w EQ at the root (one pot).
    let mut direct: Vec<Direct> = Vec::new();
    for (k, (flop, w)) in FLOPS.iter().enumerate() {
        let h = format!("pat-flop-{k}");
        let root = solve(flop, &h)["root"].clone();
        let after_check = node(&h, "check");
        direct.push((*flop, *w, root, after_check));
        call("postflop_close", &json!({"handle": h}));
    }
    for (name, members) in [
        ("K-high", vec!["Kh7d2c", "Kc9c5d"]),
        ("two-tone", vec!["Kc9c5d", "As8s3d", "9h8h4c"]),
        ("all", vec!["Kh7d2c", "Kc9c5d", "As8s3d", "9h8h4c"]),
    ] {
        let row = if name == "all" {
            &v["overall"]
        } else {
            class(&v, name)
        };
        let sel: Vec<&Direct> = direct.iter().filter(|d| members.contains(&d.0)).collect();
        let wsum: f64 = sel.iter().map(|d| d.1).sum();
        let mean = |f: &dyn Fn(&Direct) -> f64| sel.iter().map(|d| d.1 * f(d)).sum::<f64>() / wsum;
        for key in ["check", "b33", "b75"] {
            close(
                &row["oop"][key],
                mean(&|d| freq(&d.2, key)),
                &format!("{name} OOP {key}"),
            );
            close(
                &row["ip"][key],
                mean(&|d| freq(&d.3, key)),
                &format!("{name} IP {key}"),
            );
        }
        close(
            &row["ip"]["bet"],
            mean(&|d| freq(&d.3, "b33") + freq(&d.3, "b75")),
            &format!("{name} IP bet"),
        );
        for p in ["oop", "ip"] {
            close(
                &row["ev"][p],
                mean(&|d| d.2["players"][p]["ev"].as_f64().unwrap()),
                &format!("{name} {p} EV"),
            );
            close(
                &row["eq"][p],
                mean(&|d| d.2["players"][p]["equity"].as_f64().unwrap()),
                &format!("{name} {p} EQ"),
            );
            let eq_w = mean(&|d| d.2["players"][p]["equity"].as_f64().unwrap());
            let eqr = mean(&|d| {
                d.2["players"][p]["equity"].as_f64().unwrap()
                    * d.2["players"][p]["values"]["eqr"].as_f64().unwrap()
            }) / eq_w;
            close(&row["eqr"][p], eqr, &format!("{name} {p} EQR"));
        }
        let share: f64 = wsum / 10.0;
        close(&row["share"], share, &format!("{name} share"));
    }
    // Pattern rows name a class with at least min_flops flops and say how often.
    let pats = v["patterns"].as_array().unwrap();
    assert!(!pats.is_empty());
    for p in pats {
        assert!(
            class(&v, p["class"].as_str().unwrap())["flops"]
                .as_u64()
                .unwrap()
                >= 2,
            "{p}"
        );
        assert!(
            p["text"].as_str().unwrap().contains("% of the time on "),
            "{p}"
        );
    }
    assert!(
        theta_api::call(
            "postflop_patterns",
            &args(json!({"level": "turn", "flop_class": "monotone"}))
        )
        .is_err(),
        "no monotone flop here"
    );
    assert!(
        theta_api::call(
            "postflop_patterns",
            &args(json!({"level": "river", "flop_class": "K-high"}))
        )
        .is_err(),
        "river needs turn_class"
    );
}

#[test]
fn turn_level_groups_cards_as_direct_node_reads() {
    let line = "check, check";
    let v = call(
        "postflop_patterns",
        &args(json!({"level": "turn", "flop_class": "K-high", "line": line})),
    );
    assert_eq!(v["level"], "turn");
    assert_eq!(v["flops_in_class"], 2);
    assert_eq!(v["flops"], 2);
    assert!(
        v["solved"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["cards"] == 49 && f["skipped"] == 0),
        "{}",
        v["solved"]
    );
    // By hand: each card's OOP decision (its combos and b75) and IP's after OOP checks; weights per flop by combos over
    // the flop's mean, times the flop's weight.
    let mut pts: Vec<(Vec<String>, f64, f64, f64, f64)> = Vec::new(); // groups, OOP weight, OOP b75, IP weight, IP b75
    for (k, (flop, w)) in FLOPS.iter().filter(|f| f.0.starts_with('K')).enumerate() {
        let h = format!("pat-turn-{k}");
        solve(flop, &h);
        let tc = call("postflop_turn_cards", &json!({"handle": h, "line": line}));
        let mut mine = Vec::new();
        for c in tc["cards"].as_array().unwrap() {
            let card = c["card"].as_str().unwrap();
            let first = node(&h, &format!("{line}, {card}"));
            let reply = node(&h, &format!("{line}, {card}, check"));
            let groups: Vec<String> = c["groups"]
                .as_array()
                .unwrap()
                .iter()
                .map(|g| g.as_str().unwrap().to_string())
                .collect();
            mine.push((
                groups,
                first["players"]["oop"]["combos"].as_f64().unwrap(),
                freq(&first, "b75"),
                reply["players"]["ip"]["combos"].as_f64().unwrap(),
                freq(&reply, "b75"),
            ));
        }
        call("postflop_close", &json!({"handle": h}));
        let n = mine.len() as f64;
        let (mo, mi) = (
            mine.iter().map(|x| x.1).sum::<f64>() / n,
            mine.iter().map(|x| x.3).sum::<f64>() / n,
        );
        pts.extend(
            mine.into_iter()
                .map(|(g, a, b, c, d)| (g, a / mo * w, b, c / mi * w, d)),
        );
    }
    for g in ["overcard", "pairs_top", "flush", "straight", "blank"] {
        let sel: Vec<_> = pts.iter().filter(|p| p.0.iter().any(|x| x == g)).collect();
        let row = class(&v, g);
        let wo: f64 = sel.iter().map(|p| p.1).sum();
        let wi: f64 = sel.iter().map(|p| p.3).sum();
        close(
            &row["oop"]["b75"],
            sel.iter().map(|p| p.1 * p.2).sum::<f64>() / wo,
            &format!("{g} OOP b75"),
        );
        close(
            &row["ip"]["b75"],
            sel.iter().map(|p| p.3 * p.4).sum::<f64>() / wi,
            &format!("{g} IP b75"),
        );
        let sum: f64 = row["oop"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, _)| k.as_str() != "bet")
            .map(|(_, f)| f.as_f64().unwrap())
            .sum();
        assert!((sum - 1.0).abs() < 1e-3, "{g}: {row}");
    }
    // Only Kc9c5d has two clubs: every flush card comes from it.
    assert_eq!(class(&v, "flush")["flops"], 1);
    // The default line: OOP checks, IP bets its most used flop size on the class, OOP calls.
    let d = call(
        "postflop_patterns",
        &args(json!({"level": "turn", "flop_class": "K-high", "max_flops": 1})),
    );
    let l = d["line"].as_str().unwrap();
    assert!(
        l == "check, check" || (l.starts_with("check, bet ") && l.ends_with(", call")),
        "{l}"
    );
    assert_eq!(d["flops"], 1);
    assert_eq!(d["solved"][0]["flop"], "Kc9c5d", "the heavier K-high flop");
}

#[test]
fn river_level_reads_every_river_after_the_turn_class() {
    let v = call(
        "postflop_patterns",
        &args(
            json!({"level": "river", "flop_class": "K-high", "line": "check, check", "turn_class": "blank", "turn_line": "check, check", "max_flops": 1, "max_turn_cards": 2}),
        ),
    );
    assert_eq!(v["level"], "river");
    assert_eq!(v["turn_class"], "blank");
    // Two blank turn cards on Kc9c5d, 48 river cards after each; no river bets in the tree: OOP checks.
    assert_eq!(v["solved"][0]["cards"], 96, "{}", v["solved"]);
    close(&v["overall"]["oop"]["check"], 1.0, "river OOP check");
    let total: f64 = v["classes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["points"].as_f64().unwrap())
        .sum();
    assert!(total >= 96.0, "every river card in a class or more");
}
