//! A solve of an open spot by the one solve loop (`theta_postflop::run`): on the CPU, the GPU or both, with its progress, and what its answer says of how it
//! ran. What is around it (the second try on the CPU after a GPU's fault, the spot's notes) is in `spots.rs`.

use super::*;
use theta_postflop::convergence::{Check, Ending, Extension, State};
use theta_postflop::run::{self, Grid, Limits, Now, Solve, Why};
use theta_postflop::settle::Settle;

/// The spot as the solve loop takes it. How exact it is, is % of what the pot is worth; the target itself is held in the pot's unit.
struct Running<'a> {
    spot: &'a mut Spot,
    control: Option<theta_runtime::control::Control>,
    started: Instant,
    handle: Option<&'a str>,
    memory: Option<Value>,
    /// What the progress says of the solve's cost, once it has begun.
    est: Option<Value>,
    begun: bool,
    rule: Rule,
    /// In the pot's unit.
    target: f64,
    max: u64,
    done: u64,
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
    timeline: Vec<Value>,
    iterate_ms: f64,
    /// The first decisions, for the settled-root check, and the first check that met the target.
    tracked: Vec<String>,
    target_at: Option<u64>,
}

impl Running<'_> {
    /// Tells who waits where the solve is. `cap`: the iteration limit now. `ended`: this is the last word, and why.
    #[allow(clippy::too_many_arguments)]
    fn report(&self, cap: u64, checks: &[Check], state: Option<State>, extension: Option<Extension>, settle: Option<&Settle>, ended: Option<Why>, warning: Option<Value>) {
        let Some(p) = self.control.as_ref().and_then(|c| c.progress.clone()) else { return };
        let (done, cancelled, finished) = (self.done, ended == Some(Why::Cancelled), ended.is_some());
        let (r, scale) = (&self.results, self.spot.scale);
        let ms = self.started.elapsed().as_millis() as u64;
        let pct = r.exploitability / scale * 100.0;
        let mut m = json!({
            "phase": "postflop", "building": false, "handle": self.handle,
            "status": format!("Iteration {done}: exploitable for {pct:.3}% of the pot"),
            "deals": done, "total": cap, "fraction": if cap > 0 { (done as f64 / cap as f64).min(1.0) } else { 1.0 },
            "elapsed_ms": ms, "deals_per_second": if ms > 0 { done as f64 * 1000.0 / ms as f64 } else { 0.0 },
            "iterations": done, "exploitability": r.exploitability, "exploitability_pct": pct,
            "ev": r.ev, "done": finished, "cancelled": cancelled, "estimate": self.est,
            // The last 100 checks (all of them are in the result): a report per chunk must stay small.
            "checks": crate::spike_guard::checks_json(&checks[checks.len().saturating_sub(100)..], &self.both_gains[self.both_gains.len().saturating_sub(100)..]),
            "accuracy_of": self.rule,
            "checks_total": checks.len(),
        });
        crate::worst_gain::put(&mut m, r.gain, scale, &bunching::two_seats(self.spot.kept.typed.as_deref()));
        m["status"] = json!(format!("Iteration {done}: exploitable for {pct:.3}% of the pot on average{}", crate::worst_gain::beside(&m, 3)));
        if let Some(s) = state {
            m["convergence"] = json!(s.name());
        }
        if let Some(e) = extension {
            m["spike_guard"] = json!({"limit": e.limit.name(), "at_iteration": e.at_iteration, "max_iterations": e.max_iterations, "max_seconds": e.max_secs});
        }
        if let Some(w) = warning {
            m["accuracy_warning"] = w;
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
        self.done
    }

    fn iterate(&mut self, n: u64, then_check: bool) -> Result<(), Stopped> {
        if !self.begun {
            // The estimate is in the first progress report, before any iteration. (Until 2026-12-28 a solve without one, after a nodelock, a resolve, a
            // trusted read or a player model, said its last word again before every stretch.)
            self.begun = true;
            self.est = self.memory.clone();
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
        Ok(self.results.held(self.rule) / self.spot.scale * 100.0)
    }

    fn meets(&self, _: f64, _: f64) -> bool {
        self.results.held(self.rule) <= self.target
    }

    fn frequencies(&mut self, _: &Settle) -> Option<Vec<Vec<f64>>> {
        Some(self.tracked.iter().map(|p| decision_frequencies(self.spot, p)).collect())
    }

    fn cancelled(&self) -> bool {
        self.control.as_ref().is_some_and(|c| c.cancel.load(Ordering::Relaxed))
    }

    fn progress(&mut self, now: &Now) {
        if now.checked.is_some() {
            self.both_gains.push([Rule::Average, Rule::Worst].map(|r| self.results.held(r) / self.spot.scale * 100.0));
            self.timeline.push(json!([self.done, (self.started.elapsed().as_secs_f64() * 1000.0).round(), self.iterate_ms.round()]));
            if now.settle.on() && self.target_at.is_none() && self.results.held(self.rule) <= self.target {
                self.target_at = Some(self.done);
            }
        }
        self.report(now.cap, now.guard.checks(), now.guard.state(), now.guard.extension(), Some(now.settle), None, None);
    }
}

/// What the operations after a solve ask of its `run` ([`run_solver_loop`], [`super::Spot::solve_again`] and `as_model::solve_against` write it).
#[derive(serde::Deserialize)]
pub(super) struct Ran {
    pub iterations: u64,
    pub converged: bool,
    pub cancelled: bool,
    pub target_exploitability_pct: f64,
    /// Whose accuracy the target is (null: the call's own).
    pub target_from: Option<String>,
    pub accuracy_of: Rule,
    pub cfr_variant: Option<String>,
    pub device: String,
    pub device_note: Option<String>,
    /// Of an answer to a player model: whether it is one walk, not a solve.
    pub exact_best_response: Option<bool>,
    pub settle: Option<Settled>,
    pub settle_warning: Option<Value>,
}

#[derive(serde::Deserialize)]
pub(super) struct Settled {
    pub settled: Value,
}

impl Ran {
    pub fn of(run: &Value) -> Result<Ran, String> {
        serde::Deserialize::deserialize(run).map_err(|e| format!("the solve's report: {e}"))
    }
}

/// `gpu_failed`: the note of a solve the GPU failed before; this one runs on the CPU.
pub(super) fn run_solver_loop(spot: &mut Spot, limits: &RunLimits, handle: Option<&str>, memory: Option<Value>, gpu_failed: Option<String>) -> Result<Value, Stopped> {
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
    let when = Limits { clock: time_limit, since: started, timing, guard, ..Limits::new(if arrived { start_at } else { max }, Some(accuracy.max(0.0)), Grid::Steps(&grid)) };
    let mut s = Running {
        spot, control: theta_runtime::control::current(), started, handle, memory: memory.clone(), est: None, begun: false, rule, target, max, done: start_at,
        gpu, both, brought_back: true, results, fresh: true, both_gains: vec![], timeline: vec![], iterate_ms: 0.0, tracked, target_at: None,
    };
    let run::Ended { iterations: done, why, guard: gr, .. } = run::solve(&mut s, &when, &mut settle)?;
    if let Some(g) = s.gpu.take() {
        s.spot.engine.gpu_finish(g).map_err(Stopped::GpuFailed)?;
    }
    // Both: the share it ran at and why it calibrated or clamped, before the run is handed back.
    let both_info = s.both.as_ref().map(device::both_info);
    if let Some(b) = s.both.take() {
        s.spot.engine.both_finish(b).map_err(Stopped::GpuFailed)?;
    }
    let warning = gr.warning.as_ref().map(crate::spike_guard::warning_json).map(|mut w| {
        crate::spike_guard::as_means(&mut w, &[("exploitability_pct", ""), ("best_exploitability_pct", "best_iteration")], &gr.checks, &s.both_gains);
        w
    });
    s.report(gr.extension.map_or(max, |e| e.max_iterations), &gr.checks, gr.last_state, gr.extension, Some(&settle), Some(why), warning.clone());
    let Running { spot, results, est, both_gains, timeline, iterate_ms, tracked, target_at, .. } = s;
    spot.results = results;
    spot.kept.iterations = spot.engine.iteration().unwrap_or(spot.kept.iterations + done - start_at);
    let mut run = json!({
        "iterations": done,
        "total_iterations": spot.kept.iterations,
        "elapsed_ms": started.elapsed().as_millis() as u64,
        "target_exploitability_pct": accuracy,
        "accuracy_of": rule,
        "converged": spot.results.held(rule) <= target,
        "cancelled": why == Why::Cancelled,
        // Also where no iteration ran (max_iterations 0): the storage the tree is in.
        "estimate": est.or(memory),
        "device": if both_info.is_some() { "both" } else if on_gpu { "gpu" } else { "cpu" },
        "device_note": spot.device.solve_note.as_ref().or(spot.device.current().note.as_ref()),
        "checks": crate::spike_guard::checks_json(&gr.checks, &both_gains),
        "check_times": timeline,
        "iterate_ms": iterate_ms.round(),
    });
    engine::Engine::gpu_kernel_json(&mut run, gpu_kernel);
    // A nodelocked solve counts for its own class (`device::start`), never for the open spot's; asked for by name it has none.
    if spot.fast && why != Why::Cancelled && (spot.device.now.is_some() || !spot.engine.has_nodelocks()?) {
        let (used, tuned) = device::solve_threads(spot.threads);
        let representative = device::representative(used, tuned, ticket.alone());
        device::observe_solve(spot.device.current(), on_gpu, both_info.as_ref().map(|b| b.0), started.elapsed().as_secs_f64(), done - start_at, representative);
    }
    // A GPU was there and not used (device::loud): said in the run, in the answer's warnings and once on stderr.
    let device_warning = spot.device.solve_note.as_deref().and_then(|n| device::loud(n.trim_start_matches("solved on the CPU: "))).or_else(|| spot.device.current().warning.clone());
    if let Some(w) = device_warning.as_ref().filter(|_| !on_gpu && both_info.is_none()) {
        run["device_warning"] = json!(w);
        device::warn_once(w);
    }
    // The CFR variant (and so the averaging weight) the solve ran.
    if let Some(v) = weight::named(spot)? {
        run["cfr_variant"] = json!(v);
    }
    if let Some((share, note, units)) = both_info {
        run["gpu_share"] = json!((share as f64 * 1000.0).round() / 1000.0);
        run["gpu_units"] = json!({"gpu": units.0, "all": units.1});
        if let Some(n) = note {
            run["device_note"] = json!(match run["device_note"].as_str() {
                Some(before) => format!("{before}; {n}"),
                None => n,
            });
        }
    }
    if let Some(mut x) = crate::spike_guard::extension_json(&gr) {
        crate::spike_guard::as_means(&mut x, &[("spike_pct", "at_iteration"), ("best_pct", "best_iteration")], &gr.checks, &both_gains);
        run["spike_guard"] = x;
    }
    if let Some(w) = warning {
        run["accuracy_warning"] = w;
    }
    let at_target = why != Why::Time && spot.results.held(rule) <= target && settle.may_stop_at_target();

    if settle.on() {
        let sr = settle.report();
        run["settle"] = crate::settle::run_json(&sr, &tracked, target_at, why == Why::Settled);
        // With the early stop the target ends a solve that is still moving: no limit did, so nothing is flagged.
        if let Some(w) = crate::settle::warning_json(&sr, if why == Why::Time { "time" } else { "iterations" }).filter(|_| why != Why::Cancelled && !(settle.config.early && at_target)) {
            run["settle_warning"] = w;
        }
    }
    // Only a run with a clock, or with the early stop, says why it stopped (a Default run's answer stays as it was).
    if time_limit.is_some() || settle.config.early {
        if let Some(t) = time_limit {
            run["time_limit_s"] = json!(t);
        }
        run["stopped_by"] = json!(if why == Why::Cancelled {
            "cancelled"
        } else if why == Why::Settled {
            "settled"
        } else if why == Why::Time {
            "time"
        } else if at_target {
            "target"
        } else if gr.ending == Some(Ending::Recovered) {
            "recovered"
        } else {
            "iterations"
        });
    }
    if run["iterations"].as_u64() > Some(0) {
        spot.last_iterate_note = notes::last_iterate(spot, &run)?;
        if let Some(note) = &spot.last_iterate_note {
            run["last_iterate_note"] = json!(note);
        }
    }
    Ok(run)
}
