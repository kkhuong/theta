//! The solve cache and `THETA_DEVICE`: an answer solved without it, or under another value of it, is not the answer of
//! `THETA_DEVICE=gpu_only`, which refuses what the GPU does not run. The variable is read once per process, so every call
//! is a process of its own (this test program again, [`one_call`]) on one cache folder. HRC's mode (`cargo test`
//! sets it) keeps the preflop hands off the GPU on every machine. BB ante of 1 bb posted first, from the stacks; no ante on the river.

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

const CALL: &str = "THETA_TEST_CACHE_CALL";

/// The operation and arguments in [`CALL`], answered through the cache of `THETA_CACHE_DIR`; nothing without them.
#[test]
fn one_call() {
    let Ok(call) = std::env::var(CALL) else {
        return;
    };
    let call: Value = serde_json::from_str(&call).unwrap();
    let out = match theta_api::call(call["name"].as_str().unwrap(), &call["args"]) {
        Ok(o) => json!({"cached": o.json["cached"] == json!(true), "run": o.json["run"],
            "rounds": o.json["realization"]["rounds"]}),
        Err(e) => json!({"error": e}),
    };
    println!("ANSWER{out}");
}

fn answer(dir: &TempDir, device: Option<&str>, name: &str, args: &Value) -> Value {
    let mut c = std::process::Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "one_call", "--nocapture"])
        .env(CALL, json!({"name": name, "args": args}).to_string())
        .env("THETA_CACHE", "on")
        .env("THETA_CACHE_DIR", dir.to_path_buf())
        .env_remove("THETA_DEVICE");
    if let Some(d) = device {
        c.env("THETA_DEVICE", d);
    }
    let out = c.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let at = text
        .find("ANSWER")
        .unwrap_or_else(|| panic!("{text}{}", String::from_utf8_lossy(&out.stderr)));
    serde_json::from_str(text[at + 6..].lines().next().unwrap()).unwrap()
}

#[test]
fn a_cached_answer_is_of_the_same_device_setting() {
    let nash = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_ante_first", "iterations": 20});
    let mut deals = nash.clone();
    deals["engine"] = json!("monte_carlo");
    deals["iterations"] = json!(2000);
    deals["threads"] = json!(1);
    let river = json!({"board": "Ks7d2c5h9s", "pot": 100, "ante": 0, "stack": 150, "oop_range": "AA,KK,77,AK,QJ", "ip_range": "QQ,22,KQ,JT,A5s",
        "bets": {"river": {"bet": "50,a", "raise": "a"}}, "cap": 2, "max_iterations": 20, "cfr_variant": "dcfr+"});
    let cached = |v: &Value| v["cached"] == json!(true);
    for (name, args) in [
        ("nash", &nash),
        ("nash", &deals),
        ("postflop_solve", &river),
    ] {
        let dir = TempDir::new("cache-device");
        let ask = |device: Option<&str>| answer(&dir, device, name, args);
        assert!(!cached(&ask(None)), "{name}: a new folder");
        assert!(cached(&ask(None)), "{name}: the cache works");
        let strict = ask(Some("gpu_only"));
        assert!(
            !cached(&strict),
            "{name}: gpu_only answered from another setting's solve: {strict}"
        );
        // The Monte Carlo engine without its GPU path does not read the variable; the other two refuse.
        let refused = strict["error"]
            .as_str()
            .is_some_and(|e| e.starts_with(theta_runtime::device::DEVICE_REFUSED));
        assert!(
            refused || args["engine"] == json!("monte_carlo"),
            "{name}: {strict}"
        );
        // Under each setting the question is its own, and is still answered from the cache.
        assert!(!cached(&ask(Some("cpu"))), "{name}");
        assert!(cached(&ask(Some("cpu"))), "{name}");
        // `auto` says what no variable says; and what was solved without it is still there.
        assert!(cached(&ask(Some("auto"))) && cached(&ask(None)), "{name}");
        // The argument decides before the variable, in the key too.
        let mut own = args.clone();
        own["device"] = json!("cpu");
        assert!(!cached(&answer(&dir, None, name, &own)), "{name}");
        assert!(
            cached(&answer(&dir, Some("gpu_only"), name, &own)),
            "{name}"
        );
    }
}

/// A hand with realization: its flops ask `THETA_DEVICE` alone, whatever the call's `device` says of the preflop part, and
/// their solves have files of their own. Neither the solve cache nor those files give `gpu_only` what the CPU solved.
#[test]
fn realized_flops_are_of_the_same_device_setting() {
    let hand = |dir: &TempDir, extra: Value| {
        let mut a = json!({
            "stacks": [20, 20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
            "engine": "monte_carlo", "iterations": 20000, "seed": 7, "threads": 1, "tree": {"type": "general"},
            "equity": {"model": "chip_ev"},
            "postflop": {"type": "realization", "flops": 1, "max_spots": 1, "max_iterations": 2, "rounds": 1,
                "cache_dir": dir.join("rounds"),
                "bets": {"flop": [], "turn": [], "river": [], "raise": [], "allin": true, "cap": 1}},
        });
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        a
    };
    // An error where no GPU takes the flop, else a flop solved now, on the GPU.
    let own = |v: &Value| match v["error"].as_str() {
        Some(e) => e.contains(theta_runtime::device::DEVICE_REFUSED),
        None => {
            let round = &v["rounds"][0];
            v["cached"] == json!(false)
                && round["cached"] == json!(false)
                && round["postflop_solves"] == json!(1)
                && round["run"]["device"] == json!("gpu")
        }
    };
    // The solve cache, with the preflop part's device named.
    let dir = TempDir::new("cache-device-flops");
    let named = hand(&dir, json!({"device": "cpu"}));
    let first = answer(&dir, None, "nash", &named);
    assert_eq!(first["cached"], json!(false), "{first}");
    assert_eq!(answer(&dir, None, "nash", &named)["cached"], json!(true));
    let strict = answer(&dir, Some("gpu_only"), "nash", &named);
    assert!(own(&strict), "the solve cache: {strict}");
    // The files of the rounds, without the solve cache.
    let dir = TempDir::new("round-files-device");
    let uncached = hand(&dir, json!({"cache": false}));
    let first = answer(&dir, None, "nash", &uncached);
    assert_eq!(first["cached"], json!(false), "{first}");
    assert_eq!(std::fs::read_dir(dir.join("rounds")).unwrap().count(), 1);
    let strict = answer(&dir, Some("gpu_only"), "nash", &uncached);
    assert!(own(&strict), "the rounds' files: {strict}");
}

/// `postflop_solve_multiway` without a `device` asks the variable, as every solve: `gpu_only` is not answered by a CPU's solve in the cache; one
/// that names the CPU is the CPU's whatever the variable says, and stays a cache hit. No ante: the pot is dead money at the root.
#[test]
fn a_multiway_solve_asks_the_variable_only_without_a_device() {
    let river = json!({"board": "Ks 7d 2c 9h 4s", "pot": 10, "ante": 0, "players": [
            {"name": "A", "stack": 10, "range": "KK,77,A9s,QJs"},
            {"name": "B", "stack": 10, "range": "22,AKs,JTs"},
            {"name": "C", "stack": 10, "range": "99,KQs,T8s"}],
        "bets": {"bet": [50], "allin": true}, "cap": 1, "iterations": 10});
    let name = "postflop_solve_multiway";
    let dir = TempDir::new("cache-device-multiway");
    let first = answer(&dir, None, name, &river);
    assert_eq!(first["cached"], json!(false), "{first}");
    assert_eq!(answer(&dir, None, name, &river)["cached"], json!(true));
    // The variable's own question: refused, or the GPU's where one takes it.
    let strict = answer(&dir, Some("gpu_only"), name, &river);
    match strict["error"].as_str() {
        Some(e) => assert!(e.contains("gpu_only refused") || e.contains(theta_runtime::device::DEVICE_REFUSED), "{e}"),
        None => assert_eq!((&strict["cached"], &strict["run"]["device"]), (&json!(false), &json!("gpu")), "{strict}"),
    }
    let mut named = river.clone();
    named["device"] = json!("cpu");
    let first = answer(&dir, Some("gpu_only"), name, &named);
    assert_eq!((&first["cached"], &first["run"]["device"]), (&json!(false), &json!("cpu")), "{first}");
    assert_eq!(answer(&dir, None, name, &named)["cached"], json!(true));
}

/// A flop report asked for on another device in the same process is not the report in memory: `run_device` and each row say
/// where the flops were solved. `auto` is the question without a device.
#[test]
fn a_report_in_memory_is_of_the_same_device() {
    let ask = |device: Option<&str>| {
        let mut a = json!({"flops": ["Ks7d2c"], "cache": false, "spot": {"pot": 10, "ante": 0, "stack": 10, "oop_range": "AA,77,QJs",
            "ip_range": "KK,22,JTs", "bets": {"flop": {"bet": "a"}, "turn": {"bet": "a"}, "river": {"bet": "a"}}, "cap": 1,
            "max_iterations": 10}});
        if let Some(d) = device {
            a["device"] = json!(d);
        }
        let r = theta_api::call("postflop_report", &a).unwrap().json;
        (
            r["cached"] == json!(true),
            r["run_device"]["requested"].clone(),
        )
    };
    assert_eq!(ask(None), (false, json!("auto")));
    assert_eq!(ask(Some("auto")), (true, json!("auto")));
    assert_eq!(ask(Some("cpu")), (false, json!("cpu")));
    assert_eq!(ask(Some("gpu")), (false, json!("gpu")));
    assert_eq!(ask(Some("cpu")), (true, json!("cpu")));
}
