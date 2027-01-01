//! postflop_report against a player model (`villain_model`) shared between the CPU worker and the GPU worker (device
//! both, 2026-12-24): the figures of the CPU, of the GPU and shared agree within the accuracy solved to, the rows stay
//! in flop order, a flop the GPU refuses or fails on midway is solved on the CPU, a cancel reaches the solve against the
//! model on the GPU worker. With a GPU only (Metal, or CubeCL: Mesa's lavapipe will do); without one the tests skip,
//! or fail under THETA_GPU_TEST=1. No ante: every spot starts on the flop (the pot is dead money).

#![cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]

mod ev_bound;

use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use theta_api::control::{call_with, Control};
use theta_postflop::gpu_fault::{inject, Fault};

fn gpu() -> bool {
    let ready = theta_study::spots::gpu_ready();
    assert!(
        ready || !theta_runtime::environment::GPU_TEST.on(),
        "THETA_GPU_TEST=1 and no GPU"
    );
    if !ready {
        eprintln!("no GPU: skipped");
    }
    ready
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

const FLOPS: [&str; 4] = ["Kh7d2c", "9s8s4d", "AhJc5d", "QsQd6h"];
/// How often the model bets when nobody has.
const BETS: f64 = 0.6;

/// IP as a player who bets 60 % of the time and has no number for facing a bet: those decisions stay free, so the
/// answer to him is a second solve.
fn leaves_decisions_free() -> Value {
    json!({"name": "bettor", "postflop": {"any": {"stab": BETS, "cbet": BETS, "lead": BETS}}})
}

/// The same player with a number for every decision: the answer to him is one walk.
fn fixes_every_decision() -> Value {
    json!({"name": "robot", "postflop": {"any": {"stab": BETS, "cbet": BETS, "lead": BETS, "fold_to_bet": 0.4, "raise_vs_bet": 0.1, "fold_to_raise": 0.5, "reraise": 0.1}}})
}

/// Pot 100, stacks 100, one bet size on the flop and the turn, raises all-in, the river checked.
fn args(device: &str, model: Value) -> Value {
    json!({"spot": {"pot": 100, "ante": 0, "stack": 100, "oop_range": "AA,KK,QQ,JJ,AK,AQ,KQ,QJ,JT,T9s,98s", "ip_range": "AA,KK,TT,99,AK,AJ,KJ,QJ,J9s,87s",
                    "bets": {"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "", "raise": ""}},
                    "cap": 2, "accuracy": 0.3, "max_iterations": 600, "settle": false, "threads": 4},
           "flops": FLOPS, "threads": 4, "refresh": true, "lead_raise": "", "device": device, "villain_model": {"model": model, "player": "ip"}})
}

/// [`args`] with bets on the flop only: a tree a software GPU solves in a moment, for the tests of who solves what.
fn small(device: &str, model: Value) -> Value {
    let mut a = args(device, model);
    a["spot"]["bets"]["turn"] = json!({"bet": "", "raise": ""});
    a
}

fn report(args: &Value) -> Value {
    report_under(args, Control::default())
}

/// The report with `control`'s progress and cancel; shared by the CPU and the GPU on a machine with few cores too.
fn report_under(args: &Value, control: Control) -> Value {
    theta_study::postflop::with_sharing_on_few_cores(|| call_with("postflop_report", args, control))
        .unwrap_or_else(|e| panic!("{e}"))
        .json
}

fn rows(r: &Value) -> &Vec<Value> {
    r["flops"].as_array().unwrap()
}

fn flops_of(r: &Value) -> Vec<&str> {
    rows(r)
        .iter()
        .map(|x| x["flop"].as_str().unwrap())
        .collect()
}

/// What a row says of the play (everything but the seconds).
fn figures(row: &Value) -> Value {
    let mut row = row.clone();
    row.as_object_mut().unwrap().remove("seconds");
    row
}

fn bet_after_check(row: &Value) -> f64 {
    row["ip"]["actions_after_check"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["key"] != "check")
        .map(|a| f(&a["frequency"]))
        .sum()
}

/// Two reports of the same question. Each row's EVs within every accuracy its two solves stopped at on both sides, by the worse player (`ev_bound`) (the
/// first solve decides how the model's numbers are fitted, the second the answer), + 0.2 % of the pot for f32.
fn agree(a: &Value, b: &Value, what: &str) {
    assert_eq!(flops_of(a), flops_of(b), "{what}: flop order");
    for (x, y) in rows(a).iter().zip(rows(b)) {
        assert_eq!(x["weight"], y["weight"]);
        let bound = ev_bound::of_a_row(x) + ev_bound::of_a_row(y) + 0.2;
        assert!(
            bound < 1.6,
            "{what} {}: solved to the accuracy, {bound}",
            x["flop"]
        );
        for p in ["oop", "ip"] {
            let (e, g) = (f(&x[p]["ev"]), f(&y[p]["ev"]));
            println!(
                "{what} {} {p}: {e} {} / {g} {}, bound {bound:.3}",
                x["flop"], x["device"], y["device"]
            );
            assert!(
                (e - g).abs() <= bound,
                "{what} {} {p}: EV {e} and {g}, bound {bound}",
                x["flop"]
            );
            assert!(
                (f(&x[p]["equity"]) - f(&y[p]["equity"])).abs() < 1e-3,
                "{what} {} {p}: equity",
                x["flop"]
            );
        }
        for r in [x, y] {
            assert!(
                (bet_after_check(r) - BETS).abs() < 2e-3,
                "{what} {}: the model bets {}",
                r["flop"],
                bet_after_check(r)
            );
        }
        // The sizes scaled up from solver noise, and the warning that quotes them, are figures of each side's own first solve.
        let locked = |r: &Value| {
            let mut m = r["villain_model"]["model"].clone();
            let o = m.as_object_mut().unwrap();
            for k in ["size_warning", "sizes_from_noise"] {
                o.remove(k);
            }
            m
        };
        assert_eq!(
            locked(x),
            locked(y),
            "{what} {}: the same decisions locked",
            x["flop"]
        );
    }
    for k in ["flops", "weight"] {
        assert_eq!(a["overall"][k], b["overall"][k], "{what}: {k}");
    }
    assert_eq!(
        a["groups"].as_array().unwrap().len(),
        b["groups"].as_array().unwrap().len(),
        "{what}"
    );
    assert!(
        (f(&a["overall"]["oop_equity"]) - f(&b["overall"]["oop_equity"])).abs() < 1e-3,
        "{what}"
    );
}

#[test]
fn a_shared_report_gives_the_cpus_and_the_gpus_figures() {
    if !gpu() {
        return;
    }
    let of = |device: &str| report(&args(device, leaves_decisions_free()));
    let (cpu, gpu, both) = (of("cpu"), of("gpu"), of("both"));
    for (r, device) in [(&cpu, "cpu"), (&gpu, "gpu")] {
        for row in rows(r) {
            assert_eq!(
                (
                    &row["device"],
                    &row["villain_model"]["solved_again"]["device"]
                ),
                (&json!(device), &json!(device)),
                "{row}"
            );
            assert_eq!(
                row["villain_model"]["solved_again"]["exact_best_response"],
                false
            );
        }
    }
    let rd = &both["run_device"];
    assert_eq!(
        (&rd["used"], &rd["why"]),
        (&json!("both"), &Value::Null),
        "{rd}"
    );
    assert!(rd.get("gpu_worker_stopped").is_none(), "{rd}");
    assert!(
        f(&rd["memory"]["model_locks_mb"]["gpu"]) >= f(&rd["memory"]["model_locks_mb"]["cpu"])
            && f(&rd["memory"]["model_locks_mb"]["cpu"]) >= 1.0,
        "{rd}"
    );
    // The plan holds the locks beside each worker's tree (the full tree: the CPU's figure less its locks).
    let (trees, locks) = (&rd["memory"], &rd["memory"]["model_locks_mb"]);
    let full = f(&trees["cpu_tree_mb"]) - f(&locks["cpu"]);
    let alone = if theta_study::spots::gpu_copies_in_host_memory() {
        2.0 * full + 320.0
    } else {
        1.5 * full
    };
    let gap = f(&trees["gpu_tree_mb"]) - alone - f(&locks["gpu"]);
    // Native Metal: at least that, and what its kernel really takes where that is more (a small tree).
    let metal = cfg!(all(feature = "gpu", target_os = "macos"));
    assert!(full > 1.0 && gap > -5.0 && (gap < 5.0 || metal && f(&trees["gpu_tree_mb"]) < f(&trees["limit_mb"])), "{rd}");
    // In the order asked for, whichever worker finished first.
    assert_eq!(flops_of(&both), FLOPS);
    let by = &rd["flops_by_device"];
    assert!(
        f(&by["gpu"]) >= 1.0 && f(&by["cpu"]) >= 1.0 && f(&by["cpu"]) + f(&by["gpu"]) == 4.0,
        "{rd}"
    );
    agree(&cpu, &gpu, "cpu / gpu");
    agree(&cpu, &both, "cpu / shared");
    for (c, b) in rows(&cpu).iter().zip(rows(&both)) {
        assert_eq!(
            b["villain_model"]["solved_again"]["device"], b["device"],
            "both solves of a flop on its worker's device"
        );
        if b["device"] == "cpu" {
            assert_eq!(
                figures(c),
                figures(b),
                "the CPU worker's rows are the CPU report's, bit for bit"
            );
        }
    }
}

/// A model that fixes every decision of its player: the flop's own solve is shared, the answer is one walk on the CPU
/// and the row says so.
#[test]
fn a_model_that_fixes_every_decision_is_shared_and_answered_in_one_walk() {
    if !gpu() {
        return;
    }
    let (cpu, both) = (
        report(&small("cpu", fixes_every_decision())),
        report(&small("both", fixes_every_decision())),
    );
    agree(&cpu, &both, "fixed model");
    assert!(
        rows(&both).iter().any(|r| r["device"] == "gpu"),
        "{}",
        both["run_device"]
    );
    for row in rows(&both) {
        let again = &row["villain_model"]["solved_again"];
        assert_eq!(
            (
                &again["device"],
                &again["iterations"],
                &again["exact_best_response"]
            ),
            (&json!("cpu"), &json!(0), &json!(true)),
            "{again}"
        );
        assert!(
            again["note"]
                .as_str()
                .unwrap()
                .contains("fixes every decision"),
            "{again}"
        );
    }
}

/// A partly trusted read is not shared: the CPU worker alone, with the reason.
#[test]
fn a_partly_trusted_model_is_not_shared() {
    if !gpu() {
        return;
    }
    let mut a = small("both", leaves_decisions_free());
    a["villain_model"]["trust"] = json!(0.5);
    a["flops"] = json!([FLOPS[0], FLOPS[1]]);
    let r = report(&a);
    let rd = &r["run_device"];
    assert!(
        rd["why"]
            .as_str()
            .unwrap()
            .starts_with("both refused the villain_model is trusted 50%"),
        "{rd}"
    );
    assert!(rd["workers"].get("gpu").is_none(), "{rd}");
    assert_eq!(rows(&r).len(), 2);
}

/// Some flops refused: IP's AhKh dwarfs the rest of his range, so where it is not on the board an OOP hand that blocks
/// it meets under 0.1 % of the range, which no GPU kernel takes (`tiny_compatible_mass`). The last flop is one of those,
/// so the GPU worker, which takes from the back, meets it first; every row still comes, in order, from the CPU.
#[test]
fn a_flop_the_gpu_refuses_goes_back_to_the_cpu_worker() {
    if !gpu() {
        return;
    }
    let of = |device: &str, flops: Value| {
        let mut a = small(device, leaves_decisions_free());
        a["spot"]["oop_range"] = json!("AhQh,JJ,TT,99,87s");
        a["spot"]["ip_range"] = json!("AhKh,QQ:0.0001,88:0.0001,76s:0.0001");
        a["flops"] = flops;
        report(&a)
    };
    // Alone on the GPU: Kh takes AhKh out of the range, the others leave it in.
    let gpu = of("gpu", json!(["Kh7d2c", "9s8s4d"]));
    assert_eq!(
        rows(&gpu)
            .iter()
            .map(|r| r["device"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["gpu", "cpu"],
        "{}",
        gpu["run_device"]
    );
    let flops = json!(["Kh7d2c", "KhJd4s", "9s8s4d"]);
    let (cpu, both) = (of("cpu", flops.clone()), of("both", flops));
    let rd = &both["run_device"];
    assert_eq!(rd["used"], "both", "{rd}");
    assert!(
        rd["gpu_worker_stopped"]
            .as_str()
            .unwrap_or_default()
            .contains("compatible"),
        "{rd}"
    );
    assert_eq!(
        rd["flops_by_device"],
        json!({"cpu": 3, "gpu": 0, "both": 0})
    );
    assert_eq!(
        rows(&cpu).iter().map(figures).collect::<Vec<_>>(),
        rows(&both).iter().map(figures).collect::<Vec<_>>()
    );
}

/// A flop is solved twice: for itself, then against the model of a player.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Own,
    VsModel,
}

/// The report where the GPU fails once in `stage`, at its first command (or copy back) after that stage's first word of
/// progress. (Not by the number of commands before it: how many a solve has depends on the card's speed.)
fn report_failing_in(stage: Stage, fault: Fault, args: &Value) -> Value {
    let injected = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done = injected.clone();
    // Only a report shared with the CPU says which of the two a flop is on.
    let shared = args["device"] == "both";
    // Progress is reported on the thread that solves, which is where a failure is injected.
    let progress = Arc::new(move |p: &Value| {
        let status = p["status"].as_str().unwrap_or("");
        let now = if status.contains("vs the model") {
            Stage::VsModel
        } else {
            Stage::Own
        };
        let on_gpu = !shared || status.contains("(GPU)");
        if on_gpu && now == stage && !done.swap(true, Ordering::Relaxed) {
            inject(Some((0, fault)));
        }
    });
    let control = Control {
        progress: Some(progress),
        ..Control::default()
    };
    let r = report_under(args, control);
    let reached = injected.load(Ordering::Relaxed) && inject(None).is_none();
    assert!(reached, "{fault:?} in {stage:?} was never reached");
    r
}

/// The GPU fails in the flop's own solve, or in the solve against the model: the flop goes back to the CPU worker, whose
/// rows are the CPU report's bit for bit. (40 iterations checked every 20: each solve has a command after its first check.)
#[test]
fn a_gpu_that_fails_midway_hands_the_flop_back() {
    if !gpu() {
        return;
    }
    let of = |device: &str| {
        let mut a = small(device, leaves_decisions_free());
        (
            a["spot"]["accuracy"],
            a["spot"]["max_iterations"],
            a["spot"]["check_every"],
        ) = (json!(0), json!(40), json!(20));
        a["flops"] = json!(FLOPS[..3]);
        a
    };
    let cpu = report(&of("cpu"));
    for (stage, fault) in [
        (Stage::Own, Fault::Error),
        (Stage::VsModel, Fault::Error),
        (Stage::VsModel, Fault::Silent),
        (Stage::VsModel, Fault::CopyBack),
    ] {
        let what = format!("{fault:?} in {stage:?}");
        let r = report_failing_in(stage, fault, &of("both"));
        let rd = &r["run_device"];
        assert!(
            rd["gpu_worker_stopped"]
                .as_str()
                .unwrap_or_default()
                .contains("the GPU failed during the solve"),
            "{what}: {rd}"
        );
        assert_eq!(
            rd["flops_by_device"],
            json!({"cpu": 3, "gpu": 0, "both": 0}),
            "{what}"
        );
        assert_eq!(
            rows(&cpu).iter().map(figures).collect::<Vec<_>>(),
            rows(&r).iter().map(figures).collect::<Vec<_>>(),
            "{what}"
        );
    }
    // Device gpu has no CPU worker to hand it to: that solve starts again on the CPU and the row says so.
    let r = report_failing_in(Stage::VsModel, Fault::Error, &of("gpu"));
    let row = &rows(&r)[0];
    let again = &row["villain_model"]["solved_again"];
    assert_eq!(
        (&row["device"], &again["device"]),
        (&json!("gpu"), &json!("cpu")),
        "{again}"
    );
    assert!(
        again["note"]
            .as_str()
            .unwrap()
            .contains("the GPU failed during the solve"),
        "{again}"
    );
}

/// A cancel during the GPU worker's solve against the model stops it there: the flop is no row (its answer is half
/// solved), the rows that are there are whole and in order.
#[test]
fn a_cancel_reaches_the_solve_against_the_model_on_the_gpu_worker() {
    if !gpu() {
        return;
    }
    let mut a = small("both", leaves_decisions_free());
    // The CPU worker is still on its first flop when the GPU's second solve starts, or done with it: both are fine.
    a["flops"] = json!(["Kh7d2c", "9s8s4d", "AhJc5d", "QsQd6h"]);
    let control = Control::default();
    let cancel = control.cancel.clone();
    let seen: Arc<std::sync::Mutex<Option<String>>> = Arc::default();
    let at = seen.clone();
    let control = Control {
        progress: Some(Arc::new(move |p: &Value| {
            let s = p["status"].as_str().unwrap_or("");
            if s.contains("vs the model (GPU)") && !cancel.swap(true, Ordering::Relaxed) {
                *at.lock().unwrap() = Some(s.split_whitespace().nth(2).unwrap().to_string());
            }
        })),
        ..control
    };
    let r = report_under(&a, control);
    let stopped = seen
        .lock()
        .unwrap()
        .clone()
        .expect("the GPU worker never reported its solve against the model");
    assert_eq!(r["cancelled"], true);
    assert!(
        !flops_of(&r).contains(&stopped.as_str()),
        "{stopped} was stopped halfway: {:?}",
        flops_of(&r)
    );
    let order: Vec<&str> = FLOPS
        .into_iter()
        .filter(|x| flops_of(&r).contains(x))
        .collect();
    assert_eq!(flops_of(&r), order);
    for row in rows(&r) {
        assert!(
            row["villain_model"]["solved_again"]["device"].is_string(),
            "{row}"
        );
    }
    // A stopped report is not kept: asked again, it is solved in full.
    a["refresh"] = json!(false);
    a["device"] = json!("cpu");
    assert_eq!(rows(&report(&a)).len(), 4);
}

/// `auto` measured the GPU fastest for these flops: the CPU worker of a shared report still solves on the CPU (its cores and
/// memory are planned for that, and the GPU is the other worker's).
#[test]
fn the_cpu_worker_stays_on_the_cpu_where_auto_picks_the_gpu() {
    if !gpu() {
        return;
    }
    let _serial = theta_runtime::tuning::device_test_guard();
    let table = json!({"flop/small/chipev": "gpu", "flop/medium/chipev": "gpu", "flop/large/chipev": "gpu"});
    theta_runtime::tuning::with_override("postflop.device", table, || {
        let r = report(&small("both", leaves_decisions_free()));
        let rd = &r["run_device"];
        assert_eq!(rd["used"], "both", "{rd}");
        assert!(f(&rd["flops_by_device"]["cpu"]) >= 1.0, "{rd}");
    });
}

/// Either player as the model, chip EV, rake and ICM, a model that leaves decisions free and one that fixes them all (the
/// cases the tests above leave out, not every combination): the CPU, the GPU and both give the same EVs within the accuracy they stopped at (ICM: after as many iterations), and the model's player bets as
/// often as the model says in the solve against him, on the GPU too.
#[test]
fn every_seat_and_payoff_agrees_on_every_device() {
    if !gpu() {
        return;
    }
    // (Prizes: a number of iterations, as no accuracy bounds the EVs there: `ev_bound`. 120 of them: early on the rounding of f32 still sends the devices
    // different ways, and they meet. Metal against the CPU, IP's EV: 0.297 % of the pot apart after 60, 0.021 % after 120, 0.011 % after 480.)
    let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [150, 220], "other_stacks": [90, 300]}, "accuracy": 0, "max_iterations": 120});
    let rake = json!({"rake": {"fraction": 0.05, "cap": 8}});
    let (free, fixed) = (leaves_decisions_free(), fixes_every_decision());
    for (what, extra, player, model) in [
        ("chip EV", json!({}), "oop", &free),
        ("rake", rake.clone(), "oop", &free),
        ("rake", rake, "ip", &fixed),
        ("ICM", icm.clone(), "ip", &free),
        ("ICM", icm, "oop", &fixed),
    ] {
        let of = |device: &str| {
            let mut a = small(device, model.clone());
            a["villain_model"]["player"] = json!(player);
            // Three: of two, the CPU worker may take the second before the GPU worker starts.
            a["flops"] = json!(["Kh7d2c", "QsQd6h", "9s8s4d"]);
            for (k, v) in extra.as_object().unwrap() {
                a["spot"][k] = v.clone();
            }
            report(&a)
        };
        let what = format!("{what}, {} as {player}", model["name"]);
        if what.starts_with("ICM") {
            // Its stop by the accuracy, which the comparison leaves out.
            for device in ["gpu", "both"] {
                let mut a = small(device, model.clone());
                (a["villain_model"]["player"], a["flops"]) = (json!(player), json!(["Kh7d2c", "QsQd6h", "9s8s4d"]));
                (a["spot"]["equity"], a["spot"]["table"]) = (extra["equity"].clone(), extra["table"].clone());
                ev_bound::arrived(&report(&a), f(&a["spot"]["accuracy"]), &format!("{what}, {device}"));
            }
        }
        let (cpu, gpu, both) = (of("cpu"), of("gpu"), of("both"));
        assert!(
            f(&both["run_device"]["flops_by_device"]["gpu"]) >= 1.0,
            "{what}: {}",
            both["run_device"]
        );
        // Values in the payoff's units: the pot's worth is what the players' EVs share.
        let mut one = small("cpu", model.clone())["spot"].clone();
        for (k, v) in extra.as_object().unwrap() {
            one[k] = v.clone();
        }
        (one["board"], one["max_iterations"]) = (json!("Kh7d2c"), json!(0));
        let worth = f(&theta_api::call("postflop_solve", &one).unwrap().json["pot_value"]) / 100.0;
        for r in [&gpu, &both] {
            assert_eq!(flops_of(&cpu), flops_of(r), "{what}");
            for (x, y) in rows(&cpu).iter().zip(rows(r)) {
                let bound = 0.2 + if what.starts_with("ICM") { 0.0 } else { ev_bound::of_a_row(x) + ev_bound::of_a_row(y) };
                for p in ["oop", "ip"] {
                    let gap = (f(&x[p]["ev"]) - f(&y[p]["ev"])).abs() / worth;
                    println!(
                        "{what} {} {p} {}: gap {gap:.4} bound {bound:.3}",
                        x["flop"], y["device"]
                    );
                    assert!(gap <= bound, "{what} {} {p}: {x} and {y}", x["flop"]);
                }
                // The model's own first decision: OOP's at the root, IP's after a check.
                let bets: f64 = if player == "ip" {
                    bet_after_check(y)
                } else {
                    y["oop"]["actions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|a| a["key"] != "check")
                        .map(|a| f(&a["frequency"]))
                        .sum()
                };
                assert!(
                    (bets - BETS).abs() < 2e-3,
                    "{what} {}: the model bets {bets}",
                    y["flop"]
                );
            }
        }
    }
}

/// A cancel at every stage (either worker's own solve, its solve against the model, just as a solve reaches its
/// accuracy, as a row is finished), on every device: each row that comes back is the finished report's, to the bit.
#[test]
fn a_cancel_at_any_stage_leaves_only_whole_rows() {
    if !gpu() {
        return;
    }
    let of = |device: &str| small(device, leaves_decisions_free());
    let whole: Vec<Value> = ["cpu", "gpu"]
        .iter()
        .flat_map(|d| {
            rows(&report(&of(d)))
                .iter()
                .map(figures)
                .collect::<Vec<_>>()
        })
        .collect();
    for (device, stages) in [
        ("cpu", &["own (CPU)", "model (CPU)", "accuracy", "row"][..]),
        ("gpu", &["own (CPU)", "accuracy", "row"][..]),
        (
            "both",
            &[
                "own (CPU)",
                "own (GPU)",
                "model (CPU)",
                "model (GPU)",
                "accuracy",
                "row",
            ][..],
        ),
    ] {
        for &stage in stages {
            let control = Control::default();
            let cancel = control.cancel.clone();
            let progress = Arc::new(move |p: &Value| {
                let s = p["status"].as_str().unwrap_or("");
                let own = !s.contains("vs the model");
                let hit = match stage {
                    "row" => s.ends_with("flops"),
                    _ if s.ends_with("flops") => false,
                    "accuracy" => {
                        own && p["exploitability_pct"]
                            .as_f64()
                            .is_some_and(|x| x > 0.0 && x <= 0.3)
                    }
                    _ => {
                        own == stage.starts_with("own")
                            && s.contains("(GPU)") == stage.contains("(GPU)")
                    }
                };
                if hit {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
            let control = Control {
                progress: Some(progress),
                ..control
            };
            let r = report_under(&of(device), control);
            assert_eq!(r["cancelled"], true, "{device}, {stage}");
            assert!(
                rows(&r).len() < FLOPS.len(),
                "{device}, {stage}: {:?}",
                flops_of(&r)
            );
            for row in rows(&r) {
                assert!(whole.contains(&figures(row)), "{device}, {stage}: {row}");
            }
        }
    }
}
