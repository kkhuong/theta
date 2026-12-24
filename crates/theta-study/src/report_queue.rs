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

use theta_runtime::control::{self, Control};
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
    result: Result<Value, theta_runtime::fault::Told>,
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

/// The queue has nothing running, nothing waiting and no worker (for tests and front ends that wait).
pub fn is_idle() -> bool {
    let q = queue().lock().unwrap();
    q.running.is_none() && q.waiting.is_empty() && !q.worker
}

/// The number of the report running now.
pub fn running_id() -> Option<u64> {
    queue().lock().unwrap().running.as_ref().map(|r| r.id)
}

/// Whether the queue knows the pace (seconds per flop) of any spot yet.
pub fn knows_paces() -> bool {
    !queue().lock().unwrap().paces.is_empty()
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
        _ if theta_runtime::cache::disabled_by_env() => None,
        _ => theta_runtime::cache::cache_dir().map(|d| d.join("report_queue.json")),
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
    let (spot, flops) = crate::postflop::report_plan(args)?;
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

pub fn duration(secs: f64) -> String {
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
    let menu = if args["standard_sizes"] == true || args["sizes"] == "standard" {
        " · standard sizes"
    } else if args["sizes"] == "gtow" {
        " · GTO Wizard sizes"
    } else {
        ""
    };
    format!("pot {} stack {} · {}{}", s["pot"], s["stack"], flops, menu)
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
        let result = control::under(control, || crate::host::call("postflop_report", &args)).map(|o| o.json);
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
        let result = result.map_err(theta_runtime::fault::Told::from);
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

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["action"],
        "properties": {
            "action": {"enum": ["add", "list", "remove", "stop", "result", "estimate"],
                       "description": "add: queue a report (args); list: the running, waiting and finished reports; remove: take a waiting report out (id); stop: stop the running report (the next one starts); result: a finished report, or the running one's progress (id); estimate: how long a report would take (args)."},
            "args": {"type": "object", "description": "add, estimate: postflop_report's arguments (spot, flops, sizes, standard_sizes, why, ...)."},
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

pub fn run(args: &Value) -> Result<Output, String> {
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
                        Ok(r) => (true, r["cancelled"] == true, r["flops"].as_array().map_or(0, |f| f.len()), json!({"error": null})),
                        Err(e) => (false, false, 0, e.json()),
                    };
                    let mut v = json!({"id": d.id, "label": d.label, "finished": d.finished, "seconds": d.seconds, "ok": ok, "stopped": cancelled, "flops": flops});
                    if let (Some(v), Value::Object(err)) = (v.as_object_mut(), err) {
                        v.extend(err);
                    }
                    v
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
                Err(e) => Err(format!("report {id} failed: {}", e.again())),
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

    #[test]
    fn durations() {
        assert_eq!(duration(30.0), "30 s");
        assert_eq!(duration(600.0), "10 min");
        assert_eq!(duration(7200.0), "2.0 h");
    }
}
