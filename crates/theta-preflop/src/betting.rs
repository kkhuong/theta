//! Preflop betting state, legal actions and pot distribution.
//!
//! Ported from HRC classes `lC` (chips and masks), `lB` (who acts next and
//! the legal raise range), `ly` (actions), `lK` + `lH` (final stacks for a
//! showdown outcome, with rake) and `ky` (blind level).
//!
//! Amounts are integers in hundredths of a chip (of the hand's chips: [`crate::grain`]). Seats are in action order
//! and end with the blinds: `.., BU, SB, BB`, or `.., BU, BB` with a dead
//! small blind. Heads-up is `[SB, BB]`.
//!
//! Streets are numbered 0 (preflop) to 3 (river).

use std::fmt;

use theta_runtime::error::Error;
use theta_runtime::rules::TDA_RAISES;

pub use crate::grain::Grain;

/// How antes are posted (`kz`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnteType {
    /// Every player posts the ante.
    #[default]
    Regular,
    /// The big blind posts one ante for the table, before the blind.
    BigBlindAnteFirst,
    /// The big blind posts the blind first, then the ante from what is left.
    BigBlindBlindFirst,
}

/// Extra blind bets posted before the cards are dealt (`kA`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Straddle {
    #[default]
    Off,
    /// The first seat posts two big blinds.
    Single,
    /// The first seat posts two big blinds and the second four.
    Double,
    /// The button posts two big blinds.
    Button,
}

/// Blinds and seating for one hand (`ky` plus the stacks of `kG`).
#[derive(Clone, PartialEq)]
pub struct HandSetup {
    /// Stacks before blinds and antes are posted.
    pub stacks: Vec<i64>,
    pub big_blind: i64,
    pub small_blind: i64,
    pub ante: i64,
    pub ante_type: AnteType,
    pub straddle: Straddle,
    /// Splash pot: money the card room adds to the pot before the deal, in hundredths of a chip (0: none).
    /// Nobody pays it; it is dead money in the main pot ([`BettingState::dead`]), so whoever wins the main
    /// pot takes it (a walk included), it is raked with the pot, and pot-relative sizes see it.
    pub splash: i64,
    /// The small blind is dead: the last seat is the big blind and nobody posts a small blind.
    pub skip_sb: bool,
    /// Blinds move so that nobody misses one (affects the next hand's seating).
    pub moving_button: bool,
    /// Bet caps of a live cash game (not in HRC; none by default).
    pub caps: crate::tree::caps::BetCaps,
    /// How finely this hand's chips are counted ([`crate::grain`]). The play and the strategies do not depend on it; it says
    /// what one of the caller's chips is in the amounts above.
    pub grain: Grain,
}

/// As derived, with the grain only where it is not hundredths: keys made of this text (`realize`'s flop tables) stay as
/// they were for every hand that hundredths hold.
impl fmt::Debug for HandSetup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let HandSetup { stacks, big_blind, small_blind, ante, ante_type, straddle, splash, skip_sb, moving_button, caps, grain } = self;
        let mut out = f.debug_struct("HandSetup");
        out.field("stacks", stacks)
            .field("big_blind", big_blind)
            .field("small_blind", small_blind)
            .field("ante", ante)
            .field("ante_type", ante_type)
            .field("straddle", straddle)
            .field("splash", splash)
            .field("skip_sb", skip_sb)
            .field("moving_button", moving_button)
            .field("caps", caps);
        if *grain != Grain::ONE {
            out.field("grain", grain);
        }
        out.finish()
    }
}

impl HandSetup {
    pub fn new(stacks: Vec<i64>, big_blind: i64, small_blind: i64, ante: i64) -> Self {
        HandSetup {
            stacks,
            big_blind,
            small_blind,
            ante,
            ante_type: AnteType::Regular,
            straddle: Straddle::Off,
            splash: 0,
            skip_sb: false,
            moving_button: false,
            caps: Default::default(),
            grain: Grain::ONE,
        }
    }

    /// The same amounts counted in `grain`.
    pub fn with_grain(mut self, grain: Grain) -> Self {
        self.grain = grain;
        self
    }

    pub fn players(&self) -> usize {
        self.stacks.len()
    }

    /// Seat of the button (`kG.b()`).
    pub fn button(&self) -> usize {
        let n = self.players();
        if n == 2 {
            0
        } else if self.skip_sb {
            n - 2
        } else {
            n - 3
        }
    }

    /// The seat that acts first after the flop when nobody has folded ([`first_after_flop`]).
    pub fn first_after_flop(&self) -> usize {
        first_after_flop(self.players(), self.skip_sb)
    }

    /// `seat`'s place in the order of play after the flop: 0 acts first, the button last ([`postflop_place`]).
    pub fn postflop_place(&self, seat: usize) -> usize {
        postflop_place(self.players(), self.skip_sb, seat)
    }

    /// The largest blind bet, which sets the minimum raise (`ky.a()`).
    pub fn top_blind(&self) -> i64 {
        match self.straddle {
            Straddle::Off => self.big_blind,
            Straddle::Single | Straddle::Button => 2 * self.big_blind,
            Straddle::Double => 4 * self.big_blind,
        }
    }

    /// The seat that acts first (`lB`'s constructor).
    fn first_to_act(&self) -> usize {
        match self.straddle {
            Straddle::Off => 0,
            Straddle::Single => 1,
            Straddle::Double => 2,
            Straddle::Button => self.button() + 1,
        }
    }
}

/// The seat that acts first after the flop at a table of `n` (seats in preflop order, the big blind last): the first
/// one left of the button. The small blind; the big blind heads-up (the small blind is the button) and with a dead
/// small blind. The one place this rule is written: everything that needs who is out of position asks here.
pub fn first_after_flop(n: usize, skip_sb: bool) -> usize {
    if n == 2 || skip_sb {
        n - 1
    } else {
        n - 2
    }
}

/// `seat`'s place in the order of play after the flop: 0 acts first, `n - 1` (the button) last.
pub fn postflop_place(n: usize, skip_sb: bool, seat: usize) -> usize {
    (seat + n - first_after_flop(n, skip_sb)) % n
}

/// The largest bet of a street and the size of its last full raise, from the bets and raises made (totals): TDA rules 45
/// and 49A (decided by the owner 2026-12-24). `first`: the bet the street opens with (the blind or straddle; 0 after the
/// flop); `least`: the smallest full bet. An all-in for less than a full raise lifts the bet and not the size. The next raise
/// is by at least that size over the largest bet, and a player who has acted may raise again only when facing that much,
/// whether one all-in or several short ones together put it there.
fn last_full_raise(first: i64, least: i64, raises: &[i64]) -> (i64, i64) {
    raises.iter().fold((first, least), |(level, full), &to| (level.max(to), full.max(to - level)))
}

/// The least raise of seat `a`, who has chips for one, after the actions `here` of the street; None: only call or fold. `tda`: by the TDA
/// rules ([`last_full_raise`]), else by HRC's.
fn least_raise(setup: &HandSetup, state: &BettingState, here: &[Action], a: usize, tda: bool) -> Option<i64> {
    let raises: Vec<i64> = here.iter().filter(|x| x.kind == ActionKind::Raise).map(|x| x.amount).collect();
    let blind = setup.top_blind();
    let first = if state.street == 0 { blind } else { 0 };
    let (least, may) = if tda {
        let (level, full) = last_full_raise(first, blind, &raises);
        let acted = here.iter().any(|x| x.player as usize == a);
        (level + full, !acted || state.max_bet() - state.bets[a] >= full)
    } else {
        // HRC measures an all-in against the last full raise, and by when a player acted, not by what they face.
        let (mut next, mut level, mut last_full) = (first + blind, first, 0);
        for (i, act) in here.iter().enumerate() {
            if act.kind == ActionKind::Raise && act.amount >= next {
                (next, level, last_full) = (2 * act.amount - level, act.amount, i);
            }
        }
        (next, !here[last_full..].iter().any(|x| x.player as usize == a))
    };
    // Without a raise so far, whoever acts again does so because a short big blind was completed.
    (raises.is_empty() || may).then_some(least)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionKind {
    Fold,
    Check,
    Call,
    Raise,
}

/// One player action (`ly`). For a call `amount` is the chips added; for a
/// raise it is the total bet raised to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Action {
    /// 0 preflop, 1 flop, 2 turn, 3 river.
    pub street: u8,
    pub player: u8,
    pub kind: ActionKind,
    pub amount: i64,
    pub all_in: bool,
    /// The hand's ([`HandSetup::grain`]), for the amount as text.
    pub grain: Grain,
}

impl fmt::Display for Action {
    /// HRC's notation: `F`, `X`, `C900`, `R1000` (amounts in the caller's chips).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let amount = || {
            let (one, places) = (self.grain.per_chip(), self.grain.per_chip().ilog10() as usize);
            let s = format!("{}.{:0places$}", self.amount / one, self.amount % one);
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        match self.kind {
            ActionKind::Fold => write!(f, "F"),
            ActionKind::Check => write!(f, "X"),
            ActionKind::Call => write!(f, "C{}", amount()),
            ActionKind::Raise => write!(f, "R{}", amount()),
        }
    }
}

impl Action {
    /// The same action of the same player at one decision: the amounts are equal, or both are all-ins. One all-in can go by two amounts, the whole
    /// stack or what can be called (`[Position::raise_to]`), and no decision has two all-ins. Every comparison of actions that may come from
    /// different hands (a file, an older program, somebody's line) goes through this or [`Named`].
    pub fn is(&self, other: &Action) -> bool {
        let at = |a: &Action| (a.street, a.player, a.kind);
        at(self) == at(other) && (self.amount == other.amount || (self.kind == ActionKind::Raise && self.all_in && other.all_in))
    }

    /// Whether this action, after `before` and `then`, is an all-in that `text` names by another amount.
    fn is_all_in_named(&self, setup: &HandSetup, before: &[Action], then: &[Action], text: &str) -> bool {
        let typed = || text.strip_prefix('R')?.parse::<f64>().ok().filter(|x| x.is_finite()).map(|x| setup.grain.units(x));
        let (true, ActionKind::Raise, Some(total)) = (self.all_in, self.kind, typed()) else { return false };
        let made_at = before.iter().chain(then).try_fold(Position::new(setup), |pos, &a| pos.replay(a).ok()).and_then(|pos| pos.on_street(self.street).ok());
        made_at.is_some_and(|pos| pos.actor == Some(usize::from(self.player)) && pos.all_in_names().contains(&total))
    }
}

/// Actions named by text ("R250, C150", with or without brackets), to be looked up in a tree.
pub struct Named(Vec<String>);

/// One of the things a name is looked up among: `item` is reached by the actions `named`, which follow those in `before`.
#[derive(Clone, Copy)]
pub struct Candidate<'a, T> {
    pub item: T,
    pub before: &'a [Action],
    pub named: &'a [Action],
}

impl<'a, T> Candidate<'a, T> {
    /// A node, named by all its actions from the start of the hand.
    pub fn node(item: T, path: &'a [Action]) -> Self {
        Candidate { item, before: &[], named: path }
    }
}

/// How a text has to agree with an action.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Match {
    /// The very text a result writes.
    Text,
    /// The same, or an all-in under any of its amounts ([`Position::all_in_names`]).
    AnyAllIn,
}

impl Named {
    pub fn new(text: &str) -> Named {
        let plain: String = text.chars().filter(|c| !c.is_whitespace() && !"[]".contains(*c)).collect();
        Named(plain.split(',').filter(|t| !t.is_empty()).map(String::from).collect())
    }

    /// The candidate with this name. The very text comes first; else an all-in may be named by any amount from what can be called up to the whole stack.
    pub fn find<'a, T>(&self, setup: &HandSetup, candidates: impl Iterator<Item = Candidate<'a, T>> + Clone) -> Option<T> {
        self.best_match(setup, candidates.filter(|c| self.is_as_long_as(c.named)))
    }

    /// The same for the way down to the named decision: the node of `children` the name goes on with. Begin at the root itself: what a
    /// postflop calculation starts with is part of the name.
    pub fn next<'a, T>(&self, setup: &HandSetup, children: impl Iterator<Item = (T, &'a [Action])> + Clone) -> Option<T> {
        self.best_match(setup, children.map(|(child, path)| Candidate::node(child, path)))
    }

    fn best_match<'a, T>(&self, setup: &HandSetup, candidates: impl Iterator<Item = Candidate<'a, T>> + Clone) -> Option<T> {
        let matching = |how| candidates.clone().find(|c| self.begins_with(setup, c, how));
        matching(Match::Text).or_else(|| matching(Match::AnyAllIn)).map(|c| c.item)
    }

    /// Whether the name has as many actions as `path`. It compares no action: [`Self::next`] has done that on the way to `path`.
    pub fn is_as_long_as(&self, path: &[Action]) -> bool {
        self.0.len() == path.len()
    }

    fn begins_with<T>(&self, setup: &HandSetup, candidate: &Candidate<T>, how: Match) -> bool {
        let Candidate { before, named, .. } = candidate;
        named.len() <= self.0.len()
            && named.iter().zip(&self.0).enumerate().all(|(i, (action, text))| {
                action.to_string() == *text || (how == Match::AnyAllIn && action.is_all_in_named(setup, before, &named[..i], text))
            })
    }
}

/// Formats an action sequence like Java's `List.toString`: `[R1000, C900]`.
pub fn format_path(actions: &[Action]) -> String {
    let parts: Vec<String> = actions.iter().map(|a| a.to_string()).collect();
    format!("[{}]", parts.join(", "))
}

/// Chips and status masks (`lC`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BettingState {
    /// Chips each player has left.
    pub stacks: Vec<i64>,
    /// Chips bet on this street.
    pub bets: Vec<i64>,
    /// Chips already in the pot: antes, and the bets of players who folded.
    pub committed: Vec<i64>,
    /// Dead money of the main pot: the ante the big blind pays for the table, plus the splash pot
    /// ([`HandSetup::splash`]), which nobody pays.
    pub dead: i64,
    /// Players who checked, called or raised.
    pub acted: u32,
    pub folded: u32,
    /// Players who raised all-in ([`Self::is_all_in`]).
    raised_all_in: u32,
    /// 0 preflop, 1 flop, 2 turn, 3 river.
    pub street: u8,
    /// Bets and raises on this street; preflop the blinds count as the first.
    pub raises: u32,
    /// Calls since the last raise.
    pub calls: u32,
    /// [`HandSetup::skip_sb`]: who is in the worst position.
    pub skip_sb: bool,
}

impl BettingState {
    /// Posts antes and blinds.
    pub fn new(setup: &HandSetup) -> Self {
        let n = setup.players();
        let mut stacks = setup.stacks.clone();
        let mut bets = vec![0i64; n];
        let mut committed = vec![0i64; n];
        let mut dead = 0;
        let bb = n - 1;
        let sb = if setup.skip_sb { None } else { Some(n - 2) };
        let post = |stacks: &mut [i64], into: &mut [i64], seat: usize, amount: i64| {
            let paid = stacks[seat].min(amount);
            stacks[seat] -= paid;
            into[seat] += paid;
        };
        let blinds = |stacks: &mut [i64], bets: &mut [i64]| {
            if let Some(sb) = sb {
                post(stacks, bets, sb, setup.small_blind);
            }
            post(stacks, bets, bb, setup.big_blind);
        };
        match setup.ante_type {
            AnteType::Regular => {
                for seat in 0..n {
                    post(&mut stacks, &mut committed, seat, setup.ante);
                }
                blinds(&mut stacks, &mut bets);
            }
            AnteType::BigBlindAnteFirst => {
                dead = setup.ante.min(stacks[bb]);
                stacks[bb] -= dead;
                blinds(&mut stacks, &mut bets);
            }
            AnteType::BigBlindBlindFirst => {
                blinds(&mut stacks, &mut bets);
                dead = setup.ante.min(stacks[bb]);
                stacks[bb] -= dead;
            }
        }
        dead += setup.splash;
        let mut straddle = |seat: usize, to: i64| {
            let owed = to - bets[seat];
            post(&mut stacks, &mut bets, seat, owed);
        };
        match setup.straddle {
            Straddle::Off => {}
            Straddle::Single => straddle(0, 2 * setup.big_blind),
            Straddle::Double => {
                straddle(0, 2 * setup.big_blind);
                straddle(1, 4 * setup.big_blind);
            }
            Straddle::Button => straddle(setup.button(), 2 * setup.big_blind),
        }
        BettingState { stacks, bets, committed, dead, acted: 0, folded: 0, raised_all_in: 0, street: 0, raises: 1, calls: 0, skip_sb: setup.skip_sb }
    }

    pub fn players(&self) -> usize {
        self.stacks.len()
    }

    pub fn is_folded(&self, seat: usize) -> bool {
        self.folded & (1 << seat) != 0
    }

    pub fn has_acted(&self, seat: usize) -> bool {
        self.acted & (1 << seat) != 0
    }

    /// Whether a player has nothing more to decide: his whole stack is in, or he raised all-in and keeps a rest that nobody left could call
    /// ([`Position::raise_to`]). Ask here, never whether his stack is 0. (Who only calls, with chips behind, is not all-in.)
    pub fn is_all_in(&self, seat: usize) -> bool {
        self.stacks[seat] == 0 || self.raised_all_in & (1 << seat) != 0
    }

    /// Players still in the hand who are not all-in.
    pub fn live_players(&self) -> usize {
        (0..self.players()).filter(|&i| !self.is_folded(i) && !self.is_all_in(i)).count()
    }

    pub fn max_bet(&self) -> i64 {
        self.bets.iter().copied().fold(0, i64::max)
    }

    /// The most any opponent still in the hand can have in front of them.
    pub fn max_opponent_total(&self, seat: usize) -> i64 {
        (0..self.players())
            .filter(|&i| i != seat && !self.is_folded(i))
            .map(|i| self.stacks[i] + self.bets[i])
            .fold(0, i64::max)
    }

    /// All chips in the middle: bets, earlier contributions and dead money (`lC.a()`).
    pub fn pot(&self) -> i64 {
        self.bets.iter().sum::<i64>() + self.committed.iter().sum::<i64>() + self.dead
    }

    pub fn acted_players(&self) -> Vec<usize> {
        (0..self.players()).filter(|&i| self.has_acted(i)).collect()
    }

    pub fn unfolded_players(&self) -> Vec<usize> {
        (0..self.players()).filter(|&i| !self.is_folded(i)).collect()
    }

    /// Collects the bets and starts the next street (`lC.a()`).
    pub fn next_street(&self) -> BettingState {
        let mut s = self.clone();
        for seat in 0..s.players() {
            s.committed[seat] += s.bets[seat];
            s.bets[seat] = 0;
        }
        s.street += 1;
        s.raises = 0;
        s.calls = 0;
        s
    }

    /// Each of the tied `winners` of `pot` and what he gets ([`theta_cards::pots::chop`]).
    pub fn shares(&self, pot: i64, winners: &[usize]) -> impl Iterator<Item = (usize, i64)> {
        let mut winners = winners.to_vec();
        winners.sort_by_key(|&w| postflop_place(self.players(), self.skip_sb, w));
        let ties = winners.len();
        winners.into_iter().zip(theta_cards::pots::chop(pot, ties))
    }

    /// The chips after the actions of a path, which is a legal one (`lC.a(List)`).
    pub fn after(setup: &HandSetup, path: &[Action]) -> BettingState {
        let mut state = BettingState::new(setup);
        for action in path {
            while action.street > state.street {
                state = state.next_street();
            }
            state = state.apply(*action);
        }
        state
    }

    pub(crate) fn apply(&self, action: Action) -> BettingState {
        let p = action.player as usize;
        assert!(!self.is_folded(p), "player already folded");
        let mut s = self.clone();
        match action.kind {
            ActionKind::Fold => {
                s.committed[p] += s.bets[p];
                s.bets[p] = 0;
                s.folded |= 1 << p;
            }
            ActionKind::Check => s.acted |= 1 << p,
            ActionKind::Call => {
                s.bets[p] += action.amount;
                s.stacks[p] -= action.amount;
                s.acted |= 1 << p;
                s.calls += 1;
            }
            ActionKind::Raise => {
                s.stacks[p] -= action.amount - s.bets[p];
                s.bets[p] = action.amount;
                s.acted |= 1 << p;
                s.raises += 1;
                s.calls = 0;
                s.raised_all_in |= u32::from(action.all_in) << p;
            }
        }
        assert!(s.stacks[p] >= 0, "remaining chips below zero");
        s
    }
}

/// A point in the hand: the chips, the actions so far, who acts next and how
/// much they may raise (`lB`).
#[derive(Debug, Clone)]
pub struct Position<'a> {
    pub setup: &'a HandSetup,
    pub state: BettingState,
    pub actions: Vec<Action>,
    /// Index into `actions` of the last raise.
    last_raise: Option<usize>,
    /// Index into `actions` where the current street begins.
    street_start: usize,
    /// Seat to act, or `None` when the betting is over.
    pub actor: Option<usize>,
    /// Smallest legal raise (total bet), or -1 if the actor cannot raise.
    pub min_raise: i64,
    /// Largest useful raise: all-in, capped by what any opponent can call. A raise to this much or more is an all-in
    /// ([`Self::all_in_names`]).
    pub max_raise: i64,
}

impl<'a> Position<'a> {
    pub fn new(setup: &'a HandSetup) -> Self {
        Self::build(setup, BettingState::new(setup), Vec::new(), None, 0)
    }

    fn build(
        setup: &'a HandSetup,
        state: BettingState,
        actions: Vec<Action>,
        last_raise: Option<usize>,
        street_start: usize,
    ) -> Self {
        let n = state.players();
        let here = &actions[street_start..];
        // A raise on an earlier street no longer closes the action.
        let last_raiser = last_raise.filter(|&i| actions[i].street >= state.street).map(|i| actions[i].player as usize);
        let first = match here.last() {
            Some(a) => a.player as usize + 1,
            None if state.street == 0 => setup.first_to_act(),
            None => setup.first_after_flop(),
        };
        let mut actor = None;
        for seat in (first..first + n).map(|s| s % n) {
            if last_raiser == Some(seat) {
                break;
            }
            if state.is_folded(seat) {
                continue;
            }
            if !state.has_acted(seat) {
                actor = Some(seat);
                break;
            }
            if !state.is_all_in(seat) {
                let acted_here = here.iter().any(|a| a.player as usize == seat);
                if state.max_bet() > state.bets[seat] || (!acted_here && state.live_players() > 1) {
                    actor = Some(seat);
                    break;
                }
            }
        }

        let mut min_raise = -1;
        let mut max_raise = -1;
        if let Some(a) = actor {
            let total = state.stacks[a] + state.bets[a];
            let max_bet = state.max_bet();
            let cap = state.max_opponent_total(a);
            max_raise = total.min(cap);
            // Somebody must be able to call more than the largest bet.
            if total > max_bet && cap > max_bet && state.live_players() != 1 {
                min_raise = least_raise(setup, &state, here, a, TDA_RAISES).unwrap_or(-1);
            }
        }
        Position { setup, state, actions, last_raise, street_start, actor, min_raise, max_raise }
    }

    /// The same position over another copy of its setup, for a caller that
    /// must keep a position longer than it can borrow the setup.
    pub fn with_setup<'b>(&self, setup: &'b HandSetup) -> Position<'b> {
        Position {
            setup,
            state: self.state.clone(),
            actions: self.actions.clone(),
            last_raise: self.last_raise,
            street_start: self.street_start,
            actor: self.actor,
            min_raise: self.min_raise,
            max_raise: self.max_raise,
        }
    }

    pub fn can_raise(&self) -> bool {
        self.min_raise > 0
    }

    /// The last raise of the hand, if any.
    pub fn last_raise(&self) -> Option<&Action> {
        self.last_raise.map(|i| &self.actions[i])
    }

    /// Clamps a raise size to the legal range (`mG.a(lB, long)`).
    pub fn clamp_raise(&self, total: i64) -> i64 {
        total.max(self.min_raise).min(self.max_raise)
    }

    /// The amounts one all-in of the player to act can go by: from what can be called ([`Self::max_raise`]) to his whole stack.
    pub fn all_in_names(&self) -> std::ops::RangeInclusive<i64> {
        self.max_raise..=self.whole_stack()
    }

    /// What the player to act has, his bet on this street included.
    fn whole_stack(&self) -> i64 {
        let a = self.actor.expect("no player to act");
        self.state.bets[a] + self.state.stacks[a]
    }

    pub fn can_check(&self) -> bool {
        let a = self.actor.expect("no player to act");
        if self.state.street > 0 {
            self.state.raises == 0
        } else {
            self.state.bets[a] >= self.state.max_bet()
        }
    }

    /// The actions of the current street.
    pub fn street_actions(&self) -> &[Action] {
        &self.actions[self.street_start..]
    }

    /// Deals the next street: bets go to the pot and the action starts over (`lB.a()`).
    pub fn next_street(&self) -> Position<'a> {
        Self::build(self.setup, self.state.next_street(), self.actions.clone(), self.last_raise, self.actions.len())
    }

    pub fn apply(&self, action: Action) -> Position<'a> {
        assert_eq!(Some(action.player as usize), self.actor, "action by a player who is not to act");
        let state = self.state.apply(action);
        let mut actions = self.actions.clone();
        actions.push(action);
        let last_raise = if action.kind == ActionKind::Raise { Some(actions.len() - 1) } else { self.last_raise };
        Self::build(self.setup, state, actions, last_raise, self.street_start)
    }

    /// The same position once the streets up to `street` are dealt.
    pub fn on_street(&self, street: u8) -> Result<Position<'a>, Error> {
        let mut pos = self.clone();
        while street > pos.state.street {
            if pos.actor.is_some() {
                return Err(Error::new(format!("comes before the betting of street {} is over", pos.state.street)));
            }
            pos = pos.next_street();
        }
        Ok(pos)
    }

    /// Follows an action recorded elsewhere (a saved tree, a hand history),
    /// dealing the streets in between, and checks that it is what the
    /// player could do here. A raise may be one the other rule for short all-ins allows (HRC's): files made by HRC have them.
    pub fn replay(&self, action: Action) -> Result<Position<'a>, String> {
        let pos = self.on_street(action.street).map_err(|e| format!("{action} {e}"))?;
        if pos.actor != Some(action.player as usize) || action.street != pos.state.street {
            return Err(format!("{action} by player {} is out of turn", action.player));
        }
        let next = match action.kind {
            ActionKind::Fold => pos.fold(),
            ActionKind::Check if pos.can_check() => pos.check(),
            // A player with no chips left "calls" nothing, even where a check is free.
            ActionKind::Call => pos.call(),
            ActionKind::Raise if pos.may_have_raised() => pos.raise_as_given(action.amount),
            _ => return Err(format!("{action} is not possible after [{}]", format_path(&pos.actions))),
        };
        match next.actions.last() {
            Some(&done) if done == action => Ok(next),
            Some(done) => {
                // (The same amount may be all a player has or not.)
                let said = |a: &Action| if a.all_in { format!("{a} all-in") } else { a.to_string() };
                Err(format!("{} is not legal after [{}]; expected {}", said(&action), format_path(&pos.actions), said(done)))
            }
            None => unreachable!(),
        }
    }

    fn action(&self, kind: ActionKind, amount: i64, all_in: bool) -> Action {
        Action { street: self.state.street, player: self.actor.expect("no player to act") as u8, kind, amount, all_in, grain: self.setup.grain }
    }

    pub fn fold(&self) -> Position<'a> {
        self.apply(self.action(ActionKind::Fold, 0, false))
    }

    pub fn check(&self) -> Position<'a> {
        assert!(self.can_check());
        self.apply(self.action(ActionKind::Check, 0, false))
    }

    /// Calls the current bet. A caller always pays up to a full big blind,
    /// even when the big blind itself is all-in for less.
    pub fn call(&self) -> Position<'a> {
        let a = self.actor.expect("no player to act");
        let amount = if self.can_check() {
            0
        } else {
            let to = if self.state.street > 0 { self.state.max_bet() } else { self.state.max_bet().max(self.setup.big_blind) };
            self.state.stacks[a].min(to - self.state.bets[a])
        };
        self.apply(self.action(ActionKind::Call, amount, amount >= self.state.stacks[a]))
    }

    /// The same position with the least raise by the other rule for short all-ins: HRC's.
    fn by_other_rule(&self) -> Position<'a> {
        let mut pos = self.clone();
        // As `build` asks: chips to raise with, and somebody to call them.
        if let Some(a) = self.actor {
            let (total, max_bet, cap) = (self.state.stacks[a] + self.state.bets[a], self.state.max_bet(), self.state.max_opponent_total(a));
            if total > max_bet && cap > max_bet && self.state.live_players() != 1 {
                pos.min_raise = least_raise(self.setup, &self.state, &self.actions[self.street_start..], a, !TDA_RAISES).unwrap_or(-1);
            }
        }
        pos
    }

    /// Whether the player to act can raise by the TDA rules or by HRC's: for actions made elsewhere ([`Self::raise_as_given`]).
    pub fn may_have_raised(&self) -> bool {
        self.can_raise() || self.by_other_rule().can_raise()
    }

    /// [`Self::raise_to`] for a raise that was made elsewhere (a saved tree, a line somebody played): one that only the other
    /// rule for short all-ins allows stays as it is, where the hand's own would lift it to the least raise or not have it. Trees
    /// are built by [`Self::raise_to`] alone.
    pub fn raise_as_given(&self, total: i64) -> Position<'a> {
        if self.may_have_raised() && self.whole_stack() == total {
            return self.apply(self.action(ActionKind::Raise, total, true));
        }
        let other = self.by_other_rule();
        // A size neither rule allows is moved into the range of the hand's own.
        if other.can_raise() && (!self.can_raise() || (other.min_raise..self.min_raise).contains(&total)) {
            other.raise_to(total)
        } else {
            self.raise_to(total)
        }
    }

    /// Raises to `total`, clamped to the legal range. An all-in is what can be called: the whole stack, or what the deepest opponent has.
    pub fn raise_to(&self, total: i64) -> Position<'a> {
        let to = total.max(self.min_raise);
        self.apply(self.action(ActionKind::Raise, to.min(self.max_raise), to >= self.max_raise))
    }
}

/// Which pots are raked (`lI`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RakeType {
    /// "No flop, no drop": a hand that ends without a showdown is not raked.
    NoFlopNoDrop,
    /// Hands ending preflop without a showdown are raked only if they were 3-bet.
    GgNetwork,
    /// Every pot is raked.
    Full,
}

/// Rake as a fraction of each pot, capped per hand (`lH`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rake {
    pub fraction: f64,
    /// Cap in hundredths of a chip.
    pub cap: i64,
    pub kind: RakeType,
}

impl Rake {
    pub fn take(&self, pot: i64, taken: i64, showdown: bool, actions: &[Action]) -> i64 {
        if self.fraction <= 0.0 || self.cap - taken <= 0 {
            return 0;
        }
        let raked = showdown
            || match self.kind {
                RakeType::NoFlopNoDrop => false,
                RakeType::GgNetwork => actions.iter().filter(|a| a.kind == ActionKind::Raise).count() > 1,
                RakeType::Full => true,
            };
        if !raked {
            return 0;
        }
        let rake = crate::jmath::round(pot as f64 * self.fraction);
        rake.min(self.cap - taken)
    }
}

/// The stacks after a hand, for one showdown outcome.
#[derive(Debug, Clone)]
pub struct EndState {
    pub stacks: Vec<i64>,
    /// Whether any pot was split between tied hands.
    pub split: bool,
    /// For each player who busted, the players who won their last chips.
    pub busted_by: Vec<Option<Vec<usize>>>,
    /// Number of players who had not folded.
    pub contestants: usize,
}

// As in HRC (`lF`), two end states are the same if stacks, split flag and
// bust lists agree; how many players saw the showdown is not compared.
impl PartialEq for EndState {
    fn eq(&self, other: &Self) -> bool {
        self.stacks == other.stacks && self.split == other.split && self.busted_by == other.busted_by
    }
}

impl Eq for EndState {}

impl std::hash::Hash for EndState {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.stacks.hash(state);
        self.split.hash(state);
        self.busted_by.hash(state);
    }
}

/// Distributes the pots of a finished hand (`lH.a(lK, int[], List, boolean)`).
///
/// `ranks[i]` is the hand strength of the i-th unfolded player; higher wins
/// and equal values tie. Side pots are built from the amounts invested, each
/// pot is raked separately, and what a pot does not divide into goes a unit each
/// to the tied winners from the worst position on ([`theta_cards::pots::chop`]).
///
/// The chips that nobody matched go back to their owner first, and only the contested pot is raked.
pub fn end_state(final_state: &BettingState, ranks: &[i32], rake: Option<&Rake>, actions: &[Action]) -> EndState {
    let n = final_state.players();
    let unfolded = final_state.unfolded_players();
    assert_eq!(ranks.len(), unfolded.len());
    let mut invested: Vec<i64> = (0..n).map(|i| final_state.committed[i] + final_state.bets[i]).collect();
    let mut start_stacks = final_state.stacks.clone();
    // The uncalled part of the biggest investment goes back before the pots are built, so that no rake is taken on it.
    if let Some(top) = (0..n).max_by_key(|&p| (invested[p], std::cmp::Reverse(p))) {
        let second = (0..n).filter(|&p| p != top).map(|p| invested[p]).max().unwrap_or(0);
        if invested[top] > second {
            start_stacks[top] += invested[top] - second;
            invested[top] = second;
        }
    }
    let final_stacks = &start_stacks;
    // A pot that saw a flop is raked like a showdown.
    let showdown = unfolded.len() > 1 || final_state.street > 0;

    struct Entry {
        rank: i32,
        invested: i64,
        player: usize,
    }
    let mut order: Vec<Entry> = unfolded
        .iter()
        .zip(ranks)
        .map(|(&player, &rank)| Entry { rank, invested: invested[player], player })
        .collect();
    order.sort_by(|a, b| {
        b.rank.cmp(&a.rank).then(a.invested.cmp(&b.invested)).then(b.player.cmp(&a.player))
    });
    let mut position = vec![None; n];
    for (i, e) in order.iter().enumerate() {
        position[e.player] = Some(i);
    }

    let mut stacks = final_stacks.clone();
    let mut busted_by: Vec<Option<Vec<usize>>> = vec![None; n];
    let mut split = false;
    let mut level = 0i64;
    let mut raked = 0i64;
    for i in 0..order.len() {
        if i != 0 && order[i].invested <= level {
            continue;
        }
        let ties = 1 + order[i + 1..].iter().take_while(|e| e.rank == order[i].rank).count();
        split |= ties > 1;
        let winners: Vec<usize> = order[i..i + ties].iter().map(|e| e.player).collect();
        let mut pot = if i == 0 { final_state.dead } else { 0 };
        let mut contributors = 0;
        for p in 0..n {
            if i == 0 || invested[p] - level > 0 {
                pot += (invested[p] - level).min(order[i].invested - level);
                contributors += 1;
                let beaten = position[p].map_or(true, |q| order[q].rank < order[i].rank);
                if final_stacks[p] == 0 && invested[p] <= order[i].invested && beaten {
                    busted_by[p] = Some(winners.clone());
                }
            }
        }
        level = order[i].invested;
        if contributors > 1 {
            if let Some(r) = rake {
                let fee = r.take(pot, raked, showdown, actions);
                pot -= fee;
                raked += fee;
            }
        }
        final_state.shares(pot, &winners).for_each(|(w, share)| stacks[w] += share);
    }
    for p in 0..n {
        if invested[p] > level {
            stacks[p] += invested[p] - level;
        }
    }
    for list in busted_by.iter_mut().flatten() {
        list.sort_unstable();
    }
    // A pot of less than a hundredth of a chip per winner (after rake, or split) can leave a winner with nothing.
    debug_assert!((0..n).all(|p| busted_by[p].is_none() || stacks[p] == 0));
    debug_assert!(split || raked > 0 || (0..n).all(|p| busted_by[p].is_some() == (stacks[p] == 0)));
    debug_assert_eq!(
        stacks.iter().sum::<i64>() + raked,
        final_state.dead + invested.iter().sum::<i64>() + final_stacks.iter().sum::<i64>()
    );
    EndState { stacks, split, busted_by, contestants: unfolded.len() }
}

/// Showdown outcomes in the order of HRC's equity tables: each digit is a
/// player's finishing rank (`EvalResultHandler.ResultIndex2w` / `3w`).
pub const OUTCOMES_2WAY: [[u8; 2]; 3] = [[1, 1], [1, 2], [2, 1]];
pub const OUTCOMES_3WAY: [[u8; 3]; 13] = [
    [1, 1, 1], [1, 1, 3], [1, 3, 1], [1, 2, 2], [1, 2, 3], [1, 3, 2], [2, 1, 2],
    [2, 2, 1], [2, 1, 3], [2, 3, 1], [3, 1, 1], [3, 1, 2], [3, 2, 1],
];

/// End states of a finished hand, one per showdown outcome (one in total if
/// the pot is uncontested).
pub fn end_states(position: &Position, rake: Option<&Rake>) -> Vec<EndState> {
    end_states_of(&position.state, rake, &position.actions)
}

/// The same for a bare betting state (`lH.a(lK)`).
pub fn end_states_of(state: &BettingState, rake: Option<&Rake>, actions: &[Action]) -> Vec<EndState> {
    let strength = |place: &[u8]| -> Vec<i32> { place.iter().map(|&p| 10 - p as i32).collect() };
    match state.unfolded_players().len() {
        1 => vec![end_state(state, &[1], rake, actions)],
        2 => OUTCOMES_2WAY.iter().map(|o| end_state(state, &strength(o), rake, actions)).collect(),
        3 => OUTCOMES_3WAY.iter().map(|o| end_state(state, &strength(o), rake, actions)).collect(),
        k => panic!("showdowns between {k} players are not supported"),
    }
}

/// The betting after the given players moved all-in and everyone else
/// folded, in seat order and without regard to raise sizes (`lL`).
pub fn all_in_state(setup: &HandSetup, players: &[usize]) -> BettingState {
    let mut state = BettingState::new(setup);
    for seat in 0..setup.players() {
        let action = if players.contains(&seat) {
            Action { street: 0, player: seat as u8, kind: ActionKind::Raise, amount: state.bets[seat] + state.stacks[seat], all_in: true, grain: setup.grain }
        } else {
            Action { street: 0, player: seat as u8, kind: ActionKind::Fold, amount: 0, all_in: false, grain: setup.grain }
        };
        state = state.apply(action);
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play<'a>(setup: &'a HandSetup, script: &str) -> Position<'a> {
        let mut pos = Position::new(setup);
        for step in script.split_whitespace() {
            pos = match step {
                "f" => pos.fold(),
                "x" => pos.check(),
                "c" => pos.call(),
                "r" => pos.raise_to(pos.max_raise),
                other => panic!("{other}"),
            };
        }
        pos
    }

    /// What a split pot leaves over goes a unit each to the tied players from the worst position on: small blind, big blind, then from the first seat to
    /// the button; heads-up and after a dead small blind the big blind first.
    #[test]
    fn odd_units_go_round_from_the_worst_position() {
        // Everybody all-in for the same but for `splash`, which makes the pot no multiple; what each has more than an even share, by seat (BTN, SB, BB last).
        let more = |players: usize, splash: i64, skip_sb: bool| {
            let mut setup = HandSetup::new(vec![1_000; players], 100, 50, 0);
            (setup.splash, setup.skip_sb) = (splash, skip_sb);
            let pos = play(&setup, &format!("r{}", " c".repeat(players - 1)));
            let end = end_state(&pos.state, &vec![7; players], None, &pos.actions);
            assert!(end.split && end.stacks.iter().sum::<i64>() == 1_000 * players as i64 + splash);
            end.stacks.iter().map(|s| s - 1_000).collect::<Vec<_>>()
        };
        for (players, splash, skip_sb, want) in [
            (3, 1, false, vec![0, 1, 0]),
            (3, 2, false, vec![0, 1, 1]),
            (3, 5, false, vec![1, 2, 2]),
            (6, 3, false, vec![1, 0, 0, 0, 1, 1]),
            (6, 5, false, vec![1, 1, 1, 0, 1, 1]),
            (2, 1, false, vec![0, 1]),
            (3, 2, true, vec![1, 0, 1]),
        ] {
            assert_eq!(more(players, splash, skip_sb), want, "{players} players, {splash} over, dead small blind {skip_sb}");
        }
        // Of two pots each goes round by itself: 301 of the button's 300 in and the splash, by three; the other 2 x 700 by the blinds.
        let mut setup = HandSetup::new(vec![301, 1_000, 1_001], 100, 50, 0);
        setup.splash = 1;
        let pos = play(&setup, "r r c");
        let end = end_state(&pos.state, &[7, 7, 7], None, &pos.actions);
        assert_eq!(end.stacks, [301, 1_001, 1_001]);
    }

    #[test]
    fn heads_up_push_fold() {
        let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
        let start = Position::new(&setup);
        assert_eq!(start.actor, Some(0));
        assert_eq!((start.min_raise, start.max_raise), (20_000, 100_000));
        // Small blind folds: the big blind may only check, then the hand is over.
        let walk = play(&setup, "f");
        assert_eq!(walk.actor, Some(1));
        assert!(walk.can_check() && !walk.can_raise());
        let walk = walk.check();
        assert_eq!(walk.actor, None);
        assert_eq!(end_states(&walk, None)[0].stacks, [95_000, 105_000]);
        // Shove and call: tie, small blind wins, big blind wins.
        let called = play(&setup, "r c");
        assert_eq!(format_path(&called.actions), "[R1000, C900]");
        assert_eq!(called.actor, None);
        let ends = end_states(&called, None);
        assert_eq!(ends[0].stacks, [100_000, 100_000]);
        assert_eq!(ends[1].stacks, [200_000, 0]);
        assert_eq!(ends[2].stacks, [0, 200_000]);
        assert_eq!(ends[1].busted_by, [None, Some(vec![0])]);
        assert!(ends[0].split && !ends[1].split);
    }

    #[test]
    fn side_pots_and_uncalled_chips() {
        // BU 300, SB 1000, BB 600 in chips; blinds 50/100.
        let setup = HandSetup::new(vec![30_000, 100_000, 60_000], 10_000, 5_000, 0);
        let pos = play(&setup, "r r c");
        assert_eq!(format_path(&pos.actions), "[R300, R600, C500]");
        let ends = end_states(&pos, None);
        // Outcome [1,2,3]: BU wins the main pot, SB the side pot.
        let o = OUTCOMES_3WAY.iter().position(|o| *o == [1, 2, 3]).unwrap();
        assert_eq!(ends[o].stacks, [90_000, 100_000, 0]);
        assert_eq!(ends[o].busted_by[2], Some(vec![1]));
        // Outcome [3,2,1]: BB wins everything it can; SB keeps the uncalled chips.
        let o = OUTCOMES_3WAY.iter().position(|o| *o == [3, 2, 1]).unwrap();
        assert_eq!(ends[o].stacks, [0, 40_000, 150_000]);
        for e in &ends {
            assert_eq!(e.stacks.iter().sum::<i64>(), 190_000);
        }
    }

    /// An all-in goes by one name, what can be called, also where that is less than the least raise (9bb of 11 over 7bb all-in). A line or a file
    /// with the whole stack (Theta's until 2027-01-01, HRC's) is replayed as it is, and its money is the same.
    #[test]
    fn an_all_in_is_named_by_what_can_be_called() {
        let setup = HandSetup::new(vec![70_000, 150_000, 110_000, 90_000], 10_000, 5_000, 0);
        let small_blind = Position::new(&setup).raise_to(70_000).fold();
        assert!(small_blind.min_raise > small_blind.max_raise);
        let new = small_blind.raise_to(small_blind.max_raise);
        let old = small_blind.raise_as_given(110_000);
        let named = |p: &Position| p.last_raise().map(|a| (a.amount, a.all_in)).unwrap();
        assert_eq!((named(&new), named(&old)), ((90_000, true), (110_000, true)));
        for pos in [&new, &old] {
            assert_eq!(small_blind.replay(*pos.last_raise().unwrap()).unwrap().state, pos.state);
        }
        for (a, b) in [(new.fold(), old.fold()), (new.call(), old.call())] {
            assert_eq!((a.actor, b.actor), (None, None));
            assert_eq!(end_states(&a, None), end_states(&b, None));
        }
        // One action, whichever name it has, and no other raise.
        let (new, old) = (new.actions, old.actions);
        let other = Action { amount: 85_000, all_in: false, ..new[2] };
        assert!(new[2].is(&old[2]) && old[2].is(&new[2]) && !new[2].is(&other) && !new[2].is(&new[1]));
        let find = |paths: &[&[Action]], text: &str| Named::new(text).find(&setup, paths.iter().enumerate().map(|(i, p)| Candidate::node(i, p)));
        for text in ["[R700, F, R900]", "R700,F,R1000", "R700, F, R1100"] {
            assert_eq!((find(&[&new[..2], &new], text), find(&[&old], text)), (Some(1), Some(0)), "{text}");
            assert_eq!(Named::new(text.trim_end_matches(']')).next(&setup, [(7, &old[..])].into_iter()), Some(7));
        }
        for text in ["R700, F, R850", "R700, F, R1101", "R700, F", "R700, F, C", "R900, F, R900", ""] {
            assert_eq!(find(&[&new, &old], text), None, "{text}");
        }
        assert_eq!(find(&[&new, &old], "R700, F, R1100"), Some(1), "the very name comes first");
        let last = |text: &str| Named::new(text).find(&setup, std::iter::once(Candidate { item: (), before: &old[..2], named: &old[2..] }));
        assert!(last("R900").is_some() && last("R850").is_none());
    }

    /// Random hands of 2 to 6 players, each played twice: an all-in goes by what can be called, or by the whole stack (as HRC names it). Who acts,
    /// who is all-in, how many are not, what can be done and what a call costs is the same, and so is the money at the end.
    #[test]
    fn who_is_all_in_does_not_depend_on_the_name_of_the_all_in() {
        let mut seed = 11u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut rests = 0;
        for _ in 0..3_000 {
            let players = 2 + next(5) as usize;
            let stacks = (0..players).map(|_| 5_000 + 5_000 * next(40) as i64).collect();
            let setup = HandSetup::new(stacks, 10_000, 5_000, [0, 1_000][next(2) as usize]);
            let (mut called, mut whole) = (Position::new(&setup), Position::new(&setup));
            loop {
                let facts = |pos: &Position| {
                    let all_in: Vec<bool> = (0..players).map(|p| pos.state.is_all_in(p)).collect();
                    let can = pos.actor.map(|_| (pos.can_check(), pos.can_raise(), pos.call().actions.last().unwrap().amount));
                    (pos.actor, all_in, pos.state.live_players(), can, pos.state.street)
                };
                assert_eq!(facts(&called), facts(&whole), "{setup:?} {} {}", format_path(&called.actions), format_path(&whole.actions));
                if called.actor.is_none() {
                    if called.state.street == 3 || called.state.unfolded_players().len() < 2 {
                        break;
                    }
                    (called, whole) = (called.next_street(), whole.next_street());
                    continue;
                }
                (called, whole) = match next(6) {
                    0 if !called.can_check() => (called.fold(), whole.fold()),
                    1 | 2 if called.can_raise() => {
                        rests += u32::from(called.max_raise < called.whole_stack());
                        (called.raise_to(called.max_raise), whole.raise_as_given(whole.whole_stack()))
                    }
                    3 if called.can_raise() && called.min_raise < called.max_raise => (called.raise_to(called.min_raise), whole.raise_to(whole.min_raise)),
                    _ if called.can_check() => (called.check(), whole.check()),
                    _ => (called.call(), whole.call()),
                };
            }
            // (The tables of a showdown end at three.)
            if called.state.unfolded_players().len() <= 3 {
                assert_eq!(end_states(&called, None), end_states(&whole, None), "{setup:?} {}", format_path(&called.actions));
            }
        }
        assert!(rests > 500, "{rests} all-ins with a rest behind");
    }

    /// TDA rule 49A (2026): several short all-ins that together make a full raise reopen the betting only for those who face
    /// one. HJ to 2bb, CO all-in 2.5bb, BTN calls, SB all-in 3.2bb, HJ calls: the BTN owes 0.7bb, less than the 1bb
    /// of the last full raise. (HRC lets the BTN raise.)
    #[test]
    fn short_all_ins_reopen_only_for_who_faces_a_full_raise() {
            let setup = HandSetup::new(vec![500_000, 25_000, 500_000, 32_000, 500_000], 10_000, 5_000, 0);
            let raised = Position::new(&setup).raise_to(20_000).raise_to(25_000);
            assert_eq!(raised.min_raise, 35_000, "the least is the bet and the last full raise");
            let jam = raised.call().raise_to(32_000);
            assert_eq!((jam.actor, jam.min_raise), (Some(4), 42_000), "the big blind has not acted");
            let hj = jam.fold();
            assert_eq!((hj.actor, hj.min_raise), (Some(0), 42_000), "HJ faces 1.2bb");
            let btn = hj.call();
            assert_eq!((btn.actor, btn.can_raise()), (Some(2), false), "BTN faces 0.7bb");
            // HJ raises in full instead: that opens it for the BTN again.
            let raised = hj.raise_to(60_000);
            assert_eq!((raised.actor, raised.can_raise()), (Some(2), true));
    }

    /// One all-in for less than a full raise: who has acted may call or fold; two that add up to one open it again.
    #[test]
    fn one_short_all_in_does_not_reopen() {
        let setup = HandSetup::new(vec![500_000, 500_000, 25_000, 500_000], 10_000, 5_000, 0);
        let pos = Position::new(&setup).raise_to(20_000).call().raise_to(25_000);
        assert_eq!((pos.actor, pos.min_raise), (Some(3), 35_000));
        for actor in [0, 1] {
            let now = if actor == 0 { pos.fold() } else { pos.fold().call() };
            assert_eq!((now.actor, now.can_raise()), (Some(actor), false));
        }
    }

    /// Actions made elsewhere stand when HRC's rule allows them: a re-raise against less than a full raise, and HRC's least raise over
    /// a short all-in. What theta offers itself is by the TDA alone, before and after.
    #[test]
    fn raises_made_by_hrcs_rule_are_replayed_as_they_are() {
        let raise = |player: u8, amount: i64| Action { street: 0, player, kind: ActionKind::Raise, amount, all_in: false, grain: Default::default() };
        let setup = HandSetup::new(vec![500_000, 25_000, 500_000, 32_000, 500_000], 10_000, 5_000, 0);
        let btn = Position::new(&setup).raise_to(20_000).raise_to(25_000).call().raise_to(32_000).fold().call();
        assert_eq!((btn.actor, btn.can_raise(), btn.may_have_raised()), (Some(2), false, true));
        let hj = btn.replay(raise(2, 80_000)).unwrap();
        assert_eq!((hj.actor, hj.state.bets[2], hj.min_raise), (Some(0), 80_000, 128_000), "from there on by the TDA");
        // UTG all-in 1.5bb: HRC's least raise is to 2bb, the TDA's to 2.5bb.
        let setup = HandSetup::new(vec![15_000, 500_000, 500_000, 500_000], 10_000, 5_000, 0);
        let pos = Position::new(&setup).raise_to(15_000);
        assert_eq!(pos.min_raise, 25_000);
        for (to, stands) in [(20_000, true), (22_500, true), (25_000, true), (40_000, true), (18_000, false)] {
            assert_eq!(pos.replay(raise(1, to)).is_ok(), stands, "{to}");
            assert_eq!(pos.raise_as_given(to).state.bets[1], if stands { to } else { 25_000 });
        }
        assert_eq!(pos.raise_to(20_000).state.bets[1], 25_000, "a tree's own size is lifted");
        // Who called a full raise and is not raised again has nothing to re-raise by either rule.
        let setup = HandSetup::new(vec![500_000, 500_000, 25_000, 500_000], 10_000, 5_000, 0);
        let pos = Position::new(&setup).raise_to(20_000).call().raise_to(25_000).fold();
        assert!(!pos.may_have_raised() && pos.replay(raise(0, 60_000)).is_err());
    }

    /// The examples of the TDA's Illustration Addendum (2026 rules, version 1.1), blinds 50/100 unless said.
    #[test]
    fn the_tda_examples() {
        let hand = |stacks: &[i64], bb: i64| HandSetup::new(stacks.iter().map(|s| s * 100).collect(), bb * 100, bb * 50, 0);
        // Everyone limps in to the flop (seats in preflop order, the small blind first after it).
        fn flop(setup: &HandSetup) -> Position<'_> {
            let mut pos = Position::new(setup);
            while pos.actor.is_some() {
                pos = if pos.can_check() { pos.check() } else { pos.call() };
            }
            pos.next_street()
        }
        // The raise the player to act may make at least, in chips; None: only call or fold.
        let least = |pos: &Position| pos.can_raise().then_some(pos.min_raise / 100);

        // Rule 49, example 1: A bets 100, B all-in 125, C calls, D all-in 200, E calls. Stacks after the 100 limped.
        let setup = hand(&[5_000, 300, 5_000, 5_000, 225], 100);
        let a = flop(&setup).raise_to(10_000).raise_to(12_500).call().raise_to(20_000).call();
        assert_eq!((a.actor, least(&a)), (Some(3), Some(300)), "A faces 100");
        let c = a.call();
        assert_eq!((c.actor, least(&c)), (Some(0), None), "1-A: C faces 75");
        let c = a.raise_to(30_000);
        assert_eq!((c.actor, least(&c)), (Some(0), Some(400)), "1-B: C faces 175");

        // Example 2: A bets 300, all-ins to 500, 650 and 800, E calls: F raises to 1,100 or more.
        let setup = hand(&[750, 900, 5_000, 5_000, 5_000, 600], 100);
        let f = flop(&setup).raise_to(30_000).raise_to(50_000).raise_to(65_000).raise_to(80_000).call();
        assert_eq!((f.actor, least(&f)), (Some(3), Some(1_100)), "F");

        // Example 3: blinds 2,000/4,000, A limps, B folds, C all-in 7,500.
        let setup = hand(&[50_000, 50_000, 7_500, 50_000, 50_000], 4_000);
        let bb = Position::new(&setup).call().fold().raise_to(750_000).fold();
        assert_eq!((bb.actor, least(&bb)), (Some(4), Some(11_500)));
        assert_eq!((bb.call().actor, least(&bb.call())), (Some(0), None), "3-A");
        assert_eq!(least(&bb.raise_to(1_150_000)), Some(15_500), "3-B");

        // Rule 45, example 2: under the gun all-in for 150: a raise to 250 or more.
        let setup = hand(&[150, 5_000, 5_000, 5_000], 100);
        assert_eq!(least(&Position::new(&setup).raise_to(15_000)), Some(250));

        // Not in the TDA rules (Robert's Rules, no-limit rule 2): a bet of 20 all-in, the least raise is to 120; who checked
        // before may only call it.
        let setup = hand(&[5_000, 120, 5_000], 100);
        let bet = flop(&setup).raise_to(2_000);
        assert_eq!((bet.actor, least(&bet)), (Some(2), Some(120)));
        let setup = hand(&[120, 5_000, 5_000], 100);
        let bet = flop(&setup).check().check().raise_to(2_000);
        assert_eq!((bet.actor, least(&bet)), (Some(1), None));
    }

    #[test]
    fn antes_and_rake() {
        let mut setup = HandSetup::new(vec![50_000, 50_000, 50_000], 10_000, 5_000, 1_000);
        let s = BettingState::new(&setup);
        assert_eq!(s.committed, [1_000; 3]);
        assert_eq!(s.bets, [0, 5_000, 10_000]);
        setup.ante_type = AnteType::BigBlindAnteFirst;
        let s = BettingState::new(&setup);
        assert_eq!((s.dead, s.stacks[2]), (1_000, 39_000));

        // A big blind with 1.5bb behind at a 1bb blind + 1bb ante (theta's default order since 2026-12-16 is
        // blind first, the API's bb_blind_first): blind first posts a live 1bb blind and 0.5bb of dead ante; ante
        // first posts the whole 1bb ante and 0.5bb of blind.
        let mut short = HandSetup::new(vec![50_000, 50_000, 15_000], 10_000, 5_000, 10_000);
        short.ante_type = AnteType::BigBlindBlindFirst;
        let s = BettingState::new(&short);
        assert_eq!((s.bets[2], s.dead, s.stacks[2]), (10_000, 5_000, 0));
        short.ante_type = AnteType::BigBlindAnteFirst;
        let s = BettingState::new(&short);
        assert_eq!((s.bets[2], s.dead, s.stacks[2]), (5_000, 10_000, 0));

        let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
        let rake = Rake { fraction: 0.05, cap: 3_000, kind: RakeType::NoFlopNoDrop };
        // No showdown: no rake. Showdown: 5% of 2000 chips, capped at 30.
        assert_eq!(end_states(&play(&setup, "r f"), Some(&rake))[0].stacks, [110_000, 90_000]);
        assert_eq!(end_states(&play(&setup, "r c"), Some(&rake))[1].stacks, [197_000, 0]);
        // The shove of 1000 into a fold: raked are the 200 that were contested.
        let full = Rake { kind: RakeType::Full, ..rake };
        assert_eq!(end_states(&play(&setup, "r f"), Some(&full))[0].stacks, [109_000, 90_000]);
        let uncapped = Rake { cap: 300_000, ..full };
        assert_eq!(end_states(&play(&setup, "r f"), Some(&uncapped))[0].stacks, [109_000, 90_000]);
        assert_eq!(end_states(&play(&setup, "f x"), Some(&uncapped))[0].stacks, [95_000, 104_500]);
    }
}
