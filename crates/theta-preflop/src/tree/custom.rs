//! Tree rules supplied from outside the engine, and what such rules may ask
//! about a position.
//!
//! HRC lets the user load a script that decides the raise sizes and calls of
//! a tree. The script engine lives in the `theta-script` crate; this module is
//! the engine's side of it: the trait the tree builder consults
//! ([`CustomRules`], HRC's `PreflopSizing` + `PostflopSizing`), the queries of
//! HRC's script context (`qp`, `IDecisionContext`) as plain functions, and a
//! walk over the tree the rules build ([`decisions`]).
//!
//! The queries mirror the Java methods, including what they do when nobody
//! is to act (HRC asks `hasNextStreetBetting` in that state): the ones that
//! index by the acting player fail there, the others answer.

use theta_runtime::err;
use theta_runtime::error::Error;
use std::fmt;
use std::rc::Rc;

use super::{PostflopRules, PostflopSizings, PostflopTerm, Sizings, Term, TreeRules};
use crate::betting::{format_path, HandSetup, Position};

/// Rules implemented outside this crate. The tree is built on one thread and
/// the solvers keep no reference to the rules afterwards, so an
/// implementation need not be `Send`.
///
/// The methods cannot fail; an implementation that can (a script) records
/// its first error, answers "nothing" from then on, and is asked for the
/// error when the tree is built.
pub trait CustomRules {
    /// Raise sizes (total bets) offered before the flop. The builder clamps
    /// them to the legal range, sorts them and drops duplicates.
    fn sizings_preflop(&self, pos: &Position) -> Vec<i64>;
    /// Whether a call that is not all-in and leaves others to act is offered before the flop.
    fn can_flat_preflop(&self, pos: &Position) -> bool;
    /// Bet and raise sizes after the flop.
    fn sizings_postflop(&self, pos: &Position) -> Vec<i64>;
    /// As [`Self::can_flat_preflop`], after the flop.
    fn can_flat_postflop(&self, pos: &Position) -> bool;
    /// Asked when a street's betting is over (`pos.actor` is `None`):
    /// whether the next street has betting. Otherwise the hand is checked down.
    fn has_next_street(&self, pos: &Position) -> bool;
}

/// A shared [`CustomRules`] object as a variant of [`TreeRules`] and
/// [`PostflopRules`]. Two are equal if they are the same object.
#[derive(Clone)]
pub struct Custom(pub Rc<dyn CustomRules>);

impl Custom {
    pub fn new(rules: Rc<dyn CustomRules>) -> Self {
        Custom(rules)
    }
}

impl fmt::Debug for Custom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Custom(..)")
    }
}

impl PartialEq for Custom {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

const NO_ACTOR: &str = "no player is to act";

/// `sizingBigBlinds`: that many big blinds, within the legal range.
pub fn sizing_big_blinds(pos: &Position, big_blinds: f64) -> i64 {
    pos.clamp_raise(Term::BigBlinds(big_blinds).at(pos))
}

/// `sizingPot`: a raise by that fraction of the pot after calling. `None` when nobody is to act.
pub fn sizing_pot(pos: &Position, fraction: f64) -> Option<i64> {
    pos.actor.map(|_| Term::Pot(fraction).at(pos))
}

/// `sizingGeometric`: the size that gets the stacks in with `bets` equal pot-fraction bets.
pub fn sizing_geometric(pos: &Position, bets: i32) -> Option<i64> {
    if bets <= 1 {
        return Some(pos.max_raise);
    }
    pos.actor.map(|_| super::geometric(pos, bets))
}

/// `sizingGeometricHint`: the geometric size whose pot fraction is nearest to `hint`.
pub fn sizing_geometric_hint(pos: &Position, hint: f64) -> Option<i64> {
    pos.actor.map(|_| super::geometric_hint(pos, hint))
}

/// `sizingsPreflop`: the sizes a text in preflop notation stands for here.
pub fn sizings_preflop(pos: &Position, text: &str) -> Result<Vec<i64>, Error> {
    let sizings = Sizings::parse(text).map_err(|_| err!("Sizing format issue for: {text}"))?;
    let needs_actor = sizings.list.iter().any(|size| size.0.iter().any(|term| matches!(term, Term::Pot(_))));
    if pos.actor.is_none() && needs_actor {
        return Err(NO_ACTOR.into());
    }
    Ok(sizings.at(pos))
}

/// `sizingsPostflop`: the sizes a text in postflop notation stands for here.
pub fn sizings_postflop(pos: &Position, text: &str) -> Result<Vec<i64>, Error> {
    let sizings = PostflopSizings::parse(text).map_err(|_| err!("Sizing format issue for: {text}"))?;
    let needs_actor = sizings.list.iter().any(|term| match term {
        PostflopTerm::GeometricHint(_) | PostflopTerm::Pot(_) => true,
        PostflopTerm::Geometric(bets) => *bets > 1,
        _ => false,
    });
    if pos.actor.is_none() && needs_actor {
        return Err(NO_ACTOR.into());
    }
    Ok(sizings.at(pos))
}

/// `getStackPotRatio`: effective stack behind over the pot, both after calling.
pub fn stack_pot_ratio(pos: &Position) -> Option<f64> {
    pos.actor.map(|_| super::stack_pot_ratio(pos))
}

/// `isDonkBet`: a bet here would lead into the last raiser, who has not acted on this street.
pub fn is_donk_bet(pos: &Position) -> bool {
    super::is_donk_bet(pos)
}

/// `isClosingAction`: nobody is left to act after a call.
pub fn is_closing_action(pos: &Position) -> bool {
    super::is_closing_action(pos)
}

/// `getPlayerIndexSmallBlind`: -1 when the small blind is dead.
pub fn small_blind_seat(setup: &HandSetup) -> i32 {
    if setup.skip_sb {
        -1
    } else {
        setup.players() as i32 - 2
    }
}

/// `isPlayerInPosition`: whether seat `a` acts after seat `b` after the flop.
/// Any integers are accepted, as in HRC.
pub fn is_in_position(setup: &HandSetup, a: i32, b: i32) -> bool {
    let (button, players) = (setup.button() as i32, setup.players() as i32);
    let order = |seat: i32| if seat > button { seat.wrapping_sub(button) } else { seat.wrapping_add(players).wrapping_sub(button) };
    order(a) > order(b)
}

/// One decision of a tree: `<actions so far>|<seat to act>|<action>;<action>;..`
/// in HRC's notation, e.g. `[R250]|1|[F];[C150];[R1000]`. An action that
/// leads to a forced move or to the next street includes what follows.
pub type DecisionLine = String;

/// The tree the rules build (HRC's `GameTreeSpec`), without solving
/// anything: every decision in depth-first order, and the number of ends.
/// Fails above `limit` decisions.
pub fn decisions(
    setup: &HandSetup,
    max_active: usize,
    rules: &TreeRules,
    postflop: &PostflopRules,
    limit: usize,
) -> Result<(Vec<DecisionLine>, usize), Error> {
    decisions_with(setup, max_active, rules, postflop, limit, &mut |_| ())
}

/// As [`decisions`]; `visit` sees the position of every decision, in the same order.
pub fn decisions_with(
    setup: &HandSetup,
    max_active: usize,
    rules: &TreeRules,
    postflop: &PostflopRules,
    limit: usize,
    visit: &mut dyn FnMut(&Position),
) -> Result<(Vec<DecisionLine>, usize), Error> {
    super::take_error();
    let result = walk(setup, max_active, rules, postflop, limit, visit);
    // A null size setting that a decision needed: HRC's script throws at that decision.
    match super::take_error() {
        Some(message) => Err(message),
        None => result,
    }
}

fn walk(
    setup: &HandSetup,
    max_active: usize,
    rules: &TreeRules,
    postflop: &PostflopRules,
    limit: usize,
    visit: &mut dyn FnMut(&Position),
) -> Result<(Vec<DecisionLine>, usize), Error> {
    let mut out = Vec::new();
    let mut ends = 0;
    let root = crate::nash::settle(Position::new(setup), postflop);
    // Depth first without recursion: postflop trees are deep.
    // The tree builder's own check-node policy, which is what the script harness of HRC builds with.
    let check = crate::tree::CheckRules::preflop(crate::tree::CheckNode::FoldTree);
    let mut stack = vec![(root, true)];
    while let Some((pos, fold_when_checking)) = stack.pop() {
        let kids = crate::nash::children(&pos, max_active, fold_when_checking, rules, postflop, &check);
        if kids.is_empty() {
            ends += 1;
            continue;
        }
        if out.len() >= limit {
            return Err(err!("the tree has more than {limit} decisions"));
        }
        let edges: Vec<String> = kids.iter().map(|(kid, _)| format_path(&kid.actions[pos.actions.len()..])).collect();
        out.push(format!("{}|{}|{}", format_path(&pos.actions), pos.actor.expect("a decision has an actor"), edges.join(";")));
        visit(&pos);
        stack.extend(kids.into_iter().rev());
    }
    Ok((out, ends))
}
