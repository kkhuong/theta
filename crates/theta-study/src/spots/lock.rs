//! `postflop_lock` and `postflop_locks`: node locking on a solved spot (strategies held fixed by class, hand or
//! action frequency, optionally the whole line frozen), and the list of a spot's locked nodes. Moved out of
//! `spots.rs` unchanged (2026-12-20, check-arch's 3,000-line limit).

use super::*;
use super::action::{Kind, Node, Taken};
use super::aim::Again;
use super::run::StoppedBy;
use super::by_frequency::{fitted, folds_go_by_the_call, give_out, Hand};
use super::call_value::CallValue;
use super::exploit::{Fit, Share};
use super::painted_lock::{Canvas, Painted};
use super::set_shares::{self, SetShare};
use super::rarely_played::Doubts;
use theta_runtime::error::Error;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FrequencyLock {
    pub(super) action: String,
    pub(super) frequency: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LockArgs {
    pub(super) handle: String,
    /// The decision (absent only with `unlock_all`, `undo_all`, or `undo` of the last edit).
    #[serde(default)]
    pub(super) line: Option<String>,
    #[serde(default)]
    pub(super) strategy: Option<Map<String, Value>>,
    #[serde(default)]
    pub(super) ranges: Option<Map<String, Value>>,
    #[serde(default)]
    pub(super) frequency: Option<FrequencyLock>,
    #[serde(default)]
    painted: Option<Painted>,
    #[serde(default)]
    pub(super) partial: bool,
    #[serde(default)]
    pub(super) unlock: bool,
    #[serde(default)]
    pub(super) accuracy: Option<f64>,
    #[serde(default)]
    pub(super) accuracy_of: Option<Rule>,
    #[serde(default)]
    pub(super) max_iterations: Option<u64>,
    #[serde(default)]
    pub(super) check_every: Option<u64>,
    #[serde(default)]
    pub(super) hands: bool,
    /// Also lock every decision on the way to this one at its current strategy (both players).
    #[serde(default)]
    pub(super) freeze_line: bool,
    /// How a frequency lock picks the hands that change: "ev" (default) or "scale".
    #[serde(default)]
    pub(super) fit: Option<String>,
    /// Per action its share of the range, in the order of `postflop_node`; none: left to the others.
    #[serde(default)]
    pub(super) frequencies: Option<Vec<Option<f64>>>,
    /// Only say what the strategy would be: nothing is nodelocked or solved.
    #[serde(default)]
    pub(super) preview: bool,
    /// Which earlier decisions stay as solved: "none" (default: the whole hand re-solves), "line" (every decision on
    /// the way here, both players; = freeze_line), "player" (this player's on the way here) or "streets" (every
    /// decision of the tree on the earlier streets: Pio's lock_up_to).
    #[serde(default)]
    pub(super) earlier: Option<String>,
    /// The same nodelock on every runout: the decision with this action line under every turn / river card (Pio's
    /// lock_line / unlock_line).
    #[serde(default)]
    pub(super) all_runouts: bool,
    /// Remove every nodelock postflop_lock set (Pio's unlock_all).
    #[serde(default)]
    pub(super) unlock_all: bool,
    /// Undo the last nodelock edit; with `line`, the last edit of that decision only (Pio's undo_edit).
    #[serde(default)]
    pub(super) undo: bool,
    /// Undo every nodelock edit since the solve (Pio's undo_all_edits).
    #[serde(default)]
    pub(super) undo_all: bool,
}

/// Earlier play kept as solved (`LockArgs::earlier`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Earlier {
    None,
    Line,
    Player,
    Streets,
}

impl Earlier {
    fn of(a: &LockArgs) -> Result<Earlier, String> {
        let named = match a.earlier.as_deref() {
            None => None,
            Some("none") => Some(Earlier::None),
            Some("line") => Some(Earlier::Line),
            Some("player") => Some(Earlier::Player),
            Some("streets") => Some(Earlier::Streets),
            Some(x) => return Err(format!("earlier: \"{x}\" is not none, line, player or streets")),
        };
        match (named, a.freeze_line) {
            (Some(e), true) if e != Earlier::Line => Err("freeze_line is earlier: \"line\"; give one of them".into()),
            (Some(e), _) => Ok(e),
            (None, true) => Ok(Earlier::Line),
            (None, false) => Ok(Earlier::None),
        }
    }
}

/// A spot's nodelock bookkeeping of this run of the program: the edits `undo` / `undo_all` take back, newest last, and what the tree itself says.
#[derive(Default)]
pub(super) struct Book {
    /// What the nodelocks of each decision were set to on purpose; a decision only held as solved has none.
    pub(super) set: std::collections::HashMap<String, SetOnPurpose>,
    /// How the solve itself played the decisions nodelocked since, from before their first nodelock (`played_by_the_solve`).
    played: std::collections::HashMap<String, Vec<action::Taken>>,
    /// Decisions given incentives by postflop_incentives.
    pub(super) incentives: Vec<String>,
    edits: Vec<Edit>,
    /// The call that put the player model on (`as_model::Put`), for the same call again; none for a file's model.
    pub(super) put: Option<super::as_model::Put>,
    /// A `.cfr` that did not say which hands were nodelocked: what was taken for them (`cfr_locks`), said on opening.
    pub(super) guessed: Option<String>,
    /// Edits dropped by the caps (MAX_EDITS, MAX_EDIT_BYTES): undo_all then goes back only as far as the oldest kept.
    dropped: usize,
}

/// What somebody set at a decision: all of it in one value, so that it goes with its nodelock and comes back with it, whatever is added here.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SetOnPurpose {
    /// The hands (1326) that the nodelocks named. The others of a whole decision are nodelocked as the solve had them.
    pub(super) named: Vec<bool>,
    /// The shares of the range that the last one set (`set_shares`); empty: none.
    pub(super) shares: Vec<SetShare>,
}

/// The decision `path` is nodelocked no more: out of every list of the spot's.
fn forget(spot: &mut Spot, path: &str) {
    keep_nodelocks(spot, |kept| kept != path);
}

/// Only the decisions that `stays` are still nodelocked: the others go out of every list of the spot's.
pub(super) fn keep_nodelocks(spot: &mut Spot, stays: impl Fn(&str) -> bool) {
    spot.kept.locked.retain(|path| stays(path));
    spot.kept.held.retain(|path| stays(path));
    spot.nodelocks.set.retain(|path, _| stays(path));
}

/// At most this many edits are kept for undo (the oldest go first).
const MAX_EDITS: usize = 200;
/// And at most this many bytes of them: an edit keeps each nodelocked decision's rows (actions x 1326 f64, 32 KB for
/// three actions), so 200 `unlock_all` or `all_runouts` edits over hundreds of nodelocked rivers would otherwise hold
/// gigabytes. The newest edit is always kept.
const MAX_EDIT_BYTES: usize = 64 << 20;

/// One postflop_lock / postflop_incentives call: what each decision it changed had before.
struct Edit {
    nodes: Vec<Prior>,
}

/// A decision before an edit: its lock (rows and hands, `Engine::lock_at`), incentives, and whether it was listed in
/// `Spot::locked` and in `Book::held`.
struct Prior {
    path: String,
    lock: Option<(Vec<Vec<f64>>, Vec<bool>)>,
    incentives: Option<Vec<f32>>,
    listed: bool,
    held: bool,
    /// `Book::set`.
    set: Option<SetOnPurpose>,
}

impl Edit {
    fn new() -> Edit {
        Edit { nodes: Vec::new() }
    }

    /// Records `path` as it is now, once per edit (theta's kernel only: the readers are the Game's).
    fn remember(&mut self, spot: &Spot, path: &str) -> Result<(), String> {
        if !spot.fast || self.nodes.iter().any(|p| p.path == path) {
            return Ok(());
        }
        self.nodes.push(Prior {
            path: path.to_string(),
            lock: spot.engine.lock_at(path)?,
            incentives: spot.engine.incentives_at(path)?,
            listed: spot.kept.locked.iter().any(|l| l == path),
            held: spot.kept.held.iter().any(|l| l == path),
            set: spot.nodelocks.set.get(path).cloned(),
        });
        Ok(())
    }

    fn commit(self, spot: &mut Spot) {
        if !self.nodes.is_empty() {
            let edits = &mut spot.nodelocks.edits;
            edits.push(self);
            // The oldest go first, by count and by bytes (the newest stays even alone over the byte cap).
            let mut bytes: usize = edits.iter().map(Edit::bytes).sum();
            let mut drop = 0;
            while edits.len() - drop > 1 && (edits.len() - drop > MAX_EDITS || bytes > MAX_EDIT_BYTES) {
                bytes -= edits[drop].bytes();
                drop += 1;
            }
            edits.drain(..drop);
            spot.nodelocks.dropped += drop;
        }
    }

    /// The memory the edit keeps (its rows, masks, incentives and paths).
    fn bytes(&self) -> usize {
        self.nodes
            .iter()
            .map(|p| {
                let rows = p.lock.as_ref().map_or(0, |(r, m)| r.iter().map(|x| x.len() * 8).sum::<usize>() + m.len());
                p.path.len() + rows + p.incentives.as_ref().map_or(0, |x| x.len() * 4) + std::mem::size_of::<Prior>()
            })
            .sum()
    }
}

/// Puts a decision back as `prior` recorded it.
fn restore(spot: &mut Spot, prior: &Prior) -> Result<(), String> {
    let path = &prior.path;
    match &prior.lock {
        Some((rows, mask)) => spot.engine.fast_lock(path, rows, Some(mask))?,
        None => {
            spot.engine.fast_unlock(path)?;
        }
    }
    if spot.engine.incentives_at(path)? != prior.incentives {
        spot.engine.set_incentives(path, prior.incentives.clone())?;
    }
    set_listed(&mut spot.kept.locked, path, prior.listed);
    set_listed(&mut spot.kept.held, path, prior.held);
    spot.nodelocks.set.remove(path);
    spot.nodelocks.set.extend(prior.set.clone().map(|set| (path.clone(), set)));
    set_listed(&mut spot.nodelocks.incentives, path, prior.incentives.is_some());
    Ok(())
}

fn set_listed(list: &mut Vec<String>, path: &str, on: bool) {
    let at = list.iter().position(|l| l == path);
    match (at, on) {
        (None, true) => list.push(path.to_string()),
        (Some(i), false) => {
            list.remove(i);
        }
        _ => {}
    }
}

/// Whether the combo `hand` ("As4s") holds a card of `board` ("Ks9d5c", spaces or not; any case).
fn blocked(hand: &str, board: &str) -> bool {
    let b = board.replace(' ', "").to_ascii_lowercase();
    let h = hand.to_ascii_lowercase();
    (0..b.len() / 2).any(|i| { let c = &b[2 * i..2 * i + 2]; c == &h[..2] || c == &h[2..] })
}

/// Whether the hand `name`, named for a nodelock at a decision on `board`, can be there. With `all_runouts` one that the turn or river card blocks
/// is not, and is set on every other runout; a card of the spot's own board, or of the one decision asked for, is a mistake.
pub(super) fn is_dealt(spot: &Spot, name: &str, board: &str, all_runouts: bool) -> Result<bool, theta_runtime::error::Error> {
    if !blocked(name, board) {
        return Ok(true);
    }
    if all_runouts && !blocked(name, &spot.board) {
        return Ok(false);
    }
    Err(theta_runtime::err!("{name} shares a card with the board {board}"))
}

/// Cards on a board as `NodeKind` gives it ("Ks9d5c", spaces or not): one suit letter each.
fn board_cards(board: &str) -> usize {
    board.chars().filter(|c| matches!(c, 's' | 'h' | 'd' | 'c')).count()
}

pub(super) use theta_postflop::cards::is_card_name;

/// Pio's lock_line walk: the decisions with `path`'s action line under every card dealt on the way (the path's own
/// cards only say where the line goes). Every runout must reach a decision with as many actions as `path`'s, as Pio
/// requires ("the line doesn't exist on every runout").
fn runouts(spot: &mut Spot, path: &str) -> Result<Vec<String>, String> {
    let tokens: Vec<String> = path.split(':').skip(2).map(str::to_string).collect();
    let n_act = spot.children(path)?.len();
    let mut out = Vec::new();
    let mut stack = vec![("r:0".to_string(), 0usize)];
    while let Some((at, i)) = stack.pop() {
        if i == tokens.len() {
            match spot.node(&at)? {
                NodeKind::Decision { .. } if spot.children(&at)?.len() == n_act => out.push(at),
                _ => return Err(format!("the line doesn't exist on every runout ({at})")),
            }
            continue;
        }
        if is_card_name(&tokens[i]) {
            if !matches!(spot.node(&at)?, NodeKind::Chance { .. }) {
                return Err(format!("{at}: no card is dealt here"));
            }
            for card in spot.children(&at)?.into_iter().rev() {
                stack.push((format!("{at}:{card}"), i + 1));
            }
        } else {
            let next = format!("{at}:{}", tokens[i]);
            if !spot.children(&at)?.iter().any(|c| *c == tokens[i]) {
                return Err(format!("the line doesn't exist on every runout ({next})"));
            }
            stack.push((next, i + 1));
        }
    }
    Ok(out)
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
pub(super) fn action_index(actions: &[Action], key: &str) -> Result<usize, String> {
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
pub(super) const ONE_HAND: u8 = 2;

/// The hands a key names: "all", a class ("AKs", "AK", "QQ") or a hand ("AhKh").
pub(super) fn hands_named(spot: &Spot, key: &str) -> (u8, Vec<usize>) {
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

/// The hands of a decision (`read_node` with hands): 1326 index, weight, and what each action is worth, for putting the hands in order.
///
/// An action a hand never takes has no EV in the report: past it the hand's own reach is 0. Such a hand is compared by its best play after each
/// action, which does not ask how often the action was taken (`postflop_exploit`'s values), all its actions alike.
pub(super) fn action_values(spot: &mut Spot, path: &str, player: usize, node: &Node) -> Result<Vec<(usize, f64, Vec<f64>)>, String> {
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
fn best_values(handle: &str, path: &str, hand: &str) -> Result<Vec<f64>, String> {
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

/// The new strategy rows of a lock and which hands it names.
fn lock_rows(spot: &mut Spot, path: &str, args: &LockArgs, labels: &[String], blind: &mut usize, short: &mut Option<Fit>) -> Result<(Vec<Vec<f64>>, Vec<bool>), String> {
    let mut strategy = spot.strategy(path)?;
    let action_count = strategy.len();
    let mut named = vec![false; NUM_COMBOS];
    // The actions as postflop_node names them; the node's full report (hands' EVs) only for a frequency lock.
    let NodeKind::Decision { player, board, .. } = spot.node(path)? else {
        return Err(format!("{path} is not a decision"));
    };
    let actions = spot.actions(path)?;
    let ways = [args.strategy.is_some(), args.ranges.is_some(), args.frequency.is_some(), args.frequencies.is_some(), args.painted.is_some()].iter().filter(|x| **x).count();
    if ways > 1 {
        return Err("give one of strategy, ranges, frequency, frequencies, painted".into());
    }
    if let Some(spec) = &args.strategy {
        if let Some(all) = spec.get("combos") {
            let numbers: Vec<f64> = serde_json::from_value(all.clone()).map_err(|_| "strategy combos: numbers".to_string())?;
            if numbers.len() != action_count * NUM_COMBOS {
                return Err(format!("strategy combos: {} numbers, not {} ({action_count} actions x 1326)", numbers.len(), action_count * NUM_COMBOS));
            }
            for place in 0..action_count {
                strategy[place].copy_from_slice(&numbers[place * NUM_COMBOS..(place + 1) * NUM_COMBOS]);
            }
            named = vec![true; NUM_COMBOS];
        }
        let mut set: Vec<Option<(u8, Vec<f64>)>> = vec![None; NUM_COMBOS];
        for (key, numbers) in spec.iter().filter(|(name, _)| name.as_str() != "combos") {
            let freqs: Vec<f64> = serde_json::from_value(numbers.clone()).map_err(|_| format!("strategy \"{key}\": an array of numbers"))?;
            if freqs.len() != action_count {
                return Err(format!("strategy \"{key}\": {} frequencies for {action_count} actions", freqs.len()));
            }
            let total: f64 = freqs.iter().sum();
            if !(total > 0.0) || freqs.iter().any(|f| *f < 0.0 || !f.is_finite()) {
                return Err(format!("strategy \"{key}\": frequencies must be at least 0 and not all 0"));
            }
            let freqs: Vec<f64> = freqs.iter().map(|f| f / total).collect();
            let (level, matches) = hands_named(spot, key);
            if matches.is_empty() {
                return Err(format!("strategy: \"{key}\" is not \"all\", a hand class or a hand"));
            }
            if level == ONE_HAND && !is_dealt(spot, key, &board, args.all_runouts).map_err(|e| format!("strategy: {e}"))? {
                continue;
            }
            for combo in matches {
                if set[combo].as_ref().is_none_or(|(l, _)| *l <= level) {
                    set[combo] = Some((level, freqs.clone()));
                }
            }
        }
        for (combo, s) in set.iter().enumerate() {
            if let Some((_, f)) = s {
                for place in 0..action_count {
                    strategy[place][combo] = f[place];
                }
                named[combo] = true;
            }
        }
    }
    if let Some(ranges) = &args.ranges {
        let mut range_weights = vec![vec![0.0f64; NUM_COMBOS]; action_count];
        for (key, text) in ranges {
            let place = action_index(&actions, key)?;
            let text = text.as_str().ok_or(format!("ranges \"{key}\": a range string"))?;
            let combos = crate::gtow::weights(&crate::gtow::Source { text: Some(text.to_string()), combos: None, file: None, line: None, actor: None })
                .map_err(|e| format!("ranges \"{key}\": {e}"))?;
            for combo in 0..NUM_COMBOS {
                range_weights[place][combo] += combos[combo];
            }
        }
        for combo in 0..NUM_COMBOS {
            let total: f64 = (0..action_count).map(|place| range_weights[place][combo]).sum();
            if total > 0.0 {
                for place in 0..action_count {
                    strategy[place][combo] = range_weights[place][combo] / total;
                }
                named[combo] = true;
            }
        }
    }
    let scaled = args.fit.as_deref() == Some("scale");
    if let (true, false) = (args.frequencies.is_some() || args.frequency.is_some(), scaled) {
        let asked = args.shares_asked(&actions)?;
        let hands = hands_to_set(spot, path, player, labels, &actions)?;
        if hands.iter().all(|hand| hand.weight <= 0.0) {
            return Err(super::exploit::no_hand_gets_to(path));
        }
        let fold = fold_of(&actions);
        let rare_bet = hands.iter().any(|hand| hand.call_over_fold.is_some());
        // (What is left of a hand that folds goes by what said that it does: the call, or the best there is.)
        let by_the_call = fold.is_some_and(|fold| folds_go_by_the_call(&asked, fold, rare_bet));
        for given in give_out(&hands, &asked, fold, rare_bet) {
            let hand = &hands[given.hand];
            let worth: Vec<Option<f64>> = (0..action_count).map(|place| hand.worth[place].filter(|_| !by_the_call || actions[place].action == Kind::Call)).collect();
            *blind += share_rest(&mut strategy, hand.at, &given.taken, &worth) as usize;
            named[hand.at] = true;
        }
        let set: Vec<usize> = (0..action_count).filter(|&place| asked[place].is_some()).collect();
        if let Some(fold) = fold.filter(|_| hands.iter().any(|hand| hand.never_folds)) {
            // (Where the fold is not set, a hand keeps its own of it in what is left.)
            keep_from_folding(spot, path, player, labels, &mut strategy, fold, &set)?;
            for &place in &set {
                *short = short.take().or(Fit::short_of(spot, &Share { path, player, actions: &actions, action: place, asked: asked[place].unwrap_or(0.0) }, &strategy)?);
            }
        }
    }
    if let Some(share_asked) = args.frequency.as_ref().filter(|_| scaled) {
        if !(0.0..=1.0).contains(&share_asked.frequency) {
            return Err(theta_runtime::fault::said::lock_frequency().text("frequency: between 0 and 1"));
        }
        let place = action_index(&actions, &share_asked.action)?;
        let fold = fold_of(&actions);
        let hands = hands_to_set(spot, path, player, labels, &actions)?;
        // Hands that never fold (`crate::unbeaten`): out of the count, with what the target leaves them. A fold 0 %; where
        // the action is the only other one, always.
        let mut never = vec![false; NUM_COMBOS];
        hands.iter().for_each(|hand| never[hand.at] = hand.never_folds);
        let forced = |combo: usize| match fold {
            Some(f) if never[combo] && f == place => Some(0.0),
            Some(_) if never[combo] && action_count == 2 => Some(1.0),
            _ => None,
        };
        let only = |place: usize, share: f64| (0..action_count).map(|other| (other == place).then_some(share)).collect::<Vec<_>>();
        let evs: std::collections::HashMap<usize, &[Option<f64>]> = hands.iter().map(|hand| (hand.at, hand.worth.as_slice())).collect();
        let range = spot.range_at(path, player)?;
        let weight = |combo: usize| range.get(combo).copied().unwrap_or(0.0).max(0.0);
        let all: f64 = (0..NUM_COMBOS).map(weight).sum();
        if all <= 0.0 {
            return Err(super::exploit::no_hand_gets_to(path));
        }
        let free: f64 = (0..NUM_COMBOS).filter(|&combo| forced(combo).is_none()).map(weight).sum();
        let given: f64 = (0..NUM_COMBOS).filter_map(|combo| forced(combo).map(|x| x * weight(combo))).sum();
        // What the other hands have to reach for the range to reach the number.
        let target = if free < all && free > 0.0 { ((share_asked.frequency * all - given) / free).clamp(0.0, 1.0) } else { share_asked.frequency };
        for combo in (0..NUM_COMBOS).filter(|&combo| weight(combo) > 0.0) {
            if let Some(x) = forced(combo) {
                share_rest(&mut strategy, combo, &only(place, x), evs.get(&combo).copied().unwrap_or(&[]));
                named[combo] = true;
            }
        }
        {
            // One factor for every hand: the action's share scaled toward the target from below,
            // the rest's share from above; the other actions keep their proportions.
            let now: f64 = (0..NUM_COMBOS).filter(|&combo| forced(combo).is_none()).map(|combo| weight(combo) * strategy[place][combo].max(0.0)).sum::<f64>() / free.max(1e-12);
            for combo in 0..NUM_COMBOS {
                if weight(combo) <= 0.0 || forced(combo).is_some() {
                    continue;
                }
                let old = strategy[place][combo].clamp(0.0, 1.0);
                let new = if target <= now { if now > 0.0 { old * target / now } else { 0.0 } } else { 1.0 - (1.0 - old) * (1.0 - target) / (1.0 - now).max(1e-12) };
                *blind += share_rest(&mut strategy, combo, &only(place, new), evs.get(&combo).copied().unwrap_or(&[])) as usize;
                named[combo] = true;
            }
        }
        if let (Some(fold), true) = (fold, free < all || never.iter().any(|x| *x)) {
            // (Another action's target leaves the rest as it was shared, a fold among it.)
            keep_from_folding(spot, path, player, labels, &mut strategy, fold, &[place])?;
            if free < all {
                *short = Fit::short_of(spot, &Share { path, player, actions: &actions, action: place, asked: share_asked.frequency }, &strategy)?.or(short.take());
            }
        }
    }
    if let Some(painted) = &args.painted {
        let missed = painted.paint(spot, Canvas { path, player, board: &board, all_runouts: args.all_runouts, actions: &actions, labels, strategy: &mut strategy, named: &mut named })?;
        *blind += missed.without_ev;
        *short = missed.fit.or(short.take());
    }
    Ok((strategy, named))
}

/// The hands of the decision `path` and what every action is worth to each, for a nodelock to shares of the range.
pub(super) fn hands_to_set(spot: &mut Spot, path: &str, player: usize, labels: &[String], actions: &[Action]) -> Result<Vec<Hand>, Error> {
    let node = read_node(spot, path, labels.to_vec(), true)?;
    let values = action_values(spot, path, player, &node)?;
    let call = CallValue::at(spot, path, player, actions)?;
    let never = if fold_of(actions).is_some() { unbeaten_at(spot, path, player)? } else { vec![false; NUM_COMBOS] };
    let first_twins = spot.engine.first_suit_twins(path, player)?;
    let hand = |(at, weight, evs): (usize, f64, Vec<f64>)| Hand {
        at,
        first_twin: first_twins[at],
        weight,
        worth: evs.into_iter().map(|ev| ev.is_finite().then_some(ev)).collect(),
        call_over_fold: call.as_ref().and_then(|call| call.over_the_fold(at)),
        never_folds: never[at],
    };
    let mut hands: Vec<Hand> = values.into_iter().map(hand).collect();
    part_unlike_twins(&mut hands);
    Ok(hands)
}

/// Twins that are not worth the same are two hands: a nodelock that treats suits differently (AhKh bets) has set them apart since.
fn part_unlike_twins(hands: &mut [Hand]) {
    let most = hands.iter().flat_map(|hand| hand.worth.iter().flatten()).fold(0.0, |most: f64, worth| most.max(worth.abs()));
    let alike = |x: Option<f64>, y: Option<f64>| x.zip(y).map_or(x.is_none() && y.is_none(), |(x, y)| (x - y).abs() <= TWINS_APART * most);
    let firsts: std::collections::HashMap<usize, (Vec<Option<f64>>, Option<f64>)> =
        hands.iter().filter(|hand| hand.first_twin == hand.at).map(|hand| (hand.at, (hand.worth.clone(), hand.call_over_fold))).collect();
    for hand in hands.iter_mut() {
        let same = firsts.get(&hand.first_twin).is_some_and(|(worth, call)| hand.worth.iter().zip(worth).all(|(x, y)| alike(*x, *y)) && alike(hand.call_over_fold, *call));
        if !same {
            hand.first_twin = hand.at;
        }
    }
}

/// Suit twins whose EVs differ by no more than this (of the largest EV at the decision) differ by rounding.
const TWINS_APART: f64 = 1e-4;

/// The actions at the decision `path` and how often the solve itself takes each. Where it is nodelocked, or was since the last solve, from before
/// that; None: it was nodelocked before this run of the program saw it (a file's), and nobody knows.
pub(super) fn played_by_the_solve(spot: &mut Spot, path: &str) -> Result<Option<Vec<Taken>>, Error> {
    if spot.kept.stale.is_some() || spot.kept.locked.iter().any(|locked| locked == path) {
        return Ok(spot.nodelocks.played.get(path).cloned());
    }
    let played = read_node(spot, path, vec![], false)?.actions;
    spot.nodelocks.played.insert(path.to_string(), played.clone());
    Ok(Some(played))
}

/// Where the fold is among a decision's actions.
pub(super) fn fold_of(actions: &[Action]) -> Option<usize> {
    actions.iter().position(|a| a.action == Kind::Fold)
}

/// The hands (1326) of who acts at `path` that never fold there: on the river, those nothing in the other's range beats
/// (`crate::unbeaten`, the one rule of every tool that moves hands to a number).
pub(super) fn unbeaten_at(spot: &mut Spot, path: &str, player: usize) -> Result<Vec<bool>, String> {
    let NodeKind::Decision { board, .. } = spot.node(path)? else {
        return Err(format!("{path} is not a decision"));
    };
    let board = theta_postflop::cards::parse_board(&board.replace(' ', ""))?;
    if board.len() != 5 {
        return Ok(vec![false; NUM_COMBOS]);
    }
    let cards: Vec<(u8, u8)> = spot.hands.iter().map(|hand| theta_postflop::cards::parse_board(hand).map(|c| (c[0], c[1]))).collect::<Result<_, _>>()?;
    let theirs = spot.range_at(path, 1 - player)?;
    Ok(crate::unbeaten::unbeaten(&board, &cards, cards.iter().copied().zip(theirs)))
}

/// Takes the fold of the hands that never fold away and gives it to their other actions, as they share them (a hand that hardly took any:
/// the best by EV); the actions that are `set` keep their share while there is another. Gives the hands that never fold.
pub(super) fn keep_from_folding(spot: &mut Spot, path: &str, player: usize, labels: &[String], strategy: &mut [Vec<f64>], fold: usize, set_actions: &[usize]) -> Result<Vec<bool>, String> {
    let never = unbeaten_at(spot, path, player)?;
    let folding_combos: Vec<usize> = never.iter().enumerate().filter(|(combo, never)| **never && strategy[fold][*combo] > 0.0).map(|x| x.0).collect();
    // The EVs, read once a hand asks for them: few do.
    let mut values: Option<std::collections::HashMap<usize, Vec<f64>>> = None;
    for combo in folding_combos {
        let extra = std::mem::replace(&mut strategy[fold][combo], 0.0);
        let mut takers: Vec<usize> = (0..strategy.len()).filter(|&action| action != fold && !set_actions.contains(&action)).collect();
        if takers.is_empty() {
            takers.extend(set_actions.iter().filter(|&&action| action != fold));
        }
        let had_played: f64 = takers.iter().map(|&action| strategy[action][combo].max(0.0)).sum();
        if had_played > HARDLY {
            takers.iter().for_each(|&action| strategy[action][combo] += extra * strategy[action][combo].max(0.0) / had_played);
        } else {
            if values.is_none() {
                let node = read_node(spot, path, labels.to_vec(), true)?;
                values = Some(action_values(spot, path, player, &node)?.into_iter().map(|(combo, _, ev)| (combo, ev)).collect());
            }
            let ev = |action: usize| values.as_ref().and_then(|values| values.get(&combo)).and_then(|v| v.get(action)).copied().filter(|x| x.is_finite()).unwrap_or(f64::NEG_INFINITY);
            let best = takers.iter().copied().reduce(|x, y| if ev(y) > ev(x) { y } else { x }).ok_or("a decision with a fold alone")?;
            strategy[best][combo] += extra;
        }
    }
    Ok(never)
}

/// Up to this much for all its other actions together a hand has not played them: an average over the iterations keeps what the first ones
/// tried and is never exactly 0, and in what proportions they tried it says nothing of the hand.
const HARDLY: f64 = 1e-3;

/// What is said of the hands whose rest [`share_rest`] could not give out by EV.
pub(crate) fn rest_without_ev(hands: usize) -> String {
    format!("{hands} hand(s) never took another action and none of the others has an EV here: they share the rest equally")
}

/// Hand `i` takes each action that is `set` as often as it says, and the others the rest: as they shared it in the solve; a hand that hardly took any
/// of them ([`HARDLY`]), the best of them by EV. Where none has an EV either (nobody ever got there), as they shared it all the same, or
/// equal shares: true then, for the answer to say.
pub(crate) fn share_rest(strat: &mut [Vec<f64>], i: usize, set: &[Option<f64>], evs: &[Option<f64>]) -> bool {
    let rest = (1.0 - set.iter().flatten().sum::<f64>()).max(0.0);
    let open: Vec<usize> = (0..strat.len()).filter(|&j| set[j].is_none()).collect();
    let others: f64 = open.iter().map(|&j| strat[j][i].max(0.0)).sum();
    let ev = |j: usize| evs.get(j).copied().flatten().filter(|x| x.is_finite());
    let best = open.iter().copied().filter(|&j| ev(j).is_some()).max_by(|&x, &y| ev(x).partial_cmp(&ev(y)).unwrap_or(std::cmp::Ordering::Equal).then(y.cmp(&x)));
    for (j, share) in set.iter().enumerate() {
        strat[j][i] = if let Some(share) = share {
            *share
        } else if let (true, Some(best)) = (others <= HARDLY, best) {
            if j == best { rest } else { 0.0 }
        } else if others > 0.0 {
            rest * strat[j][i].max(0.0) / others
        } else {
            rest / open.len() as f64
        };
    }
    others <= 0.0 && best.is_none() && open.len() > 1 && rest > 0.0
}

/// The strategy a nodelock would set at `path`, per hand of the range, and what there is to say of it; the spot stays as it is.
fn preview(spot: &mut Spot, path: &str, args: &LockArgs, labels: &[String]) -> Result<Output, Error> {
    let NodeKind::Decision { player, .. } = spot.node(path)? else { return Err(Error::new(format!("{path} is not a decision"))) };
    let (rows, _) = lock_rows(spot, path, args, labels, &mut 0, &mut None)?;
    let range = spot.range_at(path, player)?;
    let mix = |hand: usize| json!(rows.iter().map(|action| action[hand]).collect::<Vec<_>>());
    let mix_by_hand: Map<String, Value> = (0..NUM_COMBOS).filter(|&hand| range[hand] > 0.0).map(|hand| (spot.hands[hand].clone(), mix(hand))).collect();
    let mut text = format!("{} hands at {path}; nothing is nodelocked", mix_by_hand.len());
    let mut json = json!({"handle": args.handle, "path": path, "strategy": mix_by_hand});
    let mut doubts = Doubts::default();
    let asked = args.shares_asked(&spot.actions(path)?)?;
    doubts.look_at(spot, path, &asked)?;
    doubts.sentences().into_iter().for_each(|why| warn(&mut json, &mut text, why));
    Ok(Output { text, json })
}

impl LockArgs {
    /// Per action of a decision, the share of the range that this nodelock asks for. None: it asks for none (left to the others, or a range set by
    /// hand).
    fn shares_asked(&self, actions: &[Action]) -> Result<Vec<Option<f64>>, Error> {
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

pub fn lock(args: &Value) -> Result<Output, String> {
    let request: LockArgs = crate::parse(args)?;
    let earlier = Earlier::of(&request)?;
    if request.preview && (request.unlock || request.unlock_all || request.undo || request.undo_all || request.fit.as_deref() == Some("exploit")) {
        return Err("preview: only of a strategy, ranges, frequency, frequencies or painted, with fit \"ev\" or \"scale\" (\"exploit\" has to solve); it changes nothing".into());
    }
    let spot = get(&request.handle)?;
    let mut spot = spot.lock().unwrap();
    // Before a nodelock is changed, not after it.
    if !request.preview {
        may_solve_on(&spot, spot.goal(request.accuracy, request.max_iterations).max)?;
    }
    if spot.fast && !request.preview && !(request.unlock && request.line.is_some()) {
        spot.engine.may_edit_locks()?;
    }
    if request.unlock_all || request.undo || request.undo_all {
        return book_edit(&mut spot, &request);
    }
    let Some(line) = request.line.as_deref() else {
        return Err("line: the decision to nodelock (only unlock_all, undo_all and undo can go without one)".into());
    };
    let (path, labels) = resolve(&mut spot, line)?;
    let NodeKind::Decision { .. } = spot.node(&path)? else {
        return Err(format!("{path} is not a decision"));
    };
    if request.all_runouts && request.fit.as_deref() == Some("exploit") {
        return Err("fit \"exploit\" nodelocks one decision: drop all_runouts or choose fit \"ev\" or \"scale\"".into());
    }
    if request.fit.as_deref() == Some("exploit") && !request.unlock && !spot.fast {
        return Err("fit \"exploit\" needs a spot solved with theta's kernel (algorithm \"theta\", the default), not one of Pio's algorithms: choose fit \"ev\" or \"scale\"".into());
    }
    let mut targets = if request.all_runouts { runouts(&mut spot, &path)? } else { vec![path.clone()] };
    if request.preview {
        return Ok(preview(&mut spot, &path, &request, &labels)?);
    }
    // Of a lock of Pio's commands only one thing: `unlock` takes away just that lock.
    let raw = spot.fast && request.unlock && spot.engine.may_edit_locks().is_err();
    if raw {
        for target in &targets {
            if !spot.engine.has_pios_lock(target)? {
                spot.engine.may_edit_locks()?;
            }
        }
    }
    if !spot.fast && (path.split(':').any(is_card_name) || earlier == Earlier::Streets) {
        spot.engine.tell_twin_cards_apart();
    }
    let (before, value_before) = (results_json(&spot), spot.results.ev);
    let node_before = read_node(&mut spot, &path, labels.clone(), false)?;
    let mut frozen = Vec::new();
    let mut blind = 0;
    let mut kind = "all";
    let mut fit = None;
    let mut short = None;
    let mut doubts = Doubts::default();
    let mut edit = Edit::new();
    let mut left_out = Vec::new();
    // Every target or none: an error part way (a hand blocked on one runout, a fit that fails) puts back the decisions
    // changed so far, so no nodelock is left that the edit book (and so undo) does not know of.
    let applied = (|| -> Result<(), String> {
        for target in &targets {
            if raw {
                // (No edit for undo: it knows Theta's nodelocks.)
                spot.engine.unlock_raw(target)?;
                forget(&mut spot, target);
                continue;
            }
            let actions = spot.actions(target)?;
            let asked = if request.unlock { Vec::new() } else { request.shares_asked(&actions)? };
            if !request.unlock {
                doubts.look_at(&mut spot, target, &asked)?;
            }
            edit.remember(&spot, target)?;
            if request.unlock {
                if spot.fast {
                    spot.engine.fast_unlock(target)?;
                } else {
                    spot.engine.cmd(&format!("unlock_node {target}"))?;
                }
                forget(&mut spot, target);
                continue;
            }
            // A runout on which the player has no hand left has no share to set.
            if (request.frequency.is_some() || request.frequencies.is_some()) && targets.len() > 1 && !exploit::some_hand_gets_to(&mut spot, target)? {
                left_out.push(target.clone());
                continue;
            }
            let (strategy, named) = if request.fit.as_deref() == Some("exploit") && spot.fast {
                let (strategy, named, how) = exploit::least_exploitable(&mut spot, target, &request, &labels)?;
                fit = Some(how);
                (strategy, named)
            } else {
                lock_rows(&mut spot, target, &request, &labels, &mut blind, &mut short)?
            };
            if request.partial && !named.iter().any(|x| *x) {
                // Every hand named is blocked by this runout's card (all_runouts): nothing to nodelock here.
                if request.all_runouts && targets.len() > 1 {
                    continue;
                }
                return Err("partial: name the hands to lock (strategy, ranges or painted)".into());
            }
            let NodeKind::Decision { player, .. } = spot.node(target)? else { return Err(format!("{target} is not a decision")) };
            let shares = set_shares::set(&mut spot, target, player, &actions, &asked, &strategy)?;
            frozen.extend(hold_earlier(&mut spot, target, earlier, &mut edit)?);
            if spot.fast {
                spot.engine.fast_lock(target, &strategy, if request.partial { Some(&named) } else { None })?;
            } else {
                let numbers: Vec<String> = strategy.iter().flat_map(|r| r.iter().map(|x| if x.is_finite() { format!("{x}") } else { "0".into() })).collect();
                spot.engine.cmd(&format!("set_strategy {target} {}", numbers.join(" ")))?;
                if request.partial {
                    let mask: Vec<&str> = named.iter().map(|x| if *x { "1" } else { "0" }).collect();
                    spot.engine.cmd(&format!("combo_lock_node {target} {}", mask.join(" ")))?;
                } else {
                    spot.engine.cmd(&format!("lock_node {target}"))?;
                }
            }
            if request.partial {
                kind = "partial";
            }
            // (A nodelock of some hands frees the others, so those it named before too; the first one of a decision starts anew.)
            let goes_on = !request.partial && spot.kept.locked.iter().any(|locked| locked == target) && !spot.kept.held.iter().any(|held| held == target);
            set_listed(&mut spot.kept.locked, target, true);
            let set = spot.nodelocks.set.entry(target.clone()).or_insert_with(|| SetOnPurpose { named: vec![false; NUM_COMBOS], shares: Vec::new() });
            set.named.iter_mut().zip(&named).for_each(|(name, now)| *name = *now || (*name && goes_on));
            set.shares = shares;
            // Set on purpose now: no longer only earlier play kept as solved.
            set_listed(&mut spot.kept.held, target, false);
        }
        if left_out.len() == targets.len() { Err(exploit::no_hand_gets_to(&path)) } else { Ok(()) }
    })();
    if let Err(error) = applied {
        for prior in edit.nodes.iter().rev() {
            let _ = restore(&mut spot, prior);
        }
        return Err(error);
    }
    edit.commit(&mut spot);
    targets.retain(|target| !left_out.contains(target));
    let again = Again { accuracy: request.accuracy, accuracy_of: request.accuracy_of, max: request.max_iterations };
    let run = spot.solve_again(again, |s, to| run_solver(s, to.accuracy, to.max, request.check_every, Some(&request.handle)))?;
    if request.max_iterations == Some(0) {
        spot.kept.stale = Some("nodelocks changed without a solve (max_iterations 0): solve again".into());
    }
    let node = read_node(&mut spot, &path, labels, request.hands)?;
    let (after, value) = (results_json(&spot), spot.results.ev);
    let compare = compare_nodes(&node_before, &node, value_before, value);
    let shown = |x: f64| if x.is_finite() { x } else { 0.0 };
    let mut text = format!(
        "{} {path}{}; solved again: EV OOP {:.3} -> {:.3}, IP {:.3} -> {:.3}\n\n{}",
        if request.unlock { "unlocked" } else { "nodelocked" },
        if targets.len() > 1 { format!(" on {} runouts", targets.len()) } else { String::new() },
        shown(value_before[0]), shown(value[0]), shown(value_before[1]), shown(value[1]),
        node.text
    );
    crate::accuracy::went_to(&run).into_iter().for_each(|l| text.push_str(&format!("\n{l}")));
    if let Some(line) = crate::spike_guard::run_text(&run) {
        text.push_str(&format!("\n{line}"));
    }
    if let Some(w) = &run.settle_warning {
        text.push_str(&format!("\n{}", w.text()));
    }
    if !left_out.is_empty() {
        text.push_str(&format!("\n{} more runout(s) have no hand of the player to act: nothing to nodelock there", left_out.len()));
    }
    if blind > 0 {
        text.push_str(&format!("\n{}", rest_without_ev(blind)));
    }
    let mut out = json!({"handle": request.handle, "path": path, "paths": targets, "lock": if request.unlock { "none" } else { kind }, "locked": spot.kept.locked,
                         "frozen": frozen, "held": spot.kept.held, "edits": spot.nodelocks.edits.len(),
                         "before": before, "after": after, "compare": compare, "node": node.json});
    if blind > 0 {
        out["rest_without_ev"] = json!(blind);
    }
    if !left_out.is_empty() {
        out["runouts_without_hands"] = json!(left_out);
    }
    let missed = fit.or(short).is_some_and(|fit| fit.say(&mut out, &mut text));
    out["run"] = json!(run);
    if missed {
        // (It is no answer to what was asked: nothing goes on as if it had arrived.)
        out["run"]["converged"] = json!(false);
        out["run"]["stopped_by"] = json!(StoppedBy::Iterations);
    }
    doubts.sentences().into_iter().for_each(|why| warn(&mut out, &mut text, why));
    Ok(Output { json: out, text })
}

/// One more of a nodelock's warnings, in the answer's `warnings` and in its text.
pub(super) fn warn(out: &mut Value, text: &mut String, why: String) {
    text.push_str(&format!("\nwarning: {why}"));
    let warnings = out.as_object_mut().map(|answer| answer.entry("warnings").or_insert_with(|| json!([])));
    warnings.and_then(Value::as_array_mut).into_iter().for_each(|warnings| warnings.push(json!(why)));
}

/// `unlock_all`, `undo`, `undo_all`: change the nodelocks, then solve again as postflop_lock does.
fn book_edit(spot: &mut Spot, a: &LockArgs) -> Result<Output, String> {
    if [a.unlock_all, a.undo, a.undo_all].iter().filter(|x| **x).count() > 1 {
        return Err("give one of unlock_all, undo, undo_all".into());
    }
    let before = results_json(spot);
    let mut changed: Vec<String> = Vec::new();
    if a.unlock_all {
        let mut edit = Edit::new();
        if !spot.fast && spot.kept.locked.iter().any(|p| p.split(':').any(is_card_name)) {
            spot.engine.tell_twin_cards_apart();
        }
        for t in spot.kept.locked.clone() {
            edit.remember(spot, &t)?;
            if spot.fast {
                spot.engine.fast_unlock(&t)?;
            } else {
                spot.engine.cmd(&format!("unlock_node {t}"))?;
            }
            changed.push(t);
        }
        if !spot.fast {
            // Nodelocks UPI commands set on the spot (lock_node, lock_line, lock_up_to, combo_lock_node).
            spot.engine.cmd("unlock_all")?;
        }
        keep_nodelocks(spot, |_| false);
        edit.commit(spot);
    } else {
        if !spot.fast {
            return Err("undo: nodelock edits are kept for theta's kernel (algorithm \"theta\") only".into());
        }
        let edits = if a.undo_all {
            std::mem::take(&mut spot.nodelocks.edits)
        } else if let Some(line) = a.line.as_deref() {
            // Pio's undo_edit <node>: the newest edit that changed that decision, at that decision only.
            let (path, _) = resolve(spot, line)?;
            let Some(i) = spot.nodelocks.edits.iter().rposition(|e| e.nodes.iter().any(|p| p.path == path)) else {
                return Err(format!("{path}: no nodelock edit to undo"));
            };
            let e = &mut spot.nodelocks.edits[i];
            let k = e.nodes.iter().position(|p| p.path == path).expect("found above");
            let prior = e.nodes.remove(k);
            if e.nodes.is_empty() {
                spot.nodelocks.edits.remove(i);
            }
            vec![Edit { nodes: vec![prior] }]
        } else {
            match spot.nodelocks.edits.pop() {
                Some(e) => vec![e],
                None => return Err("no nodelock edit to undo".into()),
            }
        };
        // Newest first, each edit's decisions in reverse, so a decision changed twice ends as it was first.
        for e in edits.iter().rev() {
            for prior in e.nodes.iter().rev() {
                restore(spot, prior)?;
                if !changed.contains(&prior.path) {
                    changed.push(prior.path.clone());
                }
            }
        }
    }
    let again = Again { accuracy: a.accuracy, accuracy_of: a.accuracy_of, max: a.max_iterations };
    let run = if changed.is_empty() { None } else { Some(spot.solve_again(again, |s, to| run_solver(s, to.accuracy, to.max, a.check_every, Some(&a.handle)))?) };
    if !changed.is_empty() && a.max_iterations == Some(0) {
        // The strategy sums still hold what the undone nodelocks wrote: the shown strategies are the old ones.
        spot.kept.stale = Some(format!("{} without a solve (max_iterations 0): the strategies shown are from before; solve again", if a.unlock_all { "unlocked" } else { "nodelock edit undone" }));
    }
    let after = results_json(spot);
    let what = if a.unlock_all { "unlocked all" } else if a.undo_all { "undid every nodelock edit" } else { "undid the nodelock edit" };
    let mut text = format!("{what}: {} decision(s); {} nodelocked now", changed.len(), spot.kept.locked.len());
    run.iter().flat_map(crate::accuracy::went_to).for_each(|l| text.push_str(&format!("\n{l}")));
    let mut json = json!({"handle": a.handle, "changed": changed, "locked": spot.kept.locked, "held": spot.kept.held, "edits": spot.nodelocks.edits.len(),
                          "before": before, "after": after, "run": run});
    if a.undo_all && spot.nodelocks.dropped > 0 {
        // The oldest edits were not kept (the caps): the nodelocks are as they were after them, not as solved.
        text.push_str(&format!("; {} older edit(s) were not kept, so their nodelocks stay (unlock_all clears every nodelock)", spot.nodelocks.dropped));
        json["edits_dropped"] = json!(spot.nodelocks.dropped);
    }
    if let Some(why) = &spot.kept.stale {
        text.push_str(&format!("\nnot solved since: {why}"));
    }
    Ok(Output { text, json })
}

/// `earlier`: nodelock the earlier play of `path` at its current strategy (decisions nodelocked already stay as they
/// are), recording each in `edit`. Returns the paths it nodelocked.
fn hold_earlier(spot: &mut Spot, path: &str, earlier: Earlier, edit: &mut Edit) -> Result<Vec<String>, String> {
    let mut todo = Vec::new();
    match earlier {
        Earlier::None => {}
        Earlier::Line | Earlier::Player => {
            let who = match spot.node(path)? {
                NodeKind::Decision { player, .. } => player,
                _ => return Err(format!("{path} is not a decision")),
            };
            for prefix in decisions_before(spot, path)? {
                if let NodeKind::Decision { player, .. } = spot.node(&prefix)? {
                    if earlier == Earlier::Line || player == who {
                        todo.push(prefix);
                    }
                }
            }
        }
        Earlier::Streets => {
            // Pio's lock_up_to the street before this one: every decision of the tree dealt fewer cards.
            let street = match spot.node(path)? {
                NodeKind::Decision { board, .. } => board_cards(&board),
                _ => return Err(format!("{path} is not a decision")),
            };
            let mut stack = vec!["r:0".to_string()];
            while let Some(at) = stack.pop() {
                match spot.node(&at)? {
                    NodeKind::Decision { board, .. } if board_cards(&board) < street => todo.push(at.clone()),
                    NodeKind::Decision { .. } | NodeKind::End { .. } => continue,
                    // A deal to this street or later: nothing below it is earlier.
                    NodeKind::Chance { board } if board_cards(&board) + 1 >= street => continue,
                    NodeKind::Chance { .. } => {}
                }
                for c in spot.children(&at)?.into_iter().rev() {
                    stack.push(format!("{at}:{c}"));
                }
            }
        }
    }
    let mut out = Vec::new();
    for p in todo {
        if spot.kept.locked.contains(&p) {
            continue;
        }
        edit.remember(spot, &p)?;
        let strat = spot.strategy(&p)?;
        if spot.fast {
            spot.engine.fast_lock(&p, &strat, None)?;
        } else {
            let numbers: Vec<String> = strat.iter().flat_map(|r| r.iter().map(|x| if x.is_finite() { format!("{x}") } else { "0".into() })).collect();
            spot.engine.cmd(&format!("set_strategy {p} {}", numbers.join(" ")))?;
            spot.engine.cmd(&format!("lock_node {p}"))?;
        }
        spot.kept.locked.push(p.clone());
        spot.kept.held.push(p.clone());
        out.push(p);
    }
    Ok(out)
}

/// Before and after a lock: game values, and at the node each action's frequency and EV, and
/// each player's EV there.
pub(super) fn compare_nodes(nb: &Node, na: &Node, vb: [f64; 2], va: [f64; 2]) -> Value {
    let change = |before: Option<f64>, after: Option<f64>| json!({"before": before, "after": after, "change": before.zip(after).map(|(b, a)| a - b)});
    let shown = |x: f64| Some(x).filter(|x| x.is_finite());
    let actions: Vec<Value> = na.actions.iter().zip(&nb.actions)
        .map(|(a, b)| json!({"label": a.action.label, "frequency": change(b.frequency, a.frequency), "ev": change(b.ev.flatten(), a.ev.flatten())}))
        .collect();
    let value = |p: usize| change(shown(vb[p]), shown(va[p]));
    let node_ev = |p: usize| json!({"before": nb.values[p].ev, "after": na.values[p].ev});
    json!({"game_value": {"oop": value(0), "ip": value(1)}, "node_ev": {"oop": node_ev(0), "ip": node_ev(1)}, "actions": actions})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocksArgs {
    handle: String,
    /// A decision: also the hands that never fold there.
    #[serde(default)]
    line: Option<String>,
    /// Each nodelock's hands too (Pio's show_locked_combos).
    #[serde(default)]
    combos: bool,
}

pub fn locks_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["handle"], "properties": {
        "handle": {"type": "string"},
        "combos": {"type": "boolean", "default": false, "description": "Also each nodelock's hands: 1326 numbers in Pio's hand order, 1 = nodelocked (Pio's show_locked_combos)."},
        "line": {"type": "string", "description": "A decision, as postflop_node's line: also unbeaten, the hands of the player who acts there that nothing in the other player's range beats on the river (no fit to a frequency lets them fold)."}
    }})
}

pub fn locks(args: &Value) -> Result<Output, String> {
    let request: LocksArgs = crate::parse(args)?;
    let spot = get(&request.handle)?;
    let mut spot = spot.lock().unwrap();
    let unbeaten = match request.line.as_deref() {
        Some(line) => {
            let (path, _) = resolve(&mut spot, line)?;
            let NodeKind::Decision { player, .. } = spot.node(&path)? else {
                return Err(format!("{path} is not a decision"));
            };
            let never = unbeaten_at(&mut spot, &path, player)?;
            Some((0..NUM_COMBOS).filter(|&combo| never[combo]).map(|combo| spot.hands[combo].clone()).collect::<Vec<_>>())
        }
        None => None,
    };
    let list = spot.kept.locked.clone();
    let held = spot.kept.held.clone();
    // What each nodelock set on purpose is: who, where (the line in words) and the nodelocked mix of the range. The
    // decisions only kept as solved by `earlier` (`held`) are listed apart, without details (there can be hundreds).
    let mut details = Vec::new();
    for path in list.iter().filter(|p| !held.contains(p)) {
        let Ok(NodeKind::Decision { player, board, .. }) = spot.node(path) else { continue };
        let range = spot.range_at(path, player)?;
        let strategy = spot.strategy(path).unwrap_or_default();
        let all: Vec<usize> = (0..NUM_COMBOS).collect();
        let actions = action::taken(spot.actions(path).unwrap_or_default(), &strategy, &range, &all);
        let mut detail = json!({"path": path, "player": if player == 0 { "OOP" } else { "IP" }, "board": board, "actions": actions});
        if spot.fast {
            if let Ok(Some((_, mask))) = spot.engine.lock_at(path) {
                // Hands in the range there that the nodelock holds, and whether that is all of them (Pio: whole node).
                let live: Vec<usize> = (0..NUM_COMBOS).filter(|&combo| range.get(combo).is_some_and(|&weight| weight > 0.0)).collect();
                let held = live.iter().filter(|&&combo| mask[combo]).count();
                detail["kind"] = json!(if held == live.len() { "all" } else { "partial" });
                detail["hands_locked"] = json!(held);
                if held < live.len() {
                    // A partial nodelock: the mix of the hands it holds, and their names when there are a few.
                    let locked: Vec<usize> = live.iter().copied().filter(|&combo| mask[combo]).collect();
                    let mix: Vec<Value> = strategy.iter().map(|r| mean(r, &range, &locked).map(finite).unwrap_or(Value::Null)).collect();
                    detail["locked_mix"] = json!(mix);
                    if locked.len() <= 12 {
                        detail["hands"] = json!(locked.iter().map(|&combo| spot.hands[combo].clone()).collect::<Vec<_>>());
                    }
                }
                if request.combos {
                    detail["combos"] = json!(mask.iter().map(|&m| m as u8).collect::<Vec<_>>());
                }
            }
            if let Ok(Some(v)) = spot.engine.incentives_at(path) {
                detail["incentives"] = json!(v);
            }
        }
        details.push(detail);
    }
    // Every nodelocked decision in the tree, whoever set it (postflop_lock, a player model, UPI commands).
    let in_tree = if spot.fast { spot.engine.locked_paths().ok() } else { None };
    let trust = if spot.fast { spot.engine.trust().ok().flatten().map(|(h, p)| json!({"hero": if h == 0 { "OOP" } else { "IP" }, "trust": p})) } else { None };
    let text = if list.is_empty() { "no nodelocked decisions".into() } else { format!("{}\n({} kept as solved for earlier play)", list.join("\n"), held.len()) };
    let mut json = json!({"handle": request.handle, "locked": list, "held": held, "details": details, "in_tree": in_tree, "edits": spot.nodelocks.edits.len(),
                          "incentives": incentive_list(&spot), "trust": trust, "model": as_model::chip(&request.handle), "target": spot.target_said()});
    if let Some(hands) = unbeaten {
        json["unbeaten"] = json!(hands);
    }
    Ok(Output { text, json })
}

/// The decisions with incentives: `[{path, incentives}]` (theta's kernel only).
pub(super) fn incentive_list(spot: &Spot) -> Value {
    json!(spot.nodelocks.incentives.iter().filter_map(|p| spot.engine.incentives_at(p).ok().flatten().map(|v| json!({"path": p, "incentives": v}))).collect::<Vec<_>>())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IncentiveArgs {
    handle: String,
    #[serde(default)]
    line: Option<String>,
    /// One number per action (postflop_node's order), or per action name.
    #[serde(default)]
    incentives: Option<Value>,
    #[serde(default)]
    all_runouts: bool,
    /// Remove this decision's incentives; without a line, every decision's (Pio's clear_incentives).
    #[serde(default)]
    clear: bool,
}

pub fn incentives_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["handle"], "properties": {
        "handle": {"type": "string"},
        "line": {"type": "string", "description": "The decision, as postflop_node's line. Without one: list (or with clear, remove) every decision's incentives."},
        "incentives": {"description": "A bonus per action in the spot's units (as postflop_node's EVs) per unit of the hand's matchup, added to that action's value while solving only (Pio's set_incentives_node); the EVs reported never include it. An array in postflop_node's action order, or an object by action name ({\"bet 75\": 0.5}; actions not named get 0).",
                       "oneOf": [{"type": "array", "items": {"type": "number"}}, {"type": "object", "additionalProperties": {"type": "number"}}]},
        "all_runouts": {"type": "boolean", "default": false, "description": "The same incentives at this action line on every turn and river card (Pio's set_incentives_line)."},
        "clear": {"type": "boolean", "default": false, "description": "Remove the incentives (of line, or of every decision: Pio's clear_incentives)."}
    }})
}

/// `postflop_incentives`: Pio's set_incentives_node / _line, show_incentives and clear_incentives on a spot of
/// theta's kernel. Sets them without solving (postflop_resolve or a nodelock solves on); undo with postflop_lock undo.
pub fn incentives(args: &Value) -> Result<Output, String> {
    let a: IncentiveArgs = crate::parse(args)?;
    let spot = get(&a.handle)?;
    let mut spot = spot.lock().unwrap();
    if !spot.fast {
        return Err("incentives: theta's kernel (algorithm \"theta\") only; use the upi operation's set_incentives_node".into());
    }
    if a.line.is_some() || a.incentives.is_some() || a.clear {
        spot.engine.may_edit_locks()?;
    }
    let mut edit = Edit::new();
    match (&a.line, &a.incentives, a.clear) {
        (None, None, false) => {}
        (None, None, true) => {
            for p in spot.nodelocks.incentives.clone() {
                edit.remember(&spot, &p)?;
                spot.engine.set_incentives(&p, None)?;
            }
            spot.nodelocks.incentives.clear();
        }
        (Some(line), v, clear) => {
            if v.is_some() == clear {
                return Err("give incentives or clear".into());
            }
            let (path, _) = resolve(&mut spot, line)?;
            let actions = spot.actions(&path)?;
            let row: Option<Vec<f32>> = match v {
                None => None,
                Some(Value::Array(xs)) => {
                    if xs.len() != actions.len() {
                        return Err(format!("incentives: {} numbers for {} actions", xs.len(), actions.len()));
                    }
                    Some(xs.iter().map(|x| x.as_f64().filter(|x| x.is_finite()).map(|x| x as f32).ok_or("incentives: finite numbers")).collect::<Result<_, _>>()?)
                }
                Some(Value::Object(m)) => {
                    let mut r = vec![0f32; actions.len()];
                    for (k, x) in m {
                        let x = x.as_f64().filter(|x| x.is_finite()).ok_or(format!("incentives \"{k}\": a finite number"))?;
                        r[action_index(&actions, k)?] = x as f32;
                    }
                    Some(r)
                }
                Some(_) => return Err("incentives: an array or an object".into()),
            };
            let row = row.filter(|r| r.iter().any(|&x| x != 0.0));
            let targets = if a.all_runouts { runouts(&mut spot, &path)? } else { vec![path] };
            for t in &targets {
                edit.remember(&spot, t)?;
                spot.engine.set_incentives(t, row.clone())?;
                set_listed(&mut spot.nodelocks.incentives, t, row.is_some());
            }
        }
        (None, Some(_), _) => return Err("incentives: give the line of the decision".into()),
    }
    if !edit.nodes.is_empty() {
        // Set without a solve: the strategies shown are those before the incentives until the spot is solved on.
        spot.kept.stale = Some("incentives changed without a solve: solve again (postflop_resolve)".into());
    }
    let changed = !edit.nodes.is_empty();
    edit.commit(&mut spot);
    if changed {
        // Measured with them, as a file of this spot is when it is opened.
        spot.results = super::spot_results(&mut spot)?;
        spot.engine.release_pool();
    }
    let list = incentive_list(&spot);
    let n = list.as_array().map_or(0, Vec::len);
    let mut json = json!({"handle": a.handle, "incentives": list});
    if let Some(why) = &spot.kept.stale {
        json["stale"] = json!(why);
    }
    Ok(Output { text: format!("{n} decision(s) with incentives"), json })
}

#[cfg(test)]
mod rest_tests {
    use super::share_rest;

    /// Three actions, one hand; the first is nodelocked at `share`.
    fn rest(before: [f64; 3], share: f64, evs: &[Option<f64>]) -> (Vec<f64>, bool) {
        let mut strat: Vec<Vec<f64>> = before.iter().map(|&x| vec![x]).collect();
        let blind = share_rest(&mut strat, 0, &[Some(share), None, None], evs);
        (strat.iter().map(|r| (r[0] * 1e9).round() / 1e9).collect(), blind)
    }

    /// The rest goes where the hand went in the solve; a hand that never went there, to the best other action by EV (half each until
    /// 2026-12-26), and only without any EV to equal shares, which is said.
    #[test]
    fn the_rest_goes_to_the_best_other_action() {
        let evs = [Some(5.0), Some(1.0), Some(3.0)];
        assert_eq!(rest([0.2, 0.6, 0.2], 0.6, &evs), (vec![0.6, 0.3, 0.1], false));
        assert_eq!(rest([1.0, 0.0, 0.0], 0.6, &evs), (vec![0.6, 0.0, 0.4], false));
        assert_eq!(rest([1.0, 0.0, 0.0], 0.6, &[Some(5.0), Some(-1.0), None]), (vec![0.6, 0.4, 0.0], false));
        assert_eq!(rest([1.0, 0.0, 0.0], 0.6, &[Some(5.0), None, None]), (vec![0.6, 0.2, 0.2], true));
        assert_eq!(rest([1.0, 0.0, 0.0], 1.0, &[None, None, None]), (vec![1.0, 0.0, 0.0], false));
        // What an average keeps of the first iterations is no play (it was raised 38 % of the time and folded 2 %); a real one is.
        let raise_or_fold = [Some(90.0), Some(-7.0), Some(0.0)];
        assert_eq!(rest([0.99998, 0.000019, 0.000001], 0.6, &raise_or_fold), (vec![0.6, 0.0, 0.4], false));
        assert_eq!(rest([0.98, 0.015, 0.005], 0.6, &raise_or_fold), (vec![0.6, 0.3, 0.1], false));
        assert_eq!(rest([0.9999, 0.0001, 0.0], 0.6, &[None, None, None]), (vec![0.6, 0.4, 0.0], false));
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    /// OOP holds a set of deuces (ahead of all IP has) and kings facing a bet IP makes with every hand (three bluffs and AQ): both always call, and kings lose least by a fold.
    fn bluffed(more: &Value) -> String {
        let mut v = json!({"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 100, "oop_range": "2h2d,KhKd", "ip_range": "JcTc,JdTd,JhTh,AcQd",
            "bets": {"oop": {"river": {"bet": [], "raise": []}}, "ip": {"river": {"bet": "100"}}}, "bunching": "none", "device": "cpu", "threads": 1,
            "accuracy": 0.01, "max_iterations": 500, "settle": false, "spike_guard": false});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let h = register(None, build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0);
        lock(&json!({"handle": h, "line": "check", "strategy": {"all": [0, 1]}, "max_iterations": 500, "accuracy": 0})).unwrap();
        h
    }

    fn folds(h: &str) -> [f64; 2] {
        let spot = get(h).unwrap();
        let mut spot = spot.lock().unwrap();
        let rows = spot.strategy("r:0:c:b100").unwrap();
        ["2h2d", "KhKd"].map(|k| rows[0][hands_named(&spot, k).1[0]])
    }

    /// Who folds first where nobody folded: the hand that loses least, though the fold (or the call) was never played and has no EV of its own.
    #[test]
    fn a_frequency_goes_to_the_hands_that_lose_least_where_an_action_was_never_played() {
        let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [100, 100], "other_stacks": [100]}});
        let mut icm_low = icm.clone();
        icm_low["low_memory"] = json!(true);
        for more in [json!({}), json!({"low_memory": true}), json!({"cfr_variant": "dcfr+"}), icm, icm_low, json!({"low_memory": true, "rake": {"fraction": 0.05, "cap": 5}})] {
            let h = bluffed(&more);
            let before = folds(&h);
            assert!(before.iter().all(|&x| x < 0.01), "{more}: {before:?}");
            let fold = |f: f64| lock(&json!({"handle": h, "line": "check, bet 100", "frequency": {"action": "fold", "frequency": f}, "max_iterations": 0})).map(|_| folds(&h)).unwrap();
            let half = fold(0.5);
            assert!(half[0] < 1e-6 && half[1] > 1.0 - 1e-6, "{more}: a set of deuces folds {}, kings {}", half[0], half[1]);
            // And back: the calls return to the hand that wins most by them.
            let all = fold(1.0);
            // (Not of the deuces: nothing IP holds beats them, and such a hand never folds.)
            assert!(all[0] == 0.0 && all[1] > 1.0 - 1e-6, "{more}: {all:?}");
            let back = fold(0.5);
            assert!(back[0] < 1e-6 && back[1] > 1.0 - 1e-6, "{more}, from always folding: {back:?}");
            spots().remove(&h);
        }
    }

    /// The check nodelocked down with "scale" in the default storage, whose averages are never exactly 0: a hand that all but always checked bets
    /// the size that is best for it, not what the first iterations happened to try (19 of 64 such hands bet the pot too, 5 to 8 chips worse).
    #[test]
    fn the_rest_of_a_hand_that_only_checked_goes_to_its_best_bet() {
        let v = json!({"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 300,
            "oop_range": "AA-22,AKs-A2s,KQs-K8s,QJs-Q9s,JTs,J9s,T9s,98s,87s,AKo-ATo,KQo,KJo,QJo", "ip_range": "AA-22,AKs-A2s,KQs-K9s,QJs-Q9s,JTs,T9s,98s,87s,76s,AKo-ATo,KQo,KJo",
            "bets": {"river": {"bet": "33,100", "raise": "60"}}, "bunching": "none", "device": "cpu", "threads": 1, "accuracy": 0.05, "max_iterations": 3000, "settle": false});
        let h = register(None, build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0);
        let read = || node_report(&mut get(&h).unwrap().lock().unwrap(), "r:0", vec![], true).unwrap();
        let before = read();
        let checks = before["actions"][0]["frequency"].as_f64().unwrap();
        lock(&json!({"handle": h, "line": "", "frequency": {"action": "check", "frequency": checks * 0.7}, "fit": "scale", "max_iterations": 0})).unwrap();
        let after = read();
        let nums = |v: &Value| -> Vec<f64> { v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect() };
        let (mut seen, mut wrong) = (0, vec![]);
        for (b, a) in before["hands"].as_array().unwrap().iter().zip(after["hands"].as_array().unwrap()) {
            let (was, is, ev) = (nums(&b["strategy"]), nums(&a["strategy"]), nums(&b["action_ev"]));
            if b["weight"].as_f64().unwrap() <= 0.0 || was[1] + was[2] > HARDLY || ev.iter().any(|x| x.is_nan()) {
                continue;
            }
            seen += 1;
            let best = if ev[1] >= ev[2] { 1 } else { 2 };
            if (is[best] - (1.0 - is[0])).abs() > 1e-6 || (is[0] - 0.7).abs() > 1e-3 {
                wrong.push(format!("{}: {was:?} -> {is:?}, worth {ev:?}", b["hand"]));
            }
        }
        spots().remove(&h);
        assert!(seen > 20 && wrong.is_empty(), "{} of {seen}: {}", wrong.len(), wrong[..wrong.len().min(3)].join("; "));
    }

    /// A quiz: folding the set, which the solve never does and so has no EV for, is a mistake of what the call wins. It was "close", at no loss.
    #[test]
    fn a_quiz_grades_an_action_that_was_never_played() {
        for more in [json!({"low_memory": true}), json!({"low_memory": true, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [100, 100], "other_stacks": [100]}})] {
            let h = bluffed(&more);
            let ask = |hand: &str, action: &str| crate::postflop::quiz(&json!({"handle": h, "line": "check, bet 100", "hand": hand, "action": action})).unwrap().json;
            let worth = get(&h).unwrap().lock().unwrap().scale / 100.0;
            for (hand, least) in [("2h2d", 150.0), ("KhKd", 50.0)] {
                let g = ask(hand, "fold")["grade"].clone();
                assert!(g["verdict"] == "mistake" && g["ev_loss"].as_f64().unwrap() > least * worth, "{more} {hand}: {g}");
                let g = ask(hand, "call")["grade"].clone();
                assert!(g["verdict"] == "best" && g["ev_loss"] == 0.0, "{more} {hand}: {g}");
            }
            spots().remove(&h);
        }
    }

    /// A ladder's overfold is in the same order, and there is one: with the fold's EV missing no hand could leak at all.
    #[test]
    fn a_ladder_leaks_where_an_action_was_never_played() {
        let d = theta_runtime::tempdir::TempDir::new("ladder-unplayed");
        for more in [json!({}), json!({"low_memory": true})] {
            let h = bluffed(&more);
            let r = super::super::ladder::call("postflop_ladder", &json!({"handle": h, "line": "check, bet 100", "leak": "overfold", "steps": [25, 50], "save_to": d.join("x").to_string_lossy(), "max_iterations": 50})).unwrap().unwrap().json;
            for (row, want) in r["rows"].as_array().unwrap().iter().zip([25.0, 50.0]) {
                assert!((row["applied"].as_f64().unwrap() - want).abs() < 1.0, "{more}: {row}");
            }
            spots().remove(&h);
        }
    }

    /// A bonus and a fit "exploit" in every storage and variant: the bonus moves the play, the fit comes to its number, and one that does not says so.
    #[test]
    fn a_bonus_and_a_fit_work_in_every_storage_and_variant() {
        let base = json!({"board": "Kh9h5d2d3c", "pot": 100, "ante": 0, "stack": 300, "oop_range": "AA,KK:0.5,QJs,T9s,A5s", "ip_range": "QQ,JJ,AKs,KQs,T8s,65s:0.7",
            "bets": {"river": {"bet": "50", "raise": "a"}}, "bunching": "none", "device": "cpu", "threads": 1, "accuracy": 0.05, "max_iterations": 2000, "settle": false});
        let mut wrong = vec![];
        for more in [json!({}), json!({"low_memory": true}), json!({"storage": "compact_avg"}), json!({"storage": "16bit"}), json!({"cfr_variant": "dcfr+"}), json!({"cfr_variant": "pcfr+"}), json!({"cfr_variant": "sapcfr+"}),
                     json!({"cfr_variant": "linear"}), json!({"cfr_variant": "dcfr-pf"}), json!({"cfr_variant": "iro-prm+"}), json!({"prune": true}),
                     json!({"low_memory": true, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [300, 300], "other_stacks": [150]}})] {
            let mut v = base.clone();
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let h = register(None, build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0);
            let often = |action: usize, line: &str| {
                let spot = get(&h).unwrap();
                let mut spot = spot.lock().unwrap();
                node_report(&mut spot, line, vec![], false).unwrap()["actions"][action]["frequency"].as_f64().unwrap()
            };
            let (free, worth) = (often(0, "r:0:c:b50"), get(&h).unwrap().lock().unwrap().scale / 100.0);
            incentives(&json!({"handle": h, "line": "check, bet 50", "incentives": {"fold": 200.0 * worth}})).unwrap();
            run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.0, 400, None, None).unwrap();
            let bonus = often(0, "r:0:c:b50");
            if bonus < free + 0.2 {
                wrong.push(format!("{more}: folds {free:.3}, {bonus:.3} with a bonus for it"));
            }
            incentives(&json!({"handle": h, "clear": true})).unwrap();
            if more["storage"] == "compact_avg" || more["storage"] == "16bit" {
                // No nodelock there: said before the fit has changed anything.
                let at = |h: &str| get(h).unwrap().lock().unwrap().engine.iteration().unwrap();
                let before = (at(&h), often(0, "r:0:c:b50"));
                let e = lock(&json!({"handle": h, "line": "check, bet 50", "frequency": {"action": "fold", "frequency": 0.5}, "fit": "exploit"})).unwrap_err();
                assert!(e.contains("lock") && (at(&h), often(0, "r:0:c:b50")) == before, "{more}: {e}");
            } else {
                for want in [0.75, 0.2] {
                    lock(&json!({"handle": h, "unlock_all": true, "max_iterations": 400, "accuracy": 0})).unwrap();
                    let r = lock(&json!({"handle": h, "line": "check, bet 50", "frequency": {"action": "fold", "frequency": want}, "fit": "exploit", "max_iterations": 2000, "accuracy": 0.3})).unwrap().json;
                    // (An average over thousands of iterations moves slowly, a linear one most: near the number, or the answer says that it is not there.)
                    // (Kings here are beaten by nothing: where they leave less than the number, that is the number.)
                    let nearest = r["fit"]["nearest"].as_f64().unwrap_or(want);
                    let off = (r["fit"]["reached"].as_f64().unwrap() - nearest).abs();
                    // (Linear: 0.31 short since the kings, which used to fold for part of it, never do.)
                    let near = if more["cfr_variant"] == "linear" { 0.35 } else { 0.03 };
                    let there = r["fit"]["met"] == true || nearest != want && r["fit"]["why"].is_string() && off < 0.006;
                    if off > near || there != (off < 0.006) || !there && r["run"]["converged"] != false {
                        wrong.push(format!("{more}: {} (converged {})", r["fit"], r["run"]["converged"]));
                    }
                }
                lock(&json!({"handle": h, "unlock_all": true, "max_iterations": 400, "accuracy": 0})).unwrap();
                let r = lock(&json!({"handle": h, "line": "check, bet 50", "frequency": {"action": "fold", "frequency": 0.97}, "fit": "exploit", "max_iterations": 50, "accuracy": 100})).unwrap();
                let said = r.json["warnings"][0].as_str().is_some_and(|w| w.contains("not the 97.0 %")) && r.text.contains("warning: fit");
                // As far as the kings leave it, and said so: nothing was missed.
                let there = r.json["fit"]["nearest"].as_f64().is_some_and(|x| (x - r.json["fit"]["reached"].as_f64().unwrap()).abs() < 0.006) && r.text.contains("never folds");
                if r.json["fit"]["met"] != true && !there && (r.json["run"]["converged"] != false || !said) {
                    wrong.push(format!("{more}: a fit that missed says {} {}", r.json["run"]["converged"], r.json["warnings"]));
                }
            }
            spots().remove(&h);
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
