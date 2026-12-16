//! Rule-based abstractions after a fixed board: "strict", "balanced" and
//! "relaxed".
//!
//! Ported from HRC class `ov` (the tables) and the rule classes: `os` with
//! `ow` (strict), `ox` and `oA` (flop balanced and relaxed), `oz` and `oC`
//! (turn), `oy` (river balanced), and `oB` (river relaxed); `ot` is the key
//! they produce and `ou` their interface.
//!
//! A rule turns (boards, hole cards) into a key of a few 64-bit numbers;
//! hands with equal keys share a bucket. Every key starts with the runout
//! (the cards dealt after the fixed board, in canonical suits), so buckets
//! are never shared between runouts. "Strict" then keeps the hole cards
//! exactly, up to suit symmetry. The others keep a card exactly only while
//! its suit matters for a flush and otherwise just count its rank:
//!
//! | Street | Balanced | Relaxed |
//! |---|---|---|
//! | flop | exact in a suit with 2+ flop cards, and the lower card of a suited hand in a suit with 1 | exact in a suit with 2+ flop cards; that lower card is only counted apart |
//! | turn | exact in a suit with 2+ board cards; ranks counted apart for suits that had 1 flop card | exact in a suit with 2+ board cards |
//! | river | exact in a suit that had 2+ cards on the turn | exact in a suit with 3+ board cards, and the lower card of a suited hand in a suit that had 2 on the turn; the river card keeps its suit only if that suit had 2+ on the turn |

use super::{check_ranges, has_prefix, iso, lookup, Ranges, StreetAbstraction};
use crate::cards::CardSet;
use crate::hands::{combos, NUM_COMBOS};
use std::collections::HashMap;

/// What a rule keeps of a hand (HRC interface `ou`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// `ow`: hole cards exactly, up to suit symmetry. Any street.
    Strict,
    /// `ox`
    FlopBalanced,
    /// `oA`
    FlopRelaxed,
    /// `oz`
    TurnBalanced,
    /// `oC`
    TurnRelaxed,
    /// `oy`
    RiverBalanced,
    /// `oB`
    RiverRelaxed,
    /// `oB` with the suit of the river card in canonical suits, like the
    /// rest of the key. HRC adds the suit as dealt, so runouts that are the
    /// same up to suits (flop AhAd7c: turn 2h river 9h, turn 2d river 9d)
    /// get different buckets; this one shares them. Not HRC's rule: a
    /// calculation records which of the two it uses (see
    /// [`super::RiverSuits`]).
    RiverRelaxedCanonical,
}

/// A bucket key (HRC `ot`): compared like `Arrays.compare(long[], long[])`.
/// All keys of one rule have the same length, so unused entries stay 0.
type Key = [i64; 4];

/// Visits the hole cards lowest first, as HRC's loops do, with
/// `put(card, remaining, rank)`: `remaining` is the cards not yet done
/// (this one included) and `rank` the unit a rule adds when it only counts
/// the card's rank.
fn split(mut combo: u64, mut put: impl FnMut(usize, u64, u64)) {
    while combo != 0 {
        let card = combo.trailing_zeros() as usize;
        put(card, combo, 1u64 << (card - card % 4));
        combo ^= 1u64 << card;
    }
}

fn count(set: u64, suit: usize) -> u32 {
    (set & iso::SUIT_MASKS[suit]).count_ones()
}

impl Rule {
    /// The rule of a settings id on a street (1 flop, 2 turn, 3 river), as
    /// `qa` picks it.
    pub fn for_id(id: &str, street: usize) -> Option<Rule> {
        match (id, street) {
            ("strict", 1..=3) => Some(Rule::Strict),
            ("balanced", 1) => Some(Rule::FlopBalanced),
            ("relaxed", 1) => Some(Rule::FlopRelaxed),
            ("balanced", 2) => Some(Rule::TurnBalanced),
            ("relaxed", 2) => Some(Rule::TurnRelaxed),
            ("balanced", 3) => Some(Rule::RiverBalanced),
            ("relaxed", 3) => Some(Rule::RiverRelaxed),
            _ => None,
        }
    }

    /// The key of hole cards `combo` on `boards`, which continue `prefix`
    /// (`ou.a(long[], long)`); `prefix_order` is the suit order of the
    /// prefix.
    fn key(self, prefix: &[CardSet], prefix_order: &[i32; 4], boards: &[CardSet], combo: u64) -> Result<Key, String> {
        if combo.count_ones() != 2 {
            return Err("a hand is two cards".into());
        }
        // The river of "relaxed" is not part of the canonical runout.
        let relaxed_river = matches!(self, Rule::RiverRelaxed | Rule::RiverRelaxedCanonical);
        let runout_end = if relaxed_river {
            if boards.len() < 4 {
                return Err("the river rule needs all four boards".into());
            }
            boards.len() - 1
        } else {
            boards.len()
        };
        let mut runout = 0i64;
        let mut order = *prefix_order;
        let mut last = *prefix.last().ok_or("no board")?;
        for &board in boards.iter().take(runout_end).skip(prefix.len()) {
            runout = 52 * runout + iso::canonical_with(&order, board ^ last).trailing_zeros() as i64;
            order = iso::refine_order(board, &order);
            last = board;
        }
        if relaxed_river {
            // The river card: its rank, and its suit only if that suit had
            // two cards on the turn. HRC adds the suit as dealt; the
            // canonical rule names it in the suit order of the turn, as the
            // hole cards are named below.
            let card = (boards[3] ^ boards[2]).trailing_zeros() as i64;
            let suit = (card % 4) as usize;
            runout = 52 * runout + card - suit as i64;
            if count(boards[2], suit) >= 2 {
                let named = if self == Rule::RiverRelaxedCanonical {
                    (iso::canonical_with(&order, 1u64 << card).trailing_zeros() % 4) as usize
                } else {
                    suit
                };
                runout += 1i64 << (named + 32);
            }
        }
        let combo = iso::canonical_with(&order, combo);
        let board = |i: usize| iso::canonical_with(&order, boards[i]);
        let n = boards.len();
        let (mut exact, mut a, mut b) = (0u64, 0u64, 0u64);
        match self {
            Rule::Strict => return Ok([runout, combo as i64, 0, 0]),
            Rule::FlopBalanced => {
                if n != 2 {
                    return Err("the flop rule needs the boards up to the flop".into());
                }
                let flop = board(1);
                split(combo, |card, remaining, rank| {
                    let on_flop = count(flop, card % 4);
                    if on_flop <= 1 && (on_flop != 1 || count(remaining, card % 4) != 2) {
                        a += rank;
                    } else {
                        exact |= 1u64 << card;
                    }
                });
                Ok([runout, exact as i64, a as i64, 0])
            }
            Rule::FlopRelaxed => {
                if n != 2 {
                    return Err("the flop rule needs the boards up to the flop".into());
                }
                let flop = board(1);
                split(combo, |card, remaining, rank| {
                    let on_flop = count(flop, card % 4);
                    if on_flop > 1 {
                        exact |= 1u64 << card;
                    } else if on_flop == 1 && count(remaining, card % 4) == 2 {
                        a += rank;
                    } else {
                        b += rank;
                    }
                });
                Ok([runout, exact as i64, a as i64, b as i64])
            }
            Rule::TurnBalanced => {
                if n != 3 {
                    return Err("the turn rule needs the boards up to the turn".into());
                }
                let (flop, turn) = (board(1), board(2));
                split(combo, |card, _, rank| {
                    if count(turn, card % 4) > 1 {
                        exact |= 1u64 << card;
                    } else if count(flop, card % 4) == 1 {
                        a += rank;
                    } else {
                        b += rank;
                    }
                });
                Ok([runout, exact as i64, a as i64, b as i64])
            }
            Rule::TurnRelaxed | Rule::RiverBalanced => {
                if (self == Rule::TurnRelaxed && n != 3) || (self == Rule::RiverBalanced && n < 4) {
                    return Err("the rule does not fit the number of boards".into());
                }
                let turn = board(2);
                split(combo, |card, _, rank| {
                    if count(turn, card % 4) > 1 {
                        exact |= 1u64 << card;
                    } else {
                        a += rank;
                    }
                });
                Ok([runout, exact as i64, a as i64, 0])
            }
            Rule::RiverRelaxed | Rule::RiverRelaxedCanonical => {
                let (turn, river) = (board(2), board(3));
                split(combo, |card, remaining, rank| {
                    if count(river, card % 4) <= 2 && (count(turn, card % 4) != 2 || count(remaining, card % 4) != 2) {
                        a += rank;
                    } else {
                        exact |= 1u64 << card;
                    }
                });
                Ok([runout, exact as i64, a as i64, 0])
            }
        }
    }
}

/// A rule-based abstraction of one street after a fixed board (HRC `ov`).
///
/// It covers every way the board can run out from the fixed board to its
/// street, and numbers the buckets separately for each player: only buckets
/// that a hand of the player's range can fall into are counted.
pub struct RuleAbstraction {
    rule: Rule,
    prefix: Vec<CardSet>,
    /// Streets from the fixed board to this one, counting both (HRC's
    /// field `c`): 1 if this street's board is the fixed one.
    depth: usize,
    /// `[runout][combo]`: the bucket before per-player renumbering, -1 for a
    /// blocked combo. The runout index is the cards dealt after the fixed
    /// board in base 52; `None` for an impossible runout.
    tables: Vec<Option<Vec<i32>>>,
    players: Vec<Option<PlayerBuckets>>,
}

struct PlayerBuckets {
    in_range: Vec<bool>,
    /// The player's bucket for each bucket of `tables`, or -1.
    renumber: Vec<i32>,
    count: usize,
}

impl RuleAbstraction {
    /// `prefix`: the cumulative boards that are fixed, from `[0, flop]` on;
    /// `street`: 1 flop, 2 turn, 3 river, not before the last fixed board.
    /// (HRC's constructor takes `street + 1`.)
    pub fn new(prefix: &[CardSet], street: usize, rule: Rule, ranges: &Ranges) -> Result<Self, String> {
        if prefix.len() < 2 || prefix[1].count_ones() != 3 {
            return Err("a rule abstraction needs a fixed flop".into());
        }
        if street > 3 {
            return Err(format!("no street {street}"));
        }
        check_ranges(ranges)?;
        let depth = (street + 2).saturating_sub(prefix.len()).max(1);
        let prefix_order = iso::boards_order(prefix);
        let combo_cards = &combos().cards;

        // Pass 1: the key of every hand on every runout, numbered as found.
        let mut tables: Vec<Option<Vec<i32>>> = vec![None; 52usize.pow(depth as u32 - 1)];
        let mut found: HashMap<Key, i32> = HashMap::new();
        let mut error = None;
        let mut boards = prefix.to_vec();
        each_runout(&mut boards, depth - 1, &mut |boards: &[CardSet]| {
            let Ok(index) = runout_index(prefix, depth, boards) else { return };
            let board = boards[boards.len() - 1];
            let mut table = vec![-1; NUM_COMBOS];
            for (combo, entry) in table.iter_mut().enumerate() {
                if board & combo_cards[combo] == 0 {
                    match rule.key(prefix, &prefix_order, boards, combo_cards[combo]) {
                        Ok(key) => {
                            let next = found.len() as i32;
                            *entry = *found.entry(key).or_insert(next);
                        }
                        Err(e) => error = Some(e),
                    }
                }
            }
            tables[index] = Some(table);
        });
        if let Some(e) = error {
            return Err(e);
        }
        // HRC numbers the keys in sorted order.
        let mut sorted: Vec<(Key, i32)> = found.into_iter().collect();
        sorted.sort_unstable();
        let mut position = vec![0i32; sorted.len()];
        for (i, &(_, provisional)) in sorted.iter().enumerate() {
            position[provisional as usize] = i as i32;
        }
        for table in tables.iter_mut().flatten() {
            for entry in table.iter_mut().filter(|e| **e >= 0) {
                *entry = position[*entry as usize];
            }
        }

        // Pass 2: per player, the buckets its range reaches, renumbered.
        let players = ranges
            .iter()
            .map(|range| {
                let range = range.as_ref()?;
                let in_range: Vec<bool> = range.iter().map(|&w| w > 0.0).collect();
                let mut renumber = vec![-1i32; sorted.len()];
                for table in tables.iter().flatten() {
                    for (combo, &bucket) in table.iter().enumerate() {
                        if in_range[combo] && bucket >= 0 {
                            renumber[bucket as usize] = 0;
                        }
                    }
                }
                let mut count = 0;
                for r in renumber.iter_mut().filter(|r| **r == 0) {
                    *r = count as i32;
                    count += 1;
                }
                Some(PlayerBuckets { in_range, renumber, count })
            })
            .collect();
        Ok(RuleAbstraction { rule, prefix: prefix.to_vec(), depth, tables, players })
    }

    /// The table of the runout in `boards` (`ov.a(long[])` returning int).
    fn table(&self, boards: &[CardSet]) -> Result<Option<&Vec<i32>>, String> {
        if !has_prefix(boards, &self.prefix) {
            return Err("the boards do not continue the fixed board".into());
        }
        let index = runout_index(&self.prefix, self.depth, boards)?;
        Ok(self.tables.get(index).ok_or("no such runout")?.as_ref())
    }
}

/// Calls `visit` with `boards` extended by every sequence of `cards` more
/// cards (`ov.a(long[], int, Consumer)`).
fn each_runout(boards: &mut Vec<CardSet>, cards: usize, visit: &mut impl FnMut(&[CardSet])) {
    if cards == 0 {
        visit(boards);
        return;
    }
    let board = boards[boards.len() - 1];
    for card in 0..52 {
        if board & (1u64 << card) == 0 {
            boards.push(board | 1u64 << card);
            each_runout(boards, cards - 1, visit);
            boards.pop();
        }
    }
}

/// The cards dealt after the prefix, in base 52.
fn runout_index(prefix: &[CardSet], depth: usize, boards: &[CardSet]) -> Result<usize, String> {
    let mut index = 0;
    let mut last = prefix[prefix.len() - 1];
    for i in 0..depth - 1 {
        let board = *boards.get(prefix.len() + i).ok_or("the boards end before this street")?;
        let card = (last ^ board).trailing_zeros() as usize;
        if card >= 52 {
            return Err("no card was dealt".into());
        }
        index = index * 52 + card;
        last = board;
    }
    Ok(index)
}

impl StreetAbstraction for RuleAbstraction {
    fn heap_bytes(&self) -> usize {
        let players = self.players.iter().flatten().map(|p| p.in_range.capacity() + p.renumber.capacity() * std::mem::size_of::<i32>());
        super::tables_bytes(&self.tables)
            + self.players.capacity() * std::mem::size_of::<Option<PlayerBuckets>>()
            + players.sum::<usize>()
    }

    fn street(&self) -> usize {
        self.prefix.len()
    }

    fn num_buckets(&self) -> i32 {
        -1
    }

    fn player_buckets(&self, player: usize) -> usize {
        self.players.get(player).and_then(|p| p.as_ref()).map_or(0, |p| p.count)
    }

    fn is_shared(&self) -> bool {
        false
    }

    fn id(&self) -> Option<&str> {
        None
    }

    fn canonical_river(&self) -> bool {
        self.rule == Rule::RiverRelaxedCanonical
    }

    fn fill_hand_buckets(&self, hands: &[i32], boards: &[CardSet], out: &mut [i32]) -> Result<bool, String> {
        if !has_prefix(boards, &self.prefix) {
            return Err("the boards do not continue the fixed board".into());
        }
        for (player, (o, &hand)) in out.iter_mut().zip(hands).enumerate() {
            let p = self.players.get(player).ok_or_else(|| format!("no player {player}"))?;
            *o = match (p, if p.is_some() { self.table(boards)? } else { None }) {
                (Some(p), Some(table)) => {
                    let bucket = lookup(table, hand)?;
                    if bucket >= 0 && p.in_range[hand as usize] {
                        p.renumber[bucket as usize]
                    } else {
                        -1
                    }
                }
                _ => -1,
            };
        }
        Ok(true)
    }

    fn combo_buckets(&self, boards: &[CardSet], player: usize) -> Result<Option<Vec<i32>>, String> {
        if !has_prefix(boards, &self.prefix) {
            return Err("the boards do not continue the fixed board".into());
        }
        let Some(p) = self.players.get(player).ok_or_else(|| format!("no player {player}"))? else {
            return Ok(None);
        };
        let Some(table) = self.table(boards)? else { return Ok(None) };
        let bucket = |(combo, &b): (usize, &i32)| if b >= 0 && p.in_range[combo] { p.renumber[b as usize] } else { -1 };
        Ok(Some(table.iter().enumerate().map(bucket).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_cards;
    use crate::hands::combo_index;

    fn hand(s: &str) -> i32 {
        let set = parse_cards(s).unwrap();
        combo_index(63 - set.leading_zeros() as u8, set.trailing_zeros() as u8) as i32
    }

    /// The examples of HRC's help text for the turn: on As 9c 7h 3c,
    /// "balanced" has 5s6h and 5s6s in one bucket but not 5h6s and 5h6d,
    /// and "relaxed" only tracks clubs.
    #[test]
    fn turn_rules_merge_what_hrc_says() {
        let flop = parse_cards("As9c7h").unwrap();
        let turn = flop | parse_cards("3c").unwrap();
        let all = vec![Some(vec![1.0; NUM_COMBOS])];
        let boards = [0, flop, turn, 0];
        let bucket = |a: &RuleAbstraction, h: &str| a.hand_buckets(&[hand(h)], &boards).unwrap().unwrap()[0];
        let new = |rule| RuleAbstraction::new(&[0, flop, turn], 2, rule, &all).unwrap();
        let (strict, balanced, relaxed) = (new(Rule::Strict), new(Rule::TurnBalanced), new(Rule::TurnRelaxed));
        assert_ne!(bucket(&strict, "5s6h"), bucket(&strict, "5s6s"));
        assert_eq!(bucket(&balanced, "5s6h"), bucket(&balanced, "5s6s"));
        assert_ne!(bucket(&balanced, "5h6s"), bucket(&balanced, "5h6d"));
        assert_eq!(bucket(&relaxed, "5h6s"), bucket(&relaxed, "5h6d"));
        assert_ne!(bucket(&relaxed, "5c6s"), bucket(&relaxed, "5h6d"));
        assert_eq!(bucket(&strict, "As2d"), -1);
        let (s, b, r) = (strict.player_buckets(0), balanced.player_buckets(0), relaxed.player_buckets(0));
        assert!(s > b && b > r && r > 0, "{s} {b} {r}");
        assert_eq!(strict.player_buckets(1), 0);
    }

    #[test]
    fn buckets_are_numbered_over_the_range() {
        let flop = parse_cards("Kd8d3c").unwrap();
        let mut range = vec![0.0; NUM_COMBOS];
        for h in ["AdQd", "AhQh", "AsQs", "7c7d"] {
            range[hand(h) as usize] = 0.5;
        }
        let a = RuleAbstraction::new(&[0, flop], 1, Rule::Strict, &[None, Some(range)]).unwrap();
        // AhQh and AsQs are the same hand on this flop.
        assert_eq!(a.player_buckets(1), 3);
        assert_eq!(a.player_buckets(0), 0);
        let boards = [0, flop, 0, 0];
        let b = a.hand_buckets(&[hand("AdQd"), hand("AhQh")], &boards).unwrap().unwrap();
        assert_eq!(b[0], -1);
        assert!(b[1] >= 0);
        assert_eq!(a.combo_buckets(&boards, 0).unwrap(), None);
        let table = a.combo_buckets(&boards, 1).unwrap().unwrap();
        assert_eq!(table.iter().filter(|&&x| x >= 0).count(), 4);
        assert_eq!(table[hand("AsQs") as usize], b[1]);
        assert!(a.hand_buckets(&[0, 0], &[0, flop ^ 3, 0, 0]).is_err());
    }
}
