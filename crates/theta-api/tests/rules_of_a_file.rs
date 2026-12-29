//! A file is played by the rules it was solved by; its settings solved as a new call would be by the program's. Where the two differ the settings name the
//! file's (`rules`), and the call is refused with both (until 2026-12-27: solved by the program's, without a word). One test: the rules are the process's.

use serde_json::{json, Value};
use theta_runtime::compat::{set, Compat};

fn call(op: &str, v: &Value) -> Result<Value, String> {
    theta_api::call(op, v).map(|o| o.json)
}

#[test]
fn settings_of_other_rules_are_not_solved_by_these() {
    let dir = theta_runtime::tempdir::TempDir::new("theta-rules");
    let file = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
    let icm = json!({"model": "icm", "payouts": [50, 30, 20]});
    let two = |equity: &Value, name: &str| json!({"board": "Kh9h5d2d8s", "pot": 12, "stack": 20, "ante": 0, "oop_range": "QQ+", "ip_range": "JJ,TT", "bets": {"river": {"bet": "50", "raise": ""}},
        "equity": equity, "table": {"other_stacks": [30]}, "max_iterations": 20, "device": "cpu", "save": file(name)});
    let three = |equity: &Value, name: &str| json!({"board": "Kh9h5d2d8s", "pot": 12, "ante": 0, "bets": {"bet": [50]}, "cap": 1, "equity": equity, "iterations": 20, "device": "cpu", "save": file(name),
        "players": [{"stack": 20, "range": "QQ+"}, {"stack": 30, "range": "JJ,TT"}, {"stack": 40, "range": "99,88"}]});
    let nash = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "iterations": 200, "threads": 1, "save": file("nash.theta")});
    let chips = json!({"model": "chip_ev"});
    for (was, now) in [(Compat::Hrc, Compat::Fixed), (Compat::Fixed, Compat::Hrc)] {
        set(was);
        for (op, v) in [("postflop_solve", two(&icm, "two.theta")), ("postflop_solve", two(&chips, "chips.theta")), ("postflop_solve_multiway", three(&icm, "three.theta")), ("nash", nash.clone())] {
            call(op, &v).unwrap_or_else(|e| panic!("{op}: {e}"));
        }
        let settings = |name: &str| match name {
            "nash" => ("nash", call("hand_config", &json!({"path": file("nash.theta")})).unwrap()["nash"].clone()),
            "three" => ("postflop_solve_multiway", call("postflop_load_multiway", &json!({"file": file("three.theta")})).unwrap()["spot"].clone()),
            name => ("postflop_solve", call("postflop_load", &json!({"file": file(&format!("{name}.theta"))})).unwrap()["spot"].clone()),
        };
        for name in ["two", "three", "nash", "chips"] {
            set(was);
            let (_, same) = settings(name);
            assert!(same.get("rules").is_none(), "{name}: {same}");
            set(now);
            let (op, mut other) = settings(name);
            if name == "chips" {
                assert!(other.get("rules").is_none(), "chip EV has no rules after the flop: {other}");
                continue;
            }
            assert_eq!(other["rules"], was.name(), "{name}");
            let e = call(op, &other).unwrap_err();
            assert!(["\"hrc\"", "\"fixed\"", "THETA_COMPAT=hrc"].iter().all(|w| e.contains(w)), "{name}: {e}");
            other["rules"] = json!(now.name());
            other["iterations"] = if op == "postflop_solve" { Value::Null } else { json!(20) };
            other.as_object_mut().unwrap().retain(|_, v| !v.is_null());
            call(op, &other).unwrap_or_else(|e| panic!("{name}, by this program's rules: {e}"));
        }
    }
    // A nodelock's text is read by the hand's rules, whatever the program runs by.
    let played = |now: Compat, engine: &str| {
        set(now);
        let v = call("load", &json!({"path": file(engine), "full": true, "steps": [{"lock": {"node": 0, "action": 1, "range": "30%"}}]})).unwrap();
        v["nodes"][0]["actions"][1]["strategy"].clone()
    };
    for engine in ["monte_carlo", "enumerated"] {
        let of = [Compat::Hrc, Compat::Fixed].map(|was| {
            set(was);
            call("nash", &json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": engine, "iterations": 20, "threads": 1, "save": file(engine)})).unwrap();
            let (hrc, fixed) = (played(Compat::Hrc, engine), played(Compat::Fixed, engine));
            assert_eq!(hrc, fixed, "{engine}, a hand of {}", was.name());
            hrc
        });
        assert!(of[0] != of[1] && of[0].is_array(), "{engine}: a text both rules read alike shows nothing");
    }
    assert!(call("nash", &json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "rules": "hcr"})).unwrap_err().contains("hcr"));
}
