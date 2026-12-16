//! Watching and stopping an operation that takes long.
//!
//! [`call_with`] runs an operation like [`crate::call`], with a [`Control`]:
//! a flag that stops the sampling of a Monte Carlo calculation, and a
//! function that is told how far it is. A stopped operation returns what it
//! has, with `"cancelled": true`.
//!
//! [`start`] does the same on a thread of its own and hands out a number
//! under which [`status`] and [`cancel`] find the job; that is what a server
//! needs to show the progress of a calculation while it runs.

use crate::Output;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Called with the progress of the sampling: see [`progress_json`].
pub type ProgressFn = Arc<dyn Fn(&Value) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Control {
    /// Set it to stop the sampling at the next chunk of deals.
    pub cancel: Arc<AtomicBool>,
    pub progress: Option<ProgressFn>,
}

thread_local! {
    static CURRENT: RefCell<Option<Control>> = const { RefCell::new(None) };
}

struct Installed(Option<Control>);

impl Drop for Installed {
    fn drop(&mut self) {
        CURRENT.with(|c| *c.borrow_mut() = self.0.take());
    }
}

/// [`crate::call`] under a [`Control`]. `nash`, `load` and `subtree_from`
/// look at it while they build ([`building`]: a cancel is an error there) and
/// while they sample or iterate (a cancel returns what there is); so do the
/// walk of `estimate_only`, and `line_stats` and `bunching`, whose progress
/// carries what has been sampled so far as `partial` (the result in the making).
pub fn call_with(name: &str, args: &Value, control: Control) -> Result<Output, String> {
    let _restore = Installed(CURRENT.with(|c| c.borrow_mut().replace(control)));
    crate::call(name, args)
}

/// Runs `f` on this thread under a [`Control`], as [`call_with`] runs an operation.
pub(crate) fn under<R>(control: Control, f: impl FnOnce() -> R) -> R {
    let _restore = Installed(CURRENT.with(|c| c.borrow_mut().replace(control)));
    f()
}

/// The control of the operation running on this thread.
pub(crate) fn current() -> Option<Control> {
    CURRENT.with(|c| c.borrow().clone())
}

type ChunkHook = dyn FnMut(&theta_preflop::mc::McSolver);

thread_local! {
    static BETWEEN: std::cell::Cell<Option<*mut ChunkHook>> = const { std::cell::Cell::new(None) };
}

/// Runs `f` with `hook` called between two chunks of a Monte Carlo sampling ([`chunk_done`]):
/// a live session answers there those who want to see the hand while it is sampled.
pub(crate) fn between_chunks<R>(hook: &mut (dyn FnMut(&theta_preflop::mc::McSolver) + '_), f: impl FnOnce() -> R) -> R {
    struct Restore(Option<*mut ChunkHook>);
    impl Drop for Restore {
        fn drop(&mut self) {
            BETWEEN.with(|b| b.set(self.0));
        }
    }
    // SAFETY: the pointer is only used by `chunk_done` on this thread while `f` runs, and the
    // hook outlives that call.
    let hook: *mut ChunkHook = unsafe { std::mem::transmute::<*mut (dyn FnMut(&theta_preflop::mc::McSolver) + '_), *mut ChunkHook>(hook) };
    let _restore = Restore(BETWEEN.with(|b| b.replace(Some(hook))));
    f()
}

/// Called by the sampling after each chunk of deals; see [`between_chunks`].
pub(crate) fn chunk_done(solver: &theta_preflop::mc::McSolver) {
    // Taken out while it runs: a hook that samples does not call itself.
    if let Some(hook) = BETWEEN.with(|b| b.take()) {
        // SAFETY: see `between_chunks`.
        unsafe { (*hook)(solver) };
        BETWEEN.with(|b| b.set(Some(hook)));
    }
}

/// What an operation does before it has anything to show: it builds a tree
/// (`"tree"`), the equity tables of the enumerated engine (`"equities"`), or
/// reads a saved hand and its tables (`"loading"`). While the value returned
/// lives, or until [`building_done`], the control of this thread reaches that
/// work (`theta_preflop::interrupt`; a Future Game Simulation looks at it too):
/// its phases are reported as progress `{"phase", "status", "building": true}`
/// (with the counters of a sampling at 0), and a cancel ends the operation
/// with the error [`theta_preflop::interrupt::STOPPED`], since there is no result
/// yet to return.
pub(crate) fn building() -> Building {
    let Some(control) = current() else { return Building(None) };
    let started = std::time::Instant::now();
    let progress = control.progress.clone();
    let phase: Option<theta_preflop::interrupt::PhaseFn> = progress.map(|progress| {
        Arc::new(move |name: &'static str| {
            let status = match name {
                "tree" => "Building the tree",
                "equities" => "Calculating the equity tables",
                "loading" => "Loading",
                "results" => "Preparing the results",
                other => other,
            };
            progress(&json!({
                "phase": name, "status": status, "building": true, "deals": 0, "total": 0, "fraction": 0.0,
                "elapsed_ms": started.elapsed().as_millis() as u64, "deals_per_second": 0.0, "done": false, "cancelled": false,
            }));
        }) as theta_preflop::interrupt::PhaseFn
    });
    let watch = theta_preflop::interrupt::Watch { stop: control.cancel.clone(), phase };
    Building(Some(theta_preflop::interrupt::set(Some(watch))))
}

/// [`building`] for the making of the result of an operation that calculated
/// nothing: a hand that was only built or loaded takes its time to show (the
/// EVs of every decision), and giving that up loses nothing. Phase `"results"`.
pub(crate) fn results() -> Building {
    let watch = building();
    // A cancel that came before is found by the first check of the work itself.
    let _ = theta_preflop::interrupt::phase("results");
    watch
}

/// Holds the watch that was there before [`building`], and puts it back.
pub(crate) struct Building(Option<Option<theta_preflop::interrupt::Watch>>);

impl Drop for Building {
    fn drop(&mut self) {
        if let Some(before) = self.0.take() {
            theta_preflop::interrupt::set(before);
        }
    }
}

/// The building is over and something can be shown from here on: a cancel
/// now stops the sampling, which returns what it has.
pub(crate) fn building_done() {
    theta_preflop::interrupt::set(None);
}

/// A [`theta_preflop::mc::Progress`] as the progress function receives it.
/// `phase` is `"tree"` for the sampling of the whole tree and `"branch"`
/// for that below one decision (`solve_branch`).
pub(crate) fn progress_json(p: &theta_preflop::mc::Progress, phase: &str) -> Value {
    json!({
        "phase": phase,
        "deals": p.deals,
        "total": p.total,
        "elapsed_ms": p.elapsed_ms,
        "deals_per_second": p.deals_per_second,
        "fraction": p.fraction,
        "ci": p.ci,
        "target_ci": p.target_ci,
        "time_left_ms": p.time_left_ms,
        "eta": p.eta,
        "status": p.status,
        "done": p.done,
        "cancelled": p.cancelled,
    })
}

struct Job {
    operation: String,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Value>>>,
    /// What the operation returned, once it has.
    outcome: Arc<Mutex<Option<Result<Output, String>>>>,
}

fn jobs() -> &'static Mutex<HashMap<u64, Job>> {
    static JOBS: OnceLock<Mutex<HashMap<u64, Job>>> = OnceLock::new();
    JOBS.get_or_init(Default::default)
}

/// Starts an operation on a thread of its own and returns the job's number.
pub fn start(name: &str, args: Value) -> Result<u64, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    if !crate::operations().iter().any(|op| op.name == name) {
        return Err(format!("unknown operation \"{name}\""));
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let job =
        Job { operation: name.to_string(), cancel: Arc::default(), progress: Arc::default(), outcome: Arc::default() };
    let (cancel, progress, outcome) = (job.cancel.clone(), job.progress.clone(), job.outcome.clone());
    jobs().lock().unwrap().insert(id, job);
    let name = name.to_string();
    let spawned = std::thread::Builder::new().name(format!("theta-job-{id}")).spawn(move || {
        let control =
            Control { cancel, progress: Some(Arc::new(move |p: &Value| *progress.lock().unwrap() = Some(p.clone()))) };
        let run = std::panic::AssertUnwindSafe(|| call_with(&name, &args, control));
        let result = std::panic::catch_unwind(run).unwrap_or_else(|panic| {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("no message");
            Err(format!("internal error in \"{name}\": {detail}"))
        });
        *outcome.lock().unwrap() = Some(result);
    });
    if let Err(e) = spawned {
        jobs().lock().unwrap().remove(&id);
        return Err(format!("cannot start a thread: {e}"));
    }
    Ok(id)
}

/// Where a job stands: `{"job", "operation", "state": "running" | "done" |
/// "failed", "progress": the latest progress or null}`, and once it is
/// over `"result"` and `"text"`, or `"error"`. `None` for an unknown number.
/// A job that was cancelled ends as `"done"`, with `"cancelled": true` in
/// its result.
pub fn status(id: u64) -> Option<Value> {
    let jobs = jobs().lock().unwrap();
    let job = jobs.get(&id)?;
    let mut value = json!({
        "job": id,
        "operation": job.operation,
        "state": "running",
        "progress": job.progress.lock().unwrap().clone(),
    });
    match &*job.outcome.lock().unwrap() {
        None => {}
        Some(Ok(output)) => {
            value["state"] = json!("done");
            value["result"] = output.json.clone();
            value["text"] = json!(output.text);
        }
        Some(Err(message)) => {
            value["state"] = json!("failed");
            value["error"] = json!(message);
        }
    }
    Some(value)
}

/// Asks a running job to stop; false for an unknown number.
pub fn cancel(id: u64) -> bool {
    match jobs().lock().unwrap().get(&id) {
        Some(job) => {
            job.cancel.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

/// Forgets a job that is over, with its result; a running one is only
/// asked to stop. False for an unknown number.
pub fn forget(id: u64) -> bool {
    let mut jobs = jobs().lock().unwrap();
    let Some(job) = jobs.get(&id) else { return false };
    if job.outcome.lock().unwrap().is_none() {
        job.cancel.store(true, Ordering::Relaxed);
    } else {
        jobs.remove(&id);
    }
    true
}
