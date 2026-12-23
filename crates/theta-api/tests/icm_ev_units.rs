//! ICM EV units in postflop_node (theta-payout `evunits`: GTO Wizard's CSTE, CSTE % of pot, TEQ and
//! $EV against folding) on a small ICM river spot: the basis, each player's fold value against
//! the ICM formula, and every grid cell and hand against the definitions.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
}

fn spot(handle: &str, equity: Value) -> Value {
    json!({"handle": handle, "board": "Kh7d2c5s9h", "pot": 10, "stack": 20,
        "oop_range": "QQ+,AK,KQ,K7,77,22,55,T8s,86s", "ip_range": "TT+,AK,KJ,KT,A9s+,QJs,JTs",
        "bets": {"river": {"bet": "75", "raise": "a"}}, "equity": equity,
        "table": {"stacks": [30, 30], "other_stacks": [40]}, "accuracy": 0.5, "max_iterations": 500, "threads": 1})
}

/// Checks a decision node's units against the definitions; returns the node.
fn check_node(handle: &str, line: &str, fold_stacks: [f64; 3], actor: &str) -> Value {
    let n = call("postflop_node", json!({"handle": handle, "line": line, "hands": true}));
    let u = &n["icm_units"];
    assert!(u.is_object() && u.get("error").is_none(), "{line}: {u}");
    // Chips in play: 30 + 30 behind at the start, the 10 pot, 40 at the table: the same at every node.
    assert!(close(f(&u["chips_in_play"]), 110.0, 1e-12), "{u}");
    // 3 players left, 3 places: the whole ladder.
    assert!(close(f(&u["prizes_left"]), 100.0, 1e-12), "{u}");
    let pot = f(&u["pot"]);
    assert!(close(pot, f(&n["pot"]), 1e-12), "{u} vs pot {}", n["pot"]);
    // Folding now: the folder keeps his chips behind, the other player takes the pot (ICM, seat order OOP, IP, other).
    let icm = theta_preflop::equity::icm(&fold_stacks, &[50.0, 30.0, 20.0]);
    let who = if actor == "oop" { 0 } else { 1 };
    let fold = f(&u["fold_value"][actor]);
    assert!(close(fold, icm[who], 1e-9), "{line}: fold {fold} vs ICM {icm:?}");
    // Table $EV: OOP's + IP's $ equity here.
    let table = f(&n["players"]["oop"]["values"]["ev"]) + f(&n["players"]["ip"]["values"]["ev"]);
    assert!(close(f(&u["table_ev"]), table, 1e-9), "{u}");
    let per = &u["per_payout"];
    assert!(close(f(&per["cste"]), 1.1, 1e-12) && close(f(&per["usd"]), 1.0, 1e-12), "{per}");
    assert!(close(f(&per["cste_pot"]), 1.1 / pot, 1e-12) && close(f(&per["teq"]), 1.0 / table, 1e-12), "{per}");
    let mut cells = 0;
    let check = |what: &str, ev: f64, x: &Value| {
        let usd = ev - fold;
        assert!(close(f(&x["usd"]), usd, 1e-9), "{what}: {x} ev {ev}");
        assert!(close(f(&x["cste"]), usd * 110.0 / 100.0, 1e-9), "{what}: {x}");
        assert!(close(f(&x["cste_pot"]), usd * 1.1 / pot, 1e-9), "{what}: {x}");
        assert!(close(f(&x["teq"]), usd / table, 1e-9), "{what}: {x}");
    };
    for (class, c) in n["grid"].as_object().unwrap() {
        if c["ev"].is_null() {
            assert!(c["icm_units"].is_null(), "{class}: {c}");
            continue;
        }
        check(class, f(&c["ev"]), &c["icm_units"]);
        cells += 1;
    }
    assert!(cells > 5, "{line}: {cells} cells");
    for x in n["hands"].as_array().unwrap() {
        if !x["ev"].is_null() {
            check(x["hand"].as_str().unwrap(), f(&x["ev"]), &x["icm_units"]);
        }
    }
    n
}

#[test]
fn icm_units_follow_the_definitions_at_every_node() {
    let r = call("postflop_solve", spot("ev-units-icm", json!({"model": "icm", "payouts": [50, 30, 20]})));
    assert_eq!(r["root"]["ev_units"], "payout");
    // Root: OOP to act; folding gives IP the 10 pot: stacks OOP 30, IP 40, other 40.
    check_node("ev-units-icm", "", [30.0, 40.0, 40.0], "oop");
    // After OOP bets 7.50: IP to act in a 17.50 pot; folding leaves OOP 22.50 + 17.50 = 40, IP 30.
    let root = call("postflop_node", json!({"handle": "ev-units-icm", "line": ""}));
    let bet = root["actions"].as_array().unwrap().iter().map(|a| a["token"].as_str().unwrap().to_string()).find(|t| t.starts_with('b') && t != "b20").expect("a bet");
    assert_eq!(bet, "b7.50");
    check_node("ev-units-icm", &bet, [40.0, 30.0, 40.0], "ip");
    call("postflop_close", json!({"handle": "ev-units-icm"}));
}

#[test]
fn chip_ev_spots_have_no_icm_units() {
    let mut s = spot("ev-units-chips", json!({"model": "chip_ev"}));
    s["max_iterations"] = json!(50);
    call("postflop_solve", s);
    let n = call("postflop_node", json!({"handle": "ev-units-chips", "line": "", "hands": true}));
    assert!(n.get("icm_units").is_none(), "{}", n["icm_units"]);
    assert!(n["grid"].as_object().unwrap().values().all(|c| c.get("icm_units").is_none()));
    call("postflop_close", json!({"handle": "ev-units-chips"}));
}

#[test]
fn saved_icm_spots_keep_their_units_when_loaded() {
    let dir = std::env::temp_dir().join(format!("theta-ev-units-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("icm.cfr");
    let mut s = spot("ev-units-save", json!({"model": "icm", "payouts": [50, 30, 20]}));
    s["save"] = json!(file.to_string_lossy());
    call("postflop_solve", s);
    let before = call("postflop_node", json!({"handle": "ev-units-save", "line": "", "hands": true}));
    call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "ev-units-loaded"}));
    let after = check_node("ev-units-loaded", "", [30.0, 40.0, 40.0], "oop");
    assert_eq!(after["ev_units"], before["ev_units"]);
    // The saved strategies are rounded (f32 on disk): the EVs agree to about 1e-6 relative.
    for k in ["chips_in_play", "prizes_left", "pot", "table_ev"] {
        assert!(close(f(&after["icm_units"][k]), f(&before["icm_units"][k]), 1e-4), "{k}: {} vs {}", after["icm_units"], before["icm_units"]);
    }
    assert!(close(f(&after["icm_units"]["oop"]["cste"]), f(&before["icm_units"]["oop"]["cste"]), 1e-4));
    // The same EVs in payout units, cell by cell (a loaded spot used to read its EVs back in chips).
    for (class, c) in before["grid"].as_object().unwrap() {
        if let Some(ev) = c["ev"].as_f64() {
            assert!(close(f(&after["grid"][class]["ev"]), ev, 1e-4), "{class}: {} vs {ev}", after["grid"][class]["ev"]);
        }
    }
    call("postflop_close", json!({"handle": "ev-units-save"}));
    call("postflop_close", json!({"handle": "ev-units-loaded"}));
    let _ = std::fs::remove_dir_all(&dir);
}
