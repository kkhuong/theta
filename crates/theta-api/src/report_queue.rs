//! `report_queue`: flop reports one at a time, with a queue and a time estimate.
//!
//! - One report runs at a time. `add` puts a report (`postflop_report`'s arguments) at the end
//!   of the queue; it starts by itself when the ones before it are done. `remove` takes a
//!   waiting report out; `stop` stops the running report only (its flops so far are kept as a
//!   stopped report) and the next one then starts.
//! - `list` shows the running report with its progress, the waiting ones and the finished ones
//!   (newest first, the last 20); `result` returns a finished report (or the running one's
//!   progress with the flops done so far).
//! - `estimate` says how long a report will take: the pace (seconds per flop) of the newest
//!   report of the same spot times the flops asked for ("about"), else the pace of the newest
//!   report of any spot ("roughly"), else nothing. Reports answered from the cache do not count.
//!
//! The waiting reports and the paces are kept in `report_queue.json` in the solve cache's
//! directory (`THETA_REPORT_QUEUE`: another file, `off`: memory only; off when `THETA_CACHE` is
//! off), so a restart picks the queue up where it was.
//!
//! The behaviour (queue, "Takes about" / "Takes roughly") follows GTOpen's reports
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0, docs/using_gtopen.md); this is theta's own code.

use crate::control::{self, Control};
use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const DONE_KEPT: usize = 20;
const PACES_KEPT: usize = 50;

struct Item {
    id: u64,
    label: String,
    args: Value,
    added: f64,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Value>>,
    started: Option<f64>,
}

struct Done {
    id: u64,
    label: String,
    args: Value,
    finished: f64,
    seconds: f64,
    result: Result<Value, String>,
}

#[derive(Default)]
struct Queue {
    running: Option<Item>,
    waiting: VecDeque<Item>,
    done: VecDeque<Done>,
    /// (spot key, seconds per flop, flops, when), newest last.
    paces: Vec<(String, f64, usize, f64)>,
    next_id: u64,
    worker: bool,
    loaded: bool,
}

fn queue() -> &'static Mutex<Queue> {
    static Q: OnceLock<Mutex<Queue>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(Queue { next_id: 1, ..Default::default() }))
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn store_path() -> Option<std::path::PathBuf> {
    match std::env::var("THETA_REPORT_QUEUE") {
        Ok(v) if v.eq_ignore_ascii_case("off") => None,
        Ok(v) if !v.trim().is_empty() => Some(v.into()),
        _ if crate::cache::disabled_by_env() => None,
        _ => crate::cache::default_dir().map(|d| d.join("report_queue.json")),
    }
}

fn save(q: &Queue) {
    let Some(path) = store_path() else { return };
    let waiting: Vec<Value> = q.running.iter().chain(q.waiting.iter()).map(|i| json!({"label": i.label, "args": i.args, "added": i.added})).collect();
    let paces: Vec<Value> = q.paces.iter().map(|(k, s, n, t)| json!({"spot": k, "seconds_per_flop": s, "flops": n, "at": t})).collect();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(&json!({"waiting": waiting, "paces": paces})).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Reads the file once per process: its waiting reports go back in the queue.
fn load(q: &mut Queue) {
    if q.loaded {
        return;
    }
    q.loaded = true;
    let Some(v) = store_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
    for p in v["paces"].as_array().into_iter().flatten() {
        if let (Some(k), Some(s), Some(n)) = (p["spot"].as_str(), p["seconds_per_flop"].as_f64(), p["flops"].as_u64()) {
            q.paces.push((k.to_string(), s, n as usize, p["at"].as_f64().unwrap_or(0.0)));
        }
    }
    for w in v["waiting"].as_array().into_iter().flatten() {
        let id = q.next_id;
        q.next_id += 1;
        q.waiting.push_back(Item {
            id,
            label: w["label"].as_str().unwrap_or("report").to_string(),
            args: w["args"].clone(),
            added: w["added"].as_f64().unwrap_or(0.0),
            cancel: Arc::default(),
            progress: Arc::default(),
            started: None,
        });
    }
}

fn spot_key(args: &Value) -> Result<(String, usize), String> {
    let (spot, flops) = crate::postflop_study::report_plan(args)?;
    Ok((serde_json::to_string(&spot).unwrap_or_default(), flops))
}

/// "Takes about" (same spot) / "Takes roughly" (any spot) / nothing, for a report's arguments.
fn estimate_for(q: &Queue, args: &Value) -> Result<Value, String> {
    let (key, flops) = spot_key(args)?;
    let same = q.paces.iter().rev().find(|p| p.0 == key);
    let (kind, pace) = match (same, q.paces.last()) {
        (Some(p), _) => ("about", p),
        (None, Some(p)) => ("roughly", p),
        (None, None) => return Ok(json!({"kind": null, "flops": flops, "seconds": null, "text": null})),
    };
    let secs = pace.1 * flops as f64;
    let text = format!("Takes {kind} {}", duration(secs));
    Ok(json!({"kind": kind, "flops": flops, "seconds": secs, "seconds_per_flop": pace.1, "from_flops": pace.2, "text": text}))
}

pub(crate) fn duration(secs: f64) -> String {
    if secs < 90.0 {
        format!("{:.0} s", secs.max(1.0))
    } else if secs < 5400.0 {
        format!("{:.0} min", secs / 60.0)
    } else {
        format!("{:.1} h", secs / 3600.0)
    }
}

fn label_of(args: &Value) -> String {
    let s = &args["spot"];
    let flops = match &args["flops"] {
        Value::String(x) => x.clone(),
        Value::Array(a) => format!("{} flops", a.len()),
        _ => "flops44".into(),
    };
    format!("pot {} stack {} · {}{}", s["pot"], s["stack"], flops, if args["standard_sizes"] == true { " · standard sizes" } else { "" })
}

/// Starts the worker if it is not running. Called with the lock held.
fn kick(q: &mut Queue) {
    if q.worker || q.waiting.is_empty() {
        return;
    }
    q.worker = true;
    std::thread::Builder::new()
        .name("theta-report-queue".into())
        .spawn(worker)
        .expect("a thread for the report queue");
}

fn worker() {
    loop {
        let (args, cancel, progress, started) = {
            let mut q = queue().lock().unwrap();
            let Some(mut item) = q.waiting.pop_front() else {
                q.worker = false;
                return;
            };
            let t = now();
            item.started = Some(t);
            let out = (item.args.clone(), item.cancel.clone(), item.progress.clone(), t);
            q.running = Some(item);
            save(&q);
            out
        };
        let p = progress.clone();
        let control = Control {
            cancel: cancel.clone(),
            progress: Some(Arc::new(move |v: &Value| {
                *p.lock().unwrap() = v.clone();
            })),
        };
        let t0 = std::time::Instant::now();
        let result = control::under(control, || crate::call("postflop_report", &args)).map(|o| o.json);
        let seconds = t0.elapsed().as_secs_f64();
        let mut q = queue().lock().unwrap();
        let item = q.running.take().expect("the running report");
        if let Ok(r) = &result {
            let solved = r["flops"].as_array().map_or(0, |f| f.len());
            if r["cached"] != true && solved > 0 {
                if let Ok((key, _)) = spot_key(&args) {
                    q.paces.push((key, seconds / solved as f64, solved, now()));
                    let n = q.paces.len();
                    if n > PACES_KEPT {
                        q.paces.drain(..n - PACES_KEPT);
                    }
                }
            }
        }
        let _ = started;
        q.done.push_front(Done { id: item.id, label: item.label, args: item.args, finished: now(), seconds, result });
        q.done.truncate(DONE_KEPT);
        save(&q);
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    action: String,
    #[serde(default)]
    args: Option<Value>,
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    label: Option<String>,
    /// `result`: leave out the per-flop rows (the summary only).
    #[serde(default)]
    summary: bool,
}

pub(crate) fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["action"],
        "properties": {
            "action": {"enum": ["add", "list", "remove", "stop", "result", "estimate"],
                       "description": "add: queue a report (args); list: the running, waiting and finished reports; remove: take a waiting report out (id); stop: stop the running report (the next one starts); result: a finished report, or the running one's progress (id); estimate: how long a report would take (args)."},
            "args": {"type": "object", "description": "add, estimate: postflop_report's arguments (spot, flops, standard_sizes, why, ...)."},
            "id": {"type": "integer", "description": "remove, result: the report's number (from add or list)."},
            "label": {"type": "string", "description": "add: a name for the list (default: pot, stack and flops)."},
            "summary": {"type": "boolean", "default": false, "description": "result: leave out the per-flop rows."},
        }
    })
}

fn item_json(i: &Item, with_progress: bool) -> Value {
    let mut v = json!({"id": i.id, "label": i.label, "added": i.added, "started": i.started, "stopping": i.cancel.load(Ordering::Relaxed)});
    if with_progress {
        let mut p = i.progress.lock().unwrap().clone();
        if let Some(m) = p.as_object_mut() {
            m.remove("partial");
        }
        v["progress"] = p;
    }
    v
}

pub(crate) fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    let mut q = queue().lock().unwrap();
    load(&mut q);
    match a.action.as_str() {
        "add" => {
            let args = a.args.ok_or("add: give args (postflop_report's arguments)")?;
            if args.get("estimate_only").is_some_and(|x| x == true) {
                return Err("add: a queued report solves; ask estimate for the time".into());
            }
            spot_key(&args)?;
            let estimate = estimate_for(&q, &args)?;
            let id = q.next_id;
            q.next_id += 1;
            let label = a.label.unwrap_or_else(|| label_of(&args));
            q.waiting.push_back(Item { id, label: label.clone(), args, added: now(), cancel: Arc::default(), progress: Arc::default(), started: None });
            let ahead = q.waiting.len() - 1 + usize::from(q.running.is_some());
            save(&q);
            kick(&mut q);
            let text = format!("Report {id} queued ({label}); {ahead} ahead of it{}", estimate["text"].as_str().map(|t| format!("; {t}")).unwrap_or_default());
            Ok(Output { json: json!({"id": id, "label": label, "ahead": ahead, "estimate": estimate}), text })
        }
        "list" => {
            let running = q.running.as_ref().map(|i| item_json(i, true));
            let waiting: Vec<Value> = q.waiting.iter().map(|i| item_json(i, false)).collect();
            let done: Vec<Value> = q
                .done
                .iter()
                .map(|d| {
                    let (ok, cancelled, flops, err) = match &d.result {
                        Ok(r) => (true, r["cancelled"] == true, r["flops"].as_array().map_or(0, |f| f.len()), Value::Null),
                        Err(e) => (false, false, 0, json!(e)),
                    };
                    json!({"id": d.id, "label": d.label, "finished": d.finished, "seconds": d.seconds, "ok": ok, "stopped": cancelled, "flops": flops, "error": err})
                })
                .collect();
            let mut text = String::new();
            if let Some(r) = &running {
                text.push_str(&format!("running: {} {}\n", r["id"], r["label"].as_str().unwrap_or("")));
            }
            for w in &waiting {
                text.push_str(&format!("waiting: {} {}\n", w["id"], w["label"].as_str().unwrap_or("")));
            }
            for d in &done {
                text.push_str(&format!("done:    {} {} ({:.0} s{})\n", d["id"], d["label"].as_str().unwrap_or(""), d["seconds"].as_f64().unwrap_or(0.0), if d["stopped"] == true { ", stopped" } else { "" }));
            }
            Ok(Output { json: json!({"running": running, "waiting": waiting, "done": done, "paces": q.paces.len()}), text: if text.is_empty() { "The queue is empty.".into() } else { text.trim_end().into() } })
        }
        "remove" => {
            let id = a.id.ok_or("remove: give id")?;
            if q.running.as_ref().is_some_and(|r| r.id == id) {
                return Err(format!("report {id} is running: stop stops it"));
            }
            let before = q.waiting.len();
            q.waiting.retain(|i| i.id != id);
            if q.waiting.len() == before {
                return Err(format!("no waiting report {id}"));
            }
            save(&q);
            Ok(Output { json: json!({"removed": id, "waiting": q.waiting.len()}), text: format!("Report {id} taken out of the queue") })
        }
        "stop" => match &q.running {
            Some(r) => {
                r.cancel.store(true, Ordering::Relaxed);
                let next = q.waiting.front().map(|i| i.id);
                Ok(Output { json: json!({"stopped": r.id, "next": next}), text: format!("Stopping report {}{}", r.id, next.map(|n| format!("; report {n} starts next")).unwrap_or_default()) })
            }
            None => Ok(Output { json: json!({"stopped": null}), text: "No report is running".into() }),
        },
        "result" => {
            let id = a.id.ok_or("result: give id")?;
            if let Some(r) = q.running.as_ref().filter(|r| r.id == id) {
                let p = r.progress.lock().unwrap().clone();
                return Ok(Output { json: json!({"id": id, "running": true, "progress": p}), text: format!("Report {id} is running") });
            }
            if q.waiting.iter().any(|i| i.id == id) {
                return Ok(Output { json: json!({"id": id, "waiting": true}), text: format!("Report {id} is waiting") });
            }
            let d = q.done.iter().find(|d| d.id == id).ok_or_else(|| format!("no report {id} (the last {DONE_KEPT} finished ones are kept)"))?;
            match &d.result {
                Ok(r) => {
                    let mut r = r.clone();
                    if a.summary {
                        r.as_object_mut().map(|m| m.remove("flops"));
                    }
                    r["id"] = json!(id);
                    r["label"] = json!(d.label);
                    r["args"] = d.args.clone();
                    let text = crate::report_summary::text(&r["in_short"]);
                    Ok(Output { json: r, text })
                }
                Err(e) => Err(format!("report {id} failed: {e}")),
            }
        }
        "estimate" => {
            let args = a.args.ok_or("estimate: give args (postflop_report's arguments)")?;
            let e = estimate_for(&q, &args)?;
            let text = e["text"].as_str().map(str::to_string).unwrap_or_else(|| "No estimate before the first report".into());
            Ok(Output { json: e, text })
        }
        other => Err(format!("action: add, list, remove, stop, result or estimate, not \"{other}\"")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot() -> Value {
        json!({"pot": 10, "stack": 20, "oop_range": "AA,KK,QQ,AK,72o", "ip_range": "AA,KK,QQ,AK,JTs", "accuracy": 20, "max_iterations": 10})
    }

    fn wait_idle() {
        for _ in 0..600 {
            {
                let q = queue().lock().unwrap();
                if q.running.is_none() && q.waiting.is_empty() && !q.worker {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the queue did not finish");
    }

    #[test]
    fn one_at_a_time_remove_stop_and_estimate() {
        // In memory only: the tests run with THETA_CACHE off (.cargo/config.toml).
        let call = |v: Value| run(&v).map(|o| o.json);
        let estimate = |flops: Value, standard: bool| call(json!({"action": "estimate", "args": {"spot": spot(), "flops": flops, "standard_sizes": standard}})).unwrap();
        // Nothing before the first report.
        {
            let q = queue().lock().unwrap();
            assert!(q.paces.is_empty());
        }
        assert!(estimate(json!(["Kh7d2c"]), false)["kind"].is_null());

        // Three reports: the first runs, the other two wait; the third is taken out.
        let a = call(json!({"action": "add", "args": {"spot": spot(), "flops": ["Kh7d2c", "9c8c7c"], "refresh": true}})).unwrap();
        let b = call(json!({"action": "add", "args": {"spot": spot(), "flops": ["AsKd3c"], "refresh": true}})).unwrap();
        let c = call(json!({"action": "add", "args": {"spot": spot(), "flops": ["Qs8d3c"], "refresh": true}})).unwrap();
        assert_eq!(b["ahead"].as_u64().unwrap(), 1, "{b}");
        let l = call(json!({"action": "list"})).unwrap();
        let in_queue = l["waiting"].as_array().unwrap().len() + usize::from(!l["running"].is_null());
        assert!(in_queue >= 2, "{l}");
        call(json!({"action": "remove", "id": c["id"]})).unwrap();
        assert!(call(json!({"action": "remove", "id": c["id"]})).is_err(), "removed twice");
        wait_idle();
        let l = call(json!({"action": "list"})).unwrap();
        let done = l["done"].as_array().unwrap();
        assert!(done.iter().any(|d| d["id"] == a["id"] && d["ok"] == true && d["flops"] == 2), "{l}");
        assert!(done.iter().any(|d| d["id"] == b["id"] && d["ok"] == true), "{l}");
        assert!(!done.iter().any(|d| d["id"] == c["id"]), "the removed report never ran");
        // a finished before b started: one at a time.
        let fin = |id: &Value| done.iter().find(|d| d["id"] == *id).unwrap()["finished"].as_f64().unwrap();
        assert!(fin(&a["id"]) <= fin(&b["id"]));
        let r = call(json!({"action": "result", "id": a["id"]})).unwrap();
        assert_eq!(r["flops"].as_array().unwrap().len(), 2);
        assert!(r["in_short"]["oop"]["lines"].as_array().is_some_and(|l| !l.is_empty()), "{}", r["in_short"]);

        // Same spot: "about" its pace times the flops; another spot (standard sizes): "roughly".
        let same = estimate(json!(["Kh7d2c", "9c8c7c", "AsKd3c", "Qs8d3c"]), false);
        assert_eq!(same["kind"], "about", "{same}");
        assert!((same["seconds"].as_f64().unwrap() - 4.0 * same["seconds_per_flop"].as_f64().unwrap()).abs() < 1e-9);
        assert_eq!(estimate(json!(["Kh7d2c"]), true)["kind"], "roughly");

        // STOP stops only the running report; the next one starts and finishes.
        // Small in memory (one size a street, no raises) but asked for a tiny exploitability: it runs until stopped.
        let slow = json!({"spot": {"pot": 10, "stack": 100, "oop_range": "22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+", "ip_range": "22+,A2s+,K9s+,Q9s+,J9s+,T9s,ATo+,KJo+", "accuracy": 0.0001, "max_iterations": 1000000, "threads": 2,
                          "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "75", "raise": ""}, "river": {"bet": "75", "raise": ""}}},
                          "flops": ["Kh7d2c", "9c8c7c", "AsKd3c"], "refresh": true});
        let s1 = call(json!({"action": "add", "args": slow})).unwrap();
        let s2 = call(json!({"action": "add", "args": {"spot": spot(), "flops": ["Jh5d2c"], "refresh": true}})).unwrap();
        for _ in 0..200 {
            if queue().lock().unwrap().running.as_ref().is_some_and(|r| r.id == s1["id"].as_u64().unwrap()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let st = call(json!({"action": "stop"})).unwrap();
        assert_eq!(st["stopped"], s1["id"], "{}", call(json!({"action": "list"})).unwrap());
        assert_eq!(st["next"], s2["id"]);
        wait_idle();
        let l = call(json!({"action": "list"})).unwrap();
        let done = l["done"].as_array().unwrap();
        let d1 = done.iter().find(|d| d["id"] == s1["id"]).unwrap();
        assert_eq!(d1["stopped"], true, "{d1}");
        let d2 = done.iter().find(|d| d["id"] == s2["id"]).unwrap();
        assert_eq!((d2["ok"].clone(), d2["stopped"].clone()), (json!(true), json!(false)), "{d2}");
        assert!(call(json!({"action": "nope"})).is_err());
    }

    #[test]
    fn durations() {
        assert_eq!(duration(30.0), "30 s");
        assert_eq!(duration(600.0), "10 min");
        assert_eq!(duration(7200.0), "2.0 h");
    }
}
