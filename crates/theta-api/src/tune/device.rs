//! The device knobs of the calibration: `postflop.device` (cpu, gpu, both per tree class) and `batch.device` (a flop
//! report with and without a GPU worker). (Moved out of tune.rs, 2026-12-19; time to the target, noise margins, memory
//! checks, quiet-machine marks and a holdout the same day, the owner: "theta tune must reliably find the fastest path on
//! any machine".)
//!
//! How a class is decided ([`decide`]):
//! - **Candidates**: the CPU; the GPU (the kernel the engine routes the tree to: the subtree kernel, else the
//!   breadth-first one on Metal; the CubeCL kernel on its device elsewhere), unless the GPU is a software one (Mesa
//!   lavapipe / llvmpipe, a virtual machine's paravirtual device: never measured, never chosen); both at the
//!   GPU's share 0.3 and 0.5 where the split engine takes the tree.
//! - **What is timed**: a whole `postflop_solve` to an exploitability target (not a time per iteration: a faster
//!   iteration that needs more of them loses), so the tree's build, the copies to and from the GPU and the checks are
//!   in it. A run that does not reach the target within its cap cannot be chosen.
//! - **Statistics**: a warm-up, then at least 3 runs each, interleaved (the order rotates), but one for a path of
//!   half a second and more that took over twice the fastest one's time in the warm-up and in its first run ([`hopeless`]); medians; each candidate's
//!   noise is half its runs' spread over its median. A path other than the CPU is chosen only when it agrees with the
//!   CPU and its median is below the CPU's by at least `max(5 %, twice the larger noise)`; ties go to the CPU.
//! - **Memory**: a path whose estimated memory (the CPU's tree; the GPU's full tree and working rows) is over what the
//!   calibration may use is not run and cannot be chosen; each path's estimate and the process's peak after it are
//!   recorded.
//! - **Quiet machine**: other programs' load and (macOS) the thermal state are read before each class; a class measured busy or
//!   throttled is marked, and the file then says `confidence: low` (solves name it in `run.device_note`).
//! - **Nodelocked solves** ([`Work::Locked`], classes `...+locked`): the spot is solved on the path first (not timed), OOP's first
//!   decision is locked to an even mix of its actions, and the solve after the lock is timed, as a user has it: from the regrets there
//!   are, so shorter, with the GPU's set-up weighing more. The CPU and the GPU race (the CPU+GPU split takes no locks, and is not raced on turns).
//! - **3-way solves** ([`Work::Multiway`], classes `solve/3/...`): a whole `postflop_solve_multiway` of [`MULTIWAY_ITERATIONS`]
//!   iterations (under ICM it has no accuracy target), its set-up and final check in it, in the operation's own 16-bit storage; whether the devices agree is asked of a shorter f32 solve ([`multiway_check`]). The
//!   warm-up builds the GPU's kernels: a program's first 3-way GPU solve takes 1 to 2 s more on NVIDIA than what is timed.
//! - **Which classes**: `theta_runtime::tuning_plan` lists them by profile; `the_plan_is_what_the_profiles_measure` holds it to
//!   the spots here.
//! - **Holdout** (default and thorough profiles): other spots of measured classes, each solved by every candidate;
//!   the regret is the chosen path's median over the fastest one's, minus 1.

use super::{agrees, median, memory_room, postflop_spot, timed, Answer, Profile, Session};
use serde_json::{json, Map, Value};
use theta_preflop::tuning;

/// The smallest win a path other than the CPU needs (and twice the noise, if more).
pub const DEVICE_MARGIN: f64 = 0.05;

/// The format-3 device table (theta_runtime::device classes); heads-up classes are `solve/2/...`.
const KNOB: &str = "device";

/// The class of a calibration spot: heads-up postflop_solve, its board's street, the full tree's size, and its legacy
/// feature read as payoff, bunching and storage (chipev | payoffs | exact | marginal | payoffs_marginal, `-lowmem` | `-compact` | `-16bit`).
pub(super) fn spot_class(cards: usize, full_tree_bytes: u64, feature: &str) -> theta_runtime::device::Class {
    let (base, storage) = feature.split_once('-').unwrap_or((feature, "f32"));
    let (payoff, bunching) = match base {
        "payoffs" => ("icm", "none"),
        "exact" => ("chipev", "exact"),
        "marginal" => ("chipev", "marginal"),
        "payoffs_marginal" => ("icm", "marginal"),
        _ => ("chipev", "none"),
    };
    theta_runtime::device::Class::postflop("solve", 2, cards, full_tree_bytes, payoff, bunching, storage)
}

/// The classes a measured class's choice is written under: itself, and for exact bunching the same class with
/// tournament payoffs (format 2's exact class stood for both, and its spots measure chip EV only: kept so an ICM solve
/// with exact bunching keeps today's device; the payoff is a terminal value table on both kernels).
fn written_under(class: &str) -> Vec<String> {
    let mut v = vec![class.to_string()];
    if let Some(c) = theta_runtime::device::Class::parse(class).filter(|c| c.bunching == "exact" && c.payoff == "chipev") {
        v.push(theta_runtime::device::Class { payoff: "icm".into(), ..c }.key());
    }
    v
}

/// The device measurements' own time (not the thread knobs' budget, which a busy machine uses up first): quick 2
/// minutes, default 10, thorough 45, counted from the first class; a class not started in time is listed as not measured.
pub(super) fn device_budget(profile: Profile) -> std::time::Duration {
    std::time::Duration::from_secs(match profile {
        Profile::Quick => 120,
        Profile::Default => 600,
        Profile::Thorough => 2700,
    })
}

/// What of a calibration spot is timed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Work {
    /// `postflop_solve`.
    Open,
    /// The solve after a nodelock on the solved spot (`postflop_lock`).
    Locked,
    /// `postflop_solve_multiway`.
    Multiway,
}

/// A calibration spot: the class's feature and its operation's arguments (to an accuracy target, with a cap).
struct ClassSpot {
    work: Work,
    feature: String,
    args: Value,
}

fn open(feature: &str, args: Value) -> ClassSpot {
    ClassSpot { work: Work::Open, feature: feature.into(), args }
}

fn locked(feature: &str, args: Value) -> ClassSpot {
    ClassSpot { work: Work::Locked, feature: feature.into(), args }
}

fn to_target(board: &str, accuracy: f64, cap: u64, stack: u64) -> Value {
    let mut a = postflop_spot(board, cap, stack);
    a["accuracy"] = json!(accuracy);
    a.as_object_mut().unwrap().remove("check_every");
    a
}

fn with_icm(mut a: Value) -> Value {
    a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
    // Both a little deeper than the hand's effective stack.
    let stack = a["stack"].as_u64().unwrap_or(2000) + 500;
    a["table"] = json!({"stacks": [stack, stack], "other_stacks": [3000]});
    a
}

fn exact(mut a: Value) -> Value {
    a["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
    a
}

fn marginal(mut a: Value) -> Value {
    a["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "marginal"});
    a
}

/// A 3-way spot whose first decision is nodelocked: BB bets its pairs and checks the rest.
fn locked3(mut s: ClassSpot) -> ClassSpot {
    let pairs = "QQ-22";
    let rest = s.args["players"][0]["range"].as_str().unwrap_or("").strip_prefix("QQ-22,").unwrap_or("").to_string();
    s.args["locks"] = json!([{"line": "", "player": "BB", "strategy": {"b8": pairs, "x": rest}}]);
    s
}

/// The 3-way spot with five folds before it.
fn bunched(mut s: ClassSpot) -> ClassSpot {
    s.args["bunching"] = json!({"default": "8max", "in_pot": ["CO", "BTN", "BB"], "depth_bb": 40});
    s.feature = if s.feature == "payoffs" { "payoffs_marginal" } else { "marginal" }.into();
    s
}

fn storage(mut a: Value, suffix: &str) -> Value {
    match suffix {
        "lowmem" => a["low_memory"] = json!(true),
        "compact" => a["storage"] = json!("compact"),
        "16bit" => a["storage"] = json!("16bit"),
        _ => {}
    }
    a
}

fn flop_small(accuracy: f64, cap: u64) -> Value {
    let mut f = to_target("Kh7d2c", accuracy, cap, 3500);
    f["bets"] = json!({"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}});
    f["cap"] = json!(1);
    f
}

/// Iterations of a 3-way race: fewer than a real solve's, so the GPU's set-up weighs more than there and a win is a safe one.
const MULTIWAY_ITERATIONS: u64 = 50;

/// The 3-way trees, by their decisions ([`theta_runtime::device::MULTIWAY_SIZES`]), each near the lower end of its size class: a
/// win there carries to bigger trees, never to smaller ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tree3 {
    RiverSmall,
    RiverMedium,
    RiverLarge,
    TurnSmall,
    TurnMedium,
    TurnLarge,
    Flop,
}

/// A 3-way spot: BB, CO and BTN, no ante (the pot is dead money at the root); `icm`: 50/30/20 with a fourth stack at the table.
fn multiway(tree: Tree3, icm: bool) -> ClassSpot {
    let bets = |bet: &[u32], raise: &[u32], allin: bool| json!({"bet": bet, "raise": raise, "allin": allin});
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
fn big_turn(accuracy: f64) -> Value {
    let mut t = to_target("Kh7d2c5s", accuracy, 1000, 5000);
    let menu = json!({"bet": "33,66,125,a", "raise": "60,a"});
    t["bets"] = json!({"turn": menu, "river": menu});
    t["cap"] = json!(3);
    t
}

/// A turn at a fraction of turn_srp's time (75 % and all-in, cap 1): the quick profile's.
fn one_size_turn(accuracy: f64) -> Value {
    let mut t = to_target("Kh7d2c5s", accuracy, 1000, 2000);
    t["bets"] = json!({"turn": {"bet": "75,a", "raise": "a"}, "river": {"bet": "75,a", "raise": "a"}});
    t["cap"] = json!(1);
    t
}

/// The class spots of a profile: quick (first use: the river's chip EV, payoffs and exact bunching, the turn
/// with exact bunching, where the GPU wins most, and a nodelocked river and turn), default (river and turn in every feature and
/// storage, nodelocked and 3-way ones too, and one flop: some minutes) and thorough (the other flops, and the rarer combinations).
fn class_spots(profile: Profile) -> Vec<ClassSpot> {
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
fn holdout_spots(profile: Profile) -> Vec<ClassSpot> {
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

/// A spot's class with what its trees need: the CPU's bytes and the GPU's (its copies and working rows), and the bytes a cost is
/// given per (3-way solves: none, a cost per iteration).
struct Sized {
    class: theta_runtime::device::Class,
    cpu_need: f64,
    gpu_need: f64,
    tree_bytes: f64,
}

/// The class of `spot`, from its operation's estimate: nothing is built.
fn sized(spot: &ClassSpot) -> Result<Sized, String> {
    let mut a = spot.args.clone();
    a["estimate_only"] = json!(true);
    let cards = spot.args["board"].as_str().unwrap_or("").split_whitespace().collect::<String>().len() / 2;
    if spot.work == Work::Multiway {
        let e = crate::call_uncached("postflop_solve_multiway", &a)?.json;
        let players = spot.args["players"].as_array().map_or(0, Vec::len);
        let payoff = if spot.feature.starts_with("payoffs") { "icm" } else { "chipev" };
        let class = theta_runtime::device::Class::multiway(players, cards, e["action_nodes"].as_u64().unwrap_or(0) as usize, payoff, "16bit");
        let class = if spot.feature.ends_with("marginal") { class.with_bunching("marginal") } else { class };
        let class = if spot.args["locks"].is_array() { class.with_extra("locked") } else { class };
        // The kernels keep the rows as f32 with working rows beside them, whatever the storage: about three times those.
        let (cpu, f32_rows) = (e["memory_mb_compressed"].as_f64().unwrap_or(0.0) * 1048576.0, e["bytes"].as_f64().unwrap_or(0.0));
        return Ok(Sized { class, cpu_need: cpu, gpu_need: cpu + 3.0 * f32_rows, tree_bytes: 0.0 });
    }
    let e = &crate::call_uncached("postflop_solve", &a)?.json["estimate"];
    let full = e["memory_bytes_full_tree"].as_f64().unwrap_or(0.0);
    let class = spot_class(cards, full as u64, &spot.feature);
    let class = if spot.work == Work::Locked { class.with_extra("locked") } else { class };
    Ok(Sized { class, cpu_need: e["memory_bytes"].as_f64().unwrap_or(full), gpu_need: full * 1.5, tree_bytes: full })
}

/// (busy, throttled): other programs' part of the 1-minute load over half the cores; macOS's thermal or performance warning (`pmset -g therm`
/// records a level). Elsewhere the thermal state is not read (None).
fn machine_state(s: &Session) -> (bool, Option<bool>) {
    let busy = s.others_busy();
    #[cfg(target_os = "macos")]
    let throttled = std::process::Command::new("/usr/bin/pmset").args(["-g", "therm"]).output().ok().map(|o| {
        let t = String::from_utf8_lossy(&o.stdout).to_string();
        t.lines().any(|l| {
            let l = l.trim();
            (l.contains("Warning Level") || l.contains("warning level")) && !l.starts_with("Note:")
                || l.starts_with("CPU_Speed_Limit") && l.split('=').nth(1).and_then(|v| v.trim().parse::<u32>().ok()).is_some_and(|v| v < 100)
        })
    });
    #[cfg(not(target_os = "macos"))]
    let throttled = None;
    (busy, throttled)
}

/// One measured path of a class.
#[derive(Clone)]
struct Path {
    name: String,
    args: Value,
    times: Vec<f64>,
    answers: Vec<Answer>,
    converged: bool,
    iterations: Vec<u64>,
    /// Seconds per iteration of each run's solve loop (run.elapsed_ms / iterations): the unit real solves record.
    per_iteration: Vec<f64>,
    ran: Value,
    note: Option<String>,
    memory_est: f64,
    peak_after: Option<u64>,
}

impl Path {
    fn median(&self) -> f64 {
        median(&mut self.times.clone())
    }
    /// Half the spread of the runs over the median.
    fn noise(&self) -> f64 {
        let (lo, hi) = self.times.iter().fold((f64::INFINITY, 0.0f64), |(l, h), &t| (l.min(t), h.max(t)));
        if self.times.len() < 2 { 0.0 } else { (hi - lo) / 2.0 / self.median() }
    }
}

/// A run of a path: seconds, the answer, converged, iterations, what ran (device, kernel, share, loop seconds).
fn run_once(s: &Session, work: Work, args: &Value) -> Result<(f64, Answer, bool, u64, Value), String> {
    let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    if work == Work::Multiway {
        let (t, j) = s.with_chosen(|| timed("postflop_solve_multiway", args))?;
        let players = |key: &str| j["players"].as_array().into_iter().flatten().map(|p| f(&p[key])).collect::<Vec<f64>>();
        let ran = json!({"device": j["run"]["device"], "kernel": j["run"].get("gpu_kernel").cloned().unwrap_or(Value::Null), "note": j["run"]["device_note"], "loop_s": t});
        return Ok((t, Answer::Players { ev: players("ev"), gain: players("best_response_gain"), pot: multiway_pot(args) }, true, j["iterations"].as_u64().unwrap_or(0), ran));
    }
    let (t, j) = match work {
        // The spot solved on the path, then its first decision locked: only the solve after the lock counts.
        Work::Locked => {
            let (_, base) = s.with_chosen(|| timed("postflop_solve", args))?;
            if base["run"]["device"] != args["device"] {
                return Ok((f64::NAN, Answer::Exact(String::new()), false, 0, json!({"device": base["run"]["device"], "note": base["run"]["device_note"]})));
            }
            let actions = base["root"]["actions"].as_array().map_or(0, Vec::len).max(1);
            let lock = json!({"handle": args["handle"], "line": "", "strategy": {"all": vec![1.0 / actions as f64; actions]}, "accuracy": args["accuracy"], "max_iterations": args["max_iterations"]});
            let (t, mut j) = s.with_chosen(|| timed("postflop_lock", &lock))?;
            for k in ["game_value", "exploitability", "pot_value"] {
                j[k] = j["after"][k].clone();
            }
            (t, j)
        }
        _ => s.with_chosen(|| timed("postflop_solve", args))?,
    };
    let run = &j["run"];
    let ran = json!({"device": run["device"], "kernel": run.get("gpu_kernel").cloned().unwrap_or(Value::Null), "gpu_share": run.get("gpu_share").cloned().unwrap_or(Value::Null), "note": run["device_note"],
                     "loop_s": run["elapsed_ms"].as_f64().map(|m| m / 1e3)});
    Ok((t, Answer::Postflop([f(&j["game_value"]["oop"]), f(&j["game_value"]["ip"]), f(&j["exploitability"])], f(&j["pot_value"])),
        run["converged"] == true, run["iterations"].as_u64().unwrap_or(0), ran))
}

/// What the pot of a 3-way spot is worth in the units of its EVs: chips, or its share of the prizes by its share of the chips.
fn multiway_pot(args: &Value) -> f64 {
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    let sum = |v: &Value| v.as_array().into_iter().flatten().map(n).sum::<f64>();
    let pot = n(&args["pot"]);
    if args["equity"]["payouts"].is_null() {
        return pot;
    }
    let chips = pot + sum(&args["others"]) + args["players"].as_array().into_iter().flatten().map(|p| n(&p["stack"])).sum::<f64>();
    pot / chips * sum(&args["equity"]["payouts"])
}

/// The decision of one class spot: the paths measured and the choice.
struct Decision {
    class: String,
    choice: tuning::TunedDevice,
    detail: Value,
    paths: Vec<Path>,
}

/// Why a path needing `need` bytes is not run in the calibration's memory `room` (None: it fits).
fn over_room(need: f64, room: Option<f64>) -> Option<String> {
    room.filter(|r| need > *r).map(|r| format!("needs about {:.0} MB, more than the {:.0} MB the calibration may use", need / 1e6, r / 1e6))
}

/// Which paths are so far behind after the warm-up (`warm`) and one run each (`first`) that more runs cannot change it: over twice the
/// fastest one's time in both, the slower of its two against the faster of theirs. Only for runs of half a second and more: a hiccup of 50 ms
/// is four times a river, and short runs cost nothing to repeat.
fn hopeless(warm: &[f64], first: &[f64]) -> Vec<bool> {
    let best = warm.iter().zip(first).map(|(w, f)| w.max(*f)).fold(f64::INFINITY, f64::min);
    warm.iter().zip(first).map(|(w, f)| w.min(*f) >= 0.5 && w.min(*f) > 2.0 * best).collect()
}

/// The solve two devices are compared on for a 3-way race: the spot in f32 storage, the kernels' own, after few iterations. At the race's 50
/// iterations a river's answer is not settled: the CPU alone gives EVs 0.2 % of the pot apart in 16 bits and in f32, and 0.14 % apart when one
/// weight of its f32 solve is moved by a millionth; up to 20 iterations that moves nothing (results/tune_every_device_2026-12-25).
fn multiway_check(args: &Value) -> Value {
    let mut a = args.clone();
    a["compress"] = json!(false);
    a["iterations"] = json!(10);
    a["check_every"] = json!(10);
    a
}

/// Whether a spot takes seconds a run: these are raced last.
fn dear(spot: &ClassSpot) -> bool {
    let street = spot.args["board"].as_str().map_or(5, |b| b.split_whitespace().collect::<String>().len() / 2);
    street == 3 || street == 4 && (spot.feature.starts_with("exact") || spot.args["cap"].as_u64() >= Some(3))
}

/// Ok(Err(why)): the class cannot be measured (the CPU path, the reference, does not fit in the memory the calibration
/// may use); the calibration goes on with the next class.
fn decide(s: &mut Session, spot: &ClassSpot, software_gpu: bool) -> Result<Result<Decision, String>, String> {
    let started = std::time::Instant::now();
    let Sized { class, cpu_need, gpu_need, tree_bytes: full } = s.with_chosen(|| sized(spot))?;
    let (class, street) = (class.key(), class.street);
    let room = memory_room(&s.machine).map(|r| r as f64);
    let (busy, throttled) = machine_state(s);
    let mut names = vec!["cpu".to_string()];
    let mut skipped = Map::new();
    if software_gpu {
        skipped.insert("gpu".into(), json!("a software GPU: never measured, never chosen"));
    } else if crate::postflop::gpu_ready() {
        names.push("gpu".into());
        match spot.work {
            // On a turn the split's runs varied by a third to more than the solve itself (M3 Pro, 2026-12-25), so it never beat the noise there.
            Work::Open if street == "turn" && s.profile != Profile::Thorough => drop(skipped.insert("both".into(), json!("the CPU+GPU split is raced on turns by the thorough profile only: its times vary by a third and more from run to run"))),
            Work::Open => names.extend(["both:0.3".into(), "both:0.5".into()]),
            Work::Locked => drop(skipped.insert("both".into(), json!("the CPU+GPU split takes no nodelocks"))),
            Work::Multiway => drop(skipped.insert("both".into(), json!("the CPU+GPU split is not on 3-way solves"))),
        }
    }
    let mut paths: Vec<Path> = Vec::new();
    for n in &names {
        let need = if n == "cpu" { cpu_need } else { gpu_need };
        if let Some(why) = over_room(need, room) {
            skipped.insert(n.clone(), json!(why));
            continue;
        }
        let mut a = spot.args.clone();
        match n.split_once(':') {
            Some((d, share)) => {
                a["device"] = json!(d);
                a["gpu_share"] = json!(share.parse::<f64>().unwrap_or(0.5));
            }
            None => a["device"] = json!(n),
        }
        paths.push(Path { name: n.clone(), args: a, times: vec![], answers: vec![], converged: true, iterations: vec![], per_iteration: vec![], ran: Value::Null, note: None, memory_est: need, peak_after: None });
    }
    // Without the CPU (the reference every path is compared with) the class is not measured (review 2026-12-20: it
    // panicked when a busy machine's memory room was under the CPU tree's size).
    if let Some(why) = over_room(cpu_need, room) {
        return Ok(Err(format!("{class} not measured: the CPU {why}")));
    }
    // Warm-up: Metal pipelines, tables; a path that does not run as asked (refused) is dropped with the reason.
    let mut kept = Vec::new();
    let mut warm = Vec::new();
    for mut p in paths {
        match s.clean(|| run_once(s, spot.work, &p.args)) {
            Ok((t, _, _, _, ran)) => {
                let want = p.name.split(':').next().unwrap_or("").to_string();
                if ran["device"] != want.as_str() {
                    skipped.insert(p.name.clone(), json!(format!("ran on the {}: {}", ran["device"].as_str().unwrap_or("?"), ran["note"].as_str().unwrap_or(""))));
                    continue;
                }
                p.ran = ran;
                warm.push(t);
                kept.push(p);
            }
            Err(e) if super::ends(&e) => return Err(e),
            Err(e) if p.name == "cpu" => return Ok(Err(format!("{class} not measured: the CPU failed: {e}"))),
            Err(e) => {
                skipped.insert(p.name.clone(), json!(e));
            }
        }
    }
    let mut paths = kept;
    // A 3-way race times 16-bit solves of too few iterations to settle, and the kernels solve them in f32: the answers differ by the storage,
    // on one device as on two (`multiway_check`). Whether the devices agree is asked of the same storage, before the solve amplifies anything.
    let mut same_answer: Vec<Result<(), String>> = vec![Ok(()); paths.len()];
    if spot.work == Work::Multiway {
        let mut cpu: Option<Answer> = None;
        for (p, same) in paths.iter().zip(&mut same_answer) {
            *same = match s.clean(|| run_once(s, spot.work, &multiway_check(&p.args))) {
                Err(e) if super::ends(&e) => return Err(e),
                Err(e) => Err(format!("the comparing solve failed: {e}")),
                // A fallback would compare the CPU with itself.
                Ok((.., ran)) if ran["device"] != p.name.as_str() => Err(format!("the comparing solve ran on the {}: {}", ran["device"].as_str().unwrap_or("?"), ran["note"].as_str().unwrap_or(""))),
                Ok((_, a, ..)) => cpu.as_ref().map_or(Ok(()), |c| agrees(c, &a, 0.0)).map(|()| {
                    cpu.get_or_insert(a);
                }),
            };
            if let (true, Err(why)) = (p.name == "cpu", &*same) {
                return Ok(Err(format!("{class} not measured: {why}")));
            }
        }
    }
    let reps = s.repeats().max(3);
    // Behind after the first run by this much: settled, and not run again.
    let mut stopped: Vec<bool> = vec![false; paths.len()];
    for r in 0..reps {
        if r == 1 {
            let first: Vec<f64> = paths.iter().map(|p| p.times.first().copied().unwrap_or(f64::INFINITY)).collect();
            stopped = hopeless(&warm, &first);
        }
        for k in 0..paths.len() {
            let i = (k + r) % paths.len();
            if stopped[i] {
                continue;
            }
            match s.clean(|| run_once(s, spot.work, &paths[i].args)) {
                Err(e) if super::ends(&e) => return Err(e),
                Ok((t, ans, conv, it, ran)) => {
                    let p = &mut paths[i];
                    if let Some(l) = ran["loop_s"].as_f64().filter(|_| it > 0) {
                        p.per_iteration.push(l / it as f64);
                    }
                    p.times.push(t);
                    p.answers.push(ans);
                    p.converged &= conv;
                    p.iterations.push(it);
                    p.peak_after = theta_runtime::os::peak_rss_bytes();
                }
                Err(e) => paths[i].note = Some(e),
            }
        }
    }
    // Without every run of the CPU there is nothing to compare with: its median of fewer, or of none, would win.
    if let Some((p, _)) = paths.iter().zip(&stopped).find(|(p, stopped)| p.name == "cpu" && (p.note.is_some() || p.times.len() < if **stopped { 1 } else { reps })) {
        return Ok(Err(format!("{class} not measured: a run on the CPU failed ({})", p.note.as_deref().unwrap_or("no time"))));
    }
    // The decision.
    let cpu = paths.iter().position(|p| p.name == "cpu").expect("the CPU path");
    let c = paths[cpu].median();
    let mut best = cpu;
    let mut entries = Map::new();
    for (i, p) in paths.iter().enumerate() {
        let m = p.median();
        let agree = if i == cpu { Ok(()) } else if spot.work == Work::Multiway { same_answer[i].clone() } else { paths[cpu].answers.iter().zip(&p.answers).try_for_each(|(a, b)| agrees(a, b, if spot.feature.contains('-') { 0.5 } else { 0.0 })) };
        let need = DEVICE_MARGIN.max(2.0 * p.noise().max(paths[cpu].noise()));
        let win = 1.0 - m / c;
        let eligible = i != cpu && p.note.is_none() && p.converged && agree.is_ok() && p.times.len() >= 3 && win >= need;
        if eligible && m < paths[best].median() {
            best = i;
        }
        entries.insert(p.name.clone(), json!({
            "median_ms": (m * 1e4).round() / 10.0, "runs_ms": p.times.iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>(),
            "noise": (p.noise() * 1e4).round() / 1e4, "win_vs_cpu": (win * 1e4).round() / 1e4, "margin_needed": if i == cpu { Value::Null } else { json!((need * 1e4).round() / 1e4) },
            "stopped": stopped[i].then_some("over twice the fastest path's time after the first run: not run again"),
            "converged": p.converged, "iterations": p.iterations, "agrees": agree.is_ok(), "disagreement": agree.err(), "error": p.note,
            "ran": p.ran, "memory_est_mb": (p.memory_est / 1e6).round(), "peak_rss_mb_after": p.peak_after.map(|b| b >> 20),
        }));
    }
    let choice = tuning::TunedDevice::from_cost_name(&paths[best].name).unwrap_or(tuning::TunedDevice::Cpu);
    let margin = 1.0 - paths[best].median() / c;
    let low = busy || throttled == Some(true);
    let detail = json!({
        "choice": choice.to_json(), "margin": (margin * 1e4).round() / 1e4, "paths": entries, "skipped": skipped,
        "target_pct": spot.args["accuracy"], "board": spot.args["board"], "tree_bytes": full as u64,
        "seconds": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0, "busy": busy, "throttled": throttled, "low_confidence": low,
        "measured": paths.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
        // Each path's cost in the unit real solves record (seconds per iteration per GB of the full tree), so auto can
        // compare them with solves later (theta_runtime::tuning::learned_device).
        // (3-way solves are not learned from: seconds per iteration.)
        "costs": paths.iter().filter(|p| !p.per_iteration.is_empty())
            .map(|p| (p.name.clone(), json!((median(&mut p.per_iteration.clone()) / if full > 0.0 { full / 1e9 } else { 1.0 } * 1e6).round() / 1e6))).collect::<Map<String, Value>>(),
        // The old keys (text tables, results scripts).
        "cpu_ms": entries.get("cpu").map(|e| e["median_ms"].clone()), "gpu_ms": entries.get("gpu").map(|e| e["median_ms"].clone()),
        "gpu_speedup": entries.get("gpu").map(|e| json!(((c / (e["median_ms"].as_f64().unwrap_or(f64::NAN) / 1e3)) * 1000.0).round() / 1000.0)),
        "agrees": entries.get("gpu").map_or(json!(true), |e| e["agrees"].clone()),
    });
    Ok(Ok(Decision { class, choice, detail, paths }))
}

/// Why there is no GPU to measure: the GPU found and what it lacks, or that the build has no GPU path (naming this
/// platform's build feature), or that there is no GPU.
pub(super) fn no_gpu_note() -> String {
    if let Some(why) = theta_study::spots::gpu_unused_reason() {
        return why;
    }
    if !cfg!(any(feature = "gpu", feature = "gpu-cubecl")) {
        return format!("no GPU path in this build ({}): the CPU", theta_study::spots::gpu_build_hint());
    }
    "no GPU found: the CPU".into()
}

/// CPU vs GPU vs both per tree class (street x size x feature x storage): see the module documentation.
/// `dear_ones`: the spots that take seconds a run ([`dear`]) and the holdout, else the others.
pub(super) fn device_classes(s: &mut Session, dear_ones: bool) -> Result<(), String> {
    let identity = theta_study::spots::gpu_identity();
    let software = identity.as_ref().is_some_and(|g| g.software);
    if !crate::postflop::gpu_ready() {
        s.knobs.entry(KNOB).or_insert_with(|| json!({"value": null, "measured": null}))["note"] = json!(no_gpu_note());
        return Ok(());
    }
    let mut table = Map::new();
    let mut detail = Map::new();
    let mut costs = Map::new();
    let mut low = false;
    let mut ended = Ok(());
    for spot in class_spots(s.profile).into_iter().filter(|c| dear(c) == dear_ones) {
        if s.device_time_up() {
            detail.insert(s.with_chosen(|| sized(&spot)).map_or_else(|_| spot.feature.clone(), |x| x.class.key()), json!({"note": "not measured: the calibration's time was used up"}));
            continue;
        }
        let key = match s.with_chosen(|| sized(&spot)) {
            Ok(x) => x.class.key(),
            Err(e) => {
                ended = Err(e);
                break;
            }
        };
        if s.take_class(&key, &mut table, &mut costs, &mut detail) {
            for c in written_under(&key).into_iter().skip(1) {
                s.take_class(&c, &mut table, &mut costs, &mut Map::new());
            }
            continue;
        }
        let d = match decide(s, &spot, software) {
            Ok(Ok(d)) => d,
            Err(e) => {
                ended = Err(e);
                break;
            }
            Ok(Err(why)) => {
                detail.insert(format!("{} {}", spot.args["board"].as_str().unwrap_or("?"), spot.feature), json!({"note": why}));
                continue;
            }
        };
        low |= d.detail["low_confidence"] == true;
        for c in written_under(&d.class) {
            table.insert(c.clone(), d.choice.to_json());
            costs.insert(c, d.detail["costs"].clone());
        }
        detail.insert(d.class, d.detail);
    }
    let mut entry = json!({"value": if table.is_empty() { Value::Null } else { Value::Object(table.clone()) }, "default": "the GPU only with exact bunching (no tuning file); an unmeasured class: the CPU",
        "workload": "postflop_solve to an exploitability target (river and turn: theta-check's river_srp / turn_srp trees; flop_small), chip EV, ICM 50/30/20, exact bunching (8-max, depth 20 bb); f32, low_memory, compact, 16-bit (chip EV and ICM; 16-bit with bunching runs on the CPU); +locked: the solve after OOP's first decision is nodelocked; solve/3: postflop_solve_multiway, 50 iterations (a flop 20)",
        "candidates": "cpu, gpu (the engine's kernel), both at the GPU's share 0.3 and 0.5 (not nodelocked nor 3-way; on turns by the thorough profile); never a software GPU",
        "rule": format!("medians of at least 3 runs after a warm-up; a path other than the CPU needs to agree, reach the target, and beat the CPU by max({:.0} %, twice the noise)", DEVICE_MARGIN * 100.0),
        "gpu": identity.as_ref().map(|g| json!({"name": g.text, "software": g.software})), "low_confidence": low, "costs": costs, "classes": detail});
    if software {
        entry["note"] = json!("a software GPU: only the CPU is measured");
    }
    // What the other parts measured before stays.
    let (costs, detail) = (entry["costs"].take(), entry["classes"].take());
    if let (Some(all), Value::Object(new)) = (s.knobs.entry(KNOB).or_insert_with(|| json!({"value": null})).as_object_mut(), entry) {
        all.extend(new.into_iter().filter(|(k, v)| !["value", "costs", "classes"].contains(&k.as_str()) && !v.is_null()));
        all.insert("low_confidence".into(), json!(low || s.low_confidence));
    }
    let map = |v: Value| v.as_object().cloned().unwrap_or_default();
    let table_len = table.len();
    super::flops::merge(s, KNOB, table, map(costs), map(detail));
    if low {
        s.low_confidence = true;
    }
    s.measured += table_len;
    ended?;
    // The holdout: other spots, every path, the regret of the choice the table makes for them.
    let holdout = if dear_ones { holdout_spots(s.profile) } else { vec![] };
    if !holdout.is_empty() {
        let mut rows = Vec::new();
        for spot in holdout {
            if s.device_time_up() {
                break;
            }
            let Ok(d) = decide(s, &spot, software)? else { continue };
            let class = theta_runtime::device::Class::parse(&d.class);
            let chosen = class.and_then(|c| s.with_chosen(|| tuning::tuned(&c))).map_or(tuning::TunedDevice::Cpu, |x| x.0);
            let name = match chosen {
                tuning::TunedDevice::Both(x) => format!("both:{}", if (x - 0.3).abs() < 0.05 { "0.3" } else { "0.5" }),
                d => d.name().to_string(),
            };
            let med = |n: &str| d.paths.iter().find(|p| p.name == n && !p.times.is_empty() && p.converged).map(Path::median);
            let fastest = d.paths.iter().filter(|p| !p.times.is_empty() && p.converged).map(|p| (p.median(), p.name.clone())).min_by(|a, b| a.0.total_cmp(&b.0));
            let excess = match (med(&name).or_else(|| med("cpu")), &fastest) {
                (Some(m), Some((f, _))) => m / f - 1.0,
                _ => f64::NAN,
            };
            rows.push(json!({"board": spot.args["board"], "class": d.class, "table_choice": name, "fastest": fastest.as_ref().map(|x| x.1.clone()),
                             "regret": (excess * 1e4).round() / 1e4, "paths": d.detail["paths"]}));
        }
        let excesses: Vec<f64> = rows.iter().filter_map(|r| r["regret"].as_f64()).collect();
        let max = excesses.iter().cloned().fold(0.0f64, f64::max);
        let mean = if excesses.is_empty() { f64::NAN } else { excesses.iter().sum::<f64>() / excesses.len() as f64 };
        s.holdout = Some(json!({"spots": rows, "max_regret": (max * 1e4).round() / 1e4, "mean_regret": (mean * 1e4).round() / 1e4}));
    }
    Ok(())
}

/// The batch device (`batch.device`): a 4-flop report (`postflop_report`, flop_small's tree, report accuracy 1.5 %
/// of the pot) with the CPU worker alone vs with a GPU worker beside it (device both); both is kept only when every
/// flop agrees with the CPU's (values within both exploitabilities + 0.2 % of the pot) and the report is faster by
/// max(5 %, twice the noise). Not measured by the quick profile (auto then keeps the CPU worker alone). The thorough profile
/// races the same report against a player model too (`flop+locked`: every flop solved a second time, nodelocked).
pub(super) fn batch_device(s: &mut Session) -> Result<(), String> {
    const KNOB: &str = "batch.device";
    if !crate::postflop::gpu_ready() {
        s.skip(KNOB, &format!("{}: the CPU worker alone", no_gpu_note()));
        return Ok(());
    }
    if theta_study::spots::gpu_identity().is_some_and(|g| g.software) {
        s.skip(KNOB, "a software GPU: the CPU worker alone");
        return Ok(());
    }
    if s.profile == Profile::Quick {
        s.skip(KNOB, "not measured by the quick profile (theta tune measures it): the CPU worker alone");
        return Ok(());
    }
    if s.take_knob(KNOB) {
        return Ok(());
    }
    let mut entry = json!({"value": {}, "default": "CPU workers only"});
    for locked in if s.profile == Profile::Thorough { &[false, true][..] } else { &[false] } {
        let name = if *locked { "flop+locked" } else { "flop" };
        let race = if s.device_time_up() { Err("not measured: the calibration's time was used up".to_string()) } else { batch_race(s, *locked)? };
        match race {
            Ok((both, detail)) => {
                entry["value"][name] = json!(if both { "both" } else { "cpu" });
                if *locked {
                    entry["locked"] = detail;
                } else if let (Some(e), Value::Object(d)) = (entry.as_object_mut(), detail) {
                    e.extend(d);
                }
            }
            Err(why) if *locked => entry["locked"] = json!({"note": why}),
            Err(why) => entry["note"] = json!(why),
        }
    }
    if entry["value"].as_object().is_none_or(Map::is_empty) {
        s.skip(KNOB, entry["note"].as_str().unwrap_or("not measured"));
        return Ok(());
    }
    s.chosen.push((KNOB.into(), entry["value"].clone()));
    s.knobs.insert(KNOB.into(), entry);
    Ok(())
}

/// The iterations of a report's flops, in order.
fn flop_iterations(report: &Value) -> Vec<Option<u64>> {
    report["flops"].as_array().into_iter().flatten().map(|f| f["iterations"].as_u64()).collect()
}

/// One race of [`batch_device`]: whether the GPU worker is kept, and the detail; the inner error: why it was not measured.
fn batch_race(s: &mut Session, locked: bool) -> Result<Result<(bool, Value), String>, String> {
    let mut spot = flop_small(1.5, 600);
    spot.as_object_mut().unwrap().remove("handle");
    spot.as_object_mut().unwrap().remove("board");
    spot["settle"] = json!(false);
    if let Some(room) = memory_room(&s.machine) {
        spot["memory_mb"] = json!(room / 1_000_000);
    }
    let flops = ["Kh7d2c", "9s8s4d", "AhJc5d", "Qc6c3s"];
    // IP bets and raises 60 % of the time; how he answers a bet is his own: the flop is solved again (no one-walk answer).
    let model = if locked { json!({"model": {"name": "tune", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}}, "player": "ip"}) } else { Value::Null };
    let report = |device: &str| json!({"spot": spot, "flops": flops, "refresh": true, "lead_raise": "", "device": device, "villain_model": model});
    let run = |device: &str| -> Result<(f64, Value), String> { s.clean(|| s.with_chosen(|| timed("postflop_report", &report(device)))) };
    let (busy, throttled) = machine_state(s);
    // Warm-up of both: it must run with a GPU worker, else both is not measured.
    let (_, warm) = run("both")?;
    if warm["run_device"]["used"] != "both" {
        return Ok(Err(format!("not measured: {}", warm["run_device"]["why"].as_str().unwrap_or("the GPU worker did not run"))));
    }
    let reps = 3;
    let mut times = [Vec::new(), Vec::new()];
    let mut outs: [Vec<Value>; 2] = [Vec::new(), Vec::new()];
    for r in 0..reps {
        for k in 0..2 {
            let i = (k + r) % 2;
            let (t, out) = run(if i == 0 { "cpu" } else { "both" })?;
            // Each flop from nothing: the CPU's flops take the same iterations in every report.
            if let (0, Some(first)) = (i, outs[0].first()) {
                if flop_iterations(first) != flop_iterations(&out) {
                    return Err(format!("the report's CPU flops did not all start from nothing: {:?}, then {:?} iterations", flop_iterations(first), flop_iterations(&out)));
                }
            }
            times[i].push(t);
            outs[i].push(out);
        }
    }
    // Each flop as a postflop answer: OOP's and IP's EV, exploitability (chips; the pot 1000).
    let pot = 1000.0;
    let answer = |row: &Value| {
        let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
        Answer::Postflop([f(&row["oop"]["ev"]), f(&row["ip"]["ev"]), f(&row["exploitability_pct"]) / 100.0 * pot], pot)
    };
    let mut disagreement = None;
    for (a, b) in outs[0].iter().zip(&outs[1]) {
        for (ra, rb) in a["flops"].as_array().into_iter().flatten().zip(b["flops"].as_array().into_iter().flatten()) {
            if let Err(e) = agrees(&answer(ra), &answer(rb), 0.0) {
                disagreement.get_or_insert(format!("{}: {e}", ra["flop"].as_str().unwrap_or("?")));
            }
        }
    }
    let noise = |t: &[f64]| {
        let m = median(&mut t.to_vec());
        let (lo, hi) = t.iter().fold((f64::INFINITY, 0.0f64), |(l, h), &x| (l.min(x), h.max(x)));
        (hi - lo) / 2.0 / m
    };
    let (c, b) = (median(&mut times[0].clone()), median(&mut times[1].clone()));
    let need = DEVICE_MARGIN.max(2.0 * noise(&times[0]).max(noise(&times[1])));
    let both = disagreement.is_none() && 1.0 - b / c >= need;
    let gpu_flops: u64 = outs[1].iter().map(|o| o["run_device"]["flops_by_device"]["gpu"].as_u64().unwrap_or(0)).sum();
    if busy || throttled == Some(true) {
        s.low_confidence = true;
    }
    Ok(Ok((
        both,
        json!({"workload": format!("postflop_report of {} flops (flop_small's tree: one 75 % bet per street, stack 3500) to 1.5 % of the pot, CPU worker alone vs a GPU worker beside it", flops.len()),
               "cpu_ms": (c * 1e4).round() / 10.0, "both_ms": (b * 1e4).round() / 10.0, "speedup": (c / b * 1000.0).round() / 1000.0,
               "margin": ((1.0 - b / c) * 1e4).round() / 1e4, "margin_needed": (need * 1e4).round() / 1e4, "busy": busy, "throttled": throttled,
               "agrees": disagreement.is_none(), "disagreement": disagreement, "gpu_flops_per_report": gpu_flops as f64 / reps as f64,
               "workers": warm["run_device"]["workers"],
               "cpu_runs_ms": times[0].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>(),
               "both_runs_ms": times[1].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>()}),
    )))
}

/// The classes the profile's spots have ([`theta_runtime::tuning_plan::MEASURED`] is held to them), nothing solved.
#[cfg(test)]
pub(super) fn planned(profile: Profile) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for spot in class_spots(profile) {
        out.extend(written_under(&sized(&spot)?.class.key()));
    }
    if profile != Profile::Quick {
        out.push("report/2/flop/*".into());
    }
    if profile == Profile::Thorough {
        out.push("report/2/flop/*+locked".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every run of a race starts from nothing: a spot solved again under one handle takes the iterations of a first solve, on every
    /// path. (The Mac, 2026-12-25: 62 iterations on a fresh handle, 10 when the CPU went on from its last answer, 62 on the GPU, which
    /// never does.) With THETA_GPU_TEST=1 and a GPU, its paths are held to it too.
    #[test]
    fn every_run_of_a_race_starts_from_nothing() {
        let s = Session::new(Profile::Default, super::super::Machine::now(), std::time::Duration::from_secs(3600), None);
        let mut devices = vec!["cpu"];
        if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") && crate::postflop::gpu_ready() {
            devices.push("gpu");
        }
        let river = |c: &ClassSpot| c.work != Work::Multiway && c.args["board"].as_str().is_some_and(|b| b.len() == 10);
        let mut spots: Vec<ClassSpot> = class_spots(Profile::Default).into_iter().filter(river).collect();
        assert!(spots.len() >= 8, "{}", spots.len());
        spots.extend([open("chipev", one_size_turn(1.0)), locked("chipev", one_size_turn(1.0))]);
        let mut wrong = Vec::new();
        for (n, spot) in spots.iter().enumerate() {
            for device in &devices {
                let mut a = spot.args.clone();
                a["device"] = json!(device);
                let mut fresh = a.clone();
                fresh["handle"] = json!(format!("fresh-{n}-{device}"));
                let (_, _, _, want, ran) = run_once(&s, spot.work, &fresh).unwrap();
                crate::call_uncached("postflop_close", &json!({"handle": fresh["handle"]})).unwrap();
                if ran["device"] != *device {
                    continue; // refused there: not raced
                }
                let got: Vec<u64> = (0..3).map(|_| run_once(&s, spot.work, &a).unwrap().3).collect();
                if got != [want; 3] {
                    wrong.push(format!("{} {:?} {} on the {device}: {got:?}, a first solve {want}", spot.args["board"], spot.work, spot.feature));
                }
            }
        }
        // The thread and split races: a fixed number of iterations, so the same answer to the bit.
        let thread_race = || match super::super::postflop(super::super::postflop_spot("Kh7d2c5s9h", 30, 2000)).unwrap().answer {
            Answer::Postflop(v, _) => v,
            _ => unreachable!(),
        };
        let (first, second) = (thread_race(), thread_race());
        if first != second {
            wrong.push(format!("the thread race: {first:?}, then {second:?}"));
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Calibration spots get format-3 classes; an exact-bunching choice is also written for tournament payoffs.
    #[test]
    fn spots_get_their_classes() {
        assert_eq!(super::spot_class(5, 1 << 20, "chipev").key(), "solve/2/river/small/chipev/none/f32");
        assert_eq!(super::spot_class(4, 1 << 20, "payoffs-16bit").key(), "solve/2/turn/small/icm/none/16bit");
        assert_eq!(super::spot_class(4, 100 << 20, "exact-lowmem").key(), "solve/2/turn/medium/chipev/exact/lowmem");
        assert_eq!(super::written_under("solve/2/turn/small/chipev/exact/f32"), ["solve/2/turn/small/chipev/exact/f32", "solve/2/turn/small/icm/exact/f32"]);
        assert_eq!(super::written_under("solve/2/turn/small/icm/none/f32"), ["solve/2/turn/small/icm/none/f32"]);
    }

    /// The race itself, whichever device wins (CI: a software one, which a calibration never races): every path has a time and agrees with
    /// the CPU, 3-way too, where the timed solves are too short to settle; a path far behind has one run and says so.
    #[test]
    fn a_race_decides_and_the_devices_agree() {
        if !std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") || !crate::postflop::gpu_ready() {
            return;
        }
        let mut s = Session::new(Profile::Default, super::super::Machine::now(), std::time::Duration::from_secs(3600), None);
        let river = || to_target("Kh7d2c5s9h", 0.5, 3000, 2000);
        for spot in [open("chipev", river()), open("marginal", marginal(river())), locked("chipev", river()), multiway(Tree3::RiverSmall, false), multiway(Tree3::RiverSmall, true), bunched(multiway(Tree3::RiverSmall, false))] {
            let d = decide(&mut s, &spot, false).unwrap().unwrap();
            let refused = &d.detail["skipped"]["gpu"];
            for (name, p) in d.detail["paths"].as_object().unwrap() {
                let runs = p["runs_ms"].as_array().unwrap().len();
                assert!(p["agrees"] == true && p["error"].is_null(), "{} {name}: {p}", d.class);
                assert_eq!(runs, 3, "{} {name}, a river: {p}", d.class);
            }
            assert!(d.detail["paths"]["gpu"].is_object() || refused.is_string(), "{}: {}", d.class, d.detail);
            eprintln!("{}: {:?}, skipped {}", d.class, d.choice, d.detail["skipped"]);
        }
    }

    /// Over twice the fastest one's time, twice: no more runs. The CPU too, where the GPU is that much faster.
    #[test]
    fn a_race_already_decided_is_stopped() {
        assert_eq!(super::hopeless(&[9.5, 4.4, 40.0], &[9.4, 4.2, 41.0]), [true, false, true]);
        assert_eq!(super::hopeless(&[8.2, 15.0], &[8.2, 15.0]), [false, false], "under twice");
        // One slow run is no decision, long or short; nor is the first GPU solve, which builds its kernels.
        assert_eq!(super::hopeless(&[0.012, 0.030], &[0.050, 0.023]), [false, false]);
        assert_eq!(super::hopeless(&[1.0, 1.2], &[4.0, 1.2]), [false, false]);
        assert_eq!(super::hopeless(&[1.0, 3.0], &[1.0, 1.2]), [false, false]);
    }

    #[test]
    fn a_path_over_the_memory_room_is_named_not_run() {
        // decide() returns the class as not measured when the CPU (its reference) is over the room, instead of
        // panicking on the missing CPU path (review 2026-12-20).
        assert!(super::over_room(300e6, Some(150e6)).unwrap().contains("300 MB"));
        assert!(super::over_room(100e6, Some(150e6)).is_none());
        assert!(super::over_room(1e12, None).is_none());
    }
}
