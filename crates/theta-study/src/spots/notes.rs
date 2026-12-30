//! What a spot's files say beside its game (`theta_runtime::file_notes`): the machines it ran on, what changed on the way, whether there is
//! anything to go on from; and the game in words for a report's file.

use super::*;

/// The strategies of a file saved small are no solve to go on from: refused, with the way out. What the solve cache opened (a fast pack's
/// answer) is nobody's file: true, it is solved again from the start.
pub(super) fn may_solve_on(spot: &Spot, max: u64) -> Result<bool, String> {
    let notes = match spot.fast && max > 0 {
        true => spot.engine.with_game(|g| g.notes.clone())?,
        false => return Ok(false),
    };
    match notes.may_solve_on("postflop_resolve with from_start solves the spot again from the start, its nodelocks kept (or postflop_load with resolve)") {
        Err(why) if !spot.from_cache => Err(why),
        refused => Ok(refused.is_err()),
    }
}

/// Notes the run for the spot's files (`theta_runtime::file_notes`): the machine, and what changed on the way.
/// `from`: the iteration it began at; `reduced`: whether the tree was reduced then.
pub(super) fn note_run(spot: &mut Spot, run: &Value, from: u64, reduced: bool) {
    let said = |k: &str| run[k].as_str().map(String::from);
    let device = said("device").unwrap_or_else(|| "cpu".into());
    let on_gpu = device != "cpu";
    let algorithm = match spot.fast {
        true => spot.engine.cfr_variant().ok().map(|v| v.name()),
        false => spot.kept.typed.as_ref().and_then(|a| a.algorithm).map(Algorithm::name),
    };
    let stretch = theta_runtime::file_notes::Stretch {
        gpu: on_gpu.then(device::gpu_identity).flatten().map(|g| g.text),
        gpu_kernel: said("gpu_kernel"),
        not_on_the_gpu: said("device_note").filter(|_| !on_gpu),
        threads: device::solve_threads(spot.threads).0,
        memory_limit: theta_preflop::resources::memory_limit(None),
        unit: "iterations",
        algorithm: algorithm.map(String::from),
        iterations: (from, spot.kept.iterations),
        seconds: run["elapsed_ms"].as_f64().unwrap_or(0.0) / 1000.0,
        device,
    };
    // A GPU that was asked for, or was there, and did not solve; one that failed on the way.
    let asked = spot.kept.typed.as_ref().and_then(|a| a.device).filter(|d| d.names_gpu()).map(Wanted::name);
    let refused = match run["gpu_failure"]["error"].as_str() {
        Some(e) => Some((run["gpu_failure"]["device"].as_str().unwrap_or("gpu").to_string(), format!("the GPU failed, solved again from the start: {e}"))),
        None if !on_gpu && (asked.is_some() || run["device_warning"].is_string()) => said("device_note").map(|why| (asked.unwrap_or("gpu").to_string(), why)),
        None => None,
    };
    let _ = spot.engine.with_game(|g| {
        if let Some((was, why)) = refused {
            g.notes.changed(from, "device", &was, "cpu", &why);
        }
        if reduced && !g.is_isomorphic() {
            g.notes.changed(from, "tree", "reduced", "full", "the device solves the tree written out in full");
        }
        // (Going on by another method is one solve still: its averages are of both.)
        if let (Some(now), Some(was)) = (algorithm, g.notes.solved_with.last().and_then(|l| l["algorithm"].as_str()).map(String::from)) {
            if now != was && from > 0 {
                g.notes.changed(from, "algorithm", &was, now, "solved on by another method");
            }
        }
        g.notes.solved(stretch)
    });
}

/// Why a solve in a storage without averages stopped above its target, and the way out: one sentence in the answer (`run.last_iterate_note`).
/// None: it reached the target, had settled (it was asked to stop there) or was given none, or the storage keeps averages.
pub(super) fn last_iterate(spot: &Spot, run: &Value) -> Result<Option<String>, String> {
    let asked = run["target_exploitability_pct"].as_f64().unwrap_or(0.0) > 0.0;
    if !spot.fast || !asked || run["converged"] == true || run["cancelled"] == true || run["stopped_by"] == "settled" {
        return Ok(None);
    }
    let storage = spot.engine.with_game(|g| g.storage())?;
    if storage.has_sums() {
        return Ok(None);
    }
    // (16 bits take no nodelock.)
    let out = if spot.engine.has_nodelocks()? { "f32" } else { "f32, or 16bit where f32 does not fit," };
    Ok(Some(crate::spike_guard::last_iterate_text(storage.name(), out)))
}

/// The game of an open spot in words, as its file would name it, and its tournament: for a report's file.
pub(crate) fn in_words(handle: &str) -> Option<(Value, Value)> {
    let spot = get(handle).ok()?;
    let spot = spot.lock().unwrap();
    let mode = spot.kept.inputs.as_ref().map_or(theta_runtime::compat::name(), |i| i.rules());
    let settings = theta_postflop::file_words::Caller::beside(&json!({"spot": spot.kept.typed.as_ref().map(|a| a.said())}), spot.payoffs.as_ref().map(|p| p.in_words()), None, mode, Value::Null);
    spot.engine.with_game(|g| theta_postflop::save::named(g, &settings).map(|w| (w, g.notes.tournament.clone()))).ok()?.ok()
}

/// What the spot's file says of itself: full or strategies only, the machines it was solved on, changes of method, the tournament.
/// A `.cfr` says none of it (its 16-bit strategies are gone on from as they always were).
pub(super) fn file_info(spot: &Spot) -> Result<Value, String> {
    let mut info = spot.engine.with_game(|g| g.notes.told())?;
    // What its last solve held the accuracy against (a file from before the setting: the mean).
    info[Rule::KEY] = json!(spot.stops_by());
    if !spot.file_notes.is_empty() {
        info["notes"] = json!(spot.file_notes);
    }
    Ok(info)
}

/// What the answer of `a`, solved in `spot`, warns of beside its device and its bunching: of a new solve, and of one that a Default call goes on with
/// from a Fast one (until 2026-12-28 that one said none of it).
pub(super) fn warnings(spot: &Spot, a: &SolveArgs) -> Result<Vec<String>, String> {
    let mut said = spot.payoffs.as_ref().map(|p| p.warnings.clone()).unwrap_or_default();
    if !spot.fast && a.stack >= 1.0 && a.stack.fract() != 0.0 {
        said.push(format!(
            "stack {}: Pio's algorithms build whole chips (UPI's set_eff_stack), so the all-in is {}; give amounts in smaller units or use algorithm \"theta\" for the exact stack",
            a.stack, tree_stack_of(a.stack)
        ));
    }
    said.extend(weight::asked_in_vain(a));
    // (A file's spot has the smallest bet it was solved with.)
    if a.inputs.is_none() && spot.engine.with_game(|g| theta_postflop::tree::smallest_bet_matters(&g.cfg))? {
        said.extend(super::min_bet::lifted(a.caps.as_ref().and_then(super::CapsArgs::smallest_bet), a.blinds()?));
    }
    said.extend(of_the_mix(spot)?);
    Ok(said)
}

/// What `spot`'s mix of options has to say for itself (theta-postflop `support::note`), of a new solve and of an opened file.
pub(super) fn of_the_mix(spot: &super::Spot) -> Result<Option<String>, String> {
    use theta_postflop::support::{note, Ask};
    if !spot.fast {
        return Ok(None);
    }
    let ask = spot.engine.with_game(|g| Ask::of(g))?;
    #[cfg(test)]
    let ask = PRETEND_UNTESTED.with(|p| p.get()).map_or(ask, |v| Ask { method: theta_postflop::support::Method::Two(v), ..ask });
    Ok(note(&ask))
}

#[cfg(test)]
thread_local! {
    /// The mix as if it had been solved by this variant: one no test has solved.
    pub(super) static PRETEND_UNTESTED: std::cell::Cell<Option<theta_postflop::kernel::CfrVariant>> = const { std::cell::Cell::new(None) };
}
