//! Spots in which nothing can be dealt, refused before they are solved: every value of such a solve is 0 / 0, or, where
//! the cheap bunching model does not see two players needing one card, a number that means nothing. One check for the
//! 2-way and the 3-way solver, by the cards (theta-cards `deal`).

use crate::bunching::Bunching;
use crate::cards::{combo_cards, Card};
use theta_cards::deal::possible;
use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::{said, Fault};

/// Why nothing can be dealt. `who`: a player's name; `field`: the argument that holds their range.
#[derive(Clone, Debug, PartialEq)]
pub enum NoDeal {
    Empty { who: String, field: String },
    /// Every hand uses a card of the board.
    OffBoard { who: String, field: String },
    /// Each has hands left, and all of them together have none.
    Together { players: usize, why: Clash },
}

/// What stands in the way of a deal for everybody.
#[derive(Clone, Debug, PartialEq)]
pub enum Clash {
    Pair(String, String),
    SameCards,
    FoldedThemselves,
    /// (None: no player alone.)
    FoldedHold { who: Option<String> },
    /// Deals exist, and none among those the folded cards were counted from.
    FoldedAlmostHold { who: Option<String> },
    /// By the weights of a built game, which do not say which of the two it is.
    FoldedOrTheRanges,
}

impl fmt::Display for Clash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Clash::Pair(p, q) => write!(f, "every hand of {p} shares a card with every hand of {q}"),
            Clash::SameCards => f.write_str("the players' ranges always need more of the same cards than are left"),
            Clash::FoldedThemselves => f.write_str("the folded players' ranges cannot all be dealt on it"),
            Clash::FoldedHold { who: Some(p) } => write!(f, "the folded players always hold a card that every hand of {p} needs"),
            Clash::FoldedHold { who: None } => f.write_str("the folded players always hold a card the players in the pot need"),
            Clash::FoldedAlmostHold { who } => {
                write!(f, "the folded players almost always hold a card {} needs", who.as_deref().unwrap_or("a player in the pot"))
            }
            Clash::FoldedOrTheRanges => f.write_str("the folded players or the two ranges themselves always hold a card they need"),
        }
    }
}

impl fmt::Display for NoDeal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoDeal::Empty { who, .. } => write!(f, "{who}'s range is empty: it needs at least one hand"),
            NoDeal::OffBoard { who, .. } => write!(f, "{who}'s range has no hands left on this board: every hand in it uses a card of the board"),
            NoDeal::Together { players, why } => {
                let nothing = match players {
                    2 => "no pair of live hands can be dealt on this board",
                    3 => "no three hands can be dealt together on this board",
                    _ => "no hands for every player at once can be dealt on this board",
                };
                write!(f, "{nothing}: {why}")
            }
        }
    }
}

impl std::error::Error for NoDeal {}

impl Case for NoDeal {
    fn fault(&self) -> Option<Fault> {
        Some(match self {
            NoDeal::Empty { who, field } => said::range_empty(who, field),
            NoDeal::OffBoard { who, field } => said::range_off_board(who, field),
            NoDeal::Together { players, why: why @ (Clash::Pair(..) | Clash::SameCards) } => said::no_deal(*players, &why.to_string()),
            NoDeal::Together { players, why } => said::no_deal_folded(*players, &why.to_string()),
        })
    }
}

/// The argument that holds player `p`'s range, as the 2-way and the 3-way operations name it.
fn field(names: &[&str], p: usize) -> String {
    match names[p] {
        "OOP" => "oop_range".into(),
        "IP" => "ip_range".into(),
        _ => format!("players.{p}.range"),
    }
}

/// Refuses a spot whose players (`names`, for the text; `ranges`: a weight per combo) cannot all hold a hand of their
/// range at once on `board`, with the hands of the players who folded (`bunching`) out of the deck. Says which player
/// is the reason where one is.
pub fn check(
    names: &[&str],
    ranges: &[&[f32]],
    board: &[Card],
    bunching: Option<&Bunching>,
) -> Result<(), NoDeal> {
    let folded = bunching.map_or(&[][..], |b| b.folded_hands());
    check_with(names, ranges, board, folded, bunching)
}

/// [`check`] by the cards alone, before the folded players' tables are built: `folded` holds the hands of each of them
/// (`bunching::hand_masks`). What it lets through and [`check`] refuses are folded players who almost always hold a card a
/// player needs.
pub fn check_cards(
    names: &[&str],
    ranges: &[&[f32]],
    board: &[Card],
    folded: &[Vec<u64>],
) -> Result<(), NoDeal> {
    check_with(names, ranges, board, folded, None)
}

/// Why player `p` has no hand on the board: none at all, or none the board leaves.
pub(crate) fn no_hand(names: &[&str], p: usize, range: &[f32]) -> NoDeal {
    let (who, field) = (names[p].to_string(), field(names, p));
    if range.iter().any(|&w| w > 0.0) { NoDeal::OffBoard { who, field } } else { NoDeal::Empty { who, field } }
}

fn check_with(
    names: &[&str],
    ranges: &[&[f32]],
    board: &[Card],
    folded: &[Vec<u64>],
    tables: Option<&Bunching>,
) -> Result<(), NoDeal> {
    let dead = board.iter().fold(0u64, |m, &c| m | 1 << c);
    let mask = |i: usize| {
        let (a, b) = combo_cards(i);
        1u64 << a | 1 << b
    };
    let hands: Vec<Vec<u64>> = ranges
        .iter()
        .map(|r| (0..r.len()).filter(|&i| r[i] > 0.0).map(mask).collect())
        .collect();
    let lists = |of: &[usize]| of.iter().map(|&p| hands[p].as_slice()).collect::<Vec<_>>();
    for (p, h) in hands.iter().enumerate() {
        if h.iter().all(|x| x & dead != 0) {
            return Err(no_hand(names, p, ranges[p]));
        }
    }
    let n = hands.len();
    let all: Vec<usize> = (0..n).collect();
    let no_deal = |why| Err(NoDeal::Together { players: n, why });
    if !possible(&lists(&all), dead) {
        let pair = all
            .iter()
            .flat_map(|&p| all[p + 1..].iter().map(move |&q| (p, q)))
            .find(|&(p, q)| !possible(&lists(&[p, q]), dead));
        return no_deal(pair.map_or(Clash::SameCards, |(p, q)| Clash::Pair(names[p].into(), names[q].into())));
    }
    if folded.is_empty() {
        return Ok(());
    }
    let folded: Vec<&[u64]> = folded.iter().map(Vec::as_slice).collect();
    let with_folded = |live: &[usize]| {
        let mut l = lists(live);
        l.extend(&folded);
        possible(&l, dead)
    };
    let why = if !possible(&folded, dead) {
        Clash::FoldedThemselves
    } else if !with_folded(&all) {
        Clash::FoldedHold { who: all.iter().find(|&&p| !with_folded(&[p])).map(|&p| names[p].into()) }
    } else {
        let Some(b) = tables else {
            return Ok(());
        };
        // Possible, but in none of the deals the folded cards were counted from: nothing to weight a solve with.
        let weighed: Vec<Vec<u64>> = hands
            .iter()
            .map(|h| {
                let live = h.iter().copied();
                live.filter(|x| x & dead == 0 && b.rho_mask(dead | x) > 0.0)
                    .collect()
            })
            .collect();
        if possible(&weighed.iter().map(Vec::as_slice).collect::<Vec<_>>(), dead) {
            return Ok(());
        }
        Clash::FoldedAlmostHold { who: weighed.iter().position(Vec::is_empty).map(|p| names[p].into()) }
    };
    no_deal(why)
}
