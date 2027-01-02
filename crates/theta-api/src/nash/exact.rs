//! Hands of the enumerated engine and their `.theta` files (`theta_save::enumerated`): written after `nash`, `load` and a live session, opened by `load`
//! and a live session. Opened, a hand is reported by the code that reports a solve ([`super::report`]), from the same numbers.

use super::*;
use theta_save::enumerated::{Exact, NOT_HRCZ};
use theta_save::inputs::without_ours;
use theta_save::Save;

/// Refuses a file that cannot be written before anything is solved.
pub(super) fn check(path: &str) -> Result<(), String> {
    if !theta_save::native::wants_theta(path) {
        return Err(NOT_HRCZ.into());
    }
    theta_runtime::files::check_writable(path.as_ref()).map_err(|e| format!("{path}: {e}"))
}

/// Writes the hand as it is. `settings`: HRC's words of it with the list it was built from.
pub(crate) fn write(solver: &mut Solver, settings: &Value, path: &str) -> Result<(), String> {
    check(path)?;
    let mut save = Save::of_enumerated(solver, settings.clone())?;
    if let Some(Exact { words, .. }) = &mut save.enumerated {
        words.player_models.as_mut().map(theta_study::models::preflop::for_a_file);
    }
    save.write_theta_file(path, Default::default()).map_err(String::from)
}

/// Notes `solver`'s iterations since `before` and the machine for the hand's files.
pub(crate) fn note(solver: &mut Solver, before: usize, seconds: f64) {
    let gpu = solver.gpu().filter(|g| g.batches > 0).is_some();
    let run = solver.run_device.clone();
    let done = theta_runtime::file_notes::Stretch {
        device: if gpu { "gpu" } else { "cpu" }.into(),
        gpu_kernel: run.as_ref().and_then(|r| r.gpu_kernel.clone()).filter(|_| gpu),
        not_on_the_gpu: solver.gpu().and_then(|g| g.failure.clone()),
        gpu: gpu.then(|| "gpu".into()),
        threads: theta_preflop::resources::threads_for(theta_preflop::tuning::Workload::Nash),
        algorithm: Some(if solver.is_fictitious_play() { "fictitious_play" } else { "cfr_plus" }.into()),
        memory_limit: None,
        unit: "iterations",
        iterations: (before as u64, solver.iterations as u64),
        seconds,
    };
    solver.notes.solved(done);
}

/// Whether `path` is a `.theta` file of the enumerated engine.
pub fn is_one(path: &str) -> bool {
    theta_save::native::is_theta_file(path) && std::fs::File::open(path).ok().and_then(|mut f| theta_save::native::Index::read(&mut f).ok()).is_some_and(|i| theta_save::enumerated::is_one(&i))
}

/// A hand out of its file.
pub(crate) struct Opened {
    pub solver: Solver,
    /// As `nash` keeps them ([`EnumeratedHand::json_settings`]).
    pub settings: Value,
    /// What is said of the file: when an answer is shown from it.
    pub info: Value,
}

impl Opened {
    /// As `nash` has a hand before its first run, here with nothing to run: for a live session.
    pub(super) fn hand(self) -> Result<EnumeratedHand, String> {
        let mut solver = self.solver;
        choose_device(&mut solver, None)?;
        let view = ReportArgs::default();
        let factor = view.options().detail_of(&solver.valuation.model, &solver.setup, &solver.start_equity()?)?.factor();
        Ok(EnumeratedHand { seed: solver.seed, solver, first: 0, traced: 0, steps: vec![], factor, trace: vec![], json_settings: self.settings, view, save: None, said: vec![] })
    }
}

pub(crate) fn open(path: &str) -> Result<Opened, String> {
    let _building = crate::control::building();
    let save = theta_hrc::files::read_any(path)?;
    let (mut solver, told) = save.enumerated_solver().map_err(|e| format!("{path}: {e}"))?;
    if let Some(mut models) = solver.note.as_deref().and_then(|n| serde_json::from_str::<Value>(n).ok()) {
        theta_study::models::preflop::for_a_file(&mut models);
        solver.note = Some(models.to_string());
    }
    let mut info = save.notes.told();
    if !told.is_empty() {
        info["notes"] = json!(told);
    }
    let exact = save.enumerated.as_ref().ok_or("a hand of the Monte Carlo engine")?;
    let locks = &exact.words.nodelocks;
    if !locks.is_empty() {
        info["nodelocks"] = json!(locks);
    }
    Ok(Opened { solver, settings: save.settings, info })
}

/// `load` of such a file: shown, and solved on where `iterations` or `steps` say so, from where it stopped.
pub(super) fn load(mut a: load::LoadArgs) -> Result<Output, String> {
    a.refuse_monte_carlo()?;
    if let Some(path) = &a.save {
        check(path)?;
    }
    if a.raw {
        let save = theta_hrc::files::read_any(&a.path)?;
        let exact = save.enumerated.as_ref().ok_or("a hand of the Monte Carlo engine")?;
        let (packed, unpacked) = exact.bytes();
        let nodes: Vec<Value> = save.nodes.iter().map(|n| match &n.body {
            theta_save::Body::Decision { player, children, .. } => json!({"type": "decision", "parent": n.parent, "actions": format_path(&n.actions), "player": player, "children": children}),
            theta_save::Body::End { street, .. } => json!({"street": street, "type": "end", "parent": n.parent, "actions": format_path(&n.actions)}),
        }).collect();
        let text = format!("{} nodes, {packed} bytes of numbers ({unpacked} unpacked)", nodes.len());
        return Ok(Output { json: json!({"settings": save.settings, "state": save.state, "enumerated": exact.words, "bytes": packed, "bytes_unpacked": unpacked, "nodes": nodes}), text });
    }
    let Opened { mut solver, settings, info } = open(&a.path)?;
    // One decision alone (`node`): its entry of the whole answer.
    let mut only = None;
    let nodes = match a.node {
        Some(id) if solver.nodes.get(id).is_none_or(|n| n.decision().is_none()) => return Err(format!("the file has {} nodes, and node {id} is no decision", solver.nodes.len())),
        Some(id) => {
            let path = solver.nodes[id].path_string();
            only = Some(path.clone());
            Some(serde_json::from_value(json!({"selected": path, "depth": 0})).map_err(|e| e.to_string())?)
        }
        None => a.nodes.take(),
    };
    let view = ReportArgs { full: a.full, detail: std::mem::take(&mut a.detail), display: a.display.take(), nodes, plots: vec![], export: a.export.take(), pio_export: None, json_export: None };
    let steps = std::mem::take(&mut a.steps);
    let count = usize::try_from(a.iterations).map_err(|_| "iterations: too many")?;
    let (mut cancelled, mut heard) = (false, session::Heard::default());
    if count > 0 || !steps.is_empty() {
        choose_device(&mut solver, None)?;
        let factor = view.options().detail_of(&solver.valuation.model, &solver.setup, &solver.start_equity()?)?.factor();
        let own_seed = solver.seed;
        let (before, started) = (solver.iterations, std::time::Instant::now());
        cancelled = iterate_watched(&mut solver, count, count, &Watch { factor, step: None })?;
        if !cancelled {
            cancelled = session::run_nash(&steps, &mut solver, a.seed.unwrap_or(own_seed), factor, &mut heard)?;
        }
        note(&mut solver, before, started.elapsed().as_secs_f64());
    }
    let unsaved = a.save.as_ref().and_then(|path| write(&mut solver, &settings, path).err());
    if let (Some(e), true) = (&unsaved, count == 0 && steps.is_empty()) {
        return Err(e.clone());
    }
    let mut out = report(&mut solver, &view, &[], &settings, cancelled)?;
    say_unsaved(unsaved, &mut out);
    if let (Some(path), Some(nodes)) = (only, out.json["nodes"].as_array_mut()) {
        nodes.retain(|n| n["path"] == path.as_str());
    }
    heard.warnings.extend(rounded(&settings));
    say_warnings(&heard.warnings, &mut out.json, &mut out.text);
    out.json["settings"] = without_ours(&settings);
    out.json["file_info"] = info;
    Ok(out)
}

/// An answer whose file could not be written says so.
pub(super) fn say_unsaved(error: Option<String>, out: &mut Output) {
    if let (Some(e), Some(m)) = (error, out.json.as_object_mut()) {
        let warning = theta_runtime::unsaved::mark(m, &e, "", |w| json!({"kind": "not_saved", "message": w}));
        out.text.push_str(&format!("\nwarning: {warning}"));
    }
}

/// The settings a file of the hand needs: those of `nash`'s answer with the list the hand is built from.
pub(super) fn with_the_list(mut settings: Value, list: &theta_save::inputs::Inputs) -> Result<Value, String> {
    theta_save::inputs::put_list(&mut settings, list)?;
    Ok(settings)
}

/// The warnings of the amounts nobody's parts of a chip hold, as the call that solved the hand had them.
pub(super) fn rounded(settings: &Value) -> Vec<Warning> {
    let arguments = handconfig::arguments_of(settings).ok().and_then(|(a, ..)| NashArgs::deserialize(&a).ok());
    arguments.as_ref().map(rounding_warnings).unwrap_or_default()
}

/// What the arguments `hand_config` makes of such a file are without: they solve the setup, not the solve. And the seed it was solved with.
pub(super) fn beyond_the_setup(path: &str) -> (Vec<String>, Option<u64>) {
    let index = std::fs::File::open(path).ok().filter(|_| theta_save::native::is_theta_file(path)).and_then(|mut f| theta_save::native::Index::read(&mut f).ok());
    let Some(words) = index.and_then(|i| theta_save::enumerated::Words::of(&i)) else { return (vec![], None) };
    let mut out = vec![format!("the file holds a finished solve ({} iterations): \"load\" shows it without solving; these arguments solve the hand again from the start", words.iterations)];
    if !words.nodelocks.is_empty() {
        out.push("the file's nodelocks are not in these arguments".into());
    }
    if let Some(seats) = words.player_models.as_ref().and_then(|m| m["seats"].as_object()) {
        let who: Vec<String> = seats.iter().map(|(seat, m)| format!("{seat} plays as \"{}\"", theta_study::models::name_in_a_file(&m["model"]))).collect();
        out.push(format!("the file's player models are not in these arguments: {}", who.join(", ")));
    }
    (out, Some(words.seed))
}
