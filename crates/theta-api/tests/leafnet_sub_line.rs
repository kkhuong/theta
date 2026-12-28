//! A turn-subgame line of the leaf-net generator (LEAFNET_SUBS), from a real solve: the fields the trainer and the
//! split read, the parent's `label_version`, and every class's check-down value a share of the node's pot (0 to 1).

#[path = "../examples/leafnet_spots/mod.rs"]
#[allow(dead_code)]
mod spots;

use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::{solve_flops, FlopRequest, Settings, Spot};

#[test]
fn a_subgame_line_from_a_real_solve() {
    let mut gen = spots::Gen::from_env();
    (gen.warm, gen.check_every, gen.subs, gen.sub_min_reach) = (None, 0, 1, 0.05);
    // Pocket pairs and the suited hands against a wider mix, a shallow pot: a small tree.
    let range = |k: usize| -> Vec<f64> { (0..NUM_CLASSES).map(|c| if c % k == 0 { 1.0 } else { 0.0 }).collect() };
    let settings = Settings { flops: 1, target_pct: 2.0, max_iterations: 60, ..Default::default() };
    let spot = Spot {
        node: 0,
        path: "t".into(),
        players: vec![0, 1],
        order: vec![0, 1],
        pot: 10.0,
        behind: vec![9.0, 9.0],
        reach: vec![range(3), range(4)],
        frequency: 1.0,
    };
    let solver = |r: &FlopRequest| gen.solve(r, 7, None, None);
    let solves = solve_flops(&spot, &[("Kc9d5c".to_string(), 1.0)], &settings, &solver).unwrap();
    assert!(solves[0].exploitability <= 0.2 || solves[0].iterations >= 60);
    let samples = std::mem::take(&mut *gen.last.lock().unwrap()).samples;
    assert!(!samples.is_empty());
    for s in &samples {
        let l = spots::sub_line(s, 7, "Kc9d5c", &settings).expect("both players reach the node");
        assert_eq!((l["source"].as_str(), l["n"].as_u64(), l["parent"].as_u64()), (Some("sub"), Some(7), Some(7)));
        assert_eq!(l["label_version"], spots::label_version(theta_postflop::tree::rounding_name(), &settings));
        assert_eq!(l["board"].as_str().map(str::len), Some(8));
        assert_eq!(l["within_bar"].as_bool(), Some(l[if settings.accuracy_of == theta_runtime::gains::Rule::Worst { "largest_gain_pct" } else { "exploitability_pct" }].as_f64().unwrap() <= 2.0));
        for p in 0..2 {
            for key in ["delta", "weight", "checkdown"] {
                assert_eq!(l[key][p].as_array().map(Vec::len), Some(NUM_CLASSES), "{key}");
            }
            for c in 0..NUM_CLASSES {
                let d = l["checkdown"][p][c].as_f64().unwrap();
                assert!((-1e-6..=1.0 + 1e-6).contains(&d), "check-down share {d}");
            }
        }
    }
}
