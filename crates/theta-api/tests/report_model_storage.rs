//! postflop_report against a player model (`villain_model`) where the flops do not fit in f32: the automatic storage is
//! one that takes the model's nodelocks (compact, not 16-bit), and a storage that cannot hold the report is refused
//! before anything is solved. CPU only. No ante (the pot is dead money).

use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use theta_api::control::{call_with, Control};

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// Ranges wide enough that compact with the locks is well under f32 (on 25 hands it is not: a decision's bookkeeping).
/// Bets on every street, so the model's locks and the 8-bit rows of the compact storage meet on the river.
fn args(extra: Value) -> Value {
    let mut spot = json!({"pot": 100, "stack": 200, "oop_range": "AA-77,AK,AQ,AJs,KQ,QJs,JTs,T9s", "ip_range": "AA-77,AK,AQ,AJ,KQs,QJs,JTs,98s",
        "bets": {"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}},
        "cap": 1, "accuracy": 1, "max_iterations": 1000, "settle": false, "threads": 2});
    for (k, v) in extra.as_object().unwrap() {
        spot[k] = v.clone();
    }
    json!({"spot": spot, "flops": ["Kh7d2c"], "refresh": true, "lead_raise": "", "device": "cpu",
           "villain_model": {"model": {"name": "bettor", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}}, "player": "ip"}})
}

/// A memory limit (MB) between what the first flop needs in 16 bits and in f32.
fn tight() -> f64 {
    let mut s = args(json!({}))["spot"].clone();
    (s["board"], s["estimate_only"]) = (json!("Kh7d2c"), json!(true));
    let e = theta_api::call("postflop_solve", &s).unwrap().json["estimate"].clone();
    let (full, half) = (
        f(&e["memory_bytes"]) / 1e6,
        f(&e["memory_bytes_compressed"]) / 1e6,
    );
    assert!(half < full, "{e}");
    (full + half) / 2.0
}

/// The report, and how many progress reports of a solve it made.
fn run(a: &Value) -> (Result<Value, String>, usize) {
    let seen = Arc::new(AtomicUsize::new(0));
    let n = seen.clone();
    let progress = Arc::new(move |_: &Value| {
        n.fetch_add(1, Ordering::Relaxed);
    });
    let r = call_with(
        "postflop_report",
        a,
        Control {
            progress: Some(progress),
            ..Control::default()
        },
    );
    (
        r.map(|o| o.json).map_err(|e| e.to_string()),
        seen.load(Ordering::Relaxed),
    )
}

/// Where only 16 bits or less fit, the report is solved in compact: to its accuracy against the model, whose frequency holds,
/// and OOP gains on the equilibrium. (Not the f32 report's EVs: the model is fitted to the solved strategy, and compact
/// keeps the last one instead of the average, so the model bets other hands.)
#[test]
fn a_report_against_a_model_that_does_not_fit_in_f32_is_solved_in_compact() {
    let a = args(json!({"memory_mb": tight()}));
    let mut plain = a.clone();
    plain.as_object_mut().unwrap().remove("villain_model");
    for (a, storage) in [(&a, "compact"), (&plain, "16bit")] {
        let mut a = a.clone();
        a["estimate_only"] = json!(true);
        let e = theta_api::call("postflop_report", &a).unwrap().json;
        assert_eq!(e["estimate"]["storage"], storage, "{e}");
    }
    let (against, equilibrium) = std::thread::scope(|s| {
        let p = s.spawn(|| run(&plain).0.unwrap());
        (run(&a).0.unwrap(), p.join().unwrap())
    });
    let (x, y) = (&against["flops"][0], &equilibrium["flops"][0]);
    // The answer names the storage, and what compact does to a model; a plain report has no such note.
    for (r, storage) in [(&against, "compact"), (&equilibrium, "16bit")] {
        assert_eq!(r["flops"][0]["storage"], storage, "{r}");
        assert_eq!(r["flops_by_storage"], json!({storage: 1}));
        assert_eq!(
            r["storage_note"].is_string(),
            storage == "compact",
            "{}",
            r["storage_note"]
        );
    }
    assert_eq!(x["villain_model"]["fitted_to"], "last strategy");
    let again = &x["villain_model"]["solved_again"];
    assert_eq!(again["exact_best_response"], false, "{again}");
    assert!(
        f(&again["exploitability_pct"]) <= 1.0 && f(&x["exploitability_pct"]) <= 1.0,
        "{x}"
    );
    assert!(f(&x["oop"]["ev"]) > f(&y["oop"]["ev"]) + 1.0, "{x} and {y}");
    let bets: f64 = x["ip"]["actions_after_check"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["key"] != "check")
        .map(|a| f(&a["frequency"]))
        .sum();
    assert!((bets - 0.6).abs() < 2e-3, "the model bets {bets}");
}

/// Storages that cannot hold the report: refused with the reason, before any solve.
#[test]
fn a_storage_that_cannot_be_locked_is_refused_before_solving() {
    let partly = |extra: Value| {
        let mut a = args(extra);
        a["villain_model"]["trust"] = json!(0.5);
        a
    };
    let with = |vm: Value| {
        let mut a = args(json!({}));
        for (k, v) in vm.as_object().unwrap() {
            a["villain_model"][k] = v.clone();
        }
        a
    };
    for (a, why) in [
        (
            args(json!({"storage": "16bit"})),
            "storage 16bit cannot be nodelocked",
        ),
        (partly(json!({"storage": "compact"})), "trust below 1 needs"),
        (partly(json!({"low_memory": true})), "trust below 1 needs"),
        (
            partly(json!({"storage": "compact_avg"})),
            "trust below 1 needs",
        ),
        (args(json!({"algorithm": "pio_cfr"})), "theta's kernel"),
        (with(json!({"model": "no such model"})), "no such model"),
        (with(json!({"player": "btn"})), "player \"btn\""),
        (with(json!({"aggressor": "btn"})), "aggressor \"btn\""),
        (
            partly(json!({"memory_mb": tight()})),
            "more than the memory limit",
        ),
    ] {
        let (r, solves) = run(&a);
        let e = r.unwrap_err();
        assert!(e.contains(why), "{e}");
        assert_eq!(solves, 0, "refused after a solve had started: {e}");
    }
}

/// The note is about the last strategy, not about compact: low_memory in f32 has it, plain f32 does not. Turned to text too.
#[test]
fn a_report_says_when_the_model_is_fitted_to_the_last_strategy() {
    for (extra, noted) in [(json!({"low_memory": true}), true), (json!({}), false)] {
        let mut a = args(extra);
        (a["spot"]["accuracy"], a["spot"]["max_iterations"]) = (json!(0), json!(10));
        let o = theta_api::call("postflop_report", &a).unwrap();
        assert_eq!(o.json["flops_by_storage"], json!({"f32": 1}));
        assert_eq!(
            o.json["storage_note"].is_string(),
            noted,
            "{}",
            o.json["storage_note"]
        );
        assert_eq!(o.text.contains("the last strategy"), noted, "{}", o.text);
    }
}

/// The compact storage's room counts the model's locks: more than the plain tree's, and a limit only the plain tree meets
/// is refused (before, a report took up to twice its limit).
#[test]
fn the_memory_of_a_compact_report_counts_the_locks() {
    let estimate = |a: &Value| {
        let mut a = a.clone();
        a["estimate_only"] = json!(true);
        theta_api::call("postflop_report", &a).unwrap().json["estimate"].clone()
    };
    let compact = args(json!({"storage": "compact"}));
    let mut plain = compact.clone();
    plain.as_object_mut().unwrap().remove("villain_model");
    let (locked, bare) = (
        f(&estimate(&compact)["memory_bytes"]) / 1e6,
        f(&estimate(&plain)["memory_bytes"]) / 1e6,
    );
    assert!(locked > bare + 5.0, "{locked} MB with the locks, {bare}");
    let limit = json!((locked + bare) / 2.0);
    let (r, solves) = run(&args(json!({"storage": "compact", "memory_mb": limit})));
    let e = r.unwrap_err();
    assert!(e.contains("memory limit"), "{e}");
    assert_eq!(solves, 0, "{e}");
}

/// The model's nodelocks hold on the river's 8-bit rows as on the f32 rows before it.
#[test]
fn the_models_river_locks_hold_in_compact() {
    let mut s = args(json!({"storage": "compact"}))["spot"].clone();
    (s["board"], s["handle"]) = (json!("Kh7d2c5s"), json!("river-locks"));
    theta_api::call("postflop_solve", &s).unwrap();
    let model = args(json!({}))["villain_model"]["model"].clone();
    let m = theta_api::call(
        "postflop_play_as_model",
        &json!({"handle": "river-locks", "model": model, "player": "ip", "accuracy": 1}),
    )
    .unwrap()
    .json;
    assert!(f(&m["run"]["iterations"]) > 0.0, "{m}");
    for line in ["check", "check, check, 9h, check"] {
        let n = theta_api::call(
            "postflop_node",
            &json!({"handle": "river-locks", "line": line}),
        )
        .unwrap()
        .json;
        let bets: f64 = n["actions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["label"] != "Check")
            .map(|a| f(&a["frequency"]))
            .sum();
        assert!((bets - 0.6).abs() < 2e-3, "{line}: the model bets {bets}");
    }
    theta_api::call("postflop_close", &json!({"handle": "river-locks"})).unwrap();
}
