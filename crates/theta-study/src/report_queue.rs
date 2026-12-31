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
use serde::{de::IgnoredAny, Deserialize, Serialize};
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
    /// Newest last.
    paces: Vec<Pace>,
    next_id: u64,
    worker: bool,
    loaded: bool,
}

/// How fast the flops of a report were solved.
#[derive(Serialize, Deserialize, Clone)]
struct Pace {
    /// [`spot_key`].
    spot: String,
    seconds_per_flop: f64,
    flops: usize,
    #[serde(default)]
    at: f64,
}

/// The queue's file.
#[derive(Serialize, Deserialize)]
struct Stored {
    waiting: Vec<Waiting>,
    paces: Vec<Pace>,
}

#[derive(Serialize, Deserialize)]
struct Waiting {
    label: String,
    args: Value,
    #[serde(default)]
    added: f64,
}

/// What the queue reads of a report's answer.
#[derive(Deserialize, Default)]
struct Finished {
    #[serde(default)]
    flops: Vec<IgnoredAny>,
    #[serde(default)]
    cached: bool,
    #[serde(default)]
    cancelled: bool,
    in_short: Option<crate::report_summary::InShort>,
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
    match theta_runtime::environment::REPORT_QUEUE.get() {
        Some(theta_runtime::environment::ReportQueue::Off) => None,
        Some(theta_runtime::environment::ReportQueue::At(file)) => Some(file),
        None if theta_runtime::cache::disabled_by_env() => None,
        None => theta_runtime::cache::cache_dir().map(|d| d.join("report_queue.json")),
    }
}

fn save(q: &Queue) {
    let Some(path) = store_path() else { return };
    let waiting = q.running.iter().chain(&q.waiting).map(|i| Waiting { label: i.label.clone(), args: i.args.clone(), added: i.added }).collect();
    let stored = Stored { waiting, paces: q.paces.clone() };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = theta_runtime::files::write_whole(&path, serde_json::to_vec_pretty(&stored).unwrap_or_default());
}

/// Reads the file once per process: its waiting reports go back in the queue.
fn load(q: &mut Queue) {
    if q.loaded {
        return;
    }
    q.loaded = true;
    let Some((path, bytes)) = store_path().and_then(|p| std::fs::read(&p).ok().map(|b| (p, b))) else { return };
    let stored: Stored = match serde_json::from_slice(&bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("theta: the report queue starts empty, {} cannot be read: {e}", path.display());
            return;
        }
    };
    q.paces = stored.paces;
    for Waiting { label, args, added } in stored.waiting {
        let id = q.next_id;
        q.next_id += 1;
        q.waiting.push_back(Item {
            id,
            label,
            args,
            added,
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

/// How long a report would take: null where nothing was solved yet.
#[derive(Serialize)]
struct Estimate {
    kind: Option<&'static str>,
    flops: usize,
    seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seconds_per_flop: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    from_flops: Option<usize>,
    text: Option<String>,
}

/// "Takes about" (same spot) / "Takes roughly" (any spot) / nothing, for a report's arguments.
fn estimate_for(q: &Queue, args: &Value) -> Result<Estimate, String> {
    let (key, flops) = spot_key(args)?;
    let same = q.paces.iter().rev().find(|p| p.spot == key);
    let (kind, pace) = match (same, q.paces.last()) {
        (Some(p), _) => ("about", p),
        (None, Some(p)) => ("roughly", p),
        (None, None) => return Ok(Estimate { kind: None, flops, seconds: None, seconds_per_flop: None, from_flops: None, text: None }),
    };
    let secs = pace.seconds_per_flop * flops as f64;
    let text = Some(format!("Takes {kind} {}", duration(secs)));
    Ok(Estimate { kind: Some(kind), flops, seconds: Some(secs), seconds_per_flop: Some(pace.seconds_per_flop), from_flops: Some(pace.flops), text })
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

/// A name for the list, of a report's arguments ([`spot_key`] has read them all).
fn label_of(args: &Value) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Report {
        spot: Amounts,
        flops: Option<Value>,
        standard_sizes: Option<bool>,
        sizes: Option<String>,
    }
    /// (As they were typed.)
    #[derive(Deserialize)]
    struct Amounts {
        #[serde(default)]
        pot: Value,
        #[serde(default)]
        stack: Value,
    }
    let Report { spot: Amounts { pot, stack }, flops, standard_sizes, sizes } = crate::parse(args)?;
    let flops = match flops {
        Some(Value::String(x)) => x,
        Some(Value::Array(a)) => format!("{} flops", a.len()),
        _ => "flops44".into(),
    };
    let menu = match sizes.as_deref() {
        _ if standard_sizes == Some(true) => " · standard sizes",
        Some("standard") => " · standard sizes",
        Some("gtow") => " · GTO Wizard sizes",
        _ => "",
    };
    Ok(format!("pot {pot} stack {stack} · {flops}{menu}"))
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
            let Finished { flops, cached, .. } = Finished::deserialize(r).unwrap_or_default();
            if !cached && !flops.is_empty() {
                if let Ok((spot, _)) = spot_key(&args) {
                    q.paces.push(Pace { spot, seconds_per_flop: seconds / flops.len() as f64, flops: flops.len(), at: now() });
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
            #[derive(Deserialize)]
            struct Only {
                estimate_only: Option<bool>,
            }
            if crate::parse::<Only>(&args)?.estimate_only == Some(true) {
                return Err("add: a queued report solves; ask estimate for the time".into());
            }
            spot_key(&args)?;
            let estimate = estimate_for(&q, &args)?;
            let id = q.next_id;
            q.next_id += 1;
            let label = a.label.map_or_else(|| label_of(&args), Ok)?;
            q.waiting.push_back(Item { id, label: label.clone(), args, added: now(), cancel: Arc::default(), progress: Arc::default(), started: None });
            let ahead = q.waiting.len() - 1 + usize::from(q.running.is_some());
            save(&q);
            kick(&mut q);
            let text = format!("Report {id} queued ({label}); {ahead} ahead of it{}", estimate.text.as_ref().map(|t| format!("; {t}")).unwrap_or_default());
            Ok(Output { json: json!({"id": id, "label": label, "ahead": ahead, "estimate": estimate}), text })
        }
        "list" => {
            let running = q.running.as_ref().map(|i| item_json(i, true));
            let waiting: Vec<Value> = q.waiting.iter().map(|i| item_json(i, false)).collect();
            let mut text = String::new();
            q.running.iter().for_each(|i| text.push_str(&format!("running: {} {}\n", i.id, i.label)));
            q.waiting.iter().for_each(|i| text.push_str(&format!("waiting: {} {}\n", i.id, i.label)));
            let done: Vec<Value> = q
                .done
                .iter()
                .map(|d| {
                    let (ok, cancelled, flops, err) = match &d.result {
                        Ok(r) => {
                            let r = Finished::deserialize(r).unwrap_or_default();
                            (true, r.cancelled, r.flops.len(), json!({"error": null}))
                        }
                        Err(e) => (false, false, 0, e.json()),
                    };
                    let mut v = json!({"id": d.id, "label": d.label, "finished": d.finished, "seconds": d.seconds, "ok": ok, "stopped": cancelled, "flops": flops});
                    text.push_str(&format!("done:    {} {} ({:.0} s{})\n", d.id, d.label, d.seconds, if cancelled { ", stopped" } else { "" }));
                    if let (Some(v), Value::Object(err)) = (v.as_object_mut(), err) {
                        v.extend(err);
                    }
                    v
                })
                .collect();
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
                    let text = Finished::deserialize(&r).ok().and_then(|r| r.in_short).map(|s| s.text()).unwrap_or_default();
                    Ok(Output { json: r, text })
                }
                Err(e) => Err(format!("report {id} failed: {}", e.again())),
            }
        }
        "estimate" => {
            let args = a.args.ok_or("estimate: give args (postflop_report's arguments)")?;
            let e = estimate_for(&q, &args)?;
            let text = e.text.clone().unwrap_or_else(|| "No estimate before the first report".into());
            Ok(Output { json: json!(e), text })
        }
        other => Err(format!("action: add, list, remove, stop, result or estimate, not \"{other}\"")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file is read by the names it is written by; one misspelled is refused, not a report without arguments.
    #[test]
    fn the_file_reads_back_and_a_wrong_name_is_refused() {
        let stored = Stored {
            waiting: vec![Waiting { label: "a".into(), args: json!({"spot": {"pot": 5}}), added: 1.5 }],
            paces: vec![Pace { spot: "s".into(), seconds_per_flop: 2.0, flops: 44, at: 3.0 }],
        };
        let said = json!(stored);
        assert_eq!(json!(Stored::deserialize(&said).unwrap()), said);
        for (list, name) in [("waiting", "args"), ("paces", "seconds_per_flop")] {
            let mut wrong = said.clone();
            let entry = wrong[list][0].as_object_mut().unwrap();
            let v = entry.remove(name).unwrap();
            entry.insert(format!("{name}x"), v);
            assert!(Stored::deserialize(&wrong).is_err_and(|e| e.to_string().contains(name)), "{name}");
        }
    }

    #[test]
    fn durations() {
        assert_eq!(duration(30.0), "30 s");
        assert_eq!(duration(600.0), "10 min");
        assert_eq!(duration(7200.0), "2.0 h");
    }
}
