//! The `nash` operation: request parsing, solving and presentation.

use theta_runtime::err;
use theta_hrc::HrcSave;
use theta_runtime::error::{Context, Error};
use theta_runtime::warnings::Warning;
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

pub(crate) mod exact;
mod branch;
mod called;
mod caps;
pub(crate) mod fgsdepth;
mod fgsdevice;
pub(crate) mod files;
pub(crate) mod handconfig;
pub(crate) mod preview;
mod treeschema;
mod detail;
mod selection;
mod plots;
mod leafnet;
mod realize;
pub use realize::solve_flop as realize_solve_flop;
pub mod live;
mod session;
pub use detail::{load_schema, schema};
pub(crate) mod saved_line;
mod lazy;
mod rarespots;
mod unsolved;
pub(crate) mod quality;
pub use branch::{subtree_from, subtree_from_schema};
pub(crate) use branch::{bucket_source, decision_named};
use serde_json::{json, Value};
use theta_preflop::mc::{mean_of_the_solved, or_nothing, Until};

// The operation itself, split in refactor phase 6: arguments, schemas, the Monte Carlo engine's run, `load`.
pub(crate) mod amounts;
mod args;
mod load;
mod montecarlo;
mod schemas;
#[cfg(test)]
mod hrc_words_tests;
pub use args::*;
pub use load::*;
pub(crate) use montecarlo::*;
use schemas::*;
pub(crate) use selection::decision_of;

fn strip(path: &str) -> &str {
    path.trim().trim_start_matches('[').trim_end_matches(']').trim()
}

fn apply_lock(solver: &mut Solver, lock: &LockArgs) -> Result<(), Error> {
    if lock.board.is_some() || lock.buckets.is_some() {
        return Err(err!("board and buckets of a lock are for the monte_carlo engine"));
    }
    let node = selection::decision(solver, &lock.node)?;
    let action = selection::action(solver, node, &lock.action)?;
    let range = theta_preflop::range::parse_whole(&lock.range).context("a locked range")?;
    let target: Vec<f64> = range.iter().map(|&x| x as f64).collect();
    solver.lock(node, action, &target)
}

/// Nodelocks a decision of the enumerated engine to shares of the hands that get there.
fn lock_to_shares(solver: &mut Solver, lock: &FrequencyLockArgs) -> Result<Vec<Warning>, theta_runtime::error::Error> {
    if lock.edge.iter().any(|&edge| edge != 0.0) {
        return Err(theta_runtime::err!("edge: for the monte_carlo engine, which adds it to an action's value while it samples; give targets"));
    }
    let node = selection::decision(solver, &lock.node)?;
    theta_study::preflop_lock::to_shares(solver, node, &lock.wanted())
}

/// Position names in action order.
pub(crate) use theta_preflop::named::seats_of;

/// One action of a decision: label, how often it is taken, the range and
/// (with `full`) the frequency of every hand class. Appends a line to `text`.
fn describe_action(edge: &[theta_preflop::betting::Action], strategy: &[f64], full: bool, text: &mut String) -> Value {
    describe(edge, strategy, true, full, text)
}

/// A frequency in the text; no hand is solved there: a dash.
fn percent_or_none(frequency: f64) -> String {
    if frequency.is_nan() { "    - ".into() } else { format!("{:>5.1}%", frequency * 100.0) }
}

/// As [`describe_action`]; a hand that is not solved has no number in `strategy` and is left out (`unsolved`). Without `classes` the strategy is per bucket of a
/// card abstraction, which has no range notation, and the frequency is the
/// plain mean over the buckets.
fn describe(edge: &[theta_preflop::betting::Action], strategy: &[f64], classes: bool, full: bool, text: &mut String) -> Value {
    let label = format_path(edge);
    let label = label.trim_start_matches('[').trim_end_matches(']').to_string();
    if !classes {
        let frequency = mean_of_the_solved(strategy, |_| 1.0);
        text.push_str(&format!("  {label:<8} {}  (mean of {} buckets)\n", percent_or_none(frequency), strategy.len()));
        let mut action = json!({"action": label, "frequency": frequency, "buckets": strategy.len()});
        if full {
            action["strategy"] = json!(strategy);
        }
        return action;
    }
    let mut r = [0f32; NUM_CLASSES];
    for (c, slot) in r.iter_mut().enumerate() {
        *slot = or_nothing(strategy[c]) as f32;
    }
    let frequency = mean_of_the_solved(&strategy[..NUM_CLASSES], |c| class_weight(c) as f64);
    let notation = format_range(&r);
    text.push_str(&format!("  {label:<8} {}  {notation}\n", percent_or_none(frequency)));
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
pub(crate) fn max_exploit(solver: &Solver, factor: f64) -> Result<f64, Error> {
    let gains = (0..solver.setup.players()).map(|p| solver.exploitability(p)).collect::<Result<Vec<f64>, Error>>()?;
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

/// How often the progress of an enumerated solve says how exact it is, at most.
const EXPLOIT_EVERY: std::time::Duration = std::time::Duration::from_millis(300);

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
    // When it was measured last, and how long that took: no more than a tenth of the time goes into it.
    let (mut measured, mut cost) = (started, std::time::Duration::ZERO);
    for done in 1..=count {
        if control.is_cancelled() {
            return Ok(true);
        }
        solver.iterate(1)?;
        if let Some(progress) = &control.progress {
            let iteration = before + done;
            if done == count || exploit.is_none() || measured.elapsed() >= (10 * cost).max(EXPLOIT_EVERY) {
                let began = std::time::Instant::now();
                exploit = Some(max_exploit(solver, watch.factor)?);
                (measured, cost) = (std::time::Instant::now(), began.elapsed());
            }
            progress(&enumerated_progress(watch.step, iteration, total, started, exploit, done == count));
        }
    }
    Ok(false)
}

/// The warnings of a call's amounts that no grain holds: the hand is played with the nearest ones.
pub(crate) fn rounding_warnings(a: &NashArgs) -> Vec<Warning> {
    amounts::grain(a).map(|grain| theta_study::equity::rounding_warnings(&amounts::of_call(a), grain)).unwrap_or_default()
}

/// Adds warnings ([`rounding_warnings`], those of the nodelocks) to an answer and its text.
pub(crate) fn say_warnings(rounded: &[Warning], json: &mut Value, text: &mut String) {
    for line in theta_runtime::warnings::say(rounded, json) {
        text.push_str(&format!("\n{line}"));
    }
}

/// Whether the arguments can be read, without building the hand.
pub(crate) fn check(args: &serde_json::Value) -> Result<(), theta_runtime::error::Error> {
    crate::parse::<NashArgs>(args)?;
    Ok(())
}

pub fn run(a: NashArgs) -> Result<Output, String> {
    let rounded = rounding_warnings(&a);
    let mut out = solve(a)?;
    say_warnings(&rounded, &mut out.json, &mut out.text);
    Ok(out)
}

fn solve(a: NashArgs) -> Result<Output, String> {
    match prepare(a)? {
        Prepared::Done(output) => Ok(output),
        Prepared::Enumerated(mut hand) => {
            let watch = Watch { factor: hand.factor, step: None };
            let (before, started) = (hand.solver.iterations - hand.traced, std::time::Instant::now());
            let mut heard = session::Heard::default();
            let mut cancelled = iterate_watched(&mut hand.solver, hand.first, hand.first + hand.traced, &watch)?;
            if !cancelled {
                cancelled = session::run_nash(&hand.steps, &mut hand.solver, hand.seed, hand.factor, &mut heard)?;
            }
            exact::note(&mut hand.solver, before, started.elapsed().as_secs_f64());
            // (Before the answer: a plot works on the tree.)
            let unsaved = hand.save.as_ref().and_then(|path| exact::write(&mut hand.solver, &hand.json_settings, path).err());
            let mut out = report(&mut hand.solver, &hand.view, &hand.trace, &hand.json_settings, cancelled)?;
            exact::say_unsaved(unsaved, &mut out);
            hand.said.extend(heard.warnings);
            say_warnings(&hand.said, &mut out.json, &mut out.text);
            Ok(out)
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
    #[serde(default, deserialize_with = "theta_runtime::objects::list")]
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
    /// What HRC keeps as the settings of such a hand, for `json_export`, with the list it was built from, for its file.
    pub json_settings: Value,
    pub view: ReportArgs,
    pub save: Option<String>,
    /// What there is to say of the call's nodelocks.
    pub said: Vec<Warning>,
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
pub(crate) fn choose_device(solver: &mut Solver, device: Option<theta_runtime::device::Wanted>) -> Result<(), String> {
    use theta_preflop::nash_gpu;
    let requested = theta_runtime::device::requested(device)?;
    let class = solver.gpu_class();
    let d = nash_gpu::decide(requested, &class, solver.gpu_exact(), solver.gpu_refusal())?;
    if d.choice.uses_gpu() {
        solver.use_gpu(d.strict)?;
    }
    let mut run = theta_runtime::device::RunDevice::of(&d);
    if d.choice.uses_gpu() {
        run.gpu_kernel = Some("metal-nash3".into());
    }
    if let Some(w) = &run.device_warning {
        // On stderr once per process, as 2-way does.
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| eprintln!("theta: {w}"));
    }
    let shown = requested != theta_runtime::device::Wanted::Auto || d.choice.uses_gpu() || run.device_note.is_some() || run.device_warning.is_some();
    solver.run_device = shown.then_some(run);
    Ok(())
}

/// The answer's `run` block of an enumerated solve: the decision, and a GPU failure mid-solve (the rest ran on the CPU).
fn run_block(solver: &Solver) -> Option<Value> {
    let mut run = solver.run_device.clone()?;
    if let Some(g) = solver.gpu() {
        if let Some(why) = &g.failure {
            run.gpu_failure = Some(why.into());
            run.device = "cpu".into();
        }
        run.workers = None;
    }
    Some(run.to_json())
}

/// `nash` up to the first iteration of the enumerated engine.
pub(crate) fn prepare(a: NashArgs) -> Result<Prepared, String> {
    let _building = crate::control::building();
    let mut a = a;
    let mut called = called::called(&mut a)?;
    if a.models.as_ref().is_some_and(|m| !m.is_null()) && a.engine == EngineArg::MonteCarlo {
        return Err("player models (models) need the enumerated engine".into());
    }
    if a.engine == EngineArg::MonteCarlo {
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
        let more = branch::MoreOptions::new(
            a.add_branch,
            a.solve_branch,
            a.target_ci,
            a.ci_interval,
            a.save_viewer,
            Some((&called.rules.before, &called.rules.after, a.max_active, called.rules.check)),
        )?;
        let options = McOptions {
            device: a.device,
            until: match a.iterations {
                Some(n) => more.until(n as u64),
                // A hand before the flop goes on until it has settled; a calculation that begins later, or has a target of its own, has a number.
                None if a.target_ci.is_none() && a.subtree.is_none() => Until::Settled,
                None => more.until(theta_study::mode::MC_DEALS),
            },
            threads: a.threads,
            memory_mb: a.memory_mb,
            sampling: a.sampling,
            runouts: a.runouts,
            rng_state: a.rng_state,
            seed: a.seed,
            max_active: a.max_active,
            check: called.rules.check,
            full: a.full,
            save: a.save.clone(),
            abstraction: a.abstraction.clone(),
            locks: a.locks.clone(),
            frequency_locks: a.frequency_locks.clone(),
            lock_after: a.lock_after as u64,
            reset: a.lock_reset,
            subtree: a.subtree.clone(),
            more,
            rare_spots: a.rare_spots,
            export: a.export.clone(),
            estimate_only: a.estimate_only.then_some(a.estimate_limit),
            view: detail::ViewOptions { detail: a.detail.clone(), display: a.display.clone(), nodes: a.nodes.clone(), pre_hand: None, steps: a.steps.clone() },
            realize: called.realization.take(),
        };
        return run_monte_carlo(&options, &called).map(Prepared::Done);
    }
    if let Some(path) = &a.save {
        exact::check(path)?;
    }
    if a.subtree.is_some() {
        return Err("subtree needs the monte_carlo engine".into());
    }
    if a.add_branch.is_some() || a.solve_branch.is_some() || a.rare_spots.is_some() || a.target_ci.is_some() || a.save_viewer.is_some() {
        return Err("add_branch, solve_branch, rare_spots, target_ci and save_viewer need the monte_carlo engine".into());
    }
    if a.estimate_only {
        return Err(theta_runtime::fault::said::estimate().text("estimate_only needs the monte_carlo engine"));
    }
    let iterations = a.iterations.unwrap_or(theta_study::mode::ENUMERATED_ITERATIONS as _);
    // What HRC keeps as the settings of such a hand (`HandSetupWizard.m1222_a`).
    let json_settings = {
        let (handdata, eqmodel) = theta_hrc::settings::hand_settings(&called.setup, &called.model);
        let mode = if called.rules.before == TreeRules::PushFold { "basic" } else { "scripted" };
        json!({
            "handdata": handdata,
            "eqmodel": eqmodel,
            "treeconfig": {"mode": mode},
            "engine": {"type": "enumerated", "maxactive": called.rules.players_in_a_pot},
        })
    };
    let list = called.list(None, None, None)?;
    let json_settings = exact::with_the_list(json_settings, &list)?;
    let fgs = fgsdevice::FgsDevice::choose(&called.model, &called.setup, a.device, theta_preflop::nash_gpu::refusal())?;
    let solver = fgs.build(|| theta_save::setup::enumerated(&list, called.scripted(), a.seed));
    rules_error(called.script.as_deref())?;
    let mut solver = solver?;
    choose_device(&mut solver, a.device)?;

    let mut said = vec![];
    // HRC's workflow: solve, lock ranges, then re-run from a fresh step size.
    if !a.locks.is_empty() || !a.frequency_locks.is_empty() {
        let mut by_ev = vec![];
        for lock in a.frequency_locks.iter().filter(|lock| lock.wanted().iter().any(Option::is_some)) {
            by_ev.push(selection::decision(&solver, &lock.node)?);
        }
        theta_runtime::interrupt::phase("before_nodelocks")?;
        solver.iterate(a.lock_after)?;
        match a.lock_after {
            _ if by_ev.is_empty() => {}
            1.. => said.extend(theta_study::preflop_lock::evs_carry(&solver, &by_ev)?),
            0 => said.extend(theta_study::preflop_lock::solve_until_evs_carry(&mut solver, &by_ev, iterations.max(theta_study::mode::ENUMERATED_ITERATIONS as usize))?),
        }
        for lock in &a.locks {
            apply_lock(&mut solver, lock)?;
        }
        for lock in &a.frequency_locks {
            solver.iterate(0)?;
            said.extend(lock_to_shares(&mut solver, lock)?);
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
        let step: Vec<Value> = solver.nodes.iter().filter_map(|n| n.decision()).map(|d| json!(d.own.strategy)).collect();
        trace.push(Value::Array(step));
    }
    crate::control::building_done();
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
    let factor = view.options().detail_of(&solver.valuation.model, &solver.setup, &solver.start_equity()?)?.factor();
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
        save: a.save,
        said,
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
    let seats = seats_of(&solver.setup);
    let mut ev = (0..n).map(|p| solver.ev(p)).collect::<Result<Vec<f64>, Error>>()?;
    let mut exploit = (0..n).map(|p| solver.exploitability(p)).collect::<Result<Vec<f64>, Error>>()?;
    theta_runtime::gains::worst_gain(&exploit)?;
    let mut start = solver.start_equity()?;
    let detail = view.detail_of(&solver.valuation.model, &solver.setup, &start)?;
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
                    actions.push(describe_action(&solver.nodes[child].edge, &d.own.strategy[i], a.full, &mut text));
                }
                let mut value = json!({"path": path, "type": "decision", "player": d.actor, "seat": seats[d.actor], "actions": actions});
                detail::nash_node(solver, index, &detail, &mut value)?;
                nodes.push(value);
            }
            NodeKind::End(e) if a.full => {
                let kind = match e.own.kind {
                    EndKind::Uncontested => "uncontested",
                    EndKind::UncontestedPair => "uncontested_pair",
                    EndKind::UncontestedTriple => "uncontested_triple",
                    EndKind::Showdown2 => "showdown2",
                    EndKind::Showdown3 => "showdown3",
                };
                let stacks: Vec<Vec<f64>> =
                    e.own.states.iter().map(|s| s.stacks.iter().map(|&x| solver.setup.grain.chips(x)).collect()).collect();
                nodes.push(json!({"path": path, "type": kind, "players": node.players(), "stacks": stacks, "equity": e.own.equity.iter().map(|v| detail.in_chips(v)).collect::<Vec<_>>()}));
            }
            NodeKind::End(_) => {}
        }
    }
    detail::mark_rare_exact(solver, &mut nodes, &seats);
    let pot_swings = detail.pot_swings_at_the_start(&solver.valuation.model, &solver.setup)?;
    let quality = quality::of_enumerated(solver, &exploit, &quality::at_stake(pot_swings.clone(), &start), cancelled, &mut nodes);
    let mut value = json!({
        "seats": seats, "start_equity": start, "ev": ev, "exploitability": exploit,
        "iterations": solver.iterations, "bunching": solver.bunching().name(), "nodes": nodes,
    });
    if let Some(chosen) = &chosen {
        value["selection"] = chosen.json(&*solver);
    }
    value["pot_swings"] = json!(pot_swings);
    theta_runtime::control::mark_stopped(&mut value, cancelled);
    if let Some(run) = run_block(solver) {
        value["run"] = run;
    }
    fgsdevice::describe(solver.valuation.fgs_device(), &mut value);
    detail.describe(&solver.setup, &mut value);
    theta_study::models::preflop::describe(solver, &|v: &mut [f64]| detail.convert(v), &mut value);
    if a.full {
        value["end_states"] = json!(solver.end_state_count());
    }
    if !trace.is_empty() {
        value["trace"] = Value::Array(trace.to_vec());
    }
    if let Some(export) = &a.export {
        value["export"] = crate::library::export(solver, export, &quality)?;
    }
    if let Some(pio) = &a.pio_export {
        value["pio_export"] = crate::tools::pio_of_nash(solver, pio)?;
    }
    if let Some(export) = &a.json_export {
        value["json_export"] = crate::archive::json_export_of_nash(solver, &theta_save::inputs::without_ours(json_settings), export, quality.clone())?;
    }
    if !a.plots.is_empty() {
        // Last: a plot works on the tree itself.
        value["plots"] = Value::Array(plots::run(&a.plots, solver, &seats, detail.factor())?);
    }
    let mut text = text.trim_end().to_string();
    quality.put(&mut value, &mut text);
    Ok(Output { json: value, text })
}

#[cfg(test)]
mod tests {
    use theta_preflop::positions::seat_names;

    #[test]
    fn seats() {
        assert_eq!(seat_names(2, false), ["SB", "BB"]);
        assert_eq!(seat_names(3, false), ["BU", "SB", "BB"]);
        assert_eq!(seat_names(3, true), ["CO", "BU", "BB"]);
        assert_eq!(seat_names(6, false), ["LJ", "HJ", "CO", "BU", "SB", "BB"]);
        assert_eq!(seat_names(9, false), ["UTG", "UTG+1", "UTG+2", "LJ", "HJ", "CO", "BU", "SB", "BB"]);
    }
}
