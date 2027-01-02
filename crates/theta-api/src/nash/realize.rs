//! `nash` with `postflop: {"type": "realization"}`: the Monte Carlo solver with exact postflop
//! values at the flop (theta-preflop `realize`, flops solved by theta-postflop). The tree has no betting after the flop; before the final
//! sampling, `rounds` times: sample, compute the realization tables from the ranges reached
//! (exact 2-way postflop solves), give them to the solver and forget the strategy sums.

use theta_runtime::error::Error;
use theta_runtime::device::Wanted;
use super::McOptions;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use theta_preflop::betting::HandSetup;
use theta_preflop::mc::{McSolver, NodeKind, Until};
use theta_preflop::realize::{FlopEvs, FlopRequest};
use theta_study::spots::min_bet::{self, MinBet, Unbound};
use theta_study::spots::CapsArgs;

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
        min_bet: r.min_bet,
    }
}

/// The device decision of a realization flop (class `realize/2/flop/<size>/<payoff>/none/f32`; the shared decision,
/// theta_postflop::flop_device): the device asked for (`THETA_DEVICE`) else auto from the tuning file. An error (an
/// unknown device, `gpu_only` without a GPU) stops the round with its reason, never a silent CPU round. A flop whose
/// class cannot be read: Ok(None), the CPU (the CPU solve then reports what is wrong with it), except under `gpu_only`.
fn flop_decision(r: &FlopRequest) -> Result<Option<theta_runtime::device::Decision>, String> {
    flop_decision_for(theta_runtime::device::requested(None)?, r)
}

/// [`flop_decision`] for the device `requested`.
fn flop_decision_for(requested: Wanted, r: &FlopRequest) -> Result<Option<theta_runtime::device::Decision>, String> {
    let ranges = [&r.ranges[0][..], &r.ranges[1][..]];
    let class = match theta_postflop::flop_device::class("realize", &r.board, r.pot, r.eff_stack, &flop_bets(r), ranges, r.payoff.is_some(), r.target.pct) {
        Ok(c) => c,
        Err(e) if requested == Wanted::GpuOnly => return Err(theta_runtime::fault::said::gpu().text(format!("{}gpu: {e}", theta_runtime::device::DEVICE_REFUSED))),
        Err(_) => return Ok(None),
    };
    theta_postflop::flop_device::decide(requested, &class).map(Some).map_err(String::from)
}

thread_local! {
    /// The last realization flop decision made on this thread (the round's report: `prepare`).
    static LAST_DECISION: std::cell::RefCell<Option<theta_runtime::device::Decision>> = const { std::cell::RefCell::new(None) };
}

/// theta-preflop's planner of a spot's flops (`theta_preflop::realize::set_flop_planner`): a GPU worker beside the CPU
/// workers where the decision uses the GPU (tuned `workers` or `gpu`, or `THETA_DEVICE=gpu`), else None (the CPU).
fn plan_flops(r: &FlopRequest) -> Result<Option<theta_runtime::workers::Plan>, Error> {
    let Some(d) = flop_decision(r)? else { return Ok(None) };
    // gpu_only: every flop on the GPU (solve_flop), no CPU workers beside it.
    let plan = (d.choice.uses_gpu() && !d.strict).then(|| theta_postflop::flop_device::plan(&d, theta_preflop::realize::FLOPS_AT_ONCE));
    LAST_DECISION.with(|l| *l.borrow_mut() = Some(d));
    Ok(plan)
}

/// theta-preflop's flop solver for realization: theta-postflop's `realize::solve_flop_evs_on` with chips or the
/// request's value curve, on the device of the worker it runs on (`theta_runtime::workers::current`: the GPU worker
/// solves on the GPU, a CPU worker on the CPU), or outside a worker queue on the decided device. A flop the GPU refuses
/// (tiny compatible ranges, memory, a GPU failure) is solved on the CPU (`solve_flop_evs_on`), except under
/// `THETA_DEVICE=gpu_only`: every flop on the GPU, and a refusal is an error with its reason.
pub fn solve_flop(r: &FlopRequest) -> Result<FlopEvs, Error> {
    use theta_postflop::realize::{FlopDevice, FlopPayoff};
    let bets = flop_bets(r);
    let ranges = [&r.ranges[0][..], &r.ranges[1][..]];
    let strict = theta_runtime::device::requested(None)? == Wanted::GpuOnly;
    // A raked cash flop (chips) is solved on the CPU only (`solve_flop_evs_raked`).
    if let (None, Some((fraction, cap))) = (&r.payoff, r.rake) {
        if strict {
            return Err(theta_runtime::fault::said::gpu().error(format!("{}gpu_only: flop {}: a raked flop is solved on the CPU", theta_runtime::device::DEVICE_REFUSED, r.board)));
        }
        let rake = theta_postflop::realize::FlopRake { fraction, cap };
        let e = theta_postflop::realize::solve_flop_evs_raked(&r.board, r.pot, r.eff_stack, &bets, ranges, r.target, r.max_iterations, rake)?;
        return Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, largest_gain: e.largest, iterations: e.iterations });
    }
    let device = match theta_runtime::workers::current() {
        _ if strict => FlopDevice::Gpu,
        Some(theta_runtime::workers::Worker::Gpu) => FlopDevice::Gpu,
        Some(theta_runtime::workers::Worker::Cpu) => FlopDevice::Cpu,
        None => flop_decision(r)?.map_or(FlopDevice::Cpu, |d| theta_postflop::flop_device::device_for(&d, None)),
    };
    let curve = r.payoff.as_ref().map(|c| theta_postflop::realize::FlopCurve { behind: c.behind, stacks: c.stacks.clone(), values: c.values.clone() });
    let payoff = match &curve {
        None => FlopPayoff::Chips,
        Some(c) => FlopPayoff::Curve(c),
    };
    let solved = theta_postflop::realize::solve_flop_evs_on(device, &r.board, r.pot, r.eff_stack, &bets, ranges, r.target, r.max_iterations, payoff)?;
    if strict {
        if let Some(why) = solved.gpu_refused {
            return Err(theta_runtime::fault::said::gpu().error(format!("{}gpu_only: flop {}: {why}", theta_runtime::device::DEVICE_REFUSED, r.board)));
        }
    }
    let e = solved.evs;
    Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, largest_gain: e.largest, iterations: e.iterations })
}

/// Whether realization flops may run on the GPU on this machine: `THETA_DEVICE` asks for it, or the tuning file has a
/// `realize/` class that uses the GPU. Such a run is not repeatable to the bit (which flops the GPU worker takes
/// depends on timing, and the GPU's f32 sums are not the CPU's 16-bit ones), so its rounds are cached apart.
fn gpu_may_realize() -> bool {
    // (A variable that names no device stops the round itself: `flop_decision`.)
    let Ok(asked) = theta_runtime::device::requested(None) else { return false };
    if asked.names_gpu() {
        return theta_postflop::realize::flop_gpu_ready().is_ok();
    }
    asked == Wanted::Auto && theta_postflop::realize::flop_gpu_ready().is_ok() && theta_runtime::tuning::device_table_uses_gpu("realize/")
}

#[derive(Clone)]
pub(crate) struct RealizeOptions {
    pub settings: theta_preflop::realize::Settings,
    pub rounds: usize,
    /// Deals before each table computation (default: `iterations`).
    pub round_iterations: Option<u64>,
    /// Where tables are cached; default `realize` in theta's cache directory, `""` for none.
    pub cache_dir: Option<String>,
    /// `postflop.nodelocks_in_rounds`: the preflop nodelocks (`locks`, `frequency_locks`, after `lock_after` deals,
    /// then `reset`) go on before the first round, so the flop values are those of the nodelocked game. Off: the
    /// rounds play the game without the nodelocks, which go on for the final sampling only
    /// (results/nodelock_flops_2026-12-22).
    pub nodelocks_in_rounds: bool,
}

/// The default of `postflop.nodelocks_in_rounds`: on (the owner's decision of 2026-12-22, a nodelock re-solves the
/// whole hand; results/nodelock_flops_2026-12-22).
pub(crate) const NODELOCKS_IN_ROUNDS_DEFAULT: bool = true;

impl RealizeOptions {
    /// Whether the rounds play with nodelocks: the setting is on and the call has some. Without nodelocks the rounds
    /// are the same either way (and share their files).
    pub(crate) fn nodelocked_rounds(&self, a: &McOptions) -> bool {
        self.nodelocks_in_rounds && (!a.locks.is_empty() || !a.frequency_locks.is_empty())
    }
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
        round_iterations: _, // through `round_deals` below
        cache_dir: _,
        nodelocks_in_rounds: _, // through `nodelocked_rounds` below
    } = r;
    let McOptions {
        device: _, // the GPU refuses a hand with realization, so the rounds are the CPU's
        until: _, // through `round_deals` below
        threads,
        sampling,
        runouts,
        rng_state,
        seed,
        max_active,
        check,
        // Without `nodelocks_in_rounds` the nodelocks go on after the rounds (`sample_monte_carlo`): the rounds are
        // the unlocked game's, and these four cannot change them. With it they are in the key (below).
        locks,
        frequency_locks,
        lock_after,
        reset,
        // Sampling after the rounds.
        more: _,
        rare_spots: _,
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
        round_deals(a, r),
        *threads == 1,
        runouts.unwrap_or(super::DEFAULT_RUNOUTS),
    );
    if solver.setup.splash != 0 {
        text.push_str(&format!("splash {}|", solver.setup.splash));
    }
    if r.nodelocked_rounds(a) {
        // In the order `apply_nodelocks` puts them on. Every field by name, so a new one does not compile until it is here.
        text.push_str(&format!("nodelocks {lock_after} {}|", *reset as u8));
        for super::FrequencyLockArgs { node, targets, edge } in frequency_locks {
            text.push_str(&format!("frequency {node:?} {targets:?} {edge:?}|"));
        }
        for super::LockArgs { node, action, range, board, buckets } in locks {
            text.push_str(&format!("lock {node:?} {action:?} {range:?} {board:?} {buckets:?}|"));
        }
    }
    // Rounds whose flops may run on the GPU are another calculation (f32 on the GPU, timing-dependent split): their own
    // files. Nothing changes for CPU-only machines (their keys stay as they were).
    // `gpu_only` refuses what the CPU would solve, so it reads no file a CPU worker or a CPU fallback may have written,
    // with a GPU here or without one.
    if theta_runtime::device::requested(None) == Ok(Wanted::GpuOnly) {
        text.push_str("gpu_only flops|");
    } else if gpu_may_realize() {
        text.push_str("gpu flops|");
    }
    for node in &solver.nodes {
        if let NodeKind::End(end) = &node.kind {
            if end.own.players.len() > 1 {
                text.push_str(&node.path_string());
                text.push('|');
            }
        }
    }
    theta_preflop::realize::key_of(&text)
}

/// The smallest bet of the flop solves, big blinds (`Settings::min_bet`): what a spot of this hand's big blind has (`theta_study::spots::min_bet`).
pub(super) fn min_bet(given: Option<MinBet>, setup: &HandSetup) -> Result<Option<f64>, String> {
    #[derive(Deserialize)]
    struct Filled {
        caps: Option<CapsArgs>,
    }
    let mut spot = json!({"big_blind": setup.grain.chips(setup.big_blind), "caps": CapsArgs { min_bet: given, ..Default::default() }});
    min_bet::fill(&mut spot).map_err(|e| format!("postflop: {e}"))?;
    let Filled { caps } = serde_json::from_value(spot).map_err(|e| e.to_string())?;
    Ok(caps.and_then(|c| c.smallest_bet()).map(|x| setup.grain.units(x) as f64 / setup.big_blind as f64))
}

/// [`min_bet`] back as the call's: chips, or that there is none, which a call that names nothing does not have.
pub(super) fn min_bet_said(big_blinds: Option<f64>, setup: &HandSetup) -> MinBet {
    big_blinds.map_or(MinBet::By(Unbound::None), |x| MinBet::Chips(setup.grain.chips((x * setup.big_blind as f64).round() as i64)))
}

/// The flop values among what the hand is built from.
pub(super) fn listed(r: &RealizeOptions, a: &McOptions) -> Result<theta_save::inputs::FlopValues, String> {
    let nets = super::leafnet::nets(&r.settings)?;
    Ok(theta_save::inputs::FlopValues::of(&r.settings, r.rounds, Some(round_deals(a, r)), r.nodelocked_rounds(a), nets))
}

/// What HRC's words of a hand say of the flop values (`engine.flopvalues`).
pub(super) fn saved_model(r: &RealizeOptions) -> Result<Value, String> {
    let mut model = json!({"type": if r.settings.leafnet { "leafnet" } else { "realization" }, "rounds": r.rounds, "settings": r.settings});
    if let Some(nets) = super::leafnet::nets(&r.settings)? {
        if let Some(two) = nets.of_two {
            (model["net"], model["net_fingerprint"]) = (two.name.into(), two.fingerprint.into());
        }
        if let Some(three) = nets.of_three {
            (model["net_of_three"], model["net_of_three_fingerprint"]) = (three.name.into(), three.fingerprint.into());
        }
    }
    Ok(model)
}

/// Refuses to sample a saved hand on when its flops were not valued as checked down: the file does not hold the flop
/// values, and the sampling would go on without them. `settings`: the file's.
pub(super) fn refuse_without_flop_values(settings: &Value) -> Result<(), String> {
    let kind = match theta_save::inputs::Inputs::among(settings)? {
        Some(list) => list.flop_values().map(|v| v.kind.clone()),
        None => super::leafnet::Valued::by_hrcs_words(settings)?.map(|v| v.kind).filter(|k| k != "off"),
    };
    kind.map_or(Ok(()), |kind| {
        Err(format!(
            "this hand was solved with postflop {kind}, and its flop values are not in the file: sampled on, every flop \
             would be checked down. To go further, solve the hand again with more iterations"
        ))
    })
}

/// Deals of each round: as many as the call's own sampling has, unless it says otherwise. A call that leaves the number to the solver says nothing of its
/// rounds: they are only to find the ranges that come to the flops.
fn round_deals(a: &McOptions, r: &RealizeOptions) -> u64 {
    r.round_iterations.unwrap_or(match a.until {
        Until::Settled => theta_study::mode::MC_DEALS,
        until => until.least(),
    })
}

/// Runs the rounds that set `solver`'s realization; the caller then samples the final round.
/// Returns the report of every round.
pub(crate) fn prepare(a: &McOptions, r: &RealizeOptions, solver: &mut McSolver) -> Result<Realized, String> {
    // (There is no answer before the last round: a stop ends the rounds, between two flops too.)
    let _watch = crate::control::current().map(|control| {
        theta_runtime::interrupt::for_now(Some(theta_runtime::interrupt::Watch { stop: control.cancel, phase: None }))
    });
    let deals = round_deals(a, r);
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
    let mut warning: Option<String> = None;
    for round in 1..=r.rounds {
        let started = std::time::Instant::now();
        let cache = dir.as_ref().map(|d| theta_preflop::realize::cache_path(d, &key, round));
        // Always sampled, also when the round's file exists: the tables depend on the ranges (which ends are
        // solved, the means, everything of the leaf net), and so do the next rounds. Until 2026-12-21 a round with
        // a file was not sampled, and its ranges were every hand playing every action equally often.
        let seed = a.seed.wrapping_add(round as u64 * 0x9e37_79b9);
        if super::branch::deal(a, solver, Until::Deals(deals), seed)?.1 {
            // (Before the last round there are no flop values to answer with.)
            return Err(theta_runtime::interrupt::stop_error().into());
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
            // gpu_only runs every flop on the GPU outside the worker queue (its loop counts them as the CPU's).
            let (cpu_flops, gpu_flops) = if d.strict { (0, cpu_flops + gpu_flops) } else { (cpu_flops, gpu_flops) };
            run.device = if d.strict { "gpu" } else if gpu_flops > 0 { "workers" } else { "cpu" }.into();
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
        for node in &mut solver.nodes {
            if let NodeKind::Decision(d) = &mut node.kind {
                d.reset(false);
            }
        }
        text.push_str(&format!(
            "realization round {round}: {} 2-way ends {} ({:.1}% of the flops seen), {} postflop solves, \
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
        if let (Some(w), None) = (&report.warning, &warning) {
            text.push_str(&format!("WARNING: {w}\n"));
            warning = Some(w.clone());
        }
        value["frequency_moved"] = json!(moved);
        if let Some(d) = device {
            value["run"] = d;
        }
        rounds.push(value);
    }
    // The seats' EVs, the deals and the visits shown are those of the final sampling: the rounds were played at other
    // flop values (the first at check-down), and without the nodelocks unless `nodelocks_in_rounds`.
    solver.count_from_here();
    Ok(Realized {
        settings: json!(r.settings),
        rounds,
        cache: dir.map(|d| theta_preflop::realize::cache_path(&d, &key, 0).display().to_string().replace("-r0.json", "-r*.json")),
        text,
        nodelocks_in_rounds: r.nodelocked_rounds(a).then_some(true),
        warning,
    })
}

/// The rounds of a hand whose flops were valued with equity realization, as its answer has them (`realization`).
#[derive(Serialize)]
pub(super) struct Realized {
    settings: Value,
    rounds: Vec<Value>,
    cache: Option<String>,
    pub text: String,
    /// Only where the rounds had nodelocks.
    #[serde(skip_serializing_if = "Option::is_none")]
    nodelocks_in_rounds: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// gpu_only never becomes a silent CPU round: without a GPU it is an error with the reason; with one, a strict
    /// GPU decision (every flop on the GPU). An unknown device is an error too; auto and cpu decide.
    #[test]
    fn gpu_only_realization_fails_with_the_reason_or_runs_on_the_gpu() {
        let r = FlopRequest {
            board: "Kh7d2c".into(),
            pot: 5.0,
            eff_stack: 15.0,
            bets: theta_preflop::realize::Bets::default(),
            min_bet: None,
            ranges: [(0..1326).map(|i| if i % 5 == 0 { 1.0 } else { 0.0 }).collect(), (0..1326).map(|i| if i % 5 == 1 { 1.0 } else { 0.0 }).collect()],
            target: 2.0.into(),
            max_iterations: 60,
            payoff: None,
            rake: None,
        };
        match theta_postflop::realize::flop_gpu_ready() {
            Err(why) => {
                let e = flop_decision_for(Wanted::GpuOnly, &r).unwrap_err();
                assert!(e.starts_with(theta_runtime::device::DEVICE_REFUSED) && e.contains(&why.to_string()), "{e}");
            }
            Ok(()) => {
                let d = flop_decision_for(Wanted::GpuOnly, &r).unwrap().unwrap();
                assert!(d.strict && d.choice.uses_gpu(), "{d:?}");
            }
        }
        assert_eq!(flop_decision_for(Wanted::Cpu, &r).unwrap().unwrap().choice, theta_runtime::device::Choice::Cpu);
        let mut bad = r.clone();
        bad.board = "Kh7d".into();
        assert!(flop_decision_for(Wanted::GpuOnly, &bad).is_err(), "a flop that cannot be sized is no silent CPU under gpu_only");
        assert!(flop_decision_for(Wanted::Auto, &bad).unwrap().is_none());
    }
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
        let r = RealizeOptions { settings, rounds, round_iterations: None, cache_dir: Some(String::new()), nodelocks_in_rounds: false };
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
