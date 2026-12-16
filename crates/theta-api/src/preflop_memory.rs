//! `preflop_memory`: before a preflop build, the RAM and GPU memory the game needs and where it
//! will solve (GPU or CPU).
//!
//! - Monte Carlo engine: the tree is counted, not built (`nash` `estimate_only`): its bytes as
//!   this program holds them, plus the lookup tables of the run, plus the program itself.
//! - Enumerated engine: the decisions, their actions and the end nodes are counted
//!   (`tree_preview`) and priced per node ([`exact_bytes`]: strategy, regrets and the EVs of each
//!   action per hand class; reach and outcome tables per end), plus the program and its equity
//!   tables (2wh, and 3wh when three players can see a showdown).
//!
//! Where it solves: on the CPU. theta's Metal path is the postflop DCFR kernel only
//! (theta-postflop `gpu`); the preflop engines (enumerated and Monte Carlo) have no GPU path, so a
//! large game cannot be solved on the GPU a part at a time either ("large-game mode" in GTOpen).
//! The GPU part of the answer says so, with the GPU and its memory (Apple silicon: the RAM,
//! shared), so the GUI can show it before the build. The per-node prices were checked against the
//! peak resident memory of real builds (results/reports_2026-12-15/README.md).
//!
//! The check before a build follows GTOpen's Preflop Lab (github.com/MatthewPDingle/GTOpen,
//! Apache-2.0, docs/using_gtopen.md, "Memory, GPU and CPU"); this is theta's own code.

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};

/// The program before any tree (code, heap, the 7-card lookup), measured: peak RSS of a heads-up
/// push/fold solve (7.5 MB) and a Monte Carlo run without postflop play (8.1 MB), 2026-12-15.
pub(crate) const BASE_BYTES: u64 = 8 << 20;
/// Equity tables of the enumerated engine as loaded (2wh: heads-up; 3wh: three-way showdowns, read
/// and expanded: a three-handed push/fold solve peaks at 227 MB against 7.5 MB heads-up).
pub(crate) const TABLE_2WH: u64 = 1 << 20;
pub(crate) const TABLE_3WH: u64 = 220 << 20;
/// Monte Carlo with postflop play: the peak is the counted tables times this (the abstraction
/// files are read whole before they are parsed; measured 1.51 to 1.55 on three trees).
pub(crate) const MC_TABLES_PEAK: f64 = 1.53;

/// Bytes of an enumerated-engine tree: per action of a decision the strategy, the CFR+ regrets
/// and the action's EV and weight per hand class (4 x 169 doubles); per end node the reach of
/// each player in it and, for a showdown, the outcome table per player (169 x outcomes doubles).
pub(crate) fn exact_bytes(actions: u64, ends_2way: u64, ends_3way: u64, ends_other: u64) -> u64 {
    let row = 169 * 8;
    let per_action = 4 * row + 64;
    // Two players: reach 2 rows, outcome tables 2 x 3 outcomes; three: 3 rows, 3 x 7 outcomes.
    let per_end2 = 2 * row + 2 * 3 * row + 256;
    let per_end3 = 3 * row + 3 * 7 * row + 384;
    let per_end_other = 2 * row + 128;
    actions * per_action + ends_2way * per_end2 + ends_3way * per_end3 + ends_other * per_end_other
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    nash: Value,
}

pub(crate) fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["nash"],
        "properties": {
            "nash": {"type": "object", "description": "The nash operation's arguments (the game to build). Nothing is solved."},
        }
    })
}

fn gb(b: u64) -> String {
    if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64) } else { format!("{:.0} MB", b as f64 / (1u64 << 20) as f64) }
}

pub(crate) fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    let mut nash = a.nash.clone();
    let m = nash.as_object_mut().ok_or("nash: an object of the nash operation's arguments")?;
    for k in ["save", "estimate_only", "plots", "export", "pio_export", "json_export"] {
        m.remove(k);
    }
    let engine = m.get("engine").and_then(Value::as_str).unwrap_or("enumerated").to_string();
    let (tree_bytes, tables_bytes, detail) = if engine == "monte_carlo" {
        let mut q = nash.clone();
        q["estimate_only"] = json!(true);
        let e = crate::call("nash", &q)?.json;
        let tree = e["memory"]["own"]["bytes"].as_u64().unwrap_or(0);
        let counted = e["memory"]["tables"]["bytes"].as_u64().unwrap_or(0);
        // Small tables (no postflop abstraction): nothing read whole beside them.
        let tables = if counted > 64 << 20 { (counted as f64 * MC_TABLES_PEAK) as u64 } else { counted };
        (tree, tables, json!({"decisions": e["memory"]["decisions"], "ends": e["memory"]["ends"]["nodes"], "method": "the tree is counted, not built (nash estimate_only): bytes as this program holds them, and the run's lookup tables"}))
    } else {
        let p = crate::call("tree_preview", &json!({"nash": nash, "limit": 2_000_000}))?.json;
        let actions: u64 = p["decisions"].as_array().into_iter().flatten().map(|d| d["actions"].as_array().map_or(0, |a| a.len() as u64)).sum();
        let ends = p["counts"]["ends"].as_u64().unwrap_or(0);
        let players = p["seats"].as_array().map_or(2, |s| s.len());
        // End nodes split by how many players can see a showdown there: an estimate from the
        // seats (a third of the ends of a 3+-handed tree are three-way showdowns at most).
        let (e3, e2) = if players >= 3 { (ends / 3, ends - ends / 3) } else { (0, ends) };
        let tables = TABLE_2WH + if players >= 3 { TABLE_3WH } else { 0 };
        (exact_bytes(actions, e2, e3, 0), tables, json!({"decisions": p["counts"]["decisions"], "actions": actions, "ends": ends,
            "method": "decisions, actions and end nodes counted (tree_preview), priced per node: 4 rows of 169 doubles per action, reach and outcome rows per end; plus the equity tables"}))
    };
    let needed = BASE_BYTES + tree_bytes + tables_bytes;
    let total = theta_preflop::sysinfo::total_memory();
    let available = theta_preflop::sysinfo::available_memory();
    let limit = theta_preflop::resources::memory_limit(None);
    let fits = limit.or(total).is_none_or(|l| needed <= l);
    let gpu_name = theta_preflop::sysinfo::gpu();
    let apple = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let why_cpu = "theta's GPU (Metal) path is the postflop DCFR kernel only; the preflop engines (enumerated and Monte Carlo) solve on the CPU, so there is no GPU mode for a preflop game, whole or a part at a time";
    let value = json!({
        "engine": engine,
        "ram": {"needed_bytes": needed, "needed": gb(needed), "tree_bytes": tree_bytes, "tables_bytes": tables_bytes, "program_bytes": BASE_BYTES,
                "total_bytes": total, "available_bytes": available, "limit_bytes": limit, "fits": fits},
        "gpu": {"name": gpu_name, "unified_memory": apple, "memory_bytes": if apple { total } else { None },
                "needed_bytes": 0, "used": false, "large_game_mode": false},
        "solve_on": "cpu",
        "why_cpu": why_cpu,
        "tree": detail,
    });
    let text = format!(
        "Needs about {} of RAM ({} tree, {} tables, {} program){}; solves on the CPU: {}{}.",
        gb(needed),
        gb(tree_bytes),
        gb(tables_bytes),
        gb(BASE_BYTES),
        match (total, available) {
            (Some(t), Some(av)) => format!(" of {} ({} free)", gb(t), gb(av)),
            (Some(t), None) => format!(" of {}", gb(t)),
            _ => String::new(),
        },
        why_cpu,
        if fits { "" } else { ". It does NOT fit in memory" }
    );
    Ok(Output { json: value, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_and_both_engines() {
        assert_eq!(exact_bytes(0, 0, 0, 0), 0);
        assert!(exact_bytes(10, 0, 0, 0) == 10 * (4 * 1352 + 64));
        let pf = run(&json!({"nash": {"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5}})).unwrap().json;
        assert_eq!(pf["solve_on"], "cpu");
        assert_eq!(pf["gpu"]["used"], false);
        assert!(pf["ram"]["needed_bytes"].as_u64().unwrap() >= BASE_BYTES + TABLE_2WH);
        assert_eq!(pf["ram"]["fits"], true);
        let mc = run(&json!({"nash": {"stacks": [20, 20, 20], "big_blind": 1, "small_blind": 0.5, "engine": "monte_carlo", "iterations": 1000}})).unwrap().json;
        assert_eq!(mc["engine"], "monte_carlo");
        assert!(mc["ram"]["tree_bytes"].as_u64().unwrap() > 0);
    }
}
