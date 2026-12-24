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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use theta_runtime::registry::{self, Limits, Registry};

/// The control of a running operation (a cancel flag and a progress function; see [`progress_json`]) lives in
/// theta-runtime since refactor phase 4, so that the services (theta-study, theta-play) see it without the API.
pub use theta_runtime::control::{current, under, Control, ProgressFn};
// The build hooks (refactor phase 6: theta-runtime's, so that the postflop sessions in theta-study use them too).
pub(crate) use theta_runtime::control::{building, building_done, results};

/// [`crate::call`] under a [`Control`]. `nash`, `load` and `subtree_from`
/// look at it while they build ([`building`]: a cancel is an error there) and
/// while they sample or iterate (a cancel returns what there is); so do the
/// walk of `estimate_only`, and `line_stats` and `bunching`, whose progress
/// carries what has been sampled so far as `partial` (the result in the making).
pub fn call_with(name: &str, args: &Value, control: Control) -> Result<Output, String> {
    under(control, || crate::call(name, args))
}

thread_local! {
    static BETWEEN: theta_runtime::scoped::ScopedHook<theta_preflop::mc::McSolver> =
        const { theta_runtime::scoped::ScopedHook::new() };
}

/// Runs `f` with `hook` called between two chunks of a Monte Carlo sampling ([`chunk_done`]):
/// a live session answers there those who want to see the hand while it is sampled.
pub(crate) fn between_chunks<R>(hook: &mut (dyn FnMut(&theta_preflop::mc::McSolver) + '_), f: impl FnOnce() -> R) -> R {
    BETWEEN.with(|slot| slot.during(hook, f))
}

/// Called by the sampling after each chunk of deals; see [`between_chunks`]. While the hook runs
/// it is out of its slot: a hook that samples does not call itself.
pub(crate) fn chunk_done(solver: &theta_preflop::mc::McSolver) {
    BETWEEN.with(|slot| slot.call(solver));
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

#[derive(Clone)]
struct Job {
    operation: String,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Value>>>,
    /// What the operation returned, once it has.
    outcome: Arc<Mutex<Option<Result<Output, Failure>>>>,
}

/// Why a job failed: the error's text with what it means to a person (theta-runtime `fault`), joined when it fails. A job is
/// read again much later, when other errors with the same text may have been made and the faults kept then are gone.
struct Failure(Value);

impl From<String> for Failure {
    fn from(message: String) -> Failure {
        let mut said = json!({"error": message});
        theta_runtime::fault::annotate(&mut said);
        Failure(said)
    }
}

type Jobs = Registry<u64, Job>;

/// The jobs (the resource manager's registry `api.jobs`). A job that is over and nobody asked about
/// ([`status`]) for `THETA_JOBS_KEEP_S` seconds (default 3,600) is forgotten with its result; a running one
/// stays.
fn jobs() -> &'static Jobs {
    static JOBS: OnceLock<&'static Jobs> = OnceLock::new();
    JOBS.get_or_init(|| {
        let keep = std::time::Duration::from_secs(registry::setting("JOBS_KEEP_S", 3600));
        Registry::new("api.jobs", Limits { idle: Some(keep), ..Default::default() })
            .in_use(|job: &Job| job.outcome.lock().unwrap().is_none())
            .global()
    })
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
    jobs().insert(id, job, 0);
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
        *outcome.lock().unwrap() = Some(result.map_err(Failure::from));
    });
    if let Err(e) = spawned {
        jobs().remove(&id);
        return Err(format!("cannot start a thread: {e}"));
    }
    Ok(id)
}

/// Where a job stands: `{"job", "operation", "state": "running" | "done" |
/// "failed", "progress": the latest progress or null}`, and once it is
/// over `"result"` and `"text"`, or `"error"` with what is known beside it (`"code"`, `"plain"`, `"fix"`, `"field"`). `None` for an unknown number.
/// A job that was cancelled ends as `"done"`, with `"cancelled": true` in
/// its result.
pub fn status(id: u64) -> Option<Value> {
    let job = jobs().get(&id)?;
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
        Some(Err(Failure(said))) => {
            value["state"] = json!("failed");
            for (k, v) in said.as_object().into_iter().flatten() {
                value[k] = v.clone();
            }
        }
    }
    Some(value)
}

/// Asks a running job to stop; false for an unknown number.
pub fn cancel(id: u64) -> bool {
    match jobs().peek(&id) {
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
    let Some(job) = jobs().peek(&id) else { return false };
    if job.outcome.lock().unwrap().is_none() {
        job.cancel.store(true, Ordering::Relaxed);
    } else {
        jobs().remove(&id);
    }
    true
}
