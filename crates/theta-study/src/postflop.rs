//! Study tools on solved 2-way postflop spots (GTO Wizard / PioSOLVER style), built on the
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

use theta_runtime::control::{self, Control};
use crate::Output;
use crate::spots::action::{Action, Kind as Taking, Node, Rows, Worth};
use crate::flop_report::{round, AfterCheck, Averages, ByDevice, ClassTaken, First, ReportSpot, Played, Report, Row, RunDevice, TakenOnFlop, Texture, Why};
use crate::named::Named;
use crate::report_summary::InShort;
use crate::spots::as_model::{Against, VillainModel};
use crate::spots::bets::{self, two_players_of};
use crate::spots::exploit::{explain, WhyArgs, WhyLine};
use crate::spots::faults::Skipped;
use crate::spots::run::Estimate;
use crate::spots::storage::Storage;
use crate::spots::{node_at, NodeKind};
use crate::worst_gain::Sides;
use theta_runtime::device::Wanted;
use serde::{Deserialize, Serialize};
use theta_runtime::gains::Rule;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use theta_runtime::registry::{self, Limits, Registry};
use theta_preflop::categories::{self, Category, DRAWS, DRAW_LABELS, GROUPS, MADE, MADE_LABELS};

const N: usize = 1326;
const RANKS: &str = "23456789TJQKA";
const SUITS: &str = "cdhs";

// ---------------------------------------------------------------- helpers

/// A card from its rank and suit characters, either case (theta-cards' rank and suit readers).
pub fn card_index(r: char, s: char) -> Option<u8> {
    use theta_preflop::cards::{rank_index, suit_index};
    Some(rank_index(r)? * 4 + suit_index(s.to_ascii_lowercase())?)
}

/// Cards of a board text ("Kh7d2c", "Kh 7d 2c").
pub fn board_arg(text: &str) -> Result<Vec<u8>, String> {
    let c: Vec<char> = text.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
    if c.len() % 2 != 0 || !(6..=10).contains(&c.len()) {
        return Err(theta_runtime::fault::said::board(&format!("\"{}\" is not a board of 3 to 5 cards.", text.trim())).text(format!("a board has 3 to 5 cards: \"{text}\"")));
    }
    let mut out = Vec::new();
    for p in c.chunks(2) {
        let card = card_index(p[0], p[1]).ok_or_else(|| theta_runtime::fault::said::board(&format!("\"{}{}\" is not a card.", p[0], p[1])).text(format!("not a card: \"{}{}\"", p[0], p[1])))?;
        if out.contains(&card) {
            return Err(theta_runtime::fault::said::board("A card is on the board twice.").text(format!("{}{} twice on the board", p[0], p[1])));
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

/// A part of a range, as an answer says it.
#[derive(Serialize, Clone)]
struct Part {
    combos: Option<f64>,
    share: Option<f64>,
    equity: Option<f64>,
    ev: Option<f64>,
    /// Of the player to act (null: no hands).
    #[serde(skip_serializing_if = "Option::is_none")]
    strategy: Option<Option<Vec<Option<f64>>>>,
}

impl Part {
    /// How often it takes the action `k`.
    fn takes(&self, k: usize) -> f64 {
        self.strategy.iter().flatten().find_map(|s| s.get(k).copied().flatten()).unwrap_or(0.0)
    }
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
    /// `w`: the hand's reach, for shares and frequencies; `dealt`: reach x the opponent's combos it leaves, for the EV and the equity.
    fn add(&mut self, w: f64, dealt: f64, eq: f64, ev: f64, strat: Option<&[f64]>) {
        self.w += w;
        if eq.is_finite() {
            self.eq += dealt * eq;
            self.eq_w += dealt;
        }
        if ev.is_finite() {
            self.ev += dealt * ev;
            self.ev_w += dealt;
        }
        if let Some(s) = strat {
            for (k, x) in s.iter().enumerate() {
                if x.is_finite() && k < self.strat.len() {
                    self.strat[k] += w * x;
                }
            }
        }
    }
    fn part(&self, total: f64, with_strategy: bool) -> Part {
        Part {
            combos: round(self.w, 2),
            share: round(if total > 0.0 { self.w / total } else { 0.0 }, 4),
            equity: round(self.eq / self.eq_w, 4).filter(|_| self.eq_w > 0.0),
            ev: round(self.ev / self.ev_w, 3).filter(|_| self.ev_w > 0.0),
            strategy: with_strategy.then(|| (self.w > 0.0).then(|| self.strat.iter().map(|x| round(x / self.w, 4)).collect())),
        }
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

pub fn categories_schema() -> Value {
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

pub fn hand_categories(args: &Value) -> Result<Output, String> {
    let a: CategoriesArgs = crate::parse(args)?;
    let board = board_arg(&a.board)?;
    let cats = categories::categorise_all(&board);
    let name = board.iter().map(|&c| card_name(c)).collect::<String>();
    let mut out = json!({"board": name, "legend": legend()});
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
        let b = breakdown(&cats, &w, None, None, None, None, 0);
        text.push_str(&format!("{r} on {name}\n"));
        for row in b.made.iter().chain(&b.draws) {
            text.push_str(&format!("  {:<28} {:>7.1} combos {:>6.1}%\n", row.label, row.part.combos.unwrap_or(0.0), row.part.share.unwrap_or(0.0) * 100.0));
        }
        out["range"] = json!(b);
    } else {
        text = format!("{} combos categorised on {name}", cats.iter().filter(|c| c.is_some()).count());
    }
    Ok(Output { json: out, text })
}

/// A category of hands in a range.
#[derive(Serialize)]
struct Kind {
    #[serde(flatten)]
    part: Part,
    name: &'static str,
    label: &'static str,
}

#[derive(Serialize)]
struct Breakdown {
    combos: Option<f64>,
    made: Vec<Kind>,
    draws: Vec<Kind>,
    groups: Vec<Kind>,
}

/// Breakdown of a range by made category, draw and coarse group (the categories with weight).
fn breakdown(
    cats: &[Option<Category>],
    w: &[f64],
    dealt: Option<&[f64]>,
    eq: Option<&[f64]>,
    ev: Option<&[f64]>,
    strat: Option<&[Vec<f64>]>,
    actions: usize,
) -> Breakdown {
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
        made[c.made as usize].add(w[i], dealt.map_or(w[i], |d| d[i]), e, v, s.as_deref());
        groups[c.group()].add(w[i], dealt.map_or(w[i], |d| d[i]), e, v, s.as_deref());
        for (k, d) in draws.iter_mut().enumerate() {
            if c.draws & (1 << k) != 0 {
                d.add(w[i], dealt.map_or(w[i], |d| d[i]), e, v, s.as_deref());
            }
        }
    }
    let rows = |accs: &[Acc], names: &[&'static str], labels: &[&'static str], keep_empty: bool| -> Vec<Kind> {
        accs.iter()
            .enumerate()
            .filter(|(_, a)| keep_empty || a.w > 0.0)
            .map(|(k, a)| Kind { part: a.part(total, strat.is_some()), name: names[k], label: labels[k] })
            .collect()
    };
    Breakdown {
        combos: round(total, 2),
        made: rows(&made[..18], &MADE[..18], &MADE_LABELS[..18], false),
        draws: rows(&draws, &DRAWS, &DRAW_LABELS, false),
        groups: rows(&groups, &GROUPS, &GROUPS, true),
    }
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

pub fn study_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["line"],
        "properties": {
            "handle": {"type": "string", "description": "A spot solved by postflop_solve (or loaded)."},
            "file": {"type": "string", "description": "Instead of handle: a saved .theta file."},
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
    dealt: Vec<f64>,
}

fn side_of(r: &Rows) -> Side {
    let or_none = |v: &Option<Vec<f64>>| v.clone().unwrap_or_else(|| vec![f64::NAN; N]);
    Side { range: r.range.clone(), eq: or_none(&r.equity), ev: or_none(&r.ev), dealt: r.dealt.clone() }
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

/// A node with every hand of the player to act.
struct NodeData {
    /// The spot's name.
    handle: String,
    node: Node,
    board_name: String,
    board: Vec<u8>,
    /// Per action: 1326 frequencies of the player to act (decision nodes).
    strategy: Vec<Vec<f64>>,
    /// Per action: 1326 EVs after the action.
    action_ev: Vec<Vec<f64>>,
}

fn node_data(handle: &Option<String>, file: &Option<String>, line: &str) -> Result<NodeData, String> {
    let (handle, node) = node_at(handle, file, line, true)?;
    let (NodeKind::Decision { board: board_name, .. } | NodeKind::Chance { board: board_name }) = node.kind.clone() else {
        return Err("the hand ends at this node: pick a decision or a card".into());
    };
    let board = board_arg(&board_name)?;
    let mut strategy = vec![vec![0.0; N]; node.actions.len()];
    let mut action_ev = vec![vec![f64::NAN; N]; node.actions.len()];
    for x in &node.hands {
        for k in 0..node.actions.len() {
            (strategy[k][x.at], action_ev[k][x.at]) = (x.strategy[k], x.action_ev[k]);
        }
    }
    Ok(NodeData { handle, node, board_name, board, strategy, action_ev })
}

pub(crate) const PLAYERS: [&str; 2] = ["OOP", "IP"];

/// A number of each player.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub(crate) struct PerPlayer {
    pub oop: f64,
    pub ip: f64,
}

impl PerPlayer {
    pub fn of(self, player: usize) -> f64 {
        [self.oop, self.ip][player]
    }
}

impl From<[f64; 2]> for PerPlayer {
    fn from([oop, ip]: [f64; 2]) -> PerPlayer {
        PerPlayer { oop, ip }
    }
}

/// The hands of a range by their equity.
#[derive(Serialize)]
struct Bucket {
    #[serde(flatten)]
    part: Part,
    name: String,
    lo: f64,
    hi: f64,
}

#[derive(Serialize)]
struct Player {
    #[serde(flatten)]
    all: Part,
    values: Worth,
    nut_share: Option<f64>,
    buckets: Vec<Bucket>,
    categories: Breakdown,
    #[serde(skip_serializing_if = "Option::is_none")]
    curve: Option<Vec<Value>>,
}

pub fn study(args: &Value) -> Result<Output, String> {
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
    let (actor, pot) = match n.kind {
        NodeKind::Decision { player, pot, invested, .. } => (Some(player), Some(pot + invested[0] + invested[1])),
        _ => (None, None),
    };
    let nact = n.actions.len();
    let sides = n.rows.each_ref().map(side_of);
    let buckets = bucket_names(&th);

    let mut players: Vec<Player> = vec![];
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
            all.add(s.range[i], s.dealt[i], s.eq[i], s.ev[i], st.as_deref());
            if s.eq[i].is_finite() {
                let b = buckets.iter().position(|(_, lo, _)| s.eq[i] >= *lo).unwrap_or(buckets.len() - 1);
                bucket_acc[b].add(s.range[i], s.dealt[i], s.eq[i], s.ev[i], st.as_deref());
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
        let mut p = all.part(total, mine);
        // This node's range EV / EQ / EQR as postflop_node reports them (reach x matchups; EQR on GTO Wizard's pot,
        // none at a card): a summary reads them from here, so a card (chance) node shows its own values, never the
        // decision before it (2026-12-17 audit: the turn card showed the flop decision's EV).
        // The range's own EQ and EV are these too: a mean over its combos alone forgets how many of the other range's hands
        // each one meets, and the two players' equities did not add up to 100 % (2026-12-26).
        let values = n.values[who].clone();
        if let Some(eq) = values.eq {
            summary_eq[who] = eq;
            p.equity = round(eq, 4);
        }
        if let Some(ev) = values.ev {
            p.ev = round(ev, 3);
        }
        let categories = breakdown(&cats, &s.range, Some(&s.dealt), Some(&s.eq), Some(&s.ev), strat, nact);
        let curve = a.curve.then(|| {
            // (A hand without an equity last: a NaN is the greatest in total_cmp's order.)
            let by = |x: f64| if x.is_finite() { x } else { f64::NEG_INFINITY };
            points.sort_by(|x, y| by(y.2).total_cmp(&by(x.2)));
            let mut cum = 0.0;
            points
                .iter()
                .map(|&(i, w, e, v)| {
                    let x = if total > 0.0 { (cum + w / 2.0) / total } else { 0.0 };
                    cum += w;
                    let c = cats[i].unwrap();
                    json!({"hand": combo_name(i), "class": class_name(i), "weight": round(w, 4), "x": round(x, 5),
                           "equity": round(e, 4), "ev": round(v, 3), "made": c.made_name(), "draws": c.draw_names()})
                })
                .collect()
        });
        let buckets = bucket_acc.iter().zip(&buckets).map(|(acc, (name, lo, hi))| Bucket { part: acc.part(total, mine), name: name.clone(), lo: *lo, hi: *hi }).collect();
        players.push(Player { all: p, values, nut_share: round(nut_share[who], 4), buckets, categories, curve });
    }

    let names = PLAYERS;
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
    let taken = actor.map(|p| {
        let range: Vec<f64> = (0..N).map(|i| if cats[i].is_some() { sides[p].range[i] } else { 0.0 }).collect();
        theta_postflop::settle::range_frequencies_by_row(&d.strategy, &range)
    });
    if let (Some(p), Some([])) = (actor, taken.as_deref()) {
        sentences.push(format!("No hand of {} gets here.", names[p]));
    } else if let (Some(p), Some(taken)) = (actor, &taken) {
        let freq = |k: usize| -> f64 { taken[k] };
        let parts: Vec<String> = n.actions.iter().enumerate().filter(|(k, _)| freq(*k) >= crate::tolerances::WORTH_SAYING).map(|(k, x)| format!("{} {:.0}%", x.action.label, freq(k) * 100.0)).collect();
        sentences.push(format!("{} plays: {}.", names[p], parts.join(", ")));
        let pl = &players[p];
        // The made-hand categories with at least 3% of the range, with the share of each that does `f`.
        let by_made = |f: &dyn Fn(&Part) -> f64| -> Vec<(String, f64)> {
            let made = pl.categories.made.iter().filter(|r| r.part.share.unwrap_or(0.0) >= 0.03);
            let mut rows: Vec<(String, f64)> = made.map(|r| (r.label.to_string(), f(&r.part))).collect();
            rows.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap());
            rows
        };
        // The two most and two least, never the same category on both sides (one each with two or three).
        let most_least = |rows: &[(String, f64)]| -> (String, String) {
            let k = (rows.len() / 2).min(2);
            let top: Vec<String> = rows.iter().take(k).map(|(l, f)| format!("{} {:.0}%", l.to_lowercase(), f * 100.0)).collect();
            let low: Vec<String> = rows.iter().rev().take(k).map(|(l, f)| format!("{} {:.0}%", l.to_lowercase(), f * 100.0)).collect();
            (top.join(", "), low.join(", "))
        };
        let aggr: Vec<usize> = (0..nact).filter(|&k| matches!(n.actions[k].action.action, Taking::Bet | Taking::Raise)).collect();
        if let Some(fold) = n.actions.iter().position(|x| x.action.action == Taking::Fold).filter(|&k| freq(k) >= crate::tolerances::WORTH_SAYING && freq(k) <= 1.0 - crate::tolerances::WORTH_SAYING) {
            // Facing a bet: which hands go on (call or raise) and which fold.
            let rows = by_made(&|r: &Part| 1.0 - r.takes(fold));
            if rows.len() >= 2 {
                let (top, low) = most_least(&rows);
                sentences.push(format!("Continues (calls or raises) most with {top}; least with {low}."));
            }
        }
        // Bets and raises the player (almost) never makes say nothing: no "most aggressive with ... 0%" (2026-12-17
        // audit: a call/fold node whose all-in raise is never used).
        if freq_sum(&aggr, &freq) >= crate::tolerances::WORTH_SAYING {
            let bet_in = |row: &Part| -> f64 { aggr.iter().map(|&k| row.takes(k)).sum() };
            let bk: Vec<&Part> = pl.buckets.iter().map(|b| &b.part).collect();
            if bk.len() >= 3 {
                let first = bet_in(bk[0]);
                let last = bet_in(bk[bk.len() - 1]);
                let middle: Vec<f64> = bk[1..bk.len() - 1].iter().filter(|b| b.combos > Some(0.0)).map(|b| bet_in(b)).collect();
                let mid = middle.iter().copied().fold(f64::INFINITY, f64::min);
                let verb = if n.actions.iter().any(|a| a.action.action == Taking::Raise) { "raises" } else { "bets" };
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
            let rows = by_made(&bet_in);
            if rows.len() >= 2 {
                let (top, low) = most_least(&rows);
                sentences.push(format!("Most aggressive with {top}; least with {low}."));
            }
            let flush = pl.categories.draws.iter().find(|r| r.name == "flush_draw");
            if let Some((fd, share)) = flush.and_then(|r| Some((&r.part, r.part.share.filter(|x| *x >= 0.02)?))) {
                sentences.push(format!("Flush draws ({:.0}% of the range) are aggressive {:.0}% of the time.", share * 100.0, bet_in(fd) * 100.0));
            }
        }
    }

    let mut text = format!("{} {}\n", d.board_name, n.path);
    sentences.iter().for_each(|line| text.push_str(&format!("- {line}\n")));
    for (who, p) in PLAYERS.iter().zip(&players) {
        text.push_str(&format!("{who} buckets:"));
        p.buckets.iter().for_each(|b| text.push_str(&format!("  {} {:.1}%", b.name, b.part.share.unwrap_or(0.0) * 100.0)));
        text.push('\n');
    }
    let json = json!({
        "handle": d.handle, "path": n.path, "line": n.line, "type": n.kind.name(), "board": d.board_name,
        "player": actor.map(|p| PLAYERS[p]),
        "pot": pot, "ev_units": n.ev_units,
        "actions": n.actions.iter().map(|x| json!({"label": x.action.label, "token": x.action.token, "action": x.action.action, "frequency": x.frequency, "ev": x.ev})).collect::<Vec<_>>(),
        "buckets": buckets.iter().map(|(l, lo, hi)| json!({"name": l, "lo": lo, "hi": hi})).collect::<Vec<_>>(),
        "players": {"oop": players[0], "ip": players[1]},
        "advantage": {
            "equity": {"oop": round(summary_eq[0], 4), "ip": round(summary_eq[1], 4)},
            "nut_share": {"oop": round(nut_share[0], 4), "ip": round(nut_share[1], 4)},
            "strong_share": {"oop": round(strong_share[0], 4), "ip": round(strong_share[1], 4)},
            "nut_equity": nut,
        },
        "legend": legend(),
        "summary": sentences,
    });
    Ok(Output { json, text })
}

fn freq_sum(aggr: &[usize], freq: &dyn Fn(usize) -> f64) -> f64 {
    aggr.iter().map(|&k| freq(k)).sum()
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

pub fn quiz_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["line"],
        "properties": {
            "handle": {"type": "string"},
            "file": {"type": "string", "description": "Instead of handle: a saved .theta file."},
            "line": {"type": "string", "description": "A decision node, as postflop_node takes it."},
            "hand": {"type": "string", "description": "The hand to play (\"AhKh\"); default: one dealt at random from the range of the player to act, as often as it comes there."},
            "action": {"description": "The action chosen: its index in postflop_node's order, its label (\"Check\", \"Bet 2 (33%)\") or token (\"c\", \"b6\"). Without it the hand is only dealt."},
            "seed": {"type": "integer", "description": "Seed of the deal (repeatable)."},
        }
    })
}

/// Grades a choice: the frequency the solver gives it, the EV loss against the best action,
/// and a verdict ("best": an action with the top EV played 5%+, or any action played 50%+;
/// "good" (played 25%+), "ok" (5-25%), "close" (rare but costs < 1% of the pot), "mistake").
/// `fixed`: the decision is nodelocked, or its player plays as a model. Its mix is what was typed in, not an answer: the EV
/// alone judges ("best", "close", "mistake"). The same rules as the app's trainer.js.
fn grade(strategy: &[f64], evs: &[f64], chosen: usize, pot: f64, fixed: bool) -> Grade {
    let best = (0..evs.len()).filter(|&k| evs[k].is_finite()).max_by(|&x, &y| evs[x].partial_cmp(&evs[y]).unwrap()).unwrap_or(0);
    let mix_ev: f64 = strategy.iter().zip(evs).filter(|(_, e)| e.is_finite()).map(|(s, e)| s * e).sum();
    let loss = if evs[chosen].is_finite() && evs[best].is_finite() { (evs[best] - evs[chosen]).max(0.0) } else { 0.0 };
    let f = strategy[chosen];
    let top = loss <= 1e-9;
    let verdict = if fixed && top || !fixed && (top && f >= 0.05 || f >= 0.5) {
        "best"
    } else if !fixed && f >= 0.25 {
        "good"
    } else if !fixed && f >= 0.05 {
        "ok"
    } else if pot > 0.0 && loss < 0.01 * pot {
        "close"
    } else {
        "mistake"
    };
    Grade {
        chosen, frequency: round(f, 4), best, ev_loss: round(loss, 3), ev_loss_pct_pot: round(loss / pot * 100.0, 2).filter(|_| pot > 0.0), mix_ev: round(mix_ev, 3), verdict,
    }
}

#[derive(Serialize)]
struct Grade {
    chosen: usize,
    frequency: Option<f64>,
    best: usize,
    ev_loss: Option<f64>,
    ev_loss_pct_pot: Option<f64>,
    mix_ev: Option<f64>,
    verdict: &'static str,
}

fn action_index(actions: &[Action], v: &Value) -> Result<usize, String> {
    if let Some(i) = v.as_u64() {
        return if (i as usize) < actions.len() { Ok(i as usize) } else { Err(format!("action {i}: the node has {} actions", actions.len())) };
    }
    let s = v.as_str().ok_or("action: an index, a label or a token")?.trim().to_lowercase();
    actions
        .iter()
        .position(|a| a.label.to_lowercase() == s || a.token.to_lowercase() == s)
        .or_else(|| actions.iter().position(|a| json!(a.action) == s.as_str()))
        .ok_or_else(|| format!("no action \"{s}\" here; the actions: {}", actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>().join(", ")))
}

pub fn quiz(args: &Value) -> Result<Output, String> {
    let a: QuizArgs = crate::parse(args)?;
    let d = node_data(&a.handle, &a.file, &a.line)?;
    let n = &d.node;
    let NodeKind::Decision { player: p, pot, invested, .. } = n.kind else { return Err("the quiz needs a decision node".into()) };
    let side = side_of(&n.rows[p]);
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
                return Err(format!("{h} is not in the range of {} here", PLAYERS[p]));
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
            // As often as it is dealt here: its reach x the opponent's combos it leaves.
            let total: f64 = live.iter().map(|&i| side.dealt[i]).sum();
            let mut target = (x >> 11) as f64 / (1u64 << 53) as f64 * total;
            let mut pick = live[live.len() - 1];
            for &i in &live {
                target -= side.dealt[i];
                if target <= 0.0 {
                    pick = i;
                    break;
                }
            }
            pick
        }
    };
    let actions: Vec<Action> = n.actions.iter().map(|x| x.action.clone()).collect();
    let labels: Vec<&str> = actions.iter().map(|x| x.label.as_str()).collect();
    let cat = categories::categorise(&d.board, (t.high[i], t.low[i]));
    let mut out = json!({
        "handle": d.handle, "path": n.path, "board": d.board_name, "player": PLAYERS[p], "pot": pot + invested[0] + invested[1],
        "hand": combo_name(i), "class": class_name(i), "made": cat.made_name(), "draws": cat.draw_names(),
        "equity": round(side.eq[i], 4),
        "actions": labels,
    });
    let mut text = format!("{} on {}: {} ({}). Actions: {}", PLAYERS[p], d.board_name, combo_name(i), cat.made_name(), labels.join(", "));
    if let Some(v) = &a.action {
        let k = action_index(&actions, v)?;
        let strategy: Vec<f64> = d.strategy.iter().map(|r| r[i]).collect();
        let own: Vec<f64> = d.action_ev.iter().map(|r| r[i]).collect();
        let evs = crate::spots::values_of_hand(&d.handle, &n.path, &combo_name(i), &own, &n.actions)?;
        // "close" is a share of the pot in the unit of the EVs (prize money under a payout model).
        // A nodelock, or a player model on this player (its decisions are not among the spot's own nodelocks).
        let fixed = n.locked || crate::spots::as_model::player(&d.handle) == Some(p);
        let g = grade(&strategy, &evs, k, n.pot_value, fixed);
        text = format!(
            "{}\nYou: {} -> {} (solver plays it {:.0}%, EV loss {:.2}). Solver: {}",
            text,
            labels[k],
            g.verdict,
            strategy[k] * 100.0,
            g.ev_loss.unwrap_or(0.0),
            labels.iter().enumerate().map(|(j, x)| format!("{x} {:.0}% (EV {:.2})", strategy[j] * 100.0, evs[j])).collect::<Vec<_>>().join(", ")
        );
        out["strategy"] = json!(strategy.iter().map(|x| round(*x, 4)).collect::<Vec<_>>());
        out["action_ev"] = json!(evs.iter().map(|x| round(*x, 3)).collect::<Vec<_>>());
        out["grade"] = json!(g);
        if fixed {
            out["note"] = json!("this decision is nodelocked or played as a model: the choice is graded by its EV loss alone, not by the mix");
        }
    }
    Ok(Output { json: out, text })
}

// ---------------------------------------------------------------- postflop_report

/// 44 flops standing for all 22100 (weights: how many flops each stands for), by high card,
/// pairing, suits and connectedness (results/referee_bb_vs_co_20bb/flops44.json).
pub const FLOPS44: [(&str, u32); 44] = [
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
pub fn texture(board: &[u8]) -> Texture {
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
    Texture { high: high.into(), pairing: pairing.into(), suits: suit.into(), connected }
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
    /// Where the flops are solved: cpu, gpu, both (a GPU worker beside the CPU worker) or auto ([`batch_plan`]).
    #[serde(default)]
    device: Option<String>,
    /// Also explain the bets on every flop (`postflop_why` at OOP's first decision and IP's
    /// after a check), added up by kind of hand over the flops.
    #[serde(default)]
    why: bool,
    /// Use the shared report bet menu ([`STANDARD_SIZES`]) instead of the spot's bets.
    #[serde(default)]
    standard_sizes: bool,
    /// The tree's bet menu: "spot" (the spot's bets, the default), "standard" (= `standard_sizes`) or "gtow"
    /// ([`gtow_sizes`]).
    #[serde(default)]
    sizes: Option<String>,
    /// Against a player model (`crate::postflop::model::for_report`): {model, player, aggressor, trust, dir}.
    #[serde(default)]
    villain_model: Option<Value>,
    /// IP's raise against OOP's flop lead where the spot has no sized one ([`REPORT_LEAD_RAISE`]; "" keeps the tree).
    #[serde(default)]
    lead_raise: Option<String>,
}

/// The shared report bet menu ("Standard report sizes"): flop b33 and b75, turn and river b75, no
/// raises. Every report run with `standard_sizes` uses it, so reports of different spots compare.
pub fn standard_sizes() -> Value {
    json!({"flop": {"bet": "33,75", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}})
}

/// GTO Wizard's library flop menu for a single-raised pot (`sizes: "gtow"`), read from the MTTGeneral 40.125bb BTN
/// vs BB library trees (fixtures/gtow/postflop_lib_8max_40bb_btn_bb_*.json; results/report_sizes_2026-12-19): OOP
/// bets 33 % or all-in; IP after a check bets 20 / 33 / 55 / 83 / 125 % or all-in; a raise (either player, either way)
/// is 33 % or 55 % of the pot after calling or all-in, a re-raise all-in. GTO Wizard's turn and river menus (IP 7 turn
/// sizes, river sizes chosen per runout) would need about 14 GB even in compact storage, so below the flop the report
/// tree keeps one size: bet 75 % or all-in, raises all-in, no leads into the flop's aggressor. Cap 3, GTO Wizard's
/// all-in threshold (0.65 of the stack on the flop and turn).
pub fn gtow_sizes([first, last]: &[String; 2]) -> Value {
    let later = json!({"bet": "75,a", "donk": "", "raise": "a"});
    let raise = "33,55,a | a";
    json!({first: {"flop": {"bet": "33,a", "raise": raise}, "turn": later, "river": later},
           last: {"flop": {"bet": "20,33,55,83,125,a", "raise": raise}, "turn": later, "river": later}})
}

pub fn report_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["spot"],
        "properties": {
            "spot": {"type": "object", "description": "postflop_solve's arguments without board: pot, stack, oop_range, ip_range, bets, cap, accuracy (default 1.5 here), accuracy_of (\"largest gain\": each flop stops when both players' mistakes are within the accuracy; \"mean gain\": when their average is), settle (default true here: each flop stops at the accuracy only once OOP's first decision and IP's after a check have settled; false: the accuracy alone), max_iterations and time_limit (with settle a safety cap only, default 6000 iterations and 3600 s a flop; a flop stopped there unsettled has settled false and settle_warning in its row; without settle max_iterations defaults to 300), equity, rake ... Small trees and low accuracy keep a report quick."},
            "flops": {"description": "\"flops44\" (default: 44 flops weighted to stand for all 22100), \"quick\" (13 of them), \"flops1755\" (every strategically different flop, weighted), \"subsetN\" (N flops drawn from the 1755 in proportion to weight in texture order, e.g. \"subset47\", \"subset95\", \"subset184\": theta's own subsets), or a list of flops [\"Kh7d2c\", ...] (weight 1 each) or [[flop, weight], ...]."},
            "limit": {"type": "integer", "description": "Only the first N flops (the heaviest first for flops44)."},
            "estimate_only": {"type": "boolean", "default": false, "description": "Build the first flop's tree, time a few iterations, and estimate the whole report's time and memory."},
            "refresh": {"type": "boolean", "default": false, "description": "Solve again even if this report is in the cache (the server keeps reports in memory)."},
            "why": {"type": "boolean", "default": false, "description": "Also explain the bets (postflop_why) at OOP's first decision and IP's after a check on every flop, and add them up by kind of hand (made hand or draw) over the flops (why.oop, why.ip_after_check): each kind's share, how often it bets and what the bet gains per betting combo (value, bluff, denial, draw and the costs). A flop where the player checks or bets under 5 % is left out (its split would be guesses). Adds a split per flop (seconds on a small tree)."},
            "threads": {"type": "integer", "description": "Threads for each solve (0 = all)."},
            "device": {"type": "string", "enum": ["auto", "cpu", "gpu", "both"], "default": "auto",
                       "description": "Where the flops are solved. cpu: every flop on the CPU. gpu: every flop on the GPU (postflop_solve's device gpu, one at a time). both: a GPU worker takes whole flops beside the CPU worker (the CPU worker gets the other cores; each worker's memory limit leaves room for the other's tree); where it cannot run (no GPU, a villain_model trusted below 1, one flop, trees that do not fit twice, storage other than f32), the CPU worker alone, with the reason. auto (or THETA_BATCH_DEVICE): both where theta tune measured it faster for flop reports (not with a villain_model: not measured), else the CPU worker alone (each flop's own device auto as postflop_solve's). run_device says what ran and why; each row's device which device solved that flop."},
            "villain_model": {"type": "object", "additionalProperties": false, "required": ["model"],
                              "description": "Against a player model: on every flop the model's postflop tendencies are locked onto one player (postflop_play_as_model) and the spot is solved again, so the report shows how to play against that player (the other player adapts). trust below 1: the other player trusts the read that much (postflop_trust); each flop's villain_model holds the readout, and solved_again where that second solve ran (device, iterations, exploitability_pct; exact_best_response: the model fixes every decision, so the answer is one CPU walk). Flops that do not fit in f32 are solved in compact_avg (CPU only), else compact (storage_note: fitted to the last strategy); the memory counts the model's nodelocks. size_warning (in the report and in the row): the player almost never bets there in the solve and the model has no bet_size_pct, so its sizes come from solver noise: give it one.",
                              "properties": {"model": {"type": ["string", "object"], "description": "A model name or profile."},
                                             "player": {"type": "string", "enum": ["oop", "ip"], "default": "ip", "description": "Who plays as the model."},
                                             "aggressor": {"type": "string", "enum": ["oop", "ip", "none"], "default": "none", "description": "The preflop raiser."},
                                             "trust": {"type": "number", "minimum": 0, "maximum": 1, "description": "How far the model is believed: 0 not at all, 1 fully."},
                                             "fit": {"type": "string", "enum": ["folds", "ev", "scale"], "default": "folds", "description": "As postflop_play_as_model's."},
                                             "dir": {"type": "string"}}},
            "lead_raise": {"type": "string", "default": REPORT_LEAD_RAISE, "description": "IP's raise against OOP's flop lead, % of the pot after calling, added where the spot's IP flop raises have no sized raise (only all-in, or none; later raises all-in): a lead IP can answer only all-in is a block bet the tree cannot punish. GTO Wizard's library trees raise 33 % or 55 %. \"\": the spot's tree as given."},
            "standard_sizes": {"type": "boolean", "default": false, "description": "Standard report sizes: replace the spot's bets (and cap) with the shared report bet menu (flop b33 and b75, turn and river b75, no raises; returned as standard_sizes), so reports of different spots use one menu. false: the spot's own sizes (the same menu when the spot gives none). The same as sizes \"standard\"."},
            "sizes": {"type": "string", "enum": ["spot", "standard", "gtow"], "default": "spot", "description": "The tree's bet menu. spot: the spot's bets (standard sizes when it gives none). standard: as standard_sizes. gtow: GTO Wizard's library flop menu for a single-raised pot (OOP bets 33 % or all-in; IP after a check 20 / 33 / 55 / 83 / 125 % or all-in; raises 33 / 55 % of the pot after calling or all-in, re-raises all-in), below the flop one size (bet 75 % or all-in, raises all-in, no leads), cap 3, all-in at 65 % of the stack on the flop and turn; returned as size_menu."},
        }
    })
}

type Reports = Registry<String, Report>;

/// Finished reports by their question (the resource manager's registry `study.reports`): the
/// `THETA_REPORT_CACHE` (default 64) used last, within `THETA_REPORT_CACHE_MB` (default 256) of JSON.
fn cache() -> &'static Reports {
    static C: OnceLock<&'static Reports> = OnceLock::new();
    C.get_or_init(|| {
        let entries = registry::setting(&theta_runtime::environment::REPORT_CACHE, 64).max(1) as usize;
        let mb = registry::setting(&theta_runtime::environment::REPORT_CACHE_MB, 256);
        Registry::new("study.reports", Limits { max_entries: entries, max_bytes: mb << 20, idle: None }).global()
    })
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
        return Err(theta_runtime::fault::said::no_flops().text("no flops"));
    }
    Ok(list)
}

/// A report's accuracy where the call names none (% of the pot).
pub const REPORT_ACCURACY_PCT: f64 = 1.5;

fn report_defaults(spot: &Value) -> Result<Value, String> {
    let mut s = spot.clone();
    let m = s.as_object_mut().ok_or("spot: an object of postflop_solve's arguments")?;
    if m.contains_key("board") {
        return Err("spot: leave out board (the report sets each flop)".into());
    }
    m.entry("accuracy").or_insert(json!(REPORT_ACCURACY_PCT));
    m.entry(Rule::KEY).or_insert(json!(Rule::default()));
    // Each flop stops at the target only once its first decisions have settled (crate::settle), so the cap is
    // only a safety net: REPORT_SETTLE_MAX_ITERATIONS iterations and REPORT_FLOP_SECONDS seconds a flop. Without the
    // check, the old fixed 300.
    const SETTLE: &str = "settle";
    m.entry(SETTLE).or_insert(json!(true));
    let settling = !matches!(m[SETTLE], Value::Null | Value::Bool(false));
    m.entry("max_iterations").or_insert(json!(if settling { REPORT_SETTLE_MAX_ITERATIONS } else { 300 }));
    if settling {
        m.entry("time_limit").or_insert(json!(REPORT_FLOP_SECONDS));
    }
    m.entry("bets").or_insert(standard_sizes());
    m.remove("handle");
    m.remove("save");
    m.remove("hands");
    Ok(s)
}

/// The spot a report solves on each flop.
pub(crate) fn spot_of_a_report(args: &Value) -> Result<Value, String> {
    report_spot(&crate::parse(args)?)
}

/// The spot a report solves (defaults and standard sizes applied) and how many flops it asks for:
/// the report queue's time estimate goes by these.
pub fn report_plan(args: &Value) -> Result<(Value, usize), String> {
    let a: ReportArgs = crate::parse(args)?;
    let spot = report_spot(&a)?;
    Ok((json!({"spot": spot, "why": a.why}), flop_list(&a)?.len()))
}

/// The first flop of a report as `postflop_solve` is asked for it.
pub fn first_spot(args: &Value) -> Result<Value, theta_runtime::error::Error> {
    let a: ReportArgs = crate::parse(args)?;
    let mut spot = report_spot(&a)?;
    spot["board"] = json!(flop_list(&a)?[0].0);
    Ok(spot)
}

/// Puts a named bet menu ("standard", "gtow"; "spot" leaves the spot as it is) into a report's spot: its bets, cap and
/// (gtow) all-in threshold.
pub fn apply_size_menu(spot: &mut Value, menu: &str) -> Result<(), String> {
    match menu {
        "spot" => {}
        "standard" => {
            spot["bets"] = standard_sizes();
            spot["cap"] = json!(2);
        }
        "gtow" => {
            spot["bets"] = gtow_sizes(&two_players_of(spot)?);
            spot["cap"] = json!(3);
            spot["allin_commit"] = json!({"flop": 0.65, "turn": 0.65});
        }
        other => return Err(format!("sizes: \"spot\", \"standard\" or \"gtow\", not \"{other}\"")),
    }
    Ok(())
}

/// The report's bet menu: "spot", "standard" or "gtow" (`sizes`, or `standard_sizes`).
fn size_menu(a: &ReportArgs) -> Result<&'static str, String> {
    let named = match a.sizes.as_deref() {
        None => None,
        Some("spot") => Some("spot"),
        Some("standard") => Some("standard"),
        Some("gtow") => Some("gtow"),
        Some(other) => return Err(format!("sizes: \"spot\", \"standard\" or \"gtow\", not \"{other}\"")),
    };
    match (named, a.standard_sizes) {
        (Some(n), true) if n != "standard" => Err(format!("standard_sizes with sizes \"{n}\": give one of them")),
        (Some(n), _) => Ok(n),
        (None, true) => Ok("standard"),
        (None, false) => Ok("spot"),
    }
}

fn report_spot(a: &ReportArgs) -> Result<Value, String> {
    let mut spot = report_defaults(&a.spot)?;
    apply_size_menu(&mut spot, size_menu(a)?)?;
    let lead = a.lead_raise.clone().unwrap_or_else(|| REPORT_LEAD_RAISE.to_string());
    if !lead.trim().is_empty() {
        let players = two_players_of(&spot)?;
        let bets = spot.as_object_mut().ok_or("spot: an object")?.entry("bets").or_insert(json!({}));
        bets::by_street(bets, &players, &bets::STREETS);
        with_lead_raise(bets, &players[1], lead.trim());
    }
    // (Here already, so that the report says it.)
    crate::spots::min_bet::fill(&mut spot)?;
    Ok(spot)
}

/// The safety cap of a report's flop with the settled-root check (the check stops it long before on most flops).
pub const REPORT_SETTLE_MAX_ITERATIONS: u64 = 6000;
/// ... and its clock, seconds a flop.
pub const REPORT_FLOP_SECONDS: f64 = 3600.0;
/// IP's raise against OOP's flop lead, % of the pot after calling, where the spot's IP flop raises have no sized
/// raise (only all-in, or none): GTO Wizard's library trees raise 33 % or 55 % (the fixtures' BB raise against a
/// c-bet; results/settled_root_2026-12-18), and a lead IP can answer only all-in is a block bet the tree cannot punish.
pub const REPORT_LEAD_RAISE: &str = "55";

/// The raises `player` has on the flop in the menus `bets`, by his own or by both players' list; None: the engine's default.
pub(crate) fn flop_raise(bets: &Value, player: &str) -> Option<Value> {
    let of = |menu: Option<&Value>| menu?.get(FLOP)?.get("raise").cloned();
    of(bets.get(player)).or_else(|| of(Some(bets)))
}

/// `player`'s own flop menu in `bets`, put there as `otherwise` where he has none.
pub(crate) fn flop_menu<'a>(bets: &'a mut Value, player: &str, otherwise: Value) -> &'a mut Value {
    fn object(v: &mut Value, otherwise: Value) -> &mut Value {
        if !v.is_object() {
            *v = if otherwise.is_object() { otherwise } else { json!({}) };
        }
        v
    }
    object(&mut object(object(bets, Value::Null), Value::Null)[player], Value::Null);
    object(&mut bets[player][FLOP], otherwise)
}

const FLOP: &str = "flop";

/// Gives IP a sized first raise on the flop (`lead`, % of the pot after calling) where its flop raises have none,
/// keeping its all-in and making later raises all-in. A spot whose IP raises have a size is left as it is.
fn with_lead_raise(bets: &mut Value, last_to_act: &str, lead: &str) {
    let text = match flop_raise(bets, last_to_act) {
        // Not given: the engine's default raise (60 %) has a size.
        None => return,
        Some(Value::String(t)) => t,
        // A list by level: only touched when its first level has no size.
        Some(Value::Array(levels)) => {
            let first = levels.first().map(|x| x.to_string()).unwrap_or_default();
            if first.split(|c: char| !(c.is_ascii_digit() || c == '.')).any(|t| t.parse::<f64>().is_ok()) {
                return;
            }
            first
        }
        Some(_) => return,
    };
    let first = text.split('|').next().unwrap_or("");
    if first.split(',').any(|t| t.trim().parse::<f64>().is_ok()) {
        return;
    }
    let allin = first.to_ascii_lowercase().contains('a');
    let raise = if allin { format!("{lead},a | a") } else { format!("{lead} | a") };
    let both = bets[FLOP].clone();
    flop_menu(bets, last_to_act, both)["raise"] = json!(raise);
}

pub fn report(args: &Value) -> Result<Output, String> {
    let made = make(args)?;
    Ok(match made {
        Made::Estimate(out) => out,
        Made::Report(r) => Output { text: r.text(), json: json!(r) },
    })
}

/// [`report`], for who reads it.
pub(crate) fn make_report(args: &Value) -> Result<Report, String> {
    match make(args)? {
        Made::Report(r) => Ok(*r),
        Made::Estimate(_) => Err("the report was only estimated".into()),
    }
}

enum Made {
    Estimate(Output),
    Report(Box<Report>),
}

fn make(args: &Value) -> Result<Made, String> {
    // The queue's too: a calibration in the background stops for it.
    let _solving = theta_runtime::tuning::solving();
    // The files the spot names are read once, for every flop and for the key below.
    let a: ReportArgs = crate::parse(&crate::inputs::resolve("postflop_report", args)?)?;
    let mut spot = report_spot(&a)?;
    let unpruned = crate::spots::weight::prune_as_run(&mut spot);
    let spot = spot;
    let asked = flop_list(&a)?;
    let n_asked = asked.len();
    // The device asked for too: the report says where its flops were solved.
    let device = a.device.as_deref().filter(|d| *d != "auto");
    let key = serde_json::to_string(&json!({"spot": spot, "flops": asked, "why": a.why, "villain_model": a.villain_model, "device": device})).unwrap_or_default();
    // Before anything is solved: the flops no hands can be dealt on are left out, and listed.
    let crate::spots::faults::Dealable { flops, skipped } = crate::spots::faults::dealable(&spot, asked)?;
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

    let own = ReportSpot::of(&spot).map_err(theta_runtime::error::invalid_arguments)?;
    let model = VillainModel::of(a.villain_model.as_ref())?;
    let model = model.as_ref();
    if let Some(vm) = model {
        check_model(vm, &own)?;
    }
    // The first solved flop's game by name, for the report's file.
    let in_words = std::sync::OnceLock::new();
    let solve_spot = |args: &Value| crate::spots::with_storage_for(after_solve(model), || crate::spots::solve_and_read(args)).map(|x| x.0);

    if a.estimate_only {
        let mut s = solve_args(&flops[0].0, "study-report-estimate");
        s["estimate_only"] = json!(true);
        let est = solve_spot(&s)?.estimate()?;
        let per = est.est_seconds;
        // Monotone and paired flops differ; flops44 is mostly two-tone and rainbow: the first flop stands for all.
        let total = per * flops.len() as f64;
        let mut out = json!({"estimate_only": true, "flops": flops.len(), "per_flop_seconds": round(per, 1),
            "total_seconds": round(total, 0), "memory_bytes": est.memory_bytes, "fits_in_memory": est.fits_in_memory,
            "threads": est.threads, "cached": cache().contains(key.as_str()), "estimate": est});
        let mut text = format!("{} flops, about {:.0} s each: {:.0} min in all; {:.0} MB per tree (one at a time)", flops.len(), per, total / 60.0, est.memory_bytes as f64 / 1e6);
        if !skipped.is_empty() {
            out["skipped_flops"] = json!(skipped);
            text.push_str(&crate::spots::faults::skipped_text(&skipped).map_or(String::new(), |t| format!("\n{t}")));
        }
        return Ok(Made::Estimate(Output { json: out, text }));
    }
    if !a.refresh {
        if let Some(r) = cache().get(key.as_str()) {
            // One answer serves whoever asked for prune and whoever did not (the key holds what runs): the warning is this call's.
            return Ok(Made::Report(Box::new(Report { cached: true, prune_warning: unpruned, ..r })));
        }
    }

    let outer = control::current();
    let cancel = outer.as_ref().map(|c| c.cancel.clone()).unwrap_or_default();
    let started = std::time::Instant::now();
    let rows: Arc<Mutex<Vec<(usize, Row)>>> = Arc::default();
    let n = flops.len();
    let plan = batch_plan(&a, model, &flops, threads, &solve_args)?;
    // Each worker's own settings on top of the flop's arguments: device, threads, memory limit.
    let worker_args = |mut s: Value, on_gpu: bool| -> Value {
        let w = if on_gpu { &plan.gpu } else { &plan.cpu };
        for (k, v) in w.as_object().into_iter().flatten() {
            s[k] = v.clone();
        }
        s
    };
    let done = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // One flop: Ok(Some(row)), Ok(None) when cancelled.
    let solve_flop = |k: usize, on_gpu: bool| -> Result<Option<Row>, String> {
        let (flop, weight) = &flops[k];
        let progress = outer.as_ref().and_then(|c| c.progress.clone());
        let flop_s = flop.clone();
        let rows_p = rows.clone();
        let skipped_p = skipped.clone();
        let done_p = done.clone();
        let max_it = own.max_iterations.unwrap_or(300.0).max(1.0);
        let acc = own.accuracy.unwrap_or(REPORT_ACCURACY_PCT);
        let elapsed0 = started.elapsed().as_secs_f64();
        let with_model = model.is_some();
        // The control of the flop's solve (`again` false) and of the solve against the model after it: on the GPU
        // worker's thread nothing else carries the report's cancel. With a model each counts as half of the flop.
        let inner = |again: bool| Control {
            cancel: cancel.clone(),
            progress: progress.clone().map(|p| {
                let (flop_s, rows_p, done_p, skipped_p) = (flop_s.clone(), rows_p.clone(), done_p.clone(), skipped_p.clone());
                let f: control::ProgressFn = Arc::new(move |v: &Value| {
                    // (A report that is none of the solve loop's says nothing of how far it is.)
                    let Solving { iterations, exploitability_pct, sides } = Solving::deserialize(v).unwrap_or_default();
                    let ex = exploitability_pct.unwrap_or(f64::NAN);
                    let mut frac = (iterations.unwrap_or(0.0) / max_it).min(1.0);
                    if ex.is_finite() && ex > 0.0 && acc > 0.0 {
                        frac = frac.max((1.0 - (ex / acc).log10().max(0.0) / 2.0).clamp(0.0, 1.0) * 0.9);
                    }
                    if with_model {
                        frac = (frac + again as u8 as f64) / 2.0;
                    }
                    let done = done_p.load(Ordering::Relaxed) as f64 + frac;
                    let el = elapsed0.max(started.elapsed().as_secs_f64());
                    let left = if done > 0.05 { el / done * (n as f64 - done) } else { f64::NAN };
                    p(&with_skipped(json!({"status": format!("flop {}/{} {}{}{}", k + 1, n, flop_s, if again { " vs the model" } else { "" }, if on_gpu { " (GPU)" } else { "" }), "fraction": done / n as f64,
                              "done_flops": done_p.load(Ordering::Relaxed), "flops": n, "elapsed_s": round(el, 1), "remaining_s": round(left, 0),
                              "exploitability_pct": exploitability_pct, "worst_gain": sides.worst_gain, "weaker_side": sides.weaker_side, "partial": in_order(&rows_p.lock().unwrap())}), &skipped_p));
                });
                f
            }),
        };
        // Unique per call: two reports running at once (two GUI tabs, parallel tests) must not share or close each other's solves.
        static REPORT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let handle = format!("study-report-{}-{k}", REPORT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let flop_started = std::time::Instant::now();
        let args = worker_args(solve_args(flop, &handle), on_gpu);
        // The GPU worker's solves are on the GPU or refused: a refusal, or a GPU that fails midway, hands the flop to the
        // CPU worker (which solves it from the start) rather than solving it here on the GPU worker's few threads.
        let r = control::under(inner(false), || if on_gpu { crate::spots::with_required_device(|| solve_spot(&args)) } else { solve_spot(&args) });
        let done = match r.and_then(|r| r.done()) {
            Ok(d) => d,
            Err(e) => {
                let _ = crate::spots::close(&json!({"handle": handle}));
                // Stopped before this flop had a strategy: the report is of the flops before it.
                return if cancel.load(Ordering::Relaxed) { Ok(None) } else { Err(theta_runtime::fault::within(flop, &e)) };
            }
        };
        if done.run.cancelled || cancel.load(Ordering::Relaxed) {
            let _ = crate::spots::close(&json!({"handle": handle}));
            return Ok(None);
        }
        let node = |line: &str, hands: bool| node_at(&Some(handle.clone()), &None, line, hands).map(|x| x.1);
        // Against a player model: lock it on, solve again, read the new root.
        let (root, mut against) = match model {
            Some(vm) => {
                let again = || crate::spots::as_model::for_report(&handle, vm.clone(), acc, max_it as u64);
                let applied = control::under(inner(true), || if on_gpu { crate::spots::with_required_device(again) } else { again() }).and_then(|m| node("", false).map(|n| (n, Some(m))));
                // Stopped during the solve against the model: a half-solved answer is no row.
                if cancel.load(Ordering::Relaxed) {
                    let _ = crate::spots::close(&json!({"handle": handle}));
                    return Ok(None);
                }
                match applied {
                    Ok(x) => x,
                    Err(e) => {
                        let _ = crate::spots::close(&json!({"handle": handle}));
                        return Err(theta_runtime::fault::within(flop, &format!("villain_model: {e}")));
                    }
                }
            }
            None => (done.root, None),
        };
        let run = done.run;
        let after_check = node("c", true).ok().filter(|n| matches!(n.kind, NodeKind::Decision { .. }));
        // WHY at both first decisions, when the player both checks and bets there.
        let why_at = |line: &str| -> Option<Why> {
            let ask = WhyArgs { handle: handle.clone(), line: line.into(), base: None, target: None, hands: false, threads: None, aside: false };
            let (why, _) = a.why.then(|| explain(ask).ok()).flatten().filter(|(w, _)| w.base.solved && w.target.solved)?;
            // Parts as shares of the starting pot, so flops (and reports) add up; under a payout model of what it is worth in prizes, as the
            // parts are.
            let pot = root.pot_value.max(crate::tolerances::NOT_ZERO);
            let share = |parts: Named<Option<f64>>| parts.0.into_iter().map(|(p, x)| (p, x.and_then(|x| round(x / pot, 5)))).collect();
            let lines = why.lines.into_iter().map(|l| WhyLine { parts: share(l.parts), bet_parts: share(l.bet_parts), ..l }).collect();
            Some(Why { target: why.target.label, lines })
        };
        let [oop, ip] = root.values.each_ref();
        let first = First {
            equity: oop.eq, ev: oop.ev, eqr: oop.eqr, actions: TakenOnFlop::all(&root), why: why_at(""),
            // By coarse hand class (categories::GROUPS), as IP's reply below.
            by_class: node("", true).ok().and_then(|n| ClassTaken::of(&n)),
        };
        let reply = AfterCheck {
            equity: ip.eq, ev: ip.ev, eqr: ip.eqr, actions_after_check: after_check.as_ref().map(TakenOnFlop::all), by_class_after_check: after_check.as_ref().and_then(ClassTaken::of), why_after_check: why_at("c"),
        };
        in_words.get_or_init(|| crate::spots::in_words(&handle));
        let _ = crate::spots::close(&json!({"handle": handle}));
        let board = board_arg(flop)?;
        let estimate = run.estimate.flatten();
        if let Some(m) = against.as_mut().filter(|_| estimate.as_ref().is_some_and(keeps_last_strategy)) {
            m.fitted_to = Some(LAST_STRATEGY.into());
        }
        // (With a villain model, its solve again must have settled too.)
        let settled = run.settle.as_ref().map(|s| s.settled && against.as_ref().and_then(|m| m.settled) != Some(false));
        let settle_warning = run.settle_warning.or_else(|| against.as_ref()?.settle_warning.clone()?).filter(|_| settled.is_some());
        let row = Row {
            flop: flop.clone(), weight: *weight, texture: texture(&board), oop: first, ip: reply,
            exploitability_pct: done.exploitability_pct, worst_gain: done.sides.worst_gain, weaker_side: done.sides.weaker_side, iterations: done.iterations,
            seconds: round(flop_started.elapsed().as_secs_f64(), 1), villain_model: against,
            // (Compact_avg, no room for the nodelocks; the GPU refused this flop or failed on it.)
            device_note: run.device_note.flatten().filter(|_| with_model || plan.report.used == "gpu" && run.device == "cpu"),
            device: run.device, storage: estimate.map(|e| e.storage), bunching_warning: run.bunching.and_then(|b| b.doubt.warning), cfr_variant: run.cfr_variant,
            settled, root_movement_pp: run.settle.map(|s| s.movement_pp.and_then(|x| round(x, 2))), settle_warning,
        };
        Ok(Some(row))
    };
    // The workers (theta_runtime::workers, shared with the other batch paths): the CPU worker takes flops from the
    // front, the GPU worker from the back, only while the CPU worker would not finish the rest before it (by the times
    // so far), so the last flops do not wait on the slower device. A flop the GPU refuses (DEVICE_REFUSED) goes back to
    // the CPU worker and the GPU worker stops.
    use theta_runtime::workers::{Job, Plan, Worker};
    let job = |k: usize, w: Worker| -> Job<()> {
        let on_gpu = w == Worker::Gpu;
        match solve_flop(k, on_gpu) {
            Ok(Some(row)) => {
                let mut rs = rows.lock().unwrap();
                rs.push((k, row));
                let finished = rs.len();
                done.store(finished, Ordering::Relaxed);
                if let Some(pr) = outer.as_ref().and_then(|c| c.progress.clone()) {
                    let el = started.elapsed().as_secs_f64();
                    pr(&with_skipped(json!({"status": format!("{finished}/{n} flops"), "fraction": finished as f64 / n as f64, "done_flops": finished, "flops": n,
                               "elapsed_s": round(el, 1), "remaining_s": round(el / finished as f64 * (n - finished) as f64, 0),
                               "partial": in_order(&rs)}), &skipped));
                }
                Job::Done(())
            }
            Ok(None) => Job::Stop,
            Err(e) if on_gpu && e.contains(crate::spots::DEVICE_REFUSED) => Job::Refused(e.split_once(crate::spots::DEVICE_REFUSED).map_or(e.clone(), |x| x.1.to_string()).into()),
            Err(e) => Job::Failed(e.into()),
        }
    };
    let outcome = theta_runtime::workers::run(n, Plan { cpu_workers: 1, gpu_worker: plan.gpu_worker }, &cancel, job, |_| {});
    if let Some(e) = outcome.failure {
        return Err(e.into());
    }
    let rows = in_order(&rows.lock().unwrap());
    let on = |d: Wanted| rows.iter().filter(|r| r.device == d.name()).count();
    let by_device = ByDevice { cpu: on(Wanted::Cpu), gpu: on(Wanted::Gpu), both: on(Wanted::Both) };
    let on_gpu = by_device.gpu + by_device.both > 0;
    let run_device = RunDevice { gpu_worker_stopped: outcome.gpu_refused, flops_by_device: Some(by_device), ..plan.report };
    let (mut standard_sizes, mut size_menu_used) = (None, None);
    match size_menu(&a)? {
        "standard" => standard_sizes = Some(self::standard_sizes()),
        "gtow" => size_menu_used = Some(json!({"sizes": "gtow", "bets": gtow_sizes(&two_players_of(&spot)?)})),
        _ => {}
    }
    let villain_model = model.map(|vm| Ok::<_, String>(Played {
        model: vm.name(), player: vm.player.clone().unwrap_or_else(|| "ip".into()), trust: vm.trust.clone(),
        fit: crate::models::postflop::Fit::parse(&vm.fit)?.name().into(),
        note: "the farther a told rate is from the solve's own, the rougher the numbers: which hands make up the difference is settled less by the solve".into(),
    })).transpose()?;
    let of_flops = |which: &dyn Fn(&Row) -> bool| rows.iter().filter(|r| which(r)).map(|r| r.flop.clone()).collect::<Vec<_>>();
    let narrow = of_flops(&|r| r.bunching_warning.is_some());
    let mut by_storage = std::collections::BTreeMap::<String, usize>::new();
    rows.iter().filter_map(|r| r.storage.clone()).for_each(|s| *by_storage.entry(s).or_default() += 1);
    let count = |which: &dyn Fn(&Against) -> bool| rows.iter().filter_map(|r| r.villain_model.as_ref()).filter(|m| which(m)).count();
    let (last, unlocked) = (count(&|m| m.fitted_to.is_some()), count(&|m| m.locks_nothing()));
    let guessed: Vec<(&str, &str)> = rows.iter().filter_map(|r| Some((r.flop.as_str(), r.villain_model.as_ref()?.size_warning.as_deref()?))).collect();
    let mut notes = theta_runtime::file_notes::Notes::default();
    notes.solved(theta_runtime::file_notes::Stretch {
        algorithm: None,
        device: run_device.used.clone(),
        gpu_kernel: None,
        not_on_the_gpu: run_device.why.clone().filter(|_| !on_gpu),
        gpu: on_gpu.then(crate::spots::gpu_identity).flatten().map(|g| g.text),
        threads: theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::Postflop, threads as usize),
        memory_limit: theta_preflop::resources::memory_limit(None),
        unit: "flops",
        iterations: (0, rows.len() as u64),
        seconds: started.elapsed().as_secs_f64(),
    });
    let (game, tournament) = in_words.into_inner().flatten().map_or((None, None), |(mut game, tournament)| {
        game["board"] = json!("each of the flops");
        (Some(game), Some(tournament).filter(|t| !t.is_null()))
    });
    let averages = Averages::of(&rows);
    let report = Report {
        in_short: InShort::of(&averages, &rows, &own), averages,
        spot: spot.clone(), standard_sizes, size_menu: size_menu_used, villain_model,
        unsettled_flops: rows.iter().any(|r| r.settled.is_some()).then(|| of_flops(&|r| r.settled == Some(false))),
        bunching: crate::spots::bunching::of_solves(&a.spot), narrow_fold_flops: (!narrow.is_empty()).then_some(narrow), flops_asked: n_asked,
        skipped_flops: (!skipped.is_empty()).then_some(skipped), flops_by_storage: by_storage,
        accuracy_of: own.stops_by(),
        quality: crate::worst_gain::quality(&rows),
        least_exact: crate::worst_gain::least_exact(&rows),
        storage_note: (last > 0).then(|| format!("{last} of {} flops keep the last strategy, not the average (storage compact or low_memory), and the model is fitted to it: it bets as often as told, but maybe other hands and sizes, so EVs can differ from an f32 report's by more than the solves' accuracy (a bet_size_pct in the model fixes the size)", rows.len())),
        size_warning: guessed.first().map(|(flop, why)| format!("the model's bet sizes come from solver noise on {} of {} flops ({}). {flop}: {why}", guessed.len(), rows.len(), guessed.iter().map(|x| x.0).collect::<Vec<_>>().join(", "))),
        model_warning: (unlocked > 0).then(|| format!("the player model has no number for any decision of its player on {unlocked} of {} flops: nothing is nodelocked there", rows.len())),
        prune_warning: unpruned, game, tournament, solved_with: json!(notes.solved_with), run_device, seconds: round(started.elapsed().as_secs_f64(), 1), cancelled: outcome.stopped, cached: false,
        flops: rows,
    };
    if !report.cancelled && !report.flops.is_empty() {
        let bytes = serde_json::to_vec(&report).map_or(0, |b| b.len() as u64);
        cache().insert(key, report.clone(), bytes);
    }
    Ok(Made::Report(Box::new(report)))
}

/// A solve's progress, as the report's own passes it on.
#[derive(Deserialize, Default)]
struct Solving {
    iterations: Option<f64>,
    exploitability_pct: Option<f64>,
    #[serde(flatten)]
    sides: Sides,
}

/// Of a row whose storage keeps no average for a model to be fitted to.
const LAST_STRATEGY: &str = "last strategy";

/// A running report's progress with the flops it left out, if any: they are known before the first is solved.
fn with_skipped(mut progress: Value, skipped: &[Skipped]) -> Value {
    if !skipped.is_empty() {
        progress["skipped_flops"] = json!(skipped);
    }
    progress
}

/// The rows of the flops solved so far, in flop order (workers finish out of order).
fn in_order(rows: &[(usize, Row)]) -> Vec<Row> {
    let mut v: Vec<&(usize, Row)> = rows.iter().collect();
    v.sort_by_key(|(k, _)| *k);
    v.into_iter().map(|(_, r)| r.clone()).collect()
}

/// Copies of a tree's lock list alive at once while a GPU run is set up: the list built on the host, as much again for
/// its spare capacity (it grows by doubling), and its buffer (Metal); with CubeCL the kernel's table, its spare capacity
/// and the table as bytes too. Measured on lavapipe: a model adds 764 MB where this counts 778
/// (results/report_locked_gpu_2026-12-24).
pub(crate) const GPU_LOCK_LISTS: u64 = if cfg!(all(feature = "gpu", target_os = "macos")) { 3 } else { 6 };

/// The GPU worker's memory beyond the model's locks, bytes, for a full tree of `full` bytes, at the least. Metal shares the game's rows:
/// 1.5x the tree. CubeCL copies them; where the copies take the host's memory (`copied`: a software or an integrated
/// GPU) that is 2x the tree and 320 MB for the driver and its compiled kernels, whatever the tree. Measured on lavapipe,
/// one flop: 403 MB for a tree of 88, 572 to 689 for 203, 934 to 1,067 for 377 (results/report_locked_gpu_2026-12-24).
fn gpu_worker_bytes(full: f64, copied: bool) -> f64 {
    if copied { 2.0 * full + 320e6 } else { 1.5 * full }
}

/// How a report's flops are solved ([`batch_plan`]).
struct BatchPlan {
    /// A GPU worker beside the CPU worker.
    gpu_worker: bool,
    /// Settings each worker puts on its flops' arguments (device, threads, memory_mb).
    cpu: Value,
    gpu: Value,
    report: RunDevice,
}

/// Why a report against the player model `vm` is not shared between the workers (None: it is). The GPU kernels run
/// nodelocked solves (results/gpu_parity_2026-12-21), so only what they do not run is refused (what auto has no measurement
/// for, it does not choose: `tuning::batch_device`). A model that fixes every decision of its player is shared too: the flop's own solve is the GPU's,
/// the answer after it one walk on the CPU (whether a model does so is known only once the tree is built).
fn model_refusal(vm: &VillainModel) -> Option<String> {
    let trust = vm.partly_trusted()?;
    Some(format!("the villain_model is trusted {:.0}%: a partly trusted read is solved on the CPU (no GPU kernel runs that game)", trust * 100.0))
}

/// Whether a solve (its `estimate`) keeps only the last strategy, no average: compact and low_memory, not compact_avg.
fn keeps_last_strategy(e: &Estimate) -> bool {
    e.storage == Storage::Compact.name() || (e.storage == Storage::F32.name() && e.low_memory)
}

/// What a report does with a flop's solve, for its automatic storage.
fn after_solve(model: Option<&VillainModel>) -> crate::spots::After {
    match model {
        None => crate::spots::After::Any,
        Some(vm) if vm.partly_trusted().is_some() => crate::spots::After::TrustedRead(vm.player_index().unwrap_or(1)),
        Some(vm) => crate::spots::After::Nodelocks(vm.player_index().unwrap_or(1)),
    }
}

/// Refuses what a report against the player model `vm` cannot do with `spot`, before anything is solved: these came after
/// the first flop's solve, as the model was put on it.
fn check_model(vm: &VillainModel, spot: &ReportSpot) -> Result<(), String> {
    if !spot.thetas() {
        return Err("villain_model: play as model needs theta's kernel (algorithm \"theta\", the default)".into());
    }
    vm.player_index().map_err(|e| format!("villain_model: {e}"))?;
    crate::models::postflop::Fit::parse(&vm.fit).map_err(|e| format!("villain_model: {e}"))?;
    let profile = crate::models::resolve(vm.model.as_ref().unwrap_or(&Value::Null), vm.dir.as_deref());
    profile.and_then(|p| crate::models::must_play(&p, crate::models::Part::Postflop)).map_err(|e| format!("villain_model: {e}"))?;
    if let Some(who) = vm.aggressor.as_deref().filter(|x| *x != "none") {
        crate::models::postflop::player_index(who).map_err(|_| format!("villain_model: aggressor \"{who}\": oop, ip or none"))?;
    }
    model_storage_refusal(vm, spot).map_or(Ok(()), Err)
}

/// Why the storage `spot` asks for cannot hold a report against the player model `vm` (None: it can): said before anything is
/// solved, not after the first flop's solve. The automatic storage follows [`after_solve`].
fn model_storage_refusal(vm: &VillainModel, spot: &ReportSpot) -> Option<String> {
    use theta_postflop::support::{refusal, Ask, Rows, Solver};
    use theta_runtime::choice::{self, Asked};
    let asked = match spot.storage.as_deref().map(Asked::<Storage>::read).transpose() {
        Ok(asked) => choice::named(asked),
        Err(e) => return Some(e.into()),
    };
    let (rows, sums) = match asked {
        Some(Storage::Sixteen) => (Rows::Sixteen, true),
        Some(Storage::Compact | Storage::CompactAvg) => (Rows::Compact, false),
        Some(Storage::F32) | None => (Rows::F32, spot.low_memory != Some(true)),
    };
    let method = theta_postflop::kernel::CfrVariant::DcfrPlus;
    refusal(&Ask { rows, sums, method, locks: true, trust: vm.partly_trusted().is_some(), ..Ask::PLAIN }, Solver::Cpu).map(|why| format!("villain_model: {}", why.text))
}

thread_local! {
    static SHARE_ON_FEW_CORES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with a report on `device` both shared by the threads it asks for, however few cores the machine has (tests of
/// shared reports: a hosted Mac has three). Otherwise such a machine solves it on the CPU worker alone.
#[doc(hidden)]
pub fn with_sharing_on_few_cores<R>(f: impl FnOnce() -> R) -> R {
    theta_runtime::scoped::switched_on(&SHARE_ON_FEW_CORES, f)
}

/// The device of a report (`device`): cpu, gpu, both or auto (else `THETA_BATCH_DEVICE`, else the tuning file's
/// `batch.device` for flops, else the CPU worker alone). Both runs a GPU worker beside the CPU worker, each taking
/// whole flops (postflop_solve with device gpu, required: a flop the GPU cannot take goes back to the CPU worker):
/// - only where it can: a GPU here (Metal, or CubeCL off macOS), two flops or more, four cores or more, and the first
///   flop's estimate in f32 storage with both trees (the CPU's, and the GPU's: [`gpu_worker_bytes`], on native Metal `estimate.gpu` where that is more) inside 90 % of the
///   memory limit;
/// - with a villain_model ([`model_refusal`] says which are not shared) both solves of a flop run on its worker's
///   device, and the memory counts the model's locks and the GPU's copies of them;
/// - cores: the GPU worker's solve gets `THETA_BATCH_GPU_THREADS` (default 2: its host thread and its
///   exploitability checks), the CPU worker the rest;
/// - memory: each worker's memory_mb is the limit less the other's tree.
fn batch_plan(a: &ReportArgs, model: Option<&VillainModel>, flops: &[(String, f64)], threads: u64, solve_args: &dyn Fn(&str, &str) -> Value) -> Result<BatchPlan, String> {
    let asked = a.device.clone().filter(|d| d != "auto");
    // A report against a player model solves every flop twice, the second time nodelocked: a class of its own.
    let locked = model.is_some();
    let (requested, source) = match &asked {
        Some(d) => (d.clone(), "argument"),
        None => match theta_preflop::tuning::batch_device("flop", locked) {
            Some((d, src)) => (if d == "both" { "auto-both".to_string() } else { "auto".to_string() }, src.name()),
            None => ("auto".to_string(), "default"),
        },
    };
    if !["auto", "auto-both", "cpu", "gpu", "both"].contains(&requested.as_str()) {
        return Err(format!("device {requested:?}: auto, cpu, gpu or both"));
    }
    let cores = theta_runtime::sysinfo::cores();
    let all = if threads > 0 { threads as usize } else { theta_preflop::resources::threads_for(theta_preflop::tuning::Workload::Postflop) };
    let cpu_only = |device: Option<&str>, why: Option<String>| -> BatchPlan {
        let mut cpu = json!({});
        if let Some(d) = device {
            cpu["device"] = json!(d);
        }
        let used = match device {
            Some("gpu") => "gpu",
            Some("cpu") => "cpu",
            _ => "auto",
        };
        BatchPlan {
            gpu_worker: false,
            cpu,
            gpu: json!({}),
            report: RunDevice {
                requested: a.device.clone().unwrap_or_else(|| "auto".into()), source: source.into(), used: if used == "auto" { "cpu worker (each flop's device auto)" } else { used }.into(), why,
                workers: json!({"cpu": {"threads": all}}), memory: None, gpu_worker_stopped: None, flops_by_device: None,
            },
        }
    };
    match requested.as_str() {
        "cpu" => return Ok(cpu_only(Some("cpu"), None)),
        "gpu" => {
            // Without a GPU every flop would fall back on its own, and the report would still say "gpu".
            return Ok(match crate::spots::gpu_unready_reason() {
                Some(why) => cpu_only(Some("cpu"), Some(format!("gpu refused: {why}"))),
                None => cpu_only(Some("gpu"), None),
            });
        }
        "auto" => return Ok(cpu_only(None, (source == "default").then(|| match locked {
            false => "a GPU worker only where theta tune measured it faster (batch.device)".into(),
            true => "a GPU worker only where theta tune measured it faster (batch.device), and reports against a player model are not measured on this machine: theta tune --thorough does it (device both shares them now)".into(),
        }))),
        _ => {}
    }
    let label = if requested == "both" { "both refused" } else { "auto: both was measured faster, but" };
    let refuse = |why: String| Ok(cpu_only(None, Some(format!("{label} {why}"))));
    if let Some(why) = crate::spots::gpu_unready_reason() {
        return refuse(why);
    }
    if let Some(why) = model.and_then(model_refusal) {
        return refuse(why);
    }
    if flops.len() < 2 {
        return refuse("one flop: nothing to share".into());
    }
    if all < 4 || cores < 4 && !SHARE_ON_FEW_CORES.get() {
        return refuse(format!("{all} threads: too few to give the GPU worker its own"));
    }
    let gpu_threads = theta_runtime::environment::BATCH_GPU_THREADS.count().unwrap_or(2);
    // Memory: the first flop stands for all (the estimate counts the tree, nothing is built).
    let mut e = solve_args(&flops[0].0, "study-report-plan");
    e["estimate_only"] = json!(true);
    e["device"] = json!("cpu");
    let est = crate::spots::with_storage_for(after_solve(model), || crate::spots::solve_and_read(&e))?.0.estimate()?;
    if est.storage != Storage::F32.name() || est.low_memory {
        return refuse(format!("the flops need storage {} (the GPU worker runs f32 trees)", est.storage));
    }
    let full = est.memory_bytes_full_tree as f64;
    let mut cpu_need = est.memory_bytes as f64;
    // Where auto chose both, the plan it was measured with stays.
    let mut gpu_need = gpu_worker_bytes(full, requested == "both" && crate::spots::gpu_copies_in_host_memory());
    // Native Metal: at least the number the worker's own solves are held to. Against a model that is the full tree's: its nodelocks can build a
    // reduced one in full.
    let mut on_gpu = e.clone();
    on_gpu["device"] = json!("gpu");
    if model.is_some() {
        on_gpu["isomorphic"] = json!(false);
    }
    if let Some(g) = crate::spots::solve_and_read(&on_gpu)?.0.estimate()?.gpu.filter(|g| g.kernel.starts_with("metal")) {
        gpu_need = gpu_need.max(g.memory_bytes as f64);
    }
    // Against a model: its locks in each worker's game, and the solve again's own GPU buffers (the first solve's are
    // released before) with the lock list. The locks are kept on the nodes, which can build a reduced tree in full.
    let mut locks_mb = Value::Null;
    if let Some(vm) = model {
        let player = vm.player_index()?;
        let locks = crate::spots::model_lock_bytes(&e, player)?;
        let gpu_locks = (locks.game + GPU_LOCK_LISTS * locks.gpu_list) as f64;
        cpu_need = full + locks.game as f64;
        gpu_need += gpu_locks;
        locks_mb = json!({"cpu": (locks.game as f64 / 1e6).ceil(), "gpu": (gpu_locks / 1e6).ceil()});
    }
    let limit = est.memory_limit.map_or(f64::INFINITY, |b| b as f64);
    let b = match theta_runtime::workers::split_budget(all, gpu_threads, limit, cpu_need, gpu_need) {
        Ok(b) => b,
        Err(why) => return refuse(why.into()),
    };
    let (cpu_threads, gpu_threads) = (b.cpu_threads, b.gpu_threads);
    let mb = |x: f64| (x / 1e6).floor();
    let mut memory = json!({"cpu_tree_mb": mb(cpu_need), "gpu_tree_mb": mb(gpu_need), "limit_mb": mb(limit)});
    if !locks_mb.is_null() {
        memory["model_locks_mb"] = locks_mb;
    }
    let mut cpu = json!({"threads": cpu_threads, "memory_mb": b.cpu_mb});
    // Against a model the CPU worker is the CPU's, also where auto would put its flops on the GPU, the other worker's:
    // the plan above counts a CPU tree. (A plain report's CPU worker stays auto's: theta tune measures both that way.)
    if model.is_some() {
        cpu["device"] = json!("cpu");
    }
    Ok(BatchPlan {
        gpu_worker: true,
        cpu,
        gpu: json!({"device": "gpu", "threads": gpu_threads, "memory_mb": b.gpu_mb}),
        report: RunDevice {
            requested: a.device.clone().unwrap_or_else(|| "auto".into()), source: source.into(), used: Wanted::Both.name().into(), why: None,
            workers: json!({"cpu": {"threads": cpu_threads, "memory_mb": b.cpu_mb}, "gpu": {"threads": gpu_threads, "memory_mb": b.gpu_mb}}),
            memory: Some(memory), gpu_worker_stopped: None, flops_by_device: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A decision no hand gets to is explained as that, not as actions played 0 % of the time.
    #[test]
    fn no_hands_are_explained_as_none() {
        let handle = "explained_without_hands";
        crate::spots::solve(&json!({"handle": handle, "board": "Kh7d2c9s4h", "pot": 10, "stack": 30, "oop_range": "AA,QQ", "ip_range": "KK,JJ",
            "bets": {"river": {"bet": "50", "raise": "60"}}, "max_iterations": 20, "accuracy": 0.0})).unwrap();
        crate::spots::lock(&json!({"handle": handle, "line": "", "strategy": {"all": [1.0, 0.0]}, "max_iterations": 0})).unwrap();
        let said = |line: &str| study(&json!({"handle": handle, "line": line})).unwrap().text;
        let (without, with) = (said("bet 50, raise 60"), said("check"));
        assert!(without.contains("No hand of OOP gets here.") && !without.contains("OOP plays"), "{without}");
        assert!(with.contains("IP plays: ") && !with.contains("No hand of"), "{with}");
        crate::spots::close(&json!({"handle": handle})).unwrap();
    }

    /// A report says what its flops stopped by, also where the call says null: as each flop's own solve says it.
    #[test]
    fn a_report_says_the_rule_its_flops_stopped_by() {
        let bets = json!({"flop": {"bet": "75"}, "turn": {"bet": "75"}, "river": {"bet": "75"}});
        let spot = json!({"pot": 6, "ante": 0, "stack": 7, "oop_range": "AA,KK", "ip_range": "QQ,JTs", "bets": bets, "cap": 1, "accuracy": 0.1, "max_iterations": 3, "settle": false, "threads": 2});
        for (rule, algorithm) in [(Value::Null, None), (json!(Rule::Average), None), (Value::Null, Some("pio_cfr"))] {
            let mut spot = spot.clone();
            spot[Rule::KEY] = rule;
            if let Some(a) = algorithm {
                spot["algorithm"] = json!(a);
            }
            let report = make_report(&json!({"spot": spot, "flops": ["Kh7d2c"], "refresh": true})).unwrap();
            spot["board"] = json!("Kh7d2c");
            let own = crate::spots::solve(&spot).unwrap().json;
            assert_eq!(json!(report.accuracy_of), own["run"][Rule::KEY], "{spot}");
            assert!(report.text().contains(&format!("above the target 0.1 %{}", crate::accuracy::words(report.accuracy_of))), "{}", report.text());
            crate::spots::close(&json!({"handle": own["handle"]})).unwrap();
        }
    }

    /// The report's WHY parts come out in the order the lines list them, the same every time (they were summed in a
    /// HashMap, whose order changed from run to run and made the goldens differ by key order alone).
    #[test]
    fn aggregate_why_parts_keep_their_order() {
        let parts = ["value", "denial", "bluff", "draw", "lost", "pays", "bloat", "raised", "split"];
        let bet_parts: Named<Option<f64>> = parts.iter().enumerate().map(|(i, p)| (*p, Some(0.01 * (i + 1) as f64))).collect();
        let line = |kind: &str| WhyLine { kind: kind.into(), draw: false, combos: Some(6.0), frequency: Some(0.5), parts: Named::default(), bet_parts: bet_parts.clone(), from: Default::default() };
        let why = Why { target: "Bet".into(), lines: vec![line("Top pair"), line("Flush draw")] };
        let rows = vec![Row { weight: 1.0, oop: First { why: Some(why), ..First::default() }, ..Row::default() }; 3];
        let out = Averages::of(&rows).why.oop.unwrap();
        let keys: Vec<&str> = out.lines[0].bet_parts.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(keys, parts);
    }

    #[test]
    fn grading_rules() {
        let g = grade(&[0.0, 1.0], &[1.0, 3.0], 0, 10.0, false);
        assert_eq!((g.verdict, g.ev_loss), ("mistake", Some(2.0)));
        assert_eq!(grade(&[0.0, 1.0], &[2.95, 3.0], 0, 10.0, false).verdict, "close");
        assert_eq!(grade(&[0.3, 0.7], &[3.0, 3.0], 0, 10.0, false).verdict, "best");
        assert_eq!(grade(&[0.1, 0.9], &[2.9, 3.0], 0, 10.0, false).verdict, "ok");
    }

    /// A report against a model is shared, but not for a partly trusted read.
    #[test]
    fn which_model_reports_are_shared() {
        let why = |vm: Value| model_refusal(&VillainModel::of(Some(&vm)).unwrap().unwrap());
        assert_eq!(why(json!({"model": "station"})), None);
        assert_eq!(why(json!({"model": "station", "trust": 1})), None);
        let partly = why(json!({"model": "station", "trust": 0.6})).unwrap();
        assert!(partly.contains("trusted 60%") && partly.contains("solved on the CPU"), "{partly}");
        assert!(why(json!({"model": "station", "trust": 0})).unwrap().contains("trusted 0%"));
    }

    /// Under auto a report against a model goes by its own measurement: a plain report's says nothing of it, and that is said.
    #[test]
    fn auto_shares_a_model_report_only_where_that_was_measured() {
        let _serial = theta_runtime::tuning::device_test_guard();
        let plan = |table: Value, model: Value| {
            let a: ReportArgs = serde_json::from_value(json!({"spot": {}, "villain_model": model})).unwrap();
            // (One flop: a plan that goes on past the measurement is refused for it, or for want of a GPU.)
            theta_runtime::tuning::with_override("batch.device", table, || batch_plan(&a, VillainModel::of(a.villain_model.as_ref()).unwrap().as_ref(), &[("Kh7d2c".into(), 1.0)], 4, &|_, _| Value::Null)).unwrap().report
        };
        let model = json!({"model": "station"});
        let why = |r: &RunDevice| r.why.clone().unwrap_or_default();
        let r = plan(json!({"flop": "both"}), model.clone());
        assert!(r.source == "default" && why(&r).contains("against a player model are not measured") && why(&r).contains("theta tune --thorough"), "{r:?}");
        for (table, vm) in [(json!({"flop": "both"}), Value::Null), (json!({"flop": "cpu", "flop+locked": "both"}), model)] {
            let r = plan(table, vm);
            assert!(r.source == "calibration" && why(&r).starts_with("auto: both was measured faster, but"), "{r:?}");
        }
    }

    /// IP gets a sized raise against a lead only where its flop raises have none; sized raises are kept.
    #[test]
    fn lead_raise_in_reports() {
        let mut b = json!({"oop": {"flop": {"bet": "33", "raise": "a"}}, "ip": {"flop": {"bet": "20,33,75", "raise": "a"}}});
        with_lead_raise(&mut b, "ip", "55");
        assert_eq!(b["ip"]["flop"]["raise"], "55,a | a");
        assert_eq!(b["ip"]["flop"]["bet"], "20,33,75");
        assert_eq!(b["oop"]["flop"]["raise"], "a");
        let mut b = standard_sizes();
        with_lead_raise(&mut b, "ip", "55");
        assert_eq!(b["ip"]["flop"], json!({"bet": "33,75", "raise": "55 | a"}));
        assert_eq!(b["flop"]["raise"], "");
        for kept in [json!({"flop": {"bet": "33", "raise": "60,a"}}), json!({"flop": {"bet": "33"}}), json!({"ip": {"flop": {"raise": "33,55 | a"}}})] {
            let mut b = kept.clone();
            with_lead_raise(&mut b, "ip", "55");
            assert_eq!(b, kept);
        }
        // The report's defaults: the safety cap with the check, the old 300 without.
        let d = report_defaults(&json!({"pot": 10, "stack": 10})).unwrap();
        assert_eq!((d["max_iterations"].as_u64(), d["time_limit"].as_f64()), (Some(REPORT_SETTLE_MAX_ITERATIONS), Some(REPORT_FLOP_SECONDS)));
        let d = report_defaults(&json!({"pot": 10, "stack": 10, "settle": false})).unwrap();
        assert_eq!((d["max_iterations"].as_u64(), d.get("time_limit")), (Some(300), None));
    }

    /// `sizes`: the named menus, GTO Wizard's library flop menu, and refusals.
    #[test]
    fn size_menus() {
        let args = |v: Value| -> ReportArgs { crate::parse(&v).unwrap() };
        let spot = json!({"pot": 610, "stack": 3770, "bets": {"flop": {"bet": "50"}}});
        let menu = |v: Value| report_spot(&args(v)).map(|s| (s["bets"].clone(), s["cap"].clone(), s["allin_commit"].clone()));
        // spot: as given (with the lead raise); standard: as standard_sizes.
        assert_eq!(menu(json!({"spot": spot, "lead_raise": ""})).unwrap().0, spot["bets"]);
        assert_eq!(menu(json!({"spot": spot, "sizes": "standard", "lead_raise": ""})).unwrap(), menu(json!({"spot": spot, "standard_sizes": true, "lead_raise": ""})).unwrap());
        // gtow: GTO Wizard's flop menu (the fixtures' sizes), one size below, cap 3, all-in at 65 % of the stack; the
        // lead raise leaves its sized raises alone.
        let (bets, cap, commit) = menu(json!({"spot": spot, "sizes": "gtow"})).unwrap();
        assert_eq!(bets, gtow_sizes(&bets::two_players(None)));
        assert_eq!(bets["ip"]["flop"]["bet"], "20,33,55,83,125,a");
        assert_eq!(bets["oop"]["flop"]["bet"], "33,a");
        assert_eq!(bets["ip"]["flop"]["raise"], "33,55,a | a");
        assert_eq!(bets["oop"]["turn"], json!({"bet": "75,a", "donk": "", "raise": "a"}));
        assert_eq!((cap, commit), (json!(3), json!({"flop": 0.65, "turn": 0.65})));
        assert!(menu(json!({"spot": spot, "sizes": "gtow", "standard_sizes": true})).is_err());
        assert!(menu(json!({"spot": spot, "sizes": "pio"})).is_err());
        assert!(menu(json!({"spot": spot, "sizes": "standard", "standard_sizes": true})).is_ok());
    }

    #[test]
    fn textures() {
        let t = |f: &str| texture(&board_arg(f).unwrap());
        assert_eq!(t("AcTd6h").suits, "rainbow");
        assert_eq!(t("AcTc6d").suits, "two-tone");
        assert_eq!(t("Kc9c5c").suits, "monotone");
        assert_eq!(t("9c5d5h").pairing, "paired");
        assert_eq!(t("5c5d5h").pairing, "trips");
        assert!(t("8c5c4d").connected);
        assert!(t("Ac5d4h").connected, "wheel");
        assert!(!t("Kc9d5h").connected);
        assert_eq!(t("Tc7d2h").high, "T");
        assert_eq!(FLOPS44.iter().map(|x| x.1).sum::<u32>(), 22100);
    }
}
