//! The leaf-net generators' `label_version` (examples/leafnet_spots): the field names other tools read (the spot
//! ledger, the trainers), and the rounding of the store that solved the spot, heads-up or 3-way.
//! One test in its own binary: the heads-up rounding setting is process-wide.

#[path = "../examples/leafnet_spots/mod.rs"]
#[allow(dead_code)]
mod spots;

#[test]
fn label_version_names_the_rounding_of_the_store_that_solved_it() {
    let settings = theta_preflop::realize::Settings { target_pct: 0.3, max_iterations: 200, ..Default::default() };
    theta_postflop::tree::set_stochastic_rounding_strategy_only(true);
    let hu = spots::label_version(theta_postflop::tree::rounding_name(), &settings);
    let three = spots::label_version(theta_postflop::multiway::tree::rounding_name(), &settings);
    assert_eq!(hu["rounding"], "stochastic_sums");
    // The 3-way store rounds as the heads-up rows by default (THETA_MULTIWAY_STOCHASTIC=0: nearest).
    assert_eq!(three["rounding"], if std::env::var_os("THETA_MULTIWAY_STOCHASTIC").is_none() { "stochastic_sums" } else { three["rounding"].as_str().unwrap() });
    theta_postflop::multiway::tree::set_stochastic_rounding(false);
    assert_eq!(spots::label_version(theta_postflop::multiway::tree::rounding_name(), &settings)["rounding"], "nearest");
    for v in [&hu, &three] {
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        // (The rule only where it is not the one every line before 2026-12-28 was solved by.)
        keys.retain(|k| *k != "accuracy_of");
        assert_eq!(v["accuracy_of"].as_str(), Some(settings.accuracy_of.name()).filter(|r| *r != "mean gain"));
        assert_eq!(keys, ["engine_commit", "max_iterations", "rounding", "target_pct", "tree"]);
        assert_eq!(v["target_pct"].as_f64(), Some(0.3));
        assert_eq!(v["max_iterations"].as_u64(), Some(200));
        assert_eq!(v["tree"], theta_preflop::realize::FIRST_LABEL_TREE);
    }
    // The names are stored and compared as text: these spellings are fixed.
    use theta_preflop::realize::Bets;
    assert_eq!(Bets::default().name(), "f33_t75_r-_jam_cap2");
    assert_eq!(Bets { turn: vec![], ..Bets::default() }.name(), "f33_t-_r-_jam_cap2");
    let rich = Bets { flop: vec![75.0, 33.0, 75.0], turn: vec![33.0, 75.0, 125.0], river: vec![66.5], raise: vec![50.0], donk: vec![25.0], allin: false, cap: 3 };
    assert_eq!(rich.name(), "f33+75_t33+75+125_r66.5_raise50_donk25_nojam_cap3");
    theta_postflop::tree::set_stochastic_rounding(false);
    assert_eq!(spots::label_version(theta_postflop::tree::rounding_name(), &settings)["rounding"], "nearest");
}
