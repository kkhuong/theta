//! Discounted CFR (Brown & Sandholm 2019, alpha = 1.5, beta = 0, gamma = 2) with alternating
//! updates, plus best response, exploitability and expected values.
//!
//! `iterate` is that DCFR kernel (`fast.rs`); `iterate_reference` is the same DCFR on the original f64
//! walk (`cfr`), kept as the reference the fast kernel is checked against. PioSOLVER's own walks
//! (`v4_small`, `v4_large`, `pio_cfr`, `original_pio`) are theta-pio's (refactor phase 3); they read
//! the tree through the public node types and use this file's f64 terminal values (`fold_values`,
//! `showdown_values`, `deal`, `add`, `both_values`, `Rake`).
//!
//! Every value vector is indexed by the traverser's hand list. Values are counterfactual: summed
//! over the opponent's reach-weighted hands that don't share a card with ours.

use rayon::prelude::*;

#[path = "fast.rs"]
mod fast;
#[path = "rnr.rs"]
mod rnr;
pub use rnr::TrustReadout;
#[path = "why.rs"]
pub mod why;
// Play as model (theta-api player models): lock every decision of one player at once.
#[path = "symmetry.rs"]
mod symmetry;
// Simultaneous updates (an experiment, off: results/speed_exp_2026-12-22).
#[path = "simultaneous.rs"]
mod simultaneous;

#[path = "problem.rs"]
mod problem;

#[path = "model_lock.rs"]
pub mod model_lock;

use crate::cards::{all_combos, combo_index, mask_of, Card, NUM_CARDS, NUM_COMBOS};
use crate::arena::Row;
use crate::range::Range;
use crate::tree::{Builder, Node, Showdown, TreeConfig};

pub struct Game {
    pub cfg: TreeConfig,
    pub t: Tables,
    pub root: Node,
    pub iteration: u32,
    /// `set_rake` multiplier. With `rake_cap`, a terminal pays
    /// `min((2 * min(invested) + pot) * fraction, cap)` out of the pot the winner takes.
    pub rake_fraction: f64,
    pub rake_cap: f64,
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
    /// Which built tree `root` is (`tree_stamp`).
    stamp: u64,
    /// Options and state of the fast kernel (`set_cfr_variant`, `set_pruning`; default DCFR, no
    /// pruning: `iterate` is the plain kernel).
    kernel: crate::kernel::Kernel,
    /// Low-memory mode (`KernelOptions::last_iterate`, variants.rs): the strategy sums are freed.
    last_iterate: bool,
    /// Low-memory mode, regrets parked in the sums (`park_last_iterate`).
    parked: bool,
    /// The compact storage with strategy sums (`enable_compact_sums`, storage `compact_avg`): not forced to the
    /// last iterate.
    compact_sums: bool,
    /// "Trust the read" (`set_trust`, `rnr.rs`): the hero and level, and the free villain's arenas.
    trust: Option<Box<rnr::Trust>>,
    /// A lock, unlock or trust level changed the game: the averages start again at the next
    /// `iterate` (`restart_averaging(10)`), so until then the readers show the strategies as
    /// they were solved (a "stale" view a front end can still browse).
    restart_pending: bool,
    /// How often the averages started again (`restart_averaging`), so that a solve stopped at the same iteration
    /// number after a change is told from an untouched one (`state_fingerprint`).
    restarts: u32,
}

/// A new `Game::tree_stamp`.
fn next_stamp() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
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
    /// The suit pairs (`tree::SUIT_PAIRS`) under whose swap the starting problem maps onto itself: both ranges the
    /// starting board and the menus (`tree::Builder::problem_pairs`). `tree::live_pairs` says which of them a later node keeps.
    pub sym: [bool; 6],
    /// Cards of the starting board: a node's `board[root_cards..]` were dealt in the tree.
    pub root_cards: usize,
    /// Suit isomorphism in the fast DCFR (`Game::set_fast_isomorphism`).
    pub fast_iso: bool,
    /// Bunching weights of every board (`Game::set_bunching`); `None` = folded cards random.
    pub bunching: Option<std::sync::Arc<crate::bunching::GameBunching>>,
}

impl Tables {
    /// `Tables::sym`.
    pub fn sym_pairs(&self) -> [bool; 6] {
        self.sym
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
    /// The full tree (every turn and river card), f32 storage: what theta-pio (UPI, the Pio walks)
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
        cfg.runout.check(cfg.board.len())?;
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
        let sym = Builder::new(&cfg, &hands).problem_pairs(sym);
        let iso = (isomorphic && cfg.board.len() < 5).then_some(sym);
        let root_cards = cfg.board.len();
        // Dead-card rivers: an experiment, off unless THETA_DEAD_RIVERS=1 (`Builder::dead_rivers`,
        // results/speed_exp_2026-12-22). Only with an isomorphic build, whose readers know mirrors.
        let dead = isomorphic && cfg.board.len() < 5 && std::env::var("THETA_DEAD_RIVERS").is_ok_and(|v| v == "1");
        let root = Builder::new(&cfg, &hands).compressed(compressed).isomorphic(iso).dead_rivers(dead).build();
        let reduced = has_mirrors(&root);
        Ok(Game {
            cfg,
            t: Tables {
                hands,
                weights,
                same,
                card_hands,
                suit_perm,
                sym,
                root_cards,
                fast_iso: false,
                bunching: None,
            },
            root,
            iteration: 0,
            rake_fraction: 0.0,
            rake_cap: 0.0,
            stamp: next_stamp(),
            payoff: None,
            rake_folds: true,
            reduced,
            kernel: Default::default(),
            last_iterate: false,
            parked: false,
            compact_sums: false,
            trust: None,
            restart_pending: false,
            restarts: 0,
        })
    }

    /// Whether the tree leaves suit-isomorphic cards out (`BuildOptions::isomorphic` on a board
    /// with interchangeable suits, before `expand_isomorphic`).
    /// A number that names the tree `root` is: new for every build and for `expand_isomorphic`
    /// (which builds the full tree). State kept beside the tree, keyed by `ActionNode::id` (theta-pio's),
    /// belongs to one stamp.
    pub fn tree_stamp(&self) -> u64 {
        self.stamp
    }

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
        let compact = self.is_compact();
        // The game's own river rows (with or without the blocked hands) on the full tree too.
        let trim = self.compact_levers().trim;
        // Expansion copies subtrees node by node: the compact storage's shared river subtrees are built for good on
        // both sides (`crate::rivers`).
        self.unshare_rivers();
        // A last-iterate game parked between chunks keeps its regrets in `strat_sum` (`park_last_iterate`): the rows
        // are copied unparked, each where the full tree keeps it, and parked again after.
        let parked = self.parked;
        self.unpark_last_iterate();
        // A game built without strategy sums (low_memory) gets a full tree without them too: sums rows of zeros would
        // double the memory and read as the answer while the game is unparked.
        let no_sums = !compressed && !compact && first_f32_row(&self.root).is_some_and(|a| a.strat_sum.is_empty());
        let build = || {
            Builder::new(&self.cfg, &self.t.hands)
                .compressed(compressed)
                .compact(compact)
                .levers(crate::tree::CompactLevers { trim, share: false })
                .build()
        };
        let mut full = if no_sums { crate::tree::build_without_sums(build) } else { build() };
        fast::expand(&self.t, &mut self.root, &mut full);
        self.root = full;
        self.stamp = next_stamp();
        self.reduced = false;
        if parked {
            self.park_last_iterate();
        }
        self.rebuild_trust();
    }

    /// Build every shared river subtree for good (the compact storage's `crate::rivers`: each card's subtree with its
    /// own nodes and rows, as an unshared compact build has them; the river's node metadata again, about 1.45 GB on
    /// the GTO Wizard-exact Ks7d2c flop) and number the decisions again (depth-first). For what needs the nodes
    /// themselves: UPI commands, locks, the GPU's flattening, isomorphic expansion. A no-op without shared rivers.
    /// The numbers are the same; only memory changes.
    pub fn unshare_rivers(&mut self) {
        fn go(n: &mut Node) -> bool {
            match n {
                Node::Action(a) => a.children.iter_mut().fold(false, |any, c| go(c) | any),
                Node::Chance(c) if c.is_shared() => {
                    c.unshare();
                    true
                }
                Node::Chance(c) => c.children_mut().iter_mut().fold(false, |any, c| go(c) | any),
                _ => false,
            }
        }
        if go(&mut self.root) {
            crate::tree::number_decisions(&mut self.root);
            relayout_fp8(&mut self.root);
            self.stamp = next_stamp();
        }
    }

    /// `unshare_rivers` for the river deals `path` goes through only (a reader or a lock at a river node: the rest of
    /// the tree stays shared). Errors as `tree::find` on a path that is not in the tree.
    pub fn unshare_along(&mut self, path: &str) -> Result<(), String> {
        let tokens = crate::tree::path_tokens(path)?;
        let (mut changed, mut mirrored) = (false, false);
        let mut node = &mut self.root;
        for tok in &tokens {
            if let Node::Chance(c) = node {
                if c.is_shared() {
                    c.unshare();
                    changed = true;
                }
            }
            let Some(i) = crate::tree::child_index(node, tok) else {
                // A card an isomorphic build left out (its twin's subtree, in another suit frame): every deal.
                mirrored = matches!(node, Node::Chance(c) if c.mirrors.iter().any(|m| crate::cards::card_str(m.card).eq_ignore_ascii_case(tok)));
                if mirrored {
                    break;
                }
                return Err(crate::tree::missing(node, tok, path));
            };
            node = match node {
                Node::Action(a) => &mut a.children[i],
                Node::Chance(c) => &mut c.children_mut()[i],
                _ => return Err(format!("'{path}' steps through a terminal")),
            };
        }
        if mirrored {
            self.unshare_rivers();
        } else if changed {
            crate::tree::number_decisions(&mut self.root);
            self.stamp = next_stamp();
        }
        Ok(())
    }

    /// Advance `iteration` and return its DCFR discounts.
    fn next_discount(&mut self) -> Discount {
        self.iteration += 1;
        Discount::at(self.iteration)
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

    /// Forget everything solved and start again at iteration 0: every regret and strategy sum 0, whatever the rows held
    /// (a GPU step that failed halfway may have left anything in them, `gpu_fault`). The tree, ranges, payoffs, kernel
    /// options and strategy locks stay, so the next solve is a fresh one of the same game. Refused where a decision's
    /// strategy lives in its rows only: a whole-node lock (`ActionNode::locked`) or frozen hands.
    pub fn restart_solve(&mut self) -> Result<(), String> {
        fn holds_rows(n: &Node) -> bool {
            match n {
                Node::Action(a) => a.locked || a.extra.as_ref().is_some_and(|x| x.frozen.is_some()) || a.children.iter().any(holds_rows),
                Node::Chance(c) => c.built_children().iter().any(holds_rows),
                _ => false,
            }
        }
        fn zero(n: &mut Node, hands: [usize; 2]) {
            match n {
                Node::Action(a) => {
                    // The node itself, so the lock and the rows borrow as separate fields.
                    let a = &mut **a;
                    match a.packed.as_deref_mut() {
                        Some(pk) => pk.zero(),
                        None => {
                            let m = a.children.len() * hands[a.player];
                            if a.regrets.len() != m {
                                a.regrets = Row::zeros(m);
                            }
                            a.regrets.fill(0.0);
                            a.strat_sum.fill(0.0);
                            // A strategy lock's rows, where `lock_strategy` puts them on a fresh game: the sums, or a
                            // last-iterate game's regrets (it keeps no sums).
                            if let Some(l) = crate::tree::lock_of(&a.extra) {
                                let n = hands[a.player];
                                let rows = if a.strat_sum.is_empty() { &mut a.regrets } else { &mut a.strat_sum };
                                for (i, x) in rows.iter_mut().enumerate().filter(|(i, _)| l.mask[i % n]) {
                                    *x = l.strategy[i];
                                }
                            }
                        }
                    }
                    a.children.iter_mut().for_each(|c| zero(c, hands));
                }
                Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| zero(c, hands)),
                _ => {}
            }
        }
        if self.trust.is_some() {
            return Err("cannot start this solve again: it plays against a trusted read (set it again)".into());
        }
        if holds_rows(&self.root) {
            return Err("cannot start this solve again: a locked decision's strategy is in the rows to clear (build the tree again)".into());
        }
        self.unpark_last_iterate();
        zero(&mut self.root, [self.t.hands[0].len(), self.t.hands[1].len()]);
        self.kernel.aux = None;
        self.iteration = 0;
        self.restart_pending = false;
        Ok(())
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
    /// written where the node keeps its answer: the strategy sums (f32, 16-bit,
    /// compact_avg), else the regrets (a low-memory game between steps, the
    /// compact storage's 8-bit rows). Otherwise regrets are left as they were, so
    /// the next DCFR iteration still regret-matches the old regrets. The opponent's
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

    /// Whether every decision of `player` with a choice is fixed for every hand by a strategy lock (a player
    /// model on all of them, user nodelocks): the other player's best response is then the whole answer
    /// (`install_best_response`).
    pub fn fully_locked(&self, player: usize) -> bool {
        fn go(n: &Node, p: usize) -> bool {
            match n {
                Node::Action(a) => {
                    (a.player != p || a.actions.len() < 2 || a.strategy_lock().is_some_and(|l| l.mask.iter().all(|&m| m)))
                        && a.children.iter().all(|c| go(c, p))
                }
                // Shared river subtrees (compact storage) hold no locks.
                Node::Chance(c) => !c.is_shared() && c.built_children().iter().all(|c| go(c, p)),
                _ => true,
            }
        }
        go(&self.root, player)
    }

    /// Against an opponent whose every decision is locked (`fully_locked`), write `player`'s exact best response
    /// into his strategy in one walk (`fast::br_install`): at each of his decisions, each hand the action of highest
    /// value (pure; a tie keeps the lowest index), in the sums and the regrets, so his EV is then the best-response
    /// value and further iterations stay there. His own locked hands keep their rows. No iterations: the restart of
    /// the averages a lock change left pending is dropped (the answer is not an average). Refused (nothing
    /// changed) where the opponent has a free decision, with trust (`set_trust`), on a tree with fast isomorphism or
    /// shared rivers, or where one of `player`'s decisions has a whole-node lock or frozen hands.
    pub fn install_best_response(&mut self, player: usize) -> Result<(), String> {
        fn plain(n: &Node, p: usize) -> bool {
            match n {
                Node::Action(a) => (a.player != p || (!a.locked && a.frozen().is_none())) && a.children.iter().all(|c| plain(c, p)),
                Node::Chance(c) => !c.is_shared() && c.built_children().iter().all(|c| plain(c, p)),
                _ => true,
            }
        }
        if !self.fully_locked(1 - player) {
            return Err("the other player has decisions no lock fixes".into());
        }
        if self.trust.is_some() {
            return Err("the game plays against a trusted read".into());
        }
        if self.t.fast_iso {
            return Err("fast isomorphism skips runouts".into());
        }
        if !plain(&self.root, player) {
            return Err("a decision of the player has a whole-node lock or frozen hands".into());
        }
        let n = self.t.hands[player].len();
        let mut out = vec![0f32; n];
        let mut root = std::mem::replace(&mut self.root, Node::Fold { folder: 0, pot: 0.0, invested: [0.0; 2] });
        fast::br_install::install(&self.t, &mut root, player, &self.t.weights[1 - player], self.pay(), &mut out);
        self.root = root;
        self.restart_pending = false;
        // A changed state for `state_fingerprint` (the iteration number stays).
        self.restarts += 1;
        Ok(())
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
        match self.payoff.as_deref() {
            Some(t) => fast::Pay::new(fast::PayKind::Table(t), board),
            None => self.pay_chips(board),
        }
    }

    /// `pay_at` in chips, whatever the game pays.
    fn pay_chips(&self, board: &[Card]) -> fast::Pay<'_> {
        let rake = Rake { fraction: self.rake_fraction, cap: self.rake_cap };
        fast::Pay::new(fast::PayKind::Chips(rake, self.rake_folds), board)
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
        self.restore_bunching(b)?;
        if self.t.bunching.is_some() && self.iteration > 0 {
            self.restart_averaging(10);
        }
        Ok(())
    }

    /// `set_bunching` on a game whose numbers were solved with these weights (a loaded save): the averages stay.
    pub fn restore_bunching(&mut self, b: &crate::bunching::Bunching) -> Result<(), String> {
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
                    "exact bunching weights need {:.1} GB ({} x {} hands on every board), over the {:.1} GB limit (THETA_BUNCHING_EXACT_MB); use the marginal or the separable model",
                    need as f64 / 1e9,
                    self.t.hands[0].len(),
                    self.t.hands[1].len(),
                    limit as f64 / 1e9
                ));
            }
        }
        let gb = crate::bunching::GameBunching::build(b, &self.t.hands, &self.cfg.board);
        self.t.bunching = Some(std::sync::Arc::new(gb));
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
        self.exploitability_fast_evs().0
    }

    /// [`Self::exploitability_fast`] and, in a game with a utility (`set_utility` / `set_icm`), whose check walks
    /// both players' values under the average strategies anyway, the per-hand EVs [`Self::hand_evs_fast`] would
    /// return for each player (the same walks, so the same numbers); None in a chip game.
    pub fn exploitability_fast_evs(&self) -> ((f64, [f64; 2]), Option<[Vec<f64>; 2]>) {
        let br = [0, 1].map(|p| self.per_pair(p, &self.fast_values(p, true)));
        if self.payoff.is_some() {
            // `exploitability_per_player` without walking the best responses a second time (the same walks and the
            // same arithmetic, so the same numbers; 4 walks instead of 6 per check, results/datagen_fast_2026-12-20).
            let values = [0, 1].map(|p| self.fast_values(p, false));
            let gap = [0, 1].map(|p| br[p] - self.per_pair(p, &values[p]));
            let evs = [0, 1].map(|p| self.hand_evs_of(p, &values[p]));
            return (((gap[0] + gap[1]) / 2.0, br), Some(evs));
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
        (((br[0] + br[1] - base) / 2.0, br), None)
    }

    /// In a game with a utility (`set_utility` / `set_icm`): each player's best-response gain in its own utility units and
    /// the per-hand EVs, from the walks of [`Self::exploitability_fast_evs`] (4 per check). None in a chip game.
    pub fn exploitability_fast_gaps(&self) -> Option<([f64; 2], [Vec<f64>; 2])> {
        self.payoff.as_ref()?;
        let br = [0, 1].map(|p| self.per_pair(p, &self.fast_values(p, true)));
        let values = [0, 1].map(|p| self.fast_values(p, false));
        let gap = [0, 1].map(|p| br[p] - self.per_pair(p, &values[p]));
        Some((gap, [0, 1].map(|p| self.hand_evs_of(p, &values[p]))))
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
        self.hand_evs_of(p, &self.fast_values(p, false))
    }

    /// Per-hand EVs of `p` from its values `v` under the average strategies (`fast_values(p, false)`).
    fn hand_evs_of(&self, p: usize, v: &[f32]) -> Vec<f64> {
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
        // Every decision gets its own rows: shared river subtrees (compact storage) are built for good first.
        self.unshare_rivers();
        // The new storage goes into fresh arenas (depth-first, as `Builder` lays them out); the
        // old arenas are freed when their last row is dropped.
        fn entries(n: &Node, on: bool) -> usize {
            match n {
                Node::Action(a) => {
                    let own = match (&a.packed, on) {
                        (None, true) => a.regrets.len(),
                        (Some(pk), false) => pk.entries(),
                        _ => 0,
                    };
                    own + a.children.iter().map(|c| entries(c, on)).sum::<usize>()
                }
                Node::Chance(c) => c.children().iter().map(|c| entries(c, on)).sum(),
                _ => 0,
            }
        }
        struct Arenas {
            /// The decisions' `Packed` bodies (`set_compression(true)`).
            bodies: crate::arena::NodeArena,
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
                        let mut pk = crate::tree::Packed::new16(ar.r16.row(m), ar.s16.row(m));
                        pk.store(&a.regrets, &a.strat_sum);
                        a.packed = Some(ar.bodies.boxed(pk));
                        a.regrets = Row::new();
                        a.strat_sum = Row::new();
                    } else if !on {
                        if let Some(pk) = a.packed.take() {
                            a.regrets = ar.r32.row(pk.entries());
                            a.strat_sum = ar.s32.row(pk.entries());
                            pk.load_regrets(&mut a.regrets);
                            pk.load_strat(&mut a.strat_sum);
                        }
                    }
                    for c in &mut a.children {
                        walk(c, on, ar);
                    }
                }
                Node::Chance(c) => {
                    for ch in c.children_mut().iter_mut() {
                        walk(ch, on, ar);
                    }
                }
                _ => {}
            }
        }
        fn unpacked(n: &Node) -> usize {
            match n {
                Node::Action(a) => usize::from(a.packed.is_none()) + a.children.iter().map(unpacked).sum::<usize>(),
                Node::Chance(c) => c.children().iter().map(unpacked).sum(),
                _ => 0,
            }
        }
        let e = entries(&self.root, on);
        let (k16, k32) = if on { (e, 0) } else { (0, e) };
        let bodies = if on { unpacked(&self.root) * std::mem::size_of::<crate::tree::Packed>() } else { 0 };
        let mut ar = Arenas {
            bodies: crate::arena::NodeArena::with_capacity(bodies),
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
                Node::Action(a) => a.packed.as_ref().is_some_and(|p| !p.is_fp8()),
                // Shared river subtrees are the compact storage's (8-bit, not 16-bit).
                Node::Chance(c) => c.built_children().first().is_some_and(find),
                _ => false,
            }
        }
        find(&self.root)
    }

    /// The compact storage's memory levers this tree was built with (`tree::CompactLevers`): `trim` when a river
    /// row leaves out blocked hands, `share` when a river deal's subtrees are shared. Both off for other storages
    /// (and `trim` off on a river root, which blocks no hand).
    pub fn compact_levers(&self) -> crate::tree::CompactLevers {
        fn walk(n: &Node, l: &mut crate::tree::CompactLevers) {
            if l.trim && l.share {
                return;
            }
            match n {
                Node::Action(a) => {
                    if a.packed.as_ref().is_some_and(|p| p.live.is_some()) {
                        l.trim = true;
                    }
                    if a.board.len() < 5 {
                        a.children.iter().for_each(|c| walk(c, l));
                    }
                }
                Node::Chance(c) if c.is_shared() => {
                    l.share = true;
                    if c.cards.iter().enumerate().any(|(i, _)| matches!(c.child(i), crate::rivers::Child::Shared { run, .. } if run.live.iter().any(Option::is_some))) {
                        l.trim = true;
                    }
                }
                Node::Chance(c) => {
                    if let Some(first) = c.built_children().first() {
                        walk(first, l);
                    }
                }
                _ => {}
            }
        }
        let mut l = crate::tree::CompactLevers::OFF;
        walk(&self.root, &mut l);
        l
    }

    /// Storage `compact_avg` (a prototype, opt-in; results/storage_compare_2026-12-20): a compact tree built without
    /// the levers keeps strategy sums, f32 rows before the river and u16 rows beside each 8-bit river row
    /// (`tree::Packed::has_sums8`: 2 bytes per river entry), so a regret-clipping variant (DCFR+) runs with its average
    /// strategy instead of the last iterate. Call right after the build, before `set_kernel_options` (with
    /// `last_iterate` false). Refused on a tree with shared river subtrees or left-out hands (the levers).
    pub fn enable_compact_sums(&mut self) -> Result<(), String> {
        if !self.is_compact() {
            return Err("compact sums need a compact tree".into());
        }
        if self.compact_levers() != crate::tree::CompactLevers::OFF {
            return Err("compact sums need a compact tree built without the levers".into());
        }
        self.unpark_last_iterate();
        // Sizes first: f32 sums for f32 rows, u16 sums (+ 2 scale words) for 8-bit rows; one arena each.
        fn need(n: &Node, f: &mut usize, h: &mut usize) {
            match n {
                Node::Action(a) => {
                    match a.packed.as_deref() {
                        Some(pk) if pk.is_fp8() && !pk.has_sums8() => *h += pk.entries() + 2,
                        Some(_) => {}
                        None if a.strat_sum.len() != a.regrets.len() => *f += a.regrets.len(),
                        None => {}
                    }
                    a.children.iter().for_each(|c| need(c, f, h));
                }
                Node::Chance(c) => c.children().iter().for_each(|c| need(c, f, h)),
                _ => {}
            }
        }
        fn give(n: &mut Node, f: &mut crate::arena::Arena<f32>, h: &mut crate::arena::Arena<u16>) {
            match n {
                Node::Action(a) => {
                    if let Some(pk) = a.packed.as_deref_mut() {
                        if pk.is_fp8() && !pk.has_sums8() {
                            let row = h.row(pk.entries() + 2);
                            pk.alloc_sums8(row);
                        }
                    } else if a.strat_sum.len() != a.regrets.len() {
                        a.strat_sum = f.row(a.regrets.len());
                    }
                    a.children.iter_mut().for_each(|c| give(c, f, h));
                }
                Node::Chance(c) => c.children_mut().iter_mut().for_each(|c| give(c, f, h)),
                _ => {}
            }
        }
        let (mut nf, mut nh) = (0, 0);
        need(&self.root, &mut nf, &mut nh);
        let mut fa = crate::arena::Arena::with_capacity(nf);
        let mut ha = crate::arena::Arena::with_capacity(nh);
        give(&mut self.root, &mut fa, &mut ha);
        self.compact_sums = true;
        self.last_iterate = false;
        Ok(())
    }

    /// Whether the compact tree keeps strategy sums (`enable_compact_sums`).
    pub fn has_compact_sums(&self) -> bool {
        self.compact_sums
    }

    /// Whether the tree is in the compact storage (`tree::build_compact`: 8-bit river regrets, no sums).
    pub fn is_compact(&self) -> bool {
        fn find(n: &Node) -> Option<bool> {
            match n {
                Node::Action(a) if a.board.len() == 5 => Some(a.packed.as_ref().is_some_and(|p| p.is_fp8())),
                Node::Action(a) => a.children.iter().find_map(find),
                // Shared river subtrees are the compact storage's.
                Node::Chance(c) if c.is_shared() => Some(true),
                Node::Chance(c) => c.children().iter().find_map(find),
                _ => None,
            }
        }
        find(&self.root).unwrap_or(false)
    }

    /// Bytes of regrets and strategy sums actually held: 8 per entry in f32, 4 compressed.
    pub fn storage_bytes(&self) -> usize {
        fn walk(n: &Node) -> usize {
            match n {
                Node::Action(a) => {
                    let own = match &a.packed {
                        Some(pk) => pk.bytes(),
                        None => 4 * (a.regrets.len() + a.strat_sum.len()),
                    };
                    own + a.children.iter().map(walk).sum::<usize>()
                }
                Node::Chance(c) => c.shared_row_bytes().unwrap_or_else(|| c.children().iter().map(walk).sum()),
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
        let (player, n_act, packed8) = match self.walk_path(path)?.node {
            Node::Action(a) => (a.player, a.actions.len(), a.packed.as_deref().is_some_and(|p| p.is_fp8())),
            _ => return Err(format!("{path} is not a decision")),
        };
        // A locked hand's row is written into the strategy sums, or a parked last-iterate game's regrets
        // (`park_last_iterate`); the compact storage's 8-bit river rows have neither (before 2026-12-20: a panic).
        if packed8 {
            return Err(format!(
                "{path}: the compact storage cannot lock a decision kept in 8-bit rows (the river); solve with low_memory or f32 storage to lock it"
            ));
        }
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
        // A lock on one runout, or one that treats AhKh and AdKd differently, needs the full tree (`symmetry`).
        let lock = crate::tree::NodeLock { strategy: st, mask };
        self.attach_at(path, &crate::tree::NodeExtra { lock: Some(lock.clone()), ..Default::default() })?;
        // A last-iterate game keeps no sums: the locked rows go into its regrets, parked in `strat_sum` (a game not
        // parked yet panicked here before 2026-12-21: an empty `strat_sum`; results/gpu_parity_2026-12-21).
        self.park_last_iterate();
        let node = crate::tree::find_mut(&mut self.root, path)?;
        let Node::Action(a) = node else {
            return Err(format!("{path} is not a decision"));
        };
        // Without sums (the last iterate, not parked) the regrets are what the readers show.
        let row = if a.strat_sum.is_empty() { &mut a.regrets } else { &mut a.strat_sum };
        for h in (0..n).filter(|&h| lock.mask[h]) {
            for i in 0..n_act {
                row[i * n + h] = lock.strategy[i * n + h];
            }
        }
        a.set_strategy_lock(Some(lock));
        if self.iteration > 0 {
            self.restart_pending = true;
        }
        Ok(())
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
                    // A packed body's sums hold `entries()` numbers (an 8-bit body's, `has_sums8`, two scale words
                    // more; one without sums none, and `store_strat` then stores nothing).
                    let nh = if a.actions.is_empty() { 0 } else { a.strat_sum.len().max(a.packed.as_ref().map_or(0, |p| p.entries())) / a.actions.len() };
                    let mut fresh = vec![0.0f32; a.actions.len() * nh];
                    if let Some(l) = crate::tree::lock_of(&a.extra) {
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
                // Shared river subtrees (compact storage) hold no sums and no locks.
                Node::Chance(c) => c.built_children_mut().iter_mut().for_each(walk),
                _ => {}
            }
        }
        // A parked low-memory game keeps its regrets (the answer) in `strat_sum`: they are not sums to clear.
        let parked = self.parked;
        self.unpark_last_iterate();
        walk(&mut self.root);
        if parked {
            self.park_last_iterate();
        }
        self.iteration = self.iteration.min(restart_at);
        self.restarts += 1;
    }

    /// GTOpen's cold-hero restart (github.com/MatthewPDingle/GTOpen, Apache-2.0, crates/solver/src/warm.rs
    /// `restart_after_locks` with a player model: `Kept::forgot`; the idea reimplemented here): after the other player's
    /// game changed (a player model or a trusted read on him), `hero`'s regrets start from nothing, every average
    /// starts again (locked hands keep their rows, as `restart_averaging`) and the DCFR clock goes back to 0. The
    /// other player keeps his regrets where he is free. Regrets that speak for the equilibrium slow the hero's way to
    /// his answer against the read; from nothing he finds it sooner (measured: results/cold_hero_2026-12-22). A
    /// decision of the hero whose strategy lives in its rows (a whole-node lock, frozen hands) keeps them. Replaces a
    /// pending restart (`restart_pending`).
    pub fn restart_cold_hero(&mut self, hero: usize) -> Result<(), String> {
        fn walk(n: &mut Node, hero: usize) {
            match n {
                Node::Action(a) => {
                    if a.player == hero && !a.locked && a.frozen().is_none() {
                        match a.packed.as_deref_mut() {
                            Some(pk) => {
                                let zero = vec![0f32; pk.entries()];
                                pk.store_regrets(&zero, 0);
                            }
                            None => a.regrets.fill(0.0),
                        }
                    }
                    a.children.iter_mut().for_each(|c| walk(c, hero));
                }
                // Shared river subtrees (compact storage): their 8-bit rows are the regrets of both players' river
                // decisions under one deal; built for good first (below).
                Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| walk(c, hero)),
                _ => {}
            }
        }
        if hero > 1 {
            return Err("hero: 0 (OOP) or 1 (IP)".into());
        }
        if self.t.fast_iso {
            self.sync_isomorphic();
        }
        self.unshare_rivers();
        // A parked low-memory game holds its regrets in the sums: back where the walk zeroes them, parked again after.
        let parked = self.parked;
        self.unpark_last_iterate();
        walk(&mut self.root, hero);
        self.restart_averaging(0);
        self.clear_trust_sums();
        self.kernel.aux = None;
        self.restart_pending = false;
        if parked {
            self.park_last_iterate();
        }
        Ok(())
    }

    /// Go on after a lock change keeping a share of the old answer (GTOpen 1.62's `restart_after_locks`,
    /// results/warm_resolve_2026-12-22): every strategy sum is multiplied by `keep` (in [0, 1]; a factor changes no
    /// average, a locked hand's row included), the regrets stay, and the DCFR clock goes to `min(iteration, clock)`.
    /// `keep = clock / iteration` makes the old answer count as `clock` iterations. A pending restart
    /// (`restart_pending`) is replaced by this one. Does nothing to the sums of a last-iterate game (it keeps none).
    pub fn restart_keeping(&mut self, clock: u32, keep: f32) {
        assert!((0.0..=1.0).contains(&keep), "restart_keeping: keep {keep} is not in [0, 1]");
        fn walk(n: &mut Node, k: f32) {
            match n {
                Node::Action(a) => {
                    match a.packed.as_deref_mut() {
                        Some(pk) if pk.is_fp8() || pk.strat.is_empty() => {}
                        Some(pk) => {
                            let mut s = vec![0.0f32; pk.entries()];
                            pk.load_strat(&mut s);
                            s.iter_mut().for_each(|x| *x *= k);
                            pk.store_strat(&s);
                        }
                        None => a.strat_sum.iter_mut().for_each(|x| *x *= k),
                    }
                    a.children.iter_mut().for_each(|c| walk(c, k));
                }
                Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| walk(c, k)),
                _ => {}
            }
        }
        self.unpark_last_iterate();
        if !self.last_iterate {
            walk(&mut self.root, keep);
        }
        self.iteration = self.iteration.min(clock);
        self.restart_pending = false;
        self.clear_trust_sums();
        self.restarts += 1;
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
        let had = a.take_strategy_lock().is_some();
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
                    if let Some(l) = a.strategy_lock() {
                        out.push((path.clone(), l.clone()));
                    }
                    for c in &a.children {
                        let len = path.len();
                        path.push(':');
                        path.push_str(&crate::tree::child_id(a.invested, c));
                        walk(c, path, out);
                        path.truncate(len);
                    }
                }
                // Shared river subtrees (compact storage) are never locked (a lock unshares its deal).
                Node::Chance(c) => {
                    for (ch, &card) in c.built_children().iter().zip(&c.cards) {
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
            // Copies subtree into subtree: shared river subtrees (compact storage) built for good first.
            self.unshare_rivers();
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
        self.node_hand_values(path, player, false)
    }

    /// [`Self::node_hand_evs`], or with `best_response` each hand's best-response value against the opponent's
    /// average strategy below the node (same units and weights): a subgame's own exploitability is the
    /// weight-weighted gain of the best responses (the leaf-net generator's subgame samples, `realize`).
    pub fn node_hand_values(&self, path: &str, player: usize, best_response: bool) -> Result<(Vec<f64>, Vec<f64>), String> {
        self.node_values_paid(path, player, best_response, false)
    }

    /// [`Self::node_hand_evs`] in chips whatever the game pays (ICM, bounties): what [`Self::node_ev_weight_at`] is without
    /// bunching, which its walk does not know.
    pub fn node_chip_evs(&self, path: &str, player: usize) -> Result<(Vec<f64>, Vec<f64>), String> {
        self.node_values_paid(path, player, false, true)
    }

    /// Each hand's equity at `path` (its share of the pot if the rest of the board is dealt with no more betting, against the
    /// opponent's reach there) with the solve's bunching weights on every runout, and its weight (as `node_hand_evs`), in
    /// this game's hand order. NaN for a hand that meets no opponent hand. The two players' equities add up to one.
    pub fn node_equity(&self, path: &str, player: usize) -> Result<(Vec<f64>, Vec<f64>), String> {
        let v = self.walk_path(path)?;
        let opp = &v.reach[1 - player];
        let n = self.t.hands[player].len();
        let free: Vec<Card> = (0..crate::cards::NUM_CARDS as Card).filter(|c| !v.board.contains(c)).collect();
        let mut runouts = vec![v.board.clone()];
        while runouts[0].len() < 5 {
            // Each set of cards once: a street's cards in rising order.
            let from = v.board.len();
            runouts = runouts
                .iter()
                .flat_map(|b| free.iter().filter(move |&&c| b[from..].iter().all(|&x| x < c)).map(move |&c| b.iter().copied().chain([c]).collect()))
                .collect();
        }
        let sums = |boards: &[Vec<Card>]| {
            let mut s = [vec![0.0f64; n], vec![0.0f64; n]];
            for b in boards {
                let mask = b.iter().fold(0u64, |m, &c| m | 1 << c);
                let hit = |&(x, y): &(Card, Card)| mask & (1 << x | 1 << y) != 0;
                let ro: Vec<f32> = opp.iter().zip(&self.t.hands[1 - player]).map(|(&r, h)| if hit(h) { 0.0 } else { r }).collect();
                let (mut won, mut met) = (vec![0.0f32; n], vec![0.0f32; n]);
                let table = crate::tree::showdown_of(&self.t.hands, b);
                fast::showdown_terminal(&self.t, &table, player, &ro, (0.5, -0.5, 0.5), mask, &mut won);
                fast::fold_terminal(&self.t, player, &ro, 1.0, mask, &mut met);
                for (h, cards) in self.t.hands[player].iter().enumerate() {
                    if !hit(cards) {
                        s[0][h] += won[h] as f64;
                        s[1][h] += met[h] as f64;
                    }
                }
            }
            s
        };
        // In fixed chunks added in order: the same bits on every thread count.
        let parts: Vec<[Vec<f64>; 2]> = runouts.par_chunks(32).map(sums).collect();
        let total = |k: usize, h: usize| parts.iter().map(|p| p[k][h]).sum::<f64>();
        let eq = (0..n).map(|h| if total(1, h) > 0.0 { (total(0, h) / total(1, h)).clamp(0.0, 1.0) } else { f64::NAN }).collect();
        let w = self.match_weights(player, opp, &v.board).iter().zip(&v.reach[player]).map(|(&d, &r)| d * r as f64).collect();
        Ok((eq, w))
    }

    fn node_values_paid(&self, path: &str, player: usize, best_response: bool, chips: bool) -> Result<(Vec<f64>, Vec<f64>), String> {
        let avg = !best_response;
        let v = self.walk_path(path)?;
        let opp = &v.reach[1 - player];
        let mut out = vec![0.0f32; self.t.hands[player].len()];
        // The node's board in the tree's frame (bunching weights are keyed by it).
        let tree_board: Vec<Card> = v.board.iter().map(|&c| v.map[c as usize]).collect();
        let pay = if chips { self.pay_chips(&tree_board) } else { self.pay_at(&tree_board) };
        match &v.perm {
            None => fast::br_walk(&self.t, v.node, player, opp, pay, avg, &mut out),
            Some(q) => {
                let o = permute_in(opp, &q[1 - player]);
                let mut w = vec![0.0f32; out.len()];
                fast::br_walk(&self.t, v.node, player, &o, pay, avg, &mut w);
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
                        &c.children()[i]
                    } else if let Some(m) = c.mirrors.iter().find(|m| m.card == x) {
                        let sp = crate::tree::pair_suits(m.pair);
                        for y in map.iter_mut() {
                            *y = crate::tree::swap_suits(*y, sp);
                        }
                        perm = Some(self.hand_maps(&map));
                        &c.children()[m.rep]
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

    /// Per-hand counterfactual EV and matchup weight at `node`. Pio's walk: it knows no bunching weights
    /// (`node_chip_evs` does).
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

/// Every 8-bit row (the compact storage's river) copied into one new arena, depth-first, as `Builder` lays them out
/// (after `Game::unshare_rivers`, whose instances hold their rows in arenas of their own): the GPU wraps one block.
fn relayout_fp8(root: &mut Node) {
    fn words(n: &Node) -> usize {
        match n {
            Node::Action(a) => a.packed.as_deref().filter(|p| p.is_fp8()).map_or(0, |p| p.regrets.len()) + a.children.iter().map(words).sum::<usize>(),
            Node::Chance(c) => c.built_children().iter().map(words).sum(),
            _ => 0,
        }
    }
    fn give(n: &mut Node, arena: &mut crate::arena::Arena<i16>) {
        match n {
            Node::Action(a) => {
                if let Some(pk) = a.packed.as_deref_mut().filter(|p| p.is_fp8()) {
                    let mut row = arena.row(pk.regrets.len());
                    row.copy_from_slice(&pk.regrets);
                    pk.regrets = row;
                }
                a.children.iter_mut().for_each(|c| give(c, arena));
            }
            Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| give(c, arena)),
            _ => {}
        }
    }
    let mut arena = crate::arena::Arena::with_capacity(words(root));
    give(root, &mut arena);
}

/// The suit pairs (`tree::SUIT_PAIRS`) two hand lists with their weights are both symmetric
/// under (what `BuildOptions::isomorphic` may swap).
pub fn symmetric_pairs(hands: &[Vec<(Card, Card)>; 2], weights: &[Vec<f32>; 2]) -> [bool; 6] {
    let perms = [0, 1].map(|p| fast::suit_perms(&hands[p], &weights[p]));
    std::array::from_fn(|k| perms[0][k].is_some() && perms[1][k].is_some())
}

/// Whether any chance node under `n` leaves cards out (`ChanceNode::mirrors`).
/// The first decision with f32 regrets (depth-first; not a packed or 8-bit row), to tell how the tree was built.
fn first_f32_row(n: &Node) -> Option<&crate::tree::ActionNode> {
    match n {
        Node::Action(a) if a.packed.is_none() && !a.regrets.is_empty() => Some(&**a),
        Node::Action(a) => a.children.iter().find_map(first_f32_row),
        Node::Chance(c) => c.built_children().iter().find_map(first_f32_row),
        _ => None,
    }
}

fn has_mirrors(n: &Node) -> bool {
    match n {
        Node::Action(a) => a.children.iter().any(has_mirrors),
        Node::Chance(c) => !c.mirrors.is_empty() || c.built_children().iter().any(has_mirrors),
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

/// One traverser's walk of a subtree with the CPU kernel at a given iteration: the CPU half of the GPU split
/// (`crate::gpu_split`), whose units are walked here while the GPU walks the others over the same rows. DCFR with sums
/// (`fast::walk`, the discounts of that iteration) or the last-iterate mode (`variants::walk_last_iterate`: the game's
/// kernel options, no pruning), exactly as `iterate` walks that subtree; terminals pay as the game's (chips with
/// rake or its payoff table).
// Used only by the GPU split (`crate::gpu_split`, feature gpu on macOS).
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) struct UnitWalker {
    payoff: Option<std::sync::Arc<crate::payoff::TerminalTable>>,
    rake: Rake,
    rake_folds: bool,
    /// `Some`: the last-iterate mode's kernel (its options).
    li: Option<crate::kernel::Kernel>,
}

// Used only by the GPU split (`crate::gpu_split`, feature gpu on macOS).
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
impl UnitWalker {
    /// For `game` as it solves now (`li`: the last-iterate mode, as the GPU decided).
    pub(crate) fn new(game: &Game, li: bool) -> UnitWalker {
        UnitWalker {
            payoff: game.payoff.clone(),
            rake: Rake { fraction: game.rake_fraction, cap: game.rake_cap },
            rake_folds: game.rake_folds,
            li: li.then(|| crate::kernel::Kernel::new(game.kernel_options())),
        }
    }

    /// Walk `node` (on the board `board`, dealt cards included) for `trav` with the reaches `rt` / `ro` at iteration
    /// `t`, updating `trav`'s decisions below it; its values into `out`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn walk(&self, tables: &Tables, node: &mut Node, board: &[Card], trav: usize, rt: &[f32], ro: &[f32], t: u32, out: &mut [f32]) {
        let kind = match self.payoff.as_deref() {
            Some(tab) => fast::PayKind::Table(tab),
            None => fast::PayKind::Chips(self.rake, self.rake_folds),
        };
        let pay = fast::Pay::new(kind, board);
        match &self.li {
            None => fast::walk(tables, node, trav, rt, ro, Discount::at(t), pay, out),
            Some(k) => fast::variants::walk_last_iterate(tables, node, k, t, trav, rt, ro, pay, out),
        }
    }
}

#[derive(Clone, Copy)]
struct Discount {
    pos: f32,
    neg: f32,
    strat: f32,
}

/// DCFR's discounts of iteration `t` (1-based): positive regrets, negative regrets, strategy sums (the GPU split's top
/// walk, `crate::gpu_split`, applies them as `fast::walk` does).
// Used only by the GPU split (`crate::gpu_split`, feature gpu on macOS).
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) fn dcfr_discounts(t: u32) -> (f32, f32, f32) {
    let d = Discount::at(t);
    (d.pos, d.neg, d.strat)
}

impl Discount {
    /// The DCFR discounts of iteration `t` (1-based).
    fn at(t: u32) -> Discount {
        let t = t as f64;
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
}


/// Terminal rake from `set_rake`: `min((2 * min(oop, ip) + pot) * fraction, cap)`.
/// A zero fraction or a zero cap still runs this min; both zero removes nothing.
#[derive(Clone, Copy)]
pub struct Rake {
    pub fraction: f64,
    pub cap: f64,
}

impl Rake {
    pub fn taken(self, pot: f64, invested: [f64; 2]) -> f64 {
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
    // Worth 0 without opponent reach; the traverser's decisions below still learn (regret discount, own reach into
    // the strategy sums) while it reaches them itself: `fast::zero_opponent`, results/b200_stall_2026-12-23.
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        let zero = vec![0.0; g.hands[trav].len()];
        if reach_t.iter().all(|&r| r == 0.0) {
            return zero;
        }
        match node {
            Node::Fold { .. } | Node::Showdown { .. } => return zero,
            Node::Action(a) => {
                for child in a.children.iter_mut() {
                    cfr(g, child, trav, reach_t, reach_o, d, rake, par);
                }
                return zero;
            }
            Node::Chance(_) => {}
        }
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
            let one = |child: &mut Node, c: Card| {
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                let mut v = cfr(g, child, trav, &rt, &ro, d, rake, child_par);
                for &h in &g.card_hands[trav][c as usize] {
                    v[h as usize] = 0.0;
                }
                v
            };
            // Each card's values in card order (shared river subtrees as instances, `crate::rivers`), summed in
            // that order.
            let mut rows: Vec<Vec<f64>> = vec![vec![]; cards.len()];
            if par || !ch.mirrors.is_empty() {
                ch.par_children_mut(rows.iter_mut().collect(), |_, c, child, slot| *slot = child.with(|x| one(x, c)));
            } else {
                for ((c, child), slot) in ch.children_iter_mut().zip(rows.iter_mut()) {
                    *slot = child.with(|x| one(x, c));
                }
            }
            if !ch.mirrors.is_empty() {
                return chance_rows_sum(g, trav, ch, &rows, n).into_iter().map(|x| x * w).collect();
            }
            rows.into_iter().fold(vec![0.0; n], add).into_iter().map(|x| x * w).collect()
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
            let one = |child: &Node, c: Card| {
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
            // Each card's values in card order (shared river subtrees as instances, `crate::rivers`), summed in
            // that order.
            let k = ch.cards.len();
            let row = |i: usize| ch.child(i).with(|x| one(x, ch.cards[i]));
            let rows: Vec<Vec<f64>> = if par || !ch.mirrors.is_empty() { (0..k).into_par_iter().map(row).collect() } else { (0..k).map(row).collect() };
            if !ch.mirrors.is_empty() {
                return chance_rows_sum(g, trav, ch, &rows, n).into_iter().map(|x| x * ch.weight).collect();
            }
            rows.into_iter().fold(vec![0.0; n], add).into_iter().map(|x| x * ch.weight).collect()
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let avg = average(&a.sums(), n_act, n);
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
                            v[h] = theta_runtime::gains::max64(v[h], va[h]);
                        }
                    }
                }
                // A best response cannot deviate where the strategy is locked (as the fast walk, `fast::br_walk`):
                // the locked hands play their nodelocked rows. Until 2026-12-22 they took the best action here, so
                // `exploitability` (and `install_exploitative`'s values) disagreed with `exploitability_fast`.
                if let (false, Some(l)) = (mix, a.strategy_lock()) {
                    for h in (0..n).filter(|&h| l.mask[h]) {
                        v[h] = (0..vals.len()).map(|i| l.strategy[i * n + h] as f64 * vals[i][h]).sum();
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
pub fn both_values(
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
            let one = |child: &Node, c: Card| {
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
            // Each card's values in card order (shared river subtrees as instances, `crate::rivers`).
            let k = ch.cards.len();
            let row = |i: usize| ch.child(i).with(|x| one(x, ch.cards[i]));
            if !ch.mirrors.is_empty() {
                let (evs, mess): (Vec<Vec<f64>>, Vec<Vec<f64>>) = (0..k).into_par_iter().map(row).unzip();
                let ev = chance_rows_sum(g, trav, ch, &evs, n);
                let mes = chance_rows_sum(g, trav, ch, &mess, n);
                return (
                    ev.into_iter().map(|x| x * ch.weight).collect(),
                    mes.into_iter().map(|x| x * ch.weight).collect(),
                );
            }
            let rows: Vec<(Vec<f64>, Vec<f64>)> = if par { (0..k).into_par_iter().map(row).collect() } else { (0..k).map(row).collect() };
            let (ev, mes) = rows.into_iter().fold((vec![0.0; n], vec![0.0; n]), |acc, (e, m)| (add(acc.0, e), add(acc.1, m)));
            (
                ev.into_iter().map(|x| x * ch.weight).collect(),
                mes.into_iter().map(|x| x * ch.weight).collect(),
            )
        }
        Node::Action(a) => {
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let avg = average(&a.sums(), n_act, n);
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
                            mes[h] = theta_runtime::gains::max64(mes[h], cm[h]);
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
                    // Into the rows the readers take the strategy from, in the node's storage. Nodelocked hands keep
                    // playing their locked rows, frozen hands (and a whole-node lock: every hand) the strategy they have
                    // (their row as a strategy: the average of sums, the regret match of regrets; one scale with the
                    // 0/1 rows, which 8- and 16-bit rows need): until 2026-12-22 the best response overwrote them while
                    // the nodelock stayed attached.
                    let lock = a.strategy_lock().cloned();
                    let frozen = a.frozen().map(<[bool]>::to_vec);
                    let whole = a.locked;
                    let kept = |h: usize| whole || frozen.as_ref().is_some_and(|f| f[h]);
                    let set = |row: &mut [f32]| {
                        for h in 0..n {
                            match &lock {
                                Some(l) if l.mask[h] => (0..n_act).for_each(|i| row[i * n + h] = l.strategy[i * n + h]),
                                _ if kept(h) => {
                                    let total: f32 = (0..n_act).map(|i| row[i * n + h].max(0.0)).sum();
                                    for i in 0..n_act {
                                        row[i * n + h] = if total > 0.0 { row[i * n + h].max(0.0) / total } else { 1.0 / n_act as f32 };
                                    }
                                }
                                _ => (0..n_act).for_each(|i| row[i * n + h] = if i == choice[h] { 1.0 } else { 0.0 }),
                            }
                        }
                    };
                    let mut row = vec![0.0f32; n_act * n];
                    let no_sums = a.strat_sum.is_empty();
                    match a.packed.as_deref_mut() {
                        // 8-bit without sums: the answer is the regret match of the regrets, a 0/1 row's is itself.
                        Some(pk) if pk.is_fp8() && !pk.has_sums8() => {
                            pk.load_regrets(&mut row);
                            set(&mut row);
                            pk.store_regrets(&row, n);
                        }
                        Some(pk) => {
                            pk.load_strat(&mut row);
                            set(&mut row);
                            pk.store_strat(&row);
                        }
                        // Low memory, not parked: no sums, the regrets are the answer.
                        None if no_sums => set(&mut a.regrets[..]),
                        None => set(&mut a.strat_sum[..]),
                    }
                }
                for child in &mut a.children {
                    install_mes(g, child, player, reach_o, rake);
                }
            } else {
                let n_act = a.actions.len();
                let n = g.hands[a.player].len();
                let avg = average(&a.sums(), n_act, n);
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
            let cards = c.cards.clone();
            for (child, &card) in c.children_mut().iter_mut().zip(cards.iter()) {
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

pub fn add(mut a: Vec<f64>, b: Vec<f64>) -> Vec<f64> {
    for (x, y) in a.iter_mut().zip(b) {
        *x += y;
    }
    a
}

pub fn deal(g: &Tables, trav: usize, c: Card, rt: &[f32], ro: &[f32]) -> (Vec<f32>, Vec<f32>) {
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
pub fn fold_values(g: &Tables, trav: usize, reach_o: &[f32], u: f64) -> Vec<f64> {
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
pub fn showdown_values(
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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::cards::parse_board;

    use crate::eval::eval;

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

    /// A reduced last-iterate game (low_memory, compact) expanded mid-solve, parked between chunks as theta-study
    /// leaves it or not: the answer read right after is the one before (up to rounding), a low_memory game keeps no sums rows, and it
    /// iterates on exactly as the full tree built as such (low_memory; the compact storage's stochastic rounding
    /// draws other bits on another tree). Before 2026-12-20 a parked game lost its regrets here (the compact
    /// storage's answer read 12.8 % pot exploitable on 7c7dAh) and an unparked low_memory one read zero sums.
    #[test]
    fn expanding_a_last_iterate_game_keeps_its_answer() {
        use crate::cards::parse_board;
        use crate::kernel::{CfrVariant, KernelOptions};
        let li = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
        for board in ["7c7dAh", "Kh9h5d2d"] {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = if board.len() == 6 && st < 2 { vec![] } else { vec![50.0] };
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            for compact in [false, true] {
                let make = |isomorphic: bool| {
                    let build = || Game::with_options(cfg.clone(), [&range, &range], BuildOptions { compressed: false, isomorphic }).unwrap();
                    let mut g = if compact {
                        crate::tree::build_compact_with(crate::tree::CompactLevers::ON, build)
                    } else {
                        crate::tree::build_without_sums(build)
                    };
                    g.set_kernel_options(li);
                    assert_eq!(g.is_isomorphic(), isomorphic);
                    g
                };
                for parked in [false, true] {
                    let (mut red, mut full) = (make(true), make(false));
                    for _ in 0..60 {
                        red.iterate();
                        full.iterate();
                    }
                    red.park_last_iterate();
                    let before = red.exploitability_per_player();
                    if !parked {
                        red.unpark_last_iterate();
                    }
                    red.expand_isomorphic();
                    assert!(!red.is_isomorphic());
                    if !compact && !parked {
                        assert!(first_f32_row(&red.root).is_some_and(|a| a.strat_sum.is_empty()), "{board}: sums rows on a low_memory game");
                    }
                    red.park_last_iterate();
                    let after = red.exploitability_per_player();
                    // The reduced tree's readout sums a left-out card through its twin; the full tree's directly (the
                    // compact storage's 8-bit rows decode in another order): equal up to rounding.
                    let tol = if compact { 1e-5 } else { 1e-6 } * cfg.pot;
                    for p in 0..2 {
                        assert!((before[p] - after[p]).abs() <= tol, "{board} compact {compact} parked {parked}: {before:?} then {after:?}");
                    }
                    if !compact {
                        for _ in 0..40 {
                            red.iterate();
                            full.iterate();
                        }
                        red.park_last_iterate();
                        full.park_last_iterate();
                        let (a, b) = (red.exploitability_per_player(), full.exploitability_per_player());
                        assert!((0..2).all(|p| (a[p] - b[p]).abs() <= 1e-9 * cfg.pot), "{board} parked {parked}: expanded {a:?} vs full {b:?}");
                    }
                }
            }
        }
    }

    /// A turn spot for the storage tests below.
    fn storage_game() -> Game {
        let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![75.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s").unwrap();
        Game::new(cfg, [&r, &r]).unwrap()
    }

    /// UPI's `set_mes` (`install_exploitative`) on 16-bit storage and on a low-memory game between steps: it wrote
    /// into `strat_sum`, which those storages leave empty (index out of bounds). The best response goes into the
    /// rows the readers take the strategy from, and the player's gain is then 0.
    #[test]
    fn best_response_installs_in_every_storage() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let mk = |how: usize| {
            let mut g = storage_game();
            match how {
                0 => {}
                1 => g.set_compression(true),
                _ => g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true }),
            }
            for _ in 0..40 {
                g.iterate();
            }
            g
        };
        for how in 0..3 {
            let mut g = mk(how);
            g.install_exploitative(0);
            let gap = g.exploitability_per_player()[0];
            assert!(gap.abs() < 1e-3 * g.cfg.pot, "storage {how}: OOP still gains {gap} after its best response");
        }
    }

    /// A low-memory game between steps is parked (its regrets, the answer, sit in `strat_sum`): starting the averages
    /// again (`restart_averaging`, as `set_bunching` / `clear_bunching` do mid-solve) cleared them, so the solve
    /// started over. It has no averages to start again: the answer stays.
    #[test]
    fn restart_keeps_a_parked_last_iterate() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let mut g = storage_game();
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        for _ in 0..60 {
            g.iterate();
        }
        g.park_last_iterate();
        let before = g.exploitability_fast().0;
        g.restart_averaging(10);
        let after = g.exploitability_fast().0;
        assert_eq!(before.to_bits(), after.to_bits(), "{before} -> {after}");
    }
}
