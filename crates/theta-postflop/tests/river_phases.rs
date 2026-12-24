//! The CPU walks in phases (`kernel::phases`, `src/river.rs`, `src/multiway/river.rs`) and node by node give the same bits
//! over whole solves: the random spots of `examples/phase_bits.rs` with the switch on and off, whatever the target's
//! default (arm64 keeps the node-by-node walk, results/cpu_speed_2026-12-23). `src/river.rs` and
//! `src/multiway/river.rs` test the walks themselves; here every street, storage, variant, payoff and nodelock goes through the
//! public API. The pot is dead money (no ante is modelled).

#[path = "../examples/phase_bits.rs"]
mod phase_bits;

use theta_postflop::kernel::{phases_from_env, set_phases, PHASES_DEFAULT};

/// Seeds of a second or less each (some take minutes: large 3-player flops); all kinds of `phase_bits` spots.
const SEEDS: [u64; 24] = [
    2, 3, 4, 5, 6, 8, 9, 12, 13, 18, 20, 21, 25, 26, 32, 34, 35, 36, 39, 41, 46, 47, 49, 53,
];

/// One test, so that nothing else in this process moves the switch.
#[test]
fn phases_on_and_off_give_the_same_bits() {
    // The switch: the default by target, the variable over it.
    assert_eq!(PHASES_DEFAULT, cfg!(not(target_arch = "aarch64")));
    for (v, on) in [
        (None, PHASES_DEFAULT),
        (Some("nonsense"), PHASES_DEFAULT),
        (Some("1"), true),
        (Some(" on "), true),
        (Some("0"), false),
        (Some("off"), false),
    ] {
        assert_eq!(phases_from_env(v), on, "{v:?}");
    }
    for seed in SEEDS {
        set_phases(true);
        let on = phase_bits::fingerprint(seed);
        set_phases(false);
        let off = phase_bits::fingerprint(seed);
        assert_eq!(on, off, "seed {seed}");
    }
}
