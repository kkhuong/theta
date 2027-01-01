//! Where the app's solves stop and what they say of it, at the edges: a target met exactly, every word of `stopped_by`, a solve that has arrived already.

use super::super::*;
use std::sync::atomic::AtomicBool;
use theta_runtime::control::{under, Control};

fn river() -> Value {
    json!({"board": "Ks7s2c4c9h", "pot": 100, "stack": 250, "oop_range": "TT+,AQs+,AQo+,KQs,A5s,87s", "ip_range": "99+,AJs+,KQs,AKo,87s,QJs",
        "bets": {"river": {"bet": "50,100", "raise": "60,a"}}, "device": "cpu", "threads": 1, "ante": 0, "check_every": 10})
}

fn with(more: Value) -> Value {
    let mut a = river();
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

/// The answer to `args`; `at`: told of every word of progress, it can cancel or let time pass.
fn answer(args: &Value, at: impl Fn(&Value, &AtomicBool) + Send + Sync + 'static) -> Value {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let out = under(Control { cancel, progress: Some(Arc::new(move |m: &Value| at(m, &c))) }, || solve(args)).unwrap().json;
    close(&json!({"handle": out["handle"]})).unwrap();
    out
}

fn quiet(_: &Value, _: &AtomicBool) {}

/// A target is held against the gain in the pot's own unit, by either rule. As % of the pot the same two numbers can round to the other side of it.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_target_met_exactly_stops_the_solve() {
    let (mut met, mut missed) = (0, 0);
    for i in 0..60 {
        let rule = [Rule::Average, Rule::Worst][i % 2];
        let args = |accuracy: f64, max: u64| with(json!({"pot": 90.0 + 1.37 * i as f64, "accuracy": accuracy, "max_iterations": max, "accuracy_of": rule}));
        let at20 = answer(&args(0.0, 20), quiet);
        let gain = if rule == Rule::Average { &at20["exploitability"] } else { &at20["worst_gain"]["gain"] }.as_f64().unwrap();
        let worth = at20["pot_value"].as_f64().unwrap();
        let pct = gain / worth * 100.0;
        for accuracy in [pct.next_down(), pct, pct.next_up()] {
            let arrived = gain <= accuracy / 100.0 * worth;
            if arrived == (pct <= accuracy) {
                continue;
            }
            let run = &answer(&args(accuracy, 30), quiet)["run"];
            assert_eq!(run["iterations"], if arrived { 20 } else { 30 }, "{gain} of {worth}, to {accuracy} %");
            *if arrived { &mut met } else { &mut missed } += 1;
        }
    }
    assert!(met > 0 && missed > 0, "both sides of the bound: {met}, {missed}");
}

/// Every way a solve ends, by the word its answer has for it (said where a call has a clock or the early stop).
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn an_answer_says_why_its_solve_stopped() {
    let says = |more: Value, at: fn(&Value, &AtomicBool)| {
        let out = answer(&with(more), at);
        let run = &out["run"];
        (run["stopped_by"].as_str().map(String::from), run["iterations"].as_u64().unwrap(), run["converged"] == true, run["cancelled"] == true)
    };
    let some = |s: &str| Some(s.to_string());
    let hour = 3600.0;
    assert_eq!(says(json!({"accuracy": 1e9}), quiet), (None, 10, true, false), "a plain call says nothing");
    assert_eq!(says(json!({"accuracy": 1e9, "time_limit": hour}), quiet), (some("target"), 10, true, false));
    assert_eq!(says(json!({"accuracy": 0, "max_iterations": 25, "time_limit": hour}), quiet), (some("iterations"), 25, false, false));
    assert_eq!(says(json!({"accuracy": 0, "max_iterations": 0, "time_limit": hour}), quiet), (some("iterations"), 0, false, false));
    assert_eq!(says(json!({"accuracy": 0, "time_limit": 1e-6}), quiet), (some("time"), 10, false, false), "one stretch is always done");
    // Both at once: the check the clock forces meets the target.
    assert_eq!(says(json!({"accuracy": 1e9, "time_limit": 1e-6}), quiet), (some("target"), 10, true, false));
    let cancel_at_20: fn(&Value, &AtomicBool) = |m, c| if m["iterations"].as_u64() == Some(20) { c.store(true, Ordering::Relaxed) };
    assert_eq!(says(json!({"accuracy": 0, "time_limit": hour}), cancel_at_20), (some("cancelled"), 20, false, true));
    // Settled: early, under its floor; and not yet, with the target met at every check: the limit stops it.
    let early = says(json!({"accuracy": 0, "settle": {"early": true, "floor_pct": 50, "band_pp": 50, "min_iterations": 0}, "max_iterations": 500}), quiet);
    assert!(early.0 == some("settled") && early.1 < 500 && !early.2, "{early:?}");
    let unsettled = json!({"accuracy": 1e9, "settle": {"min_iterations": 1000}, "max_iterations": 40, "time_limit": hour});
    assert_eq!(says(unsettled, quiet), (some("iterations"), 40, true, false), "the target is met, and it does not stop there");
    // A last iterate at a limit in a spike: over in time, not over, cancelled meanwhile. (Which limits meet one: the first that do.)
    // The turn of theta-postflop's tests/spike_guard.rs, whose last iterate spikes.
    let (range, bets) = ("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s", json!({"bet": "75,a", "raise": "75,a"}));
    let spiky = |max: u64, grace: f64| json!({"board": "Kh7h2h5d", "stack": 150, "oop_range": range, "ip_range": range, "bets": {"turn": bets, "river": bets}, "cap": 2,
        "low_memory": true, "accuracy": 0, "max_iterations": max, "spike_grace": grace, "time_limit": hour});
    let mut seen = std::collections::BTreeSet::new();
    for max in (60..=300).step_by(10) {
        if seen.len() == 3 {
            break;
        }
        for grace in [0.0, 1.0] {
            let out = answer(&with(spiky(max, grace)), quiet);
            let (run, ending) = (&out["run"], out["run"]["spike_guard"]["ending"].as_str().unwrap_or("none"));
            let word = match ending {
                "recovered" => "recovered",
                _ => "iterations",
            };
            assert_eq!(run["stopped_by"], word, "limit {max}, grace {grace}: {ending}");
            if seen.insert(ending.to_string()) && ending == "recovered" {
                let out = answer(&with(spiky(max, grace)), move |m, c| if m["iterations"].as_u64() == Some(max) { c.store(true, Ordering::Relaxed) });
                let r = &out["run"];
                assert_eq!((r["stopped_by"].as_str(), r["spike_guard"]["ending"].as_str()), (Some("cancelled"), Some("cancelled")), "{r}");
                assert_eq!(r["iterations"], max, "{r}");
            }
        }
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), ["grace_exhausted", "none", "recovered"]);
}

/// A solve that has arrived: one that goes on where it stopped does nothing, one from a file (a count of its own) is looked at after a first stretch.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_solve_that_has_arrived_goes_no_further_than_its_first_look() {
    let dir = theta_runtime::tempdir::TempDir::new("arrived");
    let path = dir.path().join("a.theta").display().to_string();
    let first = solve(&with(json!({"mode": "fast", "handle": "arrived", "accuracy": 0.5, "time_limit": 3600}))).unwrap().json;
    let done = first["run"]["iterations"].as_u64().unwrap();
    save(&json!({"handle": "arrived", "save": path})).unwrap();
    let on = solve(&with(json!({"handle": "arrived", "mode": "default", "accuracy": 0.5}))).unwrap().json;
    assert_eq!((on["run"]["continued_from"].as_u64(), on["run"]["iterations"].as_u64(), on["run"]["checks"].as_array().unwrap().len()), (Some(done), Some(done), 0), "{}", on["run"]);
    for k in ["exploitability", "game_value", "gain"] {
        assert_eq!(on[k], first[k]);
    }
    let h = load(&json!({"file": path, "handle": "arrived-file"})).unwrap().json["handle"].as_str().unwrap().to_string();
    let run = run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.5, 100, None, None).unwrap();
    let run = json!(run);
    assert_eq!((run["iterations"].as_u64(), run["total_iterations"].as_u64(), run["converged"].as_bool()), (Some(10), Some(done + 10), Some(true)), "{run}");
    for h in ["arrived", &h] {
        close(&json!({"handle": h})).unwrap();
    }
}

/// A GPU that fails at the start, midway, at the last iteration or when its rows come back for a check: nothing of its rows is in the answer, which is the CPU's
/// to the bit and says so; where the GPU was required it is an error. (`theta-api/tests/gpu.rs` has the same for Metal, whole calls.)
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
#[test]
fn a_gpu_that_fails_leaves_nothing_in_the_answer() {
    use theta_postflop::gpu_fault::{inject, inject_when, Fault::*, When, When::*};
    if !gpu_ready() {
        eprintln!("no GPU: skipped");
        return;
    }
    for more in [json!({}), json!({"low_memory": true})] {
        let args = |device: &str| {
            let mut a = with(json!({"accuracy": 0, "max_iterations": 40, "device": device}));
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            a
        };
        let failing = |when: When, fault, device: &str| {
            inject_when(Some((when, fault)));
            let r = with_device_warnings(|| solve(&args(device)));
            assert_eq!(inject(None), None, "never reached: {fault:?} {when:?}");
            r.map(|o| o.json)
        };
        let cpu = answer(&args("cpu"), quiet);
        assert_eq!(answer(&args("gpu"), quiet)["run"]["device"], "gpu");
        let (start, midway, last) = (AfterSteps(0), InIteration(20), InIteration(40));
        for (when, fault) in [(start, Error), (start, Silent), (midway, LateError), (midway, Silent), (last, Error), (AfterSteps(1), CopyBack)] {
            let r = failing(when, fault, "gpu").unwrap_or_else(|e| panic!("{fault:?} {when:?}: {e}"));
            let run = &r["run"];
            assert_eq!((&run["device"], run["iterations"].as_u64(), &run["gpu_failure"]["device"]), (&json!("cpu"), Some(40), &json!("gpu")), "{fault:?} {when:?}: {run}");
            for k in ["game_value", "exploitability", "best_response", "gain", "iterations"] {
                assert_eq!(r[k], cpu[k], "{fault:?} {when:?}: {k}");
            }
            assert_eq!(run["checks"], cpu["run"]["checks"]);
            assert!(r["warnings"].to_string().contains("the GPU failed during the solve"), "{fault:?} {when:?}: the user is not warned: {run}");
            close(&json!({"handle": r["handle"]})).unwrap();
        }
        assert!(failing(AfterSteps(1), Silent, "gpu_only").unwrap_err().contains("the GPU failed during the solve"));
    }
}

/// A spot that is solved on after its game or its method changed: the averages start again, the engine's count goes back, and the run counts its own. Its answer
/// is that of the same iterations by hand, whatever the change; a run without an iteration leaves everything as it is.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_solve_goes_on_after_every_change_as_the_same_iterations_do() {
    use theta_postflop::kernel::{CfrVariant, KernelOptions};
    type Change = Box<dyn Fn(&str, &Arc<Mutex<Spot>>)>;
    for low_memory in [false, true] {
        let open = |h: &str| {
            let a = with(json!({"handle": h, "accuracy": 0, "max_iterations": 25, "low_memory": low_memory, "spike_guard": false}));
            solve(&a).unwrap();
            get(h).unwrap()
        };
        let (a, b) = (open("goes-on-a"), open("goes-on-b"));
        let weight = |v| KernelOptions { variant: v, prune: None, last_iterate: false };
        let nodelock = |more: Value| -> Change {
            Box::new(move |h, _| {
                let mut args = json!({"handle": h, "line": "", "max_iterations": 0});
                args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                lock(&args).unwrap();
            })
        };
        let mut changes: Vec<(&str, Change)> = vec![
            ("nodelock", nodelock(json!({"strategy": {"AA": [0.6, 0.2, 0.1, 0.1]}}))),
            ("unlock", nodelock(json!({"unlock": true}))),
        ];
        if !low_memory {
            changes.extend([
                ("nodelock again", nodelock(json!({"strategy": {"KK": [0.3, 0.3, 0.3, 0.1]}}))),
                ("trust", Box::new(|_: &str, s: &Arc<Mutex<Spot>>| s.lock().unwrap().engine.set_trust(Some((1, 0.6))).unwrap()) as _),
                ("no trust", Box::new(|_: &str, s: &Arc<Mutex<Spot>>| s.lock().unwrap().engine.set_trust(None).unwrap()) as _),
                ("weight t^3", Box::new(move |_: &str, s: &Arc<Mutex<Spot>>| s.lock().unwrap().engine.set_kernel_options(weight(CfrVariant::DcfrG3)).unwrap()) as _),
                ("weight t^4", Box::new(move |_: &str, s: &Arc<Mutex<Spot>>| s.lock().unwrap().engine.set_kernel_options(weight(CfrVariant::DcfrG4)).unwrap()) as _),
            ]);
        }
        for (what, change) in changes {
            change("goes-on-a", &a);
            change("goes-on-b", &b);
            let (mut a, mut b) = (a.lock().unwrap(), b.lock().unwrap());
            for n in [0u64, 35, 5] {
                let what = format!("low_memory {low_memory}, {what}, {n} more");
                let run = run_solver(&mut a, 0.0, n, Some(10), None).unwrap();
                let run = json!(run);
                let (mut left, threads) = (n, b.threads);
                while left > 0 {
                    b.engine.fast_iterate(left.min(10), threads).unwrap();
                    left -= left.min(10);
                }
                assert_eq!((run["iterations"].as_u64(), run["total_iterations"].as_u64()), (Some(n), b.engine.iteration().ok()), "{what}");
                assert_eq!(a.engine.state(), b.engine.state(), "{what}: the rows");
                assert!(n != 35 || run["total_iterations"] == 45, "{what}: the count went back to 10: {}", run["total_iterations"]);
                let (x, y) = (&a.results, &spot_results(&mut b).unwrap());
                assert_eq!((x.ev, x.mes, x.gain, x.exploitability), (y.ev, y.mes, y.gain, y.exploitability), "{what}");
            }
        }
        for h in ["goes-on-a", "goes-on-b"] {
            close(&json!({"handle": h})).unwrap();
        }
    }
}

/// Fast cancelled under its target but unsettled: with the settled root required, Default goes on from there although the target is met, and stops
/// once it has settled.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_solve_that_goes_on_waits_for_the_settled_root() {
    let args = |more: Value| {
        let mut a = with(json!({"handle": "waits", "accuracy": 1e9, "settle": {"min_iterations": 50, "band_pp": 100}}));
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let (c, progress) = (cancel.clone(), move |m: &Value| if m["iterations"].as_u64() == Some(10) { cancel.store(true, Ordering::Relaxed) });
    let fast = under(Control { cancel: c, progress: Some(Arc::new(progress)) }, || solve(&args(json!({"mode": "fast", "time_limit": 3600})))).unwrap().json;
    let run = &fast["run"];
    assert_eq!((run["iterations"].as_u64(), run["converged"].as_bool(), run["settle"]["settled"].as_bool()), (Some(10), Some(true), Some(false)), "{run}");
    let on = solve(&args(json!({"mode": "default"}))).unwrap().json;
    let run = &on["run"];
    assert_eq!((run["continued_from"].as_u64(), run["iterations"].as_u64(), run["settle"]["settled"].as_bool()), (Some(10), Some(50), Some(true)), "{run}");
    close(&json!({"handle": "waits"})).unwrap();
}

/// Who cancels knows that the solve is not done: no word that it has not settled. One that ran into its limit says it.
#[test]
#[cfg_attr(miri, ignore = "solves rivers: too slow under Miri")]
fn a_cancelled_solve_has_no_settle_warning() {
    let args = with(json!({"accuracy": 0, "max_iterations": 40, "settle": {"min_iterations": 1000}}));
    let limit = answer(&args, quiet)["run"].clone();
    assert_eq!((limit["cancelled"].as_bool(), limit["settle_warning"]["limit"].as_str()), (Some(false), Some("iterations")), "{limit}");
    let run = answer(&args, |m, c| if m["iterations"].as_u64() == Some(20) { c.store(true, Ordering::Relaxed) })["run"].clone();
    assert_eq!((run["cancelled"].as_bool(), run["iterations"].as_u64(), run["settle"]["settled"].as_bool()), (Some(true), Some(20), Some(false)), "{run}");
    assert!(run.get("settle_warning").is_none(), "{run}");
}
