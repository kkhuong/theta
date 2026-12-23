//! leafnet_icm_eval keeps its exact solves (truth lines) and reuses them in later runs: a line solved at other
//! settings (flops, stop target, iteration cap, SPR range) is another answer and must not be reused.

#[path = "../examples/leafnet_spots/mod.rs"]
#[allow(dead_code)]
mod spots;

use theta_preflop::realize::Settings;

#[test]
fn truth_solved_at_other_settings_is_not_reused() {
    let settings = Settings { flops: 8, ..Default::default() };
    let want = spots::truth_settings(8, 15.0, &settings);
    let line = |ts: serde_json::Value| serde_json::json!({"n": 9_000_003, "spr": 2.5, "truth_settings": ts});
    assert!(spots::truth_reusable(&line(want.clone()), 2.5, &want, false).is_ok());
    // 4 flops, a tighter stop target, another SPR range: each refused.
    for other in [spots::truth_settings(4, 15.0, &settings), spots::truth_settings(8, 15.0, &Settings { target_pct: 0.5, ..settings.clone() }), spots::truth_settings(8, 5.0, &settings)] {
        assert_ne!(other, want);
        let e = spots::truth_reusable(&line(other), 2.5, &want, false).expect_err("reused a line solved at other settings");
        assert!(e.contains("9000003"), "{e}");
    }
    // A line from before the settings were recorded: checked on its SPR and label_version, and only reused on request.
    let lv = spots::label_version(theta_postflop::tree::rounding_name(), &settings);
    let legacy = serde_json::json!({"n": 9_000_003, "spr": 2.5, "label_version": lv});
    assert!(spots::truth_reusable(&legacy, 2.5, &want, false).is_err());
    assert!(spots::truth_reusable(&legacy, 2.5, &want, true).is_ok());
    assert!(spots::truth_reusable(&legacy, 3.1, &want, true).is_err(), "another SPR range draws another SPR");
    let loose = serde_json::json!({"n": 9_000_003, "spr": 2.5, "label_version": spots::label_version(theta_postflop::tree::rounding_name(), &Settings { target_pct: 0.5, ..settings.clone() })});
    assert!(spots::truth_reusable(&loose, 2.5, &want, true).is_err());
}
