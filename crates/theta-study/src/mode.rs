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

use theta_runtime::gains::Rule;
use theta_runtime::choice::{self, Choice};
use serde_json::{json, Map, Value};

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

/// The number of cards of a board as a call writes it ("Kh7d2c", "Kh 7d 2c").
pub fn board_cards(board: &str) -> usize {
    board.split_whitespace().collect::<String>().len() / 2
}
/// Fast: a postflop solve stops after this many seconds even when the target is not reached yet, and says
/// the accuracy it reached.
pub const FAST_TIME_LIMIT_S: f64 = 60.0;
/// Default: iterations of the enumerated preflop engine, and dealt hands of the Monte Carlo one.
pub const ENUMERATED_ITERATIONS: u32 = 300;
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

    fn unknown(word: &str) -> String {
        format!("mode \"{}\": fast or default", Self::tidy(word))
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

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Default => "default",
            Mode::Fast => "fast",
        }
    }

    pub fn parse(text: &str) -> Result<Mode, String> {
        Choice::read(text)
    }

    /// The mode a call names (`"mode"`), if the operation takes one and the call names it.
    pub fn of_call(operation: &str, args: &Value) -> Result<Option<Mode>, String> {
        if !OPERATIONS.contains(&operation) {
            return Ok(None);
        }
        match args.get("mode") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Mode::parse(s).map(Some),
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
    let mut a = args.clone();
    let m = a.as_object_mut().ok_or("arguments must be an object")?;
    match operation {
        "nash" => {
            m.remove("mode");
            if m.get("iterations").is_none_or(Value::is_null) {
                let mc = m.get("engine").and_then(Value::as_str) == Some("monte_carlo");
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
    format!("accurate to {pct:.*}% of the pot", digits(pct))
}

fn digits(pct: f64) -> usize {
    if pct < 0.1 {
        3
    } else if pct < 1.0 {
        2
    } else {
        1
    }
}

/// Adds `mode` and `accuracy` to the result of a mode call (`json`, `text` as the operation returned them).
///
/// `accuracy` = `{exploitability_pct (the average), worst_gain, target_pct, accuracy_of (what the target is held against), reached, stopped_by, text, exact_available, default_from_cache}`
/// (and `unstable: true` when the spike guard flagged the solve, crate::spike_guard):
/// postflop from the solve's exploitability (a share of the pot; under a tournament model of what the pot is
/// worth); `nash` (enumerated) from the largest exploitability of a player as a share of the pot before the
/// first action, in the result's unit (chips, bb or the tournament unit of `start_equity`); Monte Carlo has no
/// exploitability and says so.
pub fn describe(operation: &str, mode: Mode, source: Source, args: &Value, json: &mut Value, text: &mut String) -> Result<(), String> {
    let Some(out) = json.as_object_mut() else { return Ok(()) };
    let shown_mode = if source == Source::DefaultFromCache { Mode::Default } else { mode };
    let acc = match operation {
        "postflop_solve" => postflop_accuracy(out),
        "nash" => nash_accuracy(out, nash_pot_value(args, out))?,
        _ => return Ok(()),
    };
    let mut acc = acc;
    acc.insert("default_from_cache".into(), json!(source == Source::DefaultFromCache));
    // An exact answer is available when this one is a Fast answer (Default re-solves or continues it).
    acc.insert("exact_available".into(), json!(shown_mode == Mode::Fast));
    let sentence = acc.get("text").and_then(Value::as_str).unwrap_or("").to_string();
    out.insert("mode".into(), json!(shown_mode.name()));
    out.insert("accuracy".into(), Value::Object(acc));
    let head = match (mode, source) {
        (Mode::Fast, Source::DefaultFromCache) => format!("Fast mode: answered by the exact (default) solve from the cache, {sentence}"),
        (Mode::Fast, _) => format!("Fast mode: {sentence}"),
        (Mode::Default, _) => format!("Default mode: {sentence}"),
    };
    *text = format!("{head}\n{text}");
    Ok(())
}

fn postflop_accuracy(out: &Map<String, Value>) -> Map<String, Value> {
    let pct = out.get("exploitability_pct").and_then(Value::as_f64).unwrap_or(f64::NAN);
    let run = out.get("run").cloned().unwrap_or(Value::Null);
    let target = run.get("target_exploitability_pct").and_then(Value::as_f64);
    let stopped = run.get("stopped_by").and_then(Value::as_str).map(String::from).unwrap_or_else(|| {
        if run.get("cancelled") == Some(&json!(true)) {
            "cancelled".into()
        } else if run.get("converged") == Some(&json!(true)) {
            "target".into()
        } else {
            "iterations".into()
        }
    });
    let mut text = accuracy_text(pct);
    if pct.is_finite() {
        text.push_str(" on average");
    }
    let of = |k: &str| out.get(k).cloned().unwrap_or(Value::Null);
    let sides = json!({"exploitability_pct": pct, "worst_gain": of("worst_gain"), "weaker_side": of("weaker_side")});
    if pct.is_finite() {
        text.push_str(&crate::worst_gain::beside(&sides, digits(pct)));
    }
    if let Some(s) = run.get("simplified").filter(|s| !s.is_null()) {
        text.push_str(&format!(" (simpler tree: {})", s.get("text").and_then(Value::as_str).unwrap_or("fewer sizes")));
    }
    // A limit, a cancel or the early stop (crate::settle "early": the first decisions settled under the floor) came first.
    if let Some(why) = crate::accuracy::not_reached(&run) {
        text.push_str(&format!(" ({why})"));
    }
    // The spike guard's flag (crate::spike_guard; the text answer has its own line).
    let unstable = run.get("accuracy_warning").is_some_and(Value::is_object);
    let mut m = Map::new();
    m.insert("exploitability_pct".into(), json!(finite(pct)));
    m.insert("worst_gain".into(), sides["worst_gain"].clone());
    m.insert("weaker_side".into(), sides["weaker_side"].clone());
    m.insert("target_pct".into(), json!(target));
    // By the number the solve stops by (an answer from before the setting: the mean).
    let held = match run.get(Rule::KEY).and_then(Value::as_str) {
        Some(r) if r == Rule::Worst.name() => sides["worst_gain"]["gain_pct"].as_f64().unwrap_or(f64::NAN),
        _ => pct,
    };
    m.insert(Rule::KEY.into(), run.get(Rule::KEY).cloned().unwrap_or(json!(Rule::BEFORE)));
    m.insert("reached".into(), json!(target.is_some_and(|t| held <= t)));
    m.insert("stopped_by".into(), json!(stopped));
    m.insert("simplified".into(), run.get("simplified").cloned().unwrap_or(Value::Null));
    if unstable {
        m.insert("unstable".into(), json!(true));
    }
    m.insert("text".into(), json!(text));
    m
}

/// The pot before the first action (blinds, antes, straddles, a splash pot) in the unit of the result's `start_equity` and
/// `exploitability`: chips under chip EV; under a tournament model the chips times the table's average value of
/// a chip (the sum of the start equities over the sum of the stacks), an approximation that says what share of
/// the pot a player's exploitability is. None with `display` (another unit) or when the setup cannot be read.
fn nash_pot_value(args: &Value, out: &Map<String, Value>) -> Option<f64> {
    if args.get("display").is_some_and(|d| !d.is_null()) {
        return None;
    }
    let stacks: Vec<f64> = args.get("stacks")?.as_array()?.iter().filter_map(Value::as_f64).collect();
    let bb = args.get("big_blind")?.as_f64()?;
    let sb = if args.get("skip_sb") == Some(&json!(true)) { 0.0 } else { args.get("small_blind")?.as_f64()? };
    let ante = args.get("ante").and_then(Value::as_f64).unwrap_or(0.0);
    let antes = match args.get("ante_type").and_then(Value::as_str).unwrap_or("regular") {
        "regular" => ante * stacks.len() as f64,
        _ => ante,
    };
    let straddle = match args.get("straddle").and_then(Value::as_str).unwrap_or("off") {
        "single" | "button" => 2.0 * bb,
        "double" => 6.0 * bb,
        _ => 0.0,
    };
    let splash = args.get("splash").and_then(Value::as_f64).unwrap_or(0.0);
    let chips = sb + bb + antes + straddle + splash;
    let start: f64 = out.get("start_equity")?.as_array()?.iter().filter_map(Value::as_f64).sum();
    let total: f64 = stacks.iter().sum();
    (chips > 0.0 && total > 0.0 && start > 0.0).then(|| chips * start / total)
}

fn nash_accuracy(out: &Map<String, Value>, pot: Option<f64>) -> Result<Map<String, Value>, String> {
    let mut m = Map::new();
    let iterations = out.get("iterations").cloned().unwrap_or(Value::Null);
    let worst = out.get("exploitability").and_then(Value::as_array).map(|v| {
        // JSON writes a NaN as null: read as NaN again, so it is an error here and not a player left out.
        theta_runtime::gains::worst_gain(&v.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect::<Vec<f64>>())
    });
    let worst = worst.transpose()?;
    m.insert("iterations".into(), iterations.clone());
    m.insert("pot_value".into(), json!(pot));
    match worst {
        Some(w) => {
            let pct = pot.filter(|p| *p > 0.0).map(|p| w / p * 100.0);
            m.insert("max_exploitability".into(), json!(w));
            m.insert("exploitability_pct".into(), json!(pct));
            let unit = out.get("unit").and_then(|u| u.get("symbol")).and_then(Value::as_str).unwrap_or("");
            let text = match pct {
                Some(p) => format!("{} (a player gains at most {} {unit} by deviating; {} iterations)", accuracy_text(p), fmt_num(w), iterations),
                None => format!("a player gains at most {} {unit} by deviating ({} iterations)", fmt_num(w), iterations),
            };
            m.insert("text".into(), json!(text.replace("  ", " ")));
        }
        None => {
            m.insert("max_exploitability".into(), Value::Null);
            m.insert("exploitability_pct".into(), Value::Null);
            m.insert("text".into(), json!(format!("Monte Carlo: {} dealt hands; sampling noise, no exploitability measured", iterations)));
        }
    }
    m.insert("target_pct".into(), Value::Null);
    m.insert("reached".into(), Value::Null);
    m.insert("stopped_by".into(), json!("iterations"));
    Ok(m)
}

fn finite(x: f64) -> Value {
    if x.is_finite() {
        json!(x)
    } else {
        Value::Null
    }
}

fn fmt_num(x: f64) -> String {
    if x.abs() >= 100.0 {
        format!("{x:.1}")
    } else if x.abs() >= 1.0 {
        format!("{x:.3}")
    } else {
        format!("{x:.5}")
    }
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
    if let Some(levels) = crate::spots::raise_levels(list) {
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

/// The bets of a solve simplified to `level` (`bets` as postflop_solve takes it: street keys and `oop` / `ip`
/// keys with `bet`, `raise`, `donk` lists). `default_bets` is the engine's default menu, which applies where
/// the call gives no sizes for a street (so it is written out and simplified as well).
pub fn simplify_bets(bets: &Option<Value>, level: Simplify, streets: &[&str], default_bets: &Value) -> Value {
    let mut out = bets.clone().unwrap_or_else(|| json!({}));
    if !out.is_object() {
        return out;
    }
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
        if let (Some(m), Some(d)) = (entry.as_object_mut(), default_bets.as_object()) {
            for (k, v) in d {
                m.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        simplify_street(street, entry);
    }
    for player in ["oop", "ip"] {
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
pub fn simplification_text(before: &Value, after: &Value, cap_before: Option<u32>, cap_after: u32) -> String {
    let mut parts = Vec::new();
    let mut walk = |path: String, b: &Value, a: &Value| {
        if b != a {
            parts.push(format!("{path} {} (was {})", a.as_str().unwrap_or(""), b.as_str().unwrap_or("default")));
        }
    };
    for street in ["flop", "turn", "river"] {
        for kind in ["bet", "raise", "donk"] {
            let b = before.get(street).and_then(|s| s.get(kind)).map(|v| keep_sizes(v, usize::MAX)).unwrap_or(Value::Null);
            let a = after.get(street).and_then(|s| s.get(kind)).cloned().unwrap_or(Value::Null);
            if !a.is_null() {
                walk(format!("{street} {kind}"), &b, &a);
            }
        }
        for player in ["oop", "ip"] {
            for kind in ["bet", "raise", "donk"] {
                let b = before.get(player).and_then(|p| p.get(street)).and_then(|s| s.get(kind)).map(|v| keep_sizes(v, usize::MAX)).unwrap_or(Value::Null);
                let a = after.get(player).and_then(|p| p.get(street)).and_then(|s| s.get(kind)).cloned().unwrap_or(Value::Null);
                if !a.is_null() {
                    walk(format!("{player} {street} {kind}"), &b, &a);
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

    #[test]
    fn simplifies_bets() {
        let def = json!({"bet": "33,75", "raise": "60"});
        let b = simplify_bets(&Some(json!({"flop": {"bet": "25,33,50,75,a", "raise": "60,a"}})), SIMPLIFY_LEVELS[0], &["flop", "turn", "river"], &def);
        assert_eq!(b["flop"], json!({"bet": "25,75,a", "raise": "60,a"}));
        assert_eq!(b["turn"], json!({"bet": "33,75", "raise": "60"}));
        let b = simplify_bets(&None, SIMPLIFY_LEVELS[2], &["river"], &def);
        assert_eq!(b, json!({"river": {"bet": "33", "raise": "60"}}));
        assert_eq!(accuracy_text(1.43), "accurate to 1.4% of the pot");
        assert_eq!(accuracy_text(0.456), "accurate to 0.46% of the pot");
    }

    /// JSON has no NaN (it is null): a player's exploitability that is null is an error, not a player left out.
    #[test]
    fn an_exploitability_that_is_not_a_number_is_an_error() {
        let run = |gains: Value| {
            let mut out = json!({"exploitability": gains, "iterations": 100});
            describe("nash", Mode::Fast, Source::Asked, &json!({}), &mut out, &mut String::new()).map(|()| out["accuracy"]["max_exploitability"].clone())
        };
        assert_eq!(run(json!([0.5, 2.0])), Ok(json!(2.0)));
        for bad in [json!([null, null]), json!([null, 0.5]), json!([0.5, f64::NAN])] {
            assert!(run(bad.clone()).is_err(), "{bad}");
        }
        // Monte Carlo has no exploitability: still a result.
        let mut out = json!({"iterations": 100});
        describe("nash", Mode::Fast, Source::Asked, &json!({}), &mut out, &mut String::new()).unwrap();
        assert_eq!(out["accuracy"]["max_exploitability"], Value::Null);
    }
}
