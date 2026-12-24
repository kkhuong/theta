//! The bunching effect in the enumerated push/fold engine (`theta_preflop::bunching`, `Solver::set_bunching`).
//!
//! Every spot here is chip EV unless it says ICM, stacks in chips with the ante taken from the stack (a regular
//! ante: every player posts it), no rake.

use theta_preflop::betting::HandSetup;
use theta_preflop::bunching::Bunching;
use theta_preflop::compat::Compat;
use theta_preflop::hands::class_index;
use theta_preflop::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};

/// Chips to the engine's units (hundredths of a chip).
fn chips(x: f64) -> i64 {
    (x * 100.0).round() as i64
}

/// `stacks` in big blinds of 100 chips; blinds 100/50 and an ante of `ante` chips from every player.
fn setup(stacks: &[f64], ante: f64) -> HandSetup {
    HandSetup::new(stacks.iter().map(|s| chips(s * 100.0)).collect(), chips(100.0), chips(50.0), chips(ante)).with_compat(Compat::Fixed)
}

fn solver(setup: HandSetup, bunching: Bunching, iterations: usize) -> Solver {
    let mut s = Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
    s.set_bunching(bunching).unwrap();
    s.iterate(iterations).unwrap();
    s
}

fn strategy_bits(s: &Solver) -> Vec<u64> {
    s.nodes.iter().filter_map(|n| n.decision()).flat_map(|d| d.strategy.iter().flatten().map(|x| x.to_bits())).collect()
}

/// The child of a decision reached by its `i`-th action.
fn child(s: &Solver, node: usize, i: usize) -> usize {
    s.nodes[node].decision().expect("a decision").children[i]
}

/// Heads-up nobody folds before a showdown: the bunching effect changes nothing, to the last bit.
#[test]
fn heads_up_is_unchanged() {
    let plain = solver(setup(&[12.0, 12.0], 0.0), Bunching::None, 150);
    let folded = solver(setup(&[12.0, 12.0], 0.0), Bunching::Folded, 150);
    assert_eq!(strategy_bits(&plain), strategy_bits(&folded));
    for p in 0..2 {
        assert_eq!(plain.ev(p).unwrap().to_bits(), folded.ev(p).unwrap().to_bits());
    }
}

/// Three-handed, the button folds first. The big blind facing the small blind's jam meets a small blind
/// whose button folded weak hands: small pairs call for less than without the bunching effect (overcards
/// come more often), aces for more. The solve still converges.
#[test]
fn three_handed_bb_vs_sb_jam() {
    let spot = setup(&[15.0, 15.0, 15.0], 12.5);
    let plain = solver(spot.clone(), Bunching::None, 600);
    let folded = solver(spot, Bunching::Folded, 600);
    assert_eq!(folded.bunching(), Bunching::Folded);
    // Root: BTN; its fold leads to the SB; the SB's jam to the BB; the BB's call to the showdown.
    let sb = child(&folded, 0, 0);
    let bb = child(&folded, sb, 1);
    let call = child(&folded, bb, 1);
    assert!(matches!(folded.nodes[call].kind, NodeKind::End(_)));
    let fold = child(&folded, bb, 0);
    let edge = |s: &Solver, class: &str| {
        let c = class_index(class).unwrap();
        s.hand_evs_at(call, 2).unwrap()[c] - s.hand_evs_at(fold, 2).unwrap()[c]
    };
    // The SB's jam range differs between the two solves too; compare the call's edge in each.
    for small in ["22", "33", "44"] {
        assert!(edge(&folded, small) < edge(&plain, small), "{small}: {} vs {}", edge(&folded, small), edge(&plain, small));
    }
    for ace in ["AA", "A2o"] {
        assert!(edge(&folded, ace) > edge(&plain, ace), "{ace}: {} vs {}", edge(&folded, ace), edge(&plain, ace));
    }
    // Converged: nobody gains more than 0.5 % of a big blind by deviating.
    for p in 0..3 {
        let x = folded.exploitability(p).unwrap();
        assert!(x < 0.5, "player {p} exploitable by {x} chips");
    }
}

/// Turning the bunching effect off again gives the plain engine's numbers for the same strategies.
#[test]
fn off_again_is_plain() {
    let spot = setup(&[10.0, 10.0, 10.0, 10.0], 10.0);
    let mut s = solver(spot, Bunching::Folded, 80);
    let strategies: Vec<Vec<Vec<f64>>> = s.nodes.iter().filter_map(|n| n.decision()).map(|d| d.strategy.clone()).collect();
    s.set_bunching(Bunching::None).unwrap();
    // A plain solver driven to the same strategies by locking every action.
    let mut plain = Solver::new(s.setup.clone(), EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
    let decisions: Vec<usize> = (0..plain.nodes.len()).filter(|&i| plain.nodes[i].decision().is_some()).collect();
    for (&node, strategy) in decisions.iter().zip(&strategies) {
        for (action, freq) in strategy.iter().enumerate().skip(1) {
            plain.lock(node, action, freq).unwrap();
        }
    }
    for p in 0..4 {
        let (a, b) = (s.ev(p).unwrap(), plain.ev(p).unwrap());
        assert!((a - b).abs() < 1e-6 * (1.0 + a.abs()), "player {p}: {a} vs {b}");
    }
}

/// Tournament payouts (ICM): the bunching effect works the same way, because it changes who meets whom and
/// the board, not how chips turn into prize money. Four left, three paid (50/30/20), 10bb each, 12.5-chip ante
/// from every player (from the stack). The big blind facing the small blind's jam after two folds: small
/// pairs gain less from calling than without the bunching effect, aces more. The solve still converges.
#[test]
fn icm_bubble_bb_vs_sb_jam() {
    let run = |bunching| {
        let model = EquityModel::Icm { payouts: vec![50.0, 30.0, 20.0], bounty: None };
        let mut s = Solver::new(setup(&[10.0, 10.0, 10.0, 10.0], 12.5), model, 3, AlgorithmKind::FictitiousPlay).unwrap();
        s.set_bunching(bunching).unwrap();
        s.iterate(600).unwrap();
        s
    };
    let plain = run(Bunching::None);
    let folded = run(Bunching::Folded);
    // Root: UTG; fold → BTN; fold → SB; jam → BB.
    let btn = child(&folded, 0, 0);
    let sb = child(&folded, btn, 0);
    let bb = child(&folded, sb, 1);
    let call = child(&folded, bb, 1);
    let fold = child(&folded, bb, 0);
    let edge = |s: &Solver, class: &str| {
        let c = class_index(class).unwrap();
        s.hand_evs_at(call, 3).unwrap()[c] - s.hand_evs_at(fold, 3).unwrap()[c]
    };
    for small in ["22", "33"] {
        assert!(edge(&folded, small) < edge(&plain, small), "{small}: {} vs {}", edge(&folded, small), edge(&plain, small));
    }
    assert!(edge(&folded, "AA") > edge(&plain, "AA"), "AA: {} vs {}", edge(&folded, "AA"), edge(&plain, "AA"));
    for p in 0..4 {
        let x = folded.exploitability(p).unwrap();
        assert!(x.is_finite() && x < 0.5, "player {p} exploitable by {x}");
    }
}
