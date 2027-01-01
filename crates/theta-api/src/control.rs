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
//!
//! [`Waited`] is an operation somebody waits for the answer of: in the same list ([`list`]) while it runs, so that it
//! can be seen and stopped too; who takes the question in stops it when whoever asked has gone.

use crate::Output;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use theta_runtime::fault::Told;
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

/// What a job's operation returned, and how long it took.
type Outcome = (Result<Output, Told>, Duration);

#[derive(Clone)]
struct Job {
    operation: String,
    arguments: Arc<Value>,
    started: SystemTime,
    begun: Instant,
    /// Somebody waits for its answer ([`Waited`]): it is not kept once it is over.
    waited: bool,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Value>>>,
    /// Once it is over.
    outcome: Arc<Mutex<Option<Outcome>>>,
}

/// Where a job stands.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Running,
    Done,
    Failed,
}

impl Job {
    fn new(operation: &str, arguments: &Value, waited: bool) -> Job {
        Job {
            operation: operation.to_string(), arguments: Arc::new(arguments.clone()), started: SystemTime::now(), begun: Instant::now(), waited, cancel: Arc::default(),
            progress: Arc::default(), outcome: Arc::default(),
        }
    }

    fn control(&self) -> Control {
        let progress = self.progress.clone();
        Control { cancel: self.cancel.clone(), progress: Some(Arc::new(move |p: &Value| *progress.lock().unwrap() = Some(p.clone()))) }
    }

    fn state(&self) -> State {
        match &*self.outcome.lock().unwrap() {
            Some((Ok(_), _)) => State::Done,
            Some((Err(_), _)) => State::Failed,
            None => State::Running,
        }
    }

    /// Told to stop, and not at its next look yet. (Beside `state`, not in it: who waits while that is `"running"` goes on waiting.)
    fn is_stopping(&self) -> bool {
        !self.is_over() && self.cancel.load(Ordering::Relaxed)
    }

    fn is_over(&self) -> bool {
        self.outcome.lock().unwrap().is_some()
    }
}

type Jobs = Registry<u64, Job>;

/// The jobs (the resource manager's registry `api.jobs`). A job that is over and nobody asked about
/// ([`status`]) for `THETA_JOBS_KEEP_S` seconds (default 3,600) is forgotten with its result; a running one
/// stays.
fn jobs() -> &'static Jobs {
    static JOBS: OnceLock<&'static Jobs> = OnceLock::new();
    JOBS.get_or_init(|| {
        let keep = std::time::Duration::from_secs(registry::setting(&theta_runtime::environment::JOBS_KEEP_S, 3600));
        Registry::new("api.jobs", Limits { idle: Some(keep), ..Default::default() })
            .in_use(|job: &Job| !job.is_over())
            .global()
    })
}

/// Puts a job on the list, under its number.
fn enter(job: Job) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    jobs().insert(id, job, 0);
    id
}

/// An operation whose caller waits for the answer: on the list as long as this lives.
pub struct Waited {
    id: u64,
    job: Job,
}

impl Waited {
    /// `cancel`: for whoever asked, to be set when nobody waits any more.
    pub fn new(operation: &str, arguments: &Value, cancel: &Arc<AtomicBool>) -> Waited {
        let job = Job { cancel: cancel.clone(), ..Job::new(operation, arguments, true) };
        Waited { id: enter(job.clone()), job }
    }

    /// Runs it, on this thread.
    pub fn run(&self) -> Result<Output, theta_runtime::error::Error> {
        Ok(call_with(&self.job.operation, &self.job.arguments, self.job.control())?)
    }
}

impl Drop for Waited {
    fn drop(&mut self) {
        jobs().remove(&self.id);
    }
}

/// Starts an operation on a thread of its own and returns the job's number.
pub fn start(name: &str, args: Value) -> Result<u64, String> {
    if !crate::operations().iter().any(|op| op.name == name) {
        return Err(format!("unknown operation \"{name}\""));
    }
    let job = Job::new(name, &args, false);
    let id = enter(job.clone());
    let name = name.to_string();
    let spawned = std::thread::Builder::new().name(format!("theta-job-{id}")).spawn(move || {
        let run = std::panic::AssertUnwindSafe(|| call_with(&name, &args, job.control()));
        let result = std::panic::catch_unwind(run).unwrap_or_else(|panic| {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("no message");
            Err(format!("internal error in \"{name}\": {detail}"))
        });
        *job.outcome.lock().unwrap() = Some((result.map_err(Told::from), job.begun.elapsed()));
    });
    if let Err(e) = spawned {
        jobs().remove(&id);
        return Err(format!("cannot start a thread: {e}"));
    }
    Ok(id)
}

/// Every job with its number. (To look is not to ask about one: none is kept longer for it.)
fn all() -> Vec<(u64, Job)> {
    jobs().keys().into_iter().filter_map(|id| Some((id, jobs().peek(&id)?))).collect()
}

/// How many jobs are at work, those somebody waits for among them.
pub fn running() -> usize {
    all().iter().filter(|(_, job)| !job.is_over()).count()
}

/// Every job, the newest first: as [`status`] says it, without results, with when it `started` (ms since 1970), the `seconds` it took so far and whether
/// somebody is `waiting` for its answer.
pub fn list() -> Value {
    let mut all = all();
    all.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
    let told = |(id, job): (u64, Job)| {
        let took = job.outcome.lock().unwrap().as_ref().map_or_else(|| job.begun.elapsed(), |(_, took)| *took);
        json!({
            "job": id, "operation": job.operation, "state": job.state(), "stopping": job.is_stopping(), "started": job.started.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
            "seconds": (took.as_secs_f64() * 10.0).round() / 10.0, "waiting": job.waited, "progress": job.progress.lock().unwrap().clone(),
        })
    };
    json!({"jobs": all.into_iter().map(told).collect::<Vec<_>>()})
}

/// What a job was asked: `{"operation", "arguments"}`. `None` for an unknown number.
pub fn arguments(id: u64) -> Option<Value> {
    jobs().peek(&id).map(|job| json!({"operation": job.operation, "arguments": *job.arguments}))
}

/// Where a job stands: `{"job", "operation", "state": "running" | "done" |
/// "failed", "stopping": whether it was told to stop and has not yet, "progress": the latest progress or null}`, and once it is
/// over `"result"` and `"text"`, or `"error"` with what is known beside it (`"code"`, `"plain"`, `"fix"`, `"field"`). `None` for an unknown number.
/// A job that was cancelled ends as `"done"`, with `"cancelled": true` in
/// its result.
pub fn status(id: u64) -> Option<Value> {
    let job = jobs().get(&id)?;
    let mut value = json!({
        "job": id,
        "operation": job.operation,
        "state": job.state(),
        "stopping": job.is_stopping(),
        "progress": job.progress.lock().unwrap().clone(),
    });
    match &*job.outcome.lock().unwrap() {
        None => {}
        Some((Ok(output), _)) => {
            value["result"] = output.json.clone();
            value["text"] = json!(output.text);
        }
        Some((Err(told), _)) => told.join(&mut value),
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
    if job.is_over() {
        jobs().remove(&id);
    } else {
        job.cancel.store(true, Ordering::Relaxed);
    }
    true
}
