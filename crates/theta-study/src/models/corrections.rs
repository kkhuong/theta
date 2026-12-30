//! Raise corrections in player models: a model's answer to a raise moved by who raised, the size
//! faced, the player's own stack and his hand. After GTOpen's measured raise corrections
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0: PR #223, docs/raise_corrections.md, v1.43.0).
//! The idea (a model built from real hands answers each raise by its context, not with one number
//! per situation; "Corrected for this raise" where it applied) comes from there. The form is
//! theta's own: GTOpen fits a log-odds table over 21 spot features × 5 hand features; theta keeps
//! **counted tables** with an evidence label on every number, like the rest of a model (W27).
//!
//! A table belongs to one entry of the profile (position × spot facing a raise) and holds:
//!
//! - `base`: the shares of the whole entry when the table was counted (fold, call, raise, allin);
//! - `cells`: the shares in one context: `raiser` (the last raiser's position group), `size` (the
//!   raise faced as % of the effective stack), `stack` (the effective stack in bb); `*` = any;
//! - `hands` (optional): the shares by hand group, counted only where the player's cards are
//!   known at every decision (the hero's own hands: an opponent's cards are known only at a
//!   showdown, which never shows a fold), with `hands_base` the same decisions' overall shares.
//!
//! Applying (`tilt`): the decision's context picks the most specific cell (`PATTERNS`, in order);
//! each action of the model's entry is multiplied by `cell / base` and the result rescaled to the
//! entry's total. On an unchanged VAULT model this gives the cell's own shares; on an edited model
//! the correction acts on top of the edit. No cell: the entry as it is (evidence `fallback`).
//! The hand table shapes which hand groups take which action (iterative proportional fitting to
//! the corrected totals); inside a group, hands are still chosen by least EV loss.
//!
//! The raise size in bb is the size as % of the stack times the stack, so the (size, stack) grid
//! covers both of GTOpen's size measures (bb and % of stack).

use serde_json::{json, Map, Value};

/// Spots that face a raise: the only ones a table can belong to.
pub const RAISE_SPOTS: [&str; 6] = ["vs_open", "cold_vs_3bet", "vs_3bet", "vs_4bet", "limp_vs_raise", "call_vs_raise"];
/// The raiser's position group.
pub const RAISERS: [&str; 7] = ["EP", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
/// The raise faced (raise-to, at most the player's stack) as a share of the effective stack.
pub const SIZES: [&str; 5] = ["<10%", "10-20%", "20-35%", "35-60%", "60%+"];
const SIZE_CUTS: [f64; 4] = [0.10, 0.20, 0.35, 0.60];
/// The effective stack (the smaller of the player's stack and the largest other stack still in
/// the hand), in big blinds, before blinds and antes.
pub const STACKS: [&str; 5] = ["<12bb", "12-20bb", "20-35bb", "35-60bb", "60bb+"];
const STACK_CUTS: [f64; 4] = [12.0, 20.0, 35.0, 60.0];
/// Hand groups.
pub const HANDS: [(&str, &str); 8] = [
    ("pair", "pocket pairs"),
    ("suited_ace", "Axs"),
    ("offsuit_ace", "Axo"),
    ("suited_broadway", "two cards T or higher, suited (no ace)"),
    ("offsuit_broadway", "two cards T or higher, offsuit (no ace)"),
    ("suited_connector", "other suited hands with a gap of at most one (54s, 64s ... T9s)"),
    ("suited_other", "other suited hands"),
    ("offsuit_other", "other offsuit hands"),
];
/// Which context dimensions a cell names (raiser, size, stack), most specific first: the lookup
/// order. The all-`*` cell is the base.
pub const PATTERNS: [[bool; 3]; 7] =
    [[true, true, true], [false, true, true], [true, true, false], [false, true, false], [true, false, true], [false, false, true], [true, false, false]];

const ACTS: [&str; 4] = ["fold", "call", "raise", "allin"];

pub fn size_bucket(faced: f64, effective: f64) -> &'static str {
    let q = if effective > 0.0 { (faced.min(effective) / effective).max(0.0) } else { 1.0 };
    SIZES[SIZE_CUTS.iter().take_while(|&&c| q >= c - 1e-12).count()]
}

pub fn stack_bucket(effective_bb: f64) -> &'static str {
    STACKS[STACK_CUTS.iter().take_while(|&&c| effective_bb >= c - 1e-12).count()]
}

/// A hand's group from its two ranks (0 = deuce .. 12 = ace) and suitedness.
pub fn hand_group(a: usize, b: usize, suited: bool) -> &'static str {
    let (hi, lo) = (a.max(b), a.min(b));
    if hi == lo {
        "pair"
    } else if hi == 12 {
        if suited { "suited_ace" } else { "offsuit_ace" }
    } else if lo >= 8 {
        if suited { "suited_broadway" } else { "offsuit_broadway" }
    } else if suited && hi - lo <= 2 {
        "suited_connector"
    } else if suited {
        "suited_other"
    } else {
        "offsuit_other"
    }
}

/// The group of one of theta's 169 hand classes.
pub fn class_group(class: usize) -> &'static str {
    let (row, col) = (class / 13, class % 13);
    hand_group(row, col, row > col)
}

/// The group of two cards as VAULT writes them (`"Ad"`, `"Tc"`).
pub fn cards_group(cards: &[&str]) -> Option<&'static str> {
    if cards.len() != 2 {
        return None;
    }
    let rank = |c: &str| "23456789TJQKA".find(c.chars().next()?.to_ascii_uppercase());
    let suit = |c: &str| c.chars().nth(1).map(|s| s.to_ascii_lowercase());
    Some(hand_group(rank(cards[0])?, rank(cards[1])?, suit(cards[0])? == suit(cards[1])?))
}

/// The context of a decision facing a raise.
#[derive(Clone, Debug, PartialEq)]
pub struct Situation {
    pub raiser: String,
    pub faced_bb: f64,
    pub effective_bb: f64,
}

impl Situation {
    pub fn size(&self) -> &'static str {
        size_bucket(self.faced_bb, self.effective_bb)
    }
    pub fn stack(&self) -> &'static str {
        stack_bucket(self.effective_bb)
    }
    /// The cell keys of a pattern (`*` where the pattern leaves a dimension out).
    pub fn keys(&self, p: [bool; 3]) -> [String; 3] {
        let pick = |on: bool, v: &str| if on { v.to_string() } else { "*".to_string() };
        [pick(p[0], &self.raiser), pick(p[1], self.size()), pick(p[2], self.stack())]
    }
    pub fn to_json(&self) -> Value {
        json!({"raiser": self.raiser, "faced_bb": round(self.faced_bb, 2), "effective_bb": round(self.effective_bb, 2),
               "faced_pct": round(100.0 * (self.faced_bb.min(self.effective_bb) / self.effective_bb.max(crate::tolerances::NOT_ZERO)), 1),
               "size": self.size(), "stack": self.stack()})
    }
}

fn round(x: f64, d: i32) -> f64 {
    let m = 10f64.powi(d);
    (x * m).round() / m
}

// ------------------------------------------------------------------ the table in a profile

/// Checks a profile's `corrections` ({position: {spot: table}}) and writes every number as
/// {value, evidence, n}.
pub fn normalize(v: &Value) -> Result<Value, String> {
    let mut out = Map::new();
    for (pos, spots) in v.as_object().ok_or("corrections: an object of positions")? {
        if !super::POSITIONS.contains(&pos.as_str()) && !super::preflop::is_seat_name(pos) {
            return Err(format!("corrections: position \"{pos}\""));
        }
        let mut sp = Map::new();
        for (spot, t) in spots.as_object().ok_or(format!("corrections.{pos}: an object of spots"))? {
            if !RAISE_SPOTS.contains(&spot.as_str()) {
                return Err(format!("corrections.{pos}: spot \"{spot}\" (a spot facing a raise: {})", RAISE_SPOTS.join(", ")));
            }
            let what = format!("corrections.{pos}.{spot}");
            let t = t.as_object().ok_or(format!("{what}: {{base, cells, hands, hands_base}}"))?;
            for k in t.keys() {
                if !["base", "cells", "hands", "hands_base"].contains(&k.as_str()) {
                    return Err(format!("{what}: unknown field \"{k}\""));
                }
            }
            let mut table = Map::new();
            table.insert("base".into(), shares(t.get("base").ok_or(format!("{what}: base (the entry's shares when counted)"))?, &format!("{what}.base"))?);
            let mut cells = Vec::new();
            let mut seen = std::collections::BTreeSet::new();
            for (i, c) in t.get("cells").and_then(Value::as_array).cloned().unwrap_or_default().iter().enumerate() {
                let w = format!("{what}.cells[{i}]");
                let o = c.as_object().ok_or(format!("{w}: an object"))?;
                let key = |k: &str, allowed: &[&str]| -> Result<String, String> {
                    let x = o.get(k).and_then(Value::as_str).unwrap_or("*");
                    if x == "*" || allowed.contains(&x) {
                        Ok(x.to_string())
                    } else {
                        Err(format!("{w}.{k}: \"{x}\" ({} or *)", allowed.join(", ")))
                    }
                };
                let ks = [key("raiser", &RAISERS)?, key("size", &SIZES)?, key("stack", &STACKS)?];
                if ks.iter().all(|k| k == "*") {
                    return Err(format!("{w}: a cell names at least one of raiser, size, stack (the rest is the base)"));
                }
                if !seen.insert(ks.clone()) {
                    return Err(format!("{w}: the same cell twice"));
                }
                let mut cell = shares(c, &w)?;
                cell["raiser"] = json!(ks[0]);
                cell["size"] = json!(ks[1]);
                cell["stack"] = json!(ks[2]);
                cells.push(cell);
            }
            table.insert("cells".into(), Value::Array(cells));
            if let Some(h) = t.get("hands").filter(|h| !h.is_null()) {
                let mut rows = Vec::new();
                for (i, r) in h.as_array().ok_or(format!("{what}.hands: a list"))?.iter().enumerate() {
                    let w = format!("{what}.hands[{i}]");
                    let g = r.get("hand").and_then(Value::as_str).ok_or(format!("{w}.hand"))?;
                    if !HANDS.iter().any(|x| x.0 == g) {
                        return Err(format!("{w}.hand: \"{g}\" ({})", HANDS.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")));
                    }
                    let mut row = shares(r, &w)?;
                    row["hand"] = json!(g);
                    rows.push(row);
                }
                table.insert("hands".into(), Value::Array(rows));
                table.insert("hands_base".into(), shares(t.get("hands_base").ok_or(format!("{what}: hands_base (the hand table's overall shares)"))?, &format!("{what}.hands_base"))?);
            }
            sp.insert(spot.clone(), Value::Object(table));
        }
        if !sp.is_empty() {
            out.insert(pos.clone(), Value::Object(sp));
        }
    }
    Ok(Value::Object(out))
}

/// The four action shares of a base, cell or hand row, each {value, evidence, n}.
fn shares(v: &Value, what: &str) -> Result<Value, String> {
    let mut out = Map::new();
    let mut total = 0.0;
    for a in ACTS {
        if let Some(x) = v.get(a) {
            let n = super::number(x, &format!("{what}.{a}"), 1.0)?;
            if !n.is_null() {
                total += n["value"].as_f64().unwrap_or(0.0);
                out.insert(a.into(), n);
            }
        }
    }
    if out.is_empty() {
        return Err(format!("{what}: no shares (fold, call, raise, allin)"));
    }
    if total > 1.0 + 1e-3 {
        return Err(format!("{what}: the shares add up to {total:.3}, more than 1"));
    }
    Ok(Value::Object(out))
}

/// How many tables, cells and hand rows a profile carries, and how many are measured.
pub fn counts(p: &Value) -> Value {
    let (mut tables, mut cells, mut measured, mut hands, mut samples) = (0, 0, 0, 0, 0u64);
    for spots in p["corrections"].as_object().into_iter().flat_map(|o| o.values()) {
        for t in spots.as_object().into_iter().flat_map(|o| o.values()) {
            tables += 1;
            for c in t["cells"].as_array().into_iter().flatten() {
                cells += 1;
                if c["fold"]["evidence"] == "measured" || c["call"]["evidence"] == "measured" {
                    measured += 1;
                    samples += c["fold"]["n"].as_u64().or(c["call"]["n"].as_u64()).unwrap_or(0);
                }
            }
            hands += t["hands"].as_array().map(Vec::len).unwrap_or(0);
        }
    }
    json!({"tables": tables, "cells": cells, "measured_cells": measured, "hand_rows": hands, "measured_samples": samples})
}

fn get(x: &Value, a: &str) -> Option<f64> {
    x.get(a).and_then(|v| v["value"].as_f64())
}

fn label(x: &Value) -> (String, Option<u64>) {
    // A cell is measured when its numbers are (one n for the cell); an edited number makes it estimated.
    let all_measured = ACTS.iter().filter_map(|a| x.get(*a)).all(|v| v["evidence"] == "measured");
    let n = ACTS.iter().filter_map(|a| x.get(*a)).filter_map(|v| v["n"].as_u64()).max();
    (if all_measured { "measured".into() } else { "estimated".into() }, n)
}

/// The cell a situation uses: the first pattern of `PATTERNS` with a cell.
pub fn find_cell<'a>(table: &'a Value, s: &Situation) -> Option<&'a Value> {
    let cells = table["cells"].as_array()?;
    PATTERNS.iter().find_map(|&p| {
        let k = s.keys(p);
        cells.iter().find(|c| c["raiser"] == k[0].as_str() && c["size"] == k[1].as_str() && c["stack"] == k[2].as_str())
    })
}

/// Multiplies each given share by `row / base` (an action the base never saw keeps its share)
/// and rescales to the given total.
pub fn ratio(given: [Option<f64>; 4], base: &Value, row: &Value) -> [Option<f64>; 4] {
    let mut out = given;
    let before: f64 = given.iter().flatten().sum();
    for (i, a) in ACTS.iter().enumerate() {
        if let (Some(g), Some(b)) = (given[i], get(base, a)) {
            if b > 0.0 {
                out[i] = Some(g * get(row, a).unwrap_or(0.0) / b);
            }
        }
    }
    let after: f64 = out.iter().flatten().sum();
    if after <= 1e-12 {
        return given;
    }
    for x in out.iter_mut().flatten() {
        *x *= before / after;
    }
    out
}

/// What a decision's correction did, for the result's node.
pub struct Applied {
    pub given: [Option<f64>; 4],
    /// Per hand group (`HANDS` order) the corrected shares, when the table has hand rows.
    pub hands: Option<Vec<[Option<f64>; 4]>>,
    pub info: Value,
}

/// Applies the table (if any) to the model's numbers of a decision facing a raise.
pub fn tilt(table: &Value, s: &Situation, given: [Option<f64>; 4]) -> Applied {
    let base = &table["base"];
    let mut info = json!({"situation": s.to_json()});
    let mut out = given;
    match find_cell(table, s) {
        Some(cell) => {
            out = ratio(given, base, cell);
            let (evidence, n) = label(cell);
            info["applied"] = json!(true);
            info["note"] = json!("Corrected for this raise");
            info["cell"] = json!({"raiser": cell["raiser"], "size": cell["size"], "stack": cell["stack"]});
            info["evidence"] = json!(evidence);
            info["n"] = json!(n);
        }
        None => {
            info["applied"] = json!(false);
            info["evidence"] = json!("fallback");
            info["note"] = json!("No measured cell for this raise: the model's own numbers");
        }
    }
    let fmt = |g: &[Option<f64>; 4]| -> Map<String, Value> {
        ACTS.iter().enumerate().filter_map(|(i, a)| g[i].map(|x| (a.to_string(), json!(round(x, 4))))).collect()
    };
    info["before"] = Value::Object(fmt(&given));
    info["after"] = Value::Object(fmt(&out));
    let hands = table["hands"].as_array().filter(|r| !r.is_empty()).map(|rows| {
        let hb = &table["hands_base"];
        let mut used = Vec::new();
        let v: Vec<[Option<f64>; 4]> = HANDS
            .iter()
            .map(|(g, _)| match rows.iter().find(|r| r["hand"] == *g) {
                Some(r) => {
                    let (e, n) = label(r);
                    used.push(json!({"hand": g, "evidence": e, "n": n}));
                    ratio(out, hb, r)
                }
                None => out,
            })
            .collect();
        info["hands"] = json!({"groups": used, "note": "hand groups take their measured share of each action; inside a group hands go by least EV loss"});
        if info["applied"] == false {
            info["applied"] = json!(true);
            info["note"] = json!("Corrected for this raise (by hand only)");
        }
        v
    });
    Applied { given: out, hands, info }
}

/// Iterative proportional fitting: per-group action shares `rows` (each sums to 1, weights `w`)
/// rescaled so that the weighted column totals hit `target` while every row still sums to 1.
pub fn fit(rows: &mut [[f64; 4]], w: &[f64], target: &[f64; 4]) {
    let total: f64 = w.iter().sum();
    if total <= 0.0 {
        return;
    }
    for _ in 0..500 {
        let mut col = [0.0; 4];
        for (r, &wi) in rows.iter().zip(w) {
            for g in 0..4 {
                col[g] += wi * r[g] / total;
            }
        }
        let mut worst: f64 = 0.0;
        for g in 0..4 {
            worst = worst.max((col[g] - target[g]).abs());
        }
        if worst < 1e-10 {
            break;
        }
        for r in rows.iter_mut() {
            for g in 0..4 {
                if col[g] > 1e-15 {
                    r[g] *= target[g] / col[g];
                } else if target[g] > 0.0 {
                    r[g] = target[g];
                }
            }
            let s: f64 = r.iter().sum();
            if s > 0.0 {
                for x in r.iter_mut() {
                    *x /= s;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_and_groups() {
        assert_eq!(size_bucket(2.2, 30.0), "<10%");
        assert_eq!(size_bucket(6.0, 30.0), "20-35%");
        assert_eq!(size_bucket(50.0, 30.0), "60%+");
        assert_eq!(stack_bucket(11.9), "<12bb");
        assert_eq!(stack_bucket(12.0), "12-20bb");
        assert_eq!(stack_bucket(100.0), "60bb+");
        let c = |s: &str| class_group(theta_preflop::hands::class_index(s).unwrap());
        assert_eq!(c("22"), "pair");
        assert_eq!(c("A5s"), "suited_ace");
        assert_eq!(c("AKo"), "offsuit_ace");
        assert_eq!(c("KQs"), "suited_broadway");
        assert_eq!(c("QTo"), "offsuit_broadway");
        assert_eq!(c("T9s"), "suited_connector");
        assert_eq!(c("75s"), "suited_connector");
        assert_eq!(c("K4s"), "suited_other");
        assert_eq!(c("72o"), "offsuit_other");
        assert_eq!(cards_group(&["Ad", "5d"]), Some("suited_ace"));
        assert_eq!(cards_group(&["Qd", "3c"]), Some("offsuit_other"));
    }

    #[test]
    fn ratio_on_an_unchanged_model_gives_the_cell() {
        let base = json!({"fold": {"value": 0.6}, "call": {"value": 0.3}, "raise": {"value": 0.05}, "allin": {"value": 0.05}});
        let cell = json!({"fold": {"value": 0.8}, "call": {"value": 0.15}, "raise": {"value": 0.0}, "allin": {"value": 0.05}});
        let out = ratio([Some(0.6), Some(0.3), Some(0.05), Some(0.05)], &base, &cell);
        for (o, want) in out.iter().zip([0.8, 0.15, 0.0, 0.05]) {
            assert!((o.unwrap() - want).abs() < 1e-12);
        }
        // An edited model moves by the same ratios.
        let out = ratio([Some(0.5), Some(0.5), None, None], &base, &cell);
        assert!(out[0].unwrap() > 0.5 && out[1].unwrap() < 0.5);
    }

    #[test]
    fn fit_hits_both_margins() {
        let mut rows = vec![[0.1, 0.6, 0.2, 0.1], [0.9, 0.1, 0.0, 0.0], [0.5, 0.4, 0.05, 0.05]];
        let w = [6.0, 20.0, 10.0];
        let target = [0.6, 0.3, 0.05, 0.05];
        fit(&mut rows, &w, &target);
        let total: f64 = w.iter().sum();
        for g in 0..4 {
            let c: f64 = rows.iter().zip(&w).map(|(r, wi)| r[g] * wi).sum::<f64>() / total;
            assert!((c - target[g]).abs() < 1e-6, "{g}: {c}");
        }
        assert!(rows[0][1] > rows[1][1], "the group that calls more still calls more");
    }
}
