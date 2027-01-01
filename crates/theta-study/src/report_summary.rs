//! "In short": a flop report's main points in plain words, from the report's own numbers (no
//! solve and no language model). For each decision the report reads (OOP's first action, IP's
//! after a check):
//!
//! - how often the player acts and with which size ("bets b75 42% of the time");
//! - the kinds of flop where the biggest size and the check (or fold) are used most and least;
//! - the hand classes those two actions come from;
//! - where the player's EV share of the pot is best and worst;
//! - the flops furthest from the average play.
//!
//! Every number is a weighted average over the report's flops (each weighted by how many flops it
//! stands for). A kind of flop is named only when the report has at least three flops of it.
//! Sizes are written bNN (a bet of NN % of the pot), rNN for a raise; frequencies "X% of the time".
//!
//! The idea (an "In short" block on top of a report) comes from GTOpen
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0, docs/using_gtopen.md); this is theta's own code.

use crate::flop_report::{taken, Averages, ReportSpot, Row, TakenOnFlop, KINDS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The block, one part for each decision (none: no flop of the report has it).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct InShort {
    pub oop: Option<Summary>,
    pub ip_after_check: Option<Summary>,
    pub min_flops_per_kind: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Summary {
    pub player: String,
    pub decision: String,
    pub flops: usize,
    pub actions: Vec<Value>,
    pub kinds: Vec<Value>,
    pub classes: Vec<Value>,
    pub ev_share: Value,
    pub furthest: Vec<Value>,
    /// In plain words.
    pub lines: Vec<String>,
}

/// A kind of flop needs this many flops in the report to be named.
pub const MIN_FLOPS: usize = 3;

/// A key of an action in short: "bet 75" -> "b75", "raise 100" -> "r100", others as they are ("check", "call", "fold", "allin").
pub(crate) fn short_key(key: &str) -> String {
    if let Some(x) = key.strip_prefix("bet ") {
        format!("b{x}")
    } else if let Some(x) = key.strip_prefix("raise ") {
        format!("r{x}")
    } else {
        key.to_string()
    }
}

/// [`short_key`] as a name: "allin" is "all-in".
pub fn size_name(key: &str) -> String {
    if key == "allin" { "all-in".into() } else { short_key(key) }
}

fn pct(x: f64) -> String {
    format!("{:.0}%", x * 100.0)
}

/// What a player does, by an action's short key: "bets b75", "raises r55", "checks", "goes all-in"; "bet" is any bet.
pub(crate) fn verb(short: &str) -> String {
    match short {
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

/// [`verb`] of an action's whole key ("bet 75").
fn doing(key: &str) -> String {
    verb(&short_key(key))
}

fn is_aggressive(key: &str) -> bool {
    key.starts_with("bet ") || key.starts_with("raise ") || key == "allin"
}

fn size_of(key: &str) -> f64 {
    if key == "allin" {
        return f64::INFINITY;
    }
    key.split(' ').nth(1).and_then(|x| x.parse().ok()).unwrap_or(0.0)
}

/// Name of a texture group as the report's groups give it.
fn kind_name(by: &str, value: &str) -> String {
    match by {
        "high" if value == "9 or lower" => "9-high or lower flops".into(),
        "high" => format!("{value}-high flops"),
        "connected" => format!("{value} unpaired flops"),
        _ => format!("{value} flops"),
    }
}

/// The kinds of flop with at least [`MIN_FLOPS`] flops: (by, value, rows).
fn kinds<'a>(rows: &[&'a Row]) -> Vec<(&'static str, &'static str, Vec<&'a Row>)> {
    let of = |by, value| (by, value, rows.iter().copied().filter(|r| r.texture.is(by, value)).collect::<Vec<_>>());
    KINDS.iter().flat_map(|(by, values)| values.iter().map(move |v| of(*by, *v))).filter(|(_, _, m)| m.len() >= MIN_FLOPS).collect()
}

fn weighted(rows: &[&Row], f: &dyn Fn(&Row) -> Option<f64>) -> Option<f64> {
    let (mut w, mut s) = (0.0, 0.0);
    for r in rows {
        if let Some(x) = f(r).filter(|x| x.is_finite()) {
            w += r.weight;
            s += r.weight * x;
        }
    }
    (w > 0.0).then(|| s / w)
}

/// The kinds of flop where `f` is highest and lowest: ((name, value), (name, value)), when
/// there are at least two kinds and they differ.
fn extremes(kinds: &[(&str, &str, Vec<&Row>)], f: &dyn Fn(&Row) -> Option<f64>) -> Option<((String, f64), (String, f64))> {
    let vals: Vec<(String, f64)> = kinds.iter().filter_map(|(by, v, m)| weighted(m, f).map(|x| (kind_name(by, v), x))).collect();
    if vals.len() < 2 {
        return None;
    }
    // The first kind on a tie (the report's order: high card, pairing, suits, connected).
    let hi = vals.iter().fold(None::<&(String, f64)>, |m, x| if m.is_none_or(|m| x.1 > m.1) { Some(x) } else { m })?.clone();
    let lo = vals.iter().fold(None::<&(String, f64)>, |m, x| if m.is_none_or(|m| x.1 < m.1) { Some(x) } else { m })?.clone();
    (hi.0 != lo.0).then_some((hi, lo))
}

/// The summary of one decision of a report: OOP's first (`side` 0) or IP's after a check (1). None: no flop has it.
fn side_summary(averages: &Averages, rows: &[Row], spot: &ReportSpot, side: usize) -> Option<Summary> {
    let who = ["OOP", "IP"][side];
    let all: Vec<&Row> = rows.iter().filter(|r| !r.side(side).actions.is_empty()).collect();
    if all.is_empty() {
        return None;
    }
    // The action keys of this decision, in the report's order.
    let mut keys: Vec<&str> = Vec::new();
    for a in all.iter().flat_map(|r| r.side(side).actions) {
        if !keys.contains(&a.key.as_str()) {
            keys.push(&a.key);
        }
    }
    let overall: Vec<(String, f64)> = keys.iter().map(|k| (k.to_string(), weighted(&all, &|r| Some(taken(r.side(side).actions, k))).unwrap_or(0.0))).collect();
    let mut lines = Vec::new();

    // 1. How often the player acts and with which size.
    let aggressive: Vec<&(String, f64)> = overall.iter().filter(|(k, _)| is_aggressive(k)).collect();
    let acts: f64 = aggressive.iter().map(|x| x.1).sum();
    let passive = overall.iter().find(|(k, _)| k == "check").or_else(|| overall.iter().find(|(k, _)| k == "fold"));
    let place = if side == 0 { "first to act" } else { "after a check" };
    if !aggressive.is_empty() {
        let parts: Vec<String> = aggressive.iter().filter(|x| x.1 >= crate::tolerances::WORTH_SAYING).map(|(k, f)| format!("{} {} of the time", doing(k), pct(*f))).collect();
        let mut s = format!("{who} ({place}) {}", if parts.is_empty() { format!("almost never bets ({} of the time)", pct(acts)) } else { parts.join(", ") });
        if aggressive.len() > 1 && !parts.is_empty() {
            s.push_str(&format!(" ({} in all)", pct(acts)));
        }
        if let Some((k, f)) = passive {
            s.push_str(&format!("; {} {} of the time", doing(k), pct(*f)));
        }
        lines.push(s + ".");
    } else if let Some((k, f)) = passive {
        lines.push(format!("{who} ({place}) {} {} of the time.", doing(k), pct(*f)));
    }

    // 2. Where the biggest size and the check (or fold) are used most and least.
    let kinds = kinds(&all);
    let biggest = aggressive.iter().max_by(|a, b| size_of(&a.0).total_cmp(&size_of(&b.0))).map(|x| x.0.clone());
    let mut kind_lines = Vec::new();
    for key in biggest.iter().chain(passive.map(|p| &p.0)) {
        if let Some(((hi, a), (lo, b))) = extremes(&kinds, &|r| Some(taken(r.side(side).actions, key))) {
            let s = format!("{} {} most on {hi} ({} of the time) and least on {lo} ({}).", who, doing(key), pct(a), pct(b));
            kind_lines.push(json!({"action": key, "most": {"kind": hi, "frequency": a}, "least": {"kind": lo, "frequency": b}}));
            lines.push(s);
        }
    }

    // 3. The hand classes they come from (the report's by_class: share x frequency).
    let mut class_lines = Vec::new();
    for key in biggest.iter().chain(passive.map(|p| &p.0)) {
        let Some(k) = averages.actions(side).iter().position(|x| x.key == *key) else { continue };
        let mut parts: Vec<(&str, f64)> = averages
            .by_class
            .of(side)
            .iter()
            .map(|c| (c.group.as_str(), c.share.unwrap_or(0.0) * c.actions[k].unwrap_or(0.0)))
            .filter(|x| x.1 > 0.0)
            .collect();
        let total: f64 = parts.iter().map(|x| x.1).sum();
        if total <= 0.0 {
            continue;
        }
        parts.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top: Vec<String> = parts.iter().take(3).map(|(g, x)| format!("{g} ({})", pct(x / total))).collect();
        lines.push(format!("{who}'s {} come mostly from {}.", noun(key), top.join(", ")));
        class_lines.push(json!({"action": key, "from": parts.iter().take(3).map(|(g, x)| json!({"group": g, "share": x / total})).collect::<Vec<_>>()}));
    }

    // 4. EV share of the pot: best and worst kinds of flop.
    let pot = spot.pot.unwrap_or(0.0);
    let mut ev_line = Value::Null;
    // Under a payout model an EV is prize money: no share of a pot in chips ("8073%"), so the amounts themselves.
    if spot.in_prizes() {
        let ev = |r: &Row| r.side(side).ev;
        if let Some(((hi, a), (lo, b))) = extremes(&kinds, &ev) {
            lines.push(format!("{who}'s EV in prize money is best on {hi} ({a:.2}) and worst on {lo} ({b:.2})."));
        }
    } else if pot > 0.0 {
        let ev = |r: &Row| r.side(side).ev.map(|x| x / pot);
        if let Some(((hi, a), (lo, b))) = extremes(&kinds, &ev) {
            lines.push(format!("{who}'s EV share of the pot is best on {hi} ({}) and worst on {lo} ({}).", pct(a), pct(b)));
            ev_line = json!({"best": {"kind": hi, "share": a}, "worst": {"kind": lo, "share": b}, "overall": weighted(&all, &ev)});
        }
    }

    // 5. The flops furthest from the average play (sum of the frequency differences / 2).
    let off = |r: &Row| overall.iter().map(|(k, f)| (taken(r.side(side).actions, k) - f).abs()).sum::<f64>() / 2.0;
    let mut far: Vec<(&Row, f64)> = all.iter().map(|r| (*r, off(r))).collect();
    far.sort_by(|a, b| b.1.total_cmp(&a.1));
    far.truncate(3);
    if all.len() >= MIN_FLOPS && !far.is_empty() {
        lines.push(format!(
            "Furthest from {who}'s average play: {}.",
            far.iter()
                .filter_map(|(r, d)| {
                    let often = |a: &TakenOnFlop| a.frequency.unwrap_or(0.0);
                    let top = r.side(side).actions.iter().max_by(|a, b| often(a).total_cmp(&often(b)))?;
                    Some(format!("{} ({} {} of the time; {} points off)", r.flop, doing(&top.key), pct(often(top)), (d * 100.0).round()))
                })
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    Some(Summary {
        player: who.into(), decision: place.into(), flops: all.len(),
        actions: overall.iter().map(|(k, f)| json!({"key": k, "name": size_name(k), "frequency": f})).collect(),
        kinds: kind_lines, classes: class_lines, ev_share: ev_line, furthest: far.iter().map(|(r, d)| json!({"flop": r.flop, "distance": d})).collect(), lines,
    })
}

/// The action as a plural noun: "b75 bets", "checks", "all-ins".
fn noun(key: &str) -> String {
    match key {
        "check" => "checks".into(),
        "fold" => "folds".into(),
        "call" => "calls".into(),
        "allin" => "all-ins".into(),
        k if k.starts_with("bet ") => format!("{} bets", size_name(k)),
        k if k.starts_with("raise ") => format!("{} raises", size_name(k)),
        k => k.to_string(),
    }
}

impl InShort {
    /// Of the flops `rows`, their averages and the spot they are of.
    pub(crate) fn of(averages: &Averages, rows: &[Row], spot: &ReportSpot) -> InShort {
        InShort { oop: side_summary(averages, rows, spot, 0), ip_after_check: side_summary(averages, rows, spot, 1), min_flops_per_kind: MIN_FLOPS }
    }

    /// One line each.
    pub fn text(&self) -> String {
        let mut s = String::from("In short:\n");
        [&self.oop, &self.ip_after_check].into_iter().flatten().flat_map(|x| &x.lines).for_each(|l| s.push_str(&format!("  {l}\n")));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flop_report::{AfterCheck, ClassMean, First, Texture};

    fn row(flop: &str, weight: f64, high: &str, suits: &str, b75: f64, b33: f64, ev: f64) -> Row {
        let taken = |l: &[(&str, f64)]| l.iter().map(|(k, f)| TakenOnFlop { key: k.to_string(), label: k.to_string(), frequency: Some(*f), ev: None }).collect::<Vec<_>>();
        Row {
            flop: flop.into(), weight, texture: Texture { high: high.into(), pairing: "unpaired".into(), suits: suits.into(), connected: false },
            oop: First { ev: Some(ev), actions: taken(&[("check", 1.0 - b75 - b33), ("bet 33", b33), ("bet 75", b75)]), ..First::default() },
            ip: AfterCheck { ev: Some(10.0 - ev), actions_after_check: Some(taken(&[("check", 0.5), ("bet 75", 0.5)])), ..AfterCheck::default() }, ..Row::default()
        }
    }

    #[test]
    fn plain_words_from_the_report_numbers() {
        // Three A-high rainbow flops bet b75 a lot; three 9-high two-tone flops check.
        let flops = vec![
            row("AcTd6h", 1.0, "A", "rainbow", 0.6, 0.2, 6.0),
            row("Ac8d3h", 1.0, "A", "rainbow", 0.6, 0.2, 6.0),
            row("AcJd4h", 2.0, "A", "rainbow", 0.6, 0.2, 6.0),
            row("9c8c4d", 1.0, "9 or lower", "two-tone", 0.0, 0.1, 3.0),
            row("7c6c2d", 1.0, "9 or lower", "two-tone", 0.0, 0.1, 3.0),
            row("8c5c3d", 1.0, "9 or lower", "two-tone", 0.1, 0.1, 3.0),
        ];
        let mut averages = Averages::of(&flops);
        let class = |group: &str, share: f64, f: [f64; 3]| ClassMean { group: group.into(), share: Some(share), actions: f.map(Some).to_vec() };
        averages.by_class.oop = vec![class("strong made hands", 0.2, [0.1, 0.1, 0.8]), class("air", 0.5, [0.7, 0.2, 0.1])];
        let short = |averages: &Averages, flops: &[Row], spot: Value| json!(InShort::of(averages, flops, &ReportSpot::of(&spot).unwrap()));
        let v = short(&averages, &flops, json!({"pot": 10.0}));
        let o = &v["oop"];
        // Weighted (A-high weights 1+1+2, low 1+1+1): b75 = (0.6*4 + 0.1)/7 = 0.357.
        let b75 = o["actions"].as_array().unwrap().iter().find(|a| a["key"] == "bet 75").unwrap()["frequency"].as_f64().unwrap();
        assert!((b75 - 2.5 / 7.0).abs() < 1e-9);
        let lines: Vec<&str> = o["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
        assert!(lines[0].starts_with("OOP (first to act) bets b33 "), "{}", lines[0]);
        assert!(lines[0].contains("bets b75 36% of the time"), "{}", lines[0]);
        assert!(lines[0].contains("checks"), "{}", lines[0]);
        assert!(lines.iter().any(|l| l.contains("bets b75 most on A-high flops (60% of the time) and least on 9-high or lower flops (3%)")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("checks most on 9-high or lower flops")), "{lines:?}");
        // b75 from strong made hands (0.2*0.8 = 0.16) before air (0.05).
        assert!(lines.iter().any(|l| l.starts_with("OOP's b75 bets come mostly from strong made hands (76%)")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("EV share of the pot is best on A-high flops (60%) and worst on 9-high or lower flops (30%)")), "{lines:?}");
        assert!(lines.last().unwrap().starts_with("Furthest from OOP's average play: "));
        // Under ICM the EVs are prize money: named as that, never as a share of the pot.
        let v = short(&averages, &flops, json!({"pot": 10.0, "equity": {"model": "icm", "payouts": [50, 30, 20]}}));
        let lines: Vec<&str> = v["oop"]["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
        assert!(v["oop"]["ev_share"].is_null() && !lines.iter().any(|l| l.contains("share of the pot")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("EV in prize money is best on A-high flops (6.00) and worst on 9-high or lower flops (3.00)")), "{lines:?}");
        // The suits kinds: rainbow and two-tone have three flops each and are named too.
        assert_eq!(size_name("bet 75"), "b75");
        assert_eq!(size_name("raise 100"), "r100");
        // A kind with fewer than three flops is not named.
        let few = [row("AcTd6h", 1.0, "A", "rainbow", 0.6, 0.2, 6.0), row("9c8c4d", 1.0, "9 or lower", "two-tone", 0.0, 0.1, 3.0)];
        let f = short(&Averages::of(&few), &few, json!({"pot": 10.0}));
        assert!(f["oop"]["kinds"].as_array().unwrap().is_empty());
        assert!(InShort::deserialize(&v).unwrap().text().contains("OOP's EV in prize money"));
    }
}
