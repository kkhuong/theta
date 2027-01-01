//! `theta datagen ci` whole, with the real solver: one spot of its block solved and stored, one record of another block solved again. A file of
//! its own, because the mixes it takes are named before the program reads its list: a turn of the trial kinds (seconds), and a flop of them (three full
//! solves) in the nightly. Flops of mixes 1 and 2 are solved again in `datagen.rs` (`a_record_is_solved_again_from_its_own_fields_and_matches`).

mod datagen_common;

use datagen_common::*;
use theta_api::datagen::form;
use theta_api::datagen::hub::DryRunStore;
use theta_api::datagen::{mixes, worker};
use theta_runtime::tempdir::TempDir;

/// trial-progressive-turn.
#[test]
fn datagen_ci_solves_one_spot_in_its_block_and_resolves_another_blocks_record() {
    solves_one_and_resolves_another(9006);
}

/// trial-chip-wide.
#[test]
#[ignore = "nightly: three solves of a flop (ci.yml runs the nightly_ tests on its schedule)"]
fn nightly_datagen_ci_solves_and_resolves_a_flop() {
    solves_one_and_resolves_another(9001);
}

fn solves_one_and_resolves_another(mix: u32) {
    std::env::set_var("THETA_DATAGEN_MIXES", concat!(env!("CARGO_MANIFEST_DIR"), "/../../datagen/fixtures/kinds.json"));
    fixed_rules();
    use theta_api::datagen::cli::{ci_cmd, Target};
    let (work, hub) = (TempDir::new("datagen-ciw"), TempDir::new("datagen-cih"));
    // Nothing open: nothing solved, nothing to re-solve, no failure.
    if theta_api::datagen::cli::ci_mix(None).is_none() {
        let out = ci_cmd(7, None, Target::DryRun(hub.path().to_path_buf()), work.path().join("a"), built(), 0.1).unwrap();
        assert!(out.text.contains("no open mix"), "{}", out.text);
    }
    // A record of block 1 to re-solve, made by the real solver.
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let real = |i: &form::Spot| theta_api::datagen::solve::solve_spot(i, theta_postflop::realize::FlopDevice::Cpu);
    let mut o = opts(&work.path().join("w"), mix, 1, 0, 1);
    o.max_spots = Some(1);
    worker::run(&o, mixes::builtin(), blocks(), &store, &real, "cpu").unwrap();
    let out = ci_cmd(42, Some(mix), Target::DryRun(hub.path().to_path_buf()), work.path().join("b"), built(), 0.1).unwrap();
    assert!(out.text.contains("agrees"), "{}", out.text);
    assert_eq!(out.json["resolve"]["agree"], true);
    let ci_block = blocks().blocks.iter().find(|b| b.kind == "ci").unwrap().block;
    let ns: Vec<u64> = stored(hub.path()).iter().map(|x| x.0).collect();
    assert!(ns.contains(&(ci_block * 16_777_216 + 42)), "{ns:?}");
    assert!(hub.path().join(format!("status/{mix}-{ci_block}-42.json")).exists());
}
