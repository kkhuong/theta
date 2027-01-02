//! `THETA_DEVICE=gpu_only`: what no GPU kernel runs is an error, as with the argument, never a silent CPU solve. Its own
//! test program: the environment is read once per process. No ante (the pot is dead money at the root).

use serde_json::json;

#[test]
fn theta_device_gpu_only_refuses_what_only_the_cpu_runs() {
    // The only test of this program, before anything reads the environment.
    std::env::set_var("THETA_DEVICE", "gpu_only");
    std::env::set_var("THETA_TUNE", "off");
    let r = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s";
    let solve = |extra: &[(&str, serde_json::Value)]| {
        let mut a = json!({"board": "Ks7d2c5h9s", "pot": 100, "ante": 0, "stack": 150, "oop_range": r, "ip_range": r,
            "bets": {"river": {"bet": "50,a", "raise": "a"}}, "cap": 2, "accuracy": 0, "max_iterations": 20,
            "check_every": 20, "threads": 2, "cache": false});
        for (k, v) in extra {
            a[*k] = v.clone();
        }
        theta_api::call("postflop_solve", &a).map(|o| o.json["run"].clone())
    };
    let exact = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
    for extra in [
        vec![("storage", json!("compact_avg"))],
        vec![("storage", json!("16bit")), ("bunching", exact)],
        vec![("low_memory", json!(true)), ("prune", json!(true))],
        vec![("cfr_variant", json!("dcfr+"))],
    ] {
        let e = solve(&extra).expect_err(&format!("{extra:?}"));
        assert!(e.starts_with(theta_study::spots::DEVICE_REFUSED), "{extra:?}: {e}");
    }
    // The preflop Monte Carlo engine (BB ante 1 bb posted first): dealing is refused (a given `rng_state` repeats a CPU run); a
    // hand that deals nothing still opens.
    let mc = |iterations: u64| {
        let a = json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 100,
            "ante_type": "bb_ante_first", "engine": "monte_carlo", "iterations": iterations, "threads": 1,
            "rng_state": [1, 2, 3, 4]});
        theta_api::call("nash", &a).map(|o| o.json)
    };
    let e = mc(10).expect_err("the deals ran on the CPU");
    assert!(e.starts_with(theta_study::spots::DEVICE_REFUSED), "{e}");
    mc(0).unwrap();
    // The argument wins over the environment.
    assert_eq!(solve(&[("storage", json!("compact_avg")), ("device", json!("cpu"))]).unwrap()["device"], "cpu");
}
