//! Replays the hands in `re/harness/fixtures/` and checks the solver against
//! what HRC's own engine produced for them (see `re/harness/compare.py`).
//!
//! On the machine the fixtures were made on the port is bit-identical to HRC.
//! The tolerance leaves room for a different `ln` in another libm.
//!
//! A recording with `differs_from_hrc` is theta's own: HRC does otherwise there, by the entries of docs/reference/hrc-differences.md
//! it names. All others are HRC's.

mod common;

use common::{check_rules, close, fixture, floats, hand_for, ints, tree_rules};
use theta_preflop::compat::Compat;
use theta_preflop::betting::{format_path, HandSetup};
use theta_preflop::nash::{AlgorithmKind, EndKind, EquityModel, NodeKind, Solver};
use theta_preflop::preflop3;
use serde_json::Value;

fn solver_for(input: &Value) -> Solver {
    let (setup, model) = hand_for(input);
    let algorithm = if input["algo"] == "cfr" {
        AlgorithmKind::CfrPlus { seed: input["seed"].as_u64().unwrap() }
    } else {
        AlgorithmKind::FictitiousPlay
    };
    let mut solver = Solver::with_rules(setup, model, 3, algorithm, &tree_rules(input), check_rules(input)).unwrap();
    if let Some(locks) = input.get("locks").and_then(Value::as_array) {
        solver.iterate(input["lockAfter"].as_u64().unwrap_or(0) as usize).unwrap();
        let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
        for lock in locks {
            let range = theta_preflop::range::parse_range(lock["range"].as_str().unwrap(), Compat::Fixed).unwrap();
            let target: Vec<f64> = range.iter().map(|&x| x as f64).collect();
            let node = decisions[lock["node"].as_u64().unwrap() as usize];
            solver.lock(node, lock["action"].as_u64().unwrap() as usize, &target).unwrap();
        }
        solver.restart();
    }
    solver
}

fn check(name: &str) {
    let expected = fixture(name);
    let needs_table = expected["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| matches!(n["type"].as_str(), Some("ShowdownEndNode3Way" | "ShowdownEndNode2WayPlusFolded" | "FoldedEndNode3Way")))
        || expected["input"]["eqmodel"]["id"] == "fgs";
    if needs_table && preflop3::table(Compat::Fixed).is_err() {
        eprintln!("{name}: 3wh.dat not available; skipping");
        return;
    }
    let input = &expected["input"];
    let mut solver = solver_for(input);
    solver.iterate(input["iterations"].as_u64().unwrap() as usize).unwrap();

    let nodes = expected["nodes"].as_array().unwrap();
    assert_eq!(solver.nodes.len(), nodes.len(), "{name}: node count");
    for (node, want) in solver.nodes.iter().zip(nodes) {
        let path = node.path_string();
        assert_eq!(path, want["path"].as_str().unwrap(), "{name}: path");
        match &node.kind {
            NodeKind::Decision(d) => {
                assert_eq!(want["type"], "NashDecisionNode", "{name} {path}");
                assert_eq!(d.actor as i64, want["player"].as_i64().unwrap(), "{name} {path}: actor");
                let actions: Vec<String> = d.children.iter().map(|&c| format_path(&solver.nodes[c].edge)).collect();
                let wanted: Vec<&str> = want["actions"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
                assert_eq!(actions, wanted, "{name} {path}: actions");
                for (i, row) in want["strategy"].as_array().unwrap().iter().enumerate() {
                    for (class, w) in floats(row).into_iter().enumerate() {
                        assert!(close(d.strategy[i][class], w), "{name} {path}: action {i} class {class}: {} vs {w}", d.strategy[i][class]);
                    }
                }
            }
            NodeKind::End(end) => {
                let kind = match (end.kind, want["type"].as_str().unwrap()) {
                    (EndKind::Uncontested, "UncontestedEndNode") => true,
                    (EndKind::UncontestedPair, "FoldedEndNode2Way") => true,
                    (EndKind::UncontestedTriple, "FoldedEndNode3Way") => true,
                    (EndKind::Showdown2, "ShowdownEndNode2Way" | "ShowdownEndNode2WayPlusFolded") => true,
                    (EndKind::Showdown3, "ShowdownEndNode3Way") => true,
                    _ => false,
                };
                assert!(kind, "{name} {path}: {:?} vs {}", end.kind, want["type"]);
                let players: Vec<i64> = node.players.iter().map(|&p| p as i64).collect();
                assert_eq!(players, ints(&want["players"]), "{name} {path}: players");
                for (state, w) in end.states.iter().zip(want["stacks"].as_array().unwrap()) {
                    assert_eq!(state.stacks, ints(w), "{name} {path}: final stacks");
                }
                for (row, w) in end.equity.iter().zip(want["equity"].as_array().unwrap()) {
                    for (a, b) in row.iter().zip(floats(w)) {
                        assert!(close(*a, b), "{name} {path}: end equity {a} vs {b}");
                    }
                }
            }
        }
    }

    assert_eq!(solver.end_state_count() as u64, expected["end_states"].as_u64().unwrap(), "{name}: end states");
    let players = solver.setup.players();
    for (p, w) in floats(&expected["start_equity"]).into_iter().enumerate() {
        assert!(close(solver.start_equity().unwrap()[p], w), "{name}: start equity of {p}");
    }
    for p in 0..players {
        let (ev, exploit) = (solver.ev(p).unwrap(), solver.exploitability(p).unwrap());
        let (want_ev, want_exploit) = (floats(&expected["ev"])[p], floats(&expected["exploit"])[p]);
        assert!(close(ev, want_ev), "{name}: ev of {p}: {ev} vs {want_ev}");
        assert!(close(exploit, want_exploit), "{name}: exploitability of {p}: {exploit} vs {want_exploit}");
    }
}

/// Every recording of theta's own says why it is not HRC's, by an entry of the list of differences.
#[test]
fn own_recordings_name_a_known_difference() {
    let theta = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let known = std::fs::read_to_string(format!("{theta}/docs/reference/hrc-differences.md")).unwrap();
    let mut own = 0;
    for file in std::fs::read_dir(format!("{theta}/fixtures")).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "json")) {
        let recording: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let Some(why) = recording.get("differs_from_hrc") else { continue };
        own += 1;
        for entry in why.as_array().unwrap() {
            assert!(known.contains(&format!("- **{}", entry.as_str().unwrap())), "{}: {entry} is not in the list", file.display());
        }
    }
    assert!(own > 0);
}

#[test]
fn heads_up_chip_ev() {
    check("hu_10bb_chipev");
}

#[test]
fn heads_up_raked() {
    check("hu_raked_nfnd");
}

#[test]
fn heads_up_equal_blinds_check_or_raise() {
    check("hu_equal_blinds");
}

#[test]
fn three_way_icm() {
    check("3way_icm_50_30_20");
}

#[test]
fn three_way_big_blind_ante_cfr_plus() {
    check("3way_bb_ante_cfr");
}

#[test]
fn three_way_big_blind_all_in_for_the_ante() {
    check("3way_bb_allin_for_ante");
}

#[test]
fn four_handed_icm_with_antes() {
    check("4max_icm_antes");
}

#[test]
fn knockout_bounties() {
    check("3way_knockout");
}

#[test]
fn progressive_bounties() {
    check("4max_pko");
}

#[test]
fn double_straddle() {
    check("5max_double_straddle");
}

#[test]
fn mtt_icm() {
    check("mtt_icm_20_others");
    check("mtt_icm_pko");
}

#[test]
fn mtt_icm_large_field_approximation() {
    check("mtt_icm_120_others");
}

#[test]
fn future_game_simulation() {
    check("fgs_depth1");
    check("fgs_depth3_next_level");
    check("fgs_knockout_all_in_blinds");
}

#[test]
fn locked_ranges() {
    check("3way_locked_ranges");
}

#[test]
fn raise_and_call_trees() {
    check("tree_hu_simple_limp_raise");
    check("tree_3way_general_icm");
}

/// A locked range stays as given and the opponent exploits it.
#[test]
fn check_node_policies() {
    // HRC's hand setup offers a fold that ends the hand; the plain fold is its fourth policy.
    check("tree_hu_limp_check_down");
    check("hu_equal_blinds_plain_fold");
}

#[test]
fn locking_fixes_a_range() {
    let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
    let mut solver = Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
    solver.iterate(100).unwrap();
    let free = solver.ev(1).unwrap();
    // The small blind is made to shove every hand.
    solver.lock(0, 1, &[1.0; 169]).unwrap();
    solver.restart();
    solver.iterate(200).unwrap();
    let d = solver.nodes[0].decision().unwrap();
    assert!(d.strategy[1].iter().all(|&x| x == 1.0) && d.strategy[0].iter().all(|&x| x == 0.0));
    assert!(solver.ev(1).unwrap() > free + 5.0, "the big blind gains from the forced shoves");
    // Exploitability treats a locked action as given, as in HRC.
    assert!(solver.exploitability(0).unwrap().abs() < 1e-9);
    assert!(solver.exploitability(1).unwrap() < 1e-2);
    assert!(solver.lock(0, 5, &[1.0; 169]).is_err());
    assert!(solver.lock(1, 0, &[2.0; 169]).is_err());
    solver.unlock(0, 1).unwrap();
    solver.restart();
    solver.iterate(300).unwrap();
    assert!((solver.ev(1).unwrap() - free).abs() < 0.5, "unlocked, the solver returns to the equilibrium");
}

/// The solution should be an equilibrium by its own measure, and the game zero-sum.
#[test]
fn heads_up_converges() {
    let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
    let mut solver = Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
    solver.iterate(300).unwrap();
    let (sb, bb) = (solver.ev(0).unwrap(), solver.ev(1).unwrap());
    assert!((sb + bb - 2000.0).abs() < 1e-9);
    assert!(sb < 1000.0, "the small blind loses a little at 10 big blinds: {sb}");
    for p in 0..2 {
        let exploit = solver.exploitability(p).unwrap();
        assert!((0.0..1e-3).contains(&exploit), "{exploit}");
    }
    // CFR+ reaches the same game value.
    let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
    let mut cfr = Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::CfrPlus { seed: 1 }).unwrap();
    cfr.iterate(500).unwrap();
    assert!((cfr.ev(0).unwrap() - sb).abs() < 0.05, "{} vs {sb}", cfr.ev(0).unwrap());
}

#[test]
fn rejects_hands_without_a_decision() {
    // Both players are all-in from the blinds.
    let setup = HandSetup::new(vec![2_000, 10_000], 10_000, 5_000, 0);
    assert!(Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).is_err());
}
