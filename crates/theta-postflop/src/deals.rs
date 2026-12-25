//! Spots in which nothing can be dealt, refused before they are solved: every value of such a solve is 0 / 0, or, where
//! the cheap bunching model does not see two players needing one card, a number that means nothing. One check for the
//! 2-way and the 3-way solver, by the cards (theta-cards `deal`).

use crate::bunching::Bunching;
use crate::cards::{combo_cards, Card};
use theta_cards::deal::possible;

/// Refuses a spot whose players (`names`, for the text; `ranges`: a weight per combo) cannot all hold a hand of their
/// range at once on `board`, with the hands of the players who folded (`bunching`) out of the deck. Says which player
/// is the reason where one is.
pub fn check(
    names: &[&str],
    ranges: &[&[f32]],
    board: &[Card],
    bunching: Option<&Bunching>,
) -> Result<(), String> {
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
        if h.is_empty() {
            return Err(format!(
                "{}'s range is empty: it needs at least one hand",
                names[p]
            ));
        }
        if h.iter().all(|x| x & dead != 0) {
            return Err(format!("{}'s range has no hands left on this board: every hand in it uses a card of the board", names[p]));
        }
    }
    let all: Vec<usize> = (0..hands.len()).collect();
    let nothing = match hands.len() {
        2 => "no pair of live hands can be dealt on this board",
        3 => "no three hands can be dealt together on this board",
        _ => "no hands for every player at once can be dealt on this board",
    };
    if !possible(&lists(&all), dead) {
        let pair = all
            .iter()
            .flat_map(|&p| all[p + 1..].iter().map(move |&q| (p, q)))
            .find(|&(p, q)| !possible(&lists(&[p, q]), dead));
        return Err(match pair {
            Some((p, q)) => format!(
                "{nothing}: every hand of {} shares a card with every hand of {}",
                names[p], names[q]
            ),
            None => format!(
                "{nothing}: the players' ranges always need more of the same cards than are left"
            ),
        });
    }
    let Some(b) = bunching.filter(|b| b.folded() > 0) else {
        return Ok(());
    };
    let folded: Vec<&[u64]> = b.folded_hands().iter().map(Vec::as_slice).collect();
    if !possible(&folded, dead) {
        return Err(format!(
            "{nothing}: the folded players' ranges cannot all be dealt on it"
        ));
    }
    let with_folded = |live: &[usize]| {
        possible(
            &lists(live)
                .into_iter()
                .chain(folded.iter().copied())
                .collect::<Vec<_>>(),
            dead,
        )
    };
    if !with_folded(&all) {
        return Err(match all.iter().find(|&&p| !with_folded(&[p])) {
            Some(&p) => format!(
                "{nothing}: the folded players always hold a card that every hand of {} needs",
                names[p]
            ),
            None => format!(
                "{nothing}: the folded players always hold a card the players in the pot need"
            ),
        });
    }
    // Possible, but in none of the deals the folded cards were counted from: nothing to weight a solve with.
    let weighed: Vec<Vec<u64>> = hands
        .iter()
        .map(|h| {
            h.iter()
                .copied()
                .filter(|x| x & dead == 0 && b.rho_mask(dead | x) > 0.0)
                .collect()
        })
        .collect();
    if !possible(&weighed.iter().map(Vec::as_slice).collect::<Vec<_>>(), dead) {
        let who = weighed
            .iter()
            .position(Vec::is_empty)
            .map_or("the players in the pot".to_string(), |p| {
                names[p].to_string()
            });
        return Err(format!(
            "{nothing}: the folded players almost always hold a card {who} needs"
        ));
    }
    Ok(())
}
