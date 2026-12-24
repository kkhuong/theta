//! The `nash` operation: request parsing, solving and presentation.

use theta_hrc::HrcSave;
use crate::Output;
use theta_preflop::betting::{format_path, AnteType, HandSetup, Straddle};
use theta_preflop::hands::{class_weight, NUM_CLASSES};
use theta_preflop::nash::{AlgorithmKind, EndKind, EquityModel, NodeKind, Solver};
use theta_preflop::range::format_range;
use theta_preflop::tree::{CheckNode, CheckRules, 
    BasicPostflop, GeneralPostflop, GeneralRules, PostflopCommon, PostflopRules, PostflopSizings, SimpleRules, Sizings,
    TreeRules,
};
use theta_preflop::abstraction::{AbstractionSet, StreetConfig};
use theta_preflop::cards::{Board, CardSet};
use serde::Deserialize;

mod branch;
mod caps;
pub(crate) mod fgsdepth;
pub(crate) mod files;
pub(crate) mod handconfig;
pub(crate) mod preview;
mod treeschema;
mod detail;
mod selection;
mod plots;
mod realize;
pub use realize::solve_flop as realize_solve_flop;
pub mod live;
mod session;
pub use detail::{load_schema, schema};
use theta_study::equity::units;
pub(crate) mod saved_line;
mod lazy;
pub use branch::{subtree_from, subtree_from_schema};
pub(crate) use branch::{bucket_source, decision_named};
use serde_json::{json, Value};

// The operation itself, split in refactor phase 6: arguments, schemas, the Monte Carlo engine's run, `load`.
mod args;
mod load;
mod montecarlo;
mod schemas;
pub use args::*;
pub use load::*;
pub(crate) use montecarlo::*;
use schemas::*;

fn strip(path: &str) -> &str {
    path.trim().trim_start_matches('[').trim_end_matches(']').trim()
}

fn apply_lock(solver: &mut Solver, lock: &LockArgs) -> Result<(), String> {
    if lock.board.is_some() || lock.buckets.is_some() {
        return Err("board and buckets of a lock are for the monte_carlo engine".into());
    }
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    let node = match &lock.node {
        Selector::Index(i) => *decisions.get(*i).ok_or_else(|| format!("there are only {} decisions", decisions.len()))?,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            *decisions
                .iter()
                .find(|&&i| strip(&solver.nodes[i].path_string()).replace(' ', "") == wanted)
                .ok_or_else(|| format!("no decision is reached by \"{label}\""))?
        }
    };
    let children = &solver.nodes[node].decision().unwrap().children;
    let action = match &lock.action {
        Selector::Index(i) => *i,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            children
                .iter()
                .position(|&c| strip(&format_path(&solver.nodes[c].edge)).replace(' ', "") == wanted)
                .ok_or_else(|| format!("the decision has no action \"{label}\""))?
        }
    };
    let range = theta_preflop::range::parse_range(&lock.range, theta_preflop::compat::mode()).ok_or("a locked range is not a valid range")?;
    let target: Vec<f64> = range.iter().map(|&x| x as f64).collect();
    solver.lock(node, action, &target)
}

/// Position names in action order.
pub use theta_study::models::preflop::seat_names;

/// One action of a decision: label, how often it is taken, the range and
/// (with `full`) the frequency of every hand class. Appends a line to `text`.
fn describe_action(edge: &[theta_preflop::betting::Action], strategy: &[f64], full: bool, text: &mut String) -> Value {
    describe(edge, strategy, true, full, text)
}

/// As [`describe_action`]; without `classes` the strategy is per bucket of a
/// card abstraction, which has no range notation, and the frequency is the
/// plain mean over the buckets.
fn describe(edge: &[theta_preflop::betting::Action], strategy: &[f64], classes: bool, full: bool, text: &mut String) -> Value {
    let label = format_path(edge);
    let label = label.trim_start_matches('[').trim_end_matches(']').to_string();
    if !classes {
        let frequency = strategy.iter().sum::<f64>() / strategy.len().max(1) as f64;
        text.push_str(&format!("  {label:<8} {:>5.1}%  (mean of {} buckets)\n", frequency * 100.0, strategy.len()));
        let mut action = json!({"action": label, "frequency": frequency, "buckets": strategy.len()});
        if full {
            action["strategy"] = json!(strategy);
        }
        return action;
    }
    let mut r = [0f32; NUM_CLASSES];
    for (c, slot) in r.iter_mut().enumerate() {
        *slot = strategy[c] as f32;
    }
    let frequency: f64 = (0..NUM_CLASSES).map(|c| strategy[c] * class_weight(c) as f64).sum::<f64>() / 1326.0;
    let notation = format_range(&r);
    text.push_str(&format!("  {label:<8} {:>5.1}%  {notation}\n", frequency * 100.0));
    let mut action = json!({"action": label, "frequency": frequency, "range": notation});
    if full {
        action["strategy"] = json!(strategy);
    }
    action
}


/// What a watched run of the enumerated engine reports besides its iterations: the factor of
/// the display unit for "Max. Exploit", and which step of a session it is (`None`: the first run).
pub(crate) struct Watch {
    pub factor: f64,
    pub step: Option<usize>,
}

/// HRC's "Max. Exploit": the largest exploitability of a player, in the display unit.
pub(crate) fn max_exploit(solver: &Solver, factor: f64) -> Result<f64, String> {
    let gains = (0..solver.setup.players()).map(|p| solver.exploitability(p)).collect::<Result<Vec<f64>, String>>()?;
    Ok(theta_runtime::gains::worst_gain(&gains)? * factor)
}

/// The progress of a run of the enumerated engine, as a job and a live session report it.
pub(crate) fn enumerated_progress(
    step: Option<usize>,
    iteration: usize,
    total: usize,
    started: std::time::Instant,
    exploit: Option<f64>,
    done: bool,
) -> Value {
    json!({
        "phase": "enumerated",
        "step": step,
        "iteration": iteration,
        "total": total,
        "fraction": iteration as f64 / total.max(1) as f64,
        "elapsed_ms": started.elapsed().as_millis() as u64,
        "status": format!("Iteration {iteration}/{total}"),
        "max_exploit": exploit,
        "done": done,
        "cancelled": false,
    })
}

/// The iterations of the enumerated engine. Under a [`crate::control::Control`] (a job) each
/// one is reported as HRC's job does ("Iteration n/N", and a few times a second `max_exploit`,
/// HRC's "Max. Exploit": the largest exploitability of a player, in the display unit) and the
/// cancel flag ends the run with what it has; the result is then that of the iterations done.
/// Returns whether it was stopped.
pub(crate) fn iterate_watched(solver: &mut Solver, count: usize, total: usize, watch: &Watch) -> Result<bool, String> {
    let Some(control) = crate::control::current() else {
        solver.iterate(count)?;
        return Ok(false);
    };
    let started = std::time::Instant::now();
    let before = total - count;
    let mut exploit: Option<f64> = None;
    let mut measured = started;
    for done in 1..=count {
        if control.cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(true);
        }
        solver.iterate(1)?;
        if let Some(progress) = &control.progress {
            let iteration = before + done;
            if done == count || exploit.is_none() || measured.elapsed().as_millis() >= 300 {
                exploit = Some(max_exploit(solver, watch.factor)?);
                measured = std::time::Instant::now();
            }
            progress(&enumerated_progress(watch.step, iteration, total, started, exploit, done == count));
        }
    }
    Ok(false)
}

/// A warning for each amount that hundredths of a chip cannot hold: the hand is played with the nearest one.
pub(crate) fn rounding_warnings(a: &NashArgs) -> Vec<Value> {
    let mut table = vec![("big_blind", a.big_blind), ("small_blind", a.small_blind), ("ante", a.ante), ("splash", a.splash)];
    if let EquityArgs::Fgs { next_level: Some(l), .. } = &a.equity {
        table.extend([("next_level.big_blind", l.big_blind), ("next_level.small_blind", l.small_blind), ("next_level.ante", l.ante)]);
    }
    let stacks = a.stacks.iter().enumerate().map(|(i, &s)| (format!("stacks[{i}]"), s));
    table
        .iter()
        .map(|&(name, x)| (name.to_string(), x))
        .chain(stacks)
        .filter_map(|(name, x)| {
            let kept = theta_study::equity::rounded(x)?;
            Some(json!({"code": "amount_rounded", "message": format!(
                "{name}: {x} was played as {kept}. Amounts are kept in hundredths of a chip: give the hand in chips (for example big_blind 100) for exact ones."
            )}))
        })
        .collect()
}

/// Adds [`rounding_warnings`] to an answer and its text.
pub(crate) fn say_rounding(rounded: &[Value], json: &mut Value, text: &mut String) {
    if rounded.is_empty() {
        return;
    }
    for w in rounded {
        text.push_str(&format!("\nwarning: {}", w["message"].as_str().unwrap_or_default()));
    }
    match json["warnings"].as_array_mut() {
        Some(list) => list.extend_from_slice(rounded),
        None => json["warnings"] = json!(rounded),
    }
}

pub fn run(a: NashArgs) -> Result<Output, String> {
    let rounded = rounding_warnings(&a);
    let mut out = solve(a)?;
    say_rounding(&rounded, &mut out.json, &mut out.text);
    Ok(out)
}

fn solve(a: NashArgs) -> Result<Output, String> {
    match prepare(a)? {
        Prepared::Done(output) => Ok(output),
        Prepared::Enumerated(mut hand) => {
            let watch = Watch { factor: hand.factor, step: None };
            let mut cancelled = iterate_watched(&mut hand.solver, hand.first, hand.first + hand.traced, &watch)?;
            if !cancelled {
                cancelled = session::run_nash(&hand.steps, &mut hand.solver, hand.seed, hand.factor)?;
            }
            report(&mut hand.solver, &hand.view, &hand.trace, &hand.json_settings, cancelled)
        }
    }
}

/// What `nash` shows of a hand of the enumerated engine, besides the hand itself.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReportArgs {
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub detail: Vec<detail::DetailArg>,
    #[serde(default)]
    pub display: Option<String>,
    #[serde(default)]
    pub nodes: Option<selection::NodesArg>,
    #[serde(default)]
    pub plots: Vec<plots::PlotArgs>,
    #[serde(default)]
    pub export: Option<crate::library::ExportArgs>,
    #[serde(default)]
    pub pio_export: Option<crate::tools::PioNashArgs>,
    #[serde(default)]
    pub json_export: Option<crate::archive::ExportOptions>,
}

/// A hand of the enumerated engine before its first run: the tree with the locks of the call.
pub(crate) struct EnumeratedHand {
    pub solver: Solver,
    /// Iterations of the first run that are still to do, and those done while tracing.
    pub first: usize,
    pub traced: usize,
    pub steps: Vec<session::Step>,
    pub seed: u64,
    /// The factor of the display unit, for "Max. Exploit".
    pub factor: f64,
    pub trace: Vec<Value>,
    /// What HRC keeps as the settings of such a hand, for `json_export`.
    pub json_settings: Value,
    pub view: ReportArgs,
}

pub(crate) enum Prepared {
    /// The Monte Carlo engine: the whole call.
    Done(Output),
    Enumerated(Box<EnumeratedHand>),
}

/// A straddle is posted by seats that are not blinds: one seat besides the blinds for a single or a button straddle
/// (heads-up the button is the small blind), two for a double. Until 2026-12-22 a short table was solved with a blind
/// posting the straddle, and a double straddle heads-up made a seat that is not there act first.
pub(crate) fn check_straddle(setup: &HandSetup) -> Result<(), String> {
    let blinds = if setup.skip_sb { 1 } else { 2 };
    let others = setup.players().saturating_sub(blinds);
    let (needed, kind) = match setup.straddle {
        Straddle::Off => return Ok(()),
        Straddle::Single => (1, "single"),
        Straddle::Button => (1, "button"),
        Straddle::Double => (2, "double"),
    };
    if others < needed {
        return Err(format!(
            "straddle: a {kind} straddle needs {needed} seat{} besides the blinds; this table has {others}",
            if needed == 1 { "" } else { "s" }
        ));
    }
    Ok(())
}

/// The device of an enumerated solve (class `preflop.nash`: the three-way updates of each iteration on the GPU, the
/// rest on the CPU): the shared decision with theta-preflop's refusals. Kept on the solver for the answer's `run` block,
/// which is written when the device was asked for, the GPU takes part, or the decision has a note or a warning.
pub(crate) fn choose_device(solver: &mut Solver, device: Option<&str>) -> Result<(), String> {
    use theta_preflop::nash_gpu;
    let requested = theta_runtime::device::requested(device);
    let tournament = !matches!(solver.valuation.model, EquityModel::ChipEv { .. });
    let class = nash_gpu::class(solver.setup.players(), solver.memory_bytes(), tournament);
    let d = nash_gpu::decide_bunched(&requested, &class, solver.setup.compat, solver.bunching())?;
    if d.choice.uses_gpu() {
        solver.use_gpu(d.strict)?;
    }
    let mut run = theta_runtime::device::RunDevice::of(&d);
    if d.choice.uses_gpu() {
        run.gpu_kernel = Some("metal-nash3".into());
    }
    if let Some(w) = &run.device_warning {
        // On stderr once per process, as heads-up does.
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| eprintln!("theta: {w}"));
    }
    let shown = requested != "auto" || d.choice.uses_gpu() || run.device_note.is_some() || run.device_warning.is_some();
    solver.run_device = shown.then_some(run);
    Ok(())
}

/// The answer's `run` block of an enumerated solve: the decision, and a GPU failure mid-solve (the rest ran on the CPU).
fn run_block(solver: &Solver) -> Option<Value> {
    let mut run = solver.run_device.clone()?;
    if let Some(g) = solver.gpu() {
        if let Some(why) = &g.failure {
            run.gpu_failure = Some(json!({"device": "gpu", "error": why}));
            run.device = "cpu".into();
        }
        run.workers = None;
    }
    Some(run.to_json())
}

/// `nash` up to the first iteration of the enumerated engine.
pub(crate) fn prepare(a: NashArgs) -> Result<Prepared, String> {
    let _building = crate::control::building();
    theta_study::equity::check_table(&a.stacks, a.big_blind, a.small_blind, a.ante, a.splash)?;
    let mut setup =
        HandSetup::new(a.stacks.iter().map(|&s| units(s)).collect(), units(a.big_blind), units(a.small_blind), units(a.ante)).with_compat(theta_preflop::compat::mode());
    setup.skip_sb = a.skip_sb;
    setup.moving_button = a.moving_button;
    setup.ante_type = match a.ante_type {
        AnteKind::Regular => AnteType::Regular,
        AnteKind::BbAnteFirst => AnteType::BigBlindAnteFirst,
        AnteKind::BbBlindFirst => AnteType::BigBlindBlindFirst,
    };
    setup.straddle = match a.straddle {
        StraddleKind::Off => Straddle::Off,
        StraddleKind::Single => Straddle::Single,
        StraddleKind::Double => Straddle::Double,
        StraddleKind::Button => Straddle::Button,
    };
    check_straddle(&setup)?;
    setup.splash = units(a.splash);
    setup.caps = caps::of_arguments(&a.tree, &a.postflop)?;
    let auto_depth = fgsdepth::of_arguments(&a.equity, a.stacks.len())?;
    let mut model = a.equity.into_model()?;
    fgsdepth::apply(&mut model, auto_depth);
    let algorithm = match a.algorithm {
        AlgorithmArg::FictitiousPlay => AlgorithmKind::FictitiousPlay,
        AlgorithmArg::CfrPlus => AlgorithmKind::CfrPlus { seed: a.seed },
    };
    let realization = a.postflop.realization();
    if realization.is_some() && a.engine != EngineArg::MonteCarlo {
        return Err("the realization postflop model needs the monte_carlo engine".into());
    }
    if realization.as_ref().is_some_and(|r| r.settings.leafnet_icm) {
        // The tournament net serves every tournament model (fed each end's value curve); without
        // one, the ICM net serves plain ICM only.
        let tour = theta_preflop::realize::leafnet::shipped_tour()?.is_some();
        if matches!(model, EquityModel::ChipEv { .. }) {
            return Err("the tournament leaf net (postflop leafnet icm: true) needs a tournament equity model (icm, mtt_icm, fgs, ...)".into());
        }
        if !tour && !matches!(model, EquityModel::Icm { bounty: None, .. }) {
            return Err("the ICM leaf net (postflop leafnet icm: true) needs ICM payouts without bounties (equity model icm); other tournament models need the tournament net (THETA_LEAFNET_TOUR)".into());
        }
    }
    let script = a.tree.script_rules()?;
    let (rules, postflop) = match &script {
        Some(script) => {
            if !matches!(a.postflop, PostflopArgs::Off | PostflopArgs::Realization { .. } | PostflopArgs::Leafnet { .. }) {
                return Err("a tree script supplies the postflop rules too: leave \"postflop\" out (or give the realization model)".into());
            }
            // The enumerated engine stops at the flop and uses the preflop functions only; so does the
            // realization model, which values the flop with exact solves instead.
            let postflop = if a.engine == EngineArg::MonteCarlo && realization.is_none() { script.postflop_rules() } else { PostflopRules::Off };
            (script.tree_rules(), postflop)
        }
        None => (a.tree.into_rules()?, a.postflop.into_rules()?),
    };
    let check = a.check_nodes.rules(model.has_bounty());
    if a.engine != EngineArg::MonteCarlo && postflop != PostflopRules::Off {
        return Err("betting after the flop needs the monte_carlo engine".into());
    }
    if a.engine == EngineArg::MonteCarlo {
        if a.device.as_deref().is_some_and(|d| d != "auto" && d != "cpu") {
            return Err("device: the monte_carlo engine runs on the CPU (the GPU runs the enumerated engine's three-way updates)".into());
        }
        if a.bunching == Some(BunchingArg::None) {
            return Err("bunching: the monte_carlo engine deals every seat a hand, so the bunching effect is always in; \"none\" is for the enumerated engine".into());
        }
        if a.trace > 0 {
            return Err("trace needs the enumerated engine".into());
        }
        if a.pio_export.is_some() {
            return Err("with the monte_carlo engine, save the hand and use the pio_export operation".into());
        }
        if a.json_export.is_some() {
            return Err("with the monte_carlo engine, save the hand and use the json_export operation".into());
        }
        if !a.plots.is_empty() {
            return Err("plots need the enumerated engine; HRC has them for enumerated hands only".into());
        }
        let options = McOptions {
            iterations: a.iterations.unwrap_or(1_000_000) as u64,
            threads: a.threads,
            memory_mb: a.memory_mb,
            sampling: a.sampling,
            runouts: a.runouts,
            rng_state: a.rng_state,
            seed: a.seed,
            max_active: a.max_active,
            check,
            full: a.full,
            save: a.save.clone(),
            abstraction: a.abstraction.clone(),
            locks: a.locks.clone(),
            frequency_locks: a.frequency_locks.clone(),
            lock_after: a.lock_after as u64,
            reset: a.lock_reset,
            subtree: a.subtree.clone(),
            more: branch::MoreOptions::new(
                a.add_branch,
                a.solve_branch,
                a.target_ci,
                a.ci_interval,
                a.save_viewer,
                Some((&rules, &postflop, a.max_active, check)),
            )?,
            export: a.export.clone(),
            estimate_only: a.estimate_only.then_some(a.estimate_limit),
            view: detail::ViewOptions { detail: a.detail.clone(), display: a.display.clone(), nodes: a.nodes.clone(), pre_hand: None, steps: a.steps.clone() },
            realize: realization,
        };
        return run_monte_carlo(&options, setup, model, &rules, &postflop, script.as_deref()).map(Prepared::Done);
    }
    if a.models.as_ref().is_some_and(|m| !m.is_null()) && a.engine == EngineArg::MonteCarlo {
        return Err("player models (models) need the enumerated engine".into());
    }
    if a.save.is_some() {
        return Err("save needs the monte_carlo engine; HRC keeps no results of enumerated hands either".into());
    }
    if a.subtree.is_some() {
        return Err("subtree needs the monte_carlo engine".into());
    }
    if !a.frequency_locks.is_empty() {
        return Err("frequency_locks need the monte_carlo engine".into());
    }
    if a.add_branch.is_some() || a.solve_branch.is_some() || a.target_ci.is_some() || a.save_viewer.is_some() {
        return Err("add_branch, solve_branch, target_ci and save_viewer need the monte_carlo engine".into());
    }
    if a.estimate_only {
        return Err("estimate_only needs the monte_carlo engine".into());
    }
    let iterations = a.iterations.unwrap_or(300);
    // What HRC keeps as the settings of such a hand (`HandSetupWizard.m1222_a`).
    let json_settings = {
        let (handdata, eqmodel) = theta_hrc::settings::hand_settings(&setup, &model);
        let mode = if rules == TreeRules::PushFold { "basic" } else { "scripted" };
        json!({
            "handdata": handdata,
            "eqmodel": eqmodel,
            "treeconfig": {"mode": mode},
            "engine": {"type": "enumerated", "maxactive": a.max_active.unwrap_or(3)},
        })
    };
    let bunching = a.bunching.map_or_else(|| theta_preflop::bunching::Bunching::default_for(setup.compat), BunchingArg::engine);
    let solver = Solver::with_rules(setup, model, a.max_active.unwrap_or(3), algorithm, &rules, check);
    rules_error(script.as_deref())?;
    let mut solver = solver?;
    solver.set_bunching(bunching)?;
    crate::control::building_done();
    choose_device(&mut solver, a.device.as_deref())?;

    // HRC's workflow: solve, lock ranges, then re-run from a fresh step size.
    if !a.locks.is_empty() {
        solver.iterate(a.lock_after)?;
        for lock in &a.locks {
            apply_lock(&mut solver, lock)?;
        }
        solver.restart();
        solver.iterations = 0;
    }
    // Player models on seats: locked reads, or trust the read (crate::models::preflop).
    if let Some(m) = a.models.as_ref().filter(|m| !m.is_null()) {
        theta_study::models::preflop::apply(&mut solver, m, iterations)?;
    }

    let mut trace = Vec::new();
    let traced = if a.full { a.trace.min(iterations) } else { 0 };
    for _ in 0..traced {
        solver.iterate(1)?;
        let step: Vec<Value> = solver.nodes.iter().filter_map(|n| n.decision()).map(|d| json!(d.strategy)).collect();
        trace.push(Value::Array(step));
    }
    let view = ReportArgs {
        full: a.full,
        detail: a.detail,
        display: a.display,
        nodes: a.nodes,
        plots: a.plots,
        export: a.export,
        pio_export: a.pio_export,
        json_export: a.json_export,
    };
    // The unit "Max. Exploit" is reported in while the iterations run.
    let factor = view.options().detail_of(&solver.valuation.model, solver.setup.big_blind, &solver.start_equity()?)?.factor();
    Ok(Prepared::Enumerated(Box::new(EnumeratedHand {
        solver,
        first: iterations - traced,
        traced,
        steps: a.steps,
        seed: a.seed,
        factor,
        trace,
        json_settings,
        view,
    })))
}

impl ReportArgs {
    fn options(&self) -> detail::ViewOptions {
        detail::ViewOptions { detail: self.detail.clone(), display: self.display.clone(), nodes: self.nodes.clone(), pre_hand: None, steps: Vec::new() }
    }
}

/// The result of `nash` for a hand of the enumerated engine as it is. With plots the tree is
/// left a little changed (a plot works on it).
pub(crate) fn report(solver: &mut Solver, a: &ReportArgs, trace: &[Value], json_settings: &Value, cancelled: bool) -> Result<Output, String> {
    let view = a.options();
    let n = solver.setup.players();
    let seats = seat_names(n, solver.setup.skip_sb);
    let mut ev = (0..n).map(|p| solver.ev(p)).collect::<Result<Vec<f64>, String>>()?;
    let mut exploit = (0..n).map(|p| solver.exploitability(p)).collect::<Result<Vec<f64>, String>>()?;
    theta_runtime::gains::worst_gain(&exploit)?;
    let mut start = solver.start_equity()?;
    let detail = view.detail_of(&solver.valuation.model, solver.setup.big_blind, &start)?;
    for values in [&mut ev, &mut exploit, &mut start] {
        detail.convert(values);
    }

    let mut text = String::new();
    for p in 0..n {
        text.push_str(&format!(
            "{:<5} start {:>10.4}  ev {:>10.4}  ({:+.4})  exploitable by {:.6}\n",
            seats[p],
            start[p],
            ev[p],
            ev[p] - start[p],
            exploit[p]
        ));
    }
    let mut nodes = Vec::new();
    let chosen = view.nodes.as_ref().map(|arg| selection::choose(&*solver, arg));
    for (index, node) in solver.nodes.iter().enumerate() {
        if chosen.as_ref().is_some_and(|c| !c.shows(index)) {
            continue;
        }
        let path = node.path_string();
        match &node.kind {
            NodeKind::Decision(d) => {
                text.push_str(&format!("\n{path} {} to act\n", seats[d.actor]));
                let mut actions = Vec::new();
                for (i, &child) in d.children.iter().enumerate() {
                    actions.push(describe_action(&solver.nodes[child].edge, &d.strategy[i], a.full, &mut text));
                }
                let mut value = json!({"path": path, "type": "decision", "player": d.actor, "seat": seats[d.actor], "actions": actions});
                detail::nash_node(solver, index, &detail, &mut value)?;
                nodes.push(value);
            }
            NodeKind::End(e) if a.full => {
                let kind = match e.kind {
                    EndKind::Uncontested => "uncontested",
                    EndKind::UncontestedPair => "uncontested_pair",
                    EndKind::UncontestedTriple => "uncontested_triple",
                    EndKind::Showdown2 => "showdown2",
                    EndKind::Showdown3 => "showdown3",
                };
                let stacks: Vec<Vec<f64>> =
                    e.states.iter().map(|s| s.stacks.iter().map(|&x| x as f64 / 100.0).collect()).collect();
                nodes.push(json!({"path": path, "type": kind, "players": node.players, "stacks": stacks, "equity": e.equity}));
            }
            NodeKind::End(_) => {}
        }
    }
    detail::mark_rare_exact(solver, &mut nodes, &seats);
    let mut value = json!({
        "seats": seats, "start_equity": start, "ev": ev, "exploitability": exploit,
        "iterations": solver.iterations, "bunching": solver.bunching().name(), "nodes": nodes,
    });
    if let Some(chosen) = &chosen {
        value["selection"] = chosen.json(&*solver);
    }
    if cancelled {
        value["cancelled"] = json!(true);
    }
    if let Some(run) = run_block(solver) {
        value["run"] = run;
    }
    detail.describe(&solver.setup, &mut value);
    theta_study::models::preflop::describe(solver, &|v: &mut [f64]| detail.convert(v), &mut value);
    if a.full {
        value["end_states"] = json!(solver.end_state_count());
    }
    if !trace.is_empty() {
        value["trace"] = Value::Array(trace.to_vec());
    }
    if let Some(export) = &a.export {
        value["export"] = crate::library::export(solver, export)?;
    }
    if let Some(pio) = &a.pio_export {
        value["pio_export"] = crate::tools::pio_of_nash(solver, pio)?;
    }
    if let Some(export) = &a.json_export {
        value["json_export"] = crate::archive::json_export_of_nash(solver, json_settings, export)?;
    }
    if !a.plots.is_empty() {
        // Last: a plot works on the tree itself.
        value["plots"] = Value::Array(plots::run(&a.plots, solver, &seats, detail.factor())?);
    }
    Ok(Output { json: value, text: text.trim_end().to_string() })
}

#[cfg(test)]
mod tests {
    use super::seat_names;

    #[test]
    fn seats() {
        assert_eq!(seat_names(2, false), ["SB", "BB"]);
        assert_eq!(seat_names(3, false), ["BU", "SB", "BB"]);
        assert_eq!(seat_names(3, true), ["CO", "BU", "BB"]);
        assert_eq!(seat_names(6, false), ["LJ", "HJ", "CO", "BU", "SB", "BB"]);
        assert_eq!(seat_names(9, false), ["UTG", "UTG+1", "UTG+2", "LJ", "HJ", "CO", "BU", "SB", "BB"]);
    }
}
