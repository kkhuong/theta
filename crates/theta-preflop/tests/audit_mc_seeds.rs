//! Preflop audit 2026-12-22: a second `run_parallel` with the same seed must not deal the hands of the first again.

use theta_preflop::betting::HandSetup;
use theta_preflop::mc::{McSolver, NodeKind, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::TreeRules;

/// Heads-up push/fold with every decision locked to one action (the small blind jams, the big blind calls): each
/// deal then draws the same random numbers whatever was learnt, and its EV depends on the cards alone.
fn all_in() -> McSolver {
    let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0).with_compat(theta_preflop::compat::mode());
    let mut mc = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 2, &TreeRules::PushFold, Sampling::Plain, Rng::new([1, 2, 3, 4])).unwrap();
    for node in &mut mc.nodes {
        if let NodeKind::Decision(d) = &mut node.kind {
            let last = d.children.len() - 1;
            let buckets = d.buckets();
            for a in 0..d.children.len() {
                d.lock(a, &vec![if a == last { 1.0 } else { 0.0 }; buckets]).unwrap();
            }
        }
    }
    mc
}

/// The second run's hands: with one thread its sum is the check (the deals are the generator's alone, the same on every
/// machine); with several, the threads share the batches as they run, so two runs from the same seed can sum
/// differently and two from different seeds alike (the outcomes come in steps of 1,000 and the sums of 20,000 deals
/// spread over some 50,000: about one run in a hundred under load, CI 51268431356 on Windows). There the seed the run
/// starts from is the check.
///
/// `before`: the sum the second run adds to (the first run's, or 0 after a restart of the count).
fn deals_new_hands(mc: &mut McSolver, threads: usize, first: f64, before: f64, what: &str) {
    assert_ne!(mc.run_seed(9), 9, "{threads} threads, {what}: the run starts from the first run's seed");
    mc.run_parallel(20_000, threads, 9);
    let second = mc.ev_sum()[0] - before;
    if threads == 1 {
        // The same deals again would give the same sum to the last bits; new deals differ by about 50,000.
        assert!((second - first).abs() > 1_000.0, "{what}: the second run summed {second}, the first {first}");
    }
}

#[test]
fn a_second_parallel_run_deals_new_hands() {
    for threads in [1, 2] {
        let mut mc = all_in();
        assert_eq!(mc.run_seed(9), 9, "a first run keeps its seed");
        mc.run_parallel(20_000, threads, 9);
        let first = mc.ev_sum()[0];
        deals_new_hands(&mut mc, threads, first, first, "a second run");
    }
}

/// A hand read back from its file (no deal count, no generator state) and sampled on with the same seed deals new
/// hands too: the deals its first decision has seen are mixed into the seed (until 2026-12-22 it dealt the hands the
/// file was solved with again, the default seed being the same for every call).
#[test]
fn a_hand_read_back_deals_new_hands() {
    for threads in [1, 2] {
        let mut mc = all_in();
        mc.run_parallel(20_000, threads, 9);
        let first = mc.ev_sum()[0];
        theta_preflop::mc::live::read_back(&mut mc).unwrap();
        assert_eq!(mc.ev_sum()[0], 0.0);
        deals_new_hands(&mut mc, threads, first, 0.0, "after reading back");
    }
}

/// However the deals were split over calls and files, no two runs of one hand with one seed start from the same place:
/// neither the threads' seed nor a single thread's generator. Until 2026-12-24 the seed counted the deals in memory twice,
/// so a hand sampled twice, written, read back and sampled again dealt the second run's hands again.
#[test]
fn no_two_runs_of_a_hand_deal_the_same_hands() {
    let mut mc = all_in();
    let (mut seeds, mut sums) = (Vec::new(), Vec::new());
    for run in 0..7 {
        seeds.push(mc.run_seed(9));
        let before = mc.ev_sum()[0];
        mc.run_parallel(20_000, 1, 9);
        sums.push(mc.ev_sum()[0] - before);
        if [1, 2, 5].contains(&run) {
            theta_preflop::mc::live::read_back(&mut mc).unwrap();
        }
    }
    for i in 0..seeds.len() {
        for j in 0..i {
            assert_ne!(seeds[i], seeds[j], "runs {j} and {i}");
            assert!((sums[i] - sums[j]).abs() > 1e-3, "runs {j} and {i} summed {} and {}", sums[j], sums[i]);
        }
    }
}
