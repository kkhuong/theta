//! postflop_report against a player model (`villain_model`) where the flops do not fit in f32: the automatic storage is
//! one that takes the model's nodelocks and keeps the average it is fitted to (compact_avg, else compact with a note; not 16-bit), and a storage that cannot hold the report is refused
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

/// What the first flop needs in `storage` against the model of `a`, MB.
fn needs(a: &Value, storage: &str) -> f64 {
    let mut a = a.clone();
    (a["spot"]["storage"], a["estimate_only"]) = (json!(storage), json!(true));
    f(&theta_api::call("postflop_report", &a).unwrap().json["estimate"]["memory_bytes"]) / 1e6
}

/// Where f32 does not fit, the report is solved in compact_avg: the model is fitted to the average strategy there as in f32,
/// so it is the same model. OOP's EV against it is f32's to the solves' accuracy (compact, fitted to the last strategy: 4.9 %
/// of the pot off on this spot), and no note says otherwise. The review's first case (results/report_locked_gpu_2026-12-24).
#[test]
fn a_report_against_a_model_that_does_not_fit_in_f32_keeps_the_average() {
    let extra = |mb: Option<f64>| {
        let mut x = json!({"oop_range": "AA,QQ,AKs,KQs,QJs,JTs", "ip_range": "KK,TT,AKs,KJs,QJs,T9s", "cap": 2, "accuracy": 0.3});
        if let Some(mb) = mb {
            x["memory_mb"] = json!(mb);
        }
        args(x)
    };
    let (full, avg) = (needs(&extra(None), "f32"), needs(&extra(None), "compact_avg"));
    assert!(avg < full, "{avg} and {full}");
    let r = run(&extra(Some((full + avg) / 2.0))).0.unwrap();
    let x = &r["flops"][0];
    assert_eq!(x["storage"], "compact_avg", "{r}");
    assert_eq!(r["flops_by_storage"], json!({"compact_avg": 1}));
    assert!(r["storage_note"].is_null() && x["villain_model"]["fitted_to"].is_null(), "{r}");
    let y = run(&extra(None)).0.unwrap()["flops"][0].clone();
    assert_eq!(y["storage"], "f32");
    let (ev, want) = (f(&x["oop"]["ev"]), f(&y["oop"]["ev"]));
    let errors: f64 = [x, &y].iter().map(|r| f(&r["exploitability_pct"]) + f(&r["villain_model"]["solved_again"]["exploitability_pct"])).sum();
    // In % of the pot (100 chips): the four solves' own accuracy, 1.2 at most.
    assert!((ev - want).abs() < errors, "{ev} in compact_avg, {want} in f32 ({errors})");
}

/// compact_avg runs on the CPU: a report asked onto the GPU says so in the row, and a plain one keeps 16-bit.
#[test]
fn the_storage_of_a_report_that_does_not_fit_in_f32() {
    let a = args(json!({}));
    let limit = json!((needs(&a, "f32") + needs(&a, "compact_avg")) / 2.0);
    let mut a = args(json!({"memory_mb": limit, "accuracy": 0, "max_iterations": 10}));
    let mut plain = a.clone();
    plain.as_object_mut().unwrap().remove("villain_model");
    plain["estimate_only"] = json!(true);
    // The plain tree without room for locks may fit in f32: a limit under that.
    plain["spot"]["memory_mb"] = json!(tight());
    assert_eq!(theta_api::call("postflop_report", &plain).unwrap().json["estimate"]["storage"], "16bit");
    a["device"] = json!("gpu");
    let row = run(&a).0.unwrap()["flops"][0].clone();
    assert_eq!((&row["storage"], &row["device"]), (&json!("compact_avg"), &json!("cpu")), "{row}");
    assert!(row["device_note"].as_str().unwrap().contains("compact_avg runs on the CPU only"), "{row}");
}

/// Where compact_avg does not fit either, the report is solved in compact: to its accuracy against the model, whose
/// frequency holds, and OOP gains on the equilibrium. (Not the f32 report's EVs: the model is fitted to the solved
/// strategy, and compact keeps the last one instead of the average, so the model bets other hands; the answer says so.)
#[test]
fn a_report_that_fits_only_in_compact_says_so() {
    let bare = args(json!({}));
    let a = args(json!({"memory_mb": (needs(&bare, "compact_avg") + needs(&bare, "compact")) / 2.0}));
    let mut plain = bare.clone();
    plain.as_object_mut().unwrap().remove("villain_model");
    let (against, equilibrium) = std::thread::scope(|s| {
        let p = s.spawn(|| run(&plain).0.unwrap());
        (run(&a).0.unwrap(), p.join().unwrap())
    });
    let (x, y) = (&against["flops"][0], &equilibrium["flops"][0]);
    // The answer names the storage, and what compact does to a model; a plain report has no such note.
    for (r, storage) in [(&against, "compact"), (&equilibrium, "f32")] {
        assert_eq!(r["flops"][0]["storage"], storage, "{r}");
        assert_eq!(r["flops_by_storage"], json!({storage: 1}));
        assert_eq!(r["storage_note"].is_string(), storage == "compact", "{}", r["storage_note"]);
    }
    assert_eq!(x["villain_model"]["fitted_to"], "last strategy");
    let again = &x["villain_model"]["solved_again"];
    assert_eq!(again["exact_best_response"], false, "{again}");
    assert!(f(&again["exploitability_pct"]) <= 1.0 && f(&x["exploitability_pct"]) <= 1.0, "{x}");
    assert!(f(&x["oop"]["ev"]) > f(&y["oop"]["ev"]) + 1.0, "{x} and {y}");
    let bets: f64 = x["ip"]["actions_after_check"].as_array().unwrap().iter().filter(|a| a["key"] != "check").map(|a| f(&a["frequency"])).sum();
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
