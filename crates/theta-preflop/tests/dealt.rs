//! The enumerated engine's values and action shares with the bunching effect, against hands dealt to every seat
//! (`common/deal.rs`). Until 2026-12-24 the calls after folds were counted with the folders' cards out of the deck and the folds
//! beside them without (`results/preflop_fold_bias_2026-12-24`): the last player folded too seldom.

use theta_preflop::betting::{ActionKind, AnteType, HandSetup};
use theta_preflop::bunching::Bunching;
use theta_preflop::compat::Compat;
use theta_preflop::nash::{AlgorithmKind, Decision, EquityModel, Solver};
use theta_preflop::tree::{CheckRules, SimpleRules, Sizings, TreeRules};

#[path = "common/deal.rs"]
mod deal;

/// Eight players, big blind ante 1bb from the stack, opens to 2.2bb or all-in, one limp or call, chip EV, 1bb = 100 chips.
fn eight_players() -> Solver {
    let stacks = [36, 29, 11, 21, 24, 11, 29, 18];
    let mut setup = HandSetup::new(
        stacks.iter().map(|s| s * 10_000).collect(),
        10_000,
        5_000,
        10_000,
    )
    .with_compat(Compat::Fixed);
    setup.ante_type = AnteType::BigBlindBlindFirst;
    let rules = TreeRules::Simple(SimpleRules {
        sizes: vec![Some(Sizings::parse("2.2bb").unwrap())],
        flats: vec![1, 1],
        sb_complete: true,
        ..Default::default()
    });
    let mut s = Solver::with_rules(
        setup,
        EquityModel::ChipEv { rake: None },
        2,
        AlgorithmKind::FictitiousPlay,
        &rules,
        CheckRules::app(false),
    )
    .unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    s.iterate(30).unwrap();
    s
}

/// Fixed seeds; margins of four standard errors, and for the model (folders independent of each other) 0.3bb per 100 hands in a
/// seat's value and 0.3 points in a share. Before the fix seats were up to 5bb per 100 hands off, calls 4 to 9 points too frequent and
/// the raiser's value there up to 0.4bb.
#[test]
fn values_and_folds_are_those_of_dealt_cards() {
    let s = eight_players();
    let (played, visits) = deal::play(&s, 1_500_000, 11);
    for p in 0..8 {
        let off = s.ev(p).unwrap() - played.mean[p];
        assert!(
            off.abs() < 0.3 + 4.0 * played.error[p],
            "seat {p}: {off} chips from dealt cards (error {})",
            played.error[p]
        );
    }
    // The four commonest decisions of a player who has put chips in, faces a raise, closes the hand and now folds, now calls.
    let mut last: Vec<usize> = (0..s.nodes.len())
        .filter(|&i| {
            let node = &s.nodes[i];
            let folds = node
                .path
                .iter()
                .filter(|a| a.kind == ActionKind::Fold)
                .count();
            let mixed = |d: &Decision| {
                (0.15..0.85)
                    .contains(&(f64::from(visits[d.children[0]]) / f64::from(visits[i].max(1))))
            };
            folds == 6
                && node.decision().is_some_and(|d| {
                    node.players.contains(&d.actor)
                        && s.nodes[d.children[0]].decision().is_none()
                        && mixed(d)
                })
        })
        .collect();
    last.sort_by_key(|&i| std::cmp::Reverse(visits[i]));
    for &i in &last[..4] {
        let (shares, values) =
            deal::dealt(&s, i, 60_000, i as u64).expect("the ranges can be dealt");
        let d = s.nodes[i].decision().unwrap();
        let path = s.nodes[i].path_string();
        for (c, &child) in d.children.iter().enumerate().skip(1) {
            let share = s.node_weight(child, 0).unwrap() / s.node_weight(i, 0).unwrap();
            let off = share - shares.mean[c];
            assert!(
                off.abs() < 0.003 + 4.0 * shares.error[c],
                "{path}, action {c}: {share} for {} dealt",
                shares.mean[c]
            );
        }
        for &p in &s.nodes[i].players {
            let off = s.node_ev(i, p).unwrap() - values.mean[p];
            assert!(
                off.abs() < 1.0 + 4.0 * values.error[p],
                "{path}, seat {p}: {off} chips off (error {})",
                values.error[p]
            );
        }
    }
}
