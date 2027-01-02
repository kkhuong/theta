//! What a decision's actions are worth to each hand, and how the solve itself plays it: what a nodelock to shares goes by.

use super::*;

/// The hands of a decision (`read_node` with hands): 1326 index, weight, and what each action is worth, for putting the hands in order.
///
/// An action a hand never takes has no EV in the report: past it the hand's own reach is 0. Such a hand is compared by its best play after each
/// action, which does not ask how often the action was taken (`postflop_exploit`'s values), all its actions alike.
pub(in crate::spots) fn action_values(spot: &mut Spot, path: &str, player: usize, node: &Node) -> Result<Vec<(usize, f64, Vec<f64>)>, String> {
    let mut hands: Vec<(usize, f64, Vec<f64>)> = node.hands.iter().map(|h| (h.at, h.weight, h.action_ev.clone())).collect();
    let unplayed = |h: &(usize, f64, Vec<f64>)| h.1 > 0.0 && h.2.iter().any(|x| x.is_nan());
    if hands.iter().any(unplayed) {
        let (best, _) = spot.engine.node_best_response(path, player, spot.threads)?;
        for h in hands.iter_mut().filter(|h| unplayed(h)) {
            h.2 = best.iter().map(|row| row[h.0]).collect();
        }
    }
    Ok(hands)
}

/// What each action at `path` is worth to `hand` ("AhKh"), who acts there, by its best play afterwards, whether or not it was ever
/// played (the part of [`values_of_hand`] that looks at the hand alone).
pub(super) fn best_values(handle: &str, path: &str, hand: &str) -> Result<Vec<f64>, String> {
    let spot = get(handle)?;
    let mut spot = spot.lock().unwrap();
    let NodeKind::Decision { player, .. } = spot.node(path)? else {
        return Err(format!("{path} is not a decision"));
    };
    let (_, found) = hands_named(&spot, hand);
    let &[i] = &found[..] else { return Err(format!("{hand} is not a hand")) };
    let (rows, _) = spot.engine.node_best_response(path, player, spot.threads)?;
    Ok(rows.iter().map(|r| r[i]).collect())
}

/// What each of `actions` is worth to a hand, to compare them: by the hand's best play afterwards (`best`), for its own play after an action it never
/// takes was never trained. Where the range hardly takes an action nobody's play after it was, so the best play would live off the other player's
/// leftovers: there the action keeps its EV in the solve (`own`), if it has one.
pub(crate) fn worth(actions: &[Taken], best: &[f64], own: &[f64]) -> Vec<f64> {
    best.iter().zip(own).zip(actions).map(|((&best, &own), a)| if a.is_solved() || !own.is_finite() { best } else { own }).collect()
}

/// [`worth`] of the actions at `path` to `hand`, whose EVs there are `action_ev`.
pub(crate) fn values_of_hand(handle: &str, path: &str, hand: &str, action_ev: &[f64], actions: &[Taken]) -> Result<Vec<f64>, theta_runtime::error::Error> {
    Ok(worth(actions, &best_values(handle, path, hand)?, action_ev))
}

/// The actions at the decision `path` and how often the solve itself takes each. Where it is nodelocked, or was since the last solve, from before
/// that; None: it was nodelocked before this run of the program saw it (a file's), and nobody knows.
pub(in crate::spots) fn played_by_the_solve(spot: &mut Spot, path: &str) -> Result<Option<Vec<Taken>>, Error> {
    if spot.kept.stale.is_some() || spot.kept.locked.iter().any(|locked| locked == path) {
        return Ok(spot.nodelocks.played.get(path).cloned());
    }
    let played = read_node(spot, path, vec![], false)?.actions;
    spot.nodelocks.played.insert(path.to_string(), played.clone());
    Ok(Some(played))
}
