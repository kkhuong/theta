//! What players put in before the board, read for who can win it (`theta_postflop::multiway::payoff::Before`), where one of them is all-in already: a call says
//! `invested`, which has the big blind's ante in it, and folded players only by their seats. The ante the big blind pays for the table is dead money of the main
//! pot, whoever is all-in for however little; every other chip counts against each player's own.

use super::*;
use theta_preflop::betting::{AnteType, BettingState};
use theta_study::spots::blinds::Blinds;
use theta_study::spots::bunching::Seats;

/// Chips that count against each other. All that is in the pot beside them is the main pot's.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutIn {
    /// By player, without the ante the big blind pays for the table.
    pub by_player: Vec<f64>,
    /// What is known of the players who folded: their blinds, and the ante where everybody pays one.
    pub folded: Vec<f64>,
}

/// A call's hand before the board, in parts of a chip.
pub(super) struct Said {
    /// By player: `invested`.
    pub invested: Vec<i64>,
    pub pot: i64,
    /// None: the call does not say who sits where.
    pub table: Option<Table>,
    pub blinds: Blinds,
}

/// Who sits where, as far as it counts here.
pub(super) struct Table {
    /// By seat, preflop order, the big blind last: chips behind (of who folded: any).
    pub behind: Vec<i64>,
    /// By player: the seat.
    pub seat: Vec<usize>,
    /// Nobody posted a small blind.
    pub dead_sb: bool,
}

impl Table {
    /// Of the seats a call names (`seats`: `in_pot`, `players`, `dead_sb`) for players with `stacks`, who act in the order of their places. (Not told how many
    /// were dealt in, the table is the players and the blinds: a folded player's part of a regular ante is then nobody's.)
    pub fn named(seats: &Seats, stacks: &[i64]) -> Option<Table> {
        let place = |name: &String| ["SB", "BB", "U9", "U8", "U7", "LJ", "HJ", "CO", "BTN"].iter().position(|x| x.eq_ignore_ascii_case(name));
        let mut places = seats.in_pot.as_ref()?.iter().map(place).collect::<Option<Vec<usize>>>()?;
        places.sort_unstable();
        places.dedup();
        if places.len() != stacks.len() {
            return None;
        }
        let dead_sb = seats.dead_sb.unwrap_or(false);
        if dead_sb && places[0] == 0 {
            return None;
        }
        let blinds = 2 - usize::from(dead_sb);
        let others = places.iter().filter(|&&p| p > 1).count();
        let n = seats.players.unwrap_or(0).max(others + blinds);
        // (Preflop the others act first: where among them who folded sat changes nothing.)
        let mut next = 0;
        let seat: Vec<usize> = places
            .iter()
            .map(|&p| match p {
                0 => n - 2,
                1 => n - 1,
                _ => {
                    next += 1;
                    next - 1
                }
            })
            .collect();
        let mut behind = vec![0; n];
        seat.iter().zip(stacks).for_each(|(&s, &x)| behind[s] = x);
        Some(Table { behind, seat, dead_sb })
    }
}

/// By player, of who folded, and what the call is told.
type Read = (Vec<i64>, Vec<i64>, Vec<Value>);

/// Every chip of `invested` where it belongs.
pub(super) fn read(said: Said, units: &dyn Fn(f64) -> i64, name: &dyn Fn(usize) -> String) -> Result<Read, String> {
    let Said { invested, pot, table, blinds } = said;
    let (mut live, mut folded, mut warnings) = (invested.clone(), vec![], vec![]);
    let ante = blinds.ante.unwrap_or(0.0);
    let kind: AnteType = blinds.ante_type.unwrap_or_default().into();
    let for_the_table = ante > 0.0 && kind != AnteType::Regular;
    // (After the blind the ante is what the blind leaves: that has to be named.)
    let posts = table.as_ref().filter(|_| blinds.named || for_the_table && kind == AnteType::BigBlindAnteFirst);
    if let Some(Table { behind, seat, dead_sb }) = posts {
        let player = |s: usize| seat.iter().position(|&x| x == s);
        let amount = |x: f64| if blinds.named { units(x) } else { 0 };
        let (small, big, ante) = (amount(blinds.small), amount(blinds.big), units(ante));
        // (Who folded had chips left, so has posted in full.)
        let start = behind.iter().enumerate().map(|(s, &b)| b + player(s).map_or(small + big + ante, |p| invested[p])).collect();
        let mut hand = HandSetup::new(start, big, small, ante);
        hand.ante_type = kind;
        hand.skip_sb = *dead_sb;
        let posted = BettingState::new(&hand);
        let bb = behind.len() - 1;
        if let Some(p) = player(bb) {
            live[p] -= posted.dead;
            if live[p] < 0 {
                return Err(format!("{}: invested is less than the ante the big blind posts for the table: what a player put in has the ante in it", name(p)));
            }
        }
        folded = (0..behind.len()).filter(|&s| player(s).is_none()).map(|s| posted.committed[s] + posted.bets[s]).filter(|&x| x > 0).collect();
        // (A pot too small for them has none of them in it, a dead small blind for one.)
        let ante_of_who_folded = if player(bb).is_none() { posted.dead } else { 0 };
        if invested.iter().chain(&folded).sum::<i64>() + ante_of_who_folded > pot {
            folded.clear();
        }
    } else if for_the_table {
        warnings.push(json!({"code": "ante_not_placed", "message": "the big blind pays the ante, and the call does not say which player that is: if the big blind is still in, its ante is counted as chips that others have to match, and a short player may win too little of it. Give the blinds, and table_stacks with each player's seat or seats.in_pot"}));
    }
    // Chips that nobody matched, and no ante said that could explain them.
    if blinds.ante.is_none() || posts.is_none() && (ante == 0.0 || for_the_table) {
        let (most, rest) = (*live.iter().max().unwrap_or(&0), { let mut s = live.clone(); s.sort_unstable(); s.iter().rev().nth(1).copied().unwrap_or(0).max(folded.iter().copied().max().unwrap_or(0)) });
        if let Some(p) = live.iter().position(|&x| x == most && most > rest) {
            live[p] = rest;
            warnings.push(json!({"code": "invested_taken_as_ante", "message": format!("{} put in more than anybody else: what is above the others' is taken as the ante of the big blind, dead money in the main pot. To say it: ante, ante_type, small_blind, big_blind, and table_stacks with each player's seat or seats.in_pot", name(p))}));
        }
    }
    Ok((live, folded, warnings))
}
