//! The bunching effect's solver parts ([`crate::bunching`], [`Solver::set_bunching`]).

use super::*;
use crate::tree::GeneralRules;

fn evs(weight: f64) -> HandEvs {
    HandEvs {
        ev: vec![1.0; N],
        weight: vec![weight; N],
        kind: 3,
    }
}

/// HRC's strict check fails on any excess; the bunching effect's loose check allows a bounded one and still
/// fails past it, and on negative weights.
#[test]
fn loose_check_is_bounded() {
    let node = evs(1.0);
    let small = evs(1.1);
    let large = evs(1.6);
    let negative = evs(-0.1);
    let loose = Outweigh::of(Bunching::Folded);
    assert!(combine_for_other_player(&[&node, &small], Outweigh::Strict, "t").is_err());
    assert!(combine_for_other_player(&[&node, &small], loose, "t").is_ok());
    assert!(combine_for_other_player(&[&node, &large], loose, "t").is_err());
    assert!(combine_for_other_player(&[&negative, &small], loose, "t").is_err());
    assert!(combine_for_other_player(&[&node, &large], Outweigh::Off, "t").is_ok());
    assert_eq!(Outweigh::of(Bunching::None), Outweigh::Strict);
    // The totals: the same bounds.
    let w = |weight: f64| WeightedEv { ev: 1.0, weight };
    assert!(combine_totals(&[w(1.0), w(1.1)], Outweigh::Strict).is_err());
    assert!(combine_totals(&[w(1.0), w(1.1)], loose).is_ok());
    assert!(combine_totals(&[w(1.0), w(1.6)], loose).is_err());
    assert!(combine_totals(&[w(-0.1), w(0.05)], loose).is_err());
}

/// A three-handed tree with raises (General rules), 15bb each, no ante, chip EV.
fn raise_tree(bunching: Bunching) -> Solver {
    let setup = HandSetup::new(vec![150_000; 3], 10_000, 5_000, 0).with_compat(Compat::Fixed);
    let rules = TreeRules::General(GeneralRules::default());
    let mut s = Solver::with_rules(
        setup,
        EquityModel::ChipEv { rake: None },
        3,
        AlgorithmKind::FictitiousPlay,
        &rules,
        CheckRules::default(),
    )
    .unwrap();
    s.set_bunching(bunching).unwrap();
    s
}

/// Two-way showdowns after a third player put chips in and then folded: the bunching effect counts that player
/// as a folder whose range is the product of their actions on the way (the raise or call, then the fold), next
/// to the players who only folded.
#[test]
fn third_player_who_folded_is_a_folder() {
    let mut s = raise_tree(Bunching::Folded);
    s.iterate(40).unwrap();
    // The tables are refreshed before each iteration's update; refresh them for the strategies as they are now.
    s.refresh_bunching().unwrap();
    let mut checked = 0;
    for (index, node) in s.nodes.iter().enumerate() {
        let NodeKind::End(end) = &node.kind else {
            continue;
        };
        let Some(triple) = &end.triple else { continue };
        if end.kind != EndKind::Showdown2 {
            continue;
        }
        let third = *triple
            .players
            .iter()
            .find(|p| !node.players.contains(p))
            .expect("a third player");
        let b = end
            .bunch
            .as_ref()
            .unwrap_or_else(|| panic!("{}: no bunching", node.path_string()));
        let i = b
            .folders
            .iter()
            .position(|f| s.nodes[f.last().unwrap().0].decision().unwrap().actor == third)
            .unwrap_or_else(|| panic!("{}: the third player is not a folder", node.path_string()));
        let actions = &b.folders[i];
        assert!(
            actions.len() >= 2,
            "{}: the third player put chips in before folding",
            node.path_string()
        );
        // The range the table was built from: the product of the actions' frequencies (within the refresh tolerance).
        let mut want = vec![1.0; N];
        for &(d, child) in actions {
            let d = s.nodes[d].decision().unwrap();
            assert_eq!(d.actor, third);
            for (w, f) in want.iter_mut().zip(&d.strategy[child]) {
                *w *= f;
            }
        }
        let have = &b.folds[i];
        assert!(
            want.iter()
                .zip(have)
                .all(|(w, h)| (w - h).abs() <= 0.002 + 1e-12),
            "{}: folder range",
            node.path_string()
        );
        assert!(index > 0);
        checked += 1;
    }
    assert!(
        checked > 0,
        "the tree has two-way showdowns after a third player folded"
    );
    for p in 0..3 {
        let x = s.exploitability(p).unwrap();
        assert!(x.is_finite(), "player {p}: {x}");
    }
}

/// With the bunching effect on, a raise tree's totals (`Solver::ev`, exploitability) used HRC's strict check that
/// a decision's children do not outweigh it, which the bunched two-way showdowns' joint weights break by a few
/// per cent ("children outweigh the node: 0.0536 > 0.0519" on theta-batch-1222e): the totals now take the same
/// loose bound as the per-class weights.
#[test]
fn raise_tree_totals_with_bunching() {
    let mut s = raise_tree(Bunching::Folded);
    s.iterate(40).unwrap();
    for p in 0..3 {
        let ev = s.ev(p).unwrap();
        let x = s.exploitability(p).unwrap();
        assert!(ev.is_finite() && x.is_finite(), "player {p}: ev {ev}, exploitability {x}");
    }
}

/// With the bunching effect, a hand's totals (EV, exploitability) add the ends' joint weights, which need not
/// add up to the node's, as per class. Until 2026-12-23 the totals kept HRC's strict 1e-5 check: this solve (6-max
/// 25bb, 2.2bb / all-in, CFR+, BB ante 1bb posted first, from the stack, chip EV; the preflop GPU bench's nash6_cfr)
/// failed `ev` after 40 iterations with "children outweigh the node: 0.026295 > 0.025973" (1.2 % over), on the CPU.
#[test]
fn bunched_totals_allow_the_loose_excess() {
    use crate::tree::{SimpleRules, Sizings};
    let mut setup =
        HandSetup::new(vec![250_000; 6], 10_000, 5_000, 10_000).with_compat(Compat::Fixed);
    setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
    let rules = TreeRules::Simple(SimpleRules {
        sizes: vec![Some(Sizings::parse("2.2bb").unwrap()), None, None, None],
        ..SimpleRules::default()
    });
    let model = EquityModel::ChipEv { rake: None };
    let algorithm = AlgorithmKind::CfrPlus { seed: 1 };
    let mut s =
        Solver::with_rules(setup, model, 3, algorithm, &rules, CheckRules::app(false)).unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    s.iterate(40).unwrap();
    for p in 0..6 {
        let ev = s.ev(p).unwrap();
        assert!(ev.is_finite(), "player {p}: {ev}");
        assert!(s.exploitability(p).unwrap().is_finite());
    }
}
