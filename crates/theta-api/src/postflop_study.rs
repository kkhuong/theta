//! Study tools on solved heads-up postflop spots (GTO Wizard / PioSOLVER style), built on the
//! public reports of `postflop_node` and `postflop_solve` (no access to the engine itself):
//!
//! - `hand_categories`: every combo's made hand and draws on a board (theta-preflop's
//!   `categories`), and a range's breakdown by category;
//! - `postflop_study`: at a node, both players' equity distribution (the "equity graph": equity
//!   against the share of the range, with the EV of each hand), equity buckets and hand
//!   categories with how often the player to act takes each action in them, range and nut
//!   advantage, and a few sentences that say what the node is about;
//! - `postflop_quiz`: deal a hand from the range of the player to act and grade a chosen action
//!   against the solver's mix and EVs;
//! - `postflop_report`: an aggregate report over a set of flops (Pio's aggregate report, GTO
//!   Wizard's flop reports): solve each flop with a small tree and low accuracy, then the
//!   first actions' frequencies by flop texture. A job with progress; results are cached in
//!   memory for the server's life.

use crate::control::{self, Control};
use crate::Output;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use theta_preflop::categories::{self, Category, DRAWS, DRAW_LABELS, GROUPS, MADE, MADE_LABELS};

const N: usize = 1326;
const RANKS: &str = "23456789TJQKA";
const SUITS: &str = "cdhs";

// ---------------------------------------------------------------- helpers

/// A card from its rank and suit characters, either case (theta-cards' rank and suit readers).
pub(crate) fn card_index(r: char, s: char) -> Option<u8> {
    use theta_preflop::cards::{rank_index, suit_index};
    Some(rank_index(r)? * 4 + suit_index(s.to_ascii_lowercase())?)
}

/// Cards of a board text ("Kh7d2c", "Kh 7d 2c").
pub(crate) fn board_arg(text: &str) -> Result<Vec<u8>, String> {
    let c: Vec<char> = text.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
    if c.len() % 2 != 0 || !(6..=10).contains(&c.len()) {
        return Err(format!("a board has 3 to 5 cards: \"{text}\""));
    }
    let mut out = Vec::new();
    for p in c.chunks(2) {
        let card = card_index(p[0], p[1]).ok_or_else(|| format!("not a card: \"{}{}\"", p[0], p[1]))?;
        if out.contains(&card) {
            return Err(format!("{}{} twice on the board", p[0], p[1]));
        }
        out.push(card);
    }
    Ok(out)
}

fn card_name(c: u8) -> String {
    let r = RANKS.as_bytes()[(c / 4) as usize] as char;
    let s = SUITS.as_bytes()[(c % 4) as usize] as char;
    format!("{r}{s}")
}

/// Pio's name of combo i ("AsAh": higher card first).
fn combo_name(i: usize) -> String {
    let t = theta_preflop::hands::combos();
    format!("{}{}", card_name(t.high[i]), card_name(t.low[i]))
}

fn combo_of_name(name: &str) -> Option<usize> {
    let c: Vec<char> = name.chars().collect();
    if c.len() != 4 {
        return None;
    }
    let (a, b) = (card_index(c[0], c[1])?, card_index(c[2], c[3])?);
    (a != b).then(|| theta_preflop::hands::combo_index(a, b))
}

/// Hand class name of a combo ("AKs").
fn class_name(i: usize) -> String {
    theta_preflop::hands::class_name(theta_preflop::hands::combos().class[i] as usize)
}

fn f64s(v: &Value) -> Option<Vec<f64>> {
    let a = v.as_array()?;
    Some(a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect())
}

fn round(x: f64, d: i32) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    let m = 10f64.powi(d);
    json!((x * m).round() / m)
}

/// A range text as 1326 weights: combos ("AhKh:0.5,...") or HRC/Pio class notation.
fn range_weights(text: &str) -> Result<Vec<f64>, String> {
    let explicit = text.split(',').any(|t| {
        let h = t.trim().split(':').next().unwrap_or("");
        h.len() == 4 && combo_of_name(h).is_some()
    });
    if explicit {
        if let Some(w) = theta_preflop::range::parse_combo_range_checked(text)? {
            // A mix of combos and classes: the class parts on top.
            if let Some(r) = theta_preflop::range::parse_range(text) {
                let t = theta_preflop::hands::combos();
                let mut w = w;
                for i in 0..N {
                    if w[i] == 0.0 {
                        w[i] = r[t.class[i] as usize] as f64;
                    }
                }
                return Ok(w);
            }
            return Ok(w);
        }
    }
    let r = theta_preflop::range::parse_range(text).ok_or_else(|| format!("not a range: \"{text}\""))?;
    let t = theta_preflop::hands::combos();
    Ok((0..N).map(|i| r[t.class[i] as usize] as f64).collect())
}

/// Aggregates of a set of combos: weight, mean equity, mean EV, and the strategy (when given).
#[derive(Clone)]
struct Acc {
    w: f64,
    eq: f64,
    eq_w: f64,
    ev: f64,
    ev_w: f64,
    strat: Vec<f64>,
}

impl Acc {
    fn new(actions: usize) -> Self {
        Acc { w: 0.0, eq: 0.0, eq_w: 0.0, ev: 0.0, ev_w: 0.0, strat: vec![0.0; actions] }
    }
    fn add(&mut self, w: f64, eq: f64, ev: f64, strat: Option<&[f64]>) {
        self.w += w;
        if eq.is_finite() {
            self.eq += w * eq;
            self.eq_w += w;
        }
        if ev.is_finite() {
            self.ev += w * ev;
            self.ev_w += w;
        }
        if let Some(s) = strat {
            for (k, x) in s.iter().enumerate() {
                if x.is_finite() && k < self.strat.len() {
                    self.strat[k] += w * x;
                }
            }
        }
    }
    fn json(&self, total: f64, with_strategy: bool) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("combos".into(), round(self.w, 2));
        m.insert("share".into(), round(if total > 0.0 { self.w / total } else { 0.0 }, 4));
        m.insert("equity".into(), if self.eq_w > 0.0 { round(self.eq / self.eq_w, 4) } else { Value::Null });
        m.insert("ev".into(), if self.ev_w > 0.0 { round(self.ev / self.ev_w, 3) } else { Value::Null });
        if with_strategy {
            m.insert(
                "strategy".into(),
                if self.w > 0.0 { json!(self.strat.iter().map(|x| round(x / self.w, 4)).collect::<Vec<_>>()) } else { Value::Null },
            );
        }
        m
    }
}

// ---------------------------------------------------------------- hand_categories

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CategoriesArgs {
    board: String,
    #[serde(default)]
    range: Option<String>,
    #[serde(default)]
    combos: bool,
}

pub(crate) fn categories_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["board"],
        "properties": {
            "board": {"type": "string", "description": "3 to 5 cards, e.g. \"Kh7d2c\"."},
            "range": {"type": "string", "description": "A range (HRC or Pio notation, or combos \"AhKh:0.5,...\"): its breakdown by category."},
            "combos": {"type": "boolean", "default": false, "description": "Also every combo not on the board, in Pio's 1326 order, with its made category and draws."},
        }
    })
}

fn legend() -> Value {
    json!({
        "made": MADE[..18].iter().zip(MADE_LABELS.iter()).map(|(n, l)| json!({"name": n, "label": l})).collect::<Vec<_>>(),
        "draws": DRAWS.iter().zip(DRAW_LABELS.iter()).map(|(n, l)| json!({"name": n, "label": l})).collect::<Vec<_>>(),
        "groups": GROUPS,
    })
}

pub(crate) fn hand_categories(args: &Value) -> Result<Output, String> {
    let a: CategoriesArgs = crate::parse(args)?;
    let board = board_arg(&a.board)?;
    let cats = categories::categorise_all(&board);
    let mut out = json!({"board": board.iter().map(|&c| card_name(c)).collect::<String>(), "legend": legend()});
    let mut text = String::new();
    if a.combos {
        out["combos"] = json!(cats
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.map(|c| json!({"hand": combo_name(i), "made": c.made_name(), "draws": c.draw_names()})))
            .collect::<Vec<_>>());
    }
    if let Some(r) = &a.range {
        let w = range_weights(r)?;
        let b = breakdown(&cats, &w, None, None, None, 0);
        text.push_str(&format!("{} on {}\n", r, out["board"].as_str().unwrap_or("")));
        for row in b["made"].as_array().into_iter().flatten().chain(b["draws"].as_array().into_iter().flatten()) {
            text.push_str(&format!("  {:<28} {:>7.1} combos {:>6.1}%\n", row["label"].as_str().unwrap_or(""), row["combos"].as_f64().unwrap_or(0.0), row["share"].as_f64().unwrap_or(0.0) * 100.0));
        }
        out["range"] = b;
    } else {
        text = format!("{} combos categorised on {}", cats.iter().filter(|c| c.is_some()).count(), out["board"].as_str().unwrap_or(""));
    }
    Ok(Output { json: out, text })
}

/// Breakdown of a range by made category, draw and coarse group (the categories with weight).
fn breakdown(
    cats: &[Option<Category>],
    w: &[f64],
    eq: Option<&[f64]>,
    ev: Option<&[f64]>,
    strat: Option<&[Vec<f64>]>,
    actions: usize,
) -> Value {
    let mut made = vec![Acc::new(actions); MADE.len()];
    let mut draws = vec![Acc::new(actions); DRAWS.len()];
    let mut groups = vec![Acc::new(actions); GROUPS.len()];
    let mut total = 0.0;
    for i in 0..N {
        let Some(c) = cats[i] else { continue };
        if !(w[i] > 0.0) {
            continue;
        }
        total += w[i];
        let e = eq.map_or(f64::NAN, |x| x[i]);
        let v = ev.map_or(f64::NAN, |x| x[i]);
        let s: Option<Vec<f64>> = strat.map(|s| s.iter().map(|row| row[i]).collect());
        made[c.made as usize].add(w[i], e, v, s.as_deref());
        groups[c.group()].add(w[i], e, v, s.as_deref());
        for (k, d) in draws.iter_mut().enumerate() {
            if c.draws & (1 << k) != 0 {
                d.add(w[i], e, v, s.as_deref());
            }
        }
    }
    let rows = |accs: &[Acc], names: &[&str], labels: &[&str], keep_empty: bool| -> Vec<Value> {
        accs.iter()
            .enumerate()
            .filter(|(_, a)| keep_empty || a.w > 0.0)
            .map(|(k, a)| {
                let mut m = a.json(total, strat.is_some());
                m.insert("name".into(), json!(names[k]));
                m.insert("label".into(), json!(labels[k]));
                Value::Object(m)
            })
            .collect()
    };
    json!({
        "combos": round(total, 2),
        "made": rows(&made[..18], &MADE[..18], &MADE_LABELS[..18], false),
        "draws": rows(&draws, &DRAWS, &DRAW_LABELS, false),
        "groups": rows(&groups, &GROUPS, &GROUPS, true),
    })
}

// ---------------------------------------------------------------- postflop_study

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StudyArgs {
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    file: Option<String>,
    line: String,
    #[serde(default)]
    buckets: Option<Vec<f64>>,
    #[serde(default)]
    nut_equity: Option<f64>,
    #[serde(default = "yes")]
    curve: bool,
}

fn yes() -> bool {
    true
}

pub(crate) fn study_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["line"],
        "properties": {
            "handle": {"type": "string", "description": "A spot solved by postflop_solve (or loaded)."},
            "file": {"type": "string", "description": "Instead of handle: a saved .cfr file."},
            "line": {"type": "string", "description": "The node, as postflop_node takes it (\"\" the root, \"check, bet 33\", or a Pio path)."},
            "buckets": {"type": "array", "items": {"type": "number"}, "description": "Equity thresholds of the buckets, high to low (default [0.75, 0.5, 0.25]: strong, good, weak, trash)."},
            "nut_equity": {"type": "number", "default": 0.9, "description": "Equity from which a hand counts as nutted for the nut advantage."},
            "curve": {"type": "boolean", "default": true, "description": "Include the equity graph's points (every combo, sorted by equity)."},
        }
    })
}

struct Side {
    range: Vec<f64>,
    eq: Vec<f64>,
    ev: Vec<f64>,
}

fn side_of(p: &Value) -> Side {
    let range = f64s(&p["range"]).filter(|r| r.len() == N).unwrap_or_else(|| vec![0.0; N]);
    let eq = f64s(&p["hand_equity"]).filter(|r| r.len() == N).unwrap_or_else(|| vec![f64::NAN; N]);
    let ev = f64s(&p["hand_ev"]).filter(|r| r.len() == N).unwrap_or_else(|| vec![f64::NAN; N]);
    Side { range, eq, ev }
}

fn bucket_names(th: &[f64]) -> Vec<(String, f64, f64)> {
    let pct = |x: f64| format!("{:.0}%", x * 100.0);
    let mut out = Vec::new();
    let mut hi = 1.0f64;
    for (k, &t) in th.iter().enumerate() {
        let name = match (th.len(), k) {
            (3, 0) => "Strong",
            (3, 1) => "Good",
            (3, 2) => "Weak",
            _ => "",
        };
        let label = if k == 0 { format!("{} ≥ {}", if name.is_empty() { "Equity" } else { name }, pct(t)) } else { format!("{} {}–{}", if name.is_empty() { "Equity" } else { name }, pct(t), pct(hi)) };
        out.push((label, t, hi));
        hi = t;
    }
    out.push((format!("{} < {}", if th.len() == 3 { "Trash" } else { "Equity" }, pct(hi)), 0.0, hi));
    out
}

/// Everything study needs from `postflop_node` (with every hand).
pub(crate) struct NodeData {
    pub node: Value,
    pub board: Vec<u8>,
    /// Per action: 1326 frequencies of the player to act (decision nodes).
    pub strategy: Vec<Vec<f64>>,
    /// Per action: 1326 EVs after the action.
    pub action_ev: Vec<Vec<f64>>,
}

pub(crate) fn node_data(handle: &Option<String>, file: &Option<String>, line: &str) -> Result<NodeData, String> {
    let mut args = json!({"line": line, "hands": true});
    if let Some(h) = handle {
        args["handle"] = json!(h);
    }
    if let Some(f) = file {
        args["file"] = json!(f);
    }
    let node = crate::postflop::node(&args)?.json;
    if node["type"] == "end" {
        return Err("the hand ends at this node: pick a decision or a card".into());
    }
    let board = board_arg(node["board"].as_str().unwrap_or(""))?;
    let nact = node["actions"].as_array().map_or(0, |a| a.len());
    let mut strategy = vec![vec![0.0; N]; nact];
    let mut action_ev = vec![vec![f64::NAN; N]; nact];
    for x in node["hands"].as_array().into_iter().flatten() {
        let Some(i) = x["hand"].as_str().and_then(combo_of_name) else { continue };
        for k in 0..nact {
            strategy[k][i] = x["strategy"][k].as_f64().unwrap_or(0.0);
            action_ev[k][i] = x["action_ev"][k].as_f64().unwrap_or(f64::NAN);
        }
    }
    Ok(NodeData { node, board, strategy, action_ev })
}

fn is_aggressive(a: &Value) -> bool {
    matches!(a["action"].as_str(), Some("bet" | "raise"))
}

pub(crate) fn study(args: &Value) -> Result<Output, String> {
    let a: StudyArgs = crate::parse(args)?;
    if a.handle.is_none() && a.file.is_none() {
        return Err("postflop_study needs handle or file".into());
    }
    let mut th = a.buckets.clone().unwrap_or_else(|| vec![0.75, 0.5, 0.25]);
    th.retain(|x| x.is_finite() && *x > 0.0 && *x < 1.0);
    th.sort_by(|x, y| y.partial_cmp(x).unwrap());
    th.dedup();
    let nut = a.nut_equity.unwrap_or(0.9);
    let d = node_data(&a.handle, &a.file, &a.line)?;
    let n = &d.node;
    let cats = categories::categorise_all(&d.board);
    let decision = n["type"] == "decision";
    let actor = if decision { if n["player"] == "OOP" { Some(0) } else { Some(1) } } else { None };
    let actions: Vec<Value> = n["actions"].as_array().cloned().unwrap_or_default();
    let nact = actions.len();
    let sides = [side_of(&n["players"]["oop"]), side_of(&n["players"]["ip"])];
    let buckets = bucket_names(&th);

    let mut players = Map::new();
    let mut summary_eq = [f64::NAN; 2];
    let mut nut_share = [0.0; 2];
    let mut strong_share = [0.0; 2];
    for (who, s) in sides.iter().enumerate() {
        let mine = actor == Some(who);
        let strat = mine.then_some(&d.strategy[..]);
        let total: f64 = (0..N).filter(|&i| cats[i].is_some()).map(|i| s.range[i]).sum();
        let mut all = Acc::new(nact);
        let mut bucket_acc = vec![Acc::new(nact); buckets.len()];
        let mut points: Vec<(usize, f64, f64, f64)> = Vec::new(); // combo, weight, equity, ev
        for i in 0..N {
            if cats[i].is_none() || !(s.range[i] > 0.0) {
                continue;
            }
            let st: Option<Vec<f64>> = strat.map(|r| r.iter().map(|row| row[i]).collect());
            all.add(s.range[i], s.eq[i], s.ev[i], st.as_deref());
            if s.eq[i].is_finite() {
                let b = buckets.iter().position(|(_, lo, _)| s.eq[i] >= *lo).unwrap_or(buckets.len() - 1);
                bucket_acc[b].add(s.range[i], s.eq[i], s.ev[i], st.as_deref());
                if s.eq[i] >= nut {
                    nut_share[who] += s.range[i];
                }
                if s.eq[i] >= th.first().copied().unwrap_or(0.75) {
                    strong_share[who] += s.range[i];
                }
            }
            points.push((i, s.range[i], s.eq[i], s.ev[i]));
        }
        if total > 0.0 {
            nut_share[who] /= total;
            strong_share[who] /= total;
        }
        summary_eq[who] = if all.eq_w > 0.0 { all.eq / all.eq_w } else { f64::NAN };
        let mut p = all.json(total, mine);
        p.insert("nut_share".into(), round(nut_share[who], 4));
        p.insert(
            "buckets".into(),
            json!(bucket_acc
                .iter()
                .zip(&buckets)
                .map(|(acc, (label, lo, hi))| {
                    let mut m = acc.json(total, mine);
                    m.insert("name".into(), json!(label));
                    m.insert("lo".into(), json!(lo));
                    m.insert("hi".into(), json!(hi));
                    Value::Object(m)
                })
                .collect::<Vec<_>>()),
        );
        p.insert("categories".into(), breakdown(&cats, &s.range, Some(&s.eq), Some(&s.ev), strat, nact));
        if a.curve {
            points.sort_by(|x, y| y.2.partial_cmp(&x.2).unwrap_or(std::cmp::Ordering::Equal));
            let mut cum = 0.0;
            let curve: Vec<Value> = points
                .iter()
                .map(|&(i, w, e, v)| {
                    let x = if total > 0.0 { (cum + w / 2.0) / total } else { 0.0 };
                    cum += w;
                    let c = cats[i].unwrap();
                    json!({"hand": combo_name(i), "class": class_name(i), "weight": round(w, 4), "x": round(x, 5),
                           "equity": round(e, 4), "ev": round(v, 3), "made": c.made_name(), "draws": c.draw_names()})
                })
                .collect();
            p.insert("curve".into(), json!(curve));
        }
        players.insert(if who == 0 { "oop".into() } else { "ip".into() }, Value::Object(p));
    }

    let names = ["OOP", "IP"];
    let mut sentences: Vec<String> = Vec::new();
    if summary_eq.iter().all(|x| x.is_finite()) {
        let (lead, diff) = if summary_eq[0] >= summary_eq[1] { (0, summary_eq[0] - summary_eq[1]) } else { (1, summary_eq[1] - summary_eq[0]) };
        if diff < 0.02 {
            sentences.push(format!("The equities are close: OOP {:.1}%, IP {:.1}%.", summary_eq[0] * 100.0, summary_eq[1] * 100.0));
        } else {
            sentences.push(format!(
                "{} has the range advantage: {:.1}% equity against {:.1}%.",
                names[lead],
                summary_eq[lead] * 100.0,
                summary_eq[1 - lead] * 100.0
            ));
        }
        let (nl, nd) = if nut_share[0] >= nut_share[1] { (0, nut_share[0] - nut_share[1]) } else { (1, nut_share[1] - nut_share[0]) };
        if nd >= 0.02 {
            sentences.push(format!(
                "{} has the nut advantage: {:.1}% of their range has {:.0}%+ equity, against {:.1}%.",
                names[nl],
                nut_share[nl] * 100.0,
                nut * 100.0,
                nut_share[1 - nl] * 100.0
            ));
        } else {
            sentences.push(format!("Neither player has a nut advantage ({:.1}% and {:.1}% of the ranges at {:.0}%+ equity).", nut_share[0] * 100.0, nut_share[1] * 100.0, nut * 100.0));
        }
    }
    if let Some(p) = actor {
        let s = &sides[p];
        let total: f64 = (0..N).filter(|&i| cats[i].is_some()).map(|i| s.range[i]).sum();
        let freq = |k: usize| -> f64 { (0..N).filter(|&i| cats[i].is_some()).map(|i| s.range[i] * d.strategy[k][i]).sum::<f64>() / total.max(1e-12) };
        let parts: Vec<String> = actions.iter().enumerate().filter(|(k, _)| freq(*k) >= 0.005).map(|(k, x)| format!("{} {:.0}%", x["label"].as_str().unwrap_or("?"), freq(k) * 100.0)).collect();
        sentences.push(format!("{} plays: {}.", names[p], parts.join(", ")));
        let aggr: Vec<usize> = (0..nact).filter(|&k| is_aggressive(&actions[k])).collect();
        if !aggr.is_empty() {
            let pl = &players[if p == 0 { "oop" } else { "ip" }];
            let bet_in = |row: &Value| -> f64 { aggr.iter().map(|&k| row["strategy"][k].as_f64().unwrap_or(0.0)).sum() };
            let bk = pl["buckets"].as_array().cloned().unwrap_or_default();
            if bk.len() >= 3 {
                let first = bet_in(&bk[0]);
                let last = bet_in(&bk[bk.len() - 1]);
                let middle: Vec<f64> = bk[1..bk.len() - 1].iter().filter(|b| b["combos"].as_f64().unwrap_or(0.0) > 0.0).map(bet_in).collect();
                let mid = middle.iter().copied().fold(f64::INFINITY, f64::min);
                let verb = if actions.iter().any(|a| a["action"] == "raise") { "raises" } else { "bets" };
                if mid.is_finite() && last > mid + 0.1 && first > mid + 0.1 {
                    sentences.push(format!(
                        "Polarised: {} {verb} {:.0}% of its strongest hands and {:.0}% of its weakest, the middle only {:.0}%.",
                        names[p], first * 100.0, last * 100.0, mid * 100.0
                    ));
                } else if first > last + 0.1 {
                    sentences.push(format!("Linear: {} {verb} more the stronger the hand ({:.0}% of the strongest, {:.0}% of the weakest).", names[p], first * 100.0, last * 100.0));
                } else if (first - last).abs() <= 0.1 && first > 0.6 {
                    sentences.push(format!("A range bet: {} {verb} most of its range whatever the hand ({:.0}%).", names[p], freq_sum(&aggr, &freq) * 100.0));
                }
            }
            // The categories that bet most and least (with at least 3% of the range).
            let made = pl["categories"]["made"].as_array().cloned().unwrap_or_default();
            let mut rows: Vec<(String, f64)> = made.iter().filter(|r| r["share"].as_f64().unwrap_or(0.0) >= 0.03).map(|r| (r["label"].as_str().unwrap_or("").to_string(), bet_in(r))).collect();
            rows.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap());
            if rows.len() >= 2 {
                let top: Vec<String> = rows.iter().take(2).map(|(l, f)| format!("{} {:.0}%", l.to_lowercase(), f * 100.0)).collect();
                let low: Vec<String> = rows.iter().rev().take(2).map(|(l, f)| format!("{} {:.0}%", l.to_lowercase(), f * 100.0)).collect();
                sentences.push(format!("Most aggressive with {}; least with {}.", top.join(", "), low.join(", ")));
            }
            let draws = pl["categories"]["draws"].as_array().cloned().unwrap_or_default();
            if let Some(fd) = draws.iter().find(|r| r["name"] == "flush_draw" && r["share"].as_f64().unwrap_or(0.0) >= 0.02) {
                sentences.push(format!("Flush draws ({:.0}% of the range) are aggressive {:.0}% of the time.", fd["share"].as_f64().unwrap_or(0.0) * 100.0, bet_in(fd) * 100.0));
            }
        }
    }

    let mut out = json!({
        "handle": n["handle"], "path": n["path"], "line": n["line"], "type": n["type"], "board": n["board"],
        "player": if decision { n["player"].clone() } else { Value::Null },
        "pot": n["pot"], "ev_units": n["ev_units"],
        "actions": actions.iter().map(|x| json!({"label": x["label"], "token": x["token"], "action": x["action"], "frequency": x["frequency"], "ev": x["ev"]})).collect::<Vec<_>>(),
        "buckets": buckets.iter().map(|(l, lo, hi)| json!({"name": l, "lo": lo, "hi": hi})).collect::<Vec<_>>(),
        "players": players,
        "advantage": {
            "equity": {"oop": round(summary_eq[0], 4), "ip": round(summary_eq[1], 4)},
            "nut_share": {"oop": round(nut_share[0], 4), "ip": round(nut_share[1], 4)},
            "strong_share": {"oop": round(strong_share[0], 4), "ip": round(strong_share[1], 4)},
            "nut_equity": nut,
        },
        "legend": legend(),
        "summary": sentences,
    });
    if !a.curve {
        out.as_object_mut().unwrap().remove("curve");
    }
    let text = sentences_text(&out);
    Ok(Output { json: out, text })
}

fn freq_sum(aggr: &[usize], freq: &dyn Fn(usize) -> f64) -> f64 {
    aggr.iter().map(|&k| freq(k)).sum()
}

fn sentences_text(out: &Value) -> String {
    let mut s = format!("{} {}\n", out["board"].as_str().unwrap_or(""), out["path"].as_str().unwrap_or(""));
    for line in out["summary"].as_array().into_iter().flatten() {
        s.push_str(&format!("- {}\n", line.as_str().unwrap_or("")));
    }
    for who in ["oop", "ip"] {
        let p = &out["players"][who];
        s.push_str(&format!("{} buckets:", who.to_uppercase()));
        for b in p["buckets"].as_array().into_iter().flatten() {
            s.push_str(&format!("  {} {:.1}%", b["name"].as_str().unwrap_or(""), b["share"].as_f64().unwrap_or(0.0) * 100.0));
        }
        s.push('\n');
    }
    s
}

// ---------------------------------------------------------------- postflop_quiz

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QuizArgs {
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    file: Option<String>,
    line: String,
    #[serde(default)]
    hand: Option<String>,
    #[serde(default)]
    action: Option<Value>,
    #[serde(default)]
    seed: Option<u64>,
}

pub(crate) fn quiz_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["line"],
        "properties": {
            "handle": {"type": "string"},
            "file": {"type": "string", "description": "Instead of handle: a saved .cfr file."},
            "line": {"type": "string", "description": "A decision node, as postflop_node takes it."},
            "hand": {"type": "string", "description": "The hand to play (\"AhKh\"); default: one dealt at random from the range of the player to act, by its weight."},
            "action": {"description": "The action chosen: its index in postflop_node's order, its label (\"Check\", \"Bet 2 (33%)\") or token (\"c\", \"b6\"). Without it the hand is only dealt."},
            "seed": {"type": "integer", "description": "Seed of the deal (repeatable)."},
        }
    })
}

/// Grades a choice: the frequency the solver gives it, the EV loss against the best action,
/// and a verdict ("best": an action with the top EV played 5%+, or any action played 50%+;
/// "good" (played 25%+), "ok" (5-25%), "close" (rare but costs < 1% of the pot), "mistake").
fn grade(strategy: &[f64], evs: &[f64], chosen: usize, pot: f64) -> Value {
    let best = (0..evs.len()).filter(|&k| evs[k].is_finite()).max_by(|&x, &y| evs[x].partial_cmp(&evs[y]).unwrap()).unwrap_or(0);
    let mix_ev: f64 = strategy.iter().zip(evs).filter(|(_, e)| e.is_finite()).map(|(s, e)| s * e).sum();
    let loss = if evs[chosen].is_finite() && evs[best].is_finite() { (evs[best] - evs[chosen]).max(0.0) } else { 0.0 };
    let f = strategy[chosen];
    let top = loss <= 1e-9;
    let verdict = if top && f >= 0.05 || f >= 0.5 {
        "best"
    } else if f >= 0.25 {
        "good"
    } else if f >= 0.05 {
        "ok"
    } else if pot > 0.0 && loss < 0.01 * pot {
        "close"
    } else {
        "mistake"
    };
    json!({"chosen": chosen, "frequency": round(f, 4), "best": best, "ev_loss": round(loss, 3),
           "ev_loss_pct_pot": if pot > 0.0 { round(loss / pot * 100.0, 2) } else { Value::Null },
           "mix_ev": round(mix_ev, 3), "verdict": verdict})
}

fn action_index(actions: &[Value], v: &Value) -> Result<usize, String> {
    if let Some(i) = v.as_u64() {
        return if (i as usize) < actions.len() { Ok(i as usize) } else { Err(format!("action {i}: the node has {} actions", actions.len())) };
    }
    let s = v.as_str().ok_or("action: an index, a label or a token")?.trim().to_lowercase();
    actions
        .iter()
        .position(|a| a["label"].as_str().is_some_and(|l| l.to_lowercase() == s) || a["token"].as_str().is_some_and(|t| t.to_lowercase() == s))
        .or_else(|| actions.iter().position(|a| a["action"].as_str() == Some(s.as_str())))
        .ok_or_else(|| format!("no action \"{s}\" here; the actions: {}", actions.iter().filter_map(|a| a["label"].as_str()).collect::<Vec<_>>().join(", ")))
}

pub(crate) fn quiz(args: &Value) -> Result<Output, String> {
    let a: QuizArgs = crate::parse(args)?;
    let d = node_data(&a.handle, &a.file, &a.line)?;
    let n = &d.node;
    if n["type"] != "decision" {
        return Err("the quiz needs a decision node".into());
    }
    let p = if n["player"] == "OOP" { "oop" } else { "ip" };
    let side = side_of(&n["players"][p]);
    let board = d.board.iter().fold(0u64, |s, &c| s | 1u64 << c);
    let t = theta_preflop::hands::combos();
    let live: Vec<usize> = (0..N).filter(|&i| side.range[i] > 0.0 && t.cards[i] & board == 0).collect();
    if live.is_empty() {
        return Err("the player to act has no hands here".into());
    }
    let i = match &a.hand {
        Some(h) => {
            let i = combo_of_name(h.trim()).ok_or_else(|| format!("not a hand: \"{h}\""))?;
            if !live.contains(&i) {
                return Err(format!("{h} is not in the range of {} here", p.to_uppercase()));
            }
            i
        }
        None => {
            let mut x = a.seed.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7)) | 1;
            for _ in 0..4 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
            }
            let total: f64 = live.iter().map(|&i| side.range[i]).sum();
            let mut target = (x >> 11) as f64 / (1u64 << 53) as f64 * total;
            let mut pick = live[live.len() - 1];
            for &i in &live {
                target -= side.range[i];
                if target <= 0.0 {
                    pick = i;
                    break;
                }
            }
            pick
        }
    };
    let actions: Vec<Value> = n["actions"].as_array().cloned().unwrap_or_default();
    let cat = categories::categorise(&d.board, (t.high[i], t.low[i]));
    let mut out = json!({
        "handle": n["handle"], "path": n["path"], "board": n["board"], "player": n["player"], "pot": n["pot"],
        "hand": combo_name(i), "class": class_name(i), "made": cat.made_name(), "draws": cat.draw_names(),
        "equity": round(side.eq[i], 4),
        "actions": actions.iter().map(|x| x["label"].clone()).collect::<Vec<_>>(),
    });
    let mut text = format!("{} on {}: {} ({}). Actions: {}", n["player"].as_str().unwrap_or(""), n["board"].as_str().unwrap_or(""), combo_name(i), cat.made_name(), out["actions"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "));
    if let Some(v) = &a.action {
        let k = action_index(&actions, v)?;
        let strategy: Vec<f64> = d.strategy.iter().map(|r| r[i]).collect();
        let evs: Vec<f64> = d.action_ev.iter().map(|r| r[i]).collect();
        let g = grade(&strategy, &evs, k, n["pot"].as_f64().unwrap_or(0.0));
        text = format!(
            "{}\nYou: {} -> {} (solver plays it {:.0}%, EV loss {:.2}). Solver: {}",
            text,
            actions[k]["label"].as_str().unwrap_or(""),
            g["verdict"].as_str().unwrap_or(""),
            strategy[k] * 100.0,
            g["ev_loss"].as_f64().unwrap_or(0.0),
            actions.iter().enumerate().map(|(j, x)| format!("{} {:.0}% (EV {:.2})", x["label"].as_str().unwrap_or(""), strategy[j] * 100.0, evs[j])).collect::<Vec<_>>().join(", ")
        );
        out["strategy"] = json!(strategy.iter().map(|x| round(*x, 4)).collect::<Vec<_>>());
        out["action_ev"] = json!(evs.iter().map(|x| round(*x, 3)).collect::<Vec<_>>());
        out["grade"] = g;
    }
    Ok(Output { json: out, text })
}

// ---------------------------------------------------------------- postflop_report

/// 44 flops standing for all 22100 (weights: how many flops each stands for), by high card,
/// pairing, suits and connectedness (results/referee_bb_vs_co_20bb/flops44.json).
pub(crate) const FLOPS44: [(&str, u32); 44] = [
    ("AcTc6d", 1944), ("Kc9d5c", 1764), ("Qc8d6c", 1404), ("AcTd6h", 1296), ("Kc9d5h", 1176), ("Jc7c6d", 1080),
    ("8c5c4d", 1008), ("9c5c4d", 1008), ("Qc8d6h", 936), ("Tc7c2d", 792), ("Jc7d6h", 720), ("9c5d5h", 672),
    ("9c5c5d", 672), ("8c5d4h", 672), ("9c5d4h", 672), ("Tc7d2h", 528), ("Ac5c4d", 432), ("AcKdKh", 288),
    ("AcKcKd", 288), ("Ac5d4h", 288), ("KcQdQh", 264), ("KcQcQd", 264), ("AcTc6c", 264), ("QcJdJh", 240),
    ("QcJcJd", 240), ("Kc9c5c", 220), ("JcTdTh", 216), ("JcTcTd", 216), ("Jc9c8d", 216), ("KcJcTd", 216),
    ("QcTc9d", 216), ("Tc8c7d", 216), ("Tc9d9h", 192), ("Tc9c9d", 192), ("Qc8c6c", 180), ("Jc9d8h", 144),
    ("KcJdTh", 144), ("QcTd9h", 144), ("Tc8d7h", 144), ("Jc7c6c", 144), ("8c5c4c", 112), ("9c5c4c", 112),
    ("Tc7c2c", 112), ("5c5d5h", 52),
];

/// A quick set of 13 of them, one per common texture (weights from the 44).
const QUICK: [&str; 13] = ["AcTd6h", "AcTc6d", "Kc9d5h", "Qc8d6c", "Jc7d6h", "Tc7c2d", "8c5c4d", "9c5d5h", "AcKdKh", "Kc9c5c", "KcJdTh", "Tc8c7d", "Ac5d4h"];

/// Texture of a flop: high card, pairing, suits, connectedness.
pub(crate) fn texture(board: &[u8]) -> Value {
    let mut ranks: Vec<u8> = board.iter().map(|c| c / 4).collect();
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    let mut distinct = ranks.clone();
    distinct.dedup();
    let suits: std::collections::HashSet<u8> = board.iter().map(|c| c % 4).collect();
    let high = match ranks[0] {
        12 => "A",
        11 => "K",
        10 => "Q",
        9 => "J",
        8 => "T",
        _ => "9 or lower",
    };
    let pairing = match distinct.len() {
        1 => "trips",
        2 => "paired",
        _ => "unpaired",
    };
    let suit = match suits.len() {
        1 => "monotone",
        2 => "two-tone",
        _ => "rainbow",
    };
    // Connected: three distinct ranks within a five-rank window (a straight is possible), the
    // wheel counting the ace low.
    let mask = distinct.iter().fold(0u16, |m, &r| m | 1 << r) | if distinct.contains(&12) { 1 << 13 } else { 0 };
    let connected = distinct.len() == 3
        && (0..10).any(|lo| {
            let w: u16 = 0x1F << lo;
            // bit 13 stands for the ace low: shift so that A-low is below the 2.
            let m = ((mask & 0x1FFF) << 1) | (mask >> 13 & 1);
            (m & w).count_ones() == 3
        });
    json!({"high": high, "pairing": pairing, "suits": suit, "connected": connected})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportArgs {
    spot: Value,
    #[serde(default)]
    flops: Option<Value>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    estimate_only: bool,
    #[serde(default)]
    refresh: bool,
    #[serde(default)]
    threads: Option<u64>,
    /// Also explain the bets on every flop (`postflop_why` at OOP's first decision and IP's
    /// after a check), added up by kind of hand over the flops.
    #[serde(default)]
    why: bool,
    /// Use the shared report bet menu ([`STANDARD_SIZES`]) instead of the spot's bets.
    #[serde(default)]
    standard_sizes: bool,
    /// Against a player model (`crate::postflop::model::for_report`): {model, player, aggressor, trust, dir}.
    #[serde(default)]
    villain_model: Option<Value>,
}

/// The shared report bet menu ("Standard report sizes"): flop b33 and b75, turn and river b75, no
/// raises. Every report run with `standard_sizes` uses it, so reports of different spots compare.
pub(crate) fn standard_sizes() -> Value {
    json!({"flop": {"bet": "33,75", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}})
}

pub(crate) fn report_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["spot"],
        "properties": {
            "spot": {"type": "object", "description": "postflop_solve's arguments without board: pot, stack, oop_range, ip_range, bets, cap, accuracy (default 1.5 here), max_iterations (default 300 here), equity, rake ... Small trees and low accuracy keep a report quick."},
            "flops": {"description": "\"flops44\" (default: 44 flops weighted to stand for all 22100), \"quick\" (13 of them), \"flops1755\" (every strategically different flop, weighted), \"subsetN\" (N flops drawn from the 1755 in proportion to weight in texture order, e.g. \"subset47\", \"subset95\", \"subset184\": theta's own subsets), or a list of flops [\"Kh7d2c\", ...] (weight 1 each) or [[flop, weight], ...]."},
            "limit": {"type": "integer", "description": "Only the first N flops (the heaviest first for flops44)."},
            "estimate_only": {"type": "boolean", "default": false, "description": "Build the first flop's tree, time a few iterations, and estimate the whole report's time and memory."},
            "refresh": {"type": "boolean", "default": false, "description": "Solve again even if this report is in the cache (the server keeps reports in memory)."},
            "why": {"type": "boolean", "default": false, "description": "Also explain the bets (postflop_why) at OOP's first decision and IP's after a check on every flop, and add them up by kind of hand (made hand or draw) over the flops (why.oop, why.ip_after_check): each kind's share, how often it bets and what the bet gains per betting combo (value, bluff, denial, draw and the costs). A flop where the player checks or bets under 5 % is left out (its split would be guesses). Adds a split per flop (seconds on a small tree)."},
            "threads": {"type": "integer", "description": "Threads for each solve (0 = all)."},
            "villain_model": {"type": "object", "additionalProperties": false, "required": ["model"],
                              "description": "Against a player model: on every flop the model's postflop tendencies are locked onto one player (postflop_play_as_model) and the spot is solved again, so the report shows how to play against that player (the other player adapts). trust below 1: the other player trusts the read that much (postflop_trust); each flop's villain_model holds the readout.",
                              "properties": {"model": {"type": ["string", "object"], "description": "A model name or profile."},
                                             "player": {"type": "string", "enum": ["oop", "ip"], "default": "ip", "description": "Who plays as the model."},
                                             "aggressor": {"type": "string", "enum": ["oop", "ip", "none"], "default": "none", "description": "The preflop raiser."},
                                             "trust": {"type": "number", "minimum": 0, "maximum": 1},
                                             "dir": {"type": "string"}}},
            "standard_sizes": {"type": "boolean", "default": false, "description": "Standard report sizes: replace the spot's bets (and cap) with the shared report bet menu (flop b33 and b75, turn and river b75, no raises; returned as standard_sizes), so reports of different spots use one menu. false: the spot's own sizes (the same menu when the spot gives none)."},
        }
    })
}

fn cache() -> &'static Mutex<HashMap<String, Value>> {
    static C: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn flop_list(a: &ReportArgs) -> Result<Vec<(String, f64)>, String> {
    let mut list: Vec<(String, f64)> = match &a.flops {
        None => FLOPS44.iter().map(|(f, w)| (f.to_string(), *w as f64)).collect(),
        Some(Value::String(s)) if s == "flops44" => FLOPS44.iter().map(|(f, w)| (f.to_string(), *w as f64)).collect(),
        Some(Value::String(s)) if s == "quick" => QUICK
            .iter()
            .map(|q| (q.to_string(), FLOPS44.iter().find(|(f, _)| f == q).map_or(1.0, |x| x.1 as f64)))
            .collect(),
        Some(Value::String(s)) if s == "flops1755" || s == "all" => crate::flopsets::all_flops().iter().map(|(f, w)| (f.clone(), *w as f64)).collect(),
        Some(Value::String(s)) if s.starts_with("subset") && s[6..].parse::<usize>().is_ok_and(|n| n >= 3) => crate::flopsets::subset(s[6..].parse().unwrap()),
        Some(Value::Array(v)) => v
            .iter()
            .map(|x| match x {
                Value::String(s) => Ok((s.clone(), 1.0)),
                Value::Array(p) if p.len() == 2 => Ok((p[0].as_str().ok_or("a flop is text")?.to_string(), p[1].as_f64().ok_or("a weight is a number")?)),
                _ => Err("flops: a list of flops or [flop, weight] pairs".to_string()),
            })
            .collect::<Result<_, _>>()?,
        Some(other) => return Err(format!("flops: \"flops44\", \"quick\", \"flops1755\", \"subset47\" (any size) or a list, not {other}")),
    };
    for (f, _) in &list {
        let b = board_arg(f)?;
        if b.len() != 3 {
            return Err(format!("{f} is not a flop"));
        }
    }
    if let Some(n) = a.limit {
        list.truncate(n.max(1));
    }
    if list.is_empty() {
        return Err("no flops".into());
    }
    Ok(list)
}

/// Frequencies of a decision's actions, keyed for aggregation: "check", "bet 33", "all-in" ...
fn action_freqs(node: &Value) -> Vec<(String, String, f64, f64)> {
    node["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let key = match (a["action"].as_str(), a["allin"].as_bool()) {
                (_, Some(true)) => "allin".to_string(),
                (Some("bet"), _) => format!("bet {:.0}", a["pct_pot"].as_f64().unwrap_or(0.0)),
                (Some("raise"), _) => format!("raise {:.0}", a["pct_pot"].as_f64().unwrap_or(0.0)),
                (Some(x), _) => x.to_string(),
                _ => "?".into(),
            };
            let label = match key.as_str() {
                "allin" => "All-in".to_string(),
                k if k.starts_with("bet ") => format!("Bet {}%", &k[4..]),
                k if k.starts_with("raise ") => format!("Raise {}%", &k[6..]),
                k => {
                    let mut c = k.chars();
                    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
                }
            };
            (key, label, a["frequency"].as_f64().unwrap_or(0.0), a["ev"].as_f64().unwrap_or(f64::NAN))
        })
        .collect()
}

fn report_defaults(spot: &Value) -> Result<Value, String> {
    let mut s = spot.clone();
    let m = s.as_object_mut().ok_or("spot: an object of postflop_solve's arguments")?;
    if m.contains_key("board") {
        return Err("spot: leave out board (the report sets each flop)".into());
    }
    m.entry("accuracy").or_insert(json!(1.5));
    m.entry("max_iterations").or_insert(json!(300));
    m.entry("bets").or_insert(standard_sizes());
    m.remove("handle");
    m.remove("save");
    m.remove("hands");
    Ok(s)
}

/// The spot a report solves (defaults and standard sizes applied) and how many flops it asks for:
/// the report queue's time estimate goes by these.
pub(crate) fn report_plan(args: &Value) -> Result<(Value, usize), String> {
    let a: ReportArgs = crate::parse(args)?;
    let spot = report_spot(&a)?;
    Ok((json!({"spot": spot, "why": a.why}), flop_list(&a)?.len()))
}

fn report_spot(a: &ReportArgs) -> Result<Value, String> {
    let mut spot = report_defaults(&a.spot)?;
    if a.standard_sizes {
        spot["bets"] = standard_sizes();
        spot["cap"] = json!(2);
    }
    Ok(spot)
}

pub(crate) fn report(args: &Value) -> Result<Output, String> {
    let a: ReportArgs = crate::parse(args)?;
    let spot = report_spot(&a)?;
    let flops = flop_list(&a)?;
    let key = serde_json::to_string(&json!({"spot": spot, "flops": flops, "why": a.why, "villain_model": a.villain_model})).unwrap_or_default();
    let threads = a.threads.unwrap_or(0);
    let solve_args = |flop: &str, handle: &str| -> Value {
        let mut s = spot.clone();
        s["board"] = json!(flop);
        s["handle"] = json!(handle);
        if threads > 0 {
            s["threads"] = json!(threads);
        }
        s
    };

    if a.estimate_only {
        let mut s = solve_args(&flops[0].0, "study-report-estimate");
        s["estimate_only"] = json!(true);
        let e = crate::postflop::solve(&s)?.json;
        let est = &e["estimate"];
        let per = est["est_seconds"].as_f64().unwrap_or(f64::NAN);
        // Monotone and paired flops differ; flops44 is mostly two-tone and rainbow: the first flop stands for all.
        let total = per * flops.len() as f64;
        let out = json!({"estimate_only": true, "flops": flops.len(), "per_flop_seconds": round(per, 1),
            "total_seconds": round(total, 0), "memory_bytes": est["memory_bytes"], "fits_in_memory": est["fits_in_memory"],
            "threads": est["threads"], "cached": cache().lock().unwrap().contains_key(&key), "estimate": est});
        let text = format!("{} flops, about {:.0} s each: {:.0} min in all; {:.0} MB per tree (one at a time)", flops.len(), per, total / 60.0, est["memory_bytes"].as_f64().unwrap_or(0.0) / 1e6);
        return Ok(Output { json: out, text });
    }
    if !a.refresh {
        if let Some(v) = cache().lock().unwrap().get(&key) {
            let mut v = v.clone();
            v["cached"] = json!(true);
            let text = report_text(&v);
            return Ok(Output { json: v, text });
        }
    }

    let outer = control::current();
    let cancel = outer.as_ref().map(|c| c.cancel.clone()).unwrap_or_default();
    let started = std::time::Instant::now();
    let rows: Arc<Mutex<Vec<Value>>> = Arc::default();
    let n = flops.len();
    let mut cancelled = false;
    for (k, (flop, weight)) in flops.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let progress = outer.as_ref().and_then(|c| c.progress.clone());
        let (flop_s, rows_p) = (flop.clone(), rows.clone());
        let max_it = spot["max_iterations"].as_f64().unwrap_or(300.0).max(1.0);
        let acc = spot["accuracy"].as_f64().unwrap_or(1.5);
        let elapsed0 = started.elapsed().as_secs_f64();
        let inner = Control {
            cancel: cancel.clone(),
            progress: progress.clone().map(|p| {
                let f: control::ProgressFn = Arc::new(move |v: &Value| {
                    let it = v["iterations"].as_f64().unwrap_or(0.0);
                    let ex = v["exploitability_pct"].as_f64().unwrap_or(f64::NAN);
                    let mut frac = (it / max_it).min(1.0);
                    if ex.is_finite() && ex > 0.0 && acc > 0.0 {
                        frac = frac.max((1.0 - (ex / acc).log10().max(0.0) / 2.0).clamp(0.0, 1.0) * 0.9);
                    }
                    let done = k as f64 + frac;
                    let el = elapsed0.max(started.elapsed().as_secs_f64());
                    let left = if done > 0.05 { el / done * (n as f64 - done) } else { f64::NAN };
                    p(&json!({"status": format!("flop {}/{} {}", k + 1, n, flop_s), "fraction": done / n as f64,
                              "done_flops": k, "flops": n, "elapsed_s": round(el, 1), "remaining_s": round(left, 0),
                              "exploitability_pct": v["exploitability_pct"], "partial": rows_p.lock().unwrap().clone()}));
                });
                f
            }),
        };
        // Unique per call: two reports running at once (two GUI tabs, parallel tests) must not share or close each other's solves.
        static REPORT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let handle = format!("study-report-{}-{k}", REPORT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let r = control::under(inner, || crate::postflop::solve(&solve_args(flop, &handle)));
        let r = match r {
            Ok(o) => o.json,
            Err(e) => {
                let _ = crate::postflop::close(&json!({"handle": handle}));
                return Err(format!("{flop}: {e}"));
            }
        };
        if r["run"]["cancelled"] == true || cancel.load(Ordering::Relaxed) {
            let _ = crate::postflop::close(&json!({"handle": handle}));
            cancelled = true;
            break;
        }
        // Against a player model: lock it on, solve again, read the new root.
        let r = match a.villain_model.as_ref().filter(|v| !v.is_null()) {
            Some(vm) => {
                let applied = crate::postflop::model::for_report(&handle, vm, acc, max_it as u64)
                    .and_then(|m| crate::postflop::node(&json!({"handle": handle, "line": ""})).map(|n| (m, n.json)));
                match applied {
                    Ok((m, root)) => {
                        let mut r = r;
                        r["root"] = root;
                        r["villain_model"] = m;
                        r
                    }
                    Err(e) => {
                        let _ = crate::postflop::close(&json!({"handle": handle}));
                        return Err(format!("{flop}: villain_model: {e}"));
                    }
                }
            }
            None => r,
        };
        let root = &r["root"];
        let after_check = crate::postflop::node(&json!({"handle": handle, "line": "c"})).map(|o| o.json).ok();
        // OOP's first action and IP's reply to a check by coarse hand class (categories::GROUPS).
        let by_class = |line: &str| -> Value {
            let Ok(n) = crate::postflop::node(&json!({"handle": handle, "line": line, "hands": true})).map(|o| o.json) else { return Value::Null };
            if n["type"] != "decision" {
                return Value::Null;
            }
            let Ok(board) = board_arg(n["board"].as_str().unwrap_or("")) else { return Value::Null };
            let cats = categories::categorise_all(&board);
            let keys: Vec<String> = action_freqs(&n).into_iter().map(|x| x.0).collect();
            let mut w = vec![0.0; GROUPS.len()];
            let mut f = vec![vec![0.0; keys.len()]; GROUPS.len()];
            for hnd in n["hands"].as_array().into_iter().flatten() {
                let Some(i) = combo_of_name(hnd["hand"].as_str().unwrap_or("")) else { continue };
                let Some(c) = cats[i] else { continue };
                let x = hnd["weight"].as_f64().unwrap_or(0.0);
                let g = c.group();
                w[g] += x;
                for (k, v) in hnd["strategy"].as_array().into_iter().flatten().enumerate().take(keys.len()) {
                    f[g][k] += x * v.as_f64().unwrap_or(0.0);
                }
            }
            let total: f64 = w.iter().sum();
            json!((0..GROUPS.len()).filter(|&g| w[g] > 0.0).map(|g| json!({"group": GROUPS[g], "share": round(w[g] / total.max(1e-12), 4),
                "actions": keys.iter().enumerate().map(|(k, key)| json!({"key": key, "frequency": round(f[g][k] / w[g], 4)})).collect::<Vec<_>>()})).collect::<Vec<_>>())
        };
        let oop_class = by_class("");
        let ip_class = by_class("c");
        // WHY at both first decisions, when the player both checks and bets there.
        let why_at = |line: &str| -> Value {
            if !a.why {
                return Value::Null;
            }
            match crate::call("postflop_why", &json!({"handle": handle, "line": line, "hands": false, "aside": false})) {
                Ok(o) if o.json["base"]["solved"] == true && o.json["target"]["solved"] == true => {
                    // Parts as shares of the starting pot, so flops (and reports) add up.
                    let pot = spot["pot"].as_f64().unwrap_or(1.0).max(1e-9);
                    let mut lines = o.json["lines"].clone();
                    for l in lines.as_array_mut().into_iter().flatten() {
                        for key in ["parts", "bet_parts"] {
                            if let Some(m) = l[key].as_object_mut() {
                                for v in m.values_mut() {
                                    *v = v.as_f64().map_or(Value::Null, |x| round(x / pot, 5));
                                }
                            }
                        }
                    }
                    json!({"target": o.json["target"]["label"], "lines": lines})
                }
                _ => Value::Null,
            }
        };
        let oop_why = why_at("");
        let ip_why = why_at("c");
        let _ = crate::postflop::close(&json!({"handle": handle}));
        let board = board_arg(flop)?;
        let freqs = |node: &Value| -> Value {
            json!(action_freqs(node).into_iter().map(|(key, label, f, ev)| json!({"key": key, "label": label, "frequency": round(f, 4), "ev": round(ev, 3)})).collect::<Vec<_>>())
        };
        let row = json!({
            "flop": flop, "weight": weight, "texture": texture(&board),
            "oop": {"equity": root["players"]["oop"]["equity"], "ev": root["players"]["oop"]["ev"], "actions": freqs(root), "by_class": oop_class, "why": oop_why},
            "ip": {"equity": root["players"]["ip"]["equity"], "ev": root["players"]["ip"]["ev"],
                   "actions_after_check": after_check.as_ref().filter(|n| n["type"] == "decision").map(freqs).unwrap_or(Value::Null),
                   "by_class_after_check": ip_class, "why_after_check": ip_why},
            "exploitability_pct": r["exploitability_pct"], "iterations": r["iterations"],
            "villain_model": r.get("villain_model").cloned().unwrap_or(Value::Null),
        });
        rows.lock().unwrap().push(row);
        if let Some(p) = &progress {
            let done = k + 1;
            let el = started.elapsed().as_secs_f64();
            p(&json!({"status": format!("{done}/{n} flops"), "fraction": done as f64 / n as f64, "done_flops": done, "flops": n,
                      "elapsed_s": round(el, 1), "remaining_s": round(el / done as f64 * (n - done) as f64, 0),
                      "partial": rows.lock().unwrap().clone()}));
        }
    }
    let rows = rows.lock().unwrap().clone();
    let mut out = aggregate(&rows);
    out["spot"] = spot.clone();
    out["in_short"] = crate::report_summary::in_short(&out);
    if a.standard_sizes {
        out["standard_sizes"] = standard_sizes();
    }
    if let Some(vm) = a.villain_model.as_ref().filter(|v| !v.is_null()) {
        out["villain_model"] = json!({"model": vm["model"]["name"].clone(), "player": vm.get("player").cloned().unwrap_or(json!("ip")), "trust": vm.get("trust").cloned()});
    }
    out["flops_asked"] = json!(n);
    out["seconds"] = round(started.elapsed().as_secs_f64(), 1);
    out["cancelled"] = json!(cancelled);
    out["cached"] = json!(false);
    if !cancelled && !rows.is_empty() {
        cache().lock().unwrap().insert(key, out.clone());
    }
    let text = report_text(&out);
    Ok(Output { json: out, text })
}

/// Weighted averages of every action's frequency (and equities) over the flops, overall and by
/// texture group.
pub(crate) fn aggregate(rows: &[Value]) -> Value {
    let mut keys_oop: Vec<(String, String)> = Vec::new();
    let mut keys_ip: Vec<(String, String)> = Vec::new();
    for r in rows {
        for a in r["oop"]["actions"].as_array().into_iter().flatten() {
            let k = (a["key"].as_str().unwrap_or("").to_string(), a["label"].as_str().unwrap_or("").to_string());
            if !keys_oop.contains(&k) {
                keys_oop.push(k);
            }
        }
        for a in r["ip"]["actions_after_check"].as_array().into_iter().flatten() {
            let k = (a["key"].as_str().unwrap_or("").to_string(), a["label"].as_str().unwrap_or("").to_string());
            if !keys_ip.contains(&k) {
                keys_ip.push(k);
            }
        }
    }
    let freq_of = |list: &Value, key: &str| -> f64 { list.as_array().into_iter().flatten().find(|a| a["key"] == key).and_then(|a| a["frequency"].as_f64()).unwrap_or(0.0) };
    let summarise = |sel: &dyn Fn(&Value) -> bool| -> Value {
        let mut w = 0.0;
        let mut oop = vec![0.0; keys_oop.len()];
        let mut ip = vec![0.0; keys_ip.len()];
        let (mut eo, mut ei) = (0.0, 0.0);
        let mut count = 0;
        for r in rows.iter().filter(|r| sel(r)) {
            let x = r["weight"].as_f64().unwrap_or(1.0);
            w += x;
            count += 1;
            for (k, (key, _)) in keys_oop.iter().enumerate() {
                oop[k] += x * freq_of(&r["oop"]["actions"], key);
            }
            for (k, (key, _)) in keys_ip.iter().enumerate() {
                ip[k] += x * freq_of(&r["ip"]["actions_after_check"], key);
            }
            eo += x * r["oop"]["equity"].as_f64().unwrap_or(0.0);
            ei += x * r["ip"]["equity"].as_f64().unwrap_or(0.0);
        }
        if w == 0.0 {
            return Value::Null;
        }
        json!({"flops": count, "weight": w, "oop_equity": round(eo / w, 4), "ip_equity": round(ei / w, 4),
               "oop": oop.iter().map(|x| round(x / w, 4)).collect::<Vec<_>>(),
               "ip_after_check": ip.iter().map(|x| round(x / w, 4)).collect::<Vec<_>>()})
    };
    let mut groups = Vec::new();
    for (dim, values) in [
        ("high", vec!["A", "K", "Q", "J", "T", "9 or lower"]),
        ("pairing", vec!["unpaired", "paired", "trips"]),
        ("suits", vec!["rainbow", "two-tone", "monotone"]),
    ] {
        for v in values {
            let s = summarise(&|r: &Value| r["texture"][dim] == v);
            if !s.is_null() {
                groups.push(json!({"by": dim, "value": v, "summary": s}));
            }
        }
    }
    for (v, c) in [("connected", true), ("disconnected", false)] {
        let s = summarise(&|r: &Value| r["texture"]["connected"] == c && r["texture"]["pairing"] == "unpaired");
        if !s.is_null() {
            groups.push(json!({"by": "connected", "value": v, "summary": s}));
        }
    }
    // By coarse hand class (categories::GROUPS), over the flops: each class's share of the range and
    // how often it takes each action (weighted by flop weight x the class's share).
    let by_class = |side: &str, keys: &[(String, String)]| -> Value {
        let mut out = Vec::new();
        for g in GROUPS {
            let (mut w, mut wf) = (0.0, 0.0);
            let mut f = vec![0.0; keys.len()];
            for r in rows {
                let x = r["weight"].as_f64().unwrap_or(1.0);
                wf += x;
                let Some(c) = r[side.split('.').next().unwrap()][side.split('.').nth(1).unwrap()].as_array().and_then(|l| l.iter().find(|c| c["group"] == g)) else { continue };
                let sh = c["share"].as_f64().unwrap_or(0.0);
                w += x * sh;
                for (k, (key, _)) in keys.iter().enumerate() {
                    f[k] += x * sh * freq_of(&c["actions"], key);
                }
            }
            if w > 0.0 {
                out.push(json!({"group": g, "share": round(w / wf.max(1e-12), 4), "actions": f.iter().map(|x| round(x / w, 4)).collect::<Vec<_>>()}));
            }
        }
        json!(out)
    };
    // WHY by kind of hand over the flops that have it: weights flop weight x the kind's combos.
    let why = |side: &str, key: &str| -> Value {
        let mut kinds: Vec<String> = Vec::new();
        let mut acc: HashMap<String, (f64, f64, HashMap<String, f64>, usize)> = HashMap::new();
        let mut flops = 0;
        for r in rows {
            let Some(lines) = r[side][key]["lines"].as_array() else { continue };
            flops += 1;
            let x = r["weight"].as_f64().unwrap_or(1.0);
            for l in lines {
                let kind = l["kind"].as_str().unwrap_or("").to_string();
                let combos = l["combos"].as_f64().unwrap_or(0.0);
                let f = l["frequency"].as_f64().unwrap_or(0.0);
                if !kinds.contains(&kind) {
                    kinds.push(kind.clone());
                }
                let e = acc.entry(kind).or_insert((0.0, 0.0, HashMap::new(), 0));
                e.0 += x * combos;
                e.1 += x * combos * f;
                e.3 += 1;
                for (part, v) in l["bet_parts"].as_object().into_iter().flatten() {
                    *e.2.entry(part.clone()).or_default() += x * combos * f * v.as_f64().unwrap_or(0.0);
                }
            }
        }
        if flops == 0 {
            return Value::Null;
        }
        let total: f64 = acc.values().map(|v| v.0).sum::<f64>().max(1e-12);
        let mut out: Vec<Value> = kinds
            .iter()
            .map(|k| {
                let (w, b, parts, n) = &acc[k];
                json!({"kind": k, "share": round(w / total, 4), "frequency": round(b / w.max(1e-12), 4), "flops": n,
                       "bet_parts": parts.iter().map(|(p, v)| (p.clone(), round(v / b.max(1e-12), 4))).collect::<Map<String, Value>>()})
            })
            .collect();
        out.sort_by(|x, y| (y["share"].as_f64().unwrap_or(0.0) * y["frequency"].as_f64().unwrap_or(0.0)).total_cmp(&(x["share"].as_f64().unwrap_or(0.0) * x["frequency"].as_f64().unwrap_or(0.0))));
        json!({"flops": flops, "lines": out})
    };
    json!({
        "why": {"oop": why("oop", "why"), "ip_after_check": why("ip", "why_after_check")},
        "by_class": {"oop": by_class("oop.by_class", &keys_oop), "ip_after_check": by_class("ip.by_class_after_check", &keys_ip)},
        "oop_actions": keys_oop.iter().map(|(k, l)| json!({"key": k, "label": l})).collect::<Vec<_>>(),
        "ip_actions": keys_ip.iter().map(|(k, l)| json!({"key": k, "label": l})).collect::<Vec<_>>(),
        "overall": summarise(&|_| true),
        "groups": groups,
        "flops": rows,
    })
}

fn report_text(v: &Value) -> String {
    let mut s = String::new();
    if v["in_short"].is_object() {
        s.push_str(&crate::report_summary::text(&v["in_short"]));
    }
    let o = &v["overall"];
    let labels = |k: &str| -> Vec<String> { v[k].as_array().into_iter().flatten().map(|a| a["label"].as_str().unwrap_or("").to_string()).collect() };
    let (lo, li) = (labels("oop_actions"), labels("ip_actions"));
    s.push_str(&format!("{} flops{}{}\n", v["flops"].as_array().map_or(0, |f| f.len()), if v["cached"] == true { " (cached)" } else { "" }, if v["cancelled"] == true { " (stopped)" } else { "" }));
    let line = |name: &str, x: &Value| -> String {
        let f = |k: &str, l: &[String]| -> String {
            x[k].as_array().into_iter().flatten().zip(l).map(|(f, l)| format!("{l} {:.0}%", f.as_f64().unwrap_or(0.0) * 100.0)).collect::<Vec<_>>().join(", ")
        };
        format!("  {:<14} OOP: {} | IP after check: {}\n", name, f("oop", &lo), f("ip_after_check", &li))
    };
    if !o.is_null() {
        s.push_str(&line("all", o));
    }
    for g in v["groups"].as_array().into_iter().flatten() {
        s.push_str(&line(&format!("{} {}", g["by"].as_str().unwrap_or(""), g["value"].as_str().unwrap_or("")), &g["summary"]));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn river_spot() -> String {
        let r = crate::call(
            "postflop_solve",
            &json!({"board": "KcQd7h4s2c", "pot": 100, "stack": 100, "oop_range": "KK,QQ,AK,65s,A5s", "ip_range": "QQ,AQ,KJ,T9s",
                    "bets": {"river": {"bet": "50,100", "raise": ""}}, "accuracy": 0.5, "max_iterations": 300}),
        )
        .unwrap();
        r.json["handle"].as_str().unwrap().to_string()
    }

    #[test]
    fn categories_operation_and_range_breakdown() {
        let r = crate::call("hand_categories", &json!({"board": "Kh7d2c", "range": "KK,AK,QQ,87s", "combos": true})).unwrap().json;
        assert_eq!(r["combos"].as_array().unwrap().len(), 49 * 48 / 2);
        let made = r["range"]["made"].as_array().unwrap();
        let get = |n: &str| made.iter().find(|x| x["name"] == n).map(|x| x["combos"].as_f64().unwrap()).unwrap_or(0.0);
        assert_eq!(get("set"), 3.0);
        assert_eq!(get("top_pair_top_kicker"), 12.0);
        assert_eq!(get("pocket_below_top"), 6.0);
        assert_eq!(get("middle_pair"), 3.0, "87s without the 7d");
        let total: f64 = made.iter().map(|x| x["combos"].as_f64().unwrap()).sum();
        assert_eq!(total, r["range"]["combos"].as_f64().unwrap());
        assert!(crate::call("hand_categories", &json!({"board": "Kh7d"})).is_err());
    }

    #[test]
    fn study_node_quiz() {
        let h = river_spot();
        let s = crate::call("postflop_study", &json!({"handle": h, "line": ""})).unwrap().json;
        assert_eq!(s["player"], "OOP");
        for who in ["oop", "ip"] {
            let p = &s["players"][who];
            let share: f64 = p["buckets"].as_array().unwrap().iter().map(|b| b["share"].as_f64().unwrap()).sum();
            assert!((share - 1.0).abs() < 1e-3, "{who} buckets add to {share}");
            let curve = p["curve"].as_array().unwrap();
            assert!(curve.windows(2).all(|w| w[0]["equity"].as_f64() >= w[1]["equity"].as_f64()));
            assert!(curve.last().unwrap()["x"].as_f64().unwrap() < 1.0);
            let made: f64 = p["categories"]["made"].as_array().unwrap().iter().map(|b| b["share"].as_f64().unwrap()).sum();
            assert!((made - 1.0).abs() < 1e-3);
        }
        // The actor's strategy per bucket is a distribution; the other player's has none.
        for b in s["players"]["oop"]["buckets"].as_array().unwrap() {
            if b["combos"].as_f64().unwrap() > 0.0 {
                let t: f64 = b["strategy"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum();
                assert!((t - 1.0).abs() < 1e-3);
            }
        }
        assert!(s["players"]["ip"]["buckets"][0].get("strategy").is_none());
        // KK on KcQd7h4s2c: a set, the top of OOP's range.
        assert!(s["players"]["oop"]["categories"]["made"].as_array().unwrap().iter().any(|x| x["name"] == "set"));
        assert!(!s["summary"].as_array().unwrap().is_empty());
        // At IP's decision after a check.
        let s2 = crate::call("postflop_study", &json!({"handle": h, "line": "check", "buckets": [0.8, 0.2]})).unwrap().json;
        assert_eq!(s2["player"], "IP");
        assert_eq!(s2["players"]["ip"]["buckets"].as_array().unwrap().len(), 3);

        // Quiz: deal (repeatable with a seed), then grade the solver's favourite action as best.
        let q = crate::call("postflop_quiz", &json!({"handle": h, "line": "", "seed": 42})).unwrap().json;
        let q2 = crate::call("postflop_quiz", &json!({"handle": h, "line": "", "seed": 42})).unwrap().json;
        assert_eq!(q["hand"], q2["hand"]);
        let g = crate::call("postflop_quiz", &json!({"handle": h, "line": "", "hand": "KdKh", "action": 0})).unwrap().json;
        let st: Vec<f64> = g["strategy"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let top = (0..st.len()).max_by(|&a, &b| st[a].partial_cmp(&st[b]).unwrap()).unwrap();
        let g2 = crate::call("postflop_quiz", &json!({"handle": h, "line": "", "hand": "KdKh", "action": top})).unwrap().json;
        assert!(matches!(g2["grade"]["verdict"].as_str(), Some("best" | "good")), "{g2}");
        assert!(g2["grade"]["ev_loss"].as_f64().unwrap() < 1.0);
        assert!(crate::call("postflop_quiz", &json!({"handle": h, "line": "", "hand": "2h3h"})).is_err());
        crate::call("postflop_close", &json!({"handle": h})).unwrap();
    }

    #[test]
    fn grading_rules() {
        let g = grade(&[0.0, 1.0], &[1.0, 3.0], 0, 10.0);
        assert_eq!(g["verdict"], "mistake");
        assert_eq!(g["ev_loss"], 2.0);
        assert_eq!(grade(&[0.0, 1.0], &[2.95, 3.0], 0, 10.0)["verdict"], "close");
        assert_eq!(grade(&[0.3, 0.7], &[3.0, 3.0], 0, 10.0)["verdict"], "best");
        assert_eq!(grade(&[0.1, 0.9], &[2.9, 3.0], 0, 10.0)["verdict"], "ok");
    }

    #[test]
    fn textures() {
        let t = |f: &str| texture(&board_arg(f).unwrap());
        assert_eq!(t("AcTd6h")["suits"], "rainbow");
        assert_eq!(t("AcTc6d")["suits"], "two-tone");
        assert_eq!(t("Kc9c5c")["suits"], "monotone");
        assert_eq!(t("9c5d5h")["pairing"], "paired");
        assert_eq!(t("5c5d5h")["pairing"], "trips");
        assert_eq!(t("8c5c4d")["connected"], true);
        assert_eq!(t("Ac5d4h")["connected"], true, "wheel");
        assert_eq!(t("Kc9d5h")["connected"], false);
        assert_eq!(t("Tc7d2h")["high"], "T");
        assert_eq!(FLOPS44.iter().map(|x| x.1).sum::<u32>(), 22100);
    }

    /// A tiny report over two river-like... flops with narrow ranges: rows, aggregates, cache.
    #[test]
    fn report_over_two_flops() {
        let spot = json!({"pot": 10, "stack": 10, "oop_range": "AA,KK,76s", "ip_range": "QQ,JJ,AK",
                          "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}},
                          "accuracy": 5, "max_iterations": 30, "threads": 2});
        let e = crate::call("postflop_report", &json!({"spot": spot, "flops": ["Kh7d2c", "9c8c7c"], "estimate_only": true})).unwrap().json;
        assert_eq!(e["flops"], 2);
        let r = crate::call("postflop_report", &json!({"spot": spot, "flops": [["Kh7d2c", 3], "9c8c7c"]})).unwrap().json;
        assert_eq!(r["flops"].as_array().unwrap().len(), 2);
        assert_eq!(r["overall"]["weight"], 4.0);
        let oop: f64 = r["overall"]["oop"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum();
        assert!((oop - 1.0).abs() < 1e-3, "{oop}");
        assert!(r["groups"].as_array().unwrap().iter().any(|g| g["value"] == "monotone"));
        let again = crate::call("postflop_report", &json!({"spot": spot, "flops": [["Kh7d2c", 3], "9c8c7c"]})).unwrap().json;
        assert_eq!(again["cached"], true);
        assert!(crate::call("postflop_report", &json!({"spot": {"board": "Kh7d2c"}})).is_err());
    }
}
