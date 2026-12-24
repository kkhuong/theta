//! The CPU walks in phases (`kernel::phases`, `src/river.rs`, `src/multiway/river.rs`) and node by node give the same bits
//! over whole solves: the random spots of `examples/phase_bits.rs` with the switch on and off, whatever the target's
//! default (Apple silicon keeps the node-by-node walk, `PHASES_DEFAULT`). `src/river.rs` and
//! `src/multiway/river.rs` test the walks themselves; these go through the public API. The pot is dead money (no ante is modelled).

#[path = "../examples/phase_bits.rs"]
mod phase_bits;

use theta_postflop::kernel::{
    phases_from_env, set_phase_rows, set_phases, PHASES_DEFAULT, PHASE_ROWS,
};

/// Short spots (`phase_bits`' text says what each is): heads-up rivers and turns with each of the 12 variants, the four
/// storages, one small flop; 3-way rivers and turns with each of the 10 algorithms, both kernel kinds. No 3-way flop: those
/// take minutes.
const SEEDS: [u64; 30] = [
    3, 4, 9, 11, 29, 30, 50, 54, 58, 60, 63, 64, 76, 86, 107, 156, 173, 210, 223, 230, 265, 310,
    341, 352, 356, 367, 372, 391, 416, 852,
];

/// One test, so that nothing else in this process moves the switch.
#[test]
fn phases_on_and_off_give_the_same_bits() {
    // The switch: the default by target, the variable over it.
    let apple = cfg!(all(target_arch = "aarch64", target_vendor = "apple"));
    assert_eq!(PHASES_DEFAULT, !apple);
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
        set_phases(false);
        let off = phase_bits::fingerprint(seed);
        set_phases(true);
        // Whole subtrees, then cut into small parts (`PHASE_ROWS`: few of these trees are larger).
        for rows in [PHASE_ROWS, 9] {
            set_phase_rows(rows);
            assert_eq!(
                phase_bits::fingerprint(seed),
                off,
                "seed {seed}, at most {rows} rows"
            );
        }
    }
}
