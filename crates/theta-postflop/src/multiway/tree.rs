//! Multiway postflop betting tree (2 to 4 players).
//!
//! Amounts are integers in hundredths of a chip ("units"), as in theta-preflop. Players are numbered in
//! postflop action order (0 acts first on every street). The tree follows the HU engine's sizing
//! (theta-postflop `tree.rs`): a bet is a % of the pot, a raise a % of the pot after calling, a size
//! leaving less than `allin_threshold` x the pot behind becomes all-in, `cap` bets and raises per street; the menus are its
//! [`StreetSizes`], and one function says what of them is offered (`crate::betting_rules::Turn::plays`).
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

use theta_runtime::error::{Case, Error};
use theta_runtime::fault::Fault;
use crate::lock_error::LockError;
use std::fmt;
use theta_runtime::err;
use super::scratch::Buf;
use crate::betting_rules::{act, most_wagers, new_street, next_to_act, plays_differ, Chips, Limits, Offer, Play, Seat, Turn, Wagers};
use crate::arena::{Arena, NodeArena, NodeBox, Row, Seq};
use std::ops::Deref;
use crate::cards::Card;
use crate::street_sizes::StreetSizes;
use crate::solver::fast::{average_into, regret_match_into};

pub const UNIT: i64 = 100;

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
    /// Smallest bet.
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
    pub menus: Vec<[StreetSizes; 3]>,
    /// Bets + raises per street.
    pub cap: u32,
    pub allin_threshold: f64,
    /// As the 2-way tree's (`crate::tree::TreeConfig::allin_commit`).
    pub allin_commit: [f64; 3],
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

    /// What it allows on every street (`crate::betting_rules`).
    fn limits(&self) -> Limits<i64> {
        Limits {
            wagers: most_wagers(self.cap, self.caps.max_raises),
            least: self.round_to.max(1),
            min_bet: -self.whole(-self.caps.min_bet.unwrap_or(0)),
            max_bet: self.caps.max_bet,
            max_total: self.caps.max_bet_total,
            capped: !self.caps.is_off(),
        }
    }
}

/// As `crate::tree::smallest_bet_matters`.
pub fn smallest_bet_matters(cfg: &TreeConfig) -> bool {
    let mut without = cfg.clone();
    without.caps.min_bet = None;
    cfg.caps.min_bet.is_some() && (cfg.board.len().saturating_sub(3)..3).any(|street| {
        plays_differ(cfg, [&cfg.limits(), &without.limits()], &cfg.stacks, cfg.pot, &|p| &cfg.menus[p][street])
    })
}

impl Chips<i64> for TreeConfig {
    /// (In whole steps, as 2-way.)
    fn share(&self, base: i64, percent: f64, of: i64) -> i64 {
        let r = self.round_to.max(1);
        theta_runtime::amount::steps(base as f64 + percent / 100.0 * of as f64, r as f64) as i64 * r
    }

    /// (The product to the nearest unit, as 2-way: blinds and chips decide alike.)
    fn near_all_in(&self, behind: i64, pot: i64) -> bool {
        behind < self.part(pot, self.allin_threshold)
    }

    fn part(&self, of: i64, share: f64) -> i64 {
        (share * of as f64).round() as i64
    }

    fn whole(&self, x: i64) -> i64 {
        let step = self.round_to.max(1);
        x.div_euclid(step) * step
    }

    fn down(&self, x: i64) -> i64 {
        let step = self.caps.bet_increment.unwrap_or(1).max(1);
        x.div_euclid(step) * step
    }

    fn up(&self, x: i64) -> i64 {
        -self.down(-x)
    }
}

/// An action; a bet or raise with its street total (units).
pub type Act = Play<i64>;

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
    pub folded: Folded,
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

/// Regrets as i16 and strategy sums as u16, each with one scale per node (as postflop-solver does): the largest of the row, as the 2-way rows'.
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

    /// Every way to the values of the rows goes through these two: what a code is worth is said here, and where the rows are encoded.
    fn regrets_into(&self, to: &mut [f32]) {
        let step = self.rscale / 32767.0;
        to.iter_mut().zip(self.regrets.iter()).for_each(|(o, &x)| *o = x as f32 * step);
    }

    fn sums_into(&self, to: &mut [f32]) {
        let step = self.sscale / 65535.0;
        to.iter_mut().zip(self.strat.iter()).for_each(|(o, &x)| *o = x as f32 * step);
    }

    pub fn regrets(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.regrets.len()];
        self.regrets_into(&mut out);
        out
    }

    pub fn strat(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.strat.len()];
        self.sums_into(&mut out);
        out
    }

    /// The regrets decoded into a scratch buffer.
    pub fn regrets_buf(&self) -> Buf {
        let mut b = Buf::uninit(self.regrets.len());
        self.regrets_into(&mut b);
        b
    }

    /// The strategy sums decoded into a scratch buffer.
    pub fn strat_buf(&self) -> Buf {
        let mut b = Buf::uninit(self.strat.len());
        self.sums_into(&mut b);
        b
    }

    /// Encode a decision's regrets and sums. By default (BUGS.md row 8; owner decision 2026-12-22) as the 2-way
    /// rows: `THETA_STOCHASTIC_ROUNDING`'s mode (the sums stochastically,
    /// the regrets too with `all`) and `THETA_EXACT_DITHER`; to nearest with `THETA_MULTIWAY_STOCHASTIC=0`
    /// (`set_stochastic_rounding(false)`).
    pub fn store(&mut self, regrets: &[f32], strat: &[f32]) {
        self.store_with(regrets, strat, rounding_mode(), crate::tree::exact_dither());
    }

    /// `store` with the rounding given: `mode` as `tree::stochastic_mode` (0 nearest, 1 all stochastic, 2 the sums
    /// stochastic), `exact` the full dither (`tree::sr16_exact`). The stochastic rows use the 2-way rows' seed and
    /// dither (`tree::dither_seed`, `tree::dither`): reproducible on any thread count.
    pub fn store_with(&mut self, regrets: &[f32], strat: &[f32], mode: u8, exact: bool) {
        self.store_regrets_with(regrets, mode, exact);
        self.store_sums_with(strat, mode, exact);
    }

    fn store_regrets_with(&mut self, regrets: &[f32], mode: u8, exact: bool) {
        let rmax = regrets.iter().fold(0f32, |m, x| m.max(x.abs()));
        self.rscale = rmax;
        let inv = if rmax > 0.0 { 32767.0 / rmax } else { 0.0 };
        if mode == 1 {
            crate::tree::sr_fill_i16(&mut self.regrets[..], regrets, inv, crate::tree::dither_seed(rmax, regrets), exact);
        } else {
            crate::tree::near_fill_i16(&mut self.regrets[..], regrets, inv);
        }
    }

    fn store_sums_with(&mut self, strat: &[f32], mode: u8, exact: bool) {
        let smax = strat.iter().fold(0f32, |m, &x| m.max(x));
        self.sscale = smax;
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

/// `tree::stochastic_mode` for these rows: 0 (to the nearest) with [`stochastic_rounding`] off.
fn rounding_mode() -> u8 {
    if stochastic_rounding() { crate::tree::stochastic_mode() } else { 0 }
}

impl crate::street::PackedRows for Packed {
    fn load_regrets(&self, to: &mut [f32]) {
        self.regrets_into(to);
    }
    fn store_regrets(&mut self, from: &[f32], _hands: usize) {
        self.store_regrets_with(from, rounding_mode(), crate::tree::exact_dither());
    }
    fn load_sums(&self, to: &mut [f32]) {
        self.sums_into(to);
    }
    fn store_sums(&mut self, from: &[f32]) {
        self.store_sums_with(from, rounding_mode(), crate::tree::exact_dither());
    }
}

impl crate::street::Decision for ActionNode {
    type Node = Node;
    type Packed = Packed;
    fn player(&self) -> usize {
        self.player
    }
    fn children(&mut self) -> &mut [Node] {
        &mut self.children
    }
    fn regrets(&self) -> &[f32] {
        &self.regrets
    }
    fn packed(&self) -> Option<&Packed> {
        self.packed.as_deref()
    }
    fn lock(&self) -> Option<(&[bool], &[f32])> {
        self.lock.as_deref().map(|l| (&l.mask[..], &l.strategy[..]))
    }
    fn learns(&self) -> bool {
        true
    }
    fn average(&self, hands: usize, to: &mut [f32]) {
        let mut decoded = None;
        let sums: &[f32] = match &self.packed {
            Some(p) if !p.strat.is_empty() => {
                let buf = decoded.insert(crate::street::Buf::new(to.len()));
                crate::street::PackedRows::load_sums(&**p, buf);
                buf
            }
            Some(_) => &[],
            None => &self.strat_sum,
        };
        if sums.is_empty() {
            // Low-memory mode (`Game::set_last_iterate`): no sums, the current strategy.
            to.copy_from_slice(&self.average_strategy(hands));
        } else {
            average_into(sums, hands, to);
            crate::street::play_locked(self, to);
        }
    }
    fn has_fixed(&self) -> bool {
        self.lock.is_some()
    }
    fn fixed(&self, hand: usize) -> bool {
        self.locked(hand)
    }
    /// `not_learning: None`: a locked hand goes on learning behind its lock, unlike with two players, and what it learns is not played. A timed unlock
    /// (`run.rs: Plan::unlock_at`) needs those regrets: the hand plays on from them once the lock is lifted.
    fn stored(&mut self) -> crate::street::Stored<'_, Packed> {
        crate::street::Stored { regrets: &mut self.regrets, sums: &mut self.strat_sum, packed: self.packed.as_deref_mut(), not_learning: None, frozen: None }
    }
}

impl crate::street::Node for Node {
    type Decision = ActionNode;
    fn decision(&mut self) -> Option<&mut ActionNode> {
        match self {
            Node::Action(a) => Some(a),
            _ => None,
        }
    }
    fn seen(&self) -> Option<&ActionNode> {
        match self {
            Node::Action(a) => Some(a),
            _ => None,
        }
    }
    fn actions(&self) -> Option<&[Node]> {
        match self {
            Node::Action(a) => Some(&a.children),
            _ => None,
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
    let on = theta_runtime::environment::MULTIWAY_STOCHASTIC.or(true);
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
    pub fn update_decoded(&mut self, regrets: Option<&mut [f32]>, f: impl FnOnce(&mut [f32], &mut [f32])) {
        match &mut self.packed {
            Some(p) => {
                let mut own = None;
                let r = match regrets {
                    Some(decoded) => decoded,
                    None => &mut own.insert(p.regrets_buf())[..],
                };
                debug_assert_eq!(r.len(), p.regrets.len());
                let mut s = p.strat_buf();
                f(r, &mut s);
                p.store(r, &s);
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
    pub(crate) fn set_lock(&mut self, lock: Lock, line: &str, hands: &[u16]) -> Result<(), LockError> {
        if let Some((h, twin)) = self.twins.as_ref().and_then(|t| t.parted_by(&lock)) {
            let name = |h: u32| {
                let (a, b) = crate::multiway::showdown::combo_cards_table()[hands[h as usize] as usize];
                format!("{}{}", crate::cards::card_str(b), crate::cards::card_str(a))
            };
            return Err(LockError::TwinsParted { line: line.into(), hand: name(h), twin: name(twin) });
        }
        self.lock = Some(Box::new(lock));
        Ok(())
    }

    fn apply_lock(&self, out: &mut [f32]) {
        crate::street::play_locked(self, out);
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
            regret_match_into(&r, nh, &mut s);
        } else {
            // Predictive CFR+: regret-match the regrets plus the last instantaneous regrets.
            let mut rp = Buf::uninit(r.len());
            for ((o, a), b) in rp.iter_mut().zip(r.iter()).zip(&self.pred) {
                *o = a + b;
            }
            regret_match_into(&rp, nh, &mut s);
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
        regret_match_into(&rp, nh, &mut s);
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
            regret_match_into(&r, nh, &mut s);
            self.apply_lock(&mut s);
            return s;
        }
        let mut s = vec![0f32; sum.len()];
        average_into(&sum, nh, &mut s);
        self.apply_lock(&mut s);
        s
    }
}

/// Why a line names no decision. `token`, `card`: the step that leads nowhere.
#[derive(Clone, Debug, PartialEq)]
pub enum NoLine {
    NoAction { line: String, token: String, actions: String },
    /// Suit isomorphism left the card out; `solved` stands for it.
    LeftOut { line: String, card: String, solved: String },
    NotDealt { line: String, card: String },
    PastTheEnd { line: String },
    NotADecision { line: String },
}

impl fmt::Display for NoLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoLine::NoAction { line, token, actions } => write!(f, "no action '{token}' in line '{line}' (actions: {actions})"),
            NoLine::LeftOut { line, card, solved } => write!(
                f,
                "'{card}' in line '{line}' is solved as its suit-isomorphic card '{solved}' (same strategies with the suits swapped); \
                 use that card, or \"isomorphism\": false"
            ),
            NoLine::NotDealt { line, card } => write!(f, "card '{card}' can't be dealt in line '{line}'"),
            NoLine::PastTheEnd { line } => write!(f, "line '{line}' goes past the end of the hand"),
            NoLine::NotADecision { line } => write!(f, "line '{line}' is not a decision"),
        }
    }
}

impl std::error::Error for NoLine {}

impl Case for NoLine {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

impl Node {
    /// What follows each action or card; nothing at the end of a hand.
    pub fn children(&self) -> &[Node] {
        match self {
            Node::Action(a) => &a.children,
            Node::Chance(c) => &c.children,
            Node::Terminal(_) => &[],
        }
    }

    /// Whether `player` has folded on the way here (`false` at an end: its payoffs know).
    pub fn has_folded(&self, player: usize) -> bool {
        match self {
            Node::Action(a) => a.folded.has(player),
            Node::Chance(c) => c.folded.has(player),
            Node::Terminal(_) => false,
        }
    }

    /// The payoffs (`TerminalNode::pay`) of the first end below.
    pub fn first_pay(&self) -> u32 {
        match self {
            Node::Terminal(t) => t.pay,
            _ => self.children()[0].first_pay(),
        }
    }

    /// The work of a walk below it (`solver::alloc`'s measure; 0 at an end, which is never shared out).
    pub fn work(&self) -> u64 {
        match self {
            Node::Action(a) => a.work,
            Node::Chance(c) => c.work,
            Node::Terminal(_) => 0,
        }
    }

    pub fn children_mut(&mut self) -> &mut [Node] {
        match self {
            Node::Action(a) => &mut a.children,
            Node::Chance(c) => &mut c.children,
            Node::Terminal(_) => &mut [],
        }
    }
}

/// The node at `line` (tokens joined by '-': `x`, `c`, `f`, `b<total>`, `/Kh` for a dealt card).
pub fn find_mut<'n>(node: &'n mut Node, line: &str, chip: i64) -> Result<&'n mut ActionNode, NoLine> {
    let (way, _) = walk_along(node, line, chip)?;
    match way.into_iter().fold(node, |at, i| &mut at.children_mut()[i]) {
        Node::Action(a) => Ok(a),
        _ => Err(NoLine::NotADecision { line: line.into() }),
    }
}

/// The node a line leads to (a decision, a card to come or an end), or why there is none.
pub fn find<'n>(node: &'n Node, line: &str, chip: i64) -> Result<&'n Node, NoLine> {
    walk_along(node, line, chip).map(|(_, end)| end)
}

/// Which child is taken at each step of `line`, and the node at its end.
fn walk_along<'n>(node: &'n Node, line: &str, chip: i64) -> Result<(Vec<usize>, &'n Node), NoLine> {
    let mut way = Vec::new();
    let mut at = node;
    for tok in tokens_of(line) {
        let i = child_of(at, tok, line, chip)?;
        at = &at.children()[i];
        way.push(i);
    }
    Ok((way, at))
}

/// A line's actions and cards: "x-b264-/Ah".
pub fn tokens_of(line: &str) -> impl Iterator<Item = &str> {
    line.split('-').map(str::trim).filter(|t| !t.is_empty())
}

/// Which child of a node an action or a card of `line` leads to.
pub fn child_of(node: &Node, tok: &str, line: &str, chip: i64) -> Result<usize, NoLine> {
    match node {
        Node::Action(a) => a
            .actions
            .iter()
            .position(|x| x.token(chip) == tok)
            .ok_or_else(|| NoLine::NoAction { line: line.into(), token: tok.into(), actions: a.tokens(chip).join(" ") }),
        Node::Chance(c) => {
            let card = tok.trim_start_matches('/');
            c.cards.iter().position(|&x| crate::cards::card_str(x) == card).ok_or_else(|| iso_error(c, card, line))
        }
        Node::Terminal(_) => Err(NoLine::PastTheEnd { line: line.into() }),
    }
}

/// The players who have folded, a bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Folded(u16);

impl Folded {
    pub fn has(self, player: usize) -> bool {
        self.0 >> player & 1 != 0
    }
}

pub struct ChanceNode {
    /// Cards dealt (one child each), in order.
    pub cards: Seq<Card>,
    pub children: Seq<Node>,
    /// Isomorphic cards not solved: (card, index of its representative in `cards`, suit swap).
    pub iso: Seq<(Card, u32, u8)>,
    pub work: u64,
    pub folded: Folded,
}

#[derive(Clone, Copy)]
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
    seats: Vec<Seat<i64>>,
    wagers: Wagers<i64>,
    to_act: usize,
    /// Who made the last bet or raise of this street, and of the street before.
    aggressor: Option<usize>,
    last_aggressor: Option<usize>,
}

impl State {
    /// Players not folded.
    fn live(&self) -> usize {
        self.seats.iter().filter(|x| !x.folded).count()
    }

    fn folded(&self) -> Folded {
        Folded(self.seats.iter().enumerate().fold(0, |bits, (p, x)| bits | (x.folded as u16) << p))
    }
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
    limits: Limits<i64>,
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

/// Most players of a tree.
pub const MAX_PLAYERS: usize = 4;

pub fn build(cfg: &TreeConfig, node_limit: usize) -> Result<Built, Error> {
    let n = cfg.players();
    if !(2..=MAX_PLAYERS).contains(&n) {
        return Err(err!("2 to {MAX_PLAYERS} players"));
    }
    if cfg.menus.len() != n || cfg.sit_out.len() != n {
        return Err("one bet menu per player".into());
    }
    let chips = |x: i64| x as f64 / cfg.chip as f64;
    crate::betting_rules::check_limits([cfg.caps.max_bet.map(chips), cfg.caps.max_bet_total.map(chips)], chips(cfg.round_to.max(1)))?;
    let most = cfg.stacks.iter().copied().max().unwrap_or(0) as f64;
    let step = cfg.round_to.max(1).max(cfg.caps.min_bet.unwrap_or(0)) as f64;
    crate::raises::check(cfg.pot as f64, most, step, cfg.menus.iter().flatten().flat_map(StreetSizes::raises), most_wagers(cfg.cap, cfg.caps.max_raises))?;
    let mut b = Builder {
        cfg,
        limits: cfg.limits(),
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
    let s = State { board: cfg.board.clone(), seats: cfg.stacks.iter().map(|&x| Seat::new(x)).collect(), wagers: Wagers::default(), to_act: 0, aggressor: None, last_aggressor: None };
    let root = b.street_start(s)?;
    Ok(Built { root, ends: b.ends, rivers: b.rivers, action_nodes: b.action_nodes, terminals: b.terminals })
}

impl<'a> Builder<'a> {
    fn invested(&self, s: &State) -> Vec<i64> {
        self.cfg.stacks.iter().zip(&s.seats).map(|(stack, x)| stack - x.behind).collect()
    }

    fn end(&mut self, s: &State) -> Result<Node, Error> {
        self.terminals += 1;
        let key = EndKey { invested: self.invested(s), folded: s.seats.iter().map(|x| x.folded).collect() };
        let pay = match self.end_ids.get(&key) {
            Some(&i) => i,
            None => {
                let i = self.ends.len() as u32;
                self.ends.push(key.clone());
                self.end_ids.insert(key, i);
                i
            }
        };
        let active = s.live();
        let river = if active >= 2 {
            debug_assert_eq!(s.board.len(), 5);
            self.current_river
        } else {
            u32::MAX
        };
        Ok(Node::Terminal(TerminalNode { pay, river, active: active as u8 }))
    }

    /// A new street begins with board `s.board` (or the hand ends).
    fn street_start(&mut self, mut s: State) -> Result<Node, Error> {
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
        match new_street(&mut s.seats, &mut s.wagers) {
            _ if s.live() == 1 => self.end(&s),
            Some(first) => {
                s.to_act = first;
                self.action(s)
            }
            // Everyone (but one) is all-in: run the board out.
            None if s.board.len() == 5 => self.end(&s),
            None => self.chance(s),
        }
    }

    fn chance(&mut self, s: State) -> Result<Node, Error> {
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
            (t.last_aggressor, t.aggressor) = (s.aggressor, None);
            children.push(self.street_start(t)?);
        }
        let children = children.finish();
        Ok(Node::Chance(body.init(ChanceNode { cards: cards_s, children, iso, work: 0, folded: s.folded() })))
    }

    fn action(&mut self, s: State) -> Result<Node, Error> {
        self.action_nodes += 1;
        if self.action_nodes + self.terminals > self.limit {
            return Err(err!("the tree has more than {} nodes: use fewer bet sizes or a later street", self.limit));
        }
        let p = s.to_act;
        let street = s.board.len() - 3;
        let pot_now = self.cfg.pot + self.invested(&s).iter().sum::<i64>();
        // (A player who sits out folds at the first decision, so there is no second.)
        let actions = if self.cfg.sit_out[p] {
            vec![Act::Fold]
        } else {
            let offer = Offer { sizes: &self.cfg.menus[p][street], last_aggressor: s.last_aggressor, allin_commit: self.cfg.allin_commit[street] };
            Turn::new(&s.seats, p, s.wagers, &self.limits, pot_now).plays(self.cfg, &offer)
        };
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
            folded: s.folded(),
            work: 0,
            lock: None,
            packed: None,
            pred: vec![],
            acc: vec![],
            twins: None,
        })))
    }

    /// After an action: the next player, or the street or the hand ends.
    fn after(&mut self, s: &State, a: Act) -> Result<Node, Error> {
        let mut t = s.clone();
        act(&mut t.seats, s.to_act, a, &mut t.wagers);
        if let Act::Bet(_) = a {
            t.aggressor = Some(s.to_act);
        }
        if t.live() == 1 {
            return self.end(&t);
        }
        match next_to_act(&t.seats, s.to_act) {
            Some(next) => {
                t.to_act = next;
                self.action(t)
            }
            None if s.board.len() == 5 => self.end(&t),
            None => self.chance(t),
        }
    }
}

/// The chips along a line of the tree, moved by the betting rules it was built with: for readers, who have the nodes but not the state between
/// them. Units.
pub struct LineChips<'a> {
    cfg: &'a TreeConfig,
    seats: Vec<Seat<i64>>,
    wagers: Wagers<i64>,
    /// What each player had when this street began.
    had: Vec<i64>,
}

impl<'a> LineChips<'a> {
    pub fn new(cfg: &'a TreeConfig) -> Self {
        LineChips { cfg, seats: cfg.stacks.iter().map(|&x| Seat::new(x)).collect(), wagers: Wagers::default(), had: cfg.stacks.clone() }
    }

    /// `player`, who acts at a node, does `a`.
    pub fn act(&mut self, player: usize, a: Act) {
        act(&mut self.seats, player, a, &mut self.wagers);
    }

    /// A card is dealt.
    pub fn deal(&mut self) {
        new_street(&mut self.seats, &mut self.wagers);
        self.had = self.behind();
    }

    pub fn folded(&self) -> Vec<bool> {
        self.seats.iter().map(|s| s.folded).collect()
    }

    /// What each player put in on this street.
    pub fn put(&self) -> Vec<i64> {
        self.seats.iter().map(|s| s.bet).collect()
    }

    pub fn behind(&self) -> Vec<i64> {
        self.seats.iter().map(|s| s.behind).collect()
    }

    pub fn pot(&self) -> i64 {
        self.cfg.pot + self.cfg.stacks.iter().sum::<i64>() - self.behind().iter().sum::<i64>()
    }

    /// The pot when the street began.
    pub fn pot_start(&self) -> i64 {
        self.cfg.pot + self.cfg.stacks.iter().sum::<i64>() - self.had.iter().sum::<i64>()
    }

    pub fn to_call(&self, player: usize) -> i64 {
        let mut seats = self.seats.clone();
        act(&mut seats, player, Act::Call, &mut self.wagers.clone());
        self.seats[player].behind - seats[player].behind
    }

    /// The effective stack of `player` when the street began, against the players still in.
    pub fn effective(&self, player: usize) -> i64 {
        let others = (0..self.seats.len()).filter(|&p| p != player && !self.seats[p].folded).map(|p| self.had[p]).max();
        self.had[player].min(others.unwrap_or(0))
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
fn iso_error(c: &ChanceNode, card: &str, line: &str) -> NoLine {
    let (line, name) = (line.into(), card.into());
    match c.iso.iter().find(|x| crate::cards::card_str(x.0) == card) {
        Some(&(_, i, _)) => NoLine::LeftOut { line, card: name, solved: crate::cards::card_str(c.cards[i as usize]) },
        None => NoLine::NotDealt { line, card: name },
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
        use super::{build, find_mut, Act, Caps, StreetSizes, TreeConfig};
        let menu = StreetSizes { bet: vec![25.0], raise: vec![1.0], allin: true, ..Default::default() };
        let cfg = TreeConfig {
            board: vec![0, 5, 10, 15, 20],
            pot: 40_000,
            stacks: vec![500_000, 12_500, 500_000, 20_000],
            menus: vec![[menu.clone(), menu.clone(), menu]; 4],
            cap: 9,
            allin_threshold: 0.0,
            allin_commit: [0.0; 3],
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
        use super::{build, Act, Caps, Node, StreetSizes, TreeConfig};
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
            let menu = StreetSizes { bet: vec![pct], raise: vec![pct, 40.0], allin: true, ..Default::default() };
            let cfg = TreeConfig {
                board: vec![0, 5, 10, 15, 20],
                pot: blind * 19 / 2,
                stacks: vec![blind * 12, blind * 5, blind * 21 / 2],
                menus: vec![[menu.clone(), menu.clone(), menu]; 3],
                cap: 3,
                allin_threshold: threshold,
                allin_commit: [0.0; 3],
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
        if theta_runtime::environment::MULTIWAY_STOCHASTIC.get().is_some() {
            return;
        }
        assert!(super::stochastic_rounding());
        assert_eq!(super::rounding_name(), crate::tree::rounding_name());
    }
}
