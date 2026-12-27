//! Whether the whole problem still maps onto itself under a suit swap, for the reduced tree
//! (`BuildOptions::isomorphic`). The tree's part (starting board, ranges, menus) is fixed when it is built:
//! `Tables::sym`, `tree::live_pairs`. This module is the part that is attached to decisions afterwards.
//!
//! Everything a caller attaches to one decision (a nodelock, frozen hands, incentives) goes through
//! `Game::attach_at`. A swap survives an attachment only if it leaves the decision where it is (no turn or river card
//! of its path has one of the two suits) and the attachment as it is (suit twins get the same). If one of the
//! problem's swaps does not survive, the tree is expanded first: a nodelock on one line changes how both players
//! reach every other, so no part of the tree may keep a broken symmetry.
//!
//! `NodeExtra` is taken apart field by field in the two functions below, without `..`: a new kind of attachment does
//! not compile until it says how it behaves under a swap.

use super::rnr::Alt;
use super::{fast, first_f32_row, has_mirrors, next_stamp, Game};
use crate::tree::{live_pairs, Builder, Node, NodeExtra, NodeLock};

/// Whether suit twins (`perm`) are treated alike.
fn same_under(e: &NodeExtra, perm: &[u32]) -> bool {
    let NodeExtra { lock, frozen, incentives } = e;
    let n = perm.len();
    let twins = || perm.iter().enumerate().map(|(h, &q)| (h, q as usize)).filter(|(h, q)| h < q);
    let lock_ok = lock.as_ref().is_none_or(|NodeLock { strategy, mask }| {
        twins().all(|(h, q)| {
            mask[h] == mask[q] && (!mask[h] || strategy.chunks_exact(n).all(|row| (row[h] - row[q]).abs() <= 1e-5))
        })
    });
    let frozen_ok = frozen.as_ref().is_none_or(|f| twins().all(|(h, q)| f[h] == f[q]));
    // One number per action, the same for every hand.
    let _ = incentives;
    lock_ok && frozen_ok
}

/// The attachments of a decision whose hand `h` is hand `perm[h]` of the decision `e` belongs to.
pub(super) fn in_frame(e: &NodeExtra, perm: &[u32]) -> NodeExtra {
    let NodeExtra { lock, frozen, incentives } = e;
    let row = |r: &[f32]| perm.iter().map(|&q| r[q as usize]).collect::<Vec<f32>>();
    let flags = |f: &[bool]| perm.iter().map(|&q| f[q as usize]).collect::<Vec<bool>>();
    NodeExtra {
        lock: lock.as_ref().map(|NodeLock { strategy, mask }| NodeLock {
            strategy: strategy.chunks_exact(perm.len()).flat_map(row).collect(),
            mask: flags(mask),
        }),
        frozen: frozen.as_deref().map(flags),
        incentives: incentives.clone(),
    }
}

/// The hands of each orbit with two or more, under the swaps `live`.
fn orbits(perms: &[Option<Vec<u32>>], live: &[bool; 6], n: usize) -> Vec<Vec<u32>> {
    let mut seen = vec![false; n];
    let mut out = vec![];
    for h in 0..n {
        if seen[h] {
            continue;
        }
        seen[h] = true;
        let mut orbit = vec![h as u32];
        let mut at = 0;
        while at < orbit.len() {
            for k in (0..6).filter(|&k| live[k]) {
                let q = perms[k].as_ref().expect("a swap of the problem")[orbit[at] as usize];
                if !std::mem::replace(&mut seen[q as usize], true) {
                    orbit.push(q);
                }
            }
            at += 1;
        }
        if orbit.len() > 1 {
            out.push(orbit);
        }
    }
    out
}

/// The hands that must play alike at each decision of a tree that reads left-out cards through suit twins, found once per
/// player and set of swaps.
pub(crate) struct Orbits {
    swaps: [Vec<Option<Vec<u32>>>; 2],
    sym: [bool; 6],
    root: usize,
    known: std::collections::HashMap<(usize, [bool; 6]), Vec<Vec<u32>>>,
}

impl Orbits {
    /// At `player`'s decision on `board`: the groups of two or more. None on the river, where no card is dealt any more.
    pub(crate) fn at(&mut self, player: usize, board: &[crate::cards::Card]) -> &[Vec<u32>] {
        let live = live_pairs(&board[self.root..], &self.sym);
        if board.len() == 5 || !live.contains(&true) {
            return &[];
        }
        let swaps = &self.swaps[player];
        self.known.entry((player, live)).or_insert_with(|| orbits(swaps, &live, swaps[crate::tree::IDENTITY_PAIR as usize].as_ref().map_or(0, Vec::len)))
    }

    /// After numbers of `regrets` and `sums` were rounded into 16-bit rows (each entry at random by its place): twins whose numbers
    /// were equal get equal codes again, so that the rounding does not set apart what the solve had tied.
    pub(crate) fn round_alike(&mut self, player: usize, board: &[crate::cards::Card], pk: &mut crate::tree::Packed, regrets: &[f32], sums: &[f32]) {
        fn go<T: Copy>(codes: &mut [T], from: &[f32], n: usize, orbits: &[Vec<u32>]) {
            for (codes, from) in codes.chunks_exact_mut(n).zip(from.chunks_exact(n)) {
                for o in orbits {
                    let first = o[0] as usize;
                    if o.iter().all(|&h| from[h as usize].to_bits() == from[first].to_bits()) {
                        o.iter().for_each(|&h| codes[h as usize] = codes[first]);
                    }
                }
            }
        }
        let n = self.swaps[player].last().and_then(Option::as_ref).map_or(1, Vec::len).max(1);
        let orbits = self.at(player, board);
        go(&mut pk.regrets, regrets, n, orbits);
        go(&mut pk.strat, sums, n, orbits);
    }
}

impl Game {
    /// The twins of this game's decisions (`Orbits`), or none where nothing is read through them.
    pub(crate) fn orbits(&self) -> Option<Orbits> {
        self.reads_through_twins().then(|| Orbits {
            swaps: self.t.suit_perm.clone(),
            sym: self.t.sym,
            root: self.t.root_cards,
            known: Default::default(),
        })
    }

    /// The reduced tree without its dead-card rivers (`Builder::dead_rivers`): each merged river built again with its
    /// twin's rows (the identity: the same numbers), the suit-isomorphic mirrors kept. For what tells such rivers apart
    /// (the bunching effect: the folded players' card removal differs between them). A no-op without dead rivers.
    pub fn unmerge_dead_rivers(&mut self) {
        if self.has_dead_rivers() {
            self.rebuild_from_reduced(Some(self.t.sym));
        }
    }

    /// The tree built again from the settings (`iso`: suit isomorphism on these pairs, never dead-card rivers; `None`:
    /// the full tree), every row copied from the reduced tree (`fast::expand`).
    pub(super) fn rebuild_from_reduced(&mut self, iso: Option<[bool; 6]>) {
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
                .isomorphic(iso)
                .build()
        };
        let mut full = if no_sums { crate::tree::build_without_sums(build) } else { build() };
        fast::expand(&self.t, &mut self.root, &mut full);
        self.root = full;
        // What a predictive variant kept between iterations lies by child position, and a chance node has other children now.
        self.kernel.aux = None;
        self.stamp = next_stamp();
        self.reduced = has_mirrors(&self.root);
        if parked {
            self.park_last_iterate();
        }
        self.rebuild_trust();
    }

    /// Makes room for `extra` on the decision at `path` alone: the full tree is built first when the reduced one
    /// could not hold it (the module's comment).
    pub(super) fn attach_at(&mut self, path: &str, extra: &NodeExtra) -> Result<(), String> {
        if self.t.fast_iso {
            self.sync_isomorphic();
            self.t.fast_iso = false;
        }
        if !self.reduced {
            return Ok(());
        }
        // A dead-card river's subtree stands for other cards too (`Builder::dead_rivers`): anything attached on a river
        // goes on the rivers built one by one (`unmerge_dead_rivers`). Above the rivers the merge stays exact: every
        // merged river is reached from the same turn decision, which the attachment changes alike for all of them.
        if has_dead_rivers(&self.root) && self.walk_path(path)?.board.len() == 5 {
            self.unmerge_dead_rivers();
            if !self.reduced {
                return Ok(());
            }
        }
        let at = self.walk_path(path)?;
        let Node::Action(a) = at.node else {
            return Err(format!("{path} is not a decision"));
        };
        let stays = live_pairs(&at.board[self.t.root_cards..], &self.t.sym);
        let keeps = (0..6).filter(|&k| self.t.sym[k]).all(|k| stays[k] && self.t.suit_perm[a.player][k].as_ref().is_some_and(|q| same_under(extra, q)));
        if !keeps {
            self.expand_isomorphic();
        }
        Ok(())
    }

    /// Whether everything attached to the reduced tree treats suit twins alike (a decision stands for its twins on
    /// the left-out cards too, as a player model means it): checked after attachments that did not go through
    /// `attach_at` (`lock_player_with`, a loaded file). Always true on a full tree.
    pub fn attachments_symmetric(&self) -> bool {
        fn walk(g: &Game, n: &Node) -> bool {
            match n {
                Node::Action(a) => {
                    a.extra.as_deref().is_none_or(|e| {
                        let live = live_pairs(&a.board[g.t.root_cards..], &g.t.sym);
                        (0..6).filter(|&k| live[k]).all(|k| g.t.suit_perm[a.player][k].as_ref().is_some_and(|q| same_under(e, q)))
                    }) && a.children.iter().all(|c| walk(g, c))
                }
                Node::Chance(c) => c.built_children().iter().all(|c| walk(g, c)),
                _ => true,
            }
        }
        // Something attached on a river with dead-card rivers merged (`attach_at`).
        fn attached(n: &Node) -> bool {
            match n {
                Node::Action(a) => {
                    (a.extra.is_some() && a.board.len() == 5) || a.children.iter().any(attached)
                }
                Node::Chance(c) => c.built_children().iter().any(attached),
                _ => false,
            }
        }
        !self.reduced || (walk(self, &self.root) && !(has_dead_rivers(&self.root) && attached(&self.root)))
    }

    /// Whether the reduced tree holds dead-card rivers (`Builder::dead_rivers`, `THETA_DEAD_RIVERS`): a native save
    /// records it (`save::save`'s meta `dead_rivers`), and its file installs only into a game built the same way.
    pub fn has_dead_rivers(&self) -> bool {
        self.reduced && has_dead_rivers(&self.root)
    }

    /// After every iteration on a tree that reads left-out cards through suit twins (`reads_through_twins`): gives suit twins (one orbit of the swaps a
    /// flop or turn decision's board keeps) equal rows there, the free villain's of "trust the read" too. A left-out card
    /// is read through its twin with the hands' suits swapped, which is exact only while the decisions above the deal play
    /// twins alike; twins get different noise and the solve amplifies it: until 2026-12-24 Ks7s2c4c in compact storage
    /// reported 0.66 % of the pot where the answer written out on the full tree gave up 2.28 % (`tests/compact_twins.rs`,
    /// `tests/suit_twins_2way.rs`), and 8s6s5s2s with separable bunching under ICM 0.008 % where it gave up 0.13 %
    /// (`tests/bunching_baseline_2way.rs`). A predictive variant's predictions are left alone: their noise is one iteration
    /// old and never adds up. The GPU kernels do the same with `subtree_plan::orbit_table`. A river decision deals no card:
    /// nothing to do there.
    pub(crate) fn tie_suit_twins(&mut self) {
        let Some(mut known) = self.orbits() else {
            return;
        };
        #[cfg(test)]
        if self.untied {
            return;
        }
        /// f32 rows: the twins' mean.
        fn tie(row: &mut [f32], n: usize, orbits: &[Vec<u32>]) {
            for row in row.chunks_exact_mut(n) {
                for o in orbits {
                    let mean = o.iter().map(|&h| row[h as usize] as f64).sum::<f64>() / o.len() as f64;
                    o.iter().for_each(|&h| row[h as usize] = mean as f32);
                }
            }
        }
        /// 16-bit codes: the first twin's (a rounded mean would lean one way).
        fn tie_codes<T: Copy>(row: &mut [T], n: usize, orbits: &[Vec<u32>]) {
            for row in row.chunks_exact_mut(n) {
                for o in orbits {
                    let first = row[o[0] as usize];
                    o.iter().for_each(|&h| row[h as usize] = first);
                }
            }
        }
        /// `free`: the free villain's rows below `n` ("trust the read").
        fn walk(g: &super::Tables, n: &mut Node, free: Option<&mut Alt>, known: &mut Orbits) {
            match n {
                Node::Action(a) => {
                    let hands = g.hands[a.player].len();
                    let orbits = known.at(a.player, &a.board);
                    if a.board.len() == 5 || !live_pairs(&a.board[g.root_cards..], &g.sym).contains(&true) {
                        // The streets below keep no swap this one does not.
                        return;
                    }
                    tie(&mut a.regrets, hands, orbits);
                    tie(&mut a.strat_sum, hands, orbits);
                    if let Some(pk) = a.packed.as_deref_mut() {
                        tie_codes(&mut pk.regrets, hands, orbits);
                        tie_codes(&mut pk.strat, hands, orbits);
                    }
                    let mut free = match free {
                        Some(Alt::Action { regrets, strat_sum, children }) => {
                            tie(regrets, hands, orbits);
                            tie(strat_sum, hands, orbits);
                            children.iter_mut()
                        }
                        _ => Default::default(),
                    };
                    a.children.iter_mut().for_each(|c| walk(g, c, free.next(), known));
                }
                Node::Chance(c) if c.board.len() == 3 => {
                    let mut free = match free {
                        Some(Alt::Chance(children)) => children.iter_mut(),
                        _ => Default::default(),
                    };
                    c.children_mut().iter_mut().for_each(|c| walk(g, c, free.next(), known));
                }
                _ => {}
            }
        }
        walk(&self.t, &mut self.root, self.trust.as_deref_mut().map(|t| &mut t.alt), &mut known);
    }

    /// Whether suit twins have one code in every 16-bit row of a flop or turn decision, as [`Game::tie_suit_twins`] leaves them: what a
    /// GPU solve of a reduced tree must give back. An error names the first decision where they part.
    #[cfg_attr(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")), allow(dead_code))]
    pub(crate) fn check_twin_codes(&self) -> Result<(), String> {
        fn apart<T: PartialEq>(row: &[T], n: usize, orbits: &[Vec<u32>]) -> bool {
            row.chunks_exact(n).any(|row| orbits.iter().any(|o| o.iter().any(|&h| row[h as usize] != row[o[0] as usize])))
        }
        fn walk(g: &super::Tables, n: &Node, known: &mut Orbits) -> Result<(), String> {
            match n {
                Node::Action(a) => {
                    let orbits = known.at(a.player, &a.board);
                    if orbits.is_empty() && (a.board.len() == 5 || !live_pairs(&a.board[g.root_cards..], &g.sym).contains(&true)) {
                        return Ok(());
                    }
                    let hands = g.hands[a.player].len();
                    if a.packed.as_deref().is_some_and(|pk| apart(&pk.regrets, hands, orbits) || apart(&pk.strat, hands, orbits)) {
                        let on: String = a.board.iter().map(|&c| crate::cards::card_str(c)).collect();
                        return Err(format!("suit twins came back with different 16-bit codes at a decision on {on}"));
                    }
                    a.children.iter().try_for_each(|c| walk(g, c, known))
                }
                Node::Chance(c) if c.board.len() == 3 => c.built_children().iter().try_for_each(|c| walk(g, c, known)),
                _ => Ok(()),
            }
        }
        match self.orbits() {
            Some(mut known) if self.is_compressed() => walk(&self.t, &self.root, &mut known),
            _ => Ok(()),
        }
    }

    /// Whether left-out cards are read through suit twins. Every such tree is tied, whatever its storage and weights: any of
    /// them can give twins values a rounding error apart, and the solve amplifies it. Often: a storage that rounds regrets by
    /// hand index (compact's 8-bit river rows; 16 bits with `THETA_STOCHASTIC_ROUNDING=1`) and separable bunching (its sweep
    /// adds products of f64 weights in the order of the hands and cards). A little: 16-bit storage, whose strategy sums are rounded at random (Ks7s2h, 40
    /// iterations: weights up to 1.6e-4 apart; the regrets stay equal, so nothing amplifies it). Rarely: f32 without bunching and with marginal
    /// weights (2 of 175 and 1 of 80 random turns), but with very narrow ranges more often (10 of 70 turns with AA,AKs and
    /// AA,AKs,AQs) and then badly: AsTs6d3d, AA,AKs,AQs on both sides, 5 pots deep, plain DCFR, 2,000 iterations: 0.12 % of the
    /// pot reported, 3.1 % true; with AA,AKs, 10 pots deep, the last iterate: 2.3 % and 26.7 %. Where twins are equal their mean is
    /// the same number, so the tie changes no bit there.
    fn reads_through_twins(&self) -> bool {
        (self.reduced || self.t.fast_iso) && self.t.sym.contains(&true)
    }

    /// `attachments_symmetric`, or the full tree.
    pub(crate) fn expand_if_asymmetric(&mut self) {
        if !self.attachments_symmetric() {
            self.expand_isomorphic();
        }
    }
}

impl Game {
    /// The game, or `check_deal`'s error.
    pub(super) fn checked(self) -> Result<Game, String> {
        self.check_deal().map(|()| self)
    }

    /// An error when every pair of hands shares a card: no deal exists and every value is 0 / 0 (as the multiway build
    /// refuses). `new` does not call it: theta-pio builds such trees as PioSOLVER does and answers "undefined".
    /// Stops at the first pair that can be dealt, so only ranges of a few combos are walked at length.
    pub fn check_deal(&self) -> Result<(), String> {
        let [x, y] = &self.t.hands;
        if x.iter().any(|&(a, b)| y.iter().any(|&(c, d)| a != c && a != d && b != c && b != d)) {
            return Ok(());
        }
        Err("no deal: the two ranges share all their cards (no hands for both players at once)".into())
    }
}

/// Whether a reduced tree holds dead-card rivers (`tree::IDENTITY_PAIR` mirrors; `Builder::dead_rivers`).
pub(super) fn has_dead_rivers(n: &Node) -> bool {
    match n {
        Node::Action(a) => a.children.iter().any(has_dead_rivers),
        Node::Chance(c) => c.mirrors.iter().any(|m| m.pair == crate::tree::IDENTITY_PAIR) || c.built_children().iter().any(has_dead_rivers),
        _ => false,
    }
}

// The kernels' tables of suit twins (`subtree_plan` gives them on), here because the CPU's tests read them in every build.

/// The suit swaps a node on `board` keeps (`tree::live_pairs`, the tree builder's own rule) as a 6-bit mask: the
/// symmetries a reduced tree's values must keep there. None on a river: no card is dealt below it, so nothing is read through its
/// twins (as [`Orbits::at`]).
#[cfg(any(test, feature = "gpu", feature = "gpu-cubecl"))]
pub fn board_sym_mask(board: &[crate::cards::Card], g: &crate::solver::Tables) -> u32 {
    if board.len() == 5 {
        return 0;
    }
    let live = crate::tree::live_pairs(&board[g.root_cards..], &g.sym);
    (0..6).filter(|&k| live[k]).map(|k| 1 << k).sum()
}

/// Each player's orbit representative (the smallest hand index) of every hand under the group the swaps of each mask
/// generate: `orb[(q * 64 + mask) * maxh + h]` (`h` itself past the player's hands, and under swaps whose range is not
/// symmetric).
///
/// Why (2026-12-20): a reduced tree reads a left-out card's subtree through its twin with the hands' suits swapped,
/// which is exact only while the strategies stay symmetric under the swap. The CPU keeps them so (its f64 sums give
/// twin hands the same f32 values); the GPU's f32 sums in other orders did not: on KsKd5h's last iterate the root's
/// twin regrets drifted 50 % apart by iteration 600 and exploitability ended 5x the CPU's
/// (`gpu::tests::li_reduced_symmetry`, ignored). The GPU kernels therefore give every hand its orbit
/// representative's value where the strategy is formed (a decision's children's values for the traverser).
#[cfg(any(test, feature = "gpu", feature = "gpu-cubecl"))]
pub fn orbit_table(game: &Game, maxh: usize) -> Vec<u32> {
    let mut orb = vec![0u32; 2 * 64 * maxh];
    for q in 0..2 {
        let n = game.t.hands[q].len();
        for mask in 0..64usize {
            let row = &mut orb[(q * 64 + mask) * maxh..(q * 64 + mask + 1) * maxh];
            for (h, x) in row.iter_mut().enumerate() {
                *x = h as u32;
            }
            // The smallest index reachable by the swaps, to a fixed point (at most 6 elements per orbit).
            loop {
                let mut changed = false;
                for k in 0..6 {
                    if mask & 1 << k == 0 {
                        continue;
                    }
                    let Some(pm) = game.t.suit_perm[q].get(k).and_then(|x| x.as_ref()) else { continue };
                    for h in 0..n {
                        let (a, b) = (row[h], row[pm[h] as usize]);
                        let m = a.min(b);
                        if row[h] != m || row[pm[h] as usize] != m {
                            row[h] = m;
                            row[pm[h] as usize] = m;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
        }
    }
    orb
}
