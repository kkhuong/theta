//! The shares of the range that a nodelock set, and what became of them. A nodelock to a frequency gives each hand its play, and that stays.
//! The solve goes on after it, though: the player bets and checks other hands on the way here, another range arrives, and the same play of every
//! hand is another share of it. So three numbers are said: asked, nodelocked (of the range there at that time) and now.
//!
//! Kept with the session's nodelocks (`lock::Book`), not in a file: of a nodelock in a file nobody knows what was asked.

use super::action::{Action, Taken};
use super::Spot;
use serde::Serialize;
use theta_postflop::settle::range_frequencies_by_row;
use theta_runtime::error::Error;

/// Less than this is the same share: half a point, as for a fit that meets its number.
const SAME_SHARE: f64 = 0.005;

/// One action's share, as it was set.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SetShare {
    /// The action by its token ("b5"), not by its place: a UPI command can build another tree with other sizes, where the decision is nodelocked again.
    token: String,
    asked: f64,
    nodelocked: f64,
}

/// The same with what it is now: a part of the decision's answer.
#[derive(Debug, Serialize)]
pub(super) struct ShareNow {
    action: String,
    asked: f64,
    nodelocked: f64,
    now: f64,
}

/// What the nodelock of `path` to `strategy` sets, before the solve goes on. `asked`: per action its share, None where none is asked for. Nothing
/// where no share is, or no hand gets there.
pub(super) fn set(
    spot: &mut Spot,
    path: &str,
    player: usize,
    actions: &[Action],
    asked: &[Option<f64>],
    strategy: &[Vec<f64>],
) -> Result<Vec<SetShare>, Error> {
    if asked.iter().all(Option::is_none) {
        return Ok(Vec::new());
    }
    let range = spot.range_at(path, player)?;
    let taken = range_frequencies_by_row(strategy, &range);
    let share = |((action, asked), nodelocked): ((&Action, &Option<f64>), f64)| {
        asked.map(|asked| SetShare {
            token: action.token.clone(),
            asked,
            nodelocked,
        })
    };
    Ok(actions
        .iter()
        .zip(asked)
        .zip(taken)
        .filter_map(share)
        .collect())
}

/// Of a decision that is nodelocked so, whose range takes its actions as `actions` say.
pub(super) fn now(set: &[SetShare], actions: &[Taken]) -> Vec<ShareNow> {
    let now = |share: &SetShare| {
        let taken = actions
            .iter()
            .find(|taken| taken.action.token == share.token)?;
        Some(ShareNow {
            action: taken.action.label.clone(),
            asked: share.asked,
            nodelocked: share.nodelocked,
            now: taken.frequency?,
        })
    };
    set.iter().filter_map(now).collect()
}

/// The one sentence, for the command line, the API and the app, where the range that gets here now takes an action another share of the time
/// than was asked and nodelocked. None: nothing to say. (A nodelock that missed its number on the range it was made for has words of its own.)
pub(super) fn sentence(shares: &[ShareNow]) -> Option<String> {
    let apart = |x: f64, y: f64| (x - y).abs() > SAME_SHARE;
    let moved =
        |share: &&ShareNow| apart(share.now, share.asked) && apart(share.now, share.nodelocked);
    let moved: Vec<&ShareNow> = shares.iter().filter(moved).collect();
    if moved.is_empty() {
        return None;
    }
    let list = |share: fn(&ShareNow) -> f64| {
        let one = |x: &&ShareNow| format!("{} {:.1} %", x.action, share(x) * 100.0);
        moved.iter().map(one).collect::<Vec<_>>().join(", ")
    };
    Some(format!(
        "You asked for {} of the time. The hands play as nodelocked, but another range gets here now: {} of the time",
        list(|x| x.asked),
        list(|x| x.now)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(action: &str, asked: f64, nodelocked: f64, now: f64) -> ShareNow {
        ShareNow {
            action: action.into(),
            asked,
            nodelocked,
            now,
        }
    }

    #[test]
    fn said_only_where_another_range_arrives() {
        let said = sentence(&[share("Fold", 0.9, 0.896, 0.641)]).unwrap();
        assert_eq!(
            said,
            "You asked for Fold 90.0 % of the time. The hands play as nodelocked, but another range gets here now: Fold 64.1 % of the time"
        );
        // Met, and still so.
        assert_eq!(sentence(&[share("Fold", 0.9, 0.896, 0.897)]), None);
        // Missed from the start, by the same range: not this.
        assert_eq!(sentence(&[share("Fold", 0.9, 0.7, 0.702)]), None);
        // Missed, and the range that arrives now happens to take it as asked.
        assert_eq!(sentence(&[share("Fold", 0.9, 0.7, 0.898)]), None);
        // Of several only those that moved.
        let several = [
            share("Fold", 0.5, 0.5, 0.4),
            share("Call", 0.3, 0.3, 0.301),
            share("Raise 20", 0.2, 0.2, 0.299),
        ];
        assert!(sentence(&several)
            .unwrap()
            .contains("now: Fold 40.0 %, Raise 20 29.9 % of the time"));
        assert_eq!(sentence(&[]), None);
    }
}
