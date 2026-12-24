//! What the random search of 2026-12-24 found (`results/preflop_fuzz_2026-12-24/README.md`), each at its smallest hand.
//! Every test failed before its fix. Blinds 0.5 / 1, stacks in big blinds, no ante unless said.

use theta_preflop::betting::{Action, ActionKind, HandSetup, Straddle};
use theta_preflop::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};
use theta_preflop::tree::{CheckNode, CheckRules, SimpleRules, TreeRules};

const BB: i64 = 10_000;

fn hand(stacks: &[f64]) -> HandSetup {
    HandSetup::new(stacks.iter().map(|s| (s * BB as f64) as i64).collect(), BB, BB / 2, 0)
}

fn solver(setup: HandSetup, rules: &TreeRules, check: CheckNode) -> Solver {
    let model = EquityModel::ChipEv { rake: None };
    Solver::with_rules(setup, model, 3, AlgorithmKind::FictitiousPlay, rules, CheckRules::preflop(check)).unwrap()
}

fn actions(s: &Solver, node: usize) -> Vec<Action> {
    s.nodes[node].decision().unwrap().children.iter().map(|&c| s.nodes[c].edge[0]).collect()
}

/// Three stacks of one big blind go all-in in front of the big blind, who has nothing to pay: they were made to fold,
/// the pot being full with three. The third short stack folds instead, as with calls that are not all-in.
#[test]
fn a_free_check_is_never_taken_away() {
    let s = solver(hand(&[1.0, 1.0, 1.0, 10.0]), &TreeRules::PushFold, CheckNode::CheckDown);
    for (i, node) in s.nodes.iter().enumerate() {
        let Some(d) = node.decision() else { continue };
        if d.actor == 3 && !node.path.iter().any(|a| a.kind == ActionKind::Raise) {
            assert!(actions(&s, i).iter().any(|a| a.kind == ActionKind::Check), "{}: {:?}", node.path_string(), actions(&s, i));
        }
    }
    assert!(s.nodes.iter().all(|n| n.path_string() != "[C100, C100, C50]"), "four players in a pot of three");
}

/// A straddler all-in for less than the big blind, and a big blind who gives up beside the check: the rest of the hand
/// is checked down, and the all-in player was folded out of it.
#[test]
fn a_short_straddler_stays_in_a_pot_checked_down() {
    let mut setup = hand(&[0.5, 10.0, 10.0, 10.0]);
    setup.straddle = Straddle::Single;
    let rules = TreeRules::Simple(SimpleRules { sb_complete: true, ..Default::default() });
    let s = solver(setup, &rules, CheckNode::CheckDown);
    for node in &s.nodes {
        assert!(!node.path.iter().any(|a| a.player == 0 && a.kind == ActionKind::Fold), "{}", node.path_string());
    }
}

/// Behind a button straddle of a short stack everyone still in has less than the big blind: a "raise" to their stack
/// (half a big blind) was offered over the big blind's bet, and took chips back.
#[test]
fn no_raise_below_the_bet() {
    let mut setup = hand(&[0.5, 0.5, 10.0, 10.0]);
    setup.straddle = Straddle::Button;
    let s = solver(setup, &TreeRules::PushFold, CheckNode::Plain);
    for (i, node) in s.nodes.iter().enumerate().filter(|(_, n)| n.decision().is_some()) {
        let mut top = BB;
        for a in node.path.iter().filter(|a| a.kind == ActionKind::Raise) {
            top = top.max(a.amount);
        }
        assert!(actions(&s, i).iter().all(|a| a.kind != ActionKind::Raise || a.amount > top), "{}: {:?}", node.path_string(), actions(&s, i));
    }
}

/// Check nodes `plain`: the big blind checks or jams behind a limp. The limp was valued against every hand of the big
/// blind instead of those that check. Two players left, so the values follow from the strategies alone.
#[test]
fn a_checked_pot_is_played_by_the_hands_that_check() {
    use theta_preflop::{compat::Compat, preflop};
    let rules = TreeRules::Simple(SimpleRules { sb_complete: true, ..Default::default() });
    let mut s = solver(hand(&[10.0, 10.0]), &rules, CheckNode::Plain);
    s.iterate(40).unwrap();
    let limped = s.nodes.iter().find(|n| n.path_string() == "[C50]").unwrap().decision().unwrap();
    let checked = limped.children[0];
    assert_eq!(s.nodes[checked].path_string(), "[C50, X]");
    let NodeKind::End(end) = &s.nodes[checked].kind else { panic!() };
    let checks = &limped.strategy[0];
    assert!(checks.iter().sum::<f64>() < 168.0, "some hands jam");
    let got = s.hand_evs_at(checked, 0).unwrap();
    for h in [0usize, 30, 90, 168] {
        let (mut v, mut w) = (0.0, 0.0);
        for (o, share) in checks.iter().enumerate() {
            let m = preflop::matchup(h, o, Compat::Fixed);
            for (k, f) in [m.tie, m.win, m.lose].into_iter().enumerate() {
                v += f * share * end.equity[0][k];
                w += f * share;
            }
        }
        assert!((got[h] - v / w).abs() < 1e-9, "class {h}: {} for {}", got[h], v / w);
    }
}

/// Blinds of the same size and check nodes `plain`: the solve stopped with "children outweigh the node".
#[test]
fn equal_blinds_with_plain_check_nodes() {
    for players in [2usize, 4] {
        let mut setup = hand(&vec![10.0; players]);
        setup.small_blind = BB;
        let mut s = solver(setup, &TreeRules::PushFold, CheckNode::Plain);
        // Before the first iteration too: the big blind jams into a small blind who then folds.
        assert!(s.exploitability(players - 1).unwrap() > if players == 2 { 99.0 } else { -1e-9 });
        s.iterate(60).unwrap();
        let sum: f64 = (0..players).map(|p| s.ev(p).unwrap()).sum();
        assert!((sum - 1_000.0 * players as f64).abs() < 1e-6, "{sum}");
        for p in 0..players {
            assert!(s.exploitability(p).unwrap() < 5.0);
        }
    }
}

/// A nodelock on the big blind's check behind a limp, set before the first iteration (the default of `nash`): the hands
/// were in the showdown twice.
#[test]
fn a_nodelock_on_a_check_before_the_first_iteration() {
    let rules = TreeRules::Simple(SimpleRules { sb_complete: true, ..Default::default() });
    for share in [0.0, 0.5, 1.0] {
        let mut s = solver(hand(&[10.0, 10.0]), &rules, CheckNode::CheckDown);
        let node = s.nodes.iter().position(|n| n.path_string() == "[C50]").unwrap();
        let check = actions(&s, node).iter().position(|a| a.kind == ActionKind::Check).unwrap();
        s.lock(node, check, &[share; 169]).unwrap();
        let end = s.nodes[node].decision().unwrap().children[check];
        let weight: f64 = s.hand_evs_of(end, 0, 0).unwrap().1.iter().sum();
        assert!((weight - share).abs() < 1e-6, "checked {share} of the time, in the showdown {weight}");
        s.iterate(5).unwrap();
        assert!((s.ev(0).unwrap() + s.ev(1).unwrap() - 2_000.0).abs() < 1e-6);
    }
}

/// A nodelocked action played 0 % of the time that no hand of the others meets has no value; it made the
/// exploitability "not a number", and `nash` refused to answer.
#[test]
fn an_unreached_nodelock_leaves_the_exploitability_a_number() {
    // Ante 1bb each: the big blind is all-in from it, the small blind posts nothing.
    let mut setup = hand(&[10.0, 10.0, 1.0]);
    (setup.ante, setup.small_blind) = (BB, 0);
    let mut s = solver(setup, &TreeRules::PushFold, CheckNode::Plain);
    let every_third: Vec<f64> = (0..169).map(|h| f64::from(u8::from(h % 3 == 0))).collect();
    let mine: Vec<usize> = (0..s.nodes.len()).filter(|&i| s.nodes[i].decision().is_some_and(|d| d.actor == 1)).collect();
    s.lock(mine[0], 1, &every_third).unwrap();
    s.lock(mine[1], 0, &[1.0; 169]).unwrap();
    for p in 0..3 {
        assert!(s.exploitability(p).unwrap().is_finite(), "seat {p}");
    }
}

/// Equal blinds, 10bb against a big blind with a hundredth of a chip behind, CFR+: the rounding of a node's running
/// sums passed 1e-12 and the solve was given up ("end node frequency .. does not match outcomes").
#[test]
fn a_long_solve_survives_rounding() {
    let mut setup = hand(&[10.0, 1.0001]);
    setup.small_blind = BB;
    let model = EquityModel::ChipEv { rake: None };
    let mut s = Solver::with_rules(setup, model, 3, AlgorithmKind::CfrPlus { seed: 1 }, &TreeRules::PushFold, CheckRules::preflop(CheckNode::Fold)).unwrap();
    s.iterate(3_000).unwrap();
    assert!((s.ev(0).unwrap() + s.ev(1).unwrap() - 1_100.01).abs() < 1e-6);
}

/// Found by the review: with raise sizes and the bunching effect (both defaults of ordinary use) the solve was given up at a
/// node reached once in 100,000 hands ("children outweigh the node: 0.0000051 > 0.0000034"), as 18 of 240 random raise trees
/// were. Five players, 18 to 51bb, a big blind ante of 1bb, blind first.
#[test]
fn rare_nodes_with_the_bunching_effect_do_not_end_the_solve() {
    use theta_preflop::betting::AnteType;
    use theta_preflop::bunching::Bunching;
    use theta_preflop::tree::Sizings;
    let mut setup = hand(&[30.0, 18.0, 51.0, 24.0, 39.0]);
    (setup.ante, setup.ante_type) = (BB, AnteType::BigBlindBlindFirst);
    let rules = TreeRules::Simple(SimpleRules {
        sizes: ["2.2bb", "3x"].iter().map(|x| Some(Sizings::parse(x).unwrap())).collect(),
        flats: vec![1, 1],
        sb_complete: true,
        ..Default::default()
    });
    let model = EquityModel::ChipEv { rake: None };
    let mut s = Solver::with_rules(setup, model, 2, AlgorithmKind::FictitiousPlay, &rules, CheckRules::app(false)).unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    s.iterate(40).unwrap();
    let sum: f64 = (0..5).map(|p| s.ev(p).unwrap()).sum();
    assert!((sum - 16_200.0).abs() < 1.0, "{sum}");
}
