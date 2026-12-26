//! `nash` and `load` with the Monte Carlo engine's GPU path (class `preflop.mc`, theta-preflop `mc_gpu`) on any machine: the
//! safe twin of the kernel stands in for the device (`mc_gpu::inject_backend`), counted, so the tests see which deals went
//! there. What a call says of its device must be what ran them, whatever the call does besides (nodelocks, branches,
//! steps, a target CI, somebody watching). Antes: a BB ante of 1 bb posted first, from the stacks.

use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;
use theta_api::control::{call_with, Control};
use theta_preflop::mc_gpu::{inject_backend, reference::Reference, Backend, BatchOut, Launch, Plan, Snapshot};
use theta_runtime::device::DEVICE_REFUSED;

/// The twin, counting the deals it ran; it fails from deal `fail_at` on.
struct Counted {
    deals: Rc<Cell<u64>>,
    fail_at: u64,
}

impl Backend for Counted {
    fn name(&self) -> String {
        "the twin in a test".into()
    }

    fn prepare(&mut self, plan: &Plan) -> Result<(), String> {
        plan.check()
    }

    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, String> {
        if self.deals.get() >= self.fail_at {
            return Err("the device was lost (a test)".into());
        }
        self.deals.set(self.deals.get() + u64::from(launch.deals));
        Reference.run(plan, snap, launch)
    }
}

/// One at a time in the process: a device table of one test ([`tuning::with_override`](theta_runtime::tuning::with_override)) holds
/// for `auto` in every other.
struct Device(Rc<Cell<u64>>, #[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Device {
    fn new() -> Device {
        Device::failing(u64::MAX)
    }

    fn failing(fail_at: u64) -> Device {
        let alone = theta_runtime::tuning::device_test_guard();
        // theta's own mode, as users get it (`cargo test` sets HRC's, which stays on the CPU); read after this.
        std::env::remove_var("THETA_COMPAT");
        std::env::set_var("THETA_TUNE", "off");
        std::env::set_var("THETA_DEVICE_WARNINGS", "off");
        let deals = Rc::new(Cell::new(0));
        let own = deals.clone();
        inject_backend(Some(Rc::new(move || Ok(Box::new(Counted { deals: own.clone(), fail_at }) as _))));
        Device(deals, alone)
    }

    /// Deals the device ran since the last look.
    fn deals(&self) -> u64 {
        self.0.replace(0)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        inject_backend(None);
    }
}

fn hand(extra: Value) -> Value {
    let mut a = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 100,
        "ante_type": "bb_ante_first", "engine": "monte_carlo", "iterations": 3000, "threads": 1});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    a
}

fn nash(extra: Value) -> Result<Value, String> {
    theta_api::call("nash", &hand(extra)).map(|o| o.json)
}

/// The first decision jams these hands and nothing else.
fn nodelock() -> Value {
    json!([{"node": "", "action": "R1000", "range": "AA"}])
}

fn note(out: &Value) -> &str {
    out["run"]["device_note"].as_str().unwrap_or_default()
}

/// The device ran the deals and the answer says so; `cpu` leaves it alone.
#[test]
fn gpu_and_gpu_only_deal_on_the_device() {
    let device = Device::new();
    for asked in ["gpu", "gpu_only"] {
        let out = nash(json!({"device": asked})).unwrap();
        assert_eq!((device.deals(), &out["run"]["device"]), (3000, &json!("gpu")), "{}", out["run"]);
        assert!(out["run"]["gpu_kernel"].is_string(), "{}", out["run"]);
    }
    let out = nash(json!({"device": "cpu"})).unwrap();
    assert_eq!((device.deals(), &out["run"]["device"]), (0, &json!("cpu")));
    let out = nash(json!({})).unwrap();
    assert_eq!(device.deals(), 0, "auto without a measurement is the CPU");
    assert!(out.get("run").is_none_or(|r| r["device"] == "cpu"), "{}", out["run"]);
}

/// How often the first decision jams: AA, and the whole range.
fn jams(out: &Value) -> [f64; 2] {
    let jam = &out["nodes"][0]["actions"][1];
    let aa = (0..theta_preflop::hands::NUM_CLASSES).find(|&c| theta_preflop::hands::class_name(c) == "AA").unwrap();
    [jam["strategy"][aa].as_f64().unwrap(), jam["frequency"].as_f64().unwrap()]
}

/// The nodelocks of a call: every deal on the device, before and after them, and they hold in the answer.
#[test]
fn nodelocks_of_a_call_are_held_on_the_device() {
    let device = Device::new();
    for asked in ["gpu", "gpu_only"] {
        let with = |mut e: Value| {
            e["device"] = json!(asked);
            e["full"] = json!(true);
            nash(e).unwrap()
        };
        let out = with(json!({"locks": nodelock(), "lock_after": 1000}));
        assert_eq!((device.deals(), &out["run"]["device"]), (4000, &json!("gpu")), "{}", out["run"]);
        let [aa, all] = jams(&out);
        assert!(aa == 1.0 && (all - 6.0 / 1326.0).abs() < 1e-9, "AA and nothing else: {aa} {all}");
        let out = with(json!({"frequency_locks": [{"node": "", "targets": [-1.0, 0.3]}], "iterations": 100_000}));
        assert_eq!((device.deals(), &out["run"]["device"]), (100_000, &json!("gpu")), "{}", out["run"]);
        let [_, all] = jams(&out);
        assert!((all - 0.3).abs() < 0.03, "{all}");
    }
}

/// Chunks (a call somebody watches) and every step that locks: the deals after it go on on the device.
#[test]
fn a_step_that_locks_goes_on_on_the_device() {
    let device = Device::new();
    let iterate = json!({"iterate": {"iterations": 2000}});
    for step in [
        json!({"lock": {"node": "", "action": "R1000", "range": "AA"}}),
        json!({"set_strategy": {"node": "", "ranges": [Value::Null, "AA"], "lock": true}}),
        json!({"frequency_lock": {"node": "", "targets": [-1.0, 0.3]}}),
        json!({"best_response": {"node": "", "action": "R1000"}}),
    ] {
        for asked in ["gpu", "gpu_only"] {
            let args = hand(json!({"device": asked, "steps": [step.clone(), iterate.clone()]}));
            for watched in [false, true] {
                let out = if watched { call_with("nash", &args, Control::default()) } else { theta_api::call("nash", &args) };
                let out = out.unwrap_or_else(|e| panic!("{step}: {e}")).json;
                assert_eq!((device.deals(), &out["run"]["device"]), (5000, &json!("gpu")), "{step}: {}", out["run"]);
            }
        }
    }
}

/// `auto` takes a nodelocked call where its own race says; without one, where the hand without nodelocks was faster, and says so.
#[test]
fn auto_takes_nodelocks_where_they_were_measured() {
    let device = Device::new();
    let free = "preflop.mc/3/preflop/small/chipev/none/f32+tree=pushfold";
    let locked = "preflop.mc/3/preflop/small/chipev/none/f32+locked+tree=pushfold";
    let tuned = |table: Value, extra: Value| theta_runtime::tuning::with_override("device", table, || nash(extra).unwrap());
    let by_the_free_hand = tuned(json!({ free: "gpu" }), json!({"locks": nodelock(), "lock_after": 1000}));
    assert_eq!((device.deals(), &by_the_free_hand["run"]["device"]), (4000, &json!("gpu")), "{}", by_the_free_hand["run"]);
    let n = note(&by_the_free_hand);
    assert!(n.contains("without nodelocks") && n.contains(&format!("{locked} is not measured on this machine")), "{n}");
    let call = |extra: Value| tuned(json!({ free: "gpu", locked: "cpu" }), extra);
    let out = call(json!({}));
    assert_eq!((device.deals(), &out["run"]["device"]), (3000, &json!("gpu")), "{}", out["run"]);
    let out = call(json!({"locks": nodelock(), "lock_after": 1000}));
    assert_eq!(device.deals(), 0);
    assert_eq!(jams_cpu(), first(&out), "the CPU's answer");
    let steps = json!([{"lock": {"node": "", "action": "R1000", "range": "AA"}}, {"iterate": {"iterations": 2000}}]);
    let out = call(json!({"steps": steps}));
    assert_eq!((device.deals(), &out["run"]["device"]), (3000, &json!("cpu")), "{}", out["run"]);
    assert!(note(&out).contains("nodelocks came in") && note(&out).contains("+locked"), "{}", out["run"]);
}

fn first(out: &Value) -> Value {
    out["nodes"][0]["actions"].clone()
}

fn jams_cpu() -> Value {
    first(&nash(json!({"device": "cpu", "locks": nodelock(), "lock_after": 1000})).unwrap())
}

/// Finding 2: an added branch with its own deals, a pruned action before more deals: no panic, all of it on the device.
#[test]
fn a_changed_tree_stays_on_the_device() {
    let device = Device::new();
    let raise = json!({"type": "general"});
    let out = nash(json!({"device": "gpu_only", "tree": raise, "add_branch": {"node": "", "action": "R450", "iterations": 2000}})).unwrap();
    assert_eq!((device.deals(), &out["run"]["device"]), (5000, &json!("gpu")), "{}", out["run"]);
    let steps = json!([{"prune": {"node": "", "action": 1}}, {"iterate": {"iterations": 2000}}]);
    let out = nash(json!({"device": "gpu_only", "tree": raise, "steps": steps})).unwrap();
    assert_eq!((device.deals(), &out["run"]["device"]), (5000, &json!("gpu")), "{}", out["run"]);
}

/// Finding 4: a target CI and a watched call deal in chunks, on the device the answer names.
#[test]
fn chunks_go_to_the_device_too() {
    let device = Device::new();
    let watched = |extra: Value| call_with("nash", &hand(extra), Control::default()).map(|o| o.json);
    for asked in ["gpu", "gpu_only"] {
        let ci = json!({"device": asked, "iterations": 6000, "target_ci": 0.0001, "ci_interval": 2000});
        for (watch, args) in [(false, ci.clone()), (true, ci), (true, json!({"device": asked, "iterations": 6000}))] {
            let out = if watch { watched(args) } else { nash(args) }.unwrap();
            assert_eq!((device.deals(), &out["run"]["device"]), (6000, &json!("gpu")), "{}", out["run"]);
        }
    }
    // The CPU's chunks are what they were: one thread deals the same hands in one piece or in chunks (on one board each;
    // the extra boards' generator starts from each piece's first state).
    let cpu = json!({"device": "cpu", "iterations": 60_000, "runouts": 1});
    let (whole, chunks) = (nash(cpu.clone()), watched(cpu));
    let (whole, chunks) = (whole.unwrap(), chunks.unwrap());
    for (w, c) in whole["ev"].as_array().unwrap().iter().zip(chunks["ev"].as_array().unwrap()) {
        // The average is summed per piece: the last digits may differ, the hands may not.
        let (w, c) = (w.as_f64().unwrap(), c.as_f64().unwrap());
        assert!((w - c).abs() <= 1e-9 * w.abs(), "{w} vs {c}");
    }
}

/// Finding 4: a branch solve deals on the CPU: said under `gpu`, refused under `gpu_only` before anything is dealt.
#[test]
fn a_branch_solve_is_the_cpus_and_says_so() {
    let device = Device::new();
    let call = |asked: &str| nash(json!({"device": asked, "solve_branch": {"node": "[F]", "iterations": 1000}}));
    let out = call("gpu").unwrap();
    assert_eq!((device.deals(), &out["run"]["device"]), (3000, &json!("cpu")), "{}", out["run"]);
    assert!(note(&out).contains("solve_branch") && note(&out).contains("3000"), "{}", out["run"]);
    let e = call("gpu_only").unwrap_err();
    assert!(e.starts_with(DEVICE_REFUSED) && e.contains("solve_branch"), "{e}");
    assert_eq!(device.deals(), 0);
}

/// Finding 11: `rng_state` repeats a run of the CPU, so the call stays there.
#[test]
fn rng_state_is_the_cpus() {
    let device = Device::new();
    let call = |asked: &str| nash(json!({"device": asked, "rng_state": [1, 2, 3, 4]}));
    let (cpu, gpu) = (call("cpu").unwrap(), call("gpu").unwrap());
    assert_eq!((device.deals(), &gpu["ev"], &gpu["run"]["device"]), (0, &cpu["ev"], &json!("cpu")));
    assert!(note(&gpu).contains("rng_state"), "{}", gpu["run"]);
    let e = call("gpu_only").unwrap_err();
    assert!(e.starts_with(DEVICE_REFUSED) && e.contains("rng_state"), "{e}");
}

/// A calculation after the flop is never the kernel's, whatever the device: the CPU with the reason, or refused.
#[test]
fn a_river_hand_is_the_cpus() {
    let device = Device::new();
    let call = |asked: &str| {
        nash(json!({"device": asked, "stacks": [1500, 1000], "iterations": 2000, "postflop": {"type": "basic"}, "abstraction": "perfect",
            "subtree": {"board": "As9c7h4d2s", "start": "R250, C, X, X, X, X", "ranges": ["KsAh, QQ, 8s7s:0.5, 65s", "AdQd, 99, 77, Ts8s"]}}))
    };
    let cpu = call("cpu").unwrap();
    for asked in ["gpu", "both"] {
        let out = call(asked).unwrap();
        assert_eq!((&out["ev"], &out["run"]["device"]), (&cpu["ev"], &json!("cpu")), "{}", out["run"]);
    }
    assert!(note(&call("gpu").unwrap()).contains("after the flop"));
    let e = call("gpu_only").unwrap_err();
    assert!(e.starts_with(DEVICE_REFUSED) && e.contains("after the flop"), "{e}");
    assert_eq!(device.deals(), 0);
}

/// Realization at the flop samples its rounds on the CPU: refused under `gpu_only` before the first round.
#[test]
fn realization_rounds_are_never_silent_under_gpu_only() {
    let device = Device::new();
    let e = nash(json!({"device": "gpu_only", "tree": {"type": "general"}, "postflop": {"type": "leafnet"}})).unwrap_err();
    assert!(e.starts_with(DEVICE_REFUSED) && e.contains("realization"), "{e}");
    assert_eq!(device.deals(), 0);
}

/// Finding 5: the device fails in the middle of a call: the CPU deals the rest and the answer has both, `gpu_only` is an
/// error, in one piece and in chunks.
#[test]
fn a_failure_mid_run_is_said_or_an_error() {
    for watched in [false, true] {
        let call = |asked: &str| {
            let a = hand(json!({"device": asked, "iterations": 60_000}));
            if watched { call_with("nash", &a, Control::default()) } else { theta_api::call("nash", &a) }.map(|o| o.json)
        };
        let device = Device::failing(3000);
        let out = call("gpu").unwrap();
        assert!((3000..60_000).contains(&device.deals()));
        assert_eq!((&out["run"]["device"], &out["run"]["gpu_failure"]["device"]), (&json!("cpu"), &json!("gpu")), "{}", out["run"]);
        assert!(out["run"]["gpu_failure"]["error"].as_str().unwrap().contains("lost"), "{}", out["run"]);
        drop(device);
        let _device = Device::failing(3000);
        assert!(call("gpu_only").unwrap_err().contains("lost"));
    }
}

/// A saved hand sampled further by `load` with steps that name no device: nothing of the first call's device is left.
#[test]
fn a_loaded_hand_starts_without_a_device() {
    let device = Device::new();
    let td = theta_runtime::tempdir::TempDir::new("mc-gpu-load");
    let path = td.join("hand.hrcz");
    let path = path.to_str().unwrap();
    nash(json!({"device": "gpu_only", "save": path})).unwrap();
    assert_eq!(device.deals(), 3000);
    let out = theta_api::call("load", &json!({"path": path, "iterations": 1000, "threads": 1})).unwrap().json;
    assert_eq!(device.deals(), 0);
    assert!(out.get("run").is_none_or(|r| r["device"] == "cpu"), "{}", out["run"]);
}

/// A nodelocked solve of the device in both file formats: read as it was, and sampled on (by the CPU) with its nodelocks held.
#[test]
fn a_nodelocked_hand_of_the_device_opens_with_its_nodelocks() {
    let device = Device::new();
    let td = theta_runtime::tempdir::TempDir::new("mc-gpu-locked");
    for (name, locks, deals) in [
        ("hands", json!({"locks": nodelock(), "lock_after": 1000}), 4000),
        ("a frequency", json!({"frequency_locks": [{"node": "", "targets": [-1.0, 0.3]}], "iterations": 100_000}), 100_000),
    ] {
        for ext in ["theta", "hrcz"] {
            let what = format!("{name}, .{ext}");
            let path = td.join(format!("hand.{ext}"));
            let path = path.to_str().unwrap();
            let mut args = locks.clone();
            args.as_object_mut().unwrap().extend(json!({"device": "gpu_only", "full": true, "save": path}).as_object().unwrap().clone());
            let solved = jams(&nash(args).unwrap());
            assert_eq!(device.deals(), deals, "{what}");
            let load = |iterations: u64| jams(&theta_api::call("load", &json!({"path": path, "iterations": iterations, "threads": 1, "full": true})).unwrap().json);
            let read = load(0);
            assert!((0..2).all(|i| (read[i] - solved[i]).abs() < 1e-6), "{what}: {solved:?} saved, {read:?} read");
            let [aa, all] = load(50_000);
            if name == "hands" {
                assert!(aa == 1.0 && (all - 6.0 / 1326.0).abs() < 1e-9, "{what}, sampled on: {aa} {all}");
            } else {
                assert!((all - 0.3).abs() < 0.03, "{what}, sampled on: {all}");
            }
        }
    }
}

/// FGS on the device: its depth automatic and the next hands played from the real seats, as on the CPU. The ends are valued once,
/// before the first deal, and both devices sample the same game: the same EVs as with the depth named (to the bit, the same
/// deals), and the CPU's within the sampling's own spread. Valuing them is a GPU part of its own (`preflop.fgs`), which the twin
/// does not stand in for: without its kernel `gpu` values them on the CPU, says so, and still deals every hand on the device;
/// `gpu_only` asks for both parts and is refused before the first deal.
#[test]
fn fgs_at_the_automatic_depth_is_the_same_game_on_the_device() {
    let device = Device::new();
    let ask = |asked: &str, depth: Option<u32>, seed: u64| {
        let mut e = json!({"stacks": [1500, 700, 1100], "ante": 0, "ante_type": "regular", "device": asked, "iterations": 60000, "seed": seed,
            "equity": {"model": "fgs", "payouts": [50, 30, 20]}});
        if let Some(d) = depth {
            e["equity"]["depth"] = json!(d);
        }
        nash(e)
    };
    let evs = |out: &Value| out["ev"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<f64>>();
    let ev = |asked: &str, depth: Option<u32>, seed: u64| {
        let out = ask(asked, depth, seed).unwrap();
        // Every deal on the device asked for, and the answer names it.
        let (deals, name) = if asked == "cpu" { (0, "cpu") } else { (60000, "gpu") };
        assert_eq!((device.deals(), &out["run"]["device"]), (deals, &json!(name)), "{}", out["run"]);
        assert!(out["run"]["gpu_failure"].is_null(), "{}", out["run"]);
        (evs(&out), out["run"]["fgs"].clone())
    };
    let (auto, future) = ev("gpu", None, 1);
    use theta_preflop::fgs::gpu;
    match gpu::refusal(theta_runtime::compat::Compat::Fixed).or_else(|| gpu::ready().err()) {
        None => {
            // Every future hand on the device, though `gpu` leaves so few to the CPU; in double-float their last digits may differ.
            let (strict, future) = ev("gpu_only", None, 1);
            assert!(future["device"] == "gpu" && future["cpu_small_batch_hands"] == 0, "{future}");
            assert!(strict.iter().zip(&auto).all(|(a, b)| (a - b).abs() < 1e-6), "{strict:?}, {auto:?}");
        }
        Some(why) => {
            assert!(future["device"] == "cpu" && future["device_note"].as_str().unwrap().contains(&why), "{why}: {future}");
            let e = ask("gpu_only", None, 1).unwrap_err();
            assert!(e.starts_with(DEVICE_REFUSED) && e.contains(&why), "{why}: {e}");
            assert_eq!(device.deals(), 0);
        }
    }
    assert_eq!(auto, ev("gpu", Some(3), 1).0);
    // Depth 0 is ICM: no future hands, so `gpu_only` runs on any machine.
    let (icm, future) = ev("gpu_only", Some(0), 1);
    assert!(future.is_null(), "{future}");
    let gap = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
    let cpu: Vec<Vec<f64>> = (1..=4).map(|seed| ev("cpu", None, seed).0).collect();
    let spread = cpu[1..].iter().map(|x| gap(x, &cpu[0])).fold(0.0, f64::max);
    let off = cpu.iter().map(|x| gap(x, &auto)).fold(f64::INFINITY, f64::min);
    println!("device {auto:?}, CPU {cpu:?}: {off:.4} apart, the CPU's own seeds {spread:.4}, depth 0 {:.4}", gap(&auto, &icm));
    assert!(off <= 2.0 * spread, "device {auto:?}, CPU {cpu:?}");
    assert!(gap(&auto, &icm) > 4.0 * spread, "the depth makes no difference beside the sampling: {icm:?}");
}
