//! postflop_report against a player model (`villain_model`) where the flops do not fit in f32: the automatic storage is
//! one that takes the model's nodelocks and keeps the average it is fitted to (compact_avg, else compact with a note; not 16-bit), and a storage that cannot hold the report is refused
//! before anything is solved. CPU only. No ante (the pot is dead money).

mod ev_bound;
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
    let mut spot = json!({"pot": 100, "ante": 0, "stack": 200, "oop_range": "AA-77,AK,AQ,AJs,KQ,QJs,JTs,T9s", "ip_range": "AA-77,AK,AQ,AJ,KQs,QJs,JTs,98s",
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

/// Where f32 does not fit, the report is solved in compact_avg: the model is fitted to the average strategy there as in f32, so no note says
/// otherwise, and its frequency holds. What the storage may not change is what the spot is worth without the model. (The EV against the model goes by
/// which of several equally good strategies the solve found, by 3.3 % of the pot in f32 alone: docs/reference/models.md. It has a loose bound.)
#[test]
fn a_report_against_a_model_that_does_not_fit_in_f32_keeps_the_average() {
    let extra = |mb: Option<f64>| {
        let mut x = json!({"oop_range": "AA,QQ,AKs,KQs,QJs,JTs", "ip_range": "KK,TT,AKs,KJs,QJs,T9s", "cap": 2, "accuracy": 0.3});
        if let Some(mb) = mb {
            x["memory_mb"] = json!(mb);
        }
        args(x)
    };
    let (full, avg) = (
        needs(&extra(None), "f32"),
        needs(&extra(None), "compact_avg"),
    );
    assert!(avg < full, "{avg} and {full}");
    let r = run(&extra(Some((full + avg) / 2.0))).0.unwrap();
    let x = &r["flops"][0];
    assert_eq!(x["storage"], "compact_avg", "{r}");
    assert_eq!(r["flops_by_storage"], json!({"compact_avg": 1}));
    assert!(
        r["storage_note"].is_null() && x["villain_model"]["fitted_to"].is_null(),
        "{r}"
    );
    let bets = after_check(x);
    assert!((bets - 0.6).abs() < 2e-3, "the model bets {bets}");
    let without = |storage: &str| {
        let mut a = extra(None);
        a.as_object_mut().unwrap().remove("villain_model");
        a["spot"]["storage"] = json!(storage);
        let row = run(&a).0.unwrap()["flops"][0].clone();
        assert_eq!(row["storage"], storage);
        row
    };
    let (against, x, y) = std::thread::scope(|s| {
        let y = s.spawn(|| without("f32"));
        let against = s.spawn(|| run(&extra(None)).0.unwrap()["flops"][0].clone());
        (against.join().unwrap(), without("compact_avg"), y.join().unwrap())
    });
    // In % of the pot; the last strategy's model (compact) is further off than this.
    const AGAINST_THE_MODEL: f64 = 4.0;
    assert_eq!(against["storage"], "f32");
    let (ev, want) = (f(&r["flops"][0]["oop"]["ev"]), f(&against["oop"]["ev"]));
    assert!((ev - want).abs() < AGAINST_THE_MODEL, "against the model {ev} in compact_avg, {want} in f32");
    let (ev, want) = (f(&x["oop"]["ev"]), f(&y["oop"]["ev"]));
    // In % of the pot (100 chips): both solves' own accuracy by the worse player (`ev_bound`).
    let errors = ev_bound::of_a_row(&x) + ev_bound::of_a_row(&y);
    assert!(
        (ev - want).abs() < errors,
        "{ev} in compact_avg, {want} in f32 ({errors})"
    );
}

/// How often IP bets after a check in a report's row.
fn after_check(row: &Value) -> f64 {
    row["ip"]["actions_after_check"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["key"] != "check")
        .map(|a| f(&a["frequency"]))
        .sum()
}

/// compact_avg runs on the CPU: a report asked onto the GPU says so in the row (where there is no GPU, the report says why), and a plain
/// one keeps 16-bit.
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
    assert_eq!(
        theta_api::call("postflop_report", &plain).unwrap().json["estimate"]["storage"],
        "16bit"
    );
    a["device"] = json!("gpu");
    let report = run(&a).0.unwrap();
    let row = report["flops"][0].clone();
    assert_eq!(
        (&row["storage"], &row["device"]),
        (&json!("compact_avg"), &json!("cpu")),
        "{row}"
    );
    // Without a GPU the report itself says once why nothing ran there; its flops were asked for on the CPU.
    if !theta_study::spots::gpu_ready() {
        let d = &report["run_device"];
        assert_eq!((&d["requested"], &d["used"]), (&json!("gpu"), &json!("cpu")), "{d}");
        assert!(d["why"].as_str().unwrap().starts_with("gpu refused: "), "{d}");
        return;
    }
    assert!(
        row["device_note"]
            .as_str()
            .unwrap()
            .contains("compact_avg runs on the CPU only"),
        "{row}"
    );
}

/// Where compact_avg does not fit either, the report is solved in compact: to its accuracy against the model, whose
/// frequency holds, and OOP gains on the equilibrium. (Not the f32 report's EVs: the model is fitted to the solved
/// strategy, and compact keeps the last one instead of the average, so the model bets other hands; the answer says so.)
#[test]
fn a_report_that_fits_only_in_compact_says_so() {
    let bare = args(json!({}));
    let a =
        args(json!({"memory_mb": (needs(&bare, "compact_avg") + needs(&bare, "compact")) / 2.0}));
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
    let bets = after_check(x);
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
        (partly(json!({"storage": "compact"})), "needs the average strategies"),
        (partly(json!({"low_memory": true})), "needs the average strategies"),
        (
            partly(json!({"storage": "compact_avg"})),
            "needs the average strategies",
        ),
        (args(json!({"algorithm": "pio_cfr"})), "theta's kernel"),
        (with(json!({"model": "no such model"})), "no such model"),
        (with(json!({"player": "btn"})), "villain_model.player must be oop or ip"),
        (with(json!({"aggressor": "btn"})), "villain_model.aggressor must be oop, ip or none"),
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

/// The model's nodelocks hold on the river's 8-bit rows as on the f32 rows before it, with strategy sums (compact_avg) and
/// without, and through a save: the opened spot has the same strategies and EVs.
#[test]
fn the_models_river_locks_hold_in_the_compact_storages() {
    let dir = theta_runtime::tempdir::TempDir::new("river-locks");
    for storage in ["compact", "compact_avg"] {
        let mut s = args(json!({"storage": storage}))["spot"].clone();
        (s["board"], s["handle"]) = (json!("Kh7d2c5s"), json!(storage));
        theta_api::call("postflop_solve", &s).unwrap();
        let model = args(json!({}))["villain_model"]["model"].clone();
        let m = theta_api::call(
            "postflop_play_as_model",
            &json!({"handle": storage, "model": model, "player": "ip", "accuracy": 1}),
        )
        .unwrap()
        .json;
        assert!(f(&m["run"]["iterations"]) > 0.0, "{m}");
        let bets = |handle: &str, line: &str| -> f64 {
            let n = theta_api::call("postflop_node", &json!({"handle": handle, "line": line}))
                .unwrap()
                .json;
            n["actions"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|a| a["label"] != "Check")
                .map(|a| f(&a["frequency"]))
                .sum()
        };
        let file = dir.path().join(format!("{storage}.theta"));
        theta_api::call("postflop_save", &json!({"handle": storage, "save": file})).unwrap();
        let opened = format!("{storage}-opened");
        theta_api::call("postflop_load", &json!({"handle": opened, "file": file})).unwrap();
        for line in ["check", "check, check, 9h, check"] {
            for handle in [storage, opened.as_str()] {
                let b = bets(handle, line);
                assert!(
                    (b - 0.6).abs() < 2e-3,
                    "{handle} {line}: the model bets {b}"
                );
            }
        }
        let ev = |handle: &str| {
            f(
                &theta_api::call("postflop_node", &json!({"handle": handle, "line": ""}))
                    .unwrap()
                    .json["players"]["oop"]["ev"],
            )
        };
        let (was, is) = (ev(storage), ev(&opened));
        assert!(
            (was - is).abs() < 0.01,
            "{storage}: OOP EV {was}, opened {is}"
        );
        for handle in [storage, opened.as_str()] {
            theta_api::call("postflop_close", &json!({"handle": handle})).unwrap();
        }
    }
}

/// Every row names its storage, also where nothing was solved (max_iterations 0: it was null).
#[test]
fn a_row_names_its_storage_without_an_iteration() {
    for storage in ["f32", "compact_avg"] {
        let r = run(&args(json!({"storage": storage, "max_iterations": 0})))
            .0
            .unwrap();
        assert_eq!(r["flops"][0]["storage"], storage, "{r}");
        assert_eq!(r["flops_by_storage"], json!({storage: 1}));
    }
}

/// A spot solved in 16 bits takes no nodelock: the refusals name the storages that do, and those do.
#[test]
fn a_refused_nodelock_names_a_way_out() {
    let mut s = args(json!({"accuracy": 0, "max_iterations": 4}))["spot"].clone();
    (s["board"], s["handle"]) = (json!("Kh7d2c5s"), json!("sixteen"));
    let model =
        json!({"handle": "sixteen", "model": "station", "player": "ip", "max_iterations": 1});
    let lock = json!({"handle": "sixteen", "line": "", "strategy": {"all": [1, 0, 0]}, "max_iterations": 1});
    let mut solve = |extra: Value| {
        for (k, v) in extra.as_object().unwrap() {
            s[k] = v.clone();
        }
        theta_api::call("postflop_solve", &s).unwrap();
    };
    solve(json!({"storage": "16bit"}));
    let refused = |op: &str, a: &Value| {
        theta_api::call(op, a)
            .map(|o| o.json)
            .unwrap_err()
            .to_string()
    };
    let (e, l) = (
        refused("postflop_play_as_model", &model),
        refused("postflop_lock", &lock),
    );
    assert!(
        e.contains("storage \"f32\"") && e.contains("compact_avg"),
        "{e}"
    );
    assert!(
        l.contains("storage \"f32\"") && l.contains("low_memory"),
        "{l}"
    );
    for (extra, op, a) in [
        (
            json!({"storage": "compact_avg"}),
            "postflop_play_as_model",
            &model,
        ),
        (
            json!({"storage": "auto", "low_memory": true}),
            "postflop_lock",
            &lock,
        ),
        (
            json!({"storage": "f32", "low_memory": false}),
            "postflop_lock",
            &lock,
        ),
    ] {
        solve(extra);
        theta_api::call(op, a).unwrap_or_else(|e| panic!("{op}: {e}"));
    }
    theta_api::call("postflop_close", &json!({"handle": "sixteen"})).unwrap();
}

/// Where the player almost never bets in the solve and the model has no size, the fit scales up solver noise: the row and the
/// text say so, name the decision and how little there was, and ask for a size. Not with a size told, and not where the
/// player bets often (IP after a check: 0.4 % of the time on QsQd6h, 34 % on JhTh8c).
#[test]
fn sizes_scaled_up_from_noise_are_said() {
    let report = |size: Option<f64>| {
        let mut a = args(
            json!({"oop_range": "AA,QQ,AKs,KQs,QJs,JTs", "ip_range": "KK,TT,AKs,KJs,QJs,T9s", "cap": 2, "accuracy": 0.5}),
        );
        a["flops"] = json!(["QsQd6h", "JhTh8c"]);
        if let Some(x) = size {
            a["villain_model"]["model"]["postflop"]["any"]["bet_size_pct"] = json!(x);
        }
        theta_api::call("postflop_report", &a).unwrap()
    };
    let (free, sized) = std::thread::scope(|s| {
        let t = s.spawn(|| report(Some(75.0)));
        (report(None), t.join().unwrap())
    });
    let (rare, often) = (
        &free.json["flops"][0]["villain_model"],
        &free.json["flops"][1]["villain_model"],
    );
    let at = &rare["model"]["sizes_from_noise"]["decisions"];
    assert_eq!(
        (
            at.as_array().unwrap().len(),
            &at[0]["decision"],
            &at[0]["set"]
        ),
        (1, &json!("IP after check"), &json!("bet_size_pct")),
        "{at}"
    );
    assert!(
        f(&at[0]["solved_pct"]) < 3.0 && f(&at[0]["told_pct"]) == 60.0,
        "{at}"
    );
    let sizes = at[0]["sizes"].as_array().unwrap();
    let bets: f64 = sizes.iter().map(|x| f(&x["model_pct"])).sum();
    assert!(
        (bets - 60.0).abs() < 0.1
            && sizes
                .iter()
                .all(|x| f(&x["solved_pct"]) < 3.0 && x["from_noise"] == true),
        "{at}"
    );
    let said = rare["size_warning"].as_str().unwrap();
    assert!(
        said.contains("IP after check") && said.contains("60%") && said.contains("bet_size_pct"),
        "{said}"
    );
    assert!(often["size_warning"].is_null(), "{}", often["size_warning"]);
    let all = free.json["size_warning"].as_str().unwrap();
    assert!(
        all.contains("1 of 2 flops (QsQd6h)") && free.text.contains(all),
        "{}",
        free.text
    );
    for r in sized.json["flops"].as_array().unwrap() {
        assert!(
            r["villain_model"]["size_warning"].is_null()
                && r["villain_model"]["model"]["sizes_from_noise"].is_null(),
            "{r}"
        );
    }
    assert!(
        sized.json["size_warning"].is_null() && !sized.text.contains("noise"),
        "{}",
        sized.text
    );
}

/// Deep, the sizes of the streets after the spot's first matter as much: postflop_play_as_model says how much of the pot the
/// fit puts in there with sizes the solve hardly takes, and at which line most of it. 100 behind in a pot of 5.5, no ante.
#[test]
fn sizes_from_noise_on_later_streets_are_said() {
    let size = json!({"bet": "75", "raise": "a"});
    let s = json!({"handle": "later", "board": "Kd8d4s2c", "pot": 5.5, "ante": 0, "stack": 100, "oop_range": "TT+,AQs+,A5s-A4s,KQs,AKo", "ip_range": "QQ-88,AQs-AJs,KQs-KJs,QJs,JTs,T9s,AQo",
        "bets": {"turn": size, "river": size}, "cap": 2, "accuracy": 0.3, "max_iterations": 1000, "threads": 2});
    theta_api::call("postflop_solve", &s).unwrap();
    let play = |size: Value| {
        let mut any = json!({"stab": 0.6, "cbet": 0.6, "lead": 0.6});
        if !size.is_null() {
            any["bet_size_pct"] = size;
        }
        let a = json!({"handle": "later", "model": {"name": "bettor", "postflop": {"any": any}}, "player": "ip", "max_iterations": 0});
        theta_api::call("postflop_play_as_model", &a).unwrap()
    };
    let o = play(Value::Null);
    let later = &o.json["model"]["sizes_from_noise"]["later_streets"];
    assert!(
        f(&later["pct_pot_in"]) >= 50.0
            && f(&later["solved_pct"]) < 3.0
            && f(&later["model_pct"]) > f(&later["solved_pct"]),
        "{}",
        o.json["model"]
    );
    assert!(
        later["most_at"].as_str().unwrap().contains("river"),
        "{later}"
    );
    assert!(
        o.text.contains("warning: ")
            && o.text.contains("On later streets")
            && o.text.contains("bet_size_pct"),
        "{}",
        o.text
    );
    let sized = play(json!(75));
    assert!(
        sized.json["model"]["size_warning"].is_null() && !sized.text.contains("warning"),
        "{}",
        sized.text
    );
    theta_api::call("postflop_close", &json!({"handle": "later"})).unwrap();
}
