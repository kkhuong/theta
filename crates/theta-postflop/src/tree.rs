//! Heads-up postflop game tree: configuration, building, node paths.
//!
//! Money model: `pot` is the pot at the root (dead money for this tree). `invested[p]` is what
//! player `p` has put in since the root. Player 0 = OOP acts first on every street.
//! A player's payoff at a leaf is what they take from the pot minus what they put in since the
//! root, so the two payoffs always sum to `pot`.

use std::collections::HashMap;
use std::sync::Arc;

use crate::arena::{Arena, NodeArena, NodeBox, Row, Seq};
use crate::cards::{board_str, card_str, mask_of, Card};
use crate::eval::eval;

pub const OOP: usize = 0;
pub const IP: usize = 1;

/// A node's board: up to five cards, stored inline (theta-cards' `BoardCards`).
pub use theta_cards::cards::BoardCards as Board;

/// Bet menu for one player on one street. Sizes are % of the pot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreetSizes {
    /// Bets when nobody has bet yet on this street.
    pub bet: Vec<f64>,
    /// Raises: % of the pot after calling.
    pub raise: Vec<f64>,
    /// OOP only: a lead into the previous street's aggressor. None = same as `bet`.
    pub donk: Option<Vec<f64>>,
    /// Always offer an all-in.
    pub allin: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeConfig {
    pub board: Vec<Card>,
    pub pot: f64,
    pub eff_stack: f64,
    /// [player][street] with street 0 = flop, 1 = turn, 2 = river.
    pub sizes: [[StreetSizes; 3]; 2],
    /// Bets and raises per street (the first bet counts as one).
    pub cap: u32,
    /// A bet leaving less than this fraction of the pot behind becomes an all-in.
    pub allin_threshold: f64,
    /// Live-game wager caps on every street (Washington rules and the like); all off by default.
    pub caps: StreetCaps,
    /// Bet and raise totals are rounded to multiples of this many chips (default 1: whole
    /// chips, as Pio). 0.01 sizes a 10-chip pot's 75 % bet at exactly 7.5. Paths name a
    /// fractional size with two decimals (`b7.50`).
    pub chip_unit: f64,
}

/// Bet caps of live cash games, the postflop half of theta-preflop's `tree::caps::StreetCaps`
/// with the same semantics, in chips:
///
/// - `max_bet`: the largest bet, and the largest raise *increment* over the street's largest
///   bet (a $300 cap: bet 300, raise to 600, re-raise to 900);
/// - `max_bet_total`: the largest total a player may have bet on the street;
/// - `max_raises`: raises allowed after the opening bet (WA: bet + 3 raises); every raise
///   counts, an all-in for less too;
/// - `bet_increment`: bet and raise totals are multiples of it (the nearest one, but at least
///   the smallest legal raise rounded up and at most the cap rounded down);
/// - `min_bet`: smallest bet, and smallest raise increment over the street's largest bet.
///
/// Every size above the cap becomes the cap and equal sizes are kept once; an all-in is
/// offered only when the whole stack is within the cap (it then stays the exact stack).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StreetCaps {
    pub max_bet: Option<f64>,
    pub max_bet_total: Option<f64>,
    pub max_raises: Option<u32>,
    pub bet_increment: Option<f64>,
    pub min_bet: Option<f64>,
}

impl StreetCaps {
    pub fn is_off(&self) -> bool {
        *self == StreetCaps::default()
    }
}

impl Default for TreeConfig {
    fn default() -> Self {
        TreeConfig {
            board: vec![],
            pot: 0.0,
            eff_stack: 0.0,
            sizes: Default::default(),
            cap: 4,
            allin_threshold: 0.0,
            caps: StreetCaps::default(),
            chip_unit: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Fold,
    Check,
    Call,
    /// Bet or raise; the value is the actor's total for this street after the action.
    Bet(f64),
}

impl Action {
    pub fn token(&self) -> String {
        match self {
            Action::Fold => "f".into(),
            Action::Check | Action::Call => "c".into(),
            Action::Bet(x) => format!("b{}", fmt_chips(*x)),
        }
    }
    pub fn label(&self) -> String {
        match self {
            Action::Fold => "FOLD".into(),
            Action::Check => "CHECK".into(),
            Action::Call => "CALL".into(),
            Action::Bet(x) => format!("BET {}", fmt_chips(*x)),
        }
    }
}

pub fn fmt_chips(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{}", x.round() as i64)
    } else {
        format!("{:.2}", x)
    }
}

/// Node and storage counts of a tree (`Builder::count`, `Game::estimate`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeCount {
    /// Decision nodes on the flop, turn and river.
    pub action: [u64; 3],
    pub chance: u64,
    pub fold: u64,
    pub showdown: u64,
    /// Regret (and strategy-sum) entries: actions x hands of the acting player, summed.
    pub entries: u64,
    /// Bytes of node metadata (`crate::arena::NodeArena`): node bodies, child slots, action
    /// lists and chance cards, alignment included.
    pub meta_bytes: u64,
}

impl TreeCount {
    pub fn nodes(&self) -> u64 {
        self.action.iter().sum::<u64>() + self.chance + self.fold + self.showdown
    }
    fn times(self, k: u64) -> TreeCount {
        TreeCount {
            action: self.action.map(|x| x * k),
            chance: self.chance * k,
            fold: self.fold * k,
            showdown: self.showdown * k,
            entries: self.entries * k,
            meta_bytes: self.meta_bytes * k,
        }
    }
}

impl std::ops::AddAssign for TreeCount {
    fn add_assign(&mut self, o: TreeCount) {
        for i in 0..3 {
            self.action[i] += o.action[i];
        }
        self.chance += o.chance;
        self.fold += o.fold;
        self.showdown += o.showdown;
        self.entries += o.entries;
        self.meta_bytes += o.meta_bytes;
    }
}

/// Per-river-board showdown data: hand strengths and the order to sweep them in.
pub struct Showdown {
    pub strength: [Vec<u32>; 2],
    /// Hand indices that don't touch the board, weakest first.
    pub order: [Vec<u32>; 2],
    /// `(strength + 1, hand index)` for the hands in `order`, weakest first, with sentinels
    /// `(0, 0)` in front and `(u32::MAX, u32::MAX)` at the end (postflop-solver's layout), so
    /// the fast showdown sweep needs no bounds checks.
    pub items: [Vec<ShowItem>; 2],
}

/// One hand in a showdown sweep: strength + 1 (0 and u32::MAX are the sentinels), its index in
/// the player's hand list, and its two cards (so the sweep needs no second lookup).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowItem {
    pub strength: u32,
    pub index: u16,
    pub cards: [u8; 2],
}

pub struct ActionNode {
    pub player: usize,
    /// The node's actions and its children (one per action), in the tree's node arena
    /// (`crate::arena::NodeArena`, depth-first order).
    pub actions: Seq<Action>,
    pub children: Seq<Node>,
    /// `actions.len() * hands[player]`, action-major: rows of the tree's arenas
    /// (`crate::arena`, depth-first order).
    pub regrets: Row<f32>,
    pub strat_sum: Row<f32>,
    pub pot: f64,
    pub invested: [f64; 2],
    pub board: Board,
    /// The decision's number: depth-first pre-order of the built tree, from 0 at the root (a
    /// stable key for state kept beside the tree, e.g. Pio compatibility's).
    pub id: u32,
    /// Whole-node lock (`lock_node` / `lock_line` / `lock_up_to`). DCFR leaves
    /// `regrets` and `strat_sum` as they were and keeps playing the regret-match.
    /// Flag bit 0. It wins over `combo_lock` in `show_locked_combos`.
    pub locked: bool,
    /// Pio compatibility's state of the decision (combo lock, incentives, the v4 walks' rows):
    /// `None` until a UPI command or a Pio walk sets one (theta's own solves never do), so a
    /// decision pays one pointer for it. The fields are as before, one level down.
    pub pio: Option<Box<PioNode>>,
    /// `mark_node` sets node-flag bit `0x20000`. Nothing in DCFR reads it.
    pub marked: bool,
    /// `kill_branch` sets flag bit `0x10000` (`DEAD_BRANCH`). DCFR does not read it.
    pub dead_branch: bool,
    /// 16-bit regrets and strategy sums while `Game::set_compression(true)` is on; `regrets` and
    /// `strat_sum` are then empty. Only the fast DCFR and the `*_fast` readers accept it.
    pub(crate) packed: Option<Box<Packed>>,
    /// The rare per-decision settings (strategy lock, frozen hands, incentives): one pointer, `None`
    /// on almost every decision.
    pub(crate) extra: Option<Box<NodeExtra>>,
}

/// A decision's rare settings (`ActionNode::extra`), kept out of line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeExtra {
    /// Per-combo strategy lock of the fast DCFR (`Game::lock_strategy`).
    pub(crate) lock: Option<NodeLock>,
    /// Hands (of the acting player, in the game's hand order) that do not learn: they keep playing
    /// their regret match and their regrets and strategy sums stay as they are. theta-pio sets it from
    /// Pio's `combo_lock_node` bytes. A strategy lock wins over it.
    pub(crate) frozen: Option<Vec<bool>>,
    /// One number per action: the acting player's value of each action gains incentive x the hand's
    /// matchup before the regret update (Pio's `set_incentives_node`, theta's least-exploitable
    /// frequency fit). The readers (EVs, best responses) never see it.
    pub(crate) incentives: Option<Vec<f32>>,
}

/// The hands of a decision that do not learn: its strategy lock's mask, else its frozen hands. On
/// the `extra` field alone, so a kernel can hold it while it writes the node's rows.
#[inline]
pub(crate) fn learn_mask(extra: &Option<Box<NodeExtra>>) -> Option<&[bool]> {
    let e = extra.as_deref()?;
    e.lock.as_ref().map(|l| &l.mask[..]).or(e.frozen.as_deref())
}

/// A decision's strategy lock, on the `extra` field alone (see `learn_mask`).
#[inline]
pub(crate) fn lock_of(extra: &Option<Box<NodeExtra>>) -> Option<&NodeLock> {
    extra.as_deref().and_then(|e| e.lock.as_ref())
}

impl ActionNode {
    /// The per-combo strategy lock (`Game::lock_strategy`).
    #[inline]
    pub fn strategy_lock(&self) -> Option<&NodeLock> {
        self.extra.as_deref().and_then(|e| e.lock.as_ref())
    }

    /// The hands that do not learn (`NodeExtra::frozen`).
    #[inline]
    pub fn frozen(&self) -> Option<&[bool]> {
        self.extra.as_deref().and_then(|e| e.frozen.as_deref())
    }

    /// The per-action incentives (`NodeExtra::incentives`).
    #[inline]
    pub fn incentives(&self) -> Option<&[f32]> {
        self.extra.as_deref().and_then(|e| e.incentives.as_deref())
    }

    /// Set or clear the hands that do not learn (one flag per hand of the acting player).
    pub fn set_frozen(&mut self, frozen: Option<Vec<bool>>) {
        self.edit_extra(|e| e.frozen = frozen);
    }

    /// Set or clear the per-action incentives (one per action; the caller checks the length).
    pub fn set_incentives_row(&mut self, incentives: Option<Vec<f32>>) {
        self.edit_extra(|e| e.incentives = incentives);
    }

    pub(crate) fn set_strategy_lock(&mut self, lock: Option<NodeLock>) {
        self.edit_extra(|e| e.lock = lock);
    }

    pub(crate) fn take_strategy_lock(&mut self) -> Option<NodeLock> {
        let mut lock = None;
        self.edit_extra(|e| lock = e.lock.take());
        lock
    }

    fn edit_extra(&mut self, f: impl FnOnce(&mut NodeExtra)) {
        let e = self.extra.get_or_insert_with(Default::default);
        f(e);
        if **e == NodeExtra::default() {
            self.extra = None;
        }
    }
}

impl ActionNode {
    /// A decision outside a built tree (tests, tools): unlocked, f32 storage, id 0.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        player: usize,
        actions: Seq<Action>,
        children: Seq<Node>,
        regrets: Row<f32>,
        strat_sum: Row<f32>,
        pot: f64,
        invested: [f64; 2],
        board: Board,
    ) -> ActionNode {
        ActionNode {
            player,
            actions,
            children,
            regrets,
            strat_sum,
            pot,
            invested,
            board,
            id: 0,
            locked: false,
            pio: None,
            marked: false,
            dead_branch: false,
            packed: None,
            extra: None,
        }
    }
}

/// A decision's Pio-compatibility state (`ActionNode::pio`), kept out of line: theta's kernels never
/// read it.
#[derive(Default)]
pub struct PioNode {
    /// Combo mask (`combo_lock_node`) when flag bit 7 is set and bit 0 is
    /// clear. `None` is bit 7 clear. 1326 low bytes. theta's kernels read the
    /// same lock as `ActionNode::frozen` (theta-pio sets both).
    /// A v4 walk skips a hand whose byte is nonzero and still plays it.
    pub combo_lock: Option<Vec<u8>>,
    /// Packed `v4_small` row for two through sixteen actions. `auto` and
    /// `v4_small` build store the equal pack. A later visit stores it when
    /// build did not. DCFR does not read it. One child, and seventeen or
    /// more actions, stay `None`.
    pub v4: Option<Box<V4Small>>,
    /// f32 planes for `iterate_v4_large`. `None` until that walk visits a
    /// node with two through sixteen actions. DCFR does not read it.
    pub v4_large: Option<Box<V4Large>>,
}

/// A strategy lock on one decision: hands with `mask[h]` play `strategy` (action-major,
/// `actions x hands` of the acting player) and never update; the others keep learning.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeLock {
    pub strategy: Vec<f32>,
    pub mask: Vec<bool>,
}

thread_local! {
    /// Set by [`build_without_sums`]: trees built on this thread get no strategy sums.
    static NO_SUMS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` (which builds a game, e.g. a UPI `build_tree`) with f32 trees built without strategy
/// sums: the low-memory mode (`KernelOptions::last_iterate`) then never allocates them, so the
/// peak memory is half the solver state from the start. Call `Game::set_kernel_options` with
/// `last_iterate` on the game before iterating.
pub fn build_without_sums<R>(f: impl FnOnce() -> R) -> R {
    let before = NO_SUMS.with(|x| x.replace(true));
    let r = f();
    NO_SUMS.with(|x| x.set(before));
    r
}

/// postflop-solver's compressed storage: regrets as i16 and strategy sums as u16, each
/// scaled so the node's largest magnitude maps to the type's maximum.
#[derive(Clone, Debug)]
pub(crate) struct Packed {
    pub regrets: Row<i16>,
    pub strat: Row<u16>,
    pub regret_scale: f32,
    pub strat_scale: f32,
}

impl Packed {
    /// Encode `regrets` and `strat` into this node's rows (in place when the lengths agree).
    pub fn store(&mut self, regrets: &[f32], strat: &[f32]) {
        if self.regrets.len() != regrets.len() {
            self.regrets = Row::zeros(regrets.len());
        }
        if self.strat.len() != strat.len() {
            self.strat = Row::zeros(strat.len());
        }
        self.store_regrets(regrets);
        self.store_strat(strat);
    }

    pub fn store_regrets(&mut self, src: &[f32]) {
        let scale = src.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let enc = if scale > 0.0 { i16::MAX as f32 / scale } else { 0.0 };
        if stochastic_rounding() {
            let seed = dither_seed(scale, src);
            for (i, (d, &x)) in self.regrets.iter_mut().zip(src).enumerate() {
                let y = x * enc;
                *d = (y + dither(seed, i)).floor().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            }
        } else {
            for (d, &x) in self.regrets.iter_mut().zip(src) {
                *d = (x * enc).round() as i16;
            }
        }
        self.regret_scale = scale;
    }

    pub fn store_strat(&mut self, src: &[f32]) {
        let scale = src.iter().fold(0.0f32, |m, &x| m.max(x));
        let enc = if scale > 0.0 { u16::MAX as f32 / scale } else { 0.0 };
        if stochastic_strategy() {
            let seed = dither_seed(scale, src);
            for (i, (d, &x)) in self.strat.iter_mut().zip(src).enumerate() {
                let y = x * enc;
                *d = (y + dither(seed, i)).floor().clamp(0.0, u16::MAX as f32) as u16;
            }
        } else {
            for (d, &x) in self.strat.iter_mut().zip(src) {
                *d = (x * enc).round() as u16;
            }
        }
        self.strat_scale = scale;
    }

    pub fn load_regrets(&self, dst: &mut [f32]) {
        let dec = self.regret_scale / i16::MAX as f32;
        for (d, &x) in dst.iter_mut().zip(&self.regrets) {
            *d = x as f32 * dec;
        }
    }

    pub fn load_strat(&self, dst: &mut [f32]) {
        let dec = self.strat_scale / u16::MAX as f32;
        for (d, &x) in dst.iter_mut().zip(&self.strat) {
            *d = x as f32 * dec;
        }
    }
}

/// 0 off, 1 regrets and strategy sums, 2 strategy sums only, 255 not set yet (read
/// `THETA_STOCHASTIC_ROUNDING`: "1" / "on" for 1, "strategy" for 2).
static STOCHASTIC: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

fn stochastic_mode() -> u8 {
    let m = STOCHASTIC.load(std::sync::atomic::Ordering::Relaxed);
    if m != 255 {
        return m;
    }
    let m = match std::env::var("THETA_STOCHASTIC_ROUNDING").as_deref() {
        Ok("1") | Ok("on") | Ok("true") => 1,
        Ok("strategy") => 2,
        _ => 0,
    };
    STOCHASTIC.store(m, std::sync::atomic::Ordering::Relaxed);
    m
}

/// 16-bit storage rounds stochastically (reproducibly: the dither is a hash of the entry's index
/// and of its row's state, so a run gives the same bits on any thread count) instead of to the
/// nearest step.
/// Off by default (also `THETA_STOCHASTIC_ROUNDING=1`): measured in
/// results/stochastic_rounding_2026-12-14/README.md (16-bit with round-to-nearest stalls, then
/// diverges, below ~0.05 % of the pot on a turn spot; with stochastic rounding it follows f32).
pub fn set_stochastic_rounding(on: bool) {
    STOCHASTIC.store(on as u8, std::sync::atomic::Ordering::Relaxed);
}

/// Stochastic rounding of the strategy sums only (the regrets round to the nearest step).
pub fn set_stochastic_rounding_strategy_only(on: bool) {
    STOCHASTIC.store(if on { 2 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
}

fn stochastic_rounding() -> bool {
    stochastic_mode() == 1
}

fn stochastic_strategy() -> bool {
    stochastic_mode() != 0
}

/// A row's dither seed: from its scale and first and last values, which change every iteration,
/// so the same state always draws the same numbers (reproducible on any thread count).
#[inline]
fn dither_seed(scale: f32, src: &[f32]) -> u64 {
    let a = src.first().map_or(0, |x| x.to_bits()) as u64;
    let b = src.last().map_or(0, |x| x.to_bits()) as u64;
    let mut z = (scale.to_bits() as u64) << 32 ^ a ^ b.rotate_left(17) ^ 0x9E37_79B9_7F4A_7C15;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z ^ (z >> 27)
}

/// A uniform number in [0, 1) for entry `i` of a row (one multiply: Weyl sequence + mix).
#[inline]
fn dither(seed: u64, i: usize) -> f32 {
    let z = seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xD1B5_4A32_D192_ED03);
    (z >> 40) as f32 * (1.0 / (1u64 << 24) as f32)
}

/// Packed row used by `iterate_v4_small` for two through sixteen actions.
///
/// `front_*` is the strategy the next iteration plays. `anchor_*` is the
/// second copy. For two actions each hand is one u16 and a byte, and an
/// even row is u16 `65535` with byte `0`. For three through sixteen actions
/// each hand stores `n_act - 1` u16s (action-major) and a byte: the byte
/// names the large action and the words are the other probabilities, in
/// action order. An even row stores the pack of `1/n_act` with byte `0`.
/// `bf` is one halfword per action per hand, action-major, and starts at 0.
/// `g` starts at 0.
#[derive(Clone, Debug)]
pub struct V4Small {
    pub front_word: Vec<u16>,
    pub front_byte: Vec<u8>,
    pub anchor_word: Vec<u16>,
    pub anchor_byte: Vec<u8>,
    pub bf: Vec<u16>,
    pub g: f32,
}

/// Row for `iterate_v4_large`. Two through sixteen use the callees.
/// Seventeen or more use the same plane layout in the inline body.
///
/// `(3A - 2)` planes of `n` floats: front actions `0..A-2`, running `x` for
/// every action, then anchor actions `0..A-2`. The last action is
/// `max(1 - sum, 0)` and is not stored. A fresh row is front = anchor =
/// `1/A` and `x` = 0, the fill of `0x1401977f0`.
#[derive(Clone, Debug)]
pub struct V4Large {
    pub planes: Vec<f32>,
}

pub struct ChanceNode {
    pub cards: Seq<Card>,
    pub children: Seq<Node>,
    /// Cards dealt here that are not built (`BuildOptions::isomorphic`, postflop-solver's suit
    /// isomorphism): each is a suit swap of a built card, whose subtree stands for it with the
    /// hands' suits swapped. Empty in a full tree (`Game::new`). Not in `cards` / `children`.
    pub mirrors: Seq<Mirror>,
    /// 1 / number of cards that can come for a fixed pair of hands.
    pub weight: f64,
    pub board: Board,
    /// `mark_node` sets node-flag bit `0x20000` on whatever node the path finds.
    pub marked: bool,
    /// `kill_branch` sets flag bit `0x10000` (`DEAD_BRANCH`). DCFR does not read it.
    pub dead_branch: bool,
}

/// A card of a chance node that is not built: its subtree is `children[rep]`'s with the two
/// suits of `SUIT_PAIRS[pair]` swapped (cards and hands).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mirror {
    pub card: Card,
    pub rep: usize,
    pub pair: u8,
}

/// The suit pairs `(low, high)` that suit permutations are indexed by.
pub const SUIT_PAIRS: [(u8, u8); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

/// Swap the suits of `pair` in card `c`.
pub fn swap_suits(c: Card, (s1, s2): (u8, u8)) -> Card {
    let s = c & 3;
    let t = if s == s1 { s2 } else if s == s2 { s1 } else { s };
    (c & !3) | t
}

/// For each of `cards` (dealt to `board`): `Some((index in cards of its representative, suit
/// pair))` when it is the image of a lower-suited card under a swap of two suits that fixes the
/// board (same ranks in both suits) and both ranges (`sym[pair]`), else `None` (postflop-solver's
/// isomorphism). The representative is always a `None` card.
pub fn iso_mirrors(board: &[Card], cards: &[Card], sym: &[bool; 6]) -> Vec<Option<(usize, u8)>> {
    let mut ranks = [0u16; 4];
    for &c in board {
        ranks[(c & 3) as usize] |= 1 << (c >> 2);
    }
    cards
        .iter()
        .map(|&c| {
            let s = c & 3;
            for low in 0..s {
                let pair = SUIT_PAIRS.iter().position(|&x| x == (low, s)).unwrap();
                if ranks[low as usize] == ranks[s as usize] && sym[pair] {
                    let twin = (c & !3) | low;
                    if let Some(j) = cards.iter().position(|&x| x == twin) {
                        return Some((j, pair as u8));
                    }
                }
            }
            None
        })
        .collect()
}

pub enum Node {
    /// Bodies in the tree's node arena (`crate::arena::NodeBox`, owned like a `Box`).
    Action(NodeBox<ActionNode>),
    Chance(NodeBox<ChanceNode>),
    Fold {
        folder: usize,
        pot: f64,
        invested: [f64; 2],
        marked: bool,
        dead_branch: bool,
    },
    Showdown {
        pot: f64,
        invested: [f64; 2],
        table: Arc<Showdown>,
        marked: bool,
        dead_branch: bool,
    },
}

impl Node {
    /// Pio's qword at `node+0`. Bit 31 is the packed `v4` row and bit 30 is
    /// `v4_large`. Bit 31 stays null until `auto` or `v4_small` build, or a
    /// visit, stores the pack. Bit 30 stays null until a visit stores it.
    /// Any other flag uses the float block allocated with the node.
    pub fn payload_qword_is_null(&self, flags: u64) -> bool {
        let Node::Action(a) = self else {
            return true;
        };
        if flags & 0x8000_0000 != 0 {
            a.pio.as_ref().is_none_or(|p| p.v4.is_none())
        } else if flags & 0x4000_0000 != 0 {
            a.pio.as_ref().is_none_or(|p| p.v4_large.is_none())
        } else {
            false
        }
    }

    pub fn count(&self) -> (usize, usize) {
        // (nodes, strategy entries)
        match self {
            Node::Action(a) => a.children.iter().fold((1, a.regrets.len()), |(n, e), c| {
                let (cn, ce) = c.count();
                (n + cn, e + ce)
            }),
            Node::Chance(ch) => ch.children.iter().fold((1, 0), |(n, e), c| {
                let (cn, ce) = c.count();
                (n + cn, e + ce)
            }),
            _ => (1, 0),
        }
    }
}

#[derive(Clone)]
struct State {
    board: Board,
    invested: [f64; 2],
    street_bet: [f64; 2],
    to_act: usize,
    bets_this_street: u32,
    /// Who made the last bet or raise on the previous street (for donk bets).
    last_aggressor_prev: Option<usize>,
    last_aggressor: Option<usize>,
    acted: [bool; 2],
    /// Size of the street's last bet or raise increment (0 before the first bet).
    last_inc: f64,
}

pub struct Builder<'a> {
    pub cfg: &'a TreeConfig,
    pub hands: &'a [Vec<(Card, Card)>; 2],
    showdowns: HashMap<u64, Arc<Showdown>>,
    compressed: bool,
    /// Suit pairs both ranges are symmetric under: build only one card of each isomorphic class.
    iso: Option<[bool; 6]>,
    /// The tree's storage while `build` runs (`crate::arena`).
    store: Option<Store>,
    /// The tree's node metadata while `build` runs (`crate::arena::NodeArena`).
    nodes: Option<NodeArena>,
    /// The next decision's `ActionNode::id`.
    next_id: u32,
}

/// The arenas `Builder::build` hands rows out of: regrets and strategy sums (f32), or the 16-bit
/// pair. Each decision's two rows sit at the same offset of their two arenas.
enum Store {
    F32 { regrets: Arena<f32>, sums: Option<Arena<f32>> },
    Packed { regrets: Arena<i16>, sums: Arena<u16> },
}

impl<'a> Builder<'a> {
    pub fn new(cfg: &'a TreeConfig, hands: &'a [Vec<(Card, Card)>; 2]) -> Self {
        Builder {
            cfg,
            hands,
            showdowns: HashMap::new(),
            compressed: false,
            iso: None,
            store: None,
            nodes: None,
            next_id: 0,
        }
    }

    /// Build only one turn / river card of each suit-isomorphic class (`ChanceNode::mirrors`):
    /// `sym[pair]` says both ranges are symmetric under the swap of `SUIT_PAIRS[pair]`. `None`
    /// (the default) builds every card. Applies to `count` too.
    pub fn isomorphic(mut self, sym: Option<[bool; 6]>) -> Self {
        self.iso = sym.filter(|s| s.iter().any(|&x| x));
        self
    }

    /// Cards to build at a deal to `board` and the mirrors of the others.
    fn deal_cards(&self, board: &[Card]) -> (Vec<Card>, Vec<Mirror>) {
        let used = mask_of(board);
        let all: Vec<Card> = (0..52u8).filter(|c| used & (1u64 << c) == 0).collect();
        let Some(sym) = &self.iso else {
            return (all, vec![]);
        };
        let reps = iso_mirrors(board, &all, sym);
        let mut index = vec![usize::MAX; all.len()];
        let mut built = vec![];
        for (i, r) in reps.iter().enumerate() {
            if r.is_none() {
                index[i] = built.len();
                built.push(all[i]);
            }
        }
        let mirrors = reps
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.map(|(j, pair)| Mirror { card: all[i], rep: index[j], pair }))
            .collect();
        (built, mirrors)
    }

    /// Build with 16-bit storage (`Game::set_compression`) from the start, so the f32
    /// vectors are never allocated.
    pub fn compressed(mut self, on: bool) -> Self {
        self.compressed = on;
        self
    }

    pub fn build(&mut self) -> Node {
        // One allocation per arena for the whole tree: `count` is exact (a short count only
        // costs a further block, `Arena::SPILL`).
        // The node metadata too: one chunk, depth-first (`crate::arena::NodeArena`).
        let count = self.count();
        let entries = count.entries as usize;
        self.store = Some(if self.compressed {
            Store::Packed { regrets: Arena::with_capacity(entries), sums: Arena::with_capacity(entries) }
        } else {
            let sums = (!NO_SUMS.with(|f| f.get())).then(|| Arena::with_capacity(entries));
            Store::F32 { regrets: Arena::with_capacity(entries), sums }
        });
        self.nodes = Some(NodeArena::with_capacity(count.meta_bytes as usize));
        self.next_id = 0;
        let root = self.build_root();
        debug_assert_eq!(self.nodes.as_ref().map(|n| n.used() as u64), Some(count.meta_bytes), "meta_bytes is exact");
        self.store = None;
        self.nodes = None;
        root
    }

    /// The tree's node arena while `build` runs.
    fn nodes(&mut self) -> &mut NodeArena {
        self.nodes.as_mut().expect("build sets the node arena")
    }

    /// Node-metadata bytes of a decision with `actions` actions (`TreeCount::meta_bytes`): its
    /// body, its actions and its children's slots, in that order (all 8-byte aligned).
    fn decision_bytes(actions: usize) -> u64 {
        (std::mem::size_of::<ActionNode>() + actions * (std::mem::size_of::<Action>() + std::mem::size_of::<Node>())) as u64
    }

    /// The same for a chance node: body, cards (padded to 8 bytes), mirrors, children's slots.
    fn chance_bytes(cards: usize, mirrors: usize) -> u64 {
        let pad = std::mem::align_of::<Mirror>().max(std::mem::align_of::<Node>());
        (std::mem::size_of::<ChanceNode>()
            + cards.next_multiple_of(pad)
            + mirrors * std::mem::size_of::<Mirror>()
            + cards * std::mem::size_of::<Node>()) as u64
    }

    fn build_root(&mut self) -> Node {
        let s = State {
            board: Board::new(&self.cfg.board),
            invested: [0.0; 2],
            street_bet: [0.0; 2],
            to_act: OOP,
            bets_this_street: 0,
            last_aggressor_prev: None,
            last_aggressor: None,
            acted: [false; 2],
            last_inc: 0.0,
        };
        self.action(s)
    }

    fn street(board: &[Card]) -> usize {
        board.len() - 3
    }

    fn remaining(&self, s: &State, p: usize) -> f64 {
        self.cfg.eff_stack - s.invested[p]
    }

    fn pot_now(&self, s: &State) -> f64 {
        self.cfg.pot + s.invested[0] + s.invested[1]
    }

    /// Turn a wanted street total into a legal one: whole chips, all-in when (nearly) the stack.
    fn clamp_total(&self, s: &State, p: usize, total: f64, after_pot: f64) -> f64 {
        let max_total = s.street_bet[p] + self.remaining(s, p);
        let unit = if self.cfg.chip_unit > 0.0 { self.cfg.chip_unit } else { 1.0 };
        let mut t = if unit == 1.0 {
            total.round().max(s.street_bet[p] + 1.0)
        } else {
            ((total / unit).round() * unit).max(s.street_bet[p] + unit)
        };
        let behind = max_total - t;
        if t >= max_total || behind < self.cfg.allin_threshold * (after_pot + (t - s.street_bet[p]))
        {
            t = max_total;
        }
        t
    }

    fn action(&mut self, s: State) -> Node {
        let p = s.to_act;
        let actions = self.menu(&s);
        let n = actions.len() * self.hands[p].len();
        // The node's rows before its children's: depth-first pre-order in the arenas.
        let (regrets, strat_sum, packed) = match self.store.as_mut().expect("build sets the store") {
            Store::F32 { regrets, sums } => (regrets.row(n), sums.as_mut().map_or_else(Row::new, |a| a.row(n)), None),
            Store::Packed { regrets, sums } => (
                Row::new(),
                Row::new(),
                Some(Box::new(Packed { regrets: regrets.row(n), strat: sums.row(n), regret_scale: 0.0, strat_scale: 0.0 })),
            ),
        };
        // Then the body, its actions and its children's slots, then each child's subtree.
        let id = self.next_id;
        self.next_id += 1;
        let body = self.nodes().reserve::<ActionNode>();
        let acts = self.nodes().seq(actions.iter().copied());
        let mut children = self.nodes().reserve_seq::<Node>(actions.len());
        for &a in &actions {
            let c = self.after(&s, a);
            children.push(c);
        }
        Node::Action(body.init(ActionNode {
            player: p,
            actions: acts,
            children: children.finish(),
            regrets,
            strat_sum,
            pot: self.cfg.pot,
            invested: s.invested,
            board: s.board,
            id,
            locked: false,
            pio: None,
            marked: false,
            dead_branch: false,
            packed,
            extra: None,
        }))
    }

    /// Node and storage counts of the tree `build` would make, without building it (each
    /// street's subtree is counted once and multiplied by the cards that can come).
    pub fn count(&self) -> TreeCount {
        let s = State {
            board: Board::new(&self.cfg.board),
            invested: [0.0; 2],
            street_bet: [0.0; 2],
            to_act: OOP,
            bets_this_street: 0,
            last_aggressor_prev: None,
            last_aggressor: None,
            acted: [false; 2],
            last_inc: 0.0,
        };
        self.count_action(&s)
    }

    fn count_action(&self, s: &State) -> TreeCount {
        let p = s.to_act;
        let actions = self.menu(s);
        let mut c = TreeCount::default();
        c.action[Self::street(&s.board)] += 1;
        c.entries += (actions.len() * self.hands[p].len()) as u64;
        c.meta_bytes += Self::decision_bytes(actions.len());
        for &a in &actions {
            let o = 1 - p;
            let mut n = s.clone();
            n.acted[p] = true;
            c += match a {
                Action::Fold => TreeCount { fold: 1, ..Default::default() },
                Action::Check if !n.acted[o] => {
                    n.to_act = o;
                    self.count_action(&n)
                }
                Action::Check => self.count_street_end(&n),
                Action::Call => {
                    let facing = (s.street_bet[o] - s.street_bet[p]).min(self.remaining(s, p));
                    n.invested[p] += facing;
                    n.street_bet[p] += facing;
                    self.count_street_end(&n)
                }
                Action::Bet(total) => {
                    n.invested[p] += total - s.street_bet[p];
                    n.street_bet[p] = total;
                    n.bets_this_street += 1;
                    n.last_aggressor = Some(p);
                    n.last_inc = total - s.street_bet[o].max(0.0);
                    n.to_act = o;
                    self.count_action(&n)
                }
            };
        }
        c
    }

    fn count_street_end(&self, s: &State) -> TreeCount {
        if s.board.len() == 5 {
            return TreeCount { showdown: 1, ..Default::default() };
        }
        let allin = self.remaining(s, 0) <= 0.0 || self.remaining(s, 1) <= 0.0;
        let next = |card: Card| {
            let mut n = s.clone();
            n.board.push(card);
            n.street_bet = [0.0; 2];
            n.bets_this_street = 0;
            n.last_aggressor_prev = s.last_aggressor;
            n.last_aggressor = None;
            n.acted = [false; 2];
            n.last_inc = 0.0;
            n.to_act = OOP;
            if allin { self.count_street_end(&n) } else { self.count_action(&n) }
        };
        let mut c = if self.iso.is_none() {
            // Every card's subtree has the same shape: count one, multiply.
            let used = mask_of(&s.board);
            let cards = 52 - s.board.len() as u64;
            let card = (0..52u8).find(|c| used & (1u64 << c) == 0).unwrap();
            let mut c = next(card).times(cards);
            c.meta_bytes += Self::chance_bytes(cards as usize, 0);
            c
        } else {
            // Built cards only; below a turn card the river's classes depend on that card.
            let (built, mirrors) = self.deal_cards(&s.board);
            let mut c = TreeCount { meta_bytes: Self::chance_bytes(built.len(), mirrors.len()), ..Default::default() };
            if s.board.len() == 4 {
                let k = built.len() as u64;
                c += next(built[0]).times(k);
            } else {
                for card in built {
                    c += next(card);
                }
            }
            c
        };
        c.chance += 1;
        c
    }

    /// The actions offered at `s` (bet menu, cap, duplicates merged, live-game caps).
    fn menu(&self, s: &State) -> Vec<Action> {
        let p = s.to_act;
        let o = 1 - p;
        let street = Self::street(&s.board);
        let menu = &self.cfg.sizes[p][street];
        let facing = s.street_bet[o] - s.street_bet[p];
        let pot_now = self.pot_now(s);
        let max_total = s.street_bet[p] + self.remaining(s, p);
        let mut actions = Vec::new();
        if facing <= 0.0 {
            actions.push(Action::Check);
            if self.remaining(s, p) > 0.0 && s.bets_this_street < self.cfg.cap {
                let donk = p == OOP && s.last_aggressor_prev == Some(IP) && s.bets_this_street == 0;
                let sizes = if donk {
                    menu.donk.as_ref().unwrap_or(&menu.bet)
                } else {
                    &menu.bet
                };
                for &pct in sizes {
                    actions.push(Action::Bet(self.clamp_total(
                        s,
                        p,
                        s.street_bet[p] + pct / 100.0 * pot_now,
                        pot_now,
                    )));
                }
                if menu.allin {
                    actions.push(Action::Bet(max_total));
                }
            }
        } else {
            actions.push(Action::Fold);
            actions.push(Action::Call);
            let can_raise = self.remaining(s, p) > facing
                && self.remaining(s, o) > 0.0
                && s.bets_this_street < self.cfg.cap;
            if can_raise {
                let after_call = pot_now + facing;
                for &pct in &menu.raise {
                    let want = s.street_bet[o] + pct / 100.0 * after_call;
                    let t = self.clamp_total(s, p, want, pot_now);
                    if t > s.street_bet[o] {
                        actions.push(Action::Bet(t));
                    }
                }
                if menu.allin {
                    actions.push(Action::Bet(max_total));
                }
            }
        }
        // Drop duplicate sizes; a raise can't exceed what the opponent can call: cap at all-in.
        let mut seen: Vec<Action> = Vec::new();
        for a in actions {
            if !seen
                .iter()
                .any(|b| matches!((a, b), (Action::Bet(x), Action::Bet(y)) if (x - y).abs() < 1e-9))
            {
                seen.push(a);
            }
        }
        self.apply_caps(s, seen)
    }

    /// Live-game caps (`TreeConfig::caps`) on the bet and raise totals of one decision.
    fn apply_caps(&self, s: &State, actions: Vec<Action>) -> Vec<Action> {
        let caps = &self.cfg.caps;
        if caps.is_off() {
            return actions;
        }
        let p = s.to_act;
        let o = 1 - p;
        let (passive, sizes): (Vec<Action>, Vec<f64>) = {
            let mut passive = vec![];
            let mut sizes = vec![];
            for a in actions {
                match a {
                    Action::Bet(t) => sizes.push(t),
                    other => passive.push(other),
                }
            }
            (passive, sizes)
        };
        if sizes.is_empty() {
            return passive;
        }
        let all_in = s.street_bet[p] + self.remaining(s, p);
        let largest = s.street_bet[o].max(s.street_bet[p]);
        let unit = if self.cfg.chip_unit > 0.0 { self.cfg.chip_unit } else { 1.0 };
        // `bets_this_street` counts the opening bet and every raise after it.
        let mut top = if caps.max_raises.is_some_and(|max| s.bets_this_street > max) {
            None
        } else {
            let mut top = all_in;
            if let Some(by) = caps.max_bet {
                top = top.min(largest + by);
            }
            if let Some(total) = caps.max_bet_total {
                top = top.min(total);
            }
            Some(top)
        };
        // Smallest legal bet or raise total: one chip, or a full raise of the last increment.
        let mut low = largest + s.last_inc.max(unit);
        if let Some(by) = caps.min_bet {
            low = low.max(largest + by);
        }
        if top.is_some_and(|t| t < low.min(all_in) && t != all_in) {
            top = None;
        }
        let Some(top) = top else {
            return passive;
        };
        let step = caps.bet_increment.filter(|&x| x > 0.0).unwrap_or(unit);
        let (lo, hi) = ((low / step - 1e-9).ceil() * step, (top / step + 1e-9).floor() * step);
        let mut out: Vec<f64> = sizes
            .into_iter()
            .filter_map(|x| {
                if x >= top && top == all_in {
                    return Some(all_in);
                }
                let nearest = ((x.min(top) / step) + 0.5).floor() * step;
                (lo <= hi).then(|| nearest.clamp(lo, hi))
            })
            .collect();
        out.sort_by(|a, b| a.partial_cmp(b).unwrap());
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        passive.into_iter().chain(out.into_iter().map(Action::Bet)).collect()
    }

    fn after(&mut self, s: &State, a: Action) -> Node {
        let p = s.to_act;
        let o = 1 - p;
        let mut n = s.clone();
        n.acted[p] = true;
        match a {
            Action::Fold => Node::Fold {
                folder: p,
                pot: self.cfg.pot,
                invested: s.invested,
                marked: false,
                dead_branch: false,
            },
            Action::Check => {
                if n.acted[o] {
                    self.street_end(n)
                } else {
                    n.to_act = o;
                    self.action(n)
                }
            }
            Action::Call => {
                let facing = (s.street_bet[o] - s.street_bet[p]).min(self.remaining(s, p));
                n.invested[p] += facing;
                n.street_bet[p] += facing;
                self.street_end(n)
            }
            Action::Bet(total) => {
                let add = total - s.street_bet[p];
                n.invested[p] += add;
                n.street_bet[p] = total;
                n.bets_this_street += 1;
                n.last_aggressor = Some(p);
                n.last_inc = total - s.street_bet[o].max(0.0);
                n.to_act = o;
                self.action(n)
            }
        }
    }

    fn street_end(&mut self, s: State) -> Node {
        if s.board.len() == 5 {
            let table = self.showdown(&s.board);
            return Node::Showdown {
                pot: self.cfg.pot,
                invested: s.invested,
                table,
                marked: false,
                dead_branch: false,
            };
        }
        let allin = self.remaining(&s, 0) <= 0.0 || self.remaining(&s, 1) <= 0.0;
        let (cards, mirrors) = self.deal_cards(&s.board);
        let weight = 1.0 / (52 - s.board.len() - 4) as f64;
        // Body, cards, mirrors and the children's slots first (pre-order), then each subtree.
        let body = self.nodes().reserve::<ChanceNode>();
        let card_seq = self.nodes().seq(cards.iter().copied());
        let mirror_seq = self.nodes().seq(mirrors);
        let mut children = self.nodes().reserve_seq::<Node>(cards.len());
        for &c in &cards {
            let mut n = s.clone();
            n.board.push(c);
            n.street_bet = [0.0; 2];
            n.bets_this_street = 0;
            n.last_aggressor_prev = s.last_aggressor;
            n.last_aggressor = None;
            n.acted = [false; 2];
            n.last_inc = 0.0;
            n.to_act = OOP;
            children.push(if allin {
                self.street_end(n)
            } else {
                self.action(n)
            });
        }
        Node::Chance(body.init(ChanceNode {
            cards: card_seq,
            children: children.finish(),
            mirrors: mirror_seq,
            weight,
            board: s.board,
            marked: false,
            dead_branch: false,
        }))
    }

    fn showdown(&mut self, board: &[Card]) -> Arc<Showdown> {
        let key = mask_of(board);
        if let Some(t) = self.showdowns.get(&key) {
            return t.clone();
        }
        let mut strength: [Vec<u32>; 2] = [vec![], vec![]];
        let mut order: [Vec<u32>; 2] = [vec![], vec![]];
        let mut seven = [0u8; 7];
        seven[..5].copy_from_slice(board);
        for p in 0..2 {
            for (i, &(a, b)) in self.hands[p].iter().enumerate() {
                if key & (1u64 << a | 1u64 << b) != 0 {
                    strength[p].push(0);
                    continue;
                }
                seven[5] = a;
                seven[6] = b;
                strength[p].push(eval(&seven));
                order[p].push(i as u32);
            }
            let st = &strength[p];
            order[p].sort_by_key(|&i| st[i as usize]);
        }
        let items = [0, 1].map(|p| {
            let mut v = Vec::with_capacity(order[p].len() + 2);
            let item = |strength: u32, index: u16, cards: [u8; 2]| ShowItem { strength, index, cards };
            v.push(item(0, 0, [0, 0]));
            v.extend(order[p].iter().map(|&i| {
                let (a, b) = self.hands[p][i as usize];
                item(strength[p][i as usize] + 1, i as u16, [a, b])
            }));
            v.push(item(u32::MAX, 0, [0, 0]));
            v
        });
        let t = Arc::new(Showdown { strength, order, items });
        self.showdowns.insert(key, t.clone());
        t
    }
}

/// Follow a node path such as `r:0:c:b50:2c:c`. Tokens after `r:0` are `f`, `c`,
/// `bN`, and dealt cards. `bN` is the larger of the two chip shorts on the child.
pub fn find<'n>(root: &'n Node, path: &str) -> Result<&'n Node, String> {
    let toks = path_tokens(path)?;
    let mut n = root;
    for t in toks {
        n = step(n, &t).ok_or_else(|| missing(n, &t, path))?;
    }
    Ok(n)
}

pub fn find_mut<'n>(root: &'n mut Node, path: &str) -> Result<&'n mut Node, String> {
    let toks = path_tokens(path)?;
    let mut n = root;
    for t in toks {
        let idx = child_index(n, &t).ok_or_else(|| missing(n, &t, path))?;
        n = match n {
            Node::Action(a) => &mut a.children[idx],
            Node::Chance(c) => &mut c.children[idx],
            _ => unreachable!(),
        };
    }
    Ok(n)
}

/// The error for a token `t` that names no child of `n`; a card left out by suit isomorphism
/// says which card stands for it.
pub fn missing(n: &Node, t: &str, path: &str) -> String {
    if let Node::Chance(c) = n {
        if let Some(m) = c.mirrors.iter().find(|m| card_str(m.card).eq_ignore_ascii_case(t)) {
            return format!(
                "'{t}' in path '{path}' is not built (suit isomorphism: it is {} with the suits swapped); \
                 use that card, or Game::expand_isomorphic()",
                card_str(c.cards[m.rep])
            );
        }
    }
    format!("no child '{t}' in path '{path}'")
}

/// The tokens of a node path after `r:0`.
pub fn path_tokens(path: &str) -> Result<Vec<String>, String> {
    let mut it = path.split(':');
    if it.next() != Some("r") || it.next() != Some("0") {
        return Err(format!("node path must start with r:0 ('{path}')"));
    }
    Ok(it.filter(|s| !s.is_empty()).map(String::from).collect())
}

/// Index of the child named `t` (`child_id` token or dealt card).
pub fn child_index(n: &Node, t: &str) -> Option<usize> {
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .position(|c| child_id(a.invested, c) == t),
        Node::Chance(c) => c
            .cards
            .iter()
            .position(|&x| card_str(x).eq_ignore_ascii_case(t)),
        _ => None,
    }
}

fn step<'n>(n: &'n Node, t: &str) -> Option<&'n Node> {
    let i = child_index(n, t)?;
    match n {
        Node::Action(a) => Some(&a.children[i]),
        Node::Chance(c) => Some(&c.children[i]),
        _ => None,
    }
}

/// Child tokens of a node (for `show_children`).
pub fn child_tokens(n: &Node) -> Vec<String> {
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .map(|c| child_id(a.invested, c))
            .collect(),
        Node::Chance(c) => c.cards.iter().map(|&x| card_str(x)).collect(),
        _ => vec![],
    }
}

fn chip_short(x: f64) -> u32 {
    x.round().clamp(0.0, 65535.0) as u32
}

/// `show_effective_stack` when the dword at `*(node+8)+8` is 0.
///
/// A decision is the max over every child. A chance follows child 0.
/// A fold or showdown is the unsigned max of its two chip shorts.
/// An empty decision is 0.
pub fn effective_stack_word(n: &Node) -> u32 {
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .map(effective_stack_word)
            .max()
            .unwrap_or(0),
        Node::Chance(c) => c.children.first().map(effective_stack_word).unwrap_or(0),
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => {
            chip_short(invested[0]).max(chip_short(invested[1]))
        }
    }
}

fn child_invested(n: &Node) -> [f64; 2] {
    match n {
        Node::Action(a) => a.invested,
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => *invested,
        Node::Chance(c) => c.children.first().map(child_invested).unwrap_or([0.0, 0.0]),
    }
}

fn child_chips(n: &Node) -> [u32; 2] {
    match n {
        Node::Action(a) => [chip_short(a.invested[0]), chip_short(a.invested[1])],
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => {
            [chip_short(invested[0]), chip_short(invested[1])]
        }
        Node::Chance(c) => c.children.first().map(child_chips).unwrap_or([0, 0]),
    }
}

/// `0x14002bc30` names a child `b%d` of the larger short when the shorts change
/// the lead, `c` when the two shorts are equal, and `f` on an unequal fold.
/// The shorts are the chips invested since the root.
pub fn child_id(parent_invested: [f64; 2], child: &Node) -> String {
    let whole = |x: f64| (x - x.round()).abs() < 1e-9 && x.round() <= 65535.0;
    let exact = child_invested(child);
    if !(parent_invested.iter().chain(&exact).all(|&x| whole(x))) {
        // Fractional chips (`TreeConfig::chip_unit` below 1): the same rule on the exact amounts.
        let (parent, chips) = (parent_invested, exact);
        let eq = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let bet = if parent[0] <= parent[1] + 1e-9 {
            if chips[1] < chips[0] - 1e-9 {
                true
            } else if !eq(parent[0], parent[1]) {
                false
            } else {
                chips[1] > chips[0] + 1e-9
            }
        } else {
            chips[1] > chips[0] + 1e-9
        };
        let fold = matches!(child, Node::Fold { .. });
        return if bet && !fold {
            format!("b{}", fmt_chips(chips[0].max(chips[1])))
        } else if eq(chips[0], chips[1]) {
            "c".into()
        } else if fold {
            "f".into()
        } else {
            String::new()
        };
    }
    let parent = [chip_short(parent_invested[0]), chip_short(parent_invested[1])];
    let chips = child_chips(child);
    let bet = if parent[0] <= parent[1] {
        if chips[1] < chips[0] {
            true
        } else if parent[0] != parent[1] {
            false
        } else {
            chips[1] > chips[0]
        }
    } else {
        chips[1] > chips[0]
    };
    let fold = matches!(child, Node::Fold { .. });
    if bet && !fold {
        format!("b{}", chips[0].max(chips[1]))
    } else if chips[0] == chips[1] {
        "c".into()
    } else if fold {
        "f".into()
    } else {
        String::new()
    }
}

pub fn describe(n: &Node) -> String {
    match n {
        Node::Action(a) => format!(
            "{} {} pot {} invested {} {}",
            if a.player == OOP { "OOP_DEC" } else { "IP_DEC" },
            board_str(&a.board),
            fmt_chips(a.pot),
            fmt_chips(a.invested[0]),
            fmt_chips(a.invested[1])
        ),
        Node::Chance(c) => format!("CHANCE {} {} cards", board_str(&c.board), c.cards.len()),
        Node::Fold { folder, .. } => format!(
            "END_NODE {} folds",
            if *folder == OOP { "OOP" } else { "IP" }
        ),
        Node::Showdown { .. } => "END_NODE showdown".into(),
    }
}

#[cfg(test)]
mod cap_tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;

    fn river(caps: StreetCaps, stack: f64) -> crate::Game {
        let mut cfg = TreeConfig {
            board: parse_board("Kh 7d 2c 5s 9h").unwrap(),
            pot: 100.0,
            eff_stack: stack,
            cap: 10,
            caps,
            ..Default::default()
        };
        for p in 0..2 {
            cfg.sizes[p][2] = StreetSizes { bet: vec![50.0, 150.0], raise: vec![100.0], donk: None, allin: true };
        }
        let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
        crate::Game::new(cfg, [&r, &r]).unwrap()
    }

    /// (largest increment over the facing bet, most wagers in a line, every total a multiple of `step`).
    fn scan(n: &Node, wagers: u32, step: f64, out: &mut (f64, u32, bool)) {
        if let Node::Action(a) = n {
            let largest = a.invested[0].max(a.invested[1]);
            for (act, c) in a.actions.iter().zip(&a.children) {
                if let Action::Bet(t) = act {
                    out.0 = out.0.max(t - largest);
                    out.1 = out.1.max(wagers + 1);
                    out.2 &= (t / step - (t / step).round()).abs() < 1e-9;
                    scan(c, wagers + 1, step, out);
                } else {
                    scan(c, wagers, step, out);
                }
            }
        }
    }

    #[test]
    fn washington_caps_limit_wagers() {
        let caps = StreetCaps { max_bet: Some(300.0), max_raises: Some(3), bet_increment: Some(5.0), ..Default::default() };
        let g = river(caps, 5000.0);
        let mut s = (0.0, 0, true);
        scan(&g.root, 0, 5.0, &mut s);
        assert!(s.0 <= 300.0 + 1e-9, "largest increment {}", s.0);
        assert_eq!(s.1, 4, "bet + 3 raises");
        assert!(s.2, "totals are $5 multiples");
        // Without caps the same menu goes far past both limits.
        let g = river(StreetCaps::default(), 5000.0);
        let mut s = (0.0, 0, true);
        scan(&g.root, 0, 1.0, &mut s);
        assert!(s.0 > 300.0 && s.1 > 4);
    }

    #[test]
    fn short_stack_all_in_within_the_cap_stays_exact() {
        let caps = StreetCaps { max_bet: Some(300.0), bet_increment: Some(5.0), ..Default::default() };
        let g = river(caps, 233.0);
        let Node::Action(a) = &g.root else { panic!() };
        assert!(a.actions.contains(&Action::Bet(233.0)), "{:?}", a.actions);
    }

    #[test]
    fn total_cap_stops_raises() {
        let caps = StreetCaps { max_bet_total: Some(100.0), ..Default::default() };
        let g = river(caps, 5000.0);
        let Node::Action(a) = &g.root else { panic!() };
        // Bets 50 and 150 -> 50 and 100; all-in -> 100.
        assert_eq!(a.actions, vec![Action::Check, Action::Bet(50.0), Action::Bet(100.0)]);
        let Node::Action(b) = &a.children[2] else { panic!() };
        assert_eq!(b.actions, vec![Action::Check, Action::Bet(50.0), Action::Bet(100.0)].iter().copied().filter(|_| false).chain([Action::Fold, Action::Call]).collect::<Vec<_>>());
    }
}
