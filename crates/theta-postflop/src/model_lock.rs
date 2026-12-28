//! Play as model: lock every decision of one player at once (theta-api's player models,
//! `postflop_play_as_model`). After GTOpen's "Play as model" (github.com/MatthewPDingle/GTOpen,
//! Apache-2.0; docs/using_gtopen.md), reimplemented here.
//!
//! A walk over the built tree hands each decision of the player, with its line, its actions,
//! its average strategy and the player's reach, to a function that returns the rows to lock (or
//! `None` to leave the decision free). The locks are the same as `lock_strategy`'s (whole node,
//! the strategy sum set to the locked rows). On a suit-isomorphic tree each built decision stands
//! for its suit twins too; the rows are derived from the decision's own strategy and reach, which
//! are suit-symmetric where the tree is, so the reduced tree stays exact without expanding it.

use super::{fast, Game, Tables};
use crate::twins::Class as Twins;
use crate::tree::{child_id, live_pairs, ActionNode, Node, NodeLock};
use rayon::prelude::*;

/// What the function sees of one decision.
pub struct ModelNode<'a> {
    /// The decision's path (`r:0:...`).
    pub path: &'a str,
    pub player: usize,
    /// The child tokens (`f`, `c`, `b<to>`), as in paths.
    pub tokens: &'a [String],
    /// The pot before this street and each player's chips in on this street (as `postflop_node`).
    pub pot: f64,
    pub invested: [f64; 2],
    /// Cards on the board at the decision (3 flop, 4 turn, 5 river).
    pub board_len: usize,
    pub board: &'a [u8],
    /// The other player's reach (his hands' order), for what his range can hold here.
    pub other: &'a [f32],
    /// What each action is worth to each hand here ([`Worth`]): asked only where a fit needs it, as it walks the tree below.
    pub worth: &'a dyn Fn() -> Worth,
    /// The actions before it in the tree: (player, token, board length when taken).
    pub line: &'a [(usize, String, usize)],
    /// The share of the runouts the deals before it stand for (1 before any deal; a card built for its suit twins counts for
    /// them too).
    pub runouts: f64,
}

/// What the actions of a decision are worth to the player's hands, combo by combo: against the other player's range without the two
/// cards held (and with the bunching weights), both playing on as solved. A hand that never takes an action has no play of its own after
/// it: there its best one counts (as `postflop_exploit`'s values).
pub struct Worth {
    /// actions x hands (action-major), in the solver's units per hand dealt, up to one constant; NaN for a hand that meets nobody.
    pub ev: Vec<f64>,
    /// Each hand's first suit twin here (itself: none). Twins have the same `ev`, whether or not the tree is reduced.
    pub twin: Vec<u32>,
}

/// The model's answer at one decision: the rows to lock (`actions x hands`, action-major; `None` leaves it free)
/// and a note the caller tallies afterwards (counters, evidence), so the function itself keeps no state and runs on
/// many decisions at once.
pub type ModelFit<T> = (Option<Vec<f32>>, T);

/// The model function `lock_player_with` calls on each decision: (decision, average strategy, the player's reach).
pub type ModelFn<'f, T> = dyn Fn(&ModelNode, &[f32], &[f32]) -> ModelFit<T> + Sync + 'f;

/// What `lock_player_with` did: the paths locked and the note of every decision the function saw, both in the
/// walk's order (depth first, children in tree order), whatever the threads.
pub struct ModelLocks<T> {
    pub locked: Vec<String>,
    pub notes: Vec<T>,
}

impl Game {
    /// Locks every decision of `player` the function returns rows for (`actions x hands`,
    /// action-major, normalised here) and that `skip` does not exclude (e.g. the user's own
    /// locks). Returns the paths locked and the function's notes, in walk order.
    ///
    /// The subtrees under each deal are walked in parallel (rayon); each decision's rows depend only on that
    /// decision's strategy and the reach the locks above it leave, so the locks, the paths and the notes are the
    /// same bits as one thread's walk (`serial_and_parallel_lock_the_same_bits`). On an error (rows of the wrong
    /// length) the first error in walk order is returned; the decisions locked before it stay locked, and other
    /// subtrees walked at the same time may be locked too.
    pub fn lock_player_with<T: Send>(&mut self, player: usize, skip: &(dyn Fn(&str) -> bool + Sync), f: &ModelFn<'_, T>) -> Result<ModelLocks<T>, String> {
        self.lock_player_walk(player, skip, f, true)
    }

    fn lock_player_walk<T: Send>(&mut self, player: usize, skip: &(dyn Fn(&str) -> bool + Sync), f: &ModelFn<'_, T>, parallel: bool) -> Result<ModelLocks<T>, String> {
        if self.is_compressed() {
            return Err(theta_runtime::fault::said::storage_lock().text("storage 16bit cannot be nodelocked: solve the spot again with storage \"f32\" (raise memory_mb if it does not fit), else \"compact_avg\", which takes less memory than 16bit and keeps the average strategy the model is fitted to"));
        }
        if self.t.fast_iso {
            self.sync_isomorphic();
        }
        // Locks are kept on the nodes: shared river subtrees (compact storage) are built for good first.
        self.unshare_rivers();
        // A decision of the reduced tree stands for its suit twins, whose paths the walk never names: a `skip` that
        // leaves out one twin and not another (the user's nodelock on the 5h turn, not the 5d) needs the full tree.
        // A dead-card river stands for other cards (`Builder::dead_rivers`), whose boards a model may read: each river
        // built (`unmerge_dead_rivers`; the suit twins are handled below).
        self.unmerge_dead_rivers();
        if self.reduced {
            let perms = suit_perms(&self.t.sym);
            if !perms.is_empty() && skip_splits_twins(&self.root, player, &mut vec![("r:0".to_string(), None)], &perms, skip) {
                self.expand_isomorphic();
            }
        }
        let hands = self.t.hands[player].clone();
        let weights = self.t.weights[player].clone();
        let other = self.t.weights[1 - player].clone();
        // Rows rounded to 8 bits give suit twins different noise: the model is fitted to their mean, so the locks treat
        // twins alike and the tree stays reduced (`expand_if_asymmetric` below). f32 rows are alike by themselves.
        let mut out = ModelLocks { locked: Vec::new(), notes: Vec::new() };
        // Asked of the tree, so before it is out: without the twins tied a rounded storage's nodelocks need the full tree, twice the memory.
        let tie = self.reduced && self.is_compact();
        // (The walk changes the tree and reads the rest of the game, its payoffs and bunching weights.)
        let mut root = std::mem::replace(&mut self.root, Node::Fold { folder: 0, pot: 0.0, invested: [0.0; 2] });
        let w = Walk { game: self, player, hands: &hands, skip, f, parallel, tie };
        let walked = w.walk(&mut root, [&weights, &other], 1.0, "r:0".to_string(), &mut Vec::new(), &mut out);
        self.root = root;
        walked?;
        if !out.locked.is_empty() {
            self.t.fast_iso = false;
            self.expand_if_asymmetric();
            if self.iteration > 0 {
                self.restart_pending = true;
            }
        }
        Ok(out)
    }

    /// Removes the locks of `player`'s decisions, except where `keep` says so. Returns how many.
    pub fn unlock_player(&mut self, player: usize, keep: &dyn Fn(&str) -> bool) -> usize {
        fn go(n: &mut Node, player: usize, path: String, keep: &dyn Fn(&str) -> bool, count: &mut usize) {
            match n {
                Node::Action(a) => {
                    if a.player == player && a.strategy_lock().is_some() && !keep(&path) {
                        a.set_strategy_lock(None);
                        *count += 1;
                    }
                    let inv = a.invested;
                    for c in a.children.iter_mut() {
                        let p = format!("{path}:{}", child_id(inv, c));
                        go(c, player, p, keep, count);
                    }
                }
                // Shared river subtrees (compact storage) are never locked (a lock unshares its deal).
                Node::Chance(c) => {
                    for (card, child) in c.cards.clone().into_iter().zip(c.built_children_mut().iter_mut()) {
                        go(child, player, format!("{path}:{}", crate::cards::card_str(card)), keep, count);
                    }
                }
                _ => {}
            }
        }
        let mut count = 0;
        go(&mut self.root, player, "r:0".to_string(), keep, &mut count);
        if count > 0 && self.iteration > 0 {
            self.restart_pending = true;
        }
        count
    }
}

/// One `lock_player_with` walk: what stays the same at every node.
struct Walk<'a, 'f, T> {
    /// The game without its tree (`root` is out while it is walked).
    game: &'a Game,
    player: usize,
    hands: &'a [(u8, u8)],
    skip: &'a (dyn Fn(&str) -> bool + Sync),
    f: &'a ModelFn<'f, T>,
    /// Deals' subtrees on rayon's threads (false: one thread, the reference the tests compare with).
    parallel: bool,
    /// Suit twins get the mean of their rows (a reduced tree in a storage that rounds).
    tie: bool,
}

impl<T: Send> Walk<'_, '_, T> {
    /// [`Worth`] at the decision `a` of the player: a walk of the tree below it, which has none of the walk's locks yet (it locks from
    /// the top).
    fn worth(&self, a: &ActionNode, avg: &[f32], reach: &[f32], other: &[f32]) -> Worth {
        let (g, p) = (self.game, self.player);
        let nh = reach.len();
        let mut other = other.to_vec();
        for &c in a.board.iter() {
            g.t.card_hands[1 - p][c as usize].iter().for_each(|&h| other[h as usize] = 0.0);
        }
        let m = g.match_weights(p, &other, &a.board);
        let mut ev = vec![f64::NAN; a.children.len() * nh];
        let mut row = vec![0f32; nh];
        for (i, child) in a.children.iter().enumerate() {
            let out = &mut ev[i * nh..(i + 1) * nh];
            fast::br_walk(&g.t, child, p, &other, g.pay_at(&a.board), g.measure(true), &mut row);
            out.iter_mut().zip(row.iter().zip(&m)).for_each(|(o, (&x, &d))| *o = if d > 0.0 { x as f64 / d } else { f64::NAN });
            let never = |h: usize| avg[i * nh + h] <= 0.0 && reach[h] > 0.0;
            if matches!(child, Node::Action(_) | Node::Chance(_)) && (0..nh).any(never) {
                fast::br_walk(&g.t, child, p, &other, g.pay_at(&a.board), g.measure(false), &mut row);
                (0..nh).filter(|&h| never(h) && m[h] > 0.0).for_each(|h| out[h] = row[h] as f64 / m[h]);
            }
        }
        // Twins to the bit: rows of twins differ in their last digits, which would set one before the other.
        let class = twin_class(&g.t, p, &a.board);
        for row in ev.chunks_exact_mut(nh) {
            for t in &class.groups {
                let mean = t.iter().map(|&h| row[h as usize]).sum::<f64>() / t.len() as f64;
                t.iter().for_each(|&h| row[h as usize] = mean);
            }
        }
        Worth { ev, twin: class.first_twins(nh) }
    }

    /// Walks `n` (at `path`, after `line`) with the player's reach and the other's, `both`, on a share `runouts` of the runouts, appending to `out`
    /// in walk order.
    fn walk(&self, n: &mut Node, both: [&[f32]; 2], runouts: f64, path: String, line: &mut Vec<(usize, String, usize)>, out: &mut ModelLocks<T>) -> Result<(), String> {
        let player = self.player;
        let [reach, other] = both;
        match n {
            Node::Action(a) => {
                let nh = if a.player == player { reach.len() } else { other.len() };
                let n_act = a.actions.len();
                let tokens: Vec<String> = a.children.iter().map(|c| child_id(a.invested, c)).collect();
                // The other player's too: which hands he still has says what can beat the player's.
                let mut avg = vec![0f32; n_act * nh];
                {
                    if !a.strat_sum.is_empty() || a.packed.is_some() || !a.regrets.is_empty() {
                        fast::average_of(a, nh, &mut avg);
                    } else {
                        avg.iter_mut().for_each(|x| *x = 1.0 / n_act as f32);
                    }
                    if self.tie {
                        let t = &self.game.t;
                        // (Rivers too, where a swap still holds.)
                        t.twins().class(a.player, &live_pairs(&a.board[t.root_cards..], &t.sym)).tie_mean(&mut avg);
                    }
                }
                if a.player == player && n_act >= 2 && !(self.skip)(&path) {
                    // The player's reach, without hands the board blocks.
                    let hands = self.hands;
                    let r: Vec<f32> = (0..nh).map(|h| if a.board.contains(&hands[h].0) || a.board.contains(&hands[h].1) { 0.0 } else { reach[h] }).collect();
                    let node = ModelNode { path: &path, player, tokens: &tokens, pot: a.pot, invested: a.invested, board_len: a.board.len(), board: &a.board, other, worth: &|| self.worth(a, &avg, &r, other), line, runouts };
                    let (rows, note) = (self.f)(&node, &avg, &r);
                    out.notes.push(note);
                    if let Some(mut st) = rows {
                        if st.len() != n_act * nh {
                            return Err(format!("{path}: {} values for {n_act} actions x {nh} hands", st.len()));
                        }
                        for h in 0..nh {
                            let sum: f32 = (0..n_act).map(|i| st[i * nh + h].max(0.0)).sum();
                            for i in 0..n_act {
                                st[i * nh + h] = if sum > 0.0 && sum.is_finite() { st[i * nh + h].max(0.0) / sum } else if i == 0 { 1.0 } else { 0.0 };
                            }
                        }
                        if a.packed.is_none() && a.strat_sum.len() == st.len() {
                            a.strat_sum.copy_from_slice(&st);
                        }
                        a.set_strategy_lock(Some(NodeLock { strategy: st, mask: vec![true; nh] }));
                        out.locked.push(path.clone());
                    }
                }
                // The strategy that leads on: the lock where there is one.
                let play: Vec<f32> = match a.strategy_lock() {
                    Some(l) if a.player == player => l.strategy.clone(),
                    _ => avg,
                };
                let board_len = a.board.len();
                let actor = a.player;
                let mut next = Vec::new();
                for (i, c) in a.children.iter_mut().enumerate() {
                    let from = if actor == player { reach } else { other };
                    next.clear();
                    next.extend((0..nh).map(|h| from[h] * play[i * nh + h]));
                    let down = if actor == player { [&next[..], other] } else { [reach, &next[..]] };
                    line.push((actor, tokens[i].clone(), board_len));
                    let r = self.walk(c, down, runouts, format!("{path}:{}", tokens[i]), line, out);
                    line.pop();
                    r?;
                }
            }
            Node::Chance(c) => {
                let cards = c.cards.clone();
                // Each built card's share of the cards that can come, with the suit twins it stands for.
                let mut share = vec![1.0f64; cards.len()];
                c.mirrors.iter().for_each(|m| share[m.rep] += 1.0);
                let all = (cards.len() + c.mirrors.len()) as f64;
                share.iter_mut().for_each(|x| *x *= runouts / all);
                let children = c.children_mut();
                if self.parallel {
                    // Each deal's subtree on its own: its notes and paths, joined in card order afterwards.
                    let parts: Vec<Result<ModelLocks<T>, String>> = children
                        .par_iter_mut()
                        .zip(cards.par_iter().zip(&share))
                        .map(|(child, (&card, &runouts))| {
                            let mut part = ModelLocks { locked: Vec::new(), notes: Vec::new() };
                            self.walk(child, both, runouts, format!("{path}:{}", crate::cards::card_str(card)), &mut line.clone(), &mut part).map(|()| part)
                        })
                        .collect();
                    for part in parts {
                        let part = part?;
                        out.locked.extend(part.locked);
                        out.notes.extend(part.notes);
                    }
                } else {
                    for ((&card, &runouts), child) in cards.iter().zip(&share).zip(children.iter_mut()) {
                        self.walk(child, both, runouts, format!("{path}:{}", crate::cards::card_str(card)), line, out)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// The suit twins among `player`'s hands on `board`.
fn twin_class<'t>(t: &'t Tables, player: usize, board: &[u8]) -> &'t Twins {
    t.twins().class(player, &live_pairs(&board[t.root_cards..], &t.sym))
}

/// Every suit permutation but the identity made of the swaps in `sym` (`tree::SUIT_PAIRS`): the twins of a path.
fn suit_perms(sym: &[bool; 6]) -> Vec<[u8; 4]> {
    let mut all = vec![[0u8, 1, 2, 3]];
    let mut i = 0;
    while i < all.len() {
        for (k, &(a, b)) in crate::tree::SUIT_PAIRS.iter().enumerate() {
            if sym[k] {
                let mut q = all[i];
                q.swap(a as usize, b as usize);
                if !all.contains(&q) {
                    all.push(q);
                }
            }
        }
        i += 1;
    }
    all.split_off(1)
}

/// Whether `skip` tells apart two suit twins (`perms`) of a decision of `player`. `parts` is the path so far, each
/// part with its card when it is a deal.
fn skip_splits_twins(n: &Node, player: usize, parts: &mut Vec<(String, Option<u8>)>, perms: &[[u8; 4]], skip: &(dyn Fn(&str) -> bool + Sync)) -> bool {
    let join = |perm: Option<&[u8; 4]>, parts: &[(String, Option<u8>)]| {
        let mut s = String::new();
        for (i, (text, card)) in parts.iter().enumerate() {
            if i > 0 {
                s.push(':');
            }
            match (perm, card) {
                (Some(q), Some(c)) => s.push_str(&crate::cards::card_str((c & !3) | q[(c & 3) as usize])),
                _ => s.push_str(text),
            }
        }
        s
    };
    match n {
        Node::Action(a) => {
            if a.player == player && a.actions.len() >= 2 && parts.iter().any(|p| p.1.is_some()) {
                let here = skip(&join(None, parts));
                if perms.iter().any(|q| skip(&join(Some(q), parts)) != here) {
                    return true;
                }
            }
            a.children.iter().any(|c| {
                parts.push((child_id(a.invested, c), None));
                let split = skip_splits_twins(c, player, parts, perms, skip);
                parts.pop();
                split
            })
        }
        Node::Chance(c) => c.cards.iter().zip(c.built_children().iter()).any(|(&card, child)| {
            parts.push((crate::cards::card_str(card), Some(card)));
            let split = skip_splits_twins(child, player, parts, perms, skip);
            parts.pop();
            split
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelFit, ModelNode};
    use crate::cards::parse_board;
    use crate::tree::{child_id, Node};
    use crate::range::Range;
    use crate::tree::TreeConfig;
    use crate::Game;

    fn game(board: &str, iso: bool) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 20.0, eff_stack: 40.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
            }
        }
        let oop = Range::parse("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s").unwrap();
        let ip = Range::parse("AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s").unwrap();
        if iso {
            Game::with_options(cfg, [&oop, &ip], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap()
        } else {
            Game::new(cfg, [&oop, &ip]).unwrap()
        }
    }

    /// A model on every decision of IP: from his solved strategy, a third of every bet, raise and call moved to
    /// the first action (check or fold).
    fn lock_model(g: &mut Game) {
        let locked = g
            .lock_player_with(1, &|_| false, &|n, avg, _| {
                let k = n.tokens.len();
                let nh = avg.len() / k;
                let mut st = avg.to_vec();
                for h in 0..nh {
                    for i in 1..k {
                        let x = st[i * nh + h] / 3.0;
                        st[i * nh + h] -= x;
                        st[h] += x;
                    }
                }
                (Some(st), ())
            })
            .unwrap()
            .locked;
        assert!(!locked.is_empty());
        assert!(g.fully_locked(1) && !g.fully_locked(0));
    }

    /// A model on a compact solve (with and without strategy sums) of a suit-isomorphic tree keeps the reduced tree. The
    /// 8-bit rows' rounding gives suit twins different noise, so the rows fitted to them did not treat twins alike and the
    /// tree was built again in full, both trees at once: memory no plan counted, and every later iteration on 2-3x the tree.
    /// The model's numbers hold, and the answer is the game's: its exploitability is the full tree's.
    #[test]
    fn a_model_on_a_compact_solve_keeps_the_reduced_tree() {
        use crate::kernel::{CfrVariant, KernelOptions};
        for (board, sums) in [("Ks9s5d2s", true), ("Ks9s5d2s", false), ("Qh8h3h", true)] {
            let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, || game(board, true));
            if sums {
                g.enable_compact_sums().unwrap();
            }
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: !sums });
            for _ in 0..12 {
                g.iterate();
            }
            assert!(g.is_isomorphic(), "{board}: nothing to test");
            g.lock_player_with(1, &|_| false, &|_, avg, _| (Some(avg.to_vec()), ())).unwrap();
            assert!(g.is_isomorphic(), "{board}, sums {sums}: expanded");
            assert!(g.attachments_symmetric() && g.fully_locked(1));
            g.install_best_response(0).unwrap();
            let reduced = (g.exploitability_fast().0, g.ev_fast());
            g.expand_isomorphic();
            let full = (g.exploitability_fast().0, g.ev_fast());
            let pot = g.cfg.pot;
            assert!((reduced.0 - full.0).abs() < 1e-3 * pot && (reduced.1[0] - full.1[0]).abs() < 1e-3 * pot, "{board}: {reduced:?} and {full:?}");
        }
    }

    /// One lock: (path, strategy bits, mask, strategy sums' bits).
    type LockBits = (String, Vec<u32>, Vec<bool>, Vec<u32>);

    /// Every lock of the tree in walk order: (path, strategy bits, mask), and the strategy sums' bits.
    fn locks_of(g: &Game) -> Vec<LockBits> {
        fn go(n: &Node, path: String, out: &mut Vec<LockBits>) {
            match n {
                Node::Action(a) => {
                    if let Some(l) = a.strategy_lock() {
                        out.push((path.clone(), l.strategy.iter().map(|x| x.to_bits()).collect(), l.mask.clone(), a.strat_sum.iter().map(|x| x.to_bits()).collect()));
                    }
                    for c in &a.children {
                        go(c, format!("{path}:{}", child_id(a.invested, c)), out);
                    }
                }
                Node::Chance(c) => {
                    for (&card, child) in c.cards.iter().zip(c.built_children()) {
                        go(child, format!("{path}:{}", crate::cards::card_str(card)), out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        go(&g.root, "r:0".into(), &mut out);
        out
    }

    /// The parallel walk locks the same bits as one thread's walk, with the same paths and notes in the same
    /// order: on a flop (deals on two streets), a reduced turn, and with a model that leaves some decisions free
    /// and a `skip`. The model reads the reach and the line, which the locks above a decision change.
    #[test]
    fn serial_and_parallel_lock_the_same_bits() {
        for (board, iso, iters) in [("Ks9d5c", false, 6), ("Ks9s5d2h", true, 20), ("Qh8h3c", true, 4)] {
            let model = |n: &ModelNode, avg: &[f32], reach: &[f32]| -> ModelFit<(String, usize)> {
                let k = n.tokens.len();
                let nh = avg.len() / k;
                if n.line.len() % 3 == 2 {
                    return (None, (n.path.to_string(), 0));
                }
                let total: f32 = reach.iter().sum();
                let mut st = avg.to_vec();
                for h in 0..nh {
                    let w = reach[h] / total.max(1e-9);
                    for i in 1..k {
                        let x = st[i * nh + h] * (0.2 + w).min(1.0);
                        st[i * nh + h] -= x;
                        st[h] += x;
                    }
                }
                (Some(st), (n.path.to_string(), n.line.len()))
            };
            let skip = |p: &str| p.ends_with(":c:c");
            let run = |parallel: bool| {
                let mut g = game(board, iso);
                for _ in 0..iters {
                    g.iterate();
                }
                let out = g.lock_player_walk(0, &skip, &model, parallel).unwrap();
                (out.locked, out.notes, locks_of(&g))
            };
            let (serial, parallel) = (run(false), run(true));
            assert!(serial.0.len() > 100, "{board}: only {} decisions locked", serial.0.len());
            assert!(serial.1.iter().any(|n| n.1 == 0), "{board}: the model left nothing free");
            assert_eq!(serial.0, parallel.0, "{board}: paths");
            assert_eq!(serial.1, parallel.1, "{board}: notes");
            assert!(serial.2 == parallel.2, "{board}: lock bits differ");
        }
    }

    /// The runouts a decision stands for add up to all of them, on a reduced tree as on a full one.
    #[test]
    fn the_runouts_add_up() {
        for iso in [false, true] {
            let mut g = game("Ks9s5d", iso);
            // IP's first decision after two checks, on every river of every turn: one line, all runouts.
            let seen = |n: &ModelNode, _: &[f32], _: &[f32]| (None, if n.line.iter().map(|x| x.1.as_str()).eq(["c"; 5]) { n.runouts } else { 0.0 });
            let sum: f64 = g.lock_player_with(1, &|_| false, &seen).unwrap().notes.iter().sum();
            assert!((sum - 1.0).abs() < 1e-9, "iso {iso}: {sum}");
        }
    }

    /// One decision: (player, regrets, strategy sums, lock).
    type Row = (usize, Vec<f32>, Vec<f32>, Option<Vec<f32>>);

    /// Every decision's (player, regrets, strategy sums, lock), in walk order.
    fn rows_of(g: &Game) -> Vec<Row> {
        fn go(n: &Node, out: &mut Vec<Row>) {
            match n {
                Node::Action(a) => {
                    out.push((a.player, a.regrets.to_vec(), a.strat_sum.to_vec(), a.strategy_lock().map(|l| l.strategy.clone())));
                    a.children.iter().for_each(|c| go(c, out));
                }
                Node::Chance(c) => c.built_children().iter().for_each(|c| go(c, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        go(&g.root, &mut out);
        out
    }

    /// GTOpen's cold-hero restart against a model that leaves the decisions facing a raise free: the hero's regrets
    /// are all 0, the villain's as they were, every strategy sum 0 except the locked rows, the clock at 0. Solved
    /// again to 0.5 % of the pot it needs fewer iterations than going on from every regret (the restart before), and
    /// its hero EV is nearer a long solve's.
    #[test]
    fn cold_hero_restart_forgets_only_the_hero() {
        let partial = |n: &ModelNode, avg: &[f32], _: &[f32]| -> ModelFit<()> {
            if n.line.iter().filter(|x| x.2 == n.board_len && x.1.starts_with('b')).count() >= 2 {
                return (None, ());
            }
            let (k, nh) = (n.tokens.len(), avg.len() / n.tokens.len());
            let mut st = avg.to_vec();
            for h in 0..nh {
                for i in 1..k {
                    let x = st[i * nh + h] / 3.0;
                    st[i * nh + h] -= x;
                    st[h] += x;
                }
            }
            (Some(st), ())
        };
        let prepared = || {
            let mut g = game("Ks9d5c2h2d", false);
            for _ in 0..200 {
                g.iterate();
            }
            g.lock_player_with(1, &|_| false, &partial).unwrap();
            assert!(!g.fully_locked(1));
            g
        };
        let mut cold = prepared();
        let before = rows_of(&cold);
        cold.restart_cold_hero(0).unwrap();
        assert_eq!(cold.iteration, 0);
        for ((p, r0, _, _), (q, r, ss, lock)) in before.iter().zip(rows_of(&cold)) {
            assert_eq!(*p, q);
            if q == 0 {
                assert!(r.iter().all(|&x| x == 0.0), "a hero regret kept");
            } else {
                assert!(r0.iter().zip(&r).all(|(a, b)| a.to_bits() == b.to_bits()), "a villain regret changed");
            }
            match lock {
                Some(l) => assert!(ss.iter().zip(&l).all(|(a, b)| a.to_bits() == b.to_bits()), "a locked row lost"),
                None => assert!(ss.iter().all(|&x| x == 0.0), "a strategy sum kept"),
            }
        }
        let target = 0.005 * cold.cfg.pot;
        let solve = |g: &mut Game| {
            let mut it = 0;
            while g.exploitability_fast().0 > target && it < 3000 {
                for _ in 0..10 {
                    g.iterate();
                }
                it += 10;
            }
            (it, g.ev_fast()[0])
        };
        let mut long = prepared();
        long.restart_cold_hero(0).unwrap();
        for _ in 0..3000 {
            long.iterate();
        }
        let truth = long.ev_fast()[0];
        let (cold_it, cold_ev) = solve(&mut cold);
        let (warm_it, warm_ev) = solve(&mut prepared());
        eprintln!("iterations cold {cold_it} warm {warm_it}; hero EV cold {cold_ev} warm {warm_ev} long {truth}");
        assert!(cold_it <= warm_it, "cold {cold_it} vs warm {warm_it} iterations");
        assert!((cold_ev - truth).abs() <= (warm_ev - truth).abs() + 1e-3 * cold.cfg.pot, "cold EV {cold_ev}, warm {warm_ev}, long {truth}");
    }

    /// Rows of the wrong length: the first such decision in walk order is the error, on many threads too.
    #[test]
    fn wrong_rows_are_refused_in_walk_order() {
        let mut g = game("Ks9d5c2h", false);
        let bad = |n: &ModelNode, avg: &[f32], _: &[f32]| -> ModelFit<()> { (Some(if n.board_len == 5 { vec![0.5; avg.len() + 1] } else { avg.to_vec() }), ()) };
        let serial = game("Ks9d5c2h", false).lock_player_walk(0, &|_| false, &bad, false).err().unwrap();
        assert_eq!(g.lock_player_with(0, &|_| false, &bad).err().unwrap(), serial);
        assert!(serial.contains("values for"), "{serial}");
    }

    /// Against a model on every decision of the villain, the hero's best response written in one walk
    /// (`install_best_response`) has the best-response value as its EV, which iterating from the equilibrium only
    /// approaches; more iterations keep it there. On a river, and on a reduced (suit-isomorphic) turn.
    #[test]
    fn exact_best_response_against_a_full_model() {
        for (board, iso, iters) in [("Ks9d5c2h2d", false, 200), ("Ks9s5d2h", true, 60)] {
            let (mut exact, mut iterated) = (game(board, iso), game(board, iso));
            for g in [&mut exact, &mut iterated] {
                for _ in 0..iters {
                    g.iterate();
                }
                lock_model(g);
            }
            // The villain has nothing to gain; the hero's best-response value is the same in both games.
            let br = iterated.exploitability_fast().1[0];
            assert!(exact.install_best_response(1).is_err(), "OOP is not locked");
            exact.install_best_response(0).unwrap();
            let gap = |g: &Game| g.exploitability_fast().1[0] - g.ev_fast()[0];
            assert!((exact.exploitability_fast().1[0] - br).abs() < 1e-3, "{board}: BR value moved");
            assert!(gap(&exact).abs() < 1e-3, "{board}: exact gap {}", gap(&exact));
            assert!(exact.exploitability_per_player()[1].abs() < 1e-3, "{board}: the villain gains");
            for _ in 0..50 {
                iterated.iterate();
            }
            assert!(gap(&iterated) > gap(&exact) + 1e-3, "{board}: iterating 50 times reached the exact answer ({} vs {})", gap(&iterated), gap(&exact));
            for _ in 0..20 {
                exact.iterate();
            }
            assert!(gap(&exact).abs() < 1e-3, "{board}: iterating on left the best response: gap {}", gap(&exact));
        }
    }
}
