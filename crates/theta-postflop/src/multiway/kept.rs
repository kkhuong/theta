//! What the all-ins before the river come to, hand against hand against hand, kept between rounds. Nobody has a decision left there, so how often
//! each hand wins does not depend on how anybody plays: it is counted once, over every board ([`Runouts`]), and a round only adds it up by how often
//! the hands come. That takes one step for each set of hands (one hand of every player), where the boards take a showdown each; so it is quicker
//! with few hands, and it is not kept with many, where the tables would also be large ([`Plan::of`]).
//!
//! A table has a number for each set of hands, 0 where two of them share a card. With two players in, three tables say on how many boards the one wins,
//! they tie, and the other wins: they serve every pot those two can play for, and the folded players' hands only take cards away. With more in, a table
//! says what the end is worth to each player, for one payoff.
//!
//! Start at [`Plan::of`] (which tables), then [`KeptAllIns::worth`] (a round's sum). `counting` fills them. Bunching weights differ from board to
//! board, so with them nothing here is used.

mod counting;

use std::collections::{BTreeMap, HashMap};

use rayon::prelude::*;

use self::counting::{count_pair, count_worth, Counting};
use super::payoff::code_of;
use super::runouts::{each_all_in, Runouts, Suits};
use super::solver::{unseen_cards, River};
use super::tree::{EndKey, Node};

/// Most memory the tables of a game take: about what the solver's own numbers take on a flop with middle ranges, so at most about twice the memory there
/// and little beside a wide flop (results/multiway_walk_2027-01-01). Those of the starting board come first: they save the most.
pub const MOST_KEPT_BYTES: usize = 64 << 20;

/// Most sets of hands for each board a table stands for: with more a showdown a board is quicker (results/multiway_walk_2027-01-01).
const MOST_SETS_A_BOARD: usize = 1_000;

/// Players, a bit each.
type Players = u16;

/// A table of a plan.
#[derive(Clone, Debug, PartialEq)]
enum Table {
    /// Of two players in: the boards where the first wins, they tie, the second wins.
    Pair { players_in: Players },
    /// Of an end with more in: what it is worth to each player with the payoffs `pay` (`TerminalNode::pay`).
    Worth { pay: u32 },
}

/// The tables of the all-ins that wait on one board.
#[derive(Clone, Debug)]
struct BoardPlan {
    tables: Vec<Table>,
    /// By the payoffs of an end (`TerminalNode::pay`): its place in `tables`.
    table_of: BTreeMap<u32, usize>,
}

/// What is kept of a game: known from its tree and its hands alone, so the same game always keeps the same.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// By the board an all-in waits on.
    boards: BTreeMap<u64, BoardPlan>,
    pub bytes: usize,
}

impl BoardPlan {
    /// `ends`: every end of the tree, without what nobody called; `pays`: those of the all-ins here.
    fn of(ends: &[EndKey], pays: &[u32]) -> BoardPlan {
        let mut plan = BoardPlan {
            tables: vec![],
            table_of: BTreeMap::new(),
        };
        let mut worth_of: HashMap<&EndKey, u32> = HashMap::new();
        for &pay in pays {
            let end = &ends[pay as usize];
            let players_in = players_in(&end.folded);
            let table = if players_in.count_ones() == 2 {
                Table::Pair { players_in }
            } else {
                // (Two ends that differ only in what nobody called pay the same.)
                Table::Worth {
                    pay: *worth_of.entry(end).or_insert(pay),
                }
            };
            let at = plan
                .tables
                .iter()
                .position(|t| *t == table)
                .unwrap_or_else(|| {
                    plan.tables.push(table);
                    plan.tables.len() - 1
                });
            plan.table_of.insert(pay, at);
        }
        plan
    }

    /// The bytes of its tables with so many `sets` of hands.
    fn bytes(&self, board: u64, sets: usize, players: usize) -> usize {
        let count = if one_card_to_come(board) {
            size_of::<u8>()
        } else {
            size_of::<u16>()
        };
        let of_table = |table: &Table| match table {
            Table::Pair { .. } => OUTCOMES * sets * count,
            Table::Worth { .. } => players * sets * size_of::<f32>(),
        };
        self.tables.iter().map(of_table).sum()
    }
}

impl Plan {
    /// `start`: the starting board; `ends`: the tree's, without what nobody called (`PayoffModel::without_uncalled`); `hands`: how many each player has.
    pub fn of(root: &Node, start: u64, ends: &[EndKey], hands: &[usize]) -> Plan {
        let mut waiting: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
        each_all_in(root, start, &mut |board, pay| {
            waiting.entry(board).or_default().push(pay)
        });
        let sets: usize = hands.iter().product();
        let few_enough = |board: u64| sets <= MOST_SETS_A_BOARD * boards_after(board);
        // The starting board by itself, then every later one or none of them.
        let (first, later): (Vec<_>, Vec<_>) = waiting
            .into_iter()
            .map(|(board, pays)| (board, BoardPlan::of(ends, &pays)))
            .partition(|(board, _)| *board == start);
        let mut plan = Plan::default();
        for group in [first, later] {
            let bytes: usize = group
                .iter()
                .map(|(board, tables)| tables.bytes(*board, sets, hands.len()))
                .sum();
            if group.iter().all(|(board, _)| few_enough(*board))
                && plan.bytes + bytes <= MOST_KEPT_BYTES
            {
                plan.bytes += bytes;
                plan.boards.extend(group);
            }
        }
        plan
    }

    pub fn has(&self, board: u64) -> bool {
        self.boards.contains_key(&board)
    }

    /// Fills every table of the plan, by the board its all-ins wait on.
    pub fn count(&self, game: &CountedFrom) -> HashMap<u64, KeptAllIns> {
        self.boards
            .par_iter()
            .map(|(&board, plan)| (board, KeptAllIns::count(game, board, plan)))
            .collect()
    }
}

/// What the tables are counted from: fields of `solver::Ctx`.
pub struct CountedFrom<'a> {
    pub hands: &'a [Vec<u16>],
    pub rivers: &'a [River],
    pub runouts: &'a HashMap<u64, Runouts>,
    pub suits: &'a Suits,
    pub payoffs: &'a [Vec<f32>],
    pub folded: &'a [Vec<bool>],
}

fn one_card_to_come(board: u64) -> bool {
    board.count_ones() == 4
}

/// How many boards of five cards `board` can become.
fn boards_after(board: u64) -> usize {
    if one_card_to_come(board) {
        48
    } else {
        49 * 48 / 2
    }
}

fn players_in(folded: &[bool]) -> Players {
    folded
        .iter()
        .enumerate()
        .fold(0, |bits, (p, folded)| bits | (!folded as Players) << p)
}

/// The first of two players wins, they tie, the second wins.
const OUTCOMES: usize = 3;

/// A counted table.
enum Counted {
    /// On how many boards, by outcome: at most 48 with one card to come.
    PairOfTurn([Vec<u8>; OUTCOMES]),
    /// At most 1,176 with two cards to come.
    PairOfFlop([Vec<u16>; OUTCOMES]),
    /// In each row of sets, a part for each player.
    Worth(Vec<f32>),
}

/// The all-ins that wait on one board.
pub struct KeptAllIns {
    tables: Vec<Counted>,
    table_of: BTreeMap<u32, usize>,
    /// How likely each board is, for given hands.
    chance: f64,
}

impl KeptAllIns {
    fn count(game: &CountedFrom, board: u64, plan: &BoardPlan) -> KeptAllIns {
        let counting = Counting::new(game, board);
        let count = |table: &Table| match *table {
            Table::Pair { players_in } => {
                let boards = count_pair(&counting, players_in);
                if one_card_to_come(board) {
                    Counted::PairOfTurn(
                        boards.map(|table| table.into_iter().map(|boards| boards as u8).collect()),
                    )
                } else {
                    Counted::PairOfFlop(boards)
                }
            }
            Table::Worth { pay } => Counted::Worth(count_worth(
                &counting,
                &game.folded[pay as usize],
                &game.payoffs[pay as usize],
            )),
        };
        let unseen = unseen_cards(board, game.hands.len());
        let boards = if one_card_to_come(board) {
            unseen
        } else {
            unseen * (unseen - 1) / 2
        };
        KeptAllIns {
            tables: plan.tables.par_iter().map(count).collect(),
            table_of: plan.table_of.clone(),
            chance: 1.0 / boards as f64,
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
        let mut sum = vec![0f64; out.len()];
        match &self.tables[self.table_of[&pay]] {
            Counted::PairOfTurn(boards) => add_pair(
                reach,
                trav,
                pays_by_outcome(folded, table, trav),
                boards,
                &mut sum,
            ),
            Counted::PairOfFlop(boards) => add_pair(
                reach,
                trav,
                pays_by_outcome(folded, table, trav),
                boards,
                &mut sum,
            ),
            Counted::Worth(worth) => {
                let (players, row) = (folded.len(), reach[folded.len() - 1].len());
                let rows = worth
                    .chunks_exact(players * row)
                    .map(|sets| &sets[trav * row..(trav + 1) * row]);
                add(reach, trav, rows, |row, hand| row[hand], &mut sum);
            }
        }
        out.iter_mut()
            .zip(sum)
            .for_each(|(o, s)| *o = (s * self.chance) as f32);
    }

    pub fn bytes(&self) -> usize {
        fn all<T>(tables: &[Vec<T>]) -> usize {
            tables
                .iter()
                .map(|table| std::mem::size_of_val(&table[..]))
                .sum()
        }
        let of_table = |table: &Counted| match table {
            Counted::PairOfTurn(boards) => all(boards),
            Counted::PairOfFlop(boards) => all(boards),
            Counted::Worth(worth) => std::mem::size_of_val(&worth[..]),
        };
        self.tables.iter().map(of_table).sum()
    }
}

/// What `trav` gets at an end with two players in, by outcome.
fn pays_by_outcome(folded: &[bool], table: &[f32], trav: usize) -> [f32; OUTCOMES] {
    const WEAKER: u32 = 1;
    const STRONGER: u32 = 2;
    [(STRONGER, WEAKER), (WEAKER, WEAKER), (WEAKER, STRONGER)].map(|(first, second)| {
        let mut strengths = [first, second].into_iter();
        let strength: Vec<Option<u32>> = folded
            .iter()
            .map(|&folded| if folded { None } else { strengths.next() })
            .collect();
        table[code_of(&strength) * folded.len() + trav]
    })
}

fn add_pair<T: Copy + Into<f32>>(
    reach: &[&[f32]],
    trav: usize,
    pays: [f32; OUTCOMES],
    [win, tie, lose]: &[Vec<T>; OUTCOMES],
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
        |((win, tie), lose), hand| {
            pays[0] * win[hand].into() + pays[1] * tie[hand].into() + pays[2] * lose[hand].into()
        },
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
