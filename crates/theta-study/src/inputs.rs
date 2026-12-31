//! Files named in a solve's arguments, read once and replaced by what they hold.
//!
//! A solve's arguments may name a file: `runout_bets: {file}`, a range as `{"gtow": {"file": ..}}`, folded ranges from
//! `bunching.from_gtow.file` or `bunching.from_preflop.file` (a saved hand, or `live:<id>`, whose answer moves as it
//! samples). The solve cache's key, the solve, and what a save keeps must all see the same content: a key that holds
//! the file's name answers an edited file with the old file's solve (found 2026-12-21,
//! results/repeat_runs_2026-12-21), and a save that holds it loads its numbers into another game. So [`resolve`] puts
//! the content into the arguments first, and everything after it reads no file. Player models named by the arguments
//! are resolved the same way (`models::inline`).
//!
//! **A new argument that names a file goes in [`resolve`]**; `tests/repeat_files.rs` (theta-api) edits every file it
//! knows between two calls. `postflop_solve_multiway`'s `load` (a whole saved game) is not resolved: such a call is
//! never answered from the cache.

use crate::spots::{bunching, runout};
use serde_json::{json, Value};

/// Operations whose arguments are a postflop spot (or hold one under `spot`).
const SPOTS: [&str; 4] = ["postflop_solve", "postflop_solve_multiway", "postflop_report", "postflop_patterns"];

/// The arguments with every file they name replaced by its content; as given where there is none (then nothing is
/// read or copied but the arguments). An error names the file that cannot be read.
pub fn resolve(name: &str, args: &Value) -> Result<Value, String> {
    let mut a = args.clone();
    if !SPOTS.contains(&name) {
        return Ok(a);
    }
    if name == "postflop_report" || name == "postflop_patterns" {
        if let Some(spot) = a.get_mut("spot").filter(|s| s.is_object()) {
            resolve_spot(spot)?;
        }
    } else if a.is_object() {
        resolve_spot(&mut a)?;
    }
    Ok(a)
}

/// [`resolve`] of a spot's own arguments. A spot without `bunching` whose ranges name the preflop line gets the line's
/// folded players ([`bunching::from_ranges`]), one whose `seats` say where the players sat the charts' ([`bunching::from_seats`]).
pub fn resolve_spot(spot: &mut Value) -> Result<(), String> {
    // Nothing said of the folded players (at most a method): the ranges' line may name them.
    if spot.get("bunching").is_none_or(|b| b.is_null() || bunching::names_nobody(b)) {
        let seats = bunching::from_seats(spot)?;
        if let Some(mut b) = bunching::from_ranges(spot).or(seats) {
            if let Some(b) = b.as_object_mut() {
                b.extend(spot["bunching"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
                // The folds are Theta's reading of the seats; a method the caller names is the caller's (`bunching::narrow`).
                if spot["bunching"]["method"].is_string() && spot["bunching"]["by_default"] != true {
                    b.shift_remove("by_default");
                }
            }
            spot["bunching"] = b;
        }
    }
    if spot["runout_bets"].get("file").is_some() {
        spot["runout_bets"] = Value::Array(runout::rules_json(&spot["runout_bets"])?);
    }
    for who in ["oop_range", "ip_range"] {
        if spot[who].get("gtow").is_some_and(|g| g.get("file").is_some()) {
            resolve_range(&mut spot[who]).map_err(|e| format!("{who}: {e}"))?;
        }
    }
    for (i, p) in spot.get_mut("players").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        if p.get("range").is_some() {
            resolve_range(&mut p["range"]).map_err(|e| format!("players[{i}].range: {e}"))?;
        }
    }
    if let Some(b) = spot.get_mut("bunching").filter(|b| !b.is_null()) {
        bunching::resolve(b)?;
    }
    Ok(())
}

/// Takes every path out of a spot's or a report's arguments before they go into a file that others open, and out of a file that has some, whoever
/// wrote it (docs/reference/saves.md): wherever they stand, under the names arguments give them. What they named is in by now ([`resolve`]).
pub fn without_paths(args: &mut Value) {
    match args {
        Value::Object(m) => {
            for k in ["file", "dir", "save_to"] {
                m.shift_remove(k);
            }
            m.values_mut().for_each(without_paths);
        }
        Value::Array(a) => a.iter_mut().filter(|v| v.is_object() || v.is_array()).for_each(without_paths),
        _ => {}
    }
}

/// `{"gtow": {"file": ..}}` as the weights the file gives.
pub(crate) fn resolve_range(range: &mut Value) -> Result<(), String> {
    if range.get("gtow").is_some_and(|g| g.get("file").is_some()) {
        let src: crate::gtow::Source = serde_json::from_value(range["gtow"].clone()).map_err(|e| format!("gtow: {e}"))?;
        *range = json!({"gtow": {"combos": crate::gtow::weights(&src)?}});
    }
    Ok(())
}
