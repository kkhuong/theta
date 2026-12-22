//! `nash` with `postflop: {"type": "realization"}`: the Monte Carlo solver with exact postflop
//! values at the flop (theta-preflop `realize`, flops solved by theta-postflop). The tree has no betting after the flop; before the final
//! sampling, `rounds` times: sample, compute the realization tables from the ranges reached
//! (exact heads-up postflop solves), give them to the solver and forget the strategy sums.

use super::McOptions;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use theta_preflop::mc::{McSolver, NodeKind};
use theta_preflop::realize::{FlopEvs, FlopRequest};

fn flop_bets(r: &FlopRequest) -> theta_postflop::realize::FlopBets {
    let b = &r.bets;
    theta_postflop::realize::FlopBets {
        flop: b.flop.clone(),
        turn: b.turn.clone(),
        river: b.river.clone(),
        raise: b.raise.clone(),
        donk: b.donk.clone(),
        allin: b.allin,
        cap: b.cap,
    }
}

/// The device decision of a realization flop (class `realize/2/flop/<size>/<payoff>/none/f32`; the shared decision,
/// theta_postflop::flop_device): the device asked for (`THETA_DEVICE`) else auto from the tuning file. An error (an
/// unknown device, gpu_only without a GPU) or a flop whose class cannot be read: the CPU, as before 2026-12-22.
fn flop_decision(r: &FlopRequest) -> Option<theta_runtime::device::Decision> {
    let ranges = [&r.ranges[0][..], &r.ranges[1][..]];
    let class = theta_postflop::flop_device::class("realize", &r.board, r.pot, r.eff_stack, &flop_bets(r), ranges, r.payoff.is_some()).ok()?;
    theta_postflop::flop_device::decide(&theta_runtime::device::requested(None), &class).ok()
}

thread_local! {
    /// The last realization flop decision made on this thread (the round's report: `prepare`).
    static LAST_DECISION: std::cell::RefCell<Option<theta_runtime::device::Decision>> = const { std::cell::RefCell::new(None) };
}

/// theta-preflop's planner of a spot's flops (`theta_preflop::realize::set_flop_planner`): a GPU worker beside the CPU
/// workers where the decision uses the GPU (tuned `workers` or `gpu`, or `THETA_DEVICE=gpu`), else None (the CPU).
fn plan_flops(r: &FlopRequest) -> Option<theta_runtime::workers::Plan> {
    let d = flop_decision(r)?;
    let plan = d.choice.uses_gpu().then(|| theta_postflop::flop_device::plan(&d, theta_preflop::realize::FLOPS_AT_ONCE)).map(|mut p| {
        p.gpu_worker = true;
        p
    });
    LAST_DECISION.with(|l| *l.borrow_mut() = Some(d));
    plan
}

/// theta-preflop's flop solver for realization: theta-postflop's `realize::solve_flop_evs_on` with chips or the
/// request's value curve, on the device of the worker it runs on (`theta_runtime::workers::current`: the GPU worker
/// solves on the GPU, a CPU worker on the CPU), or outside a worker queue on the decided device. A flop the GPU refuses
/// (tiny compatible ranges, memory, a GPU failure) is solved on the CPU (`solve_flop_evs_on`).
pub fn solve_flop(r: &FlopRequest) -> Result<FlopEvs, String> {
    use theta_postflop::realize::{FlopDevice, FlopPayoff};
    let bets = flop_bets(r);
    let ranges = [&r.ranges[0][..], &r.ranges[1][..]];
    let device = match theta_runtime::workers::current() {
        Some(theta_runtime::workers::Worker::Gpu) => FlopDevice::Gpu,
        Some(theta_runtime::workers::Worker::Cpu) => FlopDevice::Cpu,
        None => flop_decision(r).map_or(FlopDevice::Cpu, |d| theta_postflop::flop_device::device_for(&d, None)),
    };
    let curve = r.payoff.as_ref().map(|c| theta_postflop::realize::FlopCurve { behind: c.behind, stacks: c.stacks.clone(), values: c.values.clone() });
    let payoff = match &curve {
        None => FlopPayoff::Chips,
        Some(c) => FlopPayoff::Curve(c),
    };
    let e = theta_postflop::realize::solve_flop_evs_on(device, &r.board, r.pot, r.eff_stack, &bets, ranges, r.target_pct, r.max_iterations, payoff)?.evs;
    Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, iterations: e.iterations })
}

/// Whether realization flops may run on the GPU on this machine: `THETA_DEVICE` asks for it, or the tuning file has a
/// `realize/` class that uses the GPU. Such a run is not repeatable to the bit (which flops the GPU worker takes
/// depends on timing, and the GPU's f32 sums are not the CPU's 16-bit ones), so its rounds are cached apart.
fn gpu_may_realize() -> bool {
    let asked = theta_runtime::device::requested(None);
    if ["gpu", "gpu_only", "both"].contains(&asked.as_str()) {
        return theta_postflop::realize::flop_gpu_ready().is_ok();
    }
    asked == "auto" && theta_postflop::realize::flop_gpu_ready().is_ok() && theta_runtime::tuning::device_table_uses_gpu("realize/")
}

#[derive(Clone)]
pub(crate) struct RealizeOptions {
    pub settings: theta_preflop::realize::Settings,
    pub rounds: usize,
    /// Deals before each table computation (default: `iterations`).
    pub round_iterations: Option<u64>,
    /// Where tables are cached; default `realize` in theta's cache directory, `""` for none.
    pub cache_dir: Option<String>,
}

/// The realization tables' directory: `cache_dir` as given, else `realize` in theta's cache directory
/// (`theta_runtime::cache::realize_dir`; until refactor phase 4 `~/.cache/theta/realize` on every system, whose
/// tables move there on first use).
fn realize_tables_dir(given: &Option<String>) -> Option<PathBuf> {
    match given.as_deref() {
        Some("") => None,
        Some(dir) => Some(PathBuf::from(dir)),
        None => theta_runtime::cache::realize_dir(),
    }
}

/// What identifies a calculation's flop solves. Derived from the whole settings: the hand and the equity model go in
/// as they are, and the options are taken apart field by field without a `..`, so a new option does not compile until
/// it is put in the key or named here as one that cannot change a round. The build is in it too: solves made by an
/// older theta (another flop solver, a bug since fixed) are not read.
fn cache_key(solver: &McSolver, r: &RealizeOptions, a: &McOptions) -> String {
    let RealizeOptions {
        settings,
        rounds: _, // each round has its own file: a run with more rounds goes on from the earlier ones
        round_iterations,
        cache_dir: _,
    } = r;
    let McOptions {
        iterations,
        threads,
        sampling,
        runouts,
        rng_state,
        seed,
        max_active,
        check,
        // The nodelocks go on after the rounds (`sample_monte_carlo`): the rounds are the unlocked game's.
        locks: _,
        frequency_locks: _,
        lock_after: _,
        reset: _,
        // Sampling after the rounds.
        more: _,
        // Nothing is bucketed without betting after the flop, and a subtree has no realization.
        abstraction: _,
        subtree: _,
        // Limits, files and what is shown.
        memory_mb: _,
        full: _,
        save: _,
        export: _,
        estimate_only: _,
        view: _,
        realize: _,
    } = a;
    let mut text = format!(
        "v2|{}|{}|{:?}|{:?}|{settings:?}|{}|{}|{sampling:?}|{}|{rng_state:?}|{seed}|{max_active:?}|{check:?}|",
        env!("CARGO_PKG_VERSION"),
        crate::cache::build_stamp(),
        solver.setup,
        solver.valuation.model,
        round_iterations.unwrap_or(*iterations),
        *threads == 1,
        runouts.unwrap_or(super::DEFAULT_RUNOUTS),
    );
    if solver.setup.splash != 0 {
        text.push_str(&format!("splash {}|", solver.setup.splash));
    }
    // Rounds whose flops may run on the GPU are another calculation (f32 on the GPU, timing-dependent split): their own
    // files. Nothing changes for CPU-only machines (their keys stay as they were).
    if gpu_may_realize() {
        text.push_str("gpu flops|");
    }
    for node in &solver.nodes {
        if let NodeKind::End(end) = &node.kind {
            if end.players.len() > 1 {
                text.push_str(&node.path_string());
                text.push('|');
            }
        }
    }
    theta_preflop::realize::key_of(&text)
}

/// What the settings of a save say of the flop values (`engine.flopvalues`).
pub(super) fn saved_model(r: &RealizeOptions) -> Value {
    json!({"type": if r.settings.leafnet { "leafnet" } else { "realization" }, "rounds": r.rounds, "settings": r.settings})
}

/// Refuses to sample a saved hand on when its flops were not valued as checked down: the file does not hold the flop
/// values, and the sampling would go on without them (until 2026-12-21 it did, without a word). `settings`: the
/// file's. A new save names its model (`off`, `leafnet` or `realization`). A save from before then does not; its
/// strategies tell whether there were rounds.
pub(super) fn refuse_without_flop_values(settings: &Value, solver: &McSolver) -> Result<(), String> {
    let again = "solve the hand again with more iterations";
    if let Some(kind) = settings["engine"]["flopvalues"]["type"].as_str() {
        if kind == "off" {
            return Ok(());
        }
        return Err(format!(
            "this hand was solved with postflop {kind}, and its flop values are not in the file: sampled on, every flop \
             would be checked down. To go further, {again}"
        ));
    }
    let checked_down = solver.subtree().is_none() && solver.nodes.iter().filter_map(|n| n.decision()).all(|d| d.street == 0);
    if checked_down && solver.strategies_restarted() {
        return Err(format!(
            "this file does not say how its flops were valued, and its strategies were restarted during the solve: by \
             postflop leafnet or realization, whose flop values the file would be missing, or by a strategy reset. The two \
             cannot be told apart, so it is not sampled on. To go further, {again}, or start over from this file with reset \
             all (flops checked down)"
        ));
    }
    Ok(())
}

/// Runs the rounds that set `solver`'s realization; the caller then samples the final round.
/// Returns the report of every round.
pub(crate) fn prepare(a: &McOptions, r: &RealizeOptions, solver: &mut McSolver) -> Result<Value, String> {
    let deals = r.round_iterations.unwrap_or(a.iterations);
    // The leaf net solves no flop: there is nothing to keep.
    let dir = realize_tables_dir(&r.cache_dir).filter(|_| !r.settings.leafnet);
    let key = cache_key(solver, r, a);
    let threads = match a.threads {
        0 => std::thread::available_parallelism().map_or(1, |t| t.get()),
        t => t,
    };
    theta_preflop::realize::set_flop_planner(plan_flops);
    let gpu_rounds = gpu_may_realize();
    let mut rounds = Vec::new();
    let mut previous = theta_preflop::realize::Tables::new();
    // Each end's share of the deals in the previous round: how far the preflop ranges still move.
    let mut last_freq: std::collections::BTreeMap<String, f64> = Default::default();
    let mut text = String::new();
    for round in 1..=r.rounds {
        let started = std::time::Instant::now();
        let cache = dir.as_ref().map(|d| theta_preflop::realize::cache_path(d, &key, round));
        // Always sampled, also when the round's file exists: the tables depend on the ranges (which ends are
        // solved, the means, everything of the leaf net), and so do the next rounds. Until 2026-12-21 a round with
        // a file was not sampled, and its ranges were every hand playing every action equally often.
        if deals > 0 {
            if threads == 1 {
                solver.run(deals);
            } else {
                solver.run_parallel(deals, threads, a.seed.wrapping_add(round as u64 * 0x9e37_79b9));
            }
        }
        let sampled = started.elapsed().as_secs_f64();
        let mut progress = |line: &str| eprintln!("{line}");
        let file = cache.as_deref().map(|path| theta_preflop::realize::RoundFile { path, repeatable: threads == 1 && !gpu_rounds });
        let _ = theta_preflop::realize::take_flop_devices();
        LAST_DECISION.with(|l| *l.borrow_mut() = None);
        let (table, report, tables) =
            theta_preflop::realize::compute(solver, &r.settings, round, file, &previous, &solve_flop, &mut progress)?;
        let [cpu_flops, gpu_flops] = theta_preflop::realize::take_flop_devices();
        // The round's device, in the run fields every path shares (theta_runtime::device::RunDevice).
        let device = LAST_DECISION.with(|l| l.borrow_mut().take()).map(|d| {
            let mut run = theta_runtime::device::RunDevice::of(&d);
            run.device = if gpu_flops > 0 { "workers" } else { "cpu" }.into();
            run.workers = Some(json!({"cpu": {"flops": cpu_flops}, "gpu": {"flops": gpu_flops}, "class": d.class}));
            run.to_json()
        });
        previous = tables;
        // Every solve of the round came from its file.
        let cached = report.postflop_solves == 0 && report.ends.iter().any(|e| e.source == "cached");
        let moved: Option<f64> = (!last_freq.is_empty()).then(|| {
            report.ends.iter().map(|e| (e.frequency - last_freq.get(&e.path).copied().unwrap_or(0.0)).abs()).sum::<f64>()
        });
        last_freq = report.ends.iter().map(|e| (e.path.clone(), e.frequency)).collect();
        solver.set_realization(Some(Arc::new(table)));
        // The strategies learnt so far valued the flop otherwise: their averages start again,
        // the regrets carry on.
        let compat = solver.setup.compat;
        for node in &mut solver.nodes {
            if let NodeKind::Decision(d) = &mut node.kind {
                d.reset(false, compat);
            }
        }
        text.push_str(&format!(
            "realization round {round}: {} heads-up ends {} ({:.1}% of the flops seen), {} postflop solves, \
             sampling {:.1} s, tables {:.1} s{}{}\n",
            report.solved,
            if r.settings.leafnet { "valued by the leaf net" } else { "solved exactly" },
            report.solved_share * 100.0,
            report.postflop_solves,
            sampled,
            report.seconds,
            if cached { " (cached)" } else { "" },
            report.change.map(|c| format!(", tables moved {:.4} of the pot (rms)", c)).unwrap_or_default()
                + &moved.map(|m| format!(", flop-end frequencies moved {:.2}% of deals", m * 100.0)).unwrap_or_default()
        ));
        eprintln!("{}", text.lines().last().unwrap_or_default());
        let mut value = serde_json::to_value(&report).map_err(|e| e.to_string())?;
        value["sampling_seconds"] = json!(sampled);
        value["cached"] = json!(cached);
        value["frequency_moved"] = json!(moved);
        if let Some(d) = device {
            value["run"] = d;
        }
        rounds.push(value);
    }
    // The seats' EVs, the deals and the visits shown are those of the final sampling: the rounds were played at other
    // flop values (the first at check-down) and without the nodelocks.
    solver.count_from_here();
    Ok(json!({
        "settings": r.settings,
        "rounds": rounds,
        "cache": dir.map(|d| theta_preflop::realize::cache_path(&d, &key, 0).display().to_string().replace("-r0.json", "-r*.json")),
        "text": text,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_preflop::betting::{AnteType, HandSetup};
    use theta_preflop::mc::{Rng, Sampling};
    use theta_preflop::nash::EquityModel;
    use theta_preflop::tree::TreeRules;

    const DEALS: u64 = 400_000;

    /// Two players at 60bb, the leaf net, `rounds` rounds and the final sampling, as `nash` runs them.
    fn solved(rounds: usize) -> McSolver {
        let load: super::super::LoadArgs = serde_json::from_value(json!({"path": "", "iterations": DEALS, "threads": 1, "seed": 5})).unwrap();
        let mut load = load;
        let mut a = load.options(Vec::new()).unwrap();
        let settings = theta_preflop::realize::Settings { leafnet: true, ..Default::default() };
        let r = RealizeOptions { settings, rounds, round_iterations: None, cache_dir: Some(String::new()) };
        a.realize = Some(r.clone());
        let mut setup = HandSetup::new(vec![600_000; 2], 10_000, 5_000, 10_000);
        setup.ante_type = AnteType::BigBlindBlindFirst;
        let rules = TreeRules::General(Default::default());
        let mut solver = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 2, &rules, Sampling::Pruned, Rng::for_worker(5, 0)).unwrap();
        solver.set_runouts(8);
        prepare(&a, &r, &mut solver).unwrap();
        super::super::montecarlo::sample_monte_carlo(&a, &mut solver, &Value::Null).unwrap();
        solver
    }

    /// The EV of the final strategies at the final flop values, played out on new deals: every action held at its
    /// average frequency, nothing learnt. Mean and standard error (big blinds, first seat) from 16 blocks.
    fn played_out(mut solver: McSolver) -> (f64, f64) {
        for node in &mut solver.nodes {
            if let NodeKind::Decision(d) = &mut node.kind {
                let average: Vec<Vec<f64>> = (0..d.buckets()).map(|b| d.average(b)).collect();
                for action in 0..d.children.len() {
                    d.lock(action, &average.iter().map(|x| x[action]).collect::<Vec<f64>>()).unwrap();
                }
            }
        }
        solver.set_rng(Rng::for_worker(99, 0));
        let blocks: Vec<f64> = (0..16)
            .map(|_| {
                solver.restart_count();
                solver.run(DEALS / 16);
                solver.ev()[0] / solver.setup.big_blind as f64
            })
            .collect();
        let mean = blocks.iter().sum::<f64>() / 16.0;
        (mean, (blocks.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 15.0 / 16.0).sqrt())
    }

    /// The EV and the deals reported are the final sampling's, however many rounds came before it.
    #[test]
    fn the_reported_ev_is_that_of_the_final_sampling() {
        for rounds in [1, 2, 4] {
            let solver = solved(rounds);
            let root = solver.nodes[0].decision().unwrap();
            assert_eq!((solver.iterations, root.visits()), (DEALS, DEALS), "{rounds} rounds: the deals of the final sampling");
            assert_eq!(root.values()[0], DEALS as f64, "the count in a save");
            let reported = solver.ev()[0] / solver.setup.big_blind as f64;
            let (ev, error) = played_out(solver);
            eprintln!("{rounds} rounds: reported {reported:.4}, played out {ev:.4} +- {error:.4}");
            // Both are samples of the same size.
            assert!((reported - ev).abs() < 4.0 * 2f64.sqrt() * error, "{rounds} rounds: reported {reported}, the final strategies make {ev} +- {error}");
        }
    }
}
