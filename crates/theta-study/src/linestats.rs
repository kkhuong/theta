//! Line stats (the `line_stats` operation, refactor phase 4: was theta-api's; theta-api opens the hand and
//! keeps the schemas): HRC's "Line EV Sampling" of a decision of a
//! solved Monte Carlo hand (the panel `C_V_`). Hands that reach the decision
//! are dealt and played out; the result is, per action of the decision, how
//! often it is taken and what every player ends with, and the statistics of
//! the lines played (`theta_preflop::mc::linestats`). `text` is the panel's text.

use crate::Output;
use theta_preflop::abstraction::AbstractionSet;
use theta_preflop::mc::McSolver;
use theta_runtime::registry::{Limits, Registry};
use theta_preflop::betting::{Action, ActionKind};
use theta_preflop::cards::Board;
use theta_preflop::mc::linestats::{Frequency, LineSampler, PlayerStats, Summary};
use theta_preflop::mc::Rng;
use theta_library::jfmt::fixed;
use theta_library::units::Unit;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {
    pub path: String,
    #[serde(default)]
    pub node: String,
    #[serde(default)]
    pub board: Option<String>,
    #[serde(default = "default_hands")]
    pub hands: u64,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default)]
    pub rng_state: Option<[u64; 4]>,
    #[serde(default)]
    pub player: Option<usize>,
    #[serde(default)]
    pub scope: Option<usize>,
    #[serde(default = "default_display")]
    pub display: String,
    #[serde(default = "default_threads")]
    pub threads: usize,
    #[serde(default)]
    pub session: Option<String>,
}

fn default_threads() -> usize {
    1
}

/// How many samples a thread takes in the next part of a sampling on several threads, after a
/// part of `per_thread` took `seconds`: the threads are started anew for every part, so a part
/// should last about a twentieth of a second, which is still soon enough for a stop or a pause.
/// On one thread the parts stay as they were. How a run is cut into parts changes nothing in
/// what it samples.
pub fn next_part(per_thread: u64, seconds: f64, least: u64, threads: usize) -> u64 {
    if threads == 1 {
        return least;
    }
    let wanted = per_thread as f64 * 0.05 / seconds.max(1e-6);
    (wanted as u64).clamp(least, per_thread.saturating_mul(4)).min(least.saturating_mul(1000))
}

/// The number of threads an argument `threads` stands for: 0 is theta's thread setting
/// ([`theta_preflop::resources::threads`]: THETA_THREADS, else every core).
pub fn thread_count(threads: usize) -> usize {
    theta_preflop::resources::resolve_threads(threads).min(256)
}

/// A sampling that can be paused: found under the name its caller gave it.
pub struct Session {
    paused: AtomicBool,
    stop: AtomicBool,
    /// When `line_stats_control` was last called for it.
    heard: Mutex<Instant>,
}

/// A sampling that is paused, or has no end, stops when its session has not been heard from for
/// this long: whoever started it is gone, and it would hold the hand or the processor for good.
const ABANDONED_AFTER: Duration = Duration::from_secs(300);

type Sessions = Registry<String, Arc<Session>>;

/// The running samplings by name (the resource manager's registry `study.line_stats`): an entry lives while
/// its sampling runs.
fn sessions() -> &'static Sessions {
    static SESSIONS: OnceLock<&'static Sessions> = OnceLock::new();
    SESSIONS.get_or_init(|| Registry::new("study.line_stats", Limits::default()).global())
}

/// Takes the session out of the list when the sampling is over, however it ends.
pub struct Registered(String);

impl Drop for Registered {
    fn drop(&mut self) {
        sessions().remove(self.0.as_str());
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlArgs {
    session: String,
    action: String,
}

pub fn control_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["session", "action"],
        "properties": {
            "session": {"type": "string", "description": "The name a running line_stats was started with (its argument session)."},
            "action": {"type": "string", "enum": ["pause", "resume", "stop", "ping"],
                       "description": "pause: stop dealing and keep everything sampled (HRC's \"Pause Sampling\"); resume: go on adding \
                                       hands (\"Resume Sampling\"); stop: end the sampling with the result so far; ping: nothing, \
                                       but like every call it says that somebody still wants the sampling: one that is paused, or \
                                       has no end (hands: 0), stops when its session is not heard from for five minutes."}
        }
    })
}

/// The `line_stats_control` operation: pauses, resumes or ends a running `line_stats`.
pub fn control(a: ControlArgs) -> Result<Output, String> {
    let session = sessions().get(a.session.as_str());
    let session = session.ok_or_else(|| format!("no line_stats with the session \"{}\" is running", a.session))?;
    *session.heard.lock().unwrap() = Instant::now();
    let state = match a.action.as_str() {
        "pause" => {
            session.paused.store(true, Ordering::Relaxed);
            "paused"
        }
        "resume" => {
            session.paused.store(false, Ordering::Relaxed);
            "running"
        }
        "stop" => {
            session.stop.store(true, Ordering::Relaxed);
            "stopping"
        }
        "ping" if session.paused.load(Ordering::Relaxed) => "paused",
        "ping" => "running",
        other => return Err(format!("action: \"{other}\" is not pause, resume, stop or ping")),
    };
    Ok(Output { json: json!({"session": a.session, "state": state}), text: format!("{}: {state}", a.session) })
}

fn default_hands() -> u64 {
    100_000
}
fn default_seed() -> u64 {
    1
}
fn default_display() -> String {
    "table_equity".into()
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["path"],
        "properties": {
            "path": {"type": "string", "description": "An .hrcz file: a hand solved with the Monte Carlo engine."},
            "node": {"type": "string", "default": "",
                     "description": "The decision: its path (\"R250, C\") or its position among the decisions (\"3\"); empty for the first."},
            "board": {"type": "string",
                      "description": "Board cards every hand gets (\"As9c7h\", or with turn, or with turn and river). Needed up to the \
                                      decision's street when it is after the flop; a postflop calculation has its own board."},
            "hands": {"type": "integer", "default": 100000, "minimum": 0,
                      "description": "Hands to deal and play. 0: until stopped, as HRC's panel samples; that needs a way to stop it, \
                                      so a session, or a job that can be cancelled."},
            "threads": {"type": "integer", "default": 1, "minimum": 0,
                        "description": "Threads that deal and play, each with its own random stream derived from the seed (hand i \
                                        belongs to stream i mod threads; the counters are summed). 0 uses every core; 1 is the run \
                                        that reproduces HRC's classes. The result depends on the seed and on this number only."},
            "session": {"type": "string",
                        "description": "A name of the caller's choice under which line_stats_control finds this sampling while it \
                                        runs, to pause it, resume it or stop it."},
            "seed": {"type": "integer", "default": 1},
            "rng_state": {"type": "array", "items": {"type": "integer"}, "minItems": 4, "maxItems": 4,
                          "description": "Exact xoshiro256** state, to reproduce a run of HRC's classes."},
            "player": {"type": "integer", "description": "Seat (0 = first to act) whose results and statistics the text shows; default: the player to act at the decision."},
            "scope": {"type": "integer", "description": "The text's statistics count only hands in which this action (index in the decision's list) was taken; default: all."},
            "display": {"type": "string", "enum": ["table_equity", "regular_prizes", "base"], "default": "table_equity",
                        "description": "Unit of the results: big blinds for chip EV; for tournaments percent of the table's equity before \
                                        the hand or of the regular prizes. base: chips or prize money as they are."}
        }
    })
}

/// `PlayerAction.m1799_a`: how the panel names an action.
fn action_label(action: &Action, big_blind: i64) -> String {
    match action.kind {
        ActionKind::Fold => "folds".into(),
        ActionKind::Check => "checks".into(),
        ActionKind::Call => "calls".into(),
        ActionKind::Raise => format!("raises {}bb", fixed(action.amount as f64 / big_blind as f64, 2, false)),
    }
}

/// `C_V_.m57_a`.
fn summary_line(s: &Summary, unit: &Unit) -> String {
    format!(
        "\tAvg: {}\t[Min: {}, Max: {}, SD: {}]",
        fixed(unit.factor * s.mean(), 3, false),
        fixed(unit.factor * s.min(), 3, false),
        fixed(unit.factor * s.max(), 3, false),
        fixed(unit.factor * s.standard_deviation(), 3, false)
    )
}

fn summary_json(s: &Summary, unit: &Unit) -> Value {
    let number = |x: f64| if x.is_finite() { json!(x * unit.factor) } else { Value::Null };
    json!({"n": s.n, "avg": number(s.mean()), "min": number(s.min()), "max": number(s.max()), "sd": number(s.standard_deviation())})
}

fn share(x: f64) -> Value {
    if x.is_finite() {
        json!(x)
    } else {
        Value::Null
    }
}

fn by_street(name: &str, counters: &[Frequency; 3]) -> (String, Value) {
    (name.to_string(), json!([share(Frequency::share_of(counters)), share(counters[0].share()), share(counters[1].share()), share(counters[2].share())]))
}

fn stats_json(s: &PlayerStats) -> Value {
    let streets = |f: &dyn Fn(Option<usize>) -> f64| json!([share(f(None)), share(f(Some(1))), share(f(Some(2))), share(f(Some(3)))]);
    let mut out = json!({
        "hands": s.hands, "pfr": share(s.pfr_share()), "vpip": share(s.vpip_share()), "wtsd": share(s.wtsd()),
        "af": streets(&|street| s.aggression_factor(street)),
        "afq": streets(&|street| s.aggression_frequency(street)),
    });
    for (name, value) in [
        by_street("cbet", &s.cbet),
        by_street("fold_to_cbet", &s.fold_to_cbet),
        by_street("check_raise", &s.check_raise),
        by_street("donk", &s.donk),
        by_street("probe", &s.probe),
    ] {
        out[name] = value;
    }
    out
}

/// The statistics block of the panel's text (`C_V_.m36_a`, second half).
fn stats_text(s: &PlayerStats) -> String {
    let pct = |x: f64, digits: usize| fixed(x * 100.0, digits, false);
    let mut text = format!("\nPFR: {}% | VPIP: {}%", pct(s.pfr_share(), 1), pct(s.vpip_share(), 1));
    // HRC multiplies this one from the left: 100.0 * x.
    text += &format!("\nWTSD: {}%", fixed(100.0 * s.wtsd(), 1, false));
    text += &format!(
        "\nAF: {}\n\tFLOP {} | TURN {} | RIVER {}",
        fixed(s.aggression_factor(None), 2, false),
        fixed(s.aggression_factor(Some(1)), 2, false),
        fixed(s.aggression_factor(Some(2)), 2, false),
        fixed(s.aggression_factor(Some(3)), 2, false)
    );
    text += &format!(
        "\nAFq: {}%\n\tFLOP {}% | TURN {}% | RIVER {}%",
        pct(s.aggression_frequency(None), 0),
        pct(s.aggression_frequency(Some(1)), 0),
        pct(s.aggression_frequency(Some(2)), 0),
        pct(s.aggression_frequency(Some(3)), 0)
    );
    for (name, counters) in [
        ("CBet", &s.cbet),
        ("Fold CBet", &s.fold_to_cbet),
        ("Check-Raise", &s.check_raise),
        ("Donk", &s.donk),
        ("Probe", &s.probe),
    ] {
        text += &format!(
            "\n{name}: {}%\n\tFLOP {}% | TURN {}% | RIVER {}%",
            pct(Frequency::share_of(counters), 0),
            pct(counters[0].share(), 0),
            pct(counters[1].share(), 0),
            pct(counters[2].share(), 0)
        );
    }
    text
}

/// What `line_stats` checks and holds before it opens the hand: the threads and the session (its name taken
/// until the sampling ends).
pub struct Started {
    threads: usize,
    session: Option<(Arc<Session>, Registered)>,
}

/// The checks of the arguments and the session's name, before the hand is opened (theta-api's `line_stats`
/// opens it: a saved hand or a live session's).
pub fn begin(a: &Args, has_control: bool) -> Result<Started, String> {
    if a.hands == 0 && a.session.is_none() && !has_control {
        return Err("hands: 0 samples until stopped, which needs a session (line_stats_control) or a job that can be cancelled".into());
    }
    let threads = thread_count(a.threads);
    if a.rng_state.is_some() && threads != 1 {
        return Err("rng_state needs threads = 1".into());
    }
    let session = match &a.session {
        Some(name) => {
            let session = Arc::new(Session { paused: AtomicBool::new(false), stop: AtomicBool::new(false), heard: Mutex::new(Instant::now()) });
            // Taken atomically: a second sampling under the same name finds the first one's.
            let held = sessions().get_or_insert_with(name.clone(), || (session.clone(), 0));
            if !Arc::ptr_eq(&held, &session) {
                return Err(format!("session: a line_stats named \"{name}\" is already running"));
            }
            Some((session, Registered(name.clone())))
        }
        None => None,
    };
    Ok(Started { threads, session })
}

/// How much of the range at a decision has no strategy (`theta_preflop::mc::Decision::shown`): such a hand has to do something when it is
/// played out, and takes every action equally often. After the flop every bucket counts the same.
fn unsolved_share(solver: &McSolver, node: usize) -> f64 {
    let d = solver.nodes[node].decision().expect("a decision");
    let missing: Vec<f64> = (0..d.buckets()).map(|b| f64::from(d.shown(b, solver.setup.compat)[0].is_nan())).collect();
    let reach = (d.street == 0).then(|| solver.reach_classes(node, d.actor));
    let weight = |b: usize| reach.as_ref().map_or(1.0, |r| r[b] * theta_preflop::hands::class_weight(b) as f64);
    theta_preflop::mc::or_nothing(theta_preflop::mc::mean_of_the_solved(&missing, weight))
}

/// The sampling of decision `node` of `solver` (HRC's "Line EV Sampling"): `bucket_source` gives the hand's
/// card abstraction when a street needs buckets, `unit_of` the display unit by name.
pub fn sample(
    a: Args,
    started: Started,
    solver: &McSolver,
    node: usize,
    bucket_source: &dyn Fn() -> Result<Option<AbstractionSet>, String>,
    unit_of: &dyn Fn(&str) -> Result<Unit, String>,
) -> Result<Output, String> {
    let control = theta_runtime::control::current();
    let threads = started.threads;
    let session = started.session.as_ref().map(|(s, _)| &**s);
    let n = solver.setup.players();
    let d = solver.nodes[node].decision().expect("a decision");
    let board = match &a.board {
        Some(text) => Some(Board::parse(text).filter(|b| b.streets.len() > 1).ok_or("board: three to five cards, like As9c7h")?.streets),
        None => None,
    };
    let given = board.clone().or_else(|| solver.subtree().map(|s| s.boards.clone())).unwrap_or_default();
    let mut source: Option<Option<AbstractionSet>> = None;
    let class = &theta_preflop::hands::combos().class;
    let mut buckets = |street: usize, player: usize| -> Result<Vec<i32>, String> {
        if source.is_none() {
            source = Some(bucket_source()?);
        }
        match source.as_ref().and_then(Option::as_ref) {
            None => Ok(class.iter().map(|&c| i32::from(c)).collect()),
            Some(set) => {
                let boards = given.get(..=street).ok_or_else(|| format!("the board has no cards for street {street}"))?;
                set.combo_buckets(street, boards, player)?.ok_or_else(|| format!("the abstraction has no buckets on street {street}"))
            }
        }
    };
    let rng = match a.rng_state {
        Some(state) => Rng::new(state),
        None => Rng::for_worker(a.seed, 0),
    };
    let actions = d.children.len();
    let player = a.player.unwrap_or(d.actor);
    if player >= n {
        return Err(format!("player: the hand has seats 0 to {}", n - 1));
    }
    if a.scope.is_some_and(|s| s >= actions) {
        return Err(format!("scope: the decision has actions 0 to {}", actions - 1));
    }
    let unit = unit_of(if a.display == "base" { "table_equity" } else { &a.display })?;
    let unit = if a.display == "base" { unit.base.as_deref().cloned().unwrap_or(unit) } else { unit };
    // HRC's own position names (`PositionNames`); the other operations name seats differently.
    let names: Vec<String> = theta_preflop::positions::hrc_names(n, solver.setup.skip_sb).unwrap_or_else(|| (0..n).map(|p| format!("P{p}")).collect());
    let big_blind = solver.setup.big_blind;
    let labels: Vec<String> = d.children.iter().map(|&c| action_label(&solver.nodes[c].edge[0], big_blind)).collect();

    let mut sampler = LineSampler::new(solver, rng, node, board.as_deref(), &mut buckets)?;
    if control.is_some() || started.session.is_some() {
        let (cancel, session) = (control.as_ref().map(|c| c.cancel.clone()), started.session.as_ref().map(|(s, _)| s.clone()));
        let set = |f: &AtomicBool| f.load(Ordering::Relaxed);
        sampler.stop_when(Arc::new(move || cancel.as_deref().is_some_and(set) || session.as_deref().is_some_and(|s| set(&s.stop))));
    }
    for t in 1..threads {
        sampler.add_stream(Rng::for_worker(a.seed, t as u64));
    }

  let unsolved = unsolved_share(solver, node);
  let render = |sampler: &LineSampler| -> (Value, String) {
    let all = sampler.result(None, player);
    let mut text = String::from("=========================\n");
    text += &format!("{} overall strategy (n={})\n", names[d.actor], all.n);
    text += &format!("{}\n", summary_line(all, &unit));
    text += "====== Breakdown by line ====\n";
    for (action, label) in labels.iter().enumerate() {
        let s = sampler.result(Some(action), player);
        text += &format!("{label} ({}%, n={})\n", fixed(100.0 * s.n as f64 / all.n as f64, 2, false), s.n);
        text += &format!("{}\n", summary_line(s, &unit));
    }
    text += &format!("=========================\nEVs are displayed in: {}", unit.label());
    text += &format!("\nEVs are displayed for player: {}", names[player]);
    if !sampler.boards().is_empty() {
        text += &format!("\nBoard run-outs are restricted to: {}", Board { streets: sampler.boards().to_vec() }.to_string_by_street());
    }
    if unsolved > 0.0 {
        text += &format!("\nNot solved: {:.1}% of {}'s range here. Those hands take every action equally often", 100.0 * unsolved, names[d.actor]);
    }
    let scoped = match a.scope {
        None => &sampler.overall,
        Some(action) => &sampler.by_action[action],
    };
    text += &format!("\n=========================\n\n{} Stats, Scope: ", names[player]);
    match a.scope {
        None => text += "All actions",
        Some(action) => text += &format!("When {} {}", names[d.actor], labels[action]),
    }
    text += " [EXPERIMENTAL]";
    text += &stats_text(&scoped.players[player]);
    let text = text.replace("NaN", "--");

    let lines: Vec<Value> = (0..actions)
        .map(|action| {
            let count = sampler.result(Some(action), 0).n;
            json!({
                "action": theta_preflop::betting::format_path(&solver.nodes[d.children[action]].edge).trim_start_matches('[').trim_end_matches(']'),
                "label": labels[action],
                "hands": count,
                "share": count as f64 / all.n as f64,
                "results": (0..n).map(|p| summary_json(sampler.result(Some(action), p), &unit)).collect::<Vec<_>>(),
                "stats": sampler.by_action[action].players.iter().map(stats_json).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut value = json!({
        "node": solver.nodes[node].path_string(),
        "player": d.actor,
        "seats": names,
        "hands": all.n,
        "threads": sampler.streams(),
        "unit": unit.label().trim(),
        "board": Board { streets: if sampler.boards().is_empty() { vec![0] } else { sampler.boards().to_vec() } }.to_string_by_street(),
        "results": (0..n).map(|p| summary_json(sampler.result(None, p), &unit)).collect::<Vec<_>>(),
        "stats": sampler.overall.players.iter().map(stats_json).collect::<Vec<_>>(),
        "actions": lines,
        "text": text,
    });
    if unsolved > 0.0 {
        value["unsolved"] = json!({"share": unsolved});
    }
    (value, text)
  };

    // In parts, so that a job can show what has been sampled so far and be stopped or paused
    // (HRC's panel refreshes while it samples and has "Pause Sampling"); the draws of every
    // stream are those of one loop.
    let total = a.hands;
    let flag = |f: Option<&AtomicBool>| f.is_some_and(|f| f.load(Ordering::Relaxed));
    let abandoned = || session.is_some_and(|s| s.heard.lock().unwrap().elapsed() > ABANDONED_AFTER);
    let stopping = || flag(control.as_ref().map(|c| &*c.cancel)) || flag(session.map(|s| &s.stop));
    let report = |sampler: &LineSampler, done: u64, sampling: std::time::Duration, paused: bool| {
        let Some(progress) = control.as_ref().and_then(|c| c.progress.as_ref()) else { return };
        let seconds = sampling.as_secs_f64();
        let status = match (total, paused) {
            (0, false) => format!("{done} hands"),
            (0, true) => format!("Paused at {done} hands"),
            (_, false) => format!("{done} / {total} hands"),
            (_, true) => format!("Paused at {done} / {total} hands"),
        };
        progress(&json!({
            "phase": "line_stats", "deals": done, "total": total, "fraction": if total == 0 { Value::Null } else { json!(done as f64 / total as f64) },
            "elapsed_ms": sampling.as_millis() as u64, "deals_per_second": if seconds > 0.0 { done as f64 / seconds } else { 0.0 },
            "status": status, "paused": paused, "threads": sampler.streams(), "partial": render(sampler).0,
        }));
    };
    let mut sampling = std::time::Duration::ZERO;
    // Hands of a part, per thread.
    let mut per_thread = 2000u64;
    let mut reported = std::time::Instant::now();
    let mut done = 0;
    let mut cancelled = false;
    while total == 0 || done < total {
        if flag(session.map(|s| &s.paused)) {
            // Paused: everything sampled stays in this call, and is shown.
            report(&sampler, done, sampling, true);
            while flag(session.map(|s| &s.paused)) && !stopping() && !abandoned() {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            reported = std::time::Instant::now();
            if flag(session.map(|s| &s.paused)) {
                // Left paused and alone.
                cancelled = true;
                break;
            }
            if !stopping() {
                report(&sampler, done, sampling, false);
            }
        }
        if stopping() || (total == 0 && abandoned()) {
            cancelled = true;
            break;
        }
        let part = if total == 0 { per_thread * threads as u64 } else { (total - done).min(per_thread * threads as u64) };
        let began = std::time::Instant::now();
        let dealt = sampler.sample(part)?;
        let took = began.elapsed();
        if part == per_thread * threads as u64 {
            per_thread = next_part(per_thread, took.as_secs_f64(), 2000, threads);
        }
        sampling += took;
        done += dealt;
        if (total == 0 || done < total) && reported.elapsed().as_millis() >= 400 {
            reported = std::time::Instant::now();
            report(&sampler, done, sampling, false);
        }
    }
    let (mut value, text) = render(&sampler);
    if cancelled {
        value["cancelled"] = json!(true);
    }
    Ok(Output { json: value, text })
}
