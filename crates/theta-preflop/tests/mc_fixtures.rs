//! Replays Monte Carlo runs recorded from HRC (`re/harness/compare_mc.py
//! --save`): one thread, fixed generator state. The port deals the same
//! cards and makes the same updates, so everything must match. (Recordings of theta's own: tests/nash_fixtures.rs.)

mod common;
#[path = "common/abstraction_dump.rs"]
mod abstraction_dump;

use common::{check_rules, close, fixture, floats, hand_for, ints, is_named, tree_rules};
use theta_preflop::abstraction::Registry;
use theta_preflop::betting::{format_path, Position};
use theta_preflop::cards::Board;
use theta_preflop::mc::{mask_range, Buckets, ClassBuckets, McSolver, NodeKind, Rng, Sampling, Subtree};
use theta_preflop::tree::{BasicPostflop, CheckNode, CheckRules, GeneralPostflop, PostflopRules, PostflopSizings, TreeRules};
use serde_json::Value;

/// Postflop settings carry the names of HRC's scripts; each is a pair [2-way, multiway].
fn postflop_rules(input: &Value) -> PostflopRules {
    let Some(postflop) = input.get("postflop") else { return PostflopRules::Off };
    let s = &postflop["settings"];
    let numbers = |v: &Value| -> Vec<f64> { v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() };
    let lists = |key: &str, default: [Vec<f64>; 2]| match s.get(key) {
        Some(v) => [numbers(&v[0]), numbers(&v[1])],
        None => default,
    };
    let sizes = |key: &str, default: [Option<PostflopSizings>; 2]| match s.get(key) {
        Some(v) => [0, 1].map(|i| v[i].as_str().map(|t| PostflopSizings::parse(t).unwrap())),
        None => default,
    };
    let (mut basic, mut general) = (BasicPostflop::default(), GeneralPostflop::default());
    let common = if postflop["script"] == "basic" { &mut basic.common } else { &mut general.common };
    if let Some(v) = s.get("POSTFLOP_ADD_ALLIN_SPR") {
        common.add_allin_spr = [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()];
    }
    if let Some(v) = s.get("POSTFLOP_ALLOW_DONK") {
        common.allow_donk = [v[0].as_bool().unwrap(), v[1].as_bool().unwrap()];
    }
    if let Some(v) = s.get("POSTFLOP_ALLOW_DONK_PREV_AGGRESSION") {
        common.allow_donk_prev_aggression = [v[0].as_bool().unwrap(), v[1].as_bool().unwrap()];
    }
    if let Some(v) = s.get("POSTFLOP_FORCE_CHECKDOWN_AFTER") {
        common.force_checkdown_after = v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect();
    }
    if let Some(v) = s.get("POSTFLOP_MAX_BETS_PER_STREET") {
        common.max_bets_per_street = [v[0].as_i64().unwrap() as i32, v[1].as_i64().unwrap() as i32];
    }
    if postflop["script"] == "basic" {
        basic.geo = lists("POSTFLOP_GEO", basic.geo.clone());
        basic.flop_bet_pot = lists("POSTFLOP_ADD_FLOP_BET_POT", basic.flop_bet_pot.clone());
        basic.flop_raise_pot = lists("POSTFLOP_ADD_FLOP_RAISE_POT", basic.flop_raise_pot.clone());
        basic.flop_cbet_pot = lists("POSTFLOP_ADD_FLOP_CBET_POT", basic.flop_cbet_pot.clone());
        basic.flop_donk_pot = lists("POSTFLOP_ADD_FLOP_DONK_POT", basic.flop_donk_pot.clone());
        PostflopRules::Basic(basic)
    } else {
        general.flop_bet = sizes("POSTFLOP_FLOP_BET", general.flop_bet.clone());
        general.flop_raise = sizes("POSTFLOP_FLOP_RAISE", general.flop_raise.clone());
        general.flop_donk = sizes("POSTFLOP_FLOP_DONK", general.flop_donk.clone());
        general.turn_bet = sizes("POSTFLOP_TURN_BET", general.turn_bet.clone());
        general.turn_raise = sizes("POSTFLOP_TURN_RAISE", general.turn_raise.clone());
        general.turn_donk = sizes("POSTFLOP_TURN_DONK", general.turn_donk.clone());
        general.river_bet = sizes("POSTFLOP_RIVER_BET", general.river_bet.clone());
        general.river_raise = sizes("POSTFLOP_RIVER_RAISE", general.river_raise.clone());
        general.river_donk = sizes("POSTFLOP_RIVER_DONK", general.river_donk.clone());
        general.low_spr_bet = sizes("POSTFLOP_LOW_SPR_BET", general.low_spr_bet.clone());
        general.low_spr_raise = sizes("POSTFLOP_LOW_SPR_RAISE", general.low_spr_raise.clone());
        if let Some(v) = s.get("POSTFLOP_LOW_SPR_THRESHOLD") {
            general.low_spr_threshold = [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()];
        }
        PostflopRules::General(general)
    }
}

/// The harness's stand-in (hand classes), or HRC's precomputed abstractions
/// with the bucket counts the input names. `None` without their data files.
fn abstraction(input: &Value) -> Option<Box<dyn Buckets>> {
    let Some(sizes) = input.get("abstraction") else { return Some(Box::new(ClassBuckets)) };
    let registry = Registry::global();
    let pick = |street: usize| {
        registry.for_street(street).into_iter().find(|d| i64::from(d.buckets) == sizes[street - 1].as_i64().unwrap())
    };
    Some(Box::new(registry.set(pick(1)?, pick(2)?, pick(3)?).unwrap()))
}

/// Sampling as HRC's `McRunner` does it in the harness: the whole tree
/// (`node` 0) or below a decision, in one go or, with "targetCi", in chunks
/// of "ciInterval" deals with an estimate of the convergence indicator after
/// each, until it is below the target. Returns the indicator.
fn run_chunks(solver: &mut McSolver, input: &Value, node: usize, total: u64) -> f64 {
    let branch = (node != 0).then(|| solver.branch(node).unwrap());
    let mut convergence = theta_preflop::mc::Convergence::new(solver, node);
    let target = input["targetCi"].as_f64();
    let interval = input["ciInterval"].as_u64().unwrap_or(total);
    let mut done = 0;
    while done < total && !target.is_some_and(|t| convergence.reached(t)) {
        let deals = if target.is_some() { interval.min(total - done) } else { total - done };
        match &branch {
            Some(branch) => solver.run_branch(branch, deals).map(drop).unwrap(),
            None => solver.run(deals),
        }
        done += deals;
        if target.is_some() {
            convergence.update(solver);
        }
    }
    convergence.ci
}

/// The steps after the sampling (`re/harness/compare_branch.py`):
/// "addBranch", then "branch". Returns the indicator of the branch run.
fn drive_more(solver: &mut McSolver, input: &Value) -> Option<f64> {
    let decision = |solver: &McSolver, at: &Value| {
        (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).nth(at.as_u64().unwrap() as usize).unwrap()
    };
    if let Some(add) = input.get("addBranch") {
        use theta_preflop::betting::ActionKind;
        let node = decision(solver, &add["node"]);
        let kind = match add["action"].as_str().unwrap() {
            "F" => ActionKind::Fold,
            "X" => ActionKind::Check,
            "C" => ActionKind::Call,
            _ => ActionKind::Raise,
        };
        let own = |key: &str| match add.get(key) {
            Some(rules) => serde_json::json!({ key: rules }),
            None => input.clone(),
        };
        let max_active = input["maxActive"].as_u64().map_or(solver.setup.players(), |m| m as usize);
        let amount = add["amount"].as_i64().unwrap_or(0);
        solver
            .replace_branch(node, kind, amount, max_active, &tree_rules(&own("tree")), &postflop_rules(&own("postflop")), check_rules(input))
            .unwrap();
        solver.run(add["iterations"].as_u64().unwrap_or(0));
    }
    let branch = input.get("branch")?;
    let node = decision(solver, &branch["node"]);
    Some(run_chunks(solver, input, node, branch["iterations"].as_u64().unwrap()))
}

/// Samples as the harness does: the deals before the locks, the frequency
/// locks ("targets"), the locks, a reset, the deals; then [`drive_more`].
/// Returns the convergence indicator if the run has one.
fn drive(solver: &mut McSolver, input: &Value) -> Option<f64> {
    if input.get("targetCi").is_some() {
        let ci = run_chunks(solver, input, 0, input["iterations"].as_u64().unwrap());
        return drive_more(solver, input).or(Some(ci));
    }
    drive_before(solver, input);
    drive_more(solver, input)
}

fn drive_before(solver: &mut McSolver, input: &Value) {
    if input.get("locks").is_some() || input.get("targets").is_some() {
        solver.run(input["lockAfter"].as_u64().unwrap_or(0));
        let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
        for target in input["targets"].as_array().into_iter().flatten() {
            let node = decisions[target["node"].as_u64().unwrap() as usize];
            let NodeKind::Decision(d) = &mut solver.nodes[node].kind else { unreachable!() };
            let wanted: Vec<Option<f64>> = target["wanted"].as_array().unwrap().iter().map(Value::as_f64).collect();
            let edge = target.get("edge").map_or_else(|| vec![0.0; wanted.len()], floats);
            d.set_targets(&wanted, &edge).unwrap();
        }
        for lock in input["locks"].as_array().into_iter().flatten() {
            let node = decisions[lock["node"].as_u64().unwrap() as usize];
            let action = lock["action"].as_u64().unwrap() as usize;
            let NodeKind::Decision(d) = &mut solver.nodes[node].kind else { unreachable!() };
            match lock["range"].as_str() {
                Some(range) => {
                    let range = theta_preflop::range::parse_range(range).unwrap();
                    d.lock(action, &range.iter().map(|&x| x as f64).collect::<Vec<_>>()).unwrap();
                }
                // (As HRC locks "what it plays": a hand that learnt nothing at every action equally often, where `lock_current` leaves it open.)
                None => d.lock(action, &(0..d.buckets()).map(|b| d.average(b)[action]).collect::<Vec<_>>()).unwrap(),
            }
        }
        if let Some(reset) = input["reset"].as_str() {
            for node in &mut solver.nodes {
                if let NodeKind::Decision(d) = &mut node.kind {
                    d.reset(reset == "all");
                }
            }
        }
    }
    solver.run(input["iterations"].as_u64().unwrap());
}

fn check(name: &str) {
    let expected = fixture(name);
    let input = &expected["input"];
    if abstraction(input).is_none() {
        eprintln!("{name}: skipped, HRC's abstraction files are not installed");
        return;
    }
    let (setup, model) = hand_for(input);
    let players = setup.players();
    let seed: Vec<u64> = input["seed"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as u64).collect();
    let sampling = match input["sampling"].as_str().unwrap_or("pruned") {
        "plain" => Sampling::Plain,
        "explore" => Sampling::Explore,
        _ => Sampling::Pruned,
    };
    let max_active = input["maxActive"].as_u64().map_or(players, |m| m as usize);
    let rng = Rng::new([seed[0], seed[1], seed[2], seed[3]]);
    let postflop = postflop_rules(input);
    let mut solver = McSolver::with_postflop(
        setup,
        model,
        max_active,
        &tree_rules(input),
        &postflop,
        check_rules(input),
        abstraction(input).unwrap(),
        sampling,
        rng,
    )
    .unwrap();
    let ci = drive(&mut solver, input);
    if let Some(want) = expected.get("branch_ci").or(expected.get("ci")).and_then(Value::as_f64) {
        let ci = ci.expect("a convergence indicator");
        assert!((ci - want).abs() <= 1e-9 * want.abs(), "{name}: convergence indicator {ci} vs {want}");
    }
    if let Some(want) = expected["sampled"].as_u64() {
        assert_eq!(solver.iterations, want, "{name}: deals until the target was reached");
    }

    let nodes = expected["nodes"].as_array().unwrap();
    assert_eq!(solver.nodes.len(), nodes.len(), "{name}: node count");
    for (node, want) in solver.nodes.iter().zip(nodes) {
        let path = node.path_string();
        is_named(&solver.setup, &[], &node.path, want["path"].as_str().unwrap(), &format!("{name}: path"));
        match &node.kind {
            NodeKind::Decision(d) => {
                assert_eq!(want["type"], "decision", "{name} {path}");
                assert_eq!(d.actor as i64, want["player"].as_i64().unwrap(), "{name} {path}: actor");
                let wanted = want["actions"].as_array().unwrap();
                assert_eq!(d.children.len(), wanted.len(), "{name} {path}: actions");
                for (&child, action) in d.children.iter().zip(wanted) {
                    is_named(&solver.setup, &node.path, &solver.nodes[child].edge, action.as_str().unwrap(), &format!("{name} {path}: actions"));
                }
                assert_eq!(d.visits() as f64, want["visits"].as_f64().unwrap(), "{name} {path}: visits");
                if let Some(want) = want["checksum"].as_f64() {
                    let mut checksum = 0.0;
                    for bucket in 0..d.buckets() {
                        for (a, value) in d.average(bucket).into_iter().enumerate() {
                            checksum += value * (1 + 31 * bucket + 7 * a) as f64;
                        }
                    }
                    assert!(close(checksum, want), "{name} {path}: strategy checksum {checksum} vs {want}");
                    continue;
                }
                for (class, row) in want["strategy"].as_array().unwrap().iter().enumerate() {
                    for (a, (got, w)) in d.average(class).into_iter().zip(floats(row)).enumerate() {
                        assert!(close(got, w), "{name} {path}: class {class} action {a}: {got} vs {w}");
                    }
                }
            }
            NodeKind::End(end) => {
                assert_eq!(want["type"], "end", "{name} {path}");
                let unfolded: Vec<i64> = end.own.players.iter().map(|&p| p as i64).collect();
                assert_eq!(unfolded, ints(&want["players"]), "{name} {path}: players");
                for (outcome, row) in want["equity"].as_array().into_iter().flatten().enumerate() {
                    for (got, w) in end.equity(outcome).iter().zip(floats(row)) {
                        assert!(close(*got, w), "{name} {path}: equity {got} vs {w}");
                    }
                }
            }
        }
    }
    for (got, w) in solver.ev_sum().iter().zip(floats(&expected["ev_sum"])) {
        assert!((got - w).abs() <= 1e-6, "{name}: sampled EV {got} vs {w}");
    }

    if input.get("addBranch").is_some() {
        // The tree has changed on the way; there is no tree to start the same run from.
        return;
    }
    // The same tree given node by node, as a save file has it, gives the same run.
    let (setup, model) = hand_for(input);
    let rng = Rng::new([seed[0], seed[1], seed[2], seed[3]]);
    let (mut again, map) =
        McSolver::from_tree(setup, model, &solver.tree(), abstraction(input).unwrap(), sampling, rng).unwrap();
    assert!(map.iter().enumerate().all(|(i, &at)| at == Some(i)), "{name}: node order");
    drive(&mut again, input);
    assert_eq!(again.ev_sum(), solver.ev_sum(), "{name}: explicit tree, sampled EV");
    for (a, b) in again.nodes.iter().zip(&solver.nodes) {
        assert_eq!(a.path, b.path, "{name}: explicit tree, path");
        match (&a.kind, &b.kind) {
            (NodeKind::Decision(a), NodeKind::Decision(b)) => {
                // By bits: a node with a frequency lock has NaN for "no target".
                let bits = |d: &theta_preflop::mc::Decision| d.values().into_iter().map(f64::to_bits).collect::<Vec<_>>();
                assert!(bits(a) == bits(b), "{name}: values after [{}]", format_path(&a_node_path(&again, a)));
            }
            (NodeKind::End(a), NodeKind::End(b)) => {
                for outcome in 0..b.outcome_count() {
                    assert_eq!(a.equity(outcome), b.equity(outcome), "{name}: explicit tree, equity");
                }
            }
            _ => panic!("{name}: explicit tree, node kind"),
        }
    }
}

/// Replays a postflop calculation recorded from HRC (`re/harness/
/// compare_subtree.py --save`): the tree after the given actions, hands
/// drawn from the ranges around the given board. Besides the strategies,
/// everything each node has stored must match (the fixture has a checksum
/// over the values as a save file would hold them).
fn check_subtree(name: &str, needs_data: bool) {
    if needs_data && Registry::global().is_empty() {
        eprintln!("{name}: skipped, HRC's abstraction files are not installed");
        return;
    }
    let expected = fixture(name);
    let (input, settings) = (&expected["input"], &expected["settings"]);
    let (setup, model) = hand_for(input);
    let players = setup.players();
    let subtree = &settings["subtree"];

    // The actions before the subtree, by whoever is to act.
    let mut pos = Position::new(&setup);
    for action in subtree["sequence"].as_array().unwrap() {
        while pos.actor.is_none() {
            pos = pos.next_street();
        }
        pos = match action["type"].as_str().unwrap() {
            "F" => pos.fold(),
            "X" => pos.check(),
            "C" => pos.call(),
            _ => pos.raise_to(action["amount"].as_i64().unwrap()),
        };
    }
    let start = pos.actions.clone();

    let config = abstraction_dump::config_from_settings(settings).unwrap();
    let set = theta_preflop::abstraction::build(&config, Registry::global()).unwrap();
    let stores = McSolver::subtree_stores([169, set.num_buckets(1), set.num_buckets(2), set.num_buckets(3)]);
    // The check-down fold is offered where the buckets are numbered per player.
    let policy = |street: usize| match input["abstractions"][street - 1].as_str().unwrap() {
        "off" | "ir" => CheckNode::Plain,
        _ => CheckNode::CheckDown,
    };
    let check = CheckRules([CheckNode::CheckDown, policy(1), policy(2), policy(3)]);
    let board = Board::parse(subtree["board"].as_str().unwrap()).unwrap();
    let ranges = (0..players)
        .map(|p| {
            let text = subtree["players"][p.to_string()]["range"].as_str().unwrap();
            theta_preflop::range::parse_combo_range(text).map(|r| mask_range(&r, board.cards()))
        })
        .collect();
    let seed: Vec<u64> = input["seed"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap() as u64).collect();
    let sampling = match input["sampling"].as_str().unwrap_or("pruned") {
        "plain" => Sampling::Plain,
        "explore" => Sampling::Explore,
        _ => Sampling::Pruned,
    };
    let mut solver = McSolver::with_subtree(
        setup,
        model,
        input["maxActive"].as_u64().map_or(players, |m| m as usize),
        &TreeRules::PushFold,
        &postflop_rules(input),
        check,
        Box::new(set),
        sampling,
        Rng::new([seed[0], seed[1], seed[2], seed[3]]),
        &start,
        Subtree { boards: board.streets.clone(), ranges },
        stores,
    )
    .unwrap();
    drive(&mut solver, input);
    compare_subtree_nodes(name, &solver, &expected);
}

/// The path of a decision, for a message.
fn a_node_path(solver: &McSolver, decision: &theta_preflop::mc::Decision) -> Vec<theta_preflop::betting::Action> {
    let found = solver.nodes.iter().find(|n| n.decision().is_some_and(|d| std::ptr::eq(d, decision)));
    found.map_or_else(Vec::new, |n| n.path.clone())
}

/// Path, actor, actions, update count, store type, bucket count, strategy
/// checksum and stored-value checksum of every node, and the sampled EV.
fn compare_subtree_nodes(name: &str, solver: &McSolver, expected: &Value) {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0);
    let nodes = expected["nodes"].as_array().unwrap();
    assert_eq!(solver.nodes.len(), nodes.len(), "{name}: node count");
    for (node, want) in solver.nodes.iter().zip(nodes) {
        let path = node.path_string();
        is_named(&solver.setup, &[], &node.path, want["path"].as_str().unwrap(), &format!("{name}: path"));
        match &node.kind {
            NodeKind::Decision(d) => {
                assert_eq!(want["type"], "decision", "{name} {path}");
                assert_eq!(d.actor as i64, want["player"].as_i64().unwrap(), "{name} {path}: actor");
                assert_eq!(d.street as i64, want["street"].as_i64().unwrap(), "{name} {path}: street");
                let wanted = want["actions"].as_array().unwrap();
                assert_eq!(d.children.len(), wanted.len(), "{name} {path}: actions");
                for (&child, action) in d.children.iter().zip(wanted) {
                    is_named(&solver.setup, &node.path, &solver.nodes[child].edge, action.as_str().unwrap(), &format!("{name} {path}: actions"));
                }
                assert_eq!(i64::from(d.store_kind()), want["store"].as_i64().unwrap(), "{name} {path}: store type");
                assert_eq!(d.buckets() as i64, want["buckets"].as_i64().unwrap(), "{name} {path}: buckets");
                let values = d.values();
                let stored = values.iter().enumerate().filter(|(_, v)| !v.is_nan());
                let data: f64 = stored.map(|(i, &v)| f64::from(v as f32) * (1 + i % 97) as f64).sum();
                assert!(near(data, want["data"].as_f64().unwrap()), "{name} {path}: stored values {data} vs {}", want["data"]);
                assert_eq!(d.visits() as f64, want["visits"].as_f64().unwrap(), "{name} {path}: visits");
                let mut checksum = 0.0;
                for bucket in 0..d.buckets() {
                    for (a, value) in d.average(bucket).into_iter().enumerate() {
                        checksum += value * (1 + 31 * bucket + 7 * a) as f64;
                    }
                }
                let want = want["checksum"].as_f64().unwrap();
                assert!(near(checksum, want), "{name} {path}: strategy checksum {checksum} vs {want}");
            }
            NodeKind::End(end) => {
                assert_eq!(want["type"], "end", "{name} {path}");
                let unfolded: Vec<i64> = end.own.players.iter().map(|&p| p as i64).collect();
                assert_eq!(unfolded, ints(&want["players"]), "{name} {path}: players");
            }
        }
    }
    for (got, w) in solver.ev_sum().iter().zip(floats(&expected["ev_sum"])) {
        assert!((got - w).abs() <= 1e-9 * w.abs().max(1.0), "{name}: sampled EV {got} vs {w}");
    }
}

#[test]
fn subtree_with_frequency_locks() {
    check_subtree("subtree_hu_turn_frequency_lock", false);
}

/// Frequency locks on turn and river nodes that keep HRC's store type 27 (precomputed abstraction).
#[test]
fn subtree_with_frequency_locks_on_precomputed_streets() {
    check_subtree("subtree_hu_flop_ir_frequency_lock", true);
}

#[test]
fn frequency_locks_before_the_flop() {
    check("mc_hu_frequency_lock");
}

#[test]
fn subtree_from_the_flop() {
    check_subtree("subtree_hu_flop_strict", false);
}

/// The "relaxed" river from the flop on a paired flop, where HRC's rule splits runouts that
/// are the same up to suits: files of HRC keep its rule (docs/reference/hrc-differences.md).
#[test]
fn subtree_from_the_flop_relaxed_river() {
    check_subtree("subtree_hu_flop_relaxed_river", false);
}

#[test]
fn subtree_from_the_turn_three_handed_icm() {
    check_subtree("subtree_3way_turn_icm", false);
}

#[test]
fn subtree_on_the_river() {
    check_subtree("subtree_hu_river_perfect", false);
}

#[test]
fn subtree_with_precomputed_abstractions_and_locks() {
    check_subtree("subtree_hu_flop_ir_locked", true);
}

/// HRC's "Selected Subtree" sampling (`McRunner` on an inner node, a traversal per player).
#[test]
fn sampling_below_a_node() {
    check("branch_3way_selected_subtree");
}

/// "Add or Replace Action" (`CreateBranchJob`) with other sizing rules, then sampling below a node.
#[test]
fn a_new_action_with_its_branch() {
    check("branch_3way_new_action");
}

/// Sampling until HRC's convergence indicator is below a target: the whole tree, and below a node.
#[test]
fn sampling_to_a_target_indicator() {
    check("branch_3way_target_ci");
    check("branch_3way_subtree_target_ci");
}

#[test]
fn four_handed_push_fold() {
    check("mc_4max_pushfold");
}

#[test]
fn five_handed_icm_plain_sampling() {
    check("mc_5max_icm_plain");
}

#[test]
fn postflop_betting() {
    check("mc_hu_postflop_basic");
    check("mc_3way_postflop_general");
}

#[test]
fn postflop_betting_with_check_down_fold() {
    check("mc_hu_postflop_check_down");
}

#[test]
fn postflop_betting_with_hrc_abstractions() {
    check("mc_hu_postflop_abstraction");
}

#[test]
fn locked_actions_and_reset() {
    check("mc_hu_locked");
}

#[test]
fn heads_up_raise_and_call_tree() {
    check("mc_hu_simple_tree");
}
