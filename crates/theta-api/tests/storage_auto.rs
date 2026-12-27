//! `postflop_solve`'s `storage: "auto"` (the default; theta-study `spots::storage`): f32 when its estimate fits the
//! memory limit (then exactly the f32 solve), else 16-bit, else compact; which and why in `run.estimate`.

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

/// A small turn (the compact storage's API test spot). No ante (the pot is dead money at the root).
fn spot(extra: Value) -> Value {
    let mut a = json!({"board": "Kh7d2c5s", "pot": 100, "ante": 0, "stack": 150,
        "oop_range": "AA,KK,AK,KQs,QJs,JTs,T9s,98s,76s", "ip_range": "QQ-88,AQ,KQ,KJs,QJs,JTs",
        "bets": {"turn": {"bet": "50", "raise": "a"}, "river": {"bet": "75", "raise": "a"}},
        "threads": 2, "accuracy": 0.3, "max_iterations": 2000, "cache": false});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn solve(args: Value) -> Value {
    let r = call("postflop_solve", args);
    call("postflop_close", json!({"handle": r["handle"]}));
    r
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn mb(e: &Value, key: &str) -> f64 {
    f(&e[key]) / 1e6
}

#[test]
fn auto_takes_the_first_storage_that_fits() {
    let e = call("postflop_solve", spot(json!({"estimate_only": true})))["estimate"].clone();
    assert_eq!(e["storage"], "f32");
    let (f32_mb, b16_mb) = (mb(&e, "memory_bytes"), mb(&e, "memory_bytes_compressed"));
    let compact_mb = mb(&call("postflop_solve", spot(json!({"estimate_only": true, "storage": "compact"})))["estimate"], "memory_bytes");
    assert!(compact_mb < b16_mb && b16_mb < f32_mb, "{compact_mb} {b16_mb} {f32_mb}");

    // Fits in f32: the f32 solve, bit for bit (auto is the default).
    let plain = solve(spot(json!({})));
    let auto = solve(spot(json!({"storage": "auto", "memory_mb": f32_mb * 1.01})));
    let f32 = solve(spot(json!({"storage": "f32"})));
    for r in [&plain, &auto] {
        assert_eq!(r["run"]["estimate"]["storage"], "f32");
        assert_eq!(r["game_value"], f32["game_value"]);
        assert_eq!(r["exploitability"], f32["exploitability"]);
        assert_eq!(r["run"]["checks"], f32["run"]["checks"]);
        assert_eq!(r["root"]["actions"], f32["root"]["actions"]);
    }
    assert!(plain["run"]["estimate"]["storage_reason"].as_str().unwrap().starts_with("auto: "));
    assert!(f32["run"]["estimate"]["storage_reason"].as_str().unwrap().starts_with("asked"));

    // f32 over the limit: 16-bit; then compact.
    let s16 = call("postflop_solve", spot(json!({"memory_mb": (f32_mb + b16_mb) / 2.0, "handle": "auto16"})));
    let e16 = &s16["run"]["estimate"];
    assert_eq!(e16["storage"], "16bit", "{e16}");
    assert!(e16["storage_reason"].as_str().unwrap().contains("f32 needs"), "{e16}");
    assert!(f(&s16["exploitability_pct"]) <= 0.3);
    assert!((f(&s16["game_value"]["oop"]) - f(&f32["game_value"]["oop"])).abs() < 0.6, "{s16} vs {f32}");
    // A 16-bit solve saves and loads.
    let dir = TempDir::new("storage16");
    let file = dir.join("s16.theta");
    call("postflop_save", json!({"handle": "auto16", "save": file.to_string_lossy()}));
    let l = call("postflop_load", json!({"file": file.to_string_lossy(), "handle": "auto16-loaded"}));
    assert_eq!(l["board"], "Kh7d2c5s");
    for h in ["auto16", "auto16-loaded"] {
        call("postflop_close", json!({"handle": h}));
    }
    let c = solve(spot(json!({"memory_mb": (b16_mb + compact_mb) / 2.0})));
    assert_eq!(c["run"]["estimate"]["storage"], "compact", "{}", c["run"]["estimate"]);
    assert!(f(&c["exploitability_pct"]) <= 0.3);

    // Nothing fits: refused, naming f32's size as before (the app reads it), the others in the reason.
    let err = theta_api::call("postflop_solve", &spot(json!({"memory_mb": compact_mb / 2.0}))).unwrap_err();
    assert!(err.contains(&format!("needs about {f32_mb:.0} MB in storage f32")), "{err}");
    assert!(err.contains("compact needs"), "{err}");

    // low_memory: f32 regrets only, else compact; never 16-bit.
    let low = solve(spot(json!({"low_memory": true, "memory_mb": (b16_mb + compact_mb) / 2.0})));
    assert_eq!(low["run"]["estimate"]["storage"], "compact");
    assert!(theta_api::call("postflop_solve", &spot(json!({"low_memory": true, "storage": "16bit"}))).is_err());
    // Asked storages are kept.
    assert_eq!(solve(spot(json!({"storage": "16bit"})))["run"]["estimate"]["storage"], "16bit");
    assert!(theta_api::call("postflop_solve", &spot(json!({"storage": "u16"}))).is_err());
}
