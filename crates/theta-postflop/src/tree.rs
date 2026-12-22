//! Heads-up postflop game tree: configuration, building, node paths.
//!
//! Money model: `pot` is the pot at the root (dead money for this tree). `invested[p]` is what
//! player `p` has put in since the root. Player 0 = OOP acts first on every street.
//! A player's payoff at a leaf is what they take from the pot minus what they put in since the
//! root, so the two payoffs always sum to `pot`.

use std::collections::HashMap;
use std::sync::Arc;

use crate::arena::{Arena, NodeArena, NodeBox, Row, Seq, SharedSeq};
use crate::rivers::{Child, ChildMut, Rivers, Run, Shape};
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
    /// Raises: % of the pot after calling. The first raise (raise level 1), and every raise level
    /// when `reraise` is empty.
    pub raise: Vec<f64>,
    /// Raise sizes of the later raise levels (% of the pot after calling): `reraise[0]` for the
    /// re-raise (level 2), `reraise[1]` for the raise after it (level 3), ...; the last list repeats
    /// for every deeper level. Empty (the default): `raise` at every level, as before raise levels
    /// existed. An empty list at a level offers no sized raise there (only the all-in, if `allin`).
    pub reraise: Vec<Vec<f64>>,
    /// OOP only: a lead into the previous street's aggressor. None = same as `bet`.
    pub donk: Option<Vec<f64>>,
    /// Always offer an all-in.
    pub allin: bool,
}

impl StreetSizes {
    /// The raise sizes at raise `level` (1 = the first raise, facing the street's opening bet; 2 =
    /// the re-raise; ...): `raise` at level 1, then `reraise` with its last list repeating.
    pub fn raise_sizes(&self, level: u32) -> &[f64] {
        match self.reraise.len() {
            0 => &self.raise,
            _ if level <= 1 => &self.raise,
            n => &self.reraise[(level as usize - 2).min(n - 1)],
        }
    }

    /// Sets the raise sizes of raise `level` (1 = `raise`) and, while no deeper level is set, of
    /// every level below it in the tree. Levels skipped between the deepest one set so far and `level`
    /// get the sizes they have now (copied), so set the levels in order (`raise` first) to have
    /// them follow later changes.
    pub fn set_raise_level(&mut self, level: u32, sizes: Vec<f64>) {
        if level <= 1 {
            self.raise = sizes;
            return;
        }
        let i = level as usize - 2;
        while self.reraise.len() < i {
            let now = self.raise_sizes(self.reraise.len() as u32 + 2).to_vec();
            self.reraise.push(now);
        }
        if i < self.reraise.len() {
            self.reraise[i] = sizes;
        } else {
            self.reraise.push(sizes);
        }
    }
}

/// Bet menus that vary by runout and by line (`TreeConfig::runout`), as GTO Wizard's library trees pick one river
/// size per player per runout. Empty (the default): every runout and line uses `TreeConfig::sizes`, the tree of
/// before.
///
/// A rule names a street (turn or river), optionally the cards dealt after the tree's board (`cards`, turn first;
/// `None` = any card) and optionally the line (`line`: the node path's action tokens since the root, chance cards
/// left out, as `tree::find` writes them: `c` check or call, `b<chips>` a bet or raise named by the bettor's chips
/// since the root). The **first** rule that matches a decision's street, runout and line gives its menus; a player
/// the rule leaves out (`sizes[p]` `None`), and every decision no rule matches, keeps `TreeConfig::sizes`.
///
/// Suit isomorphism stays exact: a card is built as the mirror of another only when every menu below it matches
/// under the suit swap. A tree with rules builds every river card's subtree on its own (no shared river subtrees,
/// `CompactLevers::share`), since the cards' river menus differ.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunoutSizes {
    pub rules: Vec<RunoutRule>,
}

/// One rule of `RunoutSizes`.
#[derive(Clone, Debug, PartialEq)]
pub struct RunoutRule {
    /// 1 = the turn, 2 = the river.
    pub street: usize,
    /// The cards dealt after the tree's board up to this street, turn first (a turn root's river rule: the river
    /// card); `None` = any card. Shorter than the runout: the cards after it are any.
    pub cards: Vec<Option<Card>>,
    /// The line: action tokens since the root (`["c", "c"]`, `["b170", "c"]`); `None` = any line.
    pub line: Option<Vec<String>>,
    /// The stack-to-pot ratio when the street begins (chips behind / pot), `[low, high)`; `None` = any. GTO Wizard's
    /// library picks its river sizes by it (`theta-study`'s `tree_preset: "gtow_library"`). A rule with an SPR range
    /// names no cards (`RunoutSizes::check`), so suit isomorphism stays exact.
    pub spr: Option<(f64, f64)>,
    /// The street's menu per player (OOP, IP); `None` keeps `TreeConfig::sizes`.
    pub sizes: [Option<StreetSizes>; 2],
}

impl RunoutSizes {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Checks the rules against a tree whose board has `board_len` cards: streets after the board's, runouts no
    /// longer than the cards still to come.
    pub fn check(&self, board_len: usize) -> Result<(), String> {
        for (i, r) in self.rules.iter().enumerate() {
            if !(1..=2).contains(&r.street) || r.street + 3 <= board_len {
                return Err(format!("runout rule {i}: street {} is not dealt after a {board_len}-card board (1 = turn, 2 = river)", r.street));
            }
            if r.cards.len() > r.street + 3 - board_len {
                return Err(format!("runout rule {i}: {} cards for a street with {} dealt after the board", r.cards.len(), r.street + 3 - board_len));
            }
            if let Some((lo, hi)) = r.spr {
                if r.cards.iter().any(Option::is_some) {
                    return Err(format!("runout rule {i}: a rule with an SPR range names no cards"));
                }
                if !(lo >= 0.0 && lo < hi) {
                    return Err(format!("runout rule {i}: SPR range [{lo}, {hi}) is empty or negative"));
                }
            }
        }
        Ok(())
    }
}

/// A line's hash (`State::line`): FNV-1a over its action tokens.
fn line_mix(h: u64, token: &str) -> u64 {
    let mut h = h;
    for b in token.bytes().chain(std::iter::once(b':')) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

const LINE_ROOT: u64 = 0xcbf2_9ce4_8422_2325;

/// The line's hash of a list of tokens (a rule's `line`).
fn line_hash(tokens: &[String]) -> u64 {
    tokens.iter().fold(LINE_ROOT, |h, t| line_mix(h, t))
}

/// `RunoutSizes` indexed for the builder: rules that name the line and every card in a hash map, the rest scanned
/// in order; the first matching rule wins either way.
struct RunoutIndex {
    rules: Vec<RunoutRule>,
    lines: Vec<Option<u64>>,
    exact: HashMap<(usize, u64, u64), usize>,
    wild: Vec<usize>,
    /// Every line a rule names, and one no rule names (for the suit-isomorphism check).
    line_set: Vec<u64>,
    /// One SPR from every stretch between the rules' SPR limits (for the suit-isomorphism check).
    sprs: Vec<f64>,
    root_len: usize,
}

/// Runout cards as a key (up to two cards, in order).
fn cards_key(cards: &[Card]) -> u64 {
    cards.iter().fold(0u64, |k, &c| (k << 8) | (c as u64 + 1))
}

impl RunoutIndex {
    fn new(r: &RunoutSizes, root_len: usize) -> RunoutIndex {
        let lines: Vec<Option<u64>> = r.rules.iter().map(|x| x.line.as_deref().map(line_hash)).collect();
        let mut exact = HashMap::new();
        let mut wild = vec![];
        for (i, x) in r.rules.iter().enumerate() {
            let full = x.street + 3 - root_len.min(x.street + 3);
            match (lines[i], x.cards.iter().copied().collect::<Option<Vec<Card>>>()) {
                (Some(h), Some(cs)) if cs.len() == full && x.spr.is_none() => {
                    exact.entry((x.street, h, cards_key(&cs))).or_insert(i);
                }
                _ => wild.push(i),
            }
        }
        let mut line_set: Vec<u64> = lines.iter().flatten().copied().collect();
        line_set.sort_unstable();
        line_set.dedup();
        line_set.push(line_mix(LINE_ROOT, "\u{0}no rule names this line"));
        // The limits themselves (`[low, high)`), and one below them all.
        let mut sprs: Vec<f64> = r.rules.iter().filter_map(|x| x.spr).flat_map(|(lo, hi)| [lo, hi]).chain([-1.0]).collect();
        sprs.sort_unstable_by(f64::total_cmp);
        sprs.dedup();
        RunoutIndex { rules: r.rules.clone(), lines, exact, wild, line_set, sprs, root_len }
    }

    /// The first rule for `street` (1 turn, 2 river) at line `line` on `board` (the whole board so far), with the
    /// street's starting SPR `spr`.
    fn rule(&self, street: usize, line: u64, board: &[Card], spr: f64) -> Option<&RunoutRule> {
        let run = &board[self.root_len.min(board.len())..];
        let hit = self.exact.get(&(street, line, cards_key(run))).copied();
        let wild = self.wild.iter().copied().take_while(|&i| hit.is_none_or(|h| i < h)).find(|&i| {
            let x = &self.rules[i];
            x.street == street
                && self.lines[i].is_none_or(|h| h == line)
                && x.cards.len() <= run.len()
                && x.cards.iter().zip(run).all(|(w, &c)| w.is_none_or(|w| w == c))
                && x.spr.is_none_or(|(lo, hi)| spr >= lo && spr < hi)
        });
        wild.or(hit).map(|i| &self.rules[i])
    }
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
    /// Per street (flop, turn, river): a bet or raise that puts in at least this share of the
    /// player's chips behind becomes all-in (GTO Wizard's all-in threshold: 0.65 in its library on
    /// the flop and turn). 0 (the default): off, the tree of before.
    pub allin_commit: [f64; 3],
    /// Menus that vary by runout and line (`RunoutSizes`; GTO Wizard's per-runout sizes). Empty (the default):
    /// `sizes` everywhere.
    pub runout: RunoutSizes,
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
            allin_commit: [0.0; 3],
            runout: RunoutSizes::default(),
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
}

/// A menu's identity for sharing its action list (`Builder::action_list`): per action its total's bits for a bet or
/// raise, else a code no bet total has (a NaN pattern).
fn menu_key(actions: &[Action]) -> Vec<u64> {
    actions
        .iter()
        .map(|a| match a {
            Action::Fold => u64::MAX,
            Action::Check => u64::MAX - 1,
            Action::Call => u64::MAX - 2,
            Action::Bet(x) => x.to_bits(),
        })
        .collect()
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
    /// `entries` of the decisions on the flop, turn and river (they sum to `entries`).
    pub street_entries: [u64; 3],
    /// Bytes of node metadata (`crate::arena::NodeArena`): node bodies, child slots, action
    /// lists and chance cards, alignment included.
    pub meta_bytes: u64,
    /// Actions of each player's river decisions, summed (the river rows' count of `actions`), and how many of those
    /// decisions have an odd number of actions (an 8-bit row of odd length ends in a half word).
    pub river_acts: [u64; 2],
    pub river_odd: [u64; 2],
    /// River entries the compact storage keeps: without the hands each river board blocks (`Live`), and the 16-bit
    /// words they take (two codes per word, a row's odd last code alone). Exact for a full tree; for an isomorphic
    /// one (fewer runouts built) the average over every runout.
    pub river_kept: u64,
    pub river_words: u64,
    /// `meta_bytes` of a compact build (`build_compact`): each river deal's subtrees shared (`crate::rivers`: a shape,
    /// each card's scales and rows' handles), an 8-bit body per river decision that is not shared (a river root's).
    pub meta_compact: u64,
}

impl TreeCount {
    pub fn nodes(&self) -> u64 {
        self.action.iter().sum::<u64>() + self.chance + self.fold + self.showdown
    }

    /// The 16-bit words of the compact storage's river rows with every hand (`CompactLevers::trim` off; two codes per
    /// word, a row's odd last code alone), `hands` per player: exact, for a full or an isomorphic tree.
    pub fn river_words_full(&self, hands: [usize; 2]) -> u64 {
        let w: u64 = (0..2).map(|p| self.river_acts[p] * hands[p] as u64 + self.river_odd[p] * (hands[p] as u64 % 2)).sum();
        w / 2
    }

    /// The compact storage's river words (`river_words` with `trim`, else `river_words_full`) and node metadata
    /// (`meta_compact` with `share`, else every river decision with its 8-bit body) under `levers`, for a count
    /// made without the compact storage (`Builder::count` of a builder that is not compact).
    pub fn compact_parts(&self, hands: [usize; 2], levers: CompactLevers) -> (u64, u64) {
        let words = if levers.trim { self.river_words } else { self.river_words_full(hands) };
        let meta = if levers.share { self.meta_compact } else { self.meta_bytes + self.action[2] * std::mem::size_of::<Packed>() as u64 };
        (words, meta)
    }
    fn times(self, k: u64) -> TreeCount {
        TreeCount {
            action: self.action.map(|x| x * k),
            chance: self.chance * k,
            fold: self.fold * k,
            showdown: self.showdown * k,
            entries: self.entries * k,
            street_entries: self.street_entries.map(|x| x * k),
            meta_bytes: self.meta_bytes * k,
            river_acts: self.river_acts.map(|x| x * k),
            river_odd: self.river_odd.map(|x| x * k),
            river_kept: self.river_kept * k,
            river_words: self.river_words * k,
            meta_compact: self.meta_compact * k,
        }
    }
}

impl std::ops::AddAssign for TreeCount {
    fn add_assign(&mut self, o: TreeCount) {
        for i in 0..3 {
            self.action[i] += o.action[i];
            self.street_entries[i] += o.street_entries[i];
        }
        self.chance += o.chance;
        self.fold += o.fold;
        self.showdown += o.showdown;
        self.entries += o.entries;
        self.meta_bytes += o.meta_bytes;
        for p in 0..2 {
            self.river_acts[p] += o.river_acts[p];
            self.river_odd[p] += o.river_odd[p];
        }
        self.river_kept += o.river_kept;
        self.river_words += o.river_words;
        self.meta_compact += o.meta_compact;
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
    /// (`crate::arena::NodeArena`, depth-first order). The action list is shared by every decision with the same
    /// menu (`SharedSeq`, immutable, a heap block per distinct menu: a built tree holds each menu once, 2026-12-18).
    pub actions: SharedSeq<Action>,
    pub children: Seq<Node>,
    /// `actions.len() * hands[player]`, action-major: rows of the tree's arenas
    /// (`crate::arena`, depth-first order).
    pub regrets: Row<f32>,
    pub strat_sum: Row<f32>,
    pub pot: f64,
    pub invested: [f64; 2],
    pub board: Board,
    /// The decision's number: depth-first pre-order of the built tree, from 0 at the root (the
    /// key of state kept beside the tree: theta-pio's per-decision Pio state).
    pub id: u32,
    /// Whole-node lock (`lock_node` / `lock_line` / `lock_up_to`). DCFR leaves
    /// `regrets` and `strat_sum` as they were and keeps playing the regret-match.
    /// Pio's flag bit 0; it wins over theta-pio's combo lock in `show_locked_combos`.
    pub locked: bool,
    /// 16-bit regrets and strategy sums while `Game::set_compression(true)` is on; `regrets` and
    /// `strat_sum` are then empty. Only the fast DCFR and the `*_fast` readers accept it. The body
    /// (row handles and scales) is in the node arena, right after the decision's own body (a
    /// compressed build), or in an arena of its own (`set_compression` on a built tree).
    pub(crate) packed: Option<NodeBox<Packed>>,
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
    /// The node's packed rows (16-bit or 8-bit storage) as (regret words, sum words, regret scale, sum scale), read
    /// only: benchmarks hash them (`examples/cubecl_bench.rs`).
    pub fn packed_words(&self) -> Option<(&[i16], &[u16], f32, f32)> {
        self.packed.as_deref().map(|pk| (&pk.regrets[..], &pk.strat[..], pk.regret_scale, pk.strat_scale))
    }

    /// The strategy sums as f32: `strat_sum` itself, or decoded from 16-bit or 8-bit storage (8-bit holds no sums:
    /// its regrets, the last iterate, stand for them; `Packed::load_strat`).
    pub fn sums(&self) -> std::borrow::Cow<'_, [f32]> {
        match self.packed.as_deref() {
            // Low memory, not parked: no sums, the regrets floored at 0 (the last iterate).
            None if self.strat_sum.is_empty() && !self.regrets.is_empty() => {
                let mut v: Vec<f32> = self.regrets.iter().map(|x| x.max(0.0)).collect();
                self.play_locked(&mut v);
                std::borrow::Cow::Owned(v)
            }
            None => std::borrow::Cow::Borrowed(&self.strat_sum[..]),
            Some(pk) => {
                let mut v = vec![0.0f32; pk.entries()];
                pk.load_strat(&mut v);
                self.play_locked(&mut v);
                std::borrow::Cow::Owned(v)
            }
        }
    }

    /// The nodelocked hands' rows of an action-major strategy: their nodelock. For storages whose rows do not hold it
    /// (8-bit and 16-bit rows, and regrets without sums).
    pub(crate) fn play_locked(&self, strategy: &mut [f32]) {
        if let Some(NodeLock { strategy: st, mask }) = self.strategy_lock() {
            for (row, lrow) in strategy.chunks_exact_mut(mask.len()).zip(st.chunks_exact(mask.len())) {
                for ((x, &l), _) in row.iter_mut().zip(lrow).zip(mask).filter(|(_, m)| **m) {
                    *x = l;
                }
            }
        }
    }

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
        if frozen.is_some() || self.extra.is_some() {
            self.edit_extra(|e| e.frozen = frozen);
        }
    }

    /// Set or clear the per-action incentives (one per action; the caller checks the length).
    pub fn set_incentives_row(&mut self, incentives: Option<Vec<f32>>) {
        if incentives.is_some() || self.extra.is_some() {
            self.edit_extra(|e| e.incentives = incentives);
        }
    }

    pub(crate) fn set_strategy_lock(&mut self, lock: Option<NodeLock>) {
        if lock.is_some() || self.extra.is_some() {
            self.edit_extra(|e| e.lock = lock);
        }
    }

    pub(crate) fn take_strategy_lock(&mut self) -> Option<NodeLock> {
        if self.extra.is_none() {
            return None;
        }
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
        actions: SharedSeq<Action>,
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
            packed: None,
            extra: None,
        }
    }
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

thread_local! {
    /// Set by [`build_compact`]: trees built on this thread get the compact storage.
    static COMPACT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` (which builds a game, e.g. a UPI `build_tree`) with trees built in the compact storage (speed pass
/// 2026-12-17): no strategy sums anywhere, f32 regrets on the flop and turn, 8-bit regrets on the river
/// (`crate::fp8`, 1 byte per entry). The river holds nearly all of a flop tree's entries (99.4 % of a GTO Wizard
/// flop tree's), so the solver state is about an eighth of f32 storage's and a quarter of 16-bit storage's. Solve it
/// with a variant whose regrets stay at or above 0 and the last iterate (`KernelOptions::last_iterate`, DCFR+:
/// `postflop_solve`'s `storage: "compact"`); exploitability is measured on the stored answer, so the accuracy a
/// solve reports is that of what it holds.
pub fn build_compact<R>(f: impl FnOnce() -> R) -> R {
    let before = COMPACT.with(|x| x.replace(true));
    let r = f();
    COMPACT.with(|x| x.set(before));
    r
}

/// The compact storage's two memory levers (results/compact_river_2026-12-19): `trim`, river rows without the hands
/// the turn and river cards block (`Live`); `share`, one river subtree shape per river deal (`crate::rivers`). Both
/// save memory and cost time per iteration, so a solve turns them on only when the compact tree does not fit its
/// memory limit without them (theta-study's `spots`, `compact_levers`); the default is off (the base speed path).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompactLevers {
    pub trim: bool,
    pub share: bool,
}

impl CompactLevers {
    pub const OFF: CompactLevers = CompactLevers { trim: false, share: false };
    pub const ON: CompactLevers = CompactLevers { trim: true, share: true };
    /// Every set of levers: off, share, trim, on (`estimate::Estimate::bytes_compact_levers`' order).
    pub const ALL: [CompactLevers; 4] =
        [Self::OFF, CompactLevers { trim: false, share: true }, CompactLevers { trim: true, share: false }, Self::ON];

    /// "off", "trim", "share" or "on" (both).
    pub fn name(self) -> &'static str {
        match (self.trim, self.share) {
            (false, false) => "off",
            (true, false) => "trim",
            (false, true) => "share",
            (true, true) => "on",
        }
    }

    pub fn parse(s: &str) -> Option<CompactLevers> {
        Some(match s {
            "off" => Self::OFF,
            "trim" => CompactLevers { trim: true, share: false },
            "share" => CompactLevers { trim: false, share: true },
            "on" | "both" => Self::ON,
            _ => return None,
        })
    }
}

thread_local! {
    /// Set by [`build_compact_with`]: the levers of compact trees built on this thread.
    static LEVERS: std::cell::Cell<CompactLevers> = const { std::cell::Cell::new(CompactLevers::OFF) };
}

/// [`build_compact`] with the memory levers `levers` (`CompactLevers`; `build_compact` alone: off).
pub fn build_compact_with<R>(levers: CompactLevers, f: impl FnOnce() -> R) -> R {
    let before = LEVERS.with(|x| x.replace(levers));
    let r = build_compact(f);
    LEVERS.with(|x| x.set(before));
    r
}

/// The levers a compact build on this thread gets (`build_compact_with`).
pub fn compact_levers() -> CompactLevers {
    LEVERS.with(|x| x.get())
}

thread_local! {
    /// Set by [`build_16bit`]: trees built on this thread get the 16-bit storage.
    static SIXTEEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` (which builds a game, e.g. a UPI `build_tree`) with trees built in the 16-bit storage
/// (`BuildOptions::compressed`, postflop-solver's i16 regrets and u16 strategy sums with a scale per decision: half
/// the f32 state, DCFR's average strategy kept): `postflop_solve`'s `storage: "16bit"`, and "auto" when f32 does not
/// fit the memory limit. The compact storage (`build_compact`) wins over it.
pub fn build_16bit<R>(f: impl FnOnce() -> R) -> R {
    let before = SIXTEEN.with(|x| x.replace(true));
    let r = f();
    SIXTEEN.with(|x| x.set(before));
    r
}

/// The hands of one player that a compact river decision's row leaves out (2026-12-19,
/// results/compact_river_2026-12-19): those holding a card dealt after the root (the turn or river card; the hand
/// lists already leave out the root board's). They never reach the decision (their reach is 0 below the deal), so
/// their regrets do nothing; the walk sees them as 0 (the uniform strategy) and their values are not kept.
/// One per river board and player, shared by every decision of that player on that board.
#[derive(Debug, PartialEq, Eq)]
pub struct Live {
    /// The player's hands: a full row's width.
    pub n: usize,
    /// The left-out hands' indices, ascending (at least one: a board that blocks none has no `Live`).
    pub blocked: Box<[u16]>,
}

impl Live {
    /// The left-out hands of `hands` on `board` (the hands holding a card of `board`), `None` if there are none.
    pub fn of(hands: &[(Card, Card)], board: &[Card]) -> Option<Live> {
        let mask = mask_of(board);
        let blocked: Box<[u16]> =
            hands.iter().enumerate().filter(|(_, &(a, b))| mask & (1u64 << a | 1u64 << b) != 0).map(|(i, _)| i as u16).collect();
        (!blocked.is_empty()).then(|| Live { n: hands.len(), blocked })
    }

    /// Hands kept: a stored row's width.
    #[inline]
    pub fn kept(&self) -> usize {
        self.n - self.blocked.len()
    }

    /// The kept hands of `src` (action-major rows of `n`) into `dst` (rows of `kept()`), in order.
    ///
    /// The runs between left-out hands are short (a river board leaves out about a sixth of a range, scattered), so
    /// a run of at most [`RUN`] values is copied as a fixed block of `RUN` (two vector moves, no call to `memcpy`):
    /// the values past the run's end are overwritten by the next runs, which start where it ends and are written
    /// after it, so every place ends up holding its own run's value ([`Live::gather_ref`], the plain copy, is the
    /// reference; results/cpu_speed_2026-12-20).
    pub fn gather<T: Copy>(&self, src: &[T], dst: &mut [T]) {
        let (n, k) = (self.n, self.kept());
        debug_assert!(src.len() % n == 0 && dst.len() == src.len() / n * k);
        let mut to = 0usize;
        for row in 0..src.len() / n {
            let mut from = row * n;
            for &b in self.blocked.iter() {
                let b = row * n + b as usize;
                run_copy(src, from, b - from, dst, to);
                to += b - from;
                from = b + 1;
            }
            run_copy(src, from, (row + 1) * n - from, dst, to);
            to += (row + 1) * n - from;
        }
    }

    /// [`Live::gather`] as first written (one `copy_from_slice` per run): its reference in tests.
    pub fn gather_ref<T: Copy>(&self, src: &[T], dst: &mut [T]) {
        let (n, k) = (self.n, self.kept());
        debug_assert!(src.len() % n == 0 && dst.len() == src.len() / n * k);
        for (s, d) in src.chunks_exact(n).zip(dst.chunks_exact_mut(k)) {
            let (mut from, mut to) = (0usize, 0usize);
            for &b in self.blocked.iter() {
                let b = b as usize;
                d[to..to + (b - from)].copy_from_slice(&s[from..b]);
                to += b - from;
                from = b + 1;
            }
            d[to..].copy_from_slice(&s[from..]);
        }
    }

    /// An 8-bit body's stored rows (`codes`, rows of `kept()` codes, `crate::fp8::encode_words`' layout) decoded with
    /// `scale` into `dst` (rows of `n`), the left-out hands 0: `crate::fp8::decode_words` and then [`Live::spread`]
    /// in one pass, the same values. Runs of at most [`RUN`] codes are decoded as a fixed block (as in
    /// [`Live::gather`]: what a block writes past its run is overwritten by the left-out hand's 0 and the next runs).
    pub fn decode_spread(&self, codes: &[i16], scale: f32, dst: &mut [f32]) {
        let (n, k) = (self.n, self.kept());
        debug_assert!(dst.len() % n == 0 && codes.len() == crate::fp8::words(dst.len() / n * k));
        BYTES.with(|b| {
            let mut b = b.borrow_mut();
            let stored = dst.len() / n * k;
            if b.len() < 2 * codes.len() {
                b.resize(2 * codes.len(), 0);
            }
            let bytes = &mut b[..2 * codes.len()];
            crate::fp8::unpack_into(codes, bytes);
            let bytes = &bytes[..stored];
            let mut j = 0usize;
            for row in 0..dst.len() / n {
                let mut from = row * n;
                for &h in self.blocked.iter() {
                    let h = row * n + h as usize;
                    run_decode(bytes, j, h - from, scale, dst, from);
                    j += h - from;
                    dst[h] = 0.0;
                    from = h + 1;
                }
                run_decode(bytes, j, (row + 1) * n - from, scale, dst, from);
                j += (row + 1) * n - from;
            }
        });
    }

    /// The inverse of `gather`, in place: `buf` (rows of `n`) holds the stored rows (rows of `kept()`) at its front;
    /// they are spread to their hands' places and the left-out hands set to `zero`. Rows and segments move from the
    /// last to the first, each to a place at or after its own, so nothing is overwritten before it is moved.
    pub fn spread<T: Copy>(&self, buf: &mut [T], zero: T) {
        let (n, k) = (self.n, self.kept());
        debug_assert!(buf.len() % n == 0);
        for a in (0..buf.len() / n).rev() {
            let mut s = a * k + k;
            let mut end = n;
            for &b in self.blocked.iter().rev() {
                let b = b as usize;
                let len = end - (b + 1);
                buf.copy_within(s - len..s, a * n + b + 1);
                s -= len;
                buf[a * n + b] = zero;
                end = b;
            }
            debug_assert_eq!(s - end, a * k);
            buf.copy_within(s - end..s, a * n);
        }
    }
}

/// The longest run [`Live::gather`] and [`Live::decode_spread`] move as one fixed block.
const RUN: usize = 8;

/// `dst[to..to + len] = src[from..from + len]`; a run of at most [`RUN`] as a block of `RUN` where both slices have
/// room (the values past `len` are left for the caller's later runs to overwrite).
#[inline(always)]
fn run_copy<T: Copy>(src: &[T], from: usize, len: usize, dst: &mut [T], to: usize) {
    if len <= RUN && from + RUN <= src.len() && to + RUN <= dst.len() {
        let block: &[T; RUN] = src[from..from + RUN].try_into().expect("RUN values");
        dst[to..to + RUN].copy_from_slice(block);
    } else {
        dst[to..to + len].copy_from_slice(&src[from..from + len]);
    }
}

/// `dst[to..to + len]` = the codes `codes[from..from + len]` decoded with `scale`; as [`run_copy`], a run of at most
/// [`RUN`] as a block where both slices have room.
#[inline(always)]
fn run_decode(codes: &[u8], from: usize, len: usize, scale: f32, dst: &mut [f32], to: usize) {
    if len <= RUN && from + RUN <= codes.len() && to + RUN <= dst.len() {
        let c: &[u8; RUN] = codes[from..from + RUN].try_into().expect("RUN codes");
        let d: &mut [f32; RUN] = (&mut dst[to..to + RUN]).try_into().expect("RUN values");
        for (x, &c) in d.iter_mut().zip(c) {
            *x = crate::fp8::decode_one(c) * scale;
        }
    } else {
        for (x, &c) in dst[to..to + len].iter_mut().zip(&codes[from..from + len]) {
            *x = crate::fp8::decode_one(c) * scale;
        }
    }
}

thread_local! {
    /// A gathered row's scratch (`Packed::store_regrets` with left-out hands).
    static GATHER: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
    /// A stored row's codes, one per byte (`Live::decode_spread`).
    static BYTES: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// postflop-solver's compressed storage: regrets as i16 and strategy sums as u16, each
/// scaled so the node's largest magnitude maps to the type's maximum.
#[derive(Clone, Debug)]
pub(crate) struct Packed {
    pub regrets: Row<i16>,
    pub strat: Row<u16>,
    pub regret_scale: f32,
    /// The strategy sums' scale; below 0 marks the compact storage's 8-bit body (`build_compact`): `regrets` then
    /// holds the row's 8-bit codes two per word (`crate::fp8::encode_words`, scale `regret_scale`), `-strat_scale`
    /// is the row's entry count (`actions x hands`), and there are no sums (`strat` is empty; the answer is the last
    /// iterate).
    pub strat_scale: f32,
    /// An 8-bit body's left-out hands (`Live`): the codes are then `actions x kept()`, the kept hands of each action
    /// in order; every reader and writer below spreads and gathers, so callers see full rows. `None`: every hand.
    pub live: Option<Arc<Live>>,
}

impl Packed {
    /// A 16-bit body with these rows.
    pub fn new16(regrets: Row<i16>, strat: Row<u16>) -> Packed {
        Packed { regrets, strat, regret_scale: 0.0, strat_scale: 0.0, live: None }
    }

    /// An 8-bit body of `entries` regrets (`actions x hands`) in `words` (`crate::fp8::words` of the stored entries:
    /// `entries`, or `actions x live.kept()` with left-out hands).
    pub fn new8(words: Row<i16>, entries: usize, live: Option<Arc<Live>>) -> Packed {
        debug_assert!(entries > 0 && entries < 1 << 24);
        let pk = Packed { regrets: words, strat: Row::new(), regret_scale: 0.0, strat_scale: -(entries as f32), live };
        debug_assert!(pk.live.as_ref().is_none_or(|l| entries % l.n == 0) && pk.regrets.len() == crate::fp8::words(pk.stored()));
        pk
    }

    /// Words an 8-bit body of `entries` regrets (rows of `n` hands) takes with `live`'s hands left out.
    pub fn words8(entries: usize, live: Option<&Live>) -> usize {
        crate::fp8::words(live.map_or(entries, |l| entries / l.n * l.kept()))
    }

    /// Entries an 8-bit body holds: `entries()`, less the left-out hands' (`live`).
    #[inline]
    pub fn stored(&self) -> usize {
        match &self.live {
            Some(l) => self.entries() / l.n * l.kept(),
            None => self.entries(),
        }
    }

    /// Whether this is the compact storage's 8-bit body.
    #[inline]
    pub fn is_fp8(&self) -> bool {
        self.strat_scale < 0.0
    }

    /// Regret entries (`actions x hands`).
    #[inline]
    pub fn entries(&self) -> usize {
        if self.is_fp8() {
            -self.strat_scale as usize
        } else {
            self.regrets.len()
        }
    }

    /// Whether this 8-bit body also holds strategy sums (`Game::enable_compact_sums`, storage `compact_avg`): `strat`
    /// is then `entries()` u16 sums followed by the sums' f32 scale in two words (low half first), so the 8-bit
    /// marker in `strat_scale` stays and every copy of `strat` carries the scale with it. Not with left-out hands.
    #[inline]
    pub fn has_sums8(&self) -> bool {
        self.is_fp8() && !self.strat.is_empty()
    }

    /// Give an 8-bit body zeroed strategy sums (`has_sums8`). Bodies with left-out hands (the trim lever) are refused.
    pub fn alloc_sums8(&mut self, row: Row<u16>) {
        assert!(self.is_fp8() && self.live.is_none(), "8-bit sums need an 8-bit body with every hand");
        assert_eq!(row.len(), self.entries() + 2);
        debug_assert!(row.iter().all(|&x| x == 0));
        self.strat = row;
    }

    /// The scale of an 8-bit body's sums (`has_sums8`).
    #[inline]
    fn sums8_scale(&self) -> f32 {
        let n = self.entries();
        f32::from_bits(self.strat[n] as u32 | (self.strat[n + 1] as u32) << 16)
    }

    /// Bytes of numbers held.
    pub fn bytes(&self) -> usize {
        2 * (self.regrets.len() + self.strat.len())
    }

    /// An 8-bit body's codes (`entries()` of them; a left-out hand's are 0).
    pub fn fp8_codes(&self) -> Vec<u8> {
        let mut codes = crate::fp8::unpack(&self.regrets, self.stored());
        if let Some(l) = &self.live {
            codes.resize(self.entries(), 0);
            l.spread(&mut codes, 0);
        }
        codes
    }

    /// Set an 8-bit body's codes (as many as it has entries; a left-out hand's are not kept) and scale.
    pub fn set_fp8_codes(&mut self, codes: &[u8], scale: f32) {
        debug_assert!(self.is_fp8() && codes.len() == self.entries());
        match &self.live {
            Some(l) => {
                let mut kept = vec![0u8; self.stored()];
                l.gather(codes, &mut kept);
                crate::fp8::pack(&kept, &mut self.regrets);
            }
            None => crate::fp8::pack(codes, &mut self.regrets),
        }
        self.regret_scale = scale;
    }

    /// Every regret and sum 0, as a new body's (an 8-bit body stays one: its marker is in `strat_scale`).
    pub(crate) fn zero(&mut self) {
        self.regrets.fill(0);
        self.strat.fill(0);
        self.regret_scale = 0.0;
        if !self.is_fp8() {
            self.strat_scale = 0.0;
        }
    }

    /// Encode `regrets` and `strat` into this node's rows (in place when the lengths agree). An 8-bit body keeps the
    /// regrets: `regrets`, or `strat` when the regrets are all 0 (a saved strategy: the last iterate is the
    /// normalised regrets, so the strategy stands for them); one with sums (`has_sums8`, storage compact_avg) keeps
    /// `strat` as its sums too (encoded again: to one step of the row's largest sum).
    pub fn store(&mut self, regrets: &[f32], strat: &[f32]) {
        if self.is_fp8() {
            let src = if regrets.iter().any(|&x| x > 0.0) || strat.len() != regrets.len() { regrets } else { strat };
            if src.len() == self.entries() {
                // Decoded codes (a save of a compact game) come back as the same codes; anything else is encoded.
                match crate::fp8::recover(src) {
                    Some((codes, scale)) => self.set_fp8_codes(&codes, scale),
                    None => self.store_regrets(src, 0),
                }
            }
            if self.has_sums8() && strat.len() == self.entries() {
                self.store_strat(strat);
            }
            return;
        }
        if self.regrets.len() != regrets.len() {
            self.regrets = Row::zeros(regrets.len());
        }
        if self.strat.len() != strat.len() {
            self.strat = Row::zeros(strat.len());
        }
        self.store_regrets(regrets, 0);
        self.store_strat(strat);
    }

    /// Encode the regrets. `n`, the acting player's hands (the rows' width), is used by the 8-bit body only (its
    /// per-hand guard, `crate::fp8::encode`; 0: none).
    pub fn store_regrets(&mut self, src: &[f32], n: usize) {
        if self.is_fp8() {
            let stored = self.stored();
            self.regret_scale = match self.live.as_deref() {
                // The kept hands' regrets, encoded as a row of `kept()` hands.
                Some(l) => GATHER.with(|g| {
                    let mut g = g.borrow_mut();
                    g.resize(stored, 0.0);
                    l.gather(src, &mut g);
                    crate::fp8::encode_words(&g, if n > 0 { l.kept() } else { 0 }, &mut self.regrets)
                }),
                None => crate::fp8::encode_words(src, n, &mut self.regrets),
            };
            return;
        }
        let scale = src.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let enc = if scale > 0.0 { i16::MAX as f32 / scale } else { 0.0 };
        if stochastic_rounding() {
            sr_fill_i16(&mut self.regrets[..], src, enc, dither_seed(scale, src), exact_dither());
        } else {
            for (d, &x) in self.regrets.iter_mut().zip(src) {
                *d = (x * enc).round() as i16;
            }
        }
        self.regret_scale = scale;
    }

    pub fn store_strat(&mut self, src: &[f32]) {
        // No sums held (an 8-bit body, or 16-bit built without sums): nothing to store.
        if self.strat.is_empty() {
            return;
        }
        let fp8 = self.is_fp8();
        let n = if fp8 { self.entries() } else { self.strat.len() };
        debug_assert_eq!(src.len(), n);
        let scale = src.iter().fold(0.0f32, |m, &x| m.max(x));
        let enc = if scale > 0.0 { u16::MAX as f32 / scale } else { 0.0 };
        if fp8 {
            // An 8-bit body's sums (`has_sums8`): the same u16 code, the scale in the two words after the sums (the
            // body's `strat_scale` is its 8-bit marker). Rounding as the 16-bit body's.
            let bits = scale.to_bits();
            self.strat[n] = bits as u16;
            self.strat[n + 1] = (bits >> 16) as u16;
        }
        let strat = &mut self.strat[..n];
        // An 8-bit body's sums are always rounded stochastically: with round-to-nearest a hand whose sums are small
        // against the row's largest stops learning (its increments round away), and the average stalls above 0.1 %
        // of the pot (results/storage_compare_2026-12-20; the 16-bit body's default does the same).
        if fp8 || stochastic_strategy() {
            sr_fill_u16(strat, src, enc, dither_seed(scale, src), exact_dither());
        } else {
            for (d, &x) in strat.iter_mut().zip(src) {
                *d = (x * enc).round() as u16;
            }
        }
        if !fp8 {
            self.strat_scale = scale;
        }
    }

    pub fn load_regrets(&self, dst: &mut [f32]) {
        if self.is_fp8() {
            match self.live.as_deref() {
                // The stored rows decoded straight to their hands' places (left-out hands 0).
                Some(l) => l.decode_spread(&self.regrets, self.regret_scale, dst),
                None => crate::fp8::decode_words(&self.regrets, self.regret_scale, dst),
            }
            return;
        }
        let dec = self.regret_scale / i16::MAX as f32;
        for (d, &x) in dst.iter_mut().zip(&self.regrets) {
            *d = x as f32 * dec;
        }
    }

    /// The strategy sums, or, with none held, the regrets floored at 0: the last iterate as sums (as
    /// `Game::park_last_iterate` does for f32 rows), so every reader of the sums reads the answer.
    pub fn load_strat(&self, dst: &mut [f32]) {
        if self.strat.is_empty() {
            self.load_regrets(dst);
            dst.iter_mut().for_each(|x| *x = x.max(0.0));
            return;
        }
        if self.is_fp8() {
            let dec = self.sums8_scale() / u16::MAX as f32;
            for (d, &x) in dst.iter_mut().zip(&self.strat[..self.entries()]) {
                *d = x as f32 * dec;
            }
            return;
        }
        let dec = self.strat_scale / u16::MAX as f32;
        for (d, &x) in dst.iter_mut().zip(&self.strat) {
            *d = x as f32 * dec;
        }
    }
}

/// 0 off (round to nearest), 1 regrets and strategy sums, 2 strategy sums only (the default since
/// 2026-12-20), 255 not set yet (read `THETA_STOCHASTIC_ROUNDING`: `stochastic_mode_from_env`).
static STOCHASTIC: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

/// `THETA_STOCHASTIC_ROUNDING`'s value as a mode: unset, empty or `strategy` 2 (the default: the
/// strategy sums rounded stochastically, the regrets to nearest); `0` / `off` / `false` / `nearest`
/// 0 (everything to nearest, the behaviour before 2026-12-20); `1` / `on` / `true` / `all` 1
/// (regrets too). Anything else keeps the default.
pub fn stochastic_mode_from_env(v: Option<&str>) -> u8 {
    match v.map(str::trim) {
        Some("0") | Some("off") | Some("false") | Some("nearest") => 0,
        Some("1") | Some("on") | Some("true") | Some("all") => 1,
        _ => 2,
    }
}

pub(crate) fn stochastic_mode() -> u8 {
    let m = STOCHASTIC.load(std::sync::atomic::Ordering::Relaxed);
    if m != 255 {
        return m;
    }
    let m = stochastic_mode_from_env(std::env::var("THETA_STOCHASTIC_ROUNDING").ok().as_deref());
    STOCHASTIC.store(m, std::sync::atomic::Ordering::Relaxed);
    m
}

/// How this (heads-up) tree's 16-bit storage rounds now, as a name for records (leaf-net labels carry it): `nearest`,
/// `stochastic_sums` (the default) or `stochastic_all`. The multiway store has its own: `multiway::tree::rounding_name`.
pub fn rounding_name() -> &'static str {
    match stochastic_mode() {
        0 => "nearest",
        1 => "stochastic_all",
        _ => "stochastic_sums",
    }
}

/// 16-bit storage rounds stochastically (reproducibly: the dither is a hash of the entry's index
/// and of its row's state, no RNG and no seed, so a run gives the same bits every time and on any
/// thread count) instead of to the nearest step. `true`: regrets and strategy sums; `false`:
/// everything to nearest (`THETA_STOCHASTIC_ROUNDING=0`). The default (neither called, the
/// variable unset) is the strategy sums only: with round-to-nearest sums a 16-bit solve stalls at
/// 0.3-0.65 % of the pot (results/storage_compare_2026-12-20/README.md); stochastic regrets as well
/// gave no further gain there (results/stochastic_rounding_2026-12-14/README.md: on a turn spot
/// round-to-nearest stalls, then diverges, below ~0.05 %; stochastic follows f32).
pub fn set_stochastic_rounding(on: bool) {
    STOCHASTIC.store(on as u8, std::sync::atomic::Ordering::Relaxed);
}

/// Stochastic rounding of the strategy sums only (the regrets round to the nearest step): the
/// default. `false` turns all stochastic rounding off.
pub fn set_stochastic_rounding_strategy_only(on: bool) {
    STOCHASTIC.store(if on { 2 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
}

fn stochastic_rounding() -> bool {
    stochastic_mode() == 1
}

fn stochastic_strategy() -> bool {
    stochastic_mode() != 0
}

/// 0 off, 1 on, 255 not set yet (read `THETA_EXACT_DITHER`: `exact_dither_from_env`).
static EXACT_DITHER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

/// `THETA_EXACT_DITHER`'s value: `1` / `on` / `true` / `exact` turn the exact stochastic rounding on (`sr16_exact`);
/// anything else, or unset, keeps the default (`floor(x f + dither)` in f32).
pub fn exact_dither_from_env(v: Option<&str>) -> bool {
    matches!(v.map(str::trim), Some("1") | Some("on") | Some("true") | Some("exact"))
}

/// Whether the 16-bit rows' stochastic rounding uses every bit of the dither (`sr16_exact`). Off by default: it changes
/// default answers in their last bits (BUGS.md row 7, results/sr16_exact_2026-12-22).
pub fn exact_dither() -> bool {
    let m = EXACT_DITHER.load(std::sync::atomic::Ordering::Relaxed);
    if m != 255 {
        return m == 1;
    }
    let on = exact_dither_from_env(std::env::var("THETA_EXACT_DITHER").ok().as_deref());
    EXACT_DITHER.store(on as u8, std::sync::atomic::Ordering::Relaxed);
    on
}

/// Turn the exact stochastic rounding of the 16-bit rows on or off for the process (`THETA_EXACT_DITHER`).
pub fn set_exact_dither(on: bool) {
    EXACT_DITHER.store(on as u8, std::sync::atomic::Ordering::Relaxed);
}

/// `floor(x f + u)` with the product and the sum taken exactly (BUGS.md row 7): the default's `(x * f + u).floor()`
/// in f32 rounds `x f` to 24 bits and then `x f + u` again, so near 65535 only 8 bits of `u` survive (a code goes up
/// with probability about frac + 1/512, not frac). Here `y = x f` rounded, `e` its exact remainder (`x f = y + e`,
/// from a fused multiply-add, or in f64 where the 48-bit product is exact; the GPU kernels use `fma(x, f, -y)`: the
/// same bits), and the step up decided by `frac(y) + e + u >= 1` with exact f32 operations: `d = frac(y) - (1 - u)`
/// is exact for |y| >= 1 (multiples of 2^-24 under 1), so the probability of each code is exact to the dither's 24
/// bits; below 1 within 2^-25. The step down (`frac(y) = 0`, `e < 0`, `u < -e`) is the true value just under the integer `y`.
#[inline]
pub fn sr16_exact(x: f32, f: f32, u: f32) -> f32 {
    let y = x * f;
    // The remainder of the product, exact either way (the same bits): a fused multiply-add where the target has one
    // (one instruction, vectorises), else f64 (no software fma on x86 without FMA).
    #[cfg(any(target_arch = "aarch64", target_feature = "fma"))]
    let e = x.mul_add(f, -y);
    #[cfg(not(any(target_arch = "aarch64", target_feature = "fma")))]
    let e = (x as f64 * f as f64 - y as f64) as f32;
    let fl = y.floor();
    let fr = y - fl;
    let d = fr - (1.0 - u);
    fl + ((d >= -e) as u8 as f32) - ((fr == 0.0 && u < -e) as u8 as f32)
}

/// A row of i16 codes rounded stochastically: `floor(x enc + dither(seed, i))` (the default, in f32) or `sr16_exact`
/// (`exact`), clamped as Rust's saturating cast. Also the 3-player 16-bit rows (`multiway::tree::Packed::store`).
pub(crate) fn sr_fill_i16(dst: &mut [i16], src: &[f32], enc: f32, seed: u64, exact: bool) {
    let (lo, hi) = (i16::MIN as f32, i16::MAX as f32);
    if exact {
        for (i, (d, &x)) in dst.iter_mut().zip(src).enumerate() {
            *d = sr16_exact(x, enc, dither(seed, i)).clamp(lo, hi) as i16;
        }
    } else {
        for (i, (d, &x)) in dst.iter_mut().zip(src).enumerate() {
            let y = x * enc;
            *d = (y + dither(seed, i)).floor().clamp(lo, hi) as i16;
        }
    }
}

/// As `sr_fill_i16` for a row of u16 codes (strategy sums), clamped to [0, 65535].
pub(crate) fn sr_fill_u16(dst: &mut [u16], src: &[f32], enc: f32, seed: u64, exact: bool) {
    let hi = u16::MAX as f32;
    if exact {
        for (i, (d, &x)) in dst.iter_mut().zip(src).enumerate() {
            *d = sr16_exact(x, enc, dither(seed, i)).clamp(0.0, hi) as u16;
        }
    } else {
        for (i, (d, &x)) in dst.iter_mut().zip(src).enumerate() {
            let y = x * enc;
            *d = (y + dither(seed, i)).floor().clamp(0.0, hi) as u16;
        }
    }
}

/// A row's dither seed: from its scale and first and last values, which change every iteration,
/// so the same state always draws the same numbers (reproducible on any thread count).
#[inline]
pub(crate) fn dither_seed(scale: f32, src: &[f32]) -> u64 {
    let a = src.first().map_or(0, |x| x.to_bits()) as u64;
    let b = src.last().map_or(0, |x| x.to_bits()) as u64;
    let mut z = (scale.to_bits() as u64) << 32 ^ a ^ b.rotate_left(17) ^ 0x9E37_79B9_7F4A_7C15;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z ^ (z >> 27)
}

/// A uniform number in [0, 1) for entry `i` of a row (one multiply: Weyl sequence + mix).
#[inline]
pub(crate) fn dither(seed: u64, i: usize) -> f32 {
    let z = seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xD1B5_4A32_D192_ED03);
    (z >> 40) as f32 * (1.0 / (1u64 << 24) as f32)
}

pub struct ChanceNode {
    pub cards: Seq<Card>,
    /// One subtree per card of `cards` (empty with shared rivers: `rivers`). Read through `children()` /
    /// `children_mut()` (which refuse shared rivers) or the walks' `par_children` / `par_children_mut` /
    /// `children_iter` (which hand out every card's subtree, shared or not).
    children: Seq<Node>,
    /// Cards dealt here that are not built (`BuildOptions::isomorphic`, postflop-solver's suit
    /// isomorphism): each is a suit swap of a built card, whose subtree stands for it with the
    /// hands' suits swapped. Empty in a full tree (`Game::new`). Not in `cards` / `children`.
    pub mirrors: Seq<Mirror>,
    /// 1 / number of cards that can come for a fixed pair of hands.
    pub weight: f64,
    pub board: Board,
    /// The compact storage's shared river subtrees (`crate::rivers`): a river deal whose cards' subtrees are one
    /// shape and per card its rows. `None`: `children` holds every card's subtree.
    pub(crate) rivers: Option<NodeBox<Rivers>>,
}

impl ChanceNode {
    /// A chance node with one built subtree per card.
    pub fn new(cards: Seq<Card>, children: Seq<Node>, mirrors: Seq<Mirror>, weight: f64, board: Board) -> ChanceNode {
        assert_eq!(cards.len(), children.len(), "one subtree per card");
        ChanceNode { cards, children, mirrors, weight, board, rivers: None }
    }

    /// Whether the cards' subtrees are shared river subtrees (`crate::rivers`; `Game::unshare_rivers` builds them).
    #[inline]
    pub fn is_shared(&self) -> bool {
        self.rivers.is_some()
    }

    /// Every card's subtree as built. Panics on shared rivers: a caller that needs the nodes themselves unshares
    /// first (`Game::unshare_rivers` / `unshare_along`); a walk uses `par_children` or `children_iter`.
    #[track_caller]
    pub fn children(&self) -> &Seq<Node> {
        assert!(self.rivers.is_none(), "shared river subtrees (compact storage): unshare them first (Game::unshare_rivers)");
        &self.children
    }

    /// `children()`, writable.
    #[track_caller]
    pub fn children_mut(&mut self) -> &mut Seq<Node> {
        assert!(self.rivers.is_none(), "shared river subtrees (compact storage): unshare them first (Game::unshare_rivers)");
        &mut self.children
    }

    /// The built children: every card's subtree, none with shared rivers. For walks of what shared river subtrees
    /// never hold (f32 rows, strategy sums: their decisions are all 8-bit), which may skip them.
    pub fn built_children(&self) -> &[Node] {
        &self.children
    }

    /// `built_children`, writable.
    pub fn built_children_mut(&mut self) -> &mut [Node] {
        &mut self.children
    }

    /// Bytes of the shared river subtrees' rows (each card's 8-bit words), `None` without shared rivers.
    pub fn shared_row_bytes(&self) -> Option<usize> {
        self.rivers.as_deref().map(|r| r.runs.iter().map(|run| 2 * run.words.len()).sum())
    }

    /// Build every card's shared river subtree for good (`crate::rivers`): `children` then holds them as an unshared
    /// compact build has them (each card's rows in an arena of its own). No-op without shared rivers. The decisions'
    /// ids are the shape's: `Game::unshare_rivers` numbers the tree again.
    pub(crate) fn unshare(&mut self) {
        if let Some(v) = self.instances() {
            self.children = Seq::from(v);
            self.rivers = None;
        }
    }

    /// The shared river subtree's shape (`crate::rivers::Shape::root`: the decisions, menus, pots and terminals every
    /// card's subtree has), `None` without shared rivers.
    pub fn shape(&self) -> Option<&Node> {
        self.rivers.as_deref().map(|r| &r.shape.root)
    }

    /// Every card's subtree built as its own nodes (shared rivers: an instance per card, copies of the rows; built
    /// children: `None`).
    pub(crate) fn instances(&self) -> Option<Vec<Node>> {
        let r = self.rivers.as_deref()?;
        Some((0..self.cards.len()).map(|i| {
            let (run, scales) = r.card(i);
            r.shape.instance(run, scales, self.cards[i])
        }).collect())
    }

    /// Every card's subtree in order, with its card (a shared river card's built when read: `Child::with`).
    pub fn children_iter(&self) -> impl Iterator<Item = (Card, Child<'_>)> + '_ {
        (0..self.cards.len()).map(move |i| (self.cards[i], self.child(i)))
    }

    /// Card `i`'s subtree (a shared river card's built when read: `Child::with`).
    pub fn child(&self, i: usize) -> Child<'_> {
        match self.rivers.as_deref() {
            None => Child::Built(&self.children[i]),
            Some(r) => {
                let (run, scales) = r.card(i);
                Child::Shared { shape: &r.shape, run, scales, card: self.cards[i] }
            }
        }
    }

    /// Every card's subtree in order, writable (a shared river card's built for the call and copied back:
    /// `ChildMut::with`).
    pub fn children_iter_mut(&mut self) -> impl Iterator<Item = (Card, ChildMut<'_>)> + '_ {
        let ChanceNode { cards, children, rivers, .. } = self;
        let mut out: Vec<(Card, ChildMut<'_>)> = Vec::with_capacity(cards.len());
        match rivers.as_deref_mut() {
            None => out.extend(cards.iter().copied().zip(children.iter_mut().map(ChildMut::Built))),
            Some(Rivers { shape, scales, runs }) => {
                let d = shape.decisions;
                let shape = &*shape;
                for ((run, scales), &card) in runs.iter_mut().zip(scales.chunks_mut(d)).zip(cards.iter()) {
                    out.push((card, ChildMut::Shared { shape, run, scales, card }));
                }
            }
        }
        out.into_iter()
    }

    /// `f(i, card, child, x)` for every card `i` in parallel, with `extra[i]` (as many as cards): a built subtree, or
    /// a shared river card's, built when `Child::with` reads it.
    pub fn par_children<T: Send>(&self, extra: Vec<T>, f: impl Fn(usize, Card, Child<'_>, T) + Sync + Send) {
        use rayon::prelude::*;
        assert_eq!(extra.len(), self.cards.len(), "one item per card");
        (0..self.cards.len()).into_par_iter().zip(extra).for_each(|(i, x)| f(i, self.cards[i], self.child(i), x));
    }

    /// `par_children` for a walk that may change the subtrees (a shared river card's rows and scales are copied back
    /// after `ChildMut::with`).
    pub fn par_children_mut<T: Send>(&mut self, extra: Vec<T>, f: impl Fn(usize, Card, ChildMut<'_>, T) + Sync + Send) {
        use rayon::prelude::*;
        assert_eq!(extra.len(), self.cards.len(), "one item per card");
        let ChanceNode { cards, children, rivers, .. } = self;
        match rivers.as_deref_mut() {
            None => children.par_iter_mut().zip(cards.par_iter()).zip(extra).enumerate().for_each(|(i, ((c, &card), x))| f(i, card, ChildMut::Built(c), x)),
            Some(Rivers { shape, scales, runs }) => {
                let d = shape.decisions;
                let shape = &*shape;
                runs.par_iter_mut().zip(scales.par_chunks_mut(d)).zip(cards.par_iter()).zip(extra).enumerate().for_each(|(i, (((run, scales), &card), x))| {
                    f(i, card, ChildMut::Shared { shape, run, scales, card }, x)
                })
            }
        }
    }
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

/// The pairs of `sym` whose swap leaves the starting board as it is (the same ranks in both suits; the board is one
/// set of cards, nobody has acted on part of it).
pub fn board_pairs(root: &[Card], sym: &[bool; 6]) -> [bool; 6] {
    let mut ranks = [0u16; 4];
    for &c in root {
        ranks[(c & 3) as usize] |= 1 << (c >> 2);
    }
    std::array::from_fn(|k| sym[k] && ranks[SUIT_PAIRS[k].0 as usize] == ranks[SUIT_PAIRS[k].1 as usize])
}

/// The one rule for which suits are interchangeable at a node of the tree, heads-up and multiway, CPU and GPU: `sym`
/// holds the swaps under which the whole starting problem maps onto itself (`board_pairs`, the ranges, the menus);
/// a turn or river card dealt since breaks every pair with its suit. The board alone is not enough. When the turn
/// pairs a flop card (2c on Ks7s2d) the two suits hold the same board ranks, but on the flop one of them had a
/// backdoor flush draw with the 2d and the other did not, so they come to the turn with different frequencies, and
/// the 5c and 5d rivers are different games. Until 2026-12-21 both trees took such twins: heads-up only when neither
/// range held a hand with the paired rank at any weight above zero (hands with a board card are dropped before the
/// ranges are compared, so 22 or A2s told clubs from diamonds), 3-way with any suit-symmetric ranges (compared whole).
pub fn live_pairs(dealt: &[Card], sym: &[bool; 6]) -> [bool; 6] {
    std::array::from_fn(|k| sym[k] && dealt.iter().all(|&c| c & 3 != SUIT_PAIRS[k].0 && c & 3 != SUIT_PAIRS[k].1))
}

/// For each of `cards`, dealt after `dealt` (the turn, or nothing): `Some((index in cards of its representative,
/// suit pair))` when it is the image of a lower-suited card under a swap `live_pairs` allows, else `None`. The
/// representative is always a `None` card.
pub fn iso_mirrors(dealt: &[Card], cards: &[Card], sym: &[bool; 6]) -> Vec<Option<(usize, u8)>> {
    let live = live_pairs(dealt, sym);
    cards
        .iter()
        .map(|&c| {
            let s = c & 3;
            for low in 0..s {
                let pair = SUIT_PAIRS.iter().position(|&x| x == (low, s)).unwrap();
                if live[pair] {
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
    },
    Showdown {
        pot: f64,
        invested: [f64; 2],
        table: Arc<Showdown>,
    },
}

impl Node {
    pub fn count(&self) -> (usize, usize) {
        // (nodes, strategy entries)
        match self {
            Node::Action(a) => a.children.iter().fold((1, a.regrets.len()), |(n, e), c| {
                let (cn, ce) = c.count();
                (n + cn, e + ce)
            }),
            // Shared river subtrees (compact storage): every card's subtree is the shape (8-bit rows: no f32 entries).
            Node::Chance(ch) if ch.is_shared() => {
                let (sn, se) = ch.shape().map_or((0, 0), Node::count);
                (1 + sn * ch.cards.len(), se * ch.cards.len())
            }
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
    /// Hash of the line so far (`line_mix` of each action's path token; chance cards left out), and of the line when
    /// the street began (`RunoutSizes` rules match on it).
    line: u64,
    street_line: u64,
}

pub struct Builder<'a> {
    pub cfg: &'a TreeConfig,
    pub hands: &'a [Vec<(Card, Card)>; 2],
    showdowns: HashMap<u64, Arc<Showdown>>,
    compressed: bool,
    /// The compact storage (`build_compact`): river decisions 8-bit, no sums anywhere.
    compact: bool,
    /// Suit pairs both ranges are symmetric under: build only one card of each isomorphic class.
    iso: Option<[bool; 6]>,
    /// The tree's storage while `build` runs (`crate::arena`).
    store: Option<Store>,
    /// The tree's node metadata while `build` runs (`crate::arena::NodeArena`).
    nodes: Option<NodeArena>,
    /// The action lists built so far, one per distinct menu (`menu_key`), shared by every decision offering it.
    menus: HashMap<Vec<u64>, SharedSeq<Action>>,
    /// The compact storage's left-out hands per river board and player (`Live`), shared by that board's decisions.
    lives: HashMap<(u64, usize), Option<Arc<Live>>>,
    /// The next decision's `ActionNode::id`.
    next_id: u32,
    /// Building a shared river subtree's shape (`crate::rivers::Shape`): its decisions get no rows.
    shape: bool,
    /// A compact build shares each river deal's subtrees (`crate::rivers`; `CompactLevers::share`).
    share: bool,
    /// A compact build's river rows leave out the hands the turn and river cards block (`Live`;
    /// `CompactLevers::trim`).
    trim: bool,
    /// `TreeConfig::runout` indexed (`None`: no rules, the menus of `TreeConfig::sizes`).
    runout: Option<RunoutIndex>,
    /// Per player: hands each card blocks, and the hands held (`count`'s exact river rows with runout rules).
    blocks: [([u64; 52], std::collections::HashSet<(Card, Card)>); 2],
}

/// The arenas `Builder::build` hands rows out of: regrets and strategy sums (f32), or the 16-bit
/// pair. Each decision's two rows sit at the same offset of their two arenas.
enum Store {
    F32 { regrets: Arena<f32>, sums: Option<Arena<f32>> },
    Packed { regrets: Arena<i16>, sums: Arena<u16> },
    /// The compact storage: f32 regrets before the river, 8-bit ones on it, no sums.
    Compact { regrets: Arena<f32>, fp8: Arena<i16> },
}

impl<'a> Builder<'a> {
    pub fn new(cfg: &'a TreeConfig, hands: &'a [Vec<(Card, Card)>; 2]) -> Self {
        Builder {
            cfg,
            hands,
            showdowns: HashMap::new(),
            compressed: false,
            compact: false,
            iso: None,
            store: None,
            nodes: None,
            menus: HashMap::new(),
            lives: HashMap::new(),
            next_id: 0,
            shape: false,
            share: LEVERS.with(|x| x.get()).share,
            trim: LEVERS.with(|x| x.get()).trim,
            runout: (!cfg.runout.is_empty()).then(|| RunoutIndex::new(&cfg.runout, cfg.board.len())),
            blocks: [0, 1].map(|p| {
                let mut per_card = [0u64; 52];
                for &(a, b) in &hands[p] {
                    per_card[a as usize] += 1;
                    per_card[b as usize] += 1;
                }
                (per_card, hands[p].iter().map(|&(a, b)| (a.min(b), a.max(b))).collect())
            }),
        }
    }

    /// Whether river deals share their subtrees: the compact storage's lever, off with runout rules (the cards'
    /// river menus differ).
    fn share_on(&self) -> bool {
        self.share && self.runout.is_none()
    }

    /// The line's hash after `a` at `s` (`State::line`): its path token, `c` for a check or call, `b<chips>` for a
    /// bet or raise with the bettor's chips since the root (`child_id`). Kept only with runout rules.
    fn line_after(&self, s: &State, a: Action) -> u64 {
        if self.runout.is_none() {
            return s.line;
        }
        match a {
            Action::Fold => s.line,
            Action::Check | Action::Call => line_mix(s.line, "c"),
            Action::Bet(total) => line_mix(s.line, &format!("b{}", fmt_chips(s.invested[s.to_act] + total - s.street_bet[s.to_act]))),
        }
    }

    /// The stack-to-pot ratio when `s`'s street began: chips behind over the pot (both players had put in the same
    /// when it began; a pot of 0 counts as an infinite SPR).
    fn street_spr(&self, s: &State) -> f64 {
        let before = [0, 1].map(|p| s.invested[p] - s.street_bet[p]);
        let pot = self.cfg.pot + before[0] + before[1];
        let behind = self.cfg.eff_stack - before[0].max(before[1]);
        if pot > 0.0 { behind / pot } else { f64::INFINITY }
    }

    /// Player `p`'s menu at `s`: a `TreeConfig::runout` rule's, else `TreeConfig::sizes`.
    fn street_sizes(&self, s: &State, p: usize) -> &StreetSizes {
        let street = Self::street(&s.board);
        self.runout
            .as_ref()
            .filter(|_| street > 0)
            .and_then(|r| r.rule(street, s.street_line, &s.board, self.street_spr(s)))
            .and_then(|r| r.sizes[p].as_ref())
            .unwrap_or(&self.cfg.sizes[p][street])
    }

    /// The pairs of `sym` (the ranges') under whose swap the whole starting problem maps onto itself: the starting
    /// board, and the menus of every runout, after every line and at every SPR. A rule for the 9h alone breaks hearts
    /// everywhere, not only at the 9h: the players come to every other card with it in mind.
    pub fn problem_pairs(&self, sym: [bool; 6]) -> [bool; 6] {
        let sym = board_pairs(&self.cfg.board, &sym);
        // A river spot deals nothing: its menus are the starting ones (and `cfg.sizes` has no street after the river).
        let Some(r) = self.runout.as_ref().filter(|_| self.cfg.board.len() < 5) else { return sym };
        let used = mask_of(&self.cfg.board);
        let free: Vec<Card> = (0..52u8).filter(|&c| used & 1u64 << c == 0).collect();
        // Every street and runout dealt after the starting board.
        let mut runs: Vec<Vec<Card>> = free.iter().map(|&c| vec![c]).collect();
        if self.cfg.board.len() == 3 {
            runs.extend(free.iter().flat_map(|&a| free.iter().filter(move |&&b| b != a).map(move |&b| vec![a, b])));
        }
        let menus = |run: &[Card], line: u64, spr: f64| {
            let board: Vec<Card> = self.cfg.board.iter().chain(run).copied().collect();
            let street = board.len() - 3;
            let rule = r.rule(street, line, &board, spr);
            [0, 1].map(|p| rule.and_then(|r| r.sizes[p].as_ref()).unwrap_or(&self.cfg.sizes[p][street]))
        };
        std::array::from_fn(|k| {
            sym[k]
                && runs.iter().all(|run| {
                    let twin: Vec<Card> = run.iter().map(|&c| swap_suits(c, SUIT_PAIRS[k])).collect();
                    // Each run and its twin once.
                    *run >= twin || r.line_set.iter().all(|&h| r.sprs.iter().all(|&v| menus(run, h, v) == menus(&twin, h, v)))
                })
        })
    }

    /// Hands of player `p` a river board keeps: all but those the cards dealt after the tree's board block.
    fn river_hands_kept(&self, board: &[Card], p: usize) -> u64 {
        let run = &board[self.cfg.board.len()..];
        let (per_card, holds) = &self.blocks[p];
        let blocked: u64 = run.iter().map(|&x| per_card[x as usize]).sum::<u64>()
            - if run.len() == 2 && holds.contains(&(run[0].min(run[1]), run[0].max(run[1]))) { 1 } else { 0 };
        self.hands[p].len() as u64 - blocked
    }

    /// Whether a compact build shares each river deal's subtrees (`crate::rivers`, the default) or builds every
    /// card's subtree with its own nodes (what `Game::unshare_rivers` makes of a shared build).
    pub fn share_rivers(mut self, on: bool) -> Self {
        self.share = on;
        self
    }

    /// Both memory levers of a compact build (`CompactLevers`; default: those of `build_compact_with`, else off).
    pub fn levers(mut self, levers: CompactLevers) -> Self {
        self.share = levers.share;
        self.trim = levers.trim;
        self
    }

    /// The left-out hands of player `p` on river board `board` (`Live`; `None` when the board blocks none).
    fn live(&mut self, board: &[Card], p: usize) -> Option<Arc<Live>> {
        if !self.trim {
            return None;
        }
        let hands = &self.hands[p];
        self.lives.entry((mask_of(board), p)).or_insert_with(|| Live::of(hands, board).map(Arc::new)).clone()
    }

    /// Build only one turn / river card of each suit-isomorphic class (`ChanceNode::mirrors`):
    /// `sym[pair]` says both ranges are symmetric under the swap of `SUIT_PAIRS[pair]`. `None`
    /// (the default) builds every card. Applies to `count` too.
    pub fn isomorphic(mut self, sym: Option<[bool; 6]>) -> Self {
        self.iso = sym.map(|s| self.problem_pairs(s)).filter(|s| s.iter().any(|&x| x));
        self
    }

    /// Cards to build at a deal to `board` and the mirrors of the others.
    fn deal_cards(&self, board: &[Card]) -> (Vec<Card>, Vec<Mirror>) {
        let used = mask_of(board);
        let all: Vec<Card> = (0..52u8).filter(|c| used & (1u64 << c) == 0).collect();
        let Some(sym) = &self.iso else {
            return (all, vec![]);
        };
        let reps = iso_mirrors(&board[self.cfg.board.len()..], &all, sym);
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

    /// Build in the compact storage (`build_compact`; also on while a `build_compact` closure runs). Wins over
    /// `compressed`.
    pub fn compact(mut self, on: bool) -> Self {
        self.compact = on;
        self
    }

    pub fn build(&mut self) -> Node {
        // One allocation per arena for the whole tree: `count` is exact (a short count only
        // costs a further block, `Arena::SPILL`).
        // The node metadata too: one chunk, depth-first (`crate::arena::NodeArena`).
        self.compact |= COMPACT.with(|f| f.get());
        self.compressed |= SIXTEEN.with(|f| f.get());
        if self.compact {
            self.compressed = false;
        }
        let count = self.count();
        let entries = count.entries as usize;
        self.store = Some(if self.compact {
            let river = count.street_entries[2] as usize;
            // Two codes per word, a row's odd last code alone, without the hands each river board blocks (`Live`):
            // exact for a full tree; an isomorphic one (`river_words` an average) takes the bound (entries +
            // decisions) / 2 (untouched pages of a mapped block cost nothing).
            let words = if !self.trim {
                count.river_words_full([self.hands[0].len(), self.hands[1].len()]) as usize
            } else if self.iso.is_none() || self.runout.is_some() {
                count.river_words as usize
            } else {
                (river + count.action[2] as usize).div_ceil(2)
            };
            Store::Compact { regrets: Arena::with_capacity(entries - river), fp8: Arena::with_capacity(words) }
        } else if self.compressed {
            Store::Packed { regrets: Arena::with_capacity(entries), sums: Arena::with_capacity(entries) }
        } else {
            let sums = (!NO_SUMS.with(|f| f.get())).then(|| Arena::with_capacity(entries));
            Store::F32 { regrets: Arena::with_capacity(entries), sums }
        });
        self.nodes = Some(NodeArena::with_capacity(count.meta_bytes as usize));
        self.next_id = 0;
        self.menus.clear();
        self.lives.clear();
        let root = self.build_root();
        debug_assert_eq!(self.nodes.as_ref().map(|n| n.used() as u64), Some(count.meta_bytes), "meta_bytes is exact");
        self.store = None;
        self.nodes = None;
        self.menus.clear();
        self.lives.clear();
        root
    }

    /// The tree's node arena while `build` runs.
    fn nodes(&mut self) -> &mut NodeArena {
        self.nodes.as_mut().expect("build sets the node arena")
    }

    /// Node-metadata bytes of a decision with `actions` actions (`TreeCount::meta_bytes`): its
    /// body and its children's slots (all 8-byte aligned). Its action list is shared by every decision with the same
    /// menu, a heap block per distinct menu outside the node arena (`action_list`; a few kilobytes per tree).
    fn decision_bytes(actions: usize) -> u64 {
        (std::mem::size_of::<ActionNode>() + actions * std::mem::size_of::<Node>()) as u64
    }

    /// The shared action list of `actions` (made at its menu's first decision).
    fn action_list(&mut self, actions: &[Action]) -> SharedSeq<Action> {
        let key = menu_key(actions);
        if let Some(list) = self.menus.get(&key) {
            return list.clone();
        }
        let list = self.nodes().shared(actions.iter().copied());
        self.menus.insert(key, list.clone());
        list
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
            line: LINE_ROOT,
            street_line: LINE_ROOT,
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
            // A shared river subtree's shape: the rows are each card's (`crate::rivers::Run`).
            _ if self.shape => (Row::new(), Row::new(), None),
            Store::F32 { regrets, sums } => (regrets.row(n), sums.as_mut().map_or_else(Row::new, |a| a.row(n)), None),
            Store::Packed { regrets, sums } => (Row::new(), Row::new(), Some(Packed::new16(regrets.row(n), sums.row(n)))),
            Store::Compact { .. } if s.board.len() == 5 => {
                // The hands the turn and river cards block are left out of the row (`Live`).
                let live = self.live(&s.board, p);
                let Some(Store::Compact { fp8, .. }) = self.store.as_mut() else { unreachable!() };
                (Row::new(), Row::new(), Some(Packed::new8(fp8.row(Packed::words8(n, live.as_deref())), n, live)))
            }
            Store::Compact { regrets, .. } => (regrets.row(n), Row::new(), None),
        };
        // Then the body (and its 16-bit storage's body), its actions and its children's slots,
        // then each child's subtree.
        let id = self.next_id;
        self.next_id += 1;
        let body = self.nodes().reserve::<ActionNode>();
        let packed = packed.map(|p| self.nodes().boxed(p));
        let acts = self.action_list(&actions);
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
            line: LINE_ROOT,
            street_line: LINE_ROOT,
        };
        let mut c = self.count_action(&s);
        if self.runout.is_some() {
            // `river_kept` / `river_words` counted decision by decision (`count_action`); no river deal is shared
            // (`share_on`), so the compact metadata is every river decision with its 8-bit body.
            c.meta_compact = c.meta_bytes + c.action[2] * std::mem::size_of::<Packed>() as u64;
        } else {
            self.count_river_kept(&mut c);
        }
        if self.compact {
            // Shared river subtrees, or every river decision with its 8-bit body.
            c.meta_bytes = if self.share_on() { c.meta_compact } else { c.meta_bytes + c.action[2] * std::mem::size_of::<Packed>() as u64 };
        }
        c
    }

    /// `TreeCount::river_kept` and `river_words` from the river rows (`river_acts`, `river_odd`): every runout (turn
    /// and river card, or river card) under a turn line has the same river decisions, so the kept entries are each
    /// player's river actions times the hands a runout keeps, averaged over the runouts (exact for a full tree).
    fn count_river_kept(&self, c: &mut TreeCount) {
        let board = &self.cfg.board;
        let used = mask_of(board);
        let free: Vec<Card> = (0..52u8).filter(|x| used & (1u64 << x) == 0).collect();
        // The runouts: the cards dealt after the root on the way to a river board.
        let runouts: Vec<Vec<Card>> = match board.len() {
            3 => free.iter().flat_map(|&t| free.iter().filter(move |&&r| r != t).map(move |&r| vec![t, r])).collect(),
            4 => free.iter().map(|&r| vec![r]).collect(),
            _ => vec![vec![]],
        };
        let (mut kept, mut words2) = (0u128, 0u128);
        for p in 0..2 {
            // Hands of p each card blocks, and whether p holds a given two-card hand.
            let mut per_card = [0u64; 52];
            for &(a, b) in &self.hands[p] {
                per_card[a as usize] += 1;
                per_card[b as usize] += 1;
            }
            let holds: std::collections::HashSet<(Card, Card)> = self.hands[p].iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
            let n = self.hands[p].len() as u64;
            let (mut sum, mut odd) = (0u128, 0u128);
            for r in &runouts {
                let blocked: u64 = r.iter().map(|&x| per_card[x as usize]).sum::<u64>()
                    - if r.len() == 2 && holds.contains(&(r[0].min(r[1]), r[0].max(r[1]))) { 1 } else { 0 };
                let k = n - blocked;
                sum += k as u128;
                odd += (k % 2) as u128;
            }
            let runs = runouts.len() as u128;
            kept += c.river_acts[p] as u128 * sum / runs;
            words2 += (c.river_acts[p] as u128 * sum + c.river_odd[p] as u128 * odd) / runs;
        }
        c.river_kept = kept as u64;
        c.river_words = (words2 / 2) as u64;
    }

    fn count_action(&self, s: &State) -> TreeCount {
        let p = s.to_act;
        let actions = self.menu(s);
        let mut c = TreeCount::default();
        c.action[Self::street(&s.board)] += 1;
        c.entries += (actions.len() * self.hands[p].len()) as u64;
        c.street_entries[Self::street(&s.board)] += (actions.len() * self.hands[p].len()) as u64;
        if s.board.len() == 5 {
            c.river_acts[p] += actions.len() as u64;
            c.river_odd[p] += (actions.len() % 2) as u64;
            if self.runout.is_some() {
                // Runout rules: river menus differ by runout, so the kept rows are counted decision by decision.
                let kept = actions.len() as u64 * self.river_hands_kept(&s.board, p);
                c.river_kept += kept;
                c.river_words += crate::fp8::words(kept as usize) as u64;
            }
        }
        c.meta_bytes += Self::decision_bytes(actions.len());
        // A compact build: the same, a river decision with its 8-bit body (a shared river deal's shape has none:
        // `count_street_end`).
        c.meta_compact += Self::decision_bytes(actions.len());
        if s.board.len() == 5 {
            c.meta_compact += std::mem::size_of::<Packed>() as u64;
        }
        if self.compressed && !self.compact {
            c.meta_bytes += std::mem::size_of::<Packed>() as u64;
        }
        for &a in &actions {
            let o = 1 - p;
            let mut n = s.clone();
            n.acted[p] = true;
            n.line = self.line_after(s, a);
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
            n.street_line = s.line;
            if allin { self.count_street_end(&n) } else { self.count_action(&n) }
        };
        let (mut c, cards, mirrors, sub) = if self.iso.is_none() && self.runout.is_none() {
            // Every card's subtree has the same shape: count one, multiply.
            let used = mask_of(&s.board);
            let cards = 52 - s.board.len() as u64;
            let card = (0..52u8).find(|c| used & (1u64 << c) == 0).unwrap();
            let sub = next(card);
            let mut c = sub.times(cards);
            c.meta_bytes += Self::chance_bytes(cards as usize, 0);
            c.meta_compact += Self::chance_bytes(cards as usize, 0);
            (c, cards as usize, 0, sub)
        } else {
            // Built cards only; below a turn card the river's classes depend on that card.
            let (built, mirrors) = self.deal_cards(&s.board);
            let head = Self::chance_bytes(built.len(), mirrors.len());
            let mut c = TreeCount { meta_bytes: head, meta_compact: head, ..Default::default() };
            let sub = next(built[0]);
            if s.board.len() == 4 && self.runout.is_none() {
                let k = built.len() as u64;
                c += sub.times(k);
            } else {
                for &card in &built[1..] {
                    c += next(card);
                }
                c += sub;
            }
            (c, built.len(), mirrors.len(), sub)
        };
        if s.board.len() == 4 && !allin && self.runout.is_none() {
            // A compact build shares the river subtree (`shared_rivers`): no child slots, the `Rivers` body, the
            // shape (the first card's subtree without 8-bit bodies), each card's scales (one per decision) and `Run`.
            let d = sub.action[2];
            let shape = sub.meta_compact - d * std::mem::size_of::<Packed>() as u64;
            c.meta_compact = Self::chance_bytes(cards, mirrors) - (cards * std::mem::size_of::<Node>()) as u64
                + std::mem::size_of::<Rivers>() as u64
                + shape
                + (cards as u64 * d * 4).next_multiple_of(8)
                + (cards * std::mem::size_of::<Run>()) as u64;
        }
        c.chance += 1;
        c
    }

    /// The actions offered at `s` (bet menu, cap, duplicates merged, live-game caps).
    fn menu(&self, s: &State) -> Vec<Action> {
        let p = s.to_act;
        let o = 1 - p;
        let menu = self.street_sizes(s, p);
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
                // Raise level: the street's opening bet and every raise so far.
                for &pct in menu.raise_sizes(s.bets_this_street) {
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
        let capped = self.apply_caps(s, seen);
        self.apply_commit(s, capped)
    }

    /// `TreeConfig::allin_commit`: bets and raises that put in at least that share of the actor's
    /// chips behind become all-in (kept once, last). Off (0) on this street: the actions unchanged.
    /// Where live caps keep the all-in out of the menu, nothing is converted.
    fn apply_commit(&self, s: &State, actions: Vec<Action>) -> Vec<Action> {
        let share = self.cfg.allin_commit[Self::street(&s.board)];
        let caps = &self.cfg.caps;
        if share <= 0.0 || caps.max_bet.is_some() || caps.max_bet_total.is_some() {
            return actions;
        }
        let p = s.to_act;
        let behind = self.remaining(s, p);
        let all_in = s.street_bet[p] + behind;
        let mut out: Vec<Action> = Vec::with_capacity(actions.len());
        let mut converted = false;
        for a in actions {
            match a {
                Action::Bet(t) if t < all_in && t - s.street_bet[p] >= share * behind - 1e-9 => converted = true,
                Action::Bet(t) if t >= all_in => converted = true,
                other => out.push(other),
            }
        }
        if converted {
            out.push(Action::Bet(all_in));
        }
        out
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
        n.line = self.line_after(s, a);
        match a {
            Action::Fold => Node::Fold {
                folder: p,
                pot: self.cfg.pot,
                invested: s.invested,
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
            };
        }
        let allin = self.remaining(&s, 0) <= 0.0 || self.remaining(&s, 1) <= 0.0;
        let (cards, mirrors) = self.deal_cards(&s.board);
        let weight = 1.0 / (52 - s.board.len() - 4) as f64;
        let next = |c: Card| {
            let mut n = s.clone();
            n.board.push(c);
            n.street_bet = [0.0; 2];
            n.bets_this_street = 0;
            n.last_aggressor_prev = s.last_aggressor;
            n.last_aggressor = None;
            n.acted = [false; 2];
            n.last_inc = 0.0;
            n.to_act = OOP;
            n.street_line = s.line;
            n
        };
        // Body, cards, mirrors and the children's slots first (pre-order), then each subtree.
        let body = self.nodes().reserve::<ChanceNode>();
        let card_seq = self.nodes().seq(cards.iter().copied());
        let mirror_seq = self.nodes().seq(mirrors);
        if self.compact && self.share_on() && !allin && s.board.len() == 4 {
            // The compact storage shares the river subtree (`crate::rivers`): one shape, each card's rows.
            let rivers = self.shared_rivers(&cards, next(cards[0]));
            return Node::Chance(body.init(ChanceNode { cards: card_seq, children: Seq::default(), mirrors: mirror_seq, weight, board: s.board, rivers: Some(rivers) }));
        }
        let mut children = self.nodes().reserve_seq::<Node>(cards.len());
        for &c in &cards {
            let n = next(c);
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
            rivers: None,
        }))
    }

    /// A river deal's shared subtrees (`crate::rivers`), after the chance node's body, cards and mirrors: the
    /// `Rivers` body, the shape (`first`, the first card's river state, built without rows, decisions numbered from 0),
    /// the cards' scales, then each card's `Run` (its 8-bit rows from the fp8 arena, depth-first, card by card: the
    /// unshared tree's layout).
    fn shared_rivers(&mut self, cards: &[Card], first: State) -> NodeBox<Rivers> {
        let place = self.nodes().reserve::<Rivers>();
        let (was_shape, was_id) = (self.shape, self.next_id);
        self.shape = true;
        self.next_id = 0;
        let start = self.nodes().used();
        let root = self.action(first.clone());
        let shape_meta = self.nodes().used() - start;
        let decisions = self.next_id as usize;
        (self.shape, self.next_id) = (was_shape, was_id);
        let mut rows = vec![];
        crate::rivers::rows_of(&root, &mut rows);
        let hands = [self.hands[0].len(), self.hands[1].len()];
        let scales = self.nodes().seq(std::iter::repeat_n(0.0f32, cards.len() * decisions));
        let mut runs = self.nodes().reserve_seq::<Run>(cards.len());
        let base = &first.board[..4];
        for &c in cards {
            let mut board = Board::new(base);
            board.push(c);
            let live = [self.live(&board, 0), self.live(&board, 1)];
            let words = crate::rivers::run_words(&rows, hands, &live);
            let table = self.showdown(&board);
            let Some(Store::Compact { fp8, .. }) = self.store.as_mut() else { unreachable!("shared rivers are compact") };
            runs.push(Run { words: fp8.row(words), table, live });
        }
        let meta = crate::rivers::instance_meta(shape_meta as u64, decisions as u64) as usize;
        place.init(Rivers { shape: Shape { root, decisions, hands, meta }, scales, runs: runs.finish() })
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

/// Number the decisions depth-first from 0 at the root (`ActionNode::id`, as `Builder::build` does), after a change
/// of the tree's nodes (`Game::unshare_rivers`). Shared river subtrees keep their shapes' own numbers.
pub fn number_decisions(root: &mut Node) {
    fn go(n: &mut Node, next: &mut u32) {
        match n {
            Node::Action(a) => {
                a.id = *next;
                *next += 1;
                a.children.iter_mut().for_each(|c| go(c, next));
            }
            Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| go(c, next)),
            _ => {}
        }
    }
    go(root, &mut 0);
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
            cfg.sizes[p][2] = StreetSizes { bet: vec![50.0, 150.0], raise: vec![100.0], reraise: vec![], donk: None, allin: true };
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

#[cfg(test)]
mod raise_level_tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;

    fn river(raise: Vec<f64>, reraise: Vec<Vec<f64>>, allin: bool) -> crate::Game {
        let mut cfg = TreeConfig {
            board: parse_board("Kh 7d 2c 5s 9h").unwrap(),
            pot: 100.0,
            eff_stack: 2000.0,
            cap: 6,
            ..Default::default()
        };
        for p in 0..2 {
            cfg.sizes[p][2] = StreetSizes { bet: vec![50.0], raise: raise.clone(), reraise: reraise.clone(), donk: None, allin };
        }
        let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
        crate::Game::new(cfg, [&r, &r]).unwrap()
    }

    /// Every decision as "path: actions", depth first: the tree's whole shape.
    fn shape(n: &Node, path: &str, out: &mut Vec<String>) {
        if let Node::Action(a) = n {
            out.push(format!("{path}: {}", a.actions.iter().map(Action::token).collect::<Vec<_>>().join(" ")));
            for (act, c) in a.actions.iter().zip(&a.children) {
                shape(c, &format!("{path}{}", act.token()), out);
            }
        }
    }

    fn shape_of(g: &crate::Game) -> Vec<String> {
        let mut v = vec![];
        shape(&g.root, "", &mut v);
        v
    }

    /// The safe reference: before raise levels, one list served every level. Giving every level that same list
    /// explicitly, or repeating it at any depth, must build exactly the old tree.
    #[test]
    fn same_list_at_every_level_is_the_old_tree() {
        let old = shape_of(&river(vec![100.0], vec![], true));
        assert!(old.len() > 10);
        for reraise in [vec![vec![100.0]], vec![vec![100.0], vec![100.0]], vec![vec![100.0]; 5]] {
            assert_eq!(shape_of(&river(vec![100.0], reraise, true)), old);
        }
        let old = shape_of(&river(vec![50.0, 100.0], vec![], false));
        assert_eq!(shape_of(&river(vec![50.0, 100.0], vec![vec![50.0, 100.0]; 3], false)), old);
    }

    #[test]
    fn each_level_uses_its_own_sizes_and_the_last_repeats() {
        // Level 1 raises 100%, level 2 raises 50%, level 3 and deeper only all-in.
        let g = river(vec![100.0], vec![vec![50.0], vec![]], true);
        let node = |path: &[usize]| -> Vec<Action> {
            let mut n = &g.root;
            for &i in path {
                let Node::Action(a) = n else { panic!() };
                n = &a.children[i];
            }
            let Node::Action(a) = n else { panic!() };
            a.actions.to_vec()
        };
        // OOP bets 50 into 100.
        assert_eq!(node(&[]), vec![Action::Check, Action::Bet(50.0), Action::Bet(2000.0)]);
        // IP raises 100% of the pot after calling (200): to 250.
        assert_eq!(node(&[1]), vec![Action::Fold, Action::Call, Action::Bet(250.0), Action::Bet(2000.0)]);
        // OOP re-raises 50% of 600 (100 + 250 + 250): to 550.
        assert_eq!(node(&[1, 2]), vec![Action::Fold, Action::Call, Action::Bet(550.0), Action::Bet(2000.0)]);
        // Level 3: all-in only; level 4 (after a fold-free all-in nothing is left) is not reached.
        assert_eq!(node(&[1, 2, 2]), vec![Action::Fold, Action::Call, Action::Bet(2000.0)]);
        // The IP side of the same street: OOP checks, IP bets 50, OOP raises (level 1) 100%.
        assert_eq!(node(&[0, 1]), vec![Action::Fold, Action::Call, Action::Bet(250.0), Action::Bet(2000.0)]);
    }

    fn river_commit(share: f64) -> crate::Game {
        let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s 9h").unwrap(), pot: 100.0, eff_stack: 300.0, cap: 4, ..Default::default() };
        cfg.allin_commit[2] = share;
        for p in 0..2 {
            cfg.sizes[p][2] = StreetSizes { bet: vec![50.0, 150.0], raise: vec![50.0], allin: true, ..Default::default() };
        }
        let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
        crate::Game::new(cfg, [&r, &r]).unwrap()
    }

    #[test]
    fn allin_commit_turns_big_bets_into_all_in() {
        // Off: the old tree, unchanged; a share no size reaches: the same tree.
        let old = shape_of(&river_commit(0.0));
        assert_eq!(shape_of(&river_commit(0.99)), old);
        let g = river_commit(0.4);
        let Node::Action(a) = &g.root else { panic!() };
        // b50 puts in 50 of 300 (17 %): kept; b150 puts in 150 (50 %): all-in, kept once.
        assert_eq!(a.actions.to_vec(), vec![Action::Check, Action::Bet(50.0), Action::Bet(300.0)]);
        // Facing b50: a 50 % raise is to 150 (150 of 300 behind, 50 %): all-in.
        let Node::Action(b) = &a.children[1] else { panic!() };
        assert_eq!(b.actions.to_vec(), vec![Action::Fold, Action::Call, Action::Bet(300.0)]);
        assert!(shape_of(&g).len() < old.len());
        // Another street's share does not touch the river.
        let mut cfg = river_commit(0.0).cfg.clone();
        cfg.allin_commit = [0.4, 0.4, 0.0];
        let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
        assert_eq!(shape_of(&crate::Game::new(cfg, [&r, &r]).unwrap()), old);
    }

    #[test]
    fn raise_sizes_by_level() {
        let mut s = StreetSizes { raise: vec![60.0], ..Default::default() };
        assert_eq!(s.raise_sizes(1), [60.0]);
        assert_eq!(s.raise_sizes(7), [60.0]);
        s.set_raise_level(3, vec![25.0]);
        // Level 2 kept what it had (60), level 3 and deeper 25.
        assert_eq!(s.reraise, vec![vec![60.0], vec![25.0]]);
        assert_eq!((s.raise_sizes(2), s.raise_sizes(3), s.raise_sizes(9)), (&[60.0][..], &[25.0][..], &[25.0][..]));
        s.set_raise_level(2, vec![]);
        assert_eq!((s.raise_sizes(1), s.raise_sizes(2), s.raise_sizes(4)), (&[60.0][..], &[][..], &[25.0][..]));
        s.set_raise_level(1, vec![33.0]);
        assert_eq!(s.raise_sizes(1), [33.0]);
        assert_eq!(s.raise_sizes(2), [] as [f64; 0]);
    }

    /// `Live::gather` keeps the kept hands of every action row in order and `spread` puts them back in place with the
    /// left-out hands zeroed, on random lists (first, last, adjacent and no blocked hands).
    #[test]
    fn live_gather_and_spread_are_inverse() {
        let mut z = 0x2545_F491_4F6C_DD1Du64;
        let mut rnd = |m: u64| {
            z ^= z << 13;
            z ^= z >> 7;
            z ^= z << 17;
            z % m
        };
        for case in 0..600 {
            let n = 1 + rnd(if case % 3 == 0 { 700 } else { 40 }) as usize;
            let acts = 1 + rnd(5) as usize;
            let mut blocked: Vec<u16> = (0..n as u16).filter(|_| rnd(4) == 0).collect();
            if case % 7 == 0 {
                blocked = vec![0, (n - 1) as u16];
                blocked.dedup();
            }
            if blocked.len() == n {
                blocked.pop();
            }
            if blocked.is_empty() {
                continue;
            }
            let live = Live { n, blocked: blocked.clone().into() };
            let full: Vec<u32> = (0..(acts * n) as u32).map(|x| x + 1).collect();
            let mut kept = vec![0u32; acts * live.kept()];
            live.gather(&full, &mut kept);
            let want: Vec<u32> = full.iter().enumerate().filter(|(i, _)| !blocked.contains(&((i % n) as u16))).map(|(_, &x)| x).collect();
            assert_eq!(kept, want);
            let mut buf = vec![7u32; acts * n];
            buf[..kept.len()].copy_from_slice(&kept);
            live.spread(&mut buf, 0);
            let back: Vec<u32> = full.iter().enumerate().map(|(i, &x)| if blocked.contains(&((i % n) as u16)) { 0 } else { x }).collect();
            assert_eq!(buf, back, "n {n} acts {acts} blocked {blocked:?}");
            // The fast gather against the plain one.
            let mut kept_ref = vec![0u32; acts * live.kept()];
            live.gather_ref(&full, &mut kept_ref);
            assert_eq!(kept, kept_ref);
            // decode_spread against decode_words then spread, on random codes (an odd stored count too).
            let stored = acts * live.kept();
            let codes: Vec<u8> = (0..stored).map(|_| rnd(256) as u8).collect();
            let mut w = vec![0i16; crate::fp8::words(stored)];
            crate::fp8::pack(&codes, &mut w);
            let scale = 0.37 + rnd(1000) as f32;
            let mut want = vec![9.0f32; acts * n];
            crate::fp8::decode_words(&w, scale, &mut want[..stored]);
            live.spread(&mut want, 0.0);
            let mut got = vec![9.0f32; acts * n];
            live.decode_spread(&w, scale, &mut got);
            assert!(got.iter().zip(&want).all(|(a, b)| a.to_bits() == b.to_bits()), "n {n} acts {acts} blocked {blocked:?}");
        }
    }
}

#[cfg(test)]
mod runout_tests;

#[cfg(test)]
mod fp8_row_bench {
    //! Instructions and cycles of a compact river row's load and store, with and without left-out hands (results/
    //! cpu_speed_2026-12-20): run the ignored test under `/usr/bin/time -l` with `MODE` = load, store, load_ref,
    //! store_ref, store_ref_nolive (the codec before that change), `LIVE=1` for left-out hands, `REPS` (100000).
    use super::*;

    #[test]
    #[ignore = "a timing guide, run by hand"]
    fn bench() {
        let mut all: Vec<(u8, u8)> = vec![];
        for a in 0..52u8 {
            for b in a + 1..52 {
                all.push((a, b));
            }
        }
        // Every other combo (663 hands) and a river board: 121 hands left out.
        let hands: Vec<(u8, u8)> = all.iter().copied().enumerate().filter(|(i, _)| i % 2 == 0).map(|x| x.1).collect();
        let board = [3u8, 17, 30, 44, 50];
        let live = std::env::var("LIVE").is_ok();
        let l = Arc::new(Live::of(&hands, &board).unwrap());
        let n = hands.len();
        let acts = 3;
        let full: Vec<f32> = (0..acts * n).map(|i| (((i * 7919) % 1009) as f32).powf(1.3) * if i % 5 == 0 { 0.0 } else { 1.0 }).collect();
        let entries = acts * n;
        let lv = live.then(|| l.clone());
        let mut pk = Packed::new8(Row::zeros(Packed::words8(entries, lv.as_deref())), entries, lv);
        pk.store_regrets(&full, n);
        let mut a = vec![0f32; entries];
        let reps: usize = std::env::var("REPS").ok().and_then(|v| v.parse().ok()).unwrap_or(100000);
        let mode = std::env::var("MODE").unwrap_or_default();
        let mut acc = 0f32;
        for k in 0..reps {
            match mode.as_str() {
                "load" => pk.load_regrets(&mut a),
                "store" => pk.store_regrets(&full, n),
                "load_ref" => {
                    let k = pk.stored();
                    crate::fp8::decode_words(&pk.regrets, pk.regret_scale, &mut a[..k]);
                    l.spread(&mut a, 0.0);
                }
                "store_ref" => {
                    let mut g = vec![0f32; pk.stored()];
                    l.gather_ref(&full, &mut g);
                    pk.regret_scale = crate::fp8::encode_words_ref(&g, l.kept(), &mut pk.regrets);
                }
                "store_ref_nolive" => pk.regret_scale = crate::fp8::encode_words_ref(&full, n, &mut pk.regrets),
                _ => {}
            }
            acc += a[k % entries] + pk.regret_scale;
        }
        eprintln!("{mode} live={live} {acc}");
    }
}

#[cfg(test)]
mod stochastic_mode_tests {
    use super::stochastic_mode_from_env as m;

    /// Strategy-sum stochastic rounding is the default (unset, empty, unknown); `0` / `off` turns it off.
    #[test]
    fn the_default_is_strategy_sums_and_it_can_be_turned_off() {
        assert_eq!(m(None), 2);
        assert_eq!(m(Some("")), 2);
        assert_eq!(m(Some("strategy")), 2);
        assert_eq!(m(Some("bogus")), 2);
        for off in ["0", "off", "false", "nearest", " off "] {
            assert_eq!(m(Some(off)), 0, "{off}");
        }
        for all in ["1", "on", "true", "all"] {
            assert_eq!(m(Some(all)), 1, "{all}");
        }
    }
}

#[cfg(test)]
mod exact_dither_tests {
    use super::{dither, dither_seed, exact_dither_from_env, sr16_exact, sr_fill_u16};

    const N: u64 = 1 << 24;

    /// Sum of `floor(v + k / 2^24)` over every k in [0, 2^24), with v = x f taken exactly (f64 holds the 48-bit
    /// product): what an unbiased rounding with the dither's 24 bits must give, as i64.
    fn want(x: f32, f: f32) -> i64 {
        let v = x as f64 * f as f64;
        let fl = v.floor();
        let c = (N as f64 * (1.0 - (v - fl))).ceil() as i64; // smallest k that steps up
        N as i64 * fl as i64 + (N as i64 - c).max(0)
    }

    /// BUGS.md row 7: over all 2^24 dither values, `sr16_exact` gives each code with exactly the probability the
    /// true product calls for (to the dither's 24 bits); the default's f32 sum `(x f + u).floor()` keeps only 8-9 bits
    /// of `u` near the top of a row and steps up too often (about 1/512 of a code on average up there).
    #[test]
    #[cfg_attr(miri, ignore = "2^24 roundings per case")]
    fn exact_rounding_is_unbiased_over_every_dither_value() {
        // (value, row scale, signed row): u16 sums use 65535 / scale, i16 regrets 32767 / scale.
        let cases: [(f32, f32, bool); 10] = [
            (999.987_6, 1000.0, false),  // ~65534.2 codes
            (610.367_3, 1000.0, false),  // ~40000.6
            (0.123_456_7, 0.13, false),  // ~62236
            (17.351_2, 1000.0, false),   // ~1137.1
            (0.057_31, 1000.0, false),   // ~3.76
            (0.004_99, 1000.0, false),   // ~0.33
            (-376.811_1, 400.0, true),   // ~-30868.4
            (123.456_7, 130.0, true),    // ~31117.3
            (-0.012_3, 1000.0, true),    // ~-0.40
            (2.5e-3, 3.3e-3, false),     // ~49647.7
        ];
        let mut worst_old = 0.0f64;
        for (x, scale, signed) in cases {
            let f = if signed { 32767.0 / scale } else { 65535.0 / scale };
            let (mut new, mut old) = (0i64, 0i64);
            for k in 0..N {
                let u = k as f32 * (1.0 / N as f32);
                new += sr16_exact(x, f, u) as i64;
                old += (x * f + u).floor() as i64;
            }
            let w = want(x, f);
            let y = (x * f).abs();
            if y >= 1.0 {
                assert_eq!(new, w, "x {x} f {f}: exact rounding off by {} of 2^24", new - w);
            } else {
                assert!((new - w).abs() <= 2, "x {x} f {f}: exact rounding off by {} of 2^24", new - w);
            }
            worst_old = worst_old.max((old - w) as f64 / N as f64);
        }
        // The default's bias, as measured here: at least 1/1024 of a code on the cases near the row's top.
        assert!(worst_old > 1.0 / 1024.0, "the f32 sum's bias went away? worst {worst_old}");
    }

    /// The same through a whole row as `store_strat` rounds it (`sr_fill_u16`, the row's own seed): 2^22 entries of
    /// one value at ~40000.6 codes, mean code against the exact product. Exact: within 5 standard errors (0.0012);
    /// the default f32 sum: above by 0.003 (its 1/512 plus the product's rounding to 1/256).
    #[test]
    #[cfg_attr(miri, ignore = "4 million entries")]
    fn a_row_mean_is_the_true_value_with_exact_rounding() {
        let scale = 1000.0f32;
        let x = 610.367_3f32;
        let mut src = vec![x; 1 << 22];
        src[0] = scale;
        let enc = u16::MAX as f32 / scale;
        let seed = dither_seed(scale, &src);
        let v = x as f64 * enc as f64;
        let mut dst = vec![0u16; src.len()];
        let mean = |d: &[u16]| d[1..].iter().map(|&c| c as f64).sum::<f64>() / (d.len() - 1) as f64;
        sr_fill_u16(&mut dst, &src, enc, seed, true);
        let exact = mean(&dst) - v;
        sr_fill_u16(&mut dst, &src, enc, seed, false);
        let old = mean(&dst) - v;
        assert!(exact.abs() < 0.0012, "exact rounding: mean off by {exact}");
        assert!(old > 0.002, "default rounding: mean off by {old} (expected about +0.003)");
        // Each exact code is the helper's.
        sr_fill_u16(&mut dst, &src, enc, seed, true);
        for i in [0usize, 1, 2, 1000, src.len() - 1] {
            assert_eq!(dst[i], sr16_exact(src[i], enc, dither(seed, i)).clamp(0.0, 65535.0) as u16);
        }
    }

    #[test]
    fn the_setting_is_off_unless_asked_for() {
        for off in [None, Some(""), Some("0"), Some("off"), Some("bogus")] {
            assert!(!exact_dither_from_env(off), "{off:?}");
        }
        for on in ["1", "on", "true", "exact", " exact "] {
            assert!(exact_dither_from_env(Some(on)), "{on}");
        }
    }
}
