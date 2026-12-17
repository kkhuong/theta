//! Two bugs of HRC's Pio export (README "HRC bugs fixed"), fixed unless HRC mode is on:
//! - from a decision where the player may check, HRC follows the fold its trees offer beside
//!   the check, which leaves one player, so a limped or checked pot is refused there;
//! - a raked hand is exported with unraked values ("chip EV without rake") of final stacks from
//!   which the rake was taken all the same.
//!
//! Both modes in one test: the mode is the hand's (`HandSetup::compat`), not the process's.

use theta_preflop::betting::{ActionKind, HandSetup, Rake, RakeType};
use theta_preflop::compat::Compat;
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::spot::{export, export_node, NOT_EXPORTABLE};
use theta_preflop::tree::{CheckRules, GeneralRules, TreeRules};

fn limped(model: EquityModel, compat: Compat) -> Solver {
    // 30 big blinds each; the small blind may limp and the big blind check.
    let setup = HandSetup::new(vec![300_000, 300_000], 10_000, 5_000, 0).with_compat(compat);
    let rules = TreeRules::General(GeneralRules::default());
    let mut solver = Solver::with_rules(setup, model, 2, AlgorithmKind::FictitiousPlay, &rules, CheckRules::default()).unwrap();
    solver.iterate(30).unwrap();
    solver
}

#[test]
fn pio_export() {
    let solver = limped(EquityModel::ChipEv { rake: None }, Compat::Hrc);
    let limp = solver.nodes[0].decision().unwrap().children[1];
    assert_eq!(solver.nodes[limp].path_string(), "[C50]");
    let checked = (0..solver.nodes.len())
        .find(|&i| {
            let path = &solver.nodes[i].path;
            path.len() == 2 && path[0].kind == ActionKind::Call && path[1].kind == ActionKind::Check
        })
        .unwrap();
    let rake = Rake { fraction: 0.05, cap: 300_000, kind: RakeType::Full };
    let raked = limped(EquityModel::ChipEv { rake: Some(rake) }, Compat::Hrc);

    // HRC mode.
    assert_eq!(export_node(&solver, limp).unwrap_err(), NOT_EXPORTABLE);
    let spot = export(&raked, checked).unwrap();
    assert_eq!(spot.replaced_model, Some("chip EV without rake"));
    // Raked stacks: at a showdown of the limped pot 5% of it is gone.
    assert!(spot.utilities.iter().any(|u| u.stacks[0] + u.stacks[1] < 600_000));

    // Fixed: the same hands solved in fixed mode.
    let solver = limped(EquityModel::ChipEv { rake: None }, Compat::Fixed);
    let raked = limped(EquityModel::ChipEv { rake: Some(rake) }, Compat::Fixed);
    assert_eq!(solver.nodes[limp].path_string(), "[C50]");
    assert_eq!(solver.nodes[checked].path_string(), "[C50, X]");
    // The limp leads to the big blind's check, and that pot is exported.
    assert_eq!(export_node(&solver, limp).unwrap(), checked);
    let spot = export(&solver, checked).unwrap();
    assert_eq!(spot.pot, 20_000);
    assert_eq!([spot.players[0].seat, spot.players[1].seat], [1, 0]);
    // A raked hand: unraked stacks with their unraked values, as the model named says.
    let spot = export(&raked, checked).unwrap();
    assert_eq!(spot.replaced_model, Some("chip EV without rake"));
    for u in &spot.utilities {
        assert_eq!(u.stacks[0] + u.stacks[1], 600_000);
        for i in 0..2 {
            assert!((u.equity[i] - u.stacks[i] as f64 / 100.0).abs() < 1e-9);
        }
    }
    // The same utilities as for the hand without rake.
    let unraked = export(&solver, checked).unwrap();
    assert_eq!(spot.utilities, unraked.utilities);
}
