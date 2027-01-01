//! The card groups a hand is solved with after the flop, as its file names them: which table or rule groups the hands of each street, and a checksum. A
//! strategy is kept per group, by the group's number: with other groups under the same numbers every number of the file would belong to other hands, without
//! a word. So a file made with other groups than this Theta's is refused.
//!
//! - A whole hand uses three of the tables theta ships. A table's name is the SHA-256 of its numbers, which loading it checks
//!   ([`theta_preflop::abstraction::Registry::load`]).
//! - A calculation from a later street on makes its groups for its board and ranges, by rule or from a table. Their checksum is over the group of every
//!   hand of every player who can still act, on every board that can come.

use theta_runtime::error::Error;
use theta_runtime::err;
use crate::inputs::named;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use theta_preflop::abstraction::sha256::Sha256;
use theta_preflop::abstraction::{build_subtree, AbstractionSet, Registry, RiverSuits, StreetConfig, SubtreeSpec};
use theta_preflop::hands::combos;
use theta_preflop::mc::Subtree;
use theta_runtime::fault::said;

const STREETS: [&str; 4] = ["preflop", "flop", "turn", "river"];
/// The rules by HRC's names of them; the last is theta's own reading of a river rule ([`RiverSuits::Canonical`]).
const BY_RULE: [&str; 5] = ["perfect", "strict", "balanced", "relaxed", CANONICAL];
const CANONICAL: &str = "relaxed_canonical";
/// Groups of a calculation's turn or river are cut from a table with more than this many.
const LARGE: i32 = 16000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Groups {
    /// Flop, turn, river.
    pub by_street: Vec<Street>,
    /// Null: a whole hand, whose tables are checked by their names.
    #[serde(deserialize_with = "named")]
    checksum: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Street {
    street: String,
    /// "table", one of [`BY_RULE`], or "off": before the calculation starts.
    pub made_by: String,
    /// SHA-256 of the table; null: no table.
    #[serde(deserialize_with = "named")]
    pub table: Option<String>,
}

#[track_caller]
fn other(what: String) -> Error {
    said::file_unreadable("This file").error(format!("{what}: the hand was solved with other card groups than this Theta has, and its strategies would be read for the wrong hands"))
}

impl Groups {
    /// Of a whole hand: the tables of flop, turn and river.
    pub fn tables(ids: [&str; 3]) -> Groups {
        let street = |(i, id): (usize, &str)| Street { street: STREETS[i + 1].into(), made_by: "table".into(), table: Some(id.into()) };
        Groups { by_street: ids.into_iter().enumerate().map(street).collect(), checksum: None }
    }

    pub(crate) fn table_names(&self) -> Option<[String; 3]> {
        let names: Vec<String> = self.by_street.iter().filter_map(|s| s.table.clone()).collect();
        names.try_into().ok().filter(|_| self.checksum.is_none())
    }

    /// Of a calculation from a later street on: how each street's groups were made, and `set`, what came of it.
    pub fn of(streets: &[StreetConfig], set: &AbstractionSet, start: &Subtree, active: &[bool]) -> Result<Groups, Error> {
        let one = |s: usize| {
            let c = &streets[s];
            let id = c.id.clone().unwrap_or_default();
            let (made_by, table) = match c.buckets {
                Some(0) => ("off".into(), None),
                Some(n) if n > 0 => ("table".into(), Some(id)),
                _ if s == 3 && set.street(3).is_some_and(|a| a.canonical_river()) => (CANONICAL.into(), None),
                _ => (id, None),
            };
            Street { street: STREETS[s].into(), made_by, table }
        };
        Ok(Groups { by_street: (1..4).map(one).collect(), checksum: Some(checksum(set, start, active)?) })
    }

    /// The groups, or why this Theta has others.
    pub fn build(&self, start: Option<&Subtree>, active: &[bool]) -> Result<AbstractionSet, Error> {
        let registry = Registry::global();
        let [flop, turn, river] = &self.by_street[..] else { return Err("card_groups: flop, turn and river".into()) };
        let all = [flop, turn, river];
        if all.iter().zip(&STREETS[1..]).any(|(s, name)| s.street != *name) {
            return Err("card_groups: flop, turn and river, in this order".into());
        }
        let table = |s: &Street| {
            let id = s.table.as_deref().ok_or_else(|| err!("card_groups: a table without its checksum on the {}", s.street))?;
            registry.get(id).filter(|d| STREETS[d.street] == s.street).ok_or_else(|| other(format!("no table of the {} with the checksum {id}", s.street)))
        };
        let (Some(start), Some(said)) = (start, &self.checksum) else {
            if start.is_some() || self.checksum.is_some() || all.iter().any(|s| s.made_by != "table") {
                return Err("card_groups: a whole hand has three tables, a calculation from a later street a checksum".into());
            }
            return Ok(registry.set(table(flop)?, table(turn)?, table(river)?)?);
        };
        let mut streets = vec![StreetConfig { buckets: Some(169), id: None, effective: None }];
        for s in all {
            streets.push(match s.made_by.as_str() {
                "off" => StreetConfig::off(),
                "table" => {
                    let d = table(s)?;
                    // (Which table the groups are cut from is looked up by its size.)
                    if registry.larger_than(d.street, LARGE)?.id != d.id {
                        return Err(other(format!("the {} is cut from the table {}", s.street, d.id)));
                    }
                    StreetConfig::new(d.buckets, &d.id)
                }
                CANONICAL => StreetConfig::new(-1, "relaxed"),
                rule if BY_RULE.contains(&rule) => StreetConfig::new(-1, rule),
                rule => return Err(err!("card_groups: this Theta does not know {rule:?}")),
            });
        }
        let spec = SubtreeSpec {
            street: start.street(),
            boards: start.boards.clone(),
            // (As when they were made: by the ranges of those who can still act.)
            ranges: start.ranges.iter().zip(active).map(|(r, a)| r.clone().filter(|_| *a)).collect(),
            river_suits: if river.made_by == CANONICAL { RiverSuits::Canonical } else { RiverSuits::AsDealt },
        };
        let set = build_subtree(&streets, &spec, registry)?;
        let here = checksum(&set, start, active)?;
        if here != *said {
            return Err(other(format!("card groups with the checksum {here} for {said}")));
        }
        Ok(set)
    }
}

/// SHA-256 of the groups: for every street from the first on, every board that can come (the later cards in ascending order), every player who can still
/// act and every hand in order the group's number (i32, little-endian), -1 for a hand the board blocks.
fn checksum(set: &AbstractionSet, start: &Subtree, active: &[bool]) -> Result<String, Error> {
    let cards = &combos().cards;
    let mut sum = Sha256::new();
    let mut boards = vec![start.boards.clone()];
    let of = |street: usize, b: &Vec<u64>| {
        let mut bytes = Vec::with_capacity(8 * cards.len());
        for player in (0..active.len()).filter(|&p| active[p]) {
            let Some(groups) = set.combo_buckets(street, b, player)? else { continue };
            groups.iter().zip(cards).for_each(|(&g, c)| bytes.extend(if c & b[street] == 0 { g } else { -1 }.to_le_bytes()));
        }
        Ok::<_, Error>(bytes)
    };
    for street in start.street()..4 {
        // (The boards side by side, the sum over them in order.)
        for some in boards.chunks(256) {
            let parts: Vec<Vec<u8>> = some.par_iter().map(|b| of(street, b)).collect::<Result<_, _>>()?;
            parts.iter().for_each(|p| sum.update(p));
        }
        if street < 3 {
            let next = |b: &Vec<u64>| {
                let dealt = b[street];
                let b = b.clone();
                (0..52).map(|c| 1u64 << c).filter(move |c| dealt & c == 0).map(move |c| [&b[..], &[dealt | c]].concat())
            };
            boards = boards.iter().flat_map(next).collect();
        }
    }
    Ok(sum.finish_hex())
}
