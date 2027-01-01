//! `postflop_load` with `resolve`: the saved spot solved again from the start, as the file has it. Until 2026-12-26 the settings alone were
//! solved: nodelocks, bonuses on actions and a trusted read were gone without a word, and the answer was the plain game's.

use super::*;

/// In the settings beside a `.cfr`: what the spot had that the file has not (`saving::left_out`).
pub(super) const LEFT_OUT: &str = "left_out";

/// The opened file `from` for [`put_back`]. None: nothing but its settings to go by.
pub(super) fn of(from: Spot) -> Result<Option<Arc<Mutex<Option<Spot>>>>, String> {
    let bare = !from.engine.has_nodelocks()? && from.engine.trust()?.is_none() && from.engine.with_game(|g| g.incentives_set().is_empty())? && from.file_notes.is_empty();
    Ok((!bare).then(|| Arc::new(Mutex::new(Some(from)))))
}

/// What [`of`] takes from an opened file, and a note where its tree is not the one its settings give today: what sits on a decision of another tree
/// has no place, so the settings alone are solved, and that is said. `named`: what the file says of itself was on it. Any other error stays one.
pub(super) fn of_file(opened: Result<Spot, String>, named: impl FnOnce() -> Vec<String>) -> Result<(Option<Arc<Mutex<Option<Spot>>>>, Option<String>), String> {
    let e = match opened {
        Ok(spot) => return Ok((of(spot)?, None)),
        Err(e) => e,
    };
    if theta_runtime::fault::of(&e).is_none_or(|f| f.code != theta_runtime::fault::Code::FileTree) {
        return Err(e);
    }
    let had = named();
    let had = if had.is_empty() { "It names no nodelocks, bonuses or trusted read".into() } else { format!("Not taken over: {}", had.join("; ")) };
    Ok((None, Some(format!("solved again from its settings alone: the file was solved on another tree than they give today. {had}"))))
}

/// The nodelocked decisions a file names (`locked`), with those in the settings `beside` a `.cfr`, and what they say it left out.
pub(super) fn named<'a>(locked: impl Iterator<Item = &'a String>, beside: &'a Value) -> Vec<String> {
    let mut at: Vec<&str> = locked.map(String::as_str).collect();
    let more: Vec<&str> = beside[cfr_locks::KEY].as_object().into_iter().flatten().map(|(p, _)| p.as_str()).filter(|p| !at.contains(p)).collect();
    at.extend(more);
    let locks = (!at.is_empty()).then(|| match at.len() {
        n @ ..=30 => format!("the nodelock{} at {}", if n == 1 { "" } else { "s" }, at.join(", ")),
        n => format!("the nodelocks at {} and {} more decisions", at[..30].join(", "), n - 30),
    });
    let left = beside[LEFT_OUT].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from);
    locks.into_iter().chain(left).collect()
}

/// The error `e` of the file's lock at `path`: where the storage takes no nodelock, with what the caller can do (the storage is the file's).
fn no_room(path: &str, e: String) -> String {
    if theta_runtime::fault::of(&e).is_none_or(|f| f.code != theta_runtime::fault::Code::StorageLock) {
        return e;
    }
    theta_runtime::fault::said::storage_lock()
        .text(format!("{path} is locked by a PioSolver command in the file, and a spot solved again in the file's storage cannot hold that lock: with plain: true it is solved without the file's locks"))
}

/// Puts everything `from` has nodelocked, its bonuses and its trusted read on `spot`, the same tree not solved yet.
pub(super) fn put_back(spot: &mut Spot, mut from: Spot) -> Result<(), String> {
    let paths = from.engine.locked_paths()?;
    // A lock of a raw command of Pio's comes back as Theta's nodelock, as from a `.cfr`: a spot has one kind only (`Engine::may_edit_locks`).
    let raw = from.fast && from.engine.may_edit_locks().is_err();
    if spot.fast {
        spot.engine.with_game(|g| from.engine.with_game(|f| g.attach_from(f)))???;
        if raw {
            // (Copied with the rest, and its hands would go on not learning beside the nodelock.)
            spot.engine.with_game(theta_postflop::locks::clear_pios)?;
        }
    } else if paths.iter().any(|p| p.split(':').any(lock::is_card_name)) {
        // As `postflop_lock` does: the lock's own command goes to the twin card, the strategy's stays.
        spot.engine.tell_twin_cards_apart();
    }
    let mut now_thetas = vec![];
    for path in &paths {
        let theirs = from.engine.lock_at(path)?;
        if spot.fast && theirs.is_some() {
            continue;
        }
        // Pio's locks hold the play a hand has: on a tree not solved yet, that is the file's.
        let (rows, hands) = match theirs {
            Some((rows, mask)) => (rows, Some(mask)),
            None => (from.strategy(path)?, from.engine.pio_lock_at(path)?.map(|held| (0..NUM_COMBOS).map(|i| held.contains(&i)).collect())),
        };
        if spot.fast {
            spot.engine.fast_lock(path, &rows, hands.as_deref()).map_err(|e| no_room(path, e))?;
            now_thetas.push(path.clone());
            continue;
        }
        let numbers: Vec<String> = rows.iter().flatten().map(|x| if x.is_finite() { x.to_string() } else { "0".into() }).collect();
        spot.engine.cmd(&format!("set_strategy {path} {}", numbers.join(" ")))?;
        let player = spot.engine.with_game(|g| g.strategy_at(path).map(|x| x.0))??;
        let part = match &hands {
            Some(mask) => !spot.engine.dealt_hands(path, player)?.iter().all(|&i| mask[i]),
            None => false,
        };
        match hands.filter(|_| part) {
            Some(mask) => {
                let mask: Vec<&str> = mask.iter().map(|x| if *x { "1" } else { "0" }).collect();
                spot.engine.cmd(&format!("combo_lock_node {path} {}", mask.join(" ")))?;
            }
            None => drop(spot.engine.cmd(&format!("lock_node {path}"))?),
        }
    }
    // What sits on the tree. The rest is [`the_rest`]'s, once the spot is solved. (No `..`: a new field is decided on in both.)
    let Kept { locked, held, model, typed: _, inputs: _, iterations: _, stale: _, ladders: _, target: _ } = from.kept;
    (spot.kept.locked, spot.kept.held, spot.kept.model) = (locked, held, model);
    if !now_thetas.is_empty() {
        spot.file_notes.push(format!("locked by a PioSolver command in the file, nodelocked by Theta now: {}", now_thetas.join(", ")));
        let new: Vec<String> = now_thetas.into_iter().filter(|p| !spot.kept.locked.contains(p)).collect();
        spot.kept.locked.extend(new);
    }
    spot.nodelocks.guessed = from.nodelocks.guessed.take();
    spot.nodelocks.incentives = spot.engine.with_game(|g| g.incentives_set())?;
    spot.file_notes.extend(from.file_notes.drain(..).filter(|n| !n.starts_with("opened to study")));
    Ok(())
}

/// What a spot that was solved again has of its file's words beside what sits on the tree ([`put_back`]). `same_game`: with that; `storage`: the file's.
pub(super) fn the_rest(spot: &mut Spot, file: Kept, same_game: bool, storage: KeptIn) -> Result<(), String> {
    // Its own by now: the inputs (the same ones), the iterations, where its solve went, and nothing is stale.
    let Kept { typed, ladders, target: Target { pace, aim: _, rule: _ }, inputs: _, iterations: _, stale: _, locked: _, held: _, model: _ } = file;
    // (What was typed stays what the spot says, as after a plain opening.)
    spot.kept.typed = typed;
    if same_game {
        spot.kept.ladders = ladders;
    }
    let now = spot.engine.with_game(|g| g.storage())?;
    spot.kept.target.pace = if storage == now { pace } else { pace.in_another_storage(spot.last_iterate())? };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(more: Value) -> String {
        let mut v = json!({"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AcAd,KcQc,JcTc", "ip_range": "AhKs,QsQd,8h8d", "cap": 1,
            "bets": {"river": {"bet": "100", "raise": []}}, "bunching": "none", "device": "cpu", "threads": 1, "accuracy": 0.01, "max_iterations": 3000, "settle": false});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        register(None, build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0)
    }

    fn evs(v: &Value) -> [f64; 2] {
        ["oop", "ip"].map(|p| v["game_value"][p].as_f64().unwrap())
    }

    /// Nodelocks (a whole decision, some hands, one below another), a bonus, a trusted read; in every storage; from both kinds of file.
    #[test]
    fn a_file_solved_again_keeps_what_was_put_on_it() {
        let d = theta_runtime::tempdir::TempDir::new("resolve");
        let always = json!({"line": "check", "strategy": {"all": [0, 1]}});
        let some = json!({"line": "check", "partial": true, "strategy": {"QQ": [0, 1], "88": [0.4, 0.6]}});
        let mut wrong = vec![];
        for (name, more, locks, bonus, trust) in [
            ("a decision", json!({}), vec![always.clone()], false, false),
            ("some hands", json!({}), vec![some.clone()], false, false),
            ("two decisions", json!({}), vec![always.clone(), json!({"line": "", "strategy": {"all": [0.8, 0.2]}})], false, false),
            ("low memory", json!({"low_memory": true}), vec![always.clone()], false, false),
            ("rake", json!({"rake": {"fraction": 0.05, "cap": 1000}}), vec![always.clone()], false, false),
            ("ICM", json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [100, 100], "other_stacks": [100]}}), vec![always.clone()], false, false),
            ("pio_cfr", json!({"algorithm": "pio_cfr", "device": null}), vec![always.clone()], false, false),
            ("pio_cfr, some hands", json!({"algorithm": "pio_cfr", "device": null}), vec![some.clone()], false, false),
            ("a bonus", json!({}), vec![], true, false),
            ("a bonus in compact", json!({"storage": "compact"}), vec![], true, false),
            ("a trusted read", json!({}), vec![always.clone()], false, true),
        ] {
            let h = spot(more);
            for l in locks {
                let mut l = l.clone();
                l.as_object_mut().unwrap().extend(json!({"handle": h, "max_iterations": 3000, "accuracy": 0.01}).as_object().unwrap().clone());
                lock(&l).unwrap();
            }
            if bonus {
                incentives(&json!({"handle": h, "line": "check", "incentives": {"bet 100": 300}})).unwrap();
                run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.0, 3000, None, None).unwrap();
            }
            if trust {
                exploit::call("postflop_trust", &json!({"handle": h, "hero": "oop", "trust": 0.7, "max_iterations": 3000})).unwrap().unwrap();
            }
            let was = results_json(&get(&h).unwrap().lock().unwrap());
            for kind in ["theta", "cfr"] {
                let file = d.join(format!("x.{kind}")).to_string_lossy().into_owned();
                if cfr_parked::save(&json!({"handle": h, "save": file})).is_err() {
                    assert!(name.contains("compact") && kind == "cfr", "{name} {kind}");
                    continue;
                }
                let load = |more: Value| {
                    let mut v = json!({"file": file});
                    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                    cfr_parked::load(&v).unwrap().json
                };
                let (open, again, plain) = (load(json!({})), load(json!({"resolve": true})), load(json!({"resolve": true, "plain": true})));
                let far = |v: &Value| (0..2).map(|p| (evs(v)[p] - evs(&was)[p]).abs()).fold(0.0, f64::max) / was["pot_value"].as_f64().unwrap() * 100.0;
                let notes = |v: &Value| v["file_info"]["notes"].to_string();
                if kind == "cfr" && (bonus || trust) {
                    // Not in the format: said, on opening and on solving again.
                    if [&open, &again].iter().any(|v| !notes(v).contains("not in this .cfr")) {
                        wrong.push(format!("{name} {kind}: nothing said, {} {}", open["file_info"], again["file_info"]));
                    }
                } else if far(&again) > if bonus { 5.0 } else { 0.5 } {
                    // (After a bonus the average moves on slowly: solved from the start it is the nearer one.)
                    wrong.push(format!("{name} {kind}: {:?} saved, {:?} solved again", evs(&was), evs(&again)));
                }
                if name != "a trusted read" && far(&plain) < 1.0 {
                    wrong.push(format!("{name} {kind}: plain is {:?}, as {:?}", evs(&plain), evs(&was)));
                }
                let list = |v: &Value| get(v["handle"].as_str().unwrap()).unwrap().lock().unwrap().kept.locked.clone();
                if list(&again) != list(&open) || !list(&plain).is_empty() {
                    wrong.push(format!("{name} {kind}: listed {:?}, {:?} solved again, {:?} plain", list(&open), list(&again), list(&plain)));
                }
                for v in [open, again, plain] {
                    spots().remove(v["handle"].as_str().unwrap());
                }
            }
            spots().remove(&h);
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
