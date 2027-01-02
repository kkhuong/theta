//! Live sessions of the Monte Carlo engine: a hand that stays in memory instead of being read
//! from its working file and written to it again for every operation.
//!
//! The rule is that of the file: a run ([`run`]) is what `load {"path": W, .., "save": W}`
//! does to a working file W, and a view ([`super::result`]) is what `load {"path": W, ..}`
//! shows, to the byte. So between two runs the hand is as it would be read back from W: its
//! numbers are rounded to single precision (HRC's file has no more), the count of deals and the
//! sampled EVs start again from zero, and each run takes its generator from its own `seed` or
//! `rng_state`. Within a run nothing of the kind happens: a look at the hand while it is sampled
//! (between two chunks of deals, where the sampling of a job looks at its cancel flag) is undone
//! afterwards, so the run goes on as it would have without it.
//!
//! The working file itself is written only when asked ([`save`], also to another file or as a
//! viewer save), every `autosave_seconds` while the hand has changes (a safety net), and when the
//! session is dropped for its limits with changes not yet written, and before the program exits
//! ([`super::write_before_exit`]). A session that its owner closes is not written.
//!
//! Operations that read a saved hand (`line_stats`, `bunching`, `json_export`, `pio_export`,
//! `hand_histories`, `subtree_from`) take `"path": "live:<id>"` and read the session's hand where
//! it is ([`live_hand`]); runs wait while they read.

use theta_runtime::fault::Told;
use theta_hrc::HrcSave;
use super::super::{
    abstraction_of, branch, decision_named, load::mc_rng_again, mc_rng, mc_sampling, report_monte_carlo, sample_monte_carlo, session, LoadArgs,
    ResetArg, SubtreeView,
};
use super::{find_session, register, registry, At, Command, Error, Shared, Shown, State};
use theta_preflop::abstraction::AbstractionSet;
use theta_preflop::mc::live::{deals, look, read_back};
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_save::inputs::{without_ours, Method};
use theta_save::Save;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::ops::Deref;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, RwLock, RwLockReadGuard};
use std::time::{Duration, Instant};

#[cfg(test)]
#[path = "mc_tests.rs"]
mod tests;

/// The hand of a session.
pub(crate) struct McHand {
    pub(crate) solver: McSolver,
    pub(crate) settings: Value,
    /// `settings.json` as the file spelled it, until the hand changes.
    settings_text: Option<String>,
    /// `{"eqpre", "eqpost"}` as the working file would hold them.
    state: Value,
    /// The abstractions of a postflop calculation, to show the hands behind its buckets.
    set: Option<AbstractionSet>,
    /// What this Theta values otherwise than the file the hand was read from (`HrcSave::solver_told`).
    told: Vec<String>,
}

impl McHand {
    /// `settings.json` as the working file has it.
    pub(crate) fn settings_text(&self) -> String {
        self.settings_text.clone().unwrap_or_else(|| serde_json::to_string_pretty(&without_ours(&self.settings)).unwrap_or_default())
    }

    /// The settings and state of the hand as a save without nodes, for what reads only those of a file.
    pub(crate) fn header(&self) -> Save {
        // (The id before the copy, as Save::of_solver.)
        self.solver.notes.id.get();
        Save { settings: self.settings.clone(), state: self.state.clone(), nodes: Vec::new(), notes: self.solver.notes.clone(), game: Value::Null, next_hands: None, enumerated: None }
    }
}

/// The text of `settings.json` in a save file.
fn settings_text_of(path: &str) -> Option<String> {
    theta_hrc::files::settings_text_of_file(path).ok()
}

/// Sets how the hand is sampled: as its file says, else the defaults.
fn as_sampled(solver: &mut McSolver, method: Option<Method>) {
    let (sampling, boards) = method.map_or((None, None), |m| super::super::load::method_of(&m));
    solver.set_sampling(mc_sampling(sampling.unwrap_or_default()));
    solver.set_runouts(boards.unwrap_or(super::super::montecarlo::DEFAULT_RUNOUTS));
}

/// Reads a complete save into a hand.
fn open(path: &str) -> Result<McHand, String> {
    let _building = crate::control::building();
    let save = Save::read_file(path)?;
    if !save.is_complete() {
        return Err(format!("{path}: a viewer save has no whole tree to sample; open it for viewing"));
    }
    let (abstraction, set) = abstraction_of(&save.settings)?;
    let (mut solver, told) = save.solver_told(abstraction, Sampling::default(), Rng::new([1, 2, 3, 4])).map_err(|e| format!("{path}: {e}"))?;
    as_sampled(&mut solver, Method::among(&save.settings)?);
    Ok(McHand { solver, settings_text: settings_text_of(path), settings: save.settings, state: save.state, set, told })
}

/// Writes the hand: a complete save with `state` (the hand's own between two runs; `None` for
/// what the solver says, in the middle of a run), or a viewer save.
fn write(solver: &McSolver, settings: &Value, state: Option<&Value>, path: &str, viewer: bool, strategy16: bool) -> Result<Value, String> {
    let _writing = Writing::start();
    let started = Instant::now();
    let mut save = Save::of_solver(solver, settings.clone())?;
    if viewer {
        // As `load` with save_viewer writes it: the state of the solver read from the file.
        save.viewer().write_file(path)?;
    } else {
        if let Some(state) = state {
            save.state = state.clone();
        }
        if strategy16 {
            // theta's format with the average strategies in 16 bits (for viewing).
            if !theta_save::native::wants_theta(path) {
                return Err(format!("{path}: precision strategy16 is for .theta files"));
            }
            let options = theta_save::native::Options { precision: theta_save::native::Precision::Strategy16, ..Default::default() };
            theta_hrc::files::write_theta(&save, path.as_ref(), options)?;
        } else {
            save.write_file(path)?;
        }
    }
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut saved = json!({"path": path, "viewer": viewer, "bytes": bytes, "ms": started.elapsed().as_millis() as u64});
    if let Some(said) = solver.notes.not_carried_over() {
        saved["warnings"] = json!([said]);
    }
    Ok(saved)
}

/// Files being written now, by any session: the program waits for them before it exits.
static WRITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct Writing;

impl Writing {
    fn start() -> Writing {
        WRITING.fetch_add(1, Ordering::SeqCst);
        Writing
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        WRITING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How many files sessions are writing at this moment.
pub(super) fn writing() -> usize {
    WRITING.load(Ordering::SeqCst)
}

pub(super) type HandCell = Arc<RwLock<Option<McHand>>>;

/// What the status of a Monte Carlo session says besides.
pub(super) struct McStatus {
    work: Option<String>,
    /// Changes the working file does not have yet.
    dirty: bool,
    written: Option<Instant>,
    autosave: Duration,
    pub(super) readers: usize,
    deals: u64,
    /// Somebody asked for a save, which has to wait until the hand is whole again ([`McSolver::is_half_learnt`]).
    save_waits: bool,
}

impl McStatus {
    /// The working file, when the hand has changes it does not have yet (or is being sampled).
    pub(super) fn unwritten(&self, running: bool) -> Option<&str> {
        self.work.as_deref().filter(|_| self.dirty || running)
    }

    pub(super) fn describe(&self, value: &mut Value) {
        value["work"] = json!(self.work);
        value["dirty"] = json!(self.dirty);
        value["written_ms"] = json!(self.written.map(|t| t.elapsed().as_millis() as u64));
        value["autosave_seconds"] = json!(self.autosave.as_secs());
        value["readers"] = json!(self.readers);
        value["deals"] = json!(self.deals);
        value["save_waits"] = json!(self.save_waits);
    }
}

type Reply<T> = Sender<Result<T, String>>;

pub(super) enum McCommand {
    Run(Box<LoadArgs>, Option<Reply<Shown>>),
    View(Box<LoadArgs>, Option<String>, Reply<Shown>),
    /// To a file (`None`: the working file), as a viewer save or not, in 16-bit strategies or not.
    Save(Option<String>, bool, bool, Reply<Value>),
}

impl McCommand {
    /// Sent to a session of the enumerated engine.
    pub(super) fn refuse(self) {
        let why = "this live session holds a hand of the enumerated engine".to_string();
        // (Nobody may be waiting any more.)
        match self {
            McCommand::Run(_, None) => {}
            McCommand::Run(_, Some(reply)) | McCommand::View(_, _, reply) => drop(reply.send(Err(why))),
            McCommand::Save(_, _, _, reply) => drop(reply.send(Err(why))),
        }
    }
}

/// The arguments of `load` without `path`, as a run or a view takes them.
fn load_args(args: Option<&Value>) -> Result<LoadArgs, String> {
    let mut object = match args {
        None | Some(Value::Null) => serde_json::Map::new(),
        Some(Value::Object(object)) => object.clone(),
        Some(_) => return Err("expected the arguments of load, without path".into()),
    };
    if object.contains_key("path") {
        return Err("path: the hand is the session's".into());
    }
    object.insert("path".into(), json!("live"));
    let a: LoadArgs = crate::parse(&*crate::door::enter("load", &Value::Object(object))?)?;
    if a.raw || a.node.is_some() {
        return Err("raw and node read a file: not for a live session".into());
    }
    if a.save.is_some() {
        return Err("save: the session keeps the hand; /save writes it to a file".into());
    }
    Ok(a)
}

/// Starts a session: `{"path": complete save}` reads a hand, the arguments of `nash` with
/// `"engine": "monte_carlo"` build one (as `nash` with `save` and `load` of that file would).
/// Besides: `work` (the working file: where the hand is written by [`save`] without a path, now
/// and then, and when the session is dropped with changes) and `autosave_seconds`.
pub(super) fn create(args: &Value) -> Result<String, String> {
    let mut args = args.as_object().cloned().ok_or("expected {\"path\": ..} or the arguments of nash")?;
    let work = match args.remove("work") {
        None | Some(Value::Null) => None,
        Some(Value::String(path)) if !path.is_empty() => Some(path),
        Some(_) => return Err("work: the path of the working file".into()),
    };
    let autosave = match args.remove("autosave_seconds") {
        None | Some(Value::Null) => super::limits().autosave,
        Some(value) => Duration::from_secs(value.as_u64().ok_or("autosave_seconds: a whole number of seconds, 0 for never")?),
    };
    let mut rounded = Vec::new();
    let source = match args.remove("path") {
        Some(Value::String(path)) => {
            if let Some(key) = args.keys().next() {
                return Err(format!("{key}: a session read from a file takes path, work and autosave_seconds only"));
            }
            Source::File(path)
        }
        Some(_) => return Err("path: the path of a complete save (.hrcz)".into()),
        None => {
            if args.contains_key("save") {
                return Err("save: the session keeps the hand; /save writes it to a file".into());
            }
            let nash = Value::Object(args);
            rounded = super::super::rounding_warnings(&crate::parse(&nash)?);
            Source::Nash(nash)
        }
    };
    let hand: HandCell = Arc::new(RwLock::new(None));
    let status = McStatus { work: work.clone(), dirty: false, written: None, autosave, readers: 0, deals: 0, save_waits: false };
    let shared = Shared::new(Some(status), rounded);
    let (thread_shared, thread_hand) = (shared.clone(), hand.clone());
    register(shared, Some(hand), move |id, inbox| Worker::run(id, source, work, thread_shared, thread_hand, inbox))
}

enum Source {
    File(String),
    Nash(Value),
}

/// Takes a run: the arguments of `load` without `path` and `save`. Returns at once; with `wait`,
/// once it is done, with what `load` returned (`{"result", "text"}`).
pub fn run(id: &str, args: &Value, wait: bool) -> Result<Option<Value>, Error> {
    let a = load_args(Some(args)).map_err(Error::Rejected)?;
    if super::stop::closing() {
        return Err(Error::Rejected(super::stop::CLOSING_MESSAGE.into()));
    }
    let (shared, commands, hand) = find_session(id)?;
    if hand.is_none() {
        return Err(Error::Rejected("this live session holds a hand of the enumerated engine: it takes steps".into()));
    }
    {
        let mut status = shared.status.lock().unwrap();
        match status.state {
            State::Building | State::Running => return Err(Error::Busy),
            State::Failed => return Err(Error::Failed(status.said())),
            State::Idle => {}
        }
        if status.busy() {
            return Err(Error::Rejected("another calculation reads the hand (node details, an export); stop it or wait for it".into()));
        }
        status.state = State::Running;
        status.progress = None;
        status.last = None;
        shared.cancel.store(false, Ordering::Relaxed);
    }
    let (reply, answer) = channel();
    commands.send(Command::Mc(McCommand::Run(Box::new(a), wait.then_some(reply)))).map_err(|_| Error::Unknown)?;
    if !wait {
        return Ok(None);
    }
    let gone = || match &*shared.status.lock().unwrap() {
        status if status.state == State::Failed => Error::Failed(status.said()),
        _ => Error::Unknown,
    };
    answer.recv().map_err(|_| gone())?.map(|shown| Some(json!(shown))).map_err(Error::Rejected)
}

/// Writes the hand: `{"path"}` to that file (default: the working file), `{"viewer": true}` as a
/// viewer save. Also during a run (between two chunks of deals). Answers `{"path", "viewer",
/// "bytes", "ms"}`. A hand of the enumerated engine has no working file: `path` is needed, a `.theta` file.
pub fn save(id: &str, args: &Value) -> Result<Value, Error> {
    #[derive(serde::Deserialize, Default)]
    #[serde(deny_unknown_fields)]
    struct SaveArgs {
        path: Option<String>,
        overwrite: Option<bool>,
        viewer: Option<bool>,
        precision: Option<theta_runtime::stored::Precision>,
    }
    let said: Option<SaveArgs> = theta_runtime::words::part(args).map_err(|e| Error::Rejected(format!("save takes path, overwrite, viewer and precision: {e}")))?;
    let SaveArgs { path, overwrite, viewer, precision } = said.unwrap_or_default();
    if let Some(path) = &path {
        crate::door::ask_to_save(path, overwrite).map_err(|e| Error::Rejected(e.into()))?;
    }
    let (viewer, strategy16) = (viewer.unwrap_or(false), precision == Some(theta_runtime::stored::Precision::Strategy16));
    let (shared, commands, hand) = find_session(id)?;
    if hand.is_none() {
        return match (viewer, strategy16) {
            (true, _) => Err(Error::Rejected("viewer: a viewer save is of a hand of the monte_carlo engine".into())),
            (_, true) => Err(Error::Rejected("precision: a hand of the enumerated engine is kept whole; strategy16 is for the monte_carlo engine".into())),
            _ => super::save_enumerated(&shared, &commands, path),
        };
    }
    let (reply, answer) = channel();
    commands.send(Command::Mc(McCommand::Save(path, viewer, strategy16, reply))).map_err(|_| Error::Unknown)?;
    match answer.recv() {
        Ok(outcome) => outcome.map_err(Error::Rejected),
        Err(_) => Err(match &*shared.status.lock().unwrap() {
            status if status.state == State::Failed => Error::Failed(status.said()),
            _ => Error::Unknown,
        }),
    }
}

/// [`super::result`] of a Monte Carlo session: what `load` shows of the hand as it is (the view
/// takes `load`'s arguments that change nothing, and `check_branch`: the warnings of a run on
/// the subtree of that decision).
pub(super) fn view(shared: &Arc<Shared>, commands: &Sender<Command>, view: Option<&Value>) -> Result<Shown, Error> {
    let mut view = view.cloned().unwrap_or(Value::Null);
    let check = match view.as_object_mut().and_then(|o| o.remove("check_branch")) {
        None | Some(Value::Null) => None,
        Some(Value::String(node)) => Some(node),
        Some(_) => return Err(Error::Rejected("check_branch: a decision, as its path".into())),
    };
    let a = load_args(Some(&view)).map_err(Error::Rejected)?;
    if a.iterations > 0 || a.until_settled || !a.steps.is_empty() || a.add_branch.is_some() || a.solve_branch.is_some() || a.rare_spots.is_some() || a.reset != ResetArg::None || a.target_ci.is_some() {
        return Err(Error::Rejected("a view changes nothing: iterations, until_settled, steps, branches, resets and target_ci are for /run".into()));
    }
    let failed = || match &*shared.status.lock().unwrap() {
        status if status.state == State::Failed => Error::Failed(status.said()),
        _ => Error::Unknown,
    };
    let (reply, answer) = channel();
    commands.send(Command::Mc(McCommand::View(Box::new(a), check, reply))).map_err(|_| failed())?;
    let shown = answer.recv().map_err(|_| failed())?.map_err(Error::Rejected)?;
    Ok(Shown { at: Some(At::of(&shared.status.lock().unwrap())), ..shown })
}

/// What the hand's file said otherwise, as `load` has it.
fn say(told: &[String], answer: &mut Value) {
    if !told.is_empty() {
        answer["file_info"] = json!({"notes": told});
    }
}

/// What `load` shows of the hand (no sampling). `iterations_before`: see [`report_monte_carlo`].
#[allow(clippy::too_many_arguments)]
fn view_of(
    solver: &McSolver,
    settings: &Value,
    state: &Value,
    set: &Option<AbstractionSet>,
    told: &[String],
    mut a: LoadArgs,
    check: Option<String>,
    iterations_before: u64,
) -> Result<Shown, String> {
    if let Some(node) = check {
        let index = decision_named(solver, &node)?;
        let warnings: Vec<Value> = branch::rarely_reached(solver, index)?.into_iter().collect();
        return Ok(Shown { result: json!({"warnings": warnings}), text: String::new(), at: None, of_the_hand: false });
    }
    let earlier = theta_save::after(state);
    let options = a.options(theta_save::before(state))?;
    let view = match (set, solver.subtree()) {
        (Some(set), Some(subtree)) => Some(SubtreeView::new(set.clone(), subtree, a.runout.as_deref())?),
        _ => None,
    };
    if let Some(path) = &options.more.save_viewer {
        Save::of_solver(solver, settings.clone())?.viewer().write_file(path)?;
    }
    let mut out = report_monte_carlo(&options, solver, settings, Some(earlier), view.as_ref(), iterations_before, (None, false, Vec::new(), None, None))?;
    out.json["settings"] = without_ours(settings);
    say(told, &mut out.json);
    Ok(out.into())
}

/// A Monte Carlo session's hand for an operation that reads it (`"path": "live:<id>"`): found by
/// [`live_hand`], held by [`LiveHand::read`].
pub(crate) struct LiveHand {
    cell: HandCell,
    shared: Arc<Shared>,
}

impl LiveHand {
    /// Holds the hand while the returned value lives: runs wait while it is read.
    pub(crate) fn read(&self) -> Result<McRead<'_>, String> {
        let guard = self.cell.read().unwrap();
        if guard.is_none() {
            return Err(Error::Failed("the hand is gone".into()).to_string());
        }
        if let Some(mc) = &mut self.shared.status.lock().unwrap().mc {
            mc.readers += 1;
        }
        Ok(McRead { guard: Some(guard), shared: &self.shared })
    }
}

/// A Monte Carlo session's hand, read by an operation. Runs wait while it is read.
pub(crate) struct McRead<'a> {
    /// `Some` until dropped (taken out first in `drop`, before the count of readers goes down).
    guard: Option<RwLockReadGuard<'a, Option<McHand>>>,
    shared: &'a Shared,
}

impl Deref for McRead<'_> {
    type Target = McHand;
    fn deref(&self) -> &McHand {
        self.guard.as_ref().and_then(|g| g.as_ref()).expect("a built hand")
    }
}

impl Drop for McRead<'_> {
    fn drop(&mut self) {
        drop(self.guard.take());
        let mut status = self.shared.status.lock().unwrap();
        if let Some(mc) = &mut status.mc {
            mc.readers = mc.readers.saturating_sub(1);
        }
        status.used = Instant::now();
    }
}

/// For the operations that read a saved hand: `"live:<id>"` names the hand of a live session,
/// which is then read where it is ([`LiveHand::read`]; `None` for any other path). Waits while
/// the session builds its hand or runs.
pub(crate) fn live_hand(path: &str) -> Result<Option<LiveHand>, String> {
    let Some(id) = path.strip_prefix("live:") else { return Ok(None) };
    let (shared, _, cell) = find_session(id).map_err(|e| e.to_string())?;
    let cell = cell.ok_or("this live session holds a hand of the enumerated engine, not a saved hand")?;
    {
        let mut status = shared.status.lock().unwrap();
        while status.state == State::Building {
            status = shared.settled.wait(status).unwrap();
        }
        if status.state == State::Failed {
            return Err(Error::Failed(status.said()).to_string());
        }
    }
    Ok(Some(LiveHand { cell, shared }))
}

/// A solver an operation works on: read from a file, or the hand of a live session.
pub(crate) enum Solved<'a> {
    Owned(McSolver),
    Live(&'a McSolver),
}

impl<'a> Solved<'a> {
    /// The live hand's solver, or `owned()`.
    pub(crate) fn of(
        live: Option<&'a McRead<'_>>,
        owned: impl FnOnce() -> Result<McSolver, theta_runtime::error::Error>,
    ) -> Result<Solved<'a>, theta_runtime::error::Error> {
        Ok(match live {
            Some(hand) => Solved::Live(&hand.solver),
            None => Solved::Owned(owned()?),
        })
    }
}

impl Deref for Solved<'_> {
    type Target = McSolver;
    fn deref(&self) -> &McSolver {
        match self {
            Solved::Owned(solver) => solver,
            Solved::Live(solver) => solver,
        }
    }
}

/// The thread of a session: it owns the hand and changes it, one run at a time.
struct Worker {
    id: String,
    shared: Arc<Shared>,
    inbox: Receiver<Command>,
    hand: HandCell,
    work: Option<String>,
    autosave: Duration,
    /// When the working file was last written, or the session started.
    since: Instant,
    dirty: bool,
    /// Whether the last run changed the hand: false for a run refused before it changed anything
    /// and for one that failed and went back to the hand as it was.
    changed: bool,
    later: VecDeque<Command>,
    gone: bool,
}

/// What a run's answer says of how it went; each is there only where there is something to say.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Ran {
    cancelled: bool,
    ci: Option<f64>,
    warnings: Vec<Value>,
    range_warnings: Vec<Value>,
}

impl Worker {
    fn run(id: String, source: Source, work: Option<String>, shared: Arc<Shared>, hand: HandCell, inbox: Receiver<Command>) {
        let autosave = shared.status.lock().unwrap().mc.as_ref().map_or(Duration::ZERO, |mc| mc.autosave);
        let mut worker =
            Worker { id, shared: shared.clone(), inbox, hand, work, autosave, since: Instant::now(), dirty: false, changed: false, later: VecDeque::new(), gone: false };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| worker.life(source)));
        let error = match outcome {
            Ok(Ok(())) => {
                worker.last_write();
                return;
            }
            Ok(Err(message)) => message,
            Err(panic) => {
                let detail = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("no message");
                format!("internal error: {detail}")
            }
        };
        if let Ok(mut slot) = worker.hand.write() {
            *slot = None;
        }
        let mut status = shared.status.lock().unwrap();
        status.state = State::Failed;
        status.error = Some(error.into());
        status.bytes = 0;
        shared.settled.notify_all();
    }

    fn progress(&self) -> crate::control::ProgressFn {
        let shared = self.shared.clone();
        Arc::new(move |p: &Value| {
            let mut status = shared.status.lock().unwrap();
            if let Some(deals) = p["deals"].as_u64() {
                status.iterations = deals as usize;
            }
            status.progress = Some(p.clone());
        })
    }

    fn life(&mut self, source: Source) -> Result<(), String> {
        let control = crate::control::Control { cancel: self.shared.cancel.clone(), progress: Some(self.progress()) };
        let work = self.work.clone();
        let (built, written) = crate::control::under(control, || -> Result<(McHand, bool), String> {
            match source {
                Source::File(path) => {
                    let written = work.as_deref() == Some(path.as_str());
                    Ok((open(&path)?, written))
                }
                Source::Nash(mut args) => {
                    // As the file-based way: `nash` writes the hand, which is then read from the file. (A .theta: an .hrcz does not hold how it was dealt.)
                    let target = work.clone().unwrap_or_else(|| {
                        std::env::temp_dir().join(format!("theta-live-{}-{}.theta", std::process::id(), self.id)).to_string_lossy().into_owned()
                    });
                    args["save"] = json!(target);
                    let out = crate::call("nash", &args)?;
                    // The hand is what the file holds. Not written, another hand may lie there (a working file is used again): the
                    // session ends with the reason, and a hand solved in this call goes with it.
                    if let Some(why) = theta_runtime::unsaved::why(&out.json) {
                        return Err(why.to_string());
                    }
                    let hand = open(&target);
                    if work.is_none() {
                        let _ = std::fs::remove_file(&target);
                    }
                    Ok((hand?, work.is_some()))
                }
            }
        })?;
        let bytes = built.solver.own_size().total_bytes() as usize;
        let deals = deals(&built.solver);
        *self.hand.write().unwrap() = Some(built);
        {
            let mut status = self.shared.status.lock().unwrap();
            status.state = State::Idle;
            status.bytes = bytes;
            status.progress = None;
            status.used = Instant::now();
            if let Some(mc) = &mut status.mc {
                mc.deals = deals;
                mc.written = written.then(Instant::now);
            }
            self.shared.cancel.store(false, Ordering::Relaxed);
            self.shared.settled.notify_all();
        }
        registry().lock().unwrap().fit_memory(&self.id);
        while !self.gone {
            let command = match self.later.pop_front() {
                Some(command) => command,
                None => {
                    let wait = if self.dirty && !self.autosave.is_zero() && self.work.is_some() {
                        self.autosave.saturating_sub(self.since.elapsed())
                    } else {
                        Duration::from_secs(3600)
                    };
                    match self.inbox.recv_timeout(wait) {
                        Ok(command) => command,
                        Err(RecvTimeoutError::Timeout) => {
                            self.autosave_idle();
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            };
            match command {
                Command::Mc(McCommand::Run(args, reply)) => {
                    self.changed = false;
                    // A calibration in the background stops for the run.
                    let _solving = theta_runtime::tuning::solving();
                    let (mut outcome, warnings) = theta_preflop::range_warn::collect(|| self.run_command(*args));
                    if let (Ok(answer), false) = (&mut outcome, warnings.is_empty()) {
                        answer.result["range_warnings"] =
                            warnings.iter().map(|w| json!({"range": w.range, "warning": w.message})).collect();
                    }
                    let changed = outcome.is_ok() || self.changed;
                    self.settle(&outcome, changed);
                    if let Some(reply) = reply {
                        let _ = reply.send(outcome);
                    }
                }
                Command::Mc(McCommand::View(args, check, reply)) => {
                    let guard = self.hand.read().unwrap();
                    let hand = guard.as_ref().expect("a built hand");
                    let iterations = hand.solver.iterations;
                    let _ = reply.send(view_of(&hand.solver, &hand.settings, &hand.state, &hand.set, &hand.told, *args, check, iterations));
                }
                Command::Mc(McCommand::Save(path, viewer, strategy16, reply)) => {
                    let outcome = self.write_idle(path, viewer, strategy16);
                    let _ = reply.send(outcome);
                }
                Command::Report(_, reply) => {
                    let _ = reply.send(Err("this live session holds a hand of the Monte Carlo engine: ask with load's arguments".into()));
                }
                Command::Save(_, reply) => {
                    let _ = reply.send(Err("this live session holds a hand of the Monte Carlo engine".into()));
                }
                Command::Steps(_) => self.settle(&Err("this live session holds a hand of the Monte Carlo engine: it takes runs".into()), false),
            }
        }
        Ok(())
    }

    /// Writes the hand between two runs.
    fn write_idle(&mut self, path: Option<String>, viewer: bool, strategy16: bool) -> Result<Value, String> {
        let to_work = path.is_none() && !viewer;
        let path = match path.or_else(|| self.work.clone()) {
            Some(path) => path,
            None => return Err("the session has no working file: give a path".into()),
        };
        let written = {
            let guard = self.hand.read().unwrap();
            let hand = guard.as_ref().expect("a built hand");
            write(&hand.solver, &hand.settings, Some(&hand.state), &path, viewer, strategy16)?
        };
        if to_work || self.work.as_deref() == Some(path.as_str()) && !viewer && !strategy16 {
            self.written();
        }
        Ok(written)
    }

    /// The working file has the hand as it is now.
    fn written(&mut self) {
        self.dirty = false;
        self.since = Instant::now();
        if let Some(mc) = &mut self.shared.status.lock().unwrap().mc {
            mc.dirty = false;
            mc.written = Some(Instant::now());
        }
    }

    fn autosave_due(&self) -> bool {
        self.dirty && !self.autosave.is_zero() && self.work.is_some() && self.since.elapsed() >= self.autosave
    }

    fn autosave_idle(&mut self) {
        if self.autosave_due() {
            // A failed write is tried again after the next interval.
            if self.write_idle(None, false, false).is_err() {
                self.since = Instant::now();
            }
        }
    }

    /// When the thread ends: a hand with changes goes to its working file, unless its owner closed it.
    fn last_write(&mut self) {
        if self.dirty && !self.shared.discard.load(Ordering::Relaxed) && self.work.is_some() {
            let _ = self.write_idle(None, false, false);
        }
    }

    /// The end of a run: its outcome in the status; `changed` says whether the hand now differs
    /// from what it was (and so from its working file).
    fn settle(&mut self, outcome: &Result<Shown, String>, changed: bool) {
        let (bytes, deals) = {
            let guard = self.hand.read().unwrap();
            let solver = &guard.as_ref().expect("a built hand").solver;
            (solver.own_size().total_bytes() as usize, deals(solver))
        };
        let last = match outcome {
            Ok(answer) => {
                let ran = Ran::deserialize(&answer.result).unwrap_or_default();
                json!({"error": null, "cancelled": ran.cancelled, "ci": ran.ci, "warnings": ran.warnings, "deals": deals, "range_warnings": ran.range_warnings})
            }
            Err(error) => {
                let mut last = json!({"error": null, "cancelled": false, "ci": null, "warnings": [], "deals": deals});
                Told::from(error.clone()).join(&mut last);
                last
            }
        };
        {
            let mut status = self.shared.status.lock().unwrap();
            status.state = State::Idle;
            status.revision += 1;
            status.bytes = bytes;
            status.last = Some(last);
            status.used = Instant::now();
            if let Some(mc) = &mut status.mc {
                mc.save_waits = false;
                mc.dirty |= changed;
                mc.deals = deals;
            }
            self.shared.cancel.store(false, Ordering::Relaxed);
            self.shared.settled.notify_all();
        }
        self.dirty |= changed;
        registry().lock().unwrap().fit_memory(&self.id);
    }

    /// A run: what `load {"path": W, .., "save": W}` does to the working file W.
    fn run_command(&mut self, mut a: LoadArgs) -> Result<Shown, String> {
        // (A pass over the rare spots can take longer than the solve, and is not saved in the middle: the solve is, before it.)
        if a.rare_spots.is_some() && self.dirty && !self.autosave.is_zero() && self.work.is_some() {
            let _ = self.write_idle(None, false, false);
        }
        let cell = self.hand.clone();
        let mut guard = cell.write().unwrap();
        let hand = guard.as_mut().expect("a built hand");
        let earlier = theta_save::after(&hand.state);
        a.keep_method(Some(Method::of(&hand.solver)));
        let options = a.options(theta_save::before(&hand.state))?;
        let view = match (&hand.set, hand.solver.subtree()) {
            (Some(set), Some(subtree)) => Some(SubtreeView::new(set.clone(), subtree, a.runout.as_deref())?),
            _ => None,
        };
        crate::nash::load::refuse_strategies(&options, a.reset, &hand.solver)?;
        if options.samples() {
            crate::nash::realize::refuse_without_flop_values(&hand.settings)?;
        }
        // Refused before anything changes, as by `load`; the generator itself is set after the reset.
        mc_rng(&options)?;
        hand.solver.set_sampling(mc_sampling(a.sampling.unwrap_or_default()));
        let McHand { solver, settings, settings_text, state, set, told } = hand;
        // A run with later parts (locks, a branch, steps) can fail after it changed the hand: the
        // hand as it was is kept, in memory as its save file would hold it, to go back to. So can a run that must
        // stay on the GPU (gpu_only), in any of its deals.
        let can_fail = options.has_later_parts() || theta_runtime::device::requested(options.device)? == theta_runtime::device::Wanted::GpuOnly;
        let snapshot = if can_fail { Some(Save::of_solver(solver, settings.clone())?) } else { None };
        let started = Instant::now();
        self.changed = true;
        session::reset_all(solver, a.reset);
        solver.set_rng(mc_rng_again(&options, solver)?);
        let before = solver.iterations;
        let control = crate::control::Control { cancel: self.shared.cancel.clone(), progress: Some(self.progress()) };
        let (settings, state_now, set_now, told): (&Value, &Value, &Option<AbstractionSet>, &[String]) = (settings, state, set, told);
        // Between two chunks of deals: those who want to see the hand, and the safety net. (A hand in the middle of a group of rare spots cannot be saved.
        // Who asks for that waits until the group is done, which can take half a minute; the status says so. A program that closes has no such
        // time: the pass is stopped, the group put back, and then the hand is written.)
        let mut waiting: VecDeque<Command> = VecDeque::new();
        let mut serve = |solver: &McSolver| {
            let can_save = !solver.is_half_learnt();
            if !can_save && super::stop::closing() {
                self.shared.cancel.store(true, Ordering::Relaxed);
            }
            loop {
                let asked = if can_save { waiting.pop_front() } else { None };
                match asked.map_or_else(|| self.inbox.try_recv(), Ok) {
                    Ok(Command::Mc(McCommand::View(args, check, reply))) => {
                        let answer = look(solver, |solver| view_of(solver, settings, state_now, set_now, told, *args, check, u64::MAX));
                        let _ = reply.send(answer);
                    }
                    Ok(save @ Command::Mc(McCommand::Save(..))) if !can_save => waiting.push_back(save),
                    Ok(Command::Mc(McCommand::Save(path, viewer, strategy16, reply))) => {
                        let target = path.clone().or_else(|| self.work.clone());
                        let answer = match target {
                            None => Err("the session has no working file: give a path".to_string()),
                            Some(target) => {
                                let answer = look(solver, |solver| write(solver, settings, None, &target, viewer, strategy16));
                                if answer.is_ok() && !viewer && self.work.as_deref() == Some(target.as_str()) {
                                    self.since = Instant::now();
                                    if let Some(mc) = &mut self.shared.status.lock().unwrap().mc {
                                        mc.written = Some(Instant::now());
                                    }
                                }
                                answer
                            }
                        };
                        let _ = reply.send(answer);
                    }
                    Ok(other) => self.later.push_back(other),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.gone = true;
                        self.shared.cancel.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            }
            if let Some(mc) = &mut self.shared.status.lock().unwrap().mc {
                mc.save_waits = !waiting.is_empty();
            }
            // During a long run the working file is written too: the hand as it is between two chunks.
            if can_save && !self.autosave.is_zero() && self.since.elapsed() >= self.autosave {
                if let Some(work) = self.work.clone() {
                    let written = look(solver, |solver| write(solver, settings, None, &work, false, false)).is_ok();
                    // (A failed write is tried again after the next interval; the status goes on saying when the last good one was.)
                    self.since = Instant::now();
                    if let Some(mc) = self.shared.status.lock().unwrap().mc.as_mut().filter(|_| written) {
                        mc.written = Some(Instant::now());
                    }
                }
            }
        };
        let sampled = crate::control::between_chunks(&mut serve, || {
            crate::control::under(control, || sample_monte_carlo(&options, solver, settings))
        });
        self.later.extend(waiting);
        let sampled = match sampled {
            Ok(sampled) => sampled,
            Err(error) => {
                if let Some(snapshot) = snapshot {
                    // Nothing of a failed run stays: the hand goes back to what it was, and a working
                    // file written during the run is written again from it.
                    let (abstraction, _) = abstraction_of(settings)?;
                    *solver = snapshot.solver(abstraction, Sampling::default(), Rng::new([1, 2, 3, 4]))?;
                    as_sampled(solver, Method::among(&snapshot.settings)?);
                    if self.since >= started {
                        if let Some(work) = self.work.clone() {
                            write(solver, settings, Some(state), &work, false, false)?;
                            self.since = Instant::now();
                        }
                    }
                    self.changed = false;
                    return Err(error);
                }
                // A plain run fails only after it was stopped or in its report: the deals stay.
                if solver.iterations != before {
                    let new_state = theta_save::state_of(solver)?;
                    read_back(solver)?;
                    *state = new_state;
                    *settings_text = None;
                }
                return Err(error);
            }
        };
        // `load` writes the hand (which writes out every node) and then shows it as it is ...
        solver.write_out_all();
        let mut new_state = theta_save::state_of(solver)?;
        // (A run that dealt nothing over the whole tree leaves the EVs of the last one, as `load` does.)
        if solver.iterations == 0 {
            new_state = theta_save::with_after(new_state, state);
        }
        let report = report_monte_carlo(&options, solver, settings, Some(earlier), view.as_ref(), before, sampled).map(|mut out| {
            out.json["settings"] = without_ours(settings);
            say(told, &mut out.json);
            out.into()
        });
        // ... and the next call reads it from the file.
        read_back(solver)?;
        *state = new_state;
        *settings_text = None;
        report
    }
}
