//! Opening a `.theta` file of a 2-way spot: the one way in, for `postflop_load`, a spot read back after it was set aside (`Spot::reload`),
//! a ladder's copy and the solve cache's answers (packs and reports among them).
//!
//! **The order** (docs/reference/saves.md): read what the file says of how it was built ([`theta_postflop::save::Built`]); build that; put
//! the numbers in, every decision's shape checked; only then what today's settings ask for. Nothing of the tree or the storage is guessed
//! from the settings, the device, the tuning file or the memory of this machine: until 2026-12-25 they were, and a 16-bit spot solved on the
//! CPU did not open where its settings led to a GPU.
//!
//! What may still differ from the file: the storage, where the file's does not fit the memory limit and another holds its numbers (f32
//! averages into 16 bits, a last iterate into compact): every answer on the spot says so (`storage_note`), and its next file (`changes`). The device: a kernel that needs the full tree writes it out when a solve goes on,
//! or the CPU goes on where both trees do not fit.
//!
//! A refusal is one of the list in `round_trip_tests.rs`; a new one fails that test until it is on the list with its reason.

use super::notes::file_info;
use super::*;

/// `device`: where the reader wants a solve that goes on to run (None: as a new solve that names none). What the writer's settings said of a
/// device is not read: the file may come from another person's computer.
#[cfg(test)]
pub(super) fn load_native(path: &str, resolve_again: bool, device: Option<&str>) -> Result<Spot, String> {
    open(path, resolve_again, false, json!({"device": device}), false, false)
}

/// A file's strategies alone, to study: in the smallest memory there is for them, whatever the file holds.
fn load_for_study(path: &str, device: Option<&str>) -> Result<Spot, String> {
    open(path, false, false, json!({"device": device}), false, true)
}

/// `spot`'s own file, written in this session (set aside, a ladder's copy), as this user's spot: with what they asked of their machine when they
/// solved or opened it. The file does not say it (docs/reference/saves.md); the open spot does.
pub(super) fn read_back(spot: &Spot, path: &str) -> Result<Spot, String> {
    let threads = (spot.threads > 0).then_some(spot.threads);
    let copy = open(path, false, false, json!({"device": spot.spec["device"], "gpu_share": spot.spec["gpu_share"], "threads": threads, "memory_mb": spot.memory_mb}), true, false)?;
    // (An answer of the solve cache goes on from the start by itself, and so does its copy.)
    Ok(Spot { from_cache: spot.from_cache, ..copy })
}

/// `own`: the reader's settings of [`saving::MACHINE`], null where they gave none. `held`: it was in memory in this session. `study`: the
/// strategies alone. `plain`: solved again without the file's nodelocks, bonuses and trusted read.
pub(super) fn open(path: &str, resolve_again: bool, plain: bool, own: Value, held: bool, study: bool) -> Result<Spot, String> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| said::file(path, &e).text(format!("{path}: {e}")))?);
    let index = theta_postflop::save::Index::read(&mut file).map_err(|e| format!("{path}: {e}"))?;
    let meta = index.settings().clone();
    let mut spec = meta["spot"].clone();
    bunching::of_a_save(&mut spec);
    let inputs = resolved::Inputs::parse(&meta["inputs"]).map_err(|e| format!("{path}: {e}"))?;
    // The board, the pot and the stack are the list's, in the words of the form where they are the same.
    let (board, pot, stack) = known(&mut spec.clone(), &index.meta).and_then(|(a, _)| inputs.typed(&a)).map_err(|e| format!("{path}: {e}"))?;
    (spec["board"], spec["pot"], spec["stack"]) = (json!(board), json!(pot), json!(stack));
    inputs.blinds()?.put_back(&mut spec);
    // Solved without the players who folded: so it is again, whatever the spot's seats would say to a new solve.
    if inputs.nobody_folded() && spec["bunching"].is_null() {
        spec["bunching"] = json!("none");
    }
    let inputs = Some(Arc::new(inputs));
    // A solve goes on, or is solved again, by the method it was started with, whatever is automatic now.
    weight::as_solved(&mut spec, index.method(), ["low_memory", "compact", "compact_avg"].contains(&index.meta["storage"].as_str().unwrap_or_default())).map_err(|e| format!("{path}: {e}"))?;
    let unpruned = weight::prune_as_run(&mut spec);
    without_machine(&mut spec);
    for (k, v) in own.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
        spec[k] = v.clone();
    }
    // A solve goes on by the rule and to the accuracy it was solved by.
    let (aim, stopped_by) = aim::Aim::of_file(&meta["target"], path)?;
    if resolve_again {
        // (What was typed stays what the spot says, as after a plain opening.)
        let settings = spec_of(&known(&mut spec.clone(), &index.meta)?.0);
        // (A slower machine would stop earlier.)
        spec.as_object_mut().map(|m| m.shift_remove("time_limit"));
        let goal = aim.goal(None, None, spec["board"].as_str().unwrap_or_default());
        (spec["accuracy"], spec["max_iterations"]) = (json!(goal.accuracy), json!(goal.max));
        let (a, passed_over) = known(&mut spec, &index.meta)?;
        let trusted = index.trusted_read().map_err(|e| format!("{path}: {e}"))?.filter(|_| !plain);
        // What the file has put on the game, read in the least memory (a trusted read's walk and Pio's algorithms need the rows as they are).
        let fast = a.algorithm.as_deref().is_none_or(|x| x == "theta");
        let (again, lost) = if plain {
            (None, None)
        } else {
            let from = |study: bool| open(path, false, false, json!({"device": "cpu", "memory_mb": own["memory_mb"]}), false, study);
            let mut file = from(fast && trusted.is_none());
            if fast && trusted.is_none() && file.as_ref().is_ok_and(|f| f.engine.may_edit_locks().is_err()) {
                // (A lock of a raw command has its row in the strategies only, which are rounded there.)
                file = from(false);
            }
            resolve::of_file(file, || {
                let bonuses: Vec<&str> = index.meta["incentives"].as_array().into_iter().flatten().filter_map(|x| x["line"].as_str()).collect();
                let bonuses = (index.meta["incentives"].as_array().is_some_and(|l| !l.is_empty())).then(|| format!("the bonuses on actions ({})", bonuses.join(", ")));
                let trust = trusted.map(|(hero, p)| format!("the trusted read ({}, {} %)", ["OOP", "IP"][hero], (p * 1000.0).round() / 10.0));
                // (Its lines as the operations name them.)
                let mut own = meta.clone();
                own["locked"] = ["locked", saving::RAW].iter().flat_map(|k| meta[*k].as_array().into_iter().flatten()).filter_map(|l| theta_postflop::save::own_name(l.as_str()?).ok()).collect();
                resolve::named(&own).into_iter().chain(bonuses).chain(trust).collect()
            })?
        };
        let same_game = !plain && lost.is_none();
        let a = SolveArgs { saved: true, again, inputs, accuracy_of: Some(stopped_by), ..a };
        let after = trusted.map_or(After::Any, |(hero, _)| After::TrustedRead(1 - hero));
        let (mut spot, run) = with_storage_for(after, || aim::to_the_end(&a, goal))?;
        spot.spec = settings;
        spot.run_on_opening = Some(run);
        if same_game {
            spot.ladders = ladders(&meta)?;
        }
        let now = spot.engine.with_game(|g| g.storage_name())?;
        spot.pace = Some(pace::Pace::of_file(&meta["target"], path, index.meta["storage"] == now, spot.fast && spot.engine.last_iterate())?);
        let said = theta_runtime::file_notes::Notes::read(&index.meta).tournament;
        tournament(&mut spot, said)?;
        spot.file_notes.extend(passed_over);
        spot.file_notes.extend(lost.into_iter().chain(unpruned));
        return Ok(spot);
    }
    let (a, passed_over) = known(&mut spec, &index.meta)?;
    let settings = spec_of(&a);
    let a = SolveArgs { inputs, accuracy_of: Some(stopped_by), ..a };
    let full = !index.strategies_only();
    let mut built = index.built().map_err(|e| format!("{path}: {e}"))?;
    let studied = |b: theta_postflop::save::Built| theta_postflop::save::Built { storage: None, averages: false, anywhere: true, ..b };
    if study {
        built = studied(built);
    }
    // A trusted read is walked in f32 with sums, and has rows of its own beside the tree.
    let after = index.trusted_read().map_err(|e| format!("{path}: {e}"))?.map_or(After::Any, |(hero, _)| After::TrustedRead(1 - hero));
    let args = SolveArgs { held, ..as_built(a.clone(), built) };
    let was = solved_in(&args);
    let (mut spot, _) = with_storage_for(after, || build_and_solve(&args, None)).map_err(|e| {
        let smaller = (full && !study).then(|| SolveArgs { held, ..as_built(a, studied(built)) });
        too_large(path, &args, smaller.as_ref(), after, e)
    })?;
    // The settings are the caller's still: what this file was built as is no wish for the next solve.
    spot.spec = settings;
    spot.aim = aim;
    if study { spot.engine.load_strategies(path) } else { spot.engine.load_native(path) }.map_err(|e| format!("loading {path}: {e}"))?;
    if spot.fast {
        spot.engine.look_for_raw_locks()?;
        let storage = spot.engine.with_game(|g| g.storage_name())?;
        if ["16bit", "compact", "compact_avg"].contains(&storage) && spot.engine.holds_hands()? {
            spot.file_notes.push(format!("some hands are held by a PioSolver command (combo_lock_node), which storage {storage} keeps only roughly while the spot solves on: solve it again in f32 with postflop_lock"));
        }
    } else {
        // (theta's own kernel reads the held hands from the tree, and its spots keep no state of Pio's.)
        spot.engine.take_frozen_hands();
    }
    if study && full {
        spot.study_of = theta_runtime::tempdir::canonical(path.as_ref()).ok();
        spot.file_notes.push(format!("opened to study: the strategies alone, held in {}; the file itself has the full solve", spot.engine.with_game(|g| g.storage_name())?));
    }
    // Another storage than the file's: only for want of memory, and never without a word.
    let now = spot.engine.with_game(|g| g.storage_name())?;
    if !built.anywhere && was != now {
        let why = "it does not fit the memory limit here";
        spot.engine.with_game(|g| g.notes.changed(u64::from(g.iteration), "storage", was, now, why))?;
        spot.storage_note = Some(format!("solved in storage {was} and opened in {now}, as {was} does not fit the memory limit: the numbers are rounded, the file keeps the exact ones"));
    }
    if let Some(why) = unpruned {
        spot.engine.with_game(|g| g.notes.changed(u64::from(g.iteration), "pruning", "on", "off", &why))?;
        spot.file_notes.push(why);
    }
    spot.pace = Some(pace::Pace::of_file(&meta["target"], path, built.anywhere || was == now, spot.fast && spot.engine.last_iterate())?);
    spot.file_notes.extend(passed_over);
    spot.file_notes.extend(index.remarks.as_ref().err().cloned());
    spot.file_notes.extend(theta_runtime::file_notes::newer_writer(&index.meta));
    let said = spot.engine.with_game(|g| std::mem::take(&mut g.notes.tournament))?;
    tournament(&mut spot, said)?;
    spot.iterations = meta["iterations"].as_u64().unwrap_or(0);
    let own = theta_postflop::save::own_name;
    let lines = |k: &str| {
        let unread = |_| said::file_unreadable(path).text(format!("{path}: the list of the decisions {k} cannot be read"));
        serde_json::from_value::<Vec<String>>(meta[k].clone()).map_err(unread)?.iter().map(|l| own(l)).collect::<Result<Vec<_>, _>>()
    };
    spot.locked = lines("locked")?;
    spot.nodelocks.held = lines("held")?;
    spot.nodelocks.stale = meta["stale"].as_str().map(String::from);
    spot.nodelocks.model = meta[saving::MODEL].is_object().then(|| {
        let mut model = meta[saving::MODEL].clone();
        model["name"] = json!(crate::models::name_in_a_file(&model["name"]));
        model
    });
    spot.file_notes.extend(saving::model_note(&meta));
    spot.nodelocks.incentives = spot.engine.with_game(|g| g.incentives_set())?;
    spot.ladders = ladders(&meta)?;
    spot.results = spot_results(&mut spot)?;
    let paid_otherwise = paid_otherwise(&meta["pot_worth"], &spot)?;
    let as_paid = paid_otherwise.is_none();
    spot.file_notes.extend(paid_otherwise);
    if as_paid && full && !study && built.anywhere == false && was == now && spot.nodelocks.stale.is_none() {
        spot.file_notes.extend(measured_otherwise(&meta["results"], &spot));
    }
    if let Some(note) = spot.storage_note.as_mut().filter(|_| now == "16bit" && !spot.locked.is_empty()) {
        note.push_str(". Its nodelocks hold, and the CPU solves on with them; a new nodelock, and a GPU, need f32 (raise memory_mb)");
    }
    spot.engine.release_pool();
    Ok(spot)
}

/// The ladders a file keeps, as an open spot has them.
fn ladders(meta: &Value) -> Result<Vec<Value>, String> {
    let mut ladders = meta["ladders"].clone();
    saving::ladder_lines(&mut ladders, &theta_postflop::save::own_name)?;
    saving::ladder_players(&mut ladders, false);
    Ok(ladders.as_array().into_iter().flatten().cloned().map(saving::ladder_of_a_file).collect())
}

/// What each player has when the pot is lost and won, as the file says it and as this program pays it: a prize or a stack that went astray, or a payoff
/// model computed otherwise since. Said and not refused, as every release opens the files of those before it. A millionth of what the pot is worth is
/// no rounding between machines; of files of strategies too, whose results are not compared.
fn paid_otherwise(said: &Value, spot: &Spot) -> Result<Option<String>, String> {
    let Some(p) = &spot.payoffs else { return Ok(None) };
    let now = p.pot_worth(spot.pot)?;
    for ((i, who), end) in ["OOP", "IP"].iter().enumerate().flat_map(|x| ["won_by", "all_in_won_by"].map(|k| (x, k))) {
        let of = |v: &Value, w: usize, i: usize| v[end][w][i].as_f64().ok_or("the file does not say what the pot is worth (pot_worth)");
        let (lost, won) = (of(&now, 1 - i, i)?, of(&now, i, i)?);
        let (their_lost, their_won) = (of(said, 1 - i, i)?, of(said, i, i)?);
        let least = 1e-6 * (won - lost).abs().max(1e-3 * won.abs());
        if (lost - their_lost).abs() > least || (won - their_won).abs() > least {
            return Ok(Some(format!(
                "this Theta pays the ends otherwise than the one that solved the file: {who} has {their_won:.4} with the pot won{} and {their_lost:.4} with it lost there, {won:.4} and {lost:.4} here. All EVs and the accuracy shown are measured by this Theta's; the strategies are the ones that fitted the old values: solve on, or solve the spot again",
                if end == "won_by" { "" } else { " all-in" }
            )));
        }
    }
    Ok(None)
}

/// The file's results against those measured on opening: the same strategies in the same storage give the same numbers, unless this program pays the
/// ends or counts the folded hands otherwise than the one that solved it. A thousandth of the pot is no rounding.
fn measured_otherwise(said: &Value, spot: &Spot) -> Option<String> {
    let now = json!({"ev": spot.results.ev, "exploitability": spot.results.exploitability});
    let pairs = [(&said["ev"][0], &now["ev"][0]), (&said["ev"][1], &now["ev"][1]), (&said["exploitability"], &now["exploitability"])];
    let off = pairs.iter().filter_map(|(a, b)| Some((a.as_f64()? - b.as_f64()?).abs())).fold(0.0, f64::max);
    (off > 1e-3 * spot.scale).then(|| format!(
        "this Theta reads other values from the file than the one that solved it (up to {:.2} % of the pot): its payoffs or its count of the folded hands are others now. The strategies are the ones that fitted the old values: solve on, or solve the spot again",
        off / spot.scale * 100.0
    ))
}

/// `e`, where it says that the tree of `path` does not fit, in the words of somebody who opens a file: its bets are what they are. What each
/// storage that holds its numbers takes, and `smaller`, the strategies alone, where they fit.
fn too_large(path: &str, args: &SolveArgs, smaller: Option<&SolveArgs>, after: After, e: String) -> String {
    use theta_runtime::fault;
    if !fault::of(&e).is_some_and(|f| f.code == fault::Code::Memory) {
        return e;
    }
    let size = |a: &SolveArgs| {
        let est = with_storage_for(after, || build_and_solve(&SolveArgs { estimate_only: true, build_only: false, ..a.clone() }, None)).ok()?.1["estimate"].take();
        Some((est["memory_bytes"].as_f64()? / 1e6, est["memory_limit"].as_f64()? / 1e6, est["storage"].as_str().unwrap_or("f32").to_string()))
    };
    let Some((_, limit, _)) = size(args) else { return e };
    // (f32, 16 bits and compact by name: which of them hold this file is `build_and_solve`'s to say.)
    let mut sizes: Vec<(f64, String)> = ["f32", "16bit", "compact"].iter()
        .filter_map(|s| {
            let (mb, _, got) = size(&SolveArgs { storage: Some(s.to_string()), low_memory: args.low_memory.filter(|_| *s == "f32"), memory_mb: Some(1e9), ..args.clone() })?;
            (got == *s && !(*s == "compact" && args.opened == Some(true))).then_some((mb, got))
        })
        .collect();
    sizes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let least = sizes.last().map_or(0.0, |s| s.0);
    let list: Vec<String> = sizes.iter().map(|(mb, s)| format!("{mb:.0} MB in {s}")).collect();
    let study = smaller.and_then(size).filter(|(mb, limit, _)| mb <= limit);
    let instead = match &study {
        Some((mb, _, storage)) => format!("; its strategies alone, to study, fit ({mb:.0} MB in {storage}): postflop_load with contents \"strategy\""),
        None => String::new(),
    };
    let said = fault::said::memory_file(least, limit);
    // (The field: the app then asks whether to open it so.)
    if study.is_some() { said.field("contents") } else { said }.text(format!(
        "{path}: its tree needs {}, more than the memory limit {limit:.0} MB (THETA_MEMORY_MB, or the memory available){instead}. Else close other spots, or open it on a computer with more memory",
        list.join(" or ")
    ))
}

/// The settings of a file, and what of them was passed over (`file_notes::unknown_setting`).
fn known(spec: &mut Value, meta: &Value) -> Result<(SolveArgs, Vec<String>), String> {
    let mut notes = vec![];
    loop {
        let e = match crate::parse(spec) {
            Ok(a) => return Ok((a, notes)),
            Err(e) => e,
        };
        let name = e.split("unknown field `").nth(1).and_then(|r| r.split('`').next()).map(String::from);
        let Some(name) = name else { return Err(e) };
        if spec.get(&name).is_none() {
            // (Inside another setting: nothing there can be passed over.)
            return Err(theta_runtime::file_notes::unknown_setting(&Value::Null, &name).unwrap_err());
        }
        notes.push(theta_runtime::file_notes::unknown_setting(meta, &name)?);
        spec.as_object_mut().map(|m| m.shift_remove(&name));
    }
}

/// The tournament in words as the settings give it; `said`, the file's own, adds what only it knows. Where the two differ, a note.
fn tournament(spot: &mut Spot, said: Value) -> Result<(), String> {
    let built = spot.payoffs.as_ref().map_or(Value::Null, |p| p.tournament(false, &said));
    if !said.is_null() {
        spot.file_notes.extend(theta_preflop::named::differs(&said, &built));
    }
    spot.engine.with_game(|g| g.notes.tournament = built)
}

/// The storage a file with the settings `a` ([`as_built`]) was solved in. (Pio's algorithms know no other than f32.)
fn solved_in(a: &SolveArgs) -> &'static str {
    let fast = a.algorithm.as_deref().is_none_or(|x| x == "theta");
    match Storage::parse(a.storage.as_deref()) {
        Ok(Some(s)) if fast && s != Storage::F32 => s.name(),
        _ if fast && a.low_memory == Some(true) => "low_memory",
        _ => "f32",
    }
}

/// The settings `a` of a file with its tree and storage as `built`.
pub(super) fn as_built(mut a: SolveArgs, built: theta_postflop::save::Built) -> SolveArgs {
    (a.build_only, a.saved, a.opened) = (true, true, Some(built.averages));
    (a.isomorphic, a.dead_rivers) = (Some(built.isomorphic), Some(built.dead_rivers));
    // (None: strategies alone, for viewing: what the settings ask for, else f32.)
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
        None if asked.is_none() && !low => Some("f32"),
        None => None,
    };
    if let Some(s) = storage {
        a.storage = Some(s.into());
    }
    a
}

// ---------------------------------------------------------------- postflop_load

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoadArgs {
    file: String,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    resolve: bool,
    #[serde(default)]
    plain: bool,
    #[serde(default)]
    hands: bool,
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    contents: Option<String>,
}

pub fn load_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["file"], "properties": {
        "file": {"type": "string", "description": "A .theta file (theta's postflop save)."},
        "handle": {"type": "string", "description": "Name to keep it under (default pf1, pf2, ..., on a server with an end of its own for each start)."},
        "resolve": {"type": "boolean", "default": false, "description": "Instead of reading the saved strategies, solve the spot again from the saved settings, to the accuracy the file was solved to (its last solve's; one that ran its iterations out: the accuracy it had reached) by the same rule and with at least its iteration limit, with the averaging weight it was solved with (cfr_variant). The spot is solved as the file has it: its nodelocks (a player model's too), bonuses (postflop_incentives) and trusted read hold. A file whose tree is not the one its settings give today (it is refused on opening) is solved from the settings alone, and the answer's file_info.notes name the nodelocks, bonuses and trusted read that were not taken over."},
        "plain": {"type": "boolean", "default": false, "description": "With resolve: solve the game alone, without the file's nodelocks, bonuses and trusted read."},
        "hands": {"type": "boolean", "default": false},
        "contents": {"type": "string", "enum": ["strategy"], "description": "Of a .theta file: open the strategies alone, to study, though it holds the full solve. For a tree that does not fit the memory: strategies take the least (about a quarter of f32). Nothing can be solved on from it but from the start; the file is not changed."},
        "device": {"type": "string", "enum": ["auto", "cpu", "gpu", "gpu_only", "both"], "description": "Where a solve that goes on from the file runs (resolve, a nodelock), as postflop_solve's device; default auto. Reading needs no GPU. The file does not choose: it may come from another computer."},
    }})
}

pub fn load(args: &Value) -> Result<Output, String> {
    let a: LoadArgs = crate::parse(args)?;
    cfr_parked::opens(&a.file)?;
    load_any(a)
}

pub(super) fn load_any(a: LoadArgs) -> Result<Output, String> {
    if a.plain && !a.resolve {
        return Err("plain goes with resolve: true (an opened file has what it has; postflop_lock unlock_all takes nodelocks off)".into());
    }
    let spot = match a.contents.as_deref() {
        None => load_spot_as(&a.file, a.resolve, a.plain, a.device.as_deref())?,
        Some("strategy") if a.resolve => return Err("contents \"strategy\" reads the file, resolve solves it again: one of them".into()),
        Some("strategy") if theta_save::native::is_theta_file(&a.file) => load_for_study(&a.file, a.device.as_deref())?,
        Some("strategy") => return Err(format!("{}: contents is for .theta files (a .cfr has strategies only)", a.file)),
        Some(other) => return Err(format!("contents {other:?}: \"strategy\", or leave it out")),
    };
    opened(&a, spot)
}

/// `postflop_load` of a file of the solve cache: the answer of a solve, which goes on from the start where the file is a fast pack's.
pub fn load_cached(args: &Value) -> Result<Output, String> {
    let a: LoadArgs = crate::parse(args)?;
    cfr_parked::opens(&a.file)?;
    let mut spot = load_spot(&a.file, a.resolve, a.device.as_deref())?;
    spot.from_cache = true;
    opened(&a, spot)
}

fn opened(a: &LoadArgs, mut spot: Spot) -> Result<Output, String> {
    let handle = a.handle.clone().filter(|h| !h.trim().is_empty()).unwrap_or_else(new_handle);
    let root = node_report(&mut spot, "r:0", vec![], a.hands)?;
    let mut out = results_json(&spot);
    out["handle"] = json!(handle);
    out["pot"] = json!(spot.pot);
    out["stack"] = json!(spot.stack);
    out["board"] = json!(spot.board);
    // What a solve again goes to where its call names no number (the app fills its form with it).
    let goal = spot.goal(None, None);
    out["target"] = json!({"accuracy_pct": goal.accuracy, "accuracy_of": spot.stops_by(), "max_iterations": goal.max, "from": goal.from});
    out["spot"] = spot.spec.clone();
    // (Under chip EV the rules change nothing after the flop.)
    if let Some(rules) = spot.inputs.as_ref().and_then(|i| i.rules_of_payoffs()).and_then(crate::rules::of_a_file) {
        out["spot"]["rules"] = rules;
    }
    // The averaging weight of what was read or solved again, as run.cfr_variant of a solve; not where a .cfr does not say it.
    if let Some(v) = weight::named(&spot)? {
        out["cfr_variant"] = json!(v);
    }
    out["file_info"] = file_info(&spot)?;
    let mut text = format!("{}\n\n{}", results_text(&spot, &handle), node_text(&root));
    let warnings: Vec<String> = spot.nodelocks.guessed.clone().into_iter().chain(super::notes::of_the_mix(&spot)?).collect();
    if !warnings.is_empty() {
        warnings.iter().for_each(|w| text.push_str(&format!("\nwarning: {w}")));
        out["warnings"] = json!(warnings);
    }
    out["root"] = root;
    if let Some(run) = spot.run_on_opening.take() {
        crate::accuracy::went_to(&run).into_iter().for_each(|l| text.push_str(&format!("\n{l}")));
        out["run"] = run;
    }
    let model = spot.nodelocks.model.clone();
    let handle = register(Some(handle), spot);
    super::as_model::opened(&handle, model.as_ref());
    Ok(Output { json: out, text })
}
