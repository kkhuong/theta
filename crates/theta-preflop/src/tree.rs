//! Which actions a preflop tree offers.
//!
//! HRC builds trees from two rules: the raise sizes available at a decision
//! and whether a call that does not end the action ("flat") is allowed. Its
//! tree-configuration page supplies them through two bundled scripts,
//! `preflop_simple.js` and `preflop_general.js`; this module ports both, the
//! script context they call (`qp`), the sizing arithmetic (`mG`) and the
//! sizing notation (`qw`).
//!
//! Sizing notation, comma separated: `2.5bb` raise to 2.5 big blinds, `3x`
//! three times the previous raise, `90%` a raise by that share of the pot,
//! `all-in`. `2.5bb + 1bb` adds one big blind per caller, and
//! `2.5bb + 1bb + 0.5bb` one for the first and half for each further one.

use crate::betting::{ActionKind, Position};
use crate::jmath;

pub mod caps;
pub mod custom;
pub mod notation;
pub mod preview;

/// One part of a sizing (`qA`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Term {
    BigBlinds(f64),
    /// Multiple of the previous raise (of the big blind when opening).
    Times(f64),
    /// Fraction of the pot after calling.
    Pot(f64),
    AllIn,
}

/// A raise size: a base and what is added for each caller.
#[derive(Debug, Clone, PartialEq)]
struct Sizing(Vec<Term>);

/// A list of raise sizes in HRC's notation.
#[derive(Debug, Clone, PartialEq)]
pub struct Sizings {
    text: String,
    list: Vec<Sizing>,
}

/// `Math.round(double)`.
fn round(x: f64) -> i64 {
    jmath::round(x)
}

thread_local! {
    /// The first setting the native rules needed and found null since the last [`take_error`].
    static RULE_ERROR: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Records that a tree needed `setting`, which is null. HRC's scripts throw
/// there (`ctx.sizingsPreflop(null)`: "Sizing format issue for: null";
/// `Array.from(ctx.sizingsPostflop(null))`: a `TypeError`) and no tree is
/// built. The rules cannot stop the builder, so they offer no size from then
/// on and whoever built the tree asks [`take_error`].
fn fail(setting: &str) -> Vec<i64> {
    RULE_ERROR.with(|e| {
        e.borrow_mut().get_or_insert_with(|| {
            format!("tree settings: {setting} is null at a decision that needs it (HRC's script fails there too)")
        });
    });
    Vec::new()
}

/// Records an error of the rules other than a null setting (see [`fail`]);
/// the first one since the last [`take_error`] is kept.
fn reject(message: String) {
    RULE_ERROR.with(|e| {
        e.borrow_mut().get_or_insert(message);
    });
}

fn failed() -> bool {
    RULE_ERROR.with(|e| e.borrow().is_some())
}

/// The error of the native rules ([`TreeRules`], [`PostflopRules`]) since the
/// last call on this thread, if any: a size setting that is null where a
/// decision needed it. Call it before building a tree, to drop what an
/// earlier build left, and after: a tree built with an error is not the tree
/// HRC builds (HRC builds none). [`crate::nash::Solver::with_rules`] and
/// [`custom::decisions`] do so themselves.
pub fn take_error() -> Option<String> {
    RULE_ERROR.with(|e| e.borrow_mut().take())
}

impl Sizings {
    /// Parses the notation (`qw.a(String)`).
    pub fn parse(text: &str) -> Result<Self, String> {
        let invalid = || theta_runtime::fault::said::preflop_size(text).text(format!("\"{text}\" is not a valid preflop sizing"));
        let mut list = Vec::new();
        let mut s = text.to_lowercase();
        let all_in = s.contains("ai") || s.contains("allin") || s.contains("all-in");
        for word in ["allin", "all-in", "ai"] {
            s = s.replace(word, "");
        }
        if s.chars().any(|c| !"0123456789.,+x% b".contains(c)) {
            return Err(invalid());
        }
        // A '+' belongs to the number after it.
        let mut joined = String::new();
        let mut after_plus = false;
        for c in s.chars() {
            if c == '+' {
                joined.push_str(" +");
                after_plus = true;
            } else if c == ' ' && after_plus {
                continue;
            } else {
                after_plus = false;
                joined.push(c);
            }
        }
        let mut current: Vec<Term> = Vec::new();
        for token in joined.split([',', ' ']).filter(|t| !t.is_empty()) {
            if !token.starts_with('+') && !current.is_empty() {
                list.push(Sizing(std::mem::take(&mut current)));
            }
            let number = |t: &str| t.parse::<f64>().map_err(|_| invalid());
            if let Some(n) = token.strip_suffix('x') {
                current.push(Term::Times(number(&n.replace('x', ""))?));
            } else if let Some(n) = token.strip_suffix('%') {
                if !current.is_empty() {
                    return Err(invalid());
                }
                current.push(Term::Pot(0.01 * number(&n.replace('%', ""))?));
            } else {
                current.push(Term::BigBlinds(number(&token.replace("bb", ""))?));
            }
        }
        if !current.is_empty() {
            list.push(Sizing(current));
        }
        if all_in || text.is_empty() {
            list.push(Sizing(vec![Term::AllIn]));
        }
        if list.is_empty() {
            return Err(invalid());
        }
        Ok(Sizings { text: text.to_string(), list })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// A setting that is `null` in HRC's script. Harmless until a decision
    /// needs it; then the tree build fails, as HRC's does (see [`take_error`]).
    pub fn null() -> Self {
        Sizings { text: "null".to_string(), list: Vec::new() }
    }

    /// Whether this is [`Sizings::null`].
    pub fn is_null(&self) -> bool {
        self.list.is_empty()
    }

    /// The raise sizes at a decision, each within the legal range (`qp.sizingsPreflop`).
    fn at(&self, pos: &Position) -> Vec<i64> {
        self.list.iter().map(|sizing| pos.clamp_raise(sizing.at(pos))).collect()
    }
}

impl Sizing {
    /// `qw.a(lB, qA[])`.
    fn at(&self, pos: &Position) -> i64 {
        let mut total = self.0[0].at(pos);
        let callers = pos.state.calls as usize;
        if callers != 0 && self.0.len() != 1 {
            for i in 1..=callers {
                // Wrapping, as Java's long: absurd sizes must not panic.
                total = total.wrapping_add(self.0[i.min(self.0.len() - 1)].at(pos));
            }
        }
        total
    }
}

impl Term {
    /// `qw.a(lB, qA)` with the arithmetic of `mG`.
    fn at(&self, pos: &Position) -> i64 {
        let big_blind = pos.setup.big_blind;
        let state = &pos.state;
        match *self {
            Term::BigBlinds(x) => round(x * big_blind as f64),
            Term::Times(x) => match pos.last_raise() {
                // Before the first raise of a street, "x" counts in (straddled) big blinds.
                Some(raise) if state.raises > u32::from(state.street == 0) => round(raise.amount as f64 * x),
                _ => round(pos.setup.top_blind() as f64 / big_blind as f64 * x * big_blind as f64),
            },
            Term::Pot(x) => {
                let actor = pos.actor.expect("sizing without a player to act");
                let bet = state.bets[actor];
                let to_call = state.max_bet() - bet;
                pos.clamp_raise(round(x * (state.pot() + to_call) as f64).wrapping_add(bet).wrapping_add(to_call))
            }
            Term::AllIn => pos.max_raise,
        }
    }
}

/// HRC's "Simple" preflop configuration (`preflop_simple.js`).
#[derive(Debug, Clone, PartialEq)]
pub struct SimpleRules {
    /// Sizes for opens, 3-bets, 4-bets and 5-bets; a missing entry is all-in.
    pub sizes: Vec<Option<Sizings>>,
    /// A raise of at least this percentage of the effective stack becomes all-in.
    pub allin_threshold: f64,
    /// Flat calls allowed against limps, opens, 3-bets, ...
    pub flats: Vec<u32>,
    /// A player who posted a blind may always complete.
    pub sb_complete: bool,
}

impl Default for SimpleRules {
    fn default() -> Self {
        SimpleRules { sizes: vec![None; 4], allin_threshold: 40.0, flats: vec![0; 5], sb_complete: false }
    }
}

/// HRC's "General" preflop configuration (`preflop_general.js`).
#[derive(Debug, Clone, PartialEq)]
pub struct GeneralRules {
    pub open_others: Sizings,
    pub open_bu: Sizings,
    pub open_sb: Sizings,
    pub open_bb: Sizings,
    /// The big blind raising a small-blind limp with everyone else out.
    pub open_bb_vs_sb: Sizings,
    pub threebet_ip: Sizings,
    /// Out of position; `None` uses the in-position sizes.
    pub threebet_oop: Option<Sizings>,
    pub threebet_bb_vs_sb: Option<Sizings>,
    pub threebet_bb_vs_other: Option<Sizings>,
    pub threebet_sb_vs_bb: Option<Sizings>,
    pub threebet_sb_vs_other: Option<Sizings>,
    pub fourbet_ip: Sizings,
    pub fourbet_oop: Sizings,
    pub fivebet_ip: Sizings,
    pub fivebet_oop: Sizings,
    pub allin_threshold: f64,
    /// All-in is added as an option when the stack-to-pot ratio is at most this (always if negative).
    pub add_allin_spr: f64,
    pub flats: Vec<u32>,
    /// Calling a 3-bet or more without having put chips in voluntarily before.
    pub cold_calls: bool,
    /// A call that closes the action is always allowed.
    pub flats_closing_action: bool,
    pub sb_complete: bool,
    /// Re-raises (3-bets and later) add this share of what the callers of the raise they face
    /// have put in: 3x an open of 3 is 9, over two callers and 1 here 9 + 3 + 3 = 15. A call
    /// all-in for less counts for what it put in; limpers who did not call the raise are not
    /// callers. 0 (the default) is HRC's tree. Not in HRC (GTOpen's `caller_extra`).
    pub caller_extra: f64,
    /// Sizes of one seat that win over the defaults above, in and out of position.
    pub seat_sizes: Vec<SeatSizes>,
}

/// One seat's own sizes ([`GeneralRules::seat_sizes`]); `None` keeps the defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct SeatSizes {
    /// Seat index: 0 acts first before the flop, the big blind is the last.
    pub seat: usize,
    pub open: Option<Sizings>,
    pub threebet: Option<Sizings>,
    /// 4-bets and 5-bets.
    pub fourbet: Option<Sizings>,
}

impl Default for GeneralRules {
    fn default() -> Self {
        let s = |text: &str| Sizings::parse(text).expect("default sizing");
        GeneralRules {
            open_others: s("2.3bb + 1.0bb"),
            open_bu: s("2.3bb + 1.0bb"),
            open_sb: s("3.5bb + 1.0bb"),
            open_bb: s("3.5bb + 1.0bb"),
            open_bb_vs_sb: s("3.0bb"),
            threebet_ip: s("2.5x + 1.0x"),
            threebet_oop: None,
            threebet_bb_vs_sb: Some(s("2.5x")),
            threebet_bb_vs_other: Some(s("3.3x + 1.0x")),
            threebet_sb_vs_bb: Some(s("2.6x + 1.0x")),
            threebet_sb_vs_other: Some(s("3.3x + 1.0x")),
            fourbet_ip: s("90.0%, all-in"),
            fourbet_oop: s("120.0%, all-in"),
            fivebet_ip: s("90.0%, all-in"),
            fivebet_oop: s("120.0%, all-in"),
            allin_threshold: 40.0,
            add_allin_spr: 7.0,
            flats: vec![0, 1, 1, 1, 0],
            cold_calls: false,
            flats_closing_action: true,
            sb_complete: true,
            caller_extra: 0.0,
            seat_sizes: Vec::new(),
        }
    }
}

/// What the callers of the last raise have put in on this street (each its bet: a call all-in
/// for less counts for what it put in).
fn callers_money(pos: &Position) -> i64 {
    let here = pos.street_actions();
    let Some(last) = here.iter().rposition(|a| a.kind == ActionKind::Raise) else { return 0 };
    let mut seats: Vec<usize> = here[last + 1..].iter().filter(|a| a.kind == ActionKind::Call).map(|a| a.player as usize).collect();
    seats.dedup();
    seats.iter().map(|&p| pos.state.bets[p]).sum()
}

/// What a tree offers at each decision.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum TreeRules {
    /// Raise all-in or fold; HRC's basic calculation.
    #[default]
    PushFold,
    Simple(SimpleRules),
    General(GeneralRules),
    /// Rules from outside the engine: HRC's free-form scripts (`theta-script`).
    Custom(custom::Custom),
}

/// A raise at or above this share of the all-in becomes the all-in (`applyAllinThreshold`). Where a live game's caps keep the all-in out there is none
/// for a size to become: it stays (until 2026-12-26 it became the largest raise allowed). HRC knows no caps.
fn apply_threshold(pos: &Position, sizes: Vec<i64>, threshold: f64) -> Vec<i64> {
    let all_in = pos.max_raise;
    let caps = &pos.setup.caps;
    if !caps.is_off() && caps.largest_raise(pos) != Some(all_in) {
        return sizes;
    }
    let limit = all_in as f64 * threshold / 100.0;
    sizes.into_iter().map(|s| if s as f64 >= limit { all_in } else { s }).collect()
}

fn small_blind_seat(pos: &Position) -> Option<usize> {
    (!pos.setup.skip_sb).then(|| pos.setup.players() - 2)
}

/// Whether `a` acts after `b` on later streets (`qp.isPlayerInPosition`).
fn in_position(pos: &Position, a: usize, b: usize) -> bool {
    let (button, n) = (pos.setup.button(), pos.setup.players());
    let order = |seat: usize| if seat > button { seat - button } else { seat + n - button };
    order(a) > order(b)
}

/// `qp.getStackPotRatio`.
fn stack_pot_ratio(pos: &Position) -> f64 {
    let actor = pos.actor.expect("no player to act");
    let state = &pos.state;
    let to_call = state.max_bet() - state.bets[actor];
    let pot = state.pot() + to_call;
    let behind = (state.stacks[actor] - to_call).min(state.max_opponent_total(actor) - state.max_bet());
    ((pot + 2 * behind) as f64 / pot as f64 - 1.0) / 2.0
}

/// Nobody is left to act after a call (`qp.isClosingAction`).
fn is_closing_action(pos: &Position) -> bool {
    let actor = pos.actor;
    let state = &pos.state;
    (0..state.players())
        .filter(|&p| Some(p) != actor && !state.is_folded(p) && !state.is_all_in(p))
        .all(|p| state.has_acted(p) && state.bets[p] >= state.max_bet())
}

impl TreeRules {
    /// Raise sizes offered to the player to act (`mI.b`); the tree builder
    /// clamps, sorts and deduplicates them.
    pub fn raise_sizes(&self, pos: &Position) -> Vec<i64> {
        let actor = pos.actor.expect("no player to act");
        let all_in = vec![pos.max_raise];
        // The blinds count as the first bet, so an open is bet number 2.
        let bet_number = 1 + pos.state.raises as usize;
        match self {
            TreeRules::PushFold => all_in,
            TreeRules::Custom(rules) => rules.0.sizings_preflop(pos),
            TreeRules::Simple(rules) => match rules.sizes.get(bet_number - 2) {
                Some(Some(sizes)) => apply_threshold(pos, sizes.at(pos), rules.allin_threshold),
                _ => all_in,
            },
            TreeRules::General(rules) => {
                let (n, state) = (pos.setup.players(), &pos.state);
                let (small_blind, big_blind) = (small_blind_seat(pos), n - 1);
                let raiser = pos.last_raise().map(|a| a.player as usize);
                let (name, sizes) = match bet_number {
                    2 => {
                        let heads_up_vs_small_blind = actor == big_blind
                            && small_blind.is_some_and(|sb| !state.is_folded(sb))
                            && state.folded.count_ones() as usize == n - 2;
                        if heads_up_vs_small_blind {
                            ("sizes_open_bb_vs_sb", &rules.open_bb_vs_sb)
                        } else if actor == big_blind {
                            ("sizes_open_bb", &rules.open_bb)
                        } else if Some(actor) == small_blind {
                            ("sizes_open_sb", &rules.open_sb)
                        } else if actor == pos.setup.button() {
                            ("sizes_open_bu", &rules.open_bu)
                        } else {
                            ("sizes_open_others", &rules.open_others)
                        }
                    }
                    3 => {
                        let raiser = raiser.expect("a 3-bet follows a raise");
                        let mut special = None;
                        if Some(actor) == small_blind {
                            special = if raiser == big_blind { rules.threebet_sb_vs_bb.as_ref() } else { rules.threebet_sb_vs_other.as_ref() };
                        }
                        if actor == big_blind {
                            special = if Some(raiser) == small_blind { rules.threebet_bb_vs_sb.as_ref() } else { rules.threebet_bb_vs_other.as_ref() };
                        }
                        match (special, &rules.threebet_oop) {
                            (Some(sizes), _) => ("sizes_3bet", sizes),
                            (None, Some(oop)) if !in_position(pos, actor, raiser) => ("sizes_3bet_oop", oop),
                            _ => ("sizes_3bet_ip", &rules.threebet_ip),
                        }
                    }
                    4 | 5 => {
                        let ip = in_position(pos, actor, raiser.expect("a re-raise follows a raise"));
                        match (bet_number, ip) {
                            (4, true) => ("sizes_4bet_ip", &rules.fourbet_ip),
                            (4, false) => ("sizes_4bet_oop", &rules.fourbet_oop),
                            (_, true) => ("sizes_5bet_ip", &rules.fivebet_ip),
                            (_, false) => ("sizes_5bet_oop", &rules.fivebet_oop),
                        }
                    }
                    _ => return all_in,
                };
                // A seat's own sizes win in and out of position.
                let own = rules.seat_sizes.iter().find(|s| s.seat == actor).and_then(|s| match bet_number {
                    2 => s.open.as_ref(),
                    3 => s.threebet.as_ref(),
                    _ => s.fourbet.as_ref(),
                });
                let (name, sizes) = match own {
                    Some(own) => ("seat_sizes", own),
                    None => (name, sizes),
                };
                if sizes.is_null() {
                    return fail(name);
                }
                let mut sizes = sizes.at(pos);
                if bet_number >= 3 && rules.caller_extra != 0.0 {
                    let extra = round(rules.caller_extra * callers_money(pos) as f64);
                    for s in sizes.iter_mut() {
                        if *s < pos.max_raise {
                            *s = pos.clamp_raise(s.saturating_add(extra));
                        }
                    }
                }
                if rules.add_allin_spr < 0.0 || stack_pot_ratio(pos) <= rules.add_allin_spr {
                    sizes.push(pos.max_raise);
                }
                apply_threshold(pos, sizes, rules.allin_threshold)
            }
        }
    }

    /// Whether a call that leaves the caller with chips and others to act is offered (`mI.c`).
    pub fn can_flat(&self, pos: &Position) -> bool {
        let actor = pos.actor.expect("no player to act");
        let state = &pos.state;
        let bets = state.raises as usize;
        let posted = state.bets[actor] > 0;
        let (flats, sb_complete) = match self {
            TreeRules::PushFold => return false,
            TreeRules::Custom(rules) => return rules.0.can_flat_preflop(pos),
            TreeRules::Simple(rules) => (&rules.flats, rules.sb_complete),
            TreeRules::General(rules) => (&rules.flats, rules.sb_complete),
        };
        if bets == 1 && sb_complete && posted {
            return true;
        }
        if let TreeRules::General(rules) = self {
            if rules.flats_closing_action && is_closing_action(pos) {
                return true;
            }
            let cold = bets > 2 && !pos.actions.iter().any(|a| a.player as usize == actor);
            if !rules.cold_calls && cold {
                return false;
            }
        }
        flats.get(bets - 1).is_some_and(|&allowed| state.calls < allowed)
    }

    /// True for the trees that only ever move all-in.
    pub fn is_push_fold(&self) -> bool {
        matches!(self, TreeRules::PushFold)
    }
}

// ---------------------------------------------------------------------------
// Postflop
// ---------------------------------------------------------------------------

/// One postflop bet size (`qz`, `qx`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum PostflopTerm {
    /// `66g`: the pot fraction closest to this one that gets the stacks in with equal bets.
    GeometricHint(f64),
    /// `66%`: fraction of the pot.
    Pot(f64),
    /// `3e`: the size that gets the stacks in with this many equal bets.
    Geometric(i32),
    /// `2.5x`: multiple of the previous bet.
    Times(f64),
    /// `3bb`.
    BigBlinds(f64),
    AllIn,
}

/// A list of postflop bet sizes: `66%`, `66g`, `2e`, `2.5x`, `3bb`, `all-in`, comma separated.
#[derive(Debug, Clone, PartialEq)]
pub struct PostflopSizings {
    text: String,
    list: Vec<PostflopTerm>,
}

impl PostflopSizings {
    /// Parses the notation (`qw.b(String)`). An empty text, `-` or `none` is an empty list.
    pub fn parse(text: &str) -> Result<Self, String> {
        let invalid = || format!("\"{text}\" is not a valid postflop sizing");
        let mut list = Vec::new();
        if text.is_empty() || text == "-" || text == "none" {
            return Ok(PostflopSizings { text: text.to_string(), list });
        }
        let mut s = text.to_lowercase();
        let all_in = s.contains("ai") || s.contains("allin") || s.contains("all-in");
        for word in ["allin", "all-in", "ai"] {
            s = s.replace(word, "");
        }
        if s.replace("bb", "").chars().any(|c| !"0123456789.,% gex".contains(c)) {
            return Err(invalid());
        }
        for token in s.split([',', ' ']).filter(|t| !t.is_empty()) {
            let number = |t: &str| t.parse::<f64>().map_err(|_| invalid());
            let term = if let Some(n) = token.strip_suffix('g') {
                PostflopTerm::GeometricHint(0.01 * number(&n.replace('g', ""))?)
            } else if let Some(n) = token.strip_suffix('e') {
                // Math.rint: to the nearest integer, ties to even.
                PostflopTerm::Geometric(number(&n.replace('e', ""))?.round_ties_even() as i32)
            } else if let Some(n) = token.strip_suffix('x') {
                PostflopTerm::Times(number(&n.replace('x', ""))?)
            } else if let Some(n) = token.strip_suffix("bb") {
                PostflopTerm::BigBlinds(number(&n.replace("bb", ""))?)
            } else {
                PostflopTerm::Pot(0.01 * number(&token.replace('%', ""))?)
            };
            if term == PostflopTerm::Geometric(0) {
                return Err(invalid());
            }
            list.push(term);
        }
        if all_in {
            list.push(PostflopTerm::AllIn);
        }
        Ok(PostflopSizings { text: text.to_string(), list })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// `qp.sizingsPostflop`.
    fn at(&self, pos: &Position) -> Vec<i64> {
        self.list
            .iter()
            .map(|term| {
                pos.clamp_raise(match *term {
                    PostflopTerm::GeometricHint(x) => geometric_hint(pos, x),
                    PostflopTerm::Pot(x) => Term::Pot(x).at(pos),
                    PostflopTerm::Geometric(bets) => geometric(pos, bets),
                    PostflopTerm::Times(x) => Term::Times(x).at(pos),
                    PostflopTerm::BigBlinds(x) => Term::BigBlinds(x).at(pos),
                    PostflopTerm::AllIn => pos.max_raise,
                })
            })
            .collect()
    }
}

/// The pot after calling, and what it would be if the effective stacks went in.
fn pots(pos: &Position) -> (i64, i64, i64) {
    let actor = pos.actor.expect("no player to act");
    let state = &pos.state;
    let to_call = state.max_bet() - state.bets[actor];
    let pot = state.pot() + to_call;
    let behind = (state.stacks[actor] - to_call).min(state.max_opponent_total(actor) - state.max_bet());
    (pot, pot + 2 * behind, state.bets[actor] + to_call)
}

/// The bet that gets the stacks in with `bets` equal pot-fraction bets (`mG.a(lB, int)`).
fn geometric(pos: &Position, bets: i32) -> i64 {
    if bets <= 1 {
        return pos.max_raise;
    }
    let (pot, final_pot, called) = pots(pos);
    let fraction = (jmath::pow(final_pot as f64 / pot as f64, 1.0 / bets as f64) - 1.0) / 2.0;
    called.wrapping_add((pot as f64 * fraction).ceil() as i64).max(pos.setup.big_blind).min(pos.max_raise)
}

/// The geometric bet whose pot fraction is closest to `hint` (`mG.d(lB, double)`).
///
/// Only a positive pot fraction has a geometric bet. HRC computes one from
/// any number, and a hint of 0 or less, or one that is not a number, comes
/// out as the minimum raise (for -50% or less through Java's
/// `Math.max(1.0, NaN)`). That stays so in HRC mode (the hand's [`crate::betting::HandSetup::compat`]);
/// otherwise such a hint is an error of the tree settings, which fails the
/// tree build ([`take_error`]), and the all-in stands in for the size.
fn geometric_hint(pos: &Position, hint: f64) -> i64 {
    if !pos.setup.compat.is_hrc() && !(hint > 0.0 && hint.is_finite()) {
        reject(format!(
            "tree settings: a geometric sizing hint must be a positive pot fraction, not {}%",
            hint * 100.0
        ));
        return pos.max_raise;
    }
    let (pot, final_pot, called) = pots(pos);
    let ratio = final_pot as f64 / pot as f64;
    let bets = jmath::ln(ratio) / jmath::ln(1.0 + hint * 2.0);
    let fraction = |bets: f64| (jmath::pow(ratio, 1.0 / bets) - 1.0) / 2.0;
    // `Math.max(1.0, NaN)` is NaN in Java and becomes 0 bets (a hint of -50% or less).
    let fewer_bets = if bets.is_nan() { 0 } else { bets.floor().max(1.0) as i32 };
    let (more, fewer) = (fraction(bets.ceil() as i32 as f64), fraction(fewer_bets as f64));
    let chosen = if (more - hint).abs() > (fewer - hint).abs() { fewer } else { more };
    pos.clamp_raise(called.wrapping_add((pot as f64 * chosen).ceil() as i64))
}

/// The player to act would bet into the previous street's aggressor, who has
/// not acted yet on this street (`qp.isDonkBet`).
fn is_donk_bet(pos: &Position) -> bool {
    let actor = pos.actor;
    let state = &pos.state;
    if state.raises != 0 {
        return false;
    }
    let mut acted_after = 0u32;
    for action in pos.actions.iter().rev() {
        if (action.street as i32) < state.street as i32 - 1 {
            return false;
        }
        let player = action.player as usize;
        if action.kind == ActionKind::Raise {
            return Some(player) != actor && state.stacks[player] > 0 && acted_after & (1 << player) == 0;
        }
        acted_after |= 1 << player;
    }
    false
}

/// Settings shared by both postflop configurations. Each pair is
/// `[heads-up, multiway]`.
#[derive(Debug, Clone, PartialEq)]
pub struct PostflopCommon {
    /// All-in is added as a size when the stack-to-pot ratio is at most this (always if negative).
    pub add_allin_spr: [f64; 2],
    pub allow_donk: [bool; 2],
    /// A donk bet is allowed after all for a player who raised earlier in the hand.
    pub allow_donk_prev_aggression: [bool; 2],
    /// By number of players still able to bet (2, 3, ...): the last street
    /// with betting; later streets are checked down.
    pub force_checkdown_after: Vec<u8>,
    /// From this many bets on a street on, the only raise is all-in (never if negative).
    pub max_bets_per_street: [i32; 2],
}

impl Default for PostflopCommon {
    fn default() -> Self {
        PostflopCommon {
            add_allin_spr: [5.0, 5.0],
            allow_donk: [false, false],
            allow_donk_prev_aggression: [true, true],
            force_checkdown_after: vec![3, 3, 2, 1, 0, 0, 0, 0, 0],
            max_bets_per_street: [-1, -1],
        }
    }
}

/// HRC's "Simple" postflop configuration (`postflop_basic.js`). Pot
/// fractions are in percent; each pair is `[heads-up, multiway]`.
#[derive(Debug, Clone, PartialEq)]
pub struct BasicPostflop {
    /// Geometric sizing hints, used when nothing more specific applies.
    pub geo: [Vec<f64>; 2],
    pub flop_bet_pot: [Vec<f64>; 2],
    pub flop_raise_pot: [Vec<f64>; 2],
    /// For the preflop aggressor's flop bet.
    pub flop_cbet_pot: [Vec<f64>; 2],
    pub flop_donk_pot: [Vec<f64>; 2],
    pub common: PostflopCommon,
}

impl Default for BasicPostflop {
    fn default() -> Self {
        let none = || [Vec::new(), Vec::new()];
        BasicPostflop {
            geo: [vec![66.0], vec![66.0]],
            flop_bet_pot: none(),
            flop_raise_pot: none(),
            flop_cbet_pot: none(),
            flop_donk_pot: none(),
            common: PostflopCommon::default(),
        }
    }
}

/// HRC's "General" postflop configuration (`postflop_general.js`). Each
/// pair is `[heads-up, multiway]`; a missing size falls back to the street
/// before, and finally to the flop bet.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneralPostflop {
    pub flop_bet: [Option<PostflopSizings>; 2],
    pub flop_raise: [Option<PostflopSizings>; 2],
    pub flop_donk: [Option<PostflopSizings>; 2],
    pub turn_bet: [Option<PostflopSizings>; 2],
    pub turn_raise: [Option<PostflopSizings>; 2],
    pub turn_donk: [Option<PostflopSizings>; 2],
    pub river_bet: [Option<PostflopSizings>; 2],
    pub river_raise: [Option<PostflopSizings>; 2],
    pub river_donk: [Option<PostflopSizings>; 2],
    /// At or below this stack-to-pot ratio the low-SPR sizes replace all others.
    pub low_spr_threshold: [f64; 2],
    pub low_spr_bet: [Option<PostflopSizings>; 2],
    pub low_spr_raise: [Option<PostflopSizings>; 2],
    pub common: PostflopCommon,
}

impl Default for GeneralPostflop {
    fn default() -> Self {
        let s = |text: &str| Some(PostflopSizings::parse(text).expect("default sizing"));
        let none = || [None, None];
        GeneralPostflop {
            flop_bet: [s("66%"), s("66%")],
            flop_raise: none(),
            flop_donk: none(),
            turn_bet: none(),
            turn_raise: none(),
            turn_donk: none(),
            river_bet: none(),
            river_raise: none(),
            river_donk: none(),
            low_spr_threshold: [2.5, 2.5],
            low_spr_bet: [s("66g"), s("66g")],
            low_spr_raise: none(),
            common: PostflopCommon::default(),
        }
    }
}

/// What a player who may check or raise is offered besides those two
/// (`CheckNodeExtra`). Folding there never wins chips, but it can be right
/// when chips are worth more than their count, and HRC's trees include it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CheckNode {
    /// Check or raise only.
    #[default]
    Plain,
    /// A fold after which everybody left checks to the river, or folds where
    /// a check is not possible. This is one end of the hand, not a subtree.
    CheckDown,
    /// A fold after which play goes on normally, except that nobody is
    /// offered such a fold again and postflop bets are reduced to
    /// three-quarter pot and all-in.
    FoldTree,
    /// A fold after which play goes on unchanged.
    Fold,
}

/// The [`CheckNode`] policy of each street.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckRules(pub [CheckNode; 4]);

impl CheckRules {
    /// The policy on the first street only.
    pub fn preflop(policy: CheckNode) -> Self {
        CheckRules([policy, CheckNode::Plain, CheckNode::Plain, CheckNode::Plain])
    }

    /// What HRC's hand setup uses: the check-down fold, or the full fold
    /// tree in bounty games, where folding is a real option.
    pub fn app(bounty: bool) -> Self {
        Self::preflop(if bounty { CheckNode::FoldTree } else { CheckNode::CheckDown })
    }
}

impl Default for CheckRules {
    fn default() -> Self {
        Self::app(false)
    }
}

/// Betting after the flop.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum PostflopRules {
    /// None: a hand that is not all-in is checked down.
    #[default]
    Off,
    Basic(BasicPostflop),
    General(GeneralPostflop),
    /// Rules from outside the engine: HRC's free-form scripts (`theta-script`).
    Custom(custom::Custom),
}

/// `Array.from(ctx.sizingsPostflop(size))`: `None` where the size is null and the script throws.
fn sizes_of(list: &Option<PostflopSizings>, pos: &Position) -> Option<Vec<i64>> {
    list.as_ref().map(|sizes| sizes.at(pos))
}

const PAIR: [&str; 2] = ["[0] (heads-up)", "[1] (multiway)"];

impl GeneralPostflop {
    fn low_spr(&self, pos: &Position, idx: usize) -> Vec<i64> {
        match &self.low_spr_raise[idx] {
            Some(raise) if pos.state.raises > 0 => raise.at(pos),
            _ => sizes_of(&self.low_spr_bet[idx], pos).unwrap_or_else(|| fail(&format!("postflop_low_spr_bet{}", PAIR[idx]))),
        }
    }

    fn bet(&self, pos: &Position, idx: usize, street: u8) -> Vec<i64> {
        if stack_pot_ratio(pos) <= self.low_spr_threshold[idx] {
            return self.low_spr(pos, idx);
        }
        let mut size = &self.flop_bet[idx];
        if street >= 2 && self.turn_bet[idx].is_some() {
            size = &self.turn_bet[idx];
        }
        if street == 3 && self.river_bet[idx].is_some() {
            size = &self.river_bet[idx];
        }
        sizes_of(size, pos).unwrap_or_else(|| fail(&format!("postflop_flop_bet{}", PAIR[idx])))
    }

    /// Donk bets (`donk = true`) and raises fall back street by street.
    fn donk_or_raise(&self, pos: &Position, idx: usize, street: u8, donk: bool) -> Vec<i64> {
        if stack_pot_ratio(pos) <= self.low_spr_threshold[idx] {
            return self.low_spr(pos, idx);
        }
        let by_street = if donk {
            [&self.flop_donk, &self.turn_donk, &self.river_donk]
        } else {
            [&self.flop_raise, &self.turn_raise, &self.river_raise]
        };
        match &by_street[street as usize - 1][idx] {
            Some(sizes) => sizes.at(pos),
            None if street > 1 => self.donk_or_raise(pos, idx, street - 1, donk),
            None => self.bet(pos, idx, 1),
        }
    }
}

impl PostflopRules {
    fn common(&self) -> Option<&PostflopCommon> {
        match self {
            PostflopRules::Off | PostflopRules::Custom(_) => None,
            PostflopRules::Basic(rules) => Some(&rules.common),
            PostflopRules::General(rules) => Some(&rules.common),
        }
    }

    /// Whether the next street has betting (`hasNextStreetBetting`); asked
    /// when a street's betting is over.
    pub fn has_next_street(&self, pos: &Position) -> bool {
        if let PostflopRules::Custom(rules) = self {
            return rules.0.has_next_street(pos);
        }
        let Some(common) = self.common() else { return false };
        let live = pos.state.live_players();
        live >= 2 && common.force_checkdown_after.get(live - 2).is_some_and(|&last| pos.state.street < last)
    }

    /// Bet and raise sizes offered after the flop (`getSizingsPostflop`).
    pub fn raise_sizes(&self, pos: &Position) -> Vec<i64> {
        if let PostflopRules::Custom(rules) = self {
            return rules.0.sizings_postflop(pos);
        }
        let before = failed();
        let sizes = self.native_sizes(pos);
        // The script has thrown at this decision: nothing comes back, not even the all-in it adds last.
        if !before && failed() {
            return Vec::new();
        }
        sizes
    }

    fn native_sizes(&self, pos: &Position) -> Vec<i64> {
        let Some(common) = self.common() else { return Vec::new() };
        let actor = pos.actor.expect("no player to act");
        let state = &pos.state;
        let donk = is_donk_bet(pos);
        let raised_before = || pos.actions.iter().any(|a| a.player as usize == actor && a.kind == ActionKind::Raise);
        let mut sizes;
        let idx;
        match self {
            PostflopRules::Off | PostflopRules::Custom(_) => unreachable!(),
            PostflopRules::Basic(rules) => {
                idx = usize::from(state.live_players() != 2);
                if donk && !common.allow_donk[idx] && !(common.allow_donk_prev_aggression[idx] && raised_before()) {
                    return Vec::new();
                }
                if common.max_bets_per_street[idx] >= 0 && state.raises as i32 >= common.max_bets_per_street[idx] {
                    return vec![pos.max_raise];
                }
                let pot = |list: &Vec<f64>| -> Vec<i64> { list.iter().map(|s| Term::Pot(s / 100.0).at(pos)).collect() };
                sizes = Vec::new();
                if state.street == 1 {
                    if state.raises == 0 {
                        if pos.last_raise().is_some_and(|r| r.player as usize == actor) {
                            sizes = pot(&rules.flop_cbet_pot[idx]);
                        } else if donk {
                            sizes = pot(&rules.flop_donk_pot[idx]);
                        }
                        if sizes.is_empty() {
                            sizes = pot(&rules.flop_bet_pot[idx]);
                        }
                    } else {
                        sizes = pot(&rules.flop_raise_pot[idx]);
                    }
                }
                if sizes.is_empty() {
                    sizes = rules.geo[idx].iter().map(|s| geometric_hint(pos, s / 100.0)).collect();
                }
            }
            PostflopRules::General(rules) => {
                idx = usize::from(state.live_players() > 2);
                if donk && !common.allow_donk[idx] && !(common.allow_donk_prev_aggression[idx] && raised_before()) {
                    return Vec::new();
                }
                if common.max_bets_per_street[idx] >= 0 && state.raises as i32 >= common.max_bets_per_street[idx] {
                    return vec![pos.max_raise];
                }
                sizes = if state.raises == 0 {
                    if donk {
                        rules.donk_or_raise(pos, idx, state.street, true)
                    } else {
                        rules.bet(pos, idx, state.street)
                    }
                } else {
                    rules.donk_or_raise(pos, idx, state.street, false)
                };
            }
        }
        if common.add_allin_spr[idx] < 0.0 || stack_pot_ratio(pos) <= common.add_allin_spr[idx] {
            sizes.push(pos.max_raise);
        }
        sizes
    }

    /// Whether a call that is not all-in and leaves others to act is offered
    /// after the flop (`canFlatCallPostflop`); HRC's own configurations always do.
    pub fn can_flat(&self, pos: &Position) -> bool {
        match self {
            PostflopRules::Custom(rules) => rules.0.can_flat_postflop(pos),
            _ => true,
        }
    }

    /// Below a fold that was offered although a check was free, HRC keeps
    /// only two sizes: each is replaced by the nearer of all-in and the
    /// 75% geometric bet (`mL`).
    pub fn simplified(pos: &Position, sizes: Vec<i64>) -> Vec<i64> {
        let (all_in, geometric) = (pos.max_raise, geometric_hint(pos, 0.75));
        sizes.into_iter().map(|s| if (all_in - s).abs() <= (geometric - s).abs() { all_in } else { geometric }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::HandSetup;

    #[test]
    fn notation() {
        let s = Sizings::parse("2.5bb + 1bb + 0.5bb, 3x, 90%, all-in").unwrap();
        assert_eq!(s.list.len(), 4);
        assert_eq!(s.list[0], Sizing(vec![Term::BigBlinds(2.5), Term::BigBlinds(1.0), Term::BigBlinds(0.5)]));
        assert_eq!(s.list[1], Sizing(vec![Term::Times(3.0)]));
        assert_eq!(s.list[2], Sizing(vec![Term::Pot(0.9)]));
        assert_eq!(s.list[3], Sizing(vec![Term::AllIn]));
        assert_eq!(Sizings::parse("3").unwrap().list, [Sizing(vec![Term::BigBlinds(3.0)])]);
        assert_eq!(Sizings::parse("AI").unwrap().list, [Sizing(vec![Term::AllIn])]);
        assert!(Sizings::parse("2.5 big blinds").is_err());
        assert!(Sizings::parse("2bb + 50%").is_err());
    }

    #[test]
    fn sizes_and_flats() {
        // Six players, 100 big blinds each.
        let setup = HandSetup::new(vec![1_000_000; 6], 10_000, 5_000, 0).with_compat(crate::betting::Compat::Hrc);
        let rules = TreeRules::General(GeneralRules::default());
        let start = Position::new(&setup);
        // First seat opens to 2.3 big blinds and may not limp.
        assert_eq!(rules.raise_sizes(&start), [23_000]);
        assert!(!rules.can_flat(&start));
        // The button opens; the small blind 3-bets 3.3x, the big blind may call (one flat per raise).
        let open = start.fold().fold().fold().raise_to(23_000);
        assert_eq!(rules.raise_sizes(&open), [round(23_000.0 * 3.3)]);
        assert!(rules.can_flat(&open));
        let simple = TreeRules::Simple(SimpleRules::default());
        assert_eq!(simple.raise_sizes(&start), [1_000_000]);
        assert!(!simple.can_flat(&start));
        assert!(TreeRules::PushFold.is_push_fold());
    }

    /// `Math.round` where `floor(x + 0.5)` goes wrong.
    #[test]
    fn rounding() {
        assert_eq!(round(0.49999999999999994), 0); // x + 0.5 rounds up to 1.0
        assert_eq!(round(0.5), 1);
        assert_eq!(round(-0.5), 0);
        assert_eq!(round(-0.5000000000000001), -1);
        assert_eq!(round(2.5), 3);
        assert_eq!(round(-2.5), -2);
        // From 2^52 on every double is whole; x + 0.5 is a tie that rounds an odd x to even.
        assert_eq!(round(4503599627370497.0), 4503599627370497);
        assert_eq!(round(-4503599627370497.0), -4503599627370497);
        assert_eq!(round(6755399441055745.0), 6755399441055745);
        assert_eq!(round(9007199254740991.0), 9007199254740991);
        assert_eq!(round(1e300), i64::MAX);
        assert_eq!(round(-1e300), i64::MIN);
        assert_eq!(round(f64::NAN), 0);
        assert_eq!(round(f64::INFINITY), i64::MAX);
    }

    /// A size setting that is null fails the build only when a decision needs it.
    #[test]
    fn null_sizes() {
        let setup = HandSetup::new(vec![1_000_000; 3], 10_000, 5_000, 0).with_compat(crate::betting::Compat::Hrc);
        let start = Position::new(&setup);
        take_error();
        // Three-handed the first seat is the button: `open_others` is never asked.
        let rules = TreeRules::General(GeneralRules { open_others: Sizings::null(), ..GeneralRules::default() });
        assert_eq!(rules.raise_sizes(&start), [23_000]);
        assert_eq!(take_error(), None);
        let rules = TreeRules::General(GeneralRules { open_bu: Sizings::null(), ..GeneralRules::default() });
        assert!(rules.raise_sizes(&start).is_empty());
        assert!(take_error().unwrap().contains("sizes_open_bu"));
        assert_eq!(take_error(), None);
    }

    /// Sizes that follow the action: callers' money on re-raises, out-of-position multipliers,
    /// a seat's own sizes (GTOpen's example: 6-max, open 3, 3-bet 3x in position and 4x out).
    #[test]
    fn sizes_follow_the_action() {
        let s = |t: &str| Sizings::parse(t).unwrap();
        let base = GeneralRules {
            open_others: s("3bb"),
            open_bu: s("3bb"),
            threebet_ip: s("3x"),
            threebet_oop: Some(s("4x")),
            threebet_bb_vs_sb: None,
            threebet_bb_vs_other: None,
            threebet_sb_vs_bb: None,
            threebet_sb_vs_other: None,
            fourbet_ip: s("2.2x"),
            fourbet_oop: s("2.5x"),
            add_allin_spr: 0.0,
            flats: vec![0, 2, 2, 1, 0],
            caller_extra: 1.0,
            ..GeneralRules::default()
        };
        let rules = TreeRules::General(base.clone());
        // Seats 0 UTG, 1 HJ, 2 CO, 3 BU, 4 SB, 5 BB; 100 big blinds of 10 000.
        let setup = HandSetup::new(vec![1_000_000; 6], 10_000, 5_000, 0).with_compat(crate::betting::Compat::Hrc);
        let start = Position::new(&setup);
        let open = start.raise_to(30_000);
        // 3x an open of 3 is 9 with nobody in between ...
        let bu_alone = open.fold().fold();
        assert_eq!(rules.raise_sizes(&bu_alone), [90_000]);
        // ... and 15 over two callers (9 + 3 + 3); the small blind, out of position, 4x: 18.
        let two_callers = open.call().call();
        assert_eq!(rules.raise_sizes(&two_callers), [150_000]);
        assert_eq!(rules.raise_sizes(&two_callers.fold()), [180_000]);
        // Off (HRC's tree): 9 over the callers too; HRC's notation "3x + 1x" adds a raise per caller.
        let off = TreeRules::General(GeneralRules { caller_extra: 0.0, ..base.clone() });
        assert_eq!(off.raise_sizes(&two_callers), [90_000]);
        let notation = TreeRules::General(GeneralRules { caller_extra: 0.0, threebet_ip: s("3x + 1x"), ..base.clone() });
        assert_eq!(notation.raise_sizes(&two_callers), [150_000]);
        // A call all-in for less counts for what it put in (the notation counts a whole raise).
        let mut stacks = vec![1_000_000; 6];
        stacks[2] = 20_000;
        let short = HandSetup::new(stacks, 10_000, 5_000, 0).with_compat(crate::betting::Compat::Hrc);
        let short_call = Position::new(&short).raise_to(30_000).call().call();
        assert_eq!(rules.raise_sizes(&short_call), [90_000 + 30_000 + 20_000]);
        assert_eq!(notation.raise_sizes(&short_call), [150_000]);
        // Limpers who did not call the raise are not callers: UTG limps, HJ opens, BU 3-bets.
        let limp_open = start.call().raise_to(40_000).fold();
        assert_eq!(rules.raise_sizes(&limp_open), [120_000]);
        // 4-bets over callers of a 3-bet: UTG opens, BU 3-bets to 9, SB calls 9; UTG (out of
        // position to the BU) 4-bets 2.5x + the SB's 9 = 31.5.
        let four = open.fold().fold().raise_to(90_000).call().fold();
        assert_eq!(rules.raise_sizes(&four), [225_000 + 90_000]);
        // A seat's own sizes win in and out of position: the CO opens 2, the SB 3-bets 5x.
        let own = TreeRules::General(GeneralRules {
            seat_sizes: vec![
                SeatSizes { seat: 2, open: Some(s("2bb")), threebet: None, fourbet: None },
                SeatSizes { seat: 4, open: None, threebet: Some(s("5x")), fourbet: None },
            ],
            ..base.clone()
        });
        assert_eq!(own.raise_sizes(&start.fold().fold()), [20_000]);
        assert_eq!(own.raise_sizes(&start.fold()), [30_000], "the HJ keeps the default");
        assert_eq!(own.raise_sizes(&two_callers.fold()), [150_000 + 60_000]);
        assert_eq!(own.raise_sizes(&two_callers), [150_000], "the BU keeps 3x");
    }
}
