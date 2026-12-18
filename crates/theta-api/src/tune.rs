//! `tune`: measures theta's speed-only settings on this machine and saves the best ones
//! (theta_preflop::tuning, docs/USAGE.md §15 "Auto-tuning").
//!
//! Every knob is tried on a small representative workload, run through the same operations a
//! user calls (`nash`, `postflop_solve`, `postflop_solve_multiway`): each candidate value in turn,
//! interleaved and repeated, the median wall time kept. A value is accepted only when its answer
//! agrees with the default's on the same input (the same bits for the deterministic parts; within
//! the noise of two default runs for multi-thread Monte Carlo; within the GPU agreement bounds for
//! the device) and when it is at least [`MARGIN`] faster than the default; otherwise the default
//! stays. Knobs are tuned one after another, each with the values already chosen in force.
//!
//! Profiles: `quick` (~15 s: the thread counts of the main parts and the river device classes;
//! what runs on first use), `default` (~60-90 s: every knob, river and turn device classes),
//! `thorough` (several minutes: more candidates, more repeats, larger workloads, flop classes).
//!
//! First use ([`ensure`]): before the first solve with no valid tuning file (missing, unreadable,
//! another machine or theta version), the quick profile runs, the file is written, then the
//! solve. A lock file keeps two processes from tuning at once (the other waits for the file);
//! a failed or cancelled calibration writes nothing and the call runs on the built-in defaults.

use crate::control::{self, Control};
use crate::Output;
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use theta_preflop::tuning::{self, Workload};

/// One-thread references of the M3 Pro (5P + 6E, 2026-12-14) the time estimates were fitted on:
/// seconds for 200k Monte Carlo deals of [`monte_carlo`], and seconds per iteration of the turn
/// spot (theta-check's turn_srp, 20 iterations, the exploitability check included). A machine's
/// `*_estimate_scale` is its time over these.
const REF_MC_200K_1T: f64 = 0.31;
const REF_PF_TURN_1T: f64 = 0.0245;

/// A candidate must beat the default's median by this fraction to replace it.
pub const MARGIN: f64 = 0.03;

static RUNNING: AtomicBool = AtomicBool::new(false);
static AUTO: AtomicBool = AtomicBool::new(true);

/// Turns the calibration on first use off for this process (`theta --no-tune`).
pub fn set_auto(on: bool) {
    AUTO.store(on, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Quick,
    Default,
    Thorough,
}

impl Profile {
    pub fn parse(s: &str) -> Result<Profile, String> {
        match s {
            "quick" => Ok(Profile::Quick),
            "default" | "" => Ok(Profile::Default),
            "thorough" => Ok(Profile::Thorough),
            other => Err(format!("profile {other:?}: quick, default or thorough")),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Profile::Quick => "quick",
            Profile::Default => "default",
            Profile::Thorough => "thorough",
        }
    }
    fn repeats(self, busy: bool) -> usize {
        match self {
            // On a busy machine the quick profile repeats twice: it keeps to its time and leaves the cores
            // to the other work sooner (the medians are noisier there anyway).
            Profile::Quick if busy => 2,
            Profile::Quick => 3,
            Profile::Default => 3,
            Profile::Thorough => 5,
        }
    }
    /// The time the profile aims at. Knobs left when 1.5x of it has passed keep their defaults; on a busy machine
    /// the budget itself is the limit, and a knob whose measurement would not end within it is not started
    /// ([`Session::measure`]).
    pub fn budget(self) -> Duration {
        Duration::from_secs(match self {
            Profile::Quick => 15,
            Profile::Default => 75,
            Profile::Thorough => 300,
        })
    }
}

/// The operations that solve: they wait for the first-use calibration.
const SOLVES: &[&str] = &[
    "nash",
    "subtree_from",
    "postflop_solve",
    "postflop_solve_multiway",
    "postflop_report",
    "postflop_study",
    "review_hands",
    "hand_histories",
    "line_stats",
    "bunching",
];

/// Before a solving operation: when the tuning file is missing or not valid for this machine and
/// theta, runs the quick profile and writes it (see the module documentation). Does nothing with
/// `THETA_TUNE=off`, `--no-tune`, for `estimate_only` calls, or inside a calibration.
pub fn ensure(name: &str, args: &Value) {
    if !SOLVES.contains(&name)
        || args.get("estimate_only").and_then(Value::as_bool) == Some(true)
        || !AUTO.load(Ordering::Relaxed)
        || RUNNING.load(Ordering::Relaxed)
    {
        return;
    }
    let why = match tuning::state() {
        tuning::State::Valid(_) | tuning::State::Off => return,
        tuning::State::Missing => "first run on this machine".to_string(),
        tuning::State::Invalid(why) => format!("the speed settings need measuring again ({why})"),
    };
    let path = tuning::path().map_or("?".into(), |p| p.display().to_string());
    let note = format!("{why}: measuring speed settings (~15 s, saved to {path}; THETA_TUNE=off or --no-tune to skip)...");
    eprintln!("theta: {note}");
    let outer = control::current();
    if let Some(p) = outer.as_ref().and_then(|c| c.progress.clone()) {
        p(&json!({"phase": "tuning", "status": note, "building": true, "deals": 0, "total": 0, "fraction": 0.0,
                  "elapsed_ms": 0, "deals_per_second": 0.0, "done": false, "cancelled": false}));
    }
    let Some(_lock) = tuning::lock() else {
        // Another process is measuring: wait for its file (up to a minute), else the defaults.
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(250));
            if matches!(tuning::state(), tuning::State::Valid(_)) {
                tuning::reload();
                return;
            }
        }
        eprintln!("theta: another theta is still measuring; this run uses the built-in defaults");
        return;
    };
    let cancel = outer.map(|c| c.cancel);
    match calibrate(Profile::Quick, cancel.as_deref()) {
        Ok(doc) => match tuning::store(&doc) {
            Ok(p) => eprintln!("theta: speed settings saved to {} ({:.1} s; `theta tune --show`)", p.display(), doc["seconds"].as_f64().unwrap_or(0.0)),
            Err(e) => eprintln!("theta: could not save the speed settings ({e}); this run uses them, the next one measures again"),
        },
        Err(e) => eprintln!("theta: speed measurement stopped ({e}); this run uses the built-in defaults"),
    }
}

/// The `tune` operation: `{"profile": "quick" | "default" | "thorough", "show": bool,
/// "reset": bool, "save": bool}`.
pub fn run(args: &Value) -> Result<Output, String> {
    if args.get("reset").and_then(Value::as_bool) == Some(true) {
        let removed = tuning::reset()?;
        let p = tuning::path().map(|p| p.display().to_string()).unwrap_or_default();
        return Ok(Output { json: json!({"removed": removed, "file": p}), text: if removed { format!("removed {p}") } else { format!("no tuning file at {p}") } });
    }
    if args.get("show").and_then(Value::as_bool) == Some(true) {
        let mut shown = tuning::show();
        shown["limits"]["tune_threads"] = json!(tune_threads().unwrap_or_else(theta_preflop::sysinfo::cores));
        let text = show_text(&shown);
        return Ok(Output { json: shown, text });
    }
    // Measuring takes a minute or more: only when asked for by name.
    let profile = Profile::parse(
        args.get("profile").and_then(Value::as_str).ok_or("missing field `profile` (quick, default or thorough), or `show` / `reset`")?,
    )?;
    let save = args.get("save").and_then(Value::as_bool).unwrap_or(true);
    let _lock = if save { Some(tuning::lock().ok_or("another theta is measuring the speed settings now; try again when it is done")?) } else { None };
    let cancel = control::current().map(|c| c.cancel);
    let doc = calibrate(profile, cancel.as_deref())?;
    let mut text = table_text(&doc);
    let mut out = doc.clone();
    if save {
        let p = tuning::store(&doc)?;
        out["file"] = json!(p);
        text.push_str(&format!("\nsaved to {}", p.display()));
    }
    Ok(Output { json: out, text })
}

// ------------------------------------------------------------------ measuring

/// One workload's answer, reduced to what must agree.
#[derive(Clone, Debug)]
enum Answer {
    /// Deterministic: the canonical text of the answer.
    Exact(String),
    /// Monte Carlo: the action frequencies of the decisions reached in at least 1% of the deals.
    Sampled(Vec<f64>),
    /// Postflop: game values (OOP, IP), exploitability, the pot.
    Postflop([f64; 3], f64),
}

struct Run {
    seconds: f64,
    answer: Answer,
}

type Workload_<'w> = dyn Fn(usize) -> Result<Run, String> + 'w;

/// The answer fields of an operation's JSON: drops timing, threads, device and run details.
fn canonical(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| {
                    let k = k.as_str();
                    !(["run", "handle", "estimate", "threads", "device", "device_note", "cache", "cached", "memory", "tree", "progress", "saved"].contains(&k)
                        || k.ends_with("_ms")
                        || k.contains("elapsed")
                        || k.contains("seconds"))
                })
                .map(|(k, v)| (k.clone(), canonical(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

fn timed(op: &str, args: &Value) -> Result<(f64, Value), String> {
    let t = Instant::now();
    let out = crate::call_uncached(op, args)?;
    Ok((t.elapsed().as_secs_f64(), out.json))
}

fn exact(op: &str, args: Value) -> Result<Run, String> {
    let (seconds, json) = timed(op, &args)?;
    Ok(Run { seconds, answer: Answer::Exact(canonical(&json).to_string()) })
}

fn sampled(args: Value) -> Result<Run, String> {
    let (seconds, json) = timed("nash", &args)?;
    let deals = args["iterations"].as_f64().unwrap_or(1.0);
    let mut freqs = Vec::new();
    for n in json["nodes"].as_array().into_iter().flatten() {
        if n["type"] != "decision" || n["visits"].as_f64().unwrap_or(0.0) < deals * 0.01 {
            continue;
        }
        for a in n["actions"].as_array().into_iter().flatten() {
            freqs.push(a["frequency"].as_f64().unwrap_or(0.0));
        }
    }
    Ok(Run { seconds, answer: Answer::Sampled(freqs) })
}

fn postflop(args: Value) -> Result<Run, String> {
    let (seconds, json) = timed("postflop_solve", &args)?;
    let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    if let Some(d) = args.get("device").and_then(Value::as_str).filter(|d| *d != "auto") {
        if json["run"]["device"] != d {
            return Err(format!("asked for the {d}, ran on the {}: {}", json["run"]["device"], json["run"]["device_note"]));
        }
    }
    Ok(Run {
        seconds,
        answer: Answer::Postflop([f(&json["game_value"]["oop"]), f(&json["game_value"]["ip"]), f(&json["exploitability"])], f(&json["pot_value"])),
    })
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return f64::INFINITY;
    }
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>() / a.len() as f64
}

/// Whether `got` agrees with `want` (the default's answer to the same input); `noise`: the
/// distance between two default Monte Carlo runs.
fn agrees(want: &Answer, got: &Answer, noise: f64) -> Result<(), String> {
    match (want, got) {
        (Answer::Exact(a), Answer::Exact(b)) => (a == b).then_some(()).ok_or_else(|| "a different answer (not bit-identical)".into()),
        (Answer::Sampled(a), Answer::Sampled(b)) => {
            let d = distance(a, b);
            let limit = (3.0 * noise).max(0.02);
            (d <= limit).then_some(()).ok_or_else(|| format!("frequencies {d:.4} apart on average (noise {noise:.4}, limit {limit:.4})"))
        }
        (Answer::Postflop(a, pot), Answer::Postflop(b, _)) => {
            // As theta-api's GPU agreement tests: values within both exploitabilities + 0.2 % of the pot,
            // exploitabilities within 0.2 % of the pot + 10 % (`noise` > 0: that share; 50 % for a last iterate, which swings 2x).
            let bound = a[2] + b[2] + 0.002 * pot;
            let values = (a[0] - b[0]).abs() <= bound && (a[1] - b[1]).abs() <= bound;
            let rel = if noise > 0.0 { noise } else { 0.1 };
            let expl = (a[2] - b[2]).abs() <= 0.002 * pot + rel * a[2].max(b[2]);
            (values && expl).then_some(()).ok_or_else(|| format!("values {:?} vs {:?} (bound {bound:.3})", a, b))
        }
        _ => Err("answers of different kinds".into()),
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    match v.len() {
        0 => f64::NAN,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// What the machine had to spare when the calibration started (resource limits, refactor phase 6): the load of
/// other work, memory, theta's own limits. Recorded in the tuning document and shown by `theta tune --show`.
struct Machine {
    cores: usize,
    load: Option<f64>,
    available: Option<u64>,
    memory_limit: Option<u64>,
    /// Other work keeps at least half the cores busy (1-minute load average).
    busy: bool,
}

impl Machine {
    fn now() -> Machine {
        let cores = theta_preflop::sysinfo::cores();
        let load = theta_runtime::sysinfo::load_average();
        Machine {
            cores,
            load,
            available: theta_runtime::sysinfo::available_memory(),
            memory_limit: theta_preflop::resources::default_memory_limit(),
            busy: std::env::var("THETA_TUNE_BUSY").map(|v| v == "1").unwrap_or_else(|_| load.is_some_and(|l| l >= 0.5 * cores as f64)),
        }
    }
}

/// Memory a calibration spot may take at most: theta's memory limit and half of what is available now (the
/// rest is the other programs'); None where neither is known.
fn memory_room(m: &Machine) -> Option<u64> {
    match (m.memory_limit, m.available.map(|a| a / 2)) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

struct Session<'a> {
    profile: Profile,
    start: Instant,
    machine: Machine,
    /// The calibration stops starting knobs after this long (1.5x the budget; the budget when busy).
    deadline: Duration,
    /// Knobs actually measured so far (the first is always measured, so a busy machine still gets one).
    measured: usize,
    cancel: Option<&'a AtomicBool>,
    knobs: Map<String, Value>,
    speeds: Map<String, Value>,
    /// Chosen values kept in force for the knobs measured later.
    chosen: Vec<(String, Value)>,
}

impl Session<'_> {
    fn check(&self) -> Result<(), String> {
        if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err("cancelled".into());
        }
        Ok(())
    }

    fn over_budget(&self) -> bool {
        self.start.elapsed() > self.deadline
    }

    fn repeats(&self) -> usize {
        self.profile.repeats(self.machine.busy)
    }

    /// Whether `spot` (a `postflop_solve` / `postflop_solve_multiway` argument) fits in the memory the
    /// calibration may use ([`memory_room`]); else `knob` is recorded as not measured and false returned.
    fn fits(&mut self, knob: &str, op: &str, spot: &Value) -> Result<bool, String> {
        let Some(room) = memory_room(&self.machine) else { return Ok(true) };
        let mut a = spot.clone();
        a["estimate_only"] = json!(true);
        let est = self.with_chosen(|| crate::call_uncached(op, &a))?;
        // postflop_solve: `estimate.memory_bytes`; postflop_solve_multiway: `bytes` (f32 state).
        let need = est.json["estimate"]["memory_bytes"].as_u64().or_else(|| est.json["bytes"].as_u64()).unwrap_or(0);
        if need > room {
            self.skip(knob, &format!("not measured: its workload needs about {} MB, more than the {} MB the calibration may use now", need >> 20, room >> 20));
            return Ok(false);
        }
        Ok(true)
    }

    fn with_chosen<R>(&self, f: impl FnOnce() -> R) -> R {
        fn nest<R>(list: &[(String, Value)], f: Box<dyn FnOnce() -> R + '_>) -> R {
            match list.split_first() {
                None => f(),
                Some(((k, v), rest)) => tuning::with_override(k, v.clone(), || nest(rest, f)),
            }
        }
        nest(&self.chosen, Box::new(f))
    }

    fn skip(&mut self, knob: &str, why: &str) {
        self.knobs.insert(knob.into(), json!({"value": null, "measured": null, "note": why}));
    }

    /// Measures `candidates` (the first is the default) of `knob` on `work`, records the result
    /// and keeps the winner in force. Returns the winner and the medians (seconds).
    fn measure(&mut self, knob: &str, candidates: &[Value], workload: &str, work: &Workload_<'_>) -> Result<Option<(Value, Vec<f64>)>, String> {
        self.check()?;
        if self.over_budget() {
            self.skip(knob, "not measured: the profile's time was used up");
            return Ok(None);
        }
        let mut cands: Vec<Value> = Vec::new();
        for c in candidates {
            if !cands.contains(c) {
                cands.push(c.clone());
            }
        }
        if cands.len() < 2 {
            self.knobs.insert(knob.into(), json!({"value": cands.first(), "measured": null, "workload": workload, "note": "one candidate on this machine"}));
            return Ok(None);
        }
        let reps = self.repeats();
        let started = Instant::now();
        // Warm-up (tables, caches, page faults): not counted.
        self.with_chosen(|| tuning::with_override(knob, cands[0].clone(), || work(0)))?;
        // A knob whose runs would pass the deadline is not started (but the first knob always is): its cost is
        // about the warm-up's time per run.
        let predicted = started.elapsed().mul_f64((cands.len() * reps) as f64);
        if self.measured > 0 && self.start.elapsed() + predicted > self.deadline {
            let note = format!(
                "not measured: it would take about {:.1} s, past the profile's time ({:.0} s{})",
                predicted.as_secs_f64(),
                self.deadline.as_secs_f64(),
                if self.machine.busy { ", busy machine" } else { "" }
            );
            self.skip(knob, &note);
            return Ok(None);
        }
        self.measured += 1;
        let mut times = vec![Vec::new(); cands.len()];
        let mut answers: Vec<Vec<Option<Answer>>> = vec![vec![None; reps]; cands.len()];
        for r in 0..reps {
            for k in 0..cands.len() {
                let i = (k + r) % cands.len();
                self.check()?;
                let run = self.with_chosen(|| tuning::with_override(knob, cands[i].clone(), || work(r)))?;
                times[i].push(run.seconds);
                answers[i][r] = Some(run.answer);
            }
        }
        // Noise between the default's own runs (Monte Carlo): the median over repeat pairs.
        let noise = {
            let mut d: Vec<f64> = (1..reps)
                .filter_map(|r| match (&answers[0][r - 1], &answers[0][r]) {
                    (Some(Answer::Sampled(a)), Some(Answer::Sampled(b))) => Some(distance(a, b)),
                    _ => None,
                })
                .collect();
            if d.is_empty() { 0.0 } else { median(&mut d) }
        };
        let medians: Vec<f64> = times.iter_mut().map(|t| median(t)).collect();
        let mut rows = Map::new();
        let mut best = 0;
        for i in 0..cands.len() {
            let agree = (0..reps).try_for_each(|r| agrees(answers[0][r].as_ref().unwrap(), answers[i][r].as_ref().unwrap(), noise));
            rows.insert(
                label(&cands[i]),
                json!({"median_ms": (medians[i] * 1e4).round() / 10.0,
                       "runs_ms": times[i].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>(),
                       "agrees": agree.is_ok(), "disagreement": agree.err()}),
            );
            if i > 0 && rows[&label(&cands[i])]["agrees"] == true && medians[i] < medians[best] {
                best = i;
            }
        }
        if best != 0 && medians[best] > medians[0] * (1.0 - MARGIN) {
            best = 0;
        }
        let value = cands[best].clone();
        self.knobs.insert(
            knob.into(),
            json!({"value": value, "default": cands[0], "workload": workload, "repeats": reps,
                   "speedup": (medians[0] / medians[best] * 1000.0).round() / 1000.0,
                   "candidates": rows, "seconds": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0}),
        );
        self.chosen.push((knob.into(), value.clone()));
        Ok(Some((value, medians)))
    }
}

fn label(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Thread counts to try: every core first (the default), then the performance cores and the
/// counts between (Apple silicon), or a half and three quarters of the cores elsewhere.
fn thread_candidates(profile: Profile) -> Vec<Value> {
    let all = theta_preflop::sysinfo::cores();
    let p = theta_preflop::sysinfo::performance_cores();
    let mut v = vec![all];
    match (profile, p) {
        (Profile::Quick, Some(p)) => v.push(p),
        (Profile::Quick, None) => v.push((all / 2).max(1)),
        (Profile::Default, Some(p)) => v.extend([p, (p + all) / 2]),
        (Profile::Default, None) => v.extend([(all / 2).max(1), (all * 3 / 4).max(1)]),
        (Profile::Thorough, Some(p)) => v.extend([p, (p + all) / 2, (p / 2).max(1), all.saturating_sub(1).max(1)]),
        (Profile::Thorough, None) => v.extend([(all / 2).max(1), (all * 3 / 4).max(1), (all / 4).max(1), all.saturating_sub(1).max(1)]),
    }
    // THETA_TUNE_THREADS=N: the calibration uses at most N threads (a machine shared with other work); the
    // counts above it are not tried, N itself is.
    if let Some(cap) = tune_threads() {
        v.retain(|&n| n <= cap);
        if !v.contains(&cap) {
            v.insert(0, cap);
        }
    }
    v.into_iter().map(Value::from).collect()
}

/// `THETA_TUNE_THREADS`: the most threads a calibration may use (None: every core).
fn tune_threads() -> Option<usize> {
    std::env::var("THETA_TUNE_THREADS").ok()?.trim().parse::<usize>().ok().filter(|&n| n > 0).map(|n| n.min(theta_preflop::sysinfo::cores()))
}

// ------------------------------------------------------------------ workloads

const BB_DEFEND: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

/// A final table (ft6 / ft9 of results/batch_2026-12-14.md, in chips: BB 100, SB 50, no ante).
fn table(players: usize) -> Value {
    let stacks = [1800, 1150, 2500, 1400, 950, 2100, 1650, 1200, 2300];
    json!({"stacks": &stacks[..players], "big_blind": 100, "small_blind": 50})
}

fn payouts(players: usize) -> Value {
    json!(&[50.0, 32.0, 22.0, 16.0, 12.5, 10.0, 8.0, 6.5, 5.0][..players])
}

/// Monte Carlo push/fold: 6 players, 10 bb, SB 0.5 / BB 1, ante 0.125 bb from every stack
/// ("regular"), chip EV, at most 3 players in a pot.
fn monte_carlo(deals: u64) -> Value {
    json!({"stacks": [10, 10, 10, 10, 10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "ante_type": "regular",
           "equity": {"model": "chip_ev"}, "max_active": 3, "engine": "monte_carlo", "iterations": deals, "seed": 1})
}

/// theta-check's spots (BB defend vs BTN open, pot 1000, stack 2000, bets 33/75 % and all-in,
/// all-in raises, cap 2; no ante: the pot is given), a fixed number of iterations.
/// The handle every calibration solve is kept under (each replaces the last; closed at the end).
const HANDLE: &str = "theta-tune";

fn postflop_spot(board: &str, iterations: u64, stack: u64) -> Value {
    json!({"handle": HANDLE, "board": board, "pot": 1000, "stack": stack, "oop_range": BB_DEFEND, "ip_range": BTN_OPEN,
           "bets": {"flop": {"bet": "33,75", "raise": "a"}, "turn": {"bet": "33,75,a", "raise": "a"}, "river": {"bet": "33,75,a", "raise": "a"}},
           "cap": 2, "accuracy": 0, "max_iterations": iterations, "check_every": iterations})
}

fn multiway_spot(iterations: u64) -> Value {
    json!({"board": "Kc Qd 7h 4s", "pot": 30,
           "players": [{"name": "BB", "stack": 100, "range": "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s"},
                       {"name": "CO", "stack": 100, "range": "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s"},
                       {"name": "BTN", "stack": 100, "range": "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo"}],
           "bets": {"bet": [50], "raise": [], "allin": true}, "iterations": iterations, "check_every": 100000})
}

/// Others for MTT ICM: `n` stacks, a different set per repeat (DE-ICM keeps fields it worked out).
fn others(n: usize, rep: usize) -> Value {
    json!((0..n).map(|i| 1000 + ((i * 37 + rep * 101) % 3000)).collect::<Vec<_>>())
}

/// Runs a calibration of `profile`; the tuning document (not saved).
pub fn calibrate(profile: Profile, cancel: Option<&AtomicBool>) -> Result<Value, String> {
    struct Running;
    impl Drop for Running {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::Relaxed);
        }
    }
    if RUNNING.swap(true, Ordering::Relaxed) {
        return Err("a calibration is already running in this process".into());
    }
    let _running = Running;
    // The inner operations report no progress to the caller's job and see no thread budget.
    // An outer budget (a call's `threads`) would hide every thread candidate.
    let out = control::under(Control::default(), || theta_preflop::resources::without_budget(|| calibrate_inner(profile, cancel)));
    // The solved spots stay open under one handle: close them.
    let _ = crate::call_uncached("postflop_close", &json!({"handle": HANDLE}));
    out
}

fn calibrate_inner(profile: Profile, cancel: Option<&AtomicBool>) -> Result<Value, String> {
    let machine = Machine::now();
    let deadline = if machine.busy { profile.budget() } else { profile.budget().mul_f64(1.5) };
    let busy = machine.busy;
    let mut s = Session { profile, start: Instant::now(), machine, deadline, measured: 0, cancel, knobs: Map::new(), speeds: Map::new(), chosen: Vec::new() };
    let quick = profile == Profile::Quick;
    let thorough = profile == Profile::Thorough;
    let threads = thread_candidates(profile);
    let scale = |q: u64, d: u64, t: u64| match profile {
        Profile::Quick => q,
        Profile::Default => d,
        Profile::Thorough => t,
    };

    // Monte Carlo preflop.
    // The quick profile on a busy machine: half the deals and turn iterations (the same spots).
    let half = |n: u64| if quick && busy { n / 2 } else { n };
    let deals = half(scale(500_000, 1_000_000, 3_000_000));
    s.measure(Workload::MonteCarlo.knob(), &threads, "nash monte_carlo, 6 players 10 bb push/fold", &|_| sampled(monte_carlo(deals)))?;
    if !quick {
        let batches = if thorough { vec![1024, 256, 4096, 16384] } else { vec![1024, 256, 4096] };
        s.measure("mc.deal_batch", &batches.into_iter().map(Value::from).collect::<Vec<_>>(), "nash monte_carlo, 6 players 10 bb push/fold", &|_| {
            sampled(monte_carlo(deals))
        })?;
    } else {
        s.skip("mc.deal_batch", "not measured by the quick profile (theta tune measures it)");
    }
    // Enumerated nash (ICM ends) and ICM lanes.
    let n_players = if thorough { 9 } else { 6 };
    let icm_nash = {
        let mut a = table(n_players);
        a["iterations"] = json!(scale(100, 300, 100));
        a["equity"] = json!({"model": "icm", "payouts": payouts(n_players)});
        a
    };
    let w = format!("nash enumerated, ICM, {n_players}-player final table push/fold");
    s.measure(Workload::Nash.knob(), &threads, &w, &|_| exact("nash", icm_nash.clone()))?;
    if !quick {
        s.measure("icm.lanes", &[json!(8), json!(4), json!(16)], &w, &|_| exact("nash", icm_nash.clone()))?;
    } else {
        s.skip("icm.lanes", "not measured by the quick profile");
    }

    // FGS.
    let fgs = {
        let mut a = table(6);
        a["iterations"] = json!(scale(30, 100, 30));
        a["equity"] = json!({"model": "fgs", "payouts": payouts(6), "depth": if thorough { 2 } else { 1 }});
        a
    };
    let w = format!("nash FGS depth {}, 6-player final table", if thorough { 2 } else { 1 });
    s.measure(Workload::Fgs.knob(), &threads, &w, &|_| exact("nash", fgs.clone()))?;
    if !quick {
        s.measure("fgs.chunk", &[json!(64), json!(16), json!(256)], &w, &|_| exact("nash", fgs.clone()))?;
    } else {
        s.skip("fgs.chunk", "not measured by the quick profile");
    }

    // DE-ICM (MTT ICM with many players at other tables).
    let field = scale(300, 1000, 1000) as usize;
    let mtt = move |rep: usize| {
        let mut a = table(6);
        a["iterations"] = json!(30);
        a["equity"] = json!({"model": "mtt_icm", "payouts": (1..=60).map(|i| 100.0 / i as f64).collect::<Vec<_>>(), "other_stacks": others(field, rep)});
        exact("nash", a)
    };
    let w = format!("nash MTT ICM (DE-ICM), 6 at the table, {field} at other tables");
    s.measure(Workload::Icm.knob(), &threads, &w, &mtt)?;
    if !quick {
        s.measure("deicm.lanes", &[json!(4), json!(2), json!(8)], &w, &mtt)?;
    } else {
        s.skip("deicm.lanes", "not measured by the quick profile");
    }

    // Postflop: theta's kernel on the CPU.
    let turn = postflop_spot("Kh7d2c5s", half(scale(30, 60, 120)), 2000);
    let w = "postflop_solve turn_srp (Kh7d2c5s) on the CPU";
    let cpu = |a: &Value| {
        let mut a = a.clone();
        a["device"] = json!("cpu");
        a
    };
    let turn_cpu = cpu(&turn);
    let turn_fits = s.fits(Workload::Postflop.knob(), "postflop_solve", &turn_cpu)?;
    if turn_fits {
        s.measure(Workload::Postflop.knob(), &threads, w, &|_| postflop(turn_cpu.clone()))?;
    }
    if !quick && turn_fits {
        s.measure("postflop.split", &[json!(5), json!(4), json!(6)], w, &|_| postflop(turn_cpu.clone()))?;
    } else {
        s.skip("postflop.split", "not measured by the quick profile");
    }
    // Pio's algorithms and the multiway solver.
    if !quick {
        let mut pio = postflop_spot("Kh7d2c5s", scale(10, 20, 40), 2000);
        pio["algorithm"] = json!("pio_cfr");
        s.measure(Workload::Pio.knob(), &threads, "postflop_solve algorithm pio_cfr, turn_srp", &|_| exact("postflop_solve", pio.clone()))?;
        let mw = multiway_spot(scale(5, 10, 20));
        if s.fits(Workload::Multiway.knob(), "postflop_solve_multiway", &mw)? {
            s.measure(Workload::Multiway.knob(), &threads, "postflop_solve_multiway, 3 players, turn Kc Qd 7h 4s", &|_| exact("postflop_solve_multiway", mw.clone()))?;
        }
    } else {
        s.skip(Workload::Pio.knob(), "not measured by the quick profile");
        s.skip(Workload::Multiway.knob(), "not measured by the quick profile");
    }
    s.skip(
        Workload::Realize.knob(),
        "not measured: each realization round solves whole flops (minutes); its flops are independent, so every core (the default) is right",
    );

    // The postflop device per tree class.
    device_classes(&mut s)?;

    // One-thread speed against the M3 Pro the time estimates were fitted on (their thread
    // scaling stays theirs): Monte Carlo deals and the postflop kernel's turn iterations.
    s.check()?;
    let mut mc_runs = Vec::new();
    let mut pf_runs = Vec::new();
    // Three runs for the median; one when the profile's time is used up (a busy machine).
    for _ in 0..if s.over_budget() { 1 } else { 3 } {
        let mut mc = monte_carlo(200_000);
        mc["threads"] = json!(1);
        mc_runs.push(timed("nash", &mc)?.0);
        let mut pf = postflop_spot("Kh7d2c5s", 20, 2000);
        pf["threads"] = json!(1);
        pf["device"] = json!("cpu");
        let (_, out) = timed("postflop_solve", &pf)?;
        pf_runs.push(out["run"]["elapsed_ms"].as_f64().unwrap_or(f64::NAN) / 1000.0 / 20.0);
    }
    let (mc1, pf1) = (median(&mut mc_runs), median(&mut pf_runs));
    s.speeds.insert("mc_seconds_200k_deals_1_thread".into(), json!(mc1));
    s.speeds.insert("mc_estimate_scale".into(), json!(mc1 / REF_MC_200K_1T));
    s.speeds.insert("postflop_turn_seconds_per_iteration_1_thread".into(), json!(pf1));
    s.speeds.insert("postflop_estimate_scale".into(), json!(pf1 / REF_PF_TURN_1T));

    let mut fp = tuning::fingerprint_full();
    fp["gpu_path"] = json!(crate::postflop::gpu_ready());
    Ok(json!({
        "format": tuning::FORMAT,
        "fingerprint": fp,
        "tuned_at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        "profile": profile.name(),
        "seconds": (s.start.elapsed().as_secs_f64() * 10.0).round() / 10.0,
        "margin": MARGIN,
        "knobs": s.knobs,
        "speeds": s.speeds,
        "machine": {
            "cores": s.machine.cores,
            "load_1m": s.machine.load.map(|l| (l * 100.0).round() / 100.0),
            "load_1m_end": theta_runtime::sysinfo::load_average().map(|l| (l * 100.0).round() / 100.0),
            "busy": s.machine.busy,
            "available_memory_mb": s.machine.available.map(|b| b >> 20),
            "memory_limit_mb": s.machine.memory_limit.map(|b| b >> 20),
            "calibration_memory_mb": memory_room(&s.machine).map(|b| b >> 20),
            "time_limit_s": s.deadline.as_secs_f64(),
        },
        "excluded": tuning::EXCLUDED.iter().map(|(n, why)| json!({"setting": n, "why": why})).collect::<Vec<_>>(),
    }))
}

/// CPU vs GPU per tree class (street x size x feature): the CPU (threads as chosen) is the
/// default; the GPU must agree and be faster by [`MARGIN`].
fn device_classes(s: &mut Session) -> Result<(), String> {
    const KNOB: &str = "postflop.device";
    if !crate::postflop::gpu_ready() {
        s.knobs.insert(KNOB.into(), json!({"value": null, "measured": null,
            "note": "no GPU path in this build or machine (cargo build --release --features gpu, macOS): the CPU"}));
        return Ok(());
    }
    let profile = s.profile;
    let it = |q: u64, d: u64, t: u64| match profile {
        Profile::Quick => q,
        Profile::Default => d,
        Profile::Thorough => t,
    };
    let icm = |mut a: Value| {
        a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
        a["table"] = json!({"stacks": [2500, 2500], "other_stacks": [3000]});
        a
    };
    let with_exact = |mut a: Value| {
        a["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
        a
    };
    let river = "Kh7d2c5s9h";
    let turn = "Kh7d2c5s";
    let mut classes: Vec<(String, Value)> = vec![
        ("chipev".into(), postflop_spot(river, it(80, 80, 160), 2000)),
        ("payoffs".into(), icm(postflop_spot(river, it(80, 80, 160), 2000))),
        ("exact".into(), with_exact(postflop_spot(river, it(40, 80, 100), 2000))),
    ];
    if profile != Profile::Quick {
        classes.push(("chipev".into(), postflop_spot(turn, it(0, 60, 120), 2000)));
        classes.push(("payoffs".into(), icm(postflop_spot(turn, it(0, 60, 120), 2000))));
        classes.push(("exact".into(), with_exact(postflop_spot(turn, it(0, 10, 30), 2000))));
    }
    // The last-iterate modes (DCFR+, no sums; on the GPU since 2026-12-18, results/gpu_compact_2026-12-18).
    for (suffix, key, v) in [("lowmem", "low_memory", json!(true)), ("compact", "storage", json!("compact"))] {
        for (board, ic, ie) in [(river, it(80, 80, 160), it(80, 80, 100)), (turn, it(0, 60, 120), it(0, 10, 30))].into_iter().filter(|x| x.1 > 0) {
            let set = |mut a: Value| { a[key] = v.clone(); a };
            classes.push((format!("chipev-{suffix}"), set(postflop_spot(board, ic, 2000))));
            classes.push((format!("exact-{suffix}"), set(with_exact(postflop_spot(board, ie, 2000)))));
        }
    }
    if profile == Profile::Thorough {
        // flop_small: one 75 % bet per street, stack 3500 (about 0.7 GB on the CPU).
        let mut flop = postflop_spot("Kh7d2c", 10, 3500);
        flop["bets"] = json!({"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}});
        flop["cap"] = json!(1);
        flop["isomorphic"] = json!(false);
        classes.push(("chipev".into(), flop));
    }
    let mut table = Map::new();
    let mut detail = Map::new();
    for (feature, spot) in classes {
        s.check()?;
        if s.over_budget() {
            break;
        }
        // The class, from the tree's size (an estimate: nothing is built).
        let mut est_args = spot.clone();
        est_args["estimate_only"] = json!(true);
        let est = s.with_chosen(|| crate::call_uncached("postflop_solve", &est_args))?;
        let bytes = est.json["estimate"]["memory_bytes_full_tree"].as_u64().unwrap_or(0);
        let cards = spot["board"].as_str().unwrap_or("").len() / 2;
        let class = tuning::device_class(cards, bytes, &feature);
        let need = est.json["estimate"]["memory_bytes"].as_u64().unwrap_or(bytes);
        if memory_room(&s.machine).is_some_and(|room| 2 * need > room) {
            // The CPU and the GPU copy of the spot at once.
            detail.insert(class, json!({"measured": null, "note": format!("not measured: needs about {} MB twice, more than the calibration may use now", need >> 20)}));
            continue;
        }
        let cpu_args = {
            let mut a = spot.clone();
            a["device"] = json!("cpu");
            a
        };
        let gpu_args = {
            let mut a = spot.clone();
            a["device"] = json!("gpu");
            a
        };
        let reps = s.repeats();
        let mut times = [Vec::new(), Vec::new()];
        let mut answers = [Vec::new(), Vec::new()];
        let mut failed = None;
        // Warm-up of both (Metal pipelines, tables).
        for a in [&cpu_args, &gpu_args] {
            if let Err(e) = s.with_chosen(|| postflop(a.clone())) {
                failed = Some(e);
            }
        }
        if failed.is_none() {
            'reps: for r in 0..reps {
                for k in 0..2 {
                    let i = (k + r) % 2;
                    s.check()?;
                    match s.with_chosen(|| postflop(if i == 0 { cpu_args.clone() } else { gpu_args.clone() })) {
                        Ok(run) => {
                            times[i].push(run.seconds);
                            answers[i].push(run.answer);
                        }
                        Err(e) => {
                            failed = Some(e);
                            break 'reps;
                        }
                    }
                }
            }
        }
        if let Some(e) = failed {
            detail.insert(class.clone(), json!({"error": e}));
            continue;
        }
        let agree = answers[0].iter().zip(&answers[1]).try_for_each(|(a, b)| agrees(a, b, if feature.contains('-') { 0.5 } else { 0.0 }));
        let (c, g) = (median(&mut times[0].clone()), median(&mut times[1].clone()));
        let gpu = agree.is_ok() && g < c * (1.0 - MARGIN);
        table.insert(class.clone(), json!(if gpu { "gpu" } else { "cpu" }));
        detail.insert(
            class,
            json!({"cpu_ms": (c * 1e4).round() / 10.0, "gpu_ms": (g * 1e4).round() / 10.0, "gpu_speedup": (c / g * 1000.0).round() / 1000.0,
                   "iterations": spot["max_iterations"], "tree_bytes": bytes, "agrees": agree.is_ok(), "disagreement": agree.err(),
                   "cpu_runs_ms": times[0].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>(),
                   "gpu_runs_ms": times[1].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>()}),
        );
    }
    s.knobs.insert(
        KNOB.into(),
        json!({"value": if table.is_empty() { Value::Null } else { Value::Object(table.clone()) }, "default": "the GPU only with exact bunching",
               "workload": "postflop_solve on the CPU vs the GPU, theta-check's river_srp / turn_srp (and flop_small, thorough), chip EV, ICM 50/30/20, exact bunching (8-max, depth 20 bb); f32, low_memory and compact (chipev-lowmem, exact-compact, ...)",
               "classes": detail}),
    );
    if !table.is_empty() {
        s.chosen.push((KNOB.into(), Value::Object(table)));
    }
    Ok(())
}

// ------------------------------------------------------------------ text

fn table_text(doc: &Value) -> String {
    let mut out = format!(
        "theta tune ({} profile, {:.1} s) on {} ({} cores{}), {}\n",
        doc["profile"].as_str().unwrap_or("?"),
        doc["seconds"].as_f64().unwrap_or(0.0),
        doc["fingerprint"]["cpu"].as_str().unwrap_or("?"),
        doc["fingerprint"]["cores"],
        doc["fingerprint"]["performance_cores"].as_u64().map_or(String::new(), |p| format!(", {p} performance")),
        doc["fingerprint"]["gpu"].as_str().unwrap_or("no GPU path"),
    );
    for (name, k) in doc["knobs"].as_object().into_iter().flatten() {
        if let Some(classes) = k["classes"].as_object() {
            out.push_str(&format!("{name}:\n"));
            for (class, c) in classes {
                match c.get("error") {
                    Some(e) => out.push_str(&format!("  {class:<24} not measured: {e}\n")),
                    None => out.push_str(&format!(
                        "  {class:<24} {} (CPU {} ms, GPU {} ms, GPU {}x{})\n",
                        k["value"][class].as_str().unwrap_or("?"),
                        c["cpu_ms"],
                        c["gpu_ms"],
                        c["gpu_speedup"],
                        if c["agrees"] == true { "" } else { ", answers differ" }
                    )),
                }
            }
            if classes.is_empty() {
                out.push_str(&format!("  {}\n", k["note"].as_str().unwrap_or("not measured")));
            }
            continue;
        }
        if k["value"].is_null() || k["candidates"].is_null() {
            out.push_str(&format!("{name:<18} default ({})\n", k["note"].as_str().unwrap_or("not measured")));
            continue;
        }
        let cands: Vec<String> = k["candidates"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(c, r)| format!("{c}: {} ms{}", r["median_ms"], if r["agrees"] == true { "" } else { " (differs)" }))
            .collect();
        out.push_str(&format!("{name:<18} {:<6} x{:<6} [{}]\n", label(&k["value"]), k["speedup"], cands.join(", ")));
    }
    if let Some(sp) = doc["speeds"].as_object() {
        for (k, v) in sp {
            out.push_str(&format!("speed {k}: {:.3}\n", v.as_f64().unwrap_or(0.0)));
        }
    }
    out
}

fn show_text(shown: &Value) -> String {
    let mut out = format!("tuning file: {} ({})\n", shown["file"].as_str().unwrap_or("none"), shown["state"].as_str().unwrap_or("?"));
    if !shown["tuned_at"].is_null() {
        out.push_str(&format!("tuned at {} (Unix time), profile {}, {} s\n", shown["tuned_at"], shown["profile"], shown["seconds"]));
    }
    let fp = &shown["fingerprint"];
    out.push_str(&format!(
        "machine: {}, {} cores ({} performance), {} GB, {} {}, GPU {}; theta {}\n",
        fp["cpu"].as_str().unwrap_or("?"),
        fp["cores"],
        fp["performance_cores"],
        fp["memory_gb"],
        fp["os"].as_str().unwrap_or("?"),
        fp["arch"].as_str().unwrap_or("?"),
        fp["gpu"].as_str().unwrap_or("-"),
        fp["theta_version"].as_str().unwrap_or("?")
    ));
    for (name, k) in shown["knobs"].as_object().into_iter().flatten() {
        let v = match &k["value"] {
            Value::Object(m) => m.iter().map(|(c, d)| format!("{c}={}", d.as_str().unwrap_or("?"))).collect::<Vec<_>>().join(" "),
            other => label(other),
        };
        let speed = k["tuned"]["speedup"].as_f64().map_or(String::new(), |x| format!(", x{x} vs default"));
        out.push_str(&format!("{name:<18} {v} ({}{speed})\n", k["source"].as_str().unwrap_or("?")));
    }
    if let Some(sp) = shown["speeds"].as_object() {
        for (k, v) in sp {
            out.push_str(&format!("speed {k}: {:.3}\n", v.as_f64().unwrap_or(0.0)));
        }
    }
    let l = &shown["limits"];
    if l.is_object() {
        let mb = |v: &Value| v.as_u64().map_or("-".to_string(), |x| format!("{x} MB"));
        out.push_str(&format!(
            "limits now: {} threads, memory limit {}, available {}, load {} on {} cores{}; a calibration uses at most {} threads\n",
            l["threads"],
            mb(&l["memory_limit_mb"]),
            mb(&l["available_memory_mb"]),
            l["load_1m"].as_f64().map_or("-".to_string(), |x| format!("{x:.2}")),
            l["cores"],
            if l["busy"] == true { " (busy: a calibration repeats less and keeps to its time)" } else { "" },
            l["tune_threads"]
        ));
    }
    out.push_str("not tuned (they change answers): ");
    out.push_str(&tuning::EXCLUDED.iter().map(|(n, _)| *n).collect::<Vec<_>>().join("; "));
    out
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "profile": {"type": "string", "enum": ["quick", "default", "thorough"],
                        "description": "Required to measure (theta tune passes default). quick (~15 s: thread counts of the main parts, river GPU classes; what runs on first use), default (~60-90 s: every knob, river and turn GPU classes), thorough (several minutes: more candidates and repeats, larger workloads, a flop GPU class)."},
            "show": {"type": "boolean", "default": false, "description": "Print the tuning file and every knob's value now and where it comes from (argument, environment, tuning file, default); measures nothing."},
            "reset": {"type": "boolean", "default": false, "description": "Delete the tuning file (the next solve measures again unless THETA_TUNE=off)."},
            "save": {"type": "boolean", "default": true, "description": "Write the result to the tuning file (false: measure and report only)."},
        }
    })
}
