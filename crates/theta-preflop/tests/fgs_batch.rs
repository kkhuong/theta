//! Future Game Simulation's default order of work (breadth first, remembered thresholds, see
//! `theta_preflop::fgs::FgsMode`) against the classic one (`THETA_FGS=classic`): the equities of
//! every end of the tree and the solved strategies must agree to the last bit.

use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::fgs::{self, FgsMode, NextLevel};
use theta_preflop::nash::{AlgorithmKind, Bounty, EquityModel, NodeKind, Solver};

fn solve(setup: &HandSetup, model: &EquityModel, mode: FgsMode) -> (Vec<u64>, Vec<u64>) {
    let before = fgs::set_mode(Some(mode));
    let mut solver = Solver::new(setup.clone(), model.clone(), 3, AlgorithmKind::FictitiousPlay).unwrap();
    fgs::set_mode(before);
    let mut ends = Vec::new();
    for node in &solver.nodes {
        if let NodeKind::End(end) = &node.kind {
            ends.extend(end.equity.iter().flatten().map(|e| e.to_bits()));
        }
    }
    solver.iterate(60).unwrap();
    let mut strategy = Vec::new();
    for node in &solver.nodes {
        if let NodeKind::Decision(d) = &node.kind {
            strategy.extend(d.strategy.iter().flatten().map(|s| s.to_bits()));
        }
    }
    (ends, strategy)
}

fn same(name: &str, setup: HandSetup, model: EquityModel) {
    if theta_preflop::preflop3::table(theta_preflop::compat::mode()).is_err() {
        eprintln!("3wh.dat not available; skipping");
        return;
    }
    let classic = solve(&setup, &model, FgsMode::Classic);
    let batched = solve(&setup, &model, FgsMode::Batched);
    assert_eq!(classic.0.len(), batched.0.len(), "{name}: ends");
    let first = classic.0.iter().zip(&batched.0).position(|(a, b)| a != b);
    assert!(first.is_none(), "{name}: end equity {first:?} differs");
    assert!(classic.1 == batched.1, "{name}: strategies differ");
}

fn fgs(payouts: &[f64], depth: usize, bounty: Option<Bounty>, next_level: Option<NextLevel>) -> EquityModel {
    EquityModel::Fgs { payouts: payouts.to_vec(), bounty, depth, depth_3way: 1, next_level }
}

fn table(bbs: &[f64]) -> HandSetup {
    let mut setup = HandSetup::new(bbs.iter().map(|b| (b * 10_000.0) as i64).collect(), 10_000, 5_000, 10_000).with_compat(theta_preflop::compat::mode());
    setup.ante_type = AnteType::BigBlindAnteFirst;
    setup
}

const PAYOUTS: [f64; 9] = [50.0, 32.0, 22.0, 16.0, 12.5, 10.0, 8.0, 6.5, 5.0];

#[test]
fn three_and_four_players_deep() {
    same("3p depth 3", table(&[12.0, 7.5, 20.0]), fgs(&PAYOUTS[..3], 3, None, None));
    let mut setup = table(&[9.0, 14.0, 6.0, 21.0]);
    setup.moving_button = true;
    let mut model = fgs(&PAYOUTS[..3], 3, None, None);
    if let EquityModel::Fgs { depth_3way, .. } = &mut model {
        *depth_3way = 3;
    }
    same("4p depth 3, three-way pots followed, moving button", setup, model);
}

#[test]
fn five_and_six_players() {
    same("5p depth 2 regular ante", HandSetup::new(vec![150_000, 90_000, 230_000, 60_000, 120_000], 10_000, 5_000, 1_000).with_compat(theta_preflop::compat::mode()), fgs(&PAYOUTS[..4], 2, None, None));
    let mut setup = table(&[18.0, 12.5, 25.0, 14.0, 21.0, 16.5]);
    setup.skip_sb = true;
    same("6p depth 2 dead small blind, knockout", setup, fgs(&PAYOUTS[..6], 2, Some(Bounty::Knockout(4.0)), None));
    same(
        "6p depth 2 progressive",
        table(&[18.0, 12.5, 25.0, 14.0, 21.0, 16.5]),
        fgs(&PAYOUTS[..6], 2, Some(Bounty::Progressive { bounties: vec![3.0, 5.0, 2.0, 2.5, 4.0, 6.0], factor: 0.5 }), None),
    );
    same(
        "5p depth 3 next level",
        table(&[11.0, 7.0, 16.0, 9.0, 13.0]),
        fgs(&PAYOUTS[..5], 3, None, Some(NextLevel { at_depth: 2, big_blind: 15_000, small_blind: 7_500, ante: 15_000 })),
    );
}

#[test]
fn eight_and_nine_players() {
    same("9p depth 1", table(&[18.0, 11.5, 25.0, 14.0, 9.5, 21.0, 16.5, 12.0, 23.0]), fgs(&PAYOUTS, 1, None, None));
    same(
        "8p depth 1 next level at 1",
        table(&[18.0, 11.5, 25.0, 14.0, 9.5, 21.0, 16.5, 12.0]),
        fgs(&PAYOUTS[..8], 1, None, Some(NextLevel { at_depth: 1, big_blind: 12_000, small_blind: 6_000, ante: 12_000 })),
    );
    same("7p depth 2", table(&[18.0, 11.5, 25.0, 14.0, 9.5, 21.0, 16.5]), fgs(&PAYOUTS[..7], 2, None, None));
}

/// The start equity (the value of the stacks one hand on) is the same too.
#[test]
fn start_value() {
    if theta_preflop::preflop3::table(theta_preflop::compat::mode()).is_err() {
        return;
    }
    let setup = table(&[12.0, 7.5, 20.0, 9.0, 15.0]);
    let model = fgs(&PAYOUTS[..5], 3, None, None);
    let value = |mode| {
        let before = fgs::set_mode(Some(mode));
        let v = theta_preflop::nash::Valuation::new(model.clone(), &setup).unwrap();
        fgs::set_mode(before);
        v.start(&setup).unwrap().iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    };
    assert_eq!(value(FgsMode::Classic), value(FgsMode::Batched));
}

/// ICM, and MTT ICM by DE-ICM: the ends valued side by side (`Valuation::end_many`) are the ends valued one
/// at a time, to the last bit, with and without bounties.
#[test]
fn mtt_ends_side_by_side() {
    use theta_preflop::betting::{all_in_state, end_states_of};
    use theta_preflop::mtt_de::MttMethod;
    let setup = table(&[18.0, 11.5, 25.0, 14.0, 9.5, 21.0, 16.5, 12.0, 23.0]);
    let field: Vec<f64> = (0..140).map(|i| (8.0 + (i % 23) as f64) * 10_000.0).collect();
    let payouts: Vec<f64> = (0..149).map(|i| if i < 27 { 2_000.0 / (1.0 + 0.3 * i as f64) } else { 0.0 }).collect();
    let mut ends = Vec::new();
    for set in [vec![0], vec![2, 5], vec![1, 4], vec![3, 7, 8], vec![0, 4, 8]] {
        ends.extend(end_states_of(&all_in_state(&setup, &set), None, &[]));
    }
    for bounty in [None, Some(Bounty::Knockout(25.0)), Some(Bounty::Progressive { bounties: vec![9.0; 9], factor: 0.4 })] {
        let icm = EquityModel::Icm { payouts: payouts[..9].to_vec(), bounty: bounty.clone() };
        let valuation = theta_preflop::nash::Valuation::new(icm, &setup).unwrap();
        for (end, m) in ends.iter().zip(valuation.end_many(&setup, &ends)) {
            let one: Vec<u64> = valuation.end(&setup, end).unwrap().iter().map(|x| x.to_bits()).collect();
            assert_eq!(one, m.unwrap().iter().map(|x| x.to_bits()).collect::<Vec<_>>());
        }
        let model = EquityModel::MttIcm { payouts: payouts.clone(), other_stacks: field.clone(), bounty, other_bounty: 25.0, method: MttMethod::De };
        let valuation = theta_preflop::nash::Valuation::new(model, &setup).unwrap();
        let many = valuation.end_many(&setup, &ends);
        for (end, m) in ends.iter().zip(many) {
            let one: Vec<u64> = valuation.end(&setup, end).unwrap().iter().map(|x| x.to_bits()).collect();
            assert_eq!(one, m.unwrap().iter().map(|x| x.to_bits()).collect::<Vec<_>>());
        }
    }
}

mod common;

/// HRC's own FGS fixtures (`re/harness/fixtures/`): the default order of work gives the classic
/// one's bits, so they match HRC exactly where the classic one does.
#[test]
fn hrc_fixtures_same_bits() {
    for name in ["fgs_depth1", "fgs_depth3_next_level", "fgs_knockout_all_in_blinds"] {
        let input = &common::fixture(name)["input"];
        let (setup, model) = common::hand_for(input);
        same(name, setup, model);
    }
}

/// theta's own mode (the tests above run in HRC mode, .cargo/config.toml), where FGS seats the last two players and holds
/// all-in players in by rules HRC does not have: the button busts with a moving button in a hand further on, and stacks
/// that the ante or a blind puts all-in.
#[test]
fn own_mode_same_bits() {
    let own = |stacks: &[f64], moving: bool| {
        let mut setup = table(stacks).with_compat(theta_preflop::betting::Compat::Fixed);
        setup.moving_button = moving;
        setup
    };
    for moving in [false, true] {
        same(&format!("3p depth 3, moving {moving}"), own(&[3.0, 7.5, 20.0], moving), fgs(&PAYOUTS[..3], 3, None, None));
        same(&format!("4p depth 2, moving {moving}"), own(&[2.0, 3.0, 12.0, 9.0], moving), fgs(&PAYOUTS[..3], 2, None, None));
        let mut short = own(&[9.0, 0.4, 0.05, 6.0, 0.08], moving);
        (short.ante_type, short.ante) = (AnteType::Regular, 1_000);
        same(&format!("5p depth 2, all-in from the ante, moving {moving}"), short, fgs(&PAYOUTS[..3], 2, None, None));
    }
}
