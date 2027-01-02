//! Wrappers that cut a shared abstraction down to what the players of a
//! subtree can hold.
//!
//! Ported from HRC classes `oo` and `on`, and from the wrapping code that
//! `qa.a(JsonObject, pg)` contains inline.

use theta_runtime::err;
use super::BucketError;
use theta_runtime::error::Error;
use super::{check_ranges, dealt_card, has_prefix, lookup, PerfectNext, Ranges, StreetAbstraction};
use crate::cards::CardSet;
use std::sync::Arc;

/// An abstraction with its buckets renumbered separately for each player
/// (HRC `oo`): `maps[player][bucket]` is the player's bucket or -1. A player
/// without a map has no buckets.
pub struct Restricted {
    street: usize,
    inner: Arc<dyn StreetAbstraction>,
    maps: Vec<Option<Vec<i32>>>,
    counts: Vec<usize>,
}

/// The renumbering of the buckets of `inner` that hands of a range fall
/// into, over all the given boards: in ascending order from 0, -1 for the
/// others.
fn reached_buckets(
    inner: &dyn StreetAbstraction,
    range: &[f64],
    player: usize,
    boards: &[Vec<CardSet>],
) -> Result<Vec<i32>, Error> {
    let mut map = vec![-1i32; usize::try_from(inner.num_buckets()).map_err(|_| err!("the abstraction is not shared"))?];
    for boards in boards {
        let table = inner.combo_buckets(boards, player)?.ok_or(BucketError::NoBuckets)?;
        for (&bucket, &weight) in table.iter().zip(range) {
            if weight > 0.0 && bucket >= 0 {
                *map.get_mut(bucket as usize).ok_or_else(|| err!("bucket out of range"))? = 0;
            }
        }
    }
    let mut next = 0;
    for entry in map.iter_mut().filter(|e| **e == 0) {
        *entry = next;
        next += 1;
    }
    Ok(map)
}

fn maps_for(
    inner: &dyn StreetAbstraction,
    ranges: &Ranges,
    boards: &[Vec<CardSet>],
) -> Result<Vec<Option<Vec<i32>>>, Error> {
    check_ranges(ranges)?;
    let map = |(player, range): (usize, &Option<Vec<f64>>)| match range {
        Some(range) => reached_buckets(inner, range, player, boards).map(Some),
        None => Ok(None),
    };
    ranges.iter().enumerate().map(map).collect()
}

/// The cards not in `board`.
fn other_cards(board: CardSet) -> impl Iterator<Item = CardSet> {
    (0..52).map(|c| 1u64 << c).filter(move |c| board & c == 0)
}

impl Restricted {
    /// `inner` must have one numbering for all players.
    pub fn new(inner: Arc<dyn StreetAbstraction>, street: usize, maps: Vec<Option<Vec<i32>>>) -> Result<Self, Error> {
        if !inner.is_shared() {
            return Err(err!("only a shared abstraction can be restricted"));
        }
        let buckets = usize::try_from(inner.num_buckets()).unwrap_or(0);
        if maps.iter().flatten().any(|m| m.len() != buckets || m.is_empty()) {
            return Err(err!("a bucket map must have {buckets} entries"));
        }
        let counts = maps.iter().map(|m| m.as_ref().map_or(0, |m| (m.iter().copied().max().unwrap_or(-1) + 1) as usize));
        Ok(Restricted { street, counts: counts.collect(), inner, maps })
    }

    /// A turn abstraction for any board restricted to a flop and the
    /// players' ranges, with its tables for every turn card
    /// (`oo.a(oi, long, double[][])`). HRC uses it for the "IR 16k" turn and,
    /// around a [`PerfectNext`], for the "perfect" turn of a flop subtree.
    pub fn turn_after_flop(inner: Arc<dyn StreetAbstraction>, flop: CardSet, ranges: &Ranges) -> Result<FixedBoard, Error> {
        if inner.street() != 2 || !inner.is_shared() {
            return Err(err!("not a shared turn abstraction"));
        }
        let boards: Vec<Vec<CardSet>> =
            other_cards(flop).filter(|c| (flop | c).count_ones() == 4).map(|c| vec![0, flop, flop | c]).collect();
        let maps = maps_for(inner.as_ref(), ranges, &boards)?;
        FixedBoard::new(&[0, flop], &Restricted::new(inner, 2, maps)?, ranges.len())
    }

    /// A river abstraction for any board restricted to a flop and the
    /// players' ranges (inline in `qa`, for the "IR 16k" river).
    pub fn river_after_flop(inner: Arc<dyn StreetAbstraction>, flop: CardSet, ranges: &Ranges) -> Result<Restricted, Error> {
        if inner.street() != 3 || !inner.is_shared() {
            return Err(err!("not a shared river abstraction"));
        }
        let mut boards = Vec::new();
        for turn in other_cards(flop) {
            for river in other_cards(flop | turn) {
                if (flop | turn | river).count_ones() == 5 {
                    boards.push(vec![0, flop, flop | turn, flop | turn | river]);
                }
            }
        }
        let maps = maps_for(inner.as_ref(), ranges, &boards)?;
        Restricted::new(inner, 3, maps)
    }

    /// The lossless abstraction of the street after `prefix`, restricted to
    /// the players' ranges (inline in `qa`, for the "perfect" river of a
    /// turn subtree). Like HRC it reports -1 buckets in total.
    pub fn perfect_after(prefix: &[CardSet], ranges: &Ranges) -> Result<FixedBoard, Error> {
        let &board = prefix.last().ok_or(BucketError::NoBoard)?;
        let inner: Arc<dyn StreetAbstraction> = Arc::new(PerfectNext::new(prefix)?);
        let boards: Vec<Vec<CardSet>> = other_cards(board).map(|c| [prefix, &[board | c]].concat()).collect();
        let maps = maps_for(inner.as_ref(), ranges, &boards)?;
        let street = inner.street();
        let mut fixed = FixedBoard::new(prefix, &Restricted::new(inner, street, maps)?, ranges.len())?;
        fixed.total = -1;
        Ok(fixed)
    }
}

impl StreetAbstraction for Restricted {
    fn heap_bytes(&self) -> usize {
        super::tables_bytes(&self.maps) + self.inner.heap_bytes()
    }

    fn street(&self) -> usize {
        self.street
    }

    fn num_buckets(&self) -> i32 {
        self.inner.num_buckets()
    }

    fn player_buckets(&self, player: usize) -> usize {
        self.counts.get(player).copied().unwrap_or(0)
    }

    fn is_shared(&self) -> bool {
        false
    }

    fn id(&self) -> Option<&str> {
        self.inner.id()
    }

    fn fill_hand_buckets(&self, hands: &[i32], boards: &[CardSet], out: &mut [i32]) -> Result<bool, Error> {
        if !self.inner.fill_hand_buckets(hands, boards, out)? {
            return Err(BucketError::NoBuckets.into());
        }
        for (player, (o, &hand)) in out.iter_mut().zip(hands).enumerate() {
            let map = self.maps.get(player).ok_or(BucketError::NoPlayer(player))?;
            *o = match map {
                Some(map) if hand >= 0 => lookup(map, *o)?,
                _ => -1,
            };
        }
        Ok(true)
    }

    fn combo_buckets(&self, boards: &[CardSet], player: usize) -> Result<Option<Vec<i32>>, Error> {
        let Some(map) = self.maps.get(player).ok_or(BucketError::NoPlayer(player))? else {
            return Ok(None);
        };
        let mut table = self.inner.combo_buckets(boards, player)?.ok_or(BucketError::NoBuckets)?;
        for entry in table.iter_mut().filter(|e| **e >= 0) {
            *entry = lookup(map, *entry)?;
        }
        Ok(Some(table))
    }
}

/// The tables of a [`Restricted`] abstraction for every card that can follow
/// a fixed board (HRC `on`).
pub struct FixedBoard {
    prefix: Vec<CardSet>,
    /// What [`StreetAbstraction::num_buckets`] reports: the total of the
    /// wrapped abstraction, or -1 (HRC's public field `a`).
    pub total: i32,
    counts: Vec<usize>,
    /// `[next card][player]`.
    tables: Vec<Vec<Option<Vec<i32>>>>,
}

impl FixedBoard {
    /// `prefix`: the cumulative boards up to the fixed one; the abstraction
    /// is for the street after it.
    pub fn new(prefix: &[CardSet], inner: &Restricted, players: usize) -> Result<Self, Error> {
        let &board = prefix.last().ok_or(BucketError::NoBoard)?;
        let mut tables = vec![vec![None; players]; 52];
        for (card, row) in tables.iter_mut().enumerate() {
            if board & (1u64 << card) == 0 {
                let boards = [prefix, &[board | 1u64 << card]].concat();
                for (player, table) in row.iter_mut().enumerate() {
                    *table = inner.combo_buckets(&boards, player)?;
                }
            }
        }
        Ok(FixedBoard {
            prefix: prefix.to_vec(),
            total: inner.num_buckets(),
            counts: (0..players).map(|p| inner.player_buckets(p)).collect(),
            tables,
        })
    }

    fn table(&self, boards: &[CardSet], player: usize) -> Result<Option<&Vec<i32>>, Error> {
        let row = &self.tables[dealt_card(boards, self.prefix.len())?];
        Ok(row.get(player).ok_or(BucketError::NoPlayer(player))?.as_ref())
    }
}

impl StreetAbstraction for FixedBoard {
    fn heap_bytes(&self) -> usize {
        self.tables.capacity() * std::mem::size_of::<Vec<Option<Vec<i32>>>>()
            + self.tables.iter().map(super::tables_bytes).sum::<usize>()
    }

    fn street(&self) -> usize {
        self.prefix.len()
    }

    fn num_buckets(&self) -> i32 {
        self.total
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
        if !has_prefix(boards, &self.prefix) {
            return Err(BucketError::OtherBoard.into());
        }
        for (player, (o, &hand)) in out.iter_mut().zip(hands).enumerate() {
            *o = match self.table(boards, player)? {
                Some(table) => lookup(table, hand)?,
                None => -1,
            };
        }
        Ok(true)
    }

    fn combo_buckets(&self, boards: &[CardSet], player: usize) -> Result<Option<Vec<i32>>, Error> {
        if !has_prefix(boards, &self.prefix) {
            return Err(BucketError::OtherBoard.into());
        }
        Ok(self.table(boards, player)?.cloned())
    }
}
