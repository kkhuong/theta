//! HRC mode is an explicit option of each solve (refactor phase 6), not process state: the same hands solved
//! in HRC mode and in fixed (theta) mode in ONE process, one after the other and both at the same time on two
//! threads, each with its own behaviour, whatever the process-wide mode says.
//!
//! - `mtt_icm_120_others` (MTT ICM, 120 players at other tables, method `auto`): HRC mode keeps HRC's
//!   approximation, fixed mode uses DE-ICM, so the end equities and EVs differ;
//! - `3way_bb_ante_cfr`: the three-way equity table (HRC's numbers or theta's own, one unit in the last place
//!   apart in 42 % of the entries);
//! - a heads-up push / fold hand with full rake: HRC mode rakes the uncalled shove, fixed mode only the
//!   matched blinds.
//! The HRC-mode solves of the fixtures are HRC's recorded results (`fixtures/*.json`).
//!
//! Before phase 6 the mode was one process-wide setting read inside the engine, and none of this could run in
//! one process. One test function: it sets the process-wide mode on purpose, to show it is not read.

mod common;

use common::{check_rules, close, fixture, floats, hand_for, ints, tree_rules};
use theta_preflop::compat::{self, Compat};
use theta_preflop::betting::{HandSetup, Rake, RakeType};
use theta_preflop::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};

fn solve(name: &str, mode: Compat) -> Solver {
    let input = &fixture(name)["input"];
    let (setup, model) = hand_for(input);
    let algorithm = if input["algo"] == "cfr" {
        AlgorithmKind::CfrPlus { seed: input["seed"].as_u64().unwrap() }
    } else {
        AlgorithmKind::FictitiousPlay
    };
    let mut solver =
        Solver::with_rules(setup.with_compat(mode), model, 3, algorithm, &tree_rules(input), check_rules(input)).unwrap();
    solver.iterate(input["iterations"].as_u64().unwrap() as usize).unwrap();
    solver
}

/// Every number of a solve, as bits: strategies, end stacks and equities, EVs and exploitability.
fn bits(solver: &Solver) -> Vec<u64> {
    let mut out = Vec::new();
    for node in &solver.nodes {
        match &node.kind {
            NodeKind::Decision(d) => out.extend(d.strategy.iter().flatten().map(|x| x.to_bits())),
            NodeKind::End(end) => {
                out.extend(end.states.iter().flat_map(|s| s.stacks.iter().map(|&x| x as u64)));
                out.extend(end.equity.iter().flatten().map(|x| x.to_bits()));
            }
        }
    }
    for p in 0..solver.setup.players() {
        out.push(solver.ev(p).unwrap().to_bits());
        out.push(solver.exploitability(p).unwrap().to_bits());
    }
    out
}

/// The solve is HRC's recorded one: final stacks of every end, EVs and exploitability.
fn is_hrcs(name: &str, solver: &Solver) -> bool {
    let expected = fixture(name);
    let nodes = expected["nodes"].as_array().unwrap();
    let ends_match = solver.nodes.iter().zip(nodes).all(|(node, want)| match &node.kind {
        NodeKind::End(end) => end.states.iter().zip(want["stacks"].as_array().unwrap()).all(|(s, w)| s.stacks == ints(w)),
        NodeKind::Decision(_) => true,
    });
    let evs = (0..solver.setup.players()).all(|p| {
        close(solver.ev(p).unwrap(), floats(&expected["ev"])[p]) && close(solver.exploitability(p).unwrap(), floats(&expected["exploit"])[p])
    });
    solver.nodes.len() == nodes.len() && ends_match && evs
}

#[test]
fn hrc_and_fixed_mode_in_one_process() {
    let process = compat::mode();
    for name in ["mtt_icm_120_others", "3way_bb_ante_cfr"] {
        // One after the other, the process-wide mode set against each solve's own.
        compat::set(Compat::Fixed);
        let hrc = solve(name, Compat::Hrc);
        compat::set(Compat::Hrc);
        let fixed = solve(name, Compat::Fixed);
        assert_eq!(hrc.setup.compat, Compat::Hrc);
        assert_eq!(fixed.setup.compat, Compat::Fixed);

        // Each has its own behaviour: HRC mode is HRC's result, fixed mode differs from it.
        assert!(is_hrcs(name, &hrc), "{name}: the HRC-mode solve is HRC's recorded result");
        assert_ne!(bits(&hrc), bits(&fixed), "{name}: fixed mode differs from HRC mode");

        // Both at the same time on two threads: the same bits as one after the other.
        let (again_hrc, again_fixed) = std::thread::scope(|s| {
            let a = s.spawn(|| solve(name, Compat::Hrc));
            let b = s.spawn(|| solve(name, Compat::Fixed));
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_eq!(bits(&again_hrc), bits(&hrc), "{name}: HRC mode beside a fixed solve");
        assert_eq!(bits(&again_fixed), bits(&fixed), "{name}: fixed mode beside an HRC solve");
    }

    // A raked push / fold hand, both modes at once on two threads.
    let raked = |mode: Compat| {
        let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0).with_compat(mode);
        let rake = Rake { fraction: 0.05, cap: 300_000, kind: RakeType::Full };
        let mut solver = Solver::new(setup, EquityModel::ChipEv { rake: Some(rake) }, 2, AlgorithmKind::FictitiousPlay).unwrap();
        solver.iterate(50).unwrap();
        solver
    };
    let (hrc, fixed) = std::thread::scope(|s| {
        let a = s.spawn(|| raked(Compat::Hrc));
        let b = s.spawn(|| raked(Compat::Fixed));
        (a.join().unwrap(), b.join().unwrap())
    });
    let fold_to_shove = |s: &Solver| {
        s.nodes
            .iter()
            .find_map(|n| match &n.kind {
                NodeKind::End(e) if n.path.len() == 2 && n.path_string().ends_with(", F]") => Some(e.states[0].stacks.iter().sum::<i64>()),
                _ => None,
            })
            .expect("a fold to the shove")
    };
    // Fixed: only the matched blinds (2 x 10,000) are raked, 5 %; HRC: the whole shove too.
    assert_eq!(fold_to_shove(&fixed), 199_000, "fixed: no rake on the chips nobody called");
    assert!(fold_to_shove(&hrc) < 199_000, "HRC rakes the uncalled shove");
    assert_ne!(bits(&hrc), bits(&fixed));
    compat::set(process);
}
