//! A solve of an open spot by the one solve loop (`theta_postflop::run`): on the CPU, the GPU or both, with its progress, and what its answer says of how it
//! ran. What is around it (the second try on the CPU after a GPU's fault, the spot's notes) is in `spots.rs`.

use super::*;
use super::run::Units;
use crate::settle::{Unsettled, Verdict};
use crate::spike_guard::{Extended, Spiking};
use crate::worst_gain::Sides;
use theta_postflop::convergence::{Check, Checks, Ending, Extension, Limit, State};
use theta_postflop::run::{Grid, Limits, Now, Solve, Why};
use theta_postflop::settle::Settle;

/// The spot as the solve loop takes it. How exact it is, is % of what the pot is worth; the target itself is held in the pot's unit.
struct Running<'a> {
    spot: &'a mut Spot,
    control: Option<theta_runtime::control::Control>,
    started: Instant,
    handle: Option<&'a str>,
    memory: Option<Estimate>,
    /// What the progress says of the solve's cost, once it has begun.
    est: Option<Value>,
    begun: bool,
    rule: Rule,
    /// % of the pot, and in the pot's unit.
    target_pct: f64,
    target: f64,
    max: u64,
    from: u64,
    /// Iterations of this run.
    done: u64,
    /// Those of the runs it goes on from: the loop counts them too, so that it looks and judges where one long solve would.
    before: u64,
    gpu: Option<engine::Gpu>,
    both: Option<engine::Both>,
    /// The game holds what a GPU iterated.
    brought_back: bool,
    results: Results,
    /// `results` are those of the strategies now.
    fresh: bool,
    /// Per check, the mean of the two gains and the larger, % of the pot (the guard's own list has the number the target is held against).
    both_gains: Vec<[f64; 2]>,
    /// Per check: [iterations, ms since the start, ms spent iterating (the checks' exploitability walks left out)].
    timeline: Vec<(u64, f64, f64)>,
    iterate_ms: f64,
    /// The first decisions, for the settled-root check, and the first check that met the target.
    tracked: Vec<String>,
    target_at: Option<u64>,
}

impl Running<'_> {
    /// Tells who waits where the solve is. `cap`: the iteration limit now. `ended`: this is the last word, and why.
    #[allow(clippy::too_many_arguments)]
    fn report(&self, cap: u64, checks: &[Check], state: Option<State>, extension: Option<Extension>, settle: Option<&Settle>, ended: Option<Why>, warning: Option<&Spiking>) {
        let Some(p) = self.control.as_ref().and_then(|c| c.progress.clone()) else { return };
        let (done, cancelled, finished) = (self.done, ended == Some(Why::Cancelled), ended.is_some());
        let (r, worth) = (&self.results, self.spot.worth());
        let pct = worth.pct(r.exploitability).unwrap_or(f64::NAN);
        let sides = Sides::of(r.gain, worth, &bunching::two_seats(self.spot.kept.typed.as_deref()));
        let status = format!("Iteration {done}: exploitable for {pct:.3}% of the pot on average{}", sides.beside(pct, 3));
        let mut m = crate::progress::Solving { iterations: done, cap, from: self.from, elapsed: self.started.elapsed(), status, done: finished, cancelled }.report();
        m["handle"] = json!(self.handle);
        m["estimate"] = json!(self.est);
        m["accuracy_of"] = json!(self.rule);
        m["target_exploitability_pct"] = json!(self.target_pct);
        m["exploitability"] = json!(r.exploitability);
        m["exploitability_pct"] = json!(pct);
        m["ev"] = json!(r.ev);
        // The last 100 checks (all of them are in the result): a report per chunk must stay small.
        m["checks"] = json!(crate::spike_guard::checked(&checks[checks.len().saturating_sub(100)..], &self.both_gains[self.both_gains.len().saturating_sub(100)..]));
        m["checks_total"] = json!(checks.len());
        sides.put(&mut m);
        if let Some(s) = state {
            m["convergence"] = json!(s.name());
        }
        if let Some(e) = extension {
            m["spike_guard"] = json!({"limit": e.limit.name(), "at_iteration": e.at_iteration, "max_iterations": e.max_iterations, "max_seconds": e.max_secs});
        }
        if let Some(w) = warning {
            m["accuracy_warning"] = json!(w);
        }
        if let Some(v) = settle.filter(|s| s.on()).and_then(Settle::last) {
            m["settle"] = json!({"settled": v.settled, "movement_pp": v.movement_pp});
        }
        p(&m);
    }
}

impl Solve for Running<'_> {
    type Fault = Stopped;

    fn iterations(&self) -> u64 {
        self.before + self.done
    }

    fn iterate(&mut self, n: u64, then_check: bool) -> Result<(), Stopped> {
        if !self.begun {
            // The estimate is in the first progress report, before any iteration. (Until 2026-12-28 a solve without one, after a nodelock, a resolve, a
            // trusted read or a player model, said its last word again before every stretch.)
            self.begun = true;
            self.est = self.memory.as_ref().map(|e| json!(e));
            self.report(self.max, &[], None, None, None, None, None);
        }
        let (t, spot) = (Instant::now(), &*self.spot);
        self.fresh = false;
        self.brought_back = self.gpu.is_none() || then_check;
        let step = if let Some(b) = self.both.as_mut() {
            spot.engine.both_iterate(b, n)
        } else if let Some(g) = self.gpu.as_mut() {
            spot.engine.gpu_iterate(g, n, then_check)
        } else if spot.fast {
            spot.engine.fast_iterate(n, spot.threads)
        } else {
            self.spot.engine.iterate(n)
        };
        self.iterate_ms += t.elapsed().as_secs_f64() * 1000.0;
        self.done += n;
        step.map_err(if self.gpu.is_some() || self.both.is_some() { Stopped::GpuFailed } else { Stopped::Error })
    }

    fn measure(&mut self) -> Result<f64, Stopped> {
        if !self.fresh {
            if let (Some(g), false) = (self.gpu.as_mut(), self.brought_back) {
                self.spot.engine.gpu_sync(g).map_err(Stopped::GpuFailed)?;
                self.brought_back = true;
            }
            self.results = spot_results(self.spot)?;
            let r = &self.results;
            // The CPU's own check of the strategy the GPU left: a number, or the rows hold something that is none.
            if (self.gpu.is_some() || self.both.is_some()) && !(r.exploitability.is_finite() && r.ev.iter().all(|x| x.is_finite())) {
                return Err(Stopped::GpuFailed(format!("its strategy's exploitability is not a number ({})", r.exploitability)));
            }
            let v = [r.ev[0], r.ev[1], r.mes[0], r.mes[1], r.exploitability, r.held(self.rule), self.spot.gaps[0], self.spot.gaps[1]];
            theta_runtime::gains::all_finite("a root value (EVs, best responses, exploitability, gains)", &v)?;
            self.fresh = true;
        }
        Ok(self.spot.worth().pct(self.results.held(self.rule)).unwrap_or(f64::INFINITY))
    }

    fn meets(&self, _: f64, _: f64) -> bool {
        self.results.held(self.rule) <= self.target
    }

    fn frequencies(&mut self, _: &Settle) -> Option<Vec<Vec<f64>>> {
        Some(self.tracked.iter().map(|p| decision_frequencies(self.spot, p)).collect())
    }

    fn watched(&self) -> bool {
        self.control.is_some()
    }

    fn cancelled(&self) -> bool {
        self.control.as_ref().is_some_and(theta_runtime::control::Control::is_cancelled)
    }

    fn progress(&mut self, now: &Now) {
        if now.checked.is_some() {
            self.both_gains.push([Rule::Average, Rule::Worst].map(|r| self.spot.worth().pct(self.results.held(r)).unwrap_or(f64::INFINITY)));
            self.timeline.push((self.done, (self.started.elapsed().as_secs_f64() * 1000.0).round(), self.iterate_ms.round()));
            if now.settle.on() && self.target_at.is_none() && self.results.held(self.rule) <= self.target {
                self.target_at = Some(self.done);
            }
        }
        let checks: Vec<Check> = now.guard.checks().iter().map(|check| Check { iteration: check.iteration - self.before, ..*check }).collect();
        let mut extension = now.guard.extension();
        extension.iter_mut().for_each(|extension| extension.of_the_run(self.before));
        self.report(now.cap - self.before, &checks, now.guard.state(), extension, Some(now.settle), None, None);
    }
}

/// `gpu_failed`: the note of a solve the GPU failed before; this one runs on the CPU.
pub(super) fn run_solver_loop(spot: &mut Spot, limits: &RunLimits, handle: Option<&str>, memory: Option<Estimate>, gpu_failed: Option<String>) -> Result<Run, Stopped> {
    let RunLimits { accuracy, max, check_every, ref check_timing, time_limit, start_at, spike_guard, spike_grace, ref settle } = *limits;
    // Whether another solve of this process overlaps this one (device::observe_solve learns only from lone solves).
    let ticket = device::SolveTicket::start();
    let started = Instant::now();
    let results = spot_results(spot)?;
    // Chip EV: a share of the pot. A tournament model: a share of what the two players' stacks are worth.
    let (rule, target) = (spot.stops_by(), accuracy.max(0.0) / 100.0 * spot.scale);
    // The spike guard (crate::spike_guard): on by default when the answer is the last iterate. Its checks are
    // this run's (counted from `start_at`), so a continued run's checks follow on.
    let last_iterate = spot.last_iterate();
    let asked = RunLimits { check_every, check_timing: *check_timing, spike_guard, spike_grace, ..Default::default() };
    let pace = pace::Pace::of(&asked, Some(&spot.kept.target.pace), last_iterate)?;
    let guard = crate::spike_guard::config(last_iterate, Some(pace.spike_guard), Some(pace.spike_grace))?;
    // The settled-root check (crate::settle): the target counts only once the first decisions' frequencies settled.
    let mut settle = Settle::new(crate::settle::config(settle.as_ref(), last_iterate)?);
    let tracked: Vec<String> = if settle.on() { tracked_decisions(spot, settle.config.early) } else { vec![] };
    // When to check (theta_postflop::check_timing): the plain spacing stays the grid of chunks; the plan leaves out
    // grid points before the predicted target. A call's own `check_every` and the settled-root check (its window
    // needs the checks) keep every grid point; `check_timing: "fixed"` (or THETA_CHECK_TIMING=fixed) forces it.
    let own_spacing = matches!(pace.check_every, pace::Every::Iterations(_));
    let timing = if own_spacing || settle.on() { CheckTiming::Fixed } else { pace.check_timing };
    // The GPU or both, when the spot was built for it (node locks on the GPU; a refusal, or a lock under device both,
    // moves it to the CPU, with the reason).
    let (gpu, both) = if gpu_failed.is_some() {
        spot.device.solve_note = gpu_failed;
        (None, None)
    } else if spot.fast && max > 0 {
        device::start(spot)?
    } else {
        (None, None)
    };
    let (on_gpu, gpu_kernel) = (gpu.is_some(), gpu.as_ref().map(engine::Engine::gpu_kernel));
    // One that goes on where it stopped and has arrived does nothing.
    let arrived = start_at > 0 && results.held(rule) <= target && settle.may_stop_at_target();
    let grid = |done: u64| pace.check_every.after(done);
    let (iteration, held) = spot.engine.with_game(|game| (game.iteration, game.checks_that_hold().by(rule)))?;
    // (A run that begins at `start_at` counts those itself.)
    let (before, earlier) = (held.done(iteration).saturating_sub(start_at), held.counted());
    settle = settle.after(before);
    let cap = if arrived { start_at } else { max };
    let when = Limits { clock: time_limit, since: started, timing, guard, earlier: &earlier, ..Limits::new(before.saturating_add(cap), Some(accuracy.max(0.0)), Grid::Steps(&grid)) };
    let mut s = Running {
        spot, control: theta_runtime::control::current(), started, handle, memory, est: None, begun: false, rule, target_pct: accuracy, target, max, from: start_at, done: start_at, before,
        gpu, both, brought_back: true, results, fresh: true, both_gains: vec![], timeline: vec![], iterate_ms: 0.0, tracked, target_at: None,
    };
    let theta_postflop::run::Ended { iterations: counted, why, guard: gr, made, .. } = theta_postflop::run::solve(&mut s, &when, &mut settle)?;
    let (done, gr) = (counted - before, gr.of_the_run(before));
    if let Some(g) = s.gpu.take() {
        s.spot.engine.gpu_finish(g).map_err(Stopped::GpuFailed)?;
    }
    // Both: the share it ran at and why it calibrated or clamped, before the run is handed back.
    let both_info = s.both.as_ref().map(device::both_info);
    if let Some(b) = s.both.take() {
        s.spot.engine.both_finish(b).map_err(Stopped::GpuFailed)?;
    }
    let warning = gr.warning.as_ref().map(|w| Spiking::of(w, &gr.checks, &s.both_gains));
    s.report(gr.extension.map_or(max, |e| e.max_iterations), &gr.checks, gr.last_state, gr.extension, Some(&settle), Some(why), warning.as_ref());
    let Running { spot, results, memory, both_gains, timeline, iterate_ms, tracked, target_at, .. } = s;
    spot.results = results;
    spot.engine.with_game(|game| {
        let from = u64::from(game.iteration).saturating_sub(counted);
        let made = made.into_iter().map(|check| Check { iteration: check.iteration + from, ..check }).collect();
        game.checks = Checks { accuracy_of: rule, counted_from: Some(from as u32), made };
    })?;
    spot.kept.iterations = spot.engine.iteration().unwrap_or(spot.kept.iterations + done - start_at);
    let mut run = Run {
        iterations: done, total_iterations: spot.kept.iterations, elapsed_ms: started.elapsed().as_millis() as u64, target_exploitability_pct: accuracy, accuracy_of: rule,
        converged: spot.results.held(rule) <= target, cancelled: why == Why::Cancelled,
        estimate: Some(memory), device: if both_info.is_some() { Wanted::Both } else if on_gpu { Wanted::Gpu } else { Wanted::Cpu }.name().into(),
        device_note: Some(spot.device.solve_note.as_ref().or(spot.device.current().note.as_ref()).cloned()),
        checks: Some(crate::spike_guard::checked(&gr.checks, &both_gains)), check_times: Some(timeline), iterate_ms: Some(iterate_ms.round()),
        spike_guard: Extended::of(&gr, &both_gains), accuracy_warning: warning, time_limit_s: time_limit,
        // The CFR variant (and so the averaging weight) the solve ran.
        cfr_variant: weight::named(spot)?.map(|v| v.to_string()),
        ..Run::default()
    };
    if let Some((kernel, note, sums)) = gpu_kernel {
        (run.gpu_kernel, run.gpu_kernel_note, run.gpu_sums) = (Some(kernel.into()), note, Some(sums.into()));
    }
    // A nodelocked solve counts for its own class (`device::start`), never for the open spot's; asked for by name it has none.
    if spot.fast && why != Why::Cancelled && (spot.device.now.is_some() || !spot.engine.has_nodelocks()?) {
        let (used, tuned) = device::solve_threads(spot.threads);
        let representative = device::representative(used, tuned, ticket.alone());
        device::observe_solve(spot.device.current(), on_gpu, both_info.as_ref().map(|b| b.0), started.elapsed().as_secs_f64(), done - start_at, representative);
    }
    // A GPU was there and not used (device::loud): said in the run, in the answer's warnings and once on stderr.
    let device_warning = spot.device.solve_note.as_deref().and_then(|n| device::loud(n.trim_start_matches("solved on the CPU: "))).or_else(|| spot.device.current().warning.clone());
    if let Some(w) = device_warning.as_ref().filter(|_| !on_gpu && both_info.is_none()) {
        run.device_warning = Some(w.clone());
        device::warn_once(w);
    }
    if let Some((share, note, units)) = both_info {
        run.gpu_share = Some((share as f64 * 1000.0).round() / 1000.0);
        run.gpu_units = Some(Units { gpu: units.0, all: units.1 });
        if let Some(n) = note {
            run.device_note = Some(Some(match run.device_note.flatten() {
                Some(before) => format!("{before}; {n}"),
                None => n,
            }));
        }
    }
    let at_target = why != Why::Time && spot.results.held(rule) <= target && settle.may_stop_at_target();

    if settle.on() {
        let sr = settle.report();
        run.settle = Some(Verdict::of(&sr, tracked, target_at, why == Why::Settled));
        // With the early stop the target ends a solve that is still moving: no limit did, so nothing is flagged.
        let limit = if why == Why::Time { Limit::Time } else { Limit::Iterations };
        run.settle_warning = Unsettled::of(&sr, limit).filter(|_| why != Why::Cancelled && !(settle.config.early && at_target));
    }
    // Only a run with a clock, or with the early stop, says why it stopped (a Default run's answer stays as it was).
    if time_limit.is_some() || settle.config.early {
        run.stopped_by = Some(match why {
            Why::Cancelled => StoppedBy::Cancelled,
            Why::Settled => StoppedBy::Settled,
            Why::Time => StoppedBy::Time,
            _ if at_target => StoppedBy::Target,
            _ if gr.ending == Some(Ending::Recovered) => StoppedBy::Recovered,
            _ => StoppedBy::Iterations,
        });
    }
    if run.iterations > 0 {
        spot.last_iterate_note = notes::last_iterate(spot, &run)?;
        run.last_iterate_note = spot.last_iterate_note.clone();
    }
    Ok(run)
}
