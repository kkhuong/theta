//! Discounted CFR (Brown & Sandholm 2019, alpha 1.5, beta 0, gamma 2) over the whole tree with
//! vectors over each player's hands, alternating updates, rayon over chance cards and actions.
//!
//! Multiplayer CFR has no Nash guarantee; what is measured is each player's best-response gain
//! against the others' average strategies (`exploitability`), computed exactly.

use theta_runtime::error::Error;
use crate::lock_error::LockError;
use theta_runtime::err;
use theta_runtime::choice::{self, Choice};
use crate::cards::Card;
use crate::multiway::payoff::PayoffModel;
use crate::multiway::showdown::{FEW_DEALS, FEW_HANDS, combo_cards_table, Kind, Route, Terminal};
use super::scratch::Buf;
use crate::arena::{Arena, NodeArena, Row};
use crate::multiway::tree::{build, ActionNode, Built, EndKey, Node, Packed, TerminalNode, TreeConfig, MAX_PLAYERS};
use crate::twins::TwinTable;
use super::kept;
use super::river::{price_all_in, Purpose};
use super::runouts::{self, Runouts, Suits};
use theta_runtime::gains::{Gains, Rule};
use rayon::prelude::*;

pub struct River {
    /// Each player's hands sorted by strength.
    pub order: Vec<Vec<u32>>,
    pub board: u64,
    pub strength: Vec<u16>,
    pub n_strength: usize,
}

pub struct Ctx {
    pub n: usize,
    pub cfg: TreeConfig,
    pub hands: Vec<Vec<u16>>,
    pub init: Vec<Vec<f32>>,
    /// `[player][card]` -> hands holding the card.
    pub card_hands: Vec<Vec<Vec<u32>>>,
    pub rivers: Vec<River>,
    /// Net values: `PayoffModel::baseline` taken off.
    pub payoffs: Vec<Vec<f32>>,
    /// Per player, what turns a net value into the one reported (`PayoffModel::add_back`). Every function of `Game`
    /// that returns an EV has added it; the f32 values inside (`root_values`, the GPU's rows) are net.
    pub add_back: Vec<f64>,
    pub folded: Vec<Vec<bool>>,
    pub board_mask: u64,
    pub kind: Kind,
    /// 1 / number of cards that can come (52 - board - 2N), per street being dealt.
    pub zero_strength: Vec<u16>,
    /// Hands in their own order (all strengths 0 at a fold).
    pub natural: Vec<Vec<u32>>,
    /// `[player][swap][hand]` -> the hand with the suits swapped (u32::MAX if it can't be dealt); empty
    /// for swaps the ranges don't allow.
    pub perm: Vec<Vec<Vec<u32>>>,
    /// The suit changes the game allows, and on which boards an all-in before the river ends, by the board it waits on.
    pub suits: Suits,
    pub runouts: std::collections::HashMap<u64, Runouts>,
    /// What is kept of those all-ins between rounds, by the same board: counted when the game is built, not when a walk first asks. The counting is shared
    /// out to threads, and a thread that waits for it in a walk could be given another part of the walk, which waits for it too.
    pub(super) kept: std::collections::HashMap<u64, kept::KeptAllIns>,
    /// What a player loses by folding is settled there (`payoff::folds_are_settled`).
    pub folds_settled: bool,
    /// Bunching weights (`Game::set_bunching`); `None` = folded cards random.
    pub bunching: Option<std::sync::Arc<crate::multiway::bunching::Weights>>,
    /// `[pay * n + traverser]`: the kernel of every terminal with that payoff table, for `routes_kind`
    /// (`Terminal::route`, worked out once here instead of at every evaluation).
    pub routes: Vec<Route>,
    pub routes_kind: Kind,
    /// Left-out cards the measuring walks valued on their own so far (`Game::left_out_walks`).
    pub(super) apart: std::sync::atomic::AtomicU64,
    /// Set while a walk runs whose game is thrown away if it is asked to stop ([`Game::iterate_or_give_up`]).
    give_up: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl Ctx {
    pub(super) fn given_up(&self) -> bool {
        self.give_up.as_ref().is_some_and(|stop| stop.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Every (payoff table, traverser)'s kernel under `kind` (`Ctx::routes`).
    pub fn plan_routes(&mut self, kind: Kind) {
        let n = self.n;
        let refs: Vec<&[f32]> = self.init.iter().map(|v| v.as_slice()).collect();
        let mut routes = Vec::with_capacity(self.payoffs.len() * n);
        for (table, folded) in self.payoffs.iter().zip(&self.folded) {
            for trav in 0..n {
                let t = Terminal {
                    trav,
                    hands: &self.hands,
                    strength: &self.zero_strength,
                    n_strength: 1,
                    reach: &refs,
                    table,
                    folded,
                    board: self.board_mask,
                    order: None,
                };
                routes.push(t.route(kind));
            }
        }
        self.routes = routes;
        self.routes_kind = kind;
    }

    /// Terminal `t` for `trav` with these reaches.
    pub(super) fn terminal<'a>(&'a self, t: &crate::multiway::tree::TerminalNode, trav: usize, reach: &'a [&'a [f32]], board: u64) -> Terminal<'a> {
        let (strength, n_strength, order) = if t.river == u32::MAX {
            (&self.zero_strength[..], 1, Some(&self.natural[..]))
        } else {
            let r = &self.rivers[t.river as usize];
            (&r.strength[..], r.n_strength, Some(&r.order[..]))
        };
        Terminal {
            trav,
            hands: &self.hands,
            strength,
            n_strength,
            reach,
            table: &self.payoffs[t.pay as usize],
            folded: &self.folded[t.pay as usize],
            board,
            order,
        }
    }

    /// 0 in `row`, a number for each of player `p`'s hands, where the hand holds `card`.
    pub(super) fn take_out(&self, p: usize, card: Card, row: &mut [f32]) {
        self.card_hands[p][card as usize].iter().for_each(|&h| row[h as usize] = 0.0);
    }

    /// What is kept of the all-ins that wait on `board`, if anything is. Bunching weights differ from board to board: then nothing.
    pub(super) fn kept_on(&self, board: u64) -> Option<&kept::KeptAllIns> {
        if self.bunching.is_some() || self.kind != Kind::Fast { None } else { self.kept.get(&board) }
    }

    /// The end where a walk for `trav` stops: an end of the hand, or where `trav` has folded and nothing that comes can change what that costs (then an
    /// end like any other below, with no showdown). Bunching weights differ from board to board, so with them it is not settled.
    pub(super) fn end_for(&self, node: &Node, trav: usize) -> Option<TerminalNode> {
        match node {
            Node::Terminal(t) => Some(*t),
            _ if self.folds_settled && self.bunching.is_none() && node.has_folded(trav) => Some(TerminalNode { pay: node.first_pay(), river: u32::MAX, active: 0 }),
            _ => None,
        }
    }

    /// `t`'s kernel for `trav`.
    pub(super) fn terminal_route(&self, t: &crate::multiway::tree::TerminalNode, trav: usize, reach: &[&[f32]], board: u64) -> Route {
        self.route(t.pay as usize, trav, &self.terminal(t, trav, reach, board))
    }

    /// The kernel of a terminal with payoff table `pay` for `trav` (planned, else worked out now).
    fn route(&self, pay: usize, trav: usize, term: &Terminal) -> Route {
        if self.routes_kind == self.kind && self.routes.len() == self.payoffs.len() * self.n {
            self.routes[pay * self.n + trav]
        } else {
            term.route(self.kind)
        }
    }
}

/// How a game is to be built.
#[derive(Clone, Copy, Debug)]
pub struct Build {
    pub evaluator: Kind,
    /// The folded players' cards will be counted ([`Game::set_bunching`]): then no all-ins are kept, and no walk stops at a fold.
    pub bunching: bool,
    /// Bytes; a game that needs more is refused.
    pub max_memory: usize,
    /// Some(true) 16-bit regrets and strategy sums, Some(false) f32, None f32 unless only the 16-bit state fits.
    pub compress: Option<bool>,
}

impl Build {
    pub fn without_bunching(evaluator: Kind, max_memory: usize, compress: Option<bool>) -> Build {
        Build { evaluator, bunching: false, max_memory, compress }
    }
}

/// Size and cost of a solve, known before allocating it: of the game that [`Game::build`] makes from the same arguments.
#[derive(Clone, Debug)]
pub struct Estimate {
    pub action_nodes: usize,
    pub terminals: usize,
    pub rivers: usize,
    /// Bytes of solver state: regrets + strategy sums, tree skeleton, payoff tables, river tables, kept all-ins (`kept.rs`).
    pub bytes: usize,
    /// The same with 16-bit regrets and strategy sums.
    pub bytes_packed: usize,
    /// Whether it is built with those.
    pub packed: bool,
    /// Whether what it needs ([`Self::needed_bytes`]) is there.
    pub fits: bool,
    /// Bytes of kept all-ins there was no memory for: the answer is the same, the solve slower.
    pub not_kept_bytes: usize,
    pub(super) keep: kept::Plan,
    /// Work units per iteration (see `UNIT_SECONDS`).
    pub work: f64,
    pub cpu_seconds_per_iteration: f64,
}

impl Estimate {
    /// The bytes of the game as it is built.
    pub fn needed_bytes(&self) -> usize {
        if self.packed {
            self.bytes_packed
        } else {
            self.bytes
        }
    }
}

/// CPU seconds per work unit (one card step of the fast showdown for one hand, ~15 flops), calibrated
/// on an M3 Pro. 7.5e-9 on the kernels before 2026-12-16 (river_srp3: 0.112 s CPU per iteration;
/// results/multiway_2026-12-14.md); recalibrated after the new 3-way kernels against measured solves of the
/// eight standard 3- and 4-way spots (refactor phase 6, results/refactor_phase6_small_2026-12-17/estimate3).
pub const UNIT_SECONDS: f64 = 2.9e-9;

/// The prices of this file are set against iterations as they come in a solve, where hands drop out and ends share sweeps:
/// results/multiway_walk_2027-01-01, "The estimate before a solve".
///
/// An end with three players in under ICM and bounties (`showdown::semi`), in parts of the 2026-12-14 model.
const SEMI_SCALE: f64 = 0.3;

/// `showdown::fast` (chip EV, 2 or 3 players), for each card and hand.
const CHIPS: f64 = 0.38;
/// An end where the traverser's payoff is one number, in parts of a showdown.
const FOLD: f64 = 0.4;

/// A kept all-in, work units per set of hands (`kept.rs`): 0.4 billionths of a second on the Xeon of results/multiway_walk_2027-01-01, where a unit
/// takes about 4.
const KEPT_SET: f64 = 0.1;

/// A 4-player end (`showdown/four.rs`), work units for each hand of all players: where the traverser can win by his hand, and where his payoff is one
/// number. These and the ones below are set against 24 spots, where the estimate is 0.6 to 1.6 times the measured time (results/four_way_2027-01-01,
/// "The estimate").
const FOUR_SHOWDOWN: f64 = 40.0;
const FOUR_FLAT: f64 = 10.0;
/// The part of those two that is left where an opponent has few hands (`showdown::FEW_HANDS`), and what each of them adds to it.
const FOUR_FEW: f64 = 0.16;
const FOUR_FEW_MORE: f64 = 0.0095;
/// What the order of the opponents' hands adds under ICM and bounties (`showdown/ordered.rs`): for each pair of a hand of the traverser and an
/// opponent's, and for each opponents' hand up to `FOUR_GATHERING` of them (the table of gathered pairs: few hands touch little of it).
const FOUR_PAIR: f64 = 1.8;
const FOUR_GATHER: f64 = 12.0;
const FOUR_GATHERING: f64 = 100.0;
/// Gone through deal by deal instead, where there are few (`showdown::FEW_DEALS`): for each deal.
const FOUR_DEAL: f64 = 2.3;

/// A hand beside which the others' hands weigh less than this has no EV: its values are f32, which hold nothing under 1e-38, and lose digits near it.
const LEAST_DEALT: f32 = 1e-32;

/// The suit swaps allowed by `cfg.iso_swaps` under which every range is invariant.
pub fn range_swaps(cfg: &TreeConfig, ranges: &[Vec<f32>]) -> [bool; 6] {
    let cc = combo_cards_table();
    let ct = crate::multiway::showdown::combo_table();
    std::array::from_fn(|sw| {
        cfg.iso_swaps[sw]
            && ranges.iter().all(|r| {
                (0..1326).all(|c| {
                    let (a, b) = cc[c];
                    let d = ct[crate::multiway::tree::swap_card(a, sw) as usize][crate::multiway::tree::swap_card(b, sw) as usize] as usize;
                    r[c] == r[d]
                })
            })
    })
}

/// The board as bits, and per player the hands that can be held and their weights, with the tree.
type Prepared = (u64, Vec<Vec<u16>>, Vec<Vec<f32>>, Built);

fn prepare(cfg: &TreeConfig, ranges: &[Vec<f32>]) -> Result<Prepared, Error> {
    let n = cfg.players();
    if ranges.len() != n {
        return Err("one range per player".into());
    }
    let mut board_mask = 0u64;
    for &c in &cfg.board {
        if board_mask >> c & 1 != 0 {
            return Err(theta_runtime::fault::said::board("A card is on the board twice.").error("a card appears twice on the board"));
        }
        board_mask |= 1 << c;
    }
    if !(3..=5).contains(&cfg.board.len()) {
        return Err(theta_runtime::fault::said::board("The board needs 3 to 5 cards.").error("the board needs 3 to 5 cards"));
    }
    let cc = combo_cards_table();
    let mut hands = vec![];
    let mut init = vec![];
    for r in ranges {
        let mut h = vec![];
        let mut w = vec![];
        for (c, &x) in r.iter().enumerate() {
            let (a, b) = cc[c];
            if x > 0.0 && board_mask >> a & 1 == 0 && board_mask >> b & 1 == 0 {
                h.push(c as u16);
                w.push(x);
            }
        }
        hands.push(h);
        init.push(w);
    }
    // At least one deal without shared cards (else every value is 0 / 0 and MCCFR finds no deal to sample).
    let names: Vec<String> = (0..n).map(|p| format!("player {p}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let weights: Vec<&[f32]> = ranges.iter().map(Vec::as_slice).collect();
    crate::deals::check(&names, &weights, &cfg.board, None)?;
    let mut cfg = cfg.clone();
    cfg.iso_swaps = range_swaps(&cfg, ranges);
    let built = build(&cfg, 50_000_000)?;
    Ok((board_mask, hands, init, built))
}

/// What [`Game::build`] would make from these arguments, without allocating the solver state (the tree skeleton is built).
pub fn estimate(cfg: &TreeConfig, ranges: &[Vec<f32>], payoff: &PayoffModel, how: &Build) -> Result<Estimate, Error> {
    let (board, hands, _, built) = prepare(cfg, ranges)?;
    Ok(estimate_built(&built, &hands, payoff, board, how))
}

/// The one place that decides how a game is stored: short of memory it first goes without the kept all-ins, then takes fewer bits.
fn estimate_built(built: &Built, hands: &[Vec<u16>], payoff: &PayoffModel, board: u64, how: &Build) -> Estimate {
    let &Build { evaluator, bunching, max_memory, compress } = how;
    let counts: Vec<usize> = hands.iter().map(Vec::len).collect();
    let (rows, rest) = sizes(built, &counts);
    let plan = match evaluator {
        Kind::Fast if !bunching => {
            let ends: Vec<_> = built.ends.iter().map(|end| payoff.without_uncalled(end)).collect();
            kept::Plan::of(&built.root, board, &ends, &counts)
        }
        // (Bunching gives each board a weight of its own, and the other evaluators are what the quick one is checked against: nothing is kept.)
        _ => kept::Plan::default(),
    };
    let wanted = rest + plan.bytes + if compress == Some(true) { rows / 2 } else { rows };
    let (keep, not_kept_bytes) = if wanted <= max_memory { (plan, 0) } else { (kept::Plan::default(), plan.bytes) };
    let (bytes, bytes_packed) = (rows + rest + keep.bytes, rows / 2 + rest + keep.bytes);
    let packed = compress.unwrap_or(bytes > max_memory && bytes_packed <= max_memory);
    let payoffs = if !payoff.value.chip_ev() {
        Payoffs::Prizes
    } else if bunching {
        Payoffs::ChipsWithBunching
    } else {
        Payoffs::Chips
    };
    let work = work(built, &counts, payoffs, board, &keep);
    Estimate {
        action_nodes: built.action_nodes,
        terminals: built.terminals,
        rivers: built.rivers.len(),
        bytes,
        bytes_packed,
        packed,
        fits: if packed { bytes_packed } else { bytes } <= max_memory,
        not_kept_bytes,
        keep,
        work,
        cpu_seconds_per_iteration: work * UNIT_SECONDS,
    }
}

/// The bytes of a game's regrets and strategy sums in f32, and of everything else but the kept all-ins. `hands`: how many each player has.
fn sizes(built: &Built, hands: &[usize]) -> (usize, usize) {
    fn of_tree(node: &Node, hands: &[usize], rows: &mut usize, skeleton: &mut usize) {
        *skeleton += match node {
            Node::Action(a) => {
                *rows += 8 * a.actions.len() * hands[a.player];
                std::mem::size_of::<ActionNode>() + std::mem::size_of::<Node>() + a.actions.len() * 16
            }
            Node::Chance(c) => 64 + c.children.len() * std::mem::size_of::<Node>(),
            Node::Terminal(_) => std::mem::size_of::<Node>(),
        };
        node.children().iter().for_each(|child| of_tree(child, hands, rows, skeleton));
    }
    let (mut rows, mut skeleton) = (0, 0);
    of_tree(&built.root, hands, &mut rows, &mut skeleton);
    let n = hands.len();
    let tables = built.ends.len() * crate::multiway::payoff::codes(n) * n * 4;
    let rivers = built.rivers.len() * (1326 * 2 + 64);
    (rows, skeleton + tables + rivers)
}

/// How often an iteration prices a showdown of the tree.
#[derive(Clone, Copy)]
enum Priced {
    Once,
    /// Below an all-in before the river: once for all `orders` of the cards (`runouts.rs`).
    OnceForOrders(u32),
    /// Below a kept all-in (`kept.rs`).
    Never,
}

/// What the price of an end depends on beside the hands.
#[derive(Clone, Copy, PartialEq)]
enum Payoffs {
    Chips,
    /// A fold is not settled where it is made (`Ctx::end_for`).
    ChipsWithBunching,
    Prizes,
}

/// The work units of an iteration.
fn work(built: &Built, hands: &[usize], payoffs: Payoffs, board: u64, keep: &kept::Plan) -> f64 {
    let hands: Vec<f64> = hands.iter().map(|&h| h as f64).collect();
    let counting = WorkCount { ends: &built.ends, sets: hands.iter().product(), all_hands: hands.iter().sum(), hands, payoffs, keep };
    counting.below(&built.root, board, Priced::Once, &[])
}

struct WorkCount<'a> {
    ends: &'a [EndKey],
    hands: Vec<f64>,
    all_hands: f64,
    /// Sets of one hand of every player.
    sets: f64,
    payoffs: Payoffs,
    keep: &'a kept::Plan,
}

impl WorkCount<'_> {
    /// Of `node` and everything below it. `settled`: the players whose walk stopped above (`Ctx::end_for`).
    fn below(&self, node: &Node, board: u64, priced: Priced, settled: &[usize]) -> f64 {
        let n = self.hands.len();
        let has_folded = |p: usize| match node {
            Node::Terminal(t) => self.ends[t.pay as usize].folded[p],
            _ => node.has_folded(p),
        };
        let now_settled: Vec<usize> = (0..n).filter(|&p| self.payoffs == Payoffs::Chips && has_folded(p)).collect();
        let walks = (n - now_settled.len()) as f64;
        let folds: f64 = now_settled.iter().filter(|p| !settled.contains(p)).map(|&p| self.price_of_fold(p)).sum();
        let (priced, kept) = match (priced, runouts::all_in_payoff(node)) {
            (Priced::Once, Some(_)) if self.keep.has(board) => (Priced::Never, walks * self.sets * KEPT_SET),
            (Priced::Once, Some(_)) => (Priced::OnceForOrders(5 - board.count_ones()), 0.0),
            _ => (priced, 0.0),
        };
        let here = match node {
            Node::Action(a) => {
                let actions = a.actions.len() as f64;
                walks * actions * (0.2 * self.hands[a.player] + 0.05 * self.all_hands)
            }
            Node::Chance(c) => walks * 0.05 * self.all_hands * c.children.len() as f64,
            Node::Terminal(t) => {
                let price: f64 = (0..n).filter(|p| !now_settled.contains(p)).map(|p| self.price(t, p)).sum();
                match priced {
                    Priced::Once => price,
                    Priced::OnceForOrders(orders) => price / orders as f64,
                    Priced::Never => 0.0,
                }
            }
        };
        let below = |child: &Node, board: u64| self.below(child, board, priced, &now_settled);
        let rest: f64 = match node {
            Node::Chance(c) => c.children.iter().zip(c.cards.iter()).map(|(child, &card)| below(child, board | 1 << card)).sum(),
            _ => node.children().iter().map(|child| below(child, board)).sum(),
        };
        folds + kept + here + rest
    }

    fn price_of_chips(&self, trav: usize) -> f64 {
        CHIPS * (self.hands[trav] * 52.0 + (self.all_hands - self.hands[trav]) * 3.0)
    }

    /// An end where `trav`'s payoff is one number.
    fn price_of_fold(&self, trav: usize) -> f64 {
        if self.hands.len() == 4 { self.price_of_sweeps(trav, FOUR_FLAT) } else { FOLD * self.price_of_chips(trav) }
    }

    /// Four players: the count that asks only whether each opponent's hand is weaker, equal or stronger.
    fn price_of_sweeps(&self, trav: usize, a_hand: f64) -> f64 {
        let fewest = (0..4).filter(|&p| p != trav).map(|p| self.hands[p]).fold(f64::MAX, f64::min);
        let part = if fewest <= FEW_HANDS as f64 { FOUR_FEW + FOUR_FEW_MORE * fewest } else { 1.0 };
        self.all_hands * a_hand * part
    }

    /// The end `t` for `trav`.
    fn price(&self, t: &TerminalNode, trav: usize) -> f64 {
        let (n, own) = (self.hands.len(), self.hands[trav]);
        let opponents = self.all_hands - own;
        let prizes = self.payoffs == Payoffs::Prizes;
        if n == 3 && prizes && t.active >= 3 {
            // Semi-separable path (`showdown::semi`): ~3x the fast path per hand (calibrated on turn_srp3_icm).
            SEMI_SCALE * (own * 150.0 + opponents * 6.0)
        } else if n >= 4 {
            self.price_of_four(t, trav)
        } else if t.river == u32::MAX {
            self.price_of_fold(trav)
        } else {
            self.price_of_chips(trav)
        }
    }

    /// The end `t` of four players for `trav` (`showdown.rs` says which count runs when).
    fn price_of_four(&self, t: &TerminalNode, trav: usize) -> f64 {
        let (own, opponents) = (self.hands[trav], self.all_hands - self.hands[trav]);
        let (showdown, folded) = (t.active >= 2, self.ends[t.pay as usize].folded[trav]);
        let order_counts = self.payoffs == Payoffs::Prizes && showdown && (t.active >= 3 || folded);
        if order_counts && self.sets <= FEW_DEALS as f64 {
            return self.all_hands * FOUR_FLAT + self.sets * FOUR_DEAL;
        }
        let sweeps = self.price_of_sweeps(trav, if showdown && !folded { FOUR_SHOWDOWN } else { FOUR_FLAT });
        let by_pairs = FOUR_PAIR * own * opponents + FOUR_GATHER * opponents.min(FOUR_GATHERING);
        sweeps + if order_counts { by_pairs } else { 0.0 }
    }
}

/// The default memory limit of one solve: theta's memory setting (`THETA_MEMORY_MB`, else half the
/// memory available now, [`theta_runtime::resources::default_memory_limit`]), 4 GB where unknown.
pub fn default_memory_limit() -> usize {
    theta_runtime::resources::default_memory_limit().map_or(4 << 30, |b| b as usize)
}

pub struct Game {
    pub ctx: Ctx,
    pub root: Node,
    pub iterations: u32,
    /// Where MCCFR's generator stands ([`Self::mccfr`]); its file has it, so that a solve goes on with the numbers it would have drawn. 0: nothing drawn yet.
    pub drawn: u64,
    pub algorithm: Algorithm,
    pub action_nodes: usize,
    pub terminals: usize,
    pub memory_bytes: usize,
    /// Bytes of kept all-ins (`kept.rs`) there was no memory for: the answer is the same, the solve slower.
    pub not_kept_bytes: usize,
    /// 16-bit regrets and strategy sums.
    pub packed: bool,
    /// Low-memory mode (`set_last_iterate`): no strategy sums; the answer is the last iterate.
    pub last_iterate: bool,
    /// From this iteration on, positive regrets are not discounted (None: DCFR as published; `crate::Game::set_regret_hold`).
    pub hold_from: Option<u32>,
    /// What a file says of it beside the game (`crate::Game::notes`).
    pub notes: theta_runtime::file_notes::Notes,
    /// The rake its payoffs were made with (units), for its files.
    pub rake: Option<crate::multiway::payoff::RakeRule>,
}

#[derive(Clone, Copy)]
pub(super) struct Disc {
    pub(super) pos: f32,
    pub(super) neg: f32,
    pub(super) strat: f32,
    /// CFR+: regrets floored at 0 after the update.
    pub(super) plus: bool,
    /// Predictive: keep the instantaneous regrets for the next strategy.
    pub(super) pred: bool,
    /// Multiplier of R in the predicted regrets, the prediction's fixed step, the adaptive
    /// step's cap (APCFR+), the weight of this iteration's regret in the update.
    pub(super) hat: f32,
    pub(super) pred_step: f32,
    pub(super) adaptive: Option<f32>,
    pub(super) inst: f32,
    /// Keep strategy sums (false in low-memory mode).
    pub(super) sums: bool,
}

/// Regret / averaging schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    /// Discounted CFR (alpha 1.5, beta 0, gamma 2): the HU engine's choice.
    Dcfr,
    /// `Dcfr` with the averages weighted by t^3 / t^4 in place of t^2 (off unless asked; the 2-way `CfrVariant`s of the
    /// same names, results/averaging_weight_2026-12-23).
    DcfrG3,
    DcfrG4,
    /// postflop-solver's DCFR schedule: alpha 1.5, beta 0.5, gamma 3 counted from the last power
    /// of 4 (the strategy sums restart at iterations 4, 16, 64, 256, ...), so early strategies
    /// leave the average sooner.
    DcfrPf,
    /// CFR+ (regrets floored at 0, linear averaging).
    CfrPlus,
    /// Linear CFR (regrets and average weighted by t).
    Linear,
    /// Plain CFR, uniform averaging.
    Vanilla,
    /// External-sampling Monte Carlo CFR (one sampled deal per traverser per sample; for comparison).
    Mccfr,
    /// Predictive CFR+ (Farina, Kroer & Sandholm 2021): regret matching on regrets + the last instantaneous
    /// regrets, regrets floored at 0, quadratic averaging.
    PcfrPlus,
    /// DCFR+ (Xu et al. 2024): positive regrets discounted with alpha 1.5, floored at 0, gamma 4.
    DcfrPlus,
    /// SAPCFR+ (Meng et al. 2025, arXiv 2503.12770): PCFR+ with the prediction's step 1/3.
    SapcfrPlus,
    /// APCFR+ (same paper): the prediction's step 1 / (1 + alpha) per hand, alpha adaptive, cap 5.
    ApcfrPlus,
    /// APDCFR+ (same paper, appendix C): d_t = 20 t^1.5 / (500 + t^1.5) on R in the prediction
    /// and on the new regret, adaptive step (cap 9), averaging gamma 2.5.
    ApdcfrPlus,
}

impl Algorithm {
    pub fn parse(s: &str) -> Result<Algorithm, Error> {
        Choice::read(s)
    }

    /// The word a call names it by, and a file says.
    pub fn name(self) -> &'static str {
        match self {
            Algorithm::Dcfr => "dcfr",
            Algorithm::DcfrG3 => "dcfr-g3",
            Algorithm::DcfrG4 => "dcfr-g4",
            Algorithm::DcfrPf => "dcfr-pf",
            Algorithm::CfrPlus => "cfr+",
            Algorithm::DcfrPlus => "dcfr+",
            Algorithm::PcfrPlus => "pcfr+",
            Algorithm::SapcfrPlus => "sapcfr+",
            Algorithm::ApcfrPlus => "apcfr+",
            Algorithm::ApdcfrPlus => "apdcfr+",
            Algorithm::Linear => "linear",
            Algorithm::Vanilla => "vanilla",
            Algorithm::Mccfr => "mccfr",
        }
    }

    /// Those menus, schemas and errors name; the others are research methods (as `CfrVariant::SHOWN`).
    pub const SHOWN: [Algorithm; 7] =
        [Algorithm::Dcfr, Algorithm::DcfrG3, Algorithm::DcfrG4, Algorithm::CfrPlus, Algorithm::DcfrPlus, Algorithm::Vanilla, Algorithm::Mccfr];

    /// Whether its averages are weighted by a power of t that no other's may be mixed with.
    pub fn averages_apart(self) -> bool {
        matches!(self, Algorithm::DcfrG3 | Algorithm::DcfrG4)
    }
}

impl Choice for Algorithm {
    const ALL: &'static [Algorithm] = &[
        Algorithm::Dcfr,
        Algorithm::DcfrG3,
        Algorithm::DcfrG4,
        Algorithm::DcfrPf,
        Algorithm::CfrPlus,
        Algorithm::DcfrPlus,
        Algorithm::PcfrPlus,
        Algorithm::SapcfrPlus,
        Algorithm::ApcfrPlus,
        Algorithm::ApdcfrPlus,
        Algorithm::Linear,
        Algorithm::Vanilla,
        Algorithm::Mccfr,
    ];
    const ALSO: &'static [(&'static str, Algorithm)] = &[
        ("dcfr_pf", Algorithm::DcfrPf),
        ("cfr_plus", Algorithm::CfrPlus),
        ("dcfr_plus", Algorithm::DcfrPlus),
        ("pcfr_plus", Algorithm::PcfrPlus),
        ("sapcfr_plus", Algorithm::SapcfrPlus),
        ("apcfr_plus", Algorithm::ApcfrPlus),
        ("apdcfr_plus", Algorithm::ApdcfrPlus),
    ];

    fn name(self) -> &'static str {
        Algorithm::name(self)
    }

    fn unknown(word: &str) -> Error {
        err!("unknown algorithm '{word}' ({}; research methods: {})", Self::SHOWN.map(Algorithm::name).join(", "), crate::kernel::RESEARCH_METHODS)
    }
}

impl serde::Serialize for Algorithm {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        choice::write(self, s)
    }
}

impl<'de> serde::Deserialize<'de> for Algorithm {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Algorithm, D::Error> {
        choice::take(d)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Avg,
    Best,
}

/// River hand strengths: dense ranks over the 1326 combos (bigger wins; combos touching the board 0).
pub fn river_strengths(board: &[Card]) -> (Vec<u16>, usize) {
    river_strengths_for(board, None)
}

/// Dense ranks over the combos in `used` only (others get garbage ranks; their reach is always 0).
pub fn river_strengths_for(board: &[Card], used: Option<&[bool]>) -> (Vec<u16>, usize) {
    let mut bm = 0u64;
    for &c in board {
        bm |= 1 << c;
    }
    let cc = combo_cards_table();
    let mut raw = vec![0u32; 1326];
    let mut cards = [0u8; 7];
    cards[..5].copy_from_slice(board);
    for (i, r) in raw.iter_mut().enumerate() {
        let (a, b) = cc[i];
        if bm >> a & 1 != 0 || bm >> b & 1 != 0 {
            continue;
        }
        cards[5] = a;
        cards[6] = b;
        *r = crate::eval::eval(&cards) + 1;
    }
    let mut vals: Vec<u32> = match used {
        Some(u) => raw.iter().zip(u).filter(|(_, &u)| u).map(|(&v, _)| v).collect(),
        None => raw.clone(),
    };
    vals.push(0);
    vals.sort_unstable();
    vals.dedup();
    let out = raw.iter().map(|v| match vals.binary_search(v) {
        Ok(i) => i as u16,
        Err(i) => i.min(vals.len() - 1) as u16,
    }).collect();
    (out, vals.len())
}

#[allow(dead_code)]
/// Bytes the solve state will take: two f32 per (action, hand) at every decision, plus river tables.
pub fn estimate_memory(root: &Node, hands: &[Vec<u16>], rivers: usize, nodes: usize) -> usize {
    fn rec(n: &Node, hands: &[Vec<u16>]) -> usize {
        match n {
            Node::Action(a) => {
                8 * a.actions.len() * hands[a.player].len()
                    + std::mem::size_of::<ActionNode>() + std::mem::size_of::<Node>()
                    + a.children.iter().map(|c| rec(c, hands)).sum::<usize>()
            }
            Node::Chance(c) => c.children.iter().map(|c| rec(c, hands)).sum::<usize>() + 64,
            Node::Terminal(_) => 16,
        }
    }
    rec(root, hands) + rivers * 1326 * 2 + nodes * 8
}

impl Game {
    /// `ranges[p]`: weight per combo (1326). `max_memory`: bytes, refuse above. 16-bit storage is used
    /// only when the f32 state would not fit (see `new_with`).
    pub fn new(cfg: TreeConfig, ranges: &[Vec<f32>], payoff: &PayoffModel, kind: Kind, max_memory: usize) -> Result<Game, Error> {
        Self::new_with(cfg, ranges, payoff, kind, max_memory, None)
    }

    /// [`Self::build`] without bunching.
    pub fn new_with(
        cfg: TreeConfig,
        ranges: &[Vec<f32>],
        payoff: &PayoffModel,
        kind: Kind,
        max_memory: usize,
        compress: Option<bool>,
    ) -> Result<Game, Error> {
        Self::build(cfg, ranges, payoff, &Build::without_bunching(kind, max_memory, compress))
    }

    /// The game ready for its first iteration, its memory taken; the folded players' cards still to be counted ([`Self::set_bunching`]).
    pub fn build(cfg: TreeConfig, ranges: &[Vec<f32>], payoff: &PayoffModel, how: &Build) -> Result<Game, Error> {
        let &Build { evaluator: kind, max_memory, .. } = how;
        let n = cfg.players();
        if ranges.len() != n {
            return Err("one range per player".into());
        }
        let (board_mask, hands, init, built) = prepare(&cfg, ranges)?;
        let mut cfg = cfg;
        cfg.iso_swaps = range_swaps(&cfg, ranges);
        let est = estimate_built(&built, &hands, payoff, board_mask, how);
        let (packed, mem) = (est.packed, est.needed_bytes());
        if !est.fits {
            return Err(theta_runtime::fault::said::memory(mem as f64 / 1e6, max_memory as f64 / 1e6).error(format!(
                "the solve needs about {} MB ({} MB with 16-bit storage), over the {} MB limit: fewer bet sizes, \
                 narrower ranges or a later street ({} decisions, {} terminals; est. {:.2} s CPU per iteration)",
                est.bytes >> 20,
                est.bytes_packed >> 20,
                max_memory >> 20,
                est.action_nodes,
                est.terminals,
                est.cpu_seconds_per_iteration
            )));
        }
        let cc = combo_cards_table();
        let mut root = built.root;
        alloc_tree(&mut root, &hands, packed);
        let card_hands = (0..n)
            .map(|p| {
                let mut v = vec![vec![]; 52];
                for (i, &c) in hands[p].iter().enumerate() {
                    let (a, b) = cc[c as usize];
                    v[a as usize].push(i as u32);
                    v[b as usize].push(i as u32);
                }
                v
            })
            .collect();
        let mut used = vec![false; 1326];
        for h in &hands {
            for &c in h {
                used[c as usize] = true;
            }
        }
        let rivers: Vec<River> = built
            .rivers
            .par_iter()
            .map(|b| {
                let (strength, n_strength) = river_strengths_for(b, Some(&used));
                let mut m = 0u64;
                for &c in b {
                    m |= 1 << c;
                }
                let order = hands
                    .iter()
                    .map(|h| {
                        let mut v: Vec<u32> = (0..h.len() as u32).collect();
                        v.sort_unstable_by_key(|&i| strength[h[i as usize] as usize]);
                        v
                    })
                    .collect();
                River { order, board: m, strength, n_strength }
            })
            .collect();
        let mut cache = Default::default();
        let mut payoffs = vec![];
        for key in &built.ends {
            payoffs.push(payoff.table(key, &mut cache)?);
        }
        let folds_settled = crate::multiway::payoff::folds_are_settled(&built.ends, &payoffs);
        let folded: Vec<Vec<bool>> = built.ends.iter().map(|k| k.folded.clone()).collect();
        let natural = hands.iter().map(|h| (0..h.len() as u32).collect()).collect();
        let swaps = range_swaps(&cfg, ranges);
        let ctab = crate::multiway::showdown::combo_table();
        let perm = hands
            .iter()
            .map(|h| {
                let mut index = vec![u32::MAX; 1326];
                for (i, &c) in h.iter().enumerate() {
                    index[c as usize] = i as u32;
                }
                (0..6)
                    .map(|sw| {
                        if !swaps[sw] {
                            return vec![];
                        }
                        h.iter()
                            .map(|&c| {
                                let (a, b) = cc[c as usize];
                                let d = ctab[crate::multiway::tree::swap_card(a, sw) as usize][crate::multiway::tree::swap_card(b, sw) as usize];
                                index[d as usize]
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect();
        let suits = Suits::new(&crate::tree::board_pairs(&cfg.board, &cfg.iso_swaps), &hands);
        let runouts = Runouts::of_tree(&root, board_mask, &suits, rivers.iter().map(|r| r.board));
        let kept = est.keep.count(&kept::CountedFrom { hands: &hands, rivers: &rivers, runouts: &runouts, suits: &suits, payoffs: &payoffs, folded: &folded });
        let mut game = Game {
            ctx: Ctx {
                n,
                cfg,
                hands,
                init,
                card_hands,
                rivers,
                payoffs,
                add_back: payoff.add_back(),
                folded,
                board_mask,
                kind,
                zero_strength: vec![0; 1326],
                natural,
                perm,
                suits,
                runouts,
                kept,
                folds_settled,
                bunching: None,
                routes: vec![],
                routes_kind: kind,
                apart: Default::default(),
                give_up: None,
            },
            root,
            iterations: 0,
            drawn: 0,
            algorithm: Algorithm::Dcfr,
            action_nodes: built.action_nodes,
            terminals: built.terminals,
            memory_bytes: mem,
            not_kept_bytes: est.not_kept_bytes,
            packed,
            last_iterate: false,
            hold_from: None,
            notes: Default::default(),
            rake: payoff.rake,
        };
        game.ctx.plan_routes(kind);
        game.tie_twins();
        game.verify_twins()?;
        Ok(game)
    }

    /// Whether cards were left out of the tree as mirror images of others (suit isomorphism).
    pub fn is_reduced(&self) -> bool {
        fn go(n: &Node) -> bool {
            match n {
                Node::Action(a) => a.children.iter().any(go),
                // Swaps only fall away further down: the first card dealt says whether any held.
                Node::Chance(c) => !c.iso.is_empty(),
                Node::Terminal(_) => false,
            }
        }
        go(&self.root)
    }

    /// Give every decision of a reduced tree its suit twins (`tree::Twins`): the swaps that hold there are those the
    /// chance nodes reduce by (`tree::live_pairs`). Nothing on a tree without left-out cards.
    fn tie_twins(&mut self) {
        fn go(n: &mut Node, live: [bool; 6], twins: &TwinTable) {
            match n {
                Node::Action(a) => {
                    let class = twins.class(a.player, &live);
                    a.twins = (!class.pairs.is_empty()).then(|| class.clone());
                    a.children.iter_mut().for_each(|c| go(c, live, twins));
                }
                Node::Chance(c) => {
                    let cards: Vec<Card> = c.cards.iter().copied().collect();
                    for (child, card) in c.children.iter_mut().zip(cards) {
                        let under = crate::tree::live_pairs(&[card], &live);
                        if under.contains(&true) {
                            go(child, under, twins);
                        }
                    }
                }
                Node::Terminal(_) => {}
            }
        }
        if self.is_reduced() {
            let (ctx, sym) = (&self.ctx, self.ctx.swaps());
            let twins = TwinTable::new(ctx.n, sym, ctx.cfg.board.len(), |p, k| &ctx.perm[p][k]);
            go(&mut self.root, sym, &twins);
        }
    }

    /// External-sampling MCCFR: `samples` sampled deals per player (opponents' actions and chance
    /// cards sampled, every action of the traverser explored). Single-threaded.
    /// An error when the ranges leave (almost) no deal without shared cards: no deal in a million tries.
    pub fn mccfr(&mut self, samples: usize, rng: &mut u64) -> Result<(), Error> {
        if self.ctx.bunching.is_some() {
            return Err("MCCFR does not model bunching: use a full-width algorithm (dcfr)".into());
        }
        // The sampled walk reads and writes the f32 rows themselves (theta-api refuses both before building).
        if self.packed || self.last_iterate {
            return Err("MCCFR needs f32 storage with strategy sums".into());
        }
        if self.ctx.cfg.iso_swaps.iter().any(|&x| x) {
            return Err("MCCFR needs a tree without suit isomorphism".into());
        }
        let n = self.ctx.n;
        let cc = combo_cards_table();
        let cum: Vec<Vec<f32>> = self.ctx.init.iter().map(|w| w.iter().scan(0f32, |a, &x| { *a += x; Some(*a) }).collect()).collect();
        let mut next = move || {
            *rng ^= *rng << 13;
            *rng ^= *rng >> 7;
            *rng ^= *rng << 17;
            (*rng >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..samples {
            self.iterations += 1;
            for trav in 0..n {
                // Deal: each player's hand from its range, without shared cards (rejection; never forever: ranges that
                // share their only cards have no deal).
                let mut tries = 0u32;
                let deal = loop {
                    tries += 1;
                    if tries > 1_000_000 {
                        return Err("MCCFR: no deal of the players' ranges without shared cards in a million tries (do the ranges hold only the same cards?)".into());
                    }
                    let mut used = self.ctx.board_mask;
                    let mut d = [0usize; 4];
                    let mut ok = true;
                    for p in 0..n {
                        let c = &cum[p];
                        let x = next() as f32 * c[c.len() - 1];
                        let h = c.partition_point(|&v| v <= x).min(c.len() - 1);
                        let (a, b) = cc[self.ctx.hands[p][h] as usize];
                        let m = 1u64 << a | 1u64 << b;
                        if used & m != 0 {
                            ok = false;
                            break;
                        }
                        used |= m;
                        d[p] = h;
                    }
                    if ok {
                        break (d, used);
                    }
                };
                es(&self.ctx, &mut self.root, trav, &deal.0[..n], deal.1, [1.0; 4], &mut next);
            }
        }
        Ok(())
    }

    /// Low-memory mode (experiment E3, results/experiments_2026-12-14.md): free every strategy
    /// sum (f32 or 16-bit) and stop accumulating them; every reader (`average_strategy`) then
    /// uses the current strategy, the regret match of the regrets. Not undone.
    pub fn set_last_iterate(&mut self) {
        fn go(n: &mut Node) {
            match n {
                Node::Action(a) => {
                    a.strat_sum = Row::new();
                    if let Some(p) = a.packed.as_mut() {
                        p.strat = Row::new();
                    }
                    a.children.iter_mut().for_each(go);
                }
                Node::Chance(c) => c.children.iter_mut().for_each(go),
                Node::Terminal(_) => {}
            }
        }
        go(&mut self.root);
        self.last_iterate = true;
    }

    /// [`Self::iterate`] that leaves at the next card or the next end of a hand once `stop` is set, with [`theta_runtime::interrupt::STOPPED`]. The
    /// game then holds half an iteration and is good for nothing: only for a solve that has no result to lose.
    pub fn iterate_or_give_up(&mut self, stop: &std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<(), Error> {
        self.ctx.give_up = Some(stop.clone());
        self.iterate();
        let given_up = self.ctx.given_up();
        self.ctx.give_up = None;
        if given_up { Err(theta_runtime::interrupt::STOPPED.into()) } else { Ok(()) }
    }

    /// One DCFR iteration (every player updates once).
    pub fn iterate(&mut self) {
        self.iterations += 1;
        let t = self.iterations as f32;
        // x^1.5 as x * sqrt(x): IEEE-exact on every OS (no C library `pow`), as the 2-way kernel.
        let ta = { let x = (t - 1.0).max(0.0); x * x.sqrt() };
        let lin = (t - 1.0) / t;
        let base = Disc { pos: 1.0, neg: 1.0, strat: 1.0, plus: false, pred: false, hat: 1.0, pred_step: 1.0, adaptive: None, inst: 1.0, sums: !self.last_iterate };
        let d = match self.algorithm {
            Algorithm::Dcfr => Disc { pos: ta / (ta + 1.0), neg: 0.5, strat: lin * lin, ..base },
            Algorithm::DcfrG3 => Disc { pos: ta / (ta + 1.0), neg: 0.5, strat: lin * lin * lin, ..base },
            Algorithm::DcfrG4 => Disc { pos: ta / (ta + 1.0), neg: 0.5, strat: lin * lin * lin * lin, ..base },
            Algorithm::DcfrPf => {
                // Iteration t (1-based) as postflop-solver's 0-based count c = t - 1.
                let c = self.iterations - 1;
                let base4 = if c == 0 { 0 } else { 1u32 << ((31 - c.leading_zeros()) & !1) };
                let tg = (c - base4) as f32;
                let g = tg / (tg + 1.0);
                Disc { pos: ta / (ta + 1.0), neg: 0.5, strat: g * g * g, ..base }
            }
            Algorithm::CfrPlus => Disc { strat: lin, plus: true, ..base },
            Algorithm::Linear => Disc { pos: lin, neg: lin, strat: lin, ..base },
            Algorithm::Vanilla | Algorithm::Mccfr => base,
            Algorithm::PcfrPlus => Disc { strat: lin * lin, plus: true, pred: true, ..base },
            Algorithm::DcfrPlus => Disc { pos: ta / (ta + 1.0), neg: 0.0, strat: lin * lin * lin * lin, plus: true, ..base },
            Algorithm::SapcfrPlus => Disc { strat: lin * lin, plus: true, pred: true, pred_step: 1.0 / 3.0, ..base },
            Algorithm::ApcfrPlus => Disc { strat: lin * lin, plus: true, pred: true, adaptive: Some(5.0), ..base },
            Algorithm::ApdcfrPlus => {
                let tb = t * t.sqrt();
                let dt = 20.0 * tb / (500.0 + tb);
                Disc { neg: 0.0, strat: lin * lin * lin.sqrt(), plus: true, pred: true, hat: dt, inst: dt, adaptive: Some(9.0), ..base }
            }
        };
        let hold = self.hold_from.is_some_and(|h| self.iterations >= h);
        let d = if hold { Disc { pos: d.pos.max(1.0), hat: d.hat.max(1.0), ..d } } else { d };
        let init = self.ctx.init.clone();
        let reach: Vec<&[f32]> = init.iter().map(|v| v.as_slice()).collect();
        for trav in 0..self.ctx.n {
            let mut out = vec![0f32; self.ctx.hands[trav].len()];
            cfr(&self.ctx, &mut self.root, trav, &reach, &mut out, d, self.ctx.board_mask);
        }
    }

    /// Model the bunching effect: `rho(dead)` is the folded players' weight of holding none of the
    /// cards in the mask `dead` (board and hole cards) relative to random folded hands
    /// (theta-postflop's `bunching::Bunching::rho_mask`), `folded` how many players folded.
    /// Weights every terminal by the marginal model (`crate::bunching`). Keep calling `iterate`.
    /// An error, and the game as it was, where suits are reduced and `rho` tells suit twins apart.
    pub fn set_bunching(&mut self, folded: usize, rho: &(dyn Fn(u64) -> f64 + Sync)) -> Result<(), Error> {
        if folded == 0 {
            self.ctx.bunching = None;
            return Ok(());
        }
        let w = crate::multiway::bunching::Weights::build(&self.ctx.hands, self.ctx.board_mask, folded, rho);
        self.ctx.verify_weights(&w)?;
        // (Each board has its own weight now: nothing of the kept all-ins is used.)
        self.memory_bytes -= self.ctx.kept.drain().map(|(_, all_ins)| all_ins.bytes()).sum::<usize>();
        self.ctx.bunching = Some(std::sync::Arc::new(w));
        Ok(())
    }

    /// Remove the bunching weights. (The all-ins are not kept again: the same answer, a slower solve.)
    pub fn clear_bunching(&mut self) {
        self.ctx.bunching = None;
    }

    /// Total weight of compatible starting deals and each hand's share (for normalisation).
    pub fn norm(&self, p: usize) -> Vec<f64> {
        self.compatible(p, &self.ctx.init).into_iter().map(f64::from).collect()
    }

    fn root_values(&self, p: usize, mode: Mode) -> Vec<f32> {
        let mut out = vec![0f32; self.ctx.hands[p].len()];
        values(&self.ctx, &self.root, p, &self.ctx.init, &mut out, mode, self.ctx.board_mask);
        out
    }

    fn per_deal(&self, p: usize, v: &[f32]) -> f64 {
        self.per_deal_norm(p, v, &self.norm(p))
    }

    fn per_deal_norm(&self, p: usize, v: &[f32], norm: &[f64]) -> f64 {
        let total: f64 = norm.iter().zip(&self.ctx.init[p]).map(|(x, &w)| x * w as f64).sum();
        v.iter().zip(&self.ctx.init[p]).map(|(&x, &w)| x as f64 * w as f64).sum::<f64>() / total
    }

    /// Each player's net value in `mode`, per deal.
    fn net(&self, mode: Mode) -> Vec<f64> {
        (0..self.ctx.n).map(|p| self.per_deal(p, &self.root_values(p, mode))).collect()
    }

    /// Net values per player as they are reported (`Ctx::add_back`).
    pub fn reported(&self, net: Vec<f64>) -> Vec<f64> {
        net.iter().zip(&self.ctx.add_back).map(|(v, b)| v + b).collect()
    }

    /// Each player's expected value under the average strategies: chip EV net of the stack behind (chips won), the
    /// whole equity under a tournament model.
    pub fn ev(&self) -> Vec<f64> {
        self.reported(self.net(Mode::Avg))
    }

    /// Each player's best-response value against the others' average strategies (as `ev`). Nodelocked hands play their locked
    /// rows, as in 2-way solves (until 2026-12-25 they took the best action, so a locked player's gain never reached 0).
    pub fn best_response(&self) -> Vec<f64> {
        self.reported(self.net(Mode::Best))
    }

    /// What the average strategies give up now: `ev()` and `best_response()` in one walk per player (`values_both`: the terminals,
    /// which the two share, evaluated once; the same numbers, bit for bit). `hand_evs_from` makes the hands' EVs of `Gains::root`.
    pub fn gains(&self) -> Gains {
        let before = self.left_out_walks();
        let (mut ev, mut br, mut root) = (vec![], vec![], vec![]);
        for p in 0..self.ctx.n {
            let nh = self.ctx.hands[p].len();
            let (mut avg, mut best) = (vec![0f32; nh], vec![0f32; nh]);
            values_both(&self.ctx, &self.root, p, &self.ctx.init, &mut avg, &mut best, self.ctx.board_mask);
            let norm = self.norm(p);
            ev.push(self.per_deal_norm(p, &avg, &norm));
            br.push(self.per_deal_norm(p, &best, &norm));
            root.push(avg);
        }
        let gain: Vec<f64> = br.iter().zip(&ev).map(|(b, e)| b - e).collect();
        let average = gain.iter().sum::<f64>() / gain.len() as f64;
        Gains { rule: Rule::Worst, ev: self.reported(ev), best: self.reported(br), gain, average, root, apart: self.left_out_walks() - before }
    }

    /// (EV, best-response gain) per player ([`Self::gains`]).
    pub fn exploitability(&self) -> (Vec<f64>, Vec<f64>) {
        let g = self.gains();
        (g.ev, g.gain)
    }

    /// `exploitability` as two walks (`ev()` then `best_response()`): the reference of `values_both`'s test.
    pub fn exploitability_two_walks(&self) -> (Vec<f64>, Vec<f64>) {
        let (ev, br) = (self.net(Mode::Avg), self.net(Mode::Best));
        let gain = br.iter().zip(&ev).map(|(b, e)| b - e).collect();
        (self.reported(ev), gain)
    }

    /// Replace player `p`'s average strategy by a pure best response to the others' average
    /// strategies (argmax per hand, lowest action on ties; nodelocked hands keep their rows). Returns what that is worth to p: the best-response value,
    /// or less on a reduced tree where the others play suit twins apart (p's own twins are kept alike).
    pub fn install_best_response(&mut self, p: usize) -> f64 {
        let mut out = vec![0f32; self.ctx.hands[p].len()];
        let reach = self.ctx.init.clone();
        install_br(&self.ctx, &mut self.root, p, &reach, &mut out, self.ctx.board_mask);
        self.per_deal(p, &out) + self.ctx.add_back[p]
    }

    /// Lock the decision at `line` for player `player`'s hands in `mask` (per hand) to `strategy`
    /// (per action, per combo index 0..1326: weights, normalised per combo). Replaces an earlier lock. On a reduced tree suit twins have
    /// to get the same (an error, nothing changed, where they do not), and a decision after a card that stands for
    /// left-out ones is locked after those too: a lock on one such card alone needs the tree with every suit.
    pub fn lock(&mut self, line: &str, player: usize, strategy: &[Vec<f32>], mask: &[bool]) -> Result<(), Error> {
        let Some(hands) = self.ctx.hands.get(player).cloned() else {
            return Err(LockError::NoPlayer { line: line.into(), player, last: self.ctx.n - 1 }.into());
        };
        let a = crate::multiway::tree::find_mut(&mut self.root, line, self.ctx.cfg.chip)?;
        if a.player != player {
            return Err(LockError::OtherPlayer { line: line.into(), player: a.player, asked: player }.into());
        }
        let na = a.actions.len();
        if strategy.len() != na {
            return Err(LockError::Actions { line: line.into(), actions: na, given: strategy.len() }.into());
        }
        if hands.iter().any(|&c| mask[c as usize] && strategy.iter().any(|s| !s[c as usize].is_finite() || s[c as usize] < 0.0)) {
            return Err(LockError::NoWeight { line: line.into() }.into());
        }
        let nh = hands.len();
        let mut st = vec![0f32; na * nh];
        let mut m = vec![false; nh];
        for (h, &c) in hands.iter().enumerate() {
            if !mask[c as usize] {
                continue;
            }
            let total: f32 = strategy.iter().map(|s| s[c as usize]).sum();
            if total <= 0.0 {
                continue;
            }
            if !total.is_finite() {
                return Err(LockError::WeightsTooLarge { line: line.into() }.into());
            }
            m[h] = true;
            for i in 0..na {
                st[i * nh + h] = strategy[i][c as usize] / total;
            }
        }
        Ok(a.set_lock(crate::multiway::tree::Lock { mask: m, strategy: st }, line, &hands)?)
    }

    /// Every nodelock, by its line.
    pub fn nodelocks(&self) -> std::collections::BTreeMap<String, crate::multiway::tree::Lock> {
        let mut all = std::collections::BTreeMap::new();
        crate::multiway::tree::walk(&self.root, self.ctx.cfg.chip, &mut vec![], &mut |line, a| {
            if let Some(l) = &a.lock {
                all.insert(line.join("-"), l.as_ref().clone());
            }
        });
        all
    }

    /// Remove the lock at `line`: its hands learn again from where the regrets are.
    pub fn unlock(&mut self, line: &str) -> Result<(), Error> {
        crate::multiway::tree::find_mut(&mut self.root, line, self.ctx.cfg.chip)?.lock = None;
        Ok(())
    }

    /// The weight of the other players' hands (`reach`) that each hand of `p` can meet on `board`; 0 under `LEAST_DEALT`.
    fn compatible_on(&self, p: usize, reach: &[Vec<f32>], board: u64) -> Vec<f32> {
        let ctx = &self.ctx;
        let n = ctx.n;
        let table = vec![1f32; crate::multiway::payoff::codes(n) * n];
        let folded = vec![true; n];
        let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
        let term = Terminal {
            trav: p,
            hands: &ctx.hands,
            strength: &ctx.zero_strength,
            n_strength: 1,
            reach: &refs,
            table: &table,
            folded: &folded,
            board,
            order: Some(&ctx.natural),
        };
        let mut norm = vec![0f32; ctx.hands[p].len()];
        crate::multiway::bunching::eval(ctx.bunching.as_deref(), &term, if ctx.kind == Kind::Brute { Kind::Brute } else { Kind::Fast }, &mut norm);
        norm.iter_mut().filter(|x| **x < LEAST_DEALT).for_each(|x| *x = 0.0);
        norm
    }

    /// [`Self::compatible_on`] on the board the spot starts with.
    pub(super) fn compatible(&self, p: usize, reach: &[Vec<f32>]) -> Vec<f32> {
        self.compatible_on(p, reach, self.ctx.board_mask)
    }

    /// Values at any node under the average strategies, for player `p`: per hand EV (0 where the hand
    /// can't be there) and the player's EV over its range at the node. `reach` is every player's
    /// reach at the node (starting weights times their strategies along the path, dealt cards removed),
    /// `board` the cards on the board there. Last: per hand how often it is dealt there, its reach x the weight of the others' hands that it leaves
    /// room for, the weight of every average of these EVs.
    pub fn node_ev(&self, node: &Node, reach: &[Vec<f32>], board: u64, p: usize) -> (Vec<f64>, f64, Vec<f64>) {
        let ctx = &self.ctx;
        let (reach, factor) = likeliest_hands_count_one(reach, p);
        let mut v = vec![0f32; ctx.hands[p].len()];
        values(ctx, node, p, &reach, &mut v, Mode::Avg, board);
        let norm = self.compatible_on(p, &reach, board);
        let evs: Vec<f64> = v.iter().zip(&norm).map(|(&x, &d)| if d > 0.0 && !reach[p].is_empty() { x as f64 / d as f64 + ctx.add_back[p] } else { 0.0 }).collect();
        let (mut num, mut den) = (0.0, 0.0);
        for h in 0..v.len() {
            num += reach[p][h] as f64 * v[h] as f64;
            den += reach[p][h] as f64 * norm[h] as f64;
        }
        let dealt = reach[p].iter().zip(&norm).map(|(&r, &d)| r as f64 * d as f64 * factor).collect();
        (evs, if den > 0.0 { num / den + ctx.add_back[p] } else { 0.0 }, dealt)
    }

    /// Per-hand EV at the root under the average strategies (0 where the hand can't be dealt).
    pub fn hand_evs(&self, p: usize) -> Vec<f64> {
        self.hand_evs_from(p, &self.root_values(p, Mode::Avg))
    }

    /// `hand_evs` from player `p`'s root values under the average strategies (`Gains::root` of the game
    /// as it is now: the same numbers, without walking the tree again).
    pub fn hand_evs_from(&self, p: usize, v: &[f32]) -> Vec<f64> {
        let norm = self.norm(p);
        v.iter().zip(&norm).map(|(&x, &d)| if d > 0.0 { x as f64 / d + self.ctx.add_back[p] } else { 0.0 }).collect()
    }
}

thread_local! {
    /// Set by [`build_without_sums`]: games built on this thread get no strategy sums.
    static NO_SUMS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` (which builds a `Game`) with the strategy sums never allocated: the low-memory mode
/// (`Game::set_last_iterate`, called on the game afterwards) without the build's peak.
pub fn build_without_sums<R>(f: impl FnOnce() -> R) -> R {
    let _for_now = theta_runtime::scoped::for_now(&NO_SUMS, true);
    f()
}

/// The solver state's arenas of one tree (`crate::arena`): f32 regrets and strategy sums, or 16-bit ones
/// with each decision's `Packed` body in a node arena. An f32 decision's strategy-sum row comes right after
/// its regret row in one arena: MCCFR's sampled walks touch both rows of a decision, and two arenas cost it
/// 7 % CPU (results/refactor_phase2_2026-12-16). Low-memory solves never allocate the sums
/// (`build_without_sums`); `Game::set_last_iterate` on a game built with them drops the rows but keeps the
/// arena's block.
struct Store {
    r32: Arena<f32>,
    /// f32 strategy sums are allocated (else `Row::new()`): in `r32`, each right after its regrets row.
    sums: bool,
    r16: Arena<i16>,
    s16: Option<Arena<u16>>,
    bodies: NodeArena,
}

/// (decisions, `actions x hands` entries) of the tree.
fn count(node: &Node, hands: &[Vec<u16>]) -> (usize, usize) {
    match node {
        Node::Action(a) => a.children.iter().fold((1, a.actions.len() * hands[a.player].len()), |(d, e), c| {
            let (cd, ce) = count(c, hands);
            (d + cd, e + ce)
        }),
        Node::Chance(c) => c.children.iter().fold((0, 0), |(d, e), c| {
            let (cd, ce) = count(c, hands);
            (d + cd, e + ce)
        }),
        Node::Terminal(_) => (0, 0),
    }
}

/// Give every decision its rows (depth-first pre-order, so a subtree's rows are one region of each
/// arena) and set the work estimates that decide parallelism.
fn alloc_tree(root: &mut Node, hands: &[Vec<u16>], packed: bool) {
    let sums = !NO_SUMS.with(|x| x.get());
    let (decisions, entries) = count(root, hands);
    let (n32, n16) = if packed { (0, entries) } else { (entries, 0) };
    let mut st = Store {
        r32: Arena::with_capacity(if sums { 2 * n32 } else { n32 }),
        sums,
        r16: Arena::with_capacity(n16),
        s16: sums.then(|| Arena::with_capacity(n16)),
        bodies: NodeArena::with_capacity(if packed { decisions * std::mem::size_of::<Packed>() } else { 0 }),
    };
    let _ = alloc(root, hands, packed, &mut st);
}

fn alloc(node: &mut Node, hands: &[Vec<u16>], packed: bool, st: &mut Store) -> u64 {
    let all: u64 = hands.iter().map(|h| h.len() as u64).sum();
    match node {
        Node::Action(a) => {
            let m = a.actions.len() * hands[a.player].len();
            if packed {
                let p = Packed::new_in(m, &mut st.r16, st.s16.as_mut());
                a.packed = Some(st.bodies.boxed(p));
            } else {
                a.regrets = st.r32.row(m);
                a.strat_sum = if st.sums { st.r32.row(m) } else { Row::new() };
            }
            let mut w = m as u64;
            for c in a.children.iter_mut() {
                w += alloc(c, hands, packed, st);
            }
            a.work = w;
            w
        }
        Node::Chance(c) => {
            let mut w = 0;
            for ch in c.children.iter_mut() {
                w += alloc(ch, hands, packed, st);
            }
            c.work = w;
            w
        }
        // (A showdown counted for four players costs about three times one for three, a fold many times more.)
        Node::Terminal(t) if hands.len() > 3 => all * if t.active >= 2 { 180 } else { 80 },
        Node::Terminal(t) => all * if t.active >= 3 { 60 } else { 10 },
    }
}


/// Below this much work a subtree runs on one thread (rayon task overhead dominates).
pub(super) const PAR_WORK: u64 = 200_000;

/// Regret matching: `[action * n + hand]`.
pub fn regret_match(regrets: &[f32], acts: usize, n: usize, out: &mut [f32]) {
    // Row-wise (action-major) so the loops vectorise.
    let mut denom = Buf::zeroed(n);
    for (orow, rrow) in out.chunks_exact_mut(n).zip(regrets.chunks_exact(n)).take(acts) {
        for ((o, &r), dn) in orow.iter_mut().zip(rrow).zip(denom.iter_mut()) {
            *o = r.max(0.0);
            *dn += *o;
        }
    }
    let uniform = 1.0 / acts as f32;
    for orow in out.chunks_exact_mut(n).take(acts) {
        for (o, &dn) in orow.iter_mut().zip(denom.iter()) {
            *o = if dn > 0.0 { *o / dn } else { uniform };
        }
    }
}

pub fn average(sum: &[f32], acts: usize, n: usize) -> Vec<f32> {
    let mut out = vec![0f32; sum.len()];
    for h in 0..n {
        let s: f32 = (0..acts).map(|a| sum[a * n + h]).sum();
        for a in 0..acts {
            out[a * n + h] = if s > 0.0 { sum[a * n + h] / s } else { 1.0 / acts as f32 };
        }
    }
    out
}

pub(super) fn terminal_refs(ctx: &Ctx, t: &crate::multiway::tree::TerminalNode, trav: usize, reach: &[&[f32]], out: &mut [f32], board: u64) {
    let term = ctx.terminal(t, trav, reach, board);
    let route = ctx.route(t.pay as usize, trav, &term);
    crate::multiway::bunching::eval_routed(ctx.bunching.as_deref(), &term, &route, out);
}

/// Everybody's reach with each opponent of `p` doubled until his likeliest hand counts about 1, and the factor that takes the product of the opponents' reaches back. On a line
/// that hardly anybody takes that product is too small for f32; an EV is the same with either. (Doubled: a power of two rounds nothing.)
fn likeliest_hands_count_one(reach: &[Vec<f32>], p: usize) -> (Vec<Vec<f32>>, f64) {
    let mut factor = 1.0;
    let scaled = reach.iter().enumerate().map(|(player, hands)| {
        let likeliest = hands.iter().fold(0f32, |most, &x| most.max(x));
        if player == p || likeliest == 0.0 {
            return hands.clone();
        }
        let doublings = -f64::from(likeliest).log2().ceil() as i32;
        factor *= 2f64.powi(-doublings);
        hands.iter().map(|&x| (f64::from(x) * 2f64.powi(doublings)) as f32).collect()
    });
    (scaled.collect(), factor)
}

/// Whether some opponent of `trav` never comes here: everything below is worth 0 to `trav`.
pub(super) fn opponents_empty(reach: &[impl AsRef<[f32]>], trav: usize) -> bool {
    reach.iter().enumerate().any(|(p, r)| p != trav && r.as_ref().iter().all(|&x| x == 0.0))
}

/// Deal one card: zero every hand holding it.
pub(super) fn deal(ctx: &Ctx, reach: &[Vec<f32>], card: Card) -> Vec<Vec<f32>> {
    let mut r = reach.to_vec();
    for p in 0..ctx.n {
        ctx.take_out(p, card, &mut r[p]);
    }
    r
}

pub(super) fn chance_factor(ctx: &Ctx, board: u64) -> f32 {
    1.0 / unseen_cards(board, ctx.n) as f32
}

/// How many cards can come after `board` when every player holds two.
pub(super) fn unseen_cards(board: u64, players: usize) -> usize {
    52 - board.count_ones() as usize - 2 * players
}

/// Values of `trav` at `node` into `out`, updating its regrets and strategy sums. A street's subtree goes through
/// `river::cfr` (the same bits).
fn cfr(ctx: &Ctx, node: &mut Node, trav: usize, reach: &[&[f32]], out: &mut [f32], d: Disc, board: u64) {
    if super::river::in_phases(ctx, node) && !opponents_empty(reach, trav) && super::river::fits(node) {
        return super::river::cfr(ctx, node, trav, reach, out, d, board);
    }
    cfr_node(ctx, node, trav, reach, out, d, board)
}

/// `cfr` at one node, its children through `cfr`.
pub(super) fn cfr_node(ctx: &Ctx, node: &mut Node, trav: usize, reach: &[&[f32]], out: &mut [f32], d: Disc, board: u64) {
    let n = ctx.n;
    // Worth 0 to the traverser where some opponent has no reach (every terminal value is a sum over the opponents'
    // hands together). The traverser's decisions below still learn while it reaches them itself: DCFR discounts
    // their regrets and adds its own reach times its current strategy to their strategy sums, whatever the
    // opponents' reach. Returning here (as until 2026-12-23) left them frozen at stale or uniform averages that the
    // best responses exploit: the 2-way walks' `fast::zero_opponent` (results/b200_stall_2026-12-23), for 3 ways
    // results/multiway_zero_reach_2026-12-23. The subtree is skipped only when the traverser does not reach it either.
    if opponents_empty(reach, trav) {
        out.fill(0.0);
        // (Who has folded learns nothing more.)
        if reach[trav].iter().all(|&x| x == 0.0) || node.has_folded(trav) {
            return;
        }
        match node {
            Node::Terminal(_) => return,
            Node::Action(a) if a.player != trav => {
                // An opponent's decision: every child stays without that opponent's reach, so the reaches pass down
                // as they are (only the traverser's matters below) and the opponent's regret match is not needed.
                let nt = out.len();
                let one = |child: &mut Node| {
                    let mut row = Buf::zeroed(nt);
                    cfr(ctx, child, trav, reach, &mut row, d, board);
                };
                if a.work > PAR_WORK {
                    a.children.par_iter_mut().for_each(one);
                } else {
                    a.children.iter_mut().for_each(one);
                }
                return;
            }
            // The traverser's decision (children worth 0: its regrets only discounted, its strategy sums updated) and
            // chance nodes (each card's subtree the same way) go on below.
            _ => {}
        }
    }
    if let Some(t) = ctx.end_for(node, trav) {
        // (One end can take seconds: `showdown/hardly_dealt.rs`.)
        if ctx.given_up() {
            return out.fill(0.0);
        }
        return terminal_refs(ctx, &t, trav, reach, out, board);
    }
    if runouts::all_in_payoff(node).is_some() {
        if !opponents_empty(reach, trav) {
            price_all_in(ctx, node, trav, reach, out, board, Purpose::Learn);
        }
        return;
    }
    match node {
        Node::Terminal(_) => unreachable!("`end_for` has it"),
        Node::Chance(_) if ctx.given_up() => out.fill(0.0),
        Node::Chance(c) => {
            let c: &mut crate::multiway::tree::ChanceNode = c;
            let f = chance_factor(ctx, board);
            let par = c.work > PAR_WORK;
            let nt = out.len();
            // One buffer for the children's values (rows of nt), no vector per child.
            let mut rows = Buf::zeroed(c.children.len() * nt);
            let one = |(row, (child, &card)): (&mut [f32], (&mut Node, &Card))| {
                // Every player's reach with the card's hands removed, in one buffer.
                let total: usize = reach[..n].iter().map(|r| r.len()).sum();
                let mut dealt = Buf::uninit(total);
                let mut at = 0;
                for p in 0..n {
                    let r = &mut dealt[at..at + reach[p].len()];
                    r.copy_from_slice(reach[p]);
                    ctx.take_out(p, card, r);
                    at += reach[p].len();
                }
                let mut refs: [&[f32]; MAX_PLAYERS] = [&[]; MAX_PLAYERS];
                let mut rest: &[f32] = &dealt;
                for r in refs.iter_mut().take(n).zip(reach) {
                    let (a, b) = rest.split_at(r.1.len());
                    *r.0 = a;
                    rest = b;
                }
                cfr(ctx, child, trav, &refs[..n], row, d, board | 1 << card);
                ctx.take_out(trav, card, row);
            };
            if par {
                rows.par_chunks_mut(nt).zip(c.children.par_iter_mut().zip(c.cards.par_iter())).for_each(one);
            } else {
                rows.chunks_mut(nt).zip(c.children.iter_mut().zip(c.cards.iter())).for_each(one);
            }
            // (A solving walk does not ask: its rows are tied.)
            chance_sum_rows(ctx, c, trav, &rows, out);
            for o in out.iter_mut() {
                *o *= f;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let na = a.actions.len();
            let (strat, decoded) = play(a, nh, &d);
            let nt = out.len();
            let mut rows = Buf::zeroed(na * nt);
            // Only the acting player's reach changes below an action.
            let run = |(row, (child, srow)): (&mut [f32], (&mut Node, &[f32]))| {
                let mut rp = Buf::uninit(reach[p].len());
                for ((o, &r), &s) in rp.iter_mut().zip(reach[p]).zip(srow) {
                    *o = r * s;
                }
                let mut refs: [&[f32]; MAX_PLAYERS] = [&[]; MAX_PLAYERS];
                refs[..n].copy_from_slice(reach);
                refs[p] = &rp;
                cfr(ctx, child, trav, &refs[..n], row, d, board);
            };
            if a.work > PAR_WORK {
                rows.par_chunks_mut(nt).zip(a.children.par_iter_mut().zip(strat.par_chunks(nh))).for_each(run);
            } else {
                rows.chunks_mut(nt).zip(a.children.iter_mut().zip(strat.chunks(nh))).for_each(run);
            }
            if p == trav {
                learn(a, &strat, decoded, &rows, reach[p], out, d);
            } else {
                sum_rows(&rows, out);
            }
        }
    }
}

/// The sum of the action rows (the values below an opponent's decision) into `out`.
pub(super) fn sum_rows(rows: &[f32], out: &mut [f32]) {
    let nt = out.len();
    out.copy_from_slice(&rows[..nt]);
    for v in rows[nt..].chunks_exact(nt) {
        for (o, &x) in out.iter_mut().zip(v) {
            *o += x;
        }
    }
}

/// The current strategy of a decision in an iteration (and the regrets it decoded, for `learn`).
pub(super) fn play(a: &ActionNode, nh: usize, d: &Disc) -> (Buf, Option<Buf>) {
    if d.pred { (a.played_strategy(nh, d.hat, d.pred_step, d.adaptive), None) } else { a.current_strategy_decoded(nh) }
}

/// The traverser's decision after its children: the node's value from the action rows `rows` and the strategy it
/// played (`play`), then the regret and strategy-sum updates (`own`: its reach).
pub(super) fn learn(a: &mut ActionNode, strat: &[f32], decoded: Option<Buf>, rows: &[f32], own: &[f32], out: &mut [f32], d: Disc) {
    let nt = out.len();
    let nh = nt;
    let na = a.actions.len();
    out.fill(0.0);
    for (v, srow) in rows.chunks_exact(nt).zip(strat.chunks_exact(nh)) {
        for ((o, &x), &s) in out.iter_mut().zip(v).zip(srow) {
            *o += s * x;
        }
    }
    let outv: &[f32] = out;
    // APCFR+: the old prediction for |r_t - r_t-1|^2.
    let mut acc = std::mem::take(&mut a.acc);
    let old_pred = if d.adaptive.is_some() && a.pred.len() == na * nh { Some(a.pred.clone()) } else { None };
    if d.adaptive.is_some() && acc.len() != 2 * nh {
        acc = vec![0.0; 2 * nh];
    }
    if d.pred {
        if a.pred.len() != na * nh {
            a.pred = vec![0.0; na * nh];
        }
        for (prow, v) in a.pred.chunks_exact_mut(nh).zip(rows.chunks_exact(nt)) {
            for ((q, &x), &o) in prow.iter_mut().zip(v).zip(outv) {
                *q = x - o;
            }
        }
    }
    let plain = d.inst == 1.0 && d.adaptive.is_none() && d.sums;
    a.update_decoded(decoded, |regrets, strat_sum| {
        if plain {
            for (((rrow, srow), v), st) in regrets
                .chunks_exact_mut(nh)
                .zip(strat_sum.chunks_exact_mut(nh))
                .zip(rows.chunks_exact(nt))
                .zip(strat.chunks_exact(nh))
            {
                for h in 0..nh {
                    let r = &mut rrow[h];
                    let disc = if *r > 0.0 { d.pos } else { d.neg };
                    *r = *r * disc + (v[h] - outv[h]);
                    if d.plus && *r < 0.0 {
                        *r = 0.0;
                    }
                    srow[h] = srow[h] * d.strat + own[h] * st[h];
                }
            }
            return;
        }
        for (i, (rrow, v)) in regrets.chunks_exact_mut(nh).zip(rows.chunks_exact(nt)).enumerate() {
            for h in 0..nh {
                let r = &mut rrow[h];
                let old = *r;
                let disc = if *r > 0.0 { d.pos } else { d.neg };
                let inst = v[h] - outv[h];
                *r = *r * disc + d.inst * inst;
                if d.plus && *r < 0.0 {
                    *r = 0.0;
                }
                if let Some(op) = old_pred.as_deref() {
                    let dr = inst - op[i * nh + h];
                    let dq = *r - old;
                    acc[h] += dr * dr;
                    acc[nh + h] += dq * dq;
                }
            }
        }
        if d.sums && !strat_sum.is_empty() {
            for (srow, st) in strat_sum.chunks_exact_mut(nh).zip(strat.chunks_exact(nh)) {
                for h in 0..nh {
                    srow[h] = srow[h] * d.strat + own[h] * st[h];
                }
            }
        }
    });
    a.acc = acc;
}

/// What a measuring walk for `trav` does not walk below: an end (`Ctx::end_for`), or an all-in before the river, with suit twins an opponent
/// plays apart valued apart. Its value into `out`; whether `node` is one.
fn measured_end(ctx: &Ctx, node: &Node, trav: usize, reach: &[Vec<f32>], out: &mut [f32], board: u64) -> bool {
    let refs: Vec<&[f32]> = reach.iter().map(Vec::as_slice).collect();
    if let Some(t) = ctx.end_for(node, trav) {
        terminal_refs(ctx, &t, trav, &refs, out, board);
        return true;
    }
    price_all_in(ctx, node, trav, &refs, out, board, Purpose::Measure)
}

pub(super) fn values(ctx: &Ctx, node: &Node, trav: usize, reach: &[Vec<f32>], out: &mut [f32], mode: Mode, board: u64) {
    if opponents_empty(reach, trav) {
        out.fill(0.0);
        return;
    }
    if measured_end(ctx, node, trav, reach, out, board) {
        return;
    }
    match node {
        Node::Terminal(_) => unreachable!("`measured_end` has it"),
        Node::Chance(c) => {
            let f = chance_factor(ctx, board);
            let nt = out.len();
            let one = |child: &Node, card: Card, reach: &[Vec<f32>]| {
                let r = deal(ctx, reach, card);
                let mut v = vec![0f32; nt];
                values(ctx, child, trav, &r, &mut v, mode, board | 1 << card);
                ctx.take_out(trav, card, &mut v);
                v
            };
            let results: Vec<Vec<f32>> = maybe_par(&c.children, &c.cards, c.work > PAR_WORK, |child, &card| one(child, card, reach));
            let own = ctx.left_out(c, trav, reach, one);
            chance_sum(ctx, c, trav, &results, |i| own.row(i), out);
            for o in out.iter_mut() {
                *o *= f;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let na = a.actions.len();
            let strat = a.average_strategy(nh);
            let nt = out.len();
            let idx: Vec<usize> = (0..na).collect();
            let results: Vec<Vec<f32>> = maybe_par(&a.children, &idx, a.work > PAR_WORK, |child, &i| {
                    let mut v = vec![0f32; nt];
                    if p == trav {
                        values(ctx, child, trav, reach, &mut v, mode, board);
                    } else {
                        let mut r = reach.to_vec();
                        for h in 0..nh {
                            r[p][h] *= strat[i * nh + h];
                        }
                        values(ctx, child, trav, &r, &mut v, mode, board);
                    }
                    v
                });
            if p == trav {
                for h in 0..nh {
                    out[h] = match mode {
                        Mode::Avg => (0..na).map(|i| strat[i * nh + h] * results[i][h]).sum(),
                        // A nodelocked hand has no choice: its best response is its locked row, as in 2-way solves.
                        Mode::Best if a.locked(h) => (0..na).map(|i| strat[i * nh + h] * results[i][h]).sum(),
                        // A value that is not a number stays one (`f32::max` would skip it, and a broken solve read as converged).
                        Mode::Best => (0..na).map(|i| results[i][h]).fold(f32::NEG_INFINITY, |m, x| if m.is_nan() || x.is_nan() { f32::NAN } else { m.max(x) }),
                    };
                }
            } else {
                out.fill(0.0);
                for v in results {
                    for (o, x) in out.iter_mut().zip(v) {
                        *o += x;
                    }
                }
            }
        }
    }
}

/// `values` in both modes at once: `avg` = `values(.., Mode::Avg, ..)`, `best` = `values(.., Mode::Best, ..)`, with
/// the same operations in the same order on each (the opponents' reaches, so every terminal's value, do not depend
/// on the mode: each terminal is evaluated once and its values serve both).
pub(super) fn values_both(ctx: &Ctx, node: &Node, trav: usize, reach: &[Vec<f32>], avg: &mut [f32], best: &mut [f32], board: u64) {
    if opponents_empty(reach, trav) {
        avg.fill(0.0);
        best.fill(0.0);
        return;
    }
    if super::river::in_phases(ctx, node) && super::river::fits(node) {
        return super::river::values_both(ctx, node, trav, reach, avg, best, board);
    }
    if measured_end(ctx, node, trav, reach, avg, board) {
        best.copy_from_slice(avg);
        return;
    }
    match node {
        Node::Terminal(_) => unreachable!("`measured_end` has it"),
        Node::Chance(c) => {
            let f = chance_factor(ctx, board);
            let nt = avg.len();
            let one = |child: &Node, card: Card, reach: &[Vec<f32>]| {
                let r = deal(ctx, reach, card);
                let (mut va, mut vb) = (vec![0f32; nt], vec![0f32; nt]);
                values_both(ctx, child, trav, &r, &mut va, &mut vb, board | 1 << card);
                ctx.take_out(trav, card, &mut va);
                ctx.take_out(trav, card, &mut vb);
                (va, vb)
            };
            let results = maybe_par2(&c.children, &c.cards, c.work > PAR_WORK, |child, &card| one(child, card, reach));
            let own = ctx.left_out(c, trav, reach, one);
            let (ra, rb): (Vec<Vec<f32>>, Vec<Vec<f32>>) = results.into_iter().unzip();
            chance_sum(ctx, c, trav, &ra, |i| own.row(i).map(|r| &r.0), avg);
            chance_sum(ctx, c, trav, &rb, |i| own.row(i).map(|r| &r.1), best);
            for o in avg.iter_mut().chain(best.iter_mut()) {
                *o *= f;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let na = a.actions.len();
            let strat = a.average_strategy(nh);
            let nt = avg.len();
            let idx: Vec<usize> = (0..na).collect();
            let results: Vec<(Vec<f32>, Vec<f32>)> = maybe_par2(&a.children, &idx, a.work > PAR_WORK, |child, &i| {
                let (mut va, mut vb) = (vec![0f32; nt], vec![0f32; nt]);
                if p == trav {
                    values_both(ctx, child, trav, reach, &mut va, &mut vb, board);
                } else {
                    let mut r = reach.to_vec();
                    for h in 0..nh {
                        r[p][h] *= strat[i * nh + h];
                    }
                    values_both(ctx, child, trav, &r, &mut va, &mut vb, board);
                }
                (va, vb)
            });
            let (ra, rb): (Vec<Vec<f32>>, Vec<Vec<f32>>) = results.into_iter().unzip();
            let (ra, rb) = (ra.concat(), rb.concat());
            if p == trav {
                both_own(a, &strat, (&ra, &rb), avg, best);
            } else {
                both_theirs((&ra, &rb), avg, best);
            }
        }
    }
}

/// `values_both` at the traverser's decision `a`, from its action rows (average values, best-response values): the
/// average strategy `strat`, and the best action (a nodelocked hand's: its locked row). The one place a decision's best response is taken for
/// `exploitability`, on every street (`river::values_both` calls it too).
pub(super) fn both_own(a: &ActionNode, strat: &[f32], rows: (&[f32], &[f32]), avg: &mut [f32], best: &mut [f32]) {
    let nh = avg.len();
    avg.fill(-0.0); // where `Iterator::sum` of f32 starts
    best.fill(f32::NEG_INFINITY);
    for ((va, vb), st) in rows.0.chunks_exact(nh).zip(rows.1.chunks_exact(nh)).zip(strat.chunks_exact(nh)) {
        for ((o, &x), &p) in avg.iter_mut().zip(va).zip(st) {
            *o += p * x;
        }
        for (o, &x) in best.iter_mut().zip(vb) {
            // (As `values`: a value that is not a number stays one.)
            *o = if o.is_nan() || x.is_nan() { f32::NAN } else { o.max(x) };
        }
    }
    let Some(l) = &a.lock else { return };
    for (h, o) in best.iter_mut().enumerate().filter(|&(h, _)| l.mask[h]) {
        *o = rows.1.iter().skip(h).step_by(nh).zip(strat.iter().skip(h).step_by(nh)).map(|(&x, &p)| p * x).sum();
    }
}

/// `values_both` at an opponent's decision: the sums of the action rows.
pub(super) fn both_theirs(rows: (&[f32], &[f32]), avg: &mut [f32], best: &mut [f32]) {
    for (rows, out) in [(rows.0, avg), (rows.1, best)] {
        out.fill(0.0);
        for row in rows.chunks_exact(out.len()) {
            for (o, &x) in out.iter_mut().zip(row) {
                *o += x;
            }
        }
    }
}

fn maybe_par2<T: Sync, F>(children: &[Node], keys: &[T], par: bool, f: F) -> Vec<(Vec<f32>, Vec<f32>)>
where
    F: Fn(&Node, &T) -> (Vec<f32>, Vec<f32>) + Sync + Send,
{
    if par {
        children.par_iter().zip(keys.par_iter()).map(|(c, k)| f(c, k)).collect()
    } else {
        children.iter().zip(keys).map(|(c, k)| f(c, k)).collect()
    }
}

fn install_br(ctx: &Ctx, node: &mut Node, trav: usize, reach: &[Vec<f32>], out: &mut [f32], board: u64) {
    if measured_end(ctx, node, trav, reach, out, board) {
        return;
    }
    match node {
        Node::Terminal(_) => unreachable!("`measured_end` has it"),
        Node::Chance(c) => {
            let c: &mut crate::multiway::tree::ChanceNode = c;
            let f = chance_factor(ctx, board);
            let mut results = vec![];
            for (child, &card) in c.children.iter_mut().zip(&c.cards) {
                let r = deal(ctx, reach, card);
                let mut v = vec![0f32; out.len()];
                install_br(ctx, child, trav, &r, &mut v, board | 1 << card);
                ctx.take_out(trav, card, &mut v);
                results.push(v);
            }
            // (A left-out card plays the response just written for its twin.)
            let nt = out.len();
            let own = ctx.left_out(c, trav, reach, |child, card, reach| {
                let mut v = vec![0f32; nt];
                values(ctx, child, trav, &deal(ctx, reach, card), &mut v, Mode::Avg, board | 1 << card);
                ctx.take_out(trav, card, &mut v);
                v
            });
            chance_sum(ctx, c, trav, &results, |i| own.row(i), out);
            for o in out.iter_mut() {
                *o *= f;
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let na = a.actions.len();
            let strat = a.average_strategy(nh);
            let mut results = vec![];
            for (i, child) in a.children.iter_mut().enumerate() {
                let mut v = vec![0f32; out.len()];
                let mut r = reach.to_vec();
                if p != trav {
                    for h in 0..nh {
                        r[p][h] *= strat[i * nh + h];
                    }
                }
                install_br(ctx, child, trav, &r, &mut v, board);
                results.push(v);
            }
            if p == trav {
                let locked: Vec<bool> = (0..nh).map(|h| a.locked(h)).collect();
                let mut best = vec![0usize; nh];
                for h in 0..nh {
                    if locked[h] {
                        out[h] = (0..na).map(|i| strat[i * nh + h] * results[i][h]).sum();
                        continue;
                    }
                    best[h] = (0..na).fold(0, |b, i| if results[i][h] > results[b][h] { i } else { b });
                }
                // Suit twins are written alike (`update` ties them), so where the others play them apart the second plays what is best for the first.
                // A nodelocked first plays its lock, but the others still get its row: they take what is best for the first of them that is free.
                let mut lead: Vec<usize> = (0..nh).collect();
                for &(h, first) in a.twins.iter().flat_map(|t| &t.pairs) {
                    let (h, first) = (h as usize, first as usize);
                    if locked[h] {
                        continue;
                    }
                    if locked[first] && lead[first] == first {
                        lead[first] = h;
                        best[first] = best[h];
                    }
                    best[h] = best[first];
                }
                for h in (0..nh).filter(|&h| !locked[h]) {
                    out[h] = results[best[h]][h];
                }
                a.update(|_, strat_sum| {
                    for h in (0..nh).filter(|&h| !locked[h] || lead[h] != h) {
                        for i in 0..na {
                            strat_sum[i * nh + h] = (i == best[h]) as u8 as f32;
                        }
                    }
                });
            } else {
                out.fill(0.0);
                for v in results {
                    for (o, x) in out.iter_mut().zip(v) {
                        *o += x;
                    }
                }
            }
        }
    }
}

fn maybe_par<T: Sync, F>(children: &[Node], keys: &[T], par: bool, f: F) -> Vec<Vec<f32>>
where
    F: Fn(&Node, &T) -> Vec<f32> + Sync + Send,
{
    if par {
        children.par_iter().zip(keys.par_iter()).map(|(c, k)| f(c, k)).collect()
    } else {
        children.iter().zip(keys).map(|(c, k)| f(c, k)).collect()
    }
}

/// One external-sampling walk for `trav`. `reach` is each player's probability of the actions sampled for it so far
/// (the traverser's stays 1: all its actions are walked).
///
/// The average strategy: at a decision of another player, the strategy is added divided by the reach of the players
/// sampled here that are neither the traverser nor the actor. The decision is reached with probability (its player's
/// own reach) x (theirs) x (the cards'), and the average must weigh each iteration by the player's own reach only:
/// 2-way there is no third player (the classic unweighted update), with three or four the division takes theirs
/// out. Until 2026-12-22 it was the unweighted update for any number of players, so a 3-way average was weighted by
/// the third player's reach at each iteration (a line the third player took more often late counted more).
fn es(ctx: &Ctx, node: &mut Node, trav: usize, deal: &[usize], used: u64, reach: [f32; 4], rng: &mut dyn FnMut() -> f64) -> f32 {
    match node {
        Node::Terminal(t) => {
            let n = ctx.n;
            let mut st = [None; 4];
            let folded = &ctx.folded[t.pay as usize];
            for p in 0..n {
                if !folded[p] {
                    let c = ctx.hands[p][deal[p]] as usize;
                    st[p] = Some(if t.river == u32::MAX { 0 } else { ctx.rivers[t.river as usize].strength[c] as u32 });
                }
            }
            ctx.payoffs[t.pay as usize][crate::multiway::payoff::code_of(&st[..n]) * n + trav]
        }
        Node::Chance(c) => {
            let free: Vec<usize> = (0..c.cards.len()).filter(|&i| used >> c.cards[i] & 1 == 0).collect();
            let i = free[((rng() * free.len() as f64) as usize).min(free.len() - 1)];
            let card = c.cards[i];
            es(ctx, &mut c.children[i], trav, deal, used | 1 << card, reach, rng)
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let na = a.actions.len();
            let h = deal[p];
            let mut sigma = [0f32; 16];
            let mut sum = 0.0;
            for i in 0..na {
                sum += a.regrets[i * nh + h].max(0.0);
            }
            for i in 0..na {
                sigma[i] = if sum > 0.0 { a.regrets[i * nh + h].max(0.0) / sum } else { 1.0 / na as f32 };
            }
            if let Some(l) = &a.lock {
                if l.mask[h] {
                    for i in 0..na {
                        sigma[i] = l.strategy[i * nh + h];
                    }
                }
            }
            if p == trav {
                let mut v = [0f32; 16];
                let mut node_v = 0.0;
                for i in 0..na {
                    v[i] = es(ctx, &mut a.children[i], trav, deal, used, reach, rng);
                    node_v += sigma[i] * v[i];
                }
                for i in 0..na {
                    a.regrets[i * nh + h] += v[i] - node_v;
                }
                node_v
            } else {
                let others: f32 = (0..ctx.n).filter(|&q| q != p && q != trav).map(|q| reach[q]).product();
                if others > 0.0 {
                    for (i, &s) in sigma.iter().enumerate().take(na) {
                        a.strat_sum[i * nh + h] += s / others;
                    }
                }
                let x = rng() as f32;
                let mut acc = 0.0;
                // Past the last positive action (rounding: x at or above the sum), that action, never one at 0.
                let mut pick = (0..na).rev().find(|&i| sigma[i] > 0.0).unwrap_or(na - 1);
                for i in 0..na {
                    acc += sigma[i];
                    if x < acc {
                        pick = i;
                        break;
                    }
                }
                let mut below = reach;
                below[p] *= sigma[pick];
                es(ctx, &mut a.children[pick], trav, deal, used, below, rng)
            }
        }
    }
}

/// `chance_sum` of rows in one buffer (row i = child i).
fn chance_sum_rows(ctx: &Ctx, c: &crate::multiway::tree::ChanceNode, trav: usize, rows: &[f32], out: &mut [f32]) {
    let nt = out.len();
    out.copy_from_slice(&rows[..nt]);
    for v in rows[nt..].chunks_exact(nt) {
        for (o, &x) in out.iter_mut().zip(v) {
            *o += x;
        }
    }
    for &(_, i, sw) in c.iso.iter() {
        let v = &rows[i as usize * nt..(i as usize + 1) * nt];
        let perm = &ctx.perm[trav][sw as usize];
        for (o, &q) in out.iter_mut().zip(perm) {
            if q != u32::MAX {
                *o += v[q as usize];
            }
        }
    }
}

/// Sum of a chance node's children for the traverser, adding each isomorphic card's value: the value of its
/// representative at the hand with the suits swapped (the subtrees are mirror images), or its own where a measuring walk
/// valued it apart (`own(k)` for the `k`-th left-out card, in its representative's frame: `Ctx::left_out`).
fn chance_sum<'r>(
    ctx: &Ctx,
    c: &crate::multiway::tree::ChanceNode,
    trav: usize,
    results: &'r [Vec<f32>],
    own: impl Fn(usize) -> Option<&'r Vec<f32>>,
    out: &mut [f32],
) {
    out.fill(0.0);
    for v in results {
        for (o, x) in out.iter_mut().zip(v) {
            *o += x;
        }
    }
    for (k, &(_, i, sw)) in c.iso.iter().enumerate() {
        let v = own(k).unwrap_or(&results[i as usize]);
        let perm = &ctx.perm[trav][sw as usize];
        for (o, &q) in out.iter_mut().zip(perm) {
            if q != u32::MAX {
                *o += v[q as usize];
            }
        }
    }
}

#[cfg(test)]
mod nan_tests {
    use super::*;
    use crate::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
    use crate::multiway::tree::{Caps, StreetMenu, TreeConfig};
    use std::sync::Arc;

    /// Chips, except an end where everyone else folded, which is worth nothing that is a number.
    struct BrokenFolds;
    impl EndValue for BrokenFolds {
        fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
            Ok(end.stacks.iter().map(|&s| if end.contestants == 1 { f64::NAN } else { s as f64 }).collect())
        }
        fn chip_ev(&self) -> bool {
            false
        }
    }

    /// A best response whose branches hold a value that is not a number is not a number either: a solve gone wrong
    /// never reads as a finite gain. (Until 2026-12-22 the per-hand maximum skipped it.)
    #[test]
    fn a_best_response_never_skips_a_value_that_is_not_a_number() {
        let board = crate::cards::parse_board("Ks7d2c9h4s").unwrap();
        let menu = StreetMenu { bet: vec![50.0], raise: vec![], allin: false };
        let cfg = TreeConfig {
            board,
            pot: 1000,
            stacks: vec![5000; 3],
            menus: vec![[menu.clone(), menu.clone(), menu]; 3],
            cap: 1,
            allin_threshold: 0.0,
            caps: Caps::default(),
            round_to: 1,
            chip: crate::multiway::tree::UNIT,
            sit_out: vec![false; 3],
            iso_swaps: [false; 6],
        };
        let ranges: Vec<Vec<f32>> = (0..3).map(|p| (0..1326).map(|c| if c % 7 == p { 1.0 } else { 0.0 }).collect()).collect();
        let pay = PayoffModel { value: Arc::new(BrokenFolds), seat: vec![0, 1, 2], behind: vec![5000; 3], pot: 1000, before: Default::default(), rake: None::<RakeRule>, baseline: vec![0.0; 3] };
        let mut g = Game::new_with(cfg, &ranges, &pay, Kind::General, 1 << 30, Some(false)).unwrap();
        g.iterate();
        let br = g.best_response();
        assert!(br.iter().all(|x| x.is_nan()), "best responses {br:?}");
        // The walk of the accuracy check, which has both modes at once, neither.
        for p in 0..3 {
            let nh = g.ctx.hands[p].len();
            let (mut avg, mut best) = (vec![0f32; nh], vec![0f32; nh]);
            values_both(&g.ctx, &g.root, p, &g.ctx.init, &mut avg, &mut best, g.ctx.board_mask);
            assert!(avg.iter().zip(&best).all(|(a, b)| a.is_nan() == b.is_nan()) && best.iter().any(|x| x.is_nan()), "player {p}");
        }
    }
}

/// Decisions below a line some opponent no longer reaches (results/multiway_zero_reach_2026-12-23): the walk must keep
/// updating the traverser's own decisions there (regret discount, own reach into the strategy sums), as the 2-way
/// walks do since results/b200_stall_2026-12-23. Before, `cfr` returned at any node where an opponent had no reach,
/// the traverser's own decisions included, so their averages stayed where they were (here: uniform) and the best
/// responses read them.
#[cfg(test)]
pub(crate) mod zero_reach_tests {
    use super::*;
    use crate::multiway::payoff::{EndValue, HandEnd, PayoffModel};
    use crate::multiway::tree::{Caps, StreetMenu, TreeConfig, UNIT};
    use std::sync::Arc;

    struct ChipEv;
    impl EndValue for ChipEv {
        fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
            Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
        }
        fn chip_ev(&self) -> bool {
            true
        }
    }

    /// A 3-way river (Ks 7d 2c 9h 4s, pot 10, 40 behind each, chip EV): one bet of 75 % or all-in, cap 1, so after
    /// player 0 bets, players 1 and 2 each fold or call. Ranges of a few dozen combos each.
    pub(crate) fn river() -> Game {
        spot("Ks7d2c9h4s", 40.0, [false; 6])
    }

    /// `river`'s turn, 25 behind, reduced by the swaps the ranges allow (its lines' all-ins run out).
    pub(crate) fn turn() -> Game {
        spot("Ks7d2c9h", 25.0, [true; 6])
    }

    fn spot(board: &str, behind: f64, iso_swaps: [bool; 6]) -> Game {
        let u = |x: f64| (x * UNIT as f64).round() as i64;
        let m = StreetMenu { bet: vec![75.0], raise: vec![], allin: true };
        let cfg = TreeConfig {
            board: crate::cards::parse_board(board).unwrap(),
            pot: u(10.0),
            stacks: vec![u(behind); 3],
            menus: vec![[m.clone(), m.clone(), m]; 3],
            cap: 1,
            allin_threshold: 0.0,
            caps: Caps::default(),
            round_to: UNIT,
            chip: crate::multiway::tree::UNIT,
            sit_out: vec![false; 3],
            iso_swaps,
        };
        let texts = ["KQs,KJs,K9s,A7s,77,99,QJs,JTs,T8s,65s,A5s,QTo", "AK,KT,98s,97s,88,TT,JJ,Q9s,A2s,76s", "AA,K8s,KJo,A9s,T9s,22,44,QQ,J9s,53s"];
        let ranges: Vec<Vec<f32>> = texts.iter().map(|t| theta_cards::combo_range::ComboRange::parse(t).unwrap().0).collect();
        let pay = PayoffModel { value: Arc::new(ChipEv), seat: vec![0, 1, 2], behind: vec![u(behind); 3], pot: u(10.0), before: Default::default(), rake: None, baseline: vec![behind; 3] };
        Game::new_with(cfg, &ranges, &pay, Kind::Fast, 1 << 30, Some(false)).unwrap()
    }

    /// How many (traverser, decision of the traverser) pairs the next iteration reaches with the traverser's own
    /// reach but without some opponent's, under the current strategies: the decisions the old walk froze.
    pub(crate) fn dead_own_decisions(g: &Game) -> usize {
        fn go(ctx: &Ctx, node: &Node, trav: usize, reach: &[Vec<f32>]) -> usize {
            let empty = |r: &Vec<f32>| r.iter().all(|&x| x == 0.0);
            if empty(&reach[trav]) {
                return 0;
            }
            match node {
                Node::Terminal(_) => 0,
                Node::Chance(c) => c.children.iter().zip(c.cards.iter()).map(|(ch, &card)| go(ctx, ch, trav, &deal(ctx, reach, card))).sum(),
                Node::Action(a) => {
                    let p = a.player;
                    let dead = reach.iter().enumerate().any(|(q, r)| q != trav && empty(r));
                    let nh = ctx.hands[p].len();
                    let (strat, _) = a.current_strategy_decoded(nh);
                    let here = (dead && p == trav) as usize;
                    here + a
                        .children
                        .iter()
                        .zip(strat.chunks(nh))
                        .map(|(ch, srow)| {
                            let mut r = reach.to_vec();
                            for (x, &s) in r[p].iter_mut().zip(srow) {
                                *x *= s;
                            }
                            go(ctx, ch, trav, &r)
                        })
                        .sum::<usize>()
                }
            }
        }
        (0..g.ctx.n).map(|t| go(&g.ctx, &g.root, t, &g.ctx.init)).sum()
    }

    fn node<'a>(g: &'a mut Game, line: &str) -> &'a mut ActionNode {
        crate::multiway::tree::find_mut(&mut g.root, line, UNIT).unwrap()
    }

    /// (largest |average - regret match| over the node's hands, largest |regret match - uniform|).
    fn gaps(g: &mut Game, line: &str) -> (f32, f32) {
        let a = node(g, line);
        let nh = a.regrets.len() / a.actions.len();
        let avg = a.average_strategy(nh);
        let (cur, _) = a.current_strategy_decoded(nh);
        let k = 1.0 / a.actions.len() as f32;
        let d = avg.iter().zip(cur.iter()).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        let u = cur.iter().map(|y| (y - k).abs()).fold(0.0, f32::max);
        (d, u)
    }

    /// One free iteration (every decision learns once against uniform play), then player 0's river decision is
    /// nodelocked to check with every hand, 300 more. Nobody reaches the lines after player 0's bet any more, but
    /// players 1 and 2 still reach their decisions there themselves: their regrets are what they learned (no new
    /// counterfactual value: player 0 is not there), so their DCFR averages must close on their regret match. Before
    /// the fix both stayed exactly uniform (the sums of iteration 1): player 1's decision one ply below the bet, and
    /// player 2's two plies below (after player 1 calls).
    #[test]
    fn decisions_below_a_line_an_opponent_left_keep_averaging() {
        let mut g = river();
        g.iterate();
        let bet = g.root_bet_token();
        let n0 = g.ctx.hands[0].len();
        let na = match &g.root {
            Node::Action(a) => a.actions.len(),
            _ => unreachable!(),
        };
        // Check (action 0) with every combo.
        let strategy: Vec<Vec<f32>> = (0..na).map(|i| vec![if i == 0 { 1.0 } else { 0.0 }; 1326]).collect();
        g.lock("", 0, &strategy, &[true; 1326]).unwrap();
        assert!(n0 > 0);
        for _ in 0..300 {
            g.iterate();
        }
        let (ev, gain) = g.exploitability();
        eprintln!("locked river after 301 iterations: EVs {ev:?}, best-response gains {gain:?} chips (pot 10)");
        for line in [bet.clone(), format!("{bet}-c")] {
            let (d, u) = gaps(&mut g, &line);
            eprintln!("{line}: average - regret match {d:.4}, regret match - uniform {u:.4}");
            assert!(u > 0.1, "{line}: the regret match is near uniform ({u}): the test cannot tell");
            assert!(d < 0.01, "{line}: the average is {d} from the regret match: the decision stopped averaging");
        }
    }

    /// A locked solve reaches its target on its own, so the target waits for a timed unlock still to come (without that
    /// the run stopped at the first check, the lock never lifted); one at or past the cap holds nothing.
    #[test]
    fn a_timed_unlock_comes_before_the_target_stops_the_run() {
        for (unlock, end) in [(20u32, 25u32), (0, 5), (4, 5), (5, 10), (60, 5), (99, 5)] {
            let mut g = river();
            let na = node(&mut g, "").actions.len();
            let strategy: Vec<Vec<f32>> = (0..na).map(|i| vec![(i == 0) as u8 as f32; 1326]).collect();
            g.lock("", 0, &strategy, &[true; 1326]).unwrap();
            let guard = crate::convergence::GuardConfig::for_last_iterate(false);
            let plan = crate::multiway::run::Plan { iterations: 60, every: 5, target_pct: 100.0, stop_at_target: true, pot: 10.0, mccfr_samples: 0, unlock_at: vec![(unlock, String::new())], guard };
            crate::multiway::run::run(&mut g, &plan, &mut |_| {}).unwrap();
            assert_eq!((g.iterations, node(&mut g, "").lock.is_some()), (end, unlock >= 60), "unlock at {unlock}");
        }
        let mut g = river();
        let huge = vec![vec![f32::MAX; 1326]; node(&mut g, "").actions.len()];
        assert!(g.lock("", 0, &huge, &[true; 1326]).unwrap_err().to_string().contains("too large"));
    }

    /// The best response keeps nodelocked hands on their rows (finding F1 of the reference solver, 2026-12-23: it took
    /// the best action, so this gain read 24 % of the pot and a locked solve never reached its target). Player 0 locked
    /// everywhere has nothing to gain, exactly; locked to check at the root only, the solve converges; and the installed
    /// best response is worth what `best_response` says, with the locked rows still played.
    #[test]
    fn the_best_response_keeps_nodelocked_hands_on_their_rows() {
        let check = |g: &mut Game| {
            let na = node(g, "").actions.len();
            let strategy: Vec<Vec<f32>> = (0..na).map(|i| vec![(i == 0) as u8 as f32; 1326]).collect();
            g.lock("", 0, &strategy, &[true; 1326]).unwrap();
        };
        let mut g = river();
        g.iterate();
        check(&mut g);
        for _ in 0..400 {
            g.iterate();
        }
        let (ev, gain) = g.exploitability();
        assert_eq!((ev, gain.clone()), g.exploitability_two_walks());
        eprintln!("root locked to check: gains {gain:?} chips (pot 10)");
        assert!(gain.iter().all(|&x| (-1e-6..0.02).contains(&x)), "{gain:?}");
        // Every decision of player 0 locked to its first action.
        fn lock_all(n: &mut Node, nh: usize) {
            match n {
                Node::Action(a) => {
                    if a.player == 0 {
                        let strategy = (0..a.actions.len() * nh).map(|i| (i < nh) as u8 as f32).collect();
                        a.lock = Some(Box::new(crate::multiway::tree::Lock { mask: vec![true; nh], strategy }));
                    }
                    a.children.iter_mut().for_each(|c| lock_all(c, nh));
                }
                Node::Chance(c) => c.children.iter_mut().for_each(|c| lock_all(c, nh)),
                Node::Terminal(_) => {}
            }
        }
        let mut all = river();
        let nh = all.ctx.hands[0].len();
        lock_all(&mut all.root, nh);
        for _ in 0..5 {
            all.iterate();
        }
        let gain = all.exploitability().1;
        assert!(gain[0] == 0.0 && gain[1] > 0.0 && gain[2] > 0.0, "{gain:?}");
        let best = g.best_response()[0];
        assert!((g.install_best_response(0) - best).abs() < 1e-6);
        assert!((g.ev()[0] - best).abs() < 1e-5, "{} vs {best}", g.ev()[0]);
    }


    /// A game without strategy sums that fails to build leaves no mark: the next game of the thread has its sums.
    #[test]
    fn a_build_that_panics_leaves_the_next_game_its_sums() {
        let caught = std::panic::catch_unwind(|| build_without_sums(|| -> Game { panic!("the build fails") }));
        assert!(caught.is_err());
        let Node::Action(a) = river().root else { panic!("a decision first") };
        assert_eq!(a.strat_sum.len(), a.regrets.len());
    }

    /// The free river (no lock) converges, and its solve does reach the case: decisions of a traverser that some
    /// opponent no longer reaches (regret matching gives exact zeros).
    #[test]
    fn the_free_river_converges() {
        let mut g = river();
        for _ in 0..200 {
            g.iterate();
        }
        let dead = dead_own_decisions(&g);
        assert!(dead > 0, "no decision of a traverser below a line an opponent left: the spot does not test the fix");
        let (_, gain) = g.exploitability();
        let total: f64 = gain.iter().sum();
        eprintln!("free river after 200 iterations: {dead} decisions below lines an opponent left; gains {gain:?} chips, {:.3} % of the pot in all", total * 10.0);
        // Fixed: 0.105 %; the old walk stalled at 0.750 % (player 1's gain flat at 0.066 chips from iteration 150).
        assert!(total * 10.0 < 0.3, "gains {gain:?}: {:.3} % of the pot", total * 10.0);
    }

    impl Game {
        fn root_bet_token(&self) -> String {
            match &self.root {
                Node::Action(a) => a.tokens(self.ctx.cfg.chip).into_iter().find(|t| t.starts_with('b')).unwrap(),
                _ => unreachable!(),
            }
        }
    }
}
