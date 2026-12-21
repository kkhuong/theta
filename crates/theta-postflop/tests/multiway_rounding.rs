//! The 3-way 16-bit store against its name in records (`multiway::tree::rounding_name`): whatever the heads-up tree's
//! rounding setting is, the store keeps the same bits, and they are the nearest steps.
//! One test in its own binary: the heads-up setting is process-wide.

use theta_postflop::multiway::tree::{rounding_name, Packed};
use theta_postflop::tree;

#[test]
fn the_multiway_store_rounds_to_nearest_under_every_heads_up_setting() {
    // The largest entries make one step exactly 1, so the entries are steps and their fractions decide the rounding.
    let mut regrets = vec![32767.0f32];
    let mut sums = vec![65535.0f32];
    for i in 0..400 {
        let f = [0.1, 0.3, 0.45, 0.55, 0.7, 0.9][i % 6];
        regrets.push((i as f32 + f) * if i % 2 == 0 { 1.0 } else { -1.0 });
        sums.push(i as f32 + f);
    }
    let store = || {
        let mut p = Packed::new(regrets.len());
        p.store(&regrets, &sums);
        (p.regrets.to_vec(), p.strat.to_vec())
    };
    let near_r: Vec<i16> = regrets.iter().map(|x| x.round() as i16).collect();
    let near_s: Vec<u16> = sums.iter().map(|x| x.round() as u16).collect();
    let settings: [(&str, fn()); 3] = [
        ("stochastic_all", || tree::set_stochastic_rounding(true)),
        ("stochastic_sums", || tree::set_stochastic_rounding_strategy_only(true)),
        ("nearest", || tree::set_stochastic_rounding(false)),
    ];
    for (name, set) in settings {
        set();
        assert_eq!(tree::rounding_name(), name);
        let (r, s) = store();
        assert_eq!((&r, &s), (&near_r, &near_s), "the multiway store did not round to nearest under {name}: rename it");
        assert_eq!(rounding_name(), "nearest", "under {name}");
    }
}
