//! What an all-in before the river can end on. Where nobody has a decision left, the value of a turn and a river card does not depend on
//! which of them came first, so a flop all-in is priced once per pair of cards and not once per order; and boards that are suit twins of each
//! other are priced once and read with the hands' suits changed, over both cards together. One card to come is the same with pairs of one.
//!
//! [`Game`](super::Game) makes the lists when it is built, one for each board an all-in waits on ([`Ctx::runouts`](super::solver::Ctx)); the tree
//! keeps every card in order, for the readers. `river::Walk::runouts` prices them.

use std::collections::HashMap;

use super::tree::{swap_card, Node};
use crate::cards::Card;
use crate::tree::IDENTITY_PAIR;

/// The suit changes a game is equal to itself under: each swap of two suits it allows, by its number in `tree::SUIT_PAIRS`, nothing changed
/// (`tree::IDENTITY_PAIR`), then every other change that several swaps make together.
pub struct Suits {
    all: Vec<Change>,
}

struct Change {
    /// `[suit]`: what it becomes; `None` for a swap the game does not allow.
    to: Option<[Card; 4]>,
    /// `[player][hand]`: the hand with its suits changed, and back.
    hands: Vec<Vec<u32>>,
    back: Vec<Vec<u32>>,
}

impl Suits {
    /// `swaps`: the swaps that hold on the starting board; `perm[player][swap]`: the hands with the two suits swapped.
    /// `hands`: each player's.
    pub fn new(swaps: &[bool; 6], perm: &[Vec<Vec<u32>>], hands: &[Vec<u16>]) -> Suits {
        let same: Vec<Vec<u32>> = hands.iter().map(|h| (0..h.len() as u32).collect()).collect();
        let mut all: Vec<Change> = (0..IDENTITY_PAIR as usize)
            .map(|k| {
                let hands: Vec<Vec<u32>> = if swaps[k] { perm.iter().map(|p| p[k].clone()).collect() } else { vec![] };
                // (A swap is its own way back.)
                Change { to: swaps[k].then(|| std::array::from_fn(|s| swap_card(s as Card, k))), back: hands.clone(), hands }
            })
            .collect();
        all.push(Change { to: Some([0, 1, 2, 3]), hands: same.clone(), back: same });
        // One more swap after each change found, until nothing new comes.
        let mut at = 0;
        while at < all.len() {
            let Some(first) = all[at].to else {
                at += 1;
                continue;
            };
            for k in (0..IDENTITY_PAIR as usize).filter(|&k| swaps[k]) {
                let to = first.map(|s| swap_card(s, k));
                if all.iter().all(|c| c.to != Some(to)) {
                    let hands: Vec<Vec<u32>> = all[at].hands.iter().zip(&all[k].hands).map(|(a, b)| a.iter().map(|&h| b[h as usize]).collect()).collect();
                    let back = hands.iter().map(|to| inverse(to)).collect();
                    all.push(Change { to: Some(to), hands, back });
                }
            }
            at += 1;
        }
        Suits { all }
    }

    /// Player `p`'s hands with their suits changed.
    pub fn hands(&self, change: u8, p: usize) -> &[u32] {
        &self.all[change as usize].hands[p]
    }

    /// The way back of [`Self::hands`].
    pub fn back(&self, change: u8, p: usize) -> &[u32] {
        &self.all[change as usize].back[p]
    }

    /// The changes that leave every one of `dealt` as it is.
    fn keeping(&self, dealt: u64) -> Vec<u8> {
        (0..self.all.len() as u8).filter(|&k| self.all[k as usize].to.is_some_and(|to| cards_of(dealt).all(|c| to[(c & 3) as usize] == c & 3))).collect()
    }

    /// The cards that `change` makes `cards`.
    pub fn undo(&self, change: u8, cards: u64) -> u64 {
        let to = self.all[change as usize].to.expect("a change the game allows");
        cards_of(!0 >> 12).filter(|&c| cards >> (c & !3 | to[(c & 3) as usize]) & 1 != 0).fold(0, |m, c| m | 1 << c)
    }

    fn change(&self, change: u8, cards: u64) -> u64 {
        let to = self.all[change as usize].to.expect("a change the game allows");
        cards_of(cards).fold(0, |m, c| m | 1 << (c & !3 | to[(c & 3) as usize]))
    }
}

fn inverse(to: &[u32]) -> Vec<u32> {
    let mut back = vec![0; to.len()];
    to.iter().enumerate().for_each(|(h, &t)| back[t as usize] = h as u32);
    back
}

fn cards_of(mut mask: u64) -> impl Iterator<Item = Card> {
    std::iter::from_fn(move || {
        (mask != 0).then(|| {
            let c = mask.trailing_zeros() as Card;
            mask &= mask - 1;
            c
        })
    })
}

/// A board of five cards an all-in is priced on.
pub struct Final {
    /// The cards to come.
    pub cards: Vec<Card>,
    /// The whole board.
    pub board: u64,
    /// Its place in `Ctx::rivers`.
    pub river: u32,
}

/// A board that is not priced: what `finals[of]` of its part is worth, with the hands changed by `change` ([`Suits::hands`]).
pub struct Twin {
    pub of: usize,
    pub change: u8,
}

/// The boards with the same first card to come (all of them, with one card to come): added up before the parts are.
pub struct Part {
    pub finals: Vec<Final>,
    pub twins: Vec<Twin>,
}

pub struct Runouts {
    pub parts: Vec<Part>,
    /// In how many orders the cards of a board can come.
    pub orders: f32,
}

impl Runouts {
    /// The boards after `board`, of which the cards in `dealt` came after the starting board.
    fn new(board: u64, dealt: u64, suits: &Suits, rivers: &HashMap<u64, u32>) -> Runouts {
        let free: Vec<Card> = cards_of(!board & ((1 << 52) - 1)).collect();
        let to_come = 5 - board.count_ones();
        let firsts: Vec<Vec<u64>> = match to_come {
            1 => vec![free.iter().map(|&c| 1 << c).collect()],
            2 => free.iter().enumerate().map(|(i, &a)| free[i + 1..].iter().map(|&b| 1 << a | 1 << b).collect()).collect(),
            _ => unreachable!("one or two cards to come"),
        };
        let changes = suits.keeping(dealt);
        let mut parts: Vec<Part> = vec![];
        // Where each board's cards are priced: part and place.
        let mut priced: HashMap<u64, (usize, usize)> = HashMap::new();
        for sets in firsts {
            let here = parts.len();
            parts.push(Part { finals: vec![], twins: vec![] });
            for cards in sets {
                // (The first board of each set of twins comes first here as in the tree, so the tree has its river.)
                match changes.iter().find_map(|&k| priced.get(&suits.change(k, cards)).map(|&at| (at, k))) {
                    Some(((part, of), change)) => parts[part].twins.push(Twin { of, change }),
                    None => {
                        let finals = &mut parts[here].finals;
                        priced.insert(cards, (here, finals.len()));
                        finals.push(Final { cards: cards_of(cards).collect(), board: board | cards, river: rivers[&(board | cards)] });
                    }
                }
            }
        }
        parts.retain(|p| !p.finals.is_empty());
        Runouts { parts, orders: to_come as f32 }
    }

    /// Every board there is, once: the board that is priced for it, and the change of suits that leads there (nothing changed for a priced one).
    pub fn each_board(&self, mut f: impl FnMut(&Final, u8)) {
        for part in &self.parts {
            part.finals.iter().for_each(|end| f(end, IDENTITY_PAIR));
            part.twins.iter().for_each(|twin| f(&part.finals[twin.of], twin.change));
        }
    }

    /// The lists of every board an all-in of the tree below `root` waits on, by board. `start`: the starting board; `rivers`: `Ctx::rivers`' boards.
    pub fn of_tree(root: &Node, start: u64, suits: &Suits, rivers: impl Iterator<Item = u64>) -> HashMap<u64, Runouts> {
        let mut found = std::collections::BTreeSet::new();
        each_all_in(root, start, &mut |board, _| {
            found.insert(board);
        });
        let rivers: HashMap<u64, u32> = rivers.zip(0..).collect();
        found.into_iter().map(|board| (board, Runouts::new(board, board & !start, suits, &rivers))).collect()
    }
}

/// Every all-in before the river below `node`: the board it waits on and its payoffs. `board`: the cards there at `node`.
pub(super) fn each_all_in(node: &Node, board: u64, f: &mut impl FnMut(u64, u32)) {
    match node {
        Node::Chance(_) if all_in(node).is_some() => f(board, node.first_pay()),
        // (After a river card nobody waits for a board.)
        Node::Chance(c) if board.count_ones() < 4 => c.children.iter().zip(c.cards.iter()).for_each(|(n, &card)| each_all_in(n, board | 1 << card, f)),
        Node::Action(a) => a.children.iter().for_each(|n| each_all_in(n, board, f)),
        _ => {}
    }
}

/// Whether `node` deals the rest of the board with nobody left to act, and the payoffs there (`TerminalNode::pay`). Who is all-in does not depend on
/// the card, so the first one tells.
pub(super) fn all_in(node: &Node) -> Option<u32> {
    let Node::Chance(c) = node else { return None };
    match &c.children[0] {
        Node::Terminal(t) => Some(t.pay),
        next => all_in(next),
    }
}

#[cfg(test)]
#[path = "runouts_tests.rs"]
mod tests;
