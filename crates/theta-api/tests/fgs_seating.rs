//! FGS in postflop solves needs to know who sits where (`table.table_stacks` + `table.seats`): every operation that solves
//! a postflop spot refuses it without and carries it through with; files keep it; heads-up it is known.

use serde_json::{json, Value};

mod cfr_inside;

fn call(op: &str, args: Value) -> Result<Value, String> {
    cfr_inside::call(op, &args).map(|o| o.json)
}

fn spot(table: Value) -> Value {
    json!({
        "pot": 400, "stack": 300, "oop_range": "AA,KQs,76s", "ip_range": "KK,AKo,65s",
        "bets": {"flop": {"bet": "a"}, "turn": {"bet": "a"}, "river": {"bet": "a"}}, "max_iterations": 30, "accuracy": 0, "threads": 2,
        "equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 1}, "table": table,
    })
}

/// BB (300 behind) against BTN (500), four-handed: [CO, BTN, SB, BB].
fn seated() -> Value {
    json!({"table_stacks": [600, 500, 200, 300], "seats": [3, 1], "big_blind": 100, "small_blind": 50, "ante": 10})
}

fn loose() -> Value {
    json!({"stacks": [300, 500], "other_stacks": [600, 200], "big_blind": 100, "small_blind": 50, "ante": 10})
}

fn on(board: &str, table: Value) -> Value {
    let mut s = spot(table);
    s["board"] = json!(board);
    s
}

#[test]
fn a_solve_keeps_its_seating_in_its_files() {
    let river = "Ks8d4c2h7s";
    let err = call("postflop_solve", on(river, loose())).unwrap_err();
    assert!(err.contains("table_stacks"), "{err}");
    let value = |r: &Value| r["game_value"].clone();
    let mut args = on(river, seated());
    args["handle"] = json!("seated");
    let solved = call("postflop_solve", args).unwrap();
    // Another seat for the same player is another game.
    let elsewhere = json!({"table_stacks": [500, 600, 200, 300], "seats": [3, 0], "big_blind": 100, "small_blind": 50, "ante": 10});
    assert_ne!(
        value(&call("postflop_solve", on(river, elsewhere)).unwrap()),
        value(&solved)
    );

    let dir = theta_runtime::tempdir::TempDir::new("fgs-seating");
    let ev = |h: &str| {
        call("postflop_node", json!({"handle": h, "line": ""})).unwrap()["players"]["oop"]["ev"]
            .as_f64()
            .unwrap()
    };
    for ext in ["theta", "cfr"] {
        let file = dir.file(&format!("s.{ext}"));
        call("postflop_save", json!({"handle": "seated", "save": file})).unwrap();
        let back = call("postflop_load", json!({"file": file, "handle": "back"})).unwrap();
        assert_eq!(
            (
                &back["spot"]["table"]["table_stacks"],
                &back["spot"]["table"]["seats"]
            ),
            (&json!([600.0, 500.0, 200.0, 300.0]), &json!([3, 1])),
            "{ext}"
        );
        assert!(
            (ev("back") - ev("seated")).abs() < 1e-3,
            "{ext}: {} for {}",
            ev("back"),
            ev("seated")
        );
        // The spot of a file can be solved as it stands.
        let mut again = back["spot"].clone();
        again["max_iterations"] = json!(30);
        assert_eq!(
            value(&call("postflop_solve", again).unwrap()),
            value(&solved),
            "{ext}"
        );
    }
}

#[test]
fn heads_up_needs_no_seating() {
    let table = |t: Value| {
        let mut t = t;
        (t["big_blind"], t["small_blind"]) = (json!(100), json!(50));
        call("postflop_solve", on("Ks8d4c2h7s", t)).unwrap()["game_value"].clone()
    };
    let plain = table(json!({"stacks": [300, 500]}));
    assert_eq!(
        plain,
        table(json!({"table_stacks": [500, 300], "seats": [1, 0]}))
    );
}

/// The operations over many flops solve the same spots: refused without the seating, the seats passed on with it.
#[test]
fn operations_over_flops_take_the_seating() {
    let flop = "Kh7d2c";
    let one = call("postflop_solve", on(flop, seated())).unwrap()["game_value"]["oop"]
        .as_f64()
        .unwrap();
    for (op, more) in [
        ("postflop_report", json!({})),
        ("postflop_best_size", json!({"sizes": [50, 100]})),
        ("postflop_patterns", json!({"level": "flop"})),
    ] {
        let args = |table: Value| {
            let mut a = json!({"spot": spot(table), "flops": [flop]});
            a.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            a
        };
        let err = match call(op, args(loose())) {
            Err(e) => e,
            // A report lists the flops that failed.
            Ok(r) => r.to_string(),
        };
        assert!(err.contains("table_stacks"), "{op}: {err}");
        let r = call(op, args(seated())).unwrap_or_else(|e| panic!("{op}: {e}"));
        assert!(!r.to_string().contains("needs the seating"), "{op}: {r}");
        if op == "postflop_report" {
            let got = r["flops"][0]["oop"]["ev"].as_f64().unwrap();
            assert!(
                (got - one).abs() < 0.02,
                "the report's {got}, the solve's {one}"
            );
        }
    }
}
