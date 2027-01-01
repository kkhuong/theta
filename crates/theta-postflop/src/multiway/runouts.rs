//! What an all-in before the river can end on. Where nobody has a decision left, the value of a turn and a river card does not depend on
//! which of them came first, so a flop all-in is priced once per pair of cards and not once per order; and boards that are suit twins of each
//! other are priced once and read with the hands' suits changed, over both cards together. One card to come is the same with pairs of one.
//!
//! [`Game`](super::Game) makes the lists when it is built, one for each board an all-in waits on ([`Ctx::runouts`](super::solver::Ctx)); the tree
//! keeps every card in order, for the readers. `river::Walk::runouts` prices them.

use std::collections::HashMap;

use theta_cards::cards::CardSet;
use theta_cards::iso::{permute, permute_combo};

use super::tree::Node;
use crate::cards::Card;
use crate::tree::{swap_suits, IDENTITY_PAIR, SUIT_PAIRS};
use crate::twins::suit_maps;

/// The ways to rename the suits that leave a game as it is (`twins::suit_maps`), by number: first each swap of two suits by its number in
/// `tree::SUIT_PAIRS`, then nothing renamed (`tree::IDENTITY_PAIR`), then what several swaps make together.
pub struct Suits {
    /// `None`: a swap the game does not allow.
    all: Vec<Option<Renaming>>,
}

struct Renaming {
    /// `[suit]`: what it becomes, and back.
    suits: [usize; 4],
    suits_back: [usize; 4],
    /// `[player][hand]`: the hand with its suits renamed, and back.
    hands: Vec<Vec<u32>>,
    hands_back: Vec<Vec<u32>>,
}

impl Renaming {
    fn new(map: [u8; 4], hands: &[Vec<u16>]) -> Renaming {
        let suits = map.map(usize::from);
        let mut suits_back = [0; 4];
        suits
            .iter()
            .enumerate()
            .for_each(|(from, &to)| suits_back[to] = from);
        let renamed = |suits: &[usize; 4]| {
            let of_player = |hands: &Vec<u16>| {
                let mut place = vec![u32::MAX; 1326];
                hands
                    .iter()
                    .zip(0..)
                    .for_each(|(&combo, at)| place[combo as usize] = at);
                hands
                    .iter()
                    .map(|&combo| place[permute_combo(combo as usize, suits)])
                    .collect()
            };
            hands.iter().map(of_player).collect()
        };
        Renaming {
            hands: renamed(&suits),
            hands_back: renamed(&suits_back),
            suits,
            suits_back,
        }
    }
}

impl Suits {
    /// `swaps`: the swaps that hold on the starting board and for every range; `hands`: each player's combos.
    pub fn new(swaps: &[bool; 6], hands: &[Vec<u16>]) -> Suits {
        let (nothing, renamings) = {
            let mut maps = suit_maps(swaps);
            (maps.remove(0), maps)
        };
        let swap_of =
            |pair: usize| std::array::from_fn(|suit| swap_suits(suit as Card, SUIT_PAIRS[pair]));
        let single: Vec<Option<[u8; 4]>> = (0..SUIT_PAIRS.len())
            .map(|pair| swaps[pair].then(|| swap_of(pair)))
            .collect();
        let several = renamings
            .into_iter()
            .map(Some)
            .filter(|map| !single.contains(map));
        let maps = single.iter().copied().chain([Some(nothing)]).chain(several);
        Suits {
            all: maps
                .map(|map| map.map(|map| Renaming::new(map, hands)))
                .collect(),
        }
    }

    fn get(&self, renaming: u8) -> &Renaming {
        self.all[renaming as usize]
            .as_ref()
            .expect("a renaming the game allows")
    }

    /// Player `p`'s hands with their suits renamed.
    pub fn hands(&self, renaming: u8, p: usize) -> &[u32] {
        &self.get(renaming).hands[p]
    }

    /// The way back of [`Self::hands`].
    pub fn hands_back(&self, renaming: u8, p: usize) -> &[u32] {
        &self.get(renaming).hands_back[p]
    }

    /// The renamings that leave every one of `dealt` as it is.
    fn keeping(&self, dealt: CardSet) -> Vec<u8> {
        let keeps = |suits: &[usize; 4]| {
            cards_of(dealt).all(|card| suits[(card & 3) as usize] == (card & 3) as usize)
        };
        (0..)
            .zip(&self.all)
            .filter(|(_, renaming)| renaming.as_ref().is_some_and(|r| keeps(&r.suits)))
            .map(|(number, _)| number)
            .collect()
    }

    fn cards(&self, renaming: u8, cards: CardSet) -> CardSet {
        permute(cards, &self.get(renaming).suits)
    }

    /// The cards that `renaming` makes `cards`.
    pub fn cards_back(&self, renaming: u8, cards: CardSet) -> CardSet {
        permute(cards, &self.get(renaming).suits_back)
    }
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

/// A board that is not priced: what `finals[of]` of its part is worth, with the hands renamed ([`Suits::hands`]).
pub struct Twin {
    pub of: usize,
    pub renaming: u8,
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
            2 => free
                .iter()
                .enumerate()
                .map(|(i, &a)| free[i + 1..].iter().map(|&b| 1 << a | 1 << b).collect())
                .collect(),
            _ => unreachable!("one or two cards to come"),
        };
        let renamings = suits.keeping(dealt);
        let mut parts: Vec<Part> = vec![];
        // Where each board's cards are priced: part and place.
        let mut priced: HashMap<u64, (usize, usize)> = HashMap::new();
        for sets in firsts {
            let here = parts.len();
            parts.push(Part {
                finals: vec![],
                twins: vec![],
            });
            for cards in sets {
                // (The first board of each set of twins comes first here as in the tree, so the tree has its river.)
                match renamings
                    .iter()
                    .find_map(|&k| priced.get(&suits.cards(k, cards)).map(|&at| (at, k)))
                {
                    Some(((part, of), renaming)) => parts[part].twins.push(Twin { of, renaming }),
                    None => {
                        let finals = &mut parts[here].finals;
                        priced.insert(cards, (here, finals.len()));
                        finals.push(Final {
                            cards: cards_of(cards).collect(),
                            board: board | cards,
                            river: rivers[&(board | cards)],
                        });
                    }
                }
            }
        }
        parts.retain(|p| !p.finals.is_empty());
        Runouts {
            parts,
            orders: to_come as f32,
        }
    }

    /// Every board there is, once: the board that is priced for it, and the renaming of suits that leads there (nothing renamed for a priced one).
    pub fn each_board(&self, mut f: impl FnMut(&Final, u8)) {
        for part in &self.parts {
            part.finals.iter().for_each(|end| f(end, IDENTITY_PAIR));
            part.twins
                .iter()
                .for_each(|twin| f(&part.finals[twin.of], twin.renaming));
        }
    }

    /// The lists of every board an all-in of the tree below `root` waits on, by board. `start`: the starting board; `rivers`: `Ctx::rivers`' boards.
    pub fn of_tree(
        root: &Node,
        start: u64,
        suits: &Suits,
        rivers: impl Iterator<Item = u64>,
    ) -> HashMap<u64, Runouts> {
        let mut found = std::collections::BTreeSet::new();
        each_all_in(root, start, &mut |board, _| {
            found.insert(board);
        });
        let rivers: HashMap<u64, u32> = rivers.zip(0..).collect();
        found
            .into_iter()
            .map(|board| (board, Runouts::new(board, board & !start, suits, &rivers)))
            .collect()
    }
}

/// Every all-in before the river below `node`: the board it waits on and its payoffs. `board`: the cards there at `node`.
pub(super) fn each_all_in(node: &Node, board: u64, f: &mut impl FnMut(u64, u32)) {
    match node {
        Node::Chance(_) if all_in_payoff(node).is_some() => f(board, node.first_pay()),
        // (After a river card nobody waits for a board.)
        Node::Chance(c) if board.count_ones() < 4 => c
            .children
            .iter()
            .zip(c.cards.iter())
            .for_each(|(n, &card)| each_all_in(n, board | 1 << card, f)),
        Node::Action(a) => a.children.iter().for_each(|n| each_all_in(n, board, f)),
        _ => {}
    }
}

/// Whether `node` deals the rest of the board with nobody left to act, and the payoffs there (`TerminalNode::pay`). Who is all-in does not depend on
/// the card, so the first one tells.
pub(super) fn all_in_payoff(node: &Node) -> Option<u32> {
    let Node::Chance(c) = node else { return None };
    match &c.children[0] {
        Node::Terminal(t) => Some(t.pay),
        next => all_in_payoff(next),
    }
}

#[cfg(test)]
#[path = "runouts_tests.rs"]
mod tests;
