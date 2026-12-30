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

use serde_json::{json, Value};

/// A kind of flop needs this many flops in the report to be named.
pub const MIN_FLOPS: usize = 3;

/// "bet 75" -> "b75", "raise 100" -> "r100", "allin" -> "all-in", others as they are.
pub fn size_name(key: &str) -> String {
    if let Some(x) = key.strip_prefix("bet ") {
        format!("b{x}")
    } else if let Some(x) = key.strip_prefix("raise ") {
        format!("r{x}")
    } else if key == "allin" {
        "all-in".into()
    } else {
        key.to_string()
    }
}

fn pct(x: f64) -> String {
    format!("{:.0}%", x * 100.0)
}

/// The verb for an action key: "bets b75", "checks", "folds", "calls", "goes all-in".
fn doing(key: &str) -> String {
    match key {
        "check" => "checks".into(),
        "fold" => "folds".into(),
        "call" => "calls".into(),
        "allin" => "goes all-in".into(),
        k if k.starts_with("bet ") => format!("bets {}", size_name(k)),
        k if k.starts_with("raise ") => format!("raises {}", size_name(k)),
        k => k.to_string(),
    }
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

/// The side's action list in a row.
fn actions<'a>(row: &'a Value, side: &str) -> Option<&'a Vec<Value>> {
    if side == "oop" { row["oop"]["actions"].as_array() } else { row["ip"]["actions_after_check"].as_array() }
}

fn freq(list: &[Value], key: &str) -> f64 {
    list.iter().find(|a| a["key"] == key).and_then(|a| a["frequency"].as_f64()).unwrap_or(0.0)
}

fn matches(row: &Value, by: &str, value: &str) -> bool {
    let t = &row["texture"];
    match by {
        "connected" => t["pairing"] == "unpaired" && t["connected"] == (value == "connected"),
        _ => t[by] == value,
    }
}

/// The kinds of flop with at least [`MIN_FLOPS`] flops: (by, value, rows).
fn kinds<'a>(rows: &[&'a Value]) -> Vec<(String, String, Vec<&'a Value>)> {
    let mut out = Vec::new();
    for (by, values) in [
        ("high", vec!["A", "K", "Q", "J", "T", "9 or lower"]),
        ("pairing", vec!["unpaired", "paired", "trips"]),
        ("suits", vec!["rainbow", "two-tone", "monotone"]),
        ("connected", vec!["connected", "disconnected"]),
    ] {
        for v in values {
            let members: Vec<&Value> = rows.iter().copied().filter(|r| matches(r, by, v)).collect();
            if members.len() >= MIN_FLOPS {
                out.push((by.to_string(), v.to_string(), members));
            }
        }
    }
    out
}

fn weighted(rows: &[&Value], f: &dyn Fn(&Value) -> Option<f64>) -> Option<f64> {
    let (mut w, mut s) = (0.0, 0.0);
    for r in rows {
        if let Some(x) = f(r).filter(|x| x.is_finite()) {
            let wt = r["weight"].as_f64().unwrap_or(1.0);
            w += wt;
            s += wt * x;
        }
    }
    (w > 0.0).then(|| s / w)
}

/// The kinds of flop where `f` is highest and lowest: ((name, value), (name, value)), when
/// there are at least two kinds and they differ.
fn extremes(kinds: &[(String, String, Vec<&Value>)], f: &dyn Fn(&Value) -> Option<f64>) -> Option<((String, f64), (String, f64))> {
    let vals: Vec<(String, f64)> = kinds.iter().filter_map(|(by, v, m)| weighted(m, f).map(|x| (kind_name(by, v), x))).collect();
    if vals.len() < 2 {
        return None;
    }
    // The first kind on a tie (the report's order: high card, pairing, suits, connected).
    let hi = vals.iter().fold(None::<&(String, f64)>, |m, x| if m.is_none_or(|m| x.1 > m.1) { Some(x) } else { m })?.clone();
    let lo = vals.iter().fold(None::<&(String, f64)>, |m, x| if m.is_none_or(|m| x.1 < m.1) { Some(x) } else { m })?.clone();
    (hi.0 != lo.0).then_some((hi, lo))
}

/// The summary of one decision of a report (`side`: "oop" or "ip_after_check").
fn side_summary(report: &Value, side: &str) -> Value {
    let rows: Vec<Value> = report["flops"].as_array().cloned().unwrap_or_default();
    let who = if side == "oop" { "OOP" } else { "IP" };
    let row_side = if side == "oop" { "oop" } else { "ip" };
    let all: Vec<&Value> = rows.iter().filter(|r| actions(r, row_side).is_some_and(|a| !a.is_empty())).collect();
    if all.is_empty() {
        return Value::Null;
    }
    // The action keys of this decision, in the report's order.
    let mut keys: Vec<String> = Vec::new();
    for r in &all {
        for a in actions(r, row_side).into_iter().flatten() {
            let k = a["key"].as_str().unwrap_or("").to_string();
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    let overall: Vec<(String, f64)> = keys.iter().map(|k| (k.clone(), weighted(&all, &|r| actions(r, row_side).map(|a| freq(a, k))).unwrap_or(0.0))).collect();
    let mut lines = Vec::new();

    // 1. How often the player acts and with which size.
    let aggressive: Vec<&(String, f64)> = overall.iter().filter(|(k, _)| is_aggressive(k)).collect();
    let acts: f64 = aggressive.iter().map(|x| x.1).sum();
    let passive = overall.iter().find(|(k, _)| k == "check").or_else(|| overall.iter().find(|(k, _)| k == "fold"));
    let place = if side == "oop" { "first to act" } else { "after a check" };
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
        if let Some(((hi, a), (lo, b))) = extremes(&kinds, &|r| actions(r, row_side).map(|l| freq(l, key))) {
            let s = format!("{} {} most on {hi} ({} of the time) and least on {lo} ({}).", who, doing(key), pct(a), pct(b));
            kind_lines.push(json!({"action": key, "most": {"kind": hi, "frequency": a}, "least": {"kind": lo, "frequency": b}}));
            lines.push(s);
        }
    }

    // 3. The hand classes they come from (the report's by_class: share x frequency).
    let classes = &report["by_class"][side];
    let class_keys: Vec<String> = report[if side == "oop" { "oop_actions" } else { "ip_actions" }]
        .as_array()
        .map(|a| a.iter().map(|x| x["key"].as_str().unwrap_or("").to_string()).collect())
        .unwrap_or_default();
    let mut class_lines = Vec::new();
    for key in biggest.iter().chain(passive.map(|p| &p.0)) {
        let Some(k) = class_keys.iter().position(|x| x == key) else { continue };
        let mut parts: Vec<(String, f64)> = classes
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| (c["group"].as_str().unwrap_or("").to_string(), c["share"].as_f64().unwrap_or(0.0) * c["actions"][k].as_f64().unwrap_or(0.0)))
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
    let pot = report["spot"]["pot"].as_f64().unwrap_or(0.0);
    let mut ev_line = Value::Null;
    // Under a payout model an EV is prize money: no share of a pot in chips ("8073%"), so the amounts themselves.
    let prizes = report["spot"]["equity"]["model"].as_str().is_some_and(|m| m != "chip_ev");
    if prizes {
        let ev = |r: &Value| r[row_side]["ev"].as_f64();
        if let Some(((hi, a), (lo, b))) = extremes(&kinds, &ev) {
            lines.push(format!("{who}'s EV in prize money is best on {hi} ({a:.2}) and worst on {lo} ({b:.2})."));
        }
    } else if pot > 0.0 {
        let ev = |r: &Value| r[row_side]["ev"].as_f64().map(|x| x / pot);
        if let Some(((hi, a), (lo, b))) = extremes(&kinds, &ev) {
            lines.push(format!("{who}'s EV share of the pot is best on {hi} ({}) and worst on {lo} ({}).", pct(a), pct(b)));
            ev_line = json!({"best": {"kind": hi, "share": a}, "worst": {"kind": lo, "share": b}, "overall": weighted(&all, &ev)});
        }
    }

    // 5. The flops furthest from the average play (sum of the frequency differences / 2).
    let mut far: Vec<(String, f64)> = all
        .iter()
        .map(|r| {
            let list = actions(r, row_side).unwrap();
            let d: f64 = overall.iter().map(|(k, f)| (freq(list, k) - f).abs()).sum::<f64>() / 2.0;
            (r["flop"].as_str().unwrap_or("").to_string(), d)
        })
        .collect();
    far.sort_by(|a, b| b.1.total_cmp(&a.1));
    far.truncate(3);
    if all.len() >= MIN_FLOPS && !far.is_empty() {
        lines.push(format!(
            "Furthest from {who}'s average play: {}.",
            far.iter()
                .map(|(f, d)| {
                    let r = all.iter().find(|r| r["flop"] == f.as_str()).unwrap();
                    let list = actions(r, row_side).unwrap();
                    let top = list.iter().max_by(|a, b| a["frequency"].as_f64().unwrap_or(0.0).total_cmp(&b["frequency"].as_f64().unwrap_or(0.0))).unwrap();
                    format!("{f} ({} {} of the time; {} points off)", doing(top["key"].as_str().unwrap_or("")), pct(top["frequency"].as_f64().unwrap_or(0.0)), (d * 100.0).round())
                })
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    json!({
        "player": who, "decision": place, "flops": all.len(),
        "actions": overall.iter().map(|(k, f)| json!({"key": k, "name": size_name(k), "frequency": f})).collect::<Vec<_>>(),
        "kinds": kind_lines, "classes": class_lines, "ev_share": ev_line,
        "furthest": far.iter().map(|(f, d)| json!({"flop": f, "distance": d})).collect::<Vec<_>>(),
        "lines": lines,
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

/// The "In short" block of a report (the aggregate of `postflop_report`, with `spot`).
pub fn in_short(report: &Value) -> Value {
    json!({
        "oop": side_summary(report, "oop"),
        "ip_after_check": side_summary(report, "ip_after_check"),
        "min_flops_per_kind": MIN_FLOPS,
    })
}

/// The block as text, one line each.
pub fn text(v: &Value) -> String {
    let mut s = String::from("In short:\n");
    for side in ["oop", "ip_after_check"] {
        for l in v[side]["lines"].as_array().into_iter().flatten() {
            s.push_str(&format!("  {}\n", l.as_str().unwrap_or("")));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(flop: &str, weight: f64, high: &str, suits: &str, b75: f64, b33: f64, ev: f64) -> Value {
        json!({"flop": flop, "weight": weight, "texture": {"high": high, "pairing": "unpaired", "suits": suits, "connected": false},
               "oop": {"ev": ev, "actions": [{"key": "check", "frequency": 1.0 - b75 - b33}, {"key": "bet 33", "frequency": b33}, {"key": "bet 75", "frequency": b75}]},
               "ip": {"ev": 10.0 - ev, "actions_after_check": [{"key": "check", "frequency": 0.5}, {"key": "bet 75", "frequency": 0.5}]}})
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
        let report = json!({"flops": flops, "spot": {"pot": 10.0},
            "oop_actions": [{"key": "check"}, {"key": "bet 33"}, {"key": "bet 75"}],
            "by_class": {"oop": [{"group": "strong made hands", "share": 0.2, "actions": [0.1, 0.1, 0.8]}, {"group": "air", "share": 0.5, "actions": [0.7, 0.2, 0.1]}]}});
        let v = in_short(&report);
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
        let mut icm = report.clone();
        icm["spot"]["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
        let v = in_short(&icm);
        let lines: Vec<&str> = v["oop"]["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
        assert!(v["oop"]["ev_share"].is_null() && !lines.iter().any(|l| l.contains("share of the pot")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("EV in prize money is best on A-high flops (6.00) and worst on 9-high or lower flops (3.00)")), "{lines:?}");
        // The suits kinds: rainbow and two-tone have three flops each and are named too.
        assert_eq!(size_name("bet 75"), "b75");
        assert_eq!(size_name("raise 100"), "r100");
        // A kind with fewer than three flops is not named.
        let few = json!({"flops": [row("AcTd6h", 1.0, "A", "rainbow", 0.6, 0.2, 6.0), row("9c8c4d", 1.0, "9 or lower", "two-tone", 0.0, 0.1, 3.0)], "spot": {"pot": 10.0}});
        let f = in_short(&few);
        assert!(f["oop"]["kinds"].as_array().unwrap().is_empty());
        assert!(!text(&v).is_empty());
    }
}
