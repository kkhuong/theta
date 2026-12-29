//! Multiway postflop betting tree (2 to 4 players).
//!
//! Amounts are integers in hundredths of a chip ("units"), as in theta-preflop. Players are numbered in
//! postflop action order (0 acts first on every street). The tree follows the HU engine's sizing
//! (theta-postflop `tree.rs`): a bet is a % of the pot, a raise a % of the pot after calling, a size
//! leaving less than `allin_threshold` x the pot behind becomes all-in, `cap` bets and raises per street.
//! On top of that, live-game caps (`Caps`, theta-preflop `tree/caps.rs` semantics): max bet / raise
//! increment, max street total, raises after the opening bet, bet increment, min bet.
//!
//! Storage (refactor phase 2): node bodies, action and child lists are in the tree's [`NodeArena`]
//! (`Built::nodes`), the regrets and strategy sums (f32 or 16-bit) are rows of per-tree [`Arena`]s, as in the
//! 2-way mode (`crate::arena`), instead of a heap allocation per node and per vector.
//!
//! All-ins for less than a full raise follow TDA rule 49A: a player who has acted may raise again only when facing at least
//! the last full raise, whether one all-in or several together put it there.
//! Simplification (documented in docs/reference/multiway.md): a raise is never larger than what the deepest opponent still in can call.

use super::scratch::Buf;
use crate::arena::{Arena, NodeArena, NodeBox, Row, Seq};
use std::ops::Deref;
use crate::cards::Card;

pub const UNIT: i64 = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreetMenu {
    /// Bets when nobody has bet on this street, % of the pot.
    pub bet: Vec<f64>,
    /// Raises, % of the pot after calling.
    pub raise: Vec<f64>,
    /// Always offer an all-in (bet or raise).
    pub allin: bool,
}

/// Live-game caps, in units (see theta-preflop `tree/caps.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caps {
    /// Largest bet, and largest raise increment over the street's largest bet.
    pub max_bet: Option<i64>,
    /// Largest total a player may have bet on one street.
    pub max_bet_total: Option<i64>,
    /// Raises allowed after the opening bet (Washington: 3).
    pub max_raises: Option<u32>,
    /// Bet and raise totals are multiples of this.
    pub bet_increment: Option<i64>,
    /// Smallest bet, and smallest raise increment.
    pub min_bet: Option<i64>,
}

impl Caps {
    pub fn is_off(&self) -> bool {
        *self == Caps::default()
    }
}

#[derive(Clone, Debug)]
pub struct TreeConfig {
    pub board: Vec<Card>,
    /// Pot at the start (units), contested by every player.
    pub pot: i64,
    /// Chips behind per player at the start (units), action order.
    pub stacks: Vec<i64>,
    /// `menus[player][street]`, street 0 = flop .. 2 = river.
    pub menus: Vec<[StreetMenu; 3]>,
    /// Bets + raises per street.
    pub cap: u32,
    pub allin_threshold: f64,
    pub caps: Caps,
    /// Bet totals are rounded to a multiple of this, and it is the smallest bet and raise (units; default one chip, as the HU engine).
    pub round_to: i64,
    /// Players whose only action at their first decision is to fold (tests, "sit out").
    pub sit_out: Vec<bool>,
    /// Units of one of the caller's chips: [`UNIT`], or more for a hand whose amounts hundredths of a chip cannot hold.
    /// Tokens name amounts in chips.
    pub chip: i64,
    /// Suit swaps (see `SWAPS`) under which every range is invariant: with `isomorphism`, a dealt card whose
    /// mirror under such a swap (that also fixes the board) was already dealt is not solved separately.
    pub iso_swaps: [bool; 6],
}

/// The six transpositions of two suits.
pub use crate::tree::SUIT_PAIRS as SWAPS;

/// A card under a suit swap.
#[inline]
pub fn swap_card(c: Card, sw: usize) -> Card {
    let (a, b) = SWAPS[sw];
    let suit = c % 4;
    let t = if suit == a { b } else if suit == b { a } else { suit };
    c - suit + t
}

impl TreeConfig {
    pub fn players(&self) -> usize {
        self.stacks.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Fold,
    Check,
    Call,
    /// Bet or raise to this street total (units).
    Bet(i64),
}

impl Act {
    /// `f`, `x`, `c` or `b` with the street total in chips of `chip` units.
    pub fn token(&self, chip: i64) -> String {
        match self {
            Act::Fold => "f".into(),
            Act::Check => "x".into(),
            Act::Call => "c".into(),
            Act::Bet(t) => format!("b{}", fmt_units(*t, chip)),
        }
    }
}

/// `u` units in chips of `chip` units, without trailing zeros, six decimals at most.
pub fn fmt_units(u: i64, chip: i64) -> String {
    if u % chip == 0 {
        format!("{}", u / chip)
    } else {
        let s = format!("{:.*}", chip.ilog10().min(6) as usize, u as f64 / chip as f64);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub struct ActionNode {
    pub player: usize,
    pub actions: Seq<Act>,
    pub children: Seq<Node>,
    /// `[action * hands + hand]`: rows of the tree's arenas (empty with 16-bit storage).
    pub regrets: Row<f32>,
    pub strat_sum: Row<f32>,
    /// Pot (units) when the decision is made, for display.
    pub pot: i64,
    /// Work below this node (terminal evaluations x hands), set by the solver: decides parallelism.
    pub work: u64,
    /// Node lock: these hands play this fixed strategy (current and average); the others learn.
    pub lock: Option<Box<Lock>>,
    /// 16-bit storage (then `regrets` and `strat_sum` are empty), in the tree's node arena.
    pub packed: Option<NodeBox<Packed>>,
    /// Predictive CFR+: the last instantaneous regrets (empty otherwise).
    pub pred: Vec<f32>,
    /// APCFR+ / APDCFR+: per hand, the sum of |r_t - r_t-1|^2, then of |R_t+1 - R_t|^2 (2 x hands).
    pub acc: Vec<f32>,
    /// On a tree with suits reduced, where the swaps still hold (`Ctx::twins`): the acting player's hands that are kept
    /// equal to their suit twin. `None`: every hand is its own.
    pub twins: Option<std::sync::Arc<Twins>>,
}

/// Which hands play as another does (`twins.rs`).
///
/// A tree with suits reduced solves one of two twin cards and reads the other's values with the suits swapped, which is
/// the real game only while twins play alike. They do by symmetry, but their values are rounded apart in the last bit
/// (sums in another order, 16-bit rows dithered by hand index), and 3-player CFR has no force that brings them back
/// together: the gap grows for as long as the solve runs, and the reduced tree's own gain cannot show it. So every
/// update copies the first twin's row to the others (results/3way_icm_baseline_2026-12-24).
pub use crate::twins::Class as Twins;

impl Twins {
    /// The first hand `lock` treats unlike its twin (and the twin), to the bit: one of the two locked alone, or to another row.
    pub fn parted_by(&self, lock: &Lock) -> Option<(u32, u32)> {
        let nh = lock.mask.len();
        self.pairs.iter().copied().find(|&(h, twin)| {
            let (h, t) = (h as usize, twin as usize);
            lock.mask[h] != lock.mask[t] || lock.strategy.chunks_exact(nh).any(|row| row[h].to_bits() != row[t].to_bits())
        })
    }
}

/// Regrets as i16 and strategy sums as u16, each with one scale per node (as postflop-solver does).
#[derive(Clone, Debug, Default)]
pub struct Packed {
    pub regrets: Row<i16>,
    pub rscale: f32,
    pub strat: Row<u16>,
    pub sscale: f32,
}

impl Packed {
    /// Zero rows of `m` entries from the tree's arenas (`sums: None`: no strategy sums).
    pub fn new_in(m: usize, regrets: &mut Arena<i16>, sums: Option<&mut Arena<u16>>) -> Packed {
        Packed { regrets: regrets.row(m), rscale: 0.0, strat: sums.map_or_else(Row::new, |a| a.row(m)), sscale: 0.0 }
    }

    /// Zero rows of `m` entries of their own.
    pub fn new(m: usize) -> Packed {
        Packed { regrets: Row::zeros(m), rscale: 0.0, strat: Row::zeros(m), sscale: 0.0 }
    }

    pub fn regrets(&self) -> Vec<f32> {
        self.regrets.iter().map(|&x| x as f32 * self.rscale).collect()
    }

    pub fn strat(&self) -> Vec<f32> {
        self.strat.iter().map(|&x| x as f32 * self.sscale).collect()
    }

    /// The regrets decoded into a scratch buffer.
    pub fn regrets_buf(&self) -> Buf {
        let mut b = Buf::uninit(self.regrets.len());
        for (o, &x) in b.iter_mut().zip(self.regrets.iter()) {
            *o = x as f32 * self.rscale;
        }
        b
    }

    /// The strategy sums decoded into a scratch buffer.
    pub fn strat_buf(&self) -> Buf {
        let mut b = Buf::uninit(self.strat.len());
        for (o, &x) in b.iter_mut().zip(self.strat.iter()) {
            *o = x as f32 * self.sscale;
        }
        b
    }

    /// Encode a decision's regrets and sums. By default (BUGS.md row 8; owner decision 2026-12-22) as the 2-way
    /// rows: `THETA_STOCHASTIC_ROUNDING`'s mode (the sums stochastically,
    /// the regrets too with `all`) and `THETA_EXACT_DITHER`; to nearest with `THETA_MULTIWAY_STOCHASTIC=0`
    /// (`set_stochastic_rounding(false)`).
    pub fn store(&mut self, regrets: &[f32], strat: &[f32]) {
        let mode = if stochastic_rounding() { crate::tree::stochastic_mode() } else { 0 };
        self.store_with(regrets, strat, mode, crate::tree::exact_dither());
    }

    /// `store` with the rounding given: `mode` as `tree::stochastic_mode` (0 nearest, 1 all stochastic, 2 the sums
    /// stochastic), `exact` the full dither (`tree::sr16_exact`). The stochastic rows use the 2-way rows' seed and
    /// dither (`tree::dither_seed`, `tree::dither`): reproducible on any thread count.
    pub fn store_with(&mut self, regrets: &[f32], strat: &[f32], mode: u8, exact: bool) {
        let rmax = regrets.iter().fold(0f32, |m, x| m.max(x.abs()));
        self.rscale = rmax / 32767.0;
        let inv = if rmax > 0.0 { 32767.0 / rmax } else { 0.0 };
        if mode == 1 {
            crate::tree::sr_fill_i16(&mut self.regrets[..], regrets, inv, crate::tree::dither_seed(rmax, regrets), exact);
        } else {
            crate::tree::near_fill_i16(&mut self.regrets[..], regrets, inv);
        }
        let smax = strat.iter().fold(0f32, |m, &x| m.max(x));
        self.sscale = smax / 65535.0;
        let inv = if smax > 0.0 { 65535.0 / smax } else { 0.0 };
        if mode != 0 {
            crate::tree::sr_fill_u16(&mut self.strat[..], strat, inv, crate::tree::dither_seed(smax, strat), exact);
        } else {
            for (o, &x) in self.strat.iter_mut().zip(strat) {
                *o = (x * inv).round() as u16;
            }
        }
    }
}

/// How [`Packed::store`] rounds, in the names of `crate::tree::rounding_name`: to nearest unless the 3-player
/// stochastic rounding is on ([`stochastic_rounding`]), then the 2-way tree's mode. tests/multiway_rounding.rs
/// holds the name to what the store does.
pub fn rounding_name() -> &'static str {
    if stochastic_rounding() { crate::tree::rounding_name() } else { "nearest" }
}

/// 0 off, 1 on, 255 not set yet (read `THETA_MULTIWAY_STOCHASTIC`).
static STOCHASTIC: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

/// Whether the 3-player 16-bit rows round stochastically (`Packed::store`). On by default (owner decision 2026-12-22;
/// BUGS.md row 8: to nearest is the rounding that stalled 2-way 16-bit solves at 0.3-0.65 % of the pot).
/// `THETA_MULTIWAY_STOCHASTIC` = `0` / `off` / `false` rounds to nearest (the old answers).
pub fn stochastic_rounding() -> bool {
    let m = STOCHASTIC.load(std::sync::atomic::Ordering::Relaxed);
    if m != 255 {
        return m == 1;
    }
    let off = matches!(std::env::var("THETA_MULTIWAY_STOCHASTIC").ok().as_deref().map(str::trim), Some("0") | Some("off") | Some("false"));
    let on = !off;
    STOCHASTIC.store(on as u8, std::sync::atomic::Ordering::Relaxed);
    on
}

/// Turn the 3-player 16-bit rows' stochastic rounding on or off for the process (`THETA_MULTIWAY_STOCHASTIC`).
pub fn set_stochastic_rounding(on: bool) {
    STOCHASTIC.store(on as u8, std::sync::atomic::Ordering::Relaxed);
}

#[derive(Clone, Debug)]
pub struct Lock {
    /// Per hand of the acting player.
    pub mask: Vec<bool>,
    /// `[action * hands + hand]`, rows sum to 1 for locked hands.
    pub strategy: Vec<f32>,
}

/// A slice of regrets: the f32 row itself, or the 16-bit row decoded into a scratch buffer.
enum Decoded<'a> {
    Row(&'a [f32]),
    Buf(Buf),
}

impl Deref for Decoded<'_> {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        match self {
            Decoded::Row(r) => r,
            Decoded::Buf(b) => b,
        }
    }
}

impl ActionNode {
    /// The actions as text ([`Act::token`]; `chip`: [`TreeConfig::chip`]).
    pub fn tokens(&self, chip: i64) -> Vec<String> {
        self.actions.iter().map(|a| a.token(chip)).collect()
    }

    /// Regrets and strategy sums as f32 (decoded when packed).
    pub fn state(&self) -> (std::borrow::Cow<'_, [f32]>, std::borrow::Cow<'_, [f32]>) {
        match &self.packed {
            Some(p) => (p.regrets().into(), p.strat().into()),
            None => ((&self.regrets[..]).into(), (&self.strat_sum[..]).into()),
        }
    }

    fn regrets_f32(&self) -> Decoded<'_> {
        match &self.packed {
            Some(p) => Decoded::Buf(p.regrets_buf()),
            None => Decoded::Row(&self.regrets),
        }
    }

    /// Update regrets and strategy sums in place (decode, `f`, encode when packed).
    pub fn update(&mut self, f: impl FnOnce(&mut [f32], &mut [f32])) {
        self.update_decoded(None, f)
    }

    /// `update` with the 16-bit regrets already decoded (`current_strategy_decoded` of this visit: the rows have not
    /// changed since), so they are not decoded twice.
    pub fn update_decoded(&mut self, regrets: Option<Buf>, f: impl FnOnce(&mut [f32], &mut [f32])) {
        match &mut self.packed {
            Some(p) => {
                let mut r = regrets.unwrap_or_else(|| p.regrets_buf());
                debug_assert_eq!(r.len(), p.regrets.len());
                let mut s = p.strat_buf();
                f(&mut r, &mut s);
                p.store(&r, &s);
            }
            None => f(&mut self.regrets, &mut self.strat_sum),
        }
        self.tie();
    }

    /// Suit twins' stored regrets and sums made equal (`Twins`); after the 16-bit rows are written, whose dither differs
    /// from hand to hand.
    pub fn tie(&mut self) {
        let Some(t) = &self.twins else { return };
        match &mut self.packed {
            Some(p) => {
                t.tie(&mut p.regrets[..]);
                t.tie(&mut p.strat[..]);
            }
            None => {
                t.tie(&mut self.regrets[..]);
                t.tie(&mut self.strat_sum[..]);
            }
        }
    }

    /// Whether hand `h` of the acting player is nodelocked here.
    pub fn locked(&self, h: usize) -> bool {
        self.lock.as_ref().is_some_and(|l| l.mask[h])
    }

    /// Puts a nodelock here (`line`), in place of an earlier one. Refused, nothing changed, where it plays suit twins apart on a
    /// reduced tree (`twins`): the tie would teach one of the two what the other learned, and the rest of the tree
    /// would be solved as if both were held.
    pub(super) fn set_lock(&mut self, lock: Lock, line: &str, hands: &[u16]) -> Result<(), String> {
        if let Some((h, twin)) = self.twins.as_ref().and_then(|t| t.parted_by(&lock)) {
            let name = |h: u32| {
                let (a, b) = crate::multiway::showdown::combo_cards_table()[hands[h as usize] as usize];
                format!("{}{}", crate::cards::card_str(b), crate::cards::card_str(a))
            };
            return Err(format!(
                "the lock at '{line}' does not treat {} as {}, and this tree solves one suit for both: build it with every suit (isomorphism off)",
                name(h),
                name(twin)
            ));
        }
        self.lock = Some(Box::new(lock));
        Ok(())
    }

    fn apply_lock(&self, out: &mut [f32]) {
        if let Some(l) = &self.lock {
            let nh = l.mask.len();
            for (h, &m) in l.mask.iter().enumerate() {
                if m {
                    for a in 0..self.actions.len() {
                        out[a * nh + h] = l.strategy[a * nh + h];
                    }
                }
            }
        }
    }

    /// Current (regret-matching) strategy with the lock applied.
    pub fn current_strategy(&self, nh: usize) -> Buf {
        self.current_strategy_decoded(nh).0
    }

    /// `current_strategy` and, with 16-bit storage, the regrets it decoded (for `update_decoded`).
    pub fn current_strategy_decoded(&self, nh: usize) -> (Buf, Option<Buf>) {
        // Only the regrets (decoded when packed).
        let r = self.regrets_f32();
        let mut s = Buf::zeroed(r.len());
        if self.pred.is_empty() {
            crate::multiway::solver::regret_match(&r, self.actions.len(), nh, &mut s);
        } else {
            // Predictive CFR+: regret-match the regrets plus the last instantaneous regrets.
            let mut rp = Buf::uninit(r.len());
            for ((o, a), b) in rp.iter_mut().zip(r.iter()).zip(&self.pred) {
                *o = a + b;
            }
            crate::multiway::solver::regret_match(&rp, self.actions.len(), nh, &mut s);
            // The prediction is not in the stored rows.
            if let Some(t) = &self.twins {
                t.tie(&mut s);
            }
        }
        self.apply_lock(&mut s);
        (s, match r {
            Decoded::Buf(b) => Some(b),
            Decoded::Row(_) => None,
        })
    }

    /// The strategy an iteration plays: regret matching of `hat x R + w x m` with the
    /// prediction's step `w` fixed (`pred_step`) or adaptive per hand (`adaptive = Some(alpha_max)`:
    /// `w = 1 / (1 + min(sqrt(acc_r / acc_R), alpha_max))`, APCFR+). No prediction stored: the
    /// regret match of `R`.
    pub fn played_strategy(&self, nh: usize, hat: f32, pred_step: f32, adaptive: Option<f32>) -> Buf {
        if self.pred.is_empty() || (hat == 1.0 && pred_step == 1.0 && adaptive.is_none()) {
            return self.current_strategy(nh);
        }
        let r = self.regrets_f32();
        let w: Vec<f32> = (0..nh)
            .map(|h| match adaptive {
                Some(amax) if self.acc.len() == 2 * nh => {
                    let (num, den) = (self.acc[h], self.acc[nh + h]);
                    1.0 / (1.0 + if den > 0.0 { (num / den).sqrt().min(amax) } else { amax })
                }
                Some(amax) => 1.0 / (1.0 + amax),
                None => pred_step,
            })
            .collect();
        let rp: Vec<f32> = r.iter().zip(&self.pred).enumerate().map(|(i, (a, b))| a * hat + b * w[i % nh]).collect();
        let mut s = Buf::zeroed(r.len());
        crate::multiway::solver::regret_match(&rp, self.actions.len(), nh, &mut s);
        // The prediction and its step are not in the stored rows.
        if let Some(t) = &self.twins {
            t.tie(&mut s);
        }
        self.apply_lock(&mut s);
        s
    }

    /// Average strategy with the lock applied.
    pub fn average_strategy(&self, nh: usize) -> Vec<f32> {
        let (r, sum) = self.state();
        // Low-memory mode (`Game::set_last_iterate`): no sums, the current strategy.
        if sum.is_empty() && !r.is_empty() {
            let mut s = vec![0f32; r.len()];
            crate::multiway::solver::regret_match(&r, self.actions.len(), nh, &mut s);
            self.apply_lock(&mut s);
            return s;
        }
        let mut s = crate::multiway::solver::average(&sum, self.actions.len(), nh);
        self.apply_lock(&mut s);
        s
    }
}

/// The node at `line` (tokens joined by '-': `x`, `c`, `f`, `b<total>`, `/Kh` for a dealt card).
pub fn find_mut<'n>(node: &'n mut Node, line: &str, chip: i64) -> Result<&'n mut ActionNode, String> {
    let mut cur = node;
    for tok in line.split('-').map(str::trim).filter(|t| !t.is_empty()) {
        cur = match cur {
            Node::Action(a) => {
                let i = a.actions.iter().position(|x| x.token(chip) == tok).ok_or_else(|| {
                    format!("no action '{tok}' in line '{line}' (actions: {})", a.tokens(chip).join(" "))
                })?;
                &mut a.children[i]
            }
            Node::Chance(c) => {
                let card = tok.trim_start_matches('/');
                let i = match c.cards.iter().position(|&x| crate::cards::card_str(x) == card) {
                    Some(i) => i,
                    None => return Err(iso_error(c, card, line)),
                };
                &mut c.children[i]
            }
            Node::Terminal(_) => return Err(format!("line '{line}' goes past the end of the hand")),
        };
    }
    match cur {
        Node::Action(a) => Ok(a),
        _ => Err(format!("line '{line}' is not a decision")),
    }
}

pub struct ChanceNode {
    /// Cards dealt (one child each), in order.
    pub cards: Seq<Card>,
    pub children: Seq<Node>,
    /// Isomorphic cards not solved: (card, index of its representative in `cards`, suit swap).
    pub iso: Seq<(Card, u32, u8)>,
    pub work: u64,
}

pub struct TerminalNode {
    /// Index into `Game::payoffs`.
    pub pay: u32,
    /// River context (showdown with 2+ players), `u32::MAX` for a fold.
    pub river: u32,
    /// Players not folded.
    pub active: u8,
}

pub enum Node {
    /// Bodies in the tree's node arena (`crate::arena::NodeBox`): terminals (most of a tree) stay small.
    Action(NodeBox<ActionNode>),
    Chance(NodeBox<ChanceNode>),
    Terminal(TerminalNode),
}

/// What decides a terminal's payoffs: postflop investment of each player and who folded.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EndKey {
    pub invested: Vec<i64>,
    pub folded: Vec<bool>,
}

#[derive(Clone)]
struct State {
    board: Vec<Card>,
    invested: Vec<i64>,
    street_bet: Vec<i64>,
    folded: Vec<bool>,
    /// Players who still have to act on this street.
    pending: Vec<bool>,
    /// Players who have acted on this street.
    acted: Vec<bool>,
    to_act: usize,
    bets: u32,
    /// Largest raise increment this street (min raise).
    last_inc: i64,
    first_decision: Vec<bool>,
}

/// Collected while building: payoff keys and river boards.
pub struct Built {
    pub root: Node,
    pub ends: Vec<EndKey>,
    pub rivers: Vec<Vec<Card>>,
    pub action_nodes: usize,
    pub terminals: usize,
}

pub struct Builder<'a> {
    cfg: &'a TreeConfig,
    ends: Vec<EndKey>,
    end_ids: std::collections::HashMap<EndKey, u32>,
    rivers: Vec<Vec<Card>>,
    river_ids: std::collections::HashMap<Vec<Card>, u32>,
    current_river: u32,
    action_nodes: usize,
    terminals: usize,
    limit: usize,
    /// Node bodies, action and child lists, depth-first (a body before its subtree).
    nodes: NodeArena,
}

pub fn build(cfg: &TreeConfig, node_limit: usize) -> Result<Built, String> {
    let n = cfg.players();
    if !(2..=4).contains(&n) {
        return Err("2 to 4 players".into());
    }
    if cfg.menus.len() != n || cfg.sit_out.len() != n {
        return Err("one bet menu per player".into());
    }
    let most = cfg.stacks.iter().copied().max().unwrap_or(0) as f64;
    let step = cfg.round_to.max(1).max(cfg.caps.min_bet.unwrap_or(0)) as f64;
    crate::raises::check(cfg.pot as f64, most, step, cfg.menus.iter().flatten().flat_map(|m| m.raise.iter().copied()), cfg.cap.min(cfg.caps.max_raises.map_or(u32::MAX, |m| m.saturating_add(1))))?;
    let mut b = Builder {
        cfg,
        ends: vec![],
        end_ids: Default::default(),
        rivers: vec![],
        river_ids: Default::default(),
        current_river: u32::MAX,
        action_nodes: 0,
        terminals: 0,
        limit: node_limit,
        nodes: NodeArena::with_capacity(0),
    };
    let root = b.street_start(State::new(cfg))?;
    Ok(Built { root, ends: b.ends, rivers: b.rivers, action_nodes: b.action_nodes, terminals: b.terminals })
}

impl<'a> Builder<'a> {
    fn behind(&self, s: &State, p: usize) -> i64 {
        self.cfg.stacks[p] - s.invested[p]
    }

    fn pot_now(&self, s: &State) -> i64 {
        self.cfg.pot + s.invested.iter().sum::<i64>()
    }

    fn end(&mut self, s: &State) -> Result<Node, String> {
        self.terminals += 1;
        let key = EndKey { invested: s.invested.clone(), folded: s.folded.clone() };
        let pay = match self.end_ids.get(&key) {
            Some(&i) => i,
            None => {
                let i = self.ends.len() as u32;
                self.ends.push(key.clone());
                self.end_ids.insert(key, i);
                i
            }
        };
        let active = s.folded.iter().filter(|f| !**f).count();
        let river = if active >= 2 {
            debug_assert_eq!(s.board.len(), 5);
            self.current_river
        } else {
            u32::MAX
        };
        Ok(Node::Terminal(TerminalNode { pay, river, active: active as u8 }))
    }

    /// A new street begins with board `s.board` (or the hand ends).
    fn street_start(&mut self, mut s: State) -> Result<Node, String> {
        let n = self.cfg.players();
        if s.board.len() == 5 {
            // One context per distinct river board (terminals below refer to it).
            let mut key = s.board.clone();
            key.sort_unstable();
            self.current_river = match self.river_ids.get(&key) {
                Some(&i) => i,
                None => {
                    let i = self.rivers.len() as u32;
                    self.rivers.push(s.board.clone());
                    self.river_ids.insert(key, i);
                    i
                }
            };
        }
        let live: Vec<usize> = (0..n).filter(|&p| !s.folded[p]).collect();
        if live.len() == 1 {
            return self.end(&s);
        }
        let can_act: Vec<usize> = live.iter().copied().filter(|&p| self.behind(&s, p) > 0).collect();
        if can_act.len() <= 1 {
            // Everyone (but one) is all-in: run the board out.
            if s.board.len() == 5 {
                return self.end(&s);
            }
            return self.chance(s);
        }
        s.street_bet = vec![0; n];
        s.bets = 0;
        s.last_inc = 0;
        s.pending = (0..n).map(|p| can_act.contains(&p)).collect();
        s.acted = vec![false; n];
        s.to_act = can_act[0];
        self.action(s)
    }

    fn chance(&mut self, s: State) -> Result<Node, String> {
        let body = self.nodes.reserve::<ChanceNode>();
        let mut used = 0u64;
        for &c in &s.board {
            used |= 1 << c;
        }
        // The 2-way tree's rule: swaps that fix the starting board and every range, and touch no card dealt since.
        let root = self.cfg.board.len();
        let live = crate::tree::live_pairs(&s.board[root..], &crate::tree::board_pairs(&s.board[..root], &self.cfg.iso_swaps));
        let swaps: Vec<usize> = (0..6).filter(|&sw| live[sw]).collect();
        let mut cards: Vec<Card> = vec![];
        let mut iso = vec![];
        for c in (0..52u8).filter(|c| used >> c & 1 == 0) {
            match swaps.iter().find_map(|&sw| cards.iter().position(|&r| swap_card(r, sw) == c).map(|i| (i, sw))) {
                Some((i, sw)) => iso.push((c, i as u32, sw as u8)),
                None => cards.push(c),
            }
        }
        // The lists right after the body, then each child's subtree (depth-first pre-order, as the 2-way builder).
        let (cards_s, iso) = (self.nodes.seq(cards.iter().copied()), self.nodes.seq(iso));
        let mut children = self.nodes.reserve_seq::<Node>(cards.len());
        for &c in &cards {
            let mut t = s.clone();
            t.board.push(c);
            children.push(self.street_start(t)?);
        }
        let children = children.finish();
        Ok(Node::Chance(body.init(ChanceNode { cards: cards_s, children, iso, work: 0 })))
    }

    /// After an action: next player, or the street / hand ends.
    fn next(&mut self, s: State) -> Result<Node, String> {
        let n = self.cfg.players();
        let live = s.folded.iter().filter(|f| !**f).count();
        if live == 1 {
            return self.end(&s);
        }
        if let Some(k) = (1..=n).map(|k| (s.to_act + k) % n).find(|&p| s.pending[p]) {
            let mut t = s;
            t.to_act = k;
            return self.action(t);
        }
        // Street over.
        if s.board.len() == 5 {
            return self.end(&s);
        }
        self.chance(s)
    }

    /// A computed total (a share of the pot) in whole steps, as 2-way.
    fn round(&self, t: f64) -> i64 {
        let r = self.cfg.round_to.max(1);
        theta_runtime::amount::steps(t, r as f64) as i64 * r
    }

    fn action(&mut self, s: State) -> Result<Node, String> {
        self.action_nodes += 1;
        if self.action_nodes + self.terminals > self.limit {
            return Err(format!("the tree has more than {} nodes: use fewer bet sizes or a later street", self.limit));
        }
        let cfg = self.cfg;
        let n = cfg.players();
        let p = s.to_act;
        let street = s.board.len() - 3;
        let menu = &cfg.menus[p][street];
        let max_bet = *s.street_bet.iter().max().unwrap();
        let facing = max_bet - s.street_bet[p];
        let behind = self.behind(&s, p);
        let pot_now = self.pot_now(&s);
        let all_in = s.street_bet[p] + behind;
        // Deepest opponent still in who can call more: no point raising beyond what they can put in.
        let opp_top = (0..n)
            .filter(|&o| o != p && !s.folded[o])
            .map(|o| s.street_bet[o] + self.behind(&s, o))
            .max()
            .unwrap_or(0);
        let others_can_act = (0..n).any(|o| o != p && !s.folded[o] && self.behind(&s, o) > 0);
        let mut actions = Vec::new();
        if cfg.sit_out[p] && s.first_decision[p] {
            actions.push(Act::Fold);
        } else {
            let mut wanted: Vec<f64> = Vec::new();
            let full_raise = s.last_inc.max(cfg.caps.min_bet.unwrap_or(0));
            let reopened = !theta_runtime::rules::TDA_RAISES || !s.acted[p] || facing >= full_raise;
            let can_raise = behind > facing && others_can_act && s.bets < cfg.cap && opp_top > max_bet && reopened;
            if facing <= 0 {
                actions.push(Act::Check);
                if can_raise {
                    for &pct in &menu.bet {
                        wanted.push(s.street_bet[p] as f64 + pct / 100.0 * pot_now as f64);
                    }
                }
            } else {
                actions.push(Act::Fold);
                actions.push(Act::Call);
                if can_raise {
                    let after_call = pot_now + facing;
                    for &pct in &menu.raise {
                        wanted.push(max_bet as f64 + pct / 100.0 * after_call as f64);
                    }
                }
            }
            if can_raise {
                let top = all_in.min(opp_top);
                // A step, as 2-way: one of the caller's chips is a whole blind where he counts in blinds, and a five-thousandth of one in chips.
                let min_inc = s.last_inc.max(cfg.round_to.max(1)).max(cfg.caps.min_bet.unwrap_or(0));
                let min_to = (max_bet + min_inc).min(all_in);
                // (As `crate::tree`: a largest bet that keeps the all-in out leaves no all-in for a size to become.)
                let within = |most: Option<i64>| most.is_none_or(|m| top <= m);
                let all_in_allowed = within(cfg.caps.max_bet.map(|by| max_bet + by)) && within(cfg.caps.max_bet_total);
                let mut totals: Vec<i64> = Vec::new();
                for w in wanted {
                    let mut t = self.round(w).max(min_to).min(top);
                    let left = all_in - t;
                    let after_pot = pot_now + (t - s.street_bet[p]);
                    // (The product to the nearest unit, as 2-way: blinds and chips decide alike.)
                    if t >= top || all_in_allowed && left < (cfg.allin_threshold * after_pot as f64).round() as i64 {
                        t = top;
                    }
                    totals.push(t);
                }
                if menu.allin {
                    totals.push(top);
                }
                let totals = self.apply_caps(&s, p, totals, top, min_to, max_bet);
                for t in totals {
                    if t > max_bet && !actions.contains(&Act::Bet(t)) {
                        actions.push(Act::Bet(t));
                    }
                }
            }
        }
        let body = self.nodes.reserve::<ActionNode>();
        let acts = self.nodes.seq(actions.iter().copied());
        let mut children = self.nodes.reserve_seq::<Node>(actions.len());
        for &a in &actions {
            children.push(self.after(&s, a)?);
        }
        let (actions, children) = (acts, children.finish());
        Ok(Node::Action(body.init(ActionNode {
            player: p,
            actions,
            children,
            regrets: Row::new(),
            strat_sum: Row::new(),
            pot: pot_now,
            work: 0,
            lock: None,
            packed: None,
            pred: vec![],
            acc: vec![],
            twins: None,
        })))
    }

    /// theta-preflop `BetCaps::apply` on the totals offered (units): `top` is the largest legal total
    /// (all-in, or what the deepest opponent can match), `min_to` the smallest legal raise total.
    fn apply_caps(&self, s: &State, p: usize, sizes: Vec<i64>, top_legal: i64, min_to: i64, max_bet: i64) -> Vec<i64> {
        let caps = &self.cfg.caps;
        let mut sizes = sizes;
        if caps.is_off() || sizes.is_empty() {
            sizes.sort_unstable();
            sizes.dedup();
            return sizes;
        }
        // `bets` counts the opening bet and the raises after it.
        if caps.max_raises.is_some_and(|m| s.bets > m) {
            return vec![];
        }
        let mut top = top_legal;
        if let Some(by) = caps.max_bet {
            top = top.min(max_bet + by);
        }
        if let Some(t) = caps.max_bet_total {
            top = top.min(t);
        }
        if top < min_to && top != top_legal {
            return vec![];
        }
        let mut low = min_to;
        if let Some(by) = caps.min_bet {
            low = low.max(max_bet + by);
        }
        let step = caps.bet_increment.unwrap_or(1).max(1);
        let (low, high) = ((low + step - 1).div_euclid(step) * step, top.div_euclid(step) * step);
        let _ = p;
        let mut out: Vec<i64> = sizes
            .into_iter()
            .filter_map(|x| {
                if x >= top && top == top_legal {
                    return Some(top_legal);
                }
                let nearest = (x.min(top) + step / 2).div_euclid(step) * step;
                (low <= high).then(|| nearest.clamp(low, high))
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn after(&mut self, s: &State, a: Act) -> Result<Node, String> {
        let t = s.after(self.cfg, a);
        self.next(t)
    }
}

impl State {
    fn new(cfg: &TreeConfig) -> State {
        let n = cfg.players();
        State {
            board: cfg.board.clone(),
            invested: vec![0; n],
            street_bet: vec![0; n],
            folded: vec![false; n],
            pending: (0..n).map(|p| cfg.stacks[p] > 0).collect(),
            acted: vec![false; n],
            to_act: 0,
            bets: 0,
            last_inc: 0,
            first_decision: vec![true; n],
        }
    }

    /// The chips after the player to act did `a`.
    fn after(&self, cfg: &TreeConfig, a: Act) -> State {
        let (s, n, p) = (self, cfg.players(), self.to_act);
        let behind = |s: &State, p: usize| cfg.stacks[p] - s.invested[p];
        let mut t = s.clone();
        t.first_decision[p] = false;
        t.pending[p] = false;
        t.acted[p] = true;
        let max_bet = *s.street_bet.iter().max().unwrap();
        match a {
            Act::Fold => t.folded[p] = true,
            Act::Check => {}
            Act::Call => {
                let add = (max_bet - s.street_bet[p]).min(behind(s, p));
                t.street_bet[p] += add;
                t.invested[p] += add;
            }
            Act::Bet(total) => {
                let add = total - s.street_bet[p];
                t.street_bet[p] = total;
                t.invested[p] += add;
                t.bets += 1;
                t.last_inc = t.last_inc.max(total - max_bet);
                // Everyone else still in with chips must act again.
                for o in 0..n {
                    if o != p && !t.folded[o] && behind(&t, o) > 0 {
                        t.pending[o] = true;
                    }
                }
            }
        }
        t
    }
}

/// The chips along a line of the tree, moved as the tree was built: for readers, who have the nodes but not the state between them. Units.
pub struct Chips<'a> {
    cfg: &'a TreeConfig,
    s: State,
    /// What each player had put in before this street.
    before: Vec<i64>,
}

impl<'a> Chips<'a> {
    pub fn new(cfg: &'a TreeConfig) -> Self {
        Chips { cfg, s: State::new(cfg), before: vec![0; cfg.players()] }
    }

    /// `player`, who acts at a node, does `a`.
    pub fn act(&mut self, player: usize, a: Act) {
        self.s.to_act = player;
        self.s = self.s.after(self.cfg, a);
    }

    /// A card is dealt.
    pub fn deal(&mut self) {
        self.before.clone_from(&self.s.invested);
        self.s.street_bet.fill(0);
    }

    pub fn folded(&self) -> &[bool] {
        &self.s.folded
    }

    /// What each player put in on this street.
    pub fn put(&self) -> &[i64] {
        &self.s.street_bet
    }

    pub fn behind(&self) -> Vec<i64> {
        self.cfg.stacks.iter().zip(&self.s.invested).map(|(stack, paid)| stack - paid).collect()
    }

    pub fn pot(&self) -> i64 {
        self.cfg.pot + self.s.invested.iter().sum::<i64>()
    }

    /// The pot when the street began.
    pub fn pot_start(&self) -> i64 {
        self.cfg.pot + self.before.iter().sum::<i64>()
    }

    pub fn to_call(&self, player: usize) -> i64 {
        let mut then = Chips { cfg: self.cfg, s: self.s.clone(), before: vec![] };
        then.act(player, Act::Call);
        then.s.invested[player] - self.s.invested[player]
    }

    /// The effective stack of `player` when the street began, against the players still in.
    pub fn effective(&self, player: usize) -> i64 {
        let had = |p: usize| self.cfg.stacks[p] - self.before[p];
        let others = (0..self.cfg.players()).filter(|&p| p != player && !self.s.folded[p]).map(had).max();
        had(player).min(others.unwrap_or(0))
    }
}

/// Visit every action node (path tokens joined by '-', chance cards as `/Kh/`); `chip`: the tree's [`TreeConfig::chip`].
pub fn walk<'n>(node: &'n Node, chip: i64, path: &mut Vec<String>, f: &mut dyn FnMut(&[String], &'n ActionNode)) {
    match node {
        Node::Action(a) => {
            f(path, a);
            for (act, c) in a.actions.iter().zip(&a.children) {
                path.push(act.token(chip));
                walk(c, chip, path, f);
                path.pop();
            }
        }
        Node::Chance(c) => {
            for (card, ch) in c.cards.iter().zip(&c.children) {
                path.push(format!("/{}", crate::cards::card_str(*card)));
                walk(ch, chip, path, f);
                path.pop();
            }
        }
        Node::Terminal(_) => {}
    }
}

/// The error for a card that is not a child of a chance node: on the board or a hand already, or isomorphic.
pub fn iso_error(c: &ChanceNode, card: &str, line: &str) -> String {
    match c.iso.iter().find(|x| crate::cards::card_str(x.0) == card) {
        Some(&(_, i, _)) => format!(
            "'{card}' in line '{line}' is solved as its suit-isomorphic card '{}' (same strategies with the suits swapped); \
             use that card, or \"isomorphism\": false",
            crate::cards::card_str(c.cards[i as usize])
        ),
        None => format!("card '{card}' can't be dealt in line '{line}'"),
    }
}

#[cfg(test)]
mod packed_rounding_tests {
    use super::Packed;

    /// Rule 49 of the TDA, example 1 (2026 addendum): A bets 100, B all-in 125, C calls, D all-in 200. A faces 100, a full raise,
    /// and may raise; after A's call C faces 75 and may not, after A's raise to 300 C faces 175 and may. One short all-in alone
    /// (3-A) opens nothing.
    #[test]
    fn short_all_ins_reopen_by_what_a_player_faces() {
        use super::{build, find_mut, Act, Caps, StreetMenu, TreeConfig};
        let menu = StreetMenu { bet: vec![25.0], raise: vec![1.0], allin: true };
        let cfg = TreeConfig {
            board: vec![0, 5, 10, 15, 20],
            pot: 40_000,
            stacks: vec![500_000, 12_500, 500_000, 20_000],
            menus: vec![[menu.clone(), menu.clone(), menu]; 4],
            cap: 9,
            allin_threshold: 0.0,
            caps: Caps::default(),
            round_to: 100,
            chip: super::UNIT,
            sit_out: vec![false; 4],
            iso_swaps: [false; 6],
        };
        let mut built = build(&cfg, 1_000_000).unwrap();
        let mut may = |line: &str| {
            let node = find_mut(&mut built.root, line, super::UNIT).unwrap();
            (node.player, node.actions.iter().any(|a| matches!(a, Act::Bet(_))))
        };
        let first = "b100-b125-c-b200";
        assert_eq!(may(first), (0, true));
        assert_eq!(may(&format!("{first}-c")), (2, false));
        assert_eq!(may(&format!("{first}-b300")), (2, true));
        assert_eq!(may("b100-b125-c-f"), (0, false), "one short all-in");
        assert_eq!(may("b100-b125"), (2, true), "who has not acted may raise");
    }

    /// Bets below a blind, and a smallest bet of a blind beside a threshold: the same tree typed in blinds (0.5 / 1) and in chips (2,500 / 5,000). Until
    /// 2026-12-26 the smallest bet was one of the caller's chips.
    #[test]
    fn small_bets_are_the_same_in_blinds_and_in_chips() {
        use super::{build, Act, Caps, Node, StreetMenu, TreeConfig};
        fn walk(n: &Node, one: i64, out: &mut Vec<Vec<i64>>) {
            match n {
                Node::Action(a) => {
                    out.push(a.actions.iter().map(|x| if let Act::Bet(t) = x { *t * 1000 / one } else { -1 }).collect());
                    a.children.iter().for_each(|c| walk(c, one, out));
                }
                Node::Chance(c) => c.children.iter().take(1).for_each(|c| walk(c, one, out)),
                Node::Terminal(_) => {}
            }
        }
        // `blind`: units of a big blind; `chip`: of one of the caller's chips.
        let tree = |blind: i64, chip: i64, pct: f64, threshold: f64, min_bet: bool| {
            let menu = StreetMenu { bet: vec![pct], raise: vec![pct, 40.0], allin: true };
            let cfg = TreeConfig {
                board: vec![0, 5, 10, 15, 20],
                pot: blind * 19 / 2,
                stacks: vec![blind * 12, blind * 5, blind * 21 / 2],
                menus: vec![[menu.clone(), menu.clone(), menu]; 3],
                cap: 3,
                allin_threshold: threshold,
                caps: Caps { min_bet: min_bet.then_some(blind), ..Caps::default() },
                round_to: blind / 20,
                chip,
                sit_out: vec![false; 3],
                iso_swaps: [false; 6],
            };
            let mut out = vec![];
            walk(&build(&cfg, 1_000_000).unwrap().root, blind, &mut out);
            out
        };
        for pct in [1.0, 7.0] {
            for threshold in [0.0, 0.3] {
                for min_bet in [false, true] {
                    let (blinds, chips) = (tree(10_000, 10_000, pct, threshold, min_bet), tree(500_000, 100, pct, threshold, min_bet));
                    assert_eq!(blinds[0][1], if min_bet { 1000 } else if pct == 1.0 { 100 } else { 650 }, "{pct} %, a smallest bet {min_bet}");
                    assert!(blinds == chips, "{pct} %, {threshold}, {min_bet}: {:?}", blinds.iter().zip(&chips).find(|(a, b)| a != b));
                }
            }
        }
    }

    /// BUGS.md row 8: a 3-player 16-bit row rounds its sums to nearest, so a hand whose sum is 0.3 of a step below
    /// its decision's largest stores 0 every time and stops learning (the stall 2-way 16-bit solves had before
    /// 2026-12-20). With stochastic rounding (mode 2, the 2-way default; exact dither or not) the row's mean code is
    /// 0.3 within 5 standard errors.
    #[test]
    fn small_sums_survive_with_stochastic_rounding() {
        let n = 1 << 16;
        let mut sums = vec![0.3f32 / 65535.0; n];
        sums[0] = 1.0;
        let regrets = vec![0.0f32; n];
        let mean = |p: &Packed| p.strat.iter().skip(1).map(|&c| c as f64).sum::<f64>() / (n - 1) as f64;
        let mut p = Packed::new(n);
        p.store_with(&regrets, &sums, 0, false);
        assert_eq!(mean(&p), 0.0, "to nearest: every small sum rounds away");
        let se = (0.21f64 / n as f64).sqrt();
        for exact in [false, true] {
            p.store_with(&regrets, &sums, 2, exact);
            let m = mean(&p);
            assert!((m - 0.3).abs() < 5.0 * se, "stochastic (exact {exact}): mean code {m}, want 0.3");
            assert_eq!(p.strat[0], 65535);
            assert!(p.regrets.iter().all(|&r| r == 0));
        }
        // Mode 1 rounds the regrets stochastically too: 0.3 of a step on average.
        let mut regrets = vec![0.3f32 / 32767.0; n];
        regrets[0] = -1.0;
        p.store_with(&regrets, &sums, 1, true);
        let m = p.regrets.iter().skip(1).map(|&c| c as f64).sum::<f64>() / (n - 1) as f64;
        assert!((m - 0.3).abs() < 5.0 * se, "stochastic regrets: mean code {m}, want 0.3");
        assert_eq!(p.regrets[0], -32767);
    }

    /// On by default: `store` rounds as the 2-way rows unless `THETA_MULTIWAY_STOCHASTIC` turns it off.
    #[test]
    fn store_rounds_stochastically_by_default() {
        if std::env::var_os("THETA_MULTIWAY_STOCHASTIC").is_some() {
            return;
        }
        assert!(super::stochastic_rounding());
        assert_eq!(super::rounding_name(), crate::tree::rounding_name());
    }
}
