//! The one way to a spot's nodelocks and bonuses. Each function changes the tree and what the spot knows of it together, so that no nodelock can be in the
//! one and not in the other; what writes into the tree ([`super::tree`]) is private to this module's parent. What is attached by itself in
//! theta-postflop (a player model, by decisions; UPI's text) is brought in step here too.

use super::*;
use theta_postflop as tp;

/// Nodelocks the decision `path`: each hand of `hands` (all of them if None) plays its column of `rows`, action by action. The player model that played
/// there is kept, for when the nodelock is off again.
pub(in crate::spots) fn nodelock(
    spot: &mut Spot,
    path: &str,
    rows: &[Vec<f64>],
    hands: Option<&[bool]>,
    asked: Asked,
) -> Result<(), Error> {
    let model = model_beneath(spot, path)?;
    if spot.fast {
        spot.engine.fast_lock(path, rows, hands)?;
    } else {
        spot.engine.lock_by_command(path, rows, hands)?;
    }
    spot.kept.nodelocks.put(path, asked);
    if let Some(model) = model {
        spot.kept.nodelocks.was_put_over(path, model);
    }
    Ok(())
}

/// The same where nobody asked `postflop_lock` for it (a step of a ladder, a line held in a private copy): what was asked for there before stays known.
pub(in crate::spots) fn nodelock_unasked(
    spot: &mut Spot,
    path: &str,
    rows: &[Vec<f64>],
    hands: Option<&[bool]>,
) -> Result<(), Error> {
    let before = spot.kept.nodelocks.at(path);
    let asked = before.map_or(Asked::Unknown, |nodelock| nodelock.asked.clone());
    nodelock(spot, path, rows, hands, asked)
}

/// Takes the nodelock at `path` off, in the tree and off the list; the player model that was there before it plays again.
pub(in crate::spots) fn take_off(spot: &mut Spot, path: &str) -> Result<Then, Error> {
    if spot.fast && !spot.kept.nodelocks.has(path) && spot.engine.lock_at(path)?.is_some() {
        // (A model's play. Where the storage takes no nodelock neither undo nor the model could put it back.)
        spot.engine.with_game(|g| g.can_lock(path).map(|_| ()))??;
    }
    let model = spot
        .kept
        .nodelocks
        .at(path)
        .and_then(|nodelock| nodelock.model.clone());
    if !spot.fast {
        spot.engine.cmd(&format!("unlock_node {path}"))?;
    } else {
        spot.engine.fast_unlock(path)?;
    }
    spot.kept.nodelocks.keep(|other| other != path);
    let Some(player) = modelled_player(spot) else {
        return Ok(Then::Free);
    };
    if let Some(model) = &model {
        spot.engine.lock_as_it_was(path, model)?;
        return Ok(Then::Model);
    }
    let acts =
        matches!(spot.node(path)?, NodeKind::Decision { player: acts, .. } if acts == player);
    Ok(if acts {
        Then::FreeBesideTheModel
    } else {
        Then::Free
    })
}

/// Takes the lock that a command of Pio's set at `path` off a spot of Theta's kernel. (Nothing for undo: that knows Theta's nodelocks.)
pub(in crate::spots) fn take_pios_off(spot: &mut Spot, path: &str) -> Result<(), Error> {
    spot.engine.unlock_raw(path)?;
    spot.kept.nodelocks.keep(|other| other != path);
    Ok(())
}

/// Takes every nodelock off, each remembered in `edit`, and on a spot of Pio's algorithms what UPI commands locked beside them. The decisions, and what
/// is at each now.
pub(in crate::spots) fn take_all_off(
    spot: &mut Spot,
    edit: &mut Edit,
) -> Result<(Vec<String>, Vec<Then>), Error> {
    let paths = spot.kept.nodelocks.locked();
    if !spot.fast
        && paths
            .iter()
            .any(|path| path.split(':').any(super::is_card_name))
    {
        spot.engine.tell_twin_cards_apart();
    }
    let mut then = Vec::new();
    for path in &paths {
        edit.remember(spot, path)?;
        then.push(take_off(spot, path)?);
    }
    if !spot.fast {
        spot.engine.cmd("unlock_all")?;
    }
    Ok((paths, then))
}

/// Puts a decision back as `prior` recorded it.
pub(super) fn restore(spot: &mut Spot, prior: &Prior) -> Result<(), Error> {
    let path = &prior.path;
    // (Where only the bonus changed nothing is written: a storage that takes no nodelock can hold a model's.)
    let other_play = spot.engine.lock_at(path)? != prior.lock;
    match &prior.nodelock {
        Some(before) => {
            let lock = prior
                .lock
                .as_ref()
                .ok_or_else(|| Error::new(format!("{path}: the nodelock to undo to is gone")))?;
            let model = model_beneath(spot, path)?;
            if other_play {
                spot.engine.lock_as_it_was(path, lock)?;
            }
            spot.kept.nodelocks.put(path, before.asked.clone());
            if let Some(model) = model {
                spot.kept.nodelocks.was_put_over(path, model);
            }
        }
        None if spot.kept.nodelocks.has(path) => {
            take_off(spot, path)?;
        }
        // (A model's play that somebody took off. Without one, a model that came on since keeps its own.)
        None => {
            if let Some(lock) = prior.lock.as_ref().filter(|_| other_play) {
                spot.engine.lock_as_it_was(path, lock)?;
            }
        }
    }
    if spot.engine.incentives_at(path)? != prior.incentives {
        bonus(spot, path, prior.incentives.clone())?;
    }
    Ok(())
}

/// The bonus on each action of the decision `path` (`postflop_incentives`), or none.
pub(in crate::spots) fn bonus(
    spot: &mut Spot,
    path: &str,
    per_action: Option<Vec<f32>>,
) -> Result<(), Error> {
    let there = per_action.is_some();
    spot.engine.set_incentives(path, per_action)?;
    set_listed(&mut spot.nodelocks.incentives, path, there);
    Ok(())
}

/// Everything that is nodelocked or attached on `from` (its bonuses, a player model's decisions, a trusted read), on a private copy of it too.
pub(in crate::spots) fn copy_to(copy: &mut Spot, from: &Spot) -> Result<(), Error> {
    copy.engine.attach_from(&from.engine)?;
    copy.kept.nodelocks = from.kept.nodelocks.clone();
    copy.nodelocks.incentives = from.nodelocks.incentives.clone();
    Ok(())
}

/// Everything `from`, an opened file, has nodelocked, its bonuses and its trusted read on `spot`, the same tree not solved yet. The decisions that were
/// locked by a command of Pio's and are nodelocked by Theta now: a spot has one kind only (`Engine::may_edit_locks`).
pub(in crate::spots) fn take_over(spot: &mut Spot, from: &mut Spot) -> Result<Vec<String>, Error> {
    let paths = from.engine.locked_paths()?;
    let raw = from.fast && from.engine.may_edit_locks().is_err();
    if spot.fast {
        // (Not `Engine::attach_from`: it refuses a spot with Pio's locks, and here they are taken over below.)
        spot.engine
            .with_game(|g| from.engine.with_game(|f| g.attach_from(f)))???;
        if raw {
            // (Copied with the rest, and its hands would go on not learning beside the nodelock.)
            spot.engine.with_game(tp::locks::clear_pios)?;
        }
    } else if paths
        .iter()
        .any(|path| path.split(':').any(super::is_card_name))
    {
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
            Some((rows, hands)) => (rows, Some(hands)),
            None => {
                let held = from.engine.pio_lock_at(path)?;
                let flags = |held: Vec<usize>| {
                    (0..NUM_COMBOS)
                        .map(|combo| held.contains(&combo))
                        .collect::<Vec<bool>>()
                };
                (from.strategy(path)?, held.map(flags))
            }
        };
        if spot.fast {
            spot.engine
                .fast_lock(path, &rows, hands.as_deref())
                .map_err(|error| no_room(path, error.into()))?;
            now_thetas.push(path.clone());
            continue;
        }
        let player = spot
            .engine
            .with_game(|g| g.strategy_at(path).map(|at| at.0))??;
        let part = match &hands {
            Some(hands) => !spot
                .engine
                .dealt_hands(path, player)?
                .iter()
                .all(|&combo| hands[combo]),
            None => false,
        };
        spot.engine
            .lock_by_command(path, &rows, hands.as_deref().filter(|_| part))?;
    }
    (spot.kept.nodelocks, spot.kept.model) = (from.kept.nodelocks.clone(), from.kept.model.clone());
    now_thetas
        .iter()
        .for_each(|path| spot.kept.nodelocks.put_unknown(path));
    spot.nodelocks.guessed = from.nodelocks.guessed.take();
    the_trees_bonuses(spot)?;
    Ok(now_thetas)
}

/// The list of the bonuses, read from a tree that came with them.
pub(in crate::spots) fn the_trees_bonuses(spot: &mut Spot) -> Result<(), Error> {
    let mut listed = vec![];
    for path in spot.engine.with_game(|g| g.incentives_set())? {
        // (UPI can set a bonus of zeros only: that is none.)
        if spot.engine.incentives_at(&path)?.is_some() {
            listed.push(path);
        }
    }
    spot.nodelocks.incentives = listed;
    Ok(())
}

/// The error of a file's lock at `path`: where the storage takes no nodelock, with what the caller can do (the storage is the file's).
fn no_room(path: &str, error: String) -> String {
    if theta_runtime::fault::of(&error)
        .is_none_or(|fault| fault.code != theta_runtime::fault::Code::StorageLock)
    {
        return error;
    }
    theta_runtime::fault::said::storage_lock()
        .text(format!("{path} is locked by a PioSolver command in the file, and a spot solved again in the file's storage cannot hold that lock: with plain: true it is solved without the file's locks"))
}

/// After UPI commands, which may have done anything to the tree: what the spot knows is what the tree still has. Of a tree that is another one now than
/// the one numbered `tree` (`Engine::tree_number`), nothing: no nodelock, model, bonus or ladder, and no edit to undo.
pub(in crate::spots) fn after_upi(spot: &mut Spot, handle: &str, tree: u64) -> Result<(), Error> {
    if spot.engine.tree_number() != tree {
        // (No `..`: of a new field it is decided here whether it goes with the tree.)
        let Kept {
            nodelocks,
            model,
            ladders,
            stale,
            iterations,
            typed: _,
            inputs: _,
            target: _,
        } = &mut spot.kept;
        (*nodelocks, *model, *ladders, *stale, *iterations) = Default::default();
        spot.nodelocks = Book::default();
        crate::spots::as_model::forget(handle);
        return Ok(());
    }
    // (A command that solves in the background has the tree: then it is not read, and nothing was nodelocked either.)
    let had = !spot.kept.nodelocks.is_empty();
    if had && spot.fast {
        if !spot
            .engine
            .game(|g| tp::locks::has_nodelocks(g))
            .unwrap_or(false)
        {
            spot.kept.nodelocks.keep(|_| false);
        }
    } else if had {
        // (A spot of Pio's algorithms is nodelocked by Pio's own locks: there only the decisions tell.)
        let there = spot.engine.locked_paths().unwrap_or_default();
        spot.kept
            .nodelocks
            .keep(|path| there.iter().any(|locked| locked == path));
    }
    if had && spot.kept.nodelocks.is_empty() {
        (spot.kept.stale, spot.kept.model, spot.nodelocks) = Default::default();
    }
    if spot.engine.with_game(|_| ()).is_ok() {
        the_trees_bonuses(spot)?;
    }
    Ok(())
}

/// Takes the player model of `player` off; the user's nodelocks stay, and neither they nor undo bring the model back. How many decisions it played.
pub(in crate::spots) fn take_model_off(spot: &mut Spot, player: usize) -> Result<usize, Error> {
    let users = spot.kept.nodelocks.locked();
    let keep = |path: &str| users.iter().any(|user| user == path);
    let removed = spot
        .engine
        .with_game(|g| crate::models::postflop::unlock_model(g, player, &keep))?;
    (spot.kept.model, spot.nodelocks.put) = (None, None);
    forget_the_model(spot);
    Ok(removed)
}

/// The player model of `player` comes on: `lock` nodelocks every decision of that player but the user's, which it is asked about, and says how many
/// that were and what the spot keeps of the model.
pub(in crate::spots) fn put_model_on<T>(
    spot: &mut Spot,
    lock: impl FnOnce(
            &mut tp::Game,
            &(dyn Fn(&str) -> bool + Sync),
        ) -> Result<(T, Option<crate::spots::contents::PlayedAs>), String>
        + Send,
) -> Result<T, String>
where
    T: Send,
{
    let users = spot.kept.nodelocks.locked();
    let keep = |path: &str| users.iter().any(|user| user == path);
    let (fitted, model) = spot
        .engine
        .with_game_on(spot.threads, |g| lock(g, &keep))??;
    spot.kept.model = model;
    Ok(fitted)
}
