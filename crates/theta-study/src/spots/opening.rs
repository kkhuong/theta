//! Opening a `.theta` file of a heads-up spot: the one way in, for `postflop_load`, a spot read back after it was set aside (`Spot::reload`),
//! a ladder's copy and the solve cache's answers (packs and reports among them).
//!
//! **The order** (docs/reference/saves.md): read what the file says of how it was built ([`theta_postflop::save::Built`]); build that; put
//! the numbers in, every decision's shape checked; only then what today's settings ask for. Nothing of the tree or the storage is guessed
//! from the settings, the device, the tuning file or the memory of this machine: until 2026-12-25 they were, and a 16-bit spot solved on the
//! CPU did not open where its settings led to a GPU.
//!
//! What may still differ from the file: the storage, where the file's does not fit the memory limit and another holds its numbers (f32
//! averages into 16 bits, a last iterate into compact). The device: a kernel that needs the full tree writes it out when a solve goes on,
//! or the CPU goes on where both trees do not fit.
//!
//! A refusal is one of the list in `round_trip_tests.rs`; a new one fails that test until it is on the list with its reason.

use super::*;

/// `device`: where the reader wants a solve that goes on to run (None: as a new solve that names none). What the writer's settings said of a
/// device is not read: the file may come from another person's computer.
pub(super) fn load_native(path: &str, resolve_again: bool, device: Option<&str>) -> Result<Spot, String> {
    open(path, resolve_again, json!({"device": device}))
}

/// `spot`'s own file, written in this session (set aside, a ladder's copy), as this user's spot: with what they asked of their machine when they
/// solved or opened it. The file does not say it (docs/reference/saves.md); the open spot does.
pub(super) fn read_back(spot: &mut Spot, path: &str) -> Result<Spot, String> {
    let available = available_memory_mb(&mut spot.engine);
    let own = json!({
        "device": spot.spec["device"], "gpu_share": spot.spec["gpu_share"], "threads": (spot.threads > 0).then_some(spot.threads),
        // (Not less than a file opened without it gets: the spot was in memory, and a nodelock may have made its tree larger since.)
        "memory_mb": spot.memory_mb.map(|m| m.max(storage::default_limit_mb(available))),
    });
    let mut copy = open(path, false, own)?;
    copy.memory_mb = spot.memory_mb;
    Ok(copy)
}

/// `own`: the reader's settings of [`saving::MACHINE`], null where they gave none.
fn open(path: &str, resolve_again: bool, own: Value) -> Result<Spot, String> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| said::file(path, &e).text(format!("{path}: {e}")))?);
    let mut index = theta_postflop::save::Index::read(&mut file).map_err(|e| format!("{path}: {e}"))?;
    let meta = saved_meta(index.settings().clone());
    let mut spec = meta["spot"].clone();
    bunching::of_a_save(&mut spec);
    // A solve goes on, or is solved again, with the averaging weight it was started with, whatever is automatic now.
    weight::keep(&mut spec, index.averaging(&mut file).map_err(|e| format!("{path}: {e}"))?);
    without_machine(&mut spec);
    for (k, v) in own.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
        spec[k] = v.clone();
    }
    if resolve_again {
        // (A slower machine would stop earlier.)
        spec.as_object_mut().map(|m| m.shift_remove("time_limit"));
        spec["max_iterations"] = meta["iterations"].clone();
        spec["accuracy"] = json!(0);
        let a = SolveArgs { saved: true, ..crate::parse(&spec)? };
        return Ok(build_and_solve(&a, None)?.0);
    }
    let a: SolveArgs = crate::parse(&spec)?;
    let settings = spec_of(&a);
    let built = index.built(&mut file).map_err(|e| format!("{path}: {e}"))?;
    // A trusted read is walked in f32 with sums, and has rows of its own beside the tree.
    let after = index.trusted_read().map_err(|e| format!("{path}: {e}"))?.map_or(After::Any, |(hero, _)| After::TrustedRead(1 - hero));
    let (mut spot, _) = with_storage_for(after, || build_and_solve(&as_built(a, built), None))?;
    // The settings are the caller's still: what this file was built as is no wish for the next solve.
    spot.spec = settings;
    spot.engine.load_native(path).map_err(|e| format!("loading {path}: {e}"))?;
    spot.iterations = meta["iterations"].as_u64().unwrap_or(0);
    spot.locked = serde_json::from_value(meta["locked"].clone()).unwrap_or_default();
    spot.nodelocks.held = serde_json::from_value(meta["held"].clone()).unwrap_or_default();
    spot.nodelocks.stale = meta["stale"].as_str().map(String::from);
    spot.nodelocks.incentives = spot.engine.with_game(|g| g.incentives_set())?;
    spot.ladders = meta["ladders"].as_array().into_iter().flatten().cloned().map(saving::ladder_of_a_file).collect();
    spot.results = spot_results(&mut spot)?;
    spot.engine.release_pool();
    Ok(spot)
}

/// The settings `a` of a file with its tree and storage as `built`.
pub(super) fn as_built(mut a: SolveArgs, built: theta_postflop::save::Built) -> SolveArgs {
    (a.build_only, a.saved, a.opened) = (true, true, Some(built.averages));
    (a.isomorphic, a.dead_rivers) = (Some(built.isomorphic), Some(built.dead_rivers));
    // A file from before 2026-12-25 names no storage: the settings may, and "auto" chose compact where the rows are a last iterate and
    // low_memory was not asked for.
    let asked = a.storage.clone().filter(|s| s != "auto");
    let low = a.low_memory == Some(true);
    let storage = match built.storage {
        Some("low_memory") => {
            a.low_memory = Some(true);
            Some("f32")
        }
        Some(s) => {
            a.low_memory = Some(false);
            Some(s)
        }
        None if asked.is_none() && !low => Some(if built.averages || built.anywhere { "f32" } else { "compact" }),
        None => None,
    };
    if let Some(s) = storage {
        a.storage = Some(s.into());
    }
    a
}
