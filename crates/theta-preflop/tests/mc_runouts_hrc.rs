//! HRC mode (`THETA_COMPAT=hrc`, set for `cargo test`) plays HRC's sampler to the bit: asking for
//! several runouts per showdown (`McSolver::set_runouts`, theta's own) changes nothing there.

use theta_preflop::betting::HandSetup;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::TreeRules;

fn bits(mc: &McSolver) -> Vec<u64> {
    let mut out: Vec<u64> = mc.ev_sum().iter().map(|v| v.to_bits()).collect();
    for node in &mc.nodes {
        if let Some(decision) = node.decision() {
            for bucket in 0..NUM_CLASSES {
                out.extend(decision.average(bucket).iter().map(|v| v.to_bits()));
            }
        }
    }
    out
}

#[test]
fn hrc_mode_ignores_runouts() {
    assert!(theta_preflop::compat::hrc(), "this test runs in HRC mode (.cargo/config.toml)");
    let solve = |runouts: u32| {
        let setup = HandSetup::new(vec![100_000, 80_000, 120_000], 10_000, 5_000, 1_000).with_compat(theta_preflop::compat::mode());
        let mut mc =
            McSolver::new(setup, EquityModel::ChipEv { rake: None }, 3, &TreeRules::PushFold, Sampling::Pruned, Rng::new([1, 2, 3, 4]))
                .unwrap();
        mc.set_runouts(runouts);
        assert_eq!(mc.runouts(), 1);
        mc.run(20_000);
        mc.run_parallel(5_000, 1, 7);
        bits(&mc)
    };
    assert_eq!(solve(1), solve(8));
}
