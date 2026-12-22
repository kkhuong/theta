//! The cash-game presets (theta-study `cash`) through the `nash` operation (refactor phase 6: was a unit test of
//! theta-api's `cash.rs`).

use serde_json::json;
use theta_api::cash::PRESETS;

/// Every preset gives arguments the `nash` operation takes.
#[test]
fn presets_are_valid() {
    for preset in PRESETS {
        let args = json!({
            "stacks": vec![100.0 * preset.big_blind; 4], "engine": "monte_carlo", "estimate_only": true,
            "tree": {"type": "simple", "preflop_sizes": ["3bb", "3x", "2.5x", "all-in"], "allowed_flats_per_raise": [1, 1, 1, 1, 0]},
            "postflop": {"type": "basic"},
        });
        for straddle in [false, true] {
            let mut args = args.clone();
            preset.apply(&mut args, straddle).unwrap();
            theta_api::call("nash", &args).unwrap_or_else(|e| panic!("{}: {e}", preset.name));
        }
    }
}
