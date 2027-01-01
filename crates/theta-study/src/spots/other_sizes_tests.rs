use super::*;

fn spot(handle: &str, more: Value) -> String {
    let mut v = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 250, "oop_range": "22+,A2s+,KTs+,QTs+,JTs,T9s,98s,AJo+,KQo", "ip_range": "55+,A8s+,K9s+,Q9s+,J9s+,T8s+,97s+,ATo+,KJo+",
        "cap": 2, "bets": {"turn": {"bet": "66", "raise": "60"}, "river": {"bet": "66", "raise": "60"}}, "bunching": "none", "device": "cpu", "threads": 2, "accuracy": 0.1, "max_iterations": 3000, "settle": false});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    register(Some(handle.into()), build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0)
}

fn tried(args: Value) -> Result<Value, String> {
    run(&args).map(|o| o.json)
}

fn action<'a>(menu: &'a Value, token: &str) -> &'a Value {
    menu["actions"].as_array().unwrap().iter().find(|a| a["token"] == token).unwrap_or_else(|| panic!("no {token} in {menu}"))
}

/// At the first decision the ranges are the real ones, so the answer is that of the whole spot solved with the size in it: chips, and payouts, whose ends after the
/// new size are paid anew.
#[test]
fn at_the_first_decision_it_is_the_whole_spot_with_the_size() {
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [250, 600], "other_stacks": [90, 260]}});
    for (name, more) in [("chips", json!({})), ("icm", icm)] {
        let h = spot(&format!("sizes-{name}"), more.clone());
        let before = results_json(&get(&h).unwrap().lock().unwrap());
        let v = tried(json!({"handle": h, "line": "", "sizes": [30]})).unwrap();
        assert_eq!(results_json(&get(&h).unwrap().lock().unwrap()), before, "{name}: the spot itself was changed");
        // OOP's first bet alone has the size in the full spot too: a rule for OOP, whose only bet on this street that is no raise it is.
        let mut full = more;
        full["bets"] = json!({"oop": {"turn": {"bet": "66,30", "raise": "60"}, "river": {"bet": "66", "raise": "60"}}, "ip": {"turn": {"bet": "66", "raise": "60"}, "river": {"bet": "66", "raise": "60"}}});
        let f = spot(&format!("sizes-full-{name}"), full);
        let node = read_node(&mut get(&f).unwrap().lock().unwrap(), "r:0", vec![], false).unwrap().json;
        let pot = v["pot_value"].as_f64().unwrap();
        for p in ["oop", "ip"] {
            let (one, two) = (v["with_sizes"]["ev"][p].as_f64().unwrap(), node["players"][p]["ev"].as_f64().unwrap());
            assert!((one - two).abs() < 0.003 * pot, "{name} {p}: {one}, {two} in the whole spot");
        }
        for token in ["c", "b66", "b30"] {
            let (one, two) = (action(&v["with_sizes"], token), action(&node, token));
            assert_eq!(one["label"], two["label"], "{name}");
            assert!((one["ev"].as_f64().unwrap() - two["ev"].as_f64().unwrap()).abs() < 0.03 * pot, "{name} {token}: {one}, {two}");
            assert_eq!(one["new"], token == "b30", "{name}");
        }
        assert!(v["worth_pct"].as_f64().unwrap() > -0.2, "{name}: a choice more is no loss here: {}", v["worth_pct"]);
        for h in [&h, &f] {
            spots().remove(h);
        }
    }
}

/// A raise size facing a bet on a dealt river, and what is said.
#[test]
fn raises_and_what_is_said() {
    let h = spot("sizes-river", json!({"accuracy": 1}));
    let v = tried(json!({"handle": h, "line": "check, check, 7c, bet 66", "sizes": [150, 30]})).unwrap();
    assert_eq!(v["player"], "IP");
    let new: Vec<&str> = v["with_sizes"]["actions"].as_array().unwrap().iter().filter(|a| a["new"] == true).map(|a| a["action"].as_str().unwrap()).collect();
    assert_eq!(new, ["raise", "raise"], "{v}");
    assert!(v["in_tree"]["actions"].as_array().unwrap().iter().all(|a| a["new"] == false));
    assert_eq!(v["notes"], json!([RANGES]));
    for menu in ["in_tree", "with_sizes"] {
        let all: f64 = v[menu]["actions"].as_array().unwrap().iter().map(|a| a["frequency"].as_f64().unwrap()).sum();
        assert!((all - 1.0).abs() < 1e-5, "{menu}: {all}");
        assert!(v[menu]["largest_gain_pct"].as_f64().unwrap() <= 0.1);
    }
    lock(&json!({"handle": h, "line": "check, check, 7c, bet 66", "partial": true, "strategy": {"AA": [0, 1, 0]}, "max_iterations": 10})).unwrap();
    assert_eq!(tried(json!({"handle": h, "line": "check, check, 7c", "sizes": [150]})).unwrap()["notes"], json!([RANGES, HELD]));
    let refused = |line: &str, sizes: Value| tried(json!({"handle": h, "line": line, "sizes": sizes})).unwrap_err();
    assert!(refused("check, check, 7c, bet 66", json!([150])).contains("nodelocked"));
    assert!(refused("check, check, 7c, check", json!([66])).contains("has them already"));
    assert!(refused("check", json!([])).contains("sizes"));
    assert!(refused("check, check", json!([50])).contains("not a decision"));
    spots().remove(&h);
}
