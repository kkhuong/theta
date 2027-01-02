//! Card abstractions: how hole cards on a board become a bucket index.
//!
//! The Monte Carlo solver keeps one strategy per bucket at every decision.
//! Preflop the buckets are the 169 hand classes; after the flop there is one
//! abstraction per street, of one of these kinds:
//!
//! | Kind | Type | HRC class |
//! |---|---|---|
//! | 169 hand classes | [`Preflop`] | `om` (`ol.a`) |
//! | precomputed ("Johanson13", "IR"), any board | [`Precomputed`] | `ol`, loaded by `oh` |
//! | street not played (before a subtree starts) | [`Off`] | `op` |
//! | lossless, next card after a fixed board | [`PerfectNext`] | `oq` |
//! | lossless on a fixed board, per player range | [`PerfectFixed`] | `or` |
//! | "strict" / "balanced" / "relaxed" after a fixed board | [`RuleAbstraction`] | `ov` with `os`..`oC` |
//! | another one, renumbered to the buckets a range reaches | [`Restricted`], [`FixedBoard`] | `oo`, `on` |
//!
//! [`AbstractionSet`] (HRC `ok`, interface `oj`) holds the four streets and
//! [`build`] (HRC `qa.a(JsonObject, pg)`) creates it from a calculation's
//! settings. The precomputed tables come from HRC's data plugin through a
//! [`Registry`] (HRC `pg`, `oe`).
//!
//! Conventions, all HRC's: a hand is a combo index (`hi * (hi - 1) / 2 + lo`,
//! see [`crate::hands`]), negative for a player who holds no cards; boards
//! are cumulative card sets `[0, flop, flop + turn, flop + turn + river]`;
//! a bucket of -1 means "no bucket" (hand blocked by the board, outside the
//! player's range, or no cards).

mod config;
mod error;
mod on_board;
/// Suit isomorphism (theta-cards).
use theta_runtime::err;
use theta_runtime::error::Error;
pub use theta_cards::iso;
mod perfect;
mod precomputed;
mod restrict;
mod rules;

pub use config::{build, build_subtree, AbstractionConfig, PlayerConfig, RiverSuits, StreetConfig, SubtreeConfig, SubtreeSpec};
pub use error::BucketError;
pub use on_board::{buckets_on, OpenedWhenAsked};
pub use perfect::{PerfectFixed, PerfectNext};
pub use precomputed::{hrc_digest, load_precomputed, Descriptor, Precomputed, Registry};
pub use restrict::{FixedBoard, Restricted};
pub use rules::{Rule, RuleAbstraction};

use crate::cards::CardSet;
use crate::hands::{combos, NUM_CLASSES, NUM_COMBOS};
use std::sync::Arc;

/// One weight per combo for each player, `None` for a player without a
/// range (not in the hand). A combo belongs to the range if its weight is
/// above zero.
pub type Ranges = [Option<Vec<f64>>];

/// The abstraction of one street (HRC interface `oi`).
pub trait StreetAbstraction: Send + Sync {
    /// The street this abstraction is for, 0 preflop to 3 river (`oi.a()`).
    ///
    /// HRC quirk, kept: a [`RuleAbstraction`] answers with the length of the
    /// board prefix it was built for instead (2 after a flop, whatever the
    /// street). HRC only asks precomputed and [`PerfectNext`] abstractions.
    fn street(&self) -> usize;

    /// Number of buckets (`oi.b()`): -1 when every player has a numbering of
    /// its own (see [`Self::player_buckets`]), 0 for [`Off`].
    fn num_buckets(&self) -> i32;

    /// Number of buckets of one player (`oi.a(int)`); 0 for a player without
    /// a range. HRC sizes a decision node's strategy storage with this.
    fn player_buckets(&self, player: usize) -> usize;

    /// Whether all players share one numbering (`oi.a()` returning boolean).
    /// When false HRC writes the per-player counts to the settings as
    /// `"effective"`.
    fn is_shared(&self) -> bool;

    /// The SHA-256 naming a precomputed abstraction, otherwise `None`
    /// (`oi.a()` returning String).
    fn id(&self) -> Option<&str>;

    /// Port-only: a "relaxed" river that names the river card's suit in
    /// canonical suits ([`Rule::RiverRelaxedCanonical`]), not HRC's rule.
    fn canonical_river(&self) -> bool {
        false
    }

    /// The bucket of each player's hand (`oi.a(int[], long[])`), written to
    /// `out` (one entry per hand). Returns `false`, leaving `out` alone,
    /// where HRC returns null: the street is [`Off`].
    ///
    /// Errors stand for HRC's exceptions: boards that do not continue the
    /// fixed board, a hand index out of range, and so on.
    fn fill_hand_buckets(&self, hands: &[i32], boards: &[CardSet], out: &mut [i32]) -> Result<bool, Error>;

    /// The bucket of all 1326 combos for one player (`oi.a(long[], int)`),
    /// -1 where there is none. `None` where HRC returns null: the street is
    /// [`Off`] or the player has no range.
    fn combo_buckets(&self, boards: &[CardSet], player: usize) -> Result<Option<Vec<i32>>, Error>;

    /// Bytes of the tables this abstraction holds, by the capacity of its
    /// vectors; a table it shares with others counts in full.
    fn heap_bytes(&self) -> usize {
        0
    }

    /// [`Self::fill_hand_buckets`] into a new vector.
    fn hand_buckets(&self, hands: &[i32], boards: &[CardSet]) -> Result<Option<Vec<i32>>, Error> {
        let mut out = vec![0; hands.len()];
        Ok(self.fill_hand_buckets(hands, boards, &mut out)?.then_some(out))
    }
}

/// Bytes of a list of optional tables, for [`StreetAbstraction::heap_bytes`].
pub(crate) fn tables_bytes(tables: &Vec<Option<Vec<i32>>>) -> usize {
    tables.capacity() * std::mem::size_of::<Option<Vec<i32>>>()
        + tables.iter().flatten().map(|table| table.capacity() * std::mem::size_of::<i32>()).sum::<usize>()
}

/// Refuses `boards` that do not start with the fixed `prefix` (the private `a(long[])`
/// of HRC `on`, `oq`, `or` and `ov`).
pub(crate) fn check_prefix(boards: &[CardSet], prefix: &[CardSet]) -> Result<(), BucketError> {
    boards.starts_with(prefix).then_some(()).ok_or(BucketError::OtherBoard)
}

/// A table entry for a hand; an index outside the table is HRC's
/// `ArrayIndexOutOfBoundsException`.
pub(crate) fn lookup(table: &[i32], hand: i32) -> Result<i32, BucketError> {
    usize::try_from(hand).ok().and_then(|index| table.get(index)).copied().ok_or(BucketError::NoHand(hand))
}

/// The card dealt between two cumulative boards, as HRC finds it: the lowest
/// card in which they differ.
pub(crate) fn dealt_card(boards: &[CardSet], index: usize) -> Result<usize, BucketError> {
    if index == 0 || index >= boards.len() {
        return Err(BucketError::NoStreet(index));
    }
    let card = (boards[index - 1] ^ boards[index]).trailing_zeros() as usize;
    if card >= 52 {
        return Err(BucketError::NotDealt(index));
    }
    Ok(card)
}

/// Checks a range array handed to a constructor.
pub(crate) fn check_ranges(ranges: &Ranges) -> Result<(), Error> {
    match ranges.iter().flatten().find(|range| range.len() != NUM_COMBOS) {
        Some(range) => Err(err!("a range has {} weights instead of {NUM_COMBOS}", range.len())),
        None => Ok(()),
    }
}

/// Preflop: the 169 hand classes (HRC `om`, the constant `ol.a`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Preflop;

impl StreetAbstraction for Preflop {
    fn street(&self) -> usize {
        0
    }

    fn num_buckets(&self) -> i32 {
        NUM_CLASSES as i32
    }

    fn player_buckets(&self, _player: usize) -> usize {
        NUM_CLASSES
    }

    fn is_shared(&self) -> bool {
        true
    }

    fn id(&self) -> Option<&str> {
        None
    }

    fn fill_hand_buckets(&self, hands: &[i32], _boards: &[CardSet], out: &mut [i32]) -> Result<bool, Error> {
        let table = combos();
        for (bucket, &hand) in out.iter_mut().zip(hands) {
            let class = usize::try_from(hand).ok().and_then(|index| table.class.get(index));
            *bucket = *class.ok_or(BucketError::NoHand(hand))? as i32;
        }
        Ok(true)
    }

    fn combo_buckets(&self, boards: &[CardSet], _player: usize) -> Result<Option<Vec<i32>>, Error> {
        if boards.first() != Some(&0) {
            return Err(err!("the first board must be the empty preflop board"));
        }
        Ok(Some(combos().class.iter().map(|&class| class as i32).collect()))
    }
}

/// A street that is not played: it precedes the street a subtree starts on
/// (HRC `op`). No buckets, and no answers.
#[derive(Debug, Clone, Copy)]
pub struct Off {
    street: usize,
}

impl Off {
    pub fn new(street: usize) -> Self {
        Off { street }
    }
}

impl StreetAbstraction for Off {
    fn street(&self) -> usize {
        self.street
    }

    fn num_buckets(&self) -> i32 {
        0
    }

    fn player_buckets(&self, _player: usize) -> usize {
        0
    }

    fn is_shared(&self) -> bool {
        true
    }

    fn id(&self) -> Option<&str> {
        None
    }

    fn fill_hand_buckets(&self, _hands: &[i32], _boards: &[CardSet], _out: &mut [i32]) -> Result<bool, Error> {
        Ok(false)
    }

    fn combo_buckets(&self, _boards: &[CardSet], _player: usize) -> Result<Option<Vec<i32>>, Error> {
        Ok(None)
    }
}

/// The abstractions of the four streets (HRC `ok`, interface `oj`).
#[derive(Clone)]
pub struct AbstractionSet {
    streets: [Option<Arc<dyn StreetAbstraction>>; 4],
}

impl AbstractionSet {
    /// Preflop is always [`Preflop`]. A street may be absent, as in HRC,
    /// which then reports 0 buckets for it (the preflop-only solver passes
    /// three nulls).
    pub fn new(
        flop: Option<Arc<dyn StreetAbstraction>>,
        turn: Option<Arc<dyn StreetAbstraction>>,
        river: Option<Arc<dyn StreetAbstraction>>,
    ) -> Self {
        AbstractionSet { streets: [Some(Arc::new(Preflop)), flop, turn, river] }
    }

    /// The abstraction of a street (`oj.a(int)` returning `oi`).
    pub fn street(&self, street: usize) -> Option<&Arc<dyn StreetAbstraction>> {
        self.streets.get(street)?.as_ref()
    }

    fn required(&self, street: usize) -> Result<&Arc<dyn StreetAbstraction>, BucketError> {
        self.street(street).ok_or(BucketError::NoAbstraction(street))
    }

    /// Buckets of a street, see [`StreetAbstraction::num_buckets`]; 0 for an
    /// absent street (`oj.a(int)`).
    pub fn num_buckets(&self, street: usize) -> i32 {
        self.street(street).map_or(0, |groups| groups.num_buckets())
    }

    /// Buckets of one player on a street; 0 for an absent street
    /// (`oj.a(int, int)`).
    pub fn player_buckets(&self, street: usize, player: usize) -> usize {
        self.street(street).map_or(0, |groups| groups.player_buckets(player))
    }

    /// The bucket of all 1326 combos for one player on a street
    /// (`oj.a(int, long[], int)`).
    pub fn combo_buckets(&self, street: usize, boards: &[CardSet], player: usize) -> Result<Option<Vec<i32>>, Error> {
        self.required(street)?.combo_buckets(boards, player)
    }

    /// The bucket of each player's hand on a street (`oj.a(int, long[],
    /// int[])`). `boards` must be all four cumulative boards, as in HRC.
    pub fn hand_buckets(&self, street: usize, boards: &[CardSet], hands: &[i32]) -> Result<Option<Vec<i32>>, Error> {
        let mut out = vec![0; hands.len()];
        Ok(self.fill_hand_buckets(street, boards, hands, &mut out)?.then_some(out))
    }

    /// [`Self::hand_buckets`] without allocating: writes to `out` and
    /// returns `false` if the street is [`Off`].
    pub fn fill_hand_buckets(
        &self,
        street: usize,
        boards: &[CardSet],
        hands: &[i32],
        out: &mut [i32],
    ) -> Result<bool, Error> {
        if boards.len() != 4 {
            return Err(err!("{} boards given, expected 4", boards.len()));
        }
        if out.len() != hands.len() {
            return Err(err!("{} hands but room for {} buckets", hands.len(), out.len()));
        }
        self.required(street)?.fill_hand_buckets(hands, boards, out)
    }
}
