//! `postflop_patterns`: study patterns over a set of flops, in a form an agent can read and a player can use: how
//! often each player bets, with which size, and how much of their equity they realise (EV, EQ, EQR), by flop texture,
//! then by turn card and by river card under one flop class.
//!
//! - **Flop level** (`level: "flop"`, the default): a flop report (`postflop_report`: the same spot, flops, sizes,
//!   accuracy, device and caches) read again by texture class. Every flop is in the classes of its high card, pairing,
//!   suits and connectedness, and in the two-way classes "A-high rainbow", "low connected", "paired two-tone", ...
//!   ([`flop_classes`]). Per class: OOP's first action and IP's action after OOP checks (each action's share,
//!   weighted by the flops' weights), both players' EV, EQ and EQR at the root.
//! - **Turn level** (`level: "turn"`, `flop_class`): the class's flops (the heaviest `max_flops`) solved with the
//!   report's settings through `postflop_solve` (the solve cache keeps their trees), every turn card after `line` read
//!   (OOP's first turn decision and IP's after OOP checks) and grouped by what the card did
//!   ([`crate::turn_cards::classify`]: overcard, pairs the top card, pairs a lower card, flush card, straight card,
//!   blank).
//! - **River level** (`level: "river"`, `flop_class`, `turn_class`): the same for every river card after the turn
//!   cards of that class and `turn_line`.
//!
//! Each level returns class rows, pattern rows (the classes where an action is used most and least, with a sentence:
//! "IP bets b33 62% of the time on A-high rainbow flops (41% on all flops)") and a short text table.
//!
//! Weights: a flop counts by its weight (how many of the 22100 flops it stands for). Below the flop, each flop still
//! counts by its weight, and inside a flop each card by the combos the player to act holds after it (divided by that
//! flop's mean, so a flop where the line is rare counts as much as one where it is common); a class's frequencies are
//! these weighted means. EQR of a class is the ratio of the sums, Σ(EV + invested) / Σ(EQ × pot), as one node's EQR.

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use theta_runtime::control;

const RANKS: &str = "23456789TJQKA";
const SUITS: &str = "cdhs";
/// The class flops a drill-down solves when `max_flops` is not given (the heaviest first).
pub const DEFAULT_MAX_FLOPS: usize = 12;
/// A class needs this many flops for pattern rows when `min_flops` is not given.
pub const DEFAULT_MIN_FLOPS: usize = 2;
/// Pattern rows kept, the largest differences from the average first.
const MAX_PATTERNS: usize = 24;
/// Per-flop rows are left out of a flop level above this many flops unless `flop_rows` asks for them.
const FLOP_ROWS_UP_TO: usize = 200;

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Args {
    spot: Value,
    #[serde(default)]
    flops: Option<Value>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    sizes: Option<String>,
    #[serde(default)]
    standard_sizes: bool,
    #[serde(default)]
    lead_raise: Option<String>,
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    threads: Option<u64>,
    #[serde(default)]
    refresh: bool,
    #[serde(default)]
    level: Option<String>,
    #[serde(default)]
    flop_class: Option<String>,
    #[serde(default)]
    line: Option<String>,
    #[serde(default)]
    turn_class: Option<String>,
    #[serde(default)]
    turn_line: Option<String>,
    #[serde(default)]
    max_flops: Option<usize>,
    #[serde(default)]
    max_turn_cards: Option<usize>,
    #[serde(default)]
    min_flops: Option<usize>,
    #[serde(default)]
    flop_rows: Option<bool>,
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["spot"],
        "properties": {
            "spot": {"type": "object", "description": "The spot family: postflop_solve's arguments without board (pot, stack, oop_range, ip_range, bets, accuracy, accuracy_of, equity, rake ...), as postflop_report takes them (defaults accuracy 1.5, settle true, flop b33/b75, turn and river b75)."},
            "flops": {"description": "The flops: \"flops44\" (default, 44 weighted flops standing for all 22100), \"quick\" (13), \"subsetN\" (e.g. \"subset95\": N of the 1,755 strategically different flops in proportion to weight), \"flops1755\" (all of them), or a list [\"Kh7d2c\", ...] or [[flop, weight], ...]. As postflop_report."},
            "limit": {"type": "integer", "description": "Only the first N flops."},
            "sizes": {"type": "string", "enum": ["spot", "standard", "gtow"], "default": "spot", "description": "The bet menu, as postflop_report's sizes."},
            "standard_sizes": {"type": "boolean", "default": false, "description": "As sizes \"standard\"."},
            "lead_raise": {"type": "string", "description": "As postflop_report's lead_raise (default \"55\"; \"\" keeps the spot's tree)."},
            "device": {"type": "string", "enum": ["auto", "cpu", "gpu", "both"], "default": "auto", "description": "Where the flops are solved, as postflop_report's device (drill-down solves: cpu, gpu, else each solve's auto)."},
            "threads": {"type": "integer", "description": "Threads for each solve (0 = all)."},
            "refresh": {"type": "boolean", "default": false, "description": "Solve again instead of answering from the report and solve caches."},
            "level": {"type": "string", "enum": ["flop", "turn", "river"], "default": "flop", "description": "flop: the flops by texture class. turn: the turn cards of one flop class (flop_class) by turn card class. river: the river cards after one turn card class (turn_class) of one flop class."},
            "flop_class": {"type": "string", "description": "turn and river: a class of the flop level's classes[].class, e.g. \"A-high rainbow\", \"low connected\", \"paired\", \"monotone\"."},
            "line": {"type": "string", "description": "turn and river: the flop actions up to the turn card, as postflop_node's line (\"check, bet 33, call\", \"check, check\") or a Pio path (\"r:0:c:b2:c\"). Default: OOP checks, IP bets the size it uses most on the class's flops after a check, OOP calls (\"check, check\" when IP never bets)."},
            "turn_class": {"type": "string", "enum": ["overcard", "pairs_top", "pairs_lower", "flush", "straight", "blank"], "description": "river: the turn cards to follow (as postflop_turn_cards' groups)."},
            "turn_line": {"type": "string", "description": "river: the turn actions after the turn card up to the river card. Default: OOP checks, IP bets the size it uses most on those turn cards after a check, OOP calls (the turn level answers it, from the cache)."},
            "max_flops": {"type": "integer", "minimum": 1, "default": DEFAULT_MAX_FLOPS, "description": "turn and river: the class's flops solved, the heaviest first."},
            "max_turn_cards": {"type": "integer", "minimum": 1, "description": "river: at most this many turn cards of the class per flop (spread over the class's cards); default all."},
            "min_flops": {"type": "integer", "minimum": 1, "default": DEFAULT_MIN_FLOPS, "description": "A class needs this many flops for pattern rows and the text table (fewer flops than this in all: all of them)."},
            "flop_rows": {"type": "boolean", "description": "flop: every flop's own row (default true up to 200 flops)."},
        }
    })
}

/// "bet 33" -> "b33", "raise 55" -> "r55"; other keys as they are ("check", "call", "fold", "allin").
fn short_key(key: &str) -> String {
    if let Some(x) = key.strip_prefix("bet ") {
        format!("b{x}")
    } else if let Some(x) = key.strip_prefix("raise ") {
        format!("r{x}")
    } else {
        key.to_string()
    }
}

/// The key of an action of a `postflop_node` decision: "check", "b75", "r55", "allin", "call", "fold".
fn node_key(a: &Value) -> String {
    match (a["action"].as_str(), a["allin"].as_bool()) {
        (_, Some(true)) => "allin".into(),
        (Some("bet"), _) => format!("b{:.0}", a["pct_pot"].as_f64().unwrap_or(0.0)),
        (Some("raise"), _) => format!("r{:.0}", a["pct_pot"].as_f64().unwrap_or(0.0)),
        (Some(x), _) => x.to_string(),
        _ => a["label"].as_str().unwrap_or("?").to_string(),
    }
}

fn is_aggressive(key: &str) -> bool {
    key == "allin"
        || ((key.starts_with('b') || key.starts_with('r')) && key[1..].parse::<f64>().is_ok())
}

/// Display order: check, fold, call, bets small to large, raises, all-in.
fn key_order(key: &str) -> (u8, u64) {
    let size = key
        .get(1..)
        .and_then(|x| x.parse::<f64>().ok())
        .map_or(0, |x| (x * 100.0) as u64);
    match key {
        "check" => (0, 0),
        "fold" => (1, 0),
        "call" => (2, 0),
        "allin" => (5, 0),
        k if k.starts_with('b') && is_aggressive(k) => (3, size),
        k if k.starts_with('r') && is_aggressive(k) => (4, size),
        _ => (6, 0),
    }
}

/// The verb of a pattern sentence: "bets b33", "checks", "raises r55", "goes all-in".
fn doing(key: &str) -> String {
    match key {
        "check" => "checks".into(),
        "fold" => "folds".into(),
        "call" => "calls".into(),
        "allin" => "goes all-in".into(),
        "bet" => "bets (any size)".into(),
        k if k.starts_with('b') => format!("bets {k}"),
        k if k.starts_with('r') => format!("raises {k}"),
        k => k.to_string(),
    }
}

fn r4(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 1e4).round() / 1e4)
    } else {
        Value::Null
    }
}

fn card_name(c: u8) -> String {
    format!(
        "{}{}",
        RANKS.as_bytes()[(c / 4) as usize] as char,
        SUITS.as_bytes()[(c % 4) as usize] as char
    )
}

/// A flop's texture classes ([`crate::postflop::texture`]): its high card ("A-high" .. "T-high", "low" = 9-high or
/// lower), pairing (unpaired, paired, trips), suits (rainbow, two-tone, monotone) and, unpaired, connected (a straight
/// is possible) or disconnected; then the two-way classes: high card x suits ("A-high rainbow"), high card x
/// connectedness and suits x connectedness on unpaired flops ("low connected", "two-tone disconnected"), pairing x
/// suits on paired ones ("paired two-tone"). Each as (class, the dimensions it is made of).
pub fn flop_classes(texture: &Value) -> Vec<(String, &'static str)> {
    let high = match texture["high"].as_str().unwrap_or("") {
        "9 or lower" | "" => "low".to_string(),
        h => format!("{h}-high"),
    };
    let pairing = texture["pairing"]
        .as_str()
        .unwrap_or("unpaired")
        .to_string();
    let suits = texture["suits"].as_str().unwrap_or("rainbow").to_string();
    let unpaired = pairing == "unpaired";
    let conn = if texture["connected"] == true {
        "connected"
    } else {
        "disconnected"
    };
    let mut out = vec![
        (high.clone(), "high"),
        (pairing.clone(), "pairing"),
        (suits.clone(), "suits"),
    ];
    if unpaired {
        out.push((conn.to_string(), "connected"));
    }
    out.push((format!("{high} {suits}"), "high+suits"));
    if unpaired {
        out.push((format!("{high} {conn}"), "high+connected"));
        out.push((format!("{suits} {conn}"), "suits+connected"));
    } else {
        out.push((format!("{pairing} {suits}"), "pairing+suits"));
    }
    out
}

/// One player's numbers at a node: EV (theta's: chips won from the pot less chips put in since the root), EQ, EQR,
/// and the pot EQR divides by (GTO Wizard's pot, `eqr_pot`).
#[derive(Clone, Copy)]
struct Vals {
    ev: f64,
    eq: f64,
    eqr: Option<f64>,
    pot: f64,
}

/// One flop, or one card under a flop: its classes, both decisions' frequencies with their weights, both players'
/// numbers.
/// One side's decision: (action key, frequency) for each action, and the weight.
type Side = Option<(Vec<(String, f64)>, f64)>;

struct Point {
    flop: String,
    classes: Vec<(String, &'static str)>,
    /// OOP's first decision and IP's after OOP checks: (action key, frequency) and the weight.
    sides: [Side; 2],
    vals: Option<([Vals; 2], f64)>,
}

fn freqs_of(list: &Value, key_of: &dyn Fn(&Value) -> String) -> Option<Vec<(String, f64)>> {
    let v: Vec<(String, f64)> = list
        .as_array()?
        .iter()
        .map(|a| (key_of(a), a["frequency"].as_f64().unwrap_or(0.0)))
        .collect();
    (!v.is_empty()).then_some(v)
}

fn vals_of(node: &Value) -> [Vals; 2] {
    let one = |p: &str| Vals {
        ev: node["players"][p]["ev"].as_f64().unwrap_or(f64::NAN),
        eq: node["players"][p]["equity"].as_f64().unwrap_or(f64::NAN),
        eqr: node["players"][p]["values"]["eqr"].as_f64(),
        pot: node["eqr_pot"][p]
            .as_f64()
            .or_else(|| node["pot"].as_f64())
            .unwrap_or(f64::NAN),
    };
    [one("oop"), one("ip")]
}

/// A class's weighted numbers.
#[derive(Default)]
struct Acc {
    flops: BTreeSet<String>,
    /// The points in the class (indices), to find classes that hold the same points.
    members: Vec<usize>,
    points: usize,
    side_w: [f64; 2],
    side_f: [Vec<f64>; 2],
    val_w: f64,
    ev: [f64; 2],
    eq: [f64; 2],
    eqr_num: [f64; 2],
    eqr_den: [f64; 2],
}

impl Acc {
    fn add(&mut self, i: usize, p: &Point, keys: &[Vec<String>; 2]) {
        self.flops.insert(p.flop.clone());
        self.members.push(i);
        self.points += 1;
        for (s, keys_s) in keys.iter().enumerate() {
            if self.side_f[s].len() < keys_s.len() {
                self.side_f[s].resize(keys_s.len(), 0.0);
            }
            if let Some((list, w)) = &p.sides[s] {
                self.side_w[s] += w;
                for (key, f) in list {
                    if let Some(k) = keys_s.iter().position(|x| x == key) {
                        self.side_f[s][k] += w * f;
                    }
                }
            }
        }
        if let Some((v, w)) = &p.vals {
            self.val_w += w;
            for (s, vs) in v.iter().enumerate() {
                self.ev[s] += w * vs.ev;
                self.eq[s] += w * vs.eq;
                // EQR of the class = Σ(EV + invested) / Σ(EQ x pot): each node's EQR weighted by its EQ x pot.
                if let Some(e) = vs.eqr.filter(|e| e.is_finite()) {
                    let d = w * vs.eq * vs.pot;
                    if d.is_finite() && d > 0.0 {
                        self.eqr_num[s] += d * e;
                        self.eqr_den[s] += d;
                    }
                }
            }
        }
    }

    fn row(&self, class: &str, by: &str, keys: &[Vec<String>; 2], total_w: f64) -> Value {
        let side = |s: usize| -> Value {
            if self.side_w[s] <= 0.0 {
                return Value::Null;
            }
            let mut m = Map::new();
            let mut bet = 0.0;
            for (k, key) in keys[s].iter().enumerate() {
                let f = self.side_f[s].get(k).copied().unwrap_or(0.0) / self.side_w[s];
                if is_aggressive(key) {
                    bet += f;
                }
                m.insert(key.clone(), r4(f));
            }
            if keys[s].iter().any(|k| is_aggressive(k)) {
                m.insert("bet".into(), r4(bet));
            }
            Value::Object(m)
        };
        let per = |a: &[f64; 2]| -> Value {
            if self.val_w <= 0.0 {
                return Value::Null;
            }
            json!({"oop": r4(a[0] / self.val_w), "ip": r4(a[1] / self.val_w)})
        };
        let eqr = |s: usize| {
            if self.eqr_den[s] > 0.0 {
                r4(self.eqr_num[s] / self.eqr_den[s])
            } else {
                Value::Null
            }
        };
        json!({
            "class": class, "by": by, "flops": self.flops.len(), "points": self.points,
            "share": r4(self.side_w[0].max(self.val_w) / total_w.max(1e-12)),
            "oop": side(0), "ip": side(1),
            "ev": per(&self.ev), "eq": per(&self.eq),
            "eqr": if self.val_w > 0.0 { json!({"oop": eqr(0), "ip": eqr(1)}) } else { Value::Null },
        })
    }
}

/// Every action key of the points, per decision, in display order.
fn keys_of(points: &[Point]) -> [Vec<String>; 2] {
    let mut keys: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    for p in points {
        for (s, k) in keys.iter_mut().enumerate() {
            for (key, _) in p.sides[s].iter().flat_map(|x| x.0.iter()) {
                if !k.contains(key) {
                    k.push(key.clone());
                }
            }
        }
    }
    for k in &mut keys {
        k.sort_by_key(|x| key_order(x));
    }
    keys
}

/// The overall row and every class's row, in the order the classes first appear by kind (`kind_order`).
fn aggregate(points: &[Point], kind_order: &[&str]) -> (Value, Vec<Value>, [Vec<String>; 2]) {
    let keys = keys_of(points);
    let total_w: f64 = points
        .iter()
        .map(|p| {
            p.sides[0]
                .as_ref()
                .map_or(0.0, |x| x.1)
                .max(p.vals.as_ref().map_or(0.0, |x| x.1))
        })
        .sum();
    let mut all = Acc::default();
    let mut classes: Vec<(String, &'static str, Acc)> = Vec::new();
    for (i, p) in points.iter().enumerate() {
        all.add(i, p, &keys);
        for (c, by) in &p.classes {
            match classes.iter_mut().find(|x| &x.0 == c) {
                Some(x) => x.2.add(i, p, &keys),
                None => {
                    let mut a = Acc::default();
                    a.add(i, p, &keys);
                    classes.push((c.clone(), by, a));
                }
            }
        }
    }
    // By kind, then (card classes) in postflop_turn_cards' group order; stable, so flop classes keep their order.
    classes.sort_by_key(|(c, by, _)| {
        (
            kind_order
                .iter()
                .position(|k| k == by)
                .unwrap_or(kind_order.len()),
            crate::turn_cards::GROUPS
                .iter()
                .position(|g| g.0 == c)
                .unwrap_or(0),
        )
    });
    let mut rows: Vec<Value> = Vec::with_capacity(classes.len());
    for (k, (c, by, a)) in classes.iter().enumerate() {
        let mut row = a.row(c, by, &keys, total_w);
        // A class that holds exactly the points of another (or of all): the same numbers under another name.
        let same = if a.members == all.members {
            Some("all".to_string())
        } else {
            classes[..k]
                .iter()
                .find(|x| x.2.members == a.members)
                .map(|x| x.0.clone())
        };
        if let Some(same) = same {
            row["same_as"] = json!(same);
        }
        rows.push(row);
    }
    (all.row("all", "all", &keys, total_w), rows, keys)
}

/// A class as a sentence names it: the card classes in words ("top-pairing turn cards"), the flop classes as they are.
fn class_label(class: &str) -> &str {
    match class {
        "pairs_top" => "top-pairing",
        "pairs_lower" => "lower-pairing",
        c => c,
    }
}

/// The classes where each action is used most and least (two each, among classes with `min_flops` flops), as rows
/// with a sentence; the largest differences from the overall frequency first.
fn patterns(
    overall: &Value,
    rows: &[Value],
    keys: &[Vec<String>; 2],
    min_flops: usize,
    unit: &str,
    decisions: &[String; 2],
) -> Vec<Value> {
    let mut out: Vec<(f64, Value)> = Vec::new();
    for (s, side) in ["oop", "ip"].into_iter().enumerate() {
        let mut ks: Vec<String> = keys[s].clone();
        if ks.iter().filter(|k| is_aggressive(k)).count() > 1 {
            ks.push("bet".into());
        }
        // At a first decision the check is what the bets leave: its rows would repeat theirs.
        if ks.iter().any(|k| is_aggressive(k)) {
            ks.retain(|k| k != "check");
        }
        for key in &ks {
            let Some(all) = overall[side][key].as_f64() else {
                continue;
            };
            let mut cands: Vec<(&Value, f64)> = rows
                .iter()
                .filter(|r| {
                    r["flops"].as_u64().unwrap_or(0) as usize >= min_flops
                        && r.get("same_as").is_none()
                })
                .filter_map(|r| r[side][key].as_f64().map(|f| (r, f)))
                .collect();
            if cands.len() < 2 {
                continue;
            }
            cands.sort_by(|a, b| b.1.total_cmp(&a.1));
            let n = cands.len();
            let mut picked: Vec<usize> = vec![0, 1, n - 1, n - 2];
            picked.dedup();
            picked.sort_unstable();
            picked.dedup();
            for i in picked {
                let (r, f) = cands[i];
                let diff = f - all;
                if diff.abs() < 0.02 {
                    continue;
                }
                let player = if s == 0 { "OOP" } else { "IP" };
                let class = r["class"].as_str().unwrap_or("");
                let named = class_label(class);
                let text = format!(
                    "{player}{} {} {:.0}% of the time on {named} {unit} ({:.0}% on all {unit}; {} flop{})",
                    if s == 1 { " (after OOP checks)" } else { "" },
                    doing(key),
                    f * 100.0,
                    all * 100.0,
                    r["flops"],
                    if r["flops"] == 1 { "" } else { "s" }
                );
                out.push((
                    diff.abs(),
                    json!({"player": player, "decision": decisions[s], "action": key, "class": class, "by": r["by"], "frequency": r4(f), "overall": r4(all),
                           "diff": r4(diff), "flops": r["flops"], "text": text}),
                ));
            }
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.truncate(MAX_PATTERNS);
    out.into_iter().map(|x| x.1).collect()
}

/// An operation: through the host (theta-api: the solve cache) when there is one, else this crate's own.
fn op(name: &str, args: &Value) -> Result<Value, String> {
    if crate::host::installed() {
        return crate::host::call(name, args).map(|o| o.json);
    }
    match name {
        "postflop_report" => crate::postflop::report(args).map(|o| o.json),
        "postflop_solve" => crate::spots::solve(args).map(|o| o.json),
        "postflop_patterns" => run(args).map(|o| o.json),
        _ => Err(format!("{name}: no host to run it")),
    }
}

fn report_args(a: &Args) -> Value {
    let mut r = json!({"spot": a.spot});
    let mut put = |k: &str, v: Value| {
        if !v.is_null() {
            r[k] = v;
        }
    };
    put("flops", a.flops.clone().unwrap_or(Value::Null));
    put("limit", json!(a.limit));
    put("sizes", json!(a.sizes));
    put("lead_raise", json!(a.lead_raise));
    put("device", json!(a.device));
    put("threads", json!(a.threads));
    if a.standard_sizes {
        r["standard_sizes"] = json!(true);
    }
    if a.refresh {
        r["refresh"] = json!(true);
    }
    r
}

/// The flop level's points (one per flop) and the report it read.
fn flop_points(a: &Args) -> Result<(Vec<Point>, Value), String> {
    let rep = op("postflop_report", &report_args(a))?;
    let pot = rep["spot"]["pot"].as_f64().unwrap_or(f64::NAN);
    let mut points = Vec::new();
    for row in rep["flops"].as_array().into_iter().flatten() {
        let w = row["weight"].as_f64().unwrap_or(1.0);
        let key = |x: &Value| short_key(x["key"].as_str().unwrap_or("?"));
        let one = |p: &str| Vals {
            ev: row[p]["ev"].as_f64().unwrap_or(f64::NAN),
            eq: row[p]["equity"].as_f64().unwrap_or(f64::NAN),
            eqr: row[p]["eqr"].as_f64(),
            pot,
        };
        points.push(Point {
            flop: row["flop"].as_str().unwrap_or("").to_string(),
            classes: flop_classes(&row["texture"]),
            sides: [
                freqs_of(&row["oop"]["actions"], &key).map(|f| (f, w)),
                freqs_of(&row["ip"]["actions_after_check"], &key).map(|f| (f, w)),
            ],
            vals: Some(([one("oop"), one("ip")], w)),
        });
    }
    Ok((points, rep))
}

const FLOP_KINDS: [&str; 8] = [
    "high",
    "pairing",
    "suits",
    "connected",
    "high+suits",
    "high+connected",
    "suits+connected",
    "pairing+suits",
];
const CARD_KINDS: [&str; 1] = ["card"];

fn min_flops(a: &Args, flops: usize) -> usize {
    a.min_flops
        .unwrap_or(DEFAULT_MIN_FLOPS)
        .max(1)
        .min(flops.max(1))
}

fn flop_level(a: &Args) -> Result<Value, String> {
    let (points, rep) = flop_points(a)?;
    let (overall, classes, keys) = aggregate(&points, &FLOP_KINDS);
    let decisions = [
        "OOP's first flop action".to_string(),
        "IP's flop action after OOP checks".to_string(),
    ];
    let mf = min_flops(a, points.len());
    let pats = patterns(&overall, &classes, &keys, mf, "flops", &decisions);
    let rows = a.flop_rows.unwrap_or(points.len() <= FLOP_ROWS_UP_TO);
    let mut out = json!({
        "level": "flop",
        "decisions": {"oop": decisions[0], "ip": decisions[1]},
        "actions": {"oop": keys[0], "ip": keys[1]},
        "flops": points.len(), "min_flops": mf,
        "overall": overall, "classes": classes, "patterns": pats,
    });
    if rows {
        out["flop_rows"] = json!(points
            .iter()
            .map(|p| {
                let m = |s: usize| p.sides[s].as_ref().map_or(Value::Null, |(l, _)| Value::Object(l.iter().map(|(k, f)| (k.clone(), r4(*f))).collect()));
                let v = p.vals.as_ref().map(|x| x.0);
                let two = |f: &dyn Fn(&Vals) -> Value| v.as_ref().map_or(Value::Null, |v| json!({"oop": f(&v[0]), "ip": f(&v[1])}));
                json!({"flop": p.flop, "weight": p.vals.as_ref().map_or(1.0, |x| x.1),
                       "classes": p.classes.iter().filter(|c| !c.1.contains('+')).map(|c| c.0.clone()).collect::<Vec<_>>(),
                       "oop": m(0), "ip": m(1), "ev": two(&|x| r4(x.ev)), "eq": two(&|x| r4(x.eq)), "eqr": two(&|x| x.eqr.map_or(Value::Null, r4))})
            })
            .collect::<Vec<_>>());
    }
    for k in ["bunching", "narrow_fold_flops", "unsettled_flops", "skipped_flops", "run_device", "cancelled", "prune_warning"] {
        if let Some(v) = rep.get(k).filter(|v| !v.is_null()) {
            out[k] = v.clone();
        }
    }
    out["report"] = json!({"spot": rep["spot"], "size_menu": rep.get("size_menu").or(rep.get("standard_sizes")).cloned().unwrap_or(Value::Null)});
    out["next"] = json!("level \"turn\" with flop_class one of classes[].class (and line, default OOP checks, IP bets its most used size, OOP calls)");
    Ok(out)
}

/// Joins line parts: ", " for word lines, ":" for a Pio path.
fn join(pio: bool, parts: &[&str]) -> String {
    let parts: Vec<&str> = parts
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    parts.join(if pio { ":" } else { ", " })
}

/// "check, bet 33, call" from a class row: IP's most used bet after OOP checks ("check, check" when it never bets).
fn default_line(row: &Value) -> String {
    let best = row["ip"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| is_aggressive(k) && k.as_str() != "allin")
        .max_by(|x, y| {
            x.1.as_f64()
                .unwrap_or(0.0)
                .total_cmp(&y.1.as_f64().unwrap_or(0.0))
        })
        .filter(|(_, f)| f.as_f64().unwrap_or(0.0) > 0.0)
        .map(|(k, _)| k.clone());
    match best {
        Some(k) if k.starts_with('b') => format!("check, bet {}, call", &k[1..]),
        Some(k) => format!("check, raise {}, call", &k[1..]),
        None => "check, check".into(),
    }
}

/// The two decisions at the start of a street (`at` ends where the street's card is dealt, card included): OOP's
/// first decision and IP's after OOP checks, as a point with the card's classes; or why there is none.
fn street_point(
    handle: &str,
    pio: bool,
    at: &str,
    flop: &str,
    classes: Vec<(String, &'static str)>,
) -> Result<Point, String> {
    let node =
        |line: &str| crate::spots::node(&json!({"handle": handle, "line": line})).map(|o| o.json);
    let first = node(at)?;
    if first["type"] != "decision" || first["player"] != "OOP" {
        return Err(format!(
            "not OOP's decision ({})",
            first["type"].as_str().unwrap_or("?")
        ));
    }
    let combos = |n: &Value, p: &str| n["players"][p]["combos"].as_f64().unwrap_or(0.0);
    let oop = freqs_of(&first["actions"], &node_key).map(|f| (f, combos(&first, "oop")));
    let checks = first["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|x| x["action"] == "check");
    let ip = if checks {
        let reply = node(&join(pio, &[at, if pio { "c" } else { "check" }]))?;
        (reply["type"] == "decision")
            .then(|| freqs_of(&reply["actions"], &node_key).map(|f| (f, combos(&reply, "ip"))))
            .flatten()
    } else {
        None
    };
    let w = combos(&first, "oop");
    Ok(Point {
        flop: flop.to_string(),
        classes,
        sides: [oop, ip],
        vals: Some((vals_of(&first), w)),
    })
}

/// Each decision's weights in one flop's points divided by their mean, then times the flop's weight: every flop counts
/// by its weight, its cards by the combos the player to act holds after them.
fn normalise(points: &mut [Point], weight: f64) {
    let n = points.len() as f64;
    if n == 0.0 {
        return;
    }
    for s in 0..2 {
        let mean = points
            .iter()
            .filter_map(|p| p.sides[s].as_ref().map(|x| x.1))
            .sum::<f64>()
            / n;
        for p in points.iter_mut() {
            if let Some(x) = p.sides[s].as_mut() {
                x.1 = if mean > 0.0 { x.1 / mean * weight } else { 0.0 };
            }
        }
    }
    let mean = points
        .iter()
        .filter_map(|p| p.vals.as_ref().map(|x| x.1))
        .sum::<f64>()
        / n;
    for p in points.iter_mut() {
        if let Some(x) = p.vals.as_mut() {
            x.1 = if mean > 0.0 { x.1 / mean * weight } else { 0.0 };
        }
    }
}

/// `max` of `items` spread evenly (all when there are no more than `max`).
fn spread<T: Clone>(items: &[T], max: Option<usize>) -> Vec<T> {
    match max {
        Some(m) if m >= 1 && items.len() > m => {
            (0..m).map(|i| items[i * items.len() / m].clone()).collect()
        }
        _ => items.to_vec(),
    }
}

/// The turn and river levels: the class's flops solved one at a time, each street's cards read and grouped.
fn drill(a: &Args, raw: &Value, river: bool) -> Result<Value, String> {
    let class = a.flop_class.clone().ok_or(
        "flop_class: give one of the flop level's classes[].class (run level \"flop\" first)",
    )?;
    let (points, rep) = flop_points(a)?;
    if rep["cancelled"] == true {
        return Err("the flop report was stopped before its end".into());
    }
    let (_, classes, _) = aggregate(&points, &FLOP_KINDS);
    let Some(class_row) = classes
        .iter()
        .find(|r| r["class"] == class.as_str())
        .cloned()
    else {
        let names: Vec<&str> = classes.iter().filter_map(|r| r["class"].as_str()).collect();
        return Err(format!(
            "flop_class \"{class}\" has no flops here; the classes: {}",
            names.join(", ")
        ));
    };
    let mut members: Vec<(String, f64)> = points
        .iter()
        .filter(|p| p.classes.iter().any(|c| c.0 == class))
        .map(|p| (p.flop.clone(), p.vals.as_ref().map_or(1.0, |x| x.1)))
        .collect();
    let in_class = members.len();
    // The heaviest first; ties keep the flop order.
    members.sort_by(|x, y| y.1.total_cmp(&x.1));
    members.truncate(a.max_flops.unwrap_or(DEFAULT_MAX_FLOPS).max(1));
    let line = a.line.clone().unwrap_or_else(|| default_line(&class_row));
    let pio = line.trim().starts_with("r:0");
    let turn_class = if river {
        Some(a.turn_class.clone().ok_or("turn_class: overcard, pairs_top, pairs_lower, flush, straight or blank (the turn level's classes)")?)
    } else {
        None
    };
    if let Some(t) = &turn_class {
        if !crate::turn_cards::GROUPS.iter().any(|g| g.0 == t) {
            return Err(format!(
                "turn_class \"{t}\": overcard, pairs_top, pairs_lower, flush, straight or blank"
            ));
        }
    }
    let turn_line = match (river, &a.turn_line) {
        (false, _) => None,
        (true, Some(t)) => Some(t.clone()),
        (true, None) => {
            // The turn level (from the cache when it ran before) gives IP's most used bet on these turn cards.
            let mut t = raw.clone();
            if let Some(m) = t.as_object_mut() {
                for k in ["turn_class", "turn_line", "max_turn_cards"] {
                    m.remove(k);
                }
            }
            t["level"] = json!("turn");
            t["line"] = json!(line);
            let turn = op("postflop_patterns", &t)?;
            let row = turn["classes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["class"].as_str() == turn_class.as_deref())
                .cloned()
                .unwrap_or(Value::Null);
            Some(if pio {
                String::new()
            } else {
                default_line(&row)
            })
        }
    };
    if pio && river && turn_line.as_deref() == Some("") {
        return Err("turn_line: give it as Pio tokens when line is a Pio path".into());
    }

    let solve_spot = crate::postflop::report_plan(&report_args(a))?.0["spot"].clone();
    let outer = control::current();
    let cancel = outer.as_ref().map(|c| c.cancel.clone()).unwrap_or_default();
    let progress = outer.as_ref().and_then(|c| c.progress.clone());
    static ID: AtomicU64 = AtomicU64::new(0);
    let id = ID.fetch_add(1, Ordering::Relaxed);
    let mut all: Vec<Point> = Vec::new();
    let mut flops_out = Vec::new();
    let mut narrow: Vec<Value> = Vec::new();
    let mut cancelled = false;
    let n = members.len();
    for (k, (flop, weight)) in members.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if let Some(p) = &progress {
            p(
                &json!({"status": format!("flop {}/{n} {flop}", k + 1), "fraction": k as f64 / n as f64, "done_flops": k, "flops": n}),
            );
        }
        let handle = format!("study-patterns-{id}-{k}");
        let mut s = solve_spot.clone();
        s["board"] = json!(flop);
        s["handle"] = json!(handle);
        if let Some(t) = a.threads.filter(|&t| t > 0) {
            s["threads"] = json!(t);
        }
        if let Some(d) = a.device.as_deref().filter(|d| *d == "cpu" || *d == "gpu") {
            s["device"] = json!(d);
        }
        if a.refresh {
            s["cache"] = json!(false);
        }
        let solved = op("postflop_solve", &s).map_err(|e| theta_runtime::fault::within(flop, &e))?;
        if solved["run"]["cancelled"] == true {
            let _ = crate::spots::close(&json!({"handle": handle}));
            cancelled = true;
            break;
        }
        let board = crate::postflop::board_arg(flop)?;
        let mut pts = Vec::new();
        let mut skipped = 0usize;
        let mut why: Option<String> = None;
        let mut read = |at: &str, cls: Vec<&'static str>, pts: &mut Vec<Point>| match street_point(
            &handle,
            pio,
            at,
            flop,
            cls.into_iter().map(|c| (c.to_string(), "card")).collect(),
        ) {
            Ok(p) => pts.push(p),
            Err(e) => {
                skipped += 1;
                why.get_or_insert(format!("{at}: {e}"));
            }
        };
        let turns: Vec<u8> = (0u8..52).filter(|c| !board.contains(c)).collect();
        if let Some(tc) = &turn_class {
            let of_class: Vec<u8> = turns
                .iter()
                .copied()
                .filter(|&t| crate::turn_cards::classify(&board, t).contains(&tc.as_str()))
                .collect();
            for t in spread(&of_class, a.max_turn_cards) {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let tn = card_name(t);
                let at_turn = join(pio, &[&line, &tn, turn_line.as_deref().unwrap_or("")]);
                let mut b4 = board.clone();
                b4.push(t);
                for r in (0u8..52).filter(|c| !b4.contains(c)) {
                    read(
                        &join(pio, &[&at_turn, &card_name(r)]),
                        crate::turn_cards::classify(&b4, r),
                        &mut pts,
                    );
                }
            }
        } else {
            for t in turns {
                read(
                    &join(pio, &[&line, &card_name(t)]),
                    crate::turn_cards::classify(&board, t),
                    &mut pts,
                );
            }
        }
        let _ = crate::spots::close(&json!({"handle": handle}));
        normalise(&mut pts, *weight);
        let mut row = json!({"flop": flop, "weight": weight, "cards": pts.len(), "skipped": skipped, "skip_reason": why,
                              "exploitability_pct": r4(solved["exploitability_pct"].as_f64().unwrap_or(f64::NAN)), "worst_gain": solved["worst_gain"], "weaker_side": solved["weaker_side"], "device": solved["run"]["device"]});
        // The averaging weight the flop ran, as in postflop_report's rows.
        if let Some(v) = solved["run"].get("cfr_variant") {
            row["cfr_variant"] = v.clone();
        }
        flops_out.push(row);
        if solved["run"]["bunching"].get("warning").is_some() {
            narrow.push(json!(flop));
        }
        all.extend(pts);
    }
    if all.is_empty() && !cancelled {
        let why = flops_out
            .iter()
            .find_map(|f| f["skip_reason"].as_str().map(str::to_string))
            .unwrap_or_default();
        return Err(format!(
            "no {} decisions after this line on the class's flops ({why})",
            if river { "river" } else { "turn" }
        ));
    }
    let (overall, card_classes, keys) = aggregate(&all, &CARD_KINDS);
    let street = if river { "river" } else { "turn" };
    let decisions = [
        format!("OOP's first {street} action"),
        format!("IP's {street} action after OOP checks"),
    ];
    let unit = format!("{street} cards");
    let mf = min_flops(a, flops_out.len());
    let pats = patterns(&overall, &card_classes, &keys, mf, &unit, &decisions);
    let mut out = json!({
        "level": street, "flop_class": class, "line": line,
        "decisions": {"oop": decisions[0], "ip": decisions[1]},
        "actions": {"oop": keys[0], "ip": keys[1]},
        "flops_in_class": in_class, "flops": flops_out.len(), "solved": flops_out, "min_flops": mf,
        "overall": overall, "classes": card_classes, "patterns": pats,
        "flop_class_row": class_row,
    });
    if let Some(t) = &turn_class {
        out["turn_class"] = json!(t);
        out["turn_line"] = json!(turn_line);
    }
    out["bunching"] = crate::spots::bunching::used_by(&solve_spot);
    if !narrow.is_empty() {
        out["narrow_fold_flops"] = json!(narrow);
    }
    for k in ["skipped_flops", "prune_warning"] {
        if let Some(v) = rep.get(k) {
            out[k] = v.clone();
        }
    }
    out["cancelled"] = json!(cancelled);
    out["next"] = json!(if river {
        "another flop_class, turn_class or line"
    } else {
        "level \"river\" with this flop_class and line, turn_class one of classes[].class (and turn_line)"
    });
    Ok(out)
}

pub fn run(args: &Value) -> Result<Output, String> {
    let raw = crate::inputs::resolve("postflop_patterns", args)?;
    let a: Args = crate::parse(&raw)?;
    let mut out = match a.level.as_deref().unwrap_or("flop") {
        "flop" => flop_level(&a)?,
        "turn" => drill(&a, &raw, false)?,
        "river" => drill(&a, &raw, true)?,
        other => return Err(format!("level \"{other}\": flop, turn or river")),
    };
    out["cached"] = json!(false);
    let text = text(&out);
    Ok(Output { json: out, text })
}

/// The text table: one row per class with enough flops, then the pattern sentences.
pub fn text(v: &Value) -> String {
    let level = v["level"].as_str().unwrap_or("flop");
    let keys = |s: &str| -> Vec<String> {
        v["actions"][s]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|k| k.as_str().map(str::to_string))
            .collect()
    };
    let (ko, ki) = (keys("oop"), keys("ip"));
    let mut s = match level {
        "flop" => format!(
            "Flop patterns: {} flops (OOP: first action; IP: after OOP checks; % of the time)\n",
            v["flops"]
        ),
        _ => format!(
            "{} patterns on {} flops ({} of {} in the class) after {}{}\n",
            if level == "turn" { "Turn" } else { "River" },
            v["flop_class"].as_str().unwrap_or(""),
            v["flops"],
            v["flops_in_class"],
            v["line"].as_str().unwrap_or(""),
            v["turn_class"]
                .as_str()
                .map(|t| format!(
                    ", {t} turn cards, then {}",
                    v["turn_line"].as_str().unwrap_or("")
                ))
                .unwrap_or_default()
        ),
    };
    if let Some(b) = crate::spots::bunching::used_text(&v["bunching"]) {
        s.push_str(&format!("{b}\n"));
    }
    if let Some(t) = crate::spots::bunching::narrow_flops_text(&v["narrow_fold_flops"]) {
        s.push_str(&format!("{t}\n"));
    }
    if let Some(t) = crate::spots::faults::skipped_text(v) {
        s.push_str(&format!("{t}\n"));
    }
    if let Some(w) = v["prune_warning"].as_str() {
        s.push_str(&format!("warning: {w}\n"));
    }
    let cell = |row: &Value, side: &str, ks: &[String]| -> String {
        ks.iter()
            .map(|k| {
                row[side][k]
                    .as_f64()
                    .map_or("   -".into(), |f| format!("{:>4.0}", f * 100.0))
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let pct = |x: &Value| {
        x.as_f64()
            .map_or("   -".into(), |f| format!("{:>4.0}", f * 100.0))
    };
    let head = |ks: &[String]| {
        ks.iter()
            .map(|k| format!("{:>4}", if k == "check" { "x" } else { k.as_str() }))
            .collect::<Vec<_>>()
            .join(" ")
    };
    s.push_str(&format!(
        "{:<24} {:>5} {:>5} | OOP {} | IP  {} | EQR  OOP   IP\n",
        "class",
        "flops",
        "share",
        head(&ko),
        head(&ki)
    ));
    let mf = v["min_flops"].as_u64().unwrap_or(1);
    let line = |row: &Value| -> String {
        format!(
            "{:<24} {:>5} {:>4.0}% |     {} |     {} |     {} {}\n",
            row["class"].as_str().unwrap_or(""),
            row["flops"].as_u64().unwrap_or(0),
            row["share"].as_f64().unwrap_or(0.0) * 100.0,
            cell(row, "oop", &ko),
            cell(row, "ip", &ki),
            pct(&row["eqr"]["oop"]),
            pct(&row["eqr"]["ip"])
        )
    };
    s.push_str(&line(&v["overall"]));
    for row in v["classes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r.get("same_as").is_none())
        .filter(|r| r["flops"].as_u64().unwrap_or(0) >= mf)
    {
        s.push_str(&line(row));
    }
    let pats = v["patterns"].as_array().map_or(&[][..], |p| p.as_slice());
    if !pats.is_empty() {
        s.push_str("Patterns:\n");
        for p in pats.iter().take(10) {
            s.push_str(&format!("  {}\n", p["text"].as_str().unwrap_or("")));
        }
    }
    if v["cancelled"] == true {
        s.push_str("(stopped before its end)\n");
    }
    s.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(flop: &str) -> Value {
        crate::postflop::texture(&crate::postflop::board_arg(flop).unwrap())
    }

    fn names(flop: &str) -> Vec<String> {
        flop_classes(&tex(flop)).into_iter().map(|c| c.0).collect()
    }

    #[test]
    fn flop_classes_name_the_textures() {
        assert_eq!(
            names("AcTd6h"),
            [
                "A-high",
                "unpaired",
                "rainbow",
                "disconnected",
                "A-high rainbow",
                "A-high disconnected",
                "rainbow disconnected"
            ]
        );
        assert_eq!(
            names("8c5c4d"),
            [
                "low",
                "unpaired",
                "two-tone",
                "connected",
                "low two-tone",
                "low connected",
                "two-tone connected"
            ]
        );
        assert_eq!(
            names("9c5d5h"),
            ["low", "paired", "rainbow", "low rainbow", "paired rainbow"]
        );
        assert_eq!(
            names("Kc9c5c"),
            [
                "K-high",
                "unpaired",
                "monotone",
                "disconnected",
                "K-high monotone",
                "K-high disconnected",
                "monotone disconnected"
            ]
        );
        assert_eq!(
            names("5c5d5h"),
            ["low", "trips", "rainbow", "low rainbow", "trips rainbow"]
        );
        // The wheel: A-5-4 is connected (the ace plays low).
        assert!(names("Ac5d4h").contains(&"connected".to_string()));
    }

    #[test]
    fn keys_sort_and_name() {
        let mut k = vec![
            "allin".to_string(),
            "b75".into(),
            "check".into(),
            "b33".into(),
            "r55".into(),
        ];
        k.sort_by_key(|x| key_order(x));
        assert_eq!(k, ["check", "b33", "b75", "r55", "allin"]);
        assert_eq!(short_key("bet 33"), "b33");
        assert_eq!(short_key("raise 55"), "r55");
        assert_eq!(short_key("allin"), "allin");
        assert!(
            is_aggressive("b33")
                && is_aggressive("allin")
                && !is_aggressive("bet")
                && !is_aggressive("call")
        );
        assert_eq!(
            default_line(&json!({"ip": {"check": 0.5, "b33": 0.3, "b75": 0.2, "bet": 0.5}})),
            "check, bet 33, call"
        );
        assert_eq!(
            default_line(&json!({"ip": {"check": 1.0, "b33": 0.0}})),
            "check, check"
        );
    }

    fn point(flop: &str, class: &str, f_bet: f64, w: f64, ev: f64, eq: f64, eqr: f64) -> Point {
        let v = Vals {
            ev,
            eq,
            eqr: Some(eqr),
            pot: 10.0,
        };
        Point {
            flop: flop.into(),
            classes: vec![(class.into(), "card")],
            sides: [
                Some((
                    vec![("check".into(), 1.0 - f_bet), ("b50".into(), f_bet)],
                    w,
                )),
                None,
            ],
            vals: Some(([v, v], w)),
        }
    }

    #[test]
    fn aggregation_weights_and_eqr_is_a_ratio_of_sums() {
        let pts = vec![
            point("A", "x", 0.2, 1.0, 4.0, 0.5, 0.8),
            point("B", "x", 0.8, 3.0, 2.0, 0.25, 0.8),
            point("C", "y", 0.5, 2.0, 6.0, 0.6, 1.0),
        ];
        let (all, rows, keys) = aggregate(&pts, &CARD_KINDS);
        assert_eq!(keys[0], ["check", "b50"]);
        let x = rows.iter().find(|r| r["class"] == "x").unwrap();
        // (0.2 x 1 + 0.8 x 3) / 4
        assert_eq!(x["oop"]["b50"], json!(0.65));
        assert_eq!(x["oop"]["bet"], json!(0.65));
        assert_eq!(x["share"], r4(4.0 / 6.0));
        // EQR: (1 x 0.5 x 10 x 0.8 + 3 x 0.25 x 10 x 0.8) / (1 x 0.5 x 10 + 3 x 0.25 x 10) = 0.8
        assert_eq!(x["eqr"]["oop"], json!(0.8));
        assert_eq!(x["eq"]["oop"], json!((0.5 + 0.75) / 4.0));
        assert!(x["ip"].is_null());
        assert_eq!(all["flops"], 3);
        let eqr_all = (0.5 * 0.8 + 3.0 * 0.25 * 0.8 + 2.0 * 0.6 * 1.0) / (0.5 + 0.75 + 1.2);
        assert_eq!(all["eqr"]["oop"], r4(eqr_all));
    }

    #[test]
    fn normalise_counts_each_flop_by_its_weight() {
        let mut pts = vec![
            point("A", "x", 0.0, 2.0, 0.0, 0.5, 1.0),
            point("A", "y", 0.0, 6.0, 0.0, 0.5, 1.0),
        ];
        normalise(&mut pts, 10.0);
        let w: Vec<f64> = pts.iter().map(|p| p.sides[0].as_ref().unwrap().1).collect();
        assert_eq!(w, [5.0, 15.0]);
        assert_eq!(pts[1].vals.as_ref().unwrap().1, 15.0);
    }

    #[test]
    fn patterns_pick_the_extremes() {
        let pts = vec![
            point("A", "p", 0.9, 1.0, 1.0, 0.5, 1.0),
            point("B", "p", 0.9, 1.0, 1.0, 0.5, 1.0),
            point("C", "q", 0.1, 1.0, 1.0, 0.5, 1.0),
            point("D", "q", 0.1, 1.0, 1.0, 0.5, 1.0),
            point("E", "r", 0.5, 1.0, 1.0, 0.5, 1.0),
        ];
        let (all, rows, keys) = aggregate(&pts, &CARD_KINDS);
        let d = ["first".to_string(), "reply".to_string()];
        let p = patterns(&all, &rows, &keys, 2, "turn cards", &d);
        assert!(!p.is_empty());
        let top = &p[0];
        assert!(top["class"] == "p" || top["class"] == "q", "{top}");
        assert!(
            p.iter().all(|x| x["class"] != "r"),
            "a class with one flop is left out"
        );
        let t = p
            .iter()
            .find(|x| x["class"] == "p" && x["action"] == "b50")
            .unwrap();
        assert_eq!(
            t["text"],
            "OOP bets b50 90% of the time on p turn cards (50% on all turn cards; 2 flops)"
        );
    }

    #[test]
    fn a_class_with_the_same_points_says_so() {
        let mut pts = vec![
            point("A", "x", 0.2, 1.0, 1.0, 0.5, 1.0),
            point("B", "y", 0.6, 1.0, 1.0, 0.5, 1.0),
        ];
        pts[0].classes.push(("z".into(), "card"));
        pts[1].classes.push(("w".into(), "card"));
        pts[0].classes.push(("w".into(), "card"));
        let (_, rows, _) = aggregate(&pts, &CARD_KINDS);
        let row = |c: &str| rows.iter().find(|r| r["class"] == c).unwrap().clone();
        assert_eq!(row("z")["same_as"], "x");
        assert_eq!(row("w")["same_as"], "all");
        assert!(row("x").get("same_as").is_none());
    }

    #[test]
    fn spread_keeps_the_ends_apart() {
        assert_eq!(spread(&[1, 2, 3, 4, 5, 6], Some(3)), [1, 3, 5]);
        assert_eq!(spread(&[1, 2], Some(3)), [1, 2]);
        assert_eq!(spread(&[1, 2, 3], None), [1, 2, 3]);
    }
}
