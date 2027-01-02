//! The round file of the realization only saves exact flop solves: a saved solve counts when it was made from the
//! same inputs, and what is read back is what was written, bit for bit.

use theta_runtime::error::Error;
use std::sync::atomic::{AtomicUsize, Ordering};
use theta_preflop::betting::HandSetup;
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::realize::{compute, FlopEvs, FlopRequest, RoundFile, Settings, Tables};
use theta_preflop::tree::TreeRules;

fn solver() -> McSolver {
    let setup = HandSetup::new(vec![200_000; 3], 10_000, 5_000, 0);
    McSolver::new(setup, EquityModel::ChipEv { rake: None }, 2, &TreeRules::General(Default::default()), Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap()
}

/// The tables of one round and how many flops were solved for them.
fn round(solver: &McSolver, settings: &Settings, file: Option<RoundFile>) -> (Tables, usize) {
    let calls = AtomicUsize::new(0);
    let stub = |r: &FlopRequest| -> Result<FlopEvs, Error> {
        calls.fetch_add(1, Ordering::Relaxed);
        // Values with every bit in use, that depend on the ranges.
        let sum: f64 = r.ranges[0].iter().zip(&r.ranges[1]).enumerate().map(|(c, (&a, &b))| f64::from(a + b) / (c as f64 + 3.7)).sum();
        let hands = |p: usize| (0..1326).filter(|&c| r.ranges[p][c] > 0.0).map(|c| (c, r.pot * (sum + c as f64).sin().abs() / 3.0, r.pot / 7.0)).collect();
        Ok(FlopEvs { hands: [hands(0), hands(1)], exploitability: 0.01, largest_gain: Some(0.012), iterations: 7 })
    };
    let (_, report, tables) = compute(solver, settings, 1, file, &Tables::new(), &stub, &mut |_| {}).unwrap();
    let solves = calls.into_inner();
    assert_eq!(report.postflop_solves, solves);
    (tables, solves)
}

#[test]
fn a_saved_solve_counts_only_for_the_inputs_it_was_made_from() {
    let dir = theta_runtime::tempdir::TempDir::new("realize-file");
    let path = dir.path().join("k-r1.json");
    let file = |repeatable| Some(RoundFile { path: &path, repeatable });
    let settings = Settings { flops: 2, max_spots: 3, min_frequency: 0.0, ..Default::default() };
    let mut s = solver();
    s.run(3000);
    let (fresh, n) = round(&s, &settings, None);
    assert_eq!(n, 6, "3 ends x 2 flops");
    assert!(round(&s, &settings, file(true)) == (fresh.clone(), 6));
    assert!(round(&s, &settings, file(true)) == (fresh.clone(), 0), "read back bit for bit, nothing solved");
    // Other flop settings: the file's solves are not these.
    let other = Settings { max_iterations: 5, ..settings.clone() };
    assert_eq!(round(&s, &other, file(false)).1, 6);
    // Nor are those that stopped by the other rule.
    round(&s, &settings, file(true));
    let mean = Settings { accuracy_of: theta_runtime::gains::Rule::Average, ..settings.clone() };
    assert_eq!(round(&s, &mean, file(false)).1, 6);
    // Other ranges: a repeatable run solves again; with several threads they are the sampling noise of one question.
    round(&s, &settings, file(true));
    s.run(3000);
    let (moved, _) = round(&s, &settings, None);
    assert!(moved != fresh);
    assert!(round(&s, &settings, file(true)).0 == moved);
    // A file cut short is a file without solves.
    std::fs::write(&path, "{\"spots\": {\"").unwrap();
    assert!(round(&s, &settings, file(true)) == (moved, 6));
}

/// The leaf net solves no flop: it neither reads nor writes the file.
#[test]
fn the_leaf_net_leaves_the_file_alone() {
    let dir = theta_runtime::tempdir::TempDir::new("realize-file-net");
    let path = dir.path().join("k-r1.json");
    let settings = Settings { leafnet: true, ..Default::default() };
    let mut s = solver();
    s.run(1000);
    let (tables, _) = round(&s, &settings, Some(RoundFile { path: &path, repeatable: true }));
    assert!(!tables.is_empty() && !path.exists());
}
