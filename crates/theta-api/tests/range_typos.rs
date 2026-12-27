//! A range with a part that cannot be read, given to a solve (a test binary of its own: it sets the mode of the whole
//! process; the tests' default, HRC mode, solves with the rest as HRC does: range_warnings.rs).

use serde_json::json;

/// A solve whose range has a part that cannot be read is refused, however long the rest is: "AK,QQ,8zz" was solved without
/// the 8zz, "AA,8zz" refused.
#[test]
fn a_solve_refuses_a_part_it_cannot_read() {
    theta_runtime::compat::set(theta_runtime::compat::Compat::Fixed);
    let two = |oop: &str| json!({"board": "Kh7d2c5s9h", "pot": 30, "ante": 0, "stack": 60, "oop_range": oop, "ip_range": "QQ,JJ", "max_iterations": 5});
    let three = |r: &str| {
        json!({"board": "Kh7d2c5s9h", "pot": 30, "ante": 0, "max_iterations": 5, "bets": {"bet": [50], "raise": [], "allin": false},
               "players": [{"stack": 60, "range": r}, {"stack": 60, "range": "QQ"}, {"stack": 60, "range": "JJ"}]})
    };
    let folded = |r: &str| {
        let mut v = two("AK");
        v["bunching"] = json!({"folded": [{"seat": "CO", "range": r}]});
        v
    };
    let nash = json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 5});
    let lock = |r: &str| {
        let mut v = nash.clone();
        v["locks"] = json!([{"node": "", "action": 0, "range": r}]);
        v
    };
    let set = |r: &str| {
        let mut v = nash.clone();
        v["steps"] = json!([{"set_strategy": {"node": "", "ranges": [r, null]}}]);
        v
    };
    for (range, part) in [
        ("AA,8zz", "8zz"),
        ("AK,QQ,8zz", "8zz"),
        ("AK,QQ,TT,99,KQx", "KQx"),
        ("AK,QQ,TT,99,88:2", "88:2"),
    ] {
        for (op, args) in [
            ("postflop_solve", two(range)),
            ("postflop_solve_multiway", three(range)),
            ("postflop_solve", folded(range)),
            ("nash", lock(range)),
            ("nash", set(range)),
        ] {
            let e = theta_api::call(op, &args).map(|_| ()).unwrap_err();
            let hand = part.split(':').next().unwrap();
            assert!(e.contains(hand), "{op} {range}: {e}");
            let f = theta_runtime::fault::of(&e).unwrap_or_else(|| panic!("{op} {range}: {e}"));
            let folded = args.get("bunching").is_some();
            let code = if folded { "bunching" } else { "range_text" };
            assert_eq!(f.code.as_str(), code, "{op} {range}: {e}");
            assert!(f.plain.contains(part), "{op} {range}: {}", f.plain);
        }
    }
    for range in [
        "AK, QQ, [50]TT, 99[/50]",
        "AK:0.5,QQ,AhQh:0.25",
        "AK,QQ,TT:0",
    ] {
        theta_api::call("postflop_solve", &two(range)).unwrap();
        theta_api::call("nash", &lock(range)).unwrap();
    }
}
