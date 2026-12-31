//! Spots in which nothing can be dealt, refused before they are solved: every value of such a solve is 0 / 0, or, where
//! the cheap bunching model does not see two players needing one card, a number that means nothing. One check for the
//! 2-way and the 3-way solver, by the cards (theta-cards `deal`).

use theta_runtime::error::Error;
use crate::bunching::Bunching;
use crate::cards::{combo_cards, Card};
use theta_cards::deal::possible;
use theta_runtime::fault::said;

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
) -> Result<(), Error> {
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
) -> Result<(), Error> {
    check_with(names, ranges, board, folded, None)
}

fn check_with(
    names: &[&str],
    ranges: &[&[f32]],
    board: &[Card],
    folded: &[Vec<u64>],
    tables: Option<&Bunching>,
) -> Result<(), Error> {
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
        let (who, at) = (names[p], field(names, p));
        if h.is_empty() {
            return Err(said::range_empty(who, &at).error(format!(
                "{who}'s range is empty: it needs at least one hand"
            )));
        }
        if h.iter().all(|x| x & dead != 0) {
            return Err(said::range_off_board(who, &at).error(format!(
                "{who}'s range has no hands left on this board: every hand in it uses a card of the board"
            )));
        }
    }
    let n = hands.len();
    let all: Vec<usize> = (0..n).collect();
    let nothing = match n {
        2 => "no pair of live hands can be dealt on this board",
        3 => "no three hands can be dealt together on this board",
        _ => "no hands for every player at once can be dealt on this board",
    };
    if !possible(&lists(&all), dead) {
        let pair = all
            .iter()
            .flat_map(|&p| all[p + 1..].iter().map(move |&q| (p, q)))
            .find(|&(p, q)| !possible(&lists(&[p, q]), dead));
        let why = match pair {
            Some((p, q)) => format!(
                "every hand of {} shares a card with every hand of {}",
                names[p], names[q]
            ),
            None => "the players' ranges always need more of the same cards than are left".into(),
        };
        return Err(said::no_deal(n, &why).error(format!("{nothing}: {why}")));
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
        "the folded players' ranges cannot all be dealt on it".into()
    } else if !with_folded(&all) {
        match all.iter().find(|&&p| !with_folded(&[p])) {
            Some(&p) => format!(
                "the folded players always hold a card that every hand of {} needs",
                names[p]
            ),
            None => "the folded players always hold a card the players in the pot need".into(),
        }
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
        let who = weighed.iter().position(Vec::is_empty);
        format!(
            "the folded players almost always hold a card {} needs",
            who.map_or("a player in the pot", |p| names[p])
        )
    };
    Err(said::no_deal_folded(n, &why).error(format!("{nothing}: {why}")))
}
