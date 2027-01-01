//! What the all-ins before the river come to, hand against hand against hand, kept between rounds. Nobody has a decision left there, so how often
//! each hand wins does not depend on how anybody plays: it is counted once, over every board ([`Runouts`]), and a round only adds it up by how often
//! the hands come. That takes one step for each set of hands (one hand of every player), where the boards take a showdown each; so it is quicker
//! with few hands, and it is not kept with many, where the tables would also be large ([`Plan::of`]).
//!
//! A table has a number for each set of hands, 0 where two of them share a card. With two players in, three tables say on how many boards the one wins,
//! they tie, and the other wins: they serve every pot those two can play for, and the folded players' hands only take cards away. With more in, a table
//! is what the end is worth to one player: one for each payoff.
//!
//! Start at [`Plan::of`] (what is kept), then [`Waiting::new`] (the counting) and [`Waiting::worth`] (a round's sum). Bunching weights differ from
//! board to board, so with them nothing here is used.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rayon::prelude::*;

use super::payoff::code_of;
use super::runouts::{each_all_in, Runouts, Suits};
use super::solver::River;
use super::tree::{EndKey, Node, MAX_PLAYERS};

/// Most memory the tables of a game take. Those of the starting board come first: they save the most.
pub const MOST_KEPT_BYTES: usize = 64 << 20;

/// Most sets of hands for each board a table stands for: with more a showdown a board is quicker (results/multiway_walk_2027-01-01).
const MOST_SETS_A_BOARD: usize = 1_000;

/// The players, a bit each.
type Players = u16;

/// What is kept of a game: known from its tree and its hands alone, so the same game always keeps the same.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// By the board an all-in waits on: the payoffs there (`TerminalNode::pay`).
    boards: BTreeMap<u64, BTreeSet<u32>>,
    pub bytes: usize,
}

impl Plan {
    /// `start`: the starting board; `hands`: how many each player has.
    pub fn of(root: &Node, start: u64, ends: &[EndKey], hands: &[usize]) -> Plan {
        let mut waiting: BTreeMap<u64, BTreeSet<u32>> = BTreeMap::new();
        each_all_in(root, start, &mut |board, pay| {
            waiting.entry(board).or_default().insert(pay);
        });
        let sets: usize = hands.iter().product();
        let bytes = |board: u64, pays: &BTreeSet<u32>| {
            let (pairs, more): (HashSet<_>, HashSet<_>) = pays
                .iter()
                .map(|&pay| called(&ends[pay as usize]))
                .partition(|end| live(&end.folded).count_ones() == 2);
            let pairs: BTreeSet<Players> = pairs.iter().map(|end| live(&end.folded)).collect();
            sets * (pairs.len() * 3 * if one_card(board) { 1 } else { 2 }
                + more.len() * hands.len() * 4)
        };
        let mut plan = Plan::default();
        let boards_to_come = |board: u64| if one_card(board) { 48 } else { 49 * 48 / 2 };
        // The starting board by itself, then every later one or none of them.
        let (first, later): (Vec<_>, Vec<_>) =
            waiting.into_iter().partition(|(board, _)| *board == start);
        for group in [first, later] {
            let more: usize = group.iter().map(|(board, pays)| bytes(*board, pays)).sum();
            if group
                .iter()
                .all(|(board, _)| sets <= MOST_SETS_A_BOARD * boards_to_come(*board))
                && plan.bytes + more <= MOST_KEPT_BYTES
            {
                plan.bytes += more;
                plan.boards.extend(group);
            }
        }
        plan
    }

    pub fn has(&self, board: u64) -> bool {
        self.boards.contains_key(&board)
    }

    /// Counts everything the plan keeps.
    pub fn count(&self, game: &Given) -> HashMap<u64, Waiting> {
        self.boards
            .par_iter()
            .map(|(&board, pays)| (board, Waiting::new(game, board, pays)))
            .collect()
    }
}

/// What the tables are counted from: fields of `solver::Ctx`.
pub struct Given<'a> {
    pub hands: &'a [Vec<u16>],
    pub rivers: &'a [River],
    pub runouts: &'a HashMap<u64, Runouts>,
    pub suits: &'a Suits,
    pub payoffs: &'a [Vec<f32>],
    pub folded: &'a [Vec<bool>],
}

fn one_card(board: u64) -> bool {
    board.count_ones() == 4
}

/// `end` with what nobody called taken back: two ends that differ only in that pay the same. (For the size of the tables. Which payoffs share one is
/// seen from the payoffs themselves.)
fn called(end: &EndKey) -> EndKey {
    let mut by_size = end.invested.clone();
    by_size.sort_unstable();
    let most = by_size[by_size.len() - 2];
    EndKey {
        invested: end.invested.iter().map(|&x| x.min(most)).collect(),
        folded: end.folded.clone(),
    }
}

fn live(folded: &[bool]) -> Players {
    folded
        .iter()
        .enumerate()
        .fold(0, |bits, (p, folded)| bits | (!folded as Players) << p)
}

/// On how many boards: at most 48 with one card to come, 1,176 with two.
enum Boards {
    Small(Vec<u8>),
    Large(Vec<u16>),
}

/// The all-ins that wait on one board.
pub struct Waiting {
    /// By the two players in: the boards where the first of them wins, they tie, the second wins.
    pairs: HashMap<Players, [Boards; 3]>,
    /// More than two in: what it is worth (`count_worth`), and which of these belongs to each payoff (`TerminalNode::pay`).
    worths: Vec<Vec<f32>>,
    worth_of: HashMap<u32, usize>,
    /// How likely one order of one board is.
    chance: f64,
}

/// One board an all-in can end on.
struct Dealt {
    /// The cards that came.
    cards: u64,
    /// `[player][hand]`: how strong it is there.
    strength: Vec<Vec<u16>>,
    /// Of the last player's hands: 1, or 0 where one of the cards is in it.
    free: Vec<u16>,
}

/// The sets of hands a table runs through: every hand of every player but the last, and the last player's hands as a row.
struct Sets {
    /// `[player][hand]`: its cards.
    cards: Vec<Vec<u64>>,
}

impl Sets {
    fn row(&self) -> usize {
        self.cards.last().map_or(0, Vec::len)
    }

    fn rows(&self) -> usize {
        self.cards[..self.cards.len() - 1]
            .iter()
            .map(Vec::len)
            .product()
    }

    /// The hands of every player but the last in row `at`, and their cards; `None` where two share one.
    fn at(&self, mut at: usize, hands: &mut [usize]) -> Option<u64> {
        for (h, cards) in hands.iter_mut().zip(&self.cards).rev() {
            *h = at % cards.len();
            at /= cards.len();
        }
        hands
            .iter()
            .zip(&self.cards)
            .try_fold(0, |all, (&h, cards)| {
                (all & cards[h] == 0).then_some(all | cards[h])
            })
    }
}

impl Waiting {
    fn new(game: &Given, board: u64, pays: &BTreeSet<u32>) -> Waiting {
        let of_hand = super::showdown::combo_cards_table();
        let cards = game
            .hands
            .iter()
            .map(|hands| {
                hands
                    .iter()
                    .map(|&c| 1 << of_hand[c as usize].0 | 1 << of_hand[c as usize].1)
                    .collect()
            })
            .collect();
        let sets = Sets { cards };
        let mut dealt = vec![];
        game.runouts[&board].each_board(|end, renaming| {
            let strength = &game.rivers[end.river as usize].strength;
            let cards = game.suits.cards_back(renaming, end.board & !board);
            dealt.push(Dealt {
                cards,
                free: sets
                    .cards
                    .last()
                    .expect("players")
                    .iter()
                    .map(|hand| (hand & cards == 0) as u16)
                    .collect(),
                strength: (0..game.hands.len())
                    .map(|p| {
                        game.suits
                            .hands(renaming, p)
                            .iter()
                            .map(|&h| strength[game.hands[p][h as usize] as usize])
                            .collect()
                    })
                    .collect(),
            });
        });
        let (mut pairs, mut different, mut worth_of) = (BTreeSet::new(), vec![], HashMap::new());
        for &pay in pays {
            let (folded, table) = (&game.folded[pay as usize], &game.payoffs[pay as usize]);
            if live(folded).count_ones() == 2 {
                pairs.insert(live(folded));
                continue;
            }
            let at = different
                .iter()
                .position(|d| *d == (folded, table))
                .unwrap_or_else(|| {
                    different.push((folded, table));
                    different.len() - 1
                });
            worth_of.insert(pay, at);
        }
        let players = game.hands.len() as u32;
        Waiting {
            pairs: pairs
                .into_par_iter()
                .map(|pair| (pair, count_pair(&sets, &dealt, pair, one_card(board))))
                .collect(),
            worths: different
                .iter()
                .map(|(folded, table)| count_worth(&sets, &dealt, folded, table))
                .collect(),
            worth_of,
            chance: (board.count_ones()..5)
                .map(|cards| (5 - cards) as f64 / (52 - cards - 2 * players) as f64)
                .product(),
        }
    }

    /// What an all-in with the payoffs `pay` is worth to `trav` by hand, into `out`. `folded`, `table`: who has folded there, and the payoffs;
    /// `reach`: how often each player's hands come there.
    pub fn worth(
        &self,
        pay: u32,
        folded: &[bool],
        table: &[f32],
        trav: usize,
        reach: &[&[f32]],
        out: &mut [f32],
    ) {
        let n = folded.len();
        let mut sum = vec![0f64; out.len()];
        let live: Vec<usize> = (0..n).filter(|&p| !folded[p]).collect();
        if let [x, y] = live[..] {
            let pays = [(2, 1), (1, 1), (1, 2)].map(|(a, b)| {
                let mut strength = vec![None; n];
                (strength[x], strength[y]) = (Some(a), Some(b));
                table[code_of(&strength) * n + trav]
            });
            match &self.pairs[&(1 << x | 1 << y)] {
                [Boards::Small(win), Boards::Small(tie), Boards::Small(lose)] => {
                    add_pair(reach, trav, pays, [win, tie, lose], &mut sum)
                }
                [Boards::Large(win), Boards::Large(tie), Boards::Large(lose)] => {
                    add_pair(reach, trav, pays, [win, tie, lose], &mut sum)
                }
                _ => unreachable!("three tables of one kind"),
            }
        } else {
            let row = reach[n - 1].len();
            let rows = self.worths[self.worth_of[&pay]]
                .chunks_exact(n * row)
                .map(|sets| &sets[trav * row..(trav + 1) * row]);
            add(reach, trav, rows, |row, k| row[k], &mut sum);
        }
        out.iter_mut()
            .zip(sum)
            .for_each(|(o, s)| *o = (s * self.chance) as f32);
    }
}

/// The boards where the first of `pair` wins, they tie, the second wins, for every set of hands. For the hands of the two, each outcome's boards are
/// counted once by the cards on them; the cards the others hold are then taken out: those with the one, those with the other, and the one with both back in.
fn count_pair(sets: &Sets, dealt: &[Dealt], pair: Players, one_card: bool) -> [Boards; 3] {
    const ALL: usize = 52;
    /// Of one outcome: boards in all and with a card, and whether the board of two cards is one.
    #[derive(Clone)]
    struct Seen {
        with: [i32; ALL + 1],
        both: Vec<u8>,
    }
    let n = sets.cards.len();
    let (x, y) = (
        pair.trailing_zeros() as usize,
        (Players::BITS - 1 - pair.leading_zeros()) as usize,
    );
    let others: Vec<usize> = (0..n).filter(|&p| p != x && p != y).collect();
    let (row, rows) = (sets.row(), sets.rows());
    // How far apart two neighbours of a player's hands stand in a table.
    let step = |p: usize| sets.cards[p + 1..].iter().map(Vec::len).product::<usize>();
    let other_sets: Vec<(usize, u64)> = others.iter().fold(vec![(0, 0)], |sets_so_far, &p| {
        sets_so_far
            .iter()
            .flat_map(|&(at, held)| {
                sets.cards[p]
                    .iter()
                    .enumerate()
                    .filter(move |(_, &c)| c & held == 0)
                    .map(move |(h, &c)| (at + h * step(p), held | c))
            })
            .collect()
    });
    let mut tables = [
        vec![0u16; row * rows],
        vec![0u16; row * rows],
        vec![0u16; row * rows],
    ];
    let mut seen = vec![
        Seen {
            with: [0; ALL + 1],
            both: vec![0; ALL * ALL]
        };
        3
    ];
    for (hx, &cx) in sets.cards[x].iter().enumerate() {
        for (hy, &cy) in sets.cards[y]
            .iter()
            .enumerate()
            .filter(|(_, &cy)| cy & cx == 0)
        {
            for s in &mut seen {
                s.with.fill(0);
                if !one_card {
                    s.both.fill(0);
                }
            }
            for d in dealt.iter().filter(|d| d.cards & (cx | cy) == 0) {
                // (The second weaker, as strong, stronger.)
                let s = &mut seen[(d.strength[y][hy].cmp(&d.strength[x][hx]) as i8 + 1) as usize];
                let (a, b) = (
                    d.cards.trailing_zeros() as usize,
                    63 - d.cards.leading_zeros() as usize,
                );
                s.with[ALL] += 1;
                s.with[a] += 1;
                if a != b {
                    s.with[b] += 1;
                    s.both[a * ALL + b] = 1;
                }
            }
            let start = hx * step(x) + hy * step(y);
            for &(at, held) in other_sets.iter().filter(|(_, held)| held & (cx | cy) == 0) {
                for (table, s) in tables.iter_mut().zip(&seen) {
                    let mut left = s.with[ALL];
                    let mut rest = held;
                    while rest != 0 {
                        let a = rest.trailing_zeros() as usize;
                        rest &= rest - 1;
                        left -= s.with[a];
                        let mut later = rest;
                        while later != 0 {
                            left += s.both[a * ALL + later.trailing_zeros() as usize] as i32;
                            later &= later - 1;
                        }
                    }
                    table[start + at] = left as u16;
                }
            }
        }
    }
    tables.map(|t| {
        if one_card {
            Boards::Small(t.into_iter().map(|x| x as u8).collect())
        } else {
            Boards::Large(t)
        }
    })
}

/// What an end with the payoffs `table` is worth to each player, summed over the boards, for every set of hands: in each row of sets, a part for each
/// player. For the others' hands of a row, and for each order those can have, it is counted on how many boards the last player's hand stands at least so
/// high among them; the payoffs come in once at the end.
fn count_worth(sets: &Sets, dealt: &[Dealt], folded: &[bool], table: &[f32]) -> Vec<f32> {
    /// Where the last player's hand can stand among the others': below them all, as strong as the weakest, above it ...
    const PLACES: usize = 2 * (MAX_PLAYERS - 1) + 1;
    /// The boards where the others' hands have one order.
    struct Order {
        /// Of each player but the last still in: the place where the last one's hand is as strong.
        others: [Option<u32>; MAX_PLAYERS],
        /// How many of the places there are.
        places: usize,
        /// `[place * row + hand]`: on how many boards the hand stands there or higher.
        at_least: Vec<u16>,
    }
    let n = sets.cards.len();
    let (row, last) = (sets.row(), n - 1);
    let mut out = vec![0f32; n * row * sets.rows()];
    out.par_chunks_mut(n * row)
        .enumerate()
        .for_each(|(at, out)| {
            let mut hands = [0; MAX_PLAYERS - 1];
            let Some(held) = sets.at(at, &mut hands[..last]) else {
                return;
            };
            let mut orders: BTreeMap<usize, Order> = BTreeMap::new();
            for d in dealt.iter().filter(|d| d.cards & held == 0) {
                let mut strength = [None; MAX_PLAYERS - 1];
                let (mut steps, mut count) = ([0u16; MAX_PLAYERS - 1], 0);
                for p in (0..last).filter(|&p| !folded[p]) {
                    let s = d.strength[p][hands[p]];
                    strength[p] = Some(s as u32);
                    if !steps[..count].contains(&s) {
                        steps[count] = s;
                        count += 1;
                    }
                }
                let steps = &mut steps[..count];
                steps.sort_unstable();
                let order = orders.entry(code_of(&strength[..last])).or_insert_with(|| {
                    let mut others = [None; MAX_PLAYERS];
                    for (to, s) in others.iter_mut().zip(strength) {
                        *to = s.map(|s| {
                            2 * steps
                                .iter()
                                .position(|&x| x as u32 == s)
                                .expect("one of them") as u32
                                + 1
                        });
                    }
                    let places = 2 * steps.len() + 1;
                    Order {
                        others,
                        places,
                        at_least: vec![0; places * row],
                    }
                });
                let (dealt, above) = order.at_least.split_at_mut(row);
                dealt
                    .iter_mut()
                    .zip(&d.free)
                    .for_each(|(count, &free)| *count += free);
                for (&x, rows) in steps.iter().zip(above.chunks_exact_mut(2 * row)) {
                    let (as_strong, stronger) = rows.split_at_mut(row);
                    for (((a, b), &s), &free) in as_strong
                        .iter_mut()
                        .zip(stronger)
                        .zip(&d.strength[last])
                        .zip(&d.free)
                    {
                        *a += free & (s >= x) as u16;
                        *b += free & (s > x) as u16;
                    }
                }
            }
            for order in orders.values() {
                let mut pays = [[0f64; PLACES]; MAX_PLAYERS];
                for place in 0..order.places {
                    let mut all = order.others;
                    all[last] = (!folded[last]).then_some(place as u32);
                    let code = code_of(&all[..n]);
                    pays[..n]
                        .iter_mut()
                        .enumerate()
                        .for_each(|(p, pays)| pays[place] = table[code * n + p] as f64);
                }
                for k in (0..row).filter(|&k| sets.cards[last][k] & held == 0) {
                    let at_least = |place: usize| {
                        order
                            .at_least
                            .get(place * row + k)
                            .map_or(0, |&boards| boards)
                    };
                    let there: [f64; PLACES] =
                        std::array::from_fn(|place| (at_least(place) - at_least(place + 1)) as f64);
                    for (p, pays) in pays[..n].iter().enumerate() {
                        out[p * row + k] += there
                            .iter()
                            .zip(pays)
                            .map(|(boards, pay)| boards * pay)
                            .sum::<f64>() as f32;
                    }
                }
            }
        });
    out
}

fn add_pair<T: Copy + Into<f32>>(
    reach: &[&[f32]],
    trav: usize,
    pays: [f32; 3],
    [win, tie, lose]: [&[T]; 3],
    sum: &mut [f64],
) {
    let row = reach[reach.len() - 1].len();
    let rows = win
        .chunks_exact(row)
        .zip(tie.chunks_exact(row))
        .zip(lose.chunks_exact(row));
    add(
        reach,
        trav,
        rows,
        |((w, t), l), k| pays[0] * w[k].into() + pays[1] * t[k].into() + pays[2] * l[k].into(),
        sum,
    );
}

/// For each hand of `trav`: the sum over the sets of the other players' hands of how often they come times `worth(row, hand of the last player)`.
/// `rows`: the table's, one for each set of hands of all but the last player.
#[inline(always)]
fn add<R: Copy>(
    reach: &[&[f32]],
    trav: usize,
    rows: impl Iterator<Item = R>,
    worth: impl Fn(R, usize) -> f32 + Copy,
    sum: &mut [f64],
) {
    /// Numbers added side by side.
    const WIDE: usize = 16;
    let (last, before) = reach.split_last().expect("players");
    let mut hands = vec![0usize; before.len()];
    for row in rows {
        // How often the hands of the others before the last come together.
        let often: f64 = before
            .iter()
            .zip(&hands)
            .enumerate()
            .filter(|(p, _)| *p != trav)
            .map(|(_, (r, &h))| r[h] as f64)
            .product();
        if often != 0.0 {
            if trav == before.len() {
                sum.iter_mut()
                    .enumerate()
                    .for_each(|(k, s)| *s += often * worth(row, k) as f64);
            } else {
                let mut wide = [0f32; WIDE];
                let whole = last.len() / WIDE * WIDE;
                for at in (0..whole).step_by(WIDE) {
                    for (i, w) in wide.iter_mut().enumerate() {
                        *w += last[at + i] * worth(row, at + i);
                    }
                }
                let rest: f64 = (whole..last.len())
                    .map(|k| (last[k] * worth(row, k)) as f64)
                    .sum();
                sum[hands[trav]] += often * (wide.iter().map(|&x| x as f64).sum::<f64>() + rest);
            }
        }
        for (h, r) in hands.iter_mut().zip(before).rev() {
            *h += 1;
            if *h < r.len() {
                break;
            }
            *h = 0;
        }
    }
}
