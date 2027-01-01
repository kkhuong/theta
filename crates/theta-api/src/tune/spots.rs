//! The spots of the postflop device races, by profile ([`super::device`] races them). Moved out of device.rs, 2026-12-25.

use super::{postflop_spot, Profile};
use serde_json::{json, Value};

/// What of a calibration spot is timed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Work {
    /// `postflop_solve`.
    Open,
    /// The solve after a nodelock on the solved spot (`postflop_lock`).
    Locked,
    /// `postflop_solve_multiway`.
    Multiway,
}

/// A calibration spot: the class's feature and its operation's arguments (to an accuracy target, with a cap).
pub(super) struct ClassSpot {
    pub work: Work,
    pub feature: String,
    pub args: Value,
}

pub(super) fn open(feature: &str, args: Value) -> ClassSpot {
    ClassSpot { work: Work::Open, feature: feature.into(), args }
}

pub(super) fn locked(feature: &str, args: Value) -> ClassSpot {
    ClassSpot { work: Work::Locked, feature: feature.into(), args }
}

pub(super) fn to_target(board: &str, accuracy: f64, cap: u64, stack: u64) -> Value {
    let mut a = postflop_spot(board, cap, stack);
    a["accuracy"] = json!(accuracy);
    a.as_object_mut().unwrap().remove("check_every");
    a
}

pub(super) fn with_icm(mut a: Value) -> Value {
    a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
    // Both a little deeper than the hand's effective stack.
    let stack = a["stack"].as_u64().unwrap_or(2000) + 500;
    a["table"] = json!({"stacks": [stack, stack], "other_stacks": [3000]});
    a
}

pub(super) fn exact(mut a: Value) -> Value {
    a["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
    a
}

pub(super) fn marginal(mut a: Value) -> Value {
    a["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "marginal"});
    a
}

/// A 3-way spot whose first decision is nodelocked: BB bets its pairs and checks the rest.
pub(super) fn locked3(mut s: ClassSpot) -> ClassSpot {
    let pairs = "QQ-22";
    let rest = s.args["players"][0]["range"].as_str().unwrap_or("").strip_prefix("QQ-22,").unwrap_or("").to_string();
    s.args["locks"] = json!([{"line": "", "player": "BB", "strategy": {"b8": pairs, "x": rest}}]);
    s
}

/// The 3-way spot with five folds before it.
pub(super) fn bunched(mut s: ClassSpot) -> ClassSpot {
    s.args["bunching"] = json!({"default": "8max", "in_pot": ["CO", "BTN", "BB"], "depth_bb": 40});
    s.feature = if s.feature == "payoffs" { "payoffs_marginal" } else { "marginal" }.into();
    s
}

pub(super) fn storage(mut a: Value, suffix: &str) -> Value {
    match suffix {
        "lowmem" => a["low_memory"] = json!(true),
        "compact" => a["storage"] = json!("compact"),
        "16bit" => a["storage"] = json!("16bit"),
        _ => {}
    }
    a
}

pub(super) fn flop_small(accuracy: f64, cap: u64) -> Value {
    let mut f = to_target("Kh7d2c", accuracy, cap, 3500);
    f["bets"] = json!({"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}});
    f["cap"] = json!(1);
    f
}

/// Iterations of a 3-way race: fewer than a real solve's, so the GPU's set-up weighs more than there and a win is a safe one.
pub(super) const MULTIWAY_ITERATIONS: u64 = 50;

/// The 3-way trees, by their decisions ([`theta_runtime::device::MULTIWAY_SIZES`]), each near the lower end of its size class: a
/// win there carries to bigger trees (not on a Mac), never to smaller ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tree3 {
    RiverSmall,
    RiverMedium,
    RiverLarge,
    TurnSmall,
    TurnMedium,
    TurnLarge,
    Flop,
}

/// A 3-way spot: BB, CO and BTN, no ante (the pot is dead money at the root); `icm`: 50/30/20 with a fourth stack at the table.
pub(super) fn multiway(tree: Tree3, icm: bool) -> ClassSpot {
    let bets = |bet: &[u32], raise: &[u32], all_in: bool| {
        let mut list: Vec<Value> = bet.iter().map(|x| json!(x)).collect();
        list.extend(all_in.then(|| json!("a")));
        json!({"bet": list, "raise": raise})
    };
    let (board, menus, cap) = match tree {
        Tree3::RiverSmall => ("Kc Qd 7h 4s 2h", json!({"river": bets(&[50], &[100], true)}), 2),
        Tree3::RiverMedium => ("Kc Qd 7h 4s 2h", json!({"river": bets(&[25, 50, 75, 125], &[50, 75, 100], true)}), 3),
        Tree3::RiverLarge => ("Kc Qd 7h 4s 2h", json!({"river": bets(&[25, 33, 50, 75, 100, 150], &[50, 75, 100, 150], true)}), 3),
        Tree3::TurnSmall => ("Kc Qd 7h 4s", json!({"turn": bets(&[], &[], false), "river": bets(&[75], &[], false)}), 1),
        Tree3::TurnMedium => ("Kc Qd 7h 4s", json!({"turn": bets(&[], &[], false), "river": bets(&[50, 100], &[], false)}), 1),
        Tree3::TurnLarge => ("Kc Qd 7h 4s", json!({"turn": bets(&[66], &[], false), "river": bets(&[75], &[], false)}), 1),
        Tree3::Flop => ("Kc 7h 4s", json!({"flop": bets(&[66], &[], false), "turn": bets(&[], &[], false), "river": bets(&[75], &[], false)}), 1),
    };
    let iterations = if tree == Tree3::Flop { 20 } else { MULTIWAY_ITERATIONS };
    let mut a = json!({
        "board": board, "pot": 12, "cap": cap, "bets": menus, "iterations": iterations, "check_every": iterations, "target_exploitability": 0,
        "players": [{"name": "BB", "stack": 60, "range": "QQ-22,AQs-A2s,K9s+,Q9s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,AJo-A9o,KTo+,QTo+,JTo"},
                    {"name": "CO", "stack": 60, "range": "AA-55,A9s+,A5s-A3s,KTs+,QTs+,JTs,T9s,98s,87s,AJo+,KQo"},
                    {"name": "BTN", "stack": 60, "range": "JJ-22,AJs-A6s,KTs+,QTs+,J9s+,T9s,98s,87s,76s,AQo-ATo,KJo+,QJo"}]});
    if tree == Tree3::RiverLarge {
        // Deeper: with 60 behind the raises run out of chips before 3,000 decisions.
        for p in a["players"].as_array_mut().expect("three players") {
            p["stack"] = json!(100);
        }
    }
    if icm {
        a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
        a["others"] = json!([80]);
    }
    ClassSpot { work: Work::Multiway, feature: if icm { "payoffs" } else { "chipev" }.into(), args: a }
}

/// turn_srp with four bet sizes and a raise size: a tree of the medium class (64 MB to 1 GB).
pub(super) fn big_turn(accuracy: f64) -> Value {
    let mut t = to_target("Kh7d2c5s", accuracy, 1000, 5000);
    let menu = json!({"bet": "33,66,125,a", "raise": "60,a"});
    t["bets"] = json!({"turn": menu, "river": menu});
    t["cap"] = json!(3);
    t
}

/// A turn at a fraction of turn_srp's time (75 % and all-in, cap 1): the quick profile's.
pub(super) fn one_size_turn(accuracy: f64) -> Value {
    let mut t = to_target("Kh7d2c5s", accuracy, 1000, 2000);
    t["bets"] = json!({"turn": {"bet": "75,a", "raise": "a"}, "river": {"bet": "75,a", "raise": "a"}});
    t["cap"] = json!(1);
    t
}

/// The class spots of a profile: quick (first use: the river's chip EV, payoffs and exact bunching, the turn
/// with exact bunching, where the GPU wins most, and a nodelocked river and turn), default (river and turn in every feature and
/// storage, nodelocked and 3-way ones too, and one flop: some minutes) and thorough (the other flops, and the rarer combinations).
pub(super) fn class_spots(profile: Profile) -> Vec<ClassSpot> {
    let (river, turn) = ("Kh7d2c5s9h", "Kh7d2c5s");
    let acc = if profile == Profile::Quick { 0.5 } else { 0.3 };
    let mut v = vec![
        open("chipev", to_target(river, acc, 3000, 2000)),
        open("payoffs", with_icm(to_target(river, acc, 3000, 2000))),
        open("exact", exact(to_target(river, acc, 3000, 2000))),
        locked("chipev", to_target(river, acc, 3000, 2000)),
        open("marginal", marginal(to_target(river, acc, 3000, 2000))),
    ];
    if profile == Profile::Quick {
        // The same classes (turn/small) at a fraction of the time. The nodelocked one first: it is cheap.
        v.push(locked("chipev", one_size_turn(1.0)));
        v.push(open("marginal", marginal(one_size_turn(1.0))));
        v.push(open("exact", exact(one_size_turn(1.0))));
        return v;
    }
    v.push(open("chipev", to_target(turn, acc, 2000, 2000)));
    v.push(open("payoffs", with_icm(to_target(turn, acc, 2000, 2000))));
    v.push(open("exact", exact(to_target(turn, 0.5, 2000, 2000))));
    v.push(open("marginal", marginal(to_target(turn, acc, 2000, 2000))));
    v.push(open("payoffs_marginal", marginal(with_icm(to_target(turn, acc, 2000, 2000)))));
    v.push(locked("marginal", marginal(to_target(turn, acc, 2000, 2000))));
    v.push(locked("payoffs", with_icm(to_target(river, acc, 3000, 2000))));
    v.push(locked("chipev", to_target(turn, acc, 2000, 2000)));
    v.push(locked("payoffs", with_icm(to_target(turn, acc, 2000, 2000))));
    // A turn past 64 MB: where a GPU has the work to win (the CPU's win on a small tree says nothing of it).
    v.push(open("chipev", big_turn(0.5)));
    v.push(locked("chipev", big_turn(0.5)));
    v.push(open("marginal", marginal(big_turn(0.5))));
    for tree in [Tree3::RiverSmall, Tree3::TurnMedium, Tree3::TurnLarge] {
        v.extend([multiway(tree, false), multiway(tree, true)]);
    }
    v.push(bunched(multiway(Tree3::TurnLarge, false)));
    v.push(locked3(multiway(Tree3::TurnLarge, false)));
    for suffix in ["lowmem", "compact"] {
        for (board, cap) in [(river, 3000), (turn, 2000)] {
            v.push(open(&format!("chipev-{suffix}"), storage(to_target(board, acc, cap, 2000), suffix)));
            v.push(open(&format!("exact-{suffix}"), storage(exact(to_target(board, 0.5, cap, 2000)), suffix)));
        }
    }
    // Storage 16bit on the subtree kernels (2026-12-21): chip EV and payoffs (16-bit with bunching runs on the CPU).
    for (board, cap) in [(river, 3000), (turn, 2000)] {
        v.push(open("chipev-16bit", storage(to_target(board, acc, cap, 2000), "16bit")));
        v.push(open("payoffs-16bit", storage(with_icm(to_target(board, acc, cap, 2000)), "16bit")));
    }
    // One flop, the last of the profile: minutes on some machines, and what most solves are.
    v.push(open("chipev", flop_small(0.5, 600)));
    if profile == Profile::Thorough {
        v.push(open("chipev-lowmem", storage(flop_small(0.5, 600), "lowmem")));
        v.push(locked("chipev", flop_small(0.5, 600)));
        v.push(open("payoffs", with_icm(flop_small(0.5, 600))));
        v.push(open("marginal", marginal(flop_small(0.5, 600))));
        v.push(bunched(multiway(Tree3::TurnLarge, true)));
        v.push(open("payoffs", with_icm(big_turn(0.5))));
        v.push(locked("payoffs", with_icm(big_turn(0.5))));
        for (board, cap) in [(river, 3000), (turn, 2000)] {
            v.push(locked("exact", exact(to_target(board, 0.5, cap, 2000))));
            v.push(locked("chipev-lowmem", storage(to_target(board, 0.5, cap, 2000), "lowmem")));
            for suffix in ["lowmem", "compact"] {
                v.push(open(&format!("payoffs-{suffix}"), storage(with_icm(to_target(board, 0.5, cap, 2000)), suffix)));
            }
        }
        for tree in [Tree3::RiverMedium, Tree3::RiverLarge, Tree3::TurnSmall, Tree3::Flop] {
            v.extend([multiway(tree, false), multiway(tree, true)]);
        }
    }
    v
}

/// Holdout spots: other boards and ranges of measured classes (default and thorough profiles).
pub(super) fn holdout_spots(profile: Profile) -> Vec<ClassSpot> {
    if profile == Profile::Quick {
        return Vec::new();
    }
    let mut wide = to_target("Qh9c4d2s7h", 0.3, 3000, 2000);
    wide["oop_range"] = json!("22+,A2s+,K2s+,Q6s+,J7s+,T7s+,97s+,86s+,75s+,64s+,54s,A2o+,K8o+,Q9o+,J9o+,T9o");
    let mut v = vec![
        open("chipev", wide),
        open("chipev", to_target("As8d5c3h", 0.3, 2000, 2000)),
        open("exact", exact(to_target("Jc8s5d3h2c", 0.3, 3000, 2000))),
        open("payoffs", with_icm(to_target("Td6h3c2s", 0.3, 2000, 2000))),
        locked("chipev", to_target("As8d5c3h", 0.3, 2000, 2000)),
        multiway(Tree3::TurnMedium, false),
    ];
    v[5].args["board"] = json!("Js Td 6h 2c");
    if profile == Profile::Thorough {
        let mut f = flop_small(0.5, 600);
        f["board"] = json!("9s8s4d");
        v.push(open("chipev", f));
    }
    v
}
