//! What a nodelock is asked for: the arguments of `postflop_lock`, and how its actions, hands and shares are read.

use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::spots) struct FrequencyLock {
    pub(in crate::spots) action: String,
    pub(in crate::spots) frequency: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::spots) struct LockArgs {
    pub(in crate::spots) handle: String,
    /// The decision (absent only with `unlock_all`, `undo_all`, or `undo` of the last edit).
    #[serde(default)]
    pub(in crate::spots) line: Option<String>,
    #[serde(default)]
    pub(in crate::spots) strategy: Option<Map<String, Value>>,
    #[serde(default)]
    pub(in crate::spots) ranges: Option<Map<String, Value>>,
    #[serde(default)]
    pub(in crate::spots) frequency: Option<FrequencyLock>,
    #[serde(default)]
    pub(super) painted: Option<Painted>,
    #[serde(default)]
    pub(in crate::spots) partial: bool,
    #[serde(default)]
    pub(in crate::spots) unlock: bool,
    #[serde(default)]
    pub(in crate::spots) accuracy: Option<f64>,
    #[serde(default)]
    pub(in crate::spots) accuracy_of: Option<Rule>,
    #[serde(default)]
    pub(in crate::spots) max_iterations: Option<u64>,
    #[serde(default)]
    pub(in crate::spots) check_every: Option<u64>,
    #[serde(default)]
    pub(in crate::spots) hands: bool,
    /// Also lock every decision on the way to this one at its current strategy (both players).
    #[serde(default)]
    pub(in crate::spots) freeze_line: bool,
    /// How a frequency lock picks the hands that change: "ev" (default) or "scale".
    #[serde(default)]
    pub(in crate::spots) fit: Option<String>,
    /// Per action its share of the range, in the order of `postflop_node`; none: left to the others.
    #[serde(default)]
    pub(in crate::spots) frequencies: Option<Vec<Option<f64>>>,
    /// Only say what the strategy would be: nothing is nodelocked or solved.
    #[serde(default)]
    pub(in crate::spots) preview: bool,
    /// Which earlier decisions stay as solved: "none" (default: the whole hand re-solves), "line" (every decision on
    /// the way here, both players; = freeze_line), "player" (this player's on the way here) or "streets" (every
    /// decision of the tree on the earlier streets: Pio's lock_up_to).
    #[serde(default)]
    pub(in crate::spots) earlier: Option<String>,
    /// The same nodelock on every runout: the decision with this action line under every turn / river card (Pio's
    /// lock_line / unlock_line).
    #[serde(default)]
    pub(in crate::spots) all_runouts: bool,
    /// Remove every nodelock postflop_lock set (Pio's unlock_all).
    #[serde(default)]
    pub(in crate::spots) unlock_all: bool,
    /// Undo the last nodelock edit; with `line`, the last edit of that decision only (Pio's undo_edit).
    #[serde(default)]
    pub(in crate::spots) undo: bool,
    /// Undo every nodelock edit since the solve (Pio's undo_all_edits).
    #[serde(default)]
    pub(in crate::spots) undo_all: bool,
}

/// Whether the combo `hand` ("As4s") holds a card of `board` ("Ks9d5c", spaces or not; any case).
pub(super) fn blocked(hand: &str, board: &str) -> bool {
    let b = board.replace(' ', "").to_ascii_lowercase();
    let h = hand.to_ascii_lowercase();
    (0..b.len() / 2).any(|i| { let c = &b[2 * i..2 * i + 2]; c == &h[..2] || c == &h[2..] })
}

/// Whether the hand `name`, named for a nodelock at a decision on `board`, can be there. With `all_runouts` one that the turn or river card blocks
/// is not, and is set on every other runout; a card of the spot's own board, or of the one decision asked for, is a mistake.
pub(in crate::spots) fn is_dealt(spot: &Spot, name: &str, board: &str, all_runouts: bool) -> Result<bool, theta_runtime::error::Error> {
    if !blocked(name, board) {
        return Ok(true);
    }
    if all_runouts && !blocked(name, &spot.board) {
        return Ok(false);
    }
    Err(theta_runtime::err!("{name} shares a card with the board {board}"))
}

pub fn lock_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["handle"],
        "properties": {
            "handle": {"type": "string"},
            "line": {"type": "string", "description": "The decision to nodelock, as postflop_node's line. Needed except with unlock_all, undo_all, or undo of the last edit."},
            "strategy": {"type": "object", "additionalProperties": {"type": "array", "items": {"type": "number"}},
                         "description": "Frequencies of the node's actions in postflop_node's order, per \"all\" (every hand), hand class (\"AKs\", \"AK\", \"QQ\") or hand (\"AhKh\"); the more specific wins and rows are normalised. Also \"combos\": 1326 x actions numbers (action-major, Pio's hand order) for every hand at once."},
            "ranges": {"type": "object", "additionalProperties": {"type": "string"},
                       "description": "A range per action (key: an action as in a line: \"check\", \"bet 33\", \"allin\", \"f\", or its token \"b33\"): the hands of each range take that action with the range's weight; a hand in several ranges is split in proportion. E.g. {\"bet 75\": \"AA,KK,AK,65s:0.5\", \"check\": \"QQ-22\"}."},
            "frequency": {"type": "object", "additionalProperties": false, "required": ["action", "frequency"],
                          "description": "Overall-frequency lock, filled by EV as GTO Wizard does: the hands with the highest EV of the action over their best alternative take it until the player's range takes it frequency of the time (0..1); the rest play the other actions as solved. Folds to a bet the solve makes under 1 % of the time go by the call alone: the hands whose call is worth least fold, against a range filled up to 1 % (every hand bets more often, by as much as is missing), not against the few hands the solve happened to leave there. Only the bet faced counts, not the play before it; hands whose bet somebody nodelocked bet as they were set to. A bet or raise the solve makes under 3 % of the time: warnings in the answer says how rarely, and that which hands make it and the EV against it depend on the solve.",
                          "properties": {"action": {"type": "string"}, "frequency": {"type": "number"}}},
            "painted": {"type": "object", "additionalProperties": false, "required": ["action", "hands"],
                        "description": "The hands of one action, painted: how often each takes it. What is left of a hand goes to the other actions as it shared it in the solve; of a hand that took none of them, to the best of them by EV. On the river a hand that nothing in the other range beats never folds, unless the fold is the action painted. Hands left out play as they did (with partial they stay free).",
                        "properties": {"action": {"type": "string", "description": "As in a line (\"call\", \"bet 33\") or its token."},
                                       "hands": {"type": "object", "additionalProperties": {"type": "number", "minimum": 0, "maximum": 1}, "description": "Per \"all\", hand class (\"AKs\") or hand (\"AhKh\"), 0 to 1; the more exact wins."}}},
            "partial": {"type": "boolean", "default": false, "description": "Lock only the hands named (strategy, ranges or painted); the others stay free and adapt (Pio's combo_lock_node). Default: the whole node is locked, unnamed hands at their solved strategy."},
            "unlock": {"type": "boolean", "default": false, "description": "Unlock the node instead."},
            "accuracy_of": crate::accuracy::schema_again(),
            "accuracy": crate::accuracy::schema_of_the_target_again(),
            "max_iterations": {"type": "integer", "description": "Iterations of the new solve at most (0: lock only). Default: the spot's own limit, at least 2000 on a flop and 1200 on a turn or a river."},
            "check_every": {"type": "integer"},
            "hands": {"type": "boolean", "default": false},
            "freeze_line": {"type": "boolean", "default": false, "description": "Also lock every decision on the line to this one (both players) at its current strategy, unless it is locked already, so the ranges arrive as solved. The same as earlier: \"line\"."},
            "earlier": {"type": "string", "enum": ["none", "line", "player", "streets"], "default": "none",
                        "description": "Which earlier play stays as solved (nodelocked at its current strategy unless nodelocked already): \"none\" re-solves the whole hand (earlier decisions adjust too; Pio's default, GTO Wizard's \"Don't lock previous nodes\"); \"line\" every decision on the way to this one, both players (GTO Wizard's \"Lock all previous nodes\"); \"player\" this player's decisions on the way (GTO Wizard's \"Lock this player's previous nodes\"); \"streets\" every decision of the tree on the earlier streets (Pio's lock_up_to)."},
            "all_runouts": {"type": "boolean", "default": false, "description": "The same nodelock (or unlock) at this action line on every turn and river card, not only the cards of the line (Pio's lock_line / unlock_line)."},
            "unlock_all": {"type": "boolean", "default": false, "description": "Remove every nodelock set by postflop_lock (Pio's unlock_all); a player model (postflop_play_as_model) stays."},
            "undo": {"type": "boolean", "default": false, "description": "Undo the last nodelock edit (a postflop_lock or postflop_incentives call); with line, that decision's last edit only (Pio's undo_edit)."},
            "undo_all": {"type": "boolean", "default": false, "description": "Undo every nodelock edit since the solve (Pio's undo_all_edits)."},
            "fit": {"type": "string", "enum": ["ev", "scale", "exploit"], "default": "ev", "description": "How a frequency lock reaches its number: \"ev\" (least EV loss: the hands that lose least by switching switch, GTO Wizard's way), \"scale\" (every hand's frequency of the action scaled by one factor, its other actions in proportion, or, where it hardly took any of them (under 0.1 % together), its best other one; a hand that never took the action still does not when the frequency goes down) or \"exploit\" (least exploitable: the solve itself finds the way to the number that gives the other player least, a price per action tuned while solving (dual ascent on incentives), then the node is locked at the result; theta's kernel only). On the river a hand that nothing in the other player's range beats (the nuts, a tie for them) never folds, with any fit: where the number is then out of reach, fit in the answer says what was asked, what was reached and why."},
            "frequencies": {"type": "array", "items": {"type": ["number", "null"], "minimum": 0, "maximum": 1}, "description": "Several actions' shares of the range at once (0..1), in postflop_node's order; null: left to the others, which share what remains of each hand as in the solve. With none null they add up to 1. The range gives up as little EV as it can for every number to be met, the fold being one action like the others; only against a bet the solve makes under 1 % of the time the folds are given out before the rest, by what the call is worth. A hand that never folds (fit) does not here either."},
            "preview": {"type": "boolean", "default": false, "description": "Only answer the strategy this would set: strategy {hand: [share per action]}, and its warnings. Nothing is nodelocked, unlocked or solved."},
        }
    })
}

/// The index of an action named as in a line ("check", "bet 33", "allin", "b33", "f").
pub(in crate::spots) fn action_index(actions: &[Action], key: &str) -> Result<usize, String> {
    let k = key.trim().to_ascii_lowercase();
    let words: Vec<&str> = k.split_whitespace().collect();
    let find = |f: &dyn Fn(&Action) -> bool| actions.iter().position(f);
    let found = if let Some(i) = find(&|a| a.token == k) {
        Some(i)
    } else {
        match words.first().copied().unwrap_or("") {
            "f" | "fold" => find(&|a| a.action == Kind::Fold),
            "x" | "check" => find(&|a| a.action == Kind::Check),
            "c" | "call" => find(&|a| matches!(a.action, Kind::Call | Kind::Check)),
            "a" | "allin" | "all-in" | "jam" => find(&|a| a.is_allin()),
            "bet" | "raise" | "b" | "r" => {
                let bets: Vec<usize> = (0..actions.len()).filter(|&i| actions[i].to.is_some()).collect();
                match words.get(1).and_then(|w| w.trim_end_matches('%').parse::<f64>().ok()) {
                    None if bets.len() == 1 => Some(bets[0]),
                    None => None,
                    Some(want) => {
                        let off = |i: usize| (actions[i].pct_pot.unwrap_or(0.0) - want).abs();
                        bets.into_iter().min_by(|&x, &y| off(x).partial_cmp(&off(y)).unwrap())
                    }
                }
            }
            _ => None,
        }
    };
    found.ok_or_else(|| {
        let names = actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>().join(", ");
        theta_runtime::fault::said::lock_action(key, &names).text(format!("no action \"{key}\" here; the actions are {names}"))
    })
}

/// How exact a name of one hand is (`hands_named`).
pub(in crate::spots) const ONE_HAND: u8 = 2;

/// The hands a key names: "all", a class ("AKs", "AK", "QQ") or a hand ("AhKh").
pub(in crate::spots) fn hands_named(spot: &Spot, key: &str) -> (u8, Vec<usize>) {
    if key.eq_ignore_ascii_case("all") || key == "*" {
        return (0, (0..NUM_COMBOS).collect());
    }
    if key.len() == 4 {
        let k = key.to_ascii_lowercase();
        let i = spot.hands.iter().position(|h| {
            let h = h.to_ascii_lowercase();
            h == k || format!("{}{}", &h[2..], &h[..2]) == k
        });
        return (2, i.into_iter().collect());
    }
    (1, class_members(&spot.classes, key))
}

impl LockArgs {
    /// Per action of a decision, the share of the range that this nodelock asks for. None: it asks for none (left to the others, or a range set by
    /// hand).
    pub(super) fn shares_asked(&self, actions: &[Action]) -> Result<Vec<Option<f64>>, Error> {
        let refused = |why: String| Error::from(theta_runtime::fault::said::lock_frequency().text(why));
        if let Some(asked) = &self.frequency {
            if !(0.0..=1.0).contains(&asked.frequency) {
                return Err(refused("frequency: between 0 and 1".into()));
            }
            let at = action_index(actions, &asked.action)?;
            return Ok((0..actions.len()).map(|k| (k == at).then_some(asked.frequency)).collect());
        }
        let Some(asked) = &self.frequencies else { return Ok(vec![None; actions.len()]) };
        fitted(asked, actions.len()).ok_or_else(|| refused(format!("frequencies: one for each of the {} actions, between 0 and 1, adding up to 1; null for one left to the others", actions.len())))
    }
}
