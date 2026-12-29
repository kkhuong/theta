//! An exploit ladder as `postflop_ladder` answers it, the spot keeps it and a file has it (there without the folder and the files of its steps' trees, with
//! the day it was made, the lines as every file writes them and the two players' values as a list).

use super::resolved::named;
use serde::{de::Error as _, ser::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Value};
use theta_postflop::ladder::Leak;
use theta_runtime::gains::Rule;

/// To five places; None: no number.
pub(super) fn num(x: f64) -> Option<f64> {
    x.is_finite().then(|| (x * 1e5).round() / 1e5)
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub(super) enum Side {
    #[serde(rename = "OOP")]
    Oop,
    #[serde(rename = "IP")]
    Ip,
}

impl Side {
    pub fn of(p: usize) -> Side {
        [Side::Oop, Side::Ip][p.min(1)]
    }

    pub fn name(self) -> &'static str {
        ["OOP", "IP"][self as usize]
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Units {
    Chips,
    Payouts,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Ladder {
    pub name: String,
    /// The decision with the leak; in words.
    pub path: String,
    pub line: String,
    pub player: Side,
    pub leak: Leak,
    pub from: Vec<String>,
    pub to: String,
    pub steps: Vec<f64>,
    pub earlier_at_theory: bool,
    pub earlier_locked: Vec<String>,
    /// What its steps were solved to.
    pub accuracy: f64,
    pub accuracy_from: String,
    pub accuracy_of: Rule,
    pub max_iterations: u64,
    pub units: Units,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_to: Option<String>,
    pub cancelled: bool,
    /// Seconds since 1970.
    pub created: u64,
    pub theory: Theory,
    pub rows: Vec<Row>,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct Both {
    #[serde(deserialize_with = "named")]
    pub oop: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub ip: Option<f64>,
}

impl From<[f64; 2]> for Both {
    fn from([oop, ip]: [f64; 2]) -> Both {
        Both { oop: num(oop), ip: num(ip) }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Theory {
    pub points: f64,
    pub applied: f64,
    pub node: Vec<Played>,
    pub game_value: Both,
    pub node_ev: Both,
    pub replies: Vec<Reply>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    pub points: f64,
    #[serde(deserialize_with = "named")]
    pub applied: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub available: Option<f64>,
    pub node: Vec<Played>,
    pub game_value: Both,
    /// Against theory.
    pub change: Both,
    pub node_ev: Both,
    pub node_ev_change: Both,
    pub replies: Vec<Reply>,
    /// Those that change most.
    pub lines: Vec<Line>,
    #[serde(deserialize_with = "named")]
    pub file: Option<String>,
    pub run: Run,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_less: Option<String>,
}

/// An action of a decision and how often it is taken.
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Played {
    pub label: String,
    pub short: String,
    pub token: String,
    #[serde(deserialize_with = "named")]
    pub frequency: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    pub path: String,
    pub at: String,
    pub line: String,
    pub player: Side,
    pub actions: Vec<Played>,
    /// By hand class, in the order of the grid.
    #[serde(with = "in_order")]
    pub grid: Grid,
}

pub(super) type Grid = Vec<(String, HandClass)>;

mod in_order {
    use super::*;

    pub fn serialize<S: Serializer>(grid: &Grid, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(grid.iter().map(|(name, c)| (name, c)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Grid, D::Error> {
        let grid = serde_json::Map::deserialize(d)?;
        grid.into_iter().map(|(name, c)| HandClass::deserialize(c).map(|c| (name, c))).collect::<Result<_, _>>().map_err(D::Error::custom)
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct HandClass {
    #[serde(deserialize_with = "named")]
    pub combos: Option<f64>,
    pub strategy: Vec<Option<f64>>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Line {
    pub path: String,
    pub line: String,
    pub player: Side,
    pub action: String,
    pub label: String,
    #[serde(deserialize_with = "named")]
    pub before: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub after: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub change: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    pub iterations: u64,
    pub converged: bool,
    #[serde(deserialize_with = "named")]
    pub exploitability_pct: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub seconds: Option<f64>,
    /// `crate::worst_gain`.
    #[serde(deserialize_with = "named")]
    pub worst_gain: Option<Worst>,
    #[serde(deserialize_with = "named")]
    pub weaker_side: Option<Weaker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cfr_variant: Option<theta_postflop::kernel::CfrVariant>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Worst {
    pub player: Who,
    pub gain: f64,
    pub gain_pct: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Weaker {
    pub player: Who,
    pub gain_pct: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Who {
    Oop,
    Ip,
}

// ---------------------------------------------------------------- in a file

pub fn serialize<S: Serializer>(list: &[Ladder], s: S) -> Result<S::Ok, S::Error> {
    let mut list = json!(list.iter().cloned().map(of_a_file).collect::<Vec<_>>());
    by_line(&mut list, &theta_postflop::line::to_file).map_err(S::Error::custom)?;
    by_player(&mut list, true);
    list.serialize(s)
}

pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Ladder>, D::Error> {
    let mut list = Value::deserialize(d)?;
    by_line(&mut list, &theta_postflop::save::own_name).map_err(D::Error::custom)?;
    by_player(&mut list, false);
    Vec::<Ladder>::deserialize(list).map_err(D::Error::custom)
}

impl Ladder {
    /// Of a file: numbers a ladder can have. (Its EVs are of any sign, its texts are texts.)
    pub fn check(&self) -> Result<(), String> {
        let above = |k: &str, x: Option<f64>, most: f64| if x.is_none_or(|x| (0.0..=most).contains(&x)) { Ok(()) } else { Err(format!("{k}: {} cannot be", x.unwrap_or_default())) };
        let shares = |at: &str, n: &[Played]| n.iter().try_for_each(|a| above(&format!("{at}.frequency"), a.frequency, 1.0));
        let replies = |list: &[Reply]| list.iter().try_for_each(|r| {
            shares("replies.actions", &r.actions)?;
            r.grid.iter().try_for_each(|(name, c)| {
                if !super::grid_classes().iter().any(|x| x == name) {
                    return Err(format!("replies.grid.{name}: no hand"));
                }
                if c.strategy.len() != r.actions.len() {
                    return Err(format!("replies.grid.{name}.strategy: {} numbers for {} actions", c.strategy.len(), r.actions.len()));
                }
                above(&format!("replies.grid.{name}.combos"), c.combos, 1326.0)?;
                c.strategy.iter().try_for_each(|x| above(&format!("replies.grid.{name}.strategy"), *x, 1.0))
            })
        });
        self.steps.iter().try_for_each(|x| above("steps", Some(*x), 100.0))?;
        above("accuracy", Some(self.accuracy), f64::MAX)?;
        above("theory.points", Some(self.theory.points), 0.0)?;
        above("theory.applied", Some(self.theory.applied), 0.0)?;
        shares("theory.node", &self.theory.node)?;
        replies(&self.theory.replies)?;
        if self.rows.len() > self.steps.len() {
            return Err(format!("rows: {} for {} steps", self.rows.len(), self.steps.len()));
        }
        self.rows.iter().enumerate().try_for_each(|(i, r)| {
            let (run, worst, weaker) = (&r.run, r.run.worst_gain.as_ref().map(|g| g.gain), r.run.weaker_side.as_ref().map(|g| g.gain_pct));
            let numbers = [("points", Some(r.points), 100.0), ("applied", r.applied, 100.0), ("available", r.available, 100.0), ("run.seconds", run.seconds, f64::MAX), ("run.exploitability_pct", run.exploitability_pct, f64::MAX),
                ("run.worst_gain.gain", worst, f64::MAX), ("run.worst_gain.gain_pct", run.worst_gain.as_ref().map(|g| g.gain_pct), f64::MAX), ("run.weaker_side.gain_pct", weaker, f64::MAX)];
            numbers.into_iter().try_for_each(|(k, x, most)| above(k, x, most))?;
            r.lines.iter().try_for_each(|l| above("lines.before", l.before, 1.0).and_then(|()| above("lines.after", l.after, 1.0)))?;
            shares("node", &r.node).and_then(|()| replies(&r.replies)).map_err(|e| format!("rows[{i}].{e}"))
        })
    }
}

fn of_a_file(mut l: Ladder) -> Ladder {
    (l.save_to, l.created) = (None, l.created / 86_400 * 86_400);
    l.rows.iter_mut().for_each(|r| r.file = None);
    l
}

/// Every line a ladder names, by `f`: its own, the decisions nodelocked on the way, the replies measured.
fn by_line(l: &mut Value, f: &dyn Fn(&str) -> Result<String, String>) -> Result<(), String> {
    match l {
        Value::Object(m) => m.iter_mut().try_for_each(|(k, v)| match v {
            Value::String(s) if k == "path" => f(s).map(|n| *s = n),
            Value::Array(a) if k == "earlier_locked" => a.iter_mut().filter_map(|x| match x { Value::String(s) => Some(s), _ => None }).try_for_each(|s| f(s).map(|n| *s = n)),
            _ => by_line(v, f),
        }),
        Value::Array(a) => a.iter_mut().try_for_each(|x| by_line(x, f)),
        _ => Ok(()),
    }
}

/// The two players' values of a ladder ([`Both`]): a list by player in a file, as every value there.
fn by_player(l: &mut Value, in_a_file: bool) {
    match l {
        Value::Object(m) => m.iter_mut().for_each(|(k, v)| {
            // (An action's own "change" is one number.)
            let of_players = ["game_value", "change", "node_ev", "node_ev_change"].contains(&k.as_str());
            match v {
                Value::Object(both) if of_players && in_a_file => *v = both.values().cloned().collect(),
                Value::Array(both) if of_players && !in_a_file && both.len() == 2 => *v = json!({"oop": both[0], "ip": both[1]}),
                _ => by_player(v, in_a_file),
            }
        }),
        Value::Array(a) => a.iter_mut().for_each(|x| by_player(x, in_a_file)),
        _ => (),
    }
}

// ---------------------------------------------------------------- in words

fn or_0(x: Option<f64>) -> f64 {
    x.unwrap_or(0.0)
}

impl Ladder {
    /// As a table: step, the locked decision, EV both players, the first reply.
    pub fn text(&self) -> String {
        let mut s = format!("{}: {} -> {}, steps in points of {}'s range\n", self.name, self.from.join("/"), self.to, self.player.name());
        let mix = |n: &[Played]| n.iter().map(|a| format!("{} {:.0}%", a.short, or_0(a.frequency) * 100.0)).collect::<Vec<_>>().join(" ");
        let reply = |rs: &[Reply]| rs.first().map(|x| format!("{} after {}: {}", x.player.name(), x.line, mix(&x.actions))).unwrap_or_default();
        let t = &self.theory;
        s.push_str(&format!("theory  | {} | EV OOP {:.3} IP {:.3} | {}\n", mix(&t.node), or_0(t.game_value.oop), or_0(t.game_value.ip), reply(&t.replies)));
        for row in &self.rows {
            s.push_str(&format!("+{:<6} | {} | EV OOP {:+.3} IP {:+.3} | {}\n", or_0(row.applied), mix(&row.node), or_0(row.change.oop), or_0(row.change.ip), reply(&row.replies)));
            if let Some(l) = row.lines.first() {
                s.push_str(&format!("         most changed: {} after {}: {} {:+.0} pts\n", l.player.name(), l.line, l.action, or_0(l.change) * 100.0));
            }
        }
        if self.accuracy > 0.0 && self.max_iterations > 0 {
            let short: Vec<String> = self.rows.iter().filter(|x| !x.run.converged).map(|x| format!("+{}", json!(x.points))).collect();
            let run = json!({"target_exploitability_pct": self.accuracy, "accuracy_of": self.accuracy_of, "target_from": self.accuracy_from, "converged": short.is_empty(), "iterations": 1, "cancelled": self.cancelled});
            crate::accuracy::went_to(&run).into_iter().for_each(|l| s.push_str(&format!("{l}\n")));
            if !short.is_empty() {
                s.push_str(&format!("(the steps {})\n", short.join(", ")));
            }
        }
        if self.cancelled {
            s.push_str("cancelled: the steps above were solved\n");
        }
        s
    }

    /// As CSV: one row per step (theory first).
    pub fn csv(&self) -> String {
        let t = &self.theory;
        let q = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
        let line = |c: Vec<String>| c.iter().map(|x| q(x)).collect::<Vec<_>>().join(",") + "\n";
        let mut head = vec!["step".to_string(), "points".into(), "applied".into()];
        head.extend(t.node.iter().map(|a| format!("{} {}", self.player.name(), a.short)));
        head.extend(["ev_oop".into(), "ev_ip".into(), "change_oop".into(), "change_ip".into()]);
        head.extend(t.replies.first().into_iter().flat_map(|r| r.actions.iter().map(|a| format!("{} {} {}", r.player.name(), r.at, a.short))));
        head.push("file".into());
        let mut out = line(head);
        let f = |x: Option<f64>| x.map(|x| format!("{x}")).unwrap_or_default();
        let none = Both { oop: Some(0.0), ip: Some(0.0) };
        let theory = ("theory".to_string(), t.points, Some(t.applied), &t.node, t.game_value, none, &t.replies, None);
        let steps = self.rows.iter().map(|r| (format!("+{}", r.points), r.points, r.applied, &r.node, r.game_value, r.change, &r.replies, r.file.as_deref()));
        for (label, points, applied, node, value, change, replies, file) in std::iter::once(theory).chain(steps) {
            let mut c = vec![label, f(Some(points)), f(applied)];
            c.extend(node.iter().map(|a| f(a.frequency)));
            c.extend([f(value.oop), f(value.ip), f(change.oop), f(change.ip)]);
            c.extend(replies.first().into_iter().flat_map(|r| r.actions.iter().map(|a| f(a.frequency))));
            c.push(file.unwrap_or("").to_string());
            out.push_str(&line(c));
        }
        out
    }
}
