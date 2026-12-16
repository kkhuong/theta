//! A player model from VAULT, Kevin's hand database (`~/Code/hand-vault`; the SQLite file
//! `~/Library/Application Support/Hand Vault/hand-vault.db`, table `hands`: one row per hand with
//! the whole hand as JSON). Study only: no HUD, no overlay, no site connector.
//!
//! The database is opened **read-only** through the `sqlite3` program (`mode=ro`; when the file's
//! folder cannot take SQLite's lock files, `immutable=1`), with `query_only` on: nothing is ever
//! written. Each hand's actions are replayed: every decision of the chosen player (or of every
//! opponent: the population) is put in its spot (preflop `SPOTS` by position, postflop `STATS` by
//! street), and each number is the share of those decisions, measured, with its count as `n`.
//! Spots seen fewer than `min_n` times are left out (the model then falls back to equilibrium).

use super::{save, POSITIONS};
use crate::Output;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(crate) fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "db": {"type": "string", "description": "VAULT's database (default: VAULT_DB, else ~/Library/Application Support/Hand Vault/hand-vault.db)."},
            "player": {"type": "string", "description": "One player's name as the site writes it. Leave out for the population."},
            "include_hero": {"type": "boolean", "default": false, "description": "Population: count the hero (Kevin) too."},
            "site": {"type": "string", "description": "acr, gg, ... (the hand's site)."},
            "format": {"type": "string", "description": "mtt or cash."},
            "tour_type": {"type": "string", "description": "NORMAL, SAT, PKO, MBPKO ... (VAULT's tournament type)."},
            "min_players": {"type": "integer", "description": "Players dealt, at least."},
            "max_players": {"type": "integer", "description": "Players dealt, at most."},
            "min_bb": {"type": "number", "description": "The player's stack at the start of the hand, at least this many big blinds."},
            "max_bb": {"type": "number", "description": "... at most this many."},
            "since": {"type": "string", "description": "Hands played on or after this date (YYYY-MM-DD)."},
            "until": {"type": "string", "description": "Hands played before this date."},
            "min_n": {"type": "integer", "default": 20, "description": "Leave out a number seen fewer times (equilibrium instead); raise-correction cells too."},
            "corrections": {"type": "boolean", "default": true, "description": "Count raise corrections (profile version 2): for each spot facing a raise, the shares by the raiser's position, the raise faced as % of the effective stack and the effective stack, and by hand group where the player's cards are always known (the hero's own hands)."},
            "save": {"type": "string", "description": "Save the profile as a model of this name."},
            "overwrite": {"type": "boolean", "default": false},
            "description": {"type": "string"},
            "dir": {"type": "string", "description": "The models folder."},
        }
    })
}

fn default_db() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VAULT_DB").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Hand Vault/hand-vault.db"))
}

/// Runs a read-only query with the `sqlite3` program; one line per row, columns split by tabs.
pub(crate) fn query(db: &std::path::Path, sql: &str) -> Result<Vec<String>, String> {
    if !db.is_file() {
        return Err(format!("no VAULT database at {} (give db, or set VAULT_DB)", db.display()));
    }
    let path = db.to_string_lossy().replace('%', "%25").replace('?', "%3f").replace('#', "%23");
    let mut last = String::new();
    for mode in ["mode=ro", "mode=ro&immutable=1"] {
        let out = std::process::Command::new("sqlite3")
            .args(["-readonly", "-batch", "-noheader", "-separator", "\t", "-cmd", "PRAGMA query_only=1;"])
            .arg(format!("file:{path}?{mode}"))
            .arg(sql)
            .output()
            .map_err(|e| format!("VAULT is read with the sqlite3 program, which did not run: {e}"))?;
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect());
        }
        last = String::from_utf8_lossy(&out.stderr).trim().to_string();
    }
    Err(format!("reading VAULT ({}): {last}", db.display()))
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// VAULT's position names (U7, U8, U9 for the seats before the lojack) as a model's keys.
pub(crate) fn position_key(p: &str) -> &str {
    match p {
        "BTN" | "BU" => "BTN",
        "CO" | "HJ" | "LJ" | "SB" | "BB" => p,
        _ => "EP",
    }
}

#[derive(Default)]
struct Counts {
    /// (position, spot) -> (group counts [fold, call, raise, allin], sizes)
    pre: BTreeMap<(String, String), ([u64; 4], Vec<f64>)>,
    /// (street, stat) -> (yes, total)
    post: BTreeMap<(String, String), (u64, u64)>,
    /// (street, "bet_size_pct" | "raise_size_pct") -> sizes
    post_sizes: BTreeMap<(String, String), Vec<f64>>,
    hands: u64,
    decisions: u64,
    /// Raise corrections: (position, spot, [raiser, size, stack] with `*`) -> [fold, call, raise, allin]
    corr: BTreeMap<(String, String, [String; 3]), [u64; 4]>,
    /// (position, spot, hand group) -> counts, from decisions whose cards are known (the hero's)
    hand_rows: BTreeMap<(String, String, String), [u64; 4]>,
    /// (position, spot) -> counts of the same decisions (the hand table's base)
    hand_base: BTreeMap<(String, String), [u64; 4]>,
    /// A counted decision facing a raise was not the hero's: a hand table would be biased
    /// (an opponent's cards show only at a showdown), so none is written.
    unknown_cards: bool,
}

struct Filter {
    corrections: bool,
    player: Option<String>,
    include_hero: bool,
    min_bb: Option<f64>,
    max_bb: Option<f64>,
}

fn spot_of(raises: usize, limpers: usize, own: Option<(&str, usize)>) -> &'static str {
    match own {
        None if raises == 0 && limpers == 0 => "rfi",
        None if raises == 0 => "vs_limp",
        None if raises == 1 => "vs_open",
        None => "cold_vs_3bet",
        Some(("raise", 0)) => "vs_3bet",
        Some(("raise", _)) => "vs_4bet",
        Some((_, 0)) => "limp_vs_raise",
        Some(_) => "call_vs_raise",
    }
}

fn add_post(c: &mut Counts, street: &str, stat: &str, yes: bool) {
    for s in [street, "any"] {
        let e = c.post.entry((s.to_string(), stat.to_string())).or_default();
        e.1 += 1;
        if yes {
            e.0 += 1;
        }
    }
}

fn add_size(c: &mut Counts, street: &str, stat: &str, x: f64) {
    if x.is_finite() && x > 0.0 {
        for s in [street, "any"] {
            c.post_sizes.entry((s.to_string(), stat.to_string())).or_default().push(x);
        }
    }
}

fn count_hand(c: &mut Counts, hand: &Value, bb: f64, f: &Filter) {
    let h = &hand["hand"];
    let players = h["players"].as_array().cloned().unwrap_or_default();
    let mut targets: BTreeMap<i64, String> = BTreeMap::new();
    // Every seat's stack (bb, before blinds and antes), position group, and the hero's cards.
    let mut seat_info: BTreeMap<i64, (f64, String, Option<&'static str>, bool)> = BTreeMap::new();
    for p in &players {
        let cards: Vec<&str> = p["holeCards"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let known = if p["isHero"].as_bool().unwrap_or(false) { super::corrections::cards_group(&cards) } else { None };
        seat_info.insert(p["seat"].as_i64().unwrap_or(-1), (p["stackStart"].as_f64().unwrap_or(0.0) / bb,
                         position_key(p["position"].as_str().unwrap_or("")).to_string(), known, p["isHero"].as_bool().unwrap_or(false)));
    }
    for p in &players {
        let seat = p["seat"].as_i64().unwrap_or(-1);
        let name = p["name"].as_str().unwrap_or("");
        let hero = p["isHero"].as_bool().unwrap_or(false);
        let ok = match &f.player {
            Some(want) => name == want,
            None => f.include_hero || !hero,
        };
        let stack_bb = p["stackStart"].as_f64().unwrap_or(0.0) / bb;
        let deep_ok = f.min_bb.is_none_or(|m| stack_bb >= m) && f.max_bb.is_none_or(|m| stack_bb <= m);
        if ok && deep_ok {
            targets.insert(seat, position_key(p["position"].as_str().unwrap_or("")).to_string());
        }
    }
    if targets.is_empty() {
        return;
    }
    c.hands += 1;
    let streets = h["streets"].as_array().cloned().unwrap_or_default();
    let mut aggressor: Option<i64> = None;
    for st in &streets {
        let street = st["street"].as_str().unwrap_or("");
        let actions = st["actions"].as_array().cloned().unwrap_or_default();
        if street == "preflop" {
            let (mut raises, mut limpers) = (0usize, 0usize);
            let mut own: BTreeMap<i64, (String, usize)> = BTreeMap::new();
            let mut last_to = bb;
            let mut last_raiser: Option<i64> = None;
            let mut folded: Vec<i64> = Vec::new();
            for a in &actions {
                let seat = a["seat"].as_i64().unwrap_or(-1);
                let mut t = a["type"].as_str().unwrap_or("").to_string();
                let to = a["toAmount"].as_f64().unwrap_or(0.0);
                if t == "allin" {
                    t = if to > last_to + 1e-9 { "raise".into() } else { "call".into() };
                }
                if t == "bet" {
                    t = "raise".into();
                }
                let all_in = a["isAllIn"].as_bool().unwrap_or(false);
                if let Some(pos) = targets.get(&seat) {
                    let spot = spot_of(raises, limpers, own.get(&seat).map(|(k, r)| (k.as_str(), *r)));
                    let g = match t.as_str() {
                        "fold" => Some(0),
                        "call" | "check" => Some(1),
                        "raise" if all_in => Some(3),
                        "raise" => Some(2),
                        _ => None,
                    };
                    if let Some(g) = g {
                        c.decisions += 1;
                        let size = if t == "raise" {
                            if raises == 0 { Some(("raise_to_bb", to / bb)) } else { Some(("raise_x", to / last_to.max(1e-9))) }
                        } else {
                            None
                        };
                        for p in [pos.as_str(), "any"] {
                            let e = c.pre.entry((p.to_string(), spot.to_string())).or_default();
                            e.0[g] += 1;
                            if let Some((_, x)) = size.filter(|_| !all_in) {
                                e.1.push(x);
                            }
                        }
                        if f.corrections && super::corrections::RAISE_SPOTS.contains(&spot) {
                            if let (Some(r), Some(me)) = (last_raiser, seat_info.get(&seat)) {
                                let own = me.0;
                                let other = seat_info.iter().filter(|(s, _)| **s != seat && !folded.contains(s)).map(|(_, x)| x.0).fold(0.0, f64::max);
                                let sit = super::corrections::Situation {
                                    raiser: seat_info.get(&r).map(|x| x.1.clone()).unwrap_or_default(),
                                    faced_bb: (last_to / bb).min(own),
                                    effective_bb: own.min(other),
                                };
                                for p in [pos.as_str(), "any"] {
                                    for pat in super::corrections::PATTERNS {
                                        c.corr.entry((p.to_string(), spot.to_string(), sit.keys(pat))).or_default()[g] += 1;
                                    }
                                    match me.2 {
                                        Some(hg) => {
                                            c.hand_rows.entry((p.to_string(), spot.to_string(), hg.to_string())).or_default()[g] += 1;
                                            c.hand_base.entry((p.to_string(), spot.to_string())).or_default()[g] += 1;
                                        }
                                        // The hero's cards missing from a hand say nothing about his action: skip it.
                                        None if me.3 => {}
                                        None => c.unknown_cards = true,
                                    }
                                }
                            }
                        }
                    }
                }
                if t == "raise" || t == "call" || t == "check" {
                    own.insert(seat, (t.clone(), raises));
                }
                if t == "fold" {
                    folded.push(seat);
                }
                match t.as_str() {
                    "raise" => {
                        raises += 1;
                        last_to = to;
                        last_raiser = Some(seat);
                        aggressor = Some(seat);
                    }
                    "call" if raises == 0 => limpers += 1,
                    _ => {}
                }
            }
            continue;
        }
        // Postflop.
        let mut bets = 0usize;
        let mut acted: Vec<i64> = Vec::new();
        let mut committed: BTreeMap<i64, f64> = BTreeMap::new();
        let mut faced = 0.0f64;
        let mut street_aggressor: Option<i64> = None;
        for a in &actions {
            let seat = a["seat"].as_i64().unwrap_or(-1);
            let mut t = a["type"].as_str().unwrap_or("").to_string();
            let to = a["toAmount"].as_f64().unwrap_or(0.0);
            let pot = a["potBefore"].as_f64().unwrap_or(0.0);
            if t == "allin" {
                t = if bets == 0 { "bet".into() } else if to > faced + 1e-9 { "raise".into() } else { "call".into() };
            }
            let aggressive = t == "bet" || t == "raise";
            if targets.contains_key(&seat) && (aggressive || t == "check" || t == "call" || t == "fold") {
                c.decisions += 1;
                if bets == 0 {
                    let stat = match aggressor {
                        Some(q) if q == seat => "cbet",
                        Some(q) if !acted.contains(&q) => "lead",
                        _ => "stab",
                    };
                    add_post(c, street, stat, aggressive);
                    if aggressive {
                        add_size(c, street, "bet_size_pct", 100.0 * to / pot.max(1e-9));
                    }
                } else {
                    let (fold_stat, raise_stat) = if bets == 1 { ("fold_to_bet", "raise_vs_bet") } else { ("fold_to_raise", "reraise") };
                    add_post(c, street, fold_stat, t == "fold");
                    add_post(c, street, raise_stat, aggressive);
                    if aggressive {
                        let mine = committed.get(&seat).copied().unwrap_or(0.0);
                        let after_call = pot + (faced - mine);
                        add_size(c, street, "raise_size_pct", 100.0 * (to - faced) / after_call.max(1e-9));
                    }
                }
            }
            if aggressive {
                bets += 1;
                faced = to;
                street_aggressor = Some(seat);
            }
            if t == "call" || aggressive {
                committed.insert(seat, to);
            }
            acted.push(seat);
        }
        aggressor = street_aggressor;
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

fn round4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// The profile from the counts.
fn profile_of(c: &mut Counts, min_n: u64) -> Value {
    let mut pre: Map<String, Value> = Map::new();
    for ((pos, spot), (g, sizes)) in c.pre.iter_mut() {
        let n: u64 = g.iter().sum();
        if n < min_n {
            continue;
        }
        let names = ["fold", "call", "raise", "allin"];
        let mut e = Map::new();
        for (i, name) in names.iter().enumerate() {
            e.insert(name.to_string(), json!({"value": round4(g[i] as f64 / n as f64), "evidence": "measured", "n": n}));
        }
        if sizes.len() as u64 >= min_n.min(10).max(1) {
            let key = if spot == "rfi" || spot == "vs_limp" { "raise_to_bb" } else { "raise_x" };
            let m = median(sizes);
            e.insert(key.into(), json!({"value": (m * 100.0).round() / 100.0, "evidence": "measured", "n": sizes.len()}));
        }
        pre.entry(pos.clone()).or_insert_with(|| json!({}))[spot] = Value::Object(e);
    }
    let mut post: Map<String, Value> = Map::new();
    for ((street, stat), (yes, total)) in &c.post {
        if *total < min_n {
            continue;
        }
        post.entry(street.clone()).or_insert_with(|| json!({}))[stat] = json!({"value": round4(*yes as f64 / *total as f64), "evidence": "measured", "n": total});
    }
    for ((street, stat), sizes) in c.post_sizes.iter_mut() {
        if (sizes.len() as u64) < min_n.min(10).max(1) {
            continue;
        }
        let n = sizes.len();
        let m = median(sizes).min(1000.0);
        post.entry(street.clone()).or_insert_with(|| json!({}))[stat] = json!({"value": m.round(), "evidence": "measured", "n": n});
    }
    // Keep the positions in table order.
    let mut ordered = Map::new();
    for p in POSITIONS {
        if let Some(v) = pre.remove(p) {
            ordered.insert(p.to_string(), v);
        }
    }
    let corrections = corrections_of(c, min_n);
    json!({"preflop": ordered, "postflop": post, "corrections": corrections})
}

fn shares(g: &[u64; 4]) -> Map<String, Value> {
    let n: u64 = g.iter().sum();
    ["fold", "call", "raise", "allin"].iter().enumerate()
        .map(|(i, a)| (a.to_string(), json!({"value": round4(g[i] as f64 / n.max(1) as f64), "evidence": "measured", "n": n})))
        .collect()
}

/// The raise-correction tables: for every counted entry facing a raise, the cells seen at least
/// `min_n` times (most specific patterns first) and, when every counted decision's cards were
/// known, the hand rows.
fn corrections_of(c: &Counts, min_n: u64) -> Value {
    use super::corrections::{HANDS, PATTERNS};
    let mut out: Map<String, Value> = Map::new();
    for ((pos, spot), (g, _)) in &c.pre {
        let n: u64 = g.iter().sum();
        if n < min_n || !super::corrections::RAISE_SPOTS.contains(&spot.as_str()) {
            continue;
        }
        let mut cells = Vec::new();
        for pat in &PATTERNS[..] {
            for ((p, s, keys), counts) in &c.corr {
                let shape = [keys[0] != "*", keys[1] != "*", keys[2] != "*"];
                if p != pos || s != spot || shape != *pat || counts.iter().sum::<u64>() < min_n {
                    continue;
                }
                let mut cell = shares(counts);
                cell.insert("raiser".into(), json!(keys[0]));
                cell.insert("size".into(), json!(keys[1]));
                cell.insert("stack".into(), json!(keys[2]));
                cells.push(Value::Object(cell));
            }
        }
        let mut table = json!({"base": shares(g), "cells": cells});
        if !c.unknown_cards {
            if let Some(hb) = c.hand_base.get(&(pos.clone(), spot.clone())) {
                let rows: Vec<Value> = HANDS.iter().filter_map(|(h, _)| {
                    let r = c.hand_rows.get(&(pos.clone(), spot.clone(), h.to_string()))?;
                    (r.iter().sum::<u64>() >= min_n).then(|| { let mut m = shares(r); m.insert("hand".into(), json!(h)); Value::Object(m) })
                }).collect();
                if !rows.is_empty() {
                    table["hands"] = json!(rows);
                    table["hands_base"] = Value::Object(shares(hb));
                }
            }
        }
        if !table["cells"].as_array().is_some_and(|x| x.is_empty()) || table.get("hands").is_some() {
            out.entry(pos.clone()).or_insert_with(|| json!({}))[spot.as_str()] = table;
        }
    }
    Value::Object(out)
}

pub(crate) fn run(args: &Value) -> Result<Output, String> {
    let keys = ["db", "player", "include_hero", "site", "format", "tour_type", "min_players", "max_players", "min_bb", "max_bb", "since", "until", "min_n", "corrections", "save", "overwrite", "description", "dir"];
    super::only(args, &keys)?;
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
    let db = s("db").map(PathBuf::from).or_else(default_db).ok_or("no VAULT database: give db")?;
    let mut wh = vec!["1=1".to_string()];
    if let Some(x) = s("site") {
        wh.push(format!("json_extract(data,'$.hand.site') = {}", quote(&x)));
    }
    if let Some(x) = s("format") {
        wh.push(format!("format = {}", quote(&x)));
    }
    if let Some(x) = s("tour_type") {
        wh.push(format!("tour_type = {}", quote(&x)));
    }
    if let Some(x) = args.get("min_players").and_then(Value::as_u64) {
        wh.push(format!("players_dealt >= {x}"));
    }
    if let Some(x) = args.get("max_players").and_then(Value::as_u64) {
        wh.push(format!("players_dealt <= {x}"));
    }
    if let Some(x) = s("since") {
        wh.push(format!("played_at >= {}", quote(&x)));
    }
    if let Some(x) = s("until") {
        wh.push(format!("played_at < {}", quote(&x)));
    }
    let player = s("player");
    if let Some(p) = &player {
        // A first cut in SQL; the replay checks the name exactly.
        wh.push(format!("instr(data, {}) > 0", quote(&format!("\"name\":{}", serde_json::to_string(p).unwrap_or_default()))));
    }
    let sql = format!("SELECT big_blind, data FROM hands WHERE {} ORDER BY played_at", wh.join(" AND "));
    let rows = query(&db, &sql)?;
    let filter = Filter { corrections: args.get("corrections").and_then(Value::as_bool).unwrap_or(true), player: player.clone(), include_hero: args.get("include_hero").and_then(Value::as_bool).unwrap_or(false),
                          min_bb: args.get("min_bb").and_then(Value::as_f64), max_bb: args.get("max_bb").and_then(Value::as_f64) };
    let mut c = Counts::default();
    let mut unreadable = 0;
    for line in &rows {
        let Some((bb, data)) = line.split_once('\t') else { unreadable += 1; continue };
        let Ok(hand) = serde_json::from_str::<Value>(data) else { unreadable += 1; continue };
        let bb = bb.parse::<f64>().ok().filter(|b| *b > 0.0).or_else(|| hand["hand"]["level"]["bb"].as_f64()).unwrap_or(0.0);
        if bb <= 0.0 {
            unreadable += 1;
            continue;
        }
        count_hand(&mut c, &hand, bb, &filter);
    }
    if c.hands == 0 {
        return Err(format!("no hand in VAULT matches ({} hands read){}", rows.len(), player.map(|p| format!(" for player \"{p}\"")).unwrap_or_default()));
    }
    let min_n = args.get("min_n").and_then(Value::as_u64).unwrap_or(20);
    let body = profile_of(&mut c, min_n);
    let who = player.clone().unwrap_or_else(|| "population".into());
    let mut filters = Map::new();
    for k in ["site", "format", "tour_type", "min_players", "max_players", "min_bb", "max_bb", "since", "until", "include_hero"] {
        if let Some(v) = args.get(k) {
            filters.insert(k.into(), v.clone());
        }
    }
    let profile = json!({
        "description": s("description").unwrap_or_else(|| format!("VAULT, {who}: {} hands, {} decisions", c.hands, c.decisions)),
        "kind": "vault",
        "source": {"vault": {"db": db, "who": who, "filters": filters, "hands": c.hands, "decisions": c.decisions, "min_n": min_n, "read": "read-only (sqlite3 mode=ro, query_only)"}},
        "preflop": body["preflop"], "postflop": body["postflop"], "corrections": body["corrections"],
    });
    let p = super::normalize(&profile, s("save").as_deref().unwrap_or(&format!("vault {who}")))?;
    let mut out = json!({"profile": p, "evidence": super::evidence_counts(&p), "hands": c.hands, "decisions": c.decisions, "unreadable": unreadable});
    let mut text = format!("VAULT {who}: {} hands, {} decisions; {} numbers measured (min n {min_n})", c.hands, c.decisions, out["evidence"]["measured"]);
    if p.get("corrections").is_some() {
        let k = super::corrections::counts(&p);
        out["corrections"] = k.clone();
        text.push_str(&format!("; raise corrections: {} situations, {} cells, {} hand rows", k["tables"], k["cells"], k["hand_rows"]));
    }
    if c.unknown_cards && !c.corr.is_empty() {
        out["hand_corrections"] = json!("not counted: opponents' cards are known only at a showdown (no folds), so a hand table would be biased; build a model of the hero (player = the hero's name) for one");
    }
    if let Some(name) = s("save") {
        let (path, saved) = save(&name, &p, args.get("overwrite").and_then(Value::as_bool).unwrap_or(false), s("dir").as_deref())?;
        out["saved"] = json!(name);
        out["path"] = json!(path);
        out["profile"] = saved;
        text.push_str(&format!("\nsaved as {name} ({})", path.display()));
    }
    Ok(Output { json: out, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The population's first-in frequencies on the button, from the JSON replay, against a direct
    /// count on VAULT's own `actions` table. Runs only where VAULT's database is (Kevin's Mac).
    #[test]
    fn vault_model_matches_a_direct_count() {
        let Some(db) = default_db().filter(|d| d.is_file()) else {
            eprintln!("no VAULT database here: skipped");
            return;
        };
        let modified = std::fs::metadata(&db).and_then(|m| m.modified()).ok();
        let r = crate::call("model_from_vault", &json!({"db": db, "min_n": 1})).unwrap().json;
        let rfi = &r["profile"]["preflop"]["BTN"]["rfi"];
        let n = rfi["raise"]["n"].as_u64().unwrap();
        let raise = rfi["raise"]["value"].as_f64().unwrap() + rfi["allin"]["value"].as_f64().unwrap();
        let fold = rfi["fold"]["value"].as_f64().unwrap();
        let rows = query(
            &db,
            "SELECT count(*), sum(type='raise' OR type='allin'), sum(type='fold') FROM actions a WHERE street='preflop' AND position='BTN' AND is_hero=0 \
             AND NOT EXISTS (SELECT 1 FROM actions b WHERE b.hand_id=a.hand_id AND b.street='preflop' AND b.seq<a.seq AND b.type<>'fold')",
        )
        .unwrap();
        let cols: Vec<f64> = rows[0].split('\t').map(|x| x.parse().unwrap()).collect();
        assert_eq!(n as f64, cols[0], "same decisions counted");
        assert!((raise - cols[1] / cols[0]).abs() < 1e-3, "raise {raise} vs {}", cols[1] / cols[0]);
        assert!((fold - cols[2] / cols[0]).abs() < 1e-3, "fold {fold} vs {}", cols[2] / cols[0]);
        // Postflop: the population's fold to a flop bet against the actions table (bets are the first aggression of the street).
        let ftb = &r["profile"]["postflop"]["flop"]["fold_to_bet"];
        let rows = query(
            &db,
            "SELECT count(*), sum(type='fold') FROM actions a WHERE street='flop' AND is_hero=0 AND type IN ('fold','call','raise','allin') \
             AND (SELECT count(*) FROM actions b WHERE b.hand_id=a.hand_id AND b.street='flop' AND b.seq<a.seq AND b.type IN ('bet','raise','allin')) = 1",
        )
        .unwrap();
        let cols: Vec<f64> = rows[0].split('\t').map(|x| x.parse().unwrap()).collect();
        assert_eq!(ftb["n"].as_u64().unwrap() as f64, cols[0], "facing exactly one flop bet");
        assert!((ftb["value"].as_f64().unwrap() - cols[1] / cols[0]).abs() < 1e-3);
        // Read-only: the file is untouched.
        assert_eq!(modified, std::fs::metadata(&db).and_then(|m| m.modified()).ok());
    }

    /// One hand replayed: the context of a decision facing a raise and the hero's hand group.
    #[test]
    fn counts_the_context_and_the_heros_hand() {
        let p = |seat: i64, name: &str, stack: f64, pos: &str, hero: bool, cards: Value| {
            json!({"seat": seat, "name": name, "stackStart": stack, "position": pos, "isHero": hero, "holeCards": cards})
        };
        let a = |seat: i64, t: &str, to: f64| json!({"seat": seat, "type": t, "toAmount": to, "potBefore": 0, "isAllIn": false});
        let hand = json!({"hand": {"players": [p(1, "co", 3000.0, "CO", false, Value::Null), p(2, "me", 2400.0, "BB", true, json!(["Ad", "5d"])),
                                               p(3, "sb", 5000.0, "SB", false, Value::Null)],
                                   "streets": [{"street": "preflop", "actions": [a(1, "raise", 250.0), a(3, "fold", 0.0), a(2, "call", 250.0)]}]}});
        let mut c = Counts::default();
        let f = Filter { corrections: true, player: Some("me".into()), include_hero: false, min_bb: None, max_bb: None };
        count_hand(&mut c, &hand, 100.0, &f);
        assert!(!c.unknown_cards);
        // CO raised to 2.5bb; effective stack min(24, 30) = 24bb (the SB folded): 10.4 % of it.
        let key = ("BB".to_string(), "vs_open".to_string(), ["CO".to_string(), "10-20%".to_string(), "20-35bb".to_string()]);
        assert_eq!(c.corr.get(&key), Some(&[0, 1, 0, 0]));
        assert_eq!(c.hand_rows.get(&("BB".to_string(), "vs_open".to_string(), "suited_ace".to_string())), Some(&[0, 1, 0, 0]));
        // The population (opponents only) would not know the cards.
        let mut c = Counts::default();
        let f = Filter { corrections: true, player: None, include_hero: true, min_bb: None, max_bb: None };
        let mut h2 = hand.clone();
        h2["hand"]["players"][1]["isHero"] = json!(false);
        count_hand(&mut c, &h2, 100.0, &f);
        assert!(c.unknown_cards && c.hand_rows.is_empty());
    }

    /// Raise corrections: the population's big blind facing one raise, split by the raiser's
    /// position, against a direct count on VAULT's `actions` table (the last raise before the
    /// BB's first action; U7-U9 are EP). Runs only where VAULT's database is (Kevin's Mac).
    #[test]
    fn correction_counts_match_a_direct_sql_count() {
        let Some(db) = default_db().filter(|d| d.is_file()) else {
            eprintln!("no VAULT database here: skipped");
            return;
        };
        let modified = std::fs::metadata(&db).and_then(|m| m.modified()).ok();
        let r = crate::call("model_from_vault", &json!({"db": db, "min_n": 1})).unwrap().json;
        let table = &r["profile"]["corrections"]["BB"]["vs_open"];
        assert!(table["cells"].as_array().is_some_and(|c| !c.is_empty()), "{table}");
        let rows = query(
            &db,
            "SELECT CASE r.position WHEN 'BTN' THEN 'BTN' WHEN 'CO' THEN 'CO' WHEN 'HJ' THEN 'HJ' WHEN 'LJ' THEN 'LJ' WHEN 'SB' THEN 'SB' WHEN 'BB' THEN 'BB' ELSE 'EP' END AS rp, \
             count(*), sum(a.type='fold'), sum(a.type IN ('call','check')), sum(a.type IN ('raise','allin') AND a.is_allin=1) \
             FROM actions a JOIN actions r ON r.hand_id = a.hand_id AND r.street = 'preflop' \
               AND r.seq = (SELECT max(x.seq) FROM actions x WHERE x.hand_id = a.hand_id AND x.street = 'preflop' AND x.seq < a.seq AND x.type IN ('raise','allin')) \
             WHERE a.street = 'preflop' AND a.position = 'BB' AND a.is_hero = 0 \
               AND (SELECT count(*) FROM actions x WHERE x.hand_id = a.hand_id AND x.street = 'preflop' AND x.seq < a.seq AND x.type IN ('raise','allin')) = 1 \
               AND NOT EXISTS (SELECT 1 FROM actions y WHERE y.hand_id = a.hand_id AND y.street = 'preflop' AND y.seq < a.seq AND y.seat = a.seat) \
             GROUP BY rp",
        )
        .unwrap();
        assert!(!rows.is_empty());
        let mut total = 0.0;
        for row in &rows {
            let c: Vec<&str> = row.split('\t').collect();
            let x: Vec<f64> = c[1..].iter().map(|v| v.parse().unwrap()).collect();
            total += x[0];
            let cell = table["cells"].as_array().unwrap().iter().find(|k| k["raiser"] == c[0] && k["size"] == "*" && k["stack"] == "*")
                .unwrap_or_else(|| panic!("no cell for raiser {}", c[0]));
            assert_eq!(cell["fold"]["n"].as_u64().unwrap() as f64, x[0], "raiser {}: decisions", c[0]);
            for (a, k) in [("fold", 1), ("call", 2), ("allin", 3)] {
                assert!((cell[a]["value"].as_f64().unwrap() - x[k] / x[0]).abs() < 1e-3, "raiser {} {a}: {} vs {}", c[0], cell[a]["value"], x[k] / x[0]);
            }
        }
        assert_eq!(table["base"]["fold"]["n"].as_u64().unwrap() as f64, total, "the cells add up to the base");
        // Population: opponents' cards show only at a showdown, so no hand rows.
        assert!(table.get("hands").is_none());
        assert_eq!(modified, std::fs::metadata(&db).and_then(|m| m.modified()).ok());
    }
}
