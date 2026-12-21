//! The Sims Library on the user's own reference packs (Range Library packs, saved GTO Wizard and
//! Octopi trees): opt-in, local only. Runs when `THETA_REFERENCE_DIRS` names folders
//! (colon-separated; `scripts/test-reference.sh` fills in the usual local ones) and passes with a
//! notice otherwise, so CI and every other machine skip it.
//!
//! Those packs may be used for testing on this Mac or on a private cloud machine only: they are
//! never committed, never in goldens, results or screenshots, never in public CI or its logs. This
//! test therefore prints counts and pass/fail only: no hand frequencies and no pack contents, and
//! it writes no file.
//!
//! Checks: every pack is read without a problem; the counts by source, format, players and depth;
//! a sample of spots each has a 169-cell chart whose actions add up to 100% per hand; landmark
//! hands (AA never folds a first-in or a defence decision; 72o never opens from the first two
//! seats); "same spot, other sources" pairs GTOW packs with Range Library packs where both have the
//! spot; Re-solve from a pack builds a valid tree with the line locked (one iteration, no real solve).

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

/// Most spots opened one by one (library_spot), spread evenly over the whole library.
const SAMPLE: usize = 600;
/// Re-solve setups checked by building their tree with the locks (one iteration each).
const RESOLVES: usize = 8;

fn dirs() -> Option<Vec<String>> {
    let v = std::env::var("THETA_REFERENCE_DIRS").ok()?;
    let d: Vec<String> = v.split(':').filter(|p| !p.is_empty() && std::path::Path::new(p).is_dir()).map(str::to_string).collect();
    (!d.is_empty()).then_some(d)
}

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

#[test]
fn reference_packs() {
    let Some(dirs) = dirs() else {
        eprintln!("skipped: THETA_REFERENCE_DIRS names no folder (scripts/test-reference.sh)");
        return;
    };
    let threads: usize = std::env::var("THETA_THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(6).min(6);
    let reference: Vec<Value> = dirs.iter().map(|p| json!({"path": p})).collect();
    let base = json!({"reference": reference});
    let mut fails: Vec<String> = Vec::new();
    let mut pass = 0usize;
    let mut check = |name: &str, ok: bool, detail: String| {
        if ok {
            pass += 1;
            println!("PASS  {name}  {detail}");
        } else {
            println!("FAIL  {name}  {detail}");
            fails.push(name.to_string());
        }
    };

    // ---------- every pack, the counts ----------
    let t = Instant::now();
    let mut args = base.clone();
    args["limit"] = json!(1_000_000);
    let all = call("library_spots", &args);
    let spots = all["spots"].as_array().cloned().unwrap_or_default();
    let problems = all["problems"].as_array().map_or(0, Vec::len);
    println!("{} folders, {} spots in {:.1} s", dirs.len(), spots.len(), t.elapsed().as_secs_f64());
    check("packs read without problems", problems == 0, format!("{problems} problems"));
    check("spots found", !spots.is_empty(), format!("{}", spots.len()));
    for s in all["sources"].as_array().into_iter().flatten() {
        println!("  source {:<14} {:>6}", s["label"].as_str().unwrap_or(""), s["count"]);
    }
    let mut by: BTreeMap<String, usize> = BTreeMap::new();
    for s in &spots {
        let key = format!("{} {} {} {}bb", s["format_label"].as_str().unwrap_or(""), s["stage_label"].as_str().unwrap_or("-"), s["players_label"].as_str().unwrap_or(""), s["depth"]);
        *by.entry(key).or_default() += 1;
    }
    for (k, n) in &by {
        println!("  {k:<40} {n:>6}");
    }

    // ---------- a sample, one by one ----------
    let sample_n: usize = std::env::var("THETA_REFERENCE_SAMPLE").ok().and_then(|v| v.parse().ok()).unwrap_or(SAMPLE);
    let step = (spots.len() / sample_n.max(1)).max(1);
    let sample: Vec<&Value> = spots.iter().step_by(step).collect();
    let (mut charts, mut bad_charts, mut aa_checked, mut aa_folds, mut trash_checked, mut trash_opens) = (0, 0, 0, 0, 0, 0);
    let (mut gtow_seen, mut gtow_paired) = (0, 0);
    let mut bad_ids: Vec<String> = Vec::new();
    let t = Instant::now();
    for s in &sample {
        let id = s["id"].as_str().unwrap();
        let mut a = base.clone();
        a["id"] = json!(id);
        let out = call("library_spot", &a);
        let spot = &out["spot"];
        let Some(grid) = spot["grid"].as_object() else { continue };
        charts += 1;
        let classes: Vec<&str> = grid["classes"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect();
        let actions = grid["actions"].as_array().unwrap();
        let shares: Vec<Vec<f64>> = actions.iter().map(|x| x["shares"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect()).collect();
        let cells_ok = classes.len() == 169 && shares.iter().all(|r| r.len() == 169);
        // Each hand's actions add up to 100% (2 % steps in the packs: within 3 %); a hand never dealt there
        // may read 0 everywhere.
        let sums_ok = cells_ok && (0..169).all(|k| { let s: f64 = shares.iter().map(|r| r[k]).sum(); s.abs() < 1e-6 || (s - 1.0).abs() <= 0.03 });
        if !(cells_ok && sums_ok) {
            bad_charts += 1;
            if bad_ids.len() < 5 { bad_ids.push(id.to_string()); }
        }
        let fold = actions.iter().position(|x| x["code"] == "F");
        let cell = |name: &str| classes.iter().position(|c| *c == name);
        let kind = spot["kind"].as_str().unwrap_or("");
        if let (Some(f), Some(aa)) = (fold, cell("AA")) {
            if matches!(kind, "open" | "vs_open" | "vs_limp") {
                aa_checked += 1;
                if shares[f][aa] > 0.02 { aa_folds += 1; }
            }
        }
        if let (Some(f), Some(k)) = (fold, cell("72o")) {
            let first_two = ["U9", "U8", "U7"].iter().take(2).any(|h| spot["hero"] == *h) || (spot["players"] == 6 && spot["hero"] == "LJ");
            if kind == "open" && first_two && spot["depth"].as_f64().unwrap_or(0.0) >= 12.0 {
                trash_checked += 1;
                if 1.0 - shares[f][k] > 0.05 { trash_opens += 1; }
            }
        }
        if spot["source"] == "gtow" {
            gtow_seen += 1;
            if out["others"].as_array().into_iter().flatten().any(|o| o["source"] == "range_library") { gtow_paired += 1; }
        }
    }
    println!("{} spots opened in {:.1} s", sample.len(), t.elapsed().as_secs_f64());
    check("charts: 169 cells, 100% per hand", charts > 0 && bad_charts == 0, format!("{charts} charts, {bad_charts} bad {bad_ids:?}"));
    check("AA never folds first in or in defence", aa_checked > 0 && aa_folds == 0, format!("{aa_checked} decisions, {aa_folds} fold AA"));
    check("72o never opens from the first two seats (12bb+)", trash_opens == 0, format!("{trash_checked} decisions, {trash_opens} open it"));
    let has_rl = all["sources"].as_array().into_iter().flatten().any(|s| s["id"] == "range_library" && s["count"].as_u64().unwrap_or(0) > 0);
    if gtow_seen > 0 && has_rl {
        check("same spot, other sources: GTOW with Range Library", gtow_paired > 0, format!("{gtow_paired} of {gtow_seen} GTOW spots paired"));
    } else {
        println!("  (no GTOW and Range Library pair to check: {gtow_seen} GTOW spots in the sample)");
    }

    // ---------- Re-solve from a pack: the locked tree builds ----------
    let picks: Vec<&&Value> = sample.iter().filter(|s| s["read_only"] == true && s["kind"] != "open").take(RESOLVES).collect();
    let (mut built, mut resolve_bad) = (0, 0);
    for s in &picks {
        let mut a = base.clone();
        a["id"] = s["id"].clone();
        let r = &call("library_spot", &a)["resolve"];
        let mut nash = r["nash"].clone();
        let locks = nash["locks"].as_array().map_or(0, Vec::len);
        let line_len = s["line"].as_str().unwrap_or("").split('-').filter(|t| !t.is_empty()).count();
        nash["iterations"] = json!(1);
        nash["threads"] = json!(threads);
        nash["cache"] = json!(false);
        // Why a setup fails, in words only (an error can quote a range: only its first words are shown).
        let why = if r["kind"] != "reference" {
            Some("not a reference setup".to_string())
        } else if locks != line_len {
            Some(format!("{locks} locks for a line of {line_len}"))
        } else {
            theta_api::call("nash", &nash).err().map(|e| e.split_whitespace().take(8).collect::<Vec<_>>().join(" "))
        };
        match why {
            None => built += 1,
            Some(w) => {
                resolve_bad += 1;
                println!("  re-solve {} {}bb {}: {w}", s["players_label"].as_str().unwrap_or(""), s["depth"], s["kind"].as_str().unwrap_or(""));
            }
        }
    }
    check("re-solve setups build with the line locked", !picks.is_empty() && resolve_bad == 0, format!("{built} built, {resolve_bad} failed"));

    println!("reference packs: {pass} passed, {} failed", fails.len());
    assert!(fails.is_empty(), "failed: {fails:?}");
}
