//! Discounted CFR (Brown & Sandholm 2019, alpha = 1.5, beta = 0, gamma = 2) with alternating
//! updates, plus best response, exploitability and expected values.
//!
//! `iterate` is that DCFR kernel. `iterate_v4_small` is the checked packed update
//! from `re/NOTES.md` for two through sixteen actions. `go` calls it when the
//! built algorithm is `auto` or `v4_small`. Seventeen or more keep the even row.
//! Child payoffs are this file's fold and showdown values. The unequal fold and
//! the equal-investment showdown match those values. Two, three, and four
//! actions use raw `vrcpps` / `vrsqrtps` on lanes below `width & !7`. The
//! two-action tail takes one Newton step on `vrsqrtss` and an exact divide.
//! Five through sixteen use that same raw pair on those lanes: the bit-log
//! input is `vrcpps(q) * (1/A)` and the sum is inverted with `vrcpps`.
//! The five-through-seven tail of `iterate_v4_small` keeps one Newton
//! step and an exact divide. Eight through fifteen bit-log the first
//! eight actions with one Newton step on `vrcpps` of `q * float(A)` and
//! the later actions with the exact divide. Sixteen bit-logs every
//! action that way, with the file float `16` at `0x140361020`, and still
//! divides the sum exactly.
//! `iterate_v4_large` is the f32 update for two or more actions. Two
//! through four write every lane with raw `vrsqrtps` and `vrcpps` when
//! the width is at least 8. Width below 8 is the scalar Newton body.
//! Five through sixteen still split the eight-wide raw lanes from the
//! Newton remainder. Seventeen or more take the inline body: one Newton
//! step on `vrsqrtps`, and fronts `0..11` plus a short tail near
//! `4 * ((A - 1) >> 2)`. `go` calls it when the built algorithm is
//! `v4_large`. `iterate_pio_cfr` is the
//! `pio_cfr` walk.
//! `iterate_original_pio` is the flag-0 blend. `Game::iterate` is unchanged.
//!
//! Every value vector is indexed by the traverser's hand list. Values are counterfactual: summed
//! over the opponent's reach-weighted hands that don't share a card with ours.

use crate::avx_approx::{bitlog, rcp_newton, rcp_raw, rsqrt_newton, rsqrt_raw};
use rayon::prelude::*;

#[path = "fast.rs"]
mod fast;
#[path = "rnr.rs"]
mod rnr;
pub use rnr::TrustReadout;
#[path = "why.rs"]
pub mod why;
// Play as model (theta-api player models): lock every decision of one player at once.
#[path = "model_lock.rs"]
pub mod model_lock;

use crate::cards::{all_combos, combo_cards, combo_index, mask_of, Card, NUM_CARDS, NUM_COMBOS};
use crate::eval::{river_published_order, river_removal_on, river_strength_pos};
use crate::iso::{suit_iso, SuitIso};
use crate::pio_mem::hand_width;
use crate::arena::Row;
use crate::range::Range;
use crate::tree::{Builder, Node, Showdown, TreeConfig, V4Large, V4Small};

pub struct Game {
    pub cfg: TreeConfig,
    pub t: Tables,
    pub root: Node,
    pub iteration: u32,
    /// `set_rake` multiplier. With `rake_cap`, a terminal pays
    /// `min((2 * min(invested) + pot) * fraction, cap)` out of the pot the winner takes.
    pub rake_fraction: f64,
    pub rake_cap: f64,
    /// Flop and turn suit-class average inside `pio_cfr` and `original_pio`.
    /// `build_tree` sets it from `set_isomorphism`. `Game::new` leaves it off,
    /// so a direct tree does not average until the caller turns it on.
    pub suit_iso: bool,
    /// General-sum terminal payoffs (`set_utility` / `set_icm`); `None` = chip EV. Only the
    /// fast DCFR (`iterate`) and the `*_fast` readers use it; the Pio walks and the f64 readers
    /// (`ev`, `exploitability`, `hand_evs`, ...) stay in chips.
    pub payoff: Option<std::sync::Arc<crate::payoff::TerminalTable>>,
    /// Whether a fold terminal is raked (default true: a postflop pot has seen the flop, so
    /// "no flop, no drop" rakes it). False = only showdowns pay rake. Read by the fast DCFR and
    /// the `*_fast` readers; the Pio walks always rake folds.
    pub rake_folds: bool,
    /// Built with `BuildOptions::isomorphic`: chance nodes hold one card per suit-isomorphic
    /// class (`ChanceNode::mirrors`) until `expand_isomorphic`.
    reduced: bool,
    /// Options and state of the fast kernel (`set_cfr_variant`, `set_pruning`; default DCFR, no
    /// pruning: `iterate` is the plain kernel).
    kernel: crate::kernel::Kernel,
    /// Low-memory mode (`KernelOptions::last_iterate`, variants.rs): the strategy sums are freed.
    last_iterate: bool,
    /// Low-memory mode, regrets parked in the sums (`park_last_iterate`).
    parked: bool,
    /// "Trust the read" (`set_trust`, `rnr.rs`): the hero and level, and the free villain's arenas.
    trust: Option<Box<rnr::Trust>>,
    /// A lock, unlock or trust level changed the game: the averages start again at the next
    /// `iterate` (`restart_averaging(10)`), so until then the readers show the strategies as
    /// they were solved (a "stale" view a front end can still browse).
    restart_pending: bool,
}

/// How `Game::with_options` builds the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildOptions {
    /// 16-bit regrets and strategy sums from the start (`Game::new_compressed`).
    pub compressed: bool,
    /// Build only one turn / river card of each suit-isomorphic class (postflop-solver's suit
    /// isomorphism): a monotone flop needs about a third of the memory, a two-tone flop about
    /// 60 %, a rainbow flop the same. Exact: the left-out cards' values are their twins' with the
    /// suits swapped. The fast DCFR and every reader of `Game` handle it; the Pio walks and
    /// `lock_strategy` first call `expand_isomorphic` (the full tree, built on demand).
    pub isomorphic: bool,
}

impl Default for BuildOptions {
    /// Isomorphic, f32 storage.
    fn default() -> Self {
        BuildOptions { compressed: false, isomorphic: true }
    }
}

/// Hand lists and card-removal lookups; read-only while solving.
pub struct Tables {
    pub hands: [Vec<(Card, Card)>; 2],
    pub weights: [Vec<f32>; 2],
    /// For each hand, the index of the same combo in the other player's list (or -1).
    pub same: [Vec<i32>; 2],
    /// For each card, the hands holding it.
    pub card_hands: [Vec<Vec<u32>>; 2],
    /// `suit_perm[p][pair]`: for the suit pair `fast::SUIT_PAIRS[pair]`, the index of each hand
    /// of `p` with those two suits swapped, or `None` when `p`'s range is not symmetric under
    /// the swap.
    pub suit_perm: [Vec<Option<Vec<u32>>>; 2],
    /// Suit isomorphism in the fast DCFR (`Game::set_fast_isomorphism`).
    pub fast_iso: bool,
    /// Bunching weights of every board (`Game::set_bunching`); `None` = folded cards random.
    pub bunching: Option<std::sync::Arc<crate::bunching::GameBunching>>,
}

impl Tables {
    /// The suit pairs (`tree::SUIT_PAIRS`) both ranges are symmetric under.
    pub fn sym_pairs(&self) -> [bool; 6] {
        std::array::from_fn(|k| self.suit_perm[0][k].is_some() && self.suit_perm[1][k].is_some())
    }
}


/// A node found by `Game::walk_path`.
pub struct PathNode<'a> {
    /// The node in the tree: below a card an isomorphic build left out, its twin's node.
    pub node: &'a Node,
    /// Both players' reaches to the node (this game's hand order).
    pub reach: [Vec<f32>; 2],
    /// The board as the path deals it (the path's own cards, not their twins').
    pub board: Vec<Card>,
    /// Below a left-out card: per player, this game's hand index -> the index of the hand
    /// standing for it in `node`'s frame (suits swapped). `None` on the path's own frame.
    pub perm: Option<[Vec<u32>; 2]>,
    /// The path's cards -> the cards of `node`'s frame (identity without `perm`).
    pub map: [Card; 52],
}

impl PathNode<'_> {
    /// A card of `node`'s frame as the path names it (the inverse of `map`).
    pub fn path_card(&self, tree_card: Card) -> Card {
        self.map.iter().position(|&x| x == tree_card).map_or(tree_card, |c| c as Card)
    }
}

/// `out[q[h]] = x[h]`: a row in this game's hand order moved into a frame where hand `h` is
/// `q[h]`.
fn permute_in(x: &[f32], q: &[u32]) -> Vec<f32> {
    let mut out = vec![0.0f32; x.len()];
    for (h, &r) in x.iter().enumerate() {
        out[q[h] as usize] = r;
    }
    out
}

impl Game {
    /// The full tree (every turn and river card), f32 storage: what the Pio walks and theta-upi
    /// use. `with_options(cfg, ranges, BuildOptions::default())` is the smaller isomorphic build.
    pub fn new(cfg: TreeConfig, ranges: [&Range; 2]) -> Result<Game, String> {
        Game::build(cfg, ranges, false, false)
    }

    /// Build with `opts` (`BuildOptions::default()`: suit-isomorphic, f32 storage).
    pub fn with_options(cfg: TreeConfig, ranges: [&Range; 2], opts: BuildOptions) -> Result<Game, String> {
        Game::build(cfg, ranges, opts.compressed, opts.isomorphic)
    }

    /// `new` with 16-bit storage from the start (`set_compression(true)` without ever
    /// allocating the f32 vectors): about half the memory of `new`.
    pub fn new_compressed(cfg: TreeConfig, ranges: [&Range; 2]) -> Result<Game, String> {
        Game::build(cfg, ranges, true, false)
    }

    fn build(cfg: TreeConfig, ranges: [&Range; 2], compressed: bool, isomorphic: bool) -> Result<Game, String> {
        if !(3..=5).contains(&cfg.board.len()) {
            return Err("board must have 3 to 5 cards".into());
        }
        if cfg.pot <= 0.0 || cfg.eff_stack <= 0.0 {
            return Err("pot and effective stack must be positive".into());
        }
        let board = mask_of(&cfg.board);
        let all = all_combos();
        let mut hands: [Vec<(Card, Card)>; 2] = [vec![], vec![]];
        let mut weights: [Vec<f32>; 2] = [vec![], vec![]];
        for p in 0..2 {
            for (i, &(a, b)) in all.iter().enumerate() {
                let w = ranges[p].0[i];
                if w > 0.0 && board & (1u64 << a | 1u64 << b) == 0 {
                    hands[p].push((a, b));
                    weights[p].push(w);
                }
            }
            if hands[p].is_empty() {
                // `0x1400be5d0` ignores a combo that uses a board card. The
                // sentences are `0x14035baaa` and `0x14035babf`.
                return Err(format!(
                    "{}'s range is empty",
                    if p == 0 { "OOP" } else { "IP" }
                ));
            }
        }
        let mut same: [Vec<i32>; 2] = [vec![], vec![]];
        let mut card_hands: [Vec<Vec<u32>>; 2] = [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]];
        for p in 0..2 {
            let mut lookup = vec![-1i32; all.len()];
            for (j, &(a, b)) in hands[1 - p].iter().enumerate() {
                lookup[combo_index(a, b)] = j as i32;
            }
            same[p] = hands[p]
                .iter()
                .map(|&(a, b)| lookup[combo_index(a, b)])
                .collect();
            for (i, &(a, b)) in hands[p].iter().enumerate() {
                card_hands[p][a as usize].push(i as u32);
                card_hands[p][b as usize].push(i as u32);
            }
        }
        let suit_perm = [0, 1].map(|p| fast::suit_perms(&hands[p], &weights[p]));
        let sym: [bool; 6] = std::array::from_fn(|k| suit_perm[0][k].is_some() && suit_perm[1][k].is_some());
        let iso = (isomorphic && cfg.board.len() < 5).then_some(sym);
        let root = Builder::new(&cfg, &hands).compressed(compressed).isomorphic(iso).build();
        let reduced = has_mirrors(&root);
        Ok(Game {
            cfg,
            t: Tables {
                hands,
                weights,
                same,
                card_hands,
                suit_perm,
                fast_iso: false,
                bunching: None,
            },
            root,
            iteration: 0,
            rake_fraction: 0.0,
            rake_cap: 0.0,
            suit_iso: false,
            payoff: None,
            rake_folds: true,
            reduced,
            kernel: Default::default(),
            last_iterate: false,
            parked: false,
            trust: None,
            restart_pending: false,
        })
    }

    /// Whether the tree leaves suit-isomorphic cards out (`BuildOptions::isomorphic` on a board
    /// with interchangeable suits, before `expand_isomorphic`).
    pub fn is_isomorphic(&self) -> bool {
        self.reduced
    }

    /// Build the full tree (every turn and river card) and fill the cards left out by the
    /// isomorphic build from their twins (hands' suits swapped), so every node holds its
    /// regrets and strategy: same results, the full tree's memory. Called by the Pio walks,
    /// `install_exploitative` and `lock_strategy`; a no-op on a full tree.
    pub fn expand_isomorphic(&mut self) {
        if !self.reduced {
            return;
        }
        let compressed = self.is_compressed();
        let mut full = Builder::new(&self.cfg, &self.t.hands).compressed(compressed).build();
        fast::expand(&self.t, &mut self.root, &mut full);
        self.root = full;
        self.reduced = false;
        self.rebuild_trust();
    }

    /// Advance `iteration` and return its DCFR discounts.
    fn next_discount(&mut self) -> Discount {
        self.iteration += 1;
        let t = self.iteration as f64;
        let prev = t - 1.0;
        Discount {
            // t^1.5 as t * sqrt(t) and x^2 as x * x: IEEE-exact on every platform (no libm pow).
            pos: if prev > 0.0 {
                let p = prev * prev.sqrt();
                (p / (p + 1.0)) as f32
            } else {
                0.0
            },
            neg: if prev > 0.0 { 0.5 } else { 0.0 },
            strat: {
                let r = prev / t;
                (r * r) as f32
            },
        }
    }

    /// One iteration of the fast kernel (`fast.rs`): DCFR, OOP updated then IP, unless
    /// `set_cfr_variant` / `set_pruning` chose other options (`crate::kernel`).
    pub fn iterate(&mut self) {
        self.unpark_last_iterate();
        self.settle();
        if self.trust.is_some() {
            return self.iterate_rnr();
        }
        if self.kernel.opts != crate::kernel::KernelOptions::default() {
            let mut k = std::mem::take(&mut self.kernel);
            self.iterate_with(&mut k);
            self.kernel = k;
            return;
        }
        self.iterate_dcfr();
    }

    /// Apply a restart of the averages a lock change left pending (`restart_pending`); `iterate`
    /// does it first, other solvers (the GPU) call it before they take the game's sums.
    pub fn settle(&mut self) {
        if self.restart_pending {
            self.restart_pending = false;
            self.restart_averaging(10);
            self.clear_trust_sums();
        }
    }

    /// The plain DCFR iteration (`KernelOptions::default()`).
    pub(crate) fn iterate_dcfr(&mut self) {
        let d = self.next_discount();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let table = self.payoff.clone();
        let kind = match table.as_deref() {
            Some(t) => fast::PayKind::Table(t),
            None => fast::PayKind::Chips(rake, self.rake_folds),
        };
        let pay = fast::Pay::new(kind, &self.cfg.board);
        for trav in 0..2 {
            let mut out = vec![0.0f32; self.t.hands[trav].len()];
            fast::walk(
                &self.t,
                &mut self.root,
                trav,
                &self.t.weights[trav],
                &self.t.weights[1 - trav],
                d,
                pay,
                &mut out,
            );
        }
    }

    /// The DCFR of `iterate` on the original f64 walk (`cfr`): same algorithm, kept as the
    /// reference the fast kernel is checked against.
    pub fn iterate_reference(&mut self) {
        self.expand_isomorphic();
        let d = self.next_discount();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        for trav in 0..2 {
            cfr(
                &self.t,
                &mut self.root,
                trav,
                &self.t.weights[trav],
                &self.t.weights[1 - trav],
                d,
                rake,
                true,
            );
        }
    }

    /// One `v4_small` iteration. OOP is updated, then IP, at the same `t`.
    ///
    /// `t` is the iteration count as f32, matching `float(edx + 1)` in
    /// `0x14018c8b0`. A node with two through sixteen actions is updated.
    /// Seventeen or more keep the even row. A locked node is played and not updated.
    pub fn iterate_v4_small(&mut self) {
        self.expand_isomorphic();
        self.iteration += 1;
        let t = self.iteration as f32;
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        for trav in 0..2 {
            v4_walk(
                &self.t,
                &mut self.root,
                trav,
                &self.t.weights[trav],
                &self.t.weights[1 - trav],
                t,
                rake,
                self.suit_iso,
            );
        }
    }

    /// `count` steps of the one-thread `v4_small` loop at `steps`.
    ///
    /// `t` is `start + 1`, then `start + 2`, through `start + count`, the
    /// `vcvtsi2ss` of `ebx` in `0x14018c8b0` after `addl $1, %ebx` with
    /// `ebx` loaded from `edx`. `solve_partial` passes the running pass
    /// index as `start`, and that index begins at 0 on every call.
    /// Each step also advances `iteration`, which `show_iters` prints.
    pub fn v4_small_run_at(
        &mut self,
        steps: &[usize],
        reach_oop: &[f32],
        reach_ip: &[f32],
        start: u32,
        count: u32,
    ) {
        self.expand_isomorphic();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let iso = self.suit_iso;
        for k in 0..count {
            if self.iteration < u32::MAX {
                self.iteration += 1;
            }
            let t = start.saturating_add(k).saturating_add(1) as f32;
            for trav in 0..2 {
                let (rt, ro): (&[f32], &[f32]) = if trav == 0 {
                    (reach_oop, reach_ip)
                } else {
                    (reach_ip, reach_oop)
                };
                let node = node_steps_mut(&mut self.root, steps);
                v4_walk(&self.t, node, trav, rt, ro, t, rake, iso);
            }
        }
    }

    /// `count` steps of `0x140198530` at `steps`.
    ///
    /// Bit 30 of `0x140108160` calls that function once per counter, with
    /// `xmm1` the `vcvtsi2ss` of `ebx` after `addl $1`. `t` is `start + 1`
    /// through `start + count`. Each call runs player 0, then player 1.
    /// `0x14002f200` stores nothing on a type other than 2 or 4.
    pub fn v4_large_run_at(
        &mut self,
        steps: &[usize],
        reach_oop: &[f32],
        reach_ip: &[f32],
        start: u32,
        count: u32,
    ) {
        self.expand_isomorphic();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let iso = self.suit_iso;
        for k in 0..count {
            if self.iteration < u32::MAX {
                self.iteration += 1;
            }
            let t = start.saturating_add(k).saturating_add(1) as f32;
            for trav in 0..2 {
                let (rt, ro): (&[f32], &[f32]) = if trav == 0 {
                    (reach_oop, reach_ip)
                } else {
                    (reach_ip, reach_oop)
                };
                let node = node_steps_mut(&mut self.root, steps);
                v4l_walk(&self.t, node, trav, rt, ro, t, rake, false, iso);
            }
        }
    }

    /// `count` steps of the `pio_cfr` walk at `steps`.
    ///
    /// `0x140108160`'s bit 15 calls `0x1400af0f0` for player 0, then player
    /// 1. Player 0's `t` is the counter. Player 1's `t` is `vcvttss2si` of
    /// the step divided by `0x14003e8b0`. That divisor is `1.0` while flag
    /// `0x1000` is clear, so `ip_t` is the truncated step. A non-type-4
    /// node stores 0 at `0x1403951c0`, and the suit average is skipped.
    /// `small` selects `0x1400976e0` (bit `0x2000`) over `0x14009f0c0`.
    pub fn pio_cfr_partial_at(
        &mut self,
        steps: &[usize],
        reach_oop: &[f32],
        reach_ip: &[f32],
        start: u32,
        count: u32,
        ip_t: u32,
        small: bool,
    ) {
        self.expand_isomorphic();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        for k in 0..count {
            if self.iteration < u32::MAX {
                self.iteration += 1;
            }
            let t_oop = start.saturating_add(k).saturating_add(1);
            for (trav, t) in [(0usize, t_oop), (1, ip_t)] {
                let (rt, ro): (&[f32], &[f32]) = if trav == 0 {
                    (reach_oop, reach_ip)
                } else {
                    (reach_ip, reach_oop)
                };
                let node = node_steps_mut(&mut self.root, steps);
                pio_cfr_walk(
                    &self.t, node, trav, rt, ro, t, rake, false, small, false,
                );
            }
        }
    }

    /// `count` steps of `0x14008f4e0` at `steps`.
    ///
    /// The neither-bit arm of `0x140108160` divides `xmm3` by the two
    /// floats from `0x14003e580` and `0x14003e8b0`. Both are `1.0` while
    /// flag `0x1000` is clear, so both players use `step`. `0x1403951c0`
    /// is 0 on a non-type-4 node. `small` is the `0x1400a70d0` tail.
    pub fn original_pio_partial_at(
        &mut self,
        steps: &[usize],
        reach_oop: &[f32],
        reach_ip: &[f32],
        count: u32,
        step: f32,
        small: bool,
    ) {
        self.expand_isomorphic();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        for _ in 0..count {
            if self.iteration < u32::MAX {
                self.iteration += 1;
            }
            for trav in 0..2 {
                let (rt, ro): (&[f32], &[f32]) = if trav == 0 {
                    (reach_oop, reach_ip)
                } else {
                    (reach_ip, reach_oop)
                };
                let node = node_steps_mut(&mut self.root, steps);
                original_pio_walk(
                    &self.t, node, trav, rt, ro, step, rake, false, small, false,
                );
            }
        }
    }

    /// Half the MES gap at `steps`, the float `oop_mes` (`0x140030320`) returns.
    ///
    /// Reaches are this tree's hand lists. The divisor is the same pair
    /// weight `player_results` uses, taken on these reaches. A zero weight
    /// is `0`.
    pub fn mes_gap_at(&self, steps: &[usize], reach: &[Vec<f32>; 2]) -> f64 {
        let node = node_steps(&self.root, steps);
        let matched = fold_values(&self.t, 0, &reach[1], 1.0);
        let n: f64 = matched
            .iter()
            .zip(&reach[0])
            .map(|(x, &w)| x * w as f64)
            .sum();
        if n == 0.0 {
            return 0.0;
        }
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let mut ev = [0.0; 2];
        let mut mes = [0.0; 2];
        for p in 0..2 {
            let (e, m) = both_values(&self.t, node, p, &reach[1 - p], rake, true);
            let dot = |v: &[f64]| {
                v.iter()
                    .zip(&reach[p])
                    .map(|(x, &w)| x * w as f64)
                    .sum::<f64>()
                    / n
            };
            ev[p] = dot(&e);
            mes[p] = dot(&m);
        }
        ((mes[0] + mes[1]) - (ev[0] + ev[1])) * 0.5
    }

    /// One iteration of the v4 large update.
    ///
    /// Two through sixteen actions use the callees. Seventeen or more use
    /// the inline body and store only part of the front row. Regrets stay
    /// zero. `Game::iterate` is unchanged. `go` calls this when the built
    /// id is 3.
    pub fn iterate_v4_large(&mut self) {
        self.expand_isomorphic();
        self.iteration += 1;
        let t = self.iteration as f32;
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        for trav in 0..2 {
            v4l_walk(
                &self.t,
                &mut self.root,
                trav,
                &self.t.weights[trav],
                &self.t.weights[1 - trav],
                t,
                rake,
                false,
                self.suit_iso,
            );
        }
    }

    /// One `pio_cfr` iteration. OOP is updated, then IP, at the same `t`.
    ///
    /// `t` starts at 1. An unlocked all-zero row is the build fill from
    /// `0x140141050` before the walk. A locked row is left alone, and the
    /// walk still puts the remainder on the last action, so that zero row
    /// plays the last action. The update runs when the node is locked.
    /// `Game::iterate` is unchanged.
    pub fn iterate_pio_cfr(&mut self) {
        self.iterate_pio_cfr_mode(false);
    }

    /// One `pio_cfr` iteration. `small` is `small_strats on` at build time.
    /// The regret step is unchanged. The stored strategy then round-trips
    /// through the u16 pack, and the next hand plays that expansion.
    pub fn iterate_pio_cfr_mode(&mut self, small: bool) {
        self.expand_isomorphic();
        self.iteration += 1;
        pio_cfr_init(&mut self.root, &self.t.hands, small);
        let t = self.iteration;
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        for trav in 0..2 {
            pio_cfr_walk(
                &self.t,
                &mut self.root,
                trav,
                &self.t.weights[trav],
                &self.t.weights[1 - trav],
                t,
                rake,
                true,
                small,
                self.suit_iso,
            );
        }
    }

    /// One `original_pio` iteration. OOP is updated, then IP.
    ///
    /// A decision whose stored rows are all zero is filled before the walk.
    /// A street other than 5, and a river whose `0x1400295e0` return is 0,
    /// gets `1/n` on each combo below the node width. A combo index at or
    /// past that width is not a lane and stays 0. A masked river takes the
    /// same blend as `set_equal_strats`.
    /// The load rebuilds a zero front as last-action `1`, and type 0 gathers
    /// action 1, so a two-action OOP node marks every combo positive. A
    /// hand's counter is the stronger positive combos that miss its cards,
    /// so the nuts stay on `1/(n-1)` and a weaker unblocked hand stores
    /// `1/n`. Every other masked node gathers a zero row: every counter is
    /// 0, and the fill is `1/(n-1)` on the stored fronts.
    ///
    /// The root step is `0.5` on a river and `0.65` on a turn. A flop's step
    /// is `0x140034550`'s multiplier times `0x14003f530`. The multiplier is
    /// `1.5` when that ratio is ordered and below `0.52`, and `1.0` otherwise.
    /// Each node then multiplies by `1.07` and by `1.44` on a river or `1.8`
    /// on any other street, and divides by `pot + max(child 0's two invested
    /// amounts)`. `Game::iterate` is unchanged.
    pub fn iterate_original_pio(&mut self) {
        self.iterate_original_pio_mode(false);
    }

    /// One `original_pio` iteration. `small` is `small_strats on` at build.
    /// A fresh uniform row is packed before the walk, and each acting store
    /// packs the first `n - 1` actions through the biased float16 map.
    pub fn iterate_original_pio_mode(&mut self, small: bool) {
        self.expand_isomorphic();
        self.iteration += 1;
        original_pio_init(&mut self.root, &self.t.hands, small);
        let step = original_pio_root_step(self.cfg.board.len(), &self.root, &self.t.hands);
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        for trav in 0..2 {
            original_pio_walk(
                &self.t,
                &mut self.root,
                trav,
                &self.t.weights[trav],
                &self.t.weights[1 - trav],
                step,
                rake,
                true,
                small,
                self.suit_iso,
            );
        }
    }

    /// Sum over compatible hand pairs of the product of the starting weights.
    pub fn pair_weight(&self) -> f64 {
        let v = self.match_weights(0, &self.t.weights[1], &self.cfg.board);
        v.iter()
            .zip(&self.t.weights[0])
            .map(|(x, &w)| x * w as f64)
            .sum()
    }

    /// Expected payoff per player under both average strategies.
    /// With rake unset the two numbers sum to the pot. Rake leaves that sum short by the rake.
    pub fn ev(&self) -> [f64; 2] {
        // A 16-bit tree has no f32 strategy sums, and with fast isomorphism the skipped
        // runouts are stale until `sync_isomorphic`: answer on the fast walk.
        if self.is_compressed() || self.t.fast_iso || self.t.bunching.is_some() {
            return self.ev_fast();
        }
        let n = self.pair_weight();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let mut out = [0.0; 2];
        for p in 0..2 {
            let v = values(
                &self.t,
                &self.root,
                p,
                &self.t.weights[1 - p],
                Mode::Average,
                rake,
                true,
                false,
            );
            out[p] = v
                .iter()
                .zip(&self.t.weights[p])
                .map(|(x, &w)| x * w as f64)
                .sum::<f64>()
                / n;
        }
        out
    }

    /// Per-hand EV of player `p` at the root under the average strategies (chips, per hand pair).
    pub fn hand_evs(&self, p: usize) -> Vec<f64> {
        // A 16-bit tree has no f32 strategy sums, and with fast isomorphism the skipped
        // runouts are stale until `sync_isomorphic`: answer on the fast walk.
        if self.is_compressed() || self.t.fast_iso || self.t.bunching.is_some() {
            return self.hand_evs_fast(p);
        }
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let v = values(
            &self.t,
            &self.root,
            p,
            &self.t.weights[1 - p],
            Mode::Average,
            rake,
            true,
            false,
        );
        let norm = fold_values(&self.t, p, &self.t.weights[1 - p], 1.0);
        v.iter()
            .zip(&norm)
            .map(|(x, n)| if *n > 0.0 { x / n } else { 0.0 })
            .collect()
    }

    /// Replace `player`'s average strategy with a pure best response.
    ///
    /// At that player's nodes the chosen action is the strict maximum of the
    /// child values, and a tie keeps the lowest action index. The 0/1 row is
    /// written into `strat_sum`. Regrets are left as they were, so the next
    /// DCFR iteration still regret-matches the old regrets. The opponent's
    /// average strategy is what the values are measured against.
    pub fn install_exploitative(&mut self, player: usize) {
        self.expand_isomorphic();
        let reach = self.t.weights[1 - player].clone();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        install_mes(&self.t, &mut self.root, player, &reach, rake);
    }

    /// Best-response values per player and exploitability (chips; mean of the two gains).
    pub fn exploitability(&self) -> (f64, [f64; 2]) {
        // A 16-bit tree has no f32 strategy sums, and with fast isomorphism the skipped
        // runouts are stale until `sync_isomorphic`: answer on the fast walk.
        if self.is_compressed() || self.t.fast_iso || self.t.bunching.is_some() {
            return self.exploitability_fast();
        }
        let n = self.pair_weight();
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let mut br = [0.0; 2];
        for p in 0..2 {
            let v = values(
                &self.t,
                &self.root,
                p,
                &self.t.weights[1 - p],
                Mode::BestResponse,
                rake,
                true,
                false,
            );
            br[p] = v
                .iter()
                .zip(&self.t.weights[p])
                .map(|(x, &w)| x * w as f64)
                .sum::<f64>()
                / n;
        }
        // Unraked trees sum to the pot. Rake leaves the average-EV sum short by the rake,
        // so the gap is measured against that sum rather than the starting pot.
        let base = if self.rake_fraction == 0.0 && self.rake_cap == 0.0 {
            self.cfg.pot
        } else {
            let ev = self.ev();
            ev[0] + ev[1]
        };
        ((br[0] + br[1] - base) / 2.0, br)
    }

    fn pay(&self) -> fast::Pay<'_> {
        self.pay_at(&self.cfg.board)
    }

    /// `pay` at a node whose board (in the tree's frame) is `board`.
    fn pay_at(&self, board: &[Card]) -> fast::Pay<'_> {
        let kind = match self.payoff.as_deref() {
            Some(t) => fast::PayKind::Table(t),
            None => fast::PayKind::Chips(
                Rake {
                    fraction: self.rake_fraction,
                    cap: self.rake_cap,
                },
                self.rake_folds,
            ),
        };
        fast::Pay::new(kind, board)
    }

    /// Compatible opponent reach per hand of `p` (`fold_values` with `u = 1`), weighted by the
    /// bunching weights of `board` when bunching is set.
    fn match_weights(&self, p: usize, reach_o: &[f32], board: &[Card]) -> Vec<f64> {
        match self.t.bunching.as_deref() {
            None => fold_values(&self.t, p, reach_o, 1.0),
            Some(b) => {
                let m = board.iter().fold(0u64, |m, &c| m | 1 << c);
                crate::bunching::match_weights(&self.t.hands, &self.t.same, b.at(m), p, reach_o)
            }
        }
    }

    /// Model the bunching effect (`crate::bunching`): weight every terminal by the folded
    /// players' chance of holding none of its cards. `b` must be built on this game's flop.
    /// Only the fast DCFR (`iterate`) and the `*_fast` readers (and `ev` / `hand_evs`, which
    /// answer on the fast walk) use it; the Pio walks and `iterate_reference` ignore it.
    /// Keep calling `iterate` (a solve started without bunching restarts its averaging).
    pub fn set_bunching(&mut self, b: &crate::bunching::Bunching) -> Result<(), String> {
        let mut flop = [self.cfg.board[0], self.cfg.board[1], self.cfg.board[2]];
        flop.sort_unstable();
        if flop != b.flop() {
            return Err("the bunching tables were built for another flop".into());
        }
        if b.folded() == 0 {
            self.t.bunching = None;
            return Ok(());
        }
        if b.method() == crate::bunching::BunchingMethod::Exact {
            let need = crate::bunching::GameBunching::exact_bytes([self.t.hands[0].len(), self.t.hands[1].len()], self.cfg.board.len());
            let limit = crate::bunching::exact_limit_bytes();
            if need > limit {
                return Err(format!(
                    "exact bunching weights need {:.1} GB ({} x {} hands on every board), over the {:.1} GB limit (THETA_BUNCHING_EXACT_MB); use the separable model",
                    need as f64 / 1e9,
                    self.t.hands[0].len(),
                    self.t.hands[1].len(),
                    limit as f64 / 1e9
                ));
            }
        }
        let gb = crate::bunching::GameBunching::build(b, &self.t.hands, &self.cfg.board);
        self.t.bunching = Some(std::sync::Arc::new(gb));
        if self.iteration > 0 {
            self.restart_averaging(10);
        }
        Ok(())
    }

    /// Remove the bunching weights (folded cards random again).
    pub fn clear_bunching(&mut self) {
        if self.t.bunching.take().is_some() && self.iteration > 0 {
            self.restart_averaging(10);
        }
    }

    /// The bunching weights in use, if any.
    pub fn bunching(&self) -> Option<&crate::bunching::GameBunching> {
        self.t.bunching.as_deref()
    }

    /// Per-hand values of `p` at the root on the fast walk, summed over the opponent's
    /// reach-weighted compatible hands: best response (`br`) or the average strategy.
    fn fast_values(&self, p: usize, br: bool) -> Vec<f32> {
        let mut v = vec![0.0f32; self.t.hands[p].len()];
        fast::br_walk(&self.t, &self.root, p, &self.t.weights[1 - p], self.pay(), !br, &mut v);
        v
    }

    fn per_pair(&self, p: usize, v: &[f32]) -> f64 {
        v.iter()
            .zip(&self.t.weights[p])
            .map(|(&x, &w)| x as f64 * w as f64)
            .sum::<f64>()
            / self.pair_weight()
    }

    /// `exploitability` on the fast f32 walk (`fast.rs`): (mean gain of the two best responses,
    /// best-response values). Chip EV: same definition as `exploitability`, agreeing to about
    /// 1e-6 of the pot. With a utility (`set_icm`), the game is general-sum: the first number is
    /// the mean of `exploitability_per_player`, in utility units.
    pub fn exploitability_fast(&self) -> (f64, [f64; 2]) {
        let br = [0, 1].map(|p| self.per_pair(p, &self.fast_values(p, true)));
        if self.payoff.is_some() {
            let gap = self.exploitability_per_player();
            return ((gap[0] + gap[1]) / 2.0, br);
        }
        // Unraked trees sum to the pot. Rake leaves the average-EV sum short by the rake.
        // With bunching the per-street weights are approximate (separable model, sampled or grouped
        // counting), so the payoffs need not sum to exactly the pot: measure against the EV sum.
        let base = if self.rake_fraction == 0.0 && self.rake_cap == 0.0 && self.t.bunching.is_none() {
            self.cfg.pot
        } else {
            let ev = self.ev_fast();
            ev[0] + ev[1]
        };
        ((br[0] + br[1] - base) / 2.0, br)
    }

    /// Each player's best-response gain over the average strategies (own units: chips, or the
    /// utility of `set_utility` / `set_icm`). Zero for both at a Nash equilibrium.
    pub fn exploitability_per_player(&self) -> [f64; 2] {
        [0, 1].map(|p| {
            let br = self.per_pair(p, &self.fast_values(p, true));
            let ev = self.per_pair(p, &self.fast_values(p, false));
            br - ev
        })
    }

    /// Expected payoff per player under both average strategies, per hand pair (fast walk; own
    /// units). Chip EV: equals `ev` to f32 precision.
    pub fn ev_fast(&self) -> [f64; 2] {
        [0, 1].map(|p| self.per_pair(p, &self.fast_values(p, false)))
    }

    /// Per-hand EV of `p` at the root under the average strategies (fast walk; own units).
    pub fn hand_evs_fast(&self, p: usize) -> Vec<f64> {
        let v = self.fast_values(p, false);
        let norm = self.match_weights(p, &self.t.weights[1 - p], &self.cfg.board);
        v.iter()
            .zip(&norm)
            .map(|(&x, n)| if *n > 0.0 { x as f64 / n } else { 0.0 })
            .collect()
    }

    /// Pay every terminal `utility(player, [oop_final_stack, ip_final_stack])` instead of chips.
    /// `start` is each player's stack behind at the root (at least `cfg.eff_stack`); the root pot
    /// goes to the winner, minus rake. Evaluated once per distinct terminal here.
    pub fn set_utility(
        &mut self,
        start: [f64; 2],
        utility: impl Fn(usize, [f64; 2]) -> f64 + Send + Sync,
    ) -> Result<(), String> {
        if start.iter().any(|&s| s < self.cfg.eff_stack - 1e-9) {
            return Err(format!(
                "start stacks {start:?} must be at least the effective stack {}",
                self.cfg.eff_stack
            ));
        }
        let rake = self.terminal_rake();
        let table = crate::payoff::TerminalTable::build(&self.root, start, &rake, &utility);
        self.payoff = Some(std::sync::Arc::new(table));
        Ok(())
    }

    fn terminal_rake(&self) -> impl Fn(f64, [f64; 2], bool) -> f64 {
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let folds = self.rake_folds;
        move |pot, inv, fold| if fold && !folds { 0.0 } else { rake.taken(pot, inv) }
    }

    /// Every distinct terminal of the tree with its final stacks per outcome, for a caller that
    /// values terminals itself (KO / PKO bounties, MTT, FGS, ...). `start` as in `set_utility`.
    pub fn terminals(&self, start: [f64; 2]) -> Vec<crate::payoff::Terminal> {
        crate::payoff::TerminalTable::terminals(&self.root, start, &self.terminal_rake())
    }

    /// Pay every terminal what `value` says: `[player][OOP wins, IP wins, split]`, any units,
    /// not necessarily monotone (bounties jump when a stack reaches zero). The game becomes
    /// general-sum; `exploitability_per_player` reports each player's gap in its own units.
    /// Call after the rake settings (`rake_fraction`, `rake_cap`, `rake_folds`).
    pub fn set_terminal_values(
        &mut self,
        start: [f64; 2],
        mut value: impl FnMut(&crate::payoff::Terminal) -> crate::payoff::OutcomeValues,
    ) -> Result<(), String> {
        if start.iter().any(|&s| s < self.cfg.eff_stack - 1e-9) {
            return Err(format!(
                "start stacks {start:?} must be at least the effective stack {}",
                self.cfg.eff_stack
            ));
        }
        let rake = self.terminal_rake();
        let table = crate::payoff::TerminalTable::build_with(&self.root, start, &rake, &mut value);
        self.payoff = Some(std::sync::Arc::new(table));
        Ok(())
    }

    /// ICM (Malmuth-Harville) payoffs: OOP and IP start with `start` behind, `others` are the
    /// fixed stacks of everyone else still in the tournament, `payouts[k]` is the prize for place
    /// `k` (0 = first). Values are $ equity (payout units).
    pub fn set_icm(&mut self, start: [f64; 2], others: &[f64], payouts: &[f64]) -> Result<(), String> {
        if payouts.is_empty() {
            return Err("ICM needs at least one payout".into());
        }
        let others = others.to_vec();
        let payouts = payouts.to_vec();
        self.set_utility(start, move |p, fin| {
            let mut stacks = vec![fin[0], fin[1]];
            stacks.extend_from_slice(&others);
            crate::payoff::icm_equity(&stacks, &payouts)[p]
        })
    }

    /// 16-bit storage of regrets and strategy sums (postflop-solver's compression): halves the
    /// solver's memory (`storage_bytes`). While on, only `iterate` and the `*_fast` readers work
    /// on the tree (`regrets` / `strat_sum` are empty); turn it off before any other reader
    /// (`ev`, `hand_evs`, `average` of `strat_sum`, the Pio walks, UPI commands).
    pub fn set_compression(&mut self, on: bool) {
        // The new storage goes into fresh arenas (depth-first, as `Builder` lays them out); the
        // old arenas are freed when their last row is dropped.
        fn entries(n: &Node, on: bool) -> usize {
            match n {
                Node::Action(a) => {
                    let own = match (&a.packed, on) {
                        (None, true) => a.regrets.len(),
                        (Some(pk), false) => pk.regrets.len(),
                        _ => 0,
                    };
                    own + a.children.iter().map(|c| entries(c, on)).sum::<usize>()
                }
                Node::Chance(c) => c.children.iter().map(|c| entries(c, on)).sum(),
                _ => 0,
            }
        }
        struct Arenas {
            r16: crate::arena::Arena<i16>,
            s16: crate::arena::Arena<u16>,
            r32: crate::arena::Arena<f32>,
            s32: crate::arena::Arena<f32>,
        }
        fn walk(n: &mut Node, on: bool, ar: &mut Arenas) {
            match n {
                Node::Action(a) => {
                    if on && a.packed.is_none() {
                        let m = a.regrets.len();
                        let mut pk = crate::tree::Packed { regrets: ar.r16.row(m), strat: ar.s16.row(m), regret_scale: 0.0, strat_scale: 0.0 };
                        pk.store(&a.regrets, &a.strat_sum);
                        a.packed = Some(Box::new(pk));
                        a.regrets = Row::new();
                        a.strat_sum = Row::new();
                    } else if !on {
                        if let Some(pk) = a.packed.take() {
                            a.regrets = ar.r32.row(pk.regrets.len());
                            a.strat_sum = ar.s32.row(pk.strat.len());
                            pk.load_regrets(&mut a.regrets);
                            pk.load_strat(&mut a.strat_sum);
                        }
                    }
                    for c in &mut a.children {
                        walk(c, on, ar);
                    }
                }
                Node::Chance(c) => {
                    for ch in &mut c.children {
                        walk(ch, on, ar);
                    }
                }
                _ => {}
            }
        }
        let e = entries(&self.root, on);
        let (k16, k32) = if on { (e, 0) } else { (0, e) };
        let mut ar = Arenas {
            r16: crate::arena::Arena::with_capacity(k16),
            s16: crate::arena::Arena::with_capacity(k16),
            r32: crate::arena::Arena::with_capacity(k32),
            s32: crate::arena::Arena::with_capacity(k32),
        };
        walk(&mut self.root, on, &mut ar);
    }

    /// Whether `set_compression(true)` is in effect.
    pub fn is_compressed(&self) -> bool {
        fn find(n: &Node) -> bool {
            match n {
                Node::Action(a) => a.packed.is_some(),
                Node::Chance(c) => c.children.first().is_some_and(find),
                _ => false,
            }
        }
        find(&self.root)
    }

    /// Bytes of regrets and strategy sums actually held: 8 per entry in f32, 4 compressed.
    pub fn storage_bytes(&self) -> usize {
        fn walk(n: &Node) -> usize {
            match n {
                Node::Action(a) => {
                    let own = match &a.packed {
                        Some(pk) => 2 * (pk.regrets.len() + pk.strat.len()),
                        None => 4 * (a.regrets.len() + a.strat_sum.len()),
                    };
                    own + a.children.iter().map(walk).sum::<usize>()
                }
                Node::Chance(c) => c.children.iter().map(walk).sum(),
                _ => 0,
            }
        }
        walk(&self.root)
    }

    /// Lock the decision at `path` (`tree::find` syntax, e.g. `r:0:c`) for the fast DCFR:
    /// hands with `mask[h]` (all hands when `None`) play `strategy` — action-major, `actions x
    /// hands` of the acting player, each locked hand's row normalised here — and stop learning;
    /// their strategy sum is set to the locked row so the average strategy is the lock. Unlocked
    /// hands keep learning. Solving continues from the current state (`iterate`), no restart.
    pub fn lock_strategy(&mut self, path: &str, strategy: &[f32], mask: Option<&[bool]>) -> Result<(), String> {
        if self.is_compressed() {
            return Err("turn compression off before locking".into());
        }
        let (player, n_act) = match self.walk_path(path)?.node {
            Node::Action(a) => (a.player, a.actions.len()),
            _ => return Err(format!("{path} is not a decision")),
        };
        let n = self.t.hands[player].len();
        if strategy.len() != n_act * n {
            return Err(format!("strategy has {} values, the node needs {} ({} actions x {} hands)", strategy.len(), n_act * n, n_act, n));
        }
        let mask: Vec<bool> = match mask {
            Some(m) if m.len() != n => return Err(format!("mask has {} values, the node has {} hands", m.len(), n)),
            Some(m) => m.to_vec(),
            None => vec![true; n],
        };
        let mut st = strategy.to_vec();
        for h in (0..n).filter(|&h| mask[h]) {
            let sum: f32 = (0..n_act).map(|i| st[i * n + h].max(0.0)).sum();
            if !(sum > 0.0) || !sum.is_finite() {
                return Err(format!("hand {h}: the locked row must have a positive sum"));
            }
            for i in 0..n_act {
                st[i * n + h] = st[i * n + h].max(0.0) / sum;
            }
        }
        // On an isomorphic build a lock keeps the tree reduced when the suit symmetry survives
        // it: the node stands for itself only (no left-out card on its path stands for it) and
        // the locked rows are the same for hands that differ by a suit swap its subtree uses.
        // Otherwise (a lock on one runout, a lock that treats AhKh and AdKd differently) the
        // full tree is built first.
        if self.reduced && !self.lock_keeps_isomorphism(path, player, &st, &mask) {
            self.expand_isomorphic();
        }
        self.t.fast_iso = false;
        let node = crate::tree::find_mut(&mut self.root, path)?;
        let Node::Action(a) = node else {
            return Err(format!("{path} is not a decision"));
        };
        for h in (0..n).filter(|&h| mask[h]) {
            for i in 0..n_act {
                a.strat_sum[i * n + h] = st[i * n + h];
            }
        }
        a.lock = Some(Box::new(crate::tree::NodeLock { strategy: st, mask }));
        if self.iteration > 0 {
            self.restart_pending = true;
        }
        Ok(())
    }

    /// Whether a lock of `player`'s hands at `path` (normalised rows `st`, `mask`) leaves the
    /// isomorphic tree exact (see `lock_strategy`).
    fn lock_keeps_isomorphism(&self, path: &str, player: usize, st: &[f32], mask: &[bool]) -> bool {
        let Ok(tokens) = crate::tree::path_tokens(path) else { return false };
        let mut node = &self.root;
        for tok in tokens {
            if let Node::Chance(c) = node {
                let Some(card) = crate::cards::parse_card(&tok) else { return false };
                let Some(i) = c.cards.iter().position(|&x| x == card) else { return false };
                if c.mirrors.iter().any(|m| m.rep == i) {
                    return false;
                }
                node = &c.children[i];
            } else {
                let Some(i) = crate::tree::child_index(node, &tok) else { return false };
                let Node::Action(a) = node else { return false };
                node = &a.children[i];
            }
        }
        fn pairs(n: &Node, out: &mut [bool; 6]) {
            match n {
                Node::Action(a) => a.children.iter().for_each(|c| pairs(c, out)),
                Node::Chance(c) => {
                    for m in &c.mirrors {
                        out[m.pair as usize] = true;
                    }
                    c.children.iter().for_each(|ch| pairs(ch, out));
                }
                _ => {}
            }
        }
        let mut used = [false; 6];
        pairs(node, &mut used);
        let n = mask.len();
        let n_act = st.len() / n.max(1);
        for (k, _) in used.iter().enumerate().filter(|(_, u)| **u) {
            let Some(q) = self.t.suit_perm[player][k].as_ref() else { return false };
            for h in 0..n {
                let j = q[h] as usize;
                if mask[h] != mask[j] {
                    return false;
                }
                if mask[h] && (0..n_act).any(|i| (st[i * n + h] - st[i * n + j]).abs() > 1e-5) {
                    return false;
                }
            }
        }
        true
    }

    /// Start the averages again after a change of the game (a lock set or removed mid-solve):
    /// every strategy sum is cleared (locked hands keep their locked rows) and the DCFR clock
    /// goes back to `min(iteration, restart_at)`, so the discounts forget the old regrets
    /// quickly while keeping them as a warm start. `lock_strategy` / `unlock_strategy` call it
    /// with 10 when the solve has started.
    pub fn restart_averaging(&mut self, restart_at: u32) {
        fn walk(n: &mut Node) {
            match n {
                Node::Action(a) => {
                    let nh = if a.actions.is_empty() { 0 } else { a.strat_sum.len().max(a.packed.as_ref().map_or(0, |p| p.strat.len())) / a.actions.len() };
                    let mut fresh = vec![0.0f32; a.actions.len() * nh];
                    if let Some(l) = a.lock.as_deref() {
                        for (i, row) in fresh.chunks_exact_mut(nh.max(1)).enumerate() {
                            for (h, x) in row.iter_mut().enumerate() {
                                if l.mask[h] {
                                    *x = l.strategy[i * nh + h];
                                }
                            }
                        }
                    }
                    match a.packed.as_deref_mut() {
                        Some(pk) => pk.store_strat(&fresh),
                        None => a.strat_sum.copy_from_slice(&fresh),
                    }
                    a.children.iter_mut().for_each(walk);
                }
                Node::Chance(c) => c.children.iter_mut().for_each(walk),
                _ => {}
            }
        }
        walk(&mut self.root);
        self.iteration = self.iteration.min(restart_at);
    }

    /// Remove the lock at `path` (true if there was one). Its hands learn again from their
    /// regrets; the strategy sums keep the locked rows as history.
    pub fn unlock_strategy(&mut self, path: &str) -> Result<bool, String> {
        if self.reduced && self.walk_path(path)?.perm.is_some() {
            // A lock below a left-out card would have built the full tree: there is none.
            return Ok(false);
        }
        let node = crate::tree::find_mut(&mut self.root, path)?;
        let Node::Action(a) = node else {
            return Err(format!("{path} is not a decision"));
        };
        let had = a.lock.take().is_some();
        if had && self.iteration > 0 {
            self.restart_pending = true;
        }
        Ok(had)
    }

    /// Every `lock_strategy` lock: (path, lock).
    pub fn strategy_locks(&self) -> Vec<(String, crate::tree::NodeLock)> {
        fn walk(n: &Node, path: &mut String, out: &mut Vec<(String, crate::tree::NodeLock)>) {
            match n {
                Node::Action(a) => {
                    if let Some(l) = &a.lock {
                        out.push((path.clone(), (**l).clone()));
                    }
                    for c in &a.children {
                        let len = path.len();
                        path.push(':');
                        path.push_str(&crate::tree::child_id(a.invested, c));
                        walk(c, path, out);
                        path.truncate(len);
                    }
                }
                Node::Chance(c) => {
                    for (ch, &card) in c.children.iter().zip(&c.cards) {
                        let len = path.len();
                        path.push(':');
                        path.push_str(&crate::cards::card_str(card));
                        walk(ch, path, out);
                        path.truncate(len);
                    }
                }
                _ => {}
            }
        }
        let mut out = vec![];
        walk(&self.root, &mut "r:0".to_string(), &mut out);
        out
    }

    /// Suit isomorphism in the fast DCFR (postflop-solver's): at a turn or river deal, a card
    /// whose suit is interchangeable with a lower suit (same board ranks in both suits, both
    /// ranges symmetric under the swap) is not walked; its values are the lower card's with the
    /// suits swapped. Its subtree's regrets and strategies are not updated: call
    /// `sync_isomorphic` before reading them (`ev`, `hand_evs`, `exploitability` and the `*_fast`
    /// readers handle it themselves). Off by default; nothing to gain on a rainbow flop. Locks on
    /// a skipped runout have no effect while it is on.
    pub fn set_fast_isomorphism(&mut self, on: bool) {
        self.t.fast_iso = on;
    }

    /// Copy every walked runout's regrets and strategy sums into its skipped isomorphic twins
    /// (hands permuted by the suit swap), so every node of the tree holds its strategy.
    pub fn sync_isomorphic(&mut self) {
        if self.t.fast_iso {
            fast::sync_isomorphic(&self.t, &mut self.root);
        }
    }

    /// Per-hand EV of `player` at the node `path` (`tree::find` syntax) under the average
    /// strategies, in the game's payoff units (chips, or the utility / ICM / terminal values
    /// set with `set_utility`, `set_icm`, `set_terminal_values`), and each hand's weight (its
    /// reach to the node times the opponent's compatible reach). EV is NaN where the weight's
    /// opponent part is 0. Reaches follow the average strategies (and locks) from the root.
    /// With `set_fast_isomorphism`, call `sync_isomorphic` first when `path` goes through a
    /// turn or river card. On an isomorphic build any card works (a left-out card is answered
    /// from its twin).
    pub fn node_hand_evs(&self, path: &str, player: usize) -> Result<(Vec<f64>, Vec<f64>), String> {
        let v = self.walk_path(path)?;
        let opp = &v.reach[1 - player];
        let mut out = vec![0.0f32; self.t.hands[player].len()];
        // The node's board in the tree's frame (bunching weights are keyed by it).
        let tree_board: Vec<Card> = v.board.iter().map(|&c| v.map[c as usize]).collect();
        let pay = self.pay_at(&tree_board);
        match &v.perm {
            None => fast::br_walk(&self.t, v.node, player, opp, pay, true, &mut out),
            Some(q) => {
                let o = permute_in(opp, &q[1 - player]);
                let mut w = vec![0.0f32; out.len()];
                fast::br_walk(&self.t, v.node, player, &o, pay, true, &mut w);
                for (h, x) in out.iter_mut().enumerate() {
                    *x = w[q[player][h] as usize];
                }
            }
        }
        // Weights in the path's frame: bunching weights are suit-symmetric.
        let m = self.match_weights(player, opp, &v.board);
        let ev = out.iter().zip(&m).map(|(&x, &d)| x as f64 / d).collect();
        let w = m.iter().zip(&v.reach[player]).map(|(&d, &r)| d * r as f64).collect();
        Ok((ev, w))
    }

    /// The node at `path` (`tree::find` syntax) with both players' reaches (average strategies
    /// and locks from the root, dealt cards removed; this game's hand order) and the board as
    /// the path deals it. Works on any tree: on an isomorphic build a card left out of the tree
    /// is followed through its twin (`PathNode::perm` relabels the hands), so every reader
    /// below answers for every card, as on the full tree, without expanding it.
    pub fn walk_path(&self, path: &str) -> Result<PathNode<'_>, String> {
        // `map` takes the path's cards to the tree's, `perm` our hands to the tree's hands there.
        let mut reach = [self.t.weights[0].clone(), self.t.weights[1].clone()];
        let mut board = match &self.root {
            Node::Action(a) => a.board.to_vec(),
            Node::Chance(c) => c.board.to_vec(),
            _ => self.cfg.board.clone(),
        };
        let mut map: [Card; 52] = std::array::from_fn(|c| c as Card);
        let mut perm: Option<[Vec<u32>; 2]> = None;
        let at = |perm: &Option<[Vec<u32>; 2]>, p: usize, h: usize| perm.as_ref().map_or(h, |q| q[p][h] as usize);
        let mut node = &self.root;
        for tok in crate::tree::path_tokens(path)? {
            node = match node {
                Node::Action(a) => {
                    let i = crate::tree::child_index(node, &tok).ok_or_else(|| crate::tree::missing(node, &tok, path))?;
                    let n = self.t.hands[a.player].len();
                    let mut avg = vec![0.0f32; a.actions.len() * n];
                    fast::average_of(a, n, &mut avg);
                    for (h, r) in reach[a.player].iter_mut().enumerate() {
                        *r *= avg[i * n + at(&perm, a.player, h)];
                    }
                    &a.children[i]
                }
                Node::Chance(c) => {
                    let card = crate::cards::parse_card(&tok).ok_or_else(|| crate::tree::missing(node, &tok, path))?;
                    for p in 0..2 {
                        for &h in &self.t.card_hands[p][card as usize] {
                            reach[p][h as usize] = 0.0;
                        }
                    }
                    let x = map[card as usize];
                    let next = if let Some(i) = c.cards.iter().position(|&y| y == x) {
                        &c.children[i]
                    } else if let Some(m) = c.mirrors.iter().find(|m| m.card == x) {
                        let sp = crate::tree::SUIT_PAIRS[m.pair as usize];
                        for y in map.iter_mut() {
                            *y = crate::tree::swap_suits(*y, sp);
                        }
                        perm = Some(self.hand_maps(&map));
                        &c.children[m.rep]
                    } else {
                        return Err(crate::tree::missing(node, &tok, path));
                    };
                    board.push(card);
                    next
                }
                _ => return Err(format!("'{path}' steps through a terminal")),
            };
        }
        Ok(PathNode { node, reach, board, perm, map })
    }

    /// The child tokens of the node at `path` as on the full tree: actions (`c`, `f`, `bN`) or,
    /// at a deal, every card that can come in card order (cards an isomorphic build left out
    /// included).
    pub fn children_at(&self, path: &str) -> Result<Vec<String>, String> {
        let v = self.walk_path(path)?;
        Ok(match v.node {
            Node::Chance(c) => {
                let mut cards: Vec<Card> = c.cards.iter().copied().chain(c.mirrors.iter().map(|m| m.card)).collect();
                // In the tree's frame below a left-out card: relabel back to the path's cards.
                cards = cards.into_iter().map(|x| v.path_card(x)).collect();
                cards.sort_unstable();
                cards.into_iter().map(crate::cards::card_str).collect()
            }
            n => crate::tree::child_tokens(n),
        })
    }

    /// `tree::describe` of the node at `path`, with the board as the path deals it and a deal's
    /// card count as on the full tree.
    pub fn describe_at(&self, path: &str) -> Result<String, String> {
        let v = self.walk_path(path)?;
        let b = crate::cards::board_str(&v.board);
        Ok(match v.node {
            Node::Action(a) => format!(
                "{} {} pot {} invested {} {}",
                if a.player == crate::tree::OOP { "OOP_DEC" } else { "IP_DEC" },
                b,
                crate::tree::fmt_chips(a.pot),
                crate::tree::fmt_chips(a.invested[0]),
                crate::tree::fmt_chips(a.invested[1])
            ),
            Node::Chance(c) => format!("CHANCE {b} {} cards", c.cards.len() + c.mirrors.len()),
            n => crate::tree::describe(n),
        })
    }

    /// The average strategy at the decision `path`: (acting player, actions x hands of that
    /// player, action-major, this game's hand order). Any card on an isomorphic build.
    pub fn strategy_at(&self, path: &str) -> Result<(usize, Vec<f32>), String> {
        let v = self.walk_path(path)?;
        let Node::Action(a) = v.node else {
            return Err(format!("{path} is not a decision"));
        };
        let n = self.t.hands[a.player].len();
        let mut avg = vec![0.0f32; a.actions.len() * n];
        fast::average_of(a, n, &mut avg);
        if let Some(q) = &v.perm {
            let q = &q[a.player];
            for row in avg.chunks_exact_mut(n) {
                let tree_row = row.to_vec();
                for (h, x) in row.iter_mut().enumerate() {
                    *x = tree_row[q[h] as usize];
                }
            }
        }
        Ok((a.player, avg))
    }

    /// `node_ev_weight` at `path` (what UPI's `calc_ev` prints: chip EV per hand of `player`
    /// and its matchup weight, this game's hand order), on any card of an isomorphic build.
    pub fn node_ev_weight_at(&self, path: &str, player: usize) -> Result<(Vec<f64>, Vec<f64>, [Vec<f32>; 2]), String> {
        let v = self.walk_path(path)?;
        let (ev, w) = match &v.perm {
            None => self.node_ev_weight(player, v.node, &v.reach[player], &v.reach[1 - player]),
            Some(q) => {
                let us = permute_in(&v.reach[player], &q[player]);
                let opp = permute_in(&v.reach[1 - player], &q[1 - player]);
                let (e, w) = self.node_ev_weight(player, v.node, &us, &opp);
                let back = |x: &[f64]| q[player].iter().map(|&j| x[j as usize]).collect::<Vec<f64>>();
                (back(&e), back(&w))
            }
        };
        Ok((ev, w, v.reach))
    }

    /// Per player, each hand's index after relabelling its cards with `map` (a suit permutation
    /// both ranges are symmetric under).
    fn hand_maps(&self, map: &[Card; 52]) -> [Vec<u32>; 2] {
        [0, 1].map(|p| {
            let mut lookup = vec![u32::MAX; NUM_COMBOS];
            for (i, &(a, b)) in self.t.hands[p].iter().enumerate() {
                lookup[combo_index(a, b)] = i as u32;
            }
            self.t.hands[p].iter().map(|&(a, b)| lookup[combo_index(map[a as usize], map[b as usize])]).collect()
        })
    }

    /// Back to chip EV.
    pub fn clear_utility(&mut self) {
        self.payoff = None;
    }

    /// Average EV and lock-aware MES for one player, in chips per hand pair.
    ///
    /// MES takes the max at an unlocked node of this player and the average
    /// strategy at a locked one. One traversal fills both.
    pub fn player_results(&self, player: usize) -> (f64, f64) {
        let n = self.pair_weight();
        if n == 0.0 {
            return (0.0, 0.0);
        }
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let (ev, mes) = both_values(
            &self.t,
            &self.root,
            player,
            &self.t.weights[1 - player],
            rake,
            true,
        );
        let dot = |v: &[f64]| {
            v.iter()
                .zip(&self.t.weights[player])
                .map(|(x, &w)| x * w as f64)
                .sum::<f64>()
                / n
        };
        (dot(&ev), dot(&mes))
    }

    /// `EV OOP`, `EV IP`, `OOP MES`, `IP MES`, and half the gap between them.
    pub fn results_line(&self) -> [f64; 5] {
        let ((e0, m0), (e1, m1)) =
            rayon::join(|| self.player_results(0), || self.player_results(1));
        [e0, e1, m0, m1, ((m0 + m1) - (e0 + e1)) * 0.5]
    }

    /// Per-hand counterfactual EV and matchup weight at `node`.
    ///
    /// Reaches are indexed by this tree's hand lists. EV is the payoff divided
    /// by the opponent matchup, so a zero matchup is NaN. The caller multiplies
    /// a zero or NaN reach into the EV.
    pub fn node_ev_weight(
        &self,
        player: usize,
        node: &Node,
        reach_us: &[f32],
        reach_opp: &[f32],
    ) -> (Vec<f64>, Vec<f64>) {
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let v = values(
            &self.t,
            node,
            player,
            reach_opp,
            Mode::Average,
            rake,
            true,
            true,
        );
        let m = fold_values(&self.t, player, reach_opp, 1.0);
        let ev = v.into_iter().zip(&m).map(|(x, d)| x / d).collect();
        let w = m
            .into_iter()
            .zip(reach_us)
            .map(|(d, r)| d * *r as f64)
            .collect();
        (ev, w)
    }

    /// Per-hand lock-aware MES and matchup weight at `node`.
    ///
    /// MES is `both_values`'s second component divided by the opponent
    /// matchup. A locked node of this player follows the average strategy.
    /// The weight is the same matchup times our reach as `node_ev_weight`.
    pub fn node_mes_weight(
        &self,
        player: usize,
        node: &Node,
        reach_us: &[f32],
        reach_opp: &[f32],
    ) -> (Vec<f64>, Vec<f64>) {
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let (_ev, mes) = both_values(&self.t, node, player, reach_opp, rake, true);
        let m = fold_values(&self.t, player, reach_opp, 1.0);
        let mes = mes.into_iter().zip(&m).map(|(x, d)| x / d).collect();
        let w = m
            .into_iter()
            .zip(reach_us)
            .map(|(d, r)| d * *r as f64)
            .collect();
        (mes, w)
    }

    pub fn memory_bytes(&self) -> usize {
        self.root.count().1 * 8
    }
}

/// The suit pairs (`tree::SUIT_PAIRS`) two hand lists with their weights are both symmetric
/// under (what `BuildOptions::isomorphic` may swap).
pub fn symmetric_pairs(hands: &[Vec<(Card, Card)>; 2], weights: &[Vec<f32>; 2]) -> [bool; 6] {
    let perms = [0, 1].map(|p| fast::suit_perms(&hands[p], &weights[p]));
    std::array::from_fn(|k| perms[0][k].is_some() && perms[1][k].is_some())
}

/// Whether any chance node under `n` leaves cards out (`ChanceNode::mirrors`).
fn has_mirrors(n: &Node) -> bool {
    match n {
        Node::Action(a) => a.children.iter().any(has_mirrors),
        Node::Chance(c) => !c.mirrors.is_empty() || c.children.iter().any(has_mirrors),
        _ => false,
    }
}

/// Sum of a chance node's per-card rows (f64 walks), each card left out by the isomorphic
/// build (`mirrors`) taking its representative's row with the hands permuted.
fn chance_rows_sum(g: &Tables, trav: usize, ch: &crate::tree::ChanceNode, rows: &[Vec<f64>], n: usize) -> Vec<f64> {
    let mut sum = rows.iter().fold(vec![0.0; n], |acc, r| add(acc, r.clone()));
    for m in &ch.mirrors {
        let perm = g.suit_perm[trav][m.pair as usize].as_ref().expect("mirror of an asymmetric range");
        let twin = &rows[m.rep];
        for (s, &q) in sum.iter_mut().zip(perm) {
            *s += twin[q as usize];
        }
    }
    sum
}

#[derive(Clone, Copy)]
struct Discount {
    pos: f32,
    neg: f32,
    strat: f32,
}

/// Terminal rake from `set_rake`: `min((2 * min(oop, ip) + pot) * fraction, cap)`.
/// A zero fraction or a zero cap still runs this min; both zero removes nothing.
#[derive(Clone, Copy)]
struct Rake {
    fraction: f64,
    cap: f64,
}

impl Rake {
    fn taken(self, pot: f64, invested: [f64; 2]) -> f64 {
        let base = 2.0 * invested[0].min(invested[1]) + pot;
        (base * self.fraction).min(self.cap)
    }
}

/// Normalise `n_act` action rows of length `n` (action-major) per hand; rows that sum to zero
/// become uniform. Written as straight row loops so the compiler vectorises them.
fn normalise(mut s: Vec<f32>, n_act: usize, n: usize) -> Vec<f32> {
    let mut sum = vec![0.0f32; n];
    for row in s.chunks_exact(n) {
        for (t, &x) in sum.iter_mut().zip(row) {
            *t += x;
        }
    }
    let uniform = 1.0 / n_act as f32;
    let inv: Vec<f32> = sum
        .iter()
        .map(|&t| if t > 0.0 { 1.0 / t } else { 0.0 })
        .collect();
    for row in s.chunks_exact_mut(n) {
        for ((x, &i), &t) in row.iter_mut().zip(&inv).zip(&sum) {
            *x = if t > 0.0 { *x * i } else { uniform };
        }
    }
    s
}

pub fn regret_match(regrets: &[f32], n_act: usize, n: usize) -> Vec<f32> {
    normalise(regrets.iter().map(|&r| r.max(0.0)).collect(), n_act, n)
}

pub fn average(strat_sum: &[f32], n_act: usize, n: usize) -> Vec<f32> {
    normalise(strat_sum.to_vec(), n_act, n)
}

/// `0.075` at `0x140359220`, `0.35` at `0x140359240`, `0.15` at `0x140359244`.
const PIO_CFR_ALT: f32 = f32::from_bits(0x3d99999a);
const PIO_CFR_CAP_HI: f32 = f32::from_bits(0x3eb33333);
const PIO_CFR_CAP_LO: f32 = f32::from_bits(0x3e19999a);

/// `0x140360014` is `65520`. `0x14014a630` stores `trunc(x * 65520)` in a
/// u16. `0x14014a640` expands it with `0x140360018`.
const PIO_CFR_PACK: f32 = f32::from_bits(0x477f_f000);
const PIO_CFR_UNPACK: f32 = f32::from_bits(0x3780_0801);

/// One stored `pio_cfr` hand after `small_strats on`. The first `n - 1`
/// actions round through the u16 pack. The last action is `max(0, 1 - sum)`
/// of those expanded values, the same residual `0x140134080` writes.
fn quantize_pio_cfr_small(row: &mut [f32]) {
    let n = row.len();
    if n < 2 {
        return;
    }
    let front = n - 1;
    let mut sum = 0.0f32;
    for x in &mut row[..front] {
        let bits = if x.is_finite() {
            let packed = (*x * PIO_CFR_PACK).trunc();
            (packed as i32) as u16
        } else {
            0
        };
        let y = (bits as f32) * PIO_CFR_UNPACK;
        *x = y;
        sum += y;
    }
    let rem = 1.0 - sum;
    row[front] = if rem > 0.0 { rem } else { 0.0 };
}

/// Every row of `pio_cfr_regret_share` (`0x140134660`). `rows` is `count`
/// packed regret rows of `width` floats. `vdivss` at `0x140134d8b` stores
/// `source[row * width + lane] / sum[lane]` when `vcomiss` at `0x140134da6`
/// finds the sum ordered and unequal to 0. A sum of +0, −0, or NaN stores
/// `1/count` (`vdivss` at `0x140134d61`) on every row.
pub fn pio_cfr_regret_matrix(rows: &[f32], count: usize, width: usize) -> Vec<f32> {
    let uniform = 1.0 / count as f32;
    let mut sum = vec![0.0f32; width];
    for action in 0..count {
        let row = &rows[action * width..(action + 1) * width];
        for (lane, &x) in row.iter().enumerate() {
            sum[lane] += x;
        }
    }
    let mut out = vec![0.0f32; count * width];
    for action in 0..count {
        for lane in 0..width {
            let s = sum[lane];
            out[action * width + lane] = if s != 0.0 && !s.is_nan() {
                rows[action * width + lane] / s
            } else {
                uniform
            };
        }
    }
    out
}

/// Action 0 of `pio_cfr_regret_matrix`.
pub fn pio_cfr_regret_share(rows: &[f32], count: usize, width: usize) -> Vec<f32> {
    pio_cfr_regret_matrix(rows, count, width)[..width].to_vec()
}

/// Strategy played by `pio_cfr`. The first `n_act - 1` rows are the stored
/// planes. The last action is `1 - sum` with no floor, so a zero plane plays
/// the last action. `small_strats on` floors that remainder, matching the
/// halfword expand.
fn pio_cfr_played(stored: &[f32], n_act: usize, n: usize, small: bool) -> Vec<f32> {
    let mut s = vec![0.0f32; n_act * n];
    if n_act == 0 || n == 0 {
        return s;
    }
    let front = n_act - 1;
    s[..front * n].copy_from_slice(&stored[..front * n]);
    for h in 0..n {
        let mut sum = 0.0f32;
        for a in 0..front {
            sum += s[a * n + h];
        }
        let rem = 1.0 - sum;
        s[front * n + h] = if small { rem.max(0.0) } else { rem };
    }
    s
}

/// `0x140360d20`. The expand is `0.5 * (C * word)^2`, not `(word / 65535)^2`.
const V4_SET_C: f32 = f32::from_bits(0x3780_0080);
/// `0x140360d50`.
const V4_SET_SCALE: f32 = f32::from_bits(0x477f_ff00);

/// One action of `0x14017f350`. `p <= 0` or unordered stores 0. `p >= 0.5`
/// stores 65535. Otherwise `trunc(sqrt(2p) * 65535 + 0.5)`. Exact `sqrt`
/// stands in for `vrsqrtps` plus one Newton step.
fn v4_set_word(p: f32) -> u16 {
    if !(p > 0.0) {
        return 0;
    }
    if p >= 0.5 {
        return 65535;
    }
    let x = (2.0 * p).sqrt();
    let packed = (V4_SET_SCALE * x + 0.5).trunc();
    (packed as i32) as u16
}

fn v4_set_expand(word: u16) -> f32 {
    let x = V4_SET_C * (word as f32);
    0.5 * x * x
}

/// One hand of `set_strategy` on a built `auto` node. `row` is one float per
/// action. Fewer than two actions stores nothing. The omitted action is the
/// strict running maximum; an equal or unordered value keeps the earlier
/// index. Each other action is the halfword round-trip. The omitted slot is
/// `max(0, 1 - sum)`, and a NaN remainder stores 0.
pub fn v4_set_strategy_hand(row: &mut [f32]) {
    let n = row.len();
    if n < 2 {
        return;
    }
    let mut omit = 0usize;
    let mut best = row[0];
    for (i, &p) in row.iter().enumerate().skip(1) {
        if p > best {
            best = p;
            omit = i;
        }
    }
    let mut sum = 0.0f32;
    let mut decoded = vec![0.0f32; n];
    for i in 0..n {
        if i == omit {
            continue;
        }
        let y = v4_set_expand(v4_set_word(row[i]));
        decoded[i] = y;
        sum += y;
    }
    let rem = 1.0 - sum;
    decoded[omit] = if rem >= 0.0 { rem } else { 0.0 };
    row.copy_from_slice(&decoded);
}

/// Bit 31 is stored on this node. `set_strategy` packs both copies and
/// writes the float round-trip into `strat_sum`.
pub fn v4_small_held(a: &crate::tree::ActionNode) -> bool {
    a.pio.as_ref().is_some_and(|p| p.v4.is_some())
}

/// `0x14017f350`, the bit-31 tail of `set_strategy`.
///
/// The omitted action is the strict running maximum. Each other action is
/// `v4_set_word`, stored in increasing action order at planes `0 .. n-2`.
/// The selector byte is that index. The same words and the same byte are
/// written at the anchor (`payload + 4*(Q+H)` and `payload + 4*(Q+2*H)`).
/// A lane at or past the width stores nothing. On a river the lane is the
/// strength position. `bf` and `g` stay. One child, a missing row, or a
/// count outside 2..=16 stores nothing.
pub fn v4_set_strategy_pack(
    a: &mut crate::tree::ActionNode,
    hands: &[(Card, Card)],
    h: usize,
    raw: &[f32],
) {
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) || raw.len() != n_act || h >= hands.len() {
        return;
    }
    let n = hands.len();
    if a.strat_sum.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    if width == 0 {
        return;
    }
    let (c1, c2) = hands[h];
    let combo = combo_index(c1, c2);
    let lane = if a.board.len() == 5 {
        river_strength_pos(&a.board)[combo] as usize
    } else {
        combo
    };
    if lane >= width {
        return;
    }
    let n_word = n_act - 1;
    let Some(v4) = a.pio.as_mut().and_then(|p| p.v4.as_mut()) else {
        return;
    };
    let pair = n_act == 2
        && v4.front_word.len() == n
        && v4.front_byte.len() == n
        && v4.anchor_word.len() == n
        && v4.anchor_byte.len() == n;
    let wide = (3..=16).contains(&n_act)
        && v4.front_word.len() == n_word * n
        && v4.front_byte.len() == n
        && v4.anchor_word.len() == n_word * n
        && v4.anchor_byte.len() == n;
    if !pair && !wide {
        return;
    }
    let mut words = [0u16; 15];
    let byte = encode_wide(raw, &mut words[..n_word]);
    for k in 0..n_word {
        let at = if pair { h } else { k * n + h };
        v4.front_word[at] = words[k];
        v4.anchor_word[at] = words[k];
    }
    v4.front_byte[h] = byte;
    v4.anchor_byte[h] = byte;
}

/// Build for `auto` and `v4_small`. `0x140054e50` calls
/// `alloc_node_payload` while `0x140395124` is 0. Worker `0x140172670`
/// reaches the acting arm `0x140172220`, which packs `1/n` into `*(node)`
/// on an unlocked decision whose `node+8` is null. Selector byte 0 is
/// written at both byte bases. One child stays a null pointer. Seventeen
/// or more actions stay `None`.
pub fn v4_install_build_payload(node: &mut Node, hands: &[Vec<(Card, Card)>; 2]) {
    match node {
        Node::Action(a) => {
            let a = &mut **a;
            let n_act = a.actions.len();
            let n = hands[a.player].len();
            if (2..=16).contains(&n_act)
                && !a.locked
                && a.pio.as_ref().is_none_or(|p| p.v4.is_none())
                && n > 0
                && a.strat_sum.len() == n_act * n
            {
                a.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4_fresh(n, n_act)));
                v4_equal_action(a, &hands[a.player]);
            }
            for child in &mut a.children {
                v4_install_build_payload(child, hands);
            }
        }
        Node::Chance(c) => {
            for child in &mut c.children {
                v4_install_build_payload(child, hands);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// Lane count from `0x1400b75c0` after `0x1401881a0` expands `*(node)`.
///
/// The two planes are the first two decoded actions. A lane counts unless
/// both are `+0`. The build pack writes every lane below the width, and
/// `0x1401881a0` zeros the lanes from the width through 1325. A two-action
/// row is `(s, max(0, 1-s))`, so every lane below the width counts. A
/// wider row starts from that same full-width pack. A later update rewrites
/// range hands only, and a hand drops out of the count when both of its
/// first two actions are `+0`.
pub fn v4_diff_lane_count(a: &crate::tree::ActionNode) -> Option<u32> {
    let n_act = a.actions.len();
    let width = hand_width(&a.board);
    if width <= 0 || !(2..=16).contains(&n_act) {
        return None;
    }
    let width = width as u32;
    let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref())?;
    let n = v4.front_byte.len();
    if n == 0 || n > width as usize {
        return None;
    }
    if n_act == 2 {
        if v4.front_word.len() != n {
            return None;
        }
        return Some(width);
    }
    let n_word = n_act - 1;
    if v4.front_word.len() != n_word * n {
        return None;
    }
    let mut dead = 0u32;
    let mut words = [0u16; 15];
    let mut out = [0.0f32; 16];
    for h in 0..n {
        for k in 0..n_word {
            words[k] = v4.front_word[k * n + h];
        }
        decode_wide(&words[..n_word], v4.front_byte[h], &mut out[..n_act]);
        if out[0] == 0.0 && out[1] == 0.0 {
            dead += 1;
        }
    }
    Some(width - dead)
}

/// River divisor of `calc_line_freq` (`0x14003be60` into `0x1400128d0`).
///
/// The walker sum is +0. This returns `+0 / dot`, where the dot is plane 0
/// of the decoded strategy against `M[k] = sum(plane1) + plane1[k] -
/// bin[c0] - bin[c1]`. Lanes below the width start as the equal pack.
/// Each acting hand then overwrites its strength position. The gather
/// reads those lanes by combo index, and a combo at or past the width
/// contributes 0. An empty live order is `+0 / +0`.
pub fn v4_river_line_quotient(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    if a.board.len() != 5 {
        return None;
    }
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref())?;
    if a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || v4.front_byte.len() != n {
        return None;
    }
    let n_word = n_act - 1;
    if n_act == 2 {
        if v4.front_word.len() != n {
            return None;
        }
    } else if v4.front_word.len() != n_word * n {
        return None;
    }
    let (pack0, pack1) = if n_act == 2 {
        decode_pair(65535, 0)
    } else {
        let w = pack_prob(1.0 / n_act as f32);
        let words = [w; 15];
        let mut out = [0.0f32; 16];
        decode_wide(&words[..n_word], 0, &mut out[..n_act]);
        (out[0], out[1])
    };
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    for i in 0..width {
        plane0[i] = pack0;
        plane1[i] = pack1;
    }
    let strength = river_strength_pos(&a.board);
    let mut words = [0u16; 15];
    let mut out = [0.0f32; 16];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = strength[combo_index(c1, c2)] as usize;
        if at >= width {
            continue;
        }
        if n_act == 2 {
            let (a0, a1) = decode_pair(v4.front_word[h], v4.front_byte[h]);
            plane0[at] = a0;
            plane1[at] = a1;
        } else {
            for k in 0..n_word {
                words[k] = v4.front_word[k * n + h];
            }
            decode_wide(&words[..n_word], v4.front_byte[h], &mut out[..n_act]);
            plane0[at] = out[0];
            plane1[at] = out[1];
        }
    }
    let mut live = [false; NUM_COMBOS];
    for side in hands {
        for &(c1, c2) in side {
            live[combo_index(c1, c2)] = true;
        }
    }
    let order = river_published_order(&a.board, &live);
    if order.is_empty() {
        return Some(f64::from(0.0f32 / 0.0f32));
    }
    let mut sum = 0.0f32;
    let mut bins = [0.0f32; NUM_CARDS as usize];
    let mut g0 = Vec::with_capacity(order.len());
    let mut g1 = Vec::with_capacity(order.len());
    for &combo in &order {
        let i = combo as usize;
        let w = plane1[i];
        g0.push(plane0[i]);
        g1.push(w);
        sum += w;
        let (hi, lo) = combo_cards(i);
        bins[hi as usize] += w;
        bins[lo as usize] += w;
    }
    let mut dot = 0.0f32;
    for (k, &combo) in order.iter().enumerate() {
        let (hi, lo) = combo_cards(combo as usize);
        let m = sum + g1[k] - bins[hi as usize] - bins[lo as usize];
        dot += g0[k] * m;
    }
    Some(f64::from(0.0f32 / dot))
}

/// Flop or turn divisor of `calc_line_freq` (`0x14003be60` into `0x1400128d0`).
///
/// Streets 3 and 4 do not gather. `0x1400128d0` builds a mask byte from the
/// deal record's uint16 at `+2` and `0x140003920` dots plane 0 with
/// `M[k] = sum(masked plane1) + plane1[k] - bin[c0] - bin[c1]`. The flop
/// table (`0x140008d40`, overlap `0x1400095e4`) stores `+2 = 1` when neither
/// card is board byte 0, 1, or 2 and the range-mask dword is nonzero. A
/// per-card table adds its own card (`vmovd` of `r14d` at `0x1400087db`,
/// scalar tail `0x140008cb9`). Street 4 loads that table for `board[3]`.
/// The walker sum is +0, so this returns `+0 / dot`. An empty mask is
/// `+0 / +0`.
pub fn v4_flop_turn_line_quotient(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref())?;
    if a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || v4.front_byte.len() != n {
        return None;
    }
    let n_word = n_act - 1;
    if n_act == 2 {
        if v4.front_word.len() != n {
            return None;
        }
    } else if v4.front_word.len() != n_word * n {
        return None;
    }
    let (pack0, pack1) = if n_act == 2 {
        decode_pair(65535, 0)
    } else {
        let w = pack_prob(1.0 / n_act as f32);
        let words = [w; 15];
        let mut out = [0.0f32; 16];
        decode_wide(&words[..n_word], 0, &mut out[..n_act]);
        (out[0], out[1])
    };
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    for i in 0..width {
        plane0[i] = pack0;
        plane1[i] = pack1;
    }
    let mut words = [0u16; 15];
    let mut out = [0.0f32; 16];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= width {
            continue;
        }
        if n_act == 2 {
            let (a0, a1) = decode_pair(v4.front_word[h], v4.front_byte[h]);
            plane0[at] = a0;
            plane1[at] = a1;
        } else {
            for k in 0..n_word {
                words[k] = v4.front_word[k * n + h];
            }
            decode_wide(&words[..n_word], v4.front_byte[h], &mut out[..n_act]);
            plane0[at] = out[0];
            plane1[at] = out[1];
        }
    }
    let mut selected = [false; NUM_COMBOS];
    for side in hands {
        for &(c1, c2) in side {
            if a.board.contains(&c1) || a.board.contains(&c2) {
                continue;
            }
            selected[combo_index(c1, c2)] = true;
        }
    }
    let mut sum = 0.0f32;
    let mut bins = [0.0f32; NUM_CARDS as usize];
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let w = plane1[i];
        sum += w;
        let (hi, lo) = combo_cards(i);
        bins[hi as usize] += w;
        bins[lo as usize] += w;
    }
    let mut dot = 0.0f32;
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let (hi, lo) = combo_cards(i);
        let m = sum + plane1[i] - bins[hi as usize] - bins[lo as usize];
        dot += plane0[i] * m;
    }
    Some(f64::from(0.0f32 / dot))
}

/// Flop or turn divisor after `original_pio_strategy_load` (`0x140136040`).
///
/// Streets 3 and 4 use the same mask and the same `M` as
/// `v4_flop_turn_line_quotient`. Row 0 is the stored front. Two actions
/// rebuild row 1 as `max(0, 1 - front)` (`0x140137306`). A wider menu
/// copies source row 1. An empty lane's front is 0, so two actions store
/// `1` there. The walker sum is +0, so this returns `+0 / dot`. Street 5
/// gathers through the published int16 pack and is not this function.
pub fn original_pio_line_quotient(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if n_act < 2 || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    if n_act == 2 {
        for lane in plane1.iter_mut().take(width) {
            *lane = 1.0;
        }
    }
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= width {
            continue;
        }
        let front = a.strat_sum[h];
        plane0[at] = front;
        if n_act == 2 {
            let rem = 1.0 - front;
            plane1[at] = if rem > 0.0 { rem } else { 0.0 };
        } else {
            plane1[at] = a.strat_sum[n + h];
        }
    }
    let mut selected = [false; NUM_COMBOS];
    for side in hands {
        for &(c1, c2) in side {
            if a.board.contains(&c1) || a.board.contains(&c2) {
                continue;
            }
            selected[combo_index(c1, c2)] = true;
        }
    }
    let mut sum = 0.0f32;
    let mut bins = [0.0f32; NUM_CARDS as usize];
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let w = plane1[i];
        sum += w;
        let (hi, lo) = combo_cards(i);
        bins[hi as usize] += w;
        bins[lo as usize] += w;
    }
    let mut dot = 0.0f32;
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let (hi, lo) = combo_cards(i);
        let m = sum + plane1[i] - bins[hi as usize] - bins[lo as usize];
        dot += plane0[i] * m;
    }
    Some(f64::from(0.0f32 / dot))
}

/// Flop or turn divisor after the bit-15 fill (`0x140134660`).
///
/// The same mask and the same `M` as `original_pio_line_quotient`. Each
/// row is `source / sum`, or `1/count` when the sum is +0, −0, or NaN.
/// An empty lane's regrets are 0, so it stores `1/count` on every row.
/// The walker sum is +0, so this returns `+0 / dot`. Street 5 gathers
/// through the published int16 pack and is not this function.
pub fn pio_cfr_line_quotient(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if n_act < 2 || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.regrets.len() != n_act * n {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    let mut packed = vec![0.0f32; n_act * width];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= width {
            continue;
        }
        for k in 0..n_act {
            packed[k * width + at] = a.regrets[k * n + h];
        }
    }
    let shared = pio_cfr_regret_matrix(&packed, n_act, width);
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    plane0[..width].copy_from_slice(&shared[..width]);
    plane1[..width].copy_from_slice(&shared[width..2 * width]);
    let mut selected = [false; NUM_COMBOS];
    for side in hands {
        for &(c1, c2) in side {
            if a.board.contains(&c1) || a.board.contains(&c2) {
                continue;
            }
            selected[combo_index(c1, c2)] = true;
        }
    }
    let mut sum = 0.0f32;
    let mut bins = [0.0f32; NUM_CARDS as usize];
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let w = plane1[i];
        sum += w;
        let (hi, lo) = combo_cards(i);
        bins[hi as usize] += w;
        bins[lo as usize] += w;
    }
    let mut dot = 0.0f32;
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let (hi, lo) = combo_cards(i);
        let m = sum + plane1[i] - bins[hi as usize] - bins[lo as usize];
        dot += plane0[i] * m;
    }
    Some(f64::from(0.0f32 / dot))
}

/// Lane count from `0x1400b75c0` after `original_pio_strategy_load`.
///
/// The counter walks every lane of the two rows. A lane counts unless
/// both are `+0`. Two actions store `max(0, 1 - front)` on row 1, so a
/// zero front is `(0, 1)` and every lane below the width counts. Three
/// or more actions copy source row 1. An empty lane stays `(0, 0)` and
/// drops. Street 5 writes only `width` lanes into the `0x14b8` row and
/// the caller does not memset the rest, so a river is not this count.
pub fn original_pio_diff_lane_count(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<u32> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if n_act < 2 || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    if n_act == 2 {
        return Some(width as u32);
    }
    let mut live = vec![false; width];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= width {
            continue;
        }
        let a0 = a.strat_sum[h];
        let a1 = a.strat_sum[n + h];
        live[at] = !(a0 == 0.0 && a1 == 0.0);
    }
    Some(live.iter().filter(|z| **z).count() as u32)
}

/// Lane count from `0x1400b75c0` after `pio_cfr_regret_matrix`.
///
/// Rows 0 and 1 are the share. An empty lane's regrets are 0, so a zero
/// block stores `1/count` and every lane below the width counts. A lane
/// drops only when both shares are `+0`. Street 5 is not this count: the
/// row past the width is not a stored lane.
pub fn pio_cfr_diff_lane_count(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<u32> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if n_act < 2 || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.regrets.len() != n_act * n {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    let mut packed = vec![0.0f32; n_act * width];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= width {
            continue;
        }
        for k in 0..n_act {
            packed[k * width + at] = a.regrets[k * n + h];
        }
    }
    let shared = pio_cfr_regret_matrix(&packed, n_act, width);
    let mut nlive = 0u32;
    for lane in 0..width {
        let a0 = shared[lane];
        let a1 = shared[width + lane];
        if !(a0 == 0.0 && a1 == 0.0) {
            nlive += 1;
        }
    }
    Some(nlive)
}

/// Stop after `show_strategy_pp`'s fill on a flop or turn root.
///
/// `Newline` is `putchar('\n')` at `0x1401ebc33`. `Printf` is `ja`
/// `0x1401ebc11` into `0x1402f7390`. The `%f` line is not either stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrategyPpStop {
    Newline,
    Printf,
}

/// `0x1401eb65b` through `0x1401ebc11` on a copied flop or turn block.
///
/// `rows` is action-major, `n_act * 1326` lanes, the bytes `0x140120f70`
/// copies when the selector dwords are 0. Record `+8` is cleared where
/// action 0 compares equal to 0. Lanes `0..=244` of the second plane stay
/// the memset 0, so only a lane at or above 245 can take `ja`, and only
/// when that lane's action sum is ordered and above 0. Every other record
/// takes `je` `0x1401ebc0b`. When none take `ja`, the reply is one newline.
/// Eight or more actions stay in the vector sum and are not this function.
pub fn strategy_pp_stop(rows: &[f32], n_act: usize) -> Option<StrategyPpStop> {
    if !(2..=7).contains(&n_act) || rows.len() != n_act * NUM_COMBOS {
        return None;
    }
    let mut all_zero = true;
    let mut printf = false;
    for lane in 0..NUM_COMBOS {
        let front = rows[lane];
        if front != 0.0 {
            all_zero = false;
        }
        if lane < 245 || front == 0.0 {
            continue;
        }
        let mut sum = 0.0f32;
        for action in 0..n_act {
            sum += rows[action * NUM_COMBOS + lane];
        }
        if sum > 0.0 {
            printf = true;
        }
    }
    if printf {
        Some(StrategyPpStop::Printf)
    } else if all_zero {
        Some(StrategyPpStop::Newline)
    } else {
        None
    }
}

fn original_pio_loaded_rows(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<Vec<f32>> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if !(2..=7).contains(&n_act) || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return None;
    }
    if hand_width(&a.board) as usize != NUM_COMBOS {
        return None;
    }
    let mut rows = vec![0.0f32; n_act * NUM_COMBOS];
    let last = n_act - 1;
    for lane in 0..NUM_COMBOS {
        rows[last * NUM_COMBOS + lane] = 1.0;
    }
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= NUM_COMBOS {
            continue;
        }
        let mut early = 0.0f32;
        for k in 0..last {
            let v = a.strat_sum[k * n + h];
            rows[k * NUM_COMBOS + at] = v;
            early += v;
        }
        let rem = 1.0 - early;
        rows[last * NUM_COMBOS + at] = if rem > 0.0 { rem } else { 0.0 };
    }
    Some(rows)
}

/// Root `show_strategy_pp` after `original_pio_strategy_load`.
///
/// Action 0 is the stored front. A build-zero front compares equal to 0
/// on every lane, so the reply is the newline. A front that is not 0 at
/// a lane at or above 245, with a positive loaded sum, calls the printer.
/// Street 5 is not this load's stored width.
pub fn original_pio_strategy_pp(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<StrategyPpStop> {
    strategy_pp_stop(&original_pio_loaded_rows(a, hands)?, a.actions.len())
}

fn pio_cfr_loaded_rows(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<Vec<f32>> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if !(2..=7).contains(&n_act) || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.regrets.len() != n_act * n {
        return None;
    }
    if hand_width(&a.board) as usize != NUM_COMBOS {
        return None;
    }
    let mut packed = vec![0.0f32; n_act * NUM_COMBOS];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= NUM_COMBOS {
            continue;
        }
        for k in 0..n_act {
            packed[k * NUM_COMBOS + at] = a.regrets[k * n + h];
        }
    }
    Some(pio_cfr_regret_matrix(&packed, n_act, NUM_COMBOS))
}

/// Root `show_strategy_pp` after `pio_cfr_regret_share`.
///
/// A zero regret block stores `1/count` on action 0 of every lane, so a
/// lane at or above 245 takes `ja`. Street 5 is not this share.
pub fn pio_cfr_strategy_pp(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<StrategyPpStop> {
    strategy_pp_stop(&pio_cfr_loaded_rows(a, hands)?, a.actions.len())
}

/// Action-0 lanes `0..168` that `0x1401ef47c` prints.
///
/// `0x1401881a0` stores action `m` at `dest + m * 0x14b8 + 4 * L`. The
/// class line reads plane 0. A river lane is the strength position. Any
/// other street uses the combo index. Lanes below the width start at the
/// equal-pack decode, then each acting hand overwrites its lane. Lanes at
/// or past the width stay 0, which is the memset from the width through
/// 1325. Seventeen or more actions, and a missing pack, return `None`.
pub fn v4_action0_class_lanes(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<[f32; 169]> {
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref())?;
    if a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || v4.front_byte.len() != n {
        return None;
    }
    let n_word = n_act - 1;
    if n_act == 2 {
        if v4.front_word.len() != n {
            return None;
        }
    } else if v4.front_word.len() != n_word * n {
        return None;
    }
    let pack0 = if n_act == 2 {
        decode_pair(65535, 0).0
    } else {
        let w = pack_prob(1.0 / n_act as f32);
        let words = [w; 15];
        let mut decoded = [0.0f32; 16];
        decode_wide(&words[..n_word], 0, &mut decoded[..n_act]);
        decoded[0]
    };
    let mut lanes = [0.0f32; 169];
    let filled = width.min(169);
    for lane in lanes.iter_mut().take(filled) {
        *lane = pack0;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let mut words = [0u16; 15];
    let mut decoded = [0.0f32; 16];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = match &strength {
            Some(pos) => pos[combo] as usize,
            None => combo,
        };
        if at >= width || at >= 169 {
            continue;
        }
        if n_act == 2 {
            lanes[at] = decode_pair(v4.front_word[h], v4.front_byte[h]).0;
        } else {
            for k in 0..n_word {
                words[k] = v4.front_word[k * n + h];
            }
            decode_wide(&words[..n_word], v4.front_byte[h], &mut decoded[..n_act]);
            lanes[at] = decoded[0];
        }
    }
    Some(lanes)
}

/// `set_equal_strats` on a built `auto` or `v4_small` tree.
///
/// Every unlocked decision with two or more actions stores the halfword
/// round-trip of `1/n` on each compact hand whose lane is below the node
/// width. `0x140186610` counts lanes `0 .. width - 1`. On a river that lane
/// is the strength position, so a live combo whose index is past 1080 is
/// still written. The omitted action is 0, because no later `1/n` is strictly
/// greater. A locked node and a one-action node are left alone. A combo
/// mask writes a lane only when its byte is 0 (`je` at `0x14018633f`).
/// The ushort at `mask+0x52e` stays 0 on the zeroed `0x574` block, so
/// this is not the action-bit tail at `0x1401707b0`. When the packed
/// `v4` row is already allocated, those same hands get selector byte 0
/// and the pack of `1/n` in both copies. `bf` is not cleared.
pub fn v4_set_equal_tree(node: &mut Node, hands: &[Vec<(Card, Card)>; 2]) {
    match node {
        Node::Action(a) => {
            let a = &mut **a;
            if a.actions.len() >= 2 && !a.locked {
                v4_equal_action(a, &hands[a.player]);
            }
            for child in &mut a.children {
                v4_set_equal_tree(child, hands);
            }
        }
        Node::Chance(c) => {
            for child in &mut c.children {
                v4_set_equal_tree(child, hands);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

fn v4_equal_action(a: &mut crate::tree::ActionNode, hands: &[(Card, Card)]) {
    let n_act = a.actions.len();
    let n = hands.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    // Held apart from the v4 rows written below (both are in `a.pio`).
    let mask_owned = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let mut row = vec![1.0 / n_act as f32; n_act];
    v4_set_strategy_hand(&mut row);
    let word = if n_act == 2 {
        65535
    } else {
        pack_prob(1.0 / n_act as f32)
    };
    let n_word = n_act - 1;
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let idx = combo_index(c1, c2);
        // Lane 0..width-1. A river lane is the strength position, so a
        // live king past 1080 is inside the width (`cmpl` at `0x140186610`).
        let at = strength
            .as_ref()
            .map(|pos| pos[idx] as usize)
            .unwrap_or(idx);
        if at >= width {
            continue;
        }
        if mask.is_some_and(|bytes| bytes.get(at).copied().unwrap_or(1) != 0) {
            continue;
        }
        for k in 0..n_act {
            a.strat_sum[k * n + h] = row[k];
        }
        let Some(v4) = a.pio.as_mut().and_then(|p| p.v4.as_mut()) else {
            continue;
        };
        if n_act == 2
            && v4.front_word.len() == n
            && v4.front_byte.len() == n
            && v4.anchor_word.len() == n
            && v4.anchor_byte.len() == n
        {
            v4.front_word[h] = word;
            v4.front_byte[h] = 0;
            v4.anchor_word[h] = word;
            v4.anchor_byte[h] = 0;
        } else if (3..=16).contains(&n_act)
            && v4.front_word.len() == n_word * n
            && v4.front_byte.len() == n
            && v4.anchor_word.len() == n_word * n
            && v4.anchor_byte.len() == n
        {
            for k in 0..n_word {
                v4.front_word[k * n + h] = word;
                v4.anchor_word[k * n + h] = word;
            }
            v4.front_byte[h] = 0;
            v4.anchor_byte[h] = 0;
        }
    }
}

/// `set_equal_strats` on a built `v4_large` tree (`0x1401977f0`).
///
/// A decision with fewer than two actions is left alone. Otherwise `x`
/// is set to 0 on every lane below the width. A locked node stops there.
/// An unlocked node writes f32 `1/n` into the front and the anchor of
/// those lanes, and into every action of `strat_sum`. A combo mask writes
/// that pair only where the byte is 0; a nonzero byte keeps the front,
/// the anchor, and `strat_sum`, and `x` is still 0. On a river the lane
/// is the strength position, so a live combo whose index is past 1080 is
/// still written. A blocked combo is not a lane. A missing row for two
/// through sixteen actions is the fresh `1/n` fill. Seventeen or more
/// actions have no planes; only `strat_sum` changes.
pub fn v4l_set_equal_tree(node: &mut Node, hands: &[Vec<(Card, Card)>; 2]) {
    match node {
        Node::Action(a) => {
            let a = &mut **a;
            v4l_equal_action(a, &hands[a.player]);
            for child in &mut a.children {
                v4l_set_equal_tree(child, hands);
            }
        }
        Node::Chance(c) => {
            for child in &mut c.children {
                v4l_set_equal_tree(child, hands);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

fn v4l_zero_x(planes: &mut [f32], n_act: usize, n: usize, h: usize) {
    for k in 0..n_act {
        planes[(n_act - 1 + k) * n + h] = 0.0;
    }
}

fn v4l_write_ends(planes: &mut [f32], n_act: usize, n: usize, h: usize, share: f32) {
    for k in 0..n_act - 1 {
        planes[k * n + h] = share;
        planes[(2 * n_act - 1 + k) * n + h] = share;
    }
}

/// `0x1401960c0`, the bit-30 tail of `set_strategy`.
///
/// Source rows `0 .. n-2` are stored as f32 on the front and again on the
/// anchor. The running `x` planes stay. The last action is not a plane:
/// `strat_sum` gets the source fronts and `1 - sum` with no floor. A lane
/// at or past the width stores nothing and returns false. On a river the
/// lane is the strength position. A missing row stores nothing.
pub fn v4l_set_strategy_pack(
    a: &mut crate::tree::ActionNode,
    hands: &[(Card, Card)],
    h: usize,
    raw: &[f32],
) -> bool {
    let n_act = a.actions.len();
    if n_act < 2 || raw.len() != n_act || h >= hands.len() {
        return false;
    }
    let n = hands.len();
    if a.strat_sum.len() != n_act * n {
        return false;
    }
    let width = hand_width(&a.board) as usize;
    if width == 0 {
        return false;
    }
    let (c1, c2) = hands[h];
    let combo = combo_index(c1, c2);
    let lane = if a.board.len() == 5 {
        river_strength_pos(&a.board)[combo] as usize
    } else {
        combo
    };
    if lane >= width {
        return false;
    }
    let expect = (3 * n_act - 2) * n;
    let n_front = n_act - 1;
    let mut sum = 0.0f32;
    {
        let Some(row) = a.pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
            return false;
        };
        if row.planes.len() != expect {
            return false;
        }
        for k in 0..n_front {
            let v = raw[k];
            row.planes[k * n + h] = v;
            row.planes[(2 * n_act - 1 + k) * n + h] = v;
            sum += v;
        }
    }
    for k in 0..n_front {
        a.strat_sum[k * n + h] = raw[k];
    }
    a.strat_sum[n_front * n + h] = 1.0 - sum;
    true
}

/// Action-0 lanes `0..168` of the bit-30 expand.
///
/// `0x140198040` copies anchor row 0 into destination row 0. Lanes below
/// the width start at the `1/n` fill. Each acting hand then overwrites its
/// lane: the combo index, or the strength position on a river. Lanes at
/// or past the width stay 0. Seventeen or more actions, and a missing
/// plane, return `None`.
pub fn v4l_action0_class_lanes(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<[f32; 169]> {
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    if a.player > 1 {
        return None;
    }
    let row = a.pio.as_ref().and_then(|p| p.v4_large.as_ref())?;
    let mine = &hands[a.player];
    let n = mine.len();
    let n_planes = 3 * n_act - 2;
    if n == 0 || row.planes.len() != n_planes * n {
        return None;
    }
    let share = 1.0 / n_act as f32;
    let mut lanes = [0.0f32; 169];
    let filled = width.min(169);
    for lane in lanes.iter_mut().take(filled) {
        *lane = share;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let anchor = (2 * n_act - 1) * n;
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = match &strength {
            Some(pos) => pos[combo] as usize,
            None => combo,
        };
        if at >= width || at >= 169 {
            continue;
        }
        lanes[at] = row.planes[anchor + h];
    }
    Some(lanes)
}

/// Anchor rows `0x140198040` copies when the child count is above 1.
///
/// Those rows are `2 * count - 1` through `3 * count - 3`. Each stored
/// lane has to be finite: the reach multiply is `0 * lane`, and `0 * NaN`
/// is NaN. Seventeen or more actions are not this plane block.
pub fn v4l_anchors_finite(a: &crate::tree::ActionNode) -> bool {
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return false;
    }
    let Some(row) = a.pio.as_ref().and_then(|p| p.v4_large.as_ref()) else {
        return false;
    };
    let n_planes = 3 * n_act - 2;
    if row.planes.is_empty() || row.planes.len() % n_planes != 0 {
        return false;
    }
    let n = row.planes.len() / n_planes;
    let start = (2 * n_act - 1) * n;
    row.planes[start..]
        .iter()
        .all(|v| v.is_finite())
}

/// `+0 / dot` of the bit-30 expand, the divisor `0x14003be60` returns.
///
/// Count above 1 jumps to `0x140198040`. Destination row 0 is anchor 0.
/// Two actions store `1 - anchor` on row 1, or 0 when that anchor is
/// ordered and greater than 1. Three or more actions store anchor 1 on
/// row 1. Lanes below the width start at the `1/n` fill. Streets 3 and
/// 4 mask by the deal record and streets of 5 gather. The reach product
/// is +0 only while every copied anchor is finite, so a non-finite
/// anchor returns `None`.
pub fn v4l_line_quotient(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 && n_board != 5 {
        return None;
    }
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    if a.player > 1 || !v4l_anchors_finite(a) {
        return None;
    }
    let row = a.pio.as_ref().and_then(|p| p.v4_large.as_ref())?;
    let mine = &hands[a.player];
    let n = mine.len();
    let n_planes = 3 * n_act - 2;
    if n == 0 || row.planes.len() != n_planes * n {
        return None;
    }
    let share = 1.0 / n_act as f32;
    // `vcmpnltss` imm 5 keeps `1 - sum` when the sum is at most 1 or NaN.
    let complement = |sum: f32| -> f32 {
        if sum > 1.0 { 0.0 } else { 1.0 - sum }
    };
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    for i in 0..width {
        plane0[i] = share;
        plane1[i] = if n_act == 2 { complement(share) } else { share };
    }
    let strength = (n_board == 5).then(|| river_strength_pos(&a.board));
    let anchor0 = (2 * n_act - 1) * n;
    let anchor1 = 2 * n_act * n;
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = match &strength {
            Some(pos) => pos[combo] as usize,
            None => combo,
        };
        if at >= width {
            continue;
        }
        let a0 = row.planes[anchor0 + h];
        plane0[at] = a0;
        if n_act == 2 {
            plane1[at] = complement(a0);
        } else {
            plane1[at] = row.planes[anchor1 + h];
        }
    }
    if n_board == 5 {
        let mut live = [false; NUM_COMBOS];
        for side in hands {
            for &(c1, c2) in side {
                live[combo_index(c1, c2)] = true;
            }
        }
        let order = river_published_order(&a.board, &live);
        if order.is_empty() {
            return Some(f64::from(0.0f32 / 0.0f32));
        }
        let mut sum = 0.0f32;
        let mut bins = [0.0f32; NUM_CARDS as usize];
        let mut g0 = Vec::with_capacity(order.len());
        let mut g1 = Vec::with_capacity(order.len());
        for &combo in &order {
            let i = combo as usize;
            let w = plane1[i];
            g0.push(plane0[i]);
            g1.push(w);
            sum += w;
            let (hi, lo) = combo_cards(i);
            bins[hi as usize] += w;
            bins[lo as usize] += w;
        }
        let mut dot = 0.0f32;
        for (k, &combo) in order.iter().enumerate() {
            let (hi, lo) = combo_cards(combo as usize);
            let m = sum + g1[k] - bins[hi as usize] - bins[lo as usize];
            dot += g0[k] * m;
        }
        return Some(f64::from(0.0f32 / dot));
    }
    let mut selected = [false; NUM_COMBOS];
    for side in hands {
        for &(c1, c2) in side {
            if a.board.contains(&c1) || a.board.contains(&c2) {
                continue;
            }
            selected[combo_index(c1, c2)] = true;
        }
    }
    let mut sum = 0.0f32;
    let mut bins = [0.0f32; NUM_CARDS as usize];
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let w = plane1[i];
        sum += w;
        let (hi, lo) = combo_cards(i);
        bins[hi as usize] += w;
        bins[lo as usize] += w;
    }
    let mut dot = 0.0f32;
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let (hi, lo) = combo_cards(i);
        let m = sum + plane1[i] - bins[hi as usize] - bins[lo as usize];
        dot += plane0[i] * m;
    }
    Some(f64::from(0.0f32 / dot))
}

/// Lane count from `0x1400b75c0` after `0x140198040` expands `*(node)`.
///
/// The two planes are destination rows 0 and 1. A lane counts unless both
/// are `+0`. Two actions store `1 - anchor` on row 1, so every lane below
/// the width counts. Three or more actions store anchor 1 on row 1. Lanes
/// below the width start at the `1/n` fill, and a hand drops out only when
/// both of its anchors are `+0`. The expand zeros lanes from the width
/// through 1325, and those do not count.
pub fn v4l_diff_lane_count(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<u32> {
    let n_act = a.actions.len();
    let width_i = hand_width(&a.board);
    if width_i <= 0 || !(2..=16).contains(&n_act) || a.player > 1 {
        return None;
    }
    let width = width_i as usize;
    let row = a.pio.as_ref().and_then(|p| p.v4_large.as_ref())?;
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || row.planes.len() != (3 * n_act - 2) * n {
        return None;
    }
    if n_act == 2 {
        return Some(width as u32);
    }
    let mut zero = vec![false; width];
    let anchor0 = (2 * n_act - 1) * n;
    let anchor1 = 2 * n_act * n;
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = match &strength {
            Some(pos) => pos[combo] as usize,
            None => combo,
        };
        if at >= width {
            continue;
        }
        let a0 = row.planes[anchor0 + h];
        let a1 = row.planes[anchor1 + h];
        zero[at] = a0 == 0.0 && a1 == 0.0;
    }
    let dead = zero.iter().filter(|z| **z).count();
    Some((width - dead) as u32)
}

fn v4l_equal_action(a: &mut crate::tree::ActionNode, hands: &[(Card, Card)]) {
    let n_act = a.actions.len();
    if n_act < 2 {
        return;
    }
    let n = hands.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    if width == 0 {
        return;
    }
    let share = 1.0 / n_act as f32;
    // Held apart from the v4 rows written below (both are in `a.pio`).
    let mask_owned = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    // Lane 0..width-1. A river lane is the strength position, not the
    // combo index, so a live king past 1080 is still inside the width.
    let lane = |idx: usize| -> Option<usize> {
        let at = strength
            .as_ref()
            .map(|pos| pos[idx] as usize)
            .unwrap_or(idx);
        (at < width).then_some(at)
    };
    let open_lane = |at: usize| -> bool {
        match mask {
            None => true,
            Some(bytes) => bytes.get(at).copied().unwrap_or(1) == 0,
        }
    };
    if a.locked {
        if (2..=16).contains(&n_act) {
            if let Some(row) = a.pio.as_mut().and_then(|p| p.v4_large.as_mut()) {
                if row.planes.len() == (3 * n_act - 2) * n {
                    for (h, &(c1, c2)) in hands.iter().enumerate() {
                        if lane(combo_index(c1, c2)).is_some() {
                            v4l_zero_x(&mut row.planes, n_act, n, h);
                        }
                    }
                }
            }
        }
        return;
    }
    if (2..=16).contains(&n_act) && a.pio.as_ref().is_none_or(|p| p.v4_large.is_none()) {
        a.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(v4l_fresh(n, n_act)));
    }
    if (2..=16).contains(&n_act) {
        if let Some(row) = a.pio.as_mut().and_then(|p| p.v4_large.as_mut()) {
            if row.planes.len() == (3 * n_act - 2) * n {
                for (h, &(c1, c2)) in hands.iter().enumerate() {
                    let Some(at) = lane(combo_index(c1, c2)) else {
                        continue;
                    };
                    v4l_zero_x(&mut row.planes, n_act, n, h);
                    if open_lane(at) {
                        v4l_write_ends(&mut row.planes, n_act, n, h, share);
                    }
                }
            }
        }
    }
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let Some(at) = lane(combo_index(c1, c2)) else {
            continue;
        };
        if !open_lane(at) {
            continue;
        }
        for k in 0..n_act {
            a.strat_sum[k * n + h] = share;
        }
    }
}

/// Street 5 of `0x140141050` and `0x14013df40` calls `0x1400295e0`.
///
/// Type 1, and a type-0 node whose last child's OOP short is strictly
/// below its IP short, take the mask fill. A finished `build_tree` has
/// published `0x140389708`, so the blend runs. A zero counter stores
/// `1/(n-1)` on the fronts. A nonzero counter stores `1/n`. Any other
/// river joins the same `1/n` store as a flop.
fn river_equal_uses_mask(player: usize, children: &[Node]) -> bool {
    if player == 1 {
        return true;
    }
    if player != 0 {
        return false;
    }
    let Some(last) = children.last() else {
        return false;
    };
    let [oop, ip] = invested_shorts(last);
    oop < ip
}

fn invested_shorts(n: &Node) -> [u16; 2] {
    let inv = match n {
        Node::Action(a) => a.invested,
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => *invested,
        // A decision's last child is an action or a terminal. A chance
        // node's `+0x2e` is not the first runout.
        Node::Chance(_) => return [0, 0],
    };
    [
        inv[0].round().clamp(0.0, 65535.0) as u16,
        inv[1].round().clamp(0.0, 65535.0) as u16,
    ]
}

/// `vmaxss` against a running max. A lone NaN is dropped. Two zeros keep
/// the second operand's sign.
fn sse_maxss(cur: f32, src: f32) -> f32 {
    if cur.is_nan() {
        return src;
    }
    if src.is_nan() {
        return cur;
    }
    if cur == 0.0 && src == 0.0 {
        return src;
    }
    if src > cur { src } else { cur }
}

/// `0x140131f70`, the bit-15 tail of `set_strategy`.
///
/// The winner is the strict running maximum. Its index stays 0 when later
/// rows are equal, smaller, or unordered. The numerator is regret
/// `winner` at this hand, replaced by `1` when that lane is `<= 0`. A max
/// of 0 or a NaN is the scale. Otherwise the scale is the numerator
/// divided by the winning source. Every regret row becomes `source * scale`.
/// Strategy rows `0 .. n-2` stay the unscaled source. The last action is
/// `1 - sum` with no floor. `small` packs those fronts through
/// `0x14014a630` and floors the remainder at 0. Fewer than two actions
/// stores nothing.
pub fn pio_cfr_set_strategy_hand(
    regrets: &mut [f32],
    strat: &mut [f32],
    n: usize,
    h: usize,
    source: &[f32],
    small: bool,
) {
    let n_act = source.len();
    if n_act < 2 || n == 0 || h >= n {
        return;
    }
    if regrets.len() != n_act * n || strat.len() != n_act * n {
        return;
    }
    let mut winner = 0usize;
    let mut max = sse_maxss(0.0, source[0]);
    for (i, &p) in source.iter().enumerate().skip(1) {
        if p > max {
            winner = i;
        }
        max = sse_maxss(max, p);
    }
    let old = regrets[winner * n + h];
    let num = if old <= 0.0 { 1.0 } else { old };
    let scale = if max == 0.0 || max.is_nan() {
        max
    } else {
        num / source[winner]
    };
    for k in 0..n_act {
        regrets[k * n + h] = source[k] * scale;
    }
    if small {
        let mut row = source.to_vec();
        quantize_pio_cfr_small(&mut row);
        for k in 0..n_act {
            strat[k * n + h] = row[k];
        }
        return;
    }
    let front = n_act - 1;
    let mut sum = 0.0f32;
    for k in 0..front {
        strat[k * n + h] = source[k];
        sum += source[k];
    }
    strat[front * n + h] = 1.0 - sum;
}

/// `set_equal_strats` on a built `pio_cfr` tree.
///
/// `0x140133fa0` returns `payload + n * width`, so the stored strategy is
/// rows `n .. 2n - 2` and the regret rows are `0 .. n - 1`. The fill at
/// `0x140141370` writes `1/n` into `count` rows of that source. Each regret
/// row becomes action 0's old lane when that lane is `> 0`, and `1`
/// otherwise. A lock copies the snapshot from `0x14013ed70` back in
/// `0x14013f8a0` (bit 0 is tested before bit 7), so regrets and strategy
/// stay, including when a mask is also set. A combo mask with bit 0 clear
/// keeps that rewrite where the byte is 0 and restores the snapshot where
/// the byte is nonzero (`cmpb $0` at `0x140140b40`, and the same blend on
/// the strategy rows). A river writes the same rows when
/// `river_equal_uses_mask` is false. Street 0 is not this store. A river
/// mask writes the `0x140014aa0` blend: a zero counter puts `1/(n-1)` on
/// source rows `0 .. n-2` and `+0` on the last, and a nonzero counter puts
/// `1/n` on every source row. The winner stays 0. A zero counter writes
/// the numerator into regret rows `0 .. n-2` and `0` into the last. A
/// nonzero counter writes the numerator into every regret row. The mask
/// byte is read at the strength position, including a combo index past
/// 1080. `small` is bit `0x2000`: the set arm packs rows `0 .. n-2` of
/// that unscaled source through `0x14014a630`. The played row is the
/// expansion, and the last action is `max(0, 1 - sum)`.
pub fn pio_cfr_set_equal_tree(
    node: &mut Node,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    match node {
        Node::Action(a) => {
            pio_cfr_equal_action(a, hands, small);
            for child in &mut a.children {
                pio_cfr_set_equal_tree(child, hands, small);
            }
        }
        Node::Chance(c) => {
            for child in &mut c.children {
                pio_cfr_set_equal_tree(child, hands, small);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

fn pio_cfr_equal_action(
    a: &mut crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    let n_act = a.actions.len();
    if n_act < 2 || a.locked {
        return;
    }
    let street = a.board.len();
    if street == 0 {
        return;
    }
    if street == 5 && river_equal_uses_mask(a.player, &a.children) {
        pio_cfr_river_mask(a, hands, small);
        return;
    }
    let hands = &hands[a.player];
    let n = hands.len();
    if n == 0 || a.strat_sum.len() != n_act * n || a.regrets.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    // Held apart from the v4 rows written below (both are in `a.pio`).
    let mask_owned = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let share = 1.0 / n_act as f32;
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let idx = combo_index(c1, c2);
        if idx >= width {
            continue;
        }
        // Byte 0 keeps `0x140131f70`. A nonzero byte copies the snapshot.
        if mask.is_some_and(|bytes| bytes.get(idx).copied().unwrap_or(1) != 0) {
            continue;
        }
        let old = a.regrets[h];
        let num = if old > 0.0 { old } else { 1.0 };
        for k in 0..n_act {
            a.regrets[k * n + h] = num;
        }
        let mut acc = 0.0f32;
        for k in 0..n_act - 1 {
            a.strat_sum[k * n + h] = share;
            acc += share;
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - acc;
        if small {
            let mut row = Vec::with_capacity(n_act);
            for k in 0..n_act {
                row.push(a.strat_sum[k * n + h]);
            }
            quantize_pio_cfr_small(&mut row);
            for k in 0..n_act {
                a.strat_sum[k * n + h] = row[k];
            }
        }
    }
}

/// Build fill for an unlocked all-zero `pio_cfr` row. `0x140029d90` loads
/// the row, then `0x140141050` stores it. A locked row stays zero.
fn pio_cfr_init(node: &mut Node, hands: &[Vec<(Card, Card)>; 2], small: bool) {
    match node {
        Node::Action(a) => {
            if a.actions.len() >= 2 && a.strat_sum.iter().all(|&s| s == 0.0) {
                pio_cfr_equal_action(a, hands, small);
            }
            for child in &mut a.children {
                pio_cfr_init(child, hands, small);
            }
        }
        Node::Chance(ch) => {
            for child in &mut ch.children {
                pio_cfr_init(child, hands, small);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// `set_equal_strats` on a built `original_pio` tree.
///
/// Streets 1 through 4, and a river that does not take the mask fill,
/// store `1/n` in the first `n - 1` payload rows. The last action is not
/// in that payload. `show_strategy` averages the stored row, and the walk
/// plays `1 - sum`, so the last slot is that residual. A lock copies the
/// pre-fill snapshot back (`0x140139180`), so the row stays. A combo
/// mask writes `1/n` where the byte is 0 and keeps the old lane where
/// the byte is nonzero (`0x14013d790`). Street 0 is left alone. A river
/// mask stores `1/(n-1)` on actions `0 .. n-2` when the counter is 0, and
/// `1/n` when it is not. The last action is the residual. Regrets stay.
/// The mask byte is read at the strength position, including a combo
/// index past 1080. `small` is bit `0x2000`: `0x14013e292` packs each
/// stored front through `0x140131370`. A uniform front is at most `0.5`,
/// so the pack is `x * 65536` then `vcvtps2ph`. The last action stays
/// `max(0, 1 - sum)` of those expanded fronts.
pub fn original_pio_set_equal_tree(
    node: &mut Node,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    match node {
        Node::Action(a) => {
            original_pio_equal_action(a, hands, small);
            for child in &mut a.children {
                original_pio_set_equal_tree(child, hands, small);
            }
        }
        Node::Chance(c) => {
            for child in &mut c.children {
                original_pio_set_equal_tree(child, hands, small);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

fn original_pio_equal_action(
    a: &mut crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    let n_act = a.actions.len();
    if n_act < 2 || a.locked {
        return;
    }
    let street = a.board.len();
    if street == 0 {
        return;
    }
    if street == 5 && river_equal_uses_mask(a.player, &a.children) {
        original_pio_river_mask(a, hands, small);
        return;
    }
    let hands = &hands[a.player];
    let n = hands.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    // Held apart from the v4 rows written below (both are in `a.pio`).
    let mask_owned = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let share = 1.0 / n_act as f32;
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let idx = combo_index(c1, c2);
        if idx >= width {
            continue;
        }
        // Byte 0 keeps the reloaded `1/n`. A nonzero byte copies the
        // saved row (`cmpb` at `0x14013de60` in the narrow loop).
        if mask.is_some_and(|bytes| bytes.get(idx).copied().unwrap_or(1) != 0) {
            continue;
        }
        let mut acc = 0.0f32;
        for k in 0..n_act - 1 {
            a.strat_sum[k * n + h] = share;
            acc += share;
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - acc;
        if small {
            let mut sum = 0.0f32;
            for k in 0..n_act - 1 {
                let y = original_pio_f16(a.strat_sum[k * n + h]);
                a.strat_sum[k * n + h] = y;
                sum += y;
            }
            let rem = 1.0 - sum;
            a.strat_sum[(n_act - 1) * n + h] = if rem > 0.0 { rem } else { 0.0 };
        }
    }
}

/// Gathered bits for the river mask, then `0x14001f9c0`.
///
/// `0x14013b4f0` rebuilds the omitted last action as `max(0, 1 - sum)`
/// before the gather. Player 0 reads action 1 of that row. Every other
/// player reads action 0. The bit is 1 when that float is greater than
/// +0.0 or is a NaN. A zero front therefore gathers last-action `1` when
/// the node has two actions, and a stored `0` when action 1 is a front.
/// The mask index is the record's place in `river_published_order`.
fn river_mask_counters(
    a: &crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> ([u16; NUM_COMBOS], [i32; NUM_COMBOS]) {
    let mine = &hands[a.player];
    let n_act = a.actions.len();
    let n = mine.len();
    let mut positive = [false; NUM_COMBOS];
    let src_action = if a.player == 0 { 1 } else { 0 };
    if n > 0 && src_action < n_act && a.strat_sum.len() == n_act * n {
        for (h, &(c1, c2)) in mine.iter().enumerate() {
            let combo = combo_index(c1, c2);
            let f = if src_action + 1 == n_act {
                let mut sum = 0.0f32;
                for k in 0..src_action {
                    sum += a.strat_sum[k * n + h];
                }
                let rem = 1.0 - sum;
                if rem > 0.0 {
                    rem
                } else if rem < 0.0 {
                    0.0
                } else {
                    rem
                }
            } else {
                a.strat_sum[src_action * n + h]
            };
            positive[combo] = !(f <= 0.0);
        }
    }
    let mut live = [false; NUM_COMBOS];
    for side in hands {
        for &(c1, c2) in side {
            live[combo_index(c1, c2)] = true;
        }
    }
    let order = river_published_order(&a.board, &live);
    let mut pos = [u16::MAX; NUM_COMBOS];
    for (k, &combo) in order.iter().enumerate() {
        pos[combo as usize] = k as u16;
    }
    let counters = river_removal_on(&order, &a.board, &positive);
    (pos, counters)
}

/// `pio_cfr` street-5 mask fill. The source rows are `1/(n-1)` on a zero
/// counter, with `+0` in the last row, and `1/n` in every row otherwise.
/// `0x140131f70` then scales that source. On this source the winner stays
/// 0, so a zero counter writes the numerator into regret rows `0 .. n-2`
/// and `0` into the last, and a nonzero counter writes the numerator into
/// every regret row. The numerator is action 0's old lane, or `1` when
/// that lane is not `> 0`. The unscaled fronts are the strategy. A nonzero
/// mask byte at the strength position keeps the stored row. A combo index
/// past 1080 is still written.
fn pio_cfr_river_mask(a: &mut crate::tree::ActionNode, hands: &[Vec<(Card, Card)>; 2], small: bool) {
    let mine = &hands[a.player];
    let n_act = a.actions.len();
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n || a.regrets.len() != n_act * n {
        return;
    }
    // Held apart from the v4 rows written below (both are in `a.pio`).
    let mask_owned = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let (pos, counters) = river_mask_counters(a, hands);
    let share_n = 1.0 / n_act as f32;
    let share_nm1 = 1.0 / (n_act - 1) as f32;
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = pos[combo] as usize;
        if mask.is_some_and(|bytes| bytes.get(at).copied().unwrap_or(1) != 0) {
            continue;
        }
        let old = a.regrets[h];
        let num = if old > 0.0 { old } else { 1.0 };
        let zero = counters[combo] == 0;
        if zero {
            for k in 0..n_act - 1 {
                a.regrets[k * n + h] = num;
            }
            a.regrets[(n_act - 1) * n + h] = 0.0;
        } else {
            for k in 0..n_act {
                a.regrets[k * n + h] = num;
            }
        }
        let front_share = if zero { share_nm1 } else { share_n };
        let mut row = vec![front_share; n_act];
        if small {
            quantize_pio_cfr_small(&mut row);
        } else {
            let mut acc = 0.0f32;
            for _ in 0..n_act - 1 {
                acc += front_share;
            }
            row[n_act - 1] = 1.0 - acc;
        }
        for k in 0..n_act {
            a.strat_sum[k * n + h] = row[k];
        }
    }
}

/// Flag-0 street-5 mask fill. A zero counter stores `1/(n-1)` on actions
/// `0 .. n-2`. A nonzero counter stores `1/n`. The last action is the
/// residual. Regrets stay. A nonzero mask byte at the strength position
/// keeps the stored row. A combo index past 1080 is still written.
fn original_pio_river_mask(
    a: &mut crate::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    let mine = &hands[a.player];
    let n_act = a.actions.len();
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    // Held apart from the v4 rows written below (both are in `a.pio`).
    let mask_owned = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let (pos, counters) = river_mask_counters(a, hands);
    let share_n = 1.0 / n_act as f32;
    let share_nm1 = 1.0 / (n_act - 1) as f32;
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = pos[combo] as usize;
        if mask.is_some_and(|bytes| bytes.get(at).copied().unwrap_or(1) != 0) {
            continue;
        }
        let front_share = if counters[combo] == 0 {
            share_nm1
        } else {
            share_n
        };
        if small {
            let mut sum = 0.0f32;
            for k in 0..n_act - 1 {
                let y = original_pio_f16(front_share);
                a.strat_sum[k * n + h] = y;
                sum += y;
            }
            let rem = 1.0 - sum;
            a.strat_sum[(n_act - 1) * n + h] = if rem > 0.0 { rem } else { 0.0 };
        } else {
            let mut acc = 0.0f32;
            for k in 0..n_act - 1 {
                a.strat_sum[k * n + h] = front_share;
                acc += front_share;
            }
            a.strat_sum[(n_act - 1) * n + h] = 1.0 - acc;
        }
    }
}

/// Width lanes that take `vrcpps` at `0x1400a3afb` and `0x1400a3d47`.
///
/// `shrl $3` covers lanes `0 .. width & !7`. A remainder above 3 takes
/// the same step on the next multiple of 4 (`0x1400a3d47`). Width 1326
/// leaves 1324 and 1325 on `vdivss`. Width 1081 leaves 1080.
fn pio_cfr_newton_lane(width: usize, lane: usize) -> bool {
    let aligned8 = width & !7;
    if lane < aligned8 {
        return true;
    }
    let rem = width.saturating_sub(aligned8);
    if rem <= 3 {
        return false;
    }
    lane < aligned8 + (rem & !3)
}

/// One hand of the `pio_cfr` regret step. `action_values` and `node_value`
/// are f32. For `t < 75` the delta is clamped to `factor * pot * mass`,
/// with `factor` 0.35 when `t >= 25` and 0.15 otherwise. Regret is
/// `max(old + delta, 0)`. The side weight is `max(regret + 0.075 * delta, 0)`.
/// A zero sum stores `1/n` on the first `n - 1` actions. `newton` is the
/// vector lane: `r = vrcpps(sum)`, then `weight * (r + r - r * (sum * r))`.
/// The scalar tail divides each of those weights with `vdivss`. A NaN sum
/// takes `1/n` only on that tail (`vcomiss` / `je`). The last action is
/// `1 - sum` of the fronts on both tails.
fn pio_cfr_hand(
    old: &[f32],
    action_values: &[f32],
    node_value: f32,
    t: u32,
    pot: f32,
    mass: f32,
    newton: bool,
    regrets: &mut [f32],
    strat: &mut [f32],
) {
    let n = old.len();
    let tf = t as f32;
    let cap = if tf < 75.0 {
        let factor = if tf >= 25.0 {
            PIO_CFR_CAP_HI
        } else {
            PIO_CFR_CAP_LO
        };
        Some(factor * pot * mass)
    } else {
        None
    };
    let mut sum = 0.0f32;
    for i in 0..n {
        let raw = action_values[i] - node_value;
        let delta = match cap {
            Some(c) => raw.min(c).max(-c),
            None => raw,
        };
        let regret = (old[i] + delta).max(0.0);
        let alt = (regret + PIO_CFR_ALT * delta).max(0.0);
        regrets[i] = regret;
        strat[i] = alt;
        sum += alt;
    }
    if n == 0 {
        return;
    }
    let uniform = 1.0 / n as f32;
    // Both tails write the first `n - 1` planes. The last action is the
    // residual `pio_cfr_played` reads back.
    let front = n - 1;
    if newton {
        if sum == 0.0 {
            for s in strat.iter_mut().take(front) {
                *s = uniform;
            }
        } else {
            let r = rcp_raw(sum);
            let inv = (r + r) - r * (sum * r);
            for s in strat.iter_mut().take(front) {
                *s *= inv;
            }
        }
    } else if !(sum > 0.0) {
        for s in strat.iter_mut().take(front) {
            *s = uniform;
        }
    } else {
        let inv = 1.0 / sum;
        for s in strat.iter_mut().take(front) {
            *s *= inv;
        }
    }
    let acc: f32 = strat.iter().take(front).sum();
    strat[front] = 1.0 - acc;
}

/// `0x140123630` on one 1,326-lane plane. `canon[i] == i` assigns
/// `acc[canon] = row[i]`; any other lane adds. Then
/// `row[i] = acc[canon[i]] * scale[i]`, in f32. A combo missing from
/// `hands` is a zero lane, and `scale` divides by the full class size.
fn average_suit_class(row: &mut [f64], hands: &[(Card, Card)], iso: &SuitIso) {
    let mut lane = [0f32; NUM_COMBOS];
    for (h, &(a, b)) in hands.iter().enumerate() {
        lane[combo_index(a, b)] = row[h] as f32;
    }
    let mut acc = [0f32; NUM_COMBOS];
    for i in 0..NUM_COMBOS {
        let c = iso.canon[i] as usize;
        if c == i {
            acc[c] = lane[i];
        } else {
            acc[c] += lane[i];
        }
    }
    for (h, &(a, b)) in hands.iter().enumerate() {
        let i = combo_index(a, b);
        row[h] = f64::from(acc[iso.canon[i] as usize] * iso.scale[i]);
    }
}

/// Street 3 or 4 of the acting update. The global at `0x1403951c0` is the
/// build-time bit, passed in as `iso_on`. A null suit table leaves the rows.
fn average_suit_class_rows(
    iso_on: bool,
    board: &[Card],
    hands: &[(Card, Card)],
    vals: &mut [Vec<f64>],
    mass: &mut [f64],
) {
    if !iso_on || !matches!(board.len(), 3 | 4) {
        return;
    }
    let Some(map) = suit_iso(board) else {
        return;
    };
    for va in vals.iter_mut() {
        average_suit_class(va, hands, &map);
    }
    average_suit_class(mass, hands, &map);
}

/// `pio_cfr` walk. Acting children share both reaches. A non-acting node
/// multiplies the opponent reach by the played strategy and sums the child
/// values. One action is a pass-through. A locked node is still updated.
fn pio_cfr_walk(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    t: u32,
    rake: Rake,
    par: bool,
    small: bool,
    iso: bool,
) -> Vec<f64> {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        return vec![0.0; g.hands[trav].len()];
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            fold_values(g, trav, reach_o, u)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => showdown_values(
            g,
            table,
            trav,
            reach_o,
            *pot - rake.taken(*pot, *invested),
            invested[trav],
        ),
        Node::Chance(ch) => {
            let w = ch.weight;
            let cards = ch.cards.clone();
            let n = g.hands[trav].len();
            let child_par = par && ch.board.len() == 3;
            let one = |(child, &c): (&mut Node, &Card)| {
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                let mut v = pio_cfr_walk(g, child, trav, &rt, &ro, t, rake, child_par, small, iso);
                for &h in &g.card_hands[trav][c as usize] {
                    v[h as usize] = 0.0;
                }
                v
            };
            let sum = if par {
                ch.children
                    .par_iter_mut()
                    .zip(cards.par_iter())
                    .map(one)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .fold(vec![0.0; n], add)
            } else {
                ch.children
                    .iter_mut()
                    .zip(cards.iter())
                    .map(one)
                    .fold(vec![0.0; n], add)
            };
            sum.into_iter().map(|x| x * w).collect()
        }
        Node::Action(a) => {
            let n_act = a.actions.len();
            if n_act <= 1 {
                if n_act == 0 {
                    return vec![0.0; g.hands[trav].len()];
                }
                return pio_cfr_walk(
                    g, &mut a.children[0], trav, reach_t, reach_o, t, rake, par, small, iso,
                );
            }
            let p = a.player;
            let n = g.hands[p].len();
            let strat = pio_cfr_played(&a.strat_sum, n_act, n, small);
            if p == trav {
                let mut vals: Vec<Vec<f64>> = a
                    .children
                    .iter_mut()
                    .map(|child| {
                        pio_cfr_walk(g, child, trav, reach_t, reach_o, t, rake, par, small, iso)
                    })
                    .collect();
                let mut mass = fold_values(g, trav, reach_o, 1.0);
                // Every child is called with the same arg2. A fold writes
                // matchup(arg4) there. An opponent decision adds each visited
                // line's matchup back, and the played weights sum to 1, so
                // the buffer is that same matchup on a check node too. The
                // add is incentive[a] * matchup, in f32, before the regret
                // update.
                if let Some(inc) = a.pio.as_ref().and_then(|p| p.incentives.as_ref()).filter(|v| v.len() == n_act) {
                    for (i, va) in vals.iter_mut().enumerate() {
                        let b = inc[i];
                        if b == 0.0 {
                            continue;
                        }
                        for h in 0..n {
                            let lane = (va[h] as f32) + b * (mass[h] as f32);
                            va[h] = f64::from(lane);
                        }
                    }
                }
                // Street 3 or 4, after the incentive add and before the regret
                // update. Each child-value row and the matchup become the
                // suit-class mean. A rainbow board has no table.
                average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut mass);
                let mut v = vec![0.0f64; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        v[h] += f64::from(strat[i * n + h]) * va[h];
                    }
                }
                let pot = a.pot as f32;
                let width = hand_width(&a.board) as usize;
                let mut old = vec![0.0f32; n_act];
                let mut av = vec![0.0f32; n_act];
                let mut rr = vec![0.0f32; n_act];
                let mut ss = vec![0.0f32; n_act];
                for h in 0..n {
                    for i in 0..n_act {
                        old[i] = a.regrets[i * n + h];
                        av[i] = vals[i][h] as f32;
                    }
                    let (c1, c2) = g.hands[p][h];
                    let newton = pio_cfr_newton_lane(width, combo_index(c1, c2));
                    pio_cfr_hand(
                        &old,
                        &av,
                        v[h] as f32,
                        t,
                        pot,
                        mass[h] as f32,
                        newton,
                        &mut rr,
                        &mut ss,
                    );
                    if small {
                        quantize_pio_cfr_small(&mut ss);
                    }
                    for i in 0..n_act {
                        a.regrets[i * n + h] = rr[i];
                        a.strat_sum[i * n + h] = ss[i];
                    }
                }
                v
            } else {
                let nt = g.hands[trav].len();
                a.children
                    .iter_mut()
                    .enumerate()
                    .map(|(i, child)| {
                        let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                        pio_cfr_walk(g, child, trav, reach_t, &r, t, rake, par, small, iso)
                    })
                    .fold(vec![0.0; nt], add)
            }
        }
    }
}

/// `0.07`, `1.07`, `1.8`, `1.44`, `0.7`, `2e-5` at `0x1403591a0`, `0x1403591f0`,
/// `0x140359194`, `0x140359198`, `0x1403592c0`, and `0x140359200`.
const ORIGINAL_PIO_WEIGHT: f32 = f32::from_bits(0x3d8f5c29);
const ORIGINAL_PIO_BOOST: f32 = f32::from_bits(0x3f88f5c3);
const ORIGINAL_PIO_STREET: f32 = f32::from_bits(0x3fe66666);
const ORIGINAL_PIO_RIVER: f32 = f32::from_bits(0x3fb851ec);
const ORIGINAL_PIO_CAP: f32 = f32::from_bits(0x3f333333);
const ORIGINAL_PIO_POS: f32 = f32::from_bits(0x37a7c5ac);
/// f64 `5e-5` at `0x1403591f8`.
const ORIGINAL_PIO_REACH: f64 = f64::from_bits(0x3f0a36e2eb1c432d);

fn original_pio_root_step(
    cards: usize,
    root: &Node,
    hands: &[Vec<(Card, Card)>; 2],
) -> f32 {
    match cards {
        5 => f32::from_bits(0x3f000000),
        4 => f32::from_bits(0x3f266666),
        3 => original_pio_flop_step(root, hands),
        // Street bytes other than 3, 4, and 5 do not take this product.
        // A hiros board is 3 to 5 cards.
        _ => f32::from_bits(0x3f800000),
    }
}

/// Flop half of the shared step setup. `0x140034550` is the max chip ratio.
/// `0x14003ee90` is the max lead-change count. `0x1400b75c0` counts the 1,326
/// lanes whose two rows are not both `+0.0`. The call is on the type-4 tree,
/// so those rows are the two starting ranges. A combo missing from both hand
/// lists is treated as `+0`. A combo that uses a board card is not in the list.
fn original_pio_flop_step(root: &Node, hands: &[Vec<(Card, Card)>; 2]) -> f32 {
    let ratio = original_pio_chip_ratio(root);
    let mult = if ratio < f32::from_bits(0x3f051eb8) {
        f32::from_bits(0x3fc00000)
    } else {
        f32::from_bits(0x3f800000)
    };
    mult * original_pio_flop_poly(original_pio_range_lanes(hands), original_pio_leads(root))
}

fn original_pio_flop_poly(lanes: i32, leads: i32) -> f32 {
    let x = lanes as f32;
    if leads > 1 {
        let capped = (x * f32::from_bits(0x3ada740e)).min(f32::from_bits(0x3f800000));
        let inner = f32::from_bits(0x3f4ccccd) + f32::from_bits(0x3e4ccccd) * capped;
        inner * f32::from_bits(0x3f59999a)
    } else {
        let capped = (x * f32::from_bits(0x3b23d70a)).min(1.0);
        let wide = f64::from_bits(0x3fc999999999999a) * f64::from(capped)
            + f64::from_bits(0x3fe99999a0000000);
        wide as f32
    }
}

/// Lanes of the two range rows that are not both `+0.0`.
fn original_pio_range_lanes(hands: &[Vec<(Card, Card)>; 2]) -> i32 {
    let mut seen = [false; 1326];
    let mut n = 0i32;
    for side in hands {
        for &(a, b) in side {
            let i = combo_index(a, b);
            if !seen[i] {
                seen[i] = true;
                n += 1;
            }
        }
    }
    n
}

fn original_pio_shorts(node: &Node) -> [u16; 2] {
    let invested = match node {
        Node::Action(a) => a.invested,
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => *invested,
        // A chance node after a check or a call has equal shorts. The lead
        // predicate only cares whether the two shorts differ, so a tie here
        // matches that node.
        Node::Chance(_) => [0.0, 0.0],
    };
    [invested[0].round() as u16, invested[1].round() as u16]
}

/// True when the child's chip-short order is the reverse of the parent's,
/// or the parent is tied and the child is not.
fn original_pio_lead_flip(parent: [u16; 2], child: [u16; 2]) -> bool {
    let p = i32::from(parent[0]) - i32::from(parent[1]);
    let c = i32::from(child[0]) - i32::from(child[1]);
    if p == 0 {
        c != 0
    } else if p > 0 {
        c < 0
    } else {
        c > 0
    }
}

/// `0x14003ee90`: how many children reverse the chip-short lead, then the
/// max of that count over the tree. Chance and the type-4 root follow child 0.
fn original_pio_leads(node: &Node) -> i32 {
    match node {
        Node::Fold { .. } | Node::Showdown { .. } => 0,
        Node::Chance(c) => c.children.first().map(original_pio_leads).unwrap_or(0),
        Node::Action(a) => {
            let parent = original_pio_shorts(node);
            let mut n = 0i32;
            for child in &a.children {
                if original_pio_lead_flip(parent, original_pio_shorts(child)) {
                    n += 1;
                }
            }
            a.children
                .iter()
                .map(original_pio_leads)
                .fold(n, i32::max)
        }
    }
}

/// `0x140034550`. Terminals are 0. Chance follows child 0. A decision is the
/// max of its children and `(child0's acting short - the other parent's short)
/// / (pot + 2 * min(parent shorts))`. The shorts are this tree's invested chips.
fn original_pio_chip_ratio(node: &Node) -> f32 {
    match node {
        Node::Fold { .. } | Node::Showdown { .. } => 0.0,
        Node::Chance(c) => c
            .children
            .first()
            .map(original_pio_chip_ratio)
            .unwrap_or(0.0),
        Node::Action(a) => {
            let nested = a
                .children
                .iter()
                .map(original_pio_chip_ratio)
                .fold(0.0f32, f32::max);
            let Some(child) = a.children.first() else {
                return nested;
            };
            let parent = original_pio_shorts(node);
            let child_s = original_pio_shorts(child);
            let actor = a.player;
            let diff = f32::from(child_s[actor]) - f32::from(parent[1 - actor]);
            let den = a.pot as f32 + 2.0 * f32::from(parent[0].min(parent[1]));
            nested.max(diff / den)
        }
    }
}

fn original_pio_scale(step: f32, cards: usize, den: f32) -> f32 {
    if !(den > 0.0) {
        return 0.0;
    }
    let factor = if cards == 5 {
        ORIGINAL_PIO_RIVER
    } else {
        ORIGINAL_PIO_STREET
    };
    step * ORIGINAL_PIO_BOOST * factor / den
}

fn original_pio_den(pot: f64, child: &Node) -> f32 {
    let invested = match child {
        Node::Action(a) => a.invested,
        Node::Fold { invested, .. } => *invested,
        Node::Showdown { invested, .. } => *invested,
        Node::Chance(_) => [0.0, 0.0],
    };
    (pot + invested[0].max(invested[1])) as f32
}

/// Round-to-nearest-even f32 → binary16. `vcvtps2ph` with immediate 0 uses
/// MXCSR, which a fresh image leaves at round-nearest-even.
fn f32_to_f16_bits(value: f32) -> u16 {
    let x = value.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let mant = x & 0x007f_ffff;
    let exp = (x >> 23) & 0xff;
    if exp == 0xff {
        if mant == 0 {
            return sign | 0x7c00;
        }
        return sign | 0x7e00 | ((mant >> 13) as u16 & 0x01ff);
    }
    let unbiased = exp as i32 - 127;
    if unbiased > 15 {
        return sign | 0x7c00;
    }
    if unbiased < -14 {
        if unbiased < -25 {
            return sign;
        }
        let shift = (-14 - unbiased) as u32;
        let full = mant | 0x0080_0000;
        let shifted = full >> (shift + 13);
        let round_bit = (full >> (shift + 12)) & 1;
        let sticky = full & ((1 << (shift + 12)) - 1);
        let mut keep = shifted;
        if round_bit == 1 && (sticky != 0 || (keep & 1) == 1) {
            keep += 1;
        }
        return sign | (keep as u16);
    }
    let mut half_exp = (unbiased + 15) as u32;
    let mut keep = mant >> 13;
    let remainder = mant & 0x1fff;
    if remainder > 0x1000 || (remainder == 0x1000 && (keep & 1) == 1) {
        keep += 1;
        if keep == 0x400 {
            keep = 0;
            half_exp += 1;
            if half_exp > 30 {
                return sign | 0x7c00;
            }
        }
    }
    sign | ((half_exp as u16) << 10) | (keep as u16)
}

fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h as u32) & 0x8000) << 16;
    let exp = ((h >> 10) & 0x1f) as u32;
    let mant = (h & 0x03ff) as u32;
    let bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = mant;
            let mut e = 127 - 14;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x3ff;
            sign | (e << 23) | (m << 13)
        }
    } else if exp == 31 {
        sign | 0x7f80_0000 | (mant << 13)
    } else {
        sign | ((exp + (127 - 15)) << 23) | (mant << 13)
    };
    f32::from_bits(bits)
}

/// `0x140359290` is 65536, `0x140359294` is 0.5, `0x140359298` is the bias,
/// `0x14035929c` is `2^-16`, and `0x1403592a0` is the inverse bias.
const ORIGINAL_PIO_F16_SCALE: f32 = f32::from_bits(0x4780_0000);
const ORIGINAL_PIO_F16_HALF: f32 = f32::from_bits(0x3f00_0000);
const ORIGINAL_PIO_F16_BIAS: f32 = f32::from_bits(0xc780_0001);
const ORIGINAL_PIO_F16_INV: f32 = f32::from_bits(0x3780_0000);
const ORIGINAL_PIO_F16_UNDO: f32 = f32::from_bits(0x3f80_0001);

/// One stored front probability under `small_strats on` for `original_pio`.
/// Values above 0.5 are biased negative before the float16 store so the
/// expand lands back near the same probability.
fn original_pio_f16(s: f32) -> f32 {
    if !s.is_finite() {
        return s;
    }
    let encoded = if s > ORIGINAL_PIO_F16_HALF {
        s * ORIGINAL_PIO_F16_SCALE + ORIGINAL_PIO_F16_BIAS
    } else {
        s * ORIGINAL_PIO_F16_SCALE
    };
    let h = f16_to_f32(f32_to_f16_bits(encoded));
    if h < 0.0 {
        h * ORIGINAL_PIO_F16_INV + ORIGINAL_PIO_F16_UNDO
    } else {
        h * ORIGINAL_PIO_F16_INV
    }
}

/// Flag-0 `set_strategy` (`0x140139180` with bits 15, 30, and 31 clear).
///
/// Rows `0 .. n-2` stay the source floats. The last action is `1 - sum`
/// with no floor. `small` is bit `0x2000`: those fronts take `0x140131370`
/// and the last action is `max(0, 1 - sum)`. Fewer than two actions stores
/// nothing.
pub fn original_pio_set_strategy_hand(row: &mut [f32], small: bool) {
    if row.len() < 2 {
        return;
    }
    if small {
        quantize_original_pio_small(row);
        return;
    }
    let front = row.len() - 1;
    let sum: f32 = row[..front].iter().sum();
    row[front] = 1.0 - sum;
}

/// Pack the first `n - 1` actions and rebuild the last as `max(0, 1 - sum)`.
fn quantize_original_pio_small(row: &mut [f32]) {
    let n = row.len();
    if n < 2 {
        return;
    }
    let front = n - 1;
    let mut sum = 0.0f32;
    for x in &mut row[..front] {
        let y = original_pio_f16(*x);
        *x = y;
        sum += y;
    }
    let rem = 1.0 - sum;
    row[front] = if rem > 0.0 { rem } else { 0.0 };
}

fn original_pio_init(node: &mut Node, hands: &[Vec<(Card, Card)>; 2], small: bool) {
    match node {
        Node::Action(a) => {
            let n_act = a.actions.len();
            if n_act >= 2 && a.strat_sum.iter().all(|&s| s == 0.0) {
                original_pio_equal_action(a, hands, small);
            }
            for child in &mut a.children {
                original_pio_init(child, hands, small);
            }
        }
        Node::Chance(ch) => {
            for child in &mut ch.children {
                original_pio_init(child, hands, small);
            }
        }
        _ => {}
    }
}

/// Played rows. The first `n_act - 1` entries are the stored planes. The last
/// action is `1 - sum`. The acting update floors that remainder at 0. The
/// non-acting split does not.
fn original_pio_probs(stored: &[f32], n_act: usize, n: usize, floor_last: bool) -> Vec<f32> {
    let mut s = vec![0.0f32; n_act * n];
    if n_act == 0 || n == 0 {
        return s;
    }
    let front = n_act - 1;
    s[..front * n].copy_from_slice(&stored[..front * n]);
    for h in 0..n {
        let mut sum = 0.0f32;
        for a in 0..front {
            sum += s[a * n + h];
        }
        let rem = 1.0 - sum;
        s[front * n + h] = if floor_last { rem.max(0.0) } else { rem };
    }
    s
}

/// `vrcpps` lanes of `weight = p / (p + 0.07)` in `0x14008f4e0`.
///
/// Width above 7 takes `vrcpps` on lanes `0 .. width & !7` (`0x140092c4d`).
/// A remainder above 3 takes exact `vdivps` on action 0 (`0x140092ddc`) and
/// the same `vrcpps` step on every later action (`0x140093233`, `0x140093660`).
/// The scalar tail is `vdivss`. Width 1326 leaves 1324 and 1325 on `vdivss`,
/// and leaves 1320..1323 exact only for action 0. Width 1081 leaves 1080.
fn original_pio_weight_newton(width: usize, lane: usize, action: usize) -> bool {
    if width <= 7 || lane >= width {
        return false;
    }
    let ymm = width & !7;
    if lane < ymm {
        return true;
    }
    let rem = width - ymm;
    rem > 3 && lane < ymm + 4 && action != 0
}

/// `vrcpps` lanes of `alpha`'s reach reciprocal. Groups of 4 (`0x1400942f7`)
/// cover lanes `0 .. width & !3` when the width is above 3. The tail is
/// `vdivss` (`0x140096878`).
fn original_pio_alpha_newton(width: usize, lane: usize) -> bool {
    if width <= 3 || lane >= width {
        return false;
    }
    lane < (width & !3)
}

/// `vrcpps` lanes of `pos / sum_pos`. Same split as the last action's weight:
/// ymm below `width & !7` (`0x1400945c3`), then four `vrcpps` lanes when the
/// remainder is above 3 (`0x1400946d5`). The scalar tail is `vdivss`.
fn original_pio_target_newton(width: usize, lane: usize) -> bool {
    if width <= 7 || lane >= width {
        return false;
    }
    let ymm = width & !7;
    if lane < ymm {
        return true;
    }
    let rem = width - ymm;
    rem > 3 && lane < ymm + 4
}

/// Unfused `vrcpps` step `r + r - r * (x * r)`, or exact `1/x` on a `vdivss` lane.
fn original_pio_recip(x: f32, newton: bool) -> f32 {
    if !newton {
        return 1.0 / x;
    }
    let r = rcp_raw(x);
    (r + r) - r * (x * r)
}

/// One hand of the `original_pio` blend. `old` is the stored rows, and only
/// the first `n - 1` of them are read. The last action played this hand is
/// `max(1 - sum, 0)`. `weight = p / (p + 0.07)`. A vector lane multiplies `p`
/// by one Newton step on `p + 0.07`. `alpha` is 0 when `reach` is not greater
/// than f64 `5e-5`, and otherwise `min(0.7, (scale * acc) / reach)`, with that
/// reciprocal a Newton step on the 4-wide body. The stored fronts become
/// `old * (1 - alpha) + alpha * target`, with `target = pos / sum_pos` when
/// `sum_pos > 2e-5` and 0 otherwise. The last slot is the residual
/// `max(1 - sum of those fronts, 0)`. `width` and `lane` are the strategy
/// stride and the combo index.
fn original_pio_hand(
    old: &[f32],
    action_values: &[f32],
    reach: f32,
    scale: f32,
    width: usize,
    lane: usize,
    strat: &mut [f32],
) {
    let n = old.len();
    if n == 0 {
        return;
    }
    let front = n - 1;
    let mut sum_front = 0.0f32;
    for i in 0..front {
        sum_front += old[i];
    }
    let mut p = vec![0.0f32; n];
    p[..front].copy_from_slice(&old[..front]);
    p[front] = (1.0 - sum_front).max(0.0);
    let mut ev = 0.0f32;
    let mut weight = vec![0.0f32; n];
    for i in 0..n {
        let x = p[i] + ORIGINAL_PIO_WEIGHT;
        weight[i] = if original_pio_weight_newton(width, lane, i) {
            p[i] * original_pio_recip(x, true)
        } else {
            p[i] / x
        };
        ev += p[i] * action_values[i];
    }
    let mut sum_pos = 0.0f32;
    let mut acc = 0.0f32;
    let mut pos = vec![0.0f32; n];
    for i in 0..n {
        let d = action_values[i] - ev;
        pos[i] = d.max(0.0);
        sum_pos += pos[i];
        acc += d.abs() * weight[i];
    }
    let alpha_newton = original_pio_alpha_newton(width, lane);
    let alpha = if f64::from(reach) > ORIGINAL_PIO_REACH {
        let prod = scale * acc;
        let raw = if alpha_newton {
            prod * original_pio_recip(reach, true)
        } else {
            prod / reach
        };
        if raw < ORIGINAL_PIO_CAP {
            raw
        } else {
            ORIGINAL_PIO_CAP
        }
    } else {
        0.0
    };
    if sum_pos > ORIGINAL_PIO_POS {
        let target_newton = original_pio_target_newton(width, lane);
        let inv = if target_newton {
            original_pio_recip(sum_pos, true)
        } else {
            0.0
        };
        let keep = 1.0 - alpha;
        for i in 0..front {
            let target = if target_newton {
                pos[i] * inv
            } else {
                pos[i] / sum_pos
            };
            strat[i] = old[i] * keep + alpha * target;
        }
    } else {
        let keep = 1.0 - alpha;
        for i in 0..front {
            strat[i] = old[i] * keep;
        }
    }
    let mut stored = 0.0f32;
    for i in 0..front {
        stored += strat[i];
    }
    strat[front] = (1.0 - stored).max(0.0);
}

fn original_pio_walk(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    step: f32,
    rake: Rake,
    par: bool,
    small: bool,
    iso: bool,
) -> Vec<f64> {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        return vec![0.0; g.hands[trav].len()];
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            fold_values(g, trav, reach_o, u)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => showdown_values(
            g,
            table,
            trav,
            reach_o,
            *pot - rake.taken(*pot, *invested),
            invested[trav],
        ),
        Node::Chance(ch) => {
            let w = ch.weight;
            let cards = ch.cards.clone();
            let n = g.hands[trav].len();
            let child_par = par && ch.board.len() == 3;
            let one = |(child, &c): (&mut Node, &Card)| {
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                let mut v =
                    original_pio_walk(g, child, trav, &rt, &ro, step, rake, child_par, small, iso);
                for &h in &g.card_hands[trav][c as usize] {
                    v[h as usize] = 0.0;
                }
                v
            };
            let sum = if par {
                ch.children
                    .par_iter_mut()
                    .zip(cards.par_iter())
                    .map(one)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .fold(vec![0.0; n], add)
            } else {
                ch.children
                    .iter_mut()
                    .zip(cards.iter())
                    .map(one)
                    .fold(vec![0.0; n], add)
            };
            sum.into_iter().map(|x| x * w).collect()
        }
        Node::Action(a) => {
            let n_act = a.actions.len();
            if n_act <= 1 {
                if n_act == 0 {
                    return vec![0.0; g.hands[trav].len()];
                }
                return original_pio_walk(
                    g, &mut a.children[0], trav, reach_t, reach_o, step, rake, par, small, iso,
                );
            }
            let p = a.player;
            let n = g.hands[p].len();
            if p == trav {
                let strat = original_pio_probs(&a.strat_sum, n_act, n, true);
                let mut vals: Vec<Vec<f64>> = a
                    .children
                    .iter_mut()
                    .map(|child| {
                        original_pio_walk(
                            g, child, trav, reach_t, reach_o, step, rake, par, small, iso,
                        )
                    })
                    .collect();
                let mut mass = fold_values(g, trav, reach_o, 1.0);
                // Same buffer as `pio_cfr`: a check child leaves the sum of
                // the line matchups, and the played weights sum to 1, so
                // that sum is matchup(arg4). The add runs before the blend.
                if let Some(inc) = a.pio.as_ref().and_then(|p| p.incentives.as_ref()).filter(|v| v.len() == n_act) {
                    for (i, va) in vals.iter_mut().enumerate() {
                        let b = inc[i];
                        if b == 0.0 {
                            continue;
                        }
                        for h in 0..n {
                            let lane = (va[h] as f32) + b * (mass[h] as f32);
                            va[h] = f64::from(lane);
                        }
                    }
                }
                average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut mass);
                let mut v = vec![0.0f64; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        v[h] += f64::from(strat[i * n + h]) * va[h];
                    }
                }
                let den = original_pio_den(a.pot, &a.children[0]);
                let scale = original_pio_scale(step, a.board.len(), den);
                let width = hand_width(&a.board) as usize;
                let mut old = vec![0.0f32; n_act];
                let mut av = vec![0.0f32; n_act];
                let mut ss = vec![0.0f32; n_act];
                for h in 0..n {
                    for i in 0..n_act {
                        old[i] = a.strat_sum[i * n + h];
                        av[i] = vals[i][h] as f32;
                    }
                    let (c1, c2) = g.hands[p][h];
                    original_pio_hand(
                        &old,
                        &av,
                        mass[h] as f32,
                        scale,
                        width,
                        combo_index(c1, c2),
                        &mut ss,
                    );
                    if small {
                        quantize_original_pio_small(&mut ss);
                    }
                    for i in 0..n_act {
                        a.strat_sum[i * n + h] = ss[i];
                    }
                }
                v
            } else {
                let strat = original_pio_probs(&a.strat_sum, n_act, n, false);
                let nt = g.hands[trav].len();
                a.children
                    .iter_mut()
                    .enumerate()
                    .map(|(i, child)| {
                        let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                        original_pio_walk(g, child, trav, reach_t, &r, step, rake, par, small, iso)
                    })
                    .fold(vec![0.0; nt], add)
            }
        }
    }
}

/// `par`: split work across threads at chance nodes: the turn deal and the river deals right
/// below it (rayon's work stealing balances the nested split). Below that, runs sequentially.
fn cfr(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    d: Discount,
    rake: Rake,
    par: bool,
) -> Vec<f64> {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        return vec![0.0; g.hands[trav].len()];
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            fold_values(g, trav, reach_o, u)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => showdown_values(
            g,
            table,
            trav,
            reach_o,
            *pot - rake.taken(*pot, *invested),
            invested[trav],
        ),
        Node::Chance(ch) => {
            let w = ch.weight;
            let cards = ch.cards.clone();
            let n = g.hands[trav].len();
            let child_par = par && ch.board.len() == 3;
            let one = |(child, &c): (&mut Node, &Card)| {
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                let mut v = cfr(g, child, trav, &rt, &ro, d, rake, child_par);
                for &h in &g.card_hands[trav][c as usize] {
                    v[h as usize] = 0.0;
                }
                v
            };
            if !ch.mirrors.is_empty() {
                let rows: Vec<Vec<f64>> = ch.children.par_iter_mut().zip(cards.par_iter()).map(&one).collect();
                return chance_rows_sum(g, trav, ch, &rows, n).into_iter().map(|x| x * w).collect();
            }
            let sum = if par {
                ch.children
                    .par_iter_mut()
                    .zip(cards.par_iter())
                    .map(one)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .fold(vec![0.0; n], add)
            } else {
                ch.children
                    .iter_mut()
                    .zip(cards.iter())
                    .map(one)
                    .fold(vec![0.0; n], add)
            };
            sum.into_iter().map(|x| x * w).collect()
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let strat = regret_match(&a.regrets, n_act, n);
            if p == trav {
                let vals: Vec<Vec<f64>> = a
                    .children
                    .iter_mut()
                    .enumerate()
                    .map(|(i, child)| {
                        let r: Vec<f32> = (0..n).map(|h| reach_t[h] * strat[i * n + h]).collect();
                        cfr(g, child, trav, &r, reach_o, d, rake, par)
                    })
                    .collect();
                let mut v = vec![0.0f64; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        v[h] += strat[i * n + h] as f64 * va[h];
                    }
                }
                // A locked node keeps the regret-match it had. Children still see that
                // strategy, and the opponent's reach still flows through it.
                if !a.locked {
                    for (i, va) in vals.iter().enumerate() {
                        for h in 0..n {
                            let r = &mut a.regrets[i * n + h];
                            *r *= if *r > 0.0 { d.pos } else { d.neg };
                            *r += (va[h] - v[h]) as f32;
                            let s = &mut a.strat_sum[i * n + h];
                            *s = *s * d.strat + reach_t[h] * strat[i * n + h];
                        }
                    }
                }
                v
            } else {
                let nt = g.hands[trav].len();
                a.children
                    .iter_mut()
                    .enumerate()
                    .map(|(i, child)| {
                        let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                        cfr(g, child, trav, reach_t, &r, d, rake, par)
                    })
                    .fold(vec![0.0; nt], add)
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Average,
    /// Max at every node of the traverser. `exploitability` uses this.
    /// The results walk's second buffer is `both_values`: the same max, except
    /// a locked node follows the average strategy.
    BestResponse,
}

/// Values of player `trav` against the opponent's average strategy.
///
/// At `trav`'s own nodes, `Average` follows the average strategy and
/// `BestResponse` takes the best action. `par` fans chance nodes. `fan` fans
/// action children; `ev` leaves it off so those sums stay in the serial order.
fn values(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    mode: Mode,
    rake: Rake,
    par: bool,
    fan: bool,
) -> Vec<f64> {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        return vec![0.0; g.hands[trav].len()];
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            fold_values(g, trav, reach_o, u)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => showdown_values(
            g,
            table,
            trav,
            reach_o,
            *pot - rake.taken(*pot, *invested),
            invested[trav],
        ),
        Node::Chance(ch) => {
            let n = g.hands[trav].len();
            let child_par = par && ch.board.len() == 3;
            let one = |(child, &c): (&Node, &Card)| {
                let mut ro = reach_o.to_vec();
                for &h in &g.card_hands[1 - trav][c as usize] {
                    ro[h as usize] = 0.0;
                }
                let mut v = values(g, child, trav, &ro, mode, rake, child_par, fan);
                for &h in &g.card_hands[trav][c as usize] {
                    v[h as usize] = 0.0;
                }
                v
            };
            if !ch.mirrors.is_empty() {
                let rows: Vec<Vec<f64>> = ch.children.par_iter().zip(ch.cards.par_iter()).map(&one).collect();
                return chance_rows_sum(g, trav, ch, &rows, n).into_iter().map(|x| x * ch.weight).collect();
            }
            let sum = if par {
                ch.children
                    .par_iter()
                    .zip(ch.cards.par_iter())
                    .map(one)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .fold(vec![0.0; n], add)
            } else {
                ch.children
                    .iter()
                    .zip(ch.cards.iter())
                    .map(one)
                    .fold(vec![0.0; n], add)
            };
            sum.into_iter().map(|x| x * ch.weight).collect()
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let avg = average(&a.strat_sum, n_act, n);
            let split = fan && a.children.len() > 1;
            if p == trav {
                let vals: Vec<Vec<f64>> = if split {
                    a.children
                        .par_iter()
                        .map(|c| values(g, c, trav, reach_o, mode, rake, par, fan))
                        .collect()
                } else {
                    a.children
                        .iter()
                        .map(|c| values(g, c, trav, reach_o, mode, rake, par, fan))
                        .collect()
                };
                // Collecting in child order keeps the mix in the serial order.
                let mix = mode == Mode::Average;
                let mut v = vec![if mix { 0.0 } else { f64::NEG_INFINITY }; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        if mix {
                            v[h] += avg[i * n + h] as f64 * va[h];
                        } else {
                            v[h] = v[h].max(va[h]);
                        }
                    }
                }
                v
            } else {
                let nt = g.hands[trav].len();
                let parts: Vec<Vec<f64>> = if split {
                    a.children
                        .par_iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let r: Vec<f32> =
                                (0..n).map(|h| reach_o[h] * avg[i * n + h]).collect();
                            values(g, c, trav, &r, mode, rake, par, fan)
                        })
                        .collect()
                } else {
                    a.children
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let r: Vec<f32> =
                                (0..n).map(|h| reach_o[h] * avg[i * n + h]).collect();
                            values(g, c, trav, &r, mode, rake, par, fan)
                        })
                        .collect()
                };
                parts.into_iter().fold(vec![0.0; nt], add)
            }
        }
    }
}

/// Average EV and lock-aware MES of `trav` in one traversal.
///
/// The average component matches `values` in `Mode::Average`. MES takes the
/// max at an unlocked node of `trav` and the average strategy at a locked one.
/// `par` fans chance nodes the same way, and action children when it is set.
fn both_values(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    rake: Rake,
    par: bool,
) -> (Vec<f64>, Vec<f64>) {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        let z = vec![0.0; g.hands[trav].len()];
        return (z.clone(), z);
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            let v = fold_values(g, trav, reach_o, u);
            (v.clone(), v)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            let v = showdown_values(
                g,
                table,
                trav,
                reach_o,
                *pot - rake.taken(*pot, *invested),
                invested[trav],
            );
            (v.clone(), v)
        }
        Node::Chance(ch) => {
            let n = g.hands[trav].len();
            let child_par = par && ch.board.len() == 3;
            let one = |(child, &c): (&Node, &Card)| {
                let mut ro = reach_o.to_vec();
                for &h in &g.card_hands[1 - trav][c as usize] {
                    ro[h as usize] = 0.0;
                }
                let (mut ev, mut mes) = both_values(g, child, trav, &ro, rake, child_par);
                for &h in &g.card_hands[trav][c as usize] {
                    ev[h as usize] = 0.0;
                    mes[h as usize] = 0.0;
                }
                (ev, mes)
            };
            if !ch.mirrors.is_empty() {
                let (evs, mess): (Vec<Vec<f64>>, Vec<Vec<f64>>) =
                    ch.children.par_iter().zip(ch.cards.par_iter()).map(&one).unzip();
                let ev = chance_rows_sum(g, trav, ch, &evs, n);
                let mes = chance_rows_sum(g, trav, ch, &mess, n);
                return (
                    ev.into_iter().map(|x| x * ch.weight).collect(),
                    mes.into_iter().map(|x| x * ch.weight).collect(),
                );
            }
            let (ev, mes) = if par {
                ch.children
                    .par_iter()
                    .zip(ch.cards.par_iter())
                    .map(one)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .fold((vec![0.0; n], vec![0.0; n]), |acc, (e, m)| (add(acc.0, e), add(acc.1, m)))
            } else {
                ch.children.iter().zip(ch.cards.iter()).map(one).fold(
                    (vec![0.0; n], vec![0.0; n]),
                    |acc, (e, m)| (add(acc.0, e), add(acc.1, m)),
                )
            };
            (
                ev.into_iter().map(|x| x * ch.weight).collect(),
                mes.into_iter().map(|x| x * ch.weight).collect(),
            )
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let avg = average(&a.strat_sum, n_act, n);
            let split = par && a.children.len() > 1;
            if p == trav {
                let parts: Vec<(Vec<f64>, Vec<f64>)> = if split {
                    a.children
                        .par_iter()
                        .map(|c| both_values(g, c, trav, reach_o, rake, par))
                        .collect()
                } else {
                    a.children
                        .iter()
                        .map(|c| both_values(g, c, trav, reach_o, rake, par))
                        .collect()
                };
                let mut ev = vec![0.0; n];
                let mut mes = vec![if a.locked { 0.0 } else { f64::NEG_INFINITY }; n];
                for (i, (ce, cm)) in parts.iter().enumerate() {
                    for h in 0..n {
                        let s = avg[i * n + h] as f64;
                        ev[h] += s * ce[h];
                        if a.locked {
                            mes[h] += s * cm[h];
                        } else {
                            mes[h] = mes[h].max(cm[h]);
                        }
                    }
                }
                (ev, mes)
            } else {
                let nt = g.hands[trav].len();
                let parts: Vec<(Vec<f64>, Vec<f64>)> = if split {
                    a.children
                        .par_iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let r: Vec<f32> =
                                (0..n).map(|h| reach_o[h] * avg[i * n + h]).collect();
                            both_values(g, c, trav, &r, rake, par)
                        })
                        .collect()
                } else {
                    a.children
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let r: Vec<f32> =
                                (0..n).map(|h| reach_o[h] * avg[i * n + h]).collect();
                            both_values(g, c, trav, &r, rake, par)
                        })
                        .collect()
                };
                let mut ev = vec![0.0; nt];
                let mut mes = vec![0.0; nt];
                for (ce, cm) in parts {
                    for h in 0..nt {
                        ev[h] += ce[h];
                        mes[h] += cm[h];
                    }
                }
                (ev, mes)
            }
        }
    }
}

fn install_mes(g: &Tables, node: &mut Node, player: usize, reach_o: &[f32], rake: Rake) {
    match node {
        Node::Action(a) => {
            if a.player == player {
                let n_act = a.actions.len();
                let n = g.hands[player].len();
                if n_act > 0 && n > 0 && a.children.len() == n_act {
                    let vals: Vec<Vec<f64>> = a
                        .children
                        .iter()
                        .map(|c| values(g, c, player, reach_o, Mode::BestResponse, rake, false, false))
                        .collect();
                    let mut choice = vec![0usize; n];
                    let mut best = vec![f64::NEG_INFINITY; n];
                    for (i, va) in vals.iter().enumerate() {
                        for h in 0..n {
                            if va[h] > best[h] {
                                best[h] = va[h];
                                choice[h] = i;
                            }
                        }
                    }
                    for x in &mut a.strat_sum {
                        *x = 0.0;
                    }
                    for h in 0..n {
                        a.strat_sum[choice[h] * n + h] = 1.0;
                    }
                }
                for child in &mut a.children {
                    install_mes(g, child, player, reach_o, rake);
                }
            } else {
                let n_act = a.actions.len();
                let n = g.hands[a.player].len();
                let avg = average(&a.strat_sum, n_act, n);
                for (i, child) in a.children.iter_mut().enumerate() {
                    let r: Vec<f32> = (0..n)
                        .map(|h| reach_o.get(h).copied().unwrap_or(0.0) * avg[i * n + h])
                        .collect();
                    install_mes(g, child, player, &r, rake);
                }
            }
        }
        Node::Chance(c) => {
            let c = &mut **c;
            for (child, &card) in c.children.iter_mut().zip(c.cards.iter()) {
                let mut ro = reach_o.to_vec();
                for &h in &g.card_hands[1 - player][card as usize] {
                    ro[h as usize] = 0.0;
                }
                install_mes(g, child, player, &ro, rake);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

fn add(mut a: Vec<f64>, b: Vec<f64>) -> Vec<f64> {
    for (x, y) in a.iter_mut().zip(b) {
        *x += y;
    }
    a
}

fn deal(g: &Tables, trav: usize, c: Card, rt: &[f32], ro: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut rt = rt.to_vec();
    let mut ro = ro.to_vec();
    for &h in &g.card_hands[trav][c as usize] {
        rt[h as usize] = 0.0;
    }
    for &h in &g.card_hands[1 - trav][c as usize] {
        ro[h as usize] = 0.0;
    }
    (rt, ro)
}

/// `u` times the opponent reach that doesn't share a card with each of our hands.
fn fold_values(g: &Tables, trav: usize, reach_o: &[f32], u: f64) -> Vec<f64> {
    let opp = 1 - trav;
    let mut per_card = [0.0f64; NUM_CARDS];
    let mut total = 0.0f64;
    for (j, &(a, b)) in g.hands[opp].iter().enumerate() {
        // Skipping zero reach is exact: the sums start at +0 and only add non-negative values.
        if reach_o[j] == 0.0 {
            continue;
        }
        let r = reach_o[j] as f64;
        total += r;
        per_card[a as usize] += r;
        per_card[b as usize] += r;
    }
    g.hands[trav]
        .iter()
        .enumerate()
        .map(|(i, &(a, b))| {
            let s = g.same[trav][i];
            let back = if s >= 0 {
                reach_o[s as usize] as f64
            } else {
                0.0
            };
            u * (total - per_card[a as usize] - per_card[b as usize] + back)
        })
        .collect()
}

/// Showdown with equal investments: win = pot + invested, lose = -invested, tie = pot / 2.
///
/// One sweep over both strength-sorted lists. For each group of our hands with equal strength:
/// `below` = compatible opponent reach strictly weaker, `upto` = weaker or equal. Card removal
/// via per-card sums; the opponent's copy of our exact combo is added back where subtracted twice.
fn showdown_values(
    g: &Tables,
    t: &Showdown,
    trav: usize,
    reach_o: &[f32],
    pot: f64,
    invested: f64,
) -> Vec<f64> {
    let opp = 1 - trav;
    let n = g.hands[trav].len();
    let (st, so) = (&t.strength[trav], &t.strength[opp]);
    let (ord_t, ord_o) = (&t.order[trav], &t.order[opp]);
    let (ht, ho) = (&g.hands[trav], &g.hands[opp]);
    let same = &g.same[trav];
    let mut v = vec![0.0f64; n];
    let mut below = vec![0.0f64; n];
    let mut cum = 0.0f64;
    let mut card = [0.0f64; NUM_CARDS];
    let mut j = 0;
    let mut i = 0;
    while i < ord_t.len() {
        let s = st[ord_t[i] as usize];
        let mut k = i;
        while k < ord_t.len() && st[ord_t[k] as usize] == s {
            k += 1;
        }
        while j < ord_o.len() && so[ord_o[j] as usize] < s {
            let o = ord_o[j] as usize;
            let r = reach_o[o] as f64;
            j += 1;
            // Exact: adding +0 to these non-negative sums changes nothing.
            if r == 0.0 {
                continue;
            }
            let (a, b) = ho[o];
            cum += r;
            card[a as usize] += r;
            card[b as usize] += r;
        }
        for &h in &ord_t[i..k] {
            let (a, b) = ht[h as usize];
            below[h as usize] = cum - card[a as usize] - card[b as usize];
        }
        while j < ord_o.len() && so[ord_o[j] as usize] == s {
            let o = ord_o[j] as usize;
            let r = reach_o[o] as f64;
            j += 1;
            // Exact: adding +0 to these non-negative sums changes nothing.
            if r == 0.0 {
                continue;
            }
            let (a, b) = ho[o];
            cum += r;
            card[a as usize] += r;
            card[b as usize] += r;
        }
        for &h in &ord_t[i..k] {
            let (a, b) = ht[h as usize];
            let sm = same[h as usize];
            let back = if sm >= 0 && so[sm as usize] == s {
                reach_o[sm as usize] as f64
            } else {
                0.0
            };
            // `v` temporarily holds `upto`.
            v[h as usize] = cum - card[a as usize] - card[b as usize] + back;
        }
        i = k;
    }
    // Finish the sweep so `cum`/`card` hold every opponent hand that misses the board.
    while j < ord_o.len() {
        let o = ord_o[j] as usize;
        let r = reach_o[o] as f64;
        let (a, b) = ho[o];
        cum += r;
        card[a as usize] += r;
        card[b as usize] += r;
        j += 1;
    }
    for &h in ord_t {
        let h = h as usize;
        let (a, b) = ht[h];
        let sm = same[h];
        let back = if sm >= 0 && so[sm as usize] != 0 {
            reach_o[sm as usize] as f64
        } else {
            0.0
        };
        let compat = cum - card[a as usize] - card[b as usize] + back;
        let (win, upto) = (below[h], v[h]);
        let lose = compat - upto;
        let tie = upto - win;
        v[h] = (pot + invested) * win - invested * lose + pot / 2.0 * tie;
    }
    v
}

fn node_steps<'a>(node: &'a Node, steps: &[usize]) -> &'a Node {
    let mut n = node;
    for &i in steps {
        n = match n {
            Node::Action(a) => &a.children[i],
            Node::Chance(c) => &c.children[i],
            Node::Fold { .. } | Node::Showdown { .. } => {
                panic!("partial solve stepped through a terminal")
            }
        };
    }
    n
}

fn node_steps_mut<'a>(node: &'a mut Node, steps: &[usize]) -> &'a mut Node {
    let mut n = node;
    for &i in steps {
        n = match n {
            Node::Action(a) => &mut a.children[i],
            Node::Chance(c) => &mut c.children[i],
            Node::Fold { .. } | Node::Showdown { .. } => {
                panic!("partial solve stepped through a terminal")
            }
        };
    }
    n
}

/// `v4_small` walk. Sequential. The acting player passes reach through unchanged
/// and mixes children with the strategy from before the update. The other player
/// scales the opponent reach by the current strategy. A chance node sums the
/// runouts and multiplies by `1 / (48 - board_len)`. That is the type-2 scale
/// at `0x14032364c` when the street byte is the number of cards already dealt
/// (a flop chance node is street 3).
fn v4_walk(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    t: f32,
    rake: Rake,
    iso: bool,
) -> Vec<f64> {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        return vec![0.0; g.hands[trav].len()];
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            fold_values(g, trav, reach_o, u)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => showdown_values(
            g,
            table,
            trav,
            reach_o,
            *pot - rake.taken(*pot, *invested),
            invested[trav],
        ),
        Node::Chance(ch) => {
            let w = ch.weight;
            let cards = ch.cards.clone();
            let n = g.hands[trav].len();
            // Runouts on all cores; summed afterwards in card order, so the result is the
            // same bits as the one-thread walk.
            let parts: Vec<Vec<f64>> = ch
                .children
                .par_iter_mut()
                .zip(cards.par_iter())
                .map(|(child, &c)| {
                    let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                    let mut v = v4_walk(g, child, trav, &rt, &ro, t, rake, iso);
                    for &h in &g.card_hands[trav][c as usize] {
                        v[h as usize] = 0.0;
                    }
                    v
                })
                .collect();
            let sum = parts.into_iter().fold(vec![0.0; n], add);
            sum.into_iter().map(|x| x * w).collect()
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            if a.pio.as_ref().is_none_or(|p| p.v4.is_none()) && (2..=16).contains(&n_act) {
                a.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4_fresh(n, n_act)));
            }
            let strat = v4_strategy(a, n_act, n);
            // Children before the river on all cores; every result is combined in child order
            // afterwards, so the bits are those of the one-thread walk.
            let par = a.board.len() < 5 && n_act > 1;
            if p == trav {
                let one = |child: &mut Node| v4_walk(g, child, trav, reach_t, reach_o, t, rake, iso);
                let mut vals: Vec<Vec<f64>> = if par {
                    a.children.par_iter_mut().map(one).collect()
                } else {
                    a.children.iter_mut().map(one).collect()
                };
                // Kind 4 averages the child planes and the matchup when the
                // type-4 root stored flag bit `0x20` and the street is 3 or
                // 4. `A <= 1` skips that block. The average is before the
                // strategy store.
                let mass = if n_act > 1 {
                    let mut mass = fold_values(g, p, reach_o, 1.0);
                    // Suit class average runs before `0x14031b5a0`. The incentive
                    // add is inside that body: f32 `child + matchup * incentive`.
                    average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut mass);
                    if let Some(inc) = a.pio.as_ref().and_then(|p| p.incentives.as_ref()).filter(|v| v.len() == n_act) {
                        for (i, va) in vals.iter_mut().enumerate() {
                            let b = inc[i];
                            if b == 0.0 {
                                continue;
                            }
                            for h in 0..n {
                                let lane = (va[h] as f32) + b * (mass[h] as f32);
                                va[h] = f64::from(lane);
                            }
                        }
                    }
                    mass
                } else {
                    Vec::new()
                };
                let mut v = vec![0.0f64; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        v[h] += f64::from(strat[i * n + h]) * va[h];
                    }
                }
                if !a.locked && n_act == 2 {
                    v4_update(a, &vals, g, &mass, t);
                } else if !a.locked && (3..=16).contains(&n_act) {
                    v4_update_wide(a, &vals, g, &mass, t, n_act);
                }
                v
            } else {
                let nt = g.hands[trav].len();
                let one = |(i, child): (usize, &mut Node)| {
                    let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                    v4_walk(g, child, trav, reach_t, &r, t, rake, iso)
                };
                let parts: Vec<Vec<f64>> = if par {
                    a.children.par_iter_mut().enumerate().map(one).collect()
                } else {
                    a.children.iter_mut().enumerate().map(one).collect()
                };
                parts.into_iter().fold(vec![0.0; nt], add)
            }
        }
    }
}

fn v4_strategy(a: &crate::tree::ActionNode, n_act: usize, n: usize) -> Vec<f32> {
    let mut s = vec![1.0 / n_act as f32; n_act * n];
    let Some(row) = a.pio.as_ref().and_then(|p| p.v4.as_ref()) else {
        return s;
    };
    if n_act == 2 && row.front_word.len() == n && row.front_byte.len() == n {
        for h in 0..n {
            let (w0, w1) = decode_pair(row.front_word[h], row.front_byte[h]);
            s[h] = w0;
            s[n + h] = w1;
        }
    } else if (3..=16).contains(&n_act)
        && row.front_word.len() == (n_act - 1) * n
        && row.front_byte.len() == n
    {
        let n_word = n_act - 1;
        let mut words = [0u16; 15];
        let mut w = [0.0f32; 16];
        for h in 0..n {
            for k in 0..n_word {
                words[k] = row.front_word[k * n + h];
            }
            decode_wide(&words[..n_word], row.front_byte[h], &mut w[..n_act]);
            for k in 0..n_act {
                s[k * n + h] = w[k];
            }
        }
    }
    s
}

fn v4_fresh(n: usize, n_act: usize) -> V4Small {
    if (3..=16).contains(&n_act) {
        // `1/A` as f32. For three and four actions this is `0x3eaaaaab` and `0x3e800000`.
        let w = pack_prob(1.0 / n_act as f32);
        let n_word = n_act - 1;
        return V4Small {
            front_word: vec![w; n * n_word],
            front_byte: vec![0; n],
            anchor_word: vec![w; n * n_word],
            anchor_byte: vec![0; n],
            bf: vec![0; n * n_act],
            g: 0.0,
        };
    }
    V4Small {
        front_word: vec![65535; n],
        front_byte: vec![0; n],
        anchor_word: vec![65535; n],
        anchor_byte: vec![0; n],
        bf: vec![0; n * 2],
        g: 0.0,
    }
}

/// Slots from the compares at `0x14031b7b5`, `0x14031d739`, `0x14031d770`,
/// and `0x14031c486`. `(mix, scale)`.
fn v4_slots(t: f32) -> (f32, f32) {
    let scale_24 = f32::from_bits(0x3e75c28f);
    let scale_12 = f32::from_bits(0x3df5c28f);
    if t > 30.0 {
        if t >= 30.5 {
            let mix = (f32::from_bits(0x40c00000) / t)
                .max(f32::from_bits(0x3a83126f))
                .min(1.0);
            (mix, scale_12)
        } else {
            (1.0, scale_12)
        }
    } else if t == 30.0 {
        (1.0, scale_24)
    } else {
        (0.0, scale_24)
    }
}

/// A nonzero combo-lock byte skips that hand. `cmpb` at `0x14032fbfc`
/// and `0x14031d6b8` go to the next hand and store no front. No mask is
/// the null pointer, which does not skip. The byte is addressed by the
/// combo on a flop or a turn, and by the strength position on a river.
/// The mask is passed in so the caller can keep a mutable borrow of the
/// strategy row.
fn v4_hand_frozen(
    mask: Option<&[u8]>,
    hands: &[(u8, u8)],
    h: usize,
    strength: Option<&[u16; NUM_COMBOS]>,
) -> bool {
    let Some(mask) = mask else {
        return false;
    };
    let (c1, c2) = hands[h];
    let combo = combo_index(c1, c2);
    let i = strength.map(|pos| pos[combo] as usize).unwrap_or(combo);
    mask.get(i).is_some_and(|b| *b != 0)
}

fn v4_update(
    a: &mut crate::tree::ActionNode,
    vals: &[Vec<f64>],
    g: &Tables,
    gate: &[f64],
    t: f32,
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a.pio`).
    let frozen_mask = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n = g.hands[a.player].len();
    if vals.len() != 2
        || vals[0].len() != n
        || vals[1].len() != n
        || gate.len() != n
        || a.strat_sum.len() != 2 * n
    {
        return;
    }
    if a.pio.as_ref().is_none_or(|p| p.v4.is_none()) {
        a.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4_fresh(n, 2)));
    }
    let (mix, scale) = v4_slots(t);
    // Street byte 5 stores ~1e-6 into the rsqrt addend. Every other street stores 0.01.
    let c_street = if a.board.len() == 5 {
        f32::from_bits(0x358637bd)
    } else {
        f32::from_bits(0x3c23d70a)
    };
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c099 = f32::from_bits(0x3f7d70a4);
    let c001 = f32::from_bits(0x3c23d70a);
    let eps = f32::from_bits(0x358637bd);
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let width = hand_width(&a.board) as usize;
    let lane_of = |h: usize| -> usize {
        let (c1, c2) = g.hands[a.player][h];
        strength
            .as_ref()
            .map(|pos| pos[combo_index(c1, c2)] as usize)
            .unwrap_or_else(|| combo_index(c1, c2))
    };

    let shown = {
        let row = a.pio.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
        let mut sum_sq = 0.0f64;
        let mut count = 0u32;
        let mut saved: Vec<(f32, f32, f32, f32)> = vec![(0.0, 0.0, 0.0, 0.0); n];
        for h in 0..n {
            if !(gate[h] > 0.0)
                || v4_hand_frozen(frozen_mask.as_deref(), &g.hands[a.player], h, strength.as_ref())
                || lane_of(h) >= width
            {
                continue;
            }
            let (fw0, fw1) = decode_pair(row.front_word[h], row.front_byte[h]);
            let p0 = vals[0][h] as f32;
            let p1 = vals[1][h] as f32;
            let dot = fw0 * p0 + fw1 * p1;
            let d0 = p0 - dot;
            let d1 = p1 - dot;
            saved[h] = (d0, d1, fw0, fw1);
            sum_sq += f64::from(d0 * d0) + f64::from(d1 * d1);
            count = count.wrapping_add(2);
        }
        let recip = v4_recip(row, t, sum_sq, count);
        let use_front_for_anchor = t <= 1.0;
        let mut shown = vec![None; n];
        for h in 0..n {
            if !(gate[h] > 0.0)
                || v4_hand_frozen(frozen_mask.as_deref(), &g.hands[a.player], h, strength.as_ref())
                || lane_of(h) >= width
            {
                continue;
            }
            let at = lane_of(h);
            let (d0, d1, fw0, fw1) = saved[h];
            let (aw0, aw1) = decode_pair(row.anchor_word[h], row.anchor_byte[h]);
            let (qw0, qw1) = if use_front_for_anchor {
                (fw0, fw1)
            } else {
                (aw0, aw1)
            };
            let bf0 = unpack_half(row.bf[h]);
            let bf1 = unpack_half(row.bf[n + h]);
            let x0 = bf0 * row.g * c08 + c02 * d0 * d0;
            let x1 = bf1 * row.g * c08 + c02 * d1 * d1;
            row.bf[h] = pack_half(x0 * recip);
            row.bf[n + h] = pack_half(x1 * recip);
            // Lanes below `width & !7` are the 8-wide body: raw `vrsqrtps`,
            // then `0.5 * vrcpps(q)`, then `vrcpps` of the sum. The tail is
            // the scalar loop: one Newton step on `vrsqrtss`, exact `0.5 / q`,
            // and one exact `1 / sum`. A river lane is the strength position.
            let vector = at < (width & !7);
            let (y0, y1) = if vector {
                (rsqrt_raw(x0 + c_street), rsqrt_raw(x1 + c_street))
            } else {
                (rsqrt_newton(x0 + c_street), rsqrt_newton(x1 + c_street))
            };
            let mut q0 = c099 * fw0 * (1.0 + scale * d0 * y0) + c001 * qw0;
            let mut q1 = c099 * fw1 * (1.0 + scale * d1 * y1) + c001 * qw1;
            let floor = if vector {
                eps
            } else {
                f32::from_bits(0x358f0343)
            };
            if q0 == 0.0 && d0 > 0.0 {
                q0 = floor;
            }
            if q1 == 0.0 && d1 > 0.0 {
                q1 = floor;
            }
            let (a0, a1) = if vector {
                (bitlog(q0, 0.5 * rcp_raw(q0)), bitlog(q1, 0.5 * rcp_raw(q1)))
            } else {
                (bitlog(q0, 0.5 / q0), bitlog(q1, 0.5 / q1))
            };
            let sum = a0 + a1;
            if !sum.is_finite() || sum == 0.0 {
                continue;
            }
            let inv = if vector { rcp_raw(sum) } else { 1.0 / sum };
            let p0 = a0 * inv;
            let p1 = a1 * inv;
            let (word, byte) = encode_pair(p0, p1);
            row.front_word[h] = word;
            row.front_byte[h] = byte;
            let b0 = (1.0 - mix) * aw0 + mix * p0;
            let b1 = (1.0 - mix) * aw1 + mix * p1;
            let (aword, abyte) = encode_pair(b0, b1);
            row.anchor_word[h] = aword;
            row.anchor_byte[h] = abyte;
            shown[h] = Some(decode_pair(word, byte));
        }
        shown
    };
    for (h, pair) in shown.into_iter().enumerate() {
        if let Some((w0, w1)) = pair {
            a.strat_sum[h] = w0;
            a.strat_sum[n + h] = w1;
        }
    }
}

/// Three-action pack from `0x140316540`, four-action pack from
/// `0x140318620`, and `0x1401728e0` for five through sixteen actions.
/// Same `g`, mix, and scale as the two-action update. The byte is the
/// lowest-index argmax. The stored u16s are the other probabilities, in
/// action order. Three and four actions, on lanes below `width & !7`,
/// take raw `vrsqrtps` and the bit-log of `(1/3) * vrcpps(q)` or
/// `(1/4) * vrcpps(q)`, then multiply by `vrcpps` of the sum. Five
/// through sixteen do the same on those lanes, with the bit-log input
/// `vrcpps(q) * (1/A)` (`vrsqrtps` at `0x140173e53`, `vrcpps` at
/// `0x140173e98`, sum `vrcpps` at `0x140173fd5`). The width tail takes
/// one Newton step on `vrsqrtss` or `vrsqrtps`:
/// `y * -0.5 * ((x + c) * y * y - 3)`, with `-3` at `0x140360d30` and
/// `-0.5` at `0x140360d40`, then an exact divide. On that tail, eight
/// through fifteen actions bit-log the first eight actions with one
/// Newton step on `vrcpps` of `q * float(A)` (`0x14017859d`). Later
/// actions in that tail use the fused bits of `1 / (q * A)`. Sixteen
/// actions bit-log both groups the same way: `vrcpps` of `q` times the
/// file float `16` at `0x140361020` (`vbroadcastss` at `0x14017698c`,
/// `vrcpps` at `0x1401769ba` and `0x1401769dd`). The sum is still one
/// exact divide. Seventeen or more never enter `0x1401728e0`.
///
/// The `0.01` term uses the front weight when `t <= 1` and the anchor
/// otherwise, matching the three-action vector path and the four-action
/// scalar tail. On a fresh row the two copies match, so the first iteration
/// is the same either way.
fn v4_update_wide(
    a: &mut crate::tree::ActionNode,
    vals: &[Vec<f64>],
    g: &Tables,
    gate: &[f64],
    t: f32,
    n_act: usize,
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a.pio`).
    let frozen_mask = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n = g.hands[a.player].len();
    if !(3..=16).contains(&n_act)
        || vals.len() != n_act
        || vals.iter().any(|v| v.len() != n)
        || gate.len() != n
        || a.strat_sum.len() != n_act * n
    {
        return;
    }
    if a.pio.as_ref().is_none_or(|p| p.v4.is_none()) {
        a.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4_fresh(n, n_act)));
    }
    let (mix, scale) = v4_slots(t);
    let c_street = if a.board.len() == 5 {
        f32::from_bits(0x358637bd)
    } else {
        f32::from_bits(0x3c23d70a)
    };
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c099 = f32::from_bits(0x3f7d70a4);
    let c001 = f32::from_bits(0x3c23d70a);
    let eps = f32::from_bits(0x358637bd);
    let div = f32::from_bits(if n_act == 3 { 0x3eaaaaab } else { 0x3e800000 });
    // `vdivss` of `0x140360d00` by `float(A)` at `0x140172968`, then
    // `vmulps` of that broadcast by `vrcpps(q)` at `0x140173e9c`.
    let div_a = 1.0 / n_act as f32;
    let a_f = n_act as f32;
    let n_word = n_act - 1;
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let width = hand_width(&a.board) as usize;
    let lane_of = |h: usize| -> usize {
        let (c1, c2) = g.hands[a.player][h];
        strength
            .as_ref()
            .map(|pos| pos[combo_index(c1, c2)] as usize)
            .unwrap_or_else(|| combo_index(c1, c2))
    };

    let shown = {
        let Some(row) = a.pio.as_mut().and_then(|p| p.v4.as_mut()) else {
            return;
        };
        if row.front_word.len() != n_word * n
            || row.front_byte.len() != n
            || row.anchor_word.len() != n_word * n
            || row.anchor_byte.len() != n
            || row.bf.len() != n_act * n
        {
            return;
        }
        let mut sum_sq = 0.0f64;
        let mut count = 0u32;
        let mut saved: Vec<Option<([f32; 16], [f32; 16])>> = vec![None; n];
        for h in 0..n {
            if !(gate[h] > 0.0)
                || v4_hand_frozen(frozen_mask.as_deref(), &g.hands[a.player], h, strength.as_ref())
                || lane_of(h) >= width
            {
                continue;
            }
            let mut words = [0u16; 15];
            for k in 0..n_word {
                words[k] = row.front_word[k * n + h];
            }
            let mut w = [0.0f32; 16];
            decode_wide(&words[..n_word], row.front_byte[h], &mut w[..n_act]);
            let mut p = [0.0f32; 16];
            let mut dot = 0.0f32;
            for k in 0..n_act {
                p[k] = vals[k][h] as f32;
                dot += w[k] * p[k];
            }
            let mut d = [0.0f32; 16];
            for k in 0..n_act {
                d[k] = p[k] - dot;
                sum_sq += f64::from(d[k] * d[k]);
            }
            count = count.wrapping_add(n_act as u32);
            saved[h] = Some((d, w));
        }
        let recip = v4_recip(row, t, sum_sq, count);
        let use_front = t <= 1.0;
        let mut shown: Vec<Option<[f32; 16]>> = vec![None; n];
        for h in 0..n {
            let Some((d, w)) = saved[h] else {
                continue;
            };
            let mut awords = [0u16; 15];
            for k in 0..n_word {
                awords[k] = row.anchor_word[k * n + h];
            }
            let mut anchor = [0.0f32; 16];
            decode_wide(
                &awords[..n_word],
                row.anchor_byte[h],
                &mut anchor[..n_act],
            );
            let slot = if use_front { w } else { anchor };
            let at = lane_of(h);
            if at >= width {
                continue;
            }
            let aligned = at < (width & !7);
            let vector = n_act <= 4 && aligned;
            // Aligned lanes of `0x1401728e0`. The tail
            // (`at >= width & !7`) stays on the Newton step below.
            // A river lane is the strength position.
            let bulk = n_act > 4 && aligned;
            let mut q = [0.0f32; 16];
            for k in 0..n_act {
                let bf = unpack_half(row.bf[k * n + h]);
                let x = bf * row.g * c08 + c02 * d[k] * d[k];
                row.bf[k * n + h] = pack_half(x * recip);
                let y = if vector || bulk {
                    rsqrt_raw(x + c_street)
                } else {
                    // Four-action scalar tail (`0x140319acb`) and the
                    // five-through-sixteen remainder (`0x140178a6c`,
                    // `0x14017677c`, `0x1401783fe`).
                    rsqrt_newton(x + c_street)
                };
                q[k] = c099 * w[k] * (1.0 + scale * d[k] * y) + c001 * slot[k];
                if q[k] == 0.0 && d[k] > 0.0 {
                    q[k] = if !vector && n_act == 3 {
                        f32::from_bits(0x358eb78d)
                    } else {
                        eps
                    };
                }
            }
            let mut adj = [0.0f32; 16];
            let mut sum = 0.0f32;
            for k in 0..n_act {
                adj[k] = if bulk {
                    bitlog(q[k], rcp_raw(q[k]) * div_a)
                } else if n_act == 16 || ((8..16).contains(&n_act) && k < 8) {
                    // `A == 16` remainder (`0x1401769ba`, `0x1401769dd`):
                    // both groups use `vrcpps` Newton of `q * 16`. The `16`
                    // is the file float at `0x140361020`. Eight through
                    // fifteen do that only for the first eight actions
                    // (`0x140178560`), with `float(A)` from `[rsp+0x25c]`.
                    bitlog(q[k], rcp_newton(q[k] * a_f))
                } else if (8..16).contains(&n_act) {
                    // Scalar tail `0x14017873a`: exact `1 / (q * A)`, fused.
                    bitlog(q[k], 1.0 / (q[k] * a_f))
                } else if n_act > 4 {
                    q_adjust_over_a(q[k], n_act)
                } else if vector {
                    bitlog(q[k], div * rcp_raw(q[k]))
                } else if n_act == 3 {
                    bitlog(q[k], div / q[k])
                } else {
                    q_adjust_div(q[k], div)
                };
                sum += adj[k];
            }
            if !sum.is_finite() || sum == 0.0 {
                continue;
            }
            let mut p = [0.0f32; 16];
            if vector || bulk || n_act == 3 {
                let inv = if vector || bulk {
                    rcp_raw(sum)
                } else {
                    1.0 / sum
                };
                for k in 0..n_act {
                    p[k] = adj[k] * inv;
                }
            } else {
                for k in 0..n_act {
                    p[k] = adj[k] / sum;
                }
            }
            let mut fwords = [0u16; 15];
            let byte = encode_wide(&p[..n_act], &mut fwords[..n_word]);
            for k in 0..n_word {
                row.front_word[k * n + h] = fwords[k];
            }
            row.front_byte[h] = byte;
            let mut blended = [0.0f32; 16];
            for k in 0..n_act {
                blended[k] = (1.0 - mix) * anchor[k] + mix * p[k];
            }
            let mut mwords = [0u16; 15];
            let mbyte = encode_wide(&blended[..n_act], &mut mwords[..n_word]);
            for k in 0..n_word {
                row.anchor_word[k * n + h] = mwords[k];
            }
            row.anchor_byte[h] = mbyte;
            let mut played = [0.0f32; 16];
            decode_wide(&fwords[..n_word], byte, &mut played[..n_act]);
            shown[h] = Some(played);
        }
        shown
    };
    for (h, wide) in shown.into_iter().enumerate() {
        if let Some(w) = wide {
            for k in 0..n_act {
                a.strat_sum[k * n + h] = w[k];
            }
        }
    }
}

/// `true` when `|t - 31| < 0.5`, `|t - 80| < 0.5`, or `|t - 130| < 0.5`.
/// `0.5` is `0x140360ce0`. The centers are `0x1403610b0`, `0x1403610d0`,
/// and `0x1403610d4`. An unordered difference does not enter.
fn v4_in_neighborhood(t: f32) -> bool {
    let half = 0.5f32;
    let d31 = (t - f32::from_bits(0x41f80000)).abs();
    let d80 = (t - f32::from_bits(0x42a00000)).abs();
    let d130 = (t - f32::from_bits(0x43020000)).abs();
    half > d31 || half > d80 || half > d130
}

/// Reciprocal used by the packed update on this visit.
///
/// A positive `g` outside iterations 31, 80, and 130 is `1/g`. On those
/// three iterations `0x14031c4c5` rebuilds `g` from the positive halfword
/// products and rescales the halfwords, then the ordinary update runs at
/// the same scale. A zero `g` still takes `v4_bootstrap`.
fn v4_recip(row: &mut crate::tree::V4Small, t: f32, sum_sq: f64, count: u32) -> f32 {
    if row.g > 0.0 && v4_in_neighborhood(t) {
        return v4_refresh(row);
    }
    if row.g > 0.0 {
        return 1.0 / row.g;
    }
    let (g_new, recip) = v4_bootstrap(sum_sq, count);
    row.g = g_new;
    recip
}

/// Large arm `0x140322493` and the tiny join at `0x14031c9d6`.
/// `0.001` is `xmm11` from `0x14031c47e`. The reciprocal slot is
/// `999.99994 / avg` (`0x1403610dc`) or `~1e30`. Null extras then take
/// the ordinary action dispatch at scale `0.12`.
fn v4_refresh(row: &mut crate::tree::V4Small) -> f32 {
    let g = row.g;
    let mut sum = 0.0f64;
    let mut count = 0u32;
    for &w in &row.bf {
        let p = unpack_half(w) * g;
        if p > 0.0 {
            sum += f64::from(p);
            count = count.wrapping_add(1);
        }
    }
    let tiny_g = f32::from_bits(0x0da24260);
    let tiny_r = f32::from_bits(0x7149f2ca);
    let (new_g, recip) = if count == 0 {
        (tiny_g, tiny_r)
    } else {
        let avg = (sum / f64::from(count)) as f32;
        let thresh = f32::from_bits(0x129e74d1);
        if thresh > avg {
            (tiny_g, tiny_r)
        } else {
            (
                avg * f32::from_bits(0x3a83126f),
                f32::from_bits(0x4479ffff) / avg,
            )
        }
    };
    if count != 0 {
        let scale = g * recip;
        for w in &mut row.bf {
            let p = unpack_half(*w) * scale;
            *w = if p > 0.0 { pack_half(p) } else { 0 };
        }
    }
    row.g = new_g;
    recip
}

fn v4_bootstrap(sum_sq: f64, count: u32) -> (f32, f32) {
    let tiny_g = f32::from_bits(0x0da24260);
    let tiny_r = f32::from_bits(0x7149f2ca);
    if count == 0 {
        return (tiny_g, tiny_r);
    }
    let avg = (sum_sq / f64::from(count)) as f32;
    let thresh = f32::from_bits(0x129e74d1);
    if avg < thresh {
        (tiny_g, tiny_r)
    } else {
        let g = avg * f32::from_bits(0x3a83126f);
        let recip = f32::from_bits(0x4479ffff) / avg;
        (g, recip)
    }
}

fn rsqrt_approx(x: f32) -> f32 {
    1.0 / x.sqrt()
}

/// `q * (1 + ((bits of 0.5/q, as i32) * 2^-23 - 127) * (ln2/200))`.
/// The divide is exact. Pio's `vrcpps` is an approximation of that divide.
fn q_adjust(q: f32) -> f32 {
    let bits = (0.5 / q).to_bits() as i32;
    let mag = (bits as f32) * f32::from_bits(0x34000000) - 127.0;
    q * (mag * f32::from_bits(0x3b632166) + 1.0)
}

/// Same product as `q_adjust`. `div / q` is the bit-log input.
/// Three and four actions pass `1/3` or `1/4`. Five through sixteen on
/// the large step pass `1/A`, the vector order at `0x14018dbb4` and
/// `0x1401915d7`.
fn q_adjust_div(q: f32, div: f32) -> f32 {
    let bits = (div / q).to_bits() as i32;
    let mag = (bits as f32) * f32::from_bits(0x34000000) - 127.0;
    q * (mag * f32::from_bits(0x3b632166) + 1.0)
}

/// Bit-log of `1/(q * float(A))` from the scalar loop at `0x140178aea`.
/// `-127` is `0x140361070`. The multiply order is `1 / (q * A)`, not
/// `(1/A) / q`.
fn q_adjust_over_a(q: f32, n_act: usize) -> f32 {
    let bits = (1.0 / (q * n_act as f32)).to_bits() as i32;
    let mag = (bits as f32) * f32::from_bits(0x34000000) + f32::from_bits(0xc2fe0000);
    q * (mag * f32::from_bits(0x3b632166) + 1.0)
}

/// Scale, mix, and whether the anchor stays at its fill.
///
/// `t < 30` uses scale `0.24`, mix 0, and the frozen callees. Ordered
/// `t == 30` uses scale `0.24` and mix `1`, so each stored anchor becomes
/// the front `p`. `30 < t < 30.5` uses scale `0.12` and the same mix `1`.
/// `t >= 30.5` uses scale `0.12` and mix `6/t`. Two, three, and four
/// actions add the constant `0.01/A` only while the anchor is frozen.
/// At `t == 30` that addend is `0.01` times the anchor still holding the
/// fill, and the store then replaces the anchor. Five through sixteen
/// add `0.01 * anchor` on every visit.
fn v4l_slots(t: f32) -> (f32, f32, bool) {
    let scale_24 = f32::from_bits(0x3e75c28f);
    let scale_12 = f32::from_bits(0x3df5c28f);
    if t > 30.0 {
        if t >= 30.5 {
            (scale_12, f32::from_bits(0x40c00000) / t, false)
        } else {
            (scale_12, 1.0, false)
        }
    } else if t == 30.0 {
        (scale_24, 1.0, false)
    } else {
        (scale_24, 0.0, true)
    }
}

fn v4l_fresh(n: usize, n_act: usize) -> V4Large {
    let n_planes = 3 * n_act - 2;
    let mut planes = vec![0.0; n_planes * n];
    let share = 1.0 / n_act as f32;
    for a in 0..n_act - 1 {
        for h in 0..n {
            planes[a * n + h] = share;
            planes[(2 * n_act - 1 + a) * n + h] = share;
        }
    }
    V4Large { planes }
}

/// Second return is the arg2 plane a zero sixth dword stores.
///
/// The acting arm passes one buffer to every child and only the first
/// child has a zero sixth, so the strategy gate is that child's plane.
/// A terminal or a chance node stores the card-removal matchup of the
/// reach it was given. A non-acting decision stores the sum of its
/// children's planes (`0x14032ec10`, `0x14032f443`). A nonzero sixth
/// leaves the caller's buffer alone, which is `want_matchup == false`.
fn v4l_walk(
    g: &Tables,
    node: &mut Node,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    t: f32,
    rake: Rake,
    want_matchup: bool,
    iso: bool,
) -> (Vec<f64>, Vec<f64>) {
    let n_trav = g.hands[trav].len();
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        let m = if want_matchup {
            vec![0.0; n_trav]
        } else {
            Vec::new()
        };
        return (vec![0.0; n_trav], m);
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            let m = fold_values(g, trav, reach_o, 1.0);
            let v = m.iter().map(|x| x * u).collect();
            let m = if want_matchup { m } else { Vec::new() };
            (v, m)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            let v = showdown_values(
                g,
                table,
                trav,
                reach_o,
                *pot - rake.taken(*pot, *invested),
                invested[trav],
            );
            let m = if want_matchup {
                fold_values(g, trav, reach_o, 1.0)
            } else {
                Vec::new()
            };
            (v, m)
        }
        Node::Chance(ch) => {
            let w = ch.weight;
            let cards = ch.cards.clone();
            // Runouts on all cores, summed in card order (same bits as one thread).
            let parts: Vec<Vec<f64>> = ch
                .children
                .par_iter_mut()
                .zip(cards.par_iter())
                .map(|(child, &c)| {
                    let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                    let (mut v, _) = v4l_walk(g, child, trav, &rt, &ro, t, rake, false, iso);
                    for &h in &g.card_hands[trav][c as usize] {
                        v[h as usize] = 0.0;
                    }
                    v
                })
                .collect();
            let sum = parts.into_iter().fold(vec![0.0; n_trav], add);
            let v = sum.into_iter().map(|x| x * w).collect();
            let m = if want_matchup {
                fold_values(g, trav, reach_o, 1.0)
            } else {
                Vec::new()
            };
            (v, m)
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            // `t < 6` with a per-action incentive vector is the inline body.
            // `t >= 6` keeps the callees, which do not read `+0x530`.
            let incentive = if t < 6.0 {
                a.pio.as_ref().and_then(|p| p.incentives.clone()).filter(|v| v.len() == n_act)
            } else {
                None
            };
            if n_act >= 2 && a.pio.as_ref().is_none_or(|p| p.v4_large.is_none()) {
                a.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(v4l_fresh(n, n_act)));
            }
            // The acting callee's vector body uses `1 - sum` with no floor.
            // The non-acting reach split stores 0 once that sum passes 1.
            let mut strat = v4l_strategy(a, n_act, n, p != trav);
            if p == trav {
                // The inline body rebuilds the last weight as `max(1 - sum, 0)`
                // (`0x14032fe6a`). The callees' vector body does not.
                if incentive.is_some() {
                    for h in 0..n {
                        let mut acc = 0.0f32;
                        for k in 0..n_act - 1 {
                            acc += strat[k * n + h];
                        }
                        strat[(n_act - 1) * n + h] = (1.0 - acc).max(0.0);
                    }
                }
                let fetch0 = want_matchup
                    || incentive.is_some()
                    || (!a.locked && n_act >= 2);
                // Children before the river on all cores, combined in child order afterwards:
                // the same bits as the one-thread walk.
                let par = a.board.len() < 5 && a.children.len() > 1;
                let one = |(i, child): (usize, &mut Node)| {
                    v4l_walk(g, child, trav, reach_t, reach_o, t, rake, i == 0 && fetch0, iso)
                };
                let parts: Vec<(Vec<f64>, Vec<f64>)> = if par {
                    a.children.par_iter_mut().enumerate().map(one).collect()
                } else {
                    a.children.iter_mut().enumerate().map(one).collect()
                };
                let mut gate = Vec::new();
                let mut vals: Vec<Vec<f64>> = Vec::with_capacity(parts.len());
                for (i, (v, m)) in parts.into_iter().enumerate() {
                    if i == 0 {
                        gate = m;
                    }
                    vals.push(v);
                }
                // `A > 1`, a nonzero `0x1404d9430`, and street 3 or 4 average
                // the child slab and the matchup before the incentive test.
                if n_act > 1 && gate.len() == n {
                    average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut gate);
                } else if n_act > 1 {
                    let mut unused = vec![0.0; n];
                    average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut unused);
                }
                if let Some(inc) = incentive.as_ref() {
                    if gate.len() == n {
                        for (i, va) in vals.iter_mut().enumerate() {
                            let bonus = inc[i];
                            for h in 0..n {
                                va[h] += f64::from((gate[h] as f32) * bonus);
                            }
                        }
                    }
                }
                let mut v = vec![0.0f64; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        v[h] += f64::from(strat[i * n + h]) * va[h];
                    }
                }
                // A locked node stores this dot and skips the strategy
                // continuation. With the incentive bit clear, `-0x9298` is
                // zero and `je` at `0x1403300a8` is that skip. With the bit
                // set and `t < 6`, the shifted dot is stored at `0x140330230`
                // and the lock test at `0x140330236` skips only the store.
                if !a.locked && n_act >= 2 {
                    // A non-null combo mask enters the inline body for every
                    // action count (`jne` at `0x140331e80`). Seventeen or
                    // more reach that body with no mask (`jg` at
                    // `0x140331ed5`). The incentive bit with ordered `t < 6`
                    // falls into the same body: `jbe` at `0x14032f86c`
                    // compares `6/t` with `1.0` and is not taken. `t >= 6`
                    // never sets `incentive`.
                    if a.pio.as_ref().is_some_and(|p| p.combo_lock.is_some()) || n_act > 16 || incentive.is_some() {
                        v4l_update_over(a, &vals, g, reach_o, t, &gate);
                    } else if n_act <= 4 {
                        v4l_update(a, &vals, g, reach_o, t, &gate);
                    } else {
                        v4l_update_wide(a, &vals, g, reach_o, t, &gate);
                    }
                }
                let m = if want_matchup {
                    if gate.is_empty() {
                        vec![0.0; n_trav]
                    } else {
                        gate
                    }
                } else {
                    Vec::new()
                };
                (v, m)
            } else {
                let mut acc_m = if want_matchup {
                    vec![0.0; n_trav]
                } else {
                    Vec::new()
                };
                let par = a.board.len() < 5 && a.children.len() > 1;
                let one = |(i, child): (usize, &mut Node)| {
                    let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                    v4l_walk(g, child, trav, reach_t, &r, t, rake, want_matchup, iso)
                };
                let parts: Vec<(Vec<f64>, Vec<f64>)> = if par {
                    a.children.par_iter_mut().enumerate().map(one).collect()
                } else {
                    a.children.iter_mut().enumerate().map(one).collect()
                };
                let mut v = vec![0.0; n_trav];
                for (cv, m) in parts {
                    if want_matchup {
                        acc_m = add(std::mem::take(&mut acc_m), m);
                    }
                    v = add(v, cv);
                }
                (v, acc_m)
            }
        }
    }
}

fn v4l_strategy(
    a: &crate::tree::ActionNode,
    n_act: usize,
    n: usize,
    clamp_last: bool,
) -> Vec<f32> {
    let mut s = vec![1.0 / n_act as f32; n_act * n];
    if n_act < 2 {
        return s;
    }
    let Some(row) = a.pio.as_ref().and_then(|p| p.v4_large.as_ref()) else {
        return s;
    };
    if row.planes.len() != (3 * n_act - 2) * n {
        return s;
    }
    for h in 0..n {
        let mut acc = 0.0;
        for k in 0..n_act - 1 {
            let w = row.planes[k * n + h];
            s[k * n + h] = w;
            acc += w;
        }
        let last = 1.0 - acc;
        s[(n_act - 1) * n + h] = if clamp_last { last.max(0.0) } else { last };
    }
    s
}

/// Store for two, three, and four actions.
///
/// Running `x` is `0.8 * old + 0.2 * d * d`. The square root sees `x + 0.01`.
/// While `t < 30` the anchor term is the constant `0.01/A` and the anchor
/// stays at `1/A`. At `t == 30`, and while `30 < t < 30.5`, the anchor
/// term is `0.01 * anchor` and each stored anchor becomes `p`. From
/// `t >= 30.5` each stored anchor becomes `mix * p + (1 - mix) * anchor`
/// with mix `6/t`. The last action and the last anchor are `1 - sum`,
/// the vector subtract at `0x14032a50c` and `0x14032aca1`. The scalar
/// tail's `max(1 - sum, 0)` runs only when the width word is below 8.
/// Width at least 8 writes every lane with raw `vrsqrtps` and `vrcpps`.
/// The main loop covers `0 .. width & !7`. The pass at `width - 8` is that
/// same body, masked to the lanes the main loop missed (`0x14032a45e`).
/// Width below 8 is the scalar Newton body. A river lane is the strength
/// position. A hand with no lane is not stored. A negative `q` is still
/// bit-logged: the vector body has no `q > 0` test. The front is stored
/// whenever the sum is finite and nonzero. Five through sixteen actions
/// use `v4l_update_wide`.
fn v4l_update(
    a: &mut crate::tree::ActionNode,
    vals: &[Vec<f64>],
    g: &Tables,
    reach_o: &[f32],
    t: f32,
    gate: &[f64],
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a.pio`).
    let frozen_mask = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n_act = vals.len();
    let n = g.hands[a.player].len();
    if !(2..=4).contains(&n_act)
        || vals.iter().any(|v| v.len() != n)
        || reach_o.len() != g.hands[1 - a.player].len()
        || gate.len() != n
        || a.strat_sum.len() != n_act * n
    {
        return;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let width = hand_width(&a.board) as usize;
    let Some(row) = a.pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
        return;
    };
    let n_planes = 3 * n_act - 2;
    if row.planes.len() != n_planes * n {
        return;
    }
    let (scale, mix, frozen) = v4l_slots(t);
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c01 = f32::from_bits(0x3c23d70a);
    let c099 = f32::from_bits(0x3f7d70a4);
    let frozen_add = match n_act {
        2 => f32::from_bits(0x3ba3d70a),
        3 => f32::from_bits(0x3b5a740e),
        _ => f32::from_bits(0x3b23d70a),
    };
    let div = match n_act {
        3 => f32::from_bits(0x3eaaaaab),
        4 => 0.25,
        _ => 0.5,
    };
    for h in 0..n {
        if !(gate[h] > 0.0) || v4_hand_frozen(frozen_mask.as_deref(), &g.hands[a.player], h, strength.as_ref()) {
            continue;
        }
        let (c1, c2) = g.hands[a.player][h];
        let at = strength
            .as_ref()
            .map(|pos| pos[combo_index(c1, c2)] as usize)
            .unwrap_or_else(|| combo_index(c1, c2));
        if at >= width {
            continue;
        }
        // `0x14032a43e`: width >= 8 keeps the raw body for every lane.
        let vector = width >= 8;
        let mut w = [0.0f32; 4];
        let mut acc = 0.0;
        for k in 0..n_act - 1 {
            w[k] = row.planes[k * n + h];
            acc += w[k];
        }
        w[n_act - 1] = 1.0 - acc;
        let mut dot = 0.0;
        for k in 0..n_act {
            dot += w[k] * vals[k][h] as f32;
        }
        let mut d = [0.0f32; 4];
        let mut x = [0.0f32; 4];
        for k in 0..n_act {
            d[k] = vals[k][h] as f32 - dot;
            let xi = (n_act - 1 + k) * n + h;
            x[k] = c08 * row.planes[xi] + c02 * d[k] * d[k];
            row.planes[xi] = x[k];
        }
        let mut anchor = [0.0f32; 4];
        let mut asum = 0.0;
        for k in 0..n_act - 1 {
            anchor[k] = row.planes[(2 * n_act - 1 + k) * n + h];
            asum += anchor[k];
        }
        anchor[n_act - 1] = 1.0 - asum;
        let mut adj = [0.0f32; 4];
        let mut sum = 0.0;
        for k in 0..n_act {
            let add = if frozen { frozen_add } else { c01 * anchor[k] };
            let y = if vector {
                rsqrt_raw(x[k] + c01)
            } else {
                rsqrt_approx(x[k] + c01)
            };
            let inner = 1.0 + scale * d[k] * y;
            let q = c099 * w[k] * inner + add;
            adj[k] = if vector {
                bitlog(q, div * rcp_raw(q))
            } else if n_act == 2 {
                q_adjust(q)
            } else {
                q_adjust_div(q, div)
            };
            sum += adj[k];
        }
        if !sum.is_finite() || sum == 0.0 {
            continue;
        }
        let inv = if vector { rcp_raw(sum) } else { 0.0 };
        let mut psum = 0.0;
        for k in 0..n_act - 1 {
            let p = if vector { adj[k] * inv } else { adj[k] / sum };
            row.planes[k * n + h] = p;
            if !frozen {
                let ai = (2 * n_act - 1 + k) * n + h;
                row.planes[ai] = mix * p + (1.0 - mix) * anchor[k];
            }
            a.strat_sum[k * n + h] = p;
            psum += p;
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - psum;
    }
}

/// Store for five through sixteen actions.
///
/// Same running `x` as `v4l_update`. Hands below `width & !7` take the
/// eight-wide body: raw `vrsqrtps` and the bits of `(1/A) * vrcpps(q)`
/// (`0x14018dbb4`, `0x1401915d7`), with no Newton step and no floor.
/// The remaining hands are the remainder (`0x14018f137` when `t < 30`,
/// `0x140192e68` when `t >= 30`). Each of those hands takes one Newton
/// step on `vrsqrtps` of `x + 0.01`. `q` is `0.99 * max(w * inner, ~1e-6)
/// + 0.01 * anchor`. `~1e-6` is `0x140361300`. Groups of eight actions,
/// and the next four when `A & 7 > 3`, bit-log `vrcpps(q * A)` after one
/// Newton step. The scalar actions bit-log the exact `1 / (q * A)` when
/// `q` is ordered above `0x140361320`, and keep `q` otherwise. Either
/// result is then `max` with that constant. `A <= 7` skips the eight-lane
/// group (`jbe` at `0x14018f155` and `0x140192e7e`). The last weight is
/// `max(1 - sum, 0)` on that tail. A tail sum that is not ordered above
/// 0 stores nothing (`jbe` at `0x14018f995`). The addend is `0.01 *
/// anchor`, which equals `0.01 / A` while the anchor is still the fill.
/// While `t < 30` the anchor stays at its fill. At `t == 30`, and while
/// `30 < t < 30.5`, each stored anchor becomes `p`. From `t >= 30.5`
/// each stored anchor becomes `mix * p + (1 - mix) * anchor`. The last
/// action of an eight-wide hand is the vector `1 - sum`. An eight-wide
/// sum is `vrcpps` whenever it is finite and not zero (`0x14018dc7f`).
/// A negative `q` on those hands is still bit-logged. The lane is the
/// strength position on a river and the combo index otherwise. Lanes
/// below `width & !7` take the eight-wide body. Lanes from there up to
/// the width take the remainder. A lane at or past the width is not stored.
fn v4l_update_wide(
    a: &mut crate::tree::ActionNode,
    vals: &[Vec<f64>],
    g: &Tables,
    reach_o: &[f32],
    t: f32,
    gate: &[f64],
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a.pio`).
    let frozen_mask = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n_act = vals.len();
    let n = g.hands[a.player].len();
    if !(5..=16).contains(&n_act)
        || vals.iter().any(|v| v.len() != n)
        || reach_o.len() != g.hands[1 - a.player].len()
        || gate.len() != n
        || a.strat_sum.len() != n_act * n
    {
        return;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let Some(row) = a.pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
        return;
    };
    let n_planes = 3 * n_act - 2;
    if row.planes.len() != n_planes * n {
        return;
    }
    let (scale, mix, frozen) = v4l_slots(t);
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c01 = f32::from_bits(0x3c23d70a);
    let c099 = f32::from_bits(0x3f7d70a4);
    let inv_a = 1.0 / n_act as f32;
    let a_f = n_act as f32;
    // `0x140361300`, the floor on `w * inner`. `0x140361320` is the `q` test.
    let floor_w = f32::from_bits(0x358637bd);
    let tiny = f32::from_bits(0x2b8cbccc);
    let width = hand_width(&a.board) as usize;
    let mut w = [0.0f32; 16];
    let mut d = [0.0f32; 16];
    let mut x = [0.0f32; 16];
    let mut anchor = [0.0f32; 16];
    let mut adj = [0.0f32; 16];
    for h in 0..n {
        if !(gate[h] > 0.0) || v4_hand_frozen(frozen_mask.as_deref(), &g.hands[a.player], h, strength.as_ref()) {
            continue;
        }
        let (c1, c2) = g.hands[a.player][h];
        let at = strength
            .as_ref()
            .map(|pos| pos[combo_index(c1, c2)] as usize)
            .unwrap_or_else(|| combo_index(c1, c2));
        if at >= width {
            continue;
        }
        // `0x14018d0d0` runs the raw body while `width & !7` is above the
        // lane. `0x14018e41f` sends the lanes from there to the remainder.
        let vector = at < (width & !7);
        let mut acc = 0.0;
        for k in 0..n_act - 1 {
            w[k] = row.planes[k * n + h];
            acc += w[k];
        }
        w[n_act - 1] = if vector {
            1.0 - acc
        } else {
            (1.0 - acc).max(0.0)
        };
        let mut dot = 0.0;
        for k in 0..n_act {
            dot += w[k] * vals[k][h] as f32;
        }
        for k in 0..n_act {
            d[k] = vals[k][h] as f32 - dot;
            let xi = (n_act - 1 + k) * n + h;
            x[k] = c08 * row.planes[xi] + c02 * d[k] * d[k];
            row.planes[xi] = x[k];
        }
        let mut asum = 0.0;
        for k in 0..n_act - 1 {
            anchor[k] = row.planes[(2 * n_act - 1 + k) * n + h];
            asum += anchor[k];
        }
        anchor[n_act - 1] = if vector {
            1.0 - asum
        } else {
            (1.0 - asum).max(0.0)
        };
        let mut sum = 0.0;
        for k in 0..n_act {
            let add = c01 * anchor[k];
            let y = if vector {
                rsqrt_raw(x[k] + c01)
            } else {
                rsqrt_newton(x[k] + c01)
            };
            // Eight-wide hands use `scale * (d * y)`. A tail group of eight
            // or four uses `(d * scale) * y` (`0x14018f5e0`). The scalar
            // tail uses `d * (scale * y)` (`0x14018f716`).
            let inner = if vector {
                scale.mul_add(d[k] * y, 1.0)
            } else if v4l_wide_tail_vector_rcp(k, n_act) {
                (d[k] * scale).mul_add(y, 1.0)
            } else {
                d[k].mul_add(scale * y, 1.0)
            };
            let weighed = w[k] * inner;
            let q = if vector {
                weighed.mul_add(c099, add)
            } else {
                weighed.max(floor_w).mul_add(c099, add)
            };
            adj[k] = if vector {
                bitlog(q, inv_a * rcp_raw(q))
            } else if !(q > tiny) {
                q.max(tiny)
            } else if v4l_wide_tail_vector_rcp(k, n_act) {
                bitlog(q, rcp_newton(q * a_f)).max(tiny)
            } else {
                bitlog(q, 1.0 / (q * a_f)).max(tiny)
            };
            sum += adj[k];
        }
        if vector {
            if !sum.is_finite() || sum == 0.0 {
                continue;
            }
        } else if !(sum > 0.0) {
            continue;
        }
        let inv = if vector { rcp_raw(sum) } else { 0.0 };
        let mut psum = 0.0;
        for k in 0..n_act - 1 {
            let p = if vector { adj[k] * inv } else { adj[k] / sum };
            row.planes[k * n + h] = p;
            if !frozen {
                let ai = (2 * n_act - 1 + k) * n + h;
                row.planes[ai] = mix * p + (1.0 - mix) * anchor[k];
            }
            a.strat_sum[k * n + h] = p;
            psum += p;
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - psum;
    }
}

/// Tail hand of `0x14018ccc0` / `0x140190340`: `vrcpps` Newton of `q * A`.
///
/// Actions below `A & !7` are the eight-lane groups. `A <= 7` has none.
/// The next four actions take `vrcpps` when `A & 7 > 3` (`jbe` at
/// `0x14018f504` skips them). Every later action is the scalar `vdivss`.
fn v4l_wide_tail_vector_rcp(k: usize, n_act: usize) -> bool {
    if k >= n_act {
        return false;
    }
    let base = n_act & !7;
    if k < base {
        return true;
    }
    if (n_act & 7) <= 3 {
        return false;
    }
    k < base + 4
}

/// True when `0x14032f87e` computes action `k`.
///
/// The straight-line body covers actions `0..16`. A multiple of eight stops
/// there (`je` at `0x140330d6e`). Any other count continues at `A & !7`.
fn v4l_over_computed(k: usize, n_act: usize) -> bool {
    if k >= n_act {
        return false;
    }
    if k < 16 {
        return true;
    }
    if n_act % 8 == 0 {
        return false;
    }
    k >= (n_act & !7)
}

/// Vector `vrcpps` Newton, not the scalar `vdivss`.
///
/// Eight or more actions bit-log the first eight that way. Sixteen or
/// more do the same for actions `8..16` (`je` at `0x140330add` when
/// `A >> 3 == 1`). A remainder whose low three bits exceed 3 takes four
/// xmm lanes at `A & !7` (`0x140330d96`). Two and three actions, and any
/// other tail, use the exact `vdivss` (`0x140331016`, `0x140331a31`).
fn v4l_over_vector_rcp(k: usize, n_act: usize) -> bool {
    if k >= n_act {
        return false;
    }
    if n_act >= 8 && k < 8 {
        return true;
    }
    if n_act >= 16 && k < 16 {
        return true;
    }
    if (n_act & 7) <= 3 {
        return false;
    }
    let base = n_act & !7;
    k >= base && k < base + 4
}

/// Fronts the unrolled store writes. Three groups cover `0..12`. The
/// remainder starts at `4 * ((A - 1) >> 2)` and writes at most three
/// actions there. The last action is never a front.
fn v4l_over_stores(k: usize, n_act: usize) -> bool {
    if k + 1 >= n_act || !v4l_over_computed(k, n_act) {
        return false;
    }
    let groups = (n_act - 1) >> 2;
    let n_groups = if groups <= 1 {
        1
    } else if groups == 2 {
        2
    } else {
        3
    };
    if k < n_groups * 4 {
        return true;
    }
    let base = groups << 2;
    if base == n_act - 1 || k < base {
        return false;
    }
    let span = n_act - base;
    if span == 2 {
        return k == base;
    }
    let extra = span - 1;
    if k < base + 2 {
        return true;
    }
    (extra & 1) != 0 && k == base + (extra & !1)
}

/// `2*r - (q*A)*r*r` from `0x140330a8a`. Not the fused step in `rcp_newton`.
fn rcp_newton_sub(x: f32) -> f32 {
    let r = rcp_raw(x);
    (r + r) - (x * r) * r
}

/// One Newton step on `vrsqrtps`, separate multiply then add.
///
/// `0x1403309dc` through `0x140330a3c`. `rsqrt_newton` fuses the `-3` add.
fn rsqrt_newton_sep(x: f32) -> f32 {
    let y = rsqrt_raw(x);
    let t = x * y;
    let t = y * t + f32::from_bits(0xc040_0000);
    let h = y * f32::from_bits(0xbf00_0000);
    h * t
}

/// Separate `vmul` / `vadd` bit product. The inline body does not use `vfmadd`.
fn bitlog_sep(q: f32, ratio: f32) -> f32 {
    let mag = (ratio.to_bits() as i32 as f32) * f32::from_bits(0x3400_0000)
        + f32::from_bits(0xc2fe_0000);
    q * (mag * f32::from_bits(0x3b63_2166) + 1.0)
}

/// Inline body `0x14032f87e`.
///
/// Seventeen or more actions always take it. A partial combo lock takes
/// it for every action count: `t < 6` jumps from `0x140331e8c`, and
/// `t >= 6` jumps from `0x1403320eb`, `0x140331df1`, or `0x140332119`.
/// An incentive vector with ordered `t < 6` falls in at `0x14032f872`.
/// The scale and mix are `v4l_slots`. `x` is `0.8 * old + 0.2 * d * d`.
/// The square root is one Newton step on `vrsqrtps` of `x + 0.01`. `q`
/// floors `w * inner` by `~1e-6`, multiplies by `0.99`, and adds `0.01`
/// times the front when `t <= 1` and times the anchor otherwise. Actions
/// in an ymm or xmm group bit-log `rcp(q * A)` after the subtract Newton.
/// The scalar tail bit-logs the exact `1 / (q * A)` when `q` is above
/// `~1e-12`. Both then take `max` with that constant. The sum of the
/// computed actions divides the stored fronts. Two actions store front 0
/// (`0x1403325ce`). Three actions store fronts 0 and 1 through the
/// remainder at `0x1403314d5`. Seventeen actions store `0..11` and leave
/// `12..15`.
fn v4l_update_over(
    a: &mut crate::tree::ActionNode,
    vals: &[Vec<f64>],
    g: &Tables,
    reach_o: &[f32],
    t: f32,
    gate: &[f64],
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a.pio`).
    let frozen_mask = a.pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n_act = vals.len();
    let n = g.hands[a.player].len();
    if n_act < 2
        || vals.iter().any(|v| v.len() != n)
        || reach_o.len() != g.hands[1 - a.player].len()
        || gate.len() != n
        || a.strat_sum.len() != n_act * n
    {
        return;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let Some(row) = a.pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
        return;
    };
    let n_planes = 3 * n_act - 2;
    if row.planes.len() != n_planes * n {
        return;
    }
    let (scale, mix, _) = v4l_slots(t);
    let a_f = n_act as f32;
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c01 = f32::from_bits(0x3c23d70a);
    let c099 = f32::from_bits(0x3f7d70a4);
    let eps = f32::from_bits(0x358637bd);
    let tiny = f32::from_bits(0x2b8cbccc);
    let use_front = t <= 1.0;
    let mut w = vec![0.0f32; n_act];
    let mut anchor = vec![0.0f32; n_act];
    let mut adj = vec![0.0f32; n_act];
    for h in 0..n {
        if !(gate[h] > 0.0) || v4_hand_frozen(frozen_mask.as_deref(), &g.hands[a.player], h, strength.as_ref()) {
            continue;
        }
        let mut acc = 0.0;
        for k in 0..n_act - 1 {
            w[k] = row.planes[k * n + h];
            acc += w[k];
        }
        w[n_act - 1] = (1.0 - acc).max(0.0);
        let mut dot = 0.0;
        for k in 0..n_act {
            dot += w[k] * vals[k][h] as f32;
        }
        let mut asum = 0.0;
        for k in 0..n_act - 1 {
            anchor[k] = row.planes[(2 * n_act - 1 + k) * n + h];
            asum += anchor[k];
        }
        anchor[n_act - 1] = (1.0 - asum).max(0.0);
        let mut sum = 0.0;
        for k in 0..n_act {
            if !v4l_over_computed(k, n_act) {
                continue;
            }
            let d = vals[k][h] as f32 - dot;
            let xi = (n_act - 1 + k) * n + h;
            let x = c08 * row.planes[xi] + c02 * d * d;
            row.planes[xi] = x;
            let y = rsqrt_newton_sep(x + c01);
            // Ymm and xmm do `(scale * d) * y`. The scalar tail does
            // `(scale * y) * d` (`0x140330fd6`).
            let inner = if v4l_over_vector_rcp(k, n_act) {
                (scale * d) * y + 1.0
            } else {
                (scale * y) * d + 1.0
            };
            let selected = if use_front { w[k] } else { anchor[k] };
            let q = c099 * (w[k] * inner).max(eps) + c01 * selected;
            let ratio = q * a_f;
            let adj_k = if q > tiny {
                if v4l_over_vector_rcp(k, n_act) {
                    bitlog_sep(q, rcp_newton_sub(ratio))
                } else {
                    bitlog_sep(q, 1.0 / ratio)
                }
            } else {
                q
            };
            let adj_k = adj_k.max(tiny);
            adj[k] = adj_k;
            sum += adj_k;
        }
        if !(sum > 0.0) {
            continue;
        }
        let inv = 1.0 / sum;
        let mut front = 0.0;
        for k in 0..n_act - 1 {
            if v4l_over_stores(k, n_act) {
                let p = adj[k] * inv;
                row.planes[k * n + h] = p;
                let ai = (2 * n_act - 1 + k) * n + h;
                row.planes[ai] = mix * p + (1.0 - mix) * anchor[k];
            }
            front += row.planes[k * n + h];
            a.strat_sum[k * n + h] = row.planes[k * n + h];
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - front;
    }
}

fn pack_half(v: f32) -> u16 {
    if v <= 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let rounded = (u64::from(bits) + 0x7fff + u64::from((bits >> 16) & 1)) >> 16;
    if rounded > 65535 {
        65535
    } else {
        rounded as u16
    }
}

fn unpack_half(w: u16) -> f32 {
    f32::from_bits(u32::from(w) << 16)
}

fn encode_pair(p0: f32, p1: f32) -> (u16, u8) {
    let byte = u8::from(p1 > p0);
    let m = p0.min(p1).max(0.0);
    let x = (m + m).sqrt() * 65535.0 + 0.5;
    if !(x > 0.0) {
        return (0, byte);
    }
    let x = x.min(65535.0);
    (x as u16, byte)
}

fn decode_pair(word: u16, byte: u8) -> (f32, f32) {
    let s = stored_prob(word);
    let w0 = if byte == 0 {
        (1.0 - s).max(0.0)
    } else {
        s.max(0.0)
    };
    let w1 = (1.0 - w0).max(0.0);
    (w0, w1)
}

fn stored_prob(word: u16) -> f32 {
    let c = f32::from_bits(0x37800080);
    let u = f32::from(word);
    0.5 * (c * u) * (c * u)
}

/// Sqrt-pack of one probability. `x <= 0` stores 0. `x >= 0.5` stores 65535.
fn pack_prob(x: f32) -> u16 {
    if !(x > 0.0) {
        return 0;
    }
    if x >= 0.5 {
        return 65535;
    }
    let y = (x + x).sqrt() * 65535.0 + 0.5;
    if !(y > 0.0) {
        return 0;
    }
    y.min(65535.0) as u16
}

/// Lowest-index argmax is the omitted action. `words` receives the sqrt-pack
/// of the other probabilities, in increasing action order.
fn encode_wide(p: &[f32], words: &mut [u16]) -> u8 {
    let mut byte = 0usize;
    let mut best = p[0];
    for (i, &v) in p.iter().enumerate().skip(1) {
        if v > best {
            best = v;
            byte = i;
        }
    }
    let mut k = 0;
    for (i, &v) in p.iter().enumerate() {
        if i != byte {
            words[k] = pack_prob(v);
            k += 1;
        }
    }
    byte as u8
}

/// Byte `0..n_act-1` names the large action. Any other byte is action 0.
/// `comp = max(1 - sum(stored), 0)` fills that action. The words fill the rest.
fn decode_wide(words: &[u16], byte: u8, out: &mut [f32]) {
    let n_act = out.len();
    let large = if (byte as usize) < n_act {
        byte as usize
    } else {
        0
    };
    let n_word = n_act - 1;
    let mut sum = 0.0f32;
    for k in 0..n_word {
        sum += stored_prob(words[k]);
    }
    let comp = (1.0 - sum).max(0.0);
    let mut k = 0;
    for i in 0..n_act {
        if i == large {
            out[i] = comp;
        } else {
            out[i] = stored_prob(words[k]);
            k += 1;
        }
    }
}

/// `0x14013ed30`. Bits 0 and 7 both clear, or a null payload, store nothing.
/// Bit 30 calls `0x140196810` and wins over bit 31. Bit 31 calls
/// `0x140185e90`. One child or a zero width stores nothing. Bit 0 copies
/// every lane below the width. Bit 7, with bit 0 clear, copies a lane whose
/// mask byte is nonzero. The front becomes the anchor. `strat_sum` is that
/// front: the halfword decode, or `1 - sum` with no floor on `v4_large`.
/// `x`, `bf`, and `g` stay. A river lane is the strength position.
pub fn v4_lock_copy(a: &mut crate::tree::ActionNode, hands: &[(Card, Card)], flags: u64) {
    let n_act = a.actions.len();
    if n_act <= 1 || (!a.locked && a.pio.as_ref().is_none_or(|p| p.combo_lock.is_none())) {
        return;
    }
    let width = hand_width(&a.board) as usize;
    if width == 0 {
        return;
    }
    let n = hands.len();
    if a.strat_sum.len() != n_act * n {
        return;
    }
    let large = flags & 0x4000_0000 != 0;
    if !large && flags & 0x8000_0000 == 0 {
        return;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let mut take = vec![false; n];
    for h in 0..n {
        let (c1, c2) = hands[h];
        let combo = combo_index(c1, c2);
        let lane = strength
            .as_ref()
            .map(|pos| pos[combo] as usize)
            .unwrap_or(combo);
        if lane >= width {
            continue;
        }
        take[h] = a.locked
            || a.pio.as_ref().and_then(|p| p.combo_lock.as_ref())
                .as_deref()
                .is_some_and(|mask| mask.get(lane).is_some_and(|b| *b != 0));
    }
    if large {
        snap_v4_large(a, n_act, n, &take);
    } else {
        snap_v4_small(a, n_act, n, &take);
    }
}

fn snap_v4_large(a: &mut crate::tree::ActionNode, n_act: usize, n: usize, take: &[bool]) {
    let n_front = n_act - 1;
    let expect = (3 * n_act - 2) * n;
    let mut copied = vec![0.0f32; n * n_front];
    let mut sums = vec![0.0f32; n];
    let mut did = vec![false; n];
    {
        let Some(row) = a.pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
            return;
        };
        if row.planes.len() != expect {
            return;
        }
        for h in 0..n {
            if !take[h] {
                continue;
            }
            let mut sum = 0.0f32;
            for k in 0..n_front {
                let v = row.planes[(2 * n_act - 1 + k) * n + h];
                row.planes[k * n + h] = v;
                copied[k * n + h] = v;
                sum += v;
            }
            sums[h] = sum;
            did[h] = true;
        }
    }
    for h in 0..n {
        if !did[h] {
            continue;
        }
        for k in 0..n_front {
            a.strat_sum[k * n + h] = copied[k * n + h];
        }
        a.strat_sum[n_front * n + h] = 1.0 - sums[h];
    }
}

fn snap_v4_small(a: &mut crate::tree::ActionNode, n_act: usize, n: usize, take: &[bool]) {
    let n_word = n_act - 1;
    let pair = n_act == 2;
    let wide = (3..=16).contains(&n_act);
    if !pair && !wide {
        return;
    }
    let mut decoded = vec![None; n];
    {
        let Some(v4) = a.pio.as_mut().and_then(|p| p.v4.as_mut()) else {
            return;
        };
        let ok = if pair {
            v4.front_word.len() == n
                && v4.front_byte.len() == n
                && v4.anchor_word.len() == n
                && v4.anchor_byte.len() == n
        } else {
            v4.front_word.len() == n_word * n
                && v4.front_byte.len() == n
                && v4.anchor_word.len() == n_word * n
                && v4.anchor_byte.len() == n
        };
        if !ok {
            return;
        }
        for h in 0..n {
            if !take[h] {
                continue;
            }
            if pair {
                v4.front_word[h] = v4.anchor_word[h];
                v4.front_byte[h] = v4.anchor_byte[h];
                let (w0, w1) = decode_pair(v4.front_word[h], v4.front_byte[h]);
                decoded[h] = Some(vec![w0, w1]);
            } else {
                for k in 0..n_word {
                    v4.front_word[k * n + h] = v4.anchor_word[k * n + h];
                }
                v4.front_byte[h] = v4.anchor_byte[h];
                let mut words = [0u16; 15];
                for k in 0..n_word {
                    words[k] = v4.front_word[k * n + h];
                }
                let mut w = [0.0f32; 16];
                decode_wide(&words[..n_word], v4.front_byte[h], &mut w[..n_act]);
                decoded[h] = Some(w[..n_act].to_vec());
            }
        }
    }
    for (h, row) in decoded.into_iter().enumerate() {
        let Some(row) = row else {
            continue;
        };
        for (k, v) in row.into_iter().enumerate() {
            a.strat_sum[k * n + h] = v;
        }
    }
}

/// `go` calls this (`0x140030a00`) on a postflop tree before the solver
/// thread, when flag bit 21 is clear. A chance whose street is above 2
/// clears bit 0 on each child (`andq $-3` at `0x140030d21`). Street 3 then
/// recurses (`je` `0x1400311d0`). A later street does not (`movl $8, %ebx`
/// at `0x140030d2f`). Street 2 and below recurse and do not clear (`jbe`
/// `0x1400311cc`). An action recurses. A fold and a showdown return. Bit 1
/// has no field. `combo_lock` is left alone. `(flags & 0x2000004) != 0`
/// never matches a chance this tree builds. `0x140002030` is not called.
pub fn clear_chance_locks(node: &mut Node) {
    match node {
        Node::Action(a) => {
            for child in &mut a.children {
                clear_chance_locks(child);
            }
        }
        Node::Chance(c) => {
            let street = c.board.len();
            for child in &mut c.children {
                if street > 2 {
                    if let Node::Action(a) = child {
                        a.locked = false;
                    }
                }
                if street <= 3 {
                    clear_chance_locks(child);
                }
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// Lowest-index argmax in `byte`. The two words are the other actions, in order.
#[cfg(test)]
fn encode3(p: [f32; 3]) -> (u16, u16, u8) {
    let mut words = [0u16; 2];
    let byte = encode_wide(&p, &mut words);
    (words[0], words[1], byte)
}

#[cfg(test)]
fn decode3(w0: u16, w1: u16, byte: u8) -> [f32; 3] {
    let mut w = [0.0; 3];
    decode_wide(&[w0, w1], byte, &mut w);
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::eval::eval;

    fn mean_row(strat: &[f32], action: usize, n_act: usize) -> f32 {
        let n = strat.len() / n_act;
        let row = &strat[action * n..(action + 1) * n];
        row.iter().sum::<f32>() / n as f32
    }

    #[test]
    fn v4_set_strategy_hand_round_trip() {
        let mut one = [1.0f32];
        v4_set_strategy_hand(&mut one);
        assert_eq!(one[0].to_bits(), 1.0f32.to_bits());

        let mut check = [1.0f32, 0.0];
        v4_set_strategy_hand(&mut check);
        assert_eq!(check, [1.0, 0.0]);

        let mut bet = [0.0f32, 1.0];
        v4_set_strategy_hand(&mut bet);
        assert_eq!(bet, [0.0, 1.0]);

        // Both zero keeps the earlier action as the complement.
        let mut zeros = [0.0f32, 0.0];
        v4_set_strategy_hand(&mut zeros);
        assert_eq!(zeros, [1.0, 0.0]);

        let mut tied = [1.0f32, 1.0];
        v4_set_strategy_hand(&mut tied);
        let word = 65535u16;
        let x = f32::from_bits(0x3780_0080) * (word as f32);
        let packed = 0.5 * x * x;
        let rem = 1.0 - packed;
        let kept = if rem >= 0.0 { rem } else { 0.0 };
        assert_eq!(tied[0].to_bits(), kept.to_bits());
        assert_eq!(tied[1].to_bits(), packed.to_bits());
        assert!(tied[0] >= tied[1]);

        let mut neg = [1.0f32, -1.0];
        v4_set_strategy_hand(&mut neg);
        assert_eq!(neg, [1.0, 0.0]);

        let mut nan = [0.25f32, f32::NAN];
        v4_set_strategy_hand(&mut nan);
        assert_eq!(nan[0].to_bits(), 1.0f32.to_bits());
        assert_eq!(nan[1].to_bits(), 0.0f32.to_bits());

        let mut mid = [0.2f32, 0.1];
        v4_set_strategy_hand(&mut mid);
        let y = (2.0f32 * 0.1).sqrt();
        let scale = f32::from_bits(0x477f_ff00);
        let w = ((scale * y + 0.5).trunc() as i32) as u16;
        let z = f32::from_bits(0x3780_0080) * (w as f32);
        let t = 0.5 * z * z;
        let rest = 1.0 - t;
        assert_eq!(mid[1].to_bits(), t.to_bits());
        assert_eq!(mid[0].to_bits(), rest.to_bits());

        let mut three = [0.1f32, 0.1, 0.2];
        v4_set_strategy_hand(&mut three);
        let y3 = (2.0f32 * 0.1).sqrt();
        let w3 = ((scale * y3 + 0.5).trunc() as i32) as u16;
        let z3 = f32::from_bits(0x3780_0080) * (w3 as f32);
        let t3 = 0.5 * z3 * z3;
        let rest3 = 1.0 - (t3 + t3);
        let kept3 = if rest3 >= 0.0 { rest3 } else { 0.0 };
        assert_eq!(three[0].to_bits(), t3.to_bits());
        assert_eq!(three[1].to_bits(), t3.to_bits());
        assert_eq!(three[2].to_bits(), kept3.to_bits());
    }

    /// `0x14017f350`. Both copies get the compacted pack. A river combo past
    /// 1080 is written when its strength position is inside 1081. A blocked
    /// combo is not. `bf` and `g` stay. One child and a missing row store
    /// nothing.
    #[test]
    fn v4_set_strategy_pack_writes_both_copies() {
        let flop = parse_board("KcQd7h").unwrap();
        let hands = [(1u8, 0u8), (3, 2)];
        let mut node = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 2].into(),
            children: Default::default(),
            regrets: vec![0.0; 4].into(),
            strat_sum: vec![0.5; 4].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: flop.clone().into(),
            id: 0,
            locked: false,
            pio: Some(Box::new(crate::tree::PioNode { v4: Some(Box::new(crate::tree::V4Small {
                front_word: vec![7, 8],
                front_byte: vec![9, 9],
                anchor_word: vec![3, 4],
                anchor_byte: vec![5, 5],
                bf: vec![1, 2, 3, 4],
                g: 6.0,
            })), ..Default::default() })),
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
        };
        v4_set_strategy_pack(&mut node, &hands, 0, &[0.0, 1.0]);
        v4_set_strategy_pack(&mut node, &hands, 1, &[1.0, 0.0]);
        let v4 = node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert_eq!(v4.front_word, vec![0, 0]);
        assert_eq!(v4.anchor_word, vec![0, 0]);
        assert_eq!(v4.front_byte, vec![1, 0]);
        assert_eq!(v4.anchor_byte, vec![1, 0]);
        assert_eq!(v4.bf, vec![1, 2, 3, 4]);
        assert_eq!(v4.g.to_bits(), 6.0f32.to_bits());

        let mut three = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 3].into(),
            children: Default::default(),
            regrets: vec![0.0; 6].into(),
            strat_sum: vec![0.25; 6].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: flop.into(),
            id: 0,
            locked: false,
            pio: Some(Box::new(crate::tree::PioNode { v4: Some(Box::new(crate::tree::V4Small {
                front_word: vec![1; 4],
                front_byte: vec![9, 9],
                anchor_word: vec![2; 4],
                anchor_byte: vec![8, 8],
                bf: vec![9; 6],
                g: 3.0,
            })), ..Default::default() })),
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
        };
        v4_set_strategy_pack(&mut three, &hands, 0, &[0.2, 0.1, 0.7]);
        v4_set_strategy_pack(&mut three, &hands, 1, &[0.4, 0.4, 0.1]);
        let w02 = pack_prob(0.2);
        let w01 = pack_prob(0.1);
        let w04 = pack_prob(0.4);
        let v4 = three.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert_eq!(v4.front_word[0], w02);
        assert_eq!(v4.front_word[2], w01);
        assert_eq!(v4.anchor_word[0], w02);
        assert_eq!(v4.anchor_word[2], w01);
        assert_eq!(v4.front_byte[0], 2);
        assert_eq!(v4.anchor_byte[0], 2);
        assert_eq!(v4.front_word[1], w04);
        assert_eq!(v4.front_word[3], w01);
        assert_eq!(v4.anchor_word[1], w04);
        assert_eq!(v4.anchor_word[3], w01);
        assert_eq!(v4.front_byte[1], 0);
        assert_eq!(v4.anchor_byte[1], 0);
        assert_eq!(v4.bf, vec![9; 6]);
        assert_eq!(v4.g.to_bits(), 3.0f32.to_bits());

        let river = parse_board("KcQd7h4s2c").unwrap();
        let ks = crate::cards::parse_card("Ks").unwrap();
        let kd = crate::cards::parse_card("Kd").unwrap();
        let kc = crate::cards::parse_card("Kc").unwrap();
        let live = crate::cards::combo_index(ks, kd);
        let blocked = crate::cards::combo_index(kc, kd);
        let pos = crate::eval::river_strength_pos(&river);
        assert!(live >= 1081);
        assert!((pos[live] as usize) < 1081);
        assert_eq!(pos[blocked], u16::MAX);
        let river_hands = [(ks, kd), (kc, kd)];
        let mut river_node = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 2].into(),
            children: Default::default(),
            regrets: vec![0.0; 4].into(),
            strat_sum: vec![0.5; 4].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: river.into(),
            id: 0,
            locked: false,
            pio: Some(Box::new(crate::tree::PioNode { v4: Some(Box::new(crate::tree::V4Small {
                front_word: vec![7, 8],
                front_byte: vec![9, 9],
                anchor_word: vec![3, 4],
                anchor_byte: vec![5, 5],
                bf: vec![1, 2, 3, 4],
                g: 1.5,
            })), ..Default::default() })),
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
        };
        v4_set_strategy_pack(&mut river_node, &river_hands, 0, &[0.0, 1.0]);
        v4_set_strategy_pack(&mut river_node, &river_hands, 1, &[0.0, 1.0]);
        let v4 = river_node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert_eq!(v4.front_word[0], 0);
        assert_eq!(v4.anchor_word[0], 0);
        assert_eq!(v4.front_byte[0], 1);
        assert_eq!(v4.anchor_byte[0], 1);
        assert_eq!(v4.front_word[1], 8);
        assert_eq!(v4.anchor_word[1], 4);
        assert_eq!(v4.front_byte[1], 9);
        assert_eq!(v4.anchor_byte[1], 5);
        assert_eq!(v4.bf, vec![1, 2, 3, 4]);

        node.actions.truncate(1);
        node.strat_sum.truncate(2);
        let before = node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word.clone();
        v4_set_strategy_pack(&mut node, &hands, 0, &[1.0]);
        assert_eq!(node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word, before);
        if let Some(p) = node.pio.as_mut() {
            p.v4 = None;
        }
        v4_set_strategy_pack(&mut node, &hands, 0, &[0.0, 1.0]);
        assert!(node.pio.as_ref().is_none_or(|p| p.v4.is_none()));
    }

    /// `0x1401960c0`. Front and anchor get the source floats for every
    /// action except the last. `x` stays. The last `strat_sum` is `1 - sum`
    /// with no floor. A blocked river combo is not a lane.
    #[test]
    fn v4l_set_strategy_pack_writes_both_ends() {
        let flop = parse_board("KcQd7h").unwrap();
        let hands = [(1u8, 0u8), (3, 2)];
        let mut planes = vec![9.0f32; 8];
        planes[2] = 3.5;
        planes[4] = 4.5;
        let mut node = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 2].into(),
            children: Default::default(),
            regrets: vec![0.0; 4].into(),
            strat_sum: vec![0.5; 4].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: flop.clone().into(),
            id: 0,
            locked: false,
            pio: Some(Box::new(crate::tree::PioNode { v4_large: Some(Box::new(crate::tree::V4Large { planes })), ..Default::default() })),
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
        };
        assert!(v4l_set_strategy_pack(&mut node, &hands, 0, &[0.2, 0.9]));
        assert!(!v4l_set_strategy_pack(
            &mut node,
            &hands,
            1,
            &[0.8]
        ));
        let planes = &node.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        assert_eq!(planes[0].to_bits(), 0.2f32.to_bits());
        assert_eq!(planes[1].to_bits(), 9.0f32.to_bits());
        assert_eq!(planes[2].to_bits(), 3.5f32.to_bits());
        assert_eq!(planes[4].to_bits(), 4.5f32.to_bits());
        assert_eq!(planes[6].to_bits(), 0.2f32.to_bits());
        assert_eq!(planes[7].to_bits(), 9.0f32.to_bits());
        assert_eq!(node.strat_sum[0].to_bits(), 0.2f32.to_bits());
        assert_eq!(node.strat_sum[2].to_bits(), (1.0f32 - 0.2).to_bits());
        assert_eq!(node.strat_sum[1].to_bits(), 0.5f32.to_bits());

        let planes3 = vec![8.0f32; 7];
        let mut three = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 3].into(),
            children: Default::default(),
            regrets: vec![0.0; 3].into(),
            strat_sum: vec![0.25; 3].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: flop.into(),
            id: 0,
            locked: false,
            pio: Some(Box::new(crate::tree::PioNode { v4_large: Some(Box::new(crate::tree::V4Large { planes: planes3 })), ..Default::default() })),
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
        };
        assert!(v4l_set_strategy_pack(
            &mut three,
            &hands[..1],
            0,
            &[0.6, 0.6, 0.1]
        ));
        let planes3 = &three.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        assert_eq!(planes3[0].to_bits(), 0.6f32.to_bits());
        assert_eq!(planes3[5].to_bits(), 0.6f32.to_bits());
        assert_eq!(planes3[1].to_bits(), 0.6f32.to_bits());
        assert_eq!(planes3[6].to_bits(), 0.6f32.to_bits());
        assert_eq!(planes3[2].to_bits(), 8.0f32.to_bits());
        assert_eq!(planes3[3].to_bits(), 8.0f32.to_bits());
        assert_eq!(planes3[4].to_bits(), 8.0f32.to_bits());
        assert_eq!(three.strat_sum[0].to_bits(), 0.6f32.to_bits());
        assert_eq!(three.strat_sum[1].to_bits(), 0.6f32.to_bits());
        assert_eq!(
            three.strat_sum[2].to_bits(),
            (1.0f32 - (0.6 + 0.6)).to_bits()
        );

        let river = parse_board("KcQd7h4s2c").unwrap();
        let ks = crate::cards::parse_card("Ks").unwrap();
        let kd = crate::cards::parse_card("Kd").unwrap();
        let kc = crate::cards::parse_card("Kc").unwrap();
        let river_hands = [(ks, kd), (kc, kd)];
        let river_planes = vec![1.0f32; 8];
        let mut river_node = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 2].into(),
            children: Default::default(),
            regrets: vec![0.0; 4].into(),
            strat_sum: vec![0.5; 4].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: river.into(),
            id: 0,
            locked: false,
            pio: Some(Box::new(crate::tree::PioNode { v4_large: Some(Box::new(crate::tree::V4Large {
                planes: river_planes,
            })), ..Default::default() })),
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
        };
        assert!(v4l_set_strategy_pack(
            &mut river_node,
            &river_hands,
            0,
            &[0.25, 0.5]
        ));
        assert!(!v4l_set_strategy_pack(
            &mut river_node,
            &river_hands,
            1,
            &[0.25, 0.5]
        ));
        let river_planes = &river_node.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        assert_eq!(river_planes[0].to_bits(), 0.25f32.to_bits());
        assert_eq!(river_planes[1].to_bits(), 1.0f32.to_bits());
        assert_eq!(river_planes[6].to_bits(), 0.25f32.to_bits());
        assert_eq!(river_planes[7].to_bits(), 1.0f32.to_bits());
        assert_eq!(river_planes[2].to_bits(), 1.0f32.to_bits());
        assert_eq!(river_node.strat_sum[1].to_bits(), 0.5f32.to_bits());
        if let Some(p) = river_node.pio.as_mut() {
            p.v4_large = None;
        }
        assert!(!v4l_set_strategy_pack(
            &mut river_node,
            &river_hands,
            0,
            &[0.25, 0.5]
        ));
    }

    /// `0x14013ed30`. A nonzero mask byte copies that lane. A zero byte
    /// leaves it. Bit 0 copies every in-width lane, including over a zero
    /// mask. Bit 30 wins and does not touch the halfwords. A flag with
    /// neither bit stores nothing. One child stores nothing. A river combo
    /// past 1080 is still a lane when its strength position is inside 1081.
    /// A blocked combo is not.
    #[test]
    fn v4_lock_copy_snaps_the_anchor_onto_the_front() {
        let flop = parse_board("KcQd7h").unwrap();
        let hands = [(1u8, 0u8), (3, 2)];
        let lane0 = crate::cards::combo_index(1, 0);
        let mut mask = vec![0u8; 1326];
        mask[lane0] = 1;

        let mut pair = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 2].into(),
            children: Default::default(),
            regrets: vec![0.0; 4].into(),
            strat_sum: vec![0.25; 4].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: flop.clone().into(),
            id: 0,
            locked: false,
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
            pio: Some(Box::new(crate::tree::PioNode { combo_lock: Some(mask.clone()), v4: Some(Box::new(crate::tree::V4Small {
                front_word: vec![0, 0],
                front_byte: vec![0, 1],
                anchor_word: vec![65535, 100],
                anchor_byte: vec![0, 1],
                bf: vec![9, 8, 7, 6],
                g: 4.0,
            })), ..Default::default() })),
        };
        v4_lock_copy(&mut pair, &hands, 0x8000_0000);
        let v4 = pair.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert_eq!(v4.front_word[0], 65535);
        assert_eq!(v4.front_byte[0], 0);
        assert_eq!(v4.front_word[1], 0);
        assert_eq!(v4.front_byte[1], 1);
        assert_eq!(v4.bf, vec![9, 8, 7, 6]);
        assert_eq!(v4.g.to_bits(), 4.0f32.to_bits());
        let (w0, w1) = decode_pair(65535, 0);
        assert_eq!(pair.strat_sum[0].to_bits(), w0.to_bits());
        assert_eq!(pair.strat_sum[2].to_bits(), w1.to_bits());
        assert_eq!(pair.strat_sum[1].to_bits(), 0.25f32.to_bits());
        assert_eq!(pair.strat_sum[3].to_bits(), 0.25f32.to_bits());

        pair.locked = true;
        pair.pio.get_or_insert_with(Default::default).combo_lock = Some(vec![0; 1326]);
        v4_lock_copy(&mut pair, &hands, 0x8000_0000);
        let v4 = pair.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert_eq!(v4.front_word, vec![65535, 100]);
        assert_eq!(v4.front_byte, vec![0, 1]);
        let (a0, a1) = decode_pair(100, 1);
        assert_eq!(pair.strat_sum[1].to_bits(), a0.to_bits());
        assert_eq!(pair.strat_sum[3].to_bits(), a1.to_bits());

        let mut three = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 3].into(),
            children: Default::default(),
            regrets: vec![0.0; 6].into(),
            strat_sum: vec![0.25; 6].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: flop.into(),
            id: 0,
            locked: false,
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
            pio: Some(Box::new(crate::tree::PioNode { combo_lock: Some(mask), v4: Some(Box::new(crate::tree::V4Small {
                front_word: vec![1, 2, 3, 4],
                front_byte: vec![1, 2],
                anchor_word: vec![100, 200, 300, 400],
                anchor_byte: vec![0, 1],
                bf: vec![9; 6],
                g: 4.0,
            })), ..Default::default() })),
        };
        // front is action-major: k * n + h. Anchor the same.
        v4_lock_copy(&mut three, &hands, 0x8000_0000);
        let v4 = three.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert_eq!(v4.front_word[0], 100);
        assert_eq!(v4.front_word[1], 2);
        assert_eq!(v4.front_word[2], 300);
        assert_eq!(v4.front_word[3], 4);
        assert_eq!(v4.front_byte, vec![0, 2]);
        assert_eq!(v4.bf, vec![9; 6]);
        let mut expect = [0.0f32; 3];
        decode_wide(&[100, 300], 0, &mut expect);
        assert_eq!(three.strat_sum[0].to_bits(), expect[0].to_bits());
        assert_eq!(three.strat_sum[2].to_bits(), expect[1].to_bits());
        assert_eq!(three.strat_sum[4].to_bits(), expect[2].to_bits());
        assert_eq!(three.strat_sum[1].to_bits(), 0.25f32.to_bits());

        let mut planes = vec![0.0f32; 8];
        planes[0] = 0.9;
        planes[1] = 0.8;
        planes[2] = 3.0;
        planes[3] = 4.0;
        planes[4] = 5.0;
        planes[5] = 6.0;
        planes[6] = 1.2;
        planes[7] = 0.3;
        let mut large = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 2].into(),
            children: Default::default(),
            regrets: vec![0.0; 4].into(),
            strat_sum: vec![0.25; 4].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: parse_board("KcQd7h").unwrap().into(),
            id: 0,
            locked: true,
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
            pio: Some(Box::new(crate::tree::PioNode { combo_lock: Some(vec![0; 1326]), v4: Some(Box::new(crate::tree::V4Small {
                front_word: vec![1, 1],
                front_byte: vec![0, 0],
                anchor_word: vec![65535, 65535],
                anchor_byte: vec![0, 0],
                bf: vec![0; 4],
                g: 0.0,
            })), v4_large: Some(Box::new(crate::tree::V4Large { planes })), ..Default::default() })),
        };
        v4_lock_copy(&mut large, &hands, 0x4000_0000 | 0x8000_0000);
        let planes = &large.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        assert_eq!(planes[0].to_bits(), 1.2f32.to_bits());
        assert_eq!(planes[1].to_bits(), 0.3f32.to_bits());
        assert_eq!(planes[2].to_bits(), 3.0f32.to_bits());
        assert_eq!(planes[3].to_bits(), 4.0f32.to_bits());
        assert_eq!(planes[4].to_bits(), 5.0f32.to_bits());
        assert_eq!(planes[5].to_bits(), 6.0f32.to_bits());
        assert_eq!(large.strat_sum[0].to_bits(), 1.2f32.to_bits());
        assert_eq!(large.strat_sum[2].to_bits(), (1.0f32 - 1.2).to_bits());
        assert_eq!(large.strat_sum[1].to_bits(), 0.3f32.to_bits());
        assert_eq!(large.strat_sum[3].to_bits(), (1.0f32 - 0.3).to_bits());
        assert_eq!(large.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word, vec![1, 1]);

        let mut planes3 = vec![0.0f32; 7];
        planes3[0] = 0.9;
        planes3[1] = 0.8;
        planes3[2] = 7.0;
        planes3[3] = 8.0;
        planes3[4] = 9.0;
        planes3[5] = 0.2;
        planes3[6] = 0.4;
        let mut large3 = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 3].into(),
            children: Default::default(),
            regrets: vec![0.0; 3].into(),
            strat_sum: vec![0.25; 3].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: parse_board("KcQd7h").unwrap().into(),
            id: 0,
            locked: true,
            pio: Some(Box::new(crate::tree::PioNode { v4_large: Some(Box::new(crate::tree::V4Large { planes: planes3 })), ..Default::default() })),
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
        };
        v4_lock_copy(&mut large3, &hands[..1], 0x4000_0000);
        let planes3 = &large3.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        assert_eq!(planes3[0].to_bits(), 0.2f32.to_bits());
        assert_eq!(planes3[1].to_bits(), 0.4f32.to_bits());
        assert_eq!(planes3[2].to_bits(), 7.0f32.to_bits());
        assert_eq!(planes3[3].to_bits(), 8.0f32.to_bits());
        assert_eq!(planes3[4].to_bits(), 9.0f32.to_bits());
        assert_eq!(large3.strat_sum[0].to_bits(), 0.2f32.to_bits());
        assert_eq!(large3.strat_sum[1].to_bits(), 0.4f32.to_bits());
        assert_eq!(large3.strat_sum[2].to_bits(), (1.0f32 - (0.2 + 0.4)).to_bits());

        if let Some(p) = large.pio.as_mut() {

            p.v4 = None;

        }
        large.locked = true;
        large.strat_sum = vec![0.25; 2].into();
        large.actions.truncate(1);
        let before = large.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes.clone();
        v4_lock_copy(&mut large, &hands[..1], 0x4000_0000);
        assert_eq!(large.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes, before);
        assert_eq!(large.strat_sum, vec![0.25; 2]);

        let front = three.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word.clone();
        three.locked = true;
        if let Some(p) = three.pio.as_mut() {
            p.combo_lock = None;
        }
        v4_lock_copy(&mut three, &hands, 0x0100_0000);
        assert_eq!(three.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word, front);
        if let Some(p) = three.pio.as_mut() {
            p.v4 = None;
        }
        three.strat_sum = vec![0.25; 6].into();
        v4_lock_copy(&mut three, &hands, 0x8000_0000);
        assert!(three.pio.as_ref().is_none_or(|p| p.v4.is_none()));
        assert_eq!(three.strat_sum, vec![0.25; 6]);

        let river = parse_board("KcQd7h4s2c").unwrap();
        let ks = crate::cards::parse_card("Ks").unwrap();
        let kd = crate::cards::parse_card("Kd").unwrap();
        let kc = crate::cards::parse_card("Kc").unwrap();
        let live = crate::cards::combo_index(ks, kd);
        let blocked = crate::cards::combo_index(kc, kd);
        let pos = crate::eval::river_strength_pos(&river);
        assert!(live >= 1081);
        assert!((pos[live] as usize) < 1081);
        assert_eq!(pos[blocked], u16::MAX);
        let mut river_mask = vec![0u8; 1081];
        river_mask[pos[live] as usize] = 7;
        let river_hands = [(ks, kd), (kc, kd)];
        let mut river_node = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 2].into(),
            children: Default::default(),
            regrets: vec![0.0; 4].into(),
            strat_sum: vec![0.25; 4].into(),
            pot: 100.0,
            invested: [0.0, 0.0],
            board: river.into(),
            id: 0,
            locked: false,
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
            pio: Some(Box::new(crate::tree::PioNode { combo_lock: Some(river_mask), v4: Some(Box::new(crate::tree::V4Small {
                front_word: vec![0, 0],
                front_byte: vec![0, 0],
                anchor_word: vec![65535, 50],
                anchor_byte: vec![1, 0],
                bf: vec![1, 2, 3, 4],
                g: 1.5,
            })), ..Default::default() })),
        };
        v4_lock_copy(&mut river_node, &river_hands, 0x8000_0000);
        let v4 = river_node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert_eq!(v4.front_word[0], 65535);
        assert_eq!(v4.front_byte[0], 1);
        assert_eq!(v4.front_word[1], 0);
        assert_eq!(v4.front_byte[1], 0);
        assert_eq!(v4.bf, vec![1, 2, 3, 4]);
        let (r0, r1) = decode_pair(65535, 1);
        assert_eq!(river_node.strat_sum[0].to_bits(), r0.to_bits());
        assert_eq!(river_node.strat_sum[2].to_bits(), r1.to_bits());
        assert_eq!(river_node.strat_sum[1].to_bits(), 0.25f32.to_bits());
    }

    /// Tiny deterministic generator, so the test needs no dependencies.
    fn rng(seed: &mut u64) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Naive O(n^2) reference: every compatible pair, compared with the evaluator directly.
    fn naive(
        g: &Game,
        trav: usize,
        reach_o: &[f32],
        pot: f64,
        inv: f64,
        board: &[Card],
        fold_u: Option<f64>,
    ) -> Vec<f64> {
        let opp = 1 - trav;
        g.t.hands[trav]
            .iter()
            .map(|&(a, b)| {
                if board.contains(&a) || board.contains(&b) {
                    return f64::NAN;
                }
                let mut v = 0.0;
                for (j, &(c, d)) in g.t.hands[opp].iter().enumerate() {
                    if [a, b].contains(&c)
                        || [a, b].contains(&d)
                        || board.contains(&c)
                        || board.contains(&d)
                    {
                        continue;
                    }
                    let r = reach_o[j] as f64;
                    if let Some(u) = fold_u {
                        v += u * r;
                        continue;
                    }
                    let mut x = board.to_vec();
                    x.extend([a, b]);
                    let mut y = board.to_vec();
                    y.extend([c, d]);
                    let (sx, sy) = (eval(&x), eval(&y));
                    v += r * if sx > sy {
                        pot + inv
                    } else if sx < sy {
                        -inv
                    } else {
                        pot / 2.0
                    };
                }
                v
            })
            .collect()
    }

    #[test]
    fn showdown_and_fold_match_brute_force() {
        let mut seed = 0x9E3779B97F4A7C15u64;
        for (k, b) in [
            "Kc Qd 7h 4s 2c",
            "Ah Kh Qh Jh 2c",
            "7s 7d 7c 2h 2d",
            "9c 8d 7h 6s 2c",
            "As Ad Ks Kd Qc",
        ]
        .iter()
        .enumerate()
        {
            let board = parse_board(b).unwrap();
            let cfg = TreeConfig {
                board: board.clone(),
                pot: 40.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            // Wide ranges with random weights; the same combos on both sides exercise `same`.
            let mut r0 = Range::default();
            let mut r1 = Range::default();
            for i in 0..r0.0.len() {
                r0.0[i] = if rng(&mut seed) < 0.6 {
                    rng(&mut seed)
                } else {
                    0.0
                };
                r1.0[i] = if rng(&mut seed) < 0.6 {
                    rng(&mut seed)
                } else {
                    0.0
                };
            }
            let g = Game::new(cfg, [&r0, &r1]).unwrap();
            let Node::Showdown { table, .. } = &g.root else {
                // No bets configured: root is OOP's check node; walk check-check to the showdown.
                let Node::Action(a) = &g.root else { panic!() };
                let Node::Action(b2) = &a.children[0] else {
                    panic!()
                };
                let Node::Showdown { table, .. } = &b2.children[0] else {
                    panic!("no showdown")
                };
                for trav in 0..2 {
                    let reach: Vec<f32> =
                        g.t.hands[1 - trav].iter().map(|_| rng(&mut seed)).collect();
                    let inv = 3.0 * k as f64;
                    let fast = showdown_values(&g.t, table, trav, &reach, 40.0, inv);
                    let slow = naive(&g, trav, &reach, 40.0, inv, &board, None);
                    for (h, (x, y)) in fast.iter().zip(&slow).enumerate() {
                        if !y.is_nan() {
                            assert!(
                                (x - y).abs() < 1e-6 * (1.0 + y.abs()),
                                "{b} trav {trav} hand {h}: {x} vs {y}"
                            );
                        }
                    }
                    let fast = fold_values(&g.t, trav, &reach, 7.5);
                    let slow = naive(&g, trav, &reach, 40.0, inv, &board, Some(7.5));
                    for (x, y) in fast.iter().zip(&slow) {
                        if !y.is_nan() {
                            assert!(
                                (x - y).abs() < 1e-6 * (1.0 + y.abs()),
                                "{b} fold: {x} vs {y}"
                            );
                        }
                    }
                }
                continue;
            };
            let _ = table;
            unreachable!("a tree without bets starts with a decision");
        }
    }

    /// Check-check showdown, KK vs QQ. Rake is `min(pot * fraction, cap)` taken from the winner.
    #[test]
    fn rake_comes_out_of_the_winner() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let ev = g.ev();
        assert!((ev[0] - 100.0).abs() < 1e-6, "{ev:?}");
        assert!(ev[1].abs() < 1e-6, "{ev:?}");
        g.rake_fraction = 0.25;
        g.rake_cap = 10.0;
        let ev = g.ev();
        assert!((ev[0] - 90.0).abs() < 1e-6, "{ev:?}");
        assert!(ev[1].abs() < 1e-6, "{ev:?}");
        // Uncalled chips are outside the raked pot: 2 * min(50, 0) + 100 = 100.
        let uncalled = Rake {
            fraction: 0.25,
            cap: 10.0,
        }
        .taken(100.0, [50.0, 0.0]);
        assert!((uncalled - 10.0).abs() < 1e-9);
        // Called pot: 2 * 40 + 20 = 100, half of that is inside the cap.
        let called = Rake {
            fraction: 0.5,
            cap: 1000.0,
        }
        .taken(20.0, [40.0, 40.0]);
        assert!((called - 50.0).abs() < 1e-9);
        // A zero fraction still takes the min, so a negative cap is the rake.
        let neg = Rake {
            fraction: 0.0,
            cap: -3.0,
        }
        .taken(100.0, [0.0, 0.0]);
        assert!((neg + 3.0).abs() < 1e-9);
    }

    /// `set_equal_strats` on `auto`: every live lane becomes the even
    /// halfword row. A live combo past 1080 is still a lane. A locked
    /// node stays, a nonzero mask byte stays, and `bf` is not cleared.
    #[test]
    fn v4_equal_tree_stores_the_even_row() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let n = g.t.hands[0].len();
        let n_act = 3;
        let mut row = vec![1.0 / n_act as f32; n_act];
        v4_set_strategy_hand(&mut row);
        assert_ne!(row[0].to_bits(), (1.0f32 / 3.0).to_bits());
        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            assert_eq!(a.actions.len(), n_act);
            a.strat_sum.fill(0.0);
            for h in 0..n {
                a.strat_sum[n + h] = 1.0;
            }
            let mut v4 = v4_fresh(n, n_act);
            v4.front_word.fill(1);
            v4.front_byte.fill(1);
            v4.anchor_word.fill(1);
            v4.anchor_byte.fill(1);
            v4.bf.fill(7);
            a.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4));
        }
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root");
            };
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child");
            };
            ipn.locked = true;
            ipn.strat_sum.fill(0.25);
        }
        let frozen = {
            let Node::Action(root) = &g.root else {
                panic!("root");
            };
            let Node::Action(ipn) = &root.children[1] else {
                panic!("bet child");
            };
            ipn.strat_sum.clone()
        };
        v4_set_equal_tree(&mut g.root, &g.t.hands);
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert!(v4.bf.iter().all(|&x| x == 7));
        let find = |c1: u8, c2: u8| {
            g.t.hands[0]
                .iter()
                .position(|&h| h == (c1, c2) || h == (c2, c1))
                .unwrap()
        };
        let kd_kh = find(45, 46);
        let kd_ks = find(45, 47);
        for k in 0..n_act {
            assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), row[k].to_bits());
            assert_eq!(a.strat_sum[k * n + kd_ks].to_bits(), row[k].to_bits());
        }
        let n_word = n_act - 1;
        let w = pack_prob(1.0 / n_act as f32);
        for k in 0..n_word {
            assert_eq!(v4.front_word[k * n + kd_kh], w);
            assert_eq!(v4.anchor_word[k * n + kd_kh], w);
            assert_eq!(v4.front_word[k * n + kd_ks], w);
            assert_eq!(v4.anchor_word[k * n + kd_ks], w);
        }
        assert_eq!(v4.front_byte[kd_kh], 0);
        assert_eq!(v4.anchor_byte[kd_kh], 0);
        assert_eq!(v4.front_byte[kd_ks], 0);
        assert_eq!(v4.anchor_byte[kd_ks], 0);
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        assert_eq!(ipn.strat_sum, frozen);

        // A nonzero mask byte keeps the halfword row. A zero byte takes the fill.
        // On a river the byte is the strength position.
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root");
            };
            let mut mask = vec![1u8; NUM_COMBOS];
            let pos = river_strength_pos(&root.board);
            mask[pos[combo_index(45, 46)] as usize] = 0;
            root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
            root.strat_sum.fill(0.25);
            let mut v4 = v4_fresh(n, n_act);
            v4.front_word.fill(1);
            v4.front_byte.fill(1);
            v4.anchor_word.fill(1);
            v4.anchor_byte.fill(1);
            v4.bf.fill(7);
            root.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4));
        }
        v4_set_equal_tree(&mut g.root, &g.t.hands);
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        for k in 0..n_act {
            assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), row[k].to_bits());
            assert_eq!(a.strat_sum[k * n + kd_ks].to_bits(), 0.25f32.to_bits());
        }
        let kh_ks = find(46, 47);
        for k in 0..n_act {
            assert_eq!(a.strat_sum[k * n + kh_ks].to_bits(), 0.25f32.to_bits());
        }
        for k in 0..n_word {
            assert_eq!(v4.front_word[k * n + kd_kh], w);
            assert_eq!(v4.anchor_word[k * n + kd_kh], w);
            assert_eq!(v4.front_word[k * n + kh_ks], 1);
        }
        assert_eq!(v4.front_byte[kd_kh], 0);
        assert_eq!(v4.front_byte[kh_ks], 1);
        assert!(v4.bf.iter().all(|&x| x == 7));

        // Flop width is 1326 and the mask byte is the combo index. The
        // river mask above keeps KhKs because its strength byte is 1.
        let flop = parse_board("Kc Qd 7h").unwrap();
        let mut flop_cfg = TreeConfig {
            board: flop,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        flop_cfg.sizes[0][0].bet = vec![50.0, 100.0];
        let mut fg = Game::new(flop_cfg, [&oop, &ip]).unwrap();
        let flop_n = fg.t.hands[0].len();
        let flop_at = |c1: u8, c2: u8| {
            fg.t.hands[0]
                .iter()
                .position(|&h| h == (c1, c2) || h == (c2, c1))
                .unwrap()
        };
        let f_kh = flop_at(45, 46);
        let f_ks = flop_at(45, 47);
        assert!(combo_index(45, 47) < 1326);
        {
            let Node::Action(root) = &mut fg.root else {
                panic!("flop");
            };
            assert_eq!(root.actions.len(), n_act);
            assert_eq!(root.board.len(), 3);
            let mut mask = vec![1u8; NUM_COMBOS];
            mask[combo_index(45, 46)] = 0;
            root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
            root.strat_sum.fill(0.25);
            let mut v4 = v4_fresh(flop_n, n_act);
            v4.front_word.fill(1);
            v4.front_byte.fill(1);
            v4.anchor_word.fill(1);
            v4.anchor_byte.fill(1);
            v4.bf.fill(7);
            root.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4));
        }
        v4_set_equal_tree(&mut fg.root, &fg.t.hands);
        let Node::Action(a) = &fg.root else {
            panic!("flop");
        };
        let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        for k in 0..n_act {
            assert_eq!(a.strat_sum[k * flop_n + f_kh].to_bits(), row[k].to_bits());
            assert_eq!(a.strat_sum[k * flop_n + f_ks].to_bits(), 0.25f32.to_bits());
        }
        for k in 0..n_word {
            assert_eq!(v4.front_word[k * flop_n + f_kh], w);
            assert_eq!(v4.anchor_word[k * flop_n + f_kh], w);
            assert_eq!(v4.front_word[k * flop_n + f_ks], 1);
            assert_eq!(v4.anchor_word[k * flop_n + f_ks], 1);
        }
        assert_eq!(v4.front_byte[f_kh], 0);
        assert_eq!(v4.front_byte[f_ks], 1);
        assert!(v4.bf.iter().all(|&x| x == 7));
    }

    /// `0x140172220` on a fresh `auto` build. Two actions store 65535 and
    /// selector byte 0 in both copies. Three actions store the pack of
    /// `1/3`. A one-child decision stays null. A live combo past 1080 is
    /// still a lane. `bf` stays 0.
    #[test]
    fn v4_build_packs_the_even_row() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let Node::Action(before) = &g.root else {
            panic!("root");
        };
        assert!(before.pio.as_ref().is_none_or(|p| p.v4.is_none()));
        v4_install_build_payload(&mut g.root, &g.t.hands);
        let n = g.t.hands[0].len();
        let n_act = 3;
        let mut row = vec![1.0 / n_act as f32; n_act];
        v4_set_strategy_hand(&mut row);
        let find = |hands: &[(Card, Card)], c1: u8, c2: u8| {
            hands
                .iter()
                .position(|&h| h == (c1, c2) || h == (c2, c1))
                .unwrap()
        };
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        assert_eq!(a.actions.len(), n_act);
        assert!(a.regrets.iter().all(|&x| x == 0.0));
        let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert!(v4.bf.iter().all(|&x| x == 0));
        assert_eq!(v4.g.to_bits(), 0.0f32.to_bits());
        let kd_kh = find(&g.t.hands[0], 45, 46);
        let kd_ks = find(&g.t.hands[0], 45, 47);
        assert!(combo_index(45, 47) >= 1081);
        let n_word = n_act - 1;
        let w = pack_prob(1.0 / n_act as f32);
        for h in [kd_kh, kd_ks] {
            for k in 0..n_act {
                assert_eq!(a.strat_sum[k * n + h].to_bits(), row[k].to_bits());
            }
            for k in 0..n_word {
                assert_eq!(v4.front_word[k * n + h], w);
                assert_eq!(v4.anchor_word[k * n + h], w);
            }
            assert_eq!(v4.front_byte[h], 0);
            assert_eq!(v4.anchor_byte[h], 0);
        }
        let Node::Action(check) = &a.children[0] else {
            panic!("check");
        };
        assert_eq!(check.actions.len(), 1);
        assert!(check.pio.as_ref().is_none_or(|p| p.v4.is_none()));
        let Node::Action(face) = &a.children[1] else {
            panic!("bet");
        };
        assert_eq!(face.actions.len(), 2);
        let face_v4 = face.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        let qh = find(&g.t.hands[1], 42, 43);
        assert_eq!(face_v4.front_word[qh], 65535);
        assert_eq!(face_v4.anchor_word[qh], 65535);
        assert_eq!(face_v4.front_byte[qh], 0);
        assert_eq!(face_v4.anchor_byte[qh], 0);
        let ip_n = g.t.hands[1].len();
        assert_eq!(face.strat_sum[qh].to_bits(), 0.5f32.to_bits());
        assert_eq!(face.strat_sum[ip_n + qh].to_bits(), 0.5f32.to_bits());
        assert_eq!(v4_diff_lane_count(a), Some(1081));
        assert_eq!(v4_diff_lane_count(face), Some(1081));
    }

    /// `0x1400128d0` on the gathered river planes. KK against QQ has a
    /// positive dot, so `+0 / dot` is +0. Three treys that share 3c
    /// conflict on every pair, and every ace combo sits past the width,
    /// so both of those dots are +0 and the quotient is NaN. Six treys
    /// still have three card-disjoint pairings, so that dot stays positive.
    #[test]
    fn v4_river_line_quotient_dots_the_gathered_planes() {
        let quot = |oop: &str, ip: &str| {
            let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][2].bet = vec![100.0];
            let oop = Range::parse(oop).unwrap();
            let ip = Range::parse(ip).unwrap();
            let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
            v4_install_build_payload(&mut g.root, &g.t.hands);
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            v4_river_line_quotient(a, &g.t.hands).unwrap()
        };
        assert_eq!(quot("KK", "QQ").to_bits(), 0.0f64.to_bits());
        assert_eq!(quot("33", "33").to_bits(), 0.0f64.to_bits());
        assert!(quot("3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
        assert!(quot("AA", "AA").is_nan());
    }

    /// Streets 3 and 4 of `0x1400128d0` mask by the deal-record `+2`.
    /// AA against KK on `AcKd2h` leaves two ranks that share no card, so
    /// the dot is positive and `+0 / dot` is +0. Three treys that share
    /// 3c conflict on every pair, so that dot is +0 and the quotient is
    /// NaN. The turn table adds the fourth board card and the same two
    /// spots stay +0 and NaN.
    #[test]
    fn v4_flop_turn_line_quotient_dots_the_masked_planes() {
        let quot = |board: &str, street: usize, oop: &str, ip: &str| {
            let board = parse_board(board).unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][street].bet = vec![100.0];
            let oop = Range::parse(oop).unwrap();
            let ip = Range::parse(ip).unwrap();
            let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
            v4_install_build_payload(&mut g.root, &g.t.hands);
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            v4_flop_turn_line_quotient(a, &g.t.hands).unwrap()
        };
        assert_eq!(quot("Ac Kd 2h", 0, "AA", "KK").to_bits(), 0.0f64.to_bits());
        assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
        assert_eq!(
            quot("Ac Kd 2h 4s", 1, "AA", "KK").to_bits(),
            0.0f64.to_bits()
        );
        assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
    }

    /// A zero `original_pio` front dots to +0, so the quotient is NaN.
    /// `1/2` on AA against KK leaves a positive dot, and `+0 / dot` is +0.
    /// Three treys that share 3c conflict on every pair, so that dot stays
    /// +0. The turn table adds the fourth board card and the same spots
    /// stay NaN, +0, and NaN.
    #[test]
    fn original_pio_line_quotient_dots_the_loaded_front() {
        let quot = |board: &str, street: usize, oop: &str, ip: &str, fill: bool| {
            let board = parse_board(board).unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][street].bet = vec![100.0];
            let oop = Range::parse(oop).unwrap();
            let ip = Range::parse(ip).unwrap();
            let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
            if fill {
                let Node::Action(a) = &mut g.root else {
                    panic!("root");
                };
                let n = g.t.hands[a.player].len();
                for h in 0..n {
                    a.strat_sum[h] = 0.5;
                    a.strat_sum[n + h] = 0.5;
                }
            }
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            original_pio_line_quotient(a, &g.t.hands).unwrap()
        };
        assert!(quot("Ac Kd 2h", 0, "AA", "KK", false).is_nan());
        assert_eq!(
            quot("Ac Kd 2h", 0, "AA", "KK", true).to_bits(),
            0.0f64.to_bits()
        );
        assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s", true).is_nan());
        assert!(quot("Ac Kd 2h 4s", 1, "AA", "KK", false).is_nan());
        assert_eq!(
            quot("Ac Kd 2h 4s", 1, "AA", "KK", true).to_bits(),
            0.0f64.to_bits()
        );
        assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s", true).is_nan());
    }

    /// A zero `pio_cfr` regret block stores `1/count` on every lane. AA
    /// against KK leaves a positive dot, so `+0 / dot` is +0. Three treys
    /// that share 3c conflict on every pair, so that dot is +0 and the
    /// quotient is NaN. The turn table keeps the same two results.
    #[test]
    fn pio_cfr_line_quotient_dots_the_regret_share() {
        let quot = |board: &str, street: usize, oop: &str, ip: &str| {
            let board = parse_board(board).unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][street].bet = vec![100.0];
            let oop = Range::parse(oop).unwrap();
            let ip = Range::parse(ip).unwrap();
            let g = Game::new(cfg, [&oop, &ip]).unwrap();
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            pio_cfr_line_quotient(a, &g.t.hands).unwrap()
        };
        assert_eq!(
            quot("Ac Kd 2h", 0, "AA", "KK").to_bits(),
            0.0f64.to_bits()
        );
        assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
        assert_eq!(
            quot("Ac Kd 2h 4s", 1, "AA", "KK").to_bits(),
            0.0f64.to_bits()
        );
        assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
    }

    /// Two actions rebuild row 1, so a zero front still counts every lane.
    /// Three actions copy row 1, so an all-zero block counts nothing and
    /// one live pair counts that lane. A river is not a stored count.
    #[test]
    fn original_pio_diff_lane_count_keeps_a_two_action_front() {
        let count = |board: &str, street: usize, bets: &[f64]| {
            let board = parse_board(board).unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][street].bet = bets.to_vec();
            let oop = Range::parse("AA").unwrap();
            let ip = Range::parse("KK").unwrap();
            Game::new(cfg, [&oop, &ip]).unwrap()
        };
        let two = count("Ac Kd 2h", 0, &[100.0]);
        let Node::Action(a) = &two.root else { panic!("root") };
        assert_eq!(original_pio_diff_lane_count(a, &two.t.hands), Some(1326));
        let turn = count("Ac Kd 2h 4s", 1, &[100.0]);
        let Node::Action(a) = &turn.root else { panic!("root") };
        assert_eq!(original_pio_diff_lane_count(a, &turn.t.hands), Some(1326));

        let mut three = count("Ac Kd 2h", 0, &[50.0, 100.0]);
        let Node::Action(a) = &three.root else { panic!("root") };
        assert_eq!(original_pio_diff_lane_count(a, &three.t.hands), Some(0));
        let Node::Action(a) = &mut three.root else { panic!("root") };
        let n = three.t.hands[a.player].len();
        a.strat_sum[0] = 0.5;
        a.strat_sum[n] = 0.5;
        assert_eq!(original_pio_diff_lane_count(a, &three.t.hands), Some(1));

        let river = count("Kc Qd 7h 4s 2c", 2, &[100.0]);
        let Node::Action(a) = &river.root else { panic!("root") };
        assert_eq!(original_pio_diff_lane_count(a, &river.t.hands), None);
    }

    /// A zero regret block stores `1/count` on both rows, so every lane
    /// counts. One hand whose first two regrets are 0 and whose third is
    /// positive stores `+0` on both shares and drops. A river is not a
    /// stored count.
    #[test]
    fn pio_cfr_diff_lane_count_drops_a_zero_share() {
        let mut cfg = TreeConfig {
            board: parse_board("Ac Kd 2h").unwrap(),
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![100.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KK").unwrap();
        let g = Game::new(cfg, [&oop, &ip]).unwrap();
        let Node::Action(a) = &g.root else { panic!("root") };
        assert_eq!(pio_cfr_diff_lane_count(a, &g.t.hands), Some(1326));

        let mut cfg = TreeConfig {
            board: parse_board("Ac Kd 2h").unwrap(),
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![50.0, 100.0];
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let Node::Action(a) = &mut g.root else { panic!("root") };
        let n = g.t.hands[a.player].len();
        a.regrets[2 * n] = 1.0;
        assert_eq!(pio_cfr_diff_lane_count(a, &g.t.hands), Some(1325));

        let mut cfg = TreeConfig {
            board: parse_board("Kc Qd 7h 4s 2c").unwrap(),
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        let g = Game::new(cfg, [&oop, &ip]).unwrap();
        let Node::Action(a) = &g.root else { panic!("root") };
        assert_eq!(pio_cfr_diff_lane_count(a, &g.t.hands), None);
    }

    /// A zero `original_pio` front compares equal to 0, so every record
    /// skips and the reply is the newline. A stored `0.5` on an ace is a
    /// lane at or above 245 with a positive sum, so `ja` calls the
    /// printer. A deuce front stays below that lane. A river is not the
    /// stored width. A zero `pio_cfr` block stores `1/count` on action 0
    /// of every lane and takes the same `ja`.
    #[test]
    fn strategy_pp_stop_follows_the_loaded_action0() {
        let built = |board: &str, street: usize, bets: &[f64], oop: &str| {
            let board = parse_board(board).unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][street].bet = bets.to_vec();
            let oop = Range::parse(oop).unwrap();
            let ip = Range::parse("KK").unwrap();
            Game::new(cfg, [&oop, &ip]).unwrap()
        };
        let flop = built("Ac Kd 2h", 0, &[100.0], "AA");
        let Node::Action(a) = &flop.root else { panic!("root") };
        assert_eq!(
            original_pio_strategy_pp(a, &flop.t.hands),
            Some(StrategyPpStop::Newline)
        );
        assert_eq!(
            pio_cfr_strategy_pp(a, &flop.t.hands),
            Some(StrategyPpStop::Printf)
        );
        let turn = built("Ac Kd 2h 4s", 1, &[100.0], "AA");
        let Node::Action(a) = &turn.root else { panic!("root") };
        assert_eq!(
            original_pio_strategy_pp(a, &turn.t.hands),
            Some(StrategyPpStop::Newline)
        );

        let mut front = built("Ac Kd 2h", 0, &[100.0], "AA");
        let Node::Action(a) = &mut front.root else { panic!("root") };
        let (c1, c2) = front.t.hands[a.player][0];
        assert!(combo_index(c1, c2) >= 245);
        a.strat_sum[0] = 0.5;
        assert_eq!(
            original_pio_strategy_pp(a, &front.t.hands),
            Some(StrategyPpStop::Printf)
        );

        let mut low = built("Ac Kd Qh", 0, &[100.0], "22");
        let Node::Action(a) = &mut low.root else { panic!("root") };
        let (c1, c2) = low.t.hands[a.player][0];
        assert!(combo_index(c1, c2) < 245);
        a.strat_sum[0] = 0.5;
        assert_eq!(original_pio_strategy_pp(a, &low.t.hands), None);

        let river = built("Kc Qd 7h 4s 2c", 2, &[100.0], "AA");
        let Node::Action(a) = &river.root else { panic!("root") };
        assert_eq!(original_pio_strategy_pp(a, &river.t.hands), None);
        assert_eq!(pio_cfr_strategy_pp(a, &river.t.hands), None);
    }

    /// Bit 30's expand copies the anchor. An equal fill is `1/n` on every
    /// lane below the width, and two actions rebuild row 1 as `1 - anchor`.
    /// KK against QQ on this river, and AA against KK on the flop and the
    /// turn, leave a positive dot, so `+0 / dot` is +0. Three treys that
    /// share 3c conflict on every pair, and AA on this river sits past the
    /// width, so those dots are +0 and the quotient is NaN. A NaN anchor
    /// is not a finite expand.
    #[test]
    fn v4l_line_quotient_dots_the_anchor_planes() {
        let quot = |board: &str, street: usize, oop: &str, ip: &str| {
            let board = parse_board(board).unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][street].bet = vec![100.0];
            let oop = Range::parse(oop).unwrap();
            let ip = Range::parse(ip).unwrap();
            let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
            v4l_set_equal_tree(&mut g.root, &g.t.hands);
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            v4l_line_quotient(a, &g.t.hands).unwrap()
        };
        assert_eq!(
            quot("Kc Qd 7h 4s 2c", 2, "KK", "QQ").to_bits(),
            0.0f64.to_bits()
        );
        assert_eq!(quot("Kc Qd 7h 4s 2c", 2, "33", "33").to_bits(), 0.0f64.to_bits());
        assert!(quot("Kc Qd 7h 4s 2c", 2, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
        assert!(quot("Kc Qd 7h 4s 2c", 2, "AA", "AA").is_nan());
        assert_eq!(quot("Ac Kd 2h", 0, "AA", "KK").to_bits(), 0.0f64.to_bits());
        assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
        assert_eq!(
            quot("Ac Kd 2h 4s", 1, "AA", "KK").to_bits(),
            0.0f64.to_bits()
        );
        assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());

        let board = parse_board("Ac Kd 2h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![100.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KK").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        v4l_set_equal_tree(&mut g.root, &g.t.hands);
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        let n = g.t.hands[0].len();
        a.pio.as_mut().and_then(|p| p.v4_large.as_mut()).unwrap().planes[(2 * 2 - 1) * n] = f32::NAN;
        assert!(v4l_line_quotient(a, &g.t.hands).is_none());
    }

    /// Two actions count every lane below the width: row 1 is `1 - anchor`.
    /// Three actions drop a lane only when both anchors on it are `+0`.
    #[test]
    fn v4l_diff_lane_count_drops_a_zero_pair() {
        let board = parse_board("Ac Kd 2h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![50.0, 100.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KK").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        v4l_set_equal_tree(&mut g.root, &g.t.hands);
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        let width = hand_width(&a.board) as u32;
        assert_eq!(v4l_diff_lane_count(a, &g.t.hands), Some(width));
        let n = g.t.hands[0].len();
        let n_act = a.actions.len();
        assert!(n_act >= 3);
        let planes = &mut a.pio.as_mut().and_then(|p| p.v4_large.as_mut()).unwrap().planes;
        planes[(2 * n_act - 1) * n] = 0.0;
        planes[2 * n_act * n] = 0.0;
        assert_eq!(v4l_diff_lane_count(a, &g.t.hands), Some(width - 1));
    }

    /// `0x1401881a0` writes action 0 at `dest + 4 * L`. A fresh two-action
    /// pack is `decode_pair(65535, 0)`, which is 0.5. A river `L` is the
    /// strength position: KK sits past lane 168, and a weak `35` inside
    /// that window becomes 1 when its word is cleared. A flop `L` is the
    /// combo index, so clearing `2d2c` moves lane 0 only.
    #[test]
    fn v4_action0_class_lanes_reads_the_expanded_row() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board: board.clone(),
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        v4_install_build_payload(&mut g.root, &g.t.hands);
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        let fresh = v4_action0_class_lanes(a, &g.t.hands).unwrap();
        assert!(fresh.iter().all(|v| v.to_bits() == 0.5f32.to_bits()));
        let pos = crate::eval::river_strength_pos(&a.board);
        let (c1, c2) = g.t.hands[0][0];
        let at = pos[combo_index(c1, c2)] as usize;
        // KK is near the strong end. Weakest-first puts it outside 0..168,
        // so clearing it must not move a class lane.
        assert!(at >= 169, "strength lane {at}");
        let v4 = a.pio.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
        v4.front_word[0] = 0;
        v4.front_byte[0] = 0;
        let lanes = v4_action0_class_lanes(a, &g.t.hands).unwrap();
        assert!(lanes.iter().all(|v| v.to_bits() == 0.5f32.to_bits()));

        let mut cfg = TreeConfig {
            board: board.clone(),
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        let oop = Range::parse("35o").unwrap();
        let ip = Range::parse("KK").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        v4_install_build_payload(&mut g.root, &g.t.hands);
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        let pos = crate::eval::river_strength_pos(&a.board);
        let h = g.t.hands[0]
            .iter()
            .position(|&(x, y)| (pos[combo_index(x, y)] as usize) < 169)
            .expect("a weak 35");
        let (x, y) = g.t.hands[0][h];
        let at = pos[combo_index(x, y)] as usize;
        let v4 = a.pio.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
        v4.front_word[h] = 0;
        v4.front_byte[h] = 0;
        let lanes = v4_action0_class_lanes(a, &g.t.hands).unwrap();
        assert_eq!(lanes[at].to_bits(), 1.0f32.to_bits());
        let other = if at == 0 { 1 } else { 0 };
        assert_eq!(lanes[other].to_bits(), 0.5f32.to_bits());

        let flop = parse_board("Ac Kd 2h").unwrap();
        let mut cfg = TreeConfig {
            board: flop,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![100.0];
        let oop = Range::parse("22").unwrap();
        let ip = Range::parse("KK").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        v4_install_build_payload(&mut g.root, &g.t.hands);
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        let h = g.t.hands[0]
            .iter()
            .position(|&(x, y)| combo_index(x, y) == 0)
            .unwrap();
        let v4 = a.pio.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
        v4.front_word[h] = 0;
        v4.front_byte[h] = 0;
        let lanes = v4_action0_class_lanes(a, &g.t.hands).unwrap();
        assert_eq!(lanes[0].to_bits(), 1.0f32.to_bits());
        assert_eq!(lanes[1].to_bits(), 0.5f32.to_bits());
    }

    /// `set_equal_strats` on `v4_large`: every live lane becomes f32 `1/n`
    /// on the front, the anchor, and every `strat_sum` action, and `x` is 0.
    /// A live combo past 1080 is still a lane. A lock zeros `x` only.
    /// A nonzero mask byte keeps the front, the anchor, and `strat_sum`.
    #[test]
    fn v4l_equal_tree_fills_front_and_anchor() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board: board.clone(),
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let n = g.t.hands[0].len();
        let n_act = 3;
        let share = 1.0f32 / n_act as f32;
        let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
            hands
                .iter()
                .position(|&h| h == (c1, c2) || h == (c2, c1))
                .unwrap()
        };
        let kd_kh = find(&g.t.hands[0], 45, 46);
        let kd_ks = find(&g.t.hands[0], 45, 47);
        assert!(combo_index(45, 46) < 1081);
        assert!(combo_index(45, 47) >= 1081);

        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            assert_eq!(a.actions.len(), n_act);
            a.strat_sum.fill(0.0);
            for h in 0..n {
                a.strat_sum[n + h] = 1.0;
            }
            a.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(n, n_act)));
        }
        let ip_before = {
            let Node::Action(root) = &mut g.root else {
                panic!("root");
            };
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child");
            };
            assert!(ipn.actions.len() >= 2);
            ipn.strat_sum.fill(0.2);
            ipn.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(g.t.hands[1].len(), ipn.actions.len())));
            ipn.strat_sum.clone()
        };
        v4l_set_equal_tree(&mut g.root, &g.t.hands);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            let planes = &a.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
            assert_hand_filled(planes, &a.strat_sum, n_act, n, kd_kh, share);
            assert_hand_filled(planes, &a.strat_sum, n_act, n, kd_ks, share);
            let Node::Action(ipn) = &a.children[1] else {
                panic!("bet child");
            };
            let ip_n = g.t.hands[1].len();
            let ip_act = ipn.actions.len();
            let ip_share = 1.0f32 / ip_act as f32;
            let qh_qs = find(&g.t.hands[1], 42, 43);
            assert_hand_filled(
                &ipn.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes,
                &ipn.strat_sum,
                ip_act,
                ip_n,
                qh_qs,
                ip_share,
            );
            assert_ne!(ipn.strat_sum, ip_before);
        }

        // A locked node zeros `x` on every live lane, including a combo past 1080.
        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = true;
            a.pio.get_or_insert_with(Default::default).combo_lock = Some(vec![0; NUM_COMBOS]);
            a.strat_sum.fill(0.25);
            a.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(n, n_act)));
        }
        v4l_set_equal_tree(&mut g.root, &g.t.hands);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            let planes = &a.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
            assert!(a.strat_sum.iter().all(|&x| x == 0.25));
            assert_eq!(planes[kd_kh].to_bits(), 0.9f32.to_bits());
            assert_eq!(
                planes[(2 * n_act - 1) * n + kd_kh].to_bits(),
                0.7f32.to_bits()
            );
            assert_eq!(planes[(n_act - 1) * n + kd_kh].to_bits(), 0);
            assert_eq!(planes[kd_ks].to_bits(), 0.9f32.to_bits());
            assert_eq!(
                planes[(2 * n_act - 1) * n + kd_ks].to_bits(),
                0.7f32.to_bits()
            );
            assert_eq!(planes[(n_act - 1) * n + kd_ks].to_bits(), 0);
            assert_eq!(a.strat_sum[kd_ks].to_bits(), 0.25f32.to_bits());
        }

        // Nonzero mask bytes keep the front, the anchor, and `strat_sum`.
        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = false;
            let mut mask = vec![0u8; NUM_COMBOS];
            let pos = river_strength_pos(&a.board);
            mask[pos[combo_index(45, 46)] as usize] = 1;
            a.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
            a.strat_sum.fill(0.25);
            a.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(n, n_act)));
        }
        v4l_set_equal_tree(&mut g.root, &g.t.hands);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            let planes = &a.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
            assert_eq!(planes[kd_kh].to_bits(), 0.9f32.to_bits());
            assert_eq!(
                planes[(2 * n_act - 1) * n + kd_kh].to_bits(),
                0.7f32.to_bits()
            );
            assert_eq!(a.strat_sum[kd_kh].to_bits(), 0.25f32.to_bits());
            assert_eq!(planes[(n_act - 1) * n + kd_kh].to_bits(), 0);
            let kh_ks = find(&g.t.hands[0], 46, 47);
            assert!(combo_index(46, 47) >= 1081);
            assert_hand_filled(planes, &a.strat_sum, n_act, n, kh_ks, share);
        }
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root");
            };
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child");
            };
            let ip_n = g.t.hands[1].len();
            let ip_act = ipn.actions.len();
            let mut mask = vec![1u8; NUM_COMBOS];
            let pos = river_strength_pos(&ipn.board);
            mask[pos[combo_index(42, 43)] as usize] = 0;
            ipn.locked = false;
            ipn.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
            ipn.strat_sum.fill(0.2);
            ipn.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(ip_n, ip_act)));
        }
        v4l_set_equal_tree(&mut g.root, &g.t.hands);
        {
            let Node::Action(root) = &g.root else {
                panic!("root");
            };
            let Node::Action(ipn) = &root.children[1] else {
                panic!("bet child");
            };
            let ip_n = g.t.hands[1].len();
            let ip_act = ipn.actions.len();
            let qh_qs = find(&g.t.hands[1], 42, 43);
            let qc_qh = find(&g.t.hands[1], 40, 42);
            let planes = &ipn.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
            assert_hand_filled(
                planes,
                &ipn.strat_sum,
                ip_act,
                ip_n,
                qh_qs,
                1.0 / ip_act as f32,
            );
            assert_eq!(planes[qc_qh].to_bits(), 0.9f32.to_bits());
            assert_eq!(
                planes[(2 * ip_act - 1) * ip_n + qc_qh].to_bits(),
                0.7f32.to_bits()
            );
            assert_eq!(planes[(ip_act - 1) * ip_n + qc_qh].to_bits(), 0);
            assert_eq!(ipn.strat_sum[qc_qh].to_bits(), 0.2f32.to_bits());
        }

        // Seventeen actions never allocate planes. A locked node stores nothing.
        let mut wide = crate::tree::ActionNode {
            player: 0,
            actions: vec![crate::tree::Action::Check; 17].into(),
            children: Default::default(),
            regrets: vec![].into(),
            strat_sum: vec![0.25; 17 * 2].into(),
            pot: 0.0,
            invested: [0.0, 0.0],
            board: board.clone().into(),
            id: 0,
            locked: false,
            pio: None,
            marked: false,
            dead_branch: false,
            packed: None,
            lock: None,
        };
        let wide_hands = [(45u8, 46u8), (45, 47)];
        v4l_equal_action(&mut wide, &wide_hands);
        assert!(wide.pio.as_ref().is_none_or(|p| p.v4_large.is_none()));
        let wide_share = 1.0f32 / 17.0;
        for k in 0..17 {
            assert_eq!(wide.strat_sum[k * 2].to_bits(), wide_share.to_bits());
            assert_eq!(wide.strat_sum[k * 2 + 1].to_bits(), wide_share.to_bits());
        }
        wide.locked = true;
        wide.strat_sum.fill(0.25);
        v4l_equal_action(&mut wide, &wide_hands);
        assert!(wide.strat_sum.iter().all(|&x| x == 0.25));
    }

    fn dirty_v4l(n: usize, n_act: usize) -> V4Large {
        let mut planes = vec![0.4f32; (3 * n_act - 2) * n];
        for h in 0..n {
            for k in 0..n_act - 1 {
                planes[k * n + h] = 0.9;
                planes[(2 * n_act - 1 + k) * n + h] = 0.7;
            }
        }
        V4Large { planes }
    }

    fn assert_hand_filled(
        planes: &[f32],
        strat: &[f32],
        n_act: usize,
        n: usize,
        h: usize,
        share: f32,
    ) {
        for k in 0..n_act - 1 {
            assert_eq!(planes[k * n + h].to_bits(), share.to_bits());
            assert_eq!(planes[(2 * n_act - 1 + k) * n + h].to_bits(), share.to_bits());
        }
        for k in 0..n_act {
            assert_eq!(planes[(n_act - 1 + k) * n + h].to_bits(), 0);
            assert_eq!(strat[k * n + h].to_bits(), share.to_bits());
        }
    }

    /// `set_equal_strats` on `pio_cfr`: an unlocked flop stores `1/n` and sets
    /// every regret from action 0. A lock stays as it was. A zero combo-mask
    /// byte takes that rewrite. A nonzero byte keeps the old regrets and the
    /// old strategy. A lock with a mask still stays. A river OOP root whose
    /// last child does not have OOP below IP stores the same rows for combo
    /// indexes below the width. An IP river node is the mask fill. Every
    /// planted QQ shares a tie, so each counter is 0: fronts are `1/(n-1)`,
    /// the last strategy is the residual, front regrets stay the planted
    /// numerator, and the last regret is 0.
    #[test]
    fn pio_cfr_equal_tree_stores_uniform_on_flop() {
        let board = parse_board("Kc Qd 7h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![50.0, 100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let n = g.t.hands[0].len();
        let n_act = 3;
        let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
            hands
                .iter()
                .position(|&h| h == (c1, c2) || h == (c2, c1))
                .unwrap()
        };
        let kd_kh = find(&g.t.hands[0], 45, 46);
        let kd_ks = find(&g.t.hands[0], 45, 47);
        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            assert_eq!(a.actions.len(), n_act);
            assert_eq!(a.board.len(), 3);
            a.strat_sum.fill(0.2);
            a.regrets.fill(4.0);
            a.regrets[kd_kh] = 0.5;
            a.regrets[kd_ks] = 0.0;
            a.regrets[n + kd_ks] = -2.0;
        }
        pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, false);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            let share = 1.0f32 / 3.0;
            let last = 1.0 - (share + share);
            assert_ne!(last.to_bits(), share.to_bits());
            for k in 0..2 {
                assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), share.to_bits());
                assert_eq!(a.strat_sum[k * n + kd_ks].to_bits(), share.to_bits());
                assert_eq!(a.regrets[k * n + kd_kh].to_bits(), 0.5f32.to_bits());
                assert_eq!(a.regrets[k * n + kd_ks].to_bits(), 1.0f32.to_bits());
            }
            assert_eq!(a.strat_sum[2 * n + kd_kh].to_bits(), last.to_bits());
            assert_eq!(a.regrets[2 * n + kd_kh].to_bits(), 0.5f32.to_bits());
            assert_eq!(a.regrets[2 * n + kd_ks].to_bits(), 1.0f32.to_bits());
            let Node::Action(ipn) = &a.children[1] else {
                panic!("bet child");
            };
            assert_eq!(ipn.board.len(), 3);
            assert!(ipn.actions.len() >= 2);
            let qh_qs = find(&g.t.hands[1], 42, 43);
            let ip_share = 1.0f32 / ipn.actions.len() as f32;
            assert_eq!(ipn.strat_sum[qh_qs].to_bits(), ip_share.to_bits());
            assert_eq!(ipn.regrets[qh_qs].to_bits(), 1.0f32.to_bits());
        }

        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = true;
            a.strat_sum.fill(0.2);
            a.regrets.fill(4.0);
        }
        pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, false);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            assert!(a.strat_sum.iter().all(|&x| x == 0.2));
            assert!(a.regrets.iter().all(|&x| x == 4.0));
        }

        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = false;
            let mut mask = vec![1u8; NUM_COMBOS];
            mask[combo_index(45, 46)] = 0;
            a.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
            a.strat_sum.fill(0.2);
            a.regrets.fill(4.0);
            a.regrets[kd_kh] = 0.5;
            a.regrets[kd_ks] = 0.0;
        }
        pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, false);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            let share = 1.0f32 / 3.0;
            let last = 1.0 - (share + share);
            for k in 0..2 {
                assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), share.to_bits());
                assert_eq!(a.regrets[k * n + kd_kh].to_bits(), 0.5f32.to_bits());
                assert_eq!(a.strat_sum[k * n + kd_ks].to_bits(), 0.2f32.to_bits());
            }
            assert_eq!(a.strat_sum[2 * n + kd_kh].to_bits(), last.to_bits());
            assert_eq!(a.regrets[2 * n + kd_kh].to_bits(), 0.5f32.to_bits());
            assert_eq!(a.strat_sum[2 * n + kd_ks].to_bits(), 0.2f32.to_bits());
            assert_eq!(a.regrets[kd_ks].to_bits(), 0.0f32.to_bits());
            assert_eq!(a.regrets[n + kd_ks].to_bits(), 4.0f32.to_bits());
            assert_eq!(a.regrets[2 * n + kd_ks].to_bits(), 4.0f32.to_bits());
        }
        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = true;
            a.strat_sum.fill(0.2);
            a.regrets.fill(4.0);
        }
        pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, false);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            assert!(a.strat_sum.iter().all(|&x| x == 0.2));
            assert!(a.regrets.iter().all(|&x| x == 4.0));
        }

        let river_board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut river_cfg = TreeConfig {
            board: river_board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        river_cfg.sizes[0][2].bet = vec![50.0, 100.0];
        let mut river = Game::new(river_cfg, [&oop, &ip]).unwrap();
        let rn = river.t.hands[0].len();
        let r_low = find(&river.t.hands[0], 45, 46);
        let r_high = find(&river.t.hands[0], 45, 47);
        assert!(combo_index(45, 46) < 1081);
        assert!(combo_index(45, 47) >= 1081);
        {
            let Node::Action(a) = &mut river.root else {
                panic!("river");
            };
            assert_eq!(a.board.len(), 5);
            assert_eq!(a.player, 0);
            assert!(a.actions.len() >= 3);
            assert!(!river_equal_uses_mask(a.player, &a.children));
            a.strat_sum.fill(0.2);
            a.regrets.fill(4.0);
            a.regrets[r_low] = 0.5;
            a.regrets[r_high] = 0.25;
            let Node::Action(ipn) = &mut a.children[1] else {
                panic!("bet child");
            };
            assert_eq!(ipn.player, 1);
            assert!(river_equal_uses_mask(ipn.player, &ipn.children));
            ipn.strat_sum.fill(0.3);
            ipn.regrets.fill(9.0);
        }
        pio_cfr_set_equal_tree(&mut river.root, &river.t.hands, false);
        {
            let Node::Action(a) = &river.root else {
                panic!("river");
            };
            let share = 1.0f32 / a.actions.len() as f32;
            let front = a.actions.len() - 1;
            let last = 1.0 - share * front as f32;
            for k in 0..front {
                assert_eq!(a.strat_sum[k * rn + r_low].to_bits(), share.to_bits());
                assert_eq!(a.strat_sum[k * rn + r_high].to_bits(), 0.2f32.to_bits());
                assert_eq!(a.regrets[k * rn + r_low].to_bits(), 0.5f32.to_bits());
            }
            for k in 1..a.actions.len() {
                assert_eq!(a.regrets[k * rn + r_high].to_bits(), 4.0f32.to_bits());
            }
            assert_eq!(a.strat_sum[front * rn + r_low].to_bits(), last.to_bits());
            assert_eq!(a.strat_sum[front * rn + r_high].to_bits(), 0.2f32.to_bits());
            assert_eq!(a.regrets[r_high].to_bits(), 0.25f32.to_bits());
            let Node::Action(ipn) = &a.children[1] else {
                panic!("bet child");
            };
            let ip_n = river.t.hands[1].len();
            let ip_act = ipn.actions.len();
            let share = 1.0f32 / (ip_act - 1) as f32;
            let mut acc = 0.0f32;
            for _ in 0..ip_act - 1 {
                acc += share;
            }
            let last = 1.0 - acc;
            for h in 0..ip_n {
                for k in 0..ip_act - 1 {
                    assert_eq!(ipn.strat_sum[k * ip_n + h].to_bits(), share.to_bits());
                    assert_eq!(ipn.regrets[k * ip_n + h].to_bits(), 9.0f32.to_bits());
                }
                assert_eq!(ipn.strat_sum[(ip_act - 1) * ip_n + h].to_bits(), last.to_bits());
                assert_eq!(ipn.regrets[(ip_act - 1) * ip_n + h].to_bits(), 0.0f32.to_bits());
            }
        }
    }

    /// Bit `0x2000` packs the same `1/n` fronts through `0x14014a630`.
    /// Five actions make `1/5` miss the raw f32. Regrets stay the clear-arm
    /// numerator. An IP river packs the unscaled `1/(n-1)` fronts.
    #[test]
    fn pio_cfr_equal_tree_small_strats_packs_the_front() {
        let board = parse_board("Kc Qd 7h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![20.0, 40.0, 60.0, 80.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let n = g.t.hands[0].len();
        let kd_kh = g.t.hands[0]
            .iter()
            .position(|&h| h == (45, 46) || h == (46, 45))
            .unwrap();
        let n_act = {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            assert_eq!(a.actions.len(), 5);
            a.strat_sum.fill(0.2);
            a.regrets.fill(4.0);
            a.regrets[kd_kh] = 0.5;
            a.actions.len()
        };
        pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, true);
        let share = 1.0f32 / n_act as f32;
        let mut row = vec![share; n_act];
        quantize_pio_cfr_small(&mut row);
        assert_ne!(row[0].to_bits(), share.to_bits());
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            for k in 0..n_act {
                assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), row[k].to_bits());
                assert_eq!(a.regrets[k * n + kd_kh].to_bits(), 0.5f32.to_bits());
            }
        }

        let river_board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut river_cfg = TreeConfig {
            board: river_board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        river_cfg.sizes[0][2].bet = vec![50.0, 100.0];
        let mut river = Game::new(river_cfg, [&oop, &ip]).unwrap();
        {
            let Node::Action(a) = &mut river.root else {
                panic!("river");
            };
            assert_eq!(a.player, 0);
            let Node::Action(ipn) = &mut a.children[1] else {
                panic!("bet child");
            };
            assert_eq!(ipn.player, 1);
            assert!(river_equal_uses_mask(ipn.player, &ipn.children));
            ipn.strat_sum.fill(0.3);
            ipn.regrets.fill(9.0);
        }
        pio_cfr_set_equal_tree(&mut river.root, &river.t.hands, true);
        let Node::Action(a) = &river.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let ip_n = river.t.hands[1].len();
        let ip_act = ipn.actions.len();
        let mut row = vec![1.0f32 / (ip_act - 1) as f32; ip_act];
        quantize_pio_cfr_small(&mut row);
        for h in 0..ip_n {
            for k in 0..ip_act {
                assert_eq!(ipn.strat_sum[k * ip_n + h].to_bits(), row[k].to_bits());
            }
            for k in 0..ip_act - 1 {
                assert_eq!(ipn.regrets[k * ip_n + h].to_bits(), 9.0f32.to_bits());
            }
            assert_eq!(ipn.regrets[(ip_act - 1) * ip_n + h].to_bits(), 0.0f32.to_bits());
        }
    }

    /// `set_equal_strats` on `original_pio`: an unlocked flop stores `1/n`
    /// in the first actions and the residual in the last. A lock stays as
    /// it was. A river OOP root on the uniform arm does the same for combo
    /// indexes below the width. An IP river node is the mask fill. Every
    /// planted QQ shares a tie, so each counter is 0: fronts are `1/(n-1)`
    /// and the last strategy is the residual. Regrets stay.
    #[test]
    fn original_pio_equal_tree_stores_uniform_on_flop() {
        let board = parse_board("Kc Qd 7h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![50.0, 100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let n = g.t.hands[0].len();
        let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
            hands
                .iter()
                .position(|&h| h == (c1, c2) || h == (c2, c1))
                .unwrap()
        };
        let kd_kh = find(&g.t.hands[0], 45, 46);
        let kd_ks = find(&g.t.hands[0], 45, 47);
        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            assert_eq!(a.actions.len(), 3);
            assert_eq!(a.board.len(), 3);
            a.strat_sum.fill(0.2);
            a.regrets.fill(4.0);
        }
        original_pio_set_equal_tree(&mut g.root, &g.t.hands, false);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            let share = 1.0f32 / 3.0;
            let last = 1.0 - (share + share);
            assert_ne!(last.to_bits(), share.to_bits());
            for h in [kd_kh, kd_ks] {
                assert_eq!(a.strat_sum[h].to_bits(), share.to_bits());
                assert_eq!(a.strat_sum[n + h].to_bits(), share.to_bits());
                assert_eq!(a.strat_sum[2 * n + h].to_bits(), last.to_bits());
            }
            assert!(a.regrets.iter().all(|&x| x == 4.0));
            let Node::Action(ipn) = &a.children[1] else {
                panic!("bet child");
            };
            assert_eq!(ipn.board.len(), 3);
            assert!(ipn.actions.len() >= 2);
            let qh_qs = find(&g.t.hands[1], 42, 43);
            let ip_share = 1.0f32 / ipn.actions.len() as f32;
            let mut acc = 0.0f32;
            for _ in 0..ipn.actions.len() - 1 {
                acc += ip_share;
            }
            assert_eq!(ipn.strat_sum[qh_qs].to_bits(), ip_share.to_bits());
            let ip_n = g.t.hands[1].len();
            assert_eq!(
                ipn.strat_sum[(ipn.actions.len() - 1) * ip_n + qh_qs].to_bits(),
                (1.0 - acc).to_bits()
            );
        }

        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = true;
            a.strat_sum.fill(0.2);
        }
        original_pio_set_equal_tree(&mut g.root, &g.t.hands, false);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            assert!(a.strat_sum.iter().all(|&x| x == 0.2));
            assert!(a.regrets.iter().all(|&x| x == 4.0));
        }

        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = false;
            let mut mask = vec![1u8; NUM_COMBOS];
            mask[combo_index(45, 46)] = 0;
            a.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
            a.strat_sum.fill(0.2);
        }
        original_pio_set_equal_tree(&mut g.root, &g.t.hands, false);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            let share = 1.0f32 / 3.0;
            let last = 1.0 - (share + share);
            assert_eq!(a.strat_sum[kd_kh].to_bits(), share.to_bits());
            assert_eq!(a.strat_sum[n + kd_kh].to_bits(), share.to_bits());
            assert_eq!(a.strat_sum[2 * n + kd_kh].to_bits(), last.to_bits());
            assert_eq!(a.strat_sum[kd_ks].to_bits(), 0.2f32.to_bits());
            assert_eq!(a.strat_sum[n + kd_ks].to_bits(), 0.2f32.to_bits());
            assert_eq!(a.strat_sum[2 * n + kd_ks].to_bits(), 0.2f32.to_bits());
            assert!(a.regrets.iter().all(|&x| x == 4.0));
        }
        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = true;
            a.strat_sum.fill(0.2);
        }
        original_pio_set_equal_tree(&mut g.root, &g.t.hands, false);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            assert!(a.strat_sum.iter().all(|&x| x == 0.2));
        }

        {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            a.locked = false;
            a.strat_sum.fill(0.2);
        }
        original_pio_set_equal_tree(&mut g.root, &g.t.hands, true);
        {
            let Node::Action(a) = &g.root else {
                panic!("root");
            };
            let packed = original_pio_f16(1.0 / 3.0);
            let rem = 1.0 - (packed + packed);
            let last = if rem > 0.0 { rem } else { 0.0 };
            assert_ne!(packed.to_bits(), (1.0f32 / 3.0).to_bits());
            assert_eq!(a.strat_sum[kd_kh].to_bits(), packed.to_bits());
            assert_eq!(a.strat_sum[n + kd_kh].to_bits(), packed.to_bits());
            assert_eq!(a.strat_sum[2 * n + kd_kh].to_bits(), last.to_bits());
            assert_eq!(a.strat_sum[kd_ks].to_bits(), 0.2f32.to_bits());
            assert_eq!(a.strat_sum[n + kd_ks].to_bits(), 0.2f32.to_bits());
            assert_eq!(a.strat_sum[2 * n + kd_ks].to_bits(), 0.2f32.to_bits());
        }

        let river_board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut river_cfg = TreeConfig {
            board: river_board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        river_cfg.sizes[0][2].bet = vec![50.0, 100.0];
        let mut river = Game::new(river_cfg, [&oop, &ip]).unwrap();
        let rn = river.t.hands[0].len();
        let r_low = find(&river.t.hands[0], 45, 46);
        let r_high = find(&river.t.hands[0], 45, 47);
        assert!(combo_index(45, 46) < 1081);
        assert!(combo_index(45, 47) >= 1081);
        {
            let Node::Action(a) = &mut river.root else {
                panic!("river");
            };
            assert_eq!(a.board.len(), 5);
            assert_eq!(a.player, 0);
            assert!(a.actions.len() >= 3);
            assert!(!river_equal_uses_mask(a.player, &a.children));
            a.strat_sum.fill(0.2);
            a.regrets.fill(7.0);
            let Node::Action(ipn) = &mut a.children[1] else {
                panic!("bet child");
            };
            assert_eq!(ipn.player, 1);
            assert!(river_equal_uses_mask(ipn.player, &ipn.children));
            ipn.strat_sum.fill(0.3);
            ipn.regrets.fill(9.0);
        }
        original_pio_set_equal_tree(&mut river.root, &river.t.hands, false);
        {
            let Node::Action(a) = &river.root else {
                panic!("river");
            };
            let share = 1.0f32 / a.actions.len() as f32;
            let front = a.actions.len() - 1;
            let last = 1.0 - share * front as f32;
            for k in 0..front {
                assert_eq!(a.strat_sum[k * rn + r_low].to_bits(), share.to_bits());
                assert_eq!(a.strat_sum[k * rn + r_high].to_bits(), 0.2f32.to_bits());
            }
            assert_eq!(a.strat_sum[front * rn + r_low].to_bits(), last.to_bits());
            assert_eq!(a.strat_sum[front * rn + r_high].to_bits(), 0.2f32.to_bits());
            assert!(a.regrets.iter().all(|&x| x == 7.0));
            let Node::Action(ipn) = &a.children[1] else {
                panic!("bet child");
            };
            let ip_n = river.t.hands[1].len();
            let ip_act = ipn.actions.len();
            let share = 1.0f32 / (ip_act - 1) as f32;
            let mut acc = 0.0f32;
            for _ in 0..ip_act - 1 {
                acc += share;
            }
            let last = 1.0 - acc;
            for h in 0..ip_n {
                for k in 0..ip_act - 1 {
                    assert_eq!(ipn.strat_sum[k * ip_n + h].to_bits(), share.to_bits());
                }
                assert_eq!(ipn.strat_sum[(ip_act - 1) * ip_n + h].to_bits(), last.to_bits());
            }
            assert!(ipn.regrets.iter().all(|&x| x == 9.0));
        }
    }

    /// A nonzero removal counter stores `1/n` on every row. KdKs is past
    /// combo 1080 and still takes the zero-counter store.
    #[test]
    fn river_mask_blend_counts_the_shared_king() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KdKh,KdKs,KsQc,KdQc").unwrap();
        let mut river = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
            hands
                .iter()
                .position(|&h| h == (c1, c2) || h == (c2, c1))
                .unwrap()
        };
        let kd_kh = find(&river.t.hands[1], 45, 46);
        let kd_ks = find(&river.t.hands[1], 45, 47);
        let kd_qc = find(&river.t.hands[1], 45, 40);
        let ks_qc = find(&river.t.hands[1], 47, 40);
        assert!(combo_index(45, 47) >= 1081);
        {
            let Node::Action(a) = &mut river.root else {
                panic!("river");
            };
            let Node::Action(ipn) = &mut a.children[1] else {
                panic!("bet child");
            };
            assert_eq!(ipn.player, 1);
            assert!(river_equal_uses_mask(ipn.player, &ipn.children));
            ipn.strat_sum.fill(0.3);
            ipn.regrets.fill(9.0);
        }
        pio_cfr_set_equal_tree(&mut river.root, &river.t.hands, false);
        {
            let Node::Action(a) = &river.root else {
                panic!("river");
            };
            let Node::Action(ipn) = &a.children[1] else {
                panic!("bet child");
            };
            let n = river.t.hands[1].len();
            let n_act = ipn.actions.len();
            let nm1 = 1.0f32 / (n_act - 1) as f32;
            let mut acc_nm1 = 0.0f32;
            for _ in 0..n_act - 1 {
                acc_nm1 += nm1;
            }
            let last_nm1 = 1.0 - acc_nm1;
            let share = 1.0f32 / n_act as f32;
            let mut acc_n = 0.0f32;
            for _ in 0..n_act - 1 {
                acc_n += share;
            }
            let last_n = 1.0 - acc_n;
            for h in [kd_kh, kd_ks, kd_qc] {
                for k in 0..n_act - 1 {
                    assert_eq!(ipn.strat_sum[k * n + h].to_bits(), nm1.to_bits());
                    assert_eq!(ipn.regrets[k * n + h].to_bits(), 9.0f32.to_bits());
                }
                assert_eq!(ipn.strat_sum[(n_act - 1) * n + h].to_bits(), last_nm1.to_bits());
                assert_eq!(ipn.regrets[(n_act - 1) * n + h].to_bits(), 0.0f32.to_bits());
            }
            for k in 0..n_act - 1 {
                assert_eq!(ipn.strat_sum[k * n + ks_qc].to_bits(), share.to_bits());
                assert_eq!(ipn.regrets[k * n + ks_qc].to_bits(), 9.0f32.to_bits());
            }
            assert_eq!(ipn.strat_sum[(n_act - 1) * n + ks_qc].to_bits(), last_n.to_bits());
            assert_eq!(ipn.regrets[(n_act - 1) * n + ks_qc].to_bits(), 9.0f32.to_bits());
        }

        let mut flag0 = Game::new(cfg, [&oop, &ip]).unwrap();
        {
            let Node::Action(a) = &mut flag0.root else {
                panic!("river");
            };
            let Node::Action(ipn) = &mut a.children[1] else {
                panic!("bet child");
            };
            ipn.strat_sum.fill(0.3);
            ipn.regrets.fill(9.0);
        }
        original_pio_set_equal_tree(&mut flag0.root, &flag0.t.hands, false);
        {
            let Node::Action(a) = &flag0.root else {
                panic!("river");
            };
            let Node::Action(ipn) = &a.children[1] else {
                panic!("bet child");
            };
            let n = flag0.t.hands[1].len();
            let n_act = ipn.actions.len();
            let nm1 = 1.0f32 / (n_act - 1) as f32;
            let mut acc_nm1 = 0.0f32;
            for _ in 0..n_act - 1 {
                acc_nm1 += nm1;
            }
            let share = 1.0f32 / n_act as f32;
            let mut acc_n = 0.0f32;
            for _ in 0..n_act - 1 {
                acc_n += share;
            }
            for h in [kd_kh, kd_ks, kd_qc] {
                for k in 0..n_act - 1 {
                    assert_eq!(ipn.strat_sum[k * n + h].to_bits(), nm1.to_bits());
                }
                assert_eq!(
                    ipn.strat_sum[(n_act - 1) * n + h].to_bits(),
                    (1.0 - acc_nm1).to_bits()
                );
            }
            for k in 0..n_act - 1 {
                assert_eq!(ipn.strat_sum[k * n + ks_qc].to_bits(), share.to_bits());
            }
            assert_eq!(
                ipn.strat_sum[(n_act - 1) * n + ks_qc].to_bits(),
                (1.0 - acc_n).to_bits()
            );
            assert!(ipn.regrets.iter().all(|&x| x == 9.0));
        }
    }

    /// The mask byte is the published index. AA plus two kings puts those
    /// kings in the last two records. Byte 0 on KdKh rewrites that row.
    /// KdKs stays on the stored row.
    #[test]
    fn river_mask_byte_uses_the_published_index() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board: board.clone(),
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KdKh,KdKs").unwrap();
        let mut river = Game::new(cfg, [&oop, &ip]).unwrap();
        let mut live = [false; NUM_COMBOS];
        for side in &river.t.hands {
            for &(c1, c2) in side {
                live[combo_index(c1, c2)] = true;
            }
        }
        let order = river_published_order(&board, &live);
        let kd_kh = combo_index(45, 46);
        let kd_ks = combo_index(45, 47);
        let at_kh = order.iter().position(|&c| c == kd_kh as u16).unwrap();
        let at_ks = order.iter().position(|&c| c == kd_ks as u16).unwrap();
        assert_eq!(order.len(), 8);
        assert!(at_kh == 6 || at_kh == 7);
        assert!(at_ks == 6 || at_ks == 7);
        assert_ne!(at_kh, at_ks);
        assert!(river_strength_pos(&board)[kd_kh] as usize > 7);
        {
            let Node::Action(a) = &mut river.root else {
                panic!("river");
            };
            let Node::Action(ipn) = &mut a.children[1] else {
                panic!("bet child");
            };
            assert_eq!(ipn.player, 1);
            assert!(river_equal_uses_mask(ipn.player, &ipn.children));
            ipn.strat_sum.fill(0.3);
            ipn.regrets.fill(9.0);
            let mut mask = vec![1u8; NUM_COMBOS];
            mask[at_kh] = 0;
            ipn.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        }
        pio_cfr_set_equal_tree(&mut river.root, &river.t.hands, false);
        let Node::Action(a) = &river.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let n = river.t.hands[1].len();
        let n_act = ipn.actions.len();
        let h_kh = river.t.hands[1]
            .iter()
            .position(|&h| h == (45, 46) || h == (46, 45))
            .unwrap();
        let h_ks = river.t.hands[1]
            .iter()
            .position(|&h| h == (45, 47) || h == (47, 45))
            .unwrap();
        let share = 1.0f32 / (n_act - 1) as f32;
        for k in 0..n_act - 1 {
            assert_eq!(ipn.strat_sum[k * n + h_kh].to_bits(), share.to_bits());
            assert_eq!(ipn.strat_sum[k * n + h_ks].to_bits(), 0.3f32.to_bits());
        }
    }

    /// Locking the root freezes its regrets. The IP node after a check keeps moving.
    #[test]
    fn lock_freezes_the_acting_node() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..3 {
            g.iterate();
        }
        let (frozen, before_ip) = {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let Node::Action(ipn) = &root.children[0] else {
                panic!("ip")
            };
            (root.regrets.clone(), ipn.regrets.clone())
        };
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            root.locked = true;
        }
        for _ in 0..5 {
            g.iterate();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.regrets, frozen);
        let Node::Action(ipn) = &root.children[0] else {
            panic!("ip")
        };
        assert_ne!(ipn.regrets, before_ip);
    }

    #[test]
    fn halfword_round_trip_of_the_even_row() {
        let (word, byte) = encode_pair(0.5, 0.5);
        assert_eq!((word, byte), (65535, 0));
        let (w0, w1) = decode_pair(word, byte);
        assert!(
            (w0 - 0.5).abs() < 1e-5 && (w1 - 0.5).abs() < 1e-5,
            "{w0} {w1}"
        );
        assert_eq!(pack_half(0.0), 0);
        assert_eq!(unpack_half(0), 0.0);
        assert_eq!(v4_slots(1.0), (0.0, f32::from_bits(0x3e75c28f)));
        assert_eq!(v4_slots(30.0), (1.0, f32::from_bits(0x3e75c28f)));
        assert_eq!(v4_slots(30.25), (1.0, f32::from_bits(0x3df5c28f)));
        let even = encode3([
            f32::from_bits(0x3eaaaaab),
            f32::from_bits(0x3eaaaaab),
            f32::from_bits(0x3eaaaaab),
        ]);
        assert_eq!(even.2, 0);
        assert_eq!(even.0, even.1);
        let back = decode3(even.0, even.1, even.2);
        for w in back {
            assert!((w - 1.0 / 3.0).abs() < 1e-3, "{w}");
        }
        let (a, b, byte) = encode3([0.2, 0.5, 0.3]);
        assert_eq!(byte, 1);
        let got = decode3(a, b, byte);
        assert!((got[0] - 0.2).abs() < 1e-3, "{}", got[0]);
        assert!((got[1] - 0.5).abs() < 1e-3, "{}", got[1]);
        assert!((got[2] - 0.3).abs() < 1e-3, "{}", got[2]);
        let (a, b, byte) = encode3([0.2, 0.3, 0.5]);
        assert_eq!(byte, 2);
        let got = decode3(a, b, byte);
        assert!((got[2] - 0.5).abs() < 1e-3, "{}", got[2]);
        let even4 = [
            f32::from_bits(0x3e800000),
            f32::from_bits(0x3e800000),
            f32::from_bits(0x3e800000),
            f32::from_bits(0x3e800000),
        ];
        let mut words = [0u16; 3];
        let byte = encode_wide(&even4, &mut words);
        assert_eq!(byte, 0);
        assert_eq!(words[0], words[1]);
        assert_eq!(words[1], words[2]);
        let mut back = [0.0f32; 4];
        decode_wide(&words, byte, &mut back);
        for w in &back {
            assert!((w - 0.25).abs() < 1e-3, "{w}");
        }
        let tilted = [0.1, 0.4, 0.2, 0.3];
        let byte = encode_wide(&tilted, &mut words);
        assert_eq!(byte, 1);
        decode_wide(&words, byte, &mut back);
        assert!((back[1] - 0.4).abs() < 1e-3, "{}", back[1]);
        assert!((back[0] - 0.1).abs() < 1e-3, "{}", back[0]);
        let even5 = [0.2f32; 5];
        let mut words5 = [0u16; 4];
        let byte = encode_wide(&even5, &mut words5);
        assert_eq!(byte, 0);
        let mut back5 = [0.0f32; 5];
        decode_wide(&words5, byte, &mut back5);
        for w in &back5 {
            assert!((w - 0.2).abs() < 1e-3, "{w}");
        }
    }

    /// River KK vs QQ, one pot-sized bet. The front row moves on the first
    /// iteration: KK prefers the bet, QQ prefers the fold. Regrets stay zero.
    /// A locked root keeps the row it had.
    #[test]
    fn v4_small_bets_the_nuts_and_folds() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.iterate_v4_small();
        let (bet, fold) = {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert!(root.regrets.iter().all(|&r| r == 0.0));
            let bet = mean_row(&root.strat_sum, 1, root.actions.len());
            let Node::Action(ipn) = &root.children[1] else {
                panic!("bet child")
            };
            assert!(matches!(
                ipn.actions.first(),
                Some(crate::tree::Action::Fold)
            ));
            let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
            (bet, fold)
        };
        assert!(bet > 0.6, "bet {bet}");
        assert!(fold > 0.6, "fold {fold}");
        for _ in 0..20 {
            g.iterate_v4_small();
        }
        let frozen = {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert!(root.regrets.iter().all(|&r| r == 0.0));
            let bet = mean_row(&root.strat_sum, 1, root.actions.len());
            assert!(bet > 0.8, "bet after 21 {bet}");
            root.strat_sum.clone()
        };
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            root.locked = true;
        }
        let ip_before = {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let Node::Action(ipn) = &root.children[1] else {
                panic!("ip")
            };
            ipn.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().bf.clone()
        };
        for _ in 0..4 {
            g.iterate_v4_small();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.strat_sum, frozen);
        let Node::Action(ipn) = &root.children[1] else {
            panic!("ip")
        };
        assert_ne!(ipn.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().bf, ip_before);
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.8, "fold after 21 {fold}");
    }

    /// A check incentive of 10_000 is added onto the check lane before the
    /// packed update, so the root leaves the pure bet.
    #[test]
    fn v4_small_check_incentive_moves_off_the_bet() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut plain = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        plain.iterate_v4_small();
        let bet0 = {
            let Node::Action(root) = &plain.root else {
                panic!("root")
            };
            mean_row(&root.strat_sum, 1, root.actions.len())
        };
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            root.pio.get_or_insert_with(Default::default).incentives = Some(vec![10_000.0, 0.0]);
        }
        g.iterate_v4_small();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        assert!(bet < bet0, "check bonus left the bet at {bet} (was {bet0})");
        assert!(bet < 0.5, "check bonus bet {bet}");
    }

    /// The `pio_cfr` hand step. `t < 25` clamps at 0.15 pot, `25 <= t < 75`
    /// at 0.35 pot, and `t >= 75` does not clamp. A zero side-weight sum is
    /// uniform. A zero stored row plays the last action.
    #[test]
    fn pio_cfr_hand_matches_the_cap_and_the_alt() {
        let mut reg = [0.0f32; 2];
        let mut strat = [0.0f32; 2];
        let lo = f32::from_bits(0x3e19999a);
        let hi = f32::from_bits(0x3eb33333);
        pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 1, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg[0], lo * 100.0);
        assert_eq!(reg[1], 0.0);
        assert_eq!(strat, [1.0, 0.0]);
        pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 24, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg[0], lo * 100.0);
        pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 25, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg[0], hi * 100.0);
        pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 30, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg[0], hi * 100.0);
        pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 74, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg[0], hi * 100.0);
        pio_cfr_hand(&[0.0, 0.0], &[100.0, -100.0], 0.0, 75, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg[0], 100.0);
        assert_eq!(reg[1], 0.0);
        assert_eq!(strat, [1.0, 0.0]);
        pio_cfr_hand(&[0.0, 0.0], &[100.0, -100.0], 0.0, 80, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg[0], 100.0);
        let alt = 100.0 + f32::from_bits(0x3d99999a) * 100.0;
        assert!((alt - 107.5).abs() < 1e-3, "{alt}");
        pio_cfr_hand(&[0.0, 0.0], &[0.0, 0.0], 0.0, 80, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg, [0.0, 0.0]);
        assert_eq!(strat, [0.5, 0.5]);
        pio_cfr_hand(&[-4.0, 2.0], &[0.0, 0.0], 0.0, 80, 100.0, 1.0, false, &mut reg, &mut strat);
        assert_eq!(reg[0], 0.0);
        assert_eq!(reg[1], 2.0);
        let played = pio_cfr_played(&[0.0, 0.0, 0.0, 0.0], 2, 2, false);
        assert_eq!(played, vec![0.0, 0.0, 1.0, 1.0]);
        let floored = pio_cfr_played(&[1.2, 9.0], 2, 1, true);
        assert_eq!(floored, vec![1.2, 0.0]);
        let open = pio_cfr_played(&[1.2, 9.0], 2, 1, false);
        assert!(open[1] < 0.0);
    }

    /// Width 1326 keeps 1324 and 1325 on `vdivss`. Every earlier lane,
    /// and a river lane below 1080, multiplies by one `vrcpps` step.
    /// The last action is the residual of that product.
    #[test]
    fn pio_cfr_vector_lane_takes_the_newton_step() {
        assert!(pio_cfr_newton_lane(1326, 1323));
        assert!(!pio_cfr_newton_lane(1326, 1324));
        assert!(!pio_cfr_newton_lane(1326, 1325));
        assert!(pio_cfr_newton_lane(1081, 1079));
        assert!(!pio_cfr_newton_lane(1081, 1080));

        let mut reg = [0.0f32; 2];
        let mut exact = [0.0f32; 2];
        let mut approx = [0.0f32; 2];
        // `2` and `0.23` are a pair whose `vrcpps` step is not `1/sum`.
        pio_cfr_hand(&[0.0, 0.0], &[2.0, 0.23], 0.0, 80, 100.0, 1.0, false, &mut reg, &mut exact);
        pio_cfr_hand(&[0.0, 0.0], &[2.0, 0.23], 0.0, 80, 100.0, 1.0, true, &mut reg, &mut approx);
        assert_ne!(approx[0].to_bits(), exact[0].to_bits());
        assert_eq!(approx[1].to_bits(), (1.0 - approx[0]).to_bits());
        let alt0 = 2.0 + PIO_CFR_ALT * 2.0;
        let sum = alt0 + (0.23 + PIO_CFR_ALT * 0.23);
        let r = rcp_raw(sum);
        let inv = (r + r) - r * (sum * r);
        assert_eq!(approx[0].to_bits(), (alt0 * inv).to_bits());
        assert_ne!(inv.to_bits(), (1.0f32 / sum).to_bits());
    }

    /// `small_strats on` stores `trunc(x * 65520)` and plays the expansion.
    /// The first pass still sees the zero row, so the regrets match the
    /// full-precision pass and the stored rows are that result packed.
    #[test]
    fn pio_cfr_small_strats_packs_the_stored_row() {
        let y = {
            let packed = (0.5f32 * f32::from_bits(0x477f_f000)).trunc() as i32 as u16;
            (packed as f32) * f32::from_bits(0x3780_0801)
        };
        let mut row = [0.5f32, 0.5];
        quantize_pio_cfr_small(&mut row);
        assert_eq!(row[0].to_bits(), y.to_bits());
        let rem = 1.0 - y;
        assert_eq!(row[1].to_bits(), rem.max(0.0).to_bits());
        assert_eq!(y.to_bits(), 0.5f32.to_bits());
        let mut odd = [0.1f32, 0.2, 0.7];
        quantize_pio_cfr_small(&mut odd);
        assert_ne!(odd[0].to_bits(), 0.1f32.to_bits());
        assert_eq!(odd[0].to_bits(), 0x3dcc_ccce);

        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut full = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        let mut small = Game::new(cfg, [&oop, &ip]).unwrap();
        full.iterate_pio_cfr();
        small.iterate_pio_cfr_mode(true);
        let Node::Action(a) = &full.root else { panic!("root") };
        let Node::Action(b) = &small.root else { panic!("root") };
        assert_eq!(a.regrets, b.regrets);
        let n_act = a.actions.len();
        let n = a.strat_sum.len() / n_act;
        for h in 0..n {
            let mut packed = vec![0.0f32; n_act];
            for i in 0..n_act {
                packed[i] = a.strat_sum[i * n + h];
            }
            quantize_pio_cfr_small(&mut packed);
            for i in 0..n_act {
                assert_eq!(
                    b.strat_sum[i * n + h].to_bits(),
                    packed[i].to_bits(),
                    "action {i} hand {h}"
                );
            }
        }
    }

    /// `0x140141050` on a fresh river. The OOP root's last child is the bet,
    /// so an in-width combo stores `1/n` and regret `1`. A combo index at
    /// or past the width is not a lane on that arm and stays 0. IP gathers a zero
    /// front, so the counter is 0: regrets `1` on the fronts and `0` on the
    /// last, strategy `1/(n-1)` on the fronts. A two-action OOP node whose
    /// last child has OOP behind gathers the rebuilt last action. The nuts
    /// stay on the zero counter. A weaker unblocked hand stores `1/n` and
    /// `1` in every regret lane. A lock is not filled.
    #[test]
    fn pio_cfr_river_init_uses_the_mask() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        pio_cfr_init(&mut g.root, &g.t.hands, false);
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let n_act = root.actions.len();
        let n = root.strat_sum.len() / n_act;
        let share = 1.0f32 / n_act as f32;
        let width = hand_width(&root.board) as usize;
        let mut inside = 0;
        let mut past = 0;
        for (h, &(c1, c2)) in g.t.hands[0].iter().enumerate() {
            let idx = combo_index(c1, c2);
            let (want, regret) = if idx >= width {
                past += 1;
                (0.0f32, 0.0f32)
            } else {
                inside += 1;
                (share, 1.0)
            };
            for k in 0..n_act {
                assert_eq!(root.strat_sum[k * n + h].to_bits(), want.to_bits());
                assert_eq!(root.regrets[k * n + h].to_bits(), regret.to_bits());
            }
        }
        assert_eq!(inside, 1);
        assert_eq!(past, 2);
        let Node::Action(faced) = &root.children[1] else {
            panic!("bet child")
        };
        let ip_n = faced.actions.len();
        let n = faced.strat_sum.len() / ip_n;
        let front = 1.0f32 / (ip_n - 1) as f32;
        let mut acc = 0.0f32;
        for _ in 0..ip_n - 1 {
            acc += front;
        }
        let last = 1.0 - acc;
        for h in 0..n {
            for k in 0..ip_n - 1 {
                assert_eq!(faced.strat_sum[k * n + h].to_bits(), front.to_bits());
                assert_eq!(faced.regrets[k * n + h].to_bits(), 1.0f32.to_bits());
            }
            assert_eq!(faced.strat_sum[(ip_n - 1) * n + h].to_bits(), last.to_bits());
            assert_eq!(faced.regrets[(ip_n - 1) * n + h].to_bits(), 0.0f32.to_bits());
        }

        let wide = Range::parse("KK,22").unwrap();
        let mut primed = Game::new(cfg, [&wide, &ip]).unwrap();
        {
            let Node::Action(root) = &mut primed.root else {
                panic!("root")
            };
            assert_eq!(root.actions.len(), 2);
            match root.children.last_mut() {
                Some(Node::Action(a)) => a.invested = [0.0, 50.0],
                Some(Node::Fold { invested, .. } | Node::Showdown { invested, .. }) => {
                    *invested = [0.0, 50.0];
                }
                _ => panic!("last child"),
            }
            root.locked = true;
        }
        pio_cfr_init(&mut primed.root, &primed.t.hands, false);
        let Node::Action(root) = &primed.root else {
            panic!("root")
        };
        assert!(root.strat_sum.iter().all(|&s| s == 0.0));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        {
            let Node::Action(root) = &mut primed.root else {
                panic!("root")
            };
            root.locked = false;
        }
        pio_cfr_init(&mut primed.root, &primed.t.hands, false);
        let Node::Action(root) = &primed.root else {
            panic!("root")
        };
        let n = root.strat_sum.len() / 2;
        let mut kings = 0;
        let mut deuces = 0;
        for (h, &hand) in primed.t.hands[0].iter().enumerate() {
            let pair = (hand.0 / 4, hand.1 / 4);
            let zero = pair == (11, 11);
            let (a0, a1, r1) = if zero {
                kings += 1;
                (1.0f32, 0.0f32, 0.0f32)
            } else if pair == (0, 0) {
                deuces += 1;
                (0.5, 0.5, 1.0)
            } else {
                panic!("hand {hand:?}");
            };
            assert_eq!(root.strat_sum[h].to_bits(), a0.to_bits(), "{hand:?}");
            assert_eq!(root.strat_sum[n + h].to_bits(), a1.to_bits(), "{hand:?}");
            assert_eq!(root.regrets[h].to_bits(), 1.0f32.to_bits(), "{hand:?}");
            assert_eq!(root.regrets[n + h].to_bits(), r1.to_bits(), "{hand:?}");
        }
        assert_eq!(kings, 3);
        assert_eq!(deuces, 3);
    }

    /// River KK vs QQ, all-in. The root and the facing node are locked, so
    /// the build fill does not run. A zero row plays the last action, and
    /// the first pass calls and bets. QQ folds and checks back. The vector
    /// call is the residual `2^-24`, so the two KK lines are not the same
    /// pot. After 40 passes three root regrets are `2^-15`, one combo
    /// pure-bets, and the other two pure-check. The fold regret on the
    /// locked facing node is `0x41b40026`.
    #[test]
    fn pio_cfr_bets_the_nuts_and_folds() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            root.locked = true;
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            ipn.locked = true;
        }
        for _ in 0..40 {
            g.iterate_pio_cfr();
        }
        assert_eq!(g.iteration, 40);
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.locked);
        // QQ's vector lanes leave a residual call, so the two lines are
        // not the same pot. After 40 passes the root regrets are these bits.
        assert_eq!(
            root.regrets.iter().map(|r| r.to_bits()).collect::<Vec<_>>(),
            vec![0, 0x3800_0000, 0x3800_0000, 0x3800_0000, 0, 0]
        );
        let n = root.regrets.len() / root.actions.len();
        for h in 0..n {
            let mut sum = 0.0f32;
            for a in 0..root.actions.len() {
                sum += root.strat_sum[a * n + h];
            }
            assert!((sum - 1.0).abs() < 1e-5, "row {h} sums to {sum}");
        }
        let rows: Vec<Vec<u32>> = (0..n)
            .map(|h| {
                (0..root.actions.len())
                    .map(|a| root.strat_sum[a * n + h].to_bits())
                    .collect()
            })
            .collect();
        // One combo pure-bets and the other two pure-check. The mean bet
        // is `1/3` (`0x3eaaaaab`).
        assert_eq!(
            rows,
            vec![
                vec![0, 0x3f80_0000],
                vec![0x3f80_0000, 0],
                vec![0x3f80_0000, 0],
            ]
        );
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child")
        };
        assert!(ipn.locked);
        assert!(matches!(ipn.actions.first(), Some(crate::tree::Action::Fold)));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!((fold - 1.0).abs() < 1e-5, "fold {fold}");
        let nh = ipn.regrets.len() / ipn.actions.len();
        // The first cap is `0.15 * pot * mass`. Later passes see the
        // pure root, so the fold regret is not that single product.
        for h in 0..nh {
            assert_eq!(ipn.regrets[h].to_bits(), 0x41b4_0026);
            assert_eq!(ipn.regrets[nh + h], 0.0);
        }
        assert!(ipn.regrets.iter().all(|&r| r >= 0.0));
        let Node::Action(chk) = &root.children[0] else {
            panic!("check child")
        };
        let check = mean_row(&chk.strat_sum, 0, chk.actions.len());
        assert!((check - 1.0).abs() < 1e-5, "check back {check}");
    }

    /// The fresh facing row is the zero-counter fold. +80 does not cover
    /// the showdown loss, so the call is the vector residual `2^-24`.
    /// +120 does call. The fold regret
    /// is already 1, so the side weights are not both 0 and the row is not
    /// the `1/2` fallback. The root's in-width hand starts at `1/2`, so a
    /// bet bonus moves it. The child walk finishes first. A check bonus
    /// pulls the root the other way.
    #[test]
    fn pio_cfr_facing_incentive_moves_the_call() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let once = |call_bonus: Option<f32>, root_bonus: Option<f32>| {
            let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
            {
                let Node::Action(root) = &mut g.root else {
                    panic!("root")
                };
                if let Some(b) = root_bonus {
                    root.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
                }
                let Node::Action(ipn) = &mut root.children[1] else {
                    panic!("bet child")
                };
                assert!(matches!(ipn.actions.first(), Some(crate::tree::Action::Fold)));
                if let Some(b) = call_bonus {
                    ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
                }
            }
            g.iterate_pio_cfr();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let bet = mean_row(&root.strat_sum, 1, root.actions.len());
            let Node::Action(ipn) = &root.children[1] else {
                panic!("bet child")
            };
            let call = mean_row(&ipn.strat_sum, 1, ipn.actions.len());
            (bet, call)
        };
        let (bet0, call0) = once(None, None);
        let (bet_root, call_root) = once(None, Some(8.0));
        let (_, call_low) = once(Some(80.0), None);
        let (_, call_hi) = once(Some(120.0), None);
        let (_, call_neg) = once(Some(-50.0), None);
        // The call is the last action. A zero side weight does not store
        // 0 there: the vector lane writes `1 -` the fold product.
        assert_eq!(call0.to_bits(), 0x3380_0000);
        assert_eq!(call_low.to_bits(), 0x3380_0000, "low {call_low:e}");
        assert!(call_hi > 0.5 && call_hi < 1.0, "call {call_hi}");
        assert_eq!(call_neg.to_bits(), 0x3380_0000);
        assert!(
            (bet_root - bet0).abs() > 1e-4,
            "bet bonus did not move {bet_root} vs {bet0}"
        );
        assert_eq!(call_root.to_bits(), call0.to_bits());
        let mut gcheck = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut gcheck.root else {
                panic!("root")
            };
            root.pio.get_or_insert_with(Default::default).incentives = Some(vec![10_000.0, 0.0]);
        }
        gcheck.iterate_pio_cfr();
        let Node::Action(root) = &gcheck.root else {
            panic!("root")
        };
        let bet_moved = mean_row(&root.strat_sum, 1, root.actions.len());
        assert!(bet_moved < bet0, "check bonus left the bet at {bet_moved}");
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, 120.0]);
        }
        g.iterate_pio_cfr();
        g.iterate_pio_cfr();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child")
        };
        let call2 = mean_row(&ipn.strat_sum, 1, ipn.actions.len());
        assert!(call2 > 0.5, "second pass {call2}");
    }

    /// Flag-0 `set_strategy` keeps source rows `0 .. n-2` and rebuilds the last
    /// action as `1 - sum` with no floor. `small` is `0x140131370`: those
    /// fronts take the biased float16 map and the remainder floors at 0.
    /// Fewer than two actions stores nothing.
    #[test]
    fn original_pio_set_strategy_keeps_the_source_fronts() {
        let mut raw = [0.2f32, 0.3, 0.9];
        original_pio_set_strategy_hand(&mut raw, false);
        assert_eq!(raw[0].to_bits(), 0.2f32.to_bits());
        assert_eq!(raw[1].to_bits(), 0.3f32.to_bits());
        let sum = 0.2f32 + 0.3f32;
        assert_eq!(raw[2].to_bits(), (1.0 - sum).to_bits());

        let mut two = [0.2f32, 0.3];
        original_pio_set_strategy_hand(&mut two, false);
        assert_eq!(two[0].to_bits(), 0.2f32.to_bits());
        assert_eq!(two[1].to_bits(), (1.0 - 0.2f32).to_bits());

        let mut over = [0.6f32, 0.6, 0.1];
        original_pio_set_strategy_hand(&mut over, false);
        assert_eq!(over[0].to_bits(), 0.6f32.to_bits());
        assert_eq!(over[1].to_bits(), 0.6f32.to_bits());
        assert_eq!(over[2].to_bits(), (1.0 - (0.6f32 + 0.6f32)).to_bits());

        let mut one = [0.4f32];
        original_pio_set_strategy_hand(&mut one, false);
        assert_eq!(one[0].to_bits(), 0.4f32.to_bits());
        let mut empty = [0.0f32; 0];
        original_pio_set_strategy_hand(&mut empty, true);

        let mut packed = [0.6f32, 0.2, 0.9];
        original_pio_set_strategy_hand(&mut packed, true);
        let a = original_pio_f16(0.6);
        let b = original_pio_f16(0.2);
        assert_ne!(a.to_bits(), 0.6f32.to_bits());
        assert_eq!(packed[0].to_bits(), a.to_bits());
        assert_eq!(packed[1].to_bits(), b.to_bits());
        let rem = 1.0 - (a + b);
        let last = if rem > 0.0 { rem } else { 0.0 };
        assert_eq!(packed[2].to_bits(), last.to_bits());

        let mut floored = [0.9f32, 0.9, 0.1];
        original_pio_set_strategy_hand(&mut floored, true);
        assert_eq!(floored[0].to_bits(), original_pio_f16(0.9).to_bits());
        assert_eq!(floored[1].to_bits(), original_pio_f16(0.9).to_bits());
        assert_eq!(floored[2].to_bits(), 0.0f32.to_bits());
    }

    /// `0x140134d8b`. A lane whose regret sum is ordered and not 0 is
    /// action 0 over that sum. +0, −0, and NaN store `1/count`.
    #[test]
    fn pio_cfr_regret_share_divides_a_nonzero_sum() {
        let rows = [
            3.0f32,
            -0.0,
            f32::NAN,
            1.0,
            1.0,
            0.0,
            1.0,
            -1.0,
        ];
        let out = pio_cfr_regret_share(&rows, 2, 4);
        assert_eq!(out[0].to_bits(), 0.75f32.to_bits());
        assert_eq!(out[1].to_bits(), 0.5f32.to_bits());
        assert_eq!(out[2].to_bits(), 0.5f32.to_bits());
        assert_eq!(out[3].to_bits(), 0.5f32.to_bits());
    }

    /// Bit 15 scales every regret row by the winning lane and keeps the
    /// unscaled fronts as the strategy. A tie stays on action 0. A
    /// non-positive numerator becomes 1. A zero max skips the divide.
    #[test]
    fn pio_cfr_set_strategy_scales_the_regrets() {
        let mut regrets = [1.0f32, 7.0];
        let mut strat = [9.0f32, 9.0];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.2, 0.3], false);
        let scale = 7.0f32 / 0.3f32;
        assert_eq!(regrets[0].to_bits(), (0.2f32 * scale).to_bits());
        assert_eq!(regrets[1].to_bits(), 7.0f32.to_bits());
        assert_eq!(strat[0].to_bits(), 0.2f32.to_bits());
        assert_eq!(strat[1].to_bits(), (1.0 - 0.2f32).to_bits());

        let mut regrets = [2.0f32, 9.0];
        let mut strat = [0.0f32, 0.0];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.4, 0.4], false);
        assert_eq!(regrets[0].to_bits(), 2.0f32.to_bits());
        assert_eq!(regrets[1].to_bits(), 2.0f32.to_bits());
        assert_eq!(strat[0].to_bits(), 0.4f32.to_bits());
        assert_eq!(strat[1].to_bits(), (1.0 - 0.4f32).to_bits());

        let mut regrets = [0.0f32, -1.0];
        let mut strat = [0.0f32, 0.0];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.2, 0.5], false);
        assert_eq!(regrets[0].to_bits(), 0.4f32.to_bits());
        assert_eq!(regrets[1].to_bits(), 1.0f32.to_bits());

        let mut regrets = [f32::NAN, 2.0];
        let mut strat = [0.0f32, 0.0];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.5, 0.1], false);
        assert!(regrets[0].is_nan());
        assert!(regrets[1].is_nan());
        assert_eq!(strat[0].to_bits(), 0.5f32.to_bits());
        assert_eq!(strat[1].to_bits(), (1.0 - 0.5f32).to_bits());

        let mut regrets = [3.0f32, 4.0];
        let mut strat = [1.0f32, 1.0];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.0, -0.5], false);
        assert_eq!(regrets[0].to_bits(), (0.0f32 * 0.0f32).to_bits());
        assert_eq!(regrets[1].to_bits(), (0.0f32 * -0.5f32).to_bits());
        assert_eq!(strat[0].to_bits(), 0.0f32.to_bits());
        assert_eq!(strat[1].to_bits(), 1.0f32.to_bits());

        let mut regrets = [0.25f32, 8.0, 8.0];
        let mut strat = [0.0f32; 3];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.6, 0.6, 0.1], false);
        let scale = 0.25f32 / 0.6f32;
        assert_eq!(regrets[0].to_bits(), (0.6f32 * scale).to_bits());
        assert_eq!(regrets[1].to_bits(), (0.6f32 * scale).to_bits());
        assert_eq!(regrets[2].to_bits(), (0.1f32 * scale).to_bits());
        assert_eq!(strat[0].to_bits(), 0.6f32.to_bits());
        assert_eq!(strat[1].to_bits(), 0.6f32.to_bits());
        assert_eq!(strat[2].to_bits(), (1.0 - (0.6f32 + 0.6f32)).to_bits());

        let mut regrets = [5.0f32, 1.5, 5.0, 4.0];
        let mut strat = [9.0f32; 4];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 2, 1, &[0.2, 0.8], false);
        assert_eq!(regrets[0].to_bits(), 5.0f32.to_bits());
        assert_eq!(regrets[2].to_bits(), 5.0f32.to_bits());
        let scale = 4.0f32 / 0.8f32;
        assert_eq!(regrets[1].to_bits(), (0.2f32 * scale).to_bits());
        assert_eq!(regrets[3].to_bits(), 4.0f32.to_bits());
        assert_eq!(strat[1].to_bits(), 0.2f32.to_bits());
        assert_eq!(strat[3].to_bits(), (1.0 - 0.2f32).to_bits());
        assert_eq!(strat[0].to_bits(), 9.0f32.to_bits());

        let mut regrets = [1.0f32, 3.0];
        let mut strat = [0.0f32, 0.0];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.2, 0.6], true);
        let scale = 3.0f32 / 0.6f32;
        assert_eq!(regrets[0].to_bits(), (0.2f32 * scale).to_bits());
        assert_eq!(regrets[1].to_bits(), (0.6f32 * scale).to_bits());
        let mut packed = [0.2f32, 0.6];
        quantize_pio_cfr_small(&mut packed);
        assert_ne!(packed[0].to_bits(), 0.2f32.to_bits());
        assert_eq!(strat[0].to_bits(), packed[0].to_bits());
        assert_eq!(strat[1].to_bits(), packed[1].to_bits());

        let mut regrets = [1.0f32];
        let mut strat = [1.0f32];
        pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.4], false);
        assert_eq!(regrets[0].to_bits(), 1.0f32.to_bits());
        assert_eq!(strat[0].to_bits(), 1.0f32.to_bits());
    }

    /// The blend. A reach at or below f64 `5e-5` leaves the row alone. A larger
    /// reach moves the stored front toward the positive part and rebuilds the
    /// last action as the residual.
    #[test]
    fn original_pio_hand_blends_toward_the_better_action() {
        let mut s = [0.0f32; 2];
        // Width at most 7 stays on the exact tail.
        original_pio_hand(&[0.25, 0.0], &[0.0, 10.0], 1.0, 0.5, 0, 0, &mut s);
        assert_eq!(s[0].to_bits(), 0x3d99999a);
        assert_eq!(s[1].to_bits(), 0x3f6ccccd);
        original_pio_hand(&[0.25, 0.0], &[0.0, 10.0], 1e-8, 0.5, 0, 0, &mut s);
        assert_eq!(s[0].to_bits(), 0.25f32.to_bits());
        assert_eq!(s[1].to_bits(), 0.75f32.to_bits());
        let mut t = [0.0f32; 3];
        original_pio_hand(&[0.5, 0.5, 0.0], &[3.0, 1.0, 0.0], 2.0, 0.25, 0, 0, &mut t);
        assert_eq!(t[0].to_bits(), 0x3f1c11f7);
        assert_eq!(t[1].to_bits(), 0x3ec7dc12);
        assert_eq!(t[2].to_bits(), 0);
    }

    /// Width 1326 lane 0 takes `vrcpps` on every divide. Lane 1320 divides
    /// action 0 with `vdivps` and takes `vrcpps` on the later actions, the
    /// reach, and `sum_pos`. Lane 1324 is `vdivss` throughout. The three
    /// stored rows differ.
    #[test]
    fn original_pio_vector_lane_takes_the_newton_step() {
        assert!(original_pio_weight_newton(1326, 0, 0));
        assert!(original_pio_weight_newton(1326, 1319, 1));
        assert!(!original_pio_weight_newton(1326, 1320, 0));
        assert!(original_pio_weight_newton(1326, 1320, 1));
        assert!(original_pio_weight_newton(1326, 1323, 2));
        assert!(!original_pio_weight_newton(1326, 1324, 1));
        assert!(!original_pio_weight_newton(1326, 1325, 0));
        assert!(original_pio_weight_newton(1081, 1079, 0));
        assert!(!original_pio_weight_newton(1081, 1080, 0));
        assert!(!original_pio_weight_newton(1081, 1080, 1));
        assert!(!original_pio_weight_newton(1081, 1126, 0));
        assert!(original_pio_alpha_newton(1326, 1323));
        assert!(!original_pio_alpha_newton(1326, 1324));
        assert!(original_pio_alpha_newton(1081, 1079));
        assert!(!original_pio_alpha_newton(1081, 1080));
        assert!(original_pio_target_newton(1326, 1323));
        assert!(!original_pio_target_newton(1326, 1324));
        assert!(original_pio_target_newton(1081, 1079));
        assert!(!original_pio_target_newton(1081, 1080));

        let old = [0.45f32, 0.3, 0.0];
        let av = [3.0f32, 1.0, 0.0];
        let mut ymm = [0.0f32; 3];
        let mut tail4 = [0.0f32; 3];
        let mut scalar = [0.0f32; 3];
        original_pio_hand(&old, &av, 0.25, 0.05, 1326, 0, &mut ymm);
        original_pio_hand(&old, &av, 0.25, 0.05, 1326, 1320, &mut tail4);
        original_pio_hand(&old, &av, 0.25, 0.05, 1326, 1324, &mut scalar);
        assert_eq!(ymm[0].to_bits(), 0x3f47_3d53);
        assert_eq!(ymm[1].to_bits(), 0x3df7_ae9b);
        assert_eq!(ymm[2].to_bits(), 0x3dce_66d0);
        assert_eq!(tail4[0].to_bits(), 0x3f47_3d54);
        assert_eq!(tail4[1].to_bits(), 0x3df7_ae99);
        assert_eq!(tail4[2].to_bits(), 0x3dce_66c8);
        assert_eq!(scalar[0].to_bits(), 0x3f47_3d53);
        assert_eq!(scalar[1].to_bits(), 0x3df7_ae96);
        assert_eq!(scalar[2].to_bits(), 0x3dce_66d0);

        let x = 0.45 + ORIGINAL_PIO_WEIGHT;
        let r = rcp_raw(x);
        let inv = (r + r) - r * (x * r);
        assert_ne!((0.45f32 * inv).to_bits(), (0.45f32 / x).to_bits());
    }

    /// River KK vs QQ. The OOP root does not take the mask. The one combo
    /// below the width starts at `1/n` and stays there: check and the
    /// uncalled bet pay the same pot. A combo past the width is not a lane,
    /// stays 0, and plays the last action. IP takes the mask and starts at
    /// the zero-counter fold.
    #[test]
    fn original_pio_inits_uniform_then_blends() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.iterate_original_pio();
        assert_eq!(g.iteration, 1);
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let n_act = root.actions.len();
        let n = root.strat_sum.len() / n_act;
        let width = hand_width(&root.board) as usize;
        let mut inside = 0;
        let mut past = 0;
        for (h, &(c1, c2)) in g.t.hands[0].iter().enumerate() {
            let idx = combo_index(c1, c2);
            let bet = root.strat_sum[n + h];
            if idx >= width {
                past += 1;
                assert_eq!(root.strat_sum[h].to_bits(), 0.0f32.to_bits());
                assert_eq!(bet.to_bits(), 1.0f32.to_bits());
            } else {
                inside += 1;
                assert_eq!(root.strat_sum[h].to_bits(), 0.5f32.to_bits());
                assert_eq!(bet.to_bits(), 0.5f32.to_bits());
            }
        }
        assert_eq!(inside, 1);
        assert_eq!(past, 2);
        let Node::Action(faced) = &root.children[1] else {
            panic!("bet child")
        };
        let call = mean_row(&faced.strat_sum, 1, faced.actions.len());
        assert_eq!(call.to_bits(), 0.0f32.to_bits(), "call {call}");
    }

    /// `0x14013df40` after the load in `0x14013b4f0`. The OOP root's last
    /// child is the bet, so `0x1400295e0` returns 0 and each combo below
    /// the width stores `1/n`. A combo past the width stays 0. IP always
    /// takes the mask. A zero stored front gathers as 0, so the
    /// counter is 0: `1/(n-1)` on the fronts and the residual on the last.
    /// A two-action OOP node whose last child has OOP behind is primed with
    /// last-action `1` first. The nuts have nothing stronger, so their
    /// counter stays 0 and the row is pure action 0. A weaker hand that
    /// does not share a card takes the nonzero counter and stores `1/n`.
    #[test]
    fn original_pio_river_init_uses_the_mask() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        let ip_n = {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert!(root.strat_sum.iter().all(|&s| s == 0.0));
            assert!(!river_equal_uses_mask(root.player, &root.children));
            let Node::Action(faced) = &root.children[1] else {
                panic!("bet child")
            };
            assert_eq!(faced.player, 1);
            assert!(faced.strat_sum.iter().all(|&s| s == 0.0));
            assert!(river_equal_uses_mask(faced.player, &faced.children));
            faced.actions.len()
        };
        original_pio_init(&mut g.root, &g.t.hands, false);
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let n_act = root.actions.len();
        let n = root.strat_sum.len() / n_act;
        let share = 1.0f32 / n_act as f32;
        let width = hand_width(&root.board) as usize;
        let mut inside = 0;
        let mut past = 0;
        for (h, &(c1, c2)) in g.t.hands[0].iter().enumerate() {
            let want = if combo_index(c1, c2) >= width {
                past += 1;
                0.0f32
            } else {
                inside += 1;
                share
            };
            for k in 0..n_act {
                assert_eq!(root.strat_sum[k * n + h].to_bits(), want.to_bits());
            }
        }
        assert_eq!(inside, 1);
        assert_eq!(past, 2);
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let Node::Action(faced) = &root.children[1] else {
            panic!("bet child")
        };
        assert_eq!(faced.actions.len(), ip_n);
        let n = faced.strat_sum.len() / ip_n;
        let front = 1.0f32 / (ip_n - 1) as f32;
        let mut acc = 0.0f32;
        for _ in 0..ip_n - 1 {
            acc += front;
        }
        let last = 1.0 - acc;
        assert_ne!(front.to_bits(), (1.0 / ip_n as f32).to_bits());
        for h in 0..n {
            for k in 0..ip_n - 1 {
                assert_eq!(
                    faced.strat_sum[k * n + h].to_bits(),
                    front.to_bits(),
                    "hand {h} action {k}"
                );
            }
            assert_eq!(
                faced.strat_sum[(ip_n - 1) * n + h].to_bits(),
                last.to_bits()
            );
        }
        assert!(faced.regrets.iter().all(|&r| r == 0.0));

        let wide = Range::parse("KK,22").unwrap();
        let mut primed = Game::new(cfg, [&wide, &ip]).unwrap();
        {
            let Node::Action(root) = &mut primed.root else {
                panic!("root")
            };
            assert_eq!(root.player, 0);
            assert_eq!(root.actions.len(), 2);
            match root.children.last_mut() {
                Some(Node::Action(a)) => a.invested = [0.0, 50.0],
                Some(Node::Fold { invested, .. } | Node::Showdown { invested, .. }) => {
                    *invested = [0.0, 50.0];
                }
                _ => panic!("last child"),
            }
            assert!(river_equal_uses_mask(root.player, &root.children));
        }
        original_pio_init(&mut primed.root, &primed.t.hands, false);
        let Node::Action(root) = &primed.root else {
            panic!("root")
        };
        let n = root.strat_sum.len() / 2;
        let mut kings = 0;
        let mut deuces = 0;
        for (h, &hand) in primed.t.hands[0].iter().enumerate() {
            let pair = (hand.0 / 4, hand.1 / 4);
            let (a0, a1) = if pair == (11, 11) {
                kings += 1;
                (1.0f32, 0.0f32)
            } else if pair == (0, 0) {
                deuces += 1;
                (0.5, 0.5)
            } else {
                panic!("hand {hand:?}");
            };
            assert_eq!(root.strat_sum[h].to_bits(), a0.to_bits(), "{hand:?}");
            assert_eq!(root.strat_sum[n + h].to_bits(), a1.to_bits(), "{hand:?}");
        }
        assert_eq!(kings, 3);
        assert_eq!(deuces, 3);
    }

    /// `small_strats on` packs each front probability through the biased
    /// float16 map. `0.5` and `1` survive. `0.3` does not, and a second
    /// pack leaves it there. A root that already holds `0.3` is left by
    /// the tie, then the small walk packs that front.
    #[test]
    fn original_pio_small_strats_packs_the_stored_row() {
        assert_eq!(original_pio_f16(0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(original_pio_f16(0.5).to_bits(), 0.5f32.to_bits());
        assert_eq!(original_pio_f16(1.0).to_bits(), 1.0f32.to_bits());
        let q = original_pio_f16(0.3);
        assert_ne!(q.to_bits(), 0.3f32.to_bits());
        assert_eq!(original_pio_f16(q).to_bits(), q.to_bits());

        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut full = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        let mut small = Game::new(cfg, [&oop, &ip]).unwrap();
        for g in [&mut full, &mut small] {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            assert_eq!(root.actions.len(), 2);
            let n = root.strat_sum.len() / 2;
            for h in 0..n {
                root.strat_sum[h] = 0.3;
                root.strat_sum[n + h] = 0.7;
            }
        }
        full.iterate_original_pio();
        small.iterate_original_pio_mode(true);
        let Node::Action(a) = &full.root else { panic!("root") };
        let Node::Action(b) = &small.root else { panic!("root") };
        assert_ne!(a.strat_sum, b.strat_sum);
        let n_act = a.actions.len();
        let n = a.strat_sum.len() / n_act;
        for h in 0..n {
            let mut packed = vec![0.0f32; n_act];
            for i in 0..n_act {
                packed[i] = a.strat_sum[i * n + h];
            }
            quantize_original_pio_small(&mut packed);
            for i in 0..n_act {
                assert_eq!(
                    b.strat_sum[i * n + h].to_bits(),
                    packed[i].to_bits(),
                    "action {i} hand {h}"
                );
            }
        }
    }

    /// A zero-counter fold plays the call at 0, so that action's weight is
    /// 0 and `acc` stays 0: a call bonus, even one that covers the showdown
    /// loss, does not move it. A row that already plays the call at `1/2`
    /// has weight on both actions, and +4 raises the call. The root starts
    /// at `1/2`, so a bet bonus breaks the tie. The child walk finishes
    /// first. A check bonus pulls the root the other way.
    #[test]
    fn original_pio_facing_incentive_moves_the_call() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let once = |call_bonus: Option<f32>, root_bonus: Option<f32>| {
            let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
            {
                let Node::Action(root) = &mut g.root else {
                    panic!("root")
                };
                if let Some(b) = root_bonus {
                    root.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
                }
                let Node::Action(ipn) = &mut root.children[1] else {
                    panic!("bet child")
                };
                assert!(matches!(ipn.actions.first(), Some(crate::tree::Action::Fold)));
                if let Some(b) = call_bonus {
                    ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
                }
            }
            g.iterate_original_pio();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let bet = mean_row(&root.strat_sum, 1, root.actions.len());
            let Node::Action(ipn) = &root.children[1] else {
                panic!("bet child")
            };
            let call = mean_row(&ipn.strat_sum, 1, ipn.actions.len());
            (bet, call)
        };
        let (bet0, call0) = once(None, None);
        let (bet_root, call_root) = once(None, Some(8.0));
        let (_, call_pos) = once(Some(4.0), None);
        let (_, call_neg) = once(Some(-4.0), None);
        let (_, call_cover) = once(Some(120.0), None);
        assert_eq!(call0.to_bits(), 0.0f32.to_bits());
        assert_eq!(call_pos.to_bits(), 0.0f32.to_bits());
        assert_eq!(call_neg.to_bits(), 0.0f32.to_bits());
        assert_eq!(call_cover.to_bits(), 0.0f32.to_bits());
        assert!(
            (bet_root - bet0).abs() > 1e-4,
            "bet bonus did not move {bet_root} vs {bet0}"
        );
        assert_eq!(call_root.to_bits(), call0.to_bits());
        let mixed = |bonus: f32| {
            let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
            {
                let Node::Action(root) = &mut g.root else {
                    panic!("root")
                };
                let Node::Action(ipn) = &mut root.children[1] else {
                    panic!("bet child")
                };
                ipn.strat_sum.fill(0.5);
                ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, bonus]);
            }
            g.iterate_original_pio();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let Node::Action(ipn) = &root.children[1] else {
                panic!("bet child")
            };
            mean_row(&ipn.strat_sum, 1, ipn.actions.len())
        };
        let call_mix = mixed(0.0);
        let call_up = mixed(4.0);
        let call_down = mixed(-4.0);
        assert!((call_mix - 0.5).abs() > 1e-4, "mix stayed {call_mix}");
        assert!(call_up > call_mix, "up {call_up} base {call_mix}");
        assert!(call_down < call_mix, "down {call_down} base {call_mix}");
        let mut gcheck = Game::new(cfg, [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut gcheck.root else {
                panic!("root")
            };
            root.pio.get_or_insert_with(Default::default).incentives = Some(vec![10_000.0, 0.0]);
        }
        gcheck.iterate_original_pio();
        let Node::Action(root) = &gcheck.root else {
            panic!("root")
        };
        let bet_check = mean_row(&root.strat_sum, 1, root.actions.len());
        assert!(bet_check < bet0, "check bonus left the bet at {bet_check} base {bet0}");
    }

    /// A pure strategy whose played action is the only one with weight has
    /// alpha 0. Two lines that pay the same pot do too. One pass leaves both.
    #[test]
    fn original_pio_stays_put_on_a_tie() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            root.strat_sum.fill(0.5);
            let Node::Action(ip_check) = &mut root.children[0] else {
                panic!("check")
            };
            let n = ip_check.strat_sum.len() / ip_check.actions.len();
            ip_check.strat_sum.fill(0.0);
            for h in 0..n {
                ip_check.strat_sum[h] = 1.0;
            }
            let Node::Action(ip_bet) = &mut root.children[1] else {
                panic!("bet")
            };
            let n = ip_bet.strat_sum.len() / ip_bet.actions.len();
            ip_bet.strat_sum.fill(0.0);
            for h in 0..n {
                ip_bet.strat_sum[h] = 1.0;
            }
        }
        let before = {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            root.strat_sum.clone()
        };
        g.iterate_original_pio();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.strat_sum, before);
        let Node::Action(ip_bet) = &root.children[1] else {
            panic!("bet")
        };
        let fold = mean_row(&ip_bet.strat_sum, 0, ip_bet.actions.len());
        assert!((fold - 1.0).abs() < 1e-6, "fold {fold}");
    }

    /// One flop size reverses the lead once, so the low polynomial runs.
    /// Two sizes reverse it twice, so the high arm runs. Child 0 is check
    /// or fold, so the chip ratio stays 0 and the multiplier is 1.5.
    /// KK and QQ on `Kc Qd 7h` are six live combos.
    #[test]
    fn original_pio_flop_step_follows_the_lead_arm() {
        let one = flop_game(&[100.0]);
        assert_eq!(original_pio_leads(&one.root), 1);
        assert_eq!(original_pio_chip_ratio(&one.root).to_bits(), 0);
        assert_eq!(original_pio_range_lanes(&one.t.hands), 6);
        assert_eq!(
            original_pio_root_step(3, &one.root, &one.t.hands).to_bits(),
            0x3f9a2d0f
        );
        let two = flop_game(&[50.0, 100.0]);
        assert!(original_pio_leads(&two.root) > 1);
        assert_eq!(original_pio_chip_ratio(&two.root).to_bits(), 0);
        assert_eq!(
            original_pio_root_step(3, &two.root, &two.t.hands).to_bits(),
            0x3f82e2eb
        );
    }

    /// A missing class member contributes 0 and still divides. On `AhKhQh`
    /// the three off-suit deuce pairs are one class.
    #[test]
    fn suit_class_average_divides_by_the_full_class() {
        let board = parse_board("AhKhQh").unwrap();
        let map = suit_iso(&board).unwrap();
        let hands = [(1u8, 0u8), (3, 1)];
        let mut row = vec![3.0f64, 9.0];
        average_suit_class(&mut row, &hands, &map);
        assert_eq!(row[0].to_bits(), 4.0f64.to_bits());
        assert_eq!(row[1].to_bits(), 4.0f64.to_bits());
        let mut kept = vec![5.0f64, 9.0];
        let rainbow = parse_board("KcQd7h").unwrap();
        average_suit_class_rows(true, &rainbow, &hands, &mut [kept.clone()], &mut kept);
        assert_eq!(kept[0], 5.0);
        assert_eq!(kept[1], 9.0);
    }

    /// The acting update averages before it stores. `AcKd` shares a card
    /// with `AcKc`, so its matchup is 0 and a check incentive does not
    /// move it. `AdKs` does not share a card, so the same incentive does.
    /// On `AhKhQh` those two combos are one suit class and the stored rows
    /// match. A five-card board never enters, so the rows stay split.
    #[test]
    fn pio_cfr_suit_iso_averages_a_monotone_flop() {
        // `walk` 0 is `pio_cfr`, 1 is `original_pio`.
        let rows = |board: &str, on: bool, walk: u8| {
            let board = parse_board(board).unwrap();
            let street = board.len() - 3;
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][street].bet = vec![100.0];
            cfg.sizes[1][street].bet = vec![100.0];
            let oop = Range::parse("AK").unwrap();
            let ip = Range::parse("AcKc").unwrap();
            let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
            g.suit_iso = on;
            {
                let Node::Action(root) = &mut g.root else {
                    panic!("root")
                };
                let mut inc = vec![0.0f32; root.actions.len()];
                inc[0] = 10_000.0;
                root.pio.get_or_insert_with(Default::default).incentives = Some(inc);
            }
            if walk == 0 {
                g.iterate_pio_cfr();
            } else {
                g.iterate_original_pio();
            }
            let find = |cards: (u8, u8)| {
                g.t.hands[0]
                    .iter()
                    .position(|&p| p == cards || p == (cards.1, cards.0))
                    .expect("hand")
            };
            // AcKd blocks AcKc. AdKs does not. Both are offsuit AK.
            let blocked = find((48, 45));
            let clear = find((49, 47));
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let n_act = root.actions.len();
            let h = root.strat_sum.len() / n_act;
            let row = |hand: usize| -> Vec<f32> {
                (0..n_act)
                    .map(|a| root.strat_sum[a * h + hand])
                    .collect()
            };
            (row(blocked), row(clear))
        };
        let off = rows("AhKhQh", false, 0);
        let on = rows("AhKhQh", true, 0);
        assert_ne!(off.0, off.1, "blocker did not split the cfr row {off:?}");
        assert_eq!(on.0, on.1, "cfr class mean {on:?}");
        assert_ne!(on.0, off.0, "averaging a dead combo left it unchanged");
        let river_off = rows("AhKhQh2c3d", false, 0);
        let river_on = rows("AhKhQh2c3d", true, 0);
        assert_eq!(river_off, river_on);
        assert_ne!(river_off.0, river_off.1, "river split {river_off:?}");
        let blend_off = rows("AhKhQh", false, 1);
        let blend_on = rows("AhKhQh", true, 1);
        assert_ne!(
            blend_off.0, blend_off.1,
            "blocker did not split the blend {blend_off:?}"
        );
        assert_eq!(blend_on.0, blend_on.1, "blend class mean {blend_on:?}");
    }

    /// `v4_small` and `v4_large` average on the same build bit. The type-4
    /// root is what stores it, and a hiros root stands in for that store.
    /// `AcKd` has no matchup against `AcKc`, so its row stays the zero fill.
    /// `AdKs` is updated. The class mean writes both rows.
    #[test]
    fn v4_suit_iso_averages_a_monotone_flop() {
        let rows = |board: &str, on: bool, large: bool| {
            let board = parse_board(board).unwrap();
            let street = board.len() - 3;
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 100.0,
                ..Default::default()
            };
            cfg.sizes[0][street].bet = vec![100.0];
            cfg.sizes[1][street].bet = vec![100.0];
            let oop = Range::parse("AK").unwrap();
            let ip = Range::parse("AcKc").unwrap();
            let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
            g.suit_iso = on;
            if large {
                g.iterate_v4_large();
            } else {
                g.iterate_v4_small();
            }
            let find = |cards: (u8, u8)| {
                g.t.hands[0]
                    .iter()
                    .position(|&p| p == cards || p == (cards.1, cards.0))
                    .expect("hand")
            };
            let blocked = find((48, 45));
            let clear = find((49, 47));
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let n_act = root.actions.len();
            let h = root.strat_sum.len() / n_act;
            let row = |hand: usize| -> Vec<f32> {
                (0..n_act)
                    .map(|a| root.strat_sum[a * h + hand])
                    .collect()
            };
            (row(blocked), row(clear))
        };
        let off = rows("AhKhQh", false, false);
        let on = rows("AhKhQh", true, false);
        assert_ne!(off.0, off.1, "v4_small did not split {off:?}");
        assert_eq!(on.0, on.1, "v4_small class mean {on:?}");
        assert_ne!(on.0, off.0, "v4_small left the dead combo");
        let river_off = rows("AhKhQh2c3d", false, false);
        let river_on = rows("AhKhQh2c3d", true, false);
        assert_eq!(river_off, river_on);
        let large_off = rows("AhKhQh", false, true);
        let large_on = rows("AhKhQh", true, true);
        assert_ne!(large_off.0, large_off.1, "v4_large did not split {large_off:?}");
        assert_eq!(large_on.0, large_on.1, "v4_large class mean {large_on:?}");
    }

    fn flop_game(bets: &[f64]) -> Game {
        let board = parse_board("Kc Qd 7h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 400.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = bets.to_vec();
        cfg.sizes[1][0].bet = bets.to_vec();
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        Game::new(cfg, [&oop, &ip]).unwrap()
    }

    /// Check, half pot, pot. KK prefers the pot-sized bet. QQ still folds.
    /// Regrets stay zero.
    #[test]
    fn v4_small_prefers_the_larger_bet() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 400.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0];
        cfg.sizes[1][2].bet = vec![50.0, 100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..40 {
            g.iterate_v4_small();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 3);
        assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let check = mean_row(&root.strat_sum, 0, 3);
        let pot_bet = mean_row(&root.strat_sum, 2, 3);
        assert!(check < 0.25, "check {check}");
        assert!(pot_bet > 0.5, "pot bet {pot_bet}");
        let Node::Action(ipn) = &root.children[2] else {
            panic!("pot-bet child")
        };
        assert!(matches!(
            ipn.actions.first(),
            Some(crate::tree::Action::Fold)
        ));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.6, "fold {fold}");
    }

    /// Check plus bets of 50, 100, and 150. Calling the largest wins the most,
    /// so KK moves onto that action and QQ folds it. Regrets stay zero.
    #[test]
    fn v4_small_prefers_the_largest_bet() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 400.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0];
        cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..40 {
            g.iterate_v4_small();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 4);
        assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let means: Vec<f32> = (0..4).map(|i| mean_row(&root.strat_sum, i, 4)).collect();
        assert!(means[0] < 0.25, "check {means:?}");
        assert!(means[3] > 0.4, "largest {means:?}");
        let Node::Action(ipn) = &root.children[3] else {
            panic!("largest-bet child")
        };
        assert!(matches!(
            ipn.actions.first(),
            Some(crate::tree::Action::Fold)
        ));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.6, "fold {fold}");
    }

    /// Check plus bets of 50, 100, 150, and 200. The five-action scalar loop
    /// moves KK onto the largest bet and QQ onto the fold. Regrets stay zero.
    #[test]
    fn v4_small_prefers_the_largest_of_five() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 500.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0, 200.0];
        cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0, 200.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..40 {
            g.iterate_v4_small();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 5);
        assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let means: Vec<f32> = (0..5).map(|i| mean_row(&root.strat_sum, i, 5)).collect();
        assert!(means[0] < 0.25, "check {means:?}");
        assert!(means[4] > 0.35, "largest {means:?}");
        let Node::Action(ipn) = &root.children[4] else {
            panic!("largest-bet child")
        };
        assert!(matches!(
            ipn.actions.first(),
            Some(crate::tree::Action::Fold)
        ));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.6, "fold {fold}");
    }

    /// Two actions. A lane below `width & !7` stores raw `vrsqrtps` and
    /// `vrcpps` of the sum. A lane at that index stores the Newton tail.
    /// The stored word is the sqrt-pack, so the check compares the
    /// decoded front. KsKh is past combo 1081 and still in the width.
    #[test]
    fn v4_small_lane_splits_on_width() {
        let scale = f32::from_bits(0x3e75c28f);
        let c02 = f32::from_bits(0x3e4ccccc);
        let c099 = f32::from_bits(0x3f7d70a4);
        let c001 = f32::from_bits(0x3c23d70a);
        let (fw0, fw1) = decode_pair(65535, 0);
        let v0 = 1.0f32;
        let v1 = 5.0f32;
        let dot = fw0 * v0 + fw1 * v1;
        let d0 = v0 - dot;
        let d1 = v1 - dot;
        let packed = |vector: bool, c_street: f32| -> u32 {
            let x0 = c02 * d0 * d0;
            let x1 = c02 * d1 * d1;
            let (y0, y1) = if vector {
                (rsqrt_raw(x0 + c_street), rsqrt_raw(x1 + c_street))
            } else {
                (
                    rsqrt_newton(x0 + c_street),
                    rsqrt_newton(x1 + c_street),
                )
            };
            let q0 = c099 * fw0 * (1.0 + scale * d0 * y0) + c001 * fw0;
            let q1 = c099 * fw1 * (1.0 + scale * d1 * y1) + c001 * fw1;
            let (a0, a1) = if vector {
                (bitlog(q0, 0.5 * rcp_raw(q0)), bitlog(q1, 0.5 * rcp_raw(q1)))
            } else {
                (bitlog(q0, 0.5 / q0), bitlog(q1, 0.5 / q1))
            };
            let inv = if vector {
                rcp_raw(a0 + a1)
            } else {
                1.0 / (a0 + a1)
            };
            decode_pair(encode_pair(a0 * inv, a1 * inv).0, encode_pair(a0 * inv, a1 * inv).1).0.to_bits()
        };
        let run = |board: &[u8], oop: (u8, u8)| -> u32 {
            let mut a = crate::tree::ActionNode {
                player: 0,
                actions: vec![crate::tree::Action::Check; 2].into(),
                children: Default::default(),
                regrets: vec![0.0; 2].into(),
                strat_sum: vec![0.25; 2].into(),
                pot: 100.0,
                invested: [0.0, 0.0],
                board: board.to_vec().into(),
                id: 0,
                locked: false,
                pio: None,
                marked: false,
                dead_branch: false,
                packed: None,
                lock: None,
            };
            let g = Tables {
                hands: [vec![oop], vec![(3, 2)]],
                weights: [vec![1.0], vec![1.0]],
                same: [vec![-1], vec![-1]],
                card_hands: [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]],
                suit_perm: [vec![], vec![]],
                fast_iso: false,
                bunching: None,
            };
            v4_update(&mut a, &[vec![1.0f64], vec![5.0]], &g, &[1.0], 1.0);
            a.strat_sum[0].to_bits()
        };
        let flop_c = f32::from_bits(0x3c23d70a);
        let flop = parse_board("Kc Qd 7h").unwrap();
        let raw = packed(true, flop_c);
        let tail = packed(false, flop_c);
        assert_ne!(raw, tail);
        assert_eq!(run(&flop, (1, 0)), raw);
        assert_eq!(run(&flop, (51, 50)), tail);

        let river_c = f32::from_bits(0x358637bd);
        let river = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let width = hand_width(&river) as usize;
        let strength = river_strength_pos(&river);
        let kd_kh = (46u8, 45u8);
        let ks_kh = (47u8, 46u8);
        let at_vec = strength[combo_index(kd_kh.0, kd_kh.1)] as usize;
        let at_tail = strength[combo_index(ks_kh.0, ks_kh.1)] as usize;
        assert!(at_vec < width & !7);
        assert!(at_tail >= width & !7 && at_tail < width);
        assert!(combo_index(ks_kh.0, ks_kh.1) >= width);
        let raw_r = packed(true, river_c);
        let tail_r = packed(false, river_c);
        assert_ne!(raw_r, tail_r);
        assert_eq!(run(&river, kd_kh), raw_r);
        assert_eq!(run(&river, ks_kh), tail_r);
    }

    /// Same five-action river, with enough combos that lanes below
    /// `width & !7` take the raw eight-hand chunk of `0x1401728e0`.
    /// JJ+ moves onto the largest bet and the small pairs fold it.
    #[test]
    fn v4_small_wide_range_uses_the_eight_hand_chunk() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 500.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0, 200.0];
        cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0, 200.0];
        let oop = Range::parse("JJ+").unwrap();
        let ip = Range::parse("33,44,55,66").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..40 {
            g.iterate_v4_small();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 5);
        let n = root.strat_sum.len() / 5;
        assert!(n >= 8, "hand count {n}");
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let means: Vec<f32> = (0..5).map(|i| mean_row(&root.strat_sum, i, 5)).collect();
        assert!(means[0] < 0.25, "check {means:?}");
        assert!(means[4] > 0.35, "largest {means:?}");
        let Node::Action(ipn) = &root.children[4] else {
            panic!("largest-bet child")
        };
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.6, "fold {fold}");
    }

    /// Check plus seven bets. Eight actions take the vector body of
    /// `0x1401728e0`. KK moves onto the largest bet and QQ folds it.
    /// Regrets stay zero.
    #[test]
    fn v4_small_prefers_the_largest_of_eight() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 900.0,
            ..Default::default()
        };
        let bets: Vec<f64> = (1..=7).map(|i| i as f64 * 50.0).collect();
        cfg.sizes[0][2].bet = bets.clone();
        cfg.sizes[1][2].bet = bets;
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..40 {
            g.iterate_v4_small();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 8);
        assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let means: Vec<f32> = (0..8).map(|i| mean_row(&root.strat_sum, i, 8)).collect();
        assert!(means[0] < 0.25, "check {means:?}");
        assert!(means[7] > 0.25, "largest {means:?}");
        let Node::Action(ipn) = &root.children[7] else {
            panic!("largest-bet child")
        };
        assert!(matches!(
            ipn.actions.first(),
            Some(crate::tree::Action::Fold)
        ));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.5, "fold {fold}");
    }

    /// Check plus fifteen bets. Sixteen actions. Lanes below `width & !7`
    /// take the raw chunk. The lane at that bound takes the tail:
    /// `vrcpps` Newton of `q * 16` for every action, then an exact divide.
    /// KK moves onto the largest bet and QQ folds it. Regrets stay zero.
    #[test]
    fn v4_small_sixteen_actions_use_the_tail_newton() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 900.0,
            ..Default::default()
        };
        let bets: Vec<f64> = (1..=15).map(|i| i as f64 * 10.0).collect();
        cfg.sizes[0][2].bet = bets.clone();
        cfg.sizes[1][2].bet = bets;
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let n = g.t.hands[0].len();
        assert!(n < 8, "hand count {n}");
        for _ in 0..40 {
            g.iterate_v4_small();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 16);
        assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let means: Vec<f32> = (0..16).map(|i| mean_row(&root.strat_sum, i, 16)).collect();
        assert!(means[0] < 0.2, "check {means:?}");
        assert!(means[15] > means[0], "largest {means:?}");
        let Node::Action(ipn) = &root.children[15] else {
            panic!("largest-bet child")
        };
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.5, "fold {fold}");
    }

    /// One pot-sized bet on the turn and the river. The chance scale is
    /// `1 / (48 - board_len)`. KK moves onto the bet, regrets stay zero, the
    /// two EVs sum to the pot, and exploitability falls.
    #[test]
    fn v4_small_turn_bets_and_ev_sums_to_the_pot() {
        let board = parse_board("Ah 9d 5c 2s").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 200.0,
            ..Default::default()
        };
        for p in 0..2 {
            for st in 1..3 {
                cfg.sizes[p][st].bet = vec![100.0];
            }
        }
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.iterate_v4_small();
        let ex0 = g.exploitability().0;
        for _ in 0..24 {
            g.iterate_v4_small();
        }
        let (ex, _) = g.exploitability();
        let ev = g.ev();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 2);
        assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let bet = mean_row(&root.strat_sum, 1, 2);
        assert!(bet > 0.6, "bet {bet} ex0 {ex0} ex {ex}");
        assert!(ex < ex0, "ex {ex} !< {ex0}");
        assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
    }

    /// River KK vs QQ, one pot-sized bet, two-action v4 large.
    /// The front row moves on the first iteration. Regrets stay zero.
    /// A locked root keeps its row. The two EVs sum to the pot.
    #[test]
    fn v4_large_bets_the_nuts_and_folds() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.iterate_v4_large();
        let (bet, fold) = {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert!(root.regrets.iter().all(|&r| r == 0.0));
            assert!(root.pio.as_ref().is_some_and(|p| p.v4_large.is_some()));
            let bet = mean_row(&root.strat_sum, 1, root.actions.len());
            let Node::Action(ipn) = &root.children[1] else {
                panic!("bet child")
            };
            let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
            (bet, fold)
        };
        assert!(bet > 0.6, "bet {bet}");
        assert!(fold > 0.6, "fold {fold}");
        for _ in 0..20 {
            g.iterate_v4_large();
        }
        let (frozen, ev) = {
            let ev = g.ev();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert!(root.regrets.iter().all(|&r| r == 0.0));
            let bet = mean_row(&root.strat_sum, 1, root.actions.len());
            assert!(bet > 0.8, "bet after 21 {bet}");
            (root.strat_sum.clone(), ev)
        };
        assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            root.locked = true;
        }
        for _ in 0..4 {
            g.iterate_v4_large();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.strat_sum, frozen);
        assert!(root.regrets.iter().all(|&r| r == 0.0));
    }

    /// Fronts the inline body writes, and which actions it computes.
    ///
    /// Seventeen stores `0..11` only. Eighteen also stores 16. Twenty stores
    /// 16, 17, and 18. Twenty-one stores `0..11` only. Twenty-four computes
    /// `0..15` and stores `0..11`. The four-wide remainder uses `vrcpps`;
    /// a low-three-bit count of 1, 2, or 3 uses the exact divide.
    #[test]
    fn v4l_over_store_mask_matches_the_unrolled_tail() {
        for k in 0..12 {
            assert!(v4l_over_stores(k, 17), "{k}");
            assert!(v4l_over_stores(k, 21), "{k}");
            assert!(v4l_over_stores(k, 24), "{k}");
        }
        for k in 12..17 {
            assert!(!v4l_over_stores(k, 17), "{k}");
        }
        for k in 12..21 {
            assert!(!v4l_over_stores(k, 21), "{k}");
        }
        assert!(v4l_over_stores(16, 18));
        assert!(!v4l_over_stores(12, 18));
        assert!(!v4l_over_stores(17, 18));
        assert!(v4l_over_stores(16, 19) && v4l_over_stores(17, 19));
        assert!(!v4l_over_stores(18, 19));
        assert!(v4l_over_stores(16, 20));
        assert!(v4l_over_stores(17, 20));
        assert!(v4l_over_stores(18, 20));
        assert!(!v4l_over_stores(12, 20));
        assert!(!v4l_over_stores(19, 20));
        assert!(v4l_over_stores(20, 22));
        assert!(!v4l_over_stores(16, 22));
        for k in 0..16 {
            assert!(v4l_over_computed(k, 24), "{k}");
        }
        for k in 16..24 {
            assert!(!v4l_over_computed(k, 24), "{k}");
            assert!(!v4l_over_stores(k, 24), "{k}");
        }
        assert!(!v4l_over_computed(16, 25));
        assert!(!v4l_over_computed(23, 25));
        assert!(v4l_over_computed(24, 25));
        assert!(!v4l_over_stores(24, 25));
        assert!(v4l_over_vector_rcp(0, 17));
        assert!(!v4l_over_vector_rcp(16, 17));
        assert!(v4l_over_vector_rcp(19, 20));
        assert!(v4l_over_vector_rcp(16, 21));
        assert!(!v4l_over_vector_rcp(20, 21));
    }

    /// Check plus sixteen bets. The walk allocates planes and stores fronts
    /// `0..11`. Actions `12..15` stay at `1/17`. Regrets stay zero.
    /// `set_equal` still does not allocate this width.
    #[test]
    fn v4_large_seventeen_stores_the_first_twelve_fronts() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 500.0,
            ..Default::default()
        };
        let bets: Vec<f64> = (1..=16).map(|i| i as f64 * 10.0).collect();
        cfg.sizes[0][2].bet = bets.clone();
        cfg.sizes[1][2].bet = bets;
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.iterate_v4_large();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let n_act = root.actions.len();
        assert_eq!(n_act, 17, "{:?}", root.actions);
        assert!(root.pio.as_ref().is_some_and(|p| p.v4_large.is_some()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let n = g.t.hands[0].len();
        let planes = &root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        let share = 1.0f32 / 17.0;
        let mut moved = false;
        for h in 0..n {
            for k in 12..16 {
                assert_eq!(
                    planes[k * n + h].to_bits(),
                    share.to_bits(),
                    "hole action {k} hand {h}"
                );
            }
            if root.strat_sum[h] != 0.0 && planes[h].to_bits() != share.to_bits() {
                assert_ne!(planes[(n_act - 1) * n + h], 0.0);
                moved = true;
            }
        }
        assert!(moved, "no live front moved off 1/17");
    }

    /// A nonzero mask byte leaves that combo on the fresh row. Another
    /// combo in the same node moves. The node itself is not locked.
    #[test]
    fn v4_large_partial_lock_keeps_the_frozen_combo() {
        let board = parse_board("Kc 7h 2d 9s").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][1].bet = vec![100.0];
        cfg.sizes[1][1].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        let (c1, c2) = g.t.hands[0][0];
        let frozen = combo_index(c1, c2);
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            let mut mask = vec![0u8; NUM_COMBOS];
            mask[frozen] = 1;
            root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
            root.locked = false;
        }
        g.iterate_v4_large();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(!root.locked);
        assert_eq!(root.actions.len(), 2);
        let n = g.t.hands[0].len();
        let planes = &root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        let share = 0.5f32;
        assert_eq!(planes[0].to_bits(), share.to_bits(), "frozen front");
        assert_eq!(planes[n].to_bits(), 0, "frozen x");
        let mut moved = false;
        for h in 1..n {
            if root.strat_sum[h] != 0.0 && planes[h].to_bits() != share.to_bits() {
                moved = true;
            }
        }
        assert!(moved, "no unlocked combo moved");

        let mut small = Game::new(cfg, [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut small.root else {
                panic!("root")
            };
            let mut mask = vec![0u8; NUM_COMBOS];
            mask[frozen] = 1;
            root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        }
        small.iterate_v4_small();
        let Node::Action(root) = &small.root else {
            panic!("root")
        };
        let row = root.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
        assert_eq!(row.front_word[0], 65535);
        assert_eq!(row.front_byte[0], 0);
        assert_eq!(row.bf[0], 0);
        assert!(
            row.front_word[1..].iter().any(|&w| w != 65535) || row.bf[1] != 0,
            "unlocked small hand stayed even"
        );
    }

    /// A free hand on a partially locked node uses the inline body, so its
    /// front is not the callee's front. Check/bet is two actions. Check
    /// plus four bets is five. Hand 0 stays frozen in the locked tree.
    #[test]
    fn v4_large_partial_lock_free_hand_uses_the_inline_body() {
        fn front(bets: &[f64], lock: bool) -> u32 {
            let board = parse_board("Kc 7h 2d 9s").unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 500.0,
                ..Default::default()
            };
            cfg.sizes[0][1].bet = bets.to_vec();
            cfg.sizes[1][1].bet = bets.to_vec();
            let oop = Range::parse("KK").unwrap();
            let ip = Range::parse("QQ").unwrap();
            let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
            if lock {
                let (c1, c2) = g.t.hands[0][0];
                let frozen = combo_index(c1, c2);
                let Node::Action(root) = &mut g.root else {
                    panic!("root")
                };
                let mut mask = vec![0u8; NUM_COMBOS];
                mask[frozen] = 1;
                root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
                root.locked = false;
            }
            g.iterate_v4_large();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert!(!root.locked);
            assert!(root.regrets.iter().all(|&r| r == 0.0));
            let n = g.t.hands[0].len();
            assert!(n > 1, "hand count {n}");
            let planes = &root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
            if lock {
                let share = 1.0 / root.actions.len() as f32;
                assert_eq!(planes[0].to_bits(), share.to_bits(), "frozen front");
            }
            planes[1].to_bits()
        }
        let two = [100.0];
        let five = [10.0, 20.0, 30.0, 40.0];
        assert_ne!(front(&two, false), front(&two, true), "two-action callee");
        assert_ne!(front(&five, false), front(&five, true), "five-action callee");
    }

    /// Scalar tail of the inline body (`vrsqrtss` at `0x140330fb0`).
    /// Two actions take that tail. The seed is `vrsqrtss`, then a separate
    /// multiply and add of `-0.5` and `-3`. An exact `1/sqrt` seed stores
    /// a different front. `t = 1` keeps the anchor at the fill.
    #[test]
    fn incentive_scalar_newton_matches_the_inline_body() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        let n = g.t.hands[0].len();
        let n_opp = g.t.hands[1].len();
        let Node::Action(root) = &mut g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 2);
        if root.strat_sum.len() != n * 2 {
            root.strat_sum = vec![0.0; n * 2].into();
        }
        let gate = vec![1.0; n];
        let reach = vec![1.0; n_opp];
        let share = 0.5f32;
        let scale = f32::from_bits(0x3e75c28f);
        let c08 = f32::from_bits(0x3f4ccccd);
        let c02 = f32::from_bits(0x3e4ccccc);
        let c01 = f32::from_bits(0x3c23d70a);
        let c099 = f32::from_bits(0x3f7d70a4);
        let eps = f32::from_bits(0x358637bd);
        let tiny = f32::from_bits(0x2b8cbccc);
        let mut differed = false;
        for (c0, c1, old_x) in [
            (1.0f32, 4.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, 100.0, 0.0),
            (-3.0, 9.0, 0.0),
            (1.0e-4, 50.0, 0.0),
            (2.0, 2.5, 0.0),
            (0.01, 0.02, 0.0),
            (8.0, -8.0, 0.0),
            (1.0, 4.0, 1.0),
            (0.0, 100.0, f32::from_bits(0x4b000000)),
        ] {
            root.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(v4l_fresh(n, 2)));
            root.pio.as_mut().and_then(|p| p.v4_large.as_mut()).unwrap().planes[n] = old_x;
            root.pio.as_mut().and_then(|p| p.v4_large.as_mut()).unwrap().planes[2 * n] = old_x;
            let vals = vec![vec![f64::from(c0); n], vec![f64::from(c1); n]];
            v4l_update_over(root, &vals, &g.t, &reach, 1.0, &gate);
            let dot = share * c0 + share * c1;
            let mut sum = 0.0f32;
            let mut exact_sum = 0.0f32;
            let mut adj0 = 0.0f32;
            let mut exact0 = 0.0f32;
            for k in 0..2 {
                let child = if k == 0 { c0 } else { c1 };
                let d = child - dot;
                let x = c08 * old_x + c02 * d * d;
                let y = rsqrt_newton_sep(x + c01);
                let inner = (scale * y) * d + 1.0;
                let q = c099 * (share * inner).max(eps) + c01 * share;
                let adj_k = if q > tiny {
                    bitlog_sep(q, 1.0 / (q * 2.0))
                } else {
                    q
                };
                let adj_k = adj_k.max(tiny);
                if k == 0 {
                    adj0 = adj_k;
                }
                sum += adj_k;
                let y_exact = rsqrt_approx(x + c01);
                let inner_e = scale.mul_add(d * y_exact, 1.0);
                let q_e = (share * inner_e).max(eps).mul_add(c099, c01 * share);
                let adj_e = if q_e > tiny {
                    q_adjust_over_a(q_e, 2)
                } else {
                    q_e
                };
                let adj_e = adj_e.max(tiny);
                if k == 0 {
                    exact0 = adj_e;
                }
                exact_sum += adj_e;
            }
            // `vdivss` of 1.0 by the sum at `0x1403325c0`, then `vmulss`
            // of the adjusted weight at `0x1403325ce`.
            let p = adj0 * (1.0 / sum);
            let p_exact = exact0 * (1.0 / exact_sum);
            let planes = &root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
            assert_eq!(planes[0].to_bits(), p.to_bits(), "{c0} {c1} {old_x}");
            assert_eq!(root.strat_sum[0].to_bits(), p.to_bits());
            assert_eq!(planes[(4 - 1) * n].to_bits(), share.to_bits());
            if p.to_bits() != p_exact.to_bits() {
                differed = true;
            }
        }
        assert!(differed, "exact sqrt stored the same front on every pair");
    }

    /// Width at least 8 stores every lane with raw `vrsqrtps` and `vrcpps`.
    /// A flop lane is the combo index. A river lane is the strength
    /// position, so KsKh (combo index past 1081) is stored. The exact
    /// `1/sqrt` and `q_adjust` product is a different bit pattern.
    #[test]
    fn v4_large_raw_lane_uses_vrsqrtps() {
        fn raw_and_exact(v0: f32, v1: f32) -> (u32, u32) {
            let c02 = f32::from_bits(0x3e4ccccc);
            let c01 = f32::from_bits(0x3c23d70a);
            let c099 = f32::from_bits(0x3f7d70a4);
            let add = f32::from_bits(0x3ba3d70a);
            let scale = f32::from_bits(0x3e75c28f);
            let div = 0.5f32;
            let w = 0.5f32;
            let dot = w * v0 + w * v1;
            let mut sum_raw = 0.0f32;
            let mut sum_exact = 0.0f32;
            let mut adj_raw = [0.0f32; 2];
            let mut adj_exact = [0.0f32; 2];
            for (k, v) in [v0, v1].into_iter().enumerate() {
                let d = v - dot;
                let x = c02 * d * d;
                let q_raw = c099 * w * (1.0 + scale * d * rsqrt_raw(x + c01)) + add;
                let q_exact = c099 * w * (1.0 + scale * d * rsqrt_approx(x + c01)) + add;
                adj_raw[k] = bitlog(q_raw, div * rcp_raw(q_raw));
                adj_exact[k] = q_adjust(q_exact);
                sum_raw += adj_raw[k];
                sum_exact += adj_exact[k];
            }
            (
                (adj_raw[0] * rcp_raw(sum_raw)).to_bits(),
                (adj_exact[0] / sum_exact).to_bits(),
            )
        }
        fn run(board: &[u8], oop: (u8, u8), ip: (u8, u8), v0: f32, v1: f32) -> u32 {
            let mut a = crate::tree::ActionNode {
                player: 0,
                actions: vec![crate::tree::Action::Check; 2].into(),
                children: Default::default(),
                regrets: vec![0.0; 2].into(),
                strat_sum: vec![0.25; 2].into(),
                pot: 100.0,
                invested: [0.0, 0.0],
                board: board.to_vec().into(),
                id: 0,
                locked: false,
                pio: Some(Box::new(crate::tree::PioNode { v4_large: Some(Box::new(v4l_fresh(1, 2))), ..Default::default() })),
                marked: false,
                dead_branch: false,
                packed: None,
                lock: None,
            };
            let g = Tables {
                hands: [vec![oop], vec![ip]],
                weights: [vec![1.0], vec![1.0]],
                same: [vec![-1], vec![-1]],
                card_hands: [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]],
                suit_perm: [vec![], vec![]],
                fast_iso: false,
                bunching: None,
            };
            v4l_update(
                &mut a,
                &[vec![f64::from(v0)], vec![f64::from(v1)]],
                &g,
                &[1.0],
                1.0,
                &[1.0],
            );
            a.strat_sum[0].to_bits()
        }
        let (raw, exact) = raw_and_exact(1.0, 5.0);
        assert_ne!(raw, exact);
        let flop = parse_board("Kc Qd 7h").unwrap();
        assert_eq!(hand_width(&flop), 1326);
        assert!(combo_index(1, 0) < 1326);
        assert_eq!(run(&flop, (1, 0), (3, 2), 1.0, 5.0), raw);

        let river = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let ks_kh = (47u8, 46u8);
        let width = hand_width(&river) as usize;
        let at = river_strength_pos(&river)[combo_index(ks_kh.0, ks_kh.1)] as usize;
        assert!(combo_index(ks_kh.0, ks_kh.1) >= width);
        assert!(at < width);
        assert_eq!(run(&river, ks_kh, (3, 2), 1.0, 5.0), raw);
        assert_ne!(run(&river, ks_kh, (3, 2), 1.0, 5.0), exact);
    }

    /// Five actions. Lanes below `width & !7` take raw `vrsqrtps` and
    /// `vrcpps` of the sum. The lanes from there to the width take the
    /// Newton remainder. KsKh's combo index is past 1081 and its strength
    /// position is the remainder lane.
    #[test]
    fn v4_large_wide_lane_splits_on_width() {
        let vals = [1.0f32, 2.0, 3.0, 4.0, 8.0];
        let scale = f32::from_bits(0x3e75c28f);
        let c02 = f32::from_bits(0x3e4ccccc);
        let c01 = f32::from_bits(0x3c23d70a);
        let c099 = f32::from_bits(0x3f7d70a4);
        let floor_w = f32::from_bits(0x358637bd);
        let tiny = f32::from_bits(0x2b8cbccc);
        let share = 1.0f32 / 5.0;
        let add = c01 * share;
        let mut dot = 0.0f32;
        for &v in &vals {
            dot += share * v;
        }
        let front = |vector: bool| {
            let mut sum = 0.0f32;
            let mut adj0 = 0.0f32;
            for (k, &v) in vals.iter().enumerate() {
                let d = v - dot;
                let x = c02 * d * d;
                let y = if vector {
                    rsqrt_raw(x + c01)
                } else {
                    rsqrt_newton(x + c01)
                };
                let inner = if vector {
                    scale.mul_add(d * y, 1.0)
                } else if k < 4 {
                    (d * scale).mul_add(y, 1.0)
                } else {
                    d.mul_add(scale * y, 1.0)
                };
                let weighed = share * inner;
                let q = if vector {
                    weighed.mul_add(c099, add)
                } else {
                    weighed.max(floor_w).mul_add(c099, add)
                };
                let adj = if vector {
                    bitlog(q, share * rcp_raw(q))
                } else if !(q > tiny) {
                    q.max(tiny)
                } else if k < 4 {
                    bitlog(q, rcp_newton(q * 5.0)).max(tiny)
                } else {
                    bitlog(q, 1.0 / (q * 5.0)).max(tiny)
                };
                if k == 0 {
                    adj0 = adj;
                }
                sum += adj;
            }
            if vector {
                adj0 * rcp_raw(sum)
            } else {
                adj0 / sum
            }
        };
        let raw = front(true);
        let tail = front(false);
        assert_ne!(raw.to_bits(), tail.to_bits());
        let run = |board: &[u8], oop: (u8, u8)| {
            let mut a = crate::tree::ActionNode {
                player: 0,
                actions: vec![crate::tree::Action::Check; 5].into(),
                children: Default::default(),
                regrets: vec![0.0; 5].into(),
                strat_sum: vec![0.25; 5].into(),
                pot: 100.0,
                invested: [0.0, 0.0],
                board: board.to_vec().into(),
                id: 0,
                locked: false,
                pio: Some(Box::new(crate::tree::PioNode { v4_large: Some(Box::new(v4l_fresh(1, 5))), ..Default::default() })),
                marked: false,
                dead_branch: false,
                packed: None,
                lock: None,
            };
            let g = Tables {
                hands: [vec![oop], vec![(3, 2)]],
                weights: [vec![1.0], vec![1.0]],
                same: [vec![-1], vec![-1]],
                card_hands: [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]],
                suit_perm: [vec![], vec![]],
                fast_iso: false,
                bunching: None,
            };
            let cols: Vec<Vec<f64>> = vals.iter().map(|&v| vec![f64::from(v)]).collect();
            v4l_update_wide(&mut a, &cols, &g, &[1.0], 1.0, &[1.0]);
            a.strat_sum[0].to_bits()
        };
        let flop = parse_board("Kc Qd 7h").unwrap();
        assert_eq!(hand_width(&flop) & !7, 1320);
        assert!(combo_index(1, 0) < 1320);
        assert!(combo_index(51, 50) >= 1320);
        assert_eq!(run(&flop, (1, 0)), raw.to_bits());
        assert_eq!(run(&flop, (51, 50)), tail.to_bits());

        let river = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let width = hand_width(&river) as usize;
        let strength = river_strength_pos(&river);
        let kd_kh = (46u8, 45u8);
        let ks_kh = (47u8, 46u8);
        let at_vec = strength[combo_index(kd_kh.0, kd_kh.1)] as usize;
        let at_tail = strength[combo_index(ks_kh.0, ks_kh.1)] as usize;
        assert!(at_vec < width & !7);
        assert!(at_tail >= width & !7 && at_tail < width);
        assert!(combo_index(ks_kh.0, ks_kh.1) >= width);
        assert_eq!(run(&river, kd_kh), raw.to_bits());
        assert_eq!(run(&river, ks_kh), tail.to_bits());
    }

    /// `t < 6` with a per-action incentive shifts each child by
    /// `gate * incentive` before the strategy store, then the inline body
    /// stores the row. The no-incentive row is the raw callee, so a
    /// negative bonus is compared with a positive bonus on each hand
    /// rather than with that other store. The acting arm is the node
    /// whose player is the traveller, so a root bonus moves the root and
    /// a call bonus moves the bet-child. A locked bet-child writes no
    /// front. Its bonus does not move the parent, because that parent
    /// walks while the child is not the traveller.
    #[test]
    fn v4_large_incentive_shifts_the_first_bet() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let bet_of = |bonus: Option<f32>| {
            let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
            if let Some(b) = bonus {
                let Node::Action(root) = &mut g.root else {
                    panic!("root")
                };
                root.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
            }
            g.iterate_v4_large();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert!(root.regrets.iter().all(|&r| r == 0.0));
            mean_row(&root.strat_sum, 1, root.actions.len())
        };
        let bets = |bonus: Option<f32>| {
            let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
            if let Some(b) = bonus {
                let Node::Action(root) = &mut g.root else {
                    panic!("root")
                };
                root.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
            }
            g.iterate_v4_large();
            let hands = g.t.hands[0].clone();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let n = root.strat_sum.len() / root.actions.len();
            let bits = (0..n)
                .map(|h| root.strat_sum[n + h].to_bits())
                .collect::<Vec<_>>();
            (hands, bits)
        };
        let (hands, none_b) = bets(None);
        let (_, pos_b) = bets(Some(8.0));
        let (_, neg_b) = bets(Some(-8.0));
        // No incentive takes the raw callee. A bonus takes the inline body.
        // Those stores differ by more than the -8 shift, so the direction
        // is read per hand inside the inline body. KsKd and KsKh have
        // combo indexes past 1081 and strength positions inside the width;
        // the raw callee stores them with the same bet as KdKh.
        let strength = river_strength_pos(&cfg.board);
        let width = hand_width(&cfg.board) as usize;
        let mut saw_past = false;
        for (h, &(c1, c2)) in hands.iter().enumerate() {
            let combo = combo_index(c1, c2);
            assert!((strength[combo] as usize) < width);
            if combo >= width {
                saw_past = true;
            }
            assert_eq!(none_b[h], none_b[0]);
            assert!(f32::from_bits(pos_b[h]) > f32::from_bits(neg_b[h]));
        }
        assert!(saw_past);
        assert_ne!(none_b[0], 0.5f32.to_bits());
        let bet_none = bet_of(None);
        let bet_pos = bet_of(Some(8.0));
        let bet_neg = bet_of(Some(-8.0));
        assert!(bet_pos > bet_none, "pos {bet_pos} none {bet_none}");
        assert!(bet_pos < 0.99, "pos saturated {bet_pos}");
        assert!(bet_neg > 0.05, "neg saturated {bet_neg}");

        let ip_call = |bonus: Option<f32>, lock: bool| {
            let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
            {
                let Node::Action(root) = &mut g.root else {
                    panic!("root")
                };
                let Node::Action(ipn) = &mut root.children[1] else {
                    panic!("bet child")
                };
                ipn.locked = lock;
                if let Some(b) = bonus {
                    ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
                }
            }
            g.iterate_v4_large();
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let bet = mean_row(&root.strat_sum, 1, root.actions.len());
            let Node::Action(ipn) = &root.children[1] else {
                panic!("bet child")
            };
            assert!(ipn.regrets.iter().all(|&r| r == 0.0));
            let call = mean_row(&ipn.strat_sum, 1, ipn.actions.len());
            let frozen = ipn.strat_sum.iter().all(|&s| s == 0.0);
            (bet, call, frozen)
        };
        let (bet_open, _, _) = ip_call(None, false);
        let (_, call_pos, _) = ip_call(Some(8.0), false);
        let (_, call_neg, _) = ip_call(Some(-8.0), false);
        // Both bonuses take the inline body. The unlocked call with no
        // bonus is the raw callee, so it is not the baseline.
        assert!(call_pos > call_neg, "call pos {call_pos} neg {call_neg}");
        assert!(call_pos < 0.95, "call saturated {call_pos}");
        assert!(call_neg > 0.05, "call floor {call_neg}");
        let (bet_locked, _, frozen) = ip_call(None, true);
        let (bet_locked_bonus, _, frozen_bonus) = ip_call(Some(30.0), true);
        assert!(frozen && frozen_bonus);
        assert_eq!(bet_locked.to_bits(), bet_open.to_bits());
        assert_eq!(bet_locked_bonus.to_bits(), bet_locked.to_bits());
    }

    /// Check, half pot, pot. The anchor stays `1/3` through iteration 29.
    /// Iteration 30 copies each stored anchor from the front. KK prefers
    /// the pot bet.
    #[test]
    fn v4_large_three_actions_prefer_the_pot_bet() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 400.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0];
        cfg.sizes[1][2].bet = vec![50.0, 100.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..29 {
            g.iterate_v4_large();
        }
        {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert_eq!(root.actions.len(), 3);
            let n = root.strat_sum.len() / 3;
            let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
            assert_eq!(row.planes.len(), 7 * n);
            let third = f32::from_bits(0x3eaaaaab);
            assert!(row.planes[5 * n..].iter().all(|&x| x.to_bits() == third.to_bits()));
        }
        g.iterate_v4_large();
        {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let n = root.strat_sum.len() / 3;
            let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
            let third = f32::from_bits(0x3eaaaaab);
            assert!(row.planes[5 * n..]
                .iter()
                .zip(row.planes[..2 * n].iter())
                .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
            assert!(row.planes[5 * n..].iter().any(|&x| x.to_bits() != third.to_bits()));
        }
        for _ in 0..10 {
            g.iterate_v4_large();
        }
        let ev = g.ev();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let check = mean_row(&root.strat_sum, 0, 3);
        let pot_bet = mean_row(&root.strat_sum, 2, 3);
        assert!(check < 0.3, "check {check}");
        assert!(pot_bet > 0.4, "pot bet {pot_bet}");
        let Node::Action(ipn) = &root.children[2] else {
            panic!("pot-bet child")
        };
        assert!(matches!(
            ipn.actions.first(),
            Some(crate::tree::Action::Fold)
        ));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.5, "fold {fold}");
        assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
    }

    /// Check plus three bets. Four actions use `0.01/4` and the bit-log of
    /// `(1/4)/q`. The anchor stays `1/4` through iteration 29.
    #[test]
    fn v4_large_four_actions_prefer_the_largest_bet() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 400.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0];
        cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..29 {
            g.iterate_v4_large();
        }
        {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert_eq!(root.actions.len(), 4);
            let n = root.strat_sum.len() / 4;
            let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
            assert_eq!(row.planes.len(), 10 * n);
            let quarter = 0.25f32;
            assert!(row.planes[7 * n..].iter().all(|&x| x.to_bits() == quarter.to_bits()));
        }
        for _ in 0..11 {
            g.iterate_v4_large();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let means: Vec<f32> = (0..4).map(|i| mean_row(&root.strat_sum, i, 4)).collect();
        assert!(means[0] < means[3], "check vs largest {means:?}");
        assert!(means[3] > 0.3, "largest {means:?}");
        let Node::Action(ipn) = &root.children[3] else {
            panic!("largest-bet child")
        };
        assert!(matches!(
            ipn.actions.first(),
            Some(crate::tree::Action::Fold)
        ));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.5, "fold {fold}");
    }

    /// `0x140319b1b` stores `0x140360e60` when scalar `q == 0` and `d > 0`.
    /// Bit-logging `0x140361050` by `0.25` (`0x140360e64`) is that dword.
    #[test]
    fn four_action_scalar_floor_matches_the_loaded_constant() {
        let eps = f32::from_bits(0x358637bd);
        let quarter = f32::from_bits(0x3e800000);
        assert_eq!(q_adjust_div(eps, quarter).to_bits(), 0x358e8c2d);
        let third = f32::from_bits(0x3eaaaaab);
        assert_eq!(q_adjust_div(eps, third).to_bits(), 0x358eb78d);
    }

    /// Action split of the five-through-sixteen tail (`0x14018f155`,
    /// `0x14018f504`, `0x14018f681`).
    #[test]
    fn v4l_wide_tail_splits_like_the_remainder() {
        for k in 0..5 {
            assert_eq!(v4l_wide_tail_vector_rcp(k, 5), k < 4, "{k}");
        }
        for k in 0..7 {
            assert_eq!(v4l_wide_tail_vector_rcp(k, 7), k < 4, "{k}");
        }
        for k in 0..8 {
            assert!(v4l_wide_tail_vector_rcp(k, 8), "{k}");
        }
        assert!(v4l_wide_tail_vector_rcp(7, 9));
        assert!(!v4l_wide_tail_vector_rcp(8, 9));
        for k in 0..12 {
            assert!(v4l_wide_tail_vector_rcp(k, 12), "{k}");
        }
        assert!(v4l_wide_tail_vector_rcp(11, 13));
        assert!(!v4l_wide_tail_vector_rcp(12, 13));
        for k in 0..16 {
            assert!(v4l_wide_tail_vector_rcp(k, 16), "{k}");
        }
        assert!(!v4l_wide_tail_vector_rcp(16, 16));
    }

    /// Check plus four bets. A river KK-vs-QQ row is shorter than eight
    /// hands, so every hand takes the remainder: Newton `vrsqrtps`, the
    /// `~1e-6` floor, and `vrcpps(q * 5)` on the first four actions. The
    /// anchor stays `1/5` through iteration 29. Iteration 30 copies each
    /// stored anchor from the front.
    #[test]
    fn v4_large_five_actions_prefer_the_largest_bet() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 500.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0, 200.0];
        cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0, 200.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..29 {
            g.iterate_v4_large();
        }
        {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert_eq!(root.actions.len(), 5);
            let n = root.strat_sum.len() / 5;
            let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
            assert_eq!(row.planes.len(), 13 * n);
            let share = 1.0f32 / 5.0;
            assert!(row.planes[9 * n..].iter().all(|&x| x.to_bits() == share.to_bits()));
        }
        g.iterate_v4_large();
        {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            let n = root.strat_sum.len() / 5;
            let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
            let share = 1.0f32 / 5.0;
            assert!(row.planes[9 * n..]
                .iter()
                .zip(row.planes[..4 * n].iter())
                .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
            assert!(row.planes[9 * n..].iter().any(|&x| x.to_bits() != share.to_bits()));
        }
        for _ in 0..10 {
            g.iterate_v4_large();
        }
        let ev = g.ev();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let means: Vec<f32> = (0..5).map(|i| mean_row(&root.strat_sum, i, 5)).collect();
        assert!(means[0] < means[4], "check vs largest {means:?}");
        assert!(means[4] > 0.3, "largest {means:?}");
        let Node::Action(ipn) = &root.children[4] else {
            panic!("largest-bet child")
        };
        assert!(matches!(
            ipn.actions.first(),
            Some(crate::tree::Action::Fold)
        ));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        assert!(fold > 0.5, "fold {fold}");
        assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
    }

    /// Eight actions still allocate `(3A - 2)` planes. Iteration 30 copies
    /// each stored anchor from the front. The largest bet then leads the check.
    #[test]
    fn v4_large_eight_actions_snap_the_anchor_at_iteration_30() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 800.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0, 200.0, 250.0, 300.0, 400.0];
        cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0, 200.0, 250.0, 300.0, 400.0];
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..30 {
            g.iterate_v4_large();
        }
        {
            let Node::Action(root) = &g.root else {
                panic!("root")
            };
            assert_eq!(root.actions.len(), 8);
            let n = root.strat_sum.len() / 8;
            let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
            assert_eq!(row.planes.len(), 22 * n);
            let share = 0.125f32;
            assert!(row.planes[15 * n..]
                .iter()
                .zip(row.planes[..7 * n].iter())
                .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
            assert!(row.planes[15 * n..].iter().any(|&x| x.to_bits() != share.to_bits()));
            assert!(root.regrets.iter().all(|&r| r == 0.0));
        }
        for _ in 0..10 {
            g.iterate_v4_large();
        }
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let means: Vec<f32> = (0..8).map(|i| mean_row(&root.strat_sum, i, 8)).collect();
        assert!(means[0] < means[7], "check vs largest {means:?}");
        assert!(root.regrets.iter().all(|&r| r == 0.0));
    }

    /// One pot-sized bet on the turn and the river. The two EVs sum to the pot.
    #[test]
    fn v4_large_turn_ev_sums_to_the_pot() {
        let board = parse_board("Ah 9d 5c 2s").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 200.0,
            ..Default::default()
        };
        for p in 0..2 {
            for st in 1..3 {
                cfg.sizes[p][st].bet = vec![100.0];
            }
        }
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for _ in 0..8 {
            g.iterate_v4_large();
        }
        let ev = g.ev();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 2);
        assert!(root.pio.as_ref().is_some_and(|p| p.v4_large.is_some()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
    }

    /// AA has six live combos and QQ has three on this board. The acting
    /// update still moves the bet row.
    #[test]
    fn v4_large_unequal_ranges_still_bet() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        cfg.sizes[1][2].bet = vec![100.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.iterate_v4_large();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(g.t.hands[0].len(), 6);
        assert_eq!(g.t.hands[1].len(), 3);
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        assert!(bet > 0.6, "bet {bet}");
        let ev = g.ev();
        assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
    }
}
