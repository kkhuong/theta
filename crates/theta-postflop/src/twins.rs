//! Suit twins, checked by whoever reads through them (results/suit_check_2026-12-24).
//!
//! A suit-reduced tree leaves a turn or river card out when another card's subtree is the same with two suits swapped, and
//! reads its values from there. Two things must hold, and this module holds both checks:
//!
//! - **The tables** ([`swaps`], [`deal`]): the swaps, the cards dealt and the cards left out fit each other. Checked once,
//!   when a game is built, a file goes into it, or bunching weights change.
//! - **The players** ([`left_out`]): the row of a twin stands for the left-out card only while every opponent comes to the deal
//!   the same way with both hands of each pair of twins. A measuring walk compares and, where they part, walks the left-out card
//!   on its own, so a gain is the one the strategy has with every suit written out, whoever wrote the strategy.
//!
//! Nothing here knows how many players there are: reaches, hands and swap tables come as lists, one entry per seat.

use theta_runtime::error::Error;
use theta_runtime::err;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use rayon::prelude::*;

use crate::cards::{card_str, Card};
use crate::tree::{board_pairs, live_pairs, pair_suits, swap_suits, Mirror, Packed, IDENTITY_PAIR};

/// The left-out cards of one deal that were walked on their own: entry `i` is the row of left-out card `i`, in its twin's
/// frame (the hands still swapped, as the twin's own row is), or nothing where the twin's row stands for it.
pub(crate) struct Own<R>(Vec<Option<R>>);

impl<R> Own<R> {
    /// Every twin's row stands (also what a solving walk says: it does not ask, its rows are tied).
    pub(crate) const NONE: Own<R> = Own(Vec::new());

    pub(crate) fn row(&self, i: usize) -> Option<&R> {
        self.0.get(i).and_then(Option::as_ref)
    }
}

/// Whether `reach` is the same, bit for bit, with its hands swapped (`swap[h]`: the twin of hand `h`; past the list: a hand
/// that cannot be dealt, which must have no reach).
fn same_under(reach: &[f32], swap: &[u32]) -> bool {
    let twin = |q: u32| reach.get(q as usize).map_or(0, |r| r.to_bits());
    reach.len() == swap.len()
        && reach.chunks(64).zip(swap.chunks(64)).all(|(r, q)| r.iter().zip(q).fold(0, |d, (r, &q)| d | (r.to_bits() ^ twin(q))) == 0)
}

/// Asks, at a deal of a measuring walk, for which left-out cards the twin's row stands.
///
/// `opponents`: the reach of every player but the one being valued; `swap(i, pair)`: the swap table of the `i`-th of them.
/// `left`: the cards left out (`Mirror::rep` names the twin; `Mirror::pair` is asked of `swap` only, so a caller may number more suit changes than
/// swaps, up to 31: then `swap` leads from the twin's hands to the left-out card's). Where all opponents equal themselves under a card's swap the twin's row
/// stands. Else `walk(card, reaches)` values the twin's subtree with every opponent's hands swapped, which is the left-out
/// card's own subtree in the twin's frame, and `apart` counts the card. Rows come back in the order of `left`, so a sum over
/// them does not depend on the threads.
pub(crate) fn left_out<'a, R: Send>(
    opponents: &[&[f32]],
    swap: impl Fn(usize, u8) -> &'a [u32] + Sync,
    left: impl Iterator<Item = Mirror> + Clone,
    apart: &AtomicU64,
    walk: impl Fn(Mirror, &[Vec<f32>]) -> R + Sync,
) -> Own<R> {
    // A bit per swap: asked once per deal. A dead-card river (`IDENTITY_PAIR`) swaps nothing.
    let (mut asked, mut parted) = (1u32 << IDENTITY_PAIR, 0u32);
    for m in left.clone() {
        let bit = 1u32 << m.pair;
        if asked & bit == 0 {
            asked |= bit;
            if !opponents.iter().enumerate().all(|(i, r)| same_under(r, swap(i, m.pair))) {
                parted |= bit;
            }
        }
    }
    if parted == 0 {
        return Own::NONE;
    }
    let left: Vec<Mirror> = left.collect();
    let own = |&m: &Mirror| {
        (parted & 1 << m.pair != 0).then(|| {
            apart.fetch_add(1, Ordering::Relaxed);
            let swapped: Vec<Vec<f32>> = opponents
                .iter()
                .enumerate()
                .map(|(i, r)| swap(i, m.pair).iter().map(|&q| r.get(q as usize).copied().unwrap_or(0.0)).collect())
                .collect();
            walk(m, &swapped)
        })
    };
    Own(left.par_iter().map(own).collect())
}

/// Every way to rename the suits that the swaps in `sym` (`tree::SUIT_PAIRS`) make together, nothing renamed first: `[suit]` is what it becomes.
pub(crate) fn suit_maps(sym: &[bool; 6]) -> Vec<[u8; 4]> {
    let mut maps = vec![[0u8, 1, 2, 3]];
    let mut at = 0;
    while at < maps.len() {
        for (&(a, b), _) in crate::tree::SUIT_PAIRS.iter().zip(sym).filter(|(_, &holds)| holds) {
            let mut next = maps[at];
            next.swap(a as usize, b as usize);
            if !maps.contains(&next) {
                maps.push(next);
            }
        }
        at += 1;
    }
    maps
}

/// One seat's hands as the walks use them.
pub(crate) struct Seat<'a> {
    pub hands: &'a [(Card, Card)],
    pub weights: &'a [f32],
    /// Per suit pair (`tree::SUIT_PAIRS`, then the identity) the swap table, or `None` where the range does not allow it.
    pub swaps: &'a [Option<Vec<u32>>],
}

/// What a game reads through suit swaps, all of it checked: the tables of every seat ([`swaps`]) and every deal of its tree ([`deal`]). `deals` walks the
/// tree and gives each one to the check: the board, the cards built, those left out.
pub(crate) fn of_a_game(
    root: &[Card],
    sym: &[bool; 6],
    seats: &[Seat<'_>],
    deals: impl FnOnce(&mut dyn FnMut(&[Card], &[Card], &[Mirror]) -> Result<(), Error>) -> Result<(), Error>,
) -> Result<(), Error> {
    swaps(root, sym, seats)?;
    let held = seats.iter().flat_map(|s| s.hands).fold(0u64, |m, &(a, b)| m | 1 << a | 1 << b);
    deals(&mut |board, cards, left| deal(board, root.len(), cards, left, sym, held))
}

/// The swap tables of every seat: each its own inverse, taking every hand to the hand with the two suits swapped, of the same
/// weight; and every swap the tree uses (`sym`) there for every seat and leaving the starting board as it is.
fn swaps(board: &[Card], sym: &[bool; 6], seats: &[Seat<'_>]) -> Result<(), Error> {
    let name = |pair: usize| {
        let (a, b) = pair_suits(pair as u8);
        let s = |x: u8| char::from(b"cdhs"[x as usize]);
        format!("{}/{}", s(a), s(b))
    };
    if board_pairs(board, sym) != *sym {
        return Err("suit twins: the tree swaps two suits that hold different ranks on the starting board".into());
    }
    for (seat, s) in seats.iter().enumerate() {
        for (pair, table) in s.swaps.iter().enumerate() {
            let Some(q) = table else {
                if sym.get(pair) == Some(&true) {
                    return Err(err!("suit twins: the tree swaps {}, and player {}'s range has no table for it", name(pair), seat + 1));
                }
                continue;
            };
            let of = pair_suits(pair as u8);
            let fits = q.len() == s.hands.len()
                && q.iter().enumerate().all(|(h, &t)| {
                    let (a, b) = s.hands[h];
                    let (x, y) = (swap_suits(a, of), swap_suits(b, of));
                    s.hands.get(t as usize).is_some_and(|&u| u == (x, y) || u == (y, x))
                        && q[t as usize] as usize == h
                        && s.weights[t as usize].to_bits() == s.weights[h].to_bits()
                });
            if !fits {
                return Err(err!("suit twins: player {}'s hands do not swap {} one for one", seat + 1, name(pair)));
            }
        }
    }
    Ok(())
}

/// Bunching weights: a left-out card's hands end on its twin's board, so for every swap the tree uses (`sym`, on the starting board `root`)
/// the weights of each board in `boards` have to be those of its twin, bit for bit. `same(board, twin, swap)` compares two boards
/// (card masks), their hands swapped, for every seat; false too where the twin has no weights.
pub(crate) fn weights(root: &[Card], sym: &[bool; 6], boards: &[u64], same: impl Fn(u64, u64, usize) -> bool + Sync) -> Result<(), Error> {
    let to = |mask: u64, pair| (0..52).filter(|&c| mask >> c & 1 == 1).fold(0u64, |m, c| m | 1 << swap_suits(c, pair));
    (0..6).filter(|&k| sym[k]).try_for_each(|k| {
        boards.par_iter().try_for_each(|&board| {
            let twin = to(board, pair_suits(k as u8));
            if twin < board || same(board, twin, k) {
                return Ok(());
            }
            let root = root.iter().map(|&c| card_str(c)).collect::<String>();
            Err(err!("suit twins: the bunching weights of a board below {root} differ from its twin's in another suit"))
        })
    })
}

/// One deal: every card off the board comes exactly once, built (`cards`) or left out (`left`), and each card left out is the
/// image of its twin under a swap that still holds after the cards dealt since the starting board (`board[root..]`), or a dead-card
/// river: the twin's rank, in a suit that cannot flush, held by nobody (`held`: the cards some hand of some seat has).
pub(crate) fn deal(board: &[Card], root: usize, cards: &[Card], left: &[Mirror], sym: &[bool; 6], held: u64) -> Result<(), Error> {
    let on = || board.iter().map(|&c| card_str(c)).collect::<String>();
    let mut seen = board.iter().fold(0u64, |m, &c| m | 1 << c);
    for c in cards.iter().copied().chain(left.iter().map(|m| m.card)) {
        if c >= 52 || seen & 1 << c != 0 {
            return Err(err!("suit twins: a deal on {} gives a card twice", on()));
        }
        seen |= 1 << c;
    }
    if seen != (1 << 52) - 1 {
        return Err(err!("suit twins: a deal on {} never gives the {}", on(), card_str(seen.trailing_ones() as Card)));
    }
    if left.is_empty() {
        return Ok(());
    }
    let live = live_pairs(&board[root..], sym);
    let dry = |c: Card| held & 1 << c == 0 && board.iter().filter(|&&b| b & 3 == c & 3).count() <= 1;
    for m in left {
        let fits = cards.get(m.rep).is_some_and(|&twin| {
            if m.pair == IDENTITY_PAIR {
                board.len() == 4 && twin >> 2 == m.card >> 2 && dry(twin) && dry(m.card)
            } else {
                live.get(m.pair as usize) == Some(&true) && swap_suits(m.card, pair_suits(m.pair)) == twin
            }
        });
        if !fits {
            return Err(err!("suit twins: on {} the {} is read from a card that does not play like it", on(), card_str(m.card)));
        }
    }
    Ok(())
}

/// Who plays as whom among one seat's hands, under a set of suit swaps.
#[derive(Debug, PartialEq, Eq)]
pub struct Class {
    hands: usize,
    /// The hands of each group of two or more: its first twin (the lowest hand), then as the swaps lead from there.
    pub(crate) groups: Vec<Vec<u32>>,
    /// `(hand, its first twin)` for every hand that is not the first of its group, by hand: no copied hand is a source.
    pub pairs: Vec<(u32, u32)>,
}

impl Class {
    /// `swaps`: each takes every hand to the hand with two suits swapped.
    pub fn new(swaps: &[&[u32]]) -> Class {
        let hands = swaps.first().map_or(0, |q| q.len());
        let (mut seen, mut groups, mut pairs) = (vec![false; hands], vec![], vec![]);
        for h in 0..hands {
            if std::mem::replace(&mut seen[h], true) {
                continue;
            }
            let mut group = vec![h as u32];
            let mut at = 0;
            while at < group.len() {
                for q in swaps {
                    let twin = q[group[at] as usize];
                    if !std::mem::replace(&mut seen[twin as usize], true) {
                        group.push(twin);
                    }
                }
                at += 1;
            }
            if group.len() > 1 {
                pairs.extend(group[1..].iter().map(|&t| (t, h as u32)));
                groups.push(group);
            }
        }
        pairs.sort_unstable();
        Class { hands, groups, pairs }
    }

    /// Each hand's first twin (itself: it has none before it), up to `len` hands: what the kernels read.
    pub fn first_twins(&self, len: usize) -> Vec<u32> {
        let mut first: Vec<u32> = (0..len as u32).collect();
        self.pairs.iter().for_each(|&(h, twin)| first[h as usize] = twin);
        first
    }

    /// Twins get the first twin's entry in each row of `rows` (actions x hands). The way for codes: a rounded mean would lean one way.
    pub fn tie<T: Copy>(&self, rows: &mut [T]) {
        for row in rows.chunks_exact_mut(self.hands.max(1)) {
            self.pairs.iter().for_each(|&(h, twin)| row[h as usize] = row[twin as usize]);
        }
    }

    /// Whether twins have one entry in each row of `rows`.
    #[cfg_attr(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")), allow(dead_code))]
    pub fn tied<T: PartialEq>(&self, rows: &[T]) -> bool {
        rows.chunks_exact(self.hands.max(1)).all(|row| self.pairs.iter().all(|&(h, twin)| row[h as usize] == row[twin as usize]))
    }

    /// What holds for a hand holds only if it does for all its twins.
    pub(crate) fn all_or_none(&self, holds: &mut [bool]) {
        for group in &self.groups {
            let all = group.iter().all(|&h| holds[h as usize]);
            group.iter().for_each(|&h| holds[h as usize] = all);
        }
    }

    /// Twins get their mean in each row of `rows`.
    pub fn tie_mean(&self, rows: &mut [f32]) {
        for row in rows.chunks_exact_mut(self.hands.max(1)) {
            for g in &self.groups {
                let mean = g.iter().map(|&h| row[h as usize] as f64).sum::<f64>() / g.len() as f64;
                g.iter().for_each(|&h| row[h as usize] = mean as f32);
            }
        }
    }
}

/// The twins of every seat at every decision of one tree. Made once: which swaps still hold depends only on the suits dealt since the
/// starting board (`tree::live_pairs`), so there are few sets of them.
pub(crate) struct TwinTable {
    sym: [bool; 6],
    root: usize,
    sets: Vec<([bool; 6], Vec<Arc<Class>>)>,
}

impl TwinTable {
    /// `sym`: the swaps of the starting board of `root` cards; `swap(seat, k)`: the seat's swap table for each of them.
    pub(crate) fn new<'a>(seats: usize, sym: [bool; 6], root: usize, swap: impl Fn(usize, usize) -> &'a [u32]) -> TwinTable {
        let mut sets: Vec<([bool; 6], Vec<Arc<Class>>)> = vec![];
        for suits in 0..16u8 {
            // (Card `s` is of suit `s`.)
            let dealt: Vec<Card> = (0..4).filter(|s| suits >> s & 1 == 1).collect();
            let live = live_pairs(&dealt, &sym);
            if sets.iter().all(|s| s.0 != live) {
                let class = |p| Arc::new(Class::new(&(0..6).filter(|&k| live[k]).map(|k| swap(p, k)).collect::<Vec<_>>()));
                sets.push((live, (0..seats).map(class).collect()));
            }
        }
        TwinTable { sym, root, sets }
    }

    /// `seat`'s twins while the swaps `live` hold.
    pub(crate) fn class(&self, seat: usize, live: &[bool; 6]) -> &Arc<Class> {
        &self.sets.iter().find(|s| s.0 == *live).expect("a set of swaps some deal leaves").1[seat]
    }

    /// Of `hands` hands of `seat` the first twin of each on `board`, a river too.
    pub(crate) fn first_twins(&self, seat: usize, board: &[Card], hands: usize) -> Vec<u32> {
        let live = live_pairs(&board[self.root..], &self.sym);
        let class = self.sets.iter().find(|set| set.0 == live).map(|set| &set.1[seat]);
        class.map_or_else(|| (0..hands as u32).collect(), |class| class.first_twins(hands))
    }

    /// `seat`'s twins at its decision on `board`, or `None` where no swap holds or no card is dealt any more (a river).
    pub(crate) fn at(&self, seat: usize, board: &[Card]) -> Option<&Class> {
        let live = live_pairs(&board[self.root..], &self.sym);
        (board.len() < 5 && live.contains(&true)).then(|| &**self.class(seat, &live))
    }

    /// After `regrets` and `sums` were rounded into 16-bit rows (each entry at random by its place): twins whose numbers were equal get
    /// equal codes again, so that the rounding does not set apart what the solve had tied.
    pub(crate) fn round_alike(&self, seat: usize, board: &[Card], pk: &mut Packed, regrets: &[f32], sums: &[f32]) {
        fn go<T: Copy>(codes: &mut [T], from: &[f32], c: &Class) {
            for (codes, from) in codes.chunks_exact_mut(c.hands.max(1)).zip(from.chunks_exact(c.hands.max(1))) {
                for g in &c.groups {
                    let first = g[0] as usize;
                    if g.iter().all(|&h| from[h as usize].to_bits() == from[first].to_bits()) {
                        g.iter().for_each(|&h| codes[h as usize] = codes[first]);
                    }
                }
            }
        }
        if let Some(class) = self.at(seat, board) {
            go(&mut pk.regrets, regrets, class);
            go(&mut pk.strat, sums, class);
        }
    }
}
