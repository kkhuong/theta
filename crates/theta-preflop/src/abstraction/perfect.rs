//! Lossless ("perfect") abstractions: hands share a bucket only if they are
//! the same up to renaming suits.
//!
//! Ported from HRC classes `oq` and `or`.

use theta_runtime::err;
use super::BucketError;
use theta_runtime::error::Error;
use super::{check_ranges, dealt_card, has_prefix, iso, lookup, Ranges, StreetAbstraction};
use crate::cards::CardSet;
use crate::hands::{combos, NUM_COMBOS};

/// Lossless buckets for the street after a fixed board, one table per card
/// that can come (HRC `oq`). All players share the numbering; a bucket is a
/// class of (next card, hole cards) under the suit symmetries the board
/// leaves.
pub struct PerfectNext {
    prefix: Vec<CardSet>,
    buckets: i32,
    /// `[next card][combo]`; `None` for a card of the board.
    tables: Vec<Option<Vec<i32>>>,
}

impl PerfectNext {
    /// `prefix` is the cumulative boards up to the fixed one, e.g.
    /// `[0, flop]` for the turn.
    pub fn new(prefix: &[CardSet]) -> Result<Self, Error> {
        let &board = prefix.last().ok_or(BucketError::NoBoard)?;
        let order = iso::boards_order(prefix);
        let combo_cards = &combos().cards;
        // The key of a hand: its cards and the new card in canonical suits,
        // plus the canonical new card to tell the three apart.
        let key = |card: usize, combo: usize| {
            let card_set = 1u64 << card;
            let canonical_card = iso::canonical_with(&order, card_set).trailing_zeros() as u64;
            iso::canonical_with(&order, combo_cards[combo] | card_set) | canonical_card << 52
        };
        let possible = |card: usize, combo: usize| (board | 1u64 << card) & combo_cards[combo] == 0;
        let cards: Vec<usize> = (0..52).filter(|&c| board & (1u64 << c) == 0).collect();

        let mut keys = Vec::new();
        for &card in &cards {
            keys.extend((0..NUM_COMBOS).filter(|&combo| possible(card, combo)).map(|combo| key(card, combo)));
        }
        keys.sort_unstable();
        keys.dedup();

        let mut tables = vec![None; 52];
        for &card in &cards {
            let mut table = vec![-1; NUM_COMBOS];
            for (combo, entry) in table.iter_mut().enumerate() {
                if possible(card, combo) {
                    *entry = keys.binary_search(&key(card, combo)).map_err(|_| err!("bucket key not found"))? as i32;
                }
            }
            tables[card] = Some(table);
        }
        Ok(PerfectNext { prefix: prefix.to_vec(), buckets: keys.len() as i32, tables })
    }

    fn table(&self, boards: &[CardSet]) -> Result<Option<&Vec<i32>>, Error> {
        if !has_prefix(boards, &self.prefix) {
            return Err(BucketError::OtherBoard.into());
        }
        Ok(self.tables[dealt_card(boards, self.prefix.len())?].as_ref())
    }
}

impl StreetAbstraction for PerfectNext {
    fn heap_bytes(&self) -> usize {
        super::tables_bytes(&self.tables)
    }

    fn street(&self) -> usize {
        self.prefix.len()
    }

    fn num_buckets(&self) -> i32 {
        self.buckets
    }

    fn player_buckets(&self, _player: usize) -> usize {
        self.buckets as usize
    }

    fn is_shared(&self) -> bool {
        true
    }

    fn id(&self) -> Option<&str> {
        None
    }

    fn fill_hand_buckets(&self, hands: &[i32], boards: &[CardSet], out: &mut [i32]) -> Result<bool, Error> {
        let table = self.table(boards)?;
        for (o, &hand) in out.iter_mut().zip(hands) {
            *o = match table {
                Some(t) => lookup(t, hand)?,
                None => -1,
            };
        }
        Ok(true)
    }

    fn combo_buckets(&self, boards: &[CardSet], _player: usize) -> Result<Option<Vec<i32>>, Error> {
        Ok(self.table(boards)?.cloned())
    }
}

/// Lossless buckets on one fixed board, numbered separately for each player
/// over the hands of its range (HRC `or`).
pub struct PerfectFixed {
    prefix: Vec<CardSet>,
    counts: Vec<usize>,
    tables: Vec<Option<Vec<i32>>>,
}

impl PerfectFixed {
    /// `boards` is the cumulative boards up to the fixed one; the street is
    /// its last index.
    pub fn new(boards: &[CardSet], ranges: &Ranges) -> Result<Self, Error> {
        let &board = boards.last().ok_or(BucketError::NoBoard)?;
        check_ranges(ranges)?;
        let order = iso::suit_order(board);
        let combo_cards = &combos().cards;
        let mut tables = Vec::with_capacity(ranges.len());
        let mut counts = Vec::with_capacity(ranges.len());
        for range in ranges {
            let Some(range) = range else {
                tables.push(None);
                counts.push(0);
                continue;
            };
            let mut keys: Vec<u64> = (0..NUM_COMBOS)
                .filter(|&combo| range[combo] > 0.0 && combo_cards[combo] & board == 0)
                .map(|combo| iso::canonical_with(&order, combo_cards[combo]))
                .collect();
            keys.sort_unstable();
            keys.dedup();
            // As in HRC, any combo with the key of a range hand gets its
            // bucket, whatever its own weight.
            let table: Vec<i32> = (0..NUM_COMBOS)
                .map(|combo| keys.binary_search(&iso::canonical_with(&order, combo_cards[combo])).map_or(-1, |i| i as i32))
                .collect();
            counts.push((table.iter().copied().max().unwrap_or(-1) + 1) as usize);
            tables.push(Some(table));
        }
        Ok(PerfectFixed { prefix: boards.to_vec(), counts, tables })
    }
}

impl StreetAbstraction for PerfectFixed {
    fn heap_bytes(&self) -> usize {
        super::tables_bytes(&self.tables) + self.counts.capacity() * std::mem::size_of::<usize>()
    }

    fn street(&self) -> usize {
        self.prefix.len() - 1
    }

    fn num_buckets(&self) -> i32 {
        -1
    }

    fn player_buckets(&self, player: usize) -> usize {
        self.counts.get(player).copied().unwrap_or(0)
    }

    fn is_shared(&self) -> bool {
        false
    }

    fn id(&self) -> Option<&str> {
        None
    }

    fn fill_hand_buckets(&self, hands: &[i32], boards: &[CardSet], out: &mut [i32]) -> Result<bool, Error> {
        if hands.len() != self.tables.len() {
            return Err(err!("{} hands for {} players", hands.len(), self.tables.len()));
        }
        if !has_prefix(boards, &self.prefix) {
            return Err(BucketError::OtherBoard.into());
        }
        for ((o, &hand), table) in out.iter_mut().zip(hands).zip(&self.tables) {
            *o = match table {
                Some(t) if hand >= 0 => lookup(t, hand)?,
                _ => -1,
            };
        }
        Ok(true)
    }

    fn combo_buckets(&self, boards: &[CardSet], player: usize) -> Result<Option<Vec<i32>>, Error> {
        if !has_prefix(boards, &self.prefix) {
            return Err(BucketError::OtherBoard.into());
        }
        match self.tables.get(player) {
            Some(Some(t)) => Ok(Some(t.clone())),
            _ => Err(BucketError::NoRange(player).into()),
        }
    }
}
