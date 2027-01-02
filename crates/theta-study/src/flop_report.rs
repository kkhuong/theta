//! A flop report's answer (`postflop_report`): a row for each flop, their weighted averages, and what is said of them. The report writes these structs; its
//! text, the "In short" block, the patterns, the best size and the queue read them.

use theta_runtime::quality::Quality;
use crate::named::Named;
use crate::report_summary::InShort;
use crate::settle::Unsettled;
use crate::spots::action::{self, Node};
use crate::spots::as_model::Against;
use crate::spots::bunching::argument::Used;
use crate::spots::exploit::WhyLine;
use crate::spots::faults::Skipped;
use crate::spots::NodeKind;
use crate::worst_gain::{LeastExact, Weaker, Worst};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use theta_preflop::categories::{self, GROUPS};
use theta_runtime::choice::Choice;
use theta_runtime::gains::Rule;

/// None: no number.
pub(crate) fn round(x: f64, d: i32) -> Option<f64> {
    let m = 10f64.powi(d);
    x.is_finite().then(|| (x * m).round() / m)
}

// ---------------------------------------------------------------- a flop

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Texture {
    /// Its high card: "A" to "T", or "9 or lower".
    pub high: String,
    pub pairing: String,
    pub suits: String,
    /// A straight is possible (three ranks within five, the ace also low).
    pub connected: bool,
}

const UNPAIRED: &str = "unpaired";

/// The kinds of flop, by what tells them apart, in the order an answer has them.
pub(crate) const KINDS: [(&str, &[&str]); 4] = [
    ("high", &["A", "K", "Q", "J", "T", "9 or lower"]),
    ("pairing", &[UNPAIRED, "paired", "trips"]),
    ("suits", &["rainbow", "two-tone", "monotone"]),
    ("connected", &["connected", "disconnected"]),
];

impl Texture {
    pub fn unpaired(&self) -> bool {
        self.pairing == UNPAIRED
    }

    /// Of a kind of [`KINDS`]. (Only an unpaired flop is connected or not.)
    pub fn is(&self, by: &str, value: &str) -> bool {
        match by {
            "high" => self.high == value,
            "pairing" => self.pairing == value,
            "suits" => self.suits == value,
            _ => self.unpaired() && self.connected == (value == "connected"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Row {
    pub flop: String,
    /// How many flops it stands for.
    pub weight: f64,
    pub texture: Texture,
    pub oop: First,
    pub ip: AfterCheck,
    pub exploitability_pct: Option<f64>,
    pub worst_gain: Option<Worst>,
    pub weaker_side: Option<Weaker>,
    pub iterations: u64,
    pub seconds: Option<f64>,
    pub villain_model: Option<Against>,
    pub device: String,
    pub storage: Option<String>,
    /// The folds are too narrow for the cheap bunching method (spots::bunching::narrow).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bunching_warning: Option<String>,
    /// The averaging weight the flop ran: the storages without averages name none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cfr_variant: Option<String>,
    /// Solved on the CPU though a GPU was asked for: why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_note: Option<String>,
    /// The settled-root check (crate::settle), how much the first decisions still moved (null: too few checks), and the flag of a flop the cap stopped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled: Option<bool>,
    #[serde(default, deserialize_with = "action::said", skip_serializing_if = "Option::is_none")]
    pub root_movement_pp: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settle_warning: Option<Unsettled>,
}

/// OOP and its first decision.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct First {
    pub equity: Option<f64>,
    pub ev: Option<f64>,
    /// At the root (theta_postflop::eqr; nothing invested yet: EV / (EQ x pot)).
    pub eqr: Option<f64>,
    pub actions: Vec<TakenOnFlop>,
    pub by_class: Option<Vec<ClassTaken>>,
    pub why: Option<Why>,
}

/// IP and its decision after a check.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AfterCheck {
    pub equity: Option<f64>,
    pub ev: Option<f64>,
    pub eqr: Option<f64>,
    pub actions_after_check: Option<Vec<TakenOnFlop>>,
    pub by_class_after_check: Option<Vec<ClassTaken>>,
    pub why_after_check: Option<Why>,
}

/// Either player in a row, by one set of names.
#[derive(Clone, Copy)]
pub struct Side<'a> {
    pub equity: Option<f64>,
    pub ev: Option<f64>,
    pub eqr: Option<f64>,
    pub actions: &'a [TakenOnFlop],
    pub by_class: &'a [ClassTaken],
    pub why: Option<&'a Why>,
}

impl Row {
    /// OOP (0) or IP (1).
    pub fn side(&self, who: usize) -> Side<'_> {
        let (o, i) = (&self.oop, &self.ip);
        if who == 0 {
            Side { equity: o.equity, ev: o.ev, eqr: o.eqr, actions: &o.actions, by_class: o.by_class.as_deref().unwrap_or(&[]), why: o.why.as_ref() }
        } else {
            let actions = i.actions_after_check.as_deref().unwrap_or(&[]);
            Side { equity: i.equity, ev: i.ev, eqr: i.eqr, actions, by_class: i.by_class_after_check.as_deref().unwrap_or(&[]), why: i.why_after_check.as_ref() }
        }
    }
}

/// An action by a name that is the same on every flop: "check", "bet 33", "allin" ...
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TakenOnFlop {
    pub key: String,
    pub label: String,
    pub frequency: Option<f64>,
    pub ev: Option<f64>,
}

impl TakenOnFlop {
    fn of(a: &action::Taken) -> TakenOnFlop {
        let key = a.action.key();
        let label = match key.split_once(' ') {
            Some(("bet", size)) => format!("Bet {size}%"),
            Some((_, size)) => format!("Raise {size}%"),
            None if a.action.is_allin() => "All-in".into(),
            None => a.action.label.split(' ').next().unwrap_or_default().into(),
        };
        TakenOnFlop { key, label, frequency: round(a.frequency.unwrap_or(0.0), 4), ev: a.ev.flatten().and_then(|x| round(x, 3)) }
    }

    pub(crate) fn all(node: &Node) -> Vec<TakenOnFlop> {
        node.actions.iter().map(TakenOnFlop::of).collect()
    }
}

/// A coarse hand class (categories::GROUPS) of the player to act and how often it takes each action.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ClassTaken {
    pub group: String,
    pub share: Option<f64>,
    pub actions: Vec<Often>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Often {
    pub key: String,
    pub frequency: Option<f64>,
}

impl ClassTaken {
    /// Of a node read with its hands; None: no decision.
    pub(crate) fn of(node: &Node) -> Option<Vec<ClassTaken>> {
        let NodeKind::Decision { board, .. } = &node.kind else { return None };
        let cats = categories::categorise_all(&crate::postflop::board_arg(board).ok()?);
        let mut w = vec![0.0; GROUPS.len()];
        let mut f = vec![vec![0.0; node.actions.len()]; GROUPS.len()];
        for x in &node.hands {
            let Some(g) = cats[x.at].map(|c| c.group()) else { continue };
            w[g] += x.weight;
            x.strategy.iter().enumerate().for_each(|(k, s)| f[g][k] += x.weight * s);
        }
        let total: f64 = w.iter().sum();
        let of = |g: usize| ClassTaken {
            group: GROUPS[g].into(), share: round(w[g] / total.max(1e-12), 4),
            actions: node.actions.iter().enumerate().map(|(k, a)| Often { key: a.action.key(), frequency: round(f[g][k] / w[g], 4) }).collect(),
        };
        Some((0..GROUPS.len()).filter(|&g| w[g] > 0.0).map(of).collect())
    }
}

/// WHY at a decision where the player both checks and bets, the parts as shares of the starting pot.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Why {
    pub target: String,
    pub lines: Vec<WhyLine>,
}

// ---------------------------------------------------------------- over the flops

/// The averages over the flops, each weighted by how many it stands for.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Averages {
    pub why: Sides<Option<WhyMean>>,
    pub by_class: Sides<Vec<ClassMean>>,
    pub oop_actions: Vec<Key>,
    pub ip_actions: Vec<Key>,
    /// None: no flops.
    pub overall: Option<Mean>,
    pub groups: Vec<Group>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Sides<T> {
    pub oop: T,
    pub ip_after_check: T,
}

impl<T> Sides<T> {
    pub fn of(&self, who: usize) -> &T {
        if who == 0 { &self.oop } else { &self.ip_after_check }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Key {
    pub key: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Mean {
    pub flops: usize,
    pub weight: f64,
    pub oop_equity: Option<f64>,
    pub ip_equity: Option<f64>,
    /// How often each of `oop_actions` and of `ip_actions` is taken.
    pub oop: Vec<Option<f64>>,
    pub ip_after_check: Vec<Option<f64>>,
}

/// The flops of one of [`KINDS`].
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Group {
    pub by: String,
    pub value: String,
    pub summary: Mean,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ClassMean {
    pub group: String,
    pub share: Option<f64>,
    pub actions: Vec<Option<f64>>,
}

/// WHY over the flops that have it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WhyMean {
    pub flops: usize,
    pub lines: Vec<WhyKind>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WhyKind {
    pub kind: String,
    pub share: Option<f64>,
    pub frequency: Option<f64>,
    /// How many have it.
    pub flops: usize,
    pub bet_parts: Named<Option<f64>>,
}

/// How often `key` is taken, of a list of actions; 0 where it is none of them.
pub(crate) fn taken(list: &[TakenOnFlop], key: &str) -> f64 {
    list.iter().find(|a| a.key == key).and_then(|a| a.frequency).unwrap_or(0.0)
}

impl Averages {
    pub fn of(rows: &[Row]) -> Averages {
        let keys = [0, 1].map(|who| {
            let mut keys: Vec<Key> = Vec::new();
            for a in rows.iter().flat_map(|r| r.side(who).actions) {
                let k = Key { key: a.key.clone(), label: a.label.clone() };
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
            keys
        });
        let mean = |of: &dyn Fn(&Row) -> bool| -> Option<Mean> {
            let (mut w, mut flops, mut equity) = (0.0, 0, [0.0; 2]);
            let mut often = keys.each_ref().map(|k| vec![0.0; k.len()]);
            for r in rows.iter().filter(|r| of(r)) {
                w += r.weight;
                flops += 1;
                for who in 0..2 {
                    let side = r.side(who);
                    keys[who].iter().enumerate().for_each(|(k, x)| often[who][k] += r.weight * taken(side.actions, &x.key));
                    equity[who] += r.weight * side.equity.unwrap_or(0.0);
                }
            }
            let [oop, ip_after_check] = often.map(|f| f.iter().map(|x| round(x / w, 4)).collect());
            (w != 0.0).then(|| Mean { flops, weight: w, oop_equity: round(equity[0] / w, 4), ip_equity: round(equity[1] / w, 4), oop, ip_after_check })
        };
        let kinds = KINDS.iter().flat_map(|(by, values)| values.iter().map(move |v| (*by, *v)));
        let groups = kinds.filter_map(|(by, value)| Some(Group { by: by.into(), value: value.into(), summary: mean(&|r| r.texture.is(by, value))? })).collect();
        // Each class's share of the range and how often it takes each action (weighted by flop weight x the class's share).
        let by_class = |who: usize| -> Vec<ClassMean> {
            let of = |g: &&str| {
                let (mut w, mut wf, mut f) = (0.0, 0.0, vec![0.0; keys[who].len()]);
                for r in rows {
                    wf += r.weight;
                    let Some(c) = r.side(who).by_class.iter().find(|c| c.group == *g) else { continue };
                    let x = r.weight * c.share.unwrap_or(0.0);
                    w += x;
                    for (k, key) in keys[who].iter().enumerate() {
                        f[k] += x * c.actions.iter().find(|a| a.key == key.key).and_then(|a| a.frequency).unwrap_or(0.0);
                    }
                }
                (w > 0.0).then(|| ClassMean { group: g.to_string(), share: round(w / wf.max(1e-12), 4), actions: f.iter().map(|x| round(x / w, 4)).collect() })
            };
            GROUPS.iter().filter_map(of).collect()
        };
        Averages {
            why: Sides { oop: WhyMean::of(rows, 0), ip_after_check: WhyMean::of(rows, 1) },
            by_class: Sides { oop: by_class(0), ip_after_check: by_class(1) },
            overall: mean(&|_| true), groups,
            oop_actions: keys[0].clone(), ip_actions: keys[1].clone(),
        }
    }

    pub fn actions(&self, who: usize) -> &[Key] {
        if who == 0 { &self.oop_actions } else { &self.ip_actions }
    }
}

impl WhyMean {
    /// By kind of hand: weights flop weight x the kind's combos. None: no flop has it.
    fn of(rows: &[Row], who: usize) -> Option<WhyMean> {
        /// In the order the lines have them, the parts too.
        #[derive(Default)]
        struct Sum {
            kind: String,
            hands: f64,
            betting: f64,
            parts: Vec<(String, f64)>,
            flops: usize,
        }
        let mut sums: Vec<Sum> = Vec::new();
        let mut flops = 0;
        for (r, why) in rows.iter().filter_map(|r| Some((r, r.side(who).why?))) {
            flops += 1;
            for l in &why.lines {
                let at = sums.iter().position(|s| s.kind == l.kind).unwrap_or_else(|| {
                    sums.push(Sum { kind: l.kind.clone(), ..Sum::default() });
                    sums.len() - 1
                });
                let (s, combos, f) = (&mut sums[at], l.combos.unwrap_or(0.0), l.frequency.unwrap_or(0.0));
                s.hands += r.weight * combos;
                s.betting += r.weight * combos * f;
                s.flops += 1;
                for (part, v) in l.bet_parts.iter() {
                    let add = r.weight * combos * f * v.unwrap_or(0.0);
                    match s.parts.iter_mut().find(|(p, _)| p == part) {
                        Some((_, sum)) => *sum += add,
                        None => s.parts.push((part.clone(), add)),
                    }
                }
            }
        }
        let total: f64 = sums.iter().map(|s| s.hands).sum::<f64>().max(1e-12);
        let mut lines: Vec<WhyKind> = sums.into_iter().map(|s| WhyKind {
            share: round(s.hands / total, 4), frequency: round(s.betting / s.hands.max(1e-12), 4), flops: s.flops,
            bet_parts: s.parts.into_iter().map(|(p, v)| (p, round(v / s.betting.max(1e-12), 4))).collect(), kind: s.kind,
        }).collect();
        let bets = |l: &WhyKind| l.share.unwrap_or(0.0) * l.frequency.unwrap_or(0.0);
        lines.sort_by(|x, y| bets(y).total_cmp(&bets(x)));
        (flops > 0).then_some(WhyMean { flops, lines })
    }
}

// ---------------------------------------------------------------- the answer

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Report {
    #[serde(flatten)]
    pub averages: Averages,
    pub flops: Vec<Row>,
    /// As it was solved ([`ReportSpot`] reads it).
    pub spot: Value,
    pub in_short: InShort,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard_sizes: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_menu: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub villain_model: Option<Played>,
    /// Flops whose first decisions had not settled when the cap stopped their solve (crate::settle).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsettled_flops: Option<Vec<String>>,
    pub bunching: Used,
    /// Flops on which the folds are too narrow for the cheap bunching method.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub narrow_fold_flops: Option<Vec<String>>,
    pub flops_asked: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_flops: Option<Vec<Skipped>>,
    pub flops_by_storage: BTreeMap<String, usize>,
    pub accuracy_of: Rule,
    pub least_exact: Option<LeastExact>,
    /// Of the least exact flop.
    pub quality: Quality,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prune_warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tournament: Option<Value>,
    pub solved_with: Value,
    pub run_device: RunDevice,
    pub seconds: Option<f64>,
    pub cancelled: bool,
    pub cached: bool,
}

/// The player model a report is against.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Played {
    /// Its name.
    pub model: Option<String>,
    pub player: String,
    pub trust: Option<serde_json::Number>,
    pub fit: String,
    pub note: String,
}

/// Where the flops were solved, and why there.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RunDevice {
    pub requested: String,
    pub source: String,
    pub used: String,
    pub why: Option<String>,
    /// Each worker's threads and memory.
    pub workers: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_worker_stopped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flops_by_device: Option<ByDevice>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ByDevice {
    pub cpu: usize,
    pub gpu: usize,
    pub both: usize,
}

/// What of a report's spot is read by itself; each flop's solve reads all of it.
#[derive(Deserialize, Default)]
pub(crate) struct ReportSpot {
    pub pot: Option<f64>,
    pub accuracy: Option<f64>,
    pub accuracy_of: Option<Rule>,
    pub max_iterations: Option<f64>,
    pub algorithm: Option<String>,
    pub storage: Option<String>,
    pub low_memory: Option<bool>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    equity: Option<Equity>,
}

#[derive(Deserialize)]
struct Equity {
    model: Option<String>,
}

impl ReportSpot {
    pub fn of(spot: &Value) -> Result<ReportSpot, String> {
        theta_runtime::words::part(spot).map_err(|e| format!("spot.{e}"))
    }

    /// What its solves stop by, as the spots' own answers say it: Pio's algorithms by the average.
    pub fn stops_by(&self) -> Rule {
        if self.thetas() { self.accuracy_of.unwrap_or_default() } else { Rule::Average }
    }

    /// Theta's own kernel.
    pub fn thetas(&self) -> bool {
        self.algorithm.as_deref().is_none_or(|a| a == theta_postflop::method::Algorithm::Theta.name())
    }

    /// Under a payout model an EV is prize money: no share of a pot in chips.
    pub fn in_prizes(&self) -> bool {
        self.equity.as_ref().and_then(|e| e.model.as_deref()).is_some_and(|m| m != "chip_ev")
    }
}

impl Report {
    /// Of an answer (`postflop_report`'s, also one from the solve cache).
    pub fn of(answer: &Value) -> Result<Report, String> {
        Report::deserialize(answer).map_err(|e| format!("the flop report's answer: {e}"))
    }

    pub fn text(&self) -> String {
        let mut s = self.in_short.text();
        s.push_str(&format!("{} flops{}{}\n", self.flops.len(), if self.cached { " (cached)" } else { "" }, if self.cancelled { " (stopped)" } else { "" }));
        s.push_str(&format!("  {}\n", self.bunching.text()));
        let mut say = |t: Option<String>| t.into_iter().for_each(|t| s.push_str(&format!("  {t}\n")));
        say(self.narrow_fold_flops.as_deref().map(crate::spots::bunching::narrow_flops_text));
        say(self.unsettled_flops.as_ref().filter(|u| !u.is_empty()).map(|u| format!("unsettled (the first decisions still moving at the cap): {}", u.join(", "))));
        say(self.least_exact.as_ref().and_then(|l| self.least_exact_text(l)));
        let other: Vec<String> = self.flops_by_storage.iter().filter(|(k, _)| *k != crate::spots::storage::Storage::F32.name()).map(|(k, n)| format!("{n} in {k}")).collect();
        say((!other.is_empty()).then(|| format!("storage: {}", other.join(", "))));
        [self.storage_note.as_ref(), self.villain_model.as_ref().map(|m| &m.note)].into_iter().flatten().for_each(|n| say(Some(format!("note: {n}"))));
        [&self.model_warning, &self.size_warning, &self.prune_warning].into_iter().flatten().for_each(|w| say(Some(format!("warning: {w}"))));
        say(self.skipped_flops.as_deref().and_then(crate::spots::faults::skipped_text));
        let mut line = |name: &str, x: &Mean| {
            let often = |f: &[Option<f64>], who: usize| f.iter().zip(self.averages.actions(who)).map(|(f, a)| format!("{} {:.0}%", a.label, f.unwrap_or(0.0) * 100.0)).collect::<Vec<_>>().join(", ");
            s.push_str(&format!("  {name:<14} OOP: {} | IP after check: {}\n", often(&x.oop, 0), often(&x.ip_after_check, 1)));
        };
        self.averages.overall.iter().for_each(|o| line("all", o));
        self.averages.groups.iter().for_each(|g| line(&format!("{} {}", g.by, g.value), &g.summary));
        s
    }

    fn least_exact_text(&self, l: &LeastExact) -> Option<String> {
        let pct = l.exploitability_pct?;
        let held = l.sides.worst_gain.as_ref().filter(|_| self.accuracy_of == Rule::Worst).map_or(pct, |g| g.gain_pct);
        let target = ReportSpot::of(&self.spot).ok()?.accuracy.filter(|t| *t > 0.0 && held > *t);
        let above = target.map_or(String::new(), |t| format!(", above the target {t} %{}", crate::accuracy::words(self.accuracy_of)));
        let against = if l.against_model { " against the model" } else { "" };
        Some(format!("least exact flop by its weaker side{against}: {}, {pct:.2}% of the pot on average{}{above}", l.flop, l.sides.beside(pct, 2)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// null is the default as nothing said is, and a wrong part of the spot is named.
    #[test]
    fn what_a_reports_solves_stop_by() {
        let of = |spot: Value| ReportSpot::of(&spot).unwrap().stops_by();
        for (rule, want) in [(json!(null), Rule::default()), (json!(Rule::Worst), Rule::Worst), (json!(Rule::Average), Rule::Average)] {
            assert_eq!(of(json!({"accuracy_of": rule})), want);
            assert_eq!(of(json!({"accuracy_of": rule, "algorithm": "pio_cfr"})), Rule::Average);
        }
        assert_eq!(of(json!({})), Rule::default());
        let refused = ReportSpot::of(&json!({"equity": "chip_ev"})).err().unwrap();
        assert!(refused.starts_with("spot.equity: "), "{refused}");
    }

    /// A row is read back as it was written; a name misspelled is refused with its own, not a flop without actions or weight.
    #[test]
    fn a_row_with_a_wrong_name_is_refused() {
        let actions = vec![TakenOnFlop { key: "check".into(), label: "Check".into(), frequency: Some(1.0), ev: None }];
        let row = Row { flop: "Kh7d2c".into(), weight: 3.0, oop: First { actions, ..First::default() }, root_movement_pp: Some(None), ..Row::default() };
        let said = serde_json::json!(row);
        assert_eq!(serde_json::json!(Row::deserialize(&said).unwrap()), said);
        for (at, name) in [("", "flop"), ("", "weight"), ("/texture", "pairing"), ("/oop", "actions"), ("/oop/actions/0", "key")] {
            let mut wrong = said.clone();
            let part = wrong.pointer_mut(at).unwrap().as_object_mut().unwrap();
            let v = part.remove(name).unwrap();
            part.insert(format!("{name}x"), v);
            assert!(Row::deserialize(&wrong).is_err_and(|e| e.to_string().contains(&format!("missing field `{name}`"))), "{at}/{name}");
        }
    }
}
