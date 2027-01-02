//! Fast packs (the owner's spec, 2026-12-17; [`crate::mode`]): a list of spots solved ahead of time, overnight, in
//! Default mode (the exact solve) into the solve cache, so that during a tournament break the same questions are
//! answered at once, also when asked in Fast mode (a Fast question is answered by the Default answer the cache
//! has, theta-api's `mode`).
//!
//! A pack is JSON:
//!
//! ```json
//! {"name": "mtt-40bb", "title": "...", "description": "...", "ante": "...",
//!  "items": [
//!    {"label": "SRP BTN vs BB", "operation": "postflop_solve", "args": {"pot": 6.1, "stack": 37.7, ...},
//!     "boards": ["Ks7d2c", "Th9h6c"]},
//!    {"label": "...", "operation": "postflop_solve", "args": {...}, "flops": 25},
//!    {"label": "8-max push/fold 10bb", "operation": "nash", "args": {...}}
//!  ]}
//! ```
//!
//! An item is one call (`operation` with `args`), or one call per board: `boards` lists them, `flops: N` takes
//! theta's N-flop subset of the 1,755 flops ([`crate::flopsets::subset`], texture-weighted). The spot asked during
//! a fast question must be the same question (the same arguments; range texts may differ in spaces) for the cache to
//! answer it: [`run`]'s `show` lists every spot's arguments, and the app opens a pack's spot directly.
//!
//! Built-in packs are in `data/packs/` (`mtt-40bb`: GTO Wizard's 40bb library ranges, BTN vs BB single-raised and
//! 3-bet pots on a 12-flop subset, and 8-max push/fold spots). A pack can also be a `.json` file or given inline.
//!
//! The pack's answers are **pinned** in the cache (`cache_pin`): never evicted by its size limit. They are
//! misses again once theta is rebuilt or updated (every cache entry is), so a pack is run again after an update;
//! `status` says how many spots are ready.

use theta_runtime::quality::Quality;
use crate::{host, Output};
use crate::progress::At;
use crate::worst_gain::{Weaker, Worst};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

const BUILTIN: [&str; 1] = [include_str!("../data/packs/mtt-40bb.json")];

/// One call of a pack.
#[derive(Clone, Debug)]
pub struct PackSpot {
    pub id: String,
    pub label: String,
    pub operation: String,
    pub args: Value,
}

/// A pack as its file has it.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    name: Option<String>,
    title: Option<String>,
    description: Option<String>,
    ante: Option<String>,
    items: Option<Vec<Item>>,
}

/// One call, or one for each board: those listed, or a subset of `flops` flops.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Item {
    label: Option<String>,
    operation: Option<String>,
    args: Option<Map<String, Value>>,
    boards: Option<Vec<String>>,
    flops: Option<usize>,
}

impl Pack {
    fn name(&self) -> &str {
        self.name.as_deref().unwrap_or("")
    }
}

fn builtin() -> Vec<Pack> {
    BUILTIN.iter().map(|t| serde_json::from_str(t).expect("a built-in pack is JSON")).collect()
}

/// The pack an argument names: a built-in name, a `.json` file, or the pack itself (an object).
pub fn load(pack: &Value) -> Result<Pack, String> {
    match pack {
        Value::Object(_) => theta_runtime::words::part(pack).map_err(|e| format!("pack: {e}")),
        Value::String(name) => {
            if let Some(p) = builtin().into_iter().find(|p| p.name() == name) {
                return Ok(p);
            }
            if name.ends_with(".json") {
                let text = std::fs::read_to_string(name).map_err(|e| format!("pack {name}: {e}"))?;
                let said: Value = serde_json::from_str(&text).map_err(|e| format!("pack {name}: {e}"))?;
                return theta_runtime::words::part(&said).map_err(|e| format!("pack {name}: {e}"));
            }
            let names: Vec<String> = builtin().iter().map(|p| p.name().to_string()).collect();
            Err(format!("no pack \"{name}\" (built in: {}; or a .json file)", names.join(", ")))
        }
        _ => Err("pack: a built-in name, a .json file or a pack object".into()),
    }
}

/// The pack's calls, one per board where an item has boards or flops.
pub fn expand(pack: &Pack) -> Result<Vec<PackSpot>, String> {
    let name = pack.name.as_ref().ok_or("a pack needs a name")?;
    let items = pack.items.as_ref().ok_or("a pack needs items (a list)")?;
    let mut out = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let op = item.operation.as_ref().ok_or_else(|| format!("{name} item {}: operation", i + 1))?;
        if !crate::mode::OPERATIONS.contains(&op.as_str()) {
            return Err(format!("{name} item {}: operation {op}: a pack solves postflop_solve or nash", i + 1));
        }
        let mut base = item.args.clone().ok_or_else(|| format!("{name} item {}: args (an object)", i + 1))?;
        // A pack never carries a mode: it is solved exactly (Default).
        base.shift_remove("mode");
        let label = item.label.clone().unwrap_or_else(|| format!("item {}", i + 1));
        let boards = match (&item.boards, item.flops) {
            (Some(b), _) => b.clone(),
            (None, Some(n)) => crate::flopsets::subset(n).into_iter().map(|f| f.0).collect(),
            _ => vec![],
        };
        if boards.is_empty() {
            out.push(PackSpot { id: format!("{}", i + 1), label, operation: op.clone(), args: Value::Object(base) });
        } else {
            for (j, board) in boards.iter().enumerate() {
                let mut a = base.clone();
                a.insert("board".into(), json!(board));
                out.push(PackSpot { id: format!("{}.{}", i + 1, j + 1), label: format!("{label} · {board}"), operation: op.clone(), args: Value::Object(a) });
            }
        }
    }
    Ok(out)
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "action": {"type": "string", "enum": ["list", "show", "status", "run", "clear"], "default": "list",
                       "description": "list: the built-in packs with how many spots are ready. show: a pack's spots (label, operation, arguments, ready). status: how many are ready and the disk they take. run: solve the spots not ready yet, exactly (default mode), into the solve cache, pinned (run it as a job: progress, cancel; a cancelled spot is not kept). clear: drop the pack's answers from the cache."},
            "pack": {"type": ["string", "object"], "description": "A built-in pack's name (mtt-40bb), a .json file, or the pack itself (docs/USAGE.md, \"Fast packs\"). Default: mtt-40bb."},
            "limit": {"type": "integer", "minimum": 1, "description": "run: at most this many spots (the first ones not ready)."},
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    pack: Option<Value>,
    #[serde(default)]
    limit: Option<usize>,
}

/// The arguments a pack spot is solved and pinned with.
fn pinned_args(pack: &str, s: &PackSpot) -> Value {
    let mut a = s.args.clone();
    a["cache_pin"] = json!(pack);
    a
}

/// The `fast_pack` operation.
pub fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    let action = a.action.as_deref().unwrap_or("list");
    if action == "list" {
        let mut packs = Vec::new();
        let mut text = String::new();
        for p in builtin() {
            let spots = expand(&p)?;
            let ready = spots.iter().filter(|s| host::cached(&s.operation, &s.args)).count();
            text.push_str(&format!("{}: {} ({} of {} spots ready)\n", p.name(), p.title.as_deref().unwrap_or(""), ready, spots.len()));
            packs.push(json!({"name": p.name, "title": p.title, "description": p.description, "ante": p.ante, "spots": spots.len(), "ready": ready}));
        }
        return Ok(Output { json: json!({"packs": packs}), text });
    }
    let pack = load(a.pack.as_ref().unwrap_or(&json!("mtt-40bb")))?;
    let name = pack.name().to_string();
    let spots = expand(&pack)?;
    match action {
        "show" | "status" => {
            let ready: Vec<bool> = spots.iter().map(|s| host::cached(&s.operation, &s.args)).collect();
            let n = ready.iter().filter(|r| **r).count();
            let pinned: Vec<Pinned> = serde_json::from_value(host::pinned()).map_err(|e| format!("the pinned packs: {e}"))?;
            let bytes = pinned.iter().find(|p| p.pack == name).map_or(0, |p| p.bytes);
            let mut out = json!({"pack": name, "title": pack.title, "description": pack.description, "ante": pack.ante,
                                 "spots": spots.len(), "ready": n, "disk_bytes": bytes});
            let mut text = format!("{name}: {n} of {} spots ready, {:.0} MB pinned in the solve cache\n", spots.len(), bytes as f64 / 1e6);
            if action == "show" {
                out["list"] = json!(spots.iter().zip(&ready).map(|(s, r)| json!({"id": s.id, "label": s.label, "operation": s.operation, "args": s.args, "ready": r})).collect::<Vec<_>>());
                for (s, r) in spots.iter().zip(&ready) {
                    text.push_str(&format!("{} {:<6} {}\n", if *r { "ready" } else { "     " }, s.id, s.label));
                }
            }
            Ok(Output { json: out, text })
        }
        "clear" => {
            let n = host::unpin(&name);
            Ok(Output { json: json!({"pack": name, "removed": n}), text: format!("{name}: {n} answers removed from the solve cache") })
        }
        "run" => run_pack(&name, &spots, a.limit),
        other => Err(format!("action \"{other}\": list, show, status, run or clear")),
    }
}

/// Of [`host::pinned`].
#[derive(Deserialize)]
struct Pinned {
    pack: String,
    bytes: u64,
}

/// What a pack reads of the answer to one of its calls, of either operation.
#[derive(Deserialize)]
struct Answer {
    handle: Option<String>,
    run: Option<Stopped>,
    #[serde(default)]
    cancelled: bool,
    exploitability_pct: Option<f64>,
    worst_gain: Option<Worst>,
    weaker_side: Option<Weaker>,
    quality: Option<Quality>,
    #[serde(default)]
    cached: bool,
}

#[derive(Deserialize)]
struct Stopped {
    #[serde(default)]
    cancelled: bool,
}

fn run_pack(name: &str, spots: &[PackSpot], limit: Option<usize>) -> Result<Output, String> {
    for s in spots {
        host::check(&s.operation, &s.args).map_err(|e| format!("spot {} ({}): {e}. Nothing was solved", s.id, s.label))?;
    }
    let control = theta_runtime::control::current();
    let cancel = control.as_ref().map(|c| c.cancel.clone()).unwrap_or_default();
    let outer = control.as_ref().and_then(|c| c.progress.clone());
    let (there, mut todo): (Vec<&PackSpot>, Vec<&PackSpot>) = spots.iter().partition(|s| host::cached(&s.operation, &s.args));
    todo.truncate(limit.unwrap_or(usize::MAX));
    let already = there.len();
    let started = Instant::now();
    let mut solved = Vec::new();
    let mut failed = Vec::new();
    let mut qualities = Vec::new();
    // Answers the cache has from other calls are the pack's from now on, or they would be evicted.
    for s in there {
        if let Err(e) = host::pin(&s.operation, &s.args, name) {
            failed.push(json!({"id": s.id, "label": s.label, "error": format!("solved before, but the answer could not be pinned in the solve cache: {e}")}));
        }
    }
    let mut cancelled = false;
    for (i, s) in todo.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let report = |inner: Option<&Value>, done: usize| {
            if let Some(p) = &outer {
                p(&json!({"phase": "fast_pack", "pack": name, "status": format!("{} of {}: {}", done + 1, todo.len(), s.label),
                          "done": done, "total": todo.len(), "fraction": (done as f64 + inner.map_or(0.0, |v| At::of(v).done())) / todo.len().max(1) as f64,
                          "elapsed_ms": started.elapsed().as_millis() as u64, "spot": inner.cloned()}));
            }
        };
        report(None, i);
        let label = s.label.clone();
        let wrap: theta_runtime::control::ProgressFn = {
            let outer = outer.clone();
            let name = name.to_string();
            let n = todo.len();
            let started = started;
            Arc::new(move |v: &Value| {
                if let Some(p) = &outer {
                    let at = At::of(v);
                    let inner = at.status.as_ref().map(|t| format!(": {t}")).unwrap_or_default();
                    p(&json!({"phase": "fast_pack", "pack": name, "status": format!("{} of {n}: {label}{inner}", i + 1),
                              "done": i, "total": n, "fraction": (i as f64 + at.done()) / n.max(1) as f64,
                              "elapsed_ms": started.elapsed().as_millis() as u64, "spot": v}));
                }
            })
        };
        let t0 = Instant::now();
        let c = theta_runtime::control::Control { cancel: cancel.clone(), progress: Some(wrap) };
        let result = theta_runtime::control::under(c, || host::call(&s.operation, &pinned_args(name, s)));
        let read = |out: Output| Answer::deserialize(&out.json).map_err(|e| format!("the answer: {e}"));
        match result.and_then(read) {
            Ok(out) => {
                if let Some(h) = &out.handle {
                    let _ = host::call("postflop_close", &json!({"handle": h}));
                }
                if out.cancelled || out.run.is_some_and(|r| r.cancelled) {
                    cancelled = true;
                    break;
                }
                let quality = out.quality.unwrap_or_else(|| Quality::not_measured("the solve does not say it"));
                qualities.push((s.label.clone(), quality));
                solved.push(json!({"id": s.id, "label": s.label, "seconds": t0.elapsed().as_secs_f64(),
                                   "exploitability_pct": out.exploitability_pct, "worst_gain": out.worst_gain, "weaker_side": out.weaker_side, "cached": out.cached}));
            }
            Err(_) if cancel.load(Ordering::Relaxed) => {
                cancelled = true;
                break;
            }
            Err(e) => failed.push(json!({"id": s.id, "label": s.label, "error": e})),
        }
    }
    let ready = spots.iter().filter(|s| host::cached(&s.operation, &s.args)).count();
    let mut text = format!(
        "{name}: solved {} spot(s) in {:.0} s{}{}; {ready} of {} ready ({already} were already)",
        solved.len(),
        started.elapsed().as_secs_f64(),
        if failed.is_empty() { String::new() } else { format!(", {} failed", failed.len()) },
        if cancelled { ", stopped" } else { "" },
        spots.len()
    );
    let quality = Quality::worst_of(qualities);
    quality.say(&mut text);
    Ok(Output {
        json: json!({"quality": quality, "pack": name, "solved": solved, "failed": failed, "cancelled": cancelled, "already": already, "ready": ready,
                     "spots": spots.len(), "seconds": started.elapsed().as_secs_f64()}),
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_packs_expand() {
        for p in builtin() {
            let spots = expand(&p).unwrap();
            assert!(!spots.is_empty());
            for s in &spots {
                assert!(s.args.get("mode").is_none());
                if s.operation == "postflop_solve" {
                    assert!(s.args["board"].is_string() && s.args["pot"].is_number() && s.args["bunching"]["method"] == "marginal");
                }
            }
        }
        assert!(load(&json!("nope")).is_err());
    }

    /// A name nobody knows, or a value of another kind, is refused with its place (boards as a text were passed over, and the item solved without any).
    #[test]
    fn a_misspelled_pack_is_refused() {
        let item = json!({"label": "a", "operation": "nash", "args": {"stacks": [10, 10]}});
        let with = |k: &str, v: Value| {
            let mut i = item.clone();
            i[k] = v;
            load(&json!({"name": "p", "items": [item, i]})).err().unwrap_or_default()
        };
        assert_eq!(with("label", json!("b")), "");
        assert!(with("flop", json!(25)).starts_with("pack: items[1].flop: unknown field `flop`"), "{}", with("flop", json!(25)));
        assert!(with("boards", json!("Kh7d2c")).starts_with("pack: items[1].boards: invalid type"), "{}", with("boards", json!("Kh7d2c")));
        assert!(load(&json!({"nme": "p"})).err().unwrap().contains("unknown field `nme`"));
        assert_eq!(expand(&load(&json!({"name": "p"})).unwrap()).unwrap_err(), "a pack needs items (a list)");
    }

    /// The built-in pack's four postflop ranges are GTO Wizard's 40bb library ranges (MTTGeneral 8-max ChipEV, 0.125bb
    /// ante from every player), each hand class read BY NAME from the fixture, not by position
    /// (results/pack_ranges_fix_2026-12-17). The SRP's BB range has no pocket pair on purpose: that library's BB never
    /// just calls one over the BTN's 2.3bb open (22, 33, 77 and 88 jam 100% of the time).
    #[test]
    fn builtin_pack_ranges_are_the_gtow_library_by_hand_name() {
        use std::collections::HashMap;
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/gtow/preflop_lib_8max_40bb_regular_ante.json");
        let lib: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        // The 13x13 grid by name: row i, column j; pair, suited above the diagonal, offsuit below.
        let r: Vec<char> = "AKQJT98765432".chars().collect();
        let grid: Vec<String> = (0..169)
            .map(|k| {
                let (i, j) = (k / 13, k % 13);
                match i.cmp(&j) {
                    std::cmp::Ordering::Equal => format!("{}{}", r[i], r[j]),
                    std::cmp::Ordering::Less => format!("{}{}s", r[i], r[j]),
                    std::cmp::Ordering::Greater => format!("{}{}o", r[j], r[i]),
                }
            })
            .collect();
        let order: Vec<String> = serde_json::from_value(lib["meta"]["order169"].clone()).unwrap();
        assert_eq!(order, grid, "the fixture's 169 classes are in the grid order");
        let at: HashMap<&str, usize> = order.iter().enumerate().map(|(k, h)| (h.as_str(), k)).collect();
        let freq = |spot: &str, code: &str| -> HashMap<String, f64> {
            let s = &lib["spots"][spot];
            let i = s["actions"].as_array().unwrap().iter().position(|a| a["code"] == code).unwrap();
            grid.iter().map(|h| (h.clone(), s["strategy"][i][at[h.as_str()]].as_f64().unwrap() / 100.0)).collect()
        };
        let btn_open = freq("BTN open", "R2.3");
        let bb_call = freq("BB vs BTN open", "C");
        let bb_jam = freq("BB vs BTN open", "RAI");
        let btn_call3 = freq("BTN vs BB 3-bet", "C");
        let btn_vs3: HashMap<String, f64> = grid.iter().map(|h| (h.clone(), btn_open[h] * btn_call3[h])).collect();
        let pack = load(&json!("mtt-40bb")).unwrap();
        let range = |label: &str, key: &str| -> HashMap<String, f64> {
            let item = pack.items.iter().flatten().find(|i| i.label.as_deref() == Some(label)).unwrap();
            item.args.as_ref().unwrap()[key]
                .as_str()
                .unwrap()
                .split(',')
                .map(|p| match p.split_once(':') {
                    Some((h, w)) => (h.to_string(), w.parse().unwrap()),
                    None => (p.to_string(), 1.0),
                })
                .collect()
        };
        for (label, key, want) in [
            ("SRP BTN vs BB 40bb", "oop_range", &bb_call),
            ("SRP BTN vs BB 40bb", "ip_range", &btn_open),
            ("3BP BB vs BTN 40bb", "oop_range", &freq("BB vs BTN open", "R9.2")),
            ("3BP BB vs BTN 40bb", "ip_range", &btn_vs3),
        ] {
            let have = range(label, key);
            assert!(have.keys().all(|h| at.contains_key(h.as_str())), "{label} {key}: not a hand class");
            for h in &grid {
                let w = (want[h] * 1000.0).round() / 1000.0;
                assert!((have.get(h).copied().unwrap_or(0.0) - w).abs() < 1e-9, "{label} {key} {h}: pack {:?}, library {w}", have.get(h));
            }
        }
        for p in ["22", "33", "77", "88"] {
            assert_eq!((bb_call[p], bb_jam[p]), (0.0, 1.0), "{p}: the library's BB jams it");
        }
    }
}
