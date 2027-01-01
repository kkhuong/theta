//! Trains a whole hand for two to six players, with whole ranges.
//!
//! The method of [`super::ranges`], for any number of players: a walk trains one player, who tries every bet with
//! every kind of hand at once; each opponent is a range over kinds, whose action is sampled for the range as a whole.
//! No tree is kept. A walk plays the rules engine, and what was learned is found by what the table looks like
//! ([`View`]), so only places that training reaches cost memory.
//!
//! With more than two players no method promises an equilibrium. What is promised is measured: see
//! [`TableTrainer::responder`]. Approximations: those of [`super::kinds`], and the player's hand is held against each
//! opponent's range by itself, so cards that two opponents both need are not noticed. Cards of players who folded
//! are (`bunching: each folded range against the player's own hand`).

use super::blueprint::in_order;
use super::error::SolveError;
use super::kinds::{kinds, kinds_with, Kinds, Labels, Met, NEVER};
use super::pairs::Mix;
use super::ranges::{sample, times};
use super::tree::{skip_to, Act};
use crate::hands::combo_index;
use crate::hands::draw_value::Rng;
use crate::rules::{side_pots, BetAction, Hand, Phase, Setup, Street};
use crate::MAX_PLAYERS;
use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::hash::{BuildHasher, BuildHasherDefault};
use std::io::{Read, Seek, SeekFrom};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use theta_cards::cards::Card;

/// The most cards a player may throw in one draw here.
const MAX_DRAW: usize = 3;
/// Stands for nothing in a [`View`].
const NOTHING: u8 = 9;
/// How often, at least, each number of cards is tried when the trained player's own draw is sampled.
const DRAW_FLOOR: f32 = 0.3;
/// The chance that two random hands share no card: what a chip is worth, roughly, when one more range is dealt in.
const APART: f32 = 0.7187;
/// Chips at limit 10/20 that four bets in each of the four rounds (240) do not use up.
pub const DEEP_STACK: u32 = 400;

/// How closely the pot is looked at where lines are merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pots {
    Exact,
    /// Pots that differ by less than this many percent, roughly, are treated alike.
    Steps(u32),
}

/// What is remembered of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Detail {
    pub pots: Pots,
    /// Who bet last in the round before.
    pub bettor: bool,
}

/// How closely the other seats are looked at where lines are merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Crowd {
    /// Every seat by its place, chips and cards drawn.
    Exact,
    /// For larger tables. With two players in, as [`Crowd::Exact`]. With more, seats count after the first draw in the
    /// order they act, whoever folded between them, drawing two cards or more is one thing, and a player owes chips
    /// or does not. With more than three, the others count after the first draw only by how many of them drew and owe
    /// what; with more than four, only by who stood pat.
    Grouped,
}

#[derive(Clone, Debug)]
pub struct TableSpec {
    /// Seats, stacks and stakes.
    pub setup: Setup,
    /// Draws still to come. Earlier rounds are played passively.
    pub draws: u8,
    pub max_draw: u8,
    /// Bets and raises a round. The rules may stop earlier. The owner plays four, a bet and three raises; the WSOP
    /// allows five (2025 rules, 100b).
    pub max_bets: u8,
    pub crowd: Crowd,
    /// What is remembered where two players are left.
    pub two_way: Detail,
    /// What is remembered where more are.
    pub multiway: Detail,
    /// With this many draws left or more, the trained player's own draw is sampled. 0: never.
    pub sample_draws_from: u8,
    /// Passes that read the same tables before what they learned is added: as many threads can work at once. The
    /// answer depends on it.
    pub batch: u64,
    pub seed: u64,
}

impl TableSpec {
    /// A whole hand for `players`, each with `stack` chips.
    pub fn whole_hand(players: usize, stack: u32, seed: u64) -> Self {
        const FULL: Detail = Detail {
            pots: Pots::Exact,
            bettor: true,
        };
        let setup = Setup {
            stacks: vec![stack; players],
            players_left_in_event: players,
            ..Setup::six_max(seed)
        };
        Self {
            setup,
            draws: 3,
            max_draw: 3,
            max_bets: 4,
            crowd: Crowd::Exact,
            two_way: FULL,
            multiway: FULL,
            sample_draws_from: 2,
            batch: 4,
            seed,
        }
    }

    /// The end of a tournament: two players, 20 big blinds each, raises without a limit (eight are kept; more teach
    /// nothing worth their memory).
    pub fn heads_up() -> Self {
        Self {
            max_bets: 8,
            ..Self::whole_hand(2, 200, 1)
        }
    }

    /// How the rows of a file are to be read: the rules by which a [`View`] is made, and what a row holds. Raise it with
    /// any change to them; `views_are_made_as_they_always_were` fails until then. In version 1:
    /// - seats count from the button; in a grouped crowd after the first draw, from the first to act, and with more than
    ///   three in, the others are sorted by what shows of them;
    /// - a pot (without the chips that live seats show) of `b` big blinds is step `round(ln(b) / ln(1 + step))`;
    /// - `behind` is a stack at the start of the round, at most what can still be bet;
    /// - a row has one list of kinds per bet, in the order fold, check, call, bet, raise of those allowed, or two for a
    ///   draw: standing pat, and the draw the file offers the hand. Kinds are numbered by strength, then cards drawn.
    const VIEW_RULES: u32 = 1;

    /// The game and what is remembered of it, in words and numbers that stay the same when the program changes. Files
    /// carry it: two trainings are the same one only if it is the same.
    pub fn describe(&self) -> String {
        let s = &self.setup;
        let detail = |d: &Detail| {
            let pots = match d.pots {
                Pots::Exact => "exact".to_string(),
                Pots::Steps(x) => format!("steps of {x}%"),
            };
            format!(r#"{{"pots":"{pots}","last_bettor":{}}}"#, d.bettor)
        };
        let crowd = match self.crowd {
            Crowd::Exact => "exact",
            Crowd::Grouped => "grouped",
        };
        format!(
            concat!(
                r#"{{"game":"badugi","betting":"fixed limit","table":"{}-max","stacks":{:?},"button":{},"#,
                r#""blinds":[{},{}],"limits":[{},{}],"ante":0,"bets_a_round":{},"heads_up_event":{},"draws":{},"#,
                r#""most_cards_a_draw":{},"values":"chips","seats":"{}","two_way":{},"multiway":{},"view_rules":{}}}"#
            ),
            s.stacks.len(),
            s.stacks,
            s.button,
            s.stakes.small_blind(),
            s.stakes.big_blind(),
            s.stakes.small_bet(),
            s.stakes.big_bet(),
            self.max_bets,
            s.players_left_in_event == 2,
            self.draws,
            self.max_draw,
            crowd,
            detail(&self.two_way),
            detail(&self.multiway),
            Self::VIEW_RULES,
        )
    }

    /// The hand Theta keeps a strategy of for `players`.
    pub fn kept(players: usize) -> Self {
        if players == 2 {
            Self::heads_up()
        } else {
            Self::deep(players)
        }
    }

    /// [`Self::kept`] with other stacks, in big blinds, everyone the same.
    pub fn kept_with(players: usize, big_blinds: u32) -> Self {
        let mut spec = Self::kept(players);
        let chips = big_blinds * spec.setup.stakes.big_blind();
        spec.setup.stacks.fill(chips);
        spec
    }

    /// The hand of a larger table: so deep that nobody is ever all in, which makes it that of
    /// every deeper stack too. Looked at as closely as memory and hours of training allow.
    pub fn deep(players: usize) -> Self {
        let small = players <= 3;
        let crowd = if small { Crowd::Exact } else { Crowd::Grouped };
        let two_way = Detail {
            pots: Pots::Steps(25),
            bettor: true,
        };
        let multiway = Detail {
            pots: Pots::Steps(50),
            bettor: small,
        };
        Self {
            crowd,
            two_way,
            multiway,
            batch: if small { 4 } else { 10 },
            ..Self::whole_hand(players, DEEP_STACK, 1)
        }
    }
}

/// A seat as the others see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Seen {
    /// No such seat, or folded.
    Gone,
    In {
        /// Chips put in this round. In a crowd looked at less closely: bets to pay for the player to act, and for the
        /// others 1 if they owe any.
        put: u32,
        acted: bool,
        /// Cards drawn on the latest draw.
        drew: u8,
        all_in: bool,
        /// Chips it had when the round began, as far as they can still be bet: lines that leave more or less behind
        /// are not alike. Stacks no betting can use up all look the same.
        behind: u32,
    },
}

/// What a decision looks like: lines that look alike share a strategy. Seats count from the button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct View {
    left: u8,
    draw: bool,
    actor: u8,
    /// Which bets are allowed, one bit each.
    bets: u8,
    /// Bets made this round, where the seats do not show it.
    made: u8,
    pot: u32,
    bettor: u8,
    seats: [Seen; MAX_PLAYERS],
}

/// The seats of a [`View`], and the place in it of every player still in the hand.
struct Seats {
    places: [u8; MAX_PLAYERS],
    seen: [Seen; MAX_PLAYERS],
    /// Three or more players looked at less closely.
    crowded: bool,
}

impl Seats {
    fn of(h: &Hand, spec: &TableSpec) -> Seats {
        let n = h.n();
        let draw = h.phase() == Phase::Drawing;
        let round = h.street().index();
        // From the first to act after a draw round to the button.
        let live: Vec<usize> = (1..=n)
            .map(|i| (h.button() + i) % n)
            .filter(|&s| !h.folded(s))
            .collect();
        let crowded = spec.crowd == Crowd::Grouped && live.len() > 2;
        let to_come = Street::ALL[round + usize::from(draw)..]
            .iter()
            .map(|&s| h.stakes().bet(s))
            .sum::<u32>()
            * u32::from(spec.max_bets);
        let owes = |s: usize, put: u32| {
            let chips = h.bet_to().saturating_sub(put);
            // The player to act sees the price, in bets; of the others, whether they still have one to pay.
            if h.actor() == Some(s) {
                chips.div_ceil(h.stakes().bet(h.street()))
            } else {
                u32::from(chips > 0)
            }
        };
        let most = if live.len() > 4 && h.street() != Street::PreDraw {
            1
        } else {
            2
        };
        let look = |s: usize| {
            let put = if draw { 0 } else { h.street_put(s) };
            let drew = match (draw, round) {
                (true, _) if h.has_acted(s) => h.draw_count(s, round),
                (false, 1..) => h.draw_count(s, round - 1),
                _ => NOTHING,
            };
            Seen::In {
                put: if crowded && !draw { owes(s, put) } else { put },
                acted: h.has_acted(s),
                drew: if crowded && drew != NOTHING {
                    drew.min(most)
                } else {
                    drew
                },
                all_in: h.stacks()[s] == 0,
                behind: (h.stacks()[s] + put).min(to_come),
            }
        };
        let mut out = Seats {
            places: [NOTHING; MAX_PLAYERS],
            seen: [Seen::Gone; MAX_PLAYERS],
            crowded,
        };
        let mut order: Vec<(usize, Seen)> = live.into_iter().map(|s| (s, look(s))).collect();
        let by_order = crowded && h.street() != Street::PreDraw;
        if by_order && order.len() > 3 {
            // The player to act stays in place; the others line up by what they did.
            let me = order.iter().position(|x| Some(x.0) == h.actor());
            let actor = me.map(|m| order.remove(m));
            order.sort_by_key(|x| x.1);
            if let (Some(m), Some(a)) = (me, actor) {
                order.insert(m, a);
            }
        }
        for (i, (s, seen)) in order.into_iter().enumerate() {
            let place = if by_order {
                i
            } else {
                (s + n - h.button()) % n
            };
            out.places[s] = place as u8;
            out.seen[place] = seen;
        }
        out
    }
}

/// Where player `p` sits in the view of `h`.
fn place(h: &Hand, spec: &TableSpec, p: usize) -> usize {
    Seats::of(h, spec).places[p] as usize
}

impl View {
    fn of(h: &Hand, spec: &TableSpec) -> Option<View> {
        let actor = h.actor()?;
        let Seats {
            places,
            seen,
            crowded,
        } = Seats::of(h, spec);
        let draw = h.phase() == Phase::Drawing;
        let round = h.street().index();
        // Chips of this round still show at the seats, but for those who folded.
        let before = h.pot()
            - if draw {
                0
            } else {
                (0..h.n())
                    .filter(|&s| !h.folded(s))
                    .map(|s| h.street_put(s))
                    .sum()
            };
        let past = if draw {
            Some(round)
        } else {
            round.checked_sub(1)
        };
        let live = (0..h.n()).filter(|&s| !h.folded(s)).count();
        let detail = if live > 2 {
            spec.multiway
        } else {
            spec.two_way
        };
        let bettor = past
            .filter(|_| detail.bettor)
            .and_then(|r| h.bettor(Street::ALL[r]))
            .filter(|&s| !h.folded(s));
        Some(View {
            left: h.street().draws_left() as u8,
            draw,
            actor: places[actor],
            made: if crowded && !draw { h.bets_made() } else { 0 },
            bets: bets(h, spec).iter().fold(0, |m, &b| m | 1 << b as u8),
            pot: match detail.pots {
                Pots::Exact => before,
                Pots::Steps(percent) => {
                    let blinds = before.max(1) as f64 / h.stakes().big_blind() as f64;
                    (blinds.max(1.0).ln() / (1.0 + percent as f64 / 100.0).ln()).round() as u32
                }
            },
            bettor: bettor.map_or(NOTHING, |s| places[s]),
            seats: seen,
        })
    }
}

/// Bytes of a [`View`] in a file.
pub(super) const VIEW_BYTES: usize = HEAD_BYTES + SEAT_BYTES * MAX_PLAYERS;
const HEAD_BYTES: usize = 10;
const SEAT_BYTES: usize = 12;

impl View {
    pub(super) fn to_bytes(self) -> [u8; VIEW_BYTES] {
        let mut out = [0u8; VIEW_BYTES];
        let (head, seats) = out.split_at_mut(HEAD_BYTES);
        head[..6].copy_from_slice(&[
            self.left,
            u8::from(self.draw),
            self.actor,
            self.bets,
            self.made,
            self.bettor,
        ]);
        head[6..].copy_from_slice(&self.pot.to_le_bytes());
        for (o, s) in seats
            .as_chunks_mut::<SEAT_BYTES>()
            .0
            .iter_mut()
            .zip(self.seats)
        {
            if let Seen::In {
                put,
                acted,
                drew,
                all_in,
                behind,
            } = s
            {
                o[..4].copy_from_slice(&[1, u8::from(acted), drew, u8::from(all_in)]);
                o[4..8].copy_from_slice(&put.to_le_bytes());
                o[8..].copy_from_slice(&behind.to_le_bytes());
            }
        }
        out
    }

    pub(super) fn from_bytes(b: &[u8; VIEW_BYTES]) -> View {
        let word =
            |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let seat = |s: usize| {
            let b = &b[HEAD_BYTES + SEAT_BYTES * s..];
            if b[0] == 0 {
                Seen::Gone
            } else {
                Seen::In {
                    put: word(b, 4),
                    acted: b[1] != 0,
                    drew: b[2],
                    all_in: b[3] != 0,
                    behind: word(b, 8),
                }
            }
        };
        View {
            left: b[0],
            draw: b[1] != 0,
            actor: b[2],
            bets: b[3],
            made: b[4],
            bettor: b[5],
            pot: word(b, 6),
            seats: std::array::from_fn(seat),
        }
    }
}

/// The bets a player may choose from.
pub(super) fn bets(h: &Hand, spec: &TableSpec) -> Vec<BetAction> {
    let mut b = h.legal_bets();
    if h.bets_made() >= spec.max_bets {
        b.retain(|a| !matches!(a, BetAction::Bet | BetAction::Raise));
    }
    b
}

fn after(h: &Hand, a: Act) -> Hand {
    let mut x = h.clone();
    match a {
        Act::Bet(b) => x.bet(b),
        // Which cards go does not matter: only the number is seen.
        Act::Draw(count) => x.draw((1 << count) - 1),
    }
    .expect("an action the rules offered");
    x
}

/// A running estimate and how often it was corrected. Kept in two bytes a number: any guess leaves the mean right,
/// and there are as many of them as of everything else together.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Guess {
    /// What the largest number stands for.
    pub scale: f32,
    pub value: Vec<i16>,
    pub seen: u32,
}

impl Guess {
    fn unit(&self) -> f32 {
        self.scale / f32::from(i16::MAX)
    }

    /// Move towards `new`. The strategy changes, so old values fade.
    fn learn(&mut self, new: &[f32]) {
        self.seen += 1;
        let rate = 1.0 / (self.seen as f32).min(10.0);
        let unit = self.unit();
        let old = self
            .value
            .iter()
            .map(|&x| f32::from(x) * unit)
            .chain(std::iter::repeat(0.0));
        let next: Vec<f32> = new
            .iter()
            .zip(old)
            .map(|(n, o)| o + rate * (n - o))
            .collect();
        self.scale = next.iter().fold(0.0, |m, x| x.abs().max(m));
        let to = if self.scale > 0.0 {
            f32::from(i16::MAX) / self.scale
        } else {
            0.0
        };
        self.value = next.iter().map(|x| (x * to) as i16).collect();
    }
}

/// What is known of one view.
#[derive(Clone, Default)]
pub(super) struct Row {
    pub(super) regrets: Vec<f32>,
    /// In twice the digits: after some ten million passes a single one is too small a part of them for an `f32`.
    pub(super) sums: Vec<f64>,
    /// What being here was lately worth to the player at each place of the view, in chips won from here on.
    pub(super) guess: [Guess; MAX_PLAYERS],
}

#[derive(Clone, Copy)]
enum To {
    Regrets,
    Sums,
    Guess(usize),
}

/// What one walk learns about a view.
struct Update {
    view: View,
    to: To,
    add: Vec<f32>,
}

/// An opponent's range, with what every kind makes of it. Much of a walk asks that again and again.
struct Range {
    weight: Vec<f32>,
    clear: OnceCell<Vec<f32>>,
    met: OnceCell<Met>,
}

impl Range {
    fn new(weight: Vec<f32>) -> Rc<Range> {
        Rc::new(Range {
            weight,
            clear: OnceCell::new(),
            met: OnceCell::new(),
        })
    }

    /// For each kind, the weight that shares no card with it.
    fn clear(&self, kinds: &Kinds) -> &[f32] {
        self.met.get().map_or_else(
            || self.clear.get_or_init(|| kinds.clear(&self.weight)),
            |m| &m.all,
        )
    }

    fn met(&self, kinds: &Kinds) -> &Met {
        self.met.get_or_init(|| kinds.against(&self.weight))
    }
}

/// The ranges at a point of a walk. Each opponent's weighs 1 in all.
#[derive(Clone)]
struct Ranges {
    seats: [Option<Rc<Range>>; MAX_PLAYERS],
    /// For each kind, the chance that it shares no card with the players who folded.
    clear: Rc<Vec<f32>>,
}

/// What is known of every view, in parts that threads can write side by side.
pub(super) struct Rows(Vec<HashMap<View, Row>>);

const PARTS: usize = 64;

impl Rows {
    fn new() -> Self {
        Rows((0..PARTS).map(|_| HashMap::new()).collect())
    }

    fn part(view: &View) -> usize {
        (BuildHasherDefault::<Mix>::default().hash_one(view) >> 32) as usize % PARTS
    }

    pub fn get(&self, view: &View) -> Option<&Row> {
        self.0[Self::part(view)].get(view)
    }

    pub fn insert(&mut self, view: View, row: Row) {
        self.0[Self::part(&view)].insert(view, row);
    }

    pub fn len(&self) -> usize {
        self.0.iter().map(HashMap::len).sum()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&View, &Row)> {
        self.0.iter().flatten()
    }
}

/// What a walk learned, and how much it counts.
type Learned = (f32, Vec<Update>);

pub struct TableTrainer {
    pub(super) spec: TableSpec,
    pub(super) kinds: Arc<Kinds>,
    start: Hand,
    pub(super) rows: Rows,
    /// When set, only this seat learns, against a strategy that stays as it is.
    pub(super) against: Option<(usize, Arc<TableStrategy>)>,
    pub(super) rng: Rng,
    pub(super) iters: u64,
}

impl TableTrainer {
    pub fn new(spec: TableSpec) -> Result<Self, SolveError> {
        if spec.max_draw as usize > MAX_DRAW {
            return Err(SolveError::DrawLimit(spec.max_draw));
        }
        let kinds = kinds(spec.max_draw);
        Self::with(spec, kinds)
    }

    pub(super) fn with(spec: TableSpec, kinds: Arc<Kinds>) -> Result<Self, SolveError> {
        let mut start = Hand::start(spec.setup.clone())?;
        skip_to(&mut start, spec.draws)?;
        if start.actor().is_none() {
            return Err(SolveError::NoDecision);
        }
        Ok(Self {
            kinds,
            start,
            rows: Rows::new(),
            against: None,
            rng: Rng::new(spec.seed),
            iters: 0,
            spec,
        })
    }

    /// Trains `seat` alone against `strategy`, which the others play. What it then wins over `strategy` in that
    /// seat is at least how far `strategy` is from unbeatable there.
    pub fn responder(
        strategy: Arc<TableStrategy>,
        seat: usize,
        seed: u64,
    ) -> Result<Self, SolveError> {
        let mut t = Self::with(
            TableSpec {
                seed,
                ..strategy.spec.clone()
            },
            kinds_with(&strategy.labels),
        )?;
        t.against = Some((seat, strategy));
        Ok(t)
    }

    pub fn passes(&self) -> u64 {
        self.iters
    }

    pub fn spec(&self) -> &TableSpec {
        &self.spec
    }

    /// Groups of hands that share a strategy.
    pub fn hand_groups(&self) -> usize {
        self.kinds.len()
    }

    /// Views that training has reached.
    pub fn views(&self) -> usize {
        self.rows.len()
    }

    /// The strategy of a view, one row of kinds per action.
    fn policy(&self, view: &View, n: usize) -> Vec<f32> {
        let k = self.kinds.len();
        let count = view.draw.then(|| &self.kinds.count[view.left as usize]);
        let mut out = match self.rows.get(view) {
            Some(r) if !r.regrets.is_empty() => r.regrets.iter().map(|x| x.max(0.0)).collect(),
            _ => vec![0f32; n * k],
        };
        normalise(&mut out, n, k, count.map(|c| &c[..]));
        out
    }

    /// Chips from here on, for every kind of the player at place `p` of the view, per unit of the opponents' ranges. None until someone came by.
    fn guess(&self, view: &View, p: usize) -> Option<&Guess> {
        self.rows
            .get(view)
            .map(|r| &r.guess[p])
            .filter(|g| g.seen > 0)
    }

    /// What the chips `p` has put in so far weigh in a value: guesses leave them out, so that pots of different
    /// histories can share one.
    fn paid(&self, h: &Hand, p: usize) -> f32 {
        h.contrib(p) as f32 * APART.powi(h.n() as i32 - 1)
    }

    /// For every kind of `p`: the chips it nets once `h` is over, or `p` is out of it.
    fn settle(&self, h: &Hand, p: usize, r: &Ranges) -> Vec<f32> {
        let paid = h.contrib(p) as f32;
        let others = || {
            r.seats
                .iter()
                .enumerate()
                .filter_map(|(s, x)| Some((s, x.as_ref()?)))
        };
        if h.folded(p) || others().next().is_none() {
            let net = if h.folded(p) {
                -paid
            } else {
                h.pot() as f32 - paid
            };
            let mut out = times(&r.clear, net);
            others().for_each(|(_, x)| mul(&mut out, x.clear(&self.kinds)));
            return out;
        }
        let met: Vec<(usize, &Met)> = others().map(|(s, x)| (s, x.met(&self.kinds))).collect();
        let mut out = vec![-paid; self.kinds.len()];
        met.iter().for_each(|(_, m)| mul(&mut out, &m.all));
        let (contrib, folded): (Vec<u32>, Vec<bool>) =
            (0..h.n()).map(|s| (h.contrib(s), h.folded(s))).unzip();
        for (chips, who) in side_pots(&contrib, &folded)
            .into_iter()
            .filter(|x| x.1.contains(&p))
        {
            // `ties[j]`: for each kind, the chance to beat everyone in the pot but `j` who tie.
            let mut ties = vec![vec![1f32; self.kinds.len()]];
            for (s, m) in &met {
                if !who.contains(s) {
                    ties.iter_mut().for_each(|t| mul(t, &m.all));
                    continue;
                }
                ties.push(vec![0f32; self.kinds.len()]);
                for j in (0..ties.len()).rev() {
                    mul(&mut ties[j], &m.win);
                    if let Some([less, t]) = j.checked_sub(1).and_then(|i| ties.get_mut(i..=j)) {
                        t.iter_mut()
                            .zip(less)
                            .zip(&m.tie)
                            .for_each(|((t, l), x)| *t += *l * x);
                    }
                }
            }
            for (j, t) in ties.iter().enumerate() {
                let share = chips as f32 / (j + 1) as f32;
                out.iter_mut().zip(t).for_each(|(o, t)| *o += share * t);
            }
        }
        mul(&mut out, &r.clear);
        out
    }

    /// Note what `h` was worth to every kind of `p`.
    fn learn(&self, h: &Hand, p: usize, v: &[f32], out: &mut Vec<Update>) {
        if let Some(view) = View::of(h, &self.spec) {
            let paid = self.paid(h, p);
            let place = place(h, &self.spec, p);
            out.push(Update {
                view,
                to: To::Guess(place),
                add: v.iter().map(|x| x + paid).collect(),
            });
        }
    }

    /// Add `m` times the guessed worth of `h` to `v`.
    fn add_guess(&self, v: &mut [f32], h: &Hand, p: usize, m: f32) {
        let Some(g) = View::of(h, &self.spec).and_then(|w| self.guess(&w, place(h, &self.spec, p)))
        else {
            return;
        };
        let paid = self.paid(h, p);
        let unit = g.unit();
        v.iter_mut()
            .zip(&g.value)
            .for_each(|(v, &g)| *v += m * (f32::from(g) * unit - paid));
    }

    /// Value of every kind of `p`, in net chips of the whole hand.
    fn walk(
        &self,
        h: &Hand,
        p: usize,
        r: &Ranges,
        rng: &mut Rng,
        out: &mut Vec<Update>,
    ) -> Vec<f32> {
        let Some(view) = View::of(h, &self.spec).filter(|_| !h.folded(p)) else {
            return self.settle(h, p, r);
        };
        let actor = h.actor().expect("a view has an actor");
        let bets = bets(h, &self.spec);
        if actor == p {
            self.own(h, view, &bets, p, r, rng, out)
        } else {
            self.other(h, view, &bets, actor, p, r, rng, out)
        }
    }

    /// An opponent's decision: answers that end the hand are added up, one of the others is followed.
    #[allow(clippy::too_many_arguments)]
    fn other(
        &self,
        h: &Hand,
        view: View,
        bets: &[BetAction],
        actor: usize,
        p: usize,
        r: &Ranges,
        rng: &mut Rng,
        out: &mut Vec<Update>,
    ) -> Vec<f32> {
        let k = self.kinds.len();
        let n = if view.draw { 2 } else { bets.len() };
        let range = r.seats[actor].clone().expect("the actor has a range");
        let mut took = match &self.against {
            Some((_, s)) => s.rows_of(&view, n, &self.kinds),
            None => self.policy(&view, n),
        };
        for a in 0..n {
            took[a * k..(a + 1) * k]
                .iter_mut()
                .zip(&range.weight)
                .for_each(|(x, r)| *x *= r);
        }
        // The next hand and the part of the range that goes there, for each bet or number of cards.
        let parts: Vec<(Hand, Vec<f32>)> = if view.draw {
            (0..=self.spec.max_draw)
                .map(|c| (after(h, Act::Draw(c)), c))
                .map(|(x, c)| (x, self.kinds.sent(&took, view.left as usize, c)))
                .collect()
        } else {
            bets.iter()
                .enumerate()
                .map(|(a, &b)| (after(h, Act::Bet(b)), took[a * k..(a + 1) * k].to_vec()))
                .collect()
        };
        if self.against.is_none() {
            out.push(Update {
                view,
                to: To::Sums,
                add: took,
            });
        }
        let to = |x: &Hand, part: Vec<f32>| {
            let mut next = r.clone();
            if x.folded(actor) {
                next.seats[actor] = None;
                next.clear = Rc::new(
                    self.kinds
                        .clear(&part)
                        .iter()
                        .zip(&*r.clear)
                        .map(|(a, b)| a * b)
                        .collect(),
                );
            } else {
                next.seats[actor] = Some(Range::new(part));
            }
            next
        };
        let mut mass: Vec<f32> = parts.iter().map(|x| x.1.iter().sum()).collect();
        let mut base = vec![0f32; k];
        let mut stop = 0.0;
        for (a, ((x, part), m)) in parts
            .iter()
            .zip(&mut mass)
            .enumerate()
            .filter(|x| *x.1 .1 > NEVER)
        {
            if x.actor().is_none() {
                // With everyone all in, the last draw ends the hand.
                let next = to(
                    x,
                    if view.draw {
                        self.kinds.replaced(part, view.left as usize, a as u8)
                    } else {
                        part.clone()
                    },
                );
                let mut v = self.settle(x, p, &next);
                if view.draw && a > 0 {
                    self.kinds.still_held(
                        &mut v,
                        &self.kinds.clear(part),
                        next.seats[actor]
                            .as_ref()
                            .expect("still in")
                            .clear(&self.kinds),
                    );
                }
                v.iter().zip(&mut base).for_each(|(v, b)| *b += v);
                stop += std::mem::take(m);
            }
        }
        mass.push(stop);
        let (c, _) = sample(rng, &mass, 0.0);
        for (a, (x, _)) in parts.iter().enumerate().filter(|x| mass[x.0] > NEVER) {
            self.add_guess(
                &mut base,
                x,
                p,
                mass[a]
                    - if a == c {
                        mass.iter().sum::<f32>()
                    } else {
                        0.0
                    },
            );
        }
        let Some((x, part)) = parts.into_iter().nth(c) else {
            return base;
        };
        let m = mass[c];
        let part = part
            .iter()
            .map(|x| if *x > NEVER { x / m } else { 0.0 })
            .collect::<Vec<_>>();
        let v = if view.draw && c > 0 {
            let next = to(&x, self.kinds.replaced(&part, view.left as usize, c as u8));
            let mut v = self.walk(&x, p, &next, rng, out);
            self.kinds.still_held(
                &mut v,
                &self.kinds.clear(&part),
                next.seats[actor]
                    .as_ref()
                    .expect("still in")
                    .clear(&self.kinds),
            );
            v
        } else {
            self.walk(&x, p, &to(&x, part), rng, out)
        };
        self.learn(&x, p, &v, out);
        let all: f32 = mass.iter().sum();
        base.iter_mut().zip(&v).for_each(|(b, v)| *b += all * v);
        base
    }

    /// The trained player's decision: every bet, and every draw or a sampled one.
    #[allow(clippy::too_many_arguments)]
    fn own(
        &self,
        h: &Hand,
        view: View,
        bets: &[BetAction],
        p: usize,
        r: &Ranges,
        rng: &mut Rng,
        out: &mut Vec<Update>,
    ) -> Vec<f32> {
        let k = self.kinds.len();
        let n = if view.draw { 2 } else { bets.len() };
        let sig = self.policy(&view, n);
        let mut v = vec![0f32; n * k];
        if view.draw {
            let left = view.left as usize;
            let counts = &self.kinds.count[left];
            // For each kind, the chance to share no card with anyone.
            let mut clear = r.clear.to_vec();
            r.seats
                .iter()
                .flatten()
                .for_each(|x| mul(&mut clear, x.clear(&self.kinds)));
            let only = (self.spec.sample_draws_from > 0
                && view.left >= self.spec.sample_draws_from)
                .then(|| {
                    let mut mass = [0f32; MAX_DRAW + 1];
                    for i in 0..k {
                        mass[0] += self.kinds.share[i] * sig[i];
                        mass[counts[i] as usize] += self.kinds.share[i] * sig[k + i];
                    }
                    sample(rng, &mass[..=self.spec.max_draw as usize], DRAW_FLOOR)
                });
            for c in 0..=self.spec.max_draw {
                let x = after(h, Act::Draw(c));
                let w = match only {
                    None => self.walk(&x, p, r, rng, out),
                    Some((o, q)) => {
                        let hit = o == c as usize;
                        let mut w = vec![0f32; k];
                        self.add_guess(&mut w, &x, p, if hit { 1.0 - 1.0 / q } else { 1.0 });
                        if hit {
                            let got = self.walk(&x, p, r, rng, out);
                            self.learn(&x, p, &got, out);
                            w.iter_mut().zip(&got).for_each(|(w, g)| *w += g / q);
                        }
                        w
                    }
                };
                if c == 0 {
                    v[..k].copy_from_slice(&w);
                    continue;
                }
                self.kinds.before_draw(&mut v[k..], left, c, &w, &clear);
            }
        } else {
            for (a, &b) in bets.iter().enumerate() {
                v[a * k..(a + 1) * k].copy_from_slice(&self.walk(
                    &after(h, Act::Bet(b)),
                    p,
                    r,
                    rng,
                    out,
                ));
            }
        }
        let mut ev = vec![0f32; k];
        for a in 0..n {
            for ((e, s), v) in ev.iter_mut().zip(&sig[a * k..]).zip(&v[a * k..]) {
                *e += s * v;
            }
        }
        for a in 0..n {
            v[a * k..(a + 1) * k]
                .iter_mut()
                .zip(&ev)
                .for_each(|(v, e)| *v -= e);
        }
        if view.draw {
            (0..k)
                .filter(|&i| self.kinds.count[view.left as usize][i] == 0)
                .for_each(|i| v[k + i] = 0.0);
        }
        out.push(Update {
            view,
            to: To::Regrets,
            add: v,
        });
        if self.against.is_some() {
            out.push(Update {
                view,
                to: To::Sums,
                add: sig,
            });
        }
        ev
    }

    /// Run `passes` passes, each training every seat once. The result does not depend on `threads`.
    pub fn train(&mut self, passes: u64, threads: usize) {
        let end = self.iters + passes;
        while self.iters < end {
            let b = self.spec.batch.max(1).min(end - self.iters) as usize;
            let learners: Vec<usize> = (0..self.start.n())
                .filter(|&p| self.against.as_ref().is_none_or(|a| a.0 == p))
                .collect();
            let seeds: Vec<u64> = (0..b * learners.len()).map(|_| self.rng.next()).collect();
            let this = &*self;
            let share = this.kinds.share.clone();
            let walk = |x: usize| -> Learned {
                let (j, p) = (x / learners.len(), learners[x % learners.len()]);
                let share = Range::new(share.clone());
                let seats = std::array::from_fn(|s| {
                    (s < this.start.n() && s != p && !this.start.folded(s)).then(|| share.clone())
                });
                let mut out = Vec::new();
                this.walk(
                    &this.start,
                    p,
                    &Ranges {
                        seats,
                        clear: Rc::new(vec![1f32; this.kinds.len()]),
                    },
                    &mut Rng::new(seeds[x]),
                    &mut out,
                );
                // Later passes know more, so they count more.
                ((this.iters + j as u64 + 1) as f32, out)
            };
            let next = AtomicUsize::new(0);
            let take = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|&x| x < seeds.len());
            let mut got: Vec<(usize, Learned)> = on_threads(threads.min(seeds.len()), || {
                std::iter::from_fn(take)
                    .map(|x| (x, walk(x)))
                    .collect::<Vec<_>>()
            });
            got.sort_unstable_by_key(|x| x.0);
            // Each part of the rows is written by one thread, in the order of the walks.
            let mut by_part: Vec<Vec<(f32, Update)>> = (0..PARTS).map(|_| Vec::new()).collect();
            for (_, (w, updates)) in got {
                updates
                    .into_iter()
                    .for_each(|u| by_part[Rows::part(&u.view)].push((w, u)));
            }
            let work: Vec<_> = self
                .rows
                .0
                .iter_mut()
                .zip(by_part)
                .map(|x| Mutex::new(Some(x)))
                .collect();
            let next = AtomicUsize::new(0);
            on_threads(threads.min(PARTS), || {
                while let Some(x) = work.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some((rows, updates)) =
                        x.lock().unwrap_or_else(|e| e.into_inner()).take()
                    {
                        updates.into_iter().for_each(|(w, u)| add(rows, u, w));
                    }
                }
                Vec::<()>::new()
            });
            self.iters += b as u64;
        }
    }

    /// The average strategy so far.
    pub fn strategy(&self) -> TableStrategy {
        let k = self.kinds.len();
        let rows = self.rows.iter().filter(|r| !r.1.sums.is_empty());
        let rows = rows.map(|(view, r)| {
            let n = r.sums.len() / k;
            let mut total = vec![0f64; k];
            (0..n).for_each(|a| {
                total
                    .iter_mut()
                    .zip(&r.sums[a * k..])
                    .for_each(|(t, x)| *t += x)
            });
            (
                *view,
                r.sums
                    .iter()
                    .enumerate()
                    .map(|(x, s)| {
                        if total[x % k] > 0.0 {
                            (f64::from(ONE) * s / total[x % k]).round() as u8
                        } else {
                            UNSEEN
                        }
                    })
                    .collect(),
            )
        });
        TableStrategy {
            rows: Chances::Held(rows.collect()),
            labels: self.kinds.labels.clone(),
            spec: self.spec.clone(),
            passes: self.iters,
        }
    }
}

fn mul(a: &mut [f32], b: &[f32]) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a *= b);
}

fn add(rows: &mut HashMap<View, Row>, u: Update, w: f32) {
    let row = rows.entry(u.view).or_default();
    let to = match u.to {
        To::Guess(p) => return row.guess[p].learn(&u.add),
        To::Regrets => &mut row.regrets,
        To::Sums => {
            row.sums.resize(u.add.len(), 0.0);
            return row
                .sums
                .iter_mut()
                .zip(&u.add)
                .for_each(|(x, y)| *x += f64::from(w * y));
        }
    };
    to.resize(u.add.len(), 0.0);
    to.iter_mut().zip(&u.add).for_each(|(x, y)| *x += w * y);
}

/// Everything `work` gives on `threads` threads.
fn on_threads<T: Send>(threads: usize, work: impl Fn() -> Vec<T> + Sync) -> Vec<T> {
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads.max(1)).map(|_| sc.spawn(&work)).collect();
        hs.into_iter()
            .flat_map(|h| h.join().expect("table trainer thread"))
            .collect()
    })
}

/// Scale each kind's weights to a strategy; where there are none, every choice alike. At a draw, `count` says which
/// kinds have a draw to choose.
fn normalise(out: &mut [f32], n: usize, k: usize, count: Option<&[u8]>) {
    let mut sum = vec![0f32; k];
    for a in 0..n {
        sum.iter_mut().zip(&out[a * k..]).for_each(|(s, x)| *s += x);
    }
    for i in 0..k {
        let choices = if count.is_some_and(|c| c[i] == 0) {
            1
        } else {
            n
        };
        for a in 0..n {
            let x = &mut out[a * k + i];
            *x = if sum[i] > 0.0 {
                *x / sum[i]
            } else if a < choices {
                1.0 / choices as f32
            } else {
                0.0
            };
        }
    }
}

/// A chance of 1, in one byte. [`UNSEEN`]: no hand of the kind came here.
const ONE: f32 = 254.0;
const UNSEEN: u8 = 255;

/// The chances of every view: in memory, or in the file they came from.
pub(super) enum Chances {
    Held(HashMap<View, Vec<u8>>),
    /// Read when asked for: where each view's bytes start, and how many they are. A strategy of six players is near a
    /// gigabyte, of which a person looks at a few pages.
    Filed {
        file: Mutex<std::fs::File>,
        at: HashMap<View, (u64, usize)>,
    },
}

impl Chances {
    /// None where training never was. An error is the file's.
    pub fn get(&self, view: &View) -> std::io::Result<Option<Cow<'_, [u8]>>> {
        match self {
            Chances::Held(rows) => Ok(rows.get(view).map(|r| Cow::Borrowed(&r[..]))),
            Chances::Filed { file, at } => {
                let Some(&(start, n)) = at.get(view) else {
                    return Ok(None);
                };
                let mut row = vec![0u8; n];
                let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
                file.seek(SeekFrom::Start(start))?;
                file.read_exact(&mut row)?;
                Ok(Some(Cow::Owned(row)))
            }
        }
    }
}

/// A finished strategy for a table.
pub struct TableStrategy {
    pub(super) rows: Chances,
    pub(super) labels: Arc<Labels>,
    pub(super) spec: TableSpec,
    pub(super) passes: u64,
}

impl TableStrategy {
    pub fn passes(&self) -> u64 {
        self.passes
    }

    /// What every kind does at `h`, one row of kinds per action. None where training never was.
    pub(super) fn rows_at(&self, h: &Hand, kinds: &Kinds) -> Result<Option<At>, SolveError> {
        let Some(view) = View::of(h, &self.spec) else {
            return Ok(None);
        };
        let row = self.rows.get(&view).map_err(|_| SolveError::StrategyFile)?;
        let n = if view.draw {
            2
        } else {
            bets(h, &self.spec).len()
        };
        Ok(row.map(|r| At {
            chances: self.scaled(Some(&r), &view, n, kinds),
            seen: r[..kinds.len()].iter().map(|&x| x != UNSEEN).collect(),
        }))
    }

    /// One row of kinds per action, each scaled to 1.
    fn rows_of(&self, view: &View, n: usize, kinds: &Kinds) -> Vec<f32> {
        self.scaled(
            self.rows.get(view).ok().flatten().as_deref(),
            view,
            n,
            kinds,
        )
    }

    fn scaled(&self, row: Option<&[u8]>, view: &View, n: usize, kinds: &Kinds) -> Vec<f32> {
        let k = kinds.len();
        let mut out = match row {
            Some(r) => r
                .iter()
                .map(|&x| if x == UNSEEN { 0.0 } else { x as f32 })
                .collect(),
            None => vec![0f32; n * k],
        };
        normalise(
            &mut out,
            n,
            k,
            view.draw.then(|| &kinds.count[view.left as usize][..]),
        );
        out
    }
}

/// What every kind does at a decision, and whether training ever brought it there.
pub(super) struct At {
    /// One row of kinds per action.
    pub chances: Vec<f32>,
    pub seen: Vec<bool>,
}

/// Someone who can be asked what to do at a table.
pub trait Player {
    /// The chance of each action of the player to act, holding `hole`. Draws are masks over `hole`. None: the
    /// strategy does not know the spot.
    fn chances(&self, h: &Hand, hole: [Card; 4]) -> Option<Vec<(Act, f64)>>;
}

impl Player for TableStrategy {
    fn chances(&self, h: &Hand, hole: [Card; 4]) -> Option<Vec<(Act, f64)>> {
        let view = View::of(h, &self.spec)?;
        let row = self.rows.get(&view).ok()??;
        let i = combo_index(hole);
        let (kind, k) = (
            self.labels.of[i] as usize,
            row.len()
                / if view.draw {
                    2
                } else {
                    bets(h, &self.spec).len()
                },
        );
        let acts: Vec<Act> = if view.draw {
            vec![
                Act::Draw(0),
                Act::Draw(self.labels.draw(i, view.left as usize)),
            ]
        } else {
            bets(h, &self.spec).into_iter().map(Act::Bet).collect()
        };
        let p: Vec<f64> = (0..acts.len())
            .map(|a| row[a * k + kind])
            .take_while(|&x| x != UNSEEN)
            .map(f64::from)
            .collect();
        let sum: f64 = p.iter().sum();
        (p.len() == acts.len() && sum > 0.0).then(|| {
            acts.into_iter()
                .zip(p)
                .map(|(a, p)| (in_order(hole, a), p / sum))
                .collect()
        })
    }
}

impl Player for super::blueprint::Blueprint {
    fn chances(&self, h: &Hand, hole: [Card; 4]) -> Option<Vec<(Act, f64)>> {
        self.strategy(self.find(h)?, hole)
    }
}

/// Net chips of each seat after one dealt hand, and how many decisions nobody had an answer to. Those are played
/// passively, without a draw.
pub fn play(start: &Hand, players: &[&dyn Player], rng: &mut Rng) -> (Vec<f64>, u32) {
    let mut h = start.clone();
    let mut lost = 0;
    while let Some(s) = h.actor() {
        let hole = h.hole(s);
        let u = rng.unit();
        let act = match players[s].chances(&h, hole) {
            Some(c) => {
                let mut acc = 0.0;
                c.iter()
                    .find(|x| {
                        acc += x.1;
                        u < acc
                    })
                    .or(c.last())
                    .expect("a choice")
                    .0
            }
            None => {
                lost += 1;
                if h.phase() == Phase::Drawing {
                    Act::Draw(0)
                } else if h.legal_bets().contains(&BetAction::Check) {
                    Act::Bet(BetAction::Check)
                } else {
                    Act::Bet(BetAction::Call)
                }
            }
        };
        match act {
            Act::Bet(b) => h.bet(b),
            Act::Draw(m) => h.draw(m),
        }
        .expect("an action the rules offer");
    }
    (
        (0..h.n())
            .map(|s| h.payouts()[s] as f64 - h.contrib(s) as f64)
            .collect(),
        lost,
    )
}

#[cfg(test)]
mod tests {
    use super::super::blueprint::Blueprint;
    use super::super::pairs::SamplerSpec;
    use super::super::strategy::Method;
    use super::*;
    use std::time::Instant;

    fn threads() -> usize {
        std::env::var("THREADS")
            .ok()
            .and_then(|x| x.parse().ok())
            .unwrap_or(2)
    }

    /// "percent of a pot step (0: exact), 1 to remember the last bettor".
    fn detail(x: &str) -> Detail {
        let (step, bettor) = x.split_once(',').unwrap();
        let step = step.parse().unwrap();
        Detail {
            pots: if step == 0 {
                Pots::Exact
            } else {
                Pots::Steps(step)
            },
            bettor: bettor == "1",
        }
    }

    fn set<T: std::str::FromStr>(name: &str, or: T) -> T {
        std::env::var(name)
            .ok()
            .and_then(|x| x.parse().ok())
            .unwrap_or(or)
    }

    /// What `players[0]` wins over `players[1]` in each seat, the others being `players[1]`: mean and standard error.
    fn gains(
        spec: &TableSpec,
        new: &[&dyn Player],
        old: &dyn Player,
        hands: u64,
    ) -> Vec<(f64, f64)> {
        let n = spec.setup.stacks.len();
        let mut lost = [0; 2];
        let mut sum = vec![(0.0, 0.0); n];
        for i in 0..hands {
            let mut start = Hand::start(Setup {
                seed: 1_000_003 + i,
                ..spec.setup.clone()
            })
            .unwrap();
            skip_to(&mut start, spec.draws).unwrap();
            let same = play(&start, &vec![old; n], &mut Rng::new(i));
            lost[1] += same.1;
            for s in 0..n {
                let mut who = vec![old; n];
                who[s] = new[s];
                let x = play(&start, &who, &mut Rng::new(i));
                lost[0] += x.1;
                let d = x.0[s] - same.0[s];
                sum[s].0 += d;
                sum[s].1 += d * d;
            }
        }
        eprintln!("  unanswered {lost:?} of {hands} hands");
        let m = hands as f64;
        sum.into_iter()
            .map(|(a, b)| (a / m, ((b / m - (a / m).powi(2)) / m).sqrt()))
            .collect()
    }

    /// Chips of every kind against fixed ranges, added up one opponent hand at a time.
    #[test]
    fn pots_are_split_as_the_rules_split_them() {
        // Three players, the last one all in for less: a main pot for all and a side pot for two.
        let mut spec = TableSpec::whole_hand(4, 200, 3);
        spec.setup.stacks = vec![200, 200, 25, 200];
        let t = TableTrainer::new(spec.clone()).unwrap();
        let kd = &t.kinds;
        let mut h = Hand::start(spec.setup).unwrap();
        // First to act is seat 3: it raises and folds later, so its chips stay in.
        let mut first = true;
        while h.actor().is_some() {
            h = match h.phase() {
                Phase::Drawing => after(&h, Act::Draw(0)),
                _ => {
                    let l = h.legal_bets();
                    let s = h.actor().unwrap();
                    let a = if s == 3 && !first && l.contains(&BetAction::Fold) {
                        BetAction::Fold
                    } else if let Some(&r) = l
                        .iter()
                        .find(|a| matches!(a, BetAction::Bet | BetAction::Raise))
                        .filter(|_| h.bets_made() < 3)
                    {
                        r
                    } else if l.contains(&BetAction::Call) {
                        BetAction::Call
                    } else {
                        BetAction::Check
                    };
                    first &= s != 3;
                    after(&h, Act::Bet(a))
                }
            };
        }
        assert!(
            h.folded(3) && !h.folded(0) && h.contrib(2) < h.contrib(0),
            "{:?}",
            (0..4).map(|s| h.contrib(s)).collect::<Vec<_>>()
        );
        // Few kinds each, chosen so that two- and three-way ties happen.
        let strong = |k: usize| {
            kd.labels
                .of
                .iter()
                .position(|&o| o as usize == k)
                .map(|i| crate::hands::combos()[i].key)
                .unwrap()
        };
        let tied = (0..kd.len() - 1)
            .find(|&k| strong(k) == strong(k + 1))
            .unwrap();
        let range = |who: &[usize]| {
            let mut r = vec![0f32; kd.len()];
            who.iter().for_each(|&k| r[k] = 1.0 / who.len() as f32);
            r
        };
        let (a, b, gone) = (
            range(&[tied, tied + 1, 40, 700]),
            range(&[tied + 1, 300, 900]),
            range(&[5, 800]),
        );
        let r = Ranges {
            seats: std::array::from_fn(|s| match s {
                1 => Some(Range::new(a.clone())),
                2 => Some(Range::new(b.clone())),
                _ => None,
            }),
            clear: Rc::new(kd.clear(&gone)),
        };
        let got = t.settle(&h, 0, &r);
        let pots = side_pots(
            &(0..4).map(|s| h.contrib(s)).collect::<Vec<_>>(),
            &[false, false, false, true],
        );
        for i in [tied, tied + 1, 0, 41, 500, 899, kd.len() - 1] {
            let mut want = 0.0;
            for (x, wx) in a.iter().enumerate().filter(|x| *x.1 > 0.0) {
                for (y, wy) in b.iter().enumerate().filter(|x| *x.1 > 0.0) {
                    let meet: f32 = kd.meet(i, x)
                        * kd.meet(i, y)
                        * gone
                            .iter()
                            .enumerate()
                            .filter(|g| *g.1 > 0.0)
                            .map(|(g, w)| w * kd.meet(i, g))
                            .sum::<f32>();
                    let key = [strong(i), strong(x), strong(y)];
                    let mut net = -(h.contrib(0) as f32);
                    for (chips, who) in &pots {
                        let best = who.iter().map(|&s| key[s]).max().unwrap();
                        if key[0] == best {
                            net += *chips as f32
                                / who.iter().filter(|&&s| key[s] == best).count() as f32;
                        }
                    }
                    want += wx * wy * meet * net;
                }
            }
            assert!(
                (got[i] - want).abs() < 1e-2,
                "kind {i}: {} for {want}",
                got[i]
            );
        }
    }

    /// What one pass adds still counts after a hundred million of them.
    #[test]
    fn late_passes_still_count() {
        let t = TableTrainer::new(TableSpec {
            draws: 1,
            ..TableSpec::whole_hand(2, 45, 1)
        })
        .unwrap();
        let view = View::of(&t.start, &t.spec).unwrap();
        let mut rows = HashMap::new();
        // Linear weights: the sum of all passes before, were each to add 1.
        let passes = 1e8f64;
        rows.insert(
            view,
            Row {
                sums: vec![passes * passes / 2.0],
                ..Row::default()
            },
        );
        for _ in 0..1000 {
            add(
                &mut rows,
                Update {
                    view,
                    to: To::Sums,
                    add: vec![0.001],
                },
                passes as f32,
            );
        }
        let grown = rows[&view].sums[0] - passes * passes / 2.0;
        assert!(
            (grown / (1000.0 * passes * 0.001) - 1.0).abs() < 1e-3,
            "{grown}"
        );
    }

    #[test]
    fn the_answer_does_not_depend_on_threads() {
        let run = |threads| {
            let mut t = TableTrainer::new(TableSpec {
                draws: 1,
                ..TableSpec::whole_hand(3, 200, 5)
            })
            .unwrap();
            t.train(8, threads);
            let mut rows: Vec<_> = t
                .rows
                .iter()
                .map(|(v, r)| (format!("{v:?}"), r.regrets.clone(), r.sums.clone()))
                .collect();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            rows
        };
        assert!(run(1) == run(3));
    }

    /// A grouped table keeps two-way pots apart by who is in them, and three-way pots by nobody's seat.
    #[test]
    fn a_grouped_table_knows_who_is_in_a_pot_for_two() {
        let spec = TableSpec::deep(6);
        // Everyone folds but these, who call or check and draw one card each.
        let view = |stay: &[usize]| {
            let mut h = Hand::start(spec.setup.clone()).unwrap();
            while h.street() == Street::PreDraw {
                let s = h.actor().unwrap();
                let l = h.legal_bets();
                let a = match h.phase() {
                    Phase::Drawing => Act::Draw(1),
                    _ if l.contains(&BetAction::Check) => Act::Bet(BetAction::Check),
                    _ => Act::Bet(if stay.contains(&s) {
                        BetAction::Call
                    } else {
                        BetAction::Fold
                    }),
                };
                h = after(&h, a);
            }
            View::of(&h, &spec).unwrap()
        };
        let (button, cutoff) = (view(&[0, 2]), view(&[5, 2]));
        assert_eq!(button.pot, cutoff.pot);
        assert_ne!(button, cutoff);
        assert_eq!(view(&[0, 3, 2]), view(&[5, 3, 2]));
        assert_eq!(button, View::from_bytes(&button.to_bytes()));
    }

    /// The bytes of the views of many lines at every table size. If this fails, files of earlier trainings would be read
    /// wrongly: raise `VIEW_RULES`, and keep a way to read the old ones.
    #[test]
    fn views_are_made_as_they_always_were() {
        let mut sum = 0u64;
        for players in 2..=6 {
            let spec = TableSpec::kept(players);
            let mut rng = Rng::new(players as u64);
            for _ in 0..400 {
                let mut h = Hand::start(spec.setup.clone()).unwrap();
                while let Some(v) = View::of(&h, &spec) {
                    sum = sum.rotate_left(5) ^ super::super::blueprint::checksum(&v.to_bytes());
                    assert_eq!(View::from_bytes(&v.to_bytes()), v);
                    let b = bets(&h, &spec);
                    // Folds are rarer than the rest, so that crowds get to the end too.
                    let a = if b.is_empty() {
                        Act::Draw(rng.below(4) as u8)
                    } else {
                        Act::Bet(
                            b[if b.len() > 1 && rng.below(5) > 0 {
                                1 + rng.below(b.len() - 1)
                            } else {
                                0
                            }],
                        )
                    };
                    h = after(&h, a);
                }
            }
        }
        assert_eq!(sum, 2710232872248152650);
    }

    #[test]
    fn lines_that_cost_or_leave_different_chips_are_kept_apart() {
        let at = |spec: &TableSpec, line: &[BetAction]| {
            let h = line
                .iter()
                .fold(Hand::start(spec.setup.clone()).unwrap(), |h, &b| {
                    after(&h, Act::Bet(b))
                });
            View::of(&h, spec).unwrap()
        };
        use BetAction::{Call, Fold, Raise};
        // The big blind facing a raise, and facing a raise of a raise.
        let four = TableSpec::deep(4);
        assert_ne!(
            at(&four, &[Call, Raise, Fold]),
            at(&four, &[Raise, Raise, Fold])
        );
        // After the first draw: one bet to pay, and two, with the same last raise.
        let price = |line: &[BetAction]| {
            let mut h = Hand::start(four.setup.clone()).unwrap();
            while h.street() == Street::PreDraw {
                let a = match h.phase() {
                    Phase::Drawing => Act::Draw(1),
                    _ if h.legal_bets().contains(&BetAction::Check) => Act::Bet(BetAction::Check),
                    _ => Act::Bet(Call),
                };
                h = after(&h, a);
            }
            View::of(&line.iter().fold(h, |h, &b| after(&h, Act::Bet(b))), &four).unwrap()
        };
        use BetAction::{Bet, Check};
        assert_ne!(
            price(&[Bet, Call, Raise, Fold]),
            price(&[Check, Bet, Raise, Fold])
        );
        // Chips of a player who folded this round are in the pot.
        assert_eq!(at(&TableSpec::whole_hand(3, 400, 1), &[Raise, Fold]).pot, 5);
        // Short stacks show; deep ones do not.
        let stacks = |chips: u32, more: u32| {
            let mut spec = TableSpec::whole_hand(3, 400, 1);
            spec.setup.stacks = vec![chips, chips, chips + more];
            at(&spec, &[Call])
        };
        assert_ne!(stacks(100, 0), stacks(100, 30));
        assert_eq!(stacks(400, 0), stacks(400, 30));
    }

    /// Two players: against the heads-up trainer after as many passes.
    #[test]
    #[ignore = "a minute or more"]
    fn two_players_play_like_the_heads_up_trainer() {
        let (draws, passes) = (set("DRAWS", 1u8), set("PASSES", 2000u64));
        let spec = TableSpec {
            draws,
            ..TableSpec::whole_hand(2, 200, 1)
        };
        let at = Instant::now();
        let mut t = TableTrainer::new(spec.clone()).unwrap();
        eprintln!("kinds {:?}", at.elapsed());
        let at = Instant::now();
        t.train(passes, threads());
        eprintln!(
            "table {passes} passes {:?}, {} views",
            at.elapsed(),
            t.views()
        );
        let at = Instant::now();
        let old = Blueprint::train(
            Method::Ranges,
            SamplerSpec {
                draws,
                ..SamplerSpec::long_training(200, 1)
            },
            passes,
            threads(),
            |_| (),
        )
        .unwrap();
        eprintln!("heads-up {:?}", at.elapsed());
        let new = t.strategy();
        eprintln!(
            "new over old, by seat: {:?}",
            gains(&spec, &[&new, &new], &old, set("HANDS", 200_000))
        );
        eprintln!(
            "old over new, by seat: {:?}",
            gains(&spec, &[&old, &old], &new, set("HANDS", 200_000))
        );
    }

    /// How much a player who knows the others' strategy wins over it, in each seat.
    #[test]
    #[ignore = "minutes"]
    fn what_a_responder_wins() {
        let (players, draws) = (set("PLAYERS", 3usize), set("DRAWS", 1u8));
        let pots = detail(&set("LOOK", "0,1".to_string()));
        let spec = TableSpec {
            draws,
            two_way: pots,
            multiway: pots,
            ..TableSpec::whole_hand(players, 200, 1)
        };
        let mut t = TableTrainer::new(spec.clone()).unwrap();
        let passes = set("PASSES", 1000u64);
        let at = Instant::now();
        t.train(passes, threads());
        eprintln!(
            "{players} players {draws} draws {pots:?}: {passes} passes {:?}, {} views",
            at.elapsed(),
            t.views()
        );
        let s = Arc::new(t.strategy());
        let made: Vec<TableStrategy> = (0..players)
            .map(|p| {
                let mut r = TableTrainer::responder(s.clone(), p, 9).unwrap();
                r.train(passes, threads());
                r.strategy()
            })
            .collect();
        let made: Vec<&dyn Player> = made.iter().map(|x| x as &dyn Player).collect();
        eprintln!(
            "responder wins {:?}",
            gains(&spec, &made, &*s, set("HANDS", 200_000))
        );
    }

    /// Decisions of a whole hand for each table size and way of looking, and the memory their rows take.
    #[test]
    #[ignore = "a minute"]
    fn how_many_views() {
        for players in set("FROM", 2)..=set("TO", 4usize) {
            for (two, three, max_bets, stack) in [
                ("50,1", "50,0", 4, 400),
                ("25,1", "50,0", 4, 400),
                ("0,1", "50,0", 4, 400),
                ("25,1", "50,1", 4, 400),
                ("25,1", "50,0", 5, 400),
                ("0,1", "0,1", 4, 200),
                ("0,1", "0,1", 8, 200),
                ("0,1", "0,1", 8, 400),
            ] {
                if (stack == 200 || max_bets == 8) != (players == 2) {
                    continue;
                }
                let crowd = if players > 3 {
                    Crowd::Grouped
                } else {
                    Crowd::Exact
                };
                let spec = TableSpec {
                    crowd,
                    two_way: detail(two),
                    multiway: detail(three),
                    max_bets,
                    ..TableSpec::whole_hand(players, stack, 1)
                };
                let (mut seen, mut actions, mut live) = (std::collections::HashSet::new(), 0, 0);
                let mut left = vec![Hand::start(spec.setup.clone()).unwrap()];
                while let Some(h) = left.pop() {
                    let Some(view) = View::of(&h, &spec).filter(|_| seen.len() < 1_500_000) else {
                        continue;
                    };
                    if !seen.insert(view) {
                        continue;
                    }
                    live += view.seats.iter().filter(|s| **s != Seen::Gone).count();
                    if view.draw {
                        actions += 2;
                        left.extend((0..=spec.max_draw).map(|c| after(&h, Act::Draw(c))));
                    } else {
                        let b = bets(&h, &spec);
                        actions += b.len();
                        left.extend(b.into_iter().map(|b| after(&h, Act::Bet(b))));
                    }
                }
                let mut by = std::collections::BTreeMap::new();
                seen.iter().for_each(|v| {
                    *by.entry((
                        3 - v.left,
                        v.draw,
                        v.seats.iter().filter(|s| **s != Seen::Gone).count(),
                    ))
                    .or_insert(0) += 1
                });
                if set("SPLIT", 0) > 0 {
                    eprintln!("  (street, drawing, players in): views {by:?}");
                }
                let bytes = 1145 * (8 * actions + 2 * live);
                eprintln!("{players}-max, two-way {two}, multiway {three}, {max_bets} bets, {stack} chips: {} views, {:.1} GB", seen.len(), bytes as f64 / 1e9);
            }
        }
    }

    /// The same count for the hands that are kept, by stack.
    #[test]
    #[ignore = "minutes"]
    fn how_many_views_by_stack() {
        let players = set("PLAYERS", 2usize);
        for stack in set("STACKS", "5 8 12 20 60".to_string())
            .split(' ')
            .map(|x| x.parse().unwrap())
        {
            let spec = TableSpec::kept_with(players, stack);
            let (mut seen, mut floats) = (std::collections::HashSet::new(), 0);
            let mut left = vec![Hand::start(spec.setup.clone()).unwrap()];
            while let Some(h) = left.pop() {
                let Some(view) = View::of(&h, &spec) else {
                    continue;
                };
                if !seen.insert(view) {
                    continue;
                }
                let b = bets(&h, &spec);
                floats += if view.draw { 2 } else { b.len() };
                if view.draw {
                    left.extend((0..=spec.max_draw).map(|c| after(&h, Act::Draw(c))))
                } else {
                    left.extend(b.into_iter().map(|b| after(&h, Act::Bet(b))))
                }
            }
            eprintln!(
                "{players}-max, {stack} big blinds: {} views, {:.1} GB",
                seen.len(),
                1145.0 * (8 * floats + 2 * players * seen.len()) as f64 / 1e9
            );
        }
    }

    /// Two ways of looking at a table, each trained for SECS: what one player of the first wins over a table of the
    /// second, and the other way round. A and B: what is remembered of two-way pots; of
    /// larger ones; 1 for a grouped crowd.
    #[test]
    #[ignore = "minutes"]
    fn views_head_to_head() {
        let (players, draws, secs) = (
            set("PLAYERS", 3usize),
            set("DRAWS", 1u8),
            set("SECS", 30.0f64),
        );
        let make = |name: &str, or: &str| {
            let text = set(name, or.to_string());
            let x: Vec<&str> = text.split(';').collect();
            let crowd = if x[2] == "1" {
                Crowd::Grouped
            } else {
                Crowd::Exact
            };
            let spec = TableSpec {
                draws,
                two_way: detail(x[0]),
                multiway: detail(x[1]),
                crowd,
                ..TableSpec::whole_hand(players, set("STACK", 400), 1)
            };
            let mut t = TableTrainer::new(spec.clone()).unwrap();
            let at = Instant::now();
            while at.elapsed().as_secs_f64() < secs {
                t.train(4, threads());
            }
            eprintln!("{name} {text}: {} passes, {} views", t.passes(), t.views());
            (spec, t.strategy())
        };
        let ((spec, a), (_, b)) = (make("A", "0,1;0,1;0"), make("B", "50,1;50,1;0"));
        let hands = set("HANDS", 200_000);
        eprintln!(
            "A among B {:.3?}",
            gains(&spec, &vec![&a as &dyn Player; players], &b, hands)
        );
        eprintln!(
            "B among A {:.3?}",
            gains(&spec, &vec![&b as &dyn Player; players], &a, hands)
        );
    }
}
