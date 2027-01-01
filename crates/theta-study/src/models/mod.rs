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
//! - `vault`: a profile from the owner's VAULT hand database (read-only);
//! - `preflop`: models on seats of the enumerated preflop engine (`nash` `models`), locked or
//!   with trust the read (`preflop_trust`);
//! - `postflop`: play as model on a 2-way postflop spot (`postflop_play_as_model`) and the
//!   reports' `villain_model`.
//!
//! Refactor phase 4 moved the models out of theta-api; the operations (`model_*`, `preflop_trust`,
//! `postflop_play_as_model`) and their schemas stay there.

pub mod corrections;
pub mod postflop;
pub mod preflop;
pub mod profile;
pub mod vault;

use crate::Output;
pub use profile::Profile;
use profile::{name_of, named, names_of, Act, Evidence, List, Number, Stat};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

/// Positions a preflop entry may name. `EP` stands for every seat before the lojack (UTG,
/// UTG+1, UTG+2; VAULT's U7, U8, U9); `any` is the fallback for every position.
pub fn positions() -> Vec<&'static str> {
    [&theta_preflop::positions::GROUPS[..], &["any"]].concat()
}

/// Whether a profile may have numbers under this name: a group, or a seat of theta's tables.
pub(crate) fn is_position(name: &str) -> bool {
    positions().contains(&name) || preflop::is_seat_name(name)
}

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
pub const ACTIONS: [Act; 4] = [Act::Fold, Act::Call, Act::Raise, Act::Allin];
pub const SIZES: [(Act, &str); 2] = [(Act::RaiseToBb, "a first raise's size in big blinds"), (Act::RaiseX, "a re-raise as a multiple of the raise it faces")];

/// Postflop tendencies by street (`flop`, `turn`, `river`, `any`).
pub const STATS: [(Stat, &str); 9] = [
    (Stat::Cbet, "bets when he made the last raise of the street before and nobody has bet yet"),
    (Stat::Lead, "bets first into the player who made the last raise of the street before (donk bet)"),
    (Stat::Stab, "bets when checked to, or first with no aggressor, as the non-aggressor"),
    (Stat::FoldToBet, "folds facing a bet"),
    (Stat::RaiseVsBet, "raises facing a bet"),
    (Stat::FoldToRaise, "folds facing a raise"),
    (Stat::Reraise, "re-raises facing a raise"),
    (Stat::BetSizePct, "usual bet size, % of the pot (bets go to the nearest size of the tree)"),
    (Stat::RaiseSizePct, "usual raise size, % of the pot after calling (default: bet_size_pct)"),
];
pub const STREETS: [&str; 4] = ["flop", "turn", "river", "any"];

/// The newest profile file version theta writes: 2 adds `corrections` (raise corrections); a file
/// without a version is 1 and still loads.
pub const PROFILE_VERSION: u64 = 2;

// ------------------------------------------------------------------ storage

/// Where profiles live: `dir` given, else `THETA_MODELS_DIR`, else `models/` in theta's user data
/// dir (`~/Library/Application Support/theta/models` on macOS, `$XDG_CONFIG_HOME/theta/models` or
/// `~/.config/theta/models` on Linux, `%APPDATA%\theta\models` on Windows).
pub fn dir(given: Option<&str>) -> Result<PathBuf, String> {
    if let Some(d) = given.filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(d));
    }
    if let Some(p) = theta_runtime::environment::MODELS_DIR.get() {
        return Ok(p);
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
    if !ok {
        return Err(format!("model name \"{name}\": 1 to 64 letters, digits, spaces and _ - . + ( )"));
    }
    // The model is a file of that name.
    match theta_runtime::files::name_problem(name.trim_end_matches(['.', ' '])) {
        Some(why) => Err(format!("model name \"{name}\": {why}")),
        None => Ok(()),
    }
}

fn file_of(dir: &std::path::Path, name: &str) -> PathBuf {
    dir.join(format!("{}.json", name.trim()))
}

pub fn preset_names() -> Vec<&'static str> {
    vec!["station", "nit", "maniac", "reg"]
}

/// A model by name: a preset or a saved profile.
pub fn load(name: &str, dir_arg: Option<&str>) -> Result<Profile, String> {
    if let Some(p) = preset(name) {
        return Ok(p);
    }
    check_name(name)?;
    let d = dir(dir_arg)?;
    let path = file_of(&d, name);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        let known = list_names(&d).join(", ");
        theta_runtime::fault::said::no_model(name).text(format!("no player model \"{name}\" (presets: {}; saved: {})", preset_names().join(", "), if known.is_empty() { "none".into() } else { known }))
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
pub fn resolve(v: &Value, dir_arg: Option<&str>) -> Result<Profile, String> {
    match v {
        Value::String(name) => load(name, dir_arg),
        Value::Object(_) => normalize(v, &given_name(v)),
        _ => Err("a player model is a name or a profile object".into()),
    }
}

/// What a profile calls itself.
fn given_name(profile: &Value) -> String {
    #[derive(Deserialize)]
    struct Called {
        name: String,
    }
    Called::deserialize(profile).map_or("inline".into(), |c| c.name)
}

// ------------------------------------------------------------------ the profile

/// The fields of a profile, for what is refused.
const FIELDS: [&str; 10] = ["name", "description", "kind", "source", "preflop", "postflop", "created", "updated", "version", "corrections"];

/// Checks a profile and writes every number as {value, evidence, n}.
pub fn normalize(v: &Value, name: &str) -> Result<Profile, String> {
    #[derive(Deserialize)]
    struct Given {
        description: Option<String>,
        kind: Option<String>,
        source: Option<Value>,
        preflop: Option<Value>,
        postflop: Option<Value>,
        created: Option<Value>,
        updated: Option<Value>,
        version: Option<Value>,
        corrections: Option<Value>,
    }
    for k in v.as_object().ok_or("a profile is an object")?.keys() {
        if !FIELDS.contains(&k.as_str()) {
            return Err(format!("profile: unknown field \"{k}\""));
        }
    }
    let given: Given = theta_runtime::words::part(v).map_err(|e| format!("profile: {e}"))?;
    // The file version: 1 (no field) up to theta 2026-12-15; 2 adds raise corrections.
    let version = given.version.map(|v| v.as_u64().ok_or("profile: version is a whole number")).transpose()?.unwrap_or(1);
    if version > PROFILE_VERSION {
        return Err(format!("profile: version {version} was written by a newer theta (this one reads up to {PROFILE_VERSION})"));
    }
    let mut preflop = List::default();
    if let Some(p) = &given.preflop {
        for (pos, spots) in p.as_object().ok_or("preflop: an object of positions")? {
            if !is_position(pos) {
                return Err(format!("preflop: position \"{pos}\" ({} or a seat name such as UTG+1)", positions().join(", ")));
            }
            let mut sp = List::default();
            for (spot, acts) in spots.as_object().ok_or(format!("preflop.{pos}: an object of spots"))? {
                if !SPOTS.iter().any(|s| s.0 == spot) {
                    return Err(format!("preflop.{pos}: spot \"{spot}\" ({})", SPOTS.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
                }
                let entry = entry_of(acts, &format!("preflop.{pos}.{spot}"))?;
                if !entry.is_empty() {
                    sp.push(spot.clone(), entry);
                }
            }
            if !sp.is_empty() {
                preflop.push(pos.clone(), sp);
            }
        }
    }
    let mut postflop = List::default();
    if let Some(p) = &given.postflop {
        for (street, stats) in p.as_object().ok_or("postflop: an object of streets")? {
            if !STREETS.contains(&street.as_str()) {
                return Err(format!("postflop: street \"{street}\" ({})", STREETS.join(", ")));
            }
            let stats = tendencies_of(stats, &format!("postflop.{street}"))?;
            if !stats.is_empty() {
                postflop.push(street.clone(), stats);
            }
        }
    }
    // Raise corrections (version 2). A profile without them is written as before (no version field).
    let corrections = given.corrections.as_ref().map(corrections::normalize).transpose()?.filter(|c| !c.is_empty());
    Ok(Profile {
        name: name.into(), description: given.description.unwrap_or_default(), kind: given.kind.unwrap_or("custom".into()), preflop, postflop,
        source: given.source, created: given.created, updated: given.updated, version: corrections.as_ref().map(|_| PROFILE_VERSION), corrections,
    })
}

/// The numbers of one spot.
fn entry_of(acts: &Value, at: &str) -> Result<List<Act, Number>, String> {
    let mut entry = List::default();
    let mut total = 0.0;
    for (act, x) in acts.as_object().ok_or(format!("{at}: an object of actions"))? {
        let what = format!("{at}.{act}");
        let Some(act) = named::<Act>(act) else {
            return Err(format!("{what}: not one of {} or {}", names_of(ACTIONS), names_of(SIZES.map(|s| s.0))));
        };
        let share = ACTIONS.contains(&act);
        if let Some(n) = Number::read(x, &what, if share { 1.0 } else { 1000.0 })? {
            total += if share { n.value } else { 0.0 };
            entry.push(act, n);
        }
    }
    if total > 1.0 + 1e-3 {
        return Err(format!("{at}: the frequencies add up to {total:.3}, more than 1"));
    }
    Ok(entry)
}

/// The numbers of one street.
fn tendencies_of(stats: &Value, at: &str) -> Result<List<Stat, Number>, String> {
    let mut out = List::default();
    for (stat, x) in stats.as_object().ok_or(format!("{at}: an object of tendencies"))? {
        let what = format!("{at}.{stat}");
        let stat: Stat = named(stat).ok_or_else(|| format!("{what}: not one of {}", names_of(STATS.map(|s| s.0))))?;
        if let Some(n) = Number::read(x, &what, if stat.is_size() { 1000.0 } else { 1.0 })? {
            out.push(stat, n);
        }
    }
    for (a, b) in [(Stat::FoldToBet, Stat::RaiseVsBet), (Stat::FoldToRaise, Stat::Reraise)] {
        let x: f64 = [a, b].iter().filter_map(|s| out.of(s)).map(|n: &Number| n.value).sum();
        if x > 1.0 + 1e-3 {
            return Err(format!("{at}: {} + {} = {x:.3}, more than 1", name_of(a), name_of(b)));
        }
    }
    Ok(out)
}

/// How many numbers of each evidence a profile has.
#[derive(Serialize, Default)]
pub struct Counted {
    pub measured: usize,
    pub estimated: usize,
    pub measured_samples: u64,
}

pub fn evidence_counts(p: &Profile) -> Counted {
    let mut c = Counted::default();
    let preflop = p.preflop.0.iter().flat_map(|(_, spots)| &spots.0).flat_map(|(_, acts)| &acts.0).map(|x| &x.1);
    for x in preflop.chain(p.postflop.0.iter().flat_map(|(_, stats)| &stats.0).map(|x| &x.1)) {
        match x.evidence {
            Evidence::Measured => {
                c.measured += 1;
                c.measured_samples += x.n.unwrap_or(0);
            }
            Evidence::Estimated => c.estimated += 1,
        }
    }
    c
}

// ------------------------------------------------------------------ presets

/// The `kind` of the built-in ones, and what their numbers are.
const PRESET: &str = "preset";
const NOT_MEASURED: &str = "estimated, typical values; not measured";

/// Generic player types. Estimated, typical values (not measured); the station / nit / maniac /
/// reg shape follows the player types GTOpen measured on 2009 25-50NL cash data
/// (docs/player_types.md), simplified to four types and adjusted for tournament play.
pub fn preset(name: &str) -> Option<Profile> {
    let e = Number::estimated;
    let spot = |fold: f64, call: f64, raise: f64| List(vec![(Act::Fold, e(fold)), (Act::Call, e(call)), (Act::Raise, e(raise))]);
    fn list<T>(of: Vec<(&str, T)>) -> List<String, T> {
        List(of.into_iter().map(|(name, x)| (name.to_string(), x)).collect())
    }
    let post = |cbet: f64, lead: f64, stab: f64, ftb: f64, rvb: f64, ftr: f64, rr: f64, size: f64| {
        list(vec![("any", List(vec![(Stat::Cbet, e(cbet)), (Stat::Lead, e(lead)), (Stat::Stab, e(stab)), (Stat::FoldToBet, e(ftb)), (Stat::RaiseVsBet, e(rvb)),
                                    (Stat::FoldToRaise, e(ftr)), (Stat::Reraise, e(rr)), (Stat::BetSizePct, e(size))]))])
    };
    let (description, preflop, postflop) = match name {
        "station" => (
            "Calling station: plays many hands, limps and calls a lot, rarely raises, folds little after the flop.",
            list(vec![
                ("any", list(vec![("rfi", spot(0.70, 0.18, 0.12)), ("vs_limp", spot(0.45, 0.45, 0.10)), ("vs_open", spot(0.55, 0.40, 0.05)),
                        ("cold_vs_3bet", spot(0.80, 0.17, 0.03)), ("vs_3bet", spot(0.35, 0.57, 0.08)), ("vs_4bet", spot(0.30, 0.60, 0.10)),
                        ("limp_vs_raise", spot(0.35, 0.60, 0.05)), ("call_vs_raise", spot(0.40, 0.55, 0.05))])),
                ("BB", list(vec![("vs_open", spot(0.35, 0.60, 0.05))]))
            ]),
            post(0.55, 0.15, 0.35, 0.33, 0.05, 0.30, 0.02, 50.0),
        ),
        "nit" => (
            "Nit: plays few hands, almost never limps, folds to aggression, bets its strong hands.",
            list(vec![
                ("EP", list(vec![("rfi", spot(0.92, 0.0, 0.08))])), ("LJ", list(vec![("rfi", spot(0.90, 0.0, 0.10))])), ("HJ", list(vec![("rfi", spot(0.88, 0.0, 0.12))])),
                ("CO", list(vec![("rfi", spot(0.85, 0.0, 0.15))])), ("BTN", list(vec![("rfi", spot(0.80, 0.0, 0.20))])), ("SB", list(vec![("rfi", spot(0.84, 0.04, 0.12))])),
                ("any", list(vec![("vs_limp", spot(0.80, 0.08, 0.12)), ("vs_open", spot(0.92, 0.05, 0.03)), ("cold_vs_3bet", spot(0.97, 0.01, 0.02)),
                        ("vs_3bet", spot(0.55, 0.30, 0.15)), ("vs_4bet", spot(0.40, 0.25, 0.35)), ("limp_vs_raise", spot(0.58, 0.32, 0.10)),
                        ("call_vs_raise", spot(0.70, 0.22, 0.08))])),
                ("BB", list(vec![("vs_open", spot(0.75, 0.21, 0.04))]))
            ]),
            post(0.70, 0.05, 0.25, 0.70, 0.04, 0.80, 0.05, 60.0),
        ),
        "maniac" => (
            "Maniac: plays most hands and raises most of them, bluffs and re-raises a lot, folds little.",
            list(vec![
                ("any", list(vec![("rfi", spot(0.45, 0.15, 0.40)), ("vs_limp", spot(0.40, 0.25, 0.35)), ("vs_open", spot(0.45, 0.25, 0.30)),
                        ("cold_vs_3bet", spot(0.70, 0.12, 0.18)), ("vs_3bet", spot(0.30, 0.35, 0.35)), ("vs_4bet", spot(0.30, 0.30, 0.40)),
                        ("limp_vs_raise", spot(0.40, 0.35, 0.25)), ("call_vs_raise", spot(0.40, 0.35, 0.25))]))
            ]),
            post(0.85, 0.35, 0.65, 0.40, 0.20, 0.35, 0.15, 85.0),
        ),
        "reg" => (
            "Regular (tight-aggressive): opens by position, rarely limps, 3-bets a fair share, plays close to standard after the flop.",
            list(vec![
                ("EP", list(vec![("rfi", spot(0.85, 0.0, 0.15))])), ("LJ", list(vec![("rfi", spot(0.82, 0.0, 0.18))])), ("HJ", list(vec![("rfi", spot(0.78, 0.0, 0.22))])),
                ("CO", list(vec![("rfi", spot(0.72, 0.0, 0.28))])), ("BTN", list(vec![("rfi", spot(0.55, 0.0, 0.45))])), ("SB", list(vec![("rfi", spot(0.55, 0.10, 0.35))])),
                ("any", list(vec![("vs_limp", spot(0.70, 0.08, 0.22)), ("vs_open", spot(0.82, 0.10, 0.08)), ("cold_vs_3bet", spot(0.94, 0.02, 0.04)),
                        ("vs_3bet", spot(0.55, 0.30, 0.15)), ("vs_4bet", spot(0.45, 0.25, 0.30)), ("limp_vs_raise", spot(0.55, 0.35, 0.10)),
                        ("call_vs_raise", spot(0.65, 0.27, 0.08))])),
                ("BB", list(vec![("vs_open", spot(0.50, 0.40, 0.10)), ("vs_limp", spot(0.0, 0.75, 0.25))]))
            ]),
            post(0.60, 0.08, 0.40, 0.48, 0.09, 0.55, 0.06, 55.0),
        ),
        _ => return None,
    };
    Some(Profile {
        name: name.into(), description: description.into(), kind: PRESET.into(), preflop, postflop, source: Some(json!({"preset": NOT_MEASURED})), created: None, updated: None, version: None, corrections: None,
    })
}

// ------------------------------------------------------------------ operations' work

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
                    *v = json!(load(v.as_str().unwrap_or(""), dir.as_deref())?);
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
                    *m = json!(load(m.as_str().unwrap_or(""), dir.as_deref())?);
                }
            }
        }
        _ => {}
    }
    Ok(a)
}

/// Refuses a profile without a number for `part` of the hand: it would nodelock nothing, and the answer would pass for one
/// against the model.
pub fn must_play(profile: &Profile, part: Part) -> Result<(), String> {
    // (A profile keeps no empty entry.)
    let (word, none) = match part {
        Part::Preflop => ("preflop", profile.preflop.is_empty()),
        Part::Postflop => ("postflop", profile.postflop.is_empty()),
    };
    if none {
        return Err(format!("the player model \"{}\" has no {word} number: nothing to nodelock", profile.name));
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub enum Part {
    Preflop,
    Postflop,
}

/// What a file calls a player model without a name. (And every model in a report's file.)
pub const IN_A_FILE: &str = "player model";
/// Letters of a name a file keeps, and an answer shows of a file.
const NAME_MOST: usize = 100;

/// A player model's name for a file that others open, and out of one, which may come from anyone: one short line of text, without what steers a screen
/// (control characters, and those that turn the direction of writing or have no width). Only the name: never where the model came from.
pub fn name_in_a_file(name: &Value) -> String {
    let steers = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{61c}');
    let said: String = name.as_str().unwrap_or("").chars().filter(|c| !steers(*c)).take(NAME_MOST).collect();
    match said.trim() {
        "" | "inline" => IN_A_FILE.into(),
        name => name.into(),
    }
}

/// A player model for a file that others open: the numbers a postflop solve reads of it and nothing else (a list of what goes in, so that a
/// new field of a profile stays out). Null for one that is not a profile (a name alone).
pub fn for_a_file(model: &Value) -> Value {
    if !model["postflop"].is_object() {
        return Value::Null;
    }
    let mut streets = Map::new();
    for street in STREETS {
        // (A plain number too: a file's own model, read again.)
        let of = |stat: Stat| {
            let stat = name_of(stat);
            let x = Number::read(&model["postflop"][street][&stat], &stat, f64::MAX).ok()??;
            Some((stat, json!(x.value)))
        };
        let stats: Map<String, Value> = STATS.iter().filter_map(|s| of(s.0)).collect();
        if !stats.is_empty() {
            streets.insert(street.into(), Value::Object(stats));
        }
    }
    json!({"name": IN_A_FILE, "postflop": streets})
}

/// The same for what an answer says of a model, wherever `villain_model` stands in it (a report's, each of its flops').
pub fn answers_for_a_file(v: &mut Value) {
    const SAID: [&str; 9] = ["player", "player_index", "decisions", "free", "aggressor", "by_kind", "size_warning", "sizes_from_noise", "warning"];
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if k != "villain_model" {
                    answers_for_a_file(x);
                } else if let Some(x) = x.as_object_mut() {
                    let mut said = Map::new();
                    if let Some(info) = x["model"].as_object() {
                        said.extend(SAID.iter().filter_map(|k| Some((k.to_string(), info.get(*k)?.clone()))));
                        said.insert("model".into(), json!(IN_A_FILE));
                    }
                    x.insert("model".into(), if said.is_empty() { json!(IN_A_FILE) } else { Value::Object(said) });
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(answers_for_a_file),
        _ => {}
    }
}

/// The arguments of the operations on models; each takes its own of them ([`only`]).
#[derive(Deserialize)]
struct Args {
    name: Option<String>,
    from: Option<String>,
    to: Option<String>,
    profile: Option<Value>,
    #[serde(default)]
    overwrite: Option<bool>,
    dir: Option<String>,
}

impl Args {
    fn read(args: &Value, keys: &[&str]) -> Result<Args, String> {
        only(args, keys)?;
        crate::parse(args)
    }

    fn dir(&self) -> Option<&str> {
        self.dir.as_deref()
    }
}

/// The name given under `key`.
fn must<'a>(given: &'a Option<String>, key: &str) -> Result<&'a str, String> {
    given.as_deref().ok_or(format!("missing field `{key}` (a name)"))
}

pub fn only(args: &Value, keys: &[&str]) -> Result<(), String> {
    for k in args.as_object().ok_or("arguments: an object")?.keys() {
        if !keys.contains(&k.as_str()) {
            return Err(format!("invalid arguments: unknown field `{k}`, expected one of {}", keys.join(", ")));
        }
    }
    Ok(())
}

fn corrections_of(p: &Profile) -> Option<corrections::Counted> {
    p.corrections.as_ref().map(corrections::counts)
}

fn summary(p: &Profile) -> Value {
    json!({"name": p.name, "kind": p.kind, "description": p.description, "evidence": evidence_counts(p),
           "positions": p.preflop.names().collect::<Vec<_>>(), "streets": p.postflop.names().collect::<Vec<_>>(),
           "source": p.source, "corrections": corrections_of(p)})
}

pub fn list_op(args: &Value) -> Result<Output, String> {
    let a = Args::read(args, &["dir"])?;
    let d = dir(a.dir())?;
    let mut models: Vec<Profile> = preset_names().into_iter().filter_map(preset).collect();
    let mut bad = Vec::new();
    for name in list_names(&d) {
        match load(&name, a.dir()) {
            Ok(p) => models.push(p),
            Err(e) => bad.push(json!({"name": name, "error": e})),
        }
    }
    let line = |m: &Profile| {
        let c = evidence_counts(m);
        format!("{:<20} {:<7} {} measured, {} estimated  {}", m.name, m.kind, c.measured, c.estimated, m.description)
    };
    let text = models.iter().map(line).collect::<Vec<_>>().join("\n");
    Ok(Output { json: json!({"dir": d, "models": models.iter().map(summary).collect::<Vec<_>>(), "unreadable": bad}), text })
}

fn vocabulary() -> Value {
    json!({
        "positions": positions(), "spots": SPOTS.iter().map(|s| json!({"key": s.0, "meaning": s.1})).collect::<Vec<_>>(),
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

pub fn get_op(args: &Value) -> Result<Output, String> {
    let a = Args::read(args, &["name", "dir"])?;
    let name = must(&a.name, "name")?;
    let p = load(name, a.dir())?;
    let mut text = format!("{name} ({}): {}\n", p.kind, p.description);
    let share = |x: &Number| match x.evidence {
        Evidence::Measured => format!("{:.1}% (n={})", x.value * 100.0, x.n.unwrap_or(0)),
        Evidence::Estimated => format!("{:.1}% (est.)", x.value * 100.0),
    };
    for (pos, spots) in &p.preflop.0 {
        for (spot, acts) in &spots.0 {
            let one = |(a, x): &(Act, Number)| format!("{} {}", name_of(a), if ACTIONS.contains(a) { share(x) } else { json!(x.value).to_string() });
            text.push_str(&format!("  {pos:<4} {spot:<14} {}\n", acts.0.iter().map(one).collect::<Vec<_>>().join(", ")));
        }
    }
    for (street, stats) in &p.postflop.0 {
        let one = |(s, x): &(Stat, Number)| format!("{} {}", name_of(s), if s.is_size() { format!("{:.0}", x.value) } else { share(x) });
        text.push_str(&format!("  {street:<5} {}\n", stats.0.iter().map(one).collect::<Vec<_>>().join(", ")));
    }
    let corrections = corrections_of(&p);
    if let Some(c) = &corrections {
        text.push_str(&format!("  raise corrections: {} situations, {} cells ({} measured), {} hand rows\n", c.tables, c.cells, c.measured_cells, c.hand_rows));
    }
    Ok(Output { json: json!({"profile": p, "evidence": evidence_counts(&p), "corrections": corrections, "vocabulary": vocabulary()}), text: text.trim_end().into() })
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

/// Where a model of the name may be written.
struct Place<'a> {
    name: &'a str,
    dir: PathBuf,
    path: PathBuf,
    existed: bool,
}

impl Place<'_> {
    fn of<'a>(name: &'a str, overwrite: bool, dir_arg: Option<&str>) -> Result<Place<'a>, String> {
        check_name(name)?;
        if preset(name).is_some() {
            return Err(theta_runtime::fault::said::preset_model(name).text(format!("\"{name}\" is a preset: save under another name (model_copy from {name})")));
        }
        let dir = dir(dir_arg)?;
        let path = file_of(&dir, name);
        let existed = path.exists();
        if existed && !overwrite {
            return Err(format!("a model \"{name}\" exists: overwrite true to replace it"));
        }
        Ok(Place { name, dir, path, existed })
    }

    /// Writes `p` there, with the day it was first saved. Returns what the file says.
    fn write(&self, mut p: Profile) -> Result<Value, String> {
        #[derive(Deserialize)]
        struct Saved {
            created: Option<Value>,
        }
        p.name = self.name.into();
        if p.kind == PRESET {
            p.kind = "custom".into();
        }
        let read = || serde_json::from_str::<Saved>(&std::fs::read_to_string(&self.path).map_err(|e| e.to_string())?).map_err(|e| e.to_string());
        let before = if self.existed {
            read().map_err(|e| format!("{}: it cannot be read, so it is not written over ({e}): save under another name, or take the file away", self.path.display()))?.created
        } else {
            None
        };
        let created = before.or(p.created.clone()).unwrap_or_else(|| json!(now()));
        let mut said = json!(p);
        said["created"] = created;
        said["updated"] = json!(now());
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let text = serde_json::to_string_pretty(&said).map_err(|e| e.to_string())?;
        theta_runtime::files::write_whole(&self.path, text + "\n").map_err(|e| format!("{}: {e}", self.path.display()))?;
        Ok(said)
    }
}

pub fn save_op(args: &Value) -> Result<Output, String> {
    let a = Args::read(args, &["name", "profile", "overwrite", "dir"])?;
    let name = must(&a.name, "name")?;
    let profile = a.profile.as_ref().ok_or("missing field `profile` (an object)")?;
    let place = Place::of(name, a.overwrite.unwrap_or(false), a.dir())?;
    let p = normalize(profile, name)?;
    let ev = evidence_counts(&p);
    let said = place.write(p)?;
    Ok(Output { text: format!("saved {name} ({} measured, {} estimated numbers) to {}", ev.measured, ev.estimated, place.path.display()),
                json: json!({"saved": name, "path": place.path, "profile": said, "evidence": ev}) })
}

pub fn copy_op(args: &Value) -> Result<Output, String> {
    let a = Args::read(args, &["from", "to", "overwrite", "dir"])?;
    let (from, to) = (must(&a.from, "from")?, must(&a.to, "to")?);
    let mut p = load(from, a.dir())?;
    if p.kind == PRESET {
        p.source = Some(json!({"copied_from": from, "preset": NOT_MEASURED}));
    }
    p.created = None;
    let place = Place::of(to, a.overwrite.unwrap_or(false), a.dir())?;
    let said = place.write(p)?;
    Ok(Output { text: format!("copied {from} to {to} ({})", place.path.display()), json: json!({"saved": to, "path": place.path, "profile": said}) })
}

pub fn delete_op(args: &Value) -> Result<Output, String> {
    let a = Args::read(args, &["name", "dir"])?;
    let name = must(&a.name, "name")?;
    if preset(name).is_some() {
        return Err(theta_runtime::fault::said::preset_model(name).text(format!("\"{name}\" is a preset and cannot be deleted")));
    }
    check_name(name)?;
    let path = file_of(&dir(a.dir())?, name);
    std::fs::remove_file(&path).map_err(|_| format!("no saved model \"{name}\""))?;
    Ok(Output { text: format!("deleted {name}"), json: json!({"deleted": name, "path": path}) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_cannot_be_a_file_says_why() {
        for name in ["con", "AUX", "Nul.old", "com1"] {
            let e = check_name(name).unwrap_err();
            assert!(e.contains("Windows keeps this name for a device"), "{e}");
        }
        assert!(check_name("a:b").unwrap_err().contains("letters, digits"));
        assert!(["console", "Villain 1", "a."].iter().all(|n| check_name(n).is_ok()));
    }

    /// A saved model that cannot be read is not written over, also with overwrite: what it held would be gone without a word.
    #[test]
    fn an_unreadable_file_is_not_written_over() {
        let dir = theta_runtime::tempdir::TempDir::new("models-unreadable");
        let save = || save_op(&json!({"name": "a", "profile": preset("nit").unwrap(), "overwrite": true, "dir": dir.path()}));
        save().unwrap();
        let file = file_of(dir.path(), "a");
        save().unwrap();
        std::fs::write(&file, "{ not JSON").unwrap();
        assert!(save().err().unwrap().contains("it is not written over"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not JSON");
    }

    #[test]
    fn file_versions() {
        // A version 1 file (W27's VAULT model, no version field) loads and is written back unchanged in form.
        let v1: Value = serde_json::from_str(include_str!("../../../../results/models_2026-12-15/e5_vault_population.json")).unwrap();
        let p = normalize(&v1["profile"], "v1").unwrap();
        assert!(p.version.is_none() && p.corrections.is_none());
        // Version 2 with corrections round-trips; a newer version is refused with a clear message.
        let n = |x: f64| json!({"value": x, "evidence": "measured", "n": 30});
        let v2 = json!({"version": 2, "preflop": {"BB": {"vs_open": {"fold": n(0.6), "call": n(0.4)}}},
                        "corrections": {"BB": {"vs_open": {"base": {"fold": n(0.6), "call": n(0.4)},
                                                           "cells": [{"raiser": "BTN", "fold": n(0.5), "call": n(0.5)}]}}}});
        let p = normalize(&v2, "v2").unwrap();
        assert_eq!(p.version, Some(2));
        assert_eq!(json!(p)["corrections"]["BB"]["vs_open"]["cells"][0]["size"], "*");
        assert_eq!(normalize(&json!(p), "v2").unwrap(), p);
        let mut v3 = v2.clone();
        v3["version"] = json!(3);
        assert!(normalize(&v3, "v3").unwrap_err().contains("newer theta"));
        for bad in [json!({"BB": {"rfi": {"base": {"fold": 1.0}}}}), json!({"BB": {"vs_open": {"cells": []}}}),
                    json!({"BB": {"vs_open": {"base": {"fold": 1.0}, "cells": [{"raiser": "XX", "fold": 1.0}]}}}),
                    json!({"BB": {"vs_open": {"base": {"fold": 1.0}, "cells": [{"fold": 1.0}]}}})] {
            assert!(normalize(&json!({"corrections": bad}), "bad").is_err(), "{bad}");
        }
    }

    /// A name nobody knows, anywhere in a profile, and a value of another kind are refused with their place.
    #[test]
    fn a_misspelled_name_or_another_kind_is_refused() {
        let n = json!({"value": 0.5, "evidence": "measured", "n": 30});
        let right = json!({"description": "d", "kind": "custom", "preflop": {"BB": {"vs_open": {"fold": n, "call": 0.4}}}, "postflop": {"flop": {"cbet": n, "bet_size_pct": 50}},
                           "corrections": {"BB": {"vs_open": {"base": {"fold": n}, "cells": [{"raiser": "BTN", "fold": n}], "hands": [{"hand": "pair", "fold": n}], "hands_base": {"fold": n}}}}});
        normalize(&right, "m").unwrap();
        theta_runtime::words::each_wrong(&right, &mut |at, what, v| {
            if matches!(what, "unknown" | "of another kind") {
                assert!(normalize(v, "m").is_err(), "{at} {what}: {v}");
            }
        });
        let e = normalize(&json!({"postflop": {"any": {"stab": {"value": 0.5, "evidnce": "measured", "n": 9}}}}), "m").unwrap_err();
        assert!(e.starts_with("postflop.any.stab: ") && e.contains("evidnce"), "{e}");
    }

    #[test]
    fn presets_are_valid() {
        for name in preset_names() {
            let p = preset(name).unwrap();
            assert_eq!(normalize(&json!(p), name).unwrap(), p);
            assert_eq!(evidence_counts(&p).measured, 0);
        }
    }
}
