//! Every decision of one player, visited in one walk of the solved tree, and locked where the visitor says so.
//!
//! This is how a feature on top of the solver gets at a solved game (docs/reference/solver-and-features.md): it gives
//! [`Game::lock_decisions`] a function, the walk calls it on each decision of the player with what is known there
//! ([`SolvedDecision`]: the line, the board, both players' reach, the average strategy, what each action is worth), and
//! the function answers with the strategy to lock, or `None` to leave the decision free. What the strategy is for (a
//! player who folds too much, a study of one line) is the feature's business; nothing here knows it.
//! [`Game::unlock_decisions`] takes the locks off; what they cost in memory: `estimate::decision_lock_bytes`.
//!
//! The locks are the same as `lock_strategy`'s (whole node, the strategy sum set to the locked rows). On a
//! suit-isomorphic tree each built decision stands for its suit twins too; the rows are derived from the decision's own
//! strategy and reach, which are suit-symmetric where the tree is, so the reduced tree stays exact without expanding it.
//!
//! The idea of a strategy put on every decision of a player at once is GTOpen's "Play as model"
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0; docs/using_gtopen.md), reimplemented here.

use super::{fast, Game, Tables};
use crate::lock_error::LockError;
use crate::tree::{child_id, live_pairs, ActionNode, ChanceNode, Node, NodeLock};
use crate::twins::Class as Twins;
use rayon::prelude::*;
use theta_runtime::error::Error;

/// One decision of the player as the solve left it: what the function given to [`Game::lock_decisions`] sees.
pub struct SolvedDecision<'a> {
    /// The decision's path (`r:0:...`).
    pub path: &'a str,
    /// Who acts: 0 out of position, 1 in position.
    pub player: usize,
    /// The actions, as paths name them: `f` fold, `c` check or call, `b<to>` a bet or raise to that many chips.
    pub tokens: &'a [String],
    /// The pot before this street and each player's chips in on this street (as `postflop_node`).
    pub pot: f64,
    pub invested: [f64; 2],
    /// The cards on the board: 3 on the flop, 4 on the turn, 5 on the river.
    pub board: &'a [u8],
    /// The average strategy: how often each hand takes each action, `actions x hands`, the first action's hands first.
    pub strategy: &'a [f32],
    /// How often each hand of the player gets here by his own play; 0 for a hand that holds a card of the board.
    pub reach: &'a [f32],
    /// The same of the other player's hands (in his hands' order): what his range can hold here.
    pub other_reach: &'a [f32],
    /// What each action is worth to each hand. It walks the tree below, so ask only where it is needed.
    pub action_values: &'a dyn Fn() -> ActionValues,
    /// The actions before it in the tree.
    pub line: &'a [PastAction],
    /// The share of the runouts the deals before it stand for (1 before any deal; a card built for its suit twins counts
    /// for them too).
    pub runouts: f64,
}

/// An action on the way to a decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastAction {
    pub player: usize,
    /// As in [`SolvedDecision::tokens`].
    pub token: String,
    /// How many cards were on the board when it was taken.
    pub board_len: usize,
}

/// What the actions of a decision are worth to the player's hands, combo by combo: against the other player's range without
/// the two cards held (and with the bunching weights), both playing on as solved. A hand that never takes an action has no
/// play of its own after it: there its best one counts.
pub struct ActionValues {
    /// `actions x hands`, in the solver's units per hand dealt, up to one constant; NaN for a hand that meets nobody.
    pub ev: Vec<f64>,
    /// Each hand's first suit twin here (itself: none). Twins have the same `ev`, whether or not the tree is reduced.
    pub twin: Vec<u32>,
}

/// The answer at one decision: the strategy to lock (`actions x hands`, as [`SolvedDecision::strategy`]; `None` leaves the
/// decision free), and a note the caller reads afterwards (counters, evidence): the function itself keeps no state and runs
/// on many decisions at once.
pub type Answer<N> = (Option<Vec<f32>>, N);

/// What [`Game::lock_decisions`] did: the paths locked and the note of every decision the function saw, both in the walk's
/// order (depth first, children in tree order), whatever the threads.
pub struct DecisionLocks<N> {
    pub locked: Vec<String>,
    pub notes: Vec<N>,
}

impl<N> DecisionLocks<N> {
    fn none() -> Self {
        DecisionLocks {
            locked: Vec::new(),
            notes: Vec::new(),
        }
    }
}

/// Whether the deals' subtrees are walked on rayon's threads or one after the other (the reference the tests compare with).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Deals {
    AtOnce,
    #[cfg_attr(not(test), allow(dead_code))]
    OneByOne,
}

impl Game {
    /// Asks `answer` at every decision of `player` that `skip` does not exclude (by its path: the user's own locks, say) and
    /// locks the strategies it gives (each hand's made to add up to 1 here). Returns the paths locked and the notes.
    ///
    /// The subtrees under each deal are walked in parallel (rayon); each decision's rows depend only on that
    /// decision's strategy and the reach the locks above it leave, so the locks, the paths and the notes are the
    /// same bits as one thread's walk (`serial_and_parallel_lock_the_same_bits`). On an error (rows of the wrong
    /// length) the first error in walk order is returned; the decisions locked before it stay locked, and other
    /// subtrees walked at the same time may be locked too.
    pub fn lock_decisions<N: Send>(
        &mut self,
        player: usize,
        skip: &(dyn Fn(&str) -> bool + Sync),
        answer: &(dyn Fn(&SolvedDecision) -> Answer<N> + Sync),
    ) -> Result<DecisionLocks<N>, Error> {
        self.lock_decisions_walk(player, skip, answer, Deals::AtOnce)
    }

    fn lock_decisions_walk<N: Send>(
        &mut self,
        player: usize,
        skip: &(dyn Fn(&str) -> bool + Sync),
        answer: &(dyn Fn(&SolvedDecision) -> Answer<N> + Sync),
        deals: Deals,
    ) -> Result<DecisionLocks<N>, Error> {
        if self.is_compressed() {
            return Err(LockError::SixteenBit.into());
        }
        if self.t.fast_iso {
            self.sync_isomorphic();
        }
        // Locks are kept on the nodes: shared river subtrees (compact storage) are built for good first.
        self.unshare_rivers();
        // A decision of the reduced tree stands for its suit twins, whose paths the walk never names: a `skip` that
        // leaves out one twin and not another (the user's nodelock on the 5h turn, not the 5d) needs the full tree.
        // A dead-card river stands for other cards (`Builder::dead_rivers`), whose boards the answer may read: each river
        // built (`unmerge_dead_rivers`; the suit twins are handled below).
        self.unmerge_dead_rivers();
        if self.reduced {
            let perms = suit_perms(&self.t.sym);
            if !perms.is_empty()
                && skip_splits_twins(
                    &self.root,
                    player,
                    &mut vec![("r:0".to_string(), None)],
                    &perms,
                    skip,
                )
            {
                self.expand_isomorphic();
            }
        }
        let hands = self.t.hands[player].clone();
        let weights = self.t.weights[player].clone();
        let other = self.t.weights[1 - player].clone();
        let mut out = DecisionLocks::none();
        // Rows rounded to 8 bits give suit twins different noise: the answer is given their mean, so the locks treat twins
        // alike and the tree stays reduced (`expand_if_asymmetric` below). f32 rows are alike by themselves.
        // Asked of the tree, so before it is out: without the twins tied a rounded storage's nodelocks need the full tree, twice the memory.
        let tie = self.reduced && self.is_compact();
        // (The walk changes the tree and reads the rest of the game, its payoffs and bunching weights.)
        let mut root = std::mem::replace(
            &mut self.root,
            Node::Fold {
                folder: 0,
                pot: 0.0,
                invested: [0.0; 2],
            },
        );
        let w = Walk {
            game: self,
            player,
            hands: &hands,
            skip,
            answer,
            deals,
            tie,
        };
        let start = Here {
            reach: &weights,
            other: &other,
            runouts: 1.0,
            path: "r:0".to_string(),
        };
        let walked = w.walk(&mut root, start, &mut Vec::new(), &mut out);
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
    pub fn unlock_decisions(&mut self, player: usize, keep: &dyn Fn(&str) -> bool) -> usize {
        fn go(
            n: &mut Node,
            player: usize,
            path: String,
            keep: &dyn Fn(&str) -> bool,
            count: &mut usize,
        ) {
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
                    for (card, child) in c
                        .cards
                        .clone()
                        .into_iter()
                        .zip(c.built_children_mut().iter_mut())
                    {
                        go(
                            child,
                            player,
                            format!("{path}:{}", crate::cards::card_str(card)),
                            keep,
                            count,
                        );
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

/// One `lock_decisions` walk: what stays the same at every node.
struct Walk<'a, N> {
    /// The game without its tree (`root` is out while it is walked).
    game: &'a Game,
    player: usize,
    hands: &'a [(u8, u8)],
    skip: &'a (dyn Fn(&str) -> bool + Sync),
    answer: &'a (dyn Fn(&SolvedDecision) -> Answer<N> + Sync),
    deals: Deals,
    /// Suit twins get the mean of their rows (a reduced tree in a storage that rounds).
    tie: bool,
}

/// Where the walk is: the player's reach and the other's, the share of the runouts, the path.
struct Here<'a> {
    reach: &'a [f32],
    other: &'a [f32],
    runouts: f64,
    path: String,
}

impl<N: Send> Walk<'_, N> {
    /// Walks `n`, after `line`, appending to `out` in walk order.
    fn walk(
        &self,
        n: &mut Node,
        here: Here<'_>,
        line: &mut Vec<PastAction>,
        out: &mut DecisionLocks<N>,
    ) -> Result<(), Error> {
        match n {
            Node::Action(a) => self.decision(a, here, line, out),
            Node::Chance(c) => self.deal(c, here, line, out),
            _ => Ok(()),
        }
    }

    /// A decision of either player: the player's is asked about, then every action is followed.
    fn decision(
        &self,
        a: &mut ActionNode,
        here: Here<'_>,
        line: &mut Vec<PastAction>,
        out: &mut DecisionLocks<N>,
    ) -> Result<(), Error> {
        let mine = a.player == self.player;
        let from = if mine { here.reach } else { here.other };
        let (n_hands, n_actions) = (from.len(), a.actions.len());
        let tokens: Vec<String> = a.children.iter().map(|c| child_id(a.invested, c)).collect();
        // The other player's too: which hands he still has says what can beat the player's.
        let average = self.average_strategy(a, n_hands);
        if mine && n_actions >= 2 && !(self.skip)(&here.path) {
            self.ask(a, &average, &tokens, &here, line, out)?;
        }
        // The strategy that leads on: the lock where there is one.
        let play = match a.strategy_lock() {
            Some(l) if mine => l.strategy.clone(),
            _ => average,
        };
        let (player, board_len) = (a.player, a.board.len());
        let mut next = Vec::new();
        for (i, (child, token)) in a.children.iter_mut().zip(tokens).enumerate() {
            next.clear();
            next.extend((0..n_hands).map(|h| from[h] * play[i * n_hands + h]));
            let (reach, other) = if mine {
                (&next[..], here.other)
            } else {
                (here.reach, &next[..])
            };
            let below = Here {
                reach,
                other,
                runouts: here.runouts,
                path: format!("{}:{token}", here.path),
            };
            line.push(PastAction {
                player,
                token,
                board_len,
            });
            let walked = self.walk(child, below, line, out);
            line.pop();
            walked?;
        }
        Ok(())
    }

    /// The average strategy of a decision (even where nothing is solved yet), suit twins tied where the walk ties them.
    fn average_strategy(&self, a: &ActionNode, n_hands: usize) -> Vec<f32> {
        let n_actions = a.actions.len();
        let mut average = vec![0f32; n_actions * n_hands];
        if !a.strat_sum.is_empty() || a.packed.is_some() || !a.regrets.is_empty() {
            fast::average_of(a, n_hands, &mut average);
        } else {
            average.fill(1.0 / n_actions as f32);
        }
        if self.tie {
            // (Rivers too, where a swap still holds.)
            twin_class(&self.game.t, a.player, &a.board).tie_mean(&mut average);
        }
        average
    }

    /// Asks the function about a decision of the player and locks what it answers.
    fn ask(
        &self,
        a: &mut ActionNode,
        average: &[f32],
        tokens: &[String],
        here: &Here<'_>,
        line: &[PastAction],
        out: &mut DecisionLocks<N>,
    ) -> Result<(), Error> {
        let (n_hands, n_actions) = (here.reach.len(), a.actions.len());
        // The player's reach, without hands the board blocks.
        let blocked =
            |h: usize| a.board.contains(&self.hands[h].0) || a.board.contains(&self.hands[h].1);
        let reach: Vec<f32> = (0..n_hands)
            .map(|h| if blocked(h) { 0.0 } else { here.reach[h] })
            .collect();
        let (rows, note) = (self.answer)(&SolvedDecision {
            path: &here.path,
            player: self.player,
            tokens,
            pot: a.pot,
            invested: a.invested,
            board: &a.board,
            strategy: average,
            reach: &reach,
            other_reach: here.other,
            action_values: &|| self.action_values(a, average, &reach, here.other),
            line,
            runouts: here.runouts,
        });
        out.notes.push(note);
        let Some(mut rows) = rows else { return Ok(()) };
        if rows.len() != n_actions * n_hands {
            return Err(LockError::Values {
                path: here.path.clone(),
                values: rows.len(),
                actions: n_actions,
                hands: n_hands,
            }
            .into());
        }
        add_up_to_one(&mut rows, n_hands);
        if a.packed.is_none() && a.strat_sum.len() == rows.len() {
            a.strat_sum.copy_from_slice(&rows);
        }
        a.set_strategy_lock(Some(NodeLock {
            strategy: rows,
            mask: vec![true; n_hands],
        }));
        out.locked.push(here.path.clone());
        Ok(())
    }

    /// [`ActionValues`] at the decision `a` of the player: a walk of the tree below it, which has none of the walk's locks
    /// yet (it locks from the top).
    fn action_values(
        &self,
        a: &ActionNode,
        avg: &[f32],
        reach: &[f32],
        other: &[f32],
    ) -> ActionValues {
        let (g, p) = (self.game, self.player);
        let nh = reach.len();
        let mut other = other.to_vec();
        for &c in a.board.iter() {
            g.t.card_hands[1 - p][c as usize]
                .iter()
                .for_each(|&h| other[h as usize] = 0.0);
        }
        let m = g.match_weights(p, &other, &a.board);
        let mut ev = vec![f64::NAN; a.children.len() * nh];
        let mut row = vec![0f32; nh];
        for (i, child) in a.children.iter().enumerate() {
            let out = &mut ev[i * nh..(i + 1) * nh];
            fast::br_walk(
                &g.t,
                child,
                p,
                &other,
                g.pay_at(&a.board),
                g.measure(true),
                &mut row,
            );
            out.iter_mut()
                .zip(row.iter().zip(&m))
                .for_each(|(o, (&x, &d))| *o = if d > 0.0 { x as f64 / d } else { f64::NAN });
            let never = |h: usize| avg[i * nh + h] <= 0.0 && reach[h] > 0.0;
            if matches!(child, Node::Action(_) | Node::Chance(_)) && (0..nh).any(never) {
                fast::br_walk(
                    &g.t,
                    child,
                    p,
                    &other,
                    g.pay_at(&a.board),
                    g.measure(false),
                    &mut row,
                );
                (0..nh)
                    .filter(|&h| never(h) && m[h] > 0.0)
                    .for_each(|h| out[h] = row[h] as f64 / m[h]);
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
        ActionValues {
            ev,
            twin: class.first_twins(nh),
        }
    }

    /// A deal: every built card's subtree, each on its own; the notes and paths in card order, whatever the threads.
    fn deal(
        &self,
        c: &mut ChanceNode,
        here: Here<'_>,
        line: &mut Vec<PastAction>,
        out: &mut DecisionLocks<N>,
    ) -> Result<(), Error> {
        let cards = c.cards.clone();
        // Each built card's share of the cards that can come, with the suit twins it stands for.
        let mut share = vec![1.0f64; cards.len()];
        c.mirrors.iter().for_each(|m| share[m.rep] += 1.0);
        let all = (cards.len() + c.mirrors.len()) as f64;
        share.iter_mut().for_each(|x| *x *= here.runouts / all);
        let below = |card: u8, runouts: f64| Here {
            runouts,
            path: format!("{}:{}", here.path, crate::cards::card_str(card)),
            ..here
        };
        let children = c.children_mut();
        if self.deals == Deals::OneByOne {
            for ((&card, &runouts), child) in cards.iter().zip(&share).zip(children.iter_mut()) {
                self.walk(child, below(card, runouts), line, out)?;
            }
            return Ok(());
        }
        let parts: Vec<Result<DecisionLocks<N>, Error>> = children
            .par_iter_mut()
            .zip(cards.par_iter().zip(&share))
            .map(|(child, (&card, &runouts))| {
                let mut part = DecisionLocks::none();
                self.walk(child, below(card, runouts), &mut line.to_vec(), &mut part)
                    .map(|()| part)
            })
            .collect();
        for part in parts {
            let part = part?;
            out.locked.extend(part.locked);
            out.notes.extend(part.notes);
        }
        Ok(())
    }
}

/// Makes each hand's frequencies (`actions x hands`) add up to 1, negative ones 0; a hand without any takes the first action.
fn add_up_to_one(rows: &mut [f32], n_hands: usize) {
    let n_actions = rows.len() / n_hands;
    for h in 0..n_hands {
        let sum: f32 = (0..n_actions).map(|i| rows[i * n_hands + h].max(0.0)).sum();
        for i in 0..n_actions {
            let x = &mut rows[i * n_hands + h];
            *x = if sum > 0.0 && sum.is_finite() {
                x.max(0.0) / sum
            } else if i == 0 {
                1.0
            } else {
                0.0
            };
        }
    }
}

/// The suit twins among `player`'s hands on `board`.
pub(super) fn twin_class<'t>(t: &'t Tables, player: usize, board: &[u8]) -> &'t Twins {
    t.twins()
        .class(player, &live_pairs(&board[t.root_cards..], &t.sym))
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
fn skip_splits_twins(
    n: &Node,
    player: usize,
    parts: &mut Vec<(String, Option<u8>)>,
    perms: &[[u8; 4]],
    skip: &(dyn Fn(&str) -> bool + Sync),
) -> bool {
    let join = |perm: Option<&[u8; 4]>, parts: &[(String, Option<u8>)]| {
        let mut s = String::new();
        for (i, (text, card)) in parts.iter().enumerate() {
            if i > 0 {
                s.push(':');
            }
            match (perm, card) {
                (Some(q), Some(c)) => {
                    s.push_str(&crate::cards::card_str((c & !3) | q[(c & 3) as usize]))
                }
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
        Node::Chance(c) => c
            .cards
            .iter()
            .zip(c.built_children().iter())
            .any(|(&card, child)| {
                parts.push((crate::cards::card_str(card), Some(card)));
                let split = skip_splits_twins(child, player, parts, perms, skip);
                parts.pop();
                split
            }),
        _ => false,
    }
}

#[cfg(test)]
#[path = "decisions_tests.rs"]
mod tests;
