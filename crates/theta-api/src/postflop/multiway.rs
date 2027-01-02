//! `postflop_solve_multiway`'s JSON: arguments -> theta-postflop's 3-player mode (`theta_postflop::multiway`)
//! -> result. `solve(args) -> Result<Value, String>`; the arguments are documented in
//! docs/reference/multiway.md. Was theta-multiway's `json.rs` (refactor phase 2). The hand-end valuation
//! (chip EV, ICM, MTT ICM, satellites, FGS, bounties) is theta-preflop's `Valuation`, handed to the engine as
//! an `EndValue` ([`PreflopValue`]).

mod amounts;
mod estimate;
/// What a spot is built from, everything filled in: what a file holds.
pub mod inputs;
#[cfg(test)]
mod inputs_tests;
mod filled_in;
pub(crate) mod order;
mod put_in;
mod quality;
mod suits;
mod typed;

use theta_runtime::warnings::Warning;
use serde_json::{json, Map, Value};
use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::{combo_cards, combo_str, parse_board};
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
use theta_postflop::gpu_multiway_route as route;
use theta_postflop::multiway::run;
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::method::CfrVariant;
use theta_postflop::multiway::solver::{Build, Game};
use theta_postflop::multiway::tree::{fmt_units, walk, Caps, TreeConfig};
use theta_postflop::range::Range;
use theta_postflop::support::{refusal, Ask, Payoff, Rows, Solver};
use theta_preflop::betting::{EndState, HandSetup};
use theta_preflop::grain::Grain;
use theta_preflop::nash::{EquityModel, Valuation};
use filled_in::{amounts, filled_in, range_of};
use typed::Compress;
mod saving;
pub use order::{as_they_act, in_any_order};
pub use saving::{Contents, Target};
pub use typed::Call;

/// theta-preflop's hand-end valuation as the postflop engine's [`EndValue`].
pub struct PreflopValue {
    pub setup: HandSetup,
    pub valuation: Valuation,
    /// `parts_of_steps`.
    pub parts: i64,
}

impl EndValue for PreflopValue {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, theta_runtime::error::Error> {
        let state = EndState { stacks: end.stacks.clone(), split: end.split, busted_by: end.busted_by.clone(), contestants: end.contestants };
        let mut values = self.valuation.end(&self.setup, &state)?;
        // Chip EV in the caller's chips, whatever the grain the hand is counted in.
        if self.chip_ev() {
            values.iter_mut().for_each(|v| *v = self.setup.grain.value(*v) / self.parts as f64);
        }
        Ok(values)
    }
    fn chip_ev(&self) -> bool {
        matches!(self.valuation.model, EquityModel::ChipEv { .. })
    }
}

/// As `nash`'s `grain_of_call`, for a call of this operation.
pub(crate) fn grain_of_call(args: &Value) -> Grain {
    let read = || Call::read(args).map_err(String::from).and_then(|c| filled_in::counted(&c, &amounts(&c, &c.equity()?)?));
    read().unwrap_or_default()
}

pub struct Parsed {
    pub cfg: TreeConfig,
    pub ranges: Vec<Vec<f32>>,
    pub names: Vec<String>,
    pub payoff: PayoffModel,
    pub chip_ev: bool,
    /// Amounts that no grain holds, for the answer.
    pub warnings: Vec<Warning>,
    /// The payoff model and the `tournament` block in words for a file (`theta_preflop::named`).
    pub payoffs: Value,
    pub tournament: Value,
    /// What all of it was built from.
    pub inputs: inputs::Inputs,
}

impl Parsed {
    /// Refuses a spot no hands can be dealt in.
    fn check_deals(&self, bunching: Option<&Bunching>) -> Result<(), String> {
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let ranges: Vec<&[f32]> = self.ranges.iter().map(Vec::as_slice).collect();
        theta_postflop::deals::check(&names, &ranges, &self.cfg.board, bunching).map_err(String::from)
    }

    /// What the solve is made of, for `support`. (Storage by itself, `packed` None, is 16 bits or f32: tested alike, and refused, where it is, once it is chosen.)
    fn asks(&self, evaluator: Kind, algorithm: CfrVariant, packed: Option<bool>, low_memory: bool, bunching: bool) -> Ask {
        let payoff = if !self.chip_ev {
            Payoff::Tournament
        } else if self.payoff.rake.is_some() {
            Payoff::Rake
        } else {
            Payoff::Chips
        };
        Ask {
            players: self.ranges.len(),
            rows: if packed == Some(false) { Rows::F32 } else { Rows::Sixteen },
            sums: !low_memory,
            method: algorithm,
            payoff,
            bunching: bunching.then_some(BunchingMethod::Marginal),
            evaluator,
            ..Ask::PLAIN
        }
    }

    fn new_game(&self, how: &Build) -> Result<Game, String> {
        theta_postflop::multiway::inputs::Spot { tree: &self.cfg, ranges: &self.ranges, payoff: &self.payoff }.game(how).map_err(String::from)
    }
}

/// Takes the folded players' cards out of the deck of a game that has not begun.
fn count_folded(g: &mut Game, bunching: Option<&Bunching>) -> Result<(), String> {
    bunching.map_or(Ok(()), |b| g.set_bunching(b.folded(), &|m| b.rho_mask(m)).map_err(String::from))
}

/// What the program adds to a call, which nobody can type: they would win over the spot the call names.
#[derive(Default)]
pub struct Beside {
    /// The file whose numbers go in (`postflop_load_multiway`), and what it says: its game, and of the call only the players' names, how it runs and the
    /// locks. What a call that goes on with it does not name of how a solve runs is as the file's was.
    pub file: Option<(String, Contents)>,
    /// What the file says and this Theta passes over: said first in the answer's notes on it.
    pub passed_over: Vec<String>,
    /// Who folded, as `bunching` says it, for the list of a call.
    pub folds: Option<Value>,
    /// The call's `seats`: who posted what, for the pots made before the board.
    pub seats: Option<theta_study::spots::bunching::Seats>,
}

/// Every player's range of a spot (1326 weights each).
pub fn ranges(call: &Call, beside: &Beside) -> Result<Vec<Vec<f32>>, String> {
    if let Some((_, said)) = &beside.file {
        return inputs::ranges(&said.inputs);
    }
    call.players.iter().enumerate().map(|(i, p)| range_of(p, i)).collect()
}

fn name_of(p: &typed::Player, i: usize) -> String {
    p.name.clone().unwrap_or_else(|| unnamed(i))
}

/// What a player without a name is called, by number.
fn unnamed(player: usize) -> String {
    format!("P{player}")
}

/// A call, whose players can sit as it says.
pub fn read(args: &Value) -> Result<Call, theta_runtime::error::Error> {
    let call = Call::read(args)?;
    call.check_seats()?;
    Ok(call)
}

/// The spot of a call.
pub fn parse(args: &Value) -> Result<Parsed, String> {
    parse_with(&read(&as_they_act(args))?, &Beside::default())
}

fn parse_with(call: &Call, beside: &Beside) -> Result<Parsed, String> {
    let depth = |k: &str| call.equity.as_ref().and_then(|e| e.get(k)).is_some_and(|v| !v.is_null());
    let depth_ruled = !depth("depth") || depth("depth_rules");
    // Suit isomorphism: on unless asked off, or with node locks / MCCFR (which need every card).
    let isomorphism = call.isomorphism.unwrap_or(true) && call.locks.as_ref().is_none_or(Vec::is_empty) && call.algorithm != Some(CfrVariant::Mccfr);
    let (inputs, warnings) = match &beside.file {
        Some((_, said)) => (said.inputs.clone(), vec![]),
        None => filled_in(call, beside.folds.as_ref(), beside.seats.as_ref().or(call.seats.as_ref()))?,
    };
    let built = inputs::build(inputs, isomorphism, depth_ruled);
    let mut parsed = match &beside.file {
        Some((path, _)) => built.map_err(|e| format!("{path}: settings.inputs: {e}"))?,
        None => built?,
    };
    for (i, p) in call.players.iter().enumerate().take(parsed.names.len()) {
        parsed.names[i] = name_of(p, i);
    }
    parsed.warnings = warnings;
    let table = beside.seats.as_ref().or(call.seats.as_ref()).map_or_else(Default::default, |seats| seats.table());
    parsed.warnings.extend(order::unsure(&parsed.names, table).filter(|_| call.players.iter().any(|p| p.seat.is_none())));
    Ok(parsed)
}

/// The nodelocks of a call, the players by number.
fn locks(call: &Call, names: &[String]) -> Result<Vec<typed::Lock>, String> {
    call.locks.iter().flatten().map(|l| Ok(typed::Lock { player: typed::Who::At(l.at(names)?), ..l.clone() })).collect()
}

pub fn solve(args: Value) -> Result<Value, String> {
    solve_with(read(&as_they_act(&args))?, None, &Beside::default())
}

/// `solve` with the folded players' cards (`bunching`) out of the deck.
pub fn solve_with(call: Call, bunching: Option<&Bunching>, beside: &Beside) -> Result<Value, String> {
    let t0 = std::time::Instant::now();
    // (Until 2026-12-27 a call could name a file here: its numbers went into the game of the call, and other folded players or payouts were not seen.)
    if !call.load.is_null() {
        return Err("load: a saved pot goes on by postflop_load_multiway (file, iterations), as the game its file says".into());
    }
    let (file, said) = (beside.file.as_ref().map(|f| f.0.as_str()), beside.file.as_ref().map(|f| &f.1));
    let mut parsed = parse_with(&call, beside)?;
    // What is wrong with the save is said before the solve, not after it.
    if let Some(path) = &call.save {
        theta_study::spots::blinds::for_a_file(parsed.inputs.blinds()?.ante)?;
        theta_runtime::files::check_writable(std::path::Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    }
    parsed.check_deals(bunching)?;
    let low_memory = call.low_memory.unwrap_or(false);
    let aim = Target::of(&call, said.map(|s| &s.target), low_memory)?;
    let kind = aim.evaluator;
    let max_mem = match call.memory_limit_mb {
        Some(mb) => (mb * 1048576.0) as usize,
        None => theta_postflop::multiway::solver::default_memory_limit(),
    };
    let (iterations, target, every) = (aim.max_iterations, aim.accuracy_pct, aim.check_every);
    let detail = call.detail_depth.unwrap_or(1);
    // 0 or absent: theta's thread setting (THETA_THREADS, else every core).
    let threads = theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::Multiway, call.threads.unwrap_or(0));
    // 16-bit storage by default (half the memory, same convergence on the benchmarks); MCCFR
    // needs f32, so it keeps "auto" (f32 unless only 16-bit fits).
    let algorithm = call.algorithm.unwrap_or(CfrVariant::Dcfr);
    let compress = match call.compress {
        None => (algorithm != CfrVariant::Mccfr).then_some(true),
        Some(Compress::Said(b)) => Some(b),
        Some(Compress::By(typed::Auto::Auto)) => None,
    };
    // Absent: auto (the owner 2026-12-25; before, the CPU).
    let named = call.device;
    let device = route::Device::asked(named)?;
    let of_the_file = |k: String, e: String| file.map_or(e.clone(), |path| format!("{path}: {k}: {e}"));
    let ask = parsed.asks(kind, algorithm, compress, low_memory, bunching.is_some());
    let how = Build { evaluator: kind, bunching: bunching.is_some(), max_memory: max_mem, compress };
    if file.is_none() {
        suits::written_out(&mut parsed, &ask, &how)?;
    }
    let parsed = parsed;
    if call.estimate_only.unwrap_or(false) {
        return estimate::of(&parsed, estimate::Run { threads, iterations, every, how });
    }
    // The game as the arguments give it (setup, locks, a save): built once, and again only when the GPU fails during
    // the solve (`route::solve` then solves it from the start on the CPU).
    // The game, its timed unlocks and the save it was loaded from.
    type Built = (Game, Vec<(u32, String)>, Option<theta_postflop::multiway::save::Index>);
    let make = || -> Result<Built, String> {
        // A save is opened in the storage it was solved in where that fits (docs/reference/saves.md), else as the arguments say.
        let saved = match file {
            Some(path) if !matches!(call.compress, Some(Compress::Said(_))) => theta_postflop::multiway::save::Index::read_file(path).map(|i| Some(i.words.compressed))?,
            _ => None,
        };
        let new = |compress| parsed.new_game(&Build { compress, ..how });
        let build = || match saved.map(|c| new(Some(c))) {
            Some(Ok(g)) => Ok(g),
            _ => new(compress),
        }
        .map_err(|e| saving::too_large(file, &parsed, &how, e));
        let mut g = if low_memory && algorithm != CfrVariant::Mccfr { theta_postflop::multiway::solver::build_without_sums(build)? } else { build()? };
        g.algorithm = algorithm;
        if let Some(why) = refusal(&Ask { sums: !low_memory, ..Ask::of_many(&g) }, Solver::ManyCpu) {
            return Err(why.text);
        }
        if low_memory {
            g.set_last_iterate();
        }
        count_folded(&mut g, bunching)?;
        let mut unlock_at: Vec<(u32, String)> = vec![];
        for (i, l) in locks(&call, &parsed.names)?.into_iter().enumerate() {
            let mut put = || -> Result<(), String> {
                let a = theta_postflop::multiway::tree::find_mut(&mut g.root, &l.line, parsed.cfg.chip)?;
                let tokens = a.tokens(parsed.cfg.chip);
                let mut strategy = vec![vec![0f32; 1326]; tokens.len()];
                for (tok, w) in &l.strategy {
                    let i = tokens.iter().position(|t| t == tok).ok_or(format!("line '{}' has no action '{tok}' ({})", l.line, tokens.join(" ")))?;
                    strategy[i] = w.each().map_err(|e| format!("strategy {tok}: {e}"))?;
                }
                let mask = match &l.combos {
                    Some(m) => m.each()?.iter().map(|&x| x > 0.0).collect::<Vec<bool>>(),
                    None => (0..1326).map(|c| strategy.iter().any(|s| s[c] > 0.0)).collect(),
                };
                g.lock(&l.line, l.at(&parsed.names)?, &strategy, &mask)?;
                if let Some(u) = l.until_iteration {
                    unlock_at.push((u, l.line.clone()));
                }
                Ok(())
            };
            put().map_err(|e| of_the_file(format!("settings.locks[{i}] (line, player, strategy, combos)"), e))?;
        }
        // A save of this game (`save::save`): its regrets, strategy sums, locks and iteration count.
        let loaded = match file {
            Some(path) => {
                let said = g.nodelocks();
                let index = theta_postflop::multiway::save::install_file(&mut g, path)?;
                saving::same_locks(said, g.nodelocks(), &unlock_at, index.iteration()).map_err(|e| of_the_file("settings.locks".into(), e))?;
                Some(index)
            }
            None => None,
        };
        let said = std::mem::replace(&mut g.notes.tournament, parsed.tournament.clone());
        if !said.is_null() && !g.notes.tournament.is_null() {
            theta_preflop::named::keep(&said, &mut g.notes.tournament);
        }
        Ok((g, unlock_at, loaded))
    };
    let run = || -> Result<Value, String> {
        let (mut g, unlock_at, loaded) = {
            let _watched = crate::control::building();
            theta_runtime::interrupt::phase("tree")?;
            let made = make()?;
            theta_runtime::interrupt::check()?;
            made
        };
        // Before the solve: a line that is not there must not cost one.
        for line in call.lines.iter().flatten() {
            theta_postflop::multiway::tree::find(&g.root, line, parsed.cfg.chip).map_err(|e| format!("lines: {e}"))?;
        }
        if iterations as u64 > g.iterations as u64 {
            g.notes.may_solve_on("solve the spot again without load (postflop_solve_multiway with the file's settings)")?;
        }
        let (solving, before) = (std::time::Instant::now(), g.iterations as u64);
        let (mut notes, as_paid) = saving::read_with(loaded.as_ref().zip(said), &g, &parsed)?;
        let build_s = t0.elapsed().as_secs_f64();
        let pot = parsed.cfg.pot as f64 / parsed.cfg.chip as f64;
        let log = std::cell::RefCell::new(vec![]);
        // The spike guard (theta-study spike_guard; on for the low-memory last iterate). Under a tournament model the
        // gains are not chips, so only its relative tests apply.
        let mut guard = theta_study::spike_guard::config(low_memory, Some(aim.spike_guard), Some(aim.spike_grace))?;
        if !parsed.chip_ev {
            guard.detector.min_rise_pct = 0.0;
        }
        // Where the solve is, to whoever watches it. `ended`: the last word, and whether it was stopped.
        let accuracy = std::cell::Cell::new(None);
        let tell = |step: &run::Step, ended: Option<bool>| {
            if let Some(c) = step.check.as_ref().filter(|_| parsed.chip_ev) {
                accuracy.set(Some(c.max_gain_pct_pot));
            }
            let Some(told) = crate::control::current().and_then(|c| c.progress) else { return };
            let status = match accuracy.get() {
                Some(pct) => format!("Iteration {} of at most {}: no player can gain more than {pct:.3}% of the pot", step.iteration, step.cap),
                None => format!("Iteration {} of at most {}", step.iteration, step.cap),
            };
            let mut report = theta_study::progress::Solving {
                iterations: step.iteration as u64, cap: step.cap as u64, from: before, elapsed: solving.elapsed(), status, done: ended.is_some(), cancelled: ended == Some(true),
            }
            .report();
            report["exploitability_pct"] = json!(accuracy.get());
            told(&report);
        };
        let plan = run::Plan {
            iterations,
            every,
            target_pct: target,
            stop_at_target: parsed.chip_ev,
            pot,
            mccfr_samples: aim.mccfr_samples,
            unlock_at,
            guard,
        };
        let mut restart = || {
            log.borrow_mut().clear();
            Ok(make().map(|(g, _, _)| g)?)
        };
        // Nothing to iterate (a save that is only read): the CPU's readout, whatever the device.
        let solves = g.iterations < plan.iterations;
        let device = if solves || named.is_some() { device } else { route::Device::Cpu };
        // What the file says it is worth, before anything is solved on.
        let compared = said.filter(|_| as_paid && loaded.as_ref().is_some_and(|i| i.same_numbers(&g)));
        if let Some(i) = compared.filter(|_| solves) {
            let (ev, gain) = g.exploitability();
            notes.extend(saving::measured_otherwise(i, &ev, &gain, &parsed)?);
        }
        if solves {
            tell(&run::Step { iteration: g.iterations, cap: iterations, check: None }, None);
        }
        let routed = route::solve(&mut g, &plan, device, &mut restart, &mut |step| {
            tell(step, None);
            let Some(c) = &step.check else { return };
            let mut entry = json!({"iteration": c.iteration, "seconds": t0.elapsed().as_secs_f64(), "max_gain": c.max_gain});
            if parsed.chip_ev {
                entry["max_gain_pct_pot"] = json!(c.max_gain_pct_pot);
            }
            entry["cpu_seconds"] = json!(theta_runtime::sysinfo::process_cpu_seconds());
            log.borrow_mut().push(entry);
        })?;
        let ran = saving::Ran { device, threads, max_mem, before, seconds: solving.elapsed().as_secs_f64() };
        notes.extend(saving::note(&mut g, call.compress, loaded.as_ref(), &routed, ran));
        let run::Outcome { cancelled, ev, gain, guard, root_values } = routed.outcome;
        if cancelled && g.iterations == 0 {
            return Err(theta_runtime::interrupt::stop_error().into());
        }
        let most = gain.iter().copied().fold(0.0, f64::max);
        let last = run::Check { iteration: g.iterations, max_gain: most, max_gain_pct_pot: 100.0 * most / pot };
        tell(&run::Step { iteration: g.iterations, cap: iterations, check: Some(last) }, Some(cancelled));
        if let Some(i) = compared.filter(|_| !solves) {
            notes.extend(saving::measured_otherwise(i, &ev, &gain, &parsed)?);
        }
        let mut save_error = None;
        let saved = match call.save.as_deref() {
            Some(path) => {
                let precision = call.save_precision.unwrap_or(theta_postflop::multiway::save::Precision::F32);
                let (typed, mut notes) = saving::settings_of(&call)?;
                notes.extend(g.notes.not_carried_over());
                // (Nothing solved in this call: how many iterations it was given stays.)
                let given = said.filter(|_| !solves).map_or(iterations, |s| s.target.max_iterations);
                let contents = Contents {
                    inputs: parsed.inputs.clone(), spot: typed, locks: locks(&call, &parsed.names)?, target: Target { max_iterations: given, ..aim.clone() },
                    results: saving::Results::of(&ev, &gain), pot_worth: inputs::pot_worth(&parsed)?,
                };
                let settings = contents.for_the_writer(&parsed, (g.iterations > 0).then_some((&gain[..], pot)))?;
                let options = theta_postflop::multiway::save::Options { precision, ..Default::default() };
                let started = std::time::Instant::now();
                // A file that cannot be written after all (a full disk) must not take the solve's answer with it.
                match theta_postflop::multiway::save::save_file(&g, &settings, path, options) {
                    Ok(bytes) => saving::saved(path, precision.name(), bytes, started, &notes),
                    // Nothing solved in this call ("Save as" of an open spot): it was only to write the file.
                    Err(e) if loaded.as_ref().is_some_and(|i| i.iteration() as u64 == g.iterations as u64) => return Err(e.into()),
                    Err(e) => {
                        save_error = Some(e);
                        Value::Null
                    }
                }
            }
            None => Value::Null,
        };
        let players: Vec<Value> = (0..g.ctx.n)
            .map(|p| {
                let mut o = json!({
                    "name": parsed.names[p],
                    "ev": ev[p],
                    "best_response_gain": gain[p],
                    "combos": g.ctx.init[p].iter().map(|&x| x as f64).sum::<f64>(),
                });
                if parsed.chip_ev {
                    o["best_response_gain_pct_pot"] = json!(100.0 * gain[p] / pot);
                }
                if call.hand_evs.unwrap_or(false) {
                    // The last check's root values (the game has not changed since): no extra walk.
                    let evs = match root_values.get(p) {
                        Some(v) => g.hand_evs_from(p, v),
                        None => g.hand_evs(p),
                    };
                    let m: Map<String, Value> = g.ctx.hands[p]
                        .iter()
                        .zip(evs.iter().zip(g.norm(p)))
                        .map(|(&c, (e, dealt))| (combo_str(combo_cards(c as usize)), json!((dealt > 0.0).then_some(e))))
                        .collect();
                    o["hand_evs"] = Value::Object(m);
                }
                o
            })
            .collect();
        // Strategies on the first street (until the first card is dealt), and any `lines` asked for.
        let mut paths: Vec<(String, bool)> = vec![];
        let mut path = vec![];
        walk(&g.root, parsed.cfg.chip, &mut path, &mut |path, _| {
            if !path.iter().any(|t| t.starts_with('/')) {
                paths.push((path.join("-"), path.len() < detail));
            }
        });
        let mut nodes = vec![];
        for (line, full) in &paths {
            nodes.push(report(&g, &parsed.names, line, *full)?);
        }
        let mut lines = vec![];
        for line in call.lines.iter().flatten() {
            lines.push(report(&g, &parsed.names, line, true)?);
        }
        let (worth, iterations) = (inputs::swing(&parsed)?, g.iterations as u64);
        [&mut nodes, &mut lines].into_iter().for_each(|list| quality::put(list, &gain, worth, iterations));
        let mut out = json!({
            "players": players,
            "units": if parsed.chip_ev { "chips (net: final stack - stack at the flop; sum = pot - rake)" } else { "equity model value ($)" },
            "iterations": g.iterations,
            "seconds": t0.elapsed().as_secs_f64(),
            "build_seconds": build_s,
            "memory_mb": g.held_bytes() as f64 / 1048576.0,
            "compressed": g.packed,
            "action_nodes": g.action_nodes,
            "terminals": g.terminals,
            "evaluator": format!("{kind:?}").to_lowercase(),
            "algorithm": format!("{algorithm:?}").to_lowercase(),
            "cpu_seconds": theta_runtime::sysinfo::process_cpu_seconds(),
            "convergence": log.into_inner(),
            "nodes": nodes,
            "lines": lines,
        });
        out["quality"] = json!(quality::of_hand(&gain, worth, iterations));
        theta_runtime::control::mark_stopped(&mut out, cancelled);
        if let Some(x) = parsed.cfg.caps.min_bet {
            out["smallest_bet"] = json!(x as f64 / parsed.cfg.chip as f64);
        }
        let mut warnings: Vec<Value> = suits::with_apart(parsed.warnings.clone(), &g).iter().chain(&estimate::all_ins_not_kept(g.not_kept_bytes)).map(|w| json!(w)).collect();
        // (Under a tournament model a solve has no target.)
        if low_memory && solves && parsed.chip_ev && target > 0.0 && gain.iter().any(|x| 100.0 * x / pot > target) {
            warnings.push(theta_study::spike_guard::last_iterate_text("low_memory", "f32, or 16bit where f32 does not fit,").into());
        }
        if !warnings.is_empty() {
            out["warnings"] = json!(warnings);
        }
        for (key, told) in [("icm_method", parsed.payoffs["icm_method"].clone()), ("saved", saved)].into_iter().filter(|(_, v)| !v.is_null()) {
            out[key] = told;
        }
        if let (Some(e), Some(m)) = (save_error, out.as_object_mut()) {
            theta_runtime::unsaved::mark(m, &e.to_string(), "", |w| json!(w));
        }
        if solves || named.is_some() {
            out["run"] = super::multiway_run(routed.backend, routed.note, routed.gpu_failure, device, named.is_some());
        }
        if let Some(x) = theta_study::spike_guard::extension_json(&guard) {
            out["spike_guard"] = x;
        }
        if let Some(w) = &guard.warning {
            out["accuracy_warning"] = theta_study::spike_guard::warning_json(w);
        }
        if let Some(index) = loaded {
            out["loaded"] = json!({"file": file, "iteration": index.iteration(), "precision": index.words.precision});
            out["file_info"] = g.notes.told();
            notes.splice(0..0, beside.passed_over.iter().cloned());
            if !notes.is_empty() {
                if let Some(note) = notes.iter().find(|n| n.starts_with("solved in storage")) {
                    out["storage_note"] = json!(note);
                }
                out["file_info"]["notes"] = json!(std::mem::take(&mut notes));
            }
        }
        Ok(out)
    };
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
    // A GPU failure injected by a test on this thread (theta-postflop `gpu_fault`, thread-local) goes with the solve
    // into the pool's thread, and what is left of it comes back.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    {
        use theta_postflop::gpu_fault::{inject, inject_when};
        let carried = inject(None);
        let (r, left) = pool.install(theta_runtime::control::carry(theta_runtime::files::carry(|| {
            inject_when(carried);
            let r = run();
            (r, inject(None))
        })));
        inject_when(left);
        r
    }
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    pool.install(theta_runtime::control::carry(theta_runtime::files::carry(run)))
}

/// The chips at a node in the caller's chips, lists in the order of `players`; at a decision also what its player has to call, the
/// stack-to-pot ratio of the street and what each action puts in.
fn table(chips: &theta_postflop::multiway::tree::LineChips, chip: i64, at: Option<&theta_postflop::multiway::tree::ActionNode>) -> Value {
    use theta_postflop::multiway::tree::Act;
    let own = |x: i64| x as f64 / chip as f64;
    let list = |v: &[i64]| v.iter().map(|&x| own(x)).collect::<Vec<_>>();
    let (behind, put, pot) = (chips.behind(), chips.put(), chips.pot());
    let mut t = json!({"pot": own(pot), "pot_start": own(chips.pot_start()), "behind": list(&behind), "put": list(&put), "folded": chips.folded()});
    let Some(a) = at else { return t };
    let (p, top) = (a.player, put.iter().copied().max().unwrap_or(0));
    t["to_call"] = json!(own(chips.to_call(p)));
    t["spr"] = json!((chips.pot_start() > 0).then(|| chips.effective(p) as f64 / chips.pot_start() as f64));
    t["actions"] = a
        .actions
        .iter()
        .map(|x| match *x {
            Act::Bet(to) => json!({"to": own(to), "all_in": to == put[p] + behind[p], "pct_pot": (to - top) as f64 / (pot + top - put[p]) as f64 * 100.0}),
            _ => json!({}),
        })
        .collect();
    t
}

/// The argument `lines`, for the operation too.
pub(crate) fn lines_schema() -> Value {
    json!({"type": "array", "items": {"type": "string"},
        "description": "Full reports of these decisions: the actions and cards from the start, joined by '-', as the answer's nodes name them in path and actions (\"x-x\" is the third player after two checks, \"x-b264-c-f-/Ah\" a turn card). A line that is not in the tree is refused before the solve."})
}

/// One decision: who acts, the actions, frequencies weighted by the acting player's reach (its range
/// at this node), each player's range size here, and with `full` the per-combo and per-class strategy.
pub fn report(g: &Game, names: &[String], line: &str, full: bool) -> Result<Value, String> {
    use theta_postflop::multiway::tree::Node;
    let chip = g.ctx.cfg.chip;
    let n = g.ctx.n;
    let mut reach: Vec<Vec<f64>> = g.ctx.init.iter().map(|v| v.iter().map(|&x| x as f64).collect()).collect();
    // The same without the play: what the cards leave of each range.
    let mut dealt_in = reach.clone();
    let mut node = &g.root;
    let mut board: Vec<String> = vec![];
    let mut chips = theta_postflop::multiway::tree::LineChips::new(&g.ctx.cfg);
    for tok in theta_postflop::multiway::tree::tokens_of(line) {
        let i = theta_postflop::multiway::tree::child_of(node, tok, line, chip)?;
        node = match node {
            Node::Action(a) => {
                let nh = g.ctx.hands[a.player].len();
                let avg = a.average_strategy(nh);
                for h in 0..nh {
                    reach[a.player][h] *= avg[i * nh + h] as f64;
                }
                chips.act(a.player, a.actions[i]);
                &a.children[i]
            }
            Node::Chance(c) => {
                chips.deal();
                for p in 0..n {
                    for &h in &g.ctx.card_hands[p][c.cards[i] as usize] {
                        (reach[p][h as usize], dealt_in[p][h as usize]) = (0.0, 0.0);
                    }
                }
                board.push(theta_postflop::cards::card_str(c.cards[i]));
                &c.children[i]
            }
            Node::Terminal(_) => unreachable!("child_of refuses the end of a hand"),
        };
    }
    // Each player's EV at this node (average strategies from here on).
    let mut board_mask = g.ctx.board_mask;
    for c in &board {
        board_mask |= 1u64 << theta_postflop::cards::parse_card(c).unwrap_or(0);
    }
    let reach32: Vec<Vec<f32>> = reach.iter().map(|v| v.iter().map(|&x| x as f32).collect()).collect();
    // Costs a traversal of the subtree per player: only for full reports.
    let evs: Vec<(Vec<f64>, f64, Vec<f64>)> = if full && reach.iter().all(|r| r.iter().any(|&x| x > 0.0)) {
        (0..n).map(|q| g.node_ev(node, &reach32, board_mask, q)).collect()
    } else {
        vec![(vec![], 0.0, vec![]); n]
    };
    let a = match node {
        Node::Action(a) => a,
        Node::Chance(c) => {
            return Ok(json!({"path": line, "chance": true, "cards": c.cards.iter().map(|&x| theta_postflop::cards::card_str(x)).collect::<Vec<_>>(), "table": table(&chips, chip, None)}))
        }
        Node::Terminal(_) => return Ok(json!({"path": line, "terminal": true, "table": table(&chips, chip, None)})),
    };
    let p = a.player;
    let nh = g.ctx.hands[p].len();
    let na = a.actions.len();
    let avg = a.average_strategy(nh);
    let w: f64 = reach[p].iter().sum();
    let freq: Vec<f64> = (0..na)
        .map(|i| if w > 0.0 { (0..nh).map(|h| avg[i * nh + h] as f64 * reach[p][h]).sum::<f64>() / w } else { 0.0 })
        .collect();
    // How often the betting comes here, the cards given.
    let reached: f64 = (0..n).map(|q| reach[q].iter().sum::<f64>() / dealt_in[q].iter().sum::<f64>()).product();
    let mut o = json!({
        "path": line,
        "reached": reached,
        "player": names[p],
        "pot": fmt_units(a.pot, chip),
        "actions": a.tokens(chip),
        "frequencies": freq,
        "range_combos": (0..n).map(|q| (reach[q].iter().sum::<f64>() * 1e3).round() / 1e3).collect::<Vec<_>>(),
        "table": table(&chips, chip, Some(a)),
    });
    if full {
        o["ev"] = json!(evs.iter().map(|e| (e.1 * 1e4).round() / 1e4).collect::<Vec<_>>());
    }
    if !board.is_empty() {
        o["cards_dealt"] = json!(board);
    }
    if full {
        let m: Map<String, Value> = (0..nh)
            .filter(|&h| reach[p][h] > 0.0)
            .map(|h| {
                let c = g.ctx.hands[p][h] as usize;
                (combo_str(combo_cards(c)), json!((0..na).map(|i| (avg[i * nh + h] * 1e4).round() / 1e4).collect::<Vec<_>>()))
            })
            .collect();
        o["strategy"] = Value::Object(m);
        let (hev, dealt) = (&evs[p].0, &evs[p].2);
        if !hev.is_empty() {
            let by_hand = |of: &dyn Fn(usize) -> Value| -> Value {
                (0..nh).filter(|&h| reach[p][h] > 0.0).map(|h| (combo_str(combo_cards(g.ctx.hands[p][h] as usize)), of(h))).collect::<Map<_, _>>().into()
            };
            o["hand_ev"] = by_hand(&|h| if dealt[h] > 0.0 { json!((hev[h] * 1e4).round() / 1e4) } else { Value::Null });
            // The weights of the EVs' averages, as shares of the deals.
            let all: f64 = dealt.iter().sum();
            o["ev_weight"] = by_hand(&|h| json!(if all > 0.0 { (dealt[h] / all * 1e9).round() / 1e9 } else { 0.0 }));
        }
        let mut grid_ev = vec![(0f64, 0f64); 169];
        let mut grid = vec![(0f64, vec![0f64; na]); 169];
        for h in 0..nh {
            let c = g.ctx.hands[p][h] as usize;
            let gi = theta_postflop::range::grid_index(combo_cards(c));
            let r = reach[p][h];
            grid[gi].0 += r;
            if !hev.is_empty() {
                grid_ev[gi].0 += dealt[h] * hev[h];
                grid_ev[gi].1 += dealt[h];
            }
            for i in 0..na {
                grid[gi].1[i] += r * avg[i * nh + h] as f64;
            }
        }
        let classes: Map<String, Value> = grid
            .iter()
            .enumerate()
            .filter(|(_, (w, _))| *w > 0.0)
            .map(|(gi, (w, f))| {
                (
                    theta_postflop::range::grid_class_name(gi / 13, gi % 13),
                    json!({"combos": (w * 1e3).round() / 1e3, "strategy": f.iter().map(|x| (x / w * 1e4).round() / 1e4).collect::<Vec<_>>(),
                           "ev": if grid_ev[gi].1 > 0.0 { json!((grid_ev[gi].0 / grid_ev[gi].1 * 1e4).round() / 1e4) } else { Value::Null }}),
                )
            })
            .collect();
        o["classes"] = Value::Object(classes);
    }
    Ok(o)
}


/// JSON Schema of `solve`'s arguments (for MCP / HTTP tool definitions). docs/reference/multiway.md has the prose.
pub fn schema() -> Value {
    let range = json!({"description": "range text (AA,KK:0.5,AhKh, HRC or Pio syntax) or 1326 weights",
                       "oneOf": [{"type": "string"}, {"type": "array", "items": {"type": "number"}, "minItems": 1326, "maxItems": 1326}]});
    let mut s = json!({
        "type": "object",
        "required": ["board", "pot", "players"],
        "description": "A spot of two to four players (docs/reference/multiway.md, \"Input\").",
        "properties": {
            "board": {"type": "string", "description": "3, 4 or 5 cards, e.g. \"Ks8d4c\""},
            "pot": {"type": "number", "description": "chips in the pot at the start, side pots too: every player can win all of it, but one with a stack of 0 only what invested says"},
            "players": {
                "type": "array", "minItems": 2, "maxItems": 4,
                "description": "players by seat (name a seat as BB or BTN, or seat with table_stacks) in any order: Theta works out who acts first; else in the order they act after the flop",
                "items": {
                    "type": "object", "required": ["stack", "range"],
                    "properties": {
                        "name": {"type": "string"},
                        "stack": {"type": "number", "description": "chips behind"},
                        "range": {"description": "range text (AA,KK:0.5,AhKh, HRC or Pio syntax), or {\"gtow\": {file, line, actor}} as postflop_solve's",
                                  "oneOf": [{"type": "string"}, {"type": "object", "additionalProperties": false, "required": ["gtow"], "properties": {"gtow": theta_study::gtow::source_schema()}}]},
                        "invested": {"type": "number", "description": "chips put into the pot before the board, for every player or none. It says who can win which pot: a player with a stack of 0 wins of each other player at most what they put in themselves, the rest is a side pot of the others. The ante a big blind pays for the table is in it, and is dead money in the main pot: say ante, ante_type, the blinds, and who sits where (table_stacks with seat, or seats.in_pot); then folded blinds count too. Under tournament payoffs also the stack at the start of the hand, for who finishes where. Left out: equal shares, with a warning (invested_not_given) where it counts"},
                        "seat": {"type": "integer", "description": "seat at the table, with table_stacks"},
                        "sit_out": {"type": "boolean"}
                    }
                }
            },
            "folded_invested": {"type": "array", "items": {"type": "number"}, "description": "What players who folded put into the pot before the board, chips, a number each: the whole of it, an ante everybody posts too. Not the blinds, where small_blind, big_blind and who sits where (seats.in_pot, or table_stacks with seat) are said: those are known. It counts with a player all-in already (stack 0), who can win of each at most what they put in themselves; chips of the pot nobody is named for are main pot, and the answer warns (pot_not_explained)."},
            "bets": theta_study::spots::bets::schema(),
            "cap": {"type": "integer", "description": "Bets and raises per street, the first bet included (default 4, or one more than caps.max_raises_per_street)."},
            "allin_threshold": {"type": "number", "default": 0},
            "allin_commit": theta_study::spots::caps::allin_commit_schema(),
            "round_to": {"type": "number", "description": "Bet totals are rounded to this many chips (default: whole chips, or hundredths where whole chips would move a bet by more than 3 %)."},
            "caps": {"type": "object", "description": "The betting limits of a cash game.", "properties": {
                "max_bet": {"type": "number"}, "max_bet_total": {"type": "number"},
                "max_raises_per_street": {"type": "integer"}, "bet_increment": {"type": "number"}, "min_bet": theta_study::spots::min_bet::schema()}},
            "rake": {"type": "object", "description": "{fraction, cap}", "properties": {"fraction": {"type": "number"}, "cap": {"type": "number"}}},
            "equity": theta_study::equity::schema(),
            "cash": {"type": "string", "description": "A cash preset (wa-1-3, wa-3-5-10): fills the blinds, rake and caps."},
            "bunching": theta_study::spots::bunching::schema(),
            "seats": theta_study::spots::bunching::seats_schema(),
            "others": {"type": "array", "items": {"type": "number"}, "description": "stacks of the seats not in the hand"},
            "table_stacks": {"type": "array", "items": {"type": "number"}, "description": "every seat's chips behind in preflop order, the big blind last, with seat on each player (needed by fgs). The place before the big blind is the small blind's; after a dead small blind (seats.dead_sb, or a player called BTN there) the button's"},
            "moving_button": {"type": "boolean", "description": "how the blinds move after a bust-out (fgs), as in nash; left out: the dead button rule"},
            "locks": {"type": "array", "description": "[{line, player, strategy: {action: range}, combos?, until_iteration?}]", "items": {"type": "object", "required": ["player", "strategy"], "properties": {
                "line": {"type": "string"}, "player": {"type": ["string", "integer"], "description": "name or index"},
                "strategy": {"type": "object", "additionalProperties": range.clone(), "description": "action token -> range"},
                "combos": range, "until_iteration": {"type": "integer"}}}},
            "iterations": {"type": "integer", "default": 1000},
            "target_exploitability": {"type": "number", "default": 0.3, "description": "stop when every player's gain is below this % of the pot (chip EV)"},
            "check_every": {"type": "integer", "default": 25},
            "algorithm": {"anyOf": [{"type": "string", "enum": theta_postflop::support::shown(Solver::ManyCpu).map(CfrVariant::name).collect::<Vec<_>>()}, {"type": "string"}], "default": "dcfr", "description": "dcfr is the default and the best measured (results/multiway_2026-12-14.md, results/experiments_2026-12-14.md). Research methods, taken by name too: docs/reference/research-methods.md"},
            "device": {"type": "string", "enum": ["cpu", "gpu", "gpu_only", "auto"], "default": "auto", "description": "where the solve iterates (default auto; THETA_DEVICE sets another default). cpu: always the CPU, the same bits on every run. gpu: the Apple GPU (a theta built with --features gpu, macOS) or an NVIDIA one (--features gpu-cubecl-cuda), for 3 players under any equity model (chip EV, ICM, bounties, FGS) with the fast evaluator, dcfr-family algorithms, any storage and bunching, nodelocks and timed unlocks included; mccfr, other player counts and builds without the kernel solve on the CPU with the reason in run.device_note. gpu_only: an error instead of that fallback. auto: what `theta tune` measured faster on this machine for the street, size (decisions), payoff, bunching and nodelocks; not measured, by the same tree without nodelocks or bunching, else the GPU from 3,000 decisions on NVIDIA (CUDA) and from 600 after the first 3-way solve of a run, else the CPU, and run.device_note says so. The answer's run.device says where it ran"},
            "low_memory": {"type": "boolean", "default": false, "description": "keep no strategy sums (about half the solver state): the answer is the last iterate, the regret match of the regrets (experiment E3, results/experiments_2026-12-14.md): DCFR's last iterate needs about 1.25x its iterations to 0.3 % pot on the 3-way river; never allocated"},
            "spike_guard": {"type": "boolean", "description": "on by default with low_memory: when 'iterations' arrives while the largest gain spikes (the last iterate), go on for spike_grace x iterations more (checks twice as often) until a check is back near the recent best or at the target; if the grace runs out, stop anyway with accuracy_warning. true: on for any algorithm; false: off"},
            "spike_grace": {"type": "number", "default": 0.25, "description": "with the spike guard: extra iterations as a share of 'iterations' (0: detect and flag only)"},
            "mccfr_samples": {"type": "integer", "default": 10000},
            "evaluator": {"enum": ["fast", "general", "brute"], "default": "fast"},
            "memory_limit_mb": {"type": "number", "description": "default: THETA_MEMORY_MB, else the memory available"},
            "estimate_only": {"type": "boolean", "default": false},
            "compress": {"description": "16-bit regrets and strategy sums: true (default), false or \"auto\" (only when f32 does not fit; the default with mccfr)"},
            "threads": {"type": "integer", "description": "0 or absent: THETA_THREADS, else every core"},
            "detail_depth": {"type": "integer", "default": 1},
            "lines": lines_schema(),
            "isomorphism": {"type": "boolean", "default": true, "description": "solve suit-isomorphic cards once (off with locks or mccfr, and with an evaluator other than fast where the whole tree fits in memory: not tested with it, and warnings says so)"},
            "hand_evs": {"type": "boolean", "default": false},
            "save": {"type": "string", "description": "after solving, write theta's native save (.theta, kind multiway) to this file: these arguments, every regret and strategy sum, locks"},
            "save_precision": {"enum": ["f32", "strategy16"], "default": "f32", "description": "f32: exact, can be solved further; strategy16: average strategies in 16 bits, for viewing"},
            "save_settings": {"type": "object", "description": "the arguments stored in the save (default: these arguments without the file keys)"}
        }
    });
    theta_study::spots::blinds::schema(&mut s["properties"]);
    s
}
