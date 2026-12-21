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

/// theta-preflop's flop solver for realization: theta-postflop's `realize::solve_flop_evs`, or
/// `solve_flop_evs_curve` when the request carries tournament payoffs.
pub fn solve_flop(r: &FlopRequest) -> Result<FlopEvs, String> {
    let b = &r.bets;
    let bets = theta_postflop::realize::FlopBets {
        flop: b.flop.clone(),
        turn: b.turn.clone(),
        river: b.river.clone(),
        raise: b.raise.clone(),
        donk: b.donk.clone(),
        allin: b.allin,
        cap: b.cap,
    };
    let ranges = [&r.ranges[0][..], &r.ranges[1][..]];
    let e = match &r.payoff {
        None => theta_postflop::realize::solve_flop_evs(&r.board, r.pot, r.eff_stack, &bets, ranges, r.target_pct, r.max_iterations)?,
        Some(c) => {
            let curve = theta_postflop::realize::FlopCurve { behind: c.behind, stacks: c.stacks.clone(), values: c.values.clone() };
            theta_postflop::realize::solve_flop_evs_curve(&r.board, r.pot, r.eff_stack, &bets, ranges, r.target_pct, r.max_iterations, &curve)?
        }
    };
    Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, iterations: e.iterations })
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
        let file = cache.as_deref().map(|path| theta_preflop::realize::RoundFile { path, repeatable: threads == 1 });
        let (table, report, tables) =
            theta_preflop::realize::compute(solver, &r.settings, round, file, &previous, &solve_flop, &mut progress)?;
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
        rounds.push(value);
    }
    Ok(json!({
        "settings": r.settings,
        "rounds": rounds,
        "cache": dir.map(|d| theta_preflop::realize::cache_path(&d, &key, 0).display().to_string().replace("-r0.json", "-r*.json")),
        "text": text,
    }))
}
