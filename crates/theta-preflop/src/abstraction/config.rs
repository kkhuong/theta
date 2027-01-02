//! From a calculation's settings to its abstractions.
//!
//! Ported from HRC `qa.a(JsonObject, pg)`. The types mirror the two parts of
//! the settings JSON it reads:
//!
//! ```json
//! {
//!   "engine": {"configuration": {"abstractions": [
//!     {"street": 0, "buckets": 169},
//!     {"street": 1, "buckets": 1024, "id": "22804b04..."},
//!     {"street": 2, "buckets": 256, "id": "661d702e..."},
//!     {"street": 3, "buckets": 256, "id": "41e79682..."}]}},
//!   "subtree": {"street": 1, "board": "As9c7h",
//!     "players": {"0": {"active": true, "range": "AsKs, AhKh:0.5"},
//!                 "1": {"active": false, "range": ""}}}
//! }
//! ```
//!
//! Without `"subtree"` (a calculation from preflop on) each `"id"` is the
//! SHA-256 of a precomputed abstraction. With it (a postflop calculation on
//! a given board with given ranges) `"id"` is `"strict"`, `"balanced"`,
//! `"relaxed"`, `"perfect"`, `"off"` for a street before the subtree, or
//! the SHA-256 of an "IR 16k" abstraction on the turn or river; `"buckets"`
//! is 0 for off, -1 for the rule kinds and positive for a precomputed one.
//! HRC writes back what it built: `"buckets"` becomes the total (-1 if the
//! players differ) and `"effective"` the count of each player; when such
//! settings are loaded again the counts are checked.

use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use super::{
    AbstractionSet, Off, PerfectFixed, Ranges, Registry, Restricted, Rule, RuleAbstraction, StreetAbstraction,
};
use crate::cards::{Board, CardSet};
use crate::range::parse_combo_range_checked;
use std::sync::Arc;

/// One entry of `"abstractions"`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreetConfig {
    /// `"buckets"`.
    pub buckets: Option<i32>,
    /// `"id"`.
    pub id: Option<String>,
    /// `"effective"`: the expected number of buckets of each player.
    pub effective: Option<Vec<i32>>,
}

impl StreetConfig {
    /// A precomputed abstraction, or a rule kind by name (`buckets` -1).
    pub fn new(buckets: i32, id: &str) -> Self {
        StreetConfig { buckets: Some(buckets), id: Some(id.into()), effective: None }
    }

    /// A street before the subtree.
    pub fn off() -> Self {
        StreetConfig::new(0, "off")
    }
}

/// One entry of `"subtree"."players"`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerConfig {
    /// Still in the hand, neither folded nor all-in.
    pub active: bool,
    /// Combo range, `"AsKs, AhKh:0.5"`; only read for an active player.
    pub range: String,
}

/// `"subtree"`: the calculation starts on a later street.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubtreeConfig {
    /// Street the subtree starts on; 0 means no subtree.
    pub street: usize,
    /// Board cards so far, `"As9c7h"` or `"As9c7h 3c"`.
    pub board: String,
    /// All players of the hand, by seat (`"0"`, `"1"`, ... in the JSON).
    pub players: Vec<PlayerConfig>,
    /// How the "relaxed" river names the river card's suit. Port-only
    /// (`"pieRiverSuits"` in the settings, which HRC ignores); settings
    /// without it, all of HRC's, keep HRC's rule.
    pub river_suits: RiverSuits,
}

/// How the "relaxed" river abstraction names the river card's suit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RiverSuits {
    /// As dealt, as HRC does ([`Rule::RiverRelaxed`]).
    #[default]
    AsDealt,
    /// In canonical suits ([`Rule::RiverRelaxedCanonical`]).
    Canonical,
    /// For a new calculation: canonical if that gives some
    /// player fewer river buckets, otherwise as dealt. So a calculation
    /// only uses the canonical rule when its bucket counts differ from
    /// HRC's, and HRC refuses such a file ("Unexpected number of buckets")
    /// rather than reading its buckets in another order. See
    /// [`StreetAbstraction::canonical_river`] for which one was taken.
    Fewer,
}

/// What [`build`] reads of a calculation's settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AbstractionConfig {
    /// `"abstractions"`: preflop, flop, turn, river. The preflop entry is
    /// not read.
    pub streets: Vec<StreetConfig>,
    pub subtree: Option<SubtreeConfig>,
}

/// A subtree with its board and ranges parsed.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtreeSpec {
    /// Street the subtree starts on, 1 to 3.
    pub street: usize,
    /// Cumulative boards `[0, flop, ..]` up to that street.
    pub boards: Vec<CardSet>,
    /// 1326 weights for each player in the hand, `None` for the others.
    pub ranges: Vec<Option<Vec<f64>>>,
    /// See [`SubtreeConfig::river_suits`].
    pub river_suits: RiverSuits,
}

impl SubtreeConfig {
    /// Parses board and ranges as HRC does. An active player whose range is
    /// empty or not a range gets none, as in HRC; a weight that is not a
    /// number is an error (HRC throws).
    pub fn parse(&self) -> Result<SubtreeSpec, Error> {
        let board = Board::parse(&self.board).ok_or_else(|| err!("cannot read the board {:?}", self.board))?;
        let mut ranges = Vec::with_capacity(self.players.len());
        for (index, given) in self.players.iter().enumerate() {
            ranges.push(if given.active {
                parse_combo_range_checked(&given.range).context(format_args!("the range of player {index}"))?
            } else {
                None
            });
        }
        Ok(SubtreeSpec { street: self.street, boards: board.streets, ranges, river_suits: self.river_suits })
    }
}

/// The abstractions of a calculation (`qa.a(JsonObject, pg)`).
pub fn build(config: &AbstractionConfig, registry: &Registry) -> Result<AbstractionSet, Error> {
    match &config.subtree {
        Some(subtree) if subtree.street != 0 => build_subtree(&config.streets, &subtree.parse()?, registry),
        _ => {
            if config.streets.len() < 4 {
                return Err(err!("{} abstractions given, expected 4", config.streets.len()));
            }
            let descriptor = |street: usize| {
                let id = config.streets[street].id.as_deref().ok_or_else(|| err!("street {street} has no id"))?;
                registry.require(id)
            };
            registry.set(descriptor(1)?, descriptor(2)?, descriptor(3)?)
        }
    }
}

/// The first `len` boards, like `Arrays.copyOf` when there are more.
fn truncated(boards: &[CardSet], len: usize) -> &[CardSet] {
    &boards[..boards.len().min(len)]
}

fn shared<A: StreetAbstraction + 'static>(groups: A) -> Arc<dyn StreetAbstraction> {
    Arc::new(groups)
}

/// The abstractions of a postflop calculation (the `"subtree"` branch of
/// `qa.a(JsonObject, pg)`).
///
/// Differences from HRC: an id it does not know and a missing "IR 16k"
/// abstraction are errors here; HRC leaves the street without abstraction
/// and fails later.
pub fn build_subtree(streets: &[StreetConfig], subtree: &SubtreeSpec, registry: &Registry) -> Result<AbstractionSet, Error> {
    if streets.len() < 4 {
        return Err(err!("{} abstractions given, expected 4", streets.len()));
    }
    let (boards, ranges): (&[CardSet], &Ranges) = (&subtree.boards, &subtree.ranges);
    let buckets = |street: usize| streets[street].buckets.ok_or_else(|| err!("street {street} has no \"buckets\""));
    let id = |street: usize| streets[street].id.as_deref().ok_or_else(|| err!("street {street} has no \"id\""));
    let rule = |street: usize, boards: &[CardSet]| -> Result<Arc<dyn StreetAbstraction>, Error> {
        let name = id(street)?;
        let rule = Rule::for_id(name, street).ok_or_else(|| err!("unknown abstraction {name:?} on street {street}"))?;
        if rule != Rule::RiverRelaxed {
            return Ok(shared(RuleAbstraction::new(boards, street, rule, ranges)?));
        }
        Ok(match subtree.river_suits {
            RiverSuits::AsDealt => shared(RuleAbstraction::new(boards, street, rule, ranges)?),
            RiverSuits::Canonical => shared(RuleAbstraction::new(boards, street, Rule::RiverRelaxedCanonical, ranges)?),
            RiverSuits::Fewer => {
                let hrc = RuleAbstraction::new(boards, street, rule, ranges)?;
                let canonical = RuleAbstraction::new(boards, street, Rule::RiverRelaxedCanonical, ranges)?;
                let fewer = (0..ranges.len()).any(|p| canonical.player_buckets(p) < hrc.player_buckets(p));
                if fewer {
                    shared(canonical)
                } else {
                    shared(hrc)
                }
            }
        })
    };
    let flop_cards = || boards.get(1).copied().ok_or_else(|| err!("the subtree has no flop"));

    // Flop: never precomputed.
    if buckets(1)? > 0 {
        return Err(err!("a subtree cannot use a precomputed flop abstraction"));
    }
    let fixed = truncated(boards, 2);
    let flop = if buckets(1)? == 0 {
        shared(Off::new(1))
    } else if id(1)? == "perfect" {
        shared(PerfectFixed::new(fixed, ranges)?)
    } else {
        rule(1, fixed)?
    };

    // Turn: a rule kind, or the IR abstraction cut down to the flop.
    let turn = if buckets(2)? > 0 {
        let inner = registry.load(registry.larger_than(2, 16000)?)?;
        shared(Restricted::turn_after_flop(inner, flop_cards()?, ranges)?)
    } else {
        let fixed = truncated(boards, 3);
        if buckets(2)? == 0 {
            shared(Off::new(2))
        } else if id(2)? == "perfect" && subtree.street == 1 {
            let flop = *fixed.get(1).ok_or_else(|| err!("the subtree has no flop"))?;
            let inner = shared(super::PerfectNext::new(&[0, flop])?);
            let mut restricted = Restricted::turn_after_flop(inner, flop, ranges)?;
            restricted.total = -1;
            shared(restricted)
        } else if id(2)? == "perfect" && subtree.street >= 2 {
            shared(PerfectFixed::new(fixed, ranges)?)
        } else {
            rule(2, fixed)?
        }
    };

    // River: likewise, on the whole board.
    let river = if buckets(3)? > 0 {
        let inner = registry.load(registry.larger_than(3, 16000)?)?;
        shared(Restricted::river_after_flop(inner, flop_cards()?, ranges)?)
    } else if id(3)? == "perfect" {
        match subtree.street {
            2 => {
                let mut fixed = boards.to_vec();
                fixed.resize(3, 0);
                shared(Restricted::perfect_after(&fixed, ranges)?)
            }
            3 => shared(PerfectFixed::new(boards, ranges)?),
            _ => return Err(err!("a perfect river abstraction is not available from the flop (HRC: \"Not implemented yet.\")")),
        }
    } else if buckets(3)? == 0 {
        shared(Off::new(3))
    } else {
        rule(3, boards)?
    };

    let set = AbstractionSet::new(Some(flop), Some(turn), Some(river));
    // Settings saved by HRC carry the bucket counts; they must still hold.
    for (street, config) in streets.iter().enumerate().take(4).skip(1) {
        let total = set.num_buckets(street);
        if config.buckets.is_some_and(|stated| stated != total) && total > 0 {
            return Err(err!("Unexpected number of buckets on street {street}: {total}"));
        }
        if let Some(effective) = &config.effective {
            for player in 0..ranges.len() {
                let count = set.player_buckets(street, player) as i32;
                if count > 0 && effective.get(player) != Some(&count) {
                    return Err(err!("Unexpected number of buckets of player {player} on street {street}: {count}"));
                }
            }
        }
    }
    Ok(set)
}
