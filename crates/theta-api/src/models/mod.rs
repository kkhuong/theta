//! Player models: saved opponent profiles, after GTOpen's player models and evidence labels
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0; docs/using_gtopen.md "Player models",
//! docs/model_evidence.md, docs/player_types.md). The behaviour was learnt from GTOpen's
//! documentation; the code, the profile format and the numbers of the presets are theta's own.
//!
//! A profile holds preflop action frequencies by position and spot, and postflop tendencies by
//! street (c-bet, lead, stab, fold to a bet, raise a bet, fold to a raise, re-raise, the usual
//! bet size). Every number carries its evidence: `measured` (with the sample size `n`, e.g. from
//! VAULT), `estimated` (typed in, a preset, or worked out from other numbers) or, when the
//! profile has no number, `equilibrium` (the seat plays theta's equilibrium there).
//!
//! - storage: one JSON file per profile in the user data dir (`dir()`), presets built in;
//! - `vault`: a profile from Kevin's VAULT hand database (read-only);
//! - `preflop`: models on seats of the enumerated preflop engine (`nash` `models`), locked or
//!   with trust the read (`preflop_trust`);
//! - `postflop`: play as model on a heads-up postflop spot (`postflop_play_as_model`) and the
//!   reports' `villain_model`.

pub(crate) mod corrections;
pub(crate) mod postflop;
pub(crate) mod preflop;
pub(crate) mod vault;

use crate::{Operation, Output};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

/// Positions a preflop entry may name. `EP` stands for every seat before the lojack (UTG,
/// UTG+1, UTG+2; VAULT's U7, U8, U9); `any` is the fallback for every position.
pub const POSITIONS: [&str; 8] = ["EP", "LJ", "HJ", "CO", "BTN", "SB", "BB", "any"];

/// Preflop spots (the player's decision, by what happened before it on the street).
pub const SPOTS: [(&str, &str); 9] = [
    ("rfi", "first in: everyone before folded"),
    ("vs_limp", "first action, facing limpers and no raise (the big blind's check option too)"),
    ("vs_open", "first action, facing one raise"),
    ("cold_vs_3bet", "first action, facing two or more raises"),
    ("vs_3bet", "made the first raise, facing a re-raise"),
    ("vs_4bet", "made a later raise (3-bet or more), facing a re-raise"),
    ("limp_vs_raise", "limped (or completed), facing a raise"),
    ("call_vs_raise", "called a raise, facing another raise"),
    ("any", "fallback for every spot (rarely useful)"),
];

/// The actions of a preflop spot entry; the sizes are optional.
pub const ACTIONS: [&str; 4] = ["fold", "call", "raise", "allin"];
pub const SIZES: [(&str, &str); 2] = [("raise_to_bb", "a first raise's size in big blinds"), ("raise_x", "a re-raise as a multiple of the raise it faces")];

/// Postflop tendencies by street (`flop`, `turn`, `river`, `any`).
pub const STATS: [(&str, &str); 9] = [
    ("cbet", "bets when he made the last raise of the street before and nobody has bet yet"),
    ("lead", "bets first into the player who made the last raise of the street before (donk bet)"),
    ("stab", "bets when checked to, or first with no aggressor, as the non-aggressor"),
    ("fold_to_bet", "folds facing a bet"),
    ("raise_vs_bet", "raises facing a bet"),
    ("fold_to_raise", "folds facing a raise"),
    ("reraise", "re-raises facing a raise"),
    ("bet_size_pct", "usual bet size, % of the pot (bets go to the nearest size of the tree)"),
    ("raise_size_pct", "usual raise size, % of the pot after calling (default: bet_size_pct)"),
];
pub const STREETS: [&str; 4] = ["flop", "turn", "river", "any"];

/// The newest profile file version theta writes: 2 adds `corrections` (raise corrections); a file
/// without a version is 1 and still loads.
pub const PROFILE_VERSION: u64 = 2;

pub const EVIDENCE: [&str; 3] = ["measured", "estimated", "equilibrium"];

// ------------------------------------------------------------------ storage

/// Where profiles live: `dir` given, else `THETA_MODELS_DIR`, else `models/` in theta's user data
/// dir (`~/Library/Application Support/theta/models` on macOS, `$XDG_CONFIG_HOME/theta/models` or
/// `~/.config/theta/models` on Linux, `%APPDATA%\theta\models` on Windows).
pub fn dir(given: Option<&str>) -> Result<PathBuf, String> {
    if let Some(d) = given.filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(d));
    }
    if let Some(p) = std::env::var_os("THETA_MODELS_DIR").filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(p));
    }
    let home = || std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Application Support/theta"))
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("theta"))
    } else if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()) {
        Some(PathBuf::from(x).join("theta"))
    } else {
        home().map(|h| h.join(".config/theta"))
    };
    Ok(base.ok_or("no home directory: give dir or set THETA_MODELS_DIR")?.join("models"))
}

fn check_name(name: &str) -> Result<(), String> {
    let ok = !name.trim().is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_alphanumeric() || " _-.+()".contains(c))
        && !name.starts_with('.');
    if ok {
        Ok(())
    } else {
        Err(format!("model name \"{name}\": 1 to 64 letters, digits, spaces and _ - . + ( )"))
    }
}

fn file_of(dir: &std::path::Path, name: &str) -> PathBuf {
    dir.join(format!("{}.json", name.trim()))
}

pub fn preset_names() -> Vec<&'static str> {
    vec!["station", "nit", "maniac", "reg"]
}

/// A model by name: a preset or a saved profile.
pub fn load(name: &str, dir_arg: Option<&str>) -> Result<Value, String> {
    if let Some(p) = preset(name) {
        return Ok(p);
    }
    check_name(name)?;
    let d = dir(dir_arg)?;
    let path = file_of(&d, name);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        let known = list_names(&d).join(", ");
        format!("no player model \"{name}\" (presets: {}; saved: {})", preset_names().join(", "), if known.is_empty() { "none".into() } else { known })
    })?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    normalize(&v, name)
}

fn list_names(d: &std::path::Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().and_then(|x| x.to_str()) == Some("json")).then(|| p.file_stem()?.to_str().map(str::to_string)).flatten()
        })
        .collect();
    out.sort();
    out
}

/// A model given by name or inline (an object): the normalised profile.
pub fn resolve(v: &Value, dir_arg: Option<&str>) -> Result<Value, String> {
    match v {
        Value::String(name) => load(name, dir_arg),
        Value::Object(o) => normalize(v, o.get("name").and_then(Value::as_str).unwrap_or("inline")),
        _ => Err("a player model is a name or a profile object".into()),
    }
}

// ------------------------------------------------------------------ the profile

/// One number with its evidence: a bare number is `estimated`.
pub(crate) fn number(v: &Value, what: &str, max: f64) -> Result<Value, String> {
    let (value, evidence, n) = match v {
        Value::Number(x) => (x.as_f64().unwrap_or(f64::NAN), "estimated".to_string(), None),
        Value::Object(o) => {
            let value = o.get("value").and_then(Value::as_f64).ok_or(format!("{what}: value"))?;
            let evidence = o.get("evidence").and_then(Value::as_str).unwrap_or("estimated").to_string();
            let n = o.get("n").and_then(Value::as_u64);
            (value, evidence, n)
        }
        Value::Null => return Ok(Value::Null),
        _ => return Err(format!("{what}: a number or {{value, evidence, n}}")),
    };
    if !(value.is_finite() && (0.0..=max).contains(&value)) {
        return Err(format!("{what}: {value} is not between 0 and {max}"));
    }
    if !EVIDENCE[..2].contains(&evidence.as_str()) {
        return Err(format!("{what}: evidence \"{evidence}\" (measured or estimated; leave a number out for equilibrium)"));
    }
    if evidence == "measured" && n.is_none() {
        return Err(format!("{what}: a measured number needs its sample size n"));
    }
    let mut out = json!({"value": value, "evidence": evidence});
    if let Some(n) = n {
        out["n"] = json!(n);
    }
    Ok(out)
}

/// Checks a profile and writes every number as {value, evidence, n}.
pub fn normalize(v: &Value, name: &str) -> Result<Value, String> {
    let o = v.as_object().ok_or("a profile is an object")?;
    for k in o.keys() {
        if !["name", "description", "kind", "source", "preflop", "postflop", "created", "updated", "version", "corrections"].contains(&k.as_str()) {
            return Err(format!("profile: unknown field \"{k}\""));
        }
    }
    // The file version: 1 (no field) up to theta 2026-12-15; 2 adds raise corrections.
    let version = o.get("version").map(|v| v.as_u64().ok_or("profile: version is a whole number")).transpose()?.unwrap_or(1);
    if version > PROFILE_VERSION {
        return Err(format!("profile: version {version} was written by a newer theta (this one reads up to {PROFILE_VERSION})"));
    }
    let mut pre = Map::new();
    if let Some(p) = o.get("preflop").filter(|p| !p.is_null()) {
        for (pos, spots) in p.as_object().ok_or("preflop: an object of positions")? {
            if !POSITIONS.contains(&pos.as_str()) && !crate::models::preflop::is_seat_name(pos) {
                return Err(format!("preflop: position \"{pos}\" ({} or a seat name such as UTG+1)", POSITIONS.join(", ")));
            }
            let mut sp = Map::new();
            for (spot, acts) in spots.as_object().ok_or(format!("preflop.{pos}: an object of spots"))? {
                if !SPOTS.iter().any(|s| s.0 == spot) {
                    return Err(format!("preflop.{pos}: spot \"{spot}\" ({})", SPOTS.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
                }
                let mut a = Map::new();
                let mut total = 0.0;
                for (act, x) in acts.as_object().ok_or(format!("preflop.{pos}.{spot}: an object of actions"))? {
                    let what = format!("preflop.{pos}.{spot}.{act}");
                    let n = if ACTIONS.contains(&act.as_str()) {
                        number(x, &what, 1.0)?
                    } else if SIZES.iter().any(|s| s.0 == act) {
                        number(x, &what, 1000.0)?
                    } else {
                        return Err(format!("{what}: not one of {} or {}", ACTIONS.join(", "), SIZES.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
                    };
                    if ACTIONS.contains(&act.as_str()) {
                        total += n["value"].as_f64().unwrap_or(0.0);
                    }
                    if !n.is_null() {
                        a.insert(act.clone(), n);
                    }
                }
                if total > 1.0 + 1e-3 {
                    return Err(format!("preflop.{pos}.{spot}: the frequencies add up to {total:.3}, more than 1"));
                }
                if !a.is_empty() {
                    sp.insert(spot.clone(), Value::Object(a));
                }
            }
            if !sp.is_empty() {
                pre.insert(pos.clone(), Value::Object(sp));
            }
        }
    }
    let mut post = Map::new();
    if let Some(p) = o.get("postflop").filter(|p| !p.is_null()) {
        for (street, stats) in p.as_object().ok_or("postflop: an object of streets")? {
            if !STREETS.contains(&street.as_str()) {
                return Err(format!("postflop: street \"{street}\" ({})", STREETS.join(", ")));
            }
            let mut st = Map::new();
            let sum = |a: &str, b: &str, m: &Map<String, Value>| -> Result<(), String> {
                let x = m.get(a).and_then(|v| v["value"].as_f64()).unwrap_or(0.0) + m.get(b).and_then(|v| v["value"].as_f64()).unwrap_or(0.0);
                if x > 1.0 + 1e-3 {
                    return Err(format!("postflop.{street}: {a} + {b} = {x:.3}, more than 1"));
                }
                Ok(())
            };
            for (stat, x) in stats.as_object().ok_or(format!("postflop.{street}: an object of tendencies"))? {
                let what = format!("postflop.{street}.{stat}");
                if !STATS.iter().any(|s| s.0 == stat) {
                    return Err(format!("{what}: not one of {}", STATS.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
                }
                let n = number(x, &what, if stat.ends_with("_pct") { 1000.0 } else { 1.0 })?;
                if !n.is_null() {
                    st.insert(stat.clone(), n);
                }
            }
            sum("fold_to_bet", "raise_vs_bet", &st)?;
            sum("fold_to_raise", "reraise", &st)?;
            if !st.is_empty() {
                post.insert(street.clone(), Value::Object(st));
            }
        }
    }
    let mut out = json!({
        "name": name,
        "description": o.get("description").and_then(Value::as_str).unwrap_or(""),
        "kind": o.get("kind").and_then(Value::as_str).unwrap_or("custom"),
        "preflop": pre,
        "postflop": post,
    });
    for k in ["source", "created", "updated"] {
        if let Some(x) = o.get(k).filter(|x| !x.is_null()) {
            out[k] = x.clone();
        }
    }
    // Raise corrections (version 2). A profile without them is written as before (no version field).
    if let Some(c) = o.get("corrections").filter(|c| !c.is_null()) {
        let c = corrections::normalize(c)?;
        if c.as_object().is_some_and(|m| !m.is_empty()) {
            out["version"] = json!(PROFILE_VERSION);
            out["corrections"] = c;
        }
    }
    Ok(out)
}

/// How many numbers of each evidence a profile has.
pub fn evidence_counts(p: &Value) -> Value {
    let mut c = [0usize; 2];
    let mut n_total = 0u64;
    let mut walk = |m: &Value| {
        for v in m.as_object().into_iter().flat_map(|o| o.values()) {
            for x in v.as_object().into_iter().flat_map(|o| o.values()) {
                // preflop: position -> spot -> action; postflop: street -> stat
                if x.get("value").is_some() {
                    if x["evidence"] == "measured" {
                        c[0] += 1;
                        n_total += x["n"].as_u64().unwrap_or(0);
                    } else {
                        c[1] += 1;
                    }
                } else {
                    for y in x.as_object().into_iter().flat_map(|o| o.values()) {
                        if y["evidence"] == "measured" {
                            c[0] += 1;
                            n_total += y["n"].as_u64().unwrap_or(0);
                        } else {
                            c[1] += 1;
                        }
                    }
                }
            }
        }
    };
    walk(&p["preflop"]);
    walk(&p["postflop"]);
    json!({"measured": c[0], "estimated": c[1], "measured_samples": n_total})
}

/// A number of a profile: its value and evidence, `None` when the profile has none.
pub fn value(x: &Value) -> Option<(f64, String, Option<u64>)> {
    let v = x.get("value")?.as_f64()?;
    Some((v, x["evidence"].as_str().unwrap_or("estimated").to_string(), x["n"].as_u64()))
}

// ------------------------------------------------------------------ presets

/// Generic player types. Estimated, typical values (not measured); the station / nit / maniac /
/// reg shape follows the player types GTOpen measured on 2009 25-50NL cash data
/// (docs/player_types.md), simplified to four types and adjusted for tournament play.
pub fn preset(name: &str) -> Option<Value> {
    let e = |x: f64| json!({"value": x, "evidence": "estimated"});
    let spot = |fold: f64, call: f64, raise: f64| json!({"fold": e(fold), "call": e(call), "raise": e(raise)});
    let post = |cbet: f64, lead: f64, stab: f64, ftb: f64, rvb: f64, ftr: f64, rr: f64, size: f64| {
        json!({"any": {"cbet": e(cbet), "lead": e(lead), "stab": e(stab), "fold_to_bet": e(ftb), "raise_vs_bet": e(rvb),
                       "fold_to_raise": e(ftr), "reraise": e(rr), "bet_size_pct": e(size)}})
    };
    let (description, preflop, postflop) = match name {
        "station" => (
            "Calling station: plays many hands, limps and calls a lot, rarely raises, folds little after the flop.",
            json!({
                "any": {"rfi": spot(0.70, 0.18, 0.12), "vs_limp": spot(0.45, 0.45, 0.10), "vs_open": spot(0.55, 0.40, 0.05),
                        "cold_vs_3bet": spot(0.80, 0.17, 0.03), "vs_3bet": spot(0.35, 0.57, 0.08), "vs_4bet": spot(0.30, 0.60, 0.10),
                        "limp_vs_raise": spot(0.35, 0.60, 0.05), "call_vs_raise": spot(0.40, 0.55, 0.05)},
                "BB": {"vs_open": spot(0.35, 0.60, 0.05)}
            }),
            post(0.55, 0.15, 0.35, 0.33, 0.05, 0.30, 0.02, 50.0),
        ),
        "nit" => (
            "Nit: plays few hands, almost never limps, folds to aggression, bets its strong hands.",
            json!({
                "EP": {"rfi": spot(0.92, 0.0, 0.08)}, "LJ": {"rfi": spot(0.90, 0.0, 0.10)}, "HJ": {"rfi": spot(0.88, 0.0, 0.12)},
                "CO": {"rfi": spot(0.85, 0.0, 0.15)}, "BTN": {"rfi": spot(0.80, 0.0, 0.20)}, "SB": {"rfi": spot(0.84, 0.04, 0.12)},
                "any": {"vs_limp": spot(0.80, 0.08, 0.12), "vs_open": spot(0.92, 0.05, 0.03), "cold_vs_3bet": spot(0.97, 0.01, 0.02),
                        "vs_3bet": spot(0.55, 0.30, 0.15), "vs_4bet": spot(0.40, 0.25, 0.35), "limp_vs_raise": spot(0.58, 0.32, 0.10),
                        "call_vs_raise": spot(0.70, 0.22, 0.08)},
                "BB": {"vs_open": spot(0.75, 0.21, 0.04)}
            }),
            post(0.70, 0.05, 0.25, 0.70, 0.04, 0.80, 0.05, 60.0),
        ),
        "maniac" => (
            "Maniac: plays most hands and raises most of them, bluffs and re-raises a lot, folds little.",
            json!({
                "any": {"rfi": spot(0.45, 0.15, 0.40), "vs_limp": spot(0.40, 0.25, 0.35), "vs_open": spot(0.45, 0.25, 0.30),
                        "cold_vs_3bet": spot(0.70, 0.12, 0.18), "vs_3bet": spot(0.30, 0.35, 0.35), "vs_4bet": spot(0.30, 0.30, 0.40),
                        "limp_vs_raise": spot(0.40, 0.35, 0.25), "call_vs_raise": spot(0.40, 0.35, 0.25)}
            }),
            post(0.85, 0.35, 0.65, 0.40, 0.20, 0.35, 0.15, 85.0),
        ),
        "reg" => (
            "Regular (tight-aggressive): opens by position, rarely limps, 3-bets a fair share, plays close to standard after the flop.",
            json!({
                "EP": {"rfi": spot(0.85, 0.0, 0.15)}, "LJ": {"rfi": spot(0.82, 0.0, 0.18)}, "HJ": {"rfi": spot(0.78, 0.0, 0.22)},
                "CO": {"rfi": spot(0.72, 0.0, 0.28)}, "BTN": {"rfi": spot(0.55, 0.0, 0.45)}, "SB": {"rfi": spot(0.55, 0.10, 0.35)},
                "any": {"vs_limp": spot(0.70, 0.08, 0.22), "vs_open": spot(0.82, 0.10, 0.08), "cold_vs_3bet": spot(0.94, 0.02, 0.04),
                        "vs_3bet": spot(0.55, 0.30, 0.15), "vs_4bet": spot(0.45, 0.25, 0.30), "limp_vs_raise": spot(0.55, 0.35, 0.10),
                        "call_vs_raise": spot(0.65, 0.27, 0.08)},
                "BB": {"vs_open": spot(0.50, 0.40, 0.10), "vs_limp": spot(0.0, 0.75, 0.25)}
            }),
            post(0.60, 0.08, 0.40, 0.48, 0.09, 0.55, 0.06, 55.0),
        ),
        _ => return None,
    };
    Some(json!({"name": name, "description": description, "kind": "preset", "preflop": preflop, "postflop": postflop,
                "source": {"preset": "estimated, typical values; not measured"}}))
}

// ------------------------------------------------------------------ operations

pub(crate) fn operations() -> Vec<Operation> {
    let dir_prop = json!({"type": "string", "description": "The models folder (default: THETA_MODELS_DIR, else models/ in theta's user data dir)."});
    vec![
        Operation {
            name: "model_list",
            description: "Player models: list the presets (station, nit, maniac, reg) and the saved profiles, each with its kind \
                          (preset, custom, vault), description and how many of its numbers are measured (with their sample sizes) \
                          or estimated.",
            input_schema: json!({"type": "object", "additionalProperties": false, "properties": {"dir": dir_prop}}),
        },
        Operation {
            name: "model_get",
            description: "Player models: one profile (a preset or a saved one) with every number and its evidence (measured with \
                          its sample size n, estimated, or missing: the seat plays theta's equilibrium there), and the lists of \
                          positions, spots, actions and postflop tendencies a profile can hold.",
            input_schema: json!({"type": "object", "additionalProperties": false, "required": ["name"],
                "properties": {"name": {"type": "string"}, "dir": dir_prop}}),
        },
        Operation {
            name: "model_save",
            description: "Player models: create or edit a profile (JSON in the models folder). profile: {description, preflop: \
                          {position: {spot: {fold, call, raise, allin, raise_to_bb, raise_x}}}, postflop: {street: {cbet, lead, \
                          stab, fold_to_bet, raise_vs_bet, fold_to_raise, reraise, bet_size_pct, raise_size_pct}}}; a number is \
                          a frequency 0..1 (sizes in bb, x or % of the pot) or {value, evidence: measured|estimated, n}. A bare \
                          number is estimated. A preset's name cannot be used; copy it (model_copy) to edit.",
            input_schema: json!({"type": "object", "additionalProperties": false, "required": ["name", "profile"],
                "properties": {"name": {"type": "string"}, "profile": {"type": "object"},
                               "overwrite": {"type": "boolean", "default": false, "description": "Replace a saved profile of that name (edit)."},
                               "dir": dir_prop}}),
        },
        Operation {
            name: "model_copy",
            description: "Player models: copy a profile (a preset too) under a new name, to edit it.",
            input_schema: json!({"type": "object", "additionalProperties": false, "required": ["from", "to"],
                "properties": {"from": {"type": "string"}, "to": {"type": "string"}, "overwrite": {"type": "boolean", "default": false}, "dir": dir_prop}}),
        },
        Operation {
            name: "model_delete",
            description: "Player models: delete a saved profile (presets cannot be deleted).",
            input_schema: json!({"type": "object", "additionalProperties": false, "required": ["name"],
                "properties": {"name": {"type": "string"}, "dir": dir_prop}}),
        },
        Operation {
            name: "model_from_vault",
            description: "Player models: build a profile from VAULT (Kevin's hand database, hand-vault; opened read-only, never \
                          written) for one player or a population (every opponent), optionally by site, format, tournament \
                          type, table size, stack depth and date: preflop frequencies by position and spot and postflop \
                          tendencies by street, each measured with its sample size n (numbers seen fewer than min_n times are \
                          left out: equilibrium). Study only: no HUD, no live use. save stores it as a model.",
            input_schema: vault::schema(),
        },
        Operation {
            name: "preflop_trust",
            description: "Trust the read before the flop (restricted Nash response, after GTOpen's preflop hero mode): solve a \
                          hand of the enumerated engine (nash arguments under hand, with models on seats) where each modelled \
                          seat other than the hero plays its model with probability trust and otherwise adapts freely. sweep \
                          solves the levels 1, .9, .8, .7, .5, .25, 0 (or a list), each warm-started from the last, and gives \
                          the hero's EV against the reads, the mixture and adapting seats (and the worst case heads-up in chip \
                          EV) at each. Returns the points and the last level's solve as nash returns it. Run it as a job.",
            input_schema: preflop::trust_schema(),
        },
        Operation {
            name: "postflop_play_as_model",
            description: "Play as model on a solved heads-up postflop spot (theta's kernel): lock a player model's postflop \
                          tendencies (c-bet, lead, stab, fold / raise facing a bet, fold / re-raise facing a raise, usual size) \
                          onto every decision of one player, each node fitted from the solved strategy (the bet share scaled to \
                          the model's number, on the size nearest its usual size), then solve again. The model is one entry in \
                          postflop_locks (model) and is the read of postflop_trust. off removes it.",
            input_schema: postflop::schema(),
        },
    ]
}

pub(crate) fn call(name: &str, args: &Value) -> Option<Result<Output, String>> {
    Some(match name {
        "model_list" => list_op(args),
        "model_get" => get_op(args),
        "model_save" => save_op(args),
        "model_copy" => copy_op(args),
        "model_delete" => delete_op(args),
        "model_from_vault" => vault::run(args),
        "preflop_trust" => preflop::trust_op(args),
        "postflop_play_as_model" => postflop::run(args),
        _ => return None,
    })
}

/// Model names in a call's arguments become the profiles themselves before the solve cache sees
/// them, so an edited model is a new question (`nash` `models.seats`, `postflop_report`
/// `villain_model.model`, `preflop_trust` `hand.models.seats`).
pub fn inline(name: &str, args: &Value) -> Result<Value, String> {
    let mut a = args.clone();
    let fix_seats = |m: &mut Value| -> Result<(), String> {
        let dir = m.get("dir").and_then(Value::as_str).map(str::to_string);
        if let Some(seats) = m.get_mut("seats").and_then(Value::as_object_mut) {
            for (_, v) in seats.iter_mut() {
                if v.is_string() {
                    *v = load(v.as_str().unwrap_or(""), dir.as_deref())?;
                }
            }
        }
        Ok(())
    };
    match name {
        "nash" => {
            if let Some(m) = a.get_mut("models").filter(|m| m.is_object()) {
                fix_seats(m)?;
            }
        }
        "preflop_trust" => {
            if let Some(m) = a.get_mut("hand").and_then(|h| h.get_mut("models")).filter(|m| m.is_object()) {
                fix_seats(m)?;
            }
        }
        "postflop_report" => {
            if let Some(v) = a.get_mut("villain_model").filter(|v| v.is_object()) {
                let dir = v.get("dir").and_then(Value::as_str).map(str::to_string);
                if let Some(m) = v.get_mut("model").filter(|m| m.is_string()) {
                    *m = load(m.as_str().unwrap_or(""), dir.as_deref())?;
                }
            }
        }
        _ => {}
    }
    Ok(a)
}

fn dir_arg(args: &Value) -> Option<&str> {
    args.get("dir").and_then(Value::as_str)
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key).and_then(Value::as_str).ok_or(format!("missing field `{key}` (a name)"))
}

pub(crate) fn only(args: &Value, keys: &[&str]) -> Result<(), String> {
    for k in args.as_object().ok_or("arguments: an object")?.keys() {
        if !keys.contains(&k.as_str()) {
            return Err(format!("invalid arguments: unknown field `{k}`, expected one of {}", keys.join(", ")));
        }
    }
    Ok(())
}

fn summary(p: &Value) -> Value {
    json!({"name": p["name"], "kind": p["kind"], "description": p["description"], "evidence": evidence_counts(p),
           "positions": p["preflop"].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default(),
           "streets": p["postflop"].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default(),
           "source": p.get("source").cloned().unwrap_or(Value::Null),
           "corrections": if p.get("corrections").is_some() { corrections::counts(p) } else { Value::Null }})
}

fn list_op(args: &Value) -> Result<Output, String> {
    only(args, &["dir"])?;
    let d = dir(dir_arg(args))?;
    let mut models: Vec<Value> = preset_names().into_iter().filter_map(preset).map(|p| summary(&p)).collect();
    let mut bad = Vec::new();
    for name in list_names(&d) {
        match load(&name, dir_arg(args)) {
            Ok(p) => models.push(summary(&p)),
            Err(e) => bad.push(json!({"name": name, "error": e})),
        }
    }
    let text = models
        .iter()
        .map(|m| format!("{:<20} {:<7} {} measured, {} estimated  {}", m["name"].as_str().unwrap_or(""), m["kind"].as_str().unwrap_or(""),
                         m["evidence"]["measured"], m["evidence"]["estimated"], m["description"].as_str().unwrap_or("")))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Output { json: json!({"dir": d, "models": models, "unreadable": bad}), text })
}

fn vocabulary() -> Value {
    json!({
        "positions": POSITIONS, "spots": SPOTS.iter().map(|s| json!({"key": s.0, "meaning": s.1})).collect::<Vec<_>>(),
        "actions": ACTIONS, "sizes": SIZES.iter().map(|s| json!({"key": s.0, "meaning": s.1})).collect::<Vec<_>>(),
        "streets": STREETS, "stats": STATS.iter().map(|s| json!({"key": s.0, "meaning": s.1})).collect::<Vec<_>>(),
        "evidence": {"measured": "counted in hand histories (n = how many times the decision was seen)",
                     "estimated": "typed in, a preset, or worked out from other numbers",
                     "equilibrium": "no number: the seat plays theta's equilibrium there"},
        "corrections": {"spots": corrections::RAISE_SPOTS, "raiser": corrections::RAISERS, "size": corrections::SIZES,
                        "stack": corrections::STACKS, "hands": corrections::HANDS.iter().map(|h| json!({"key": h.0, "meaning": h.1})).collect::<Vec<_>>(),
                        "lookup": corrections::PATTERNS.iter().map(|p| format!("{}{}{}", if p[0] {"raiser "} else {""}, if p[1] {"size "} else {""}, if p[2] {"stack"} else {""}).trim().to_string()).collect::<Vec<_>>(),
                        "meaning": "raise corrections (profile version 2): per position and spot facing a raise, shares by the raiser's position, the raise faced as % of the effective stack and the effective stack (bb); the most specific cell is used; each action is multiplied by cell / base"},
    })
}

fn get_op(args: &Value) -> Result<Output, String> {
    only(args, &["name", "dir"])?;
    let name = str_arg(args, "name")?;
    let p = load(name, dir_arg(args))?;
    let mut text = format!("{} ({}): {}\n", name, p["kind"].as_str().unwrap_or(""), p["description"].as_str().unwrap_or(""));
    let fmt = |x: &Value| match value(x) {
        Some((v, e, n)) if e == "measured" => format!("{:.1}% (n={})", v * 100.0, n.unwrap_or(0)),
        Some((v, _, _)) => format!("{:.1}% (est.)", v * 100.0),
        None => "-".into(),
    };
    for (pos, spots) in p["preflop"].as_object().into_iter().flatten() {
        for (spot, acts) in spots.as_object().into_iter().flatten() {
            let line: Vec<String> = acts.as_object().into_iter().flatten().map(|(a, x)| {
                if a.starts_with("raise_") { format!("{a} {}", x["value"]) } else { format!("{a} {}", fmt(x)) }
            }).collect();
            text.push_str(&format!("  {pos:<4} {spot:<14} {}\n", line.join(", ")));
        }
    }
    for (street, stats) in p["postflop"].as_object().into_iter().flatten() {
        let line: Vec<String> = stats.as_object().into_iter().flatten().map(|(a, x)| {
            if a.ends_with("_pct") { format!("{a} {:.0}", x["value"].as_f64().unwrap_or(0.0)) } else { format!("{a} {}", fmt(x)) }
        }).collect();
        text.push_str(&format!("  {street:<5} {}\n", line.join(", ")));
    }
    if p.get("corrections").is_some() {
        let c = corrections::counts(&p);
        text.push_str(&format!("  raise corrections: {} situations, {} cells ({} measured), {} hand rows\n", c["tables"], c["cells"], c["measured_cells"], c["hand_rows"]));
    }
    let corr = if p.get("corrections").is_some() { corrections::counts(&p) } else { Value::Null };
    Ok(Output { json: json!({"profile": p, "evidence": evidence_counts(&p), "corrections": corr, "vocabulary": vocabulary()}), text: text.trim_end().into() })
}

fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // Civil date from days since 1970 (Howard Hinnant's algorithm), UTC.
    let days = (secs / 86400) as i64;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    let s = secs % 86400;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// Writes a profile (normalised) under `name`.
pub fn save(name: &str, profile: &Value, overwrite: bool, dir_arg: Option<&str>) -> Result<(PathBuf, Value), String> {
    check_name(name)?;
    if preset(name).is_some() {
        return Err(format!("\"{name}\" is a preset: save under another name (model_copy from {name})"));
    }
    let d = dir(dir_arg)?;
    let path = file_of(&d, name);
    let existed = path.exists();
    if existed && !overwrite {
        return Err(format!("a model \"{name}\" exists: overwrite true to replace it"));
    }
    let mut p = normalize(profile, name)?;
    if p["kind"] == "preset" {
        p["kind"] = json!("custom");
    }
    let created = if existed {
        std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.get("created").cloned())
    } else {
        None
    };
    p["created"] = created.or_else(|| profile.get("created").cloned()).filter(|c| !c.is_null()).unwrap_or_else(|| json!(now()));
    p["updated"] = json!(now());
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    let text = serde_json::to_string_pretty(&p).map_err(|e| e.to_string())?;
    std::fs::write(&path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((path, p))
}

fn save_op(args: &Value) -> Result<Output, String> {
    only(args, &["name", "profile", "overwrite", "dir"])?;
    let name = str_arg(args, "name")?;
    let profile = args.get("profile").ok_or("missing field `profile` (an object)")?;
    let overwrite = args.get("overwrite").and_then(Value::as_bool).unwrap_or(false);
    let (path, p) = save(name, profile, overwrite, dir_arg(args))?;
    let ev = evidence_counts(&p);
    Ok(Output { text: format!("saved {name} ({} measured, {} estimated numbers) to {}", ev["measured"], ev["estimated"], path.display()),
                json: json!({"saved": name, "path": path, "profile": p, "evidence": ev}) })
}

fn copy_op(args: &Value) -> Result<Output, String> {
    only(args, &["from", "to", "overwrite", "dir"])?;
    let from = str_arg(args, "from")?;
    let to = str_arg(args, "to")?;
    let mut p = load(from, dir_arg(args))?;
    if p["kind"] == "preset" {
        p["kind"] = json!("custom");
        p["source"] = json!({"copied_from": from, "preset": "estimated, typical values; not measured"});
    }
    p.as_object_mut().map(|o| o.remove("created"));
    let (path, p) = save(to, &p, args.get("overwrite").and_then(Value::as_bool).unwrap_or(false), dir_arg(args))?;
    Ok(Output { text: format!("copied {from} to {to} ({})", path.display()), json: json!({"saved": to, "path": path, "profile": p}) })
}

fn delete_op(args: &Value) -> Result<Output, String> {
    only(args, &["name", "dir"])?;
    let name = str_arg(args, "name")?;
    if preset(name).is_some() {
        return Err(format!("\"{name}\" is a preset and cannot be deleted"));
    }
    check_name(name)?;
    let path = file_of(&dir(dir_arg(args))?, name);
    std::fs::remove_file(&path).map_err(|_| format!("no saved model \"{name}\""))?;
    Ok(Output { text: format!("deleted {name}"), json: json!({"deleted": name, "path": path}) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> String {
        let d = std::env::temp_dir().join(format!("theta-models-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.to_string_lossy().into_owned()
    }

    #[test]
    fn create_edit_copy_delete() {
        let d = tmp("crud");
        let c = |op: &str, a: Value| crate::call(op, &a);
        let list = c("model_list", json!({"dir": d})).unwrap().json;
        assert_eq!(list["models"].as_array().unwrap().len(), 4, "the four presets");
        let profile = json!({"description": "test", "preflop": {"BTN": {"rfi": {"raise": 0.5, "call": {"value": 0.1, "evidence": "measured", "n": 40}}}},
                             "postflop": {"flop": {"cbet": 0.8, "bet_size_pct": 66}}});
        let s = c("model_save", json!({"dir": d, "name": "villain 1", "profile": profile})).unwrap().json;
        assert_eq!(s["profile"]["preflop"]["BTN"]["rfi"]["raise"]["evidence"], "estimated");
        assert_eq!(s["profile"]["preflop"]["BTN"]["rfi"]["call"]["n"], 40);
        assert_eq!(s["evidence"]["measured"], 1);
        assert!(c("model_save", json!({"dir": d, "name": "villain 1", "profile": profile})).is_err(), "no silent overwrite");
        let mut edited = profile.clone();
        edited["postflop"]["flop"]["cbet"] = json!(0.6);
        c("model_save", json!({"dir": d, "name": "villain 1", "profile": edited, "overwrite": true})).unwrap();
        let g = c("model_get", json!({"dir": d, "name": "villain 1"})).unwrap().json;
        assert_eq!(g["profile"]["postflop"]["flop"]["cbet"]["value"], 0.6);
        assert!(g["profile"]["created"].is_string() && g["profile"]["updated"].is_string());
        c("model_copy", json!({"dir": d, "from": "nit", "to": "my nit"})).unwrap();
        let n = c("model_get", json!({"dir": d, "name": "my nit"})).unwrap().json;
        assert_eq!(n["profile"]["kind"], "custom");
        assert_eq!(c("model_list", json!({"dir": d})).unwrap().json["models"].as_array().unwrap().len(), 6);
        assert!(c("model_save", json!({"dir": d, "name": "nit", "profile": profile})).is_err(), "presets are read-only");
        assert!(c("model_delete", json!({"dir": d, "name": "nit"})).is_err());
        c("model_delete", json!({"dir": d, "name": "my nit"})).unwrap();
        assert!(c("model_get", json!({"dir": d, "name": "my nit"})).is_err());
        // Validation
        for bad in [json!({"preflop": {"XX": {"rfi": {"raise": 0.1}}}}), json!({"preflop": {"BTN": {"rfi": {"raise": 0.7, "call": 0.5}}}}),
                    json!({"postflop": {"flop": {"cbet": 1.5}}}), json!({"postflop": {"flop": {"cbet": {"value": 0.5, "evidence": "measured"}}}})] {
            assert!(c("model_save", json!({"dir": d, "name": "bad", "profile": bad})).is_err(), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn file_versions() {
        // A version 1 file (W27's VAULT model, no version field) loads and is written back unchanged in form.
        let v1: Value = serde_json::from_str(include_str!("../../../../results/models_2026-12-15/e5_vault_population.json")).unwrap();
        let p = normalize(&v1["profile"], "v1").unwrap();
        assert!(p.get("version").is_none() && p.get("corrections").is_none());
        // Version 2 with corrections round-trips; a newer version is refused with a clear message.
        let n = |x: f64| json!({"value": x, "evidence": "measured", "n": 30});
        let v2 = json!({"version": 2, "preflop": {"BB": {"vs_open": {"fold": n(0.6), "call": n(0.4)}}},
                        "corrections": {"BB": {"vs_open": {"base": {"fold": n(0.6), "call": n(0.4)},
                                                           "cells": [{"raiser": "BTN", "fold": n(0.5), "call": n(0.5)}]}}}});
        let p = normalize(&v2, "v2").unwrap();
        assert_eq!(p["version"], 2);
        assert_eq!(p["corrections"]["BB"]["vs_open"]["cells"][0]["size"], "*");
        assert_eq!(normalize(&p, "v2").unwrap(), p);
        let mut v3 = v2.clone();
        v3["version"] = json!(3);
        assert!(normalize(&v3, "v3").unwrap_err().contains("newer theta"));
        for bad in [json!({"BB": {"rfi": {"base": {"fold": 1.0}}}}), json!({"BB": {"vs_open": {"cells": []}}}),
                    json!({"BB": {"vs_open": {"base": {"fold": 1.0}, "cells": [{"raiser": "XX", "fold": 1.0}]}}}),
                    json!({"BB": {"vs_open": {"base": {"fold": 1.0}, "cells": [{"fold": 1.0}]}}})] {
            assert!(normalize(&json!({"corrections": bad}), "bad").is_err(), "{bad}");
        }
    }

    #[test]
    fn presets_are_valid() {
        for name in preset_names() {
            let p = preset(name).unwrap();
            normalize(&p, name).unwrap();
            assert_eq!(evidence_counts(&p)["measured"], 0);
        }
    }
}
