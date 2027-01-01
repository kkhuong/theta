//! Fills the tables of `kept.rs`: every set of hands over every board, once.
//!
//! Both kinds go through the boards once for the hands they hold on to and then read many sets of hands off. [`count_pair`] holds on to the hands of the
//! two players in and takes out the boards with a folded player's card; [`count_worth`] holds on to every hand but the last player's and counts a whole row of
//! the last player's hands side by side.

use std::collections::BTreeMap;

use rayon::prelude::*;

use super::super::payoff::code_of;
use super::super::tree::MAX_PLAYERS;
use super::{CountedFrom, Players, OUTCOMES};

/// Cards in the deck.
const DECK: usize = 52;

/// One board an all-in can end on.
struct FinalBoard {
    /// The cards that came.
    cards: u64,
    /// `[player][hand]`: how strong it is there.
    strength: Vec<Vec<u16>>,
    /// Of the last player's hands: 1, or 0 where one of the cards is in it.
    last_can_hold: Vec<u16>,
}

/// The hands and the boards of one count. The tables run through the sets of hands with the last player's fastest: a row has one hand of every other
/// player and all of the last player's.
pub(super) struct Counting {
    /// `[player][hand]`: its two cards.
    hand_cards: Vec<Vec<u64>>,
    boards: Vec<FinalBoard>,
}

impl Counting {
    /// `waits_on`: the board where everybody is all-in.
    pub fn new(game: &CountedFrom, waits_on: u64) -> Counting {
        let cards_of = crate::multiway::showdown::combo_cards_table();
        let two_cards =
            |&combo: &u16| 1 << cards_of[combo as usize].0 | 1 << cards_of[combo as usize].1;
        let hand_cards: Vec<Vec<u64>> = game
            .hands
            .iter()
            .map(|hands| hands.iter().map(two_cards).collect())
            .collect();
        let last = hand_cards.last().expect("players");
        let mut boards = vec![];
        game.runouts[&waits_on].each_board(|priced, renaming| {
            // The strengths of a board that is a suit twin are the priced one's, for the hands with their suits renamed.
            let of_combo = &game.rivers[priced.river as usize].strength;
            let strength = |(p, hands): (usize, &Vec<u16>)| {
                game.suits
                    .hands(renaming, p)
                    .iter()
                    .map(|&h| of_combo[hands[h as usize] as usize])
                    .collect()
            };
            let cards = game.suits.cards_back(renaming, priced.board & !waits_on);
            boards.push(FinalBoard {
                cards,
                strength: game.hands.iter().enumerate().map(strength).collect(),
                last_can_hold: last.iter().map(|hand| (hand & cards == 0) as u16).collect(),
            });
        });
        Counting { hand_cards, boards }
    }

    fn sets(&self) -> usize {
        self.hand_cards.iter().map(Vec::len).product()
    }

    /// How far apart two neighbours of player `p`'s hands stand in a table.
    fn step(&self, p: usize) -> usize {
        self.hand_cards[p + 1..].iter().map(Vec::len).product()
    }

    /// Every set of hands of `players` that can be dealt together: where it stands in a table, and its cards.
    fn sets_of(&self, players: &[usize]) -> Vec<(usize, u64)> {
        players.iter().fold(vec![(0, 0)], |sets, &p| {
            let with_hand = |&(at, held): &(usize, u64)| {
                let hands = self.hand_cards[p].iter().enumerate();
                hands
                    .filter(move |(_, &hand)| hand & held == 0)
                    .map(move |(h, &hand)| (at + h * self.step(p), held | hand))
            };
            sets.iter().flat_map(with_hand).collect()
        })
    }
}

/// The boards with one outcome for two given hands, by the cards on them.
#[derive(Clone)]
struct BoardsByCard {
    all: i32,
    /// With a card.
    with: [i32; DECK],
    /// With two cards, the lower one first: 1 if there is one.
    with_both: Vec<u8>,
}

impl BoardsByCard {
    fn none() -> BoardsByCard {
        BoardsByCard {
            all: 0,
            with: [0; DECK],
            with_both: vec![0; DECK * DECK],
        }
    }

    /// Takes `boards` (of `cards`) out again.
    fn clear<'a>(&mut self, boards: impl Iterator<Item = &'a FinalBoard>) {
        self.all = 0;
        self.with = [0; DECK];
        for board in boards {
            self.with_both[pair_place(board.cards)] = 0;
        }
    }

    fn add(&mut self, cards: u64) {
        self.all += 1;
        each_card(cards, |card| self.with[card] += 1);
        self.with_both[pair_place(cards)] = 1;
    }

    /// How many have none of the cards `held`: all, less those with each card, and those with two of them back in, which were taken out twice. (No more
    /// than two cards come.)
    fn without(&self, held: u64) -> i32 {
        let mut boards = self.all;
        each_card(held, |card| {
            boards -= self.with[card];
            let higher = held & (!1 << card);
            each_card(higher, |other| {
                boards += self.with_both[card * DECK + other] as i32
            });
        });
        boards
    }
}

fn each_card(mut cards: u64, mut f: impl FnMut(usize)) {
    while cards != 0 {
        f(cards.trailing_zeros() as usize);
        cards &= cards - 1;
    }
}

/// The place of a board's one or two new cards in `BoardsByCard::with_both` (one card: a place that no two cards have).
fn pair_place(cards: u64) -> usize {
    cards.trailing_zeros() as usize * DECK + (u64::BITS - 1 - cards.leading_zeros()) as usize
}

/// On how many boards the first of the two `players_in` wins, they tie, the second wins, for every set of hands.
pub(super) fn count_pair(counting: &Counting, players_in: Players) -> [Vec<u16>; OUTCOMES] {
    let (both, others): (Vec<usize>, Vec<usize>) =
        (0..counting.hand_cards.len()).partition(|&p| players_in >> p & 1 != 0);
    let [first, second] = both[..] else {
        unreachable!("two players in")
    };
    let others = counting.sets_of(&others);
    let mut tables: [Vec<u16>; OUTCOMES] = std::array::from_fn(|_| vec![0; counting.sets()]);
    let mut by_outcome: [BoardsByCard; OUTCOMES] = std::array::from_fn(|_| BoardsByCard::none());
    for (at, held) in counting.sets_of(&both) {
        let (a, b) = (
            at / counting.step(first) % counting.hand_cards[first].len(),
            at / counting.step(second) % counting.hand_cards[second].len(),
        );
        let possible = || {
            counting
                .boards
                .iter()
                .filter(|board| board.cards & held == 0)
        };
        for board in possible() {
            // (The second hand weaker, as strong, stronger.)
            let outcome = board.strength[second][b].cmp(&board.strength[first][a]) as i8 + 1;
            by_outcome[outcome as usize].add(board.cards);
        }
        for &(other, others_held) in others
            .iter()
            .filter(|(_, others_held)| others_held & held == 0)
        {
            for (table, boards) in tables.iter_mut().zip(&by_outcome) {
                table[at + other] = boards.without(others_held) as u16;
            }
        }
        by_outcome
            .iter_mut()
            .for_each(|boards| boards.clear(possible()));
    }
    tables
}

/// Where the last player's hand can stand among the others' of a row: below them all, as strong as the weakest, above it ... above them all.
const PLACES: usize = 2 * (MAX_PLAYERS - 1) + 1;

/// The boards where the hands of a row, without the last player's, stand in one order.
struct Order {
    /// By player, the last one and who has folded left out: the place where the last player's hand is as strong as theirs.
    place_of: [Option<u32>; MAX_PLAYERS],
    places: usize,
    /// `[place * hands + hand]`: on how many of the boards the last player's hand stands there or higher.
    there_or_higher: Vec<u16>,
}

impl Order {
    /// `strength`: of the others' hands on a board with this order; `steps`: the different ones, weakest first.
    fn new(strength: &[Option<u16>], steps: &[u16], hands: usize) -> Order {
        let mut place_of = [None; MAX_PLAYERS];
        for (place, s) in place_of.iter_mut().zip(strength) {
            *place = s.map(|s| 2 * steps.partition_point(|&step| step < s) as u32 + 1);
        }
        let places = 2 * steps.len() + 1;
        Order {
            place_of,
            places,
            there_or_higher: vec![0; places * hands],
        }
    }

    fn add(&mut self, board: &FinalBoard, steps: &[u16]) {
        let (dealt, above) = self.there_or_higher.split_at_mut(board.last_can_hold.len());
        dealt
            .iter_mut()
            .zip(&board.last_can_hold)
            .for_each(|(boards, &can_hold)| *boards += can_hold);
        let strength = board.strength.last().expect("players");
        for (&step, rows) in steps.iter().zip(above.chunks_exact_mut(2 * strength.len())) {
            let (as_strong, stronger) = rows.split_at_mut(strength.len());
            for (((as_strong, stronger), &s), &can_hold) in as_strong
                .iter_mut()
                .zip(stronger)
                .zip(strength)
                .zip(&board.last_can_hold)
            {
                *as_strong += can_hold & (s >= step) as u16;
                *stronger += can_hold & (s > step) as u16;
            }
        }
    }

    /// On how many of the boards the last player's `hand` stands at each place.
    fn boards_at(&self, hand: usize) -> [f64; PLACES] {
        let hands = self.there_or_higher.len() / self.places;
        let from = |place: usize| {
            self.there_or_higher
                .get(place * hands + hand)
                .map_or(0, |&boards| boards)
        };
        std::array::from_fn(|place| (from(place) - from(place + 1)) as f64)
    }

    /// `[player][place]`: what each player gets, from the payoffs `table`.
    fn pays(&self, folded: &[bool], table: &[f32]) -> [[f64; PLACES]; MAX_PLAYERS] {
        let (players, last) = (folded.len(), folded.len() - 1);
        let code = |place: usize| {
            let mut strength = self.place_of;
            strength[last] = (!folded[last]).then_some(place as u32);
            code_of(&strength[..players])
        };
        let mut pays = [[0.0; PLACES]; MAX_PLAYERS];
        for (p, pays) in pays[..players].iter_mut().enumerate() {
            for (place, pay) in pays[..self.places].iter_mut().enumerate() {
                *pay = table[code(place) * players + p] as f64;
            }
        }
        pays
    }
}

/// The orders the others' hands `row` (by player) come in, over every board they can be dealt with.
fn orders_of_row(counting: &Counting, row: &[usize], held: u64, folded: &[bool]) -> Vec<Order> {
    let hands = counting.hand_cards[row.len()].len();
    let mut orders: BTreeMap<usize, Order> = BTreeMap::new();
    for board in counting
        .boards
        .iter()
        .filter(|board| board.cards & held == 0)
    {
        let mut strength = [None; MAX_PLAYERS - 1];
        let (mut steps, mut different) = ([0u16; MAX_PLAYERS - 1], 0);
        for (p, &hand) in row.iter().enumerate().filter(|&(p, _)| !folded[p]) {
            let s = board.strength[p][hand];
            strength[p] = Some(s);
            if !steps[..different].contains(&s) {
                steps[different] = s;
                different += 1;
            }
        }
        let (strength, steps) = (&strength[..row.len()], &mut steps[..different]);
        steps.sort_unstable();
        let code = code_of(&std::array::from_fn::<_, { MAX_PLAYERS - 1 }, _>(|p| {
            strength.get(p).copied().flatten().map(u32::from)
        }));
        orders
            .entry(code)
            .or_insert_with(|| Order::new(strength, steps, hands))
            .add(board, steps);
    }
    orders.into_values().collect()
}

/// What an end with the payoffs `table` is worth to each player, summed over the boards, for every set of hands: in each row of sets, a part for each
/// player. The payoffs come in once the boards of a row are counted, so the sums are as exact as their last step.
pub(super) fn count_worth(counting: &Counting, folded: &[bool], table: &[f32]) -> Vec<f32> {
    let (players, last) = (folded.len(), folded.len() - 1);
    let hands = counting.hand_cards[last].len();
    let others: Vec<usize> = (0..last).collect();
    let mut worth = vec![0f32; players * counting.sets()];
    let mut rows: Vec<Option<&mut [f32]>> =
        worth.chunks_exact_mut(players * hands).map(Some).collect();
    let dealt: Vec<(usize, u64, &mut [f32])> = counting
        .sets_of(&others)
        .into_iter()
        .map(|(at, held)| {
            (
                at,
                held,
                rows[at / hands]
                    .take()
                    .expect("a row for each set of the others' hands"),
            )
        })
        .collect();
    dealt.into_par_iter().for_each(|(at, held, worth)| {
        let row: Vec<usize> = others
            .iter()
            .map(|&p| at / counting.step(p) % counting.hand_cards[p].len())
            .collect();
        for order in orders_of_row(counting, &row, held, folded) {
            let pays = order.pays(folded, table);
            for hand in (0..hands).filter(|&hand| counting.hand_cards[last][hand] & held == 0) {
                let boards = order.boards_at(hand);
                for (p, pays) in pays[..players].iter().enumerate() {
                    worth[p * hands + hand] += boards
                        .iter()
                        .zip(pays)
                        .map(|(boards, pay)| boards * pay)
                        .sum::<f64>() as f32;
                }
            }
        }
    });
    worth
}
