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
        Ok(o) => json!({"cached": o.json["cached"] == json!(true), "run": o.json["run"]}),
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
    let river = json!({"board": "Ks7d2c5h9s", "pot": 100, "stack": 150, "oop_range": "AA,KK,77,AK,QJ", "ip_range": "QQ,22,KQ,JT,A5s",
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
