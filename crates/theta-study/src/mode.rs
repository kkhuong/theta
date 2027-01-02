//! Study mode: **Fast** or **Default** (the owner's spec, 2026-12-17; docs/ROADMAP.md "Study speed").
//!
//! - **Default** is today's exact solve: nothing changes, the same arguments give the same answer as a call without
//!   a mode (the solve cache answers both from one entry).
//! - **Fast** is for a tournament break (a few minutes at most): the solve stops at a looser accuracy, within a
//!   time budget, on a simpler tree where the full one would not finish in time, and always says the accuracy it
//!   reached ("accurate to 1.4% of the pot"). A Fast question that was solved before in Default mode (a fast pack,
//!   [`crate::packs`]) is answered by that Default answer from the solve cache, at once.
//!
//! The defaults below are the owner's call where their spec left a number open; each is listed in
//! `results/break_mode_2026-12-17/README.md` with the measurement behind it. An explicit argument (`accuracy`,
//! `time_limit`, `iterations`) always wins over the mode's default.
//!
//! What a mode changes, per operation:
//!
//! - `postflop_solve` (theta-study's [`crate::spots`]): Fast sets `accuracy` to [`FAST_ACCURACY_PCT`] and
//!   `time_limit` to [`FAST_TIME_LIMIT_S`] where the call gives none, and simplifies the bet sizes
//!   ([`simplify_bets`]) when theta's own estimate says the tree would not reach the target within half the time
//!   budget. "Exact" is the same call in Default mode on the same handle: when Fast kept the tree, the Fast solve
//!   is continued (the same iterations a Default solve does from scratch, so the same answer, sooner).
//! - `nash`: Fast sets `iterations` where the call gives none: [`FAST_ENUMERATED_ITERATIONS`] for the
//!   enumerated engine, [`FAST_MC_DEALS`] for Monte Carlo. The equity model (ICM, FGS depth, MTT) is not
//!   changed: the mode changes how far the solver runs, never the question.
//!
//! [`describe`] adds what every mode call returns: `mode` and `accuracy` (the exploitability reached, as a share
//! of the pot, and a sentence for people).

use theta_runtime::error::Error;
use theta_runtime::err;
use theta_runtime::gains::Rule;
use theta_runtime::choice::{self, Choice};
use crate::spots::{Run, Simplified, StoppedBy};
use crate::worst_gain::{Sides, Weaker, Worst};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Fast: stop when exploitability is at most this % of the pot (the owner: "about 1-2 %").
pub const FAST_ACCURACY_PCT: f64 = 1.5;
/// Default: postflop_solve's default accuracy (% of the pot) on a turn or a river.
pub const HOME_ACCURACY_PCT: f64 = 0.5;
/// Default: postflop_solve's default accuracy (% of the pot) on a flop (the owner 2026-12-20, "lets go for more accuracy
/// then, like 0.22% target"; then "for flops i think we do 0.05%", the same day: the 40bb SRP K72r BB root needs
/// about 0.05 % to settle, about 1,300 iterations, roughly 9x the 0.5 % time): at 0.5 % a flop's first decisions are still far from the converged answer (the 40bb SRP
/// K72r root checks 44 % at 0.5 %, 94 % at 0.03 %: results/sims_settled_2026-12-20); measured in
/// results/flop_target_2026-12-20. Turns and rivers keep [`HOME_ACCURACY_PCT`].
pub const FLOP_ACCURACY_PCT: f64 = 0.05;

/// Default mode's accuracy target (% of the pot) for a board of `cards` cards: [`FLOP_ACCURACY_PCT`] on a flop,
/// [`HOME_ACCURACY_PCT`] on a turn or a river.
pub fn default_accuracy_pct(cards: usize) -> f64 {
    if cards <= 3 {
        FLOP_ACCURACY_PCT
    } else {
        HOME_ACCURACY_PCT
    }
}

/// Default mode's iteration cap on a flop (the owner 2026-12-20: "2000 iteration cap for flop, turns and rivers at
/// 1200"; it was 1000 on every street): the 40bb SRP K72r flop needs about 1,300 iterations to reach
/// [`FLOP_ACCURACY_PCT`] (results/flop_target_2026-12-20).
pub const FLOP_MAX_ITERATIONS: u64 = 2000;
/// The iteration cap on a turn or a river (the owner 2026-12-20).
pub const HOME_MAX_ITERATIONS: u64 = 1200;

/// postflop_solve's `max_iterations` when the call gives none, for a board of `cards` cards:
/// [`FLOP_MAX_ITERATIONS`] on a flop, [`HOME_MAX_ITERATIONS`] on a turn or a river.
pub fn default_max_iterations(cards: usize) -> u64 {
    if cards <= 3 {
        FLOP_MAX_ITERATIONS
    } else {
        HOME_MAX_ITERATIONS
    }
}

/// The number of cards of a board as a call writes it. (0: it is no board, which whoever reads its cards says.)
pub fn board_cards(board: &str) -> usize {
    theta_postflop::cards::parse_board(board).map_or(0, |cards| cards.len())
}
/// Fast: a postflop solve stops after this many seconds even when the target is not reached yet, and says
/// the accuracy it reached.
pub const FAST_TIME_LIMIT_S: f64 = 60.0;
/// Default: iterations of the enumerated preflop engine.
pub const ENUMERATED_ITERATIONS: u32 = 300;
/// Default: dealt hands of the Monte Carlo engine where it does not go on until the hand has settled (theta-preflop's `mc::settled`): a calculation that
/// begins after the flop, a call with a target of its own, and each round that finds the ranges for the values of the flops.
pub const MC_DEALS: u64 = 1_000_000;
/// Fast: iterations of the enumerated preflop engine. Fictitious play is not
/// monotone; measured: 8-max MTT ICM 1.6 % of the pot at 150 (0.33 % at 300), 6-max 25bb chip EV 0.45 %
/// (results/break_mode_2026-12-17).
pub const FAST_ENUMERATED_ITERATIONS: u64 = 150;
/// Fast: dealt hands of the Monte Carlo preflop engine.
pub const FAST_MC_DEALS: u64 = 250_000;

/// The operations that take a mode.
pub const OPERATIONS: [&str; 2] = ["postflop_solve", "nash"];

/// Fast or Default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Default,
    Fast,
}

impl Choice for Mode {
    const ALL: &'static [Mode] = &[Mode::Default, Mode::Fast];
    const ALSO: &'static [(&'static str, Mode)] = &[("exact", Mode::Default)];

    fn name(self) -> &'static str {
        Mode::name(self)
    }

    fn unknown(word: &str) -> Error {
        err!("mode \"{}\": fast or default", Self::tidy(word))
    }

    fn tidy(word: &str) -> std::borrow::Cow<'_, str> {
        word.trim().to_ascii_lowercase().into()
    }
}

impl serde::Serialize for Mode {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        choice::write(self, s)
    }
}

impl<'de> serde::Deserialize<'de> for Mode {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Mode, D::Error> {
        choice::take(d)
    }
}

/// What of any call says how long it runs. (The operation's own reader has the other names.)
#[derive(Deserialize)]
struct Named {
    mode: Option<Value>,
    iterations: Option<Value>,
    engine: Option<Value>,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Default => "default",
            Mode::Fast => "fast",
        }
    }

    pub fn parse(text: &str) -> Result<Mode, String> {
        Choice::read(text).map_err(String::from)
    }

    /// The mode a call names (`"mode"`), if the operation takes one and the call names it.
    pub fn of_call(operation: &str, args: &Value) -> Result<Option<Mode>, String> {
        if !OPERATIONS.contains(&operation) {
            return Ok(None);
        }
        match Named::deserialize(args).ok().and_then(|n| n.mode) {
            None => Ok(None),
            Some(Value::String(s)) => Mode::parse(&s).map(Some),
            Some(other) => Err(format!("mode must be \"fast\" or \"default\", not {other}")),
        }
    }
}

/// The `mode` argument's schema.
pub fn schema() -> Value {
    json!({"type": "string", "enum": ["default", "fast"], "default": "default",
           "description": "Study mode (docs/USAGE.md, \"Fast mode and Default mode\"). default: the exact solve, as without a mode. \
                           fast: a fast answer for a tournament break: postflop stops at 1.5 % of the pot or after 60 s \
                           (a simpler tree when the full one would not make it), preflop runs 150 iterations (Monte Carlo: \
                           250000 deals); the result \
                           says the accuracy reached (accuracy). A fast question solved before in default mode (a fast pack) \
                           is answered by that exact answer from the solve cache. Explicit accuracy / time_limit / iterations win.",
           // Fast's numbers for front ends (the app's progress and sample counts), from this one place.
           "x-fast": {"accuracy_pct": FAST_ACCURACY_PCT, "time_limit_s": FAST_TIME_LIMIT_S,
                       "enumerated_iterations": FAST_ENUMERATED_ITERATIONS, "mc_deals": FAST_MC_DEALS}})
}

/// The `time_limit` argument's schema (postflop_solve).
pub fn time_limit_schema() -> Value {
    json!({"type": "number", "minimum": 0,
           "description": "Stop after this many seconds even if accuracy is not reached (checked between chunks of iterations; \
                           0 or absent: no limit; fast mode: 60). A solve stopped by the clock depends on the machine's speed: \
                           run.stopped_by says why it stopped."})
}

/// The arguments of the same question in Default mode: the call without `mode` (Default changes nothing, so this is
/// also the solve cache's key of the Default answer).
pub fn default_args(args: &Value) -> Value {
    let mut a = args.clone();
    if let Some(m) = a.as_object_mut() {
        m.remove("mode");
    }
    a
}

/// The arguments a Fast call runs with. `nash`: the mode becomes its iterations (and is removed, so a Fast
/// preflop answer is the same question as "that many iterations"). `postflop_solve` keeps `mode: "fast"`:
/// [`crate::spots`] applies it, since the tree's simplification needs the tree's estimate.
pub fn fast_args(operation: &str, args: &Value) -> Result<Value, String> {
    const NO_OBJECT: &str = "arguments must be an object";
    let asked = Named::deserialize(args).map_err(|_| NO_OBJECT)?;
    let mut a = args.clone();
    let m = a.as_object_mut().ok_or(NO_OBJECT)?;
    match operation {
        "nash" => {
            m.remove("mode");
            if asked.iterations.is_none() {
                let mc = asked.engine.is_some_and(|e| e == "monte_carlo");
                m.insert("iterations".into(), json!(if mc { FAST_MC_DEALS } else { FAST_ENUMERATED_ITERATIONS }));
            }
        }
        _ => {
            m.insert("mode".into(), json!("fast"));
        }
    }
    Ok(a)
}

/// Where a mode call's answer came from, for [`describe`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Solved (or answered from the cache) in the mode asked.
    Asked,
    /// A Fast question answered by the Default answer of the same question from the solve cache.
    DefaultFromCache,
}

/// "accurate to 1.4% of the pot" (two significant figures below 1 %).
pub fn accuracy_text(pct: f64) -> String {
    if !pct.is_finite() {
        return "accuracy unknown".into();
    }
    format!("accurate to {} of the pot", theta_runtime::quality::pct(pct))
}

/// "off by 75% of the pot on average", as the same number reads where it is large.
pub fn off_text(pct: f64) -> String {
    format!("off by {} of the pot on average", theta_runtime::quality::pct(pct))
}

/// Three digits that count, and no more: 0.0005, 0.025, 4.11.
pub fn three_digits(pct: f64) -> f64 {
    if pct == 0.0 || !pct.is_finite() {
        return pct;
    }
    let places = (2 - pct.abs().log10().floor() as i32).clamp(0, 12);
    format!("{pct:.*}", places as usize).parse().unwrap_or(pct)
}

/// Where Default stops a call: whether it would solve an answer of Fast any further is known from it ([`DefaultStops::goes_past`]), and from nothing else.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct DefaultStops {
    board: Option<String>,
    accuracy: Option<f64>,
    time_limit: Option<f64>,
    iterations: Option<u64>,
    target_ci: Option<f64>,
}

impl DefaultStops {
    /// Of the call's arguments, in either mode.
    pub fn of(args: &Value) -> Result<DefaultStops, Error> {
        DefaultStops::deserialize(args).map_err(|error| err!("how far Default solves: {error}"))
    }

    /// Whether Default would solve on from where a postflop solve stopped. It has the call's limit of iterations as Fast has, and Fast's time limit only
    /// where the call gives one.
    fn goes_past_postflop(&self, run: Option<&Run>, stopped_by: StoppedBy, held: f64) -> bool {
        let Some(run) = run else { return false }; // (An estimate: nothing was solved.)
        if run.simplified.is_some() {
            return true;
        }
        let target = self.accuracy.unwrap_or_else(|| default_accuracy_pct(board_cards(self.board.as_deref().unwrap_or_default())));
        let arrived = held <= target;
        let at_its_own_limit = match stopped_by {
            StoppedBy::Iterations | StoppedBy::Settled | StoppedBy::Recovered => true,
            StoppedBy::Time => self.time_limit.is_some_and(|seconds| seconds > 0.0),
            StoppedBy::Target | StoppedBy::Cancelled => false,
        };
        !arrived && !at_its_own_limit
    }

    /// Whether Default would solve on from where a hand before the flop stopped.
    fn goes_past_nash(&self, answer: &Preflop) -> bool {
        let limit = self.iterations.unwrap_or(if answer.engine.as_deref() == Some("monte_carlo") { MC_DEALS } else { ENUMERATED_ITERATIONS.into() });
        let settled = self.target_ci.zip(answer.ci).is_some_and(|(target, ci)| ci <= target);
        !settled && answer.iterations.as_u64().is_some_and(|done| done < limit)
    }
}

/// Adds `mode` and `accuracy` to the result of a mode call (`json`, `text` as the operation returned them).
///
/// `accuracy` = `{exploitability_pct (the average), worst_gain, target_pct, accuracy_of (what the target is held against), reached, stopped_by, text, exact_available, default_from_cache}`
/// (and `unstable: true` when the spike guard flagged the solve, crate::spike_guard):
/// postflop from the solve's exploitability (a share of the pot; under a tournament model of what the pot is
/// worth); `nash` from its `quality` (docs/reference/quality.md), with the largest exploitability of a player in the result's unit where the engine counts it.
pub fn describe(operation: &str, mode: Mode, source: Source, default_stops: &DefaultStops, json: &mut Value, text: &mut String) -> Result<(), String> {
    if !json.is_object() {
        return Ok(());
    }
    let unread = |e: serde_json::Error| format!("the answer of {operation}: {e}");
    let shown_mode = if source == Source::DefaultFromCache { Mode::Default } else { mode };
    let of = |what: AccuracyOf, goes_past: bool| Accuracy {
        of: what, default_from_cache: source == Source::DefaultFromCache, exact_available: shown_mode == Mode::Fast && goes_past,
    };
    let acc = match operation {
        "postflop_solve" => {
            let (accuracy, goes_past) = postflop_accuracy(Postflop::deserialize(&*json).map_err(unread)?, default_stops);
            of(AccuracyOf::Postflop(accuracy), goes_past)
        }
        "nash" => {
            let out = Preflop::deserialize(&*json).map_err(unread)?;
            let goes_past = default_stops.goes_past_nash(&out);
            of(AccuracyOf::Preflop(nash_accuracy(out)?), goes_past)
        }
        _ => return Ok(()),
    };
    json["mode"] = json!(shown_mode.name());
    json["accuracy"] = json!(acc);
    let sentence = match acc.of {
        AccuracyOf::Postflop(a) => a.text,
        AccuracyOf::Preflop(a) => a.text,
    };
    let head = match (mode, source) {
        (Mode::Fast, Source::DefaultFromCache) => format!("Fast mode: answered by the exact (default) solve from the cache, {sentence}"),
        (Mode::Fast, _) => format!("Fast mode: {sentence}"),
        (Mode::Default, _) => format!("Default mode: {sentence}"),
    };
    *text = format!("{head}\n{text}");
    Ok(())
}

/// `accuracy` of an answer, for [`describe`].
#[derive(Serialize)]
struct Accuracy {
    #[serde(flatten)]
    of: AccuracyOf,
    default_from_cache: bool,
    /// This is a Fast answer that Default would solve further ([`DefaultStops`]).
    exact_available: bool,
}

#[derive(Serialize)]
#[serde(untagged)]
enum AccuracyOf {
    Postflop(PostflopAccuracy),
    Preflop(PreflopAccuracy),
}

#[derive(Serialize)]
struct PostflopAccuracy {
    exploitability_pct: Option<f64>,
    worst_gain: Option<Worst>,
    weaker_side: Option<Weaker>,
    target_pct: Option<f64>,
    /// What the target is held against.
    accuracy_of: Rule,
    reached: bool,
    stopped_by: StoppedBy,
    simplified: Option<Simplified>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unstable: bool,
    text: String,
}

/// What is read of a postflop solve's answer.
#[derive(Deserialize)]
struct Postflop {
    exploitability_pct: Option<f64>,
    worst_gain: Option<Worst>,
    weaker_side: Option<Weaker>,
    /// (An estimate has none.)
    run: Option<Run>,
}

/// With whether Default would solve on.
fn postflop_accuracy(Postflop { exploitability_pct, worst_gain, weaker_side, run: solved }: Postflop, default_stops: &DefaultStops) -> (PostflopAccuracy, bool) {
    let target = solved.as_ref().map(|run| run.target_exploitability_pct);
    let run = solved.clone().unwrap_or_else(|| Run { accuracy_of: Rule::BEFORE, ..Run::default() });
    let pct = exploitability_pct.unwrap_or(f64::NAN);
    let stopped_by = run.stopped_by.unwrap_or(match run {
        Run { cancelled: true, .. } => StoppedBy::Cancelled,
        Run { converged: true, .. } => StoppedBy::Target,
        _ => StoppedBy::Iterations,
    });
    let mut text = accuracy_text(pct);
    // (As many digits as the average before it.)
    let decimals = theta_runtime::quality::places(pct.max(0.001)).clamp(1, 3);
    let sides = Sides { worst_gain, weaker_side };
    if pct.is_finite() {
        text.push_str(" on average");
        text.push_str(&sides.beside(pct, decimals));
    }
    if let Some(s) = &run.simplified {
        text.push_str(&format!(" (simpler tree: {})", s.text));
    }
    // A limit, a cancel or the early stop (crate::settle "early": the first decisions settled under the floor) came first.
    if let Some(why) = crate::accuracy::not_reached(&run) {
        text.push_str(&format!(" ({why})"));
    }
    // By the number the solve stops by.
    let held = match run.accuracy_of {
        Rule::Worst => sides.worst_gain.as_ref().map_or(f64::NAN, |g| g.gain_pct),
        Rule::Average => pct,
    };
    let goes_past = default_stops.goes_past_postflop(solved.as_ref(), stopped_by, held);
    let accuracy = PostflopAccuracy {
        exploitability_pct, worst_gain: sides.worst_gain, weaker_side: sides.weaker_side, target_pct: target, accuracy_of: run.accuracy_of, reached: target.is_some_and(|t| held <= t), stopped_by,
        // (The spike guard's flag, crate::spike_guard; the text answer has its own line.)
        simplified: run.simplified, unstable: run.accuracy_warning.is_some(), text,
    };
    (accuracy, goes_past)
}

/// What is read of a preflop solve's answer. (JSON writes a NaN as null.)
#[derive(Deserialize)]
struct Preflop {
    #[serde(default)]
    iterations: Value,
    engine: Option<String>,
    ci: Option<f64>,
    exploitability: Option<Vec<Option<f64>>>,
    quality: theta_runtime::quality::Quality,
}

#[derive(Serialize)]
struct PreflopAccuracy {
    iterations: Value,
    max_exploitability: Option<f64>,
    exploitability_pct: Option<f64>,
    text: String,
    /// (It runs its iterations, to no target.)
    target_pct: Option<f64>,
    reached: Option<bool>,
    stopped_by: StoppedBy,
}

fn nash_accuracy(out: Preflop) -> Result<PreflopAccuracy, String> {
    let iterations = out.iterations;
    // (A NaN is an error here, not a player left out.)
    let gains = out.exploitability.map(|v| v.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect::<Vec<f64>>());
    let worst = gains.map(|v| theta_runtime::gains::worst_gain(&v)).transpose()?;
    let text = out.quality.text.strip_prefix("quality: ").unwrap_or(&out.quality.text).to_string();
    let exploitability_pct = out.quality.gain.map(|gain| gain.pct);
    Ok(PreflopAccuracy { iterations, max_exploitability: worst, exploitability_pct, text, target_pct: None, reached: None, stopped_by: StoppedBy::Iterations })
}

/// One level of Fast's tree simplification: at most `bets[street]` bet (and donk) sizes on the flop, turn and
/// river and `raises` raise sizes per street and player (all-in kept where it was offered), and at most `cap`
/// bets and raises per street.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Simplify {
    pub bets: [usize; 3],
    pub raises: usize,
    pub cap: u32,
}

/// The levels Fast tries in order, until theta's estimate fits a third of the time budget (the last one is
/// used if none does: the time limit then stops it). The flop's sizes go last: they are what a fast question is
/// usually about.
pub const SIMPLIFY_LEVELS: [Simplify; 3] = [
    Simplify { bets: [2, 2, 2], raises: 1, cap: 3 },
    Simplify { bets: [2, 1, 1], raises: 1, cap: 2 },
    Simplify { bets: [1, 1, 1], raises: 1, cap: 2 },
];

/// Keeps `keep` of the numeric sizes in a size list ("33,50,75,a" or a JSON array): one = the middle one,
/// two = the smallest and the largest, more = all; an all-in ("a") is kept. Returns the new list as text.
pub fn keep_sizes(list: &Value, keep: usize) -> Value {
    // Raises by level ("33,55 | a", [[33, 55], ["a"]]): each level kept on its own.
    if let Some(levels) = crate::spots::bets::raise_levels(list) {
        let kept: Vec<String> = levels.iter().map(|l| keep_sizes(l, keep).as_str().unwrap_or("").to_string()).collect();
        return json!(kept.join(" | "));
    }
    let tokens: Vec<String> = match list {
        Value::String(s) => s.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
        Value::Array(v) => v.iter().map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string())).collect(),
        _ => return list.clone(),
    };
    let num = |t: &str| t.trim_end_matches('%').parse::<f64>().ok();
    let mut nums: Vec<(f64, String)> = tokens.iter().filter_map(|t| num(t).map(|x| (x, t.clone()))).collect();
    let others: Vec<String> = tokens.iter().filter(|t| num(t).is_none()).cloned().collect();
    nums.sort_by(|a, b| a.0.total_cmp(&b.0));
    nums.dedup_by(|a, b| a.0 == b.0);
    let kept: Vec<String> = if nums.len() <= keep {
        nums.into_iter().map(|x| x.1).collect()
    } else if keep == 1 {
        vec![nums[(nums.len() - 1) / 2].1.clone()]
    } else {
        let mut v = vec![nums[0].1.clone(), nums[nums.len() - 1].1.clone()];
        // keep >= 3: fill from the middle.
        let mut i = 1;
        while v.len() < keep && i < nums.len() - 1 {
            v.insert(v.len() - 1, nums[i].1.clone());
            i += 1;
        }
        v
    };
    json!(kept.into_iter().chain(others).collect::<Vec<_>>().join(","))
}

/// The bets of a solve simplified to `level` (`bets` as postflop_solve takes it, its two `players` under their names). The defaults
/// apply where the call gives no sizes for a street (so they are written out and simplified as well).
pub fn simplify_bets(bets: &Option<Value>, level: Simplify, streets: &[&str], players: &[String; 2]) -> Value {
    let mut out = bets.clone().unwrap_or_else(|| json!({}));
    if !out.is_object() {
        return out;
    }
    crate::spots::bets::by_street(&mut out, players, streets);
    let defaults = crate::defaults::now();
    let index = |street: &str| ["flop", "turn", "river"].iter().position(|s| *s == street).unwrap_or(2);
    let simplify_street = |street: &str, st: &mut Value| {
        if let Some(m) = st.as_object_mut() {
            for (key, v) in m.iter_mut() {
                let keep = if key == "raise" { level.raises } else { level.bets[index(street)] };
                *v = keep_sizes(v, keep);
            }
        }
    };
    for street in streets {
        let entry = out.as_object_mut().unwrap().entry(street.to_string()).or_insert(Value::Null);
        // A street given as sizes alone is its bets; what a street leaves out is the default.
        if !entry.is_object() {
            *entry = if entry.is_null() { json!({}) } else { json!({"bet": entry.clone()}) };
        }
        if let Some(m) = entry.as_object_mut() {
            m.entry("bet").or_insert_with(|| json!(defaults.bet));
            m.entry("raise").or_insert_with(|| json!(defaults.raise));
        }
        simplify_street(street, entry);
    }
    for player in players {
        if let Some(p) = out.get_mut(player).and_then(Value::as_object_mut) {
            for (street, st) in p.iter_mut() {
                simplify_street(street, st);
            }
        }
    }
    out
}

/// A short description of what a simplification changed, for the accuracy sentence ("flop bets 33,75 of
/// 25,33,50,75,a; cap 3 of 4").
pub fn simplification_text(before: &Value, after: &Value, players: &[String; 2], cap_before: Option<u32>, cap_after: u32) -> String {
    use crate::spots::bets::{by_street, of_kind, KINDS, STREETS};
    let mut parts = Vec::new();
    // (Sizes for every street count on each.)
    let [before, after] = [before, after].map(|bets| {
        let mut bets = bets.clone();
        by_street(&mut bets, players, &STREETS);
        bets
    });
    let places = |street: &str| std::iter::once((vec![street.to_string()], String::new())).chain(players.iter().map(|p| (vec![p.clone(), street.to_string()], format!("{p} ")))).collect::<Vec<_>>();
    for street in STREETS {
        for (path, whose) in places(street) {
            for kind in KINDS {
                let sizes = |bets: &Value| path.iter().try_fold(bets, |at, name| at.get(name)).and_then(|place| of_kind(place, kind)).map(|v| keep_sizes(v, usize::MAX));
                let (was, is) = (sizes(&before), sizes(&after));
                if let Some(is) = is.filter(|is| was.as_ref() != Some(is)) {
                    let text = |v: &Value| v.as_str().map(String::from);
                    parts.push(format!("{whose}{street} {kind} {} (was {})", text(&is).unwrap_or_default(), was.as_ref().and_then(text).unwrap_or_else(|| "default".into())));
                }
            }
        }
    }
    match cap_before {
        Some(c) if c != cap_after => parts.push(format!("cap {cap_after} (was {c})")),
        None => parts.push(format!("cap {cap_after}")),
        _ => {}
    }
    if parts.is_empty() {
        "the same sizes".into()
    } else {
        parts.join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_sizes() {
        assert_eq!(keep_sizes(&json!("25,33,50,75,a"), 2), json!("25,75,a"));
        assert_eq!(keep_sizes(&json!("25,33,50,75,a"), 1), json!("33,a"));
        assert_eq!(keep_sizes(&json!("33,75"), 2), json!("33,75"));
        assert_eq!(keep_sizes(&json!(["33", "75", "150"]), 1), json!("75"));
        assert_eq!(keep_sizes(&json!("a"), 1), json!("a"));
        assert_eq!(keep_sizes(&json!(""), 1), json!(""));
    }

    #[test]
    fn modes() {
        assert_eq!(Mode::of_call("nash", &json!({"mode": "fast"})).unwrap(), Some(Mode::Fast));
        assert_eq!(Mode::of_call("nash", &json!({})).unwrap(), None);
        assert_eq!(Mode::of_call("range", &json!({"mode": "fast"})).unwrap(), None);
        assert!(Mode::of_call("postflop_solve", &json!({"mode": "slow"})).is_err());
        let a = fast_args("nash", &json!({"mode": "fast", "stacks": [1]})).unwrap();
        assert_eq!(a, json!({"stacks": [1], "iterations": FAST_ENUMERATED_ITERATIONS}));
        let a = fast_args("nash", &json!({"mode": "fast", "engine": "monte_carlo", "iterations": 5})).unwrap();
        assert_eq!(a["iterations"], json!(5));
        assert_eq!(default_args(&json!({"mode": "default", "x": 1})), json!({"x": 1}));
    }

    /// An answer is read by the names it is written by: one misspelled or missing is refused, not taken for a solve that reached nothing.
    #[test]
    fn an_answer_with_a_wrong_name_is_refused() {
        let run = json!(Run { iterations: 40, converged: true, target_exploitability_pct: 0.5, accuracy_of: Rule::Average, ..Run::default() });
        let tell = |run: Value| {
            let (mut answer, mut text) = (json!({"exploitability_pct": 0.4, "run": run}), String::new());
            describe("postflop_solve", Mode::Default, Source::Asked, &DefaultStops::default(), &mut answer, &mut text).map(|()| answer)
        };
        let good = tell(run.clone()).unwrap();
        assert_eq!((&good["accuracy"]["reached"], &good["accuracy"]["stopped_by"]), (&json!(true), &json!("target")));
        for name in ["iterations", "converged", "cancelled", "target_exploitability_pct", "accuracy_of"] {
            let mut wrong = run.clone();
            wrong[format!("{name}x")] = wrong.as_object_mut().unwrap().remove(name).unwrap();
            assert!(tell(wrong).unwrap_err().contains(&format!("missing field `{name}`")));
        }
        assert!(tell(json!({"iterations": "many"})).is_err());
    }

    #[test]
    fn simplifies_bets() {
        let players = crate::spots::bets::two_players(None, None);
        let b = simplify_bets(&Some(json!({"flop": {"bet": "25,33,50,75,a", "raise": "60,a"}})), SIMPLIFY_LEVELS[0], &["flop", "turn", "river"], &players);
        assert_eq!(b["flop"], json!({"bet": "25,75,a", "raise": "60,a"}));
        assert_eq!(b["turn"], json!({"bet": "33,75", "raise": "60"}));
        let b = simplify_bets(&None, SIMPLIFY_LEVELS[2], &["river"], &players);
        assert_eq!(b, json!({"river": {"bet": "33", "raise": "60"}}));
        // Sizes for every street, or a street's alone, are what they were; what is as small already is no change.
        let text = |bets: Value, level: usize| {
            let after = simplify_bets(&Some(bets.clone()), SIMPLIFY_LEVELS[level], &["flop", "turn", "river"], &players);
            simplification_text(&bets, &after, &players, Some(2), 2)
        };
        assert_eq!(text(json!({"bet": "50", "raise": ""}), 0), "the same sizes");
        assert_eq!(text(json!({"flop": "50", "turn": [66], "river": 75, "raise": "60"}), 0), "the same sizes");
        assert!(text(json!({"bet": "25,50,75,100", "raise": "60"}), 2).contains("flop bet 50 (was 25,50,75,100)"), "{}", text(json!({"bet": "25,50,75,100", "raise": "60"}), 2));
        assert!(text(json!({"bet": "50", "raise": "60", "oop": {"bet": "25,50,75"}}), 2).contains("oop turn bet 50 (was 25,50,75)"));
        assert_eq!([0.0005, 0.025, 4.11124853, 0.1, 2.0, 30.04, 0.0].map(three_digits), [0.0005, 0.025, 4.11, 0.1, 2.0, 30.0, 0.0]);
        assert_eq!(accuracy_text(1.43), "accurate to 1.4% of the pot");
        assert_eq!(accuracy_text(0.456), "accurate to 0.46% of the pot");
    }

    /// JSON has no NaN (it is null): a player's exploitability that is null is an error, not a player left out.
    #[test]
    fn an_exploitability_that_is_not_a_number_is_an_error() {
        let unknown = || json!(theta_runtime::quality::Quality::not_measured("nobody did"));
        let run = |gains: Value| {
            let mut out = json!({"exploitability": gains, "iterations": 100, "quality": unknown()});
            describe("nash", Mode::Fast, Source::Asked, &DefaultStops::default(), &mut out, &mut String::new()).map(|()| out["accuracy"]["max_exploitability"].clone())
        };
        assert_eq!(run(json!([0.5, 2.0])), Ok(json!(2.0)));
        for bad in [json!([null, null]), json!([null, 0.5]), json!([0.5, f64::NAN])] {
            assert!(run(bad.clone()).is_err(), "{bad}");
        }
        // Monte Carlo has no exploitability: still a result.
        let mut out = json!({"iterations": 100, "quality": unknown()});
        describe("nash", Mode::Fast, Source::Asked, &DefaultStops::default(), &mut out, &mut String::new()).unwrap();
        assert_eq!(out["accuracy"]["max_exploitability"], Value::Null);
    }
}
