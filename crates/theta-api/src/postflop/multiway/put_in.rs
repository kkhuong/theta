//! What players put in before the board, read for who can win it (`theta_postflop::multiway::payoff::Before`), where one of them is all-in already: a call says
//! `invested`, which has the big blind's ante in it, and folded players only by their seats. The ante the big blind pays for the table is dead money of the main
//! pot, whoever is all-in for however little; every other chip counts against each player's own.

use super::*;
use theta_postflop::multiway::payoff::Before;
use theta_preflop::betting::{AnteType, BettingState};
use theta_preflop::positions::{self, Position};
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
    /// By player: no chips behind.
    pub all_in: Vec<bool>,
    /// `folded_invested`: what players who folded put in, each one's whole; not those in the blinds, where the call says who sits where.
    pub others: Vec<i64>,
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
    /// Everybody dealt in is there.
    pub whole: bool,
}

impl Table {
    /// Of `table_stacks` and each player's `seat`. The button acts last from the small blind's place after a dead small blind; `seats` says it of a folded one.
    pub fn seated(behind: Vec<i64>, seat: Vec<usize>, seats: Option<&Seats>) -> Table {
        let n = behind.len();
        let last = n > 2 && seat.last() == Some(&(n - 2));
        Table { dead_sb: last || seats.and_then(|s| s.dead_sb).unwrap_or(false), behind, seat, whole: true }
    }

    /// Of the seats a call names (`in_pot`, `players`, `dead_sb`) for players with `stacks`, who act in the order of their places. (Not told how many
    /// were dealt in, the table is the players and the blinds: a folded player's part of a regular ante is then nobody's.)
    pub fn named(seats: &Seats, stacks: &[i64]) -> Option<Table> {
        let said = seats.table();
        let mut in_pot = seats.in_pot.as_ref()?.iter().map(|name| Position::of(name)).collect::<Option<Vec<Position>>>()?;
        in_pot.sort_unstable_by_key(|p| p.after_flop(said.dealt_in));
        if in_pot.len() != stacks.len() {
            return None;
        }
        let (n, seat) = places(&in_pot, said);
        let mut behind = vec![0; n];
        seat.iter().zip(stacks).for_each(|(&s, &x)| behind[s] = x);
        Some(Table { behind, seat, dead_sb: said.dead_sb, whole: said.dealt_in.is_some() })
    }
}

/// How many sit at the table `said`, at least, and the place of each player of `in_pot` there (preflop order, the big blind last).
fn places(in_pot: &[Position], said: positions::Table) -> (usize, Vec<usize>) {
    // (Heads-up the button posts the small blind: it is the seat before the big blind, as everybody's who is no blind.)
    let small_blind = said.dealt_in != Some(2) && !said.dead_sb;
    let blinds = 1 + usize::from(small_blind);
    let others = in_pot.iter().filter(|&&p| p != Position::BB && !(small_blind && p == Position::SB)).count();
    let n = said.dealt_in.unwrap_or(0).max(others + blinds);
    // (Preflop the others act first: where among them who folded sat changes nothing.)
    let mut next = 0..;
    let place = |p: &Position| match p {
        Position::BB => n - 1,
        Position::SB if small_blind => n - 2,
        _ => next.next().unwrap_or(0),
    };
    (n, in_pot.iter().map(place).collect())
}

/// By player, of who folded, and what the call is told.
type Read = (Vec<i64>, Vec<i64>, Vec<Warning>);

/// Every chip of `invested` where it belongs. `units` and `chips`: from chips and back; `name`: a player's.
pub(super) fn read(said: Said, units: &dyn Fn(f64) -> i64, chips: &dyn Fn(i64) -> f64, name: &dyn Fn(usize) -> String) -> Result<Read, String> {
    let Said { invested, all_in, others, pot, table, blinds } = said;
    let (mut live, mut folded, mut warnings) = (invested.clone(), others.clone(), vec![]);
    let mut warn = |code: &'static str, message: String| warnings.push(Warning { code, message });
    let ante = blinds.ante.unwrap_or(0.0);
    let kind: AnteType = blinds.ante_type.unwrap_or_default().into();
    let for_the_table = ante > 0.0 && kind != AnteType::Regular;
    // (After the blind the ante is what the blind leaves: that has to be named.)
    let posts = table.as_ref().filter(|_| blinds.named || for_the_table && kind == AnteType::BigBlindAnteFirst);
    let mut dead = 0;
    if let Some(Table { behind, seat, dead_sb, whole }) = posts {
        let player = |s: usize| seat.iter().position(|&x| x == s);
        let amount = |x: f64| if blinds.named { units(x) } else { 0 };
        let (small, big, ante) = (amount(blinds.small), amount(blinds.big), units(ante));
        // (Who folded had chips left, so has posted in full.)
        let start = behind.iter().enumerate().map(|(s, &b)| b + player(s).map_or(small + big + ante, |p| invested[p])).collect();
        let mut hand = HandSetup::new(start, big, small, ante);
        hand.ante_type = kind;
        hand.skip_sb = *dead_sb;
        let posted = BettingState::new(&hand);
        dead = posted.dead;
        let bb = behind.len() - 1;
        if let Some(p) = player(bb) {
            live[p] -= dead;
            if live[p] < 0 {
                return Err(format!("{}: invested is less than the ante the big blind posts for the table: what a player put in has the ante in it", name(p)));
            }
        }
        let put = |s: usize| posted.committed[s] + posted.bets[s];
        let (in_blinds, rest): (Vec<usize>, Vec<usize>) = (0..=bb).filter(|&s| player(s).is_none()).partition(|&s| s == bb || s + 1 == bb && !dead_sb);
        if *whole && others.len() > rest.len() {
            return Err(format!("folded_invested: {} players, and {} folded who were not in the blinds: what the blinds and the antes say is not said twice. If a blind folded after it put in more: leave out who sits where (seats, table_stacks) and give what every folded player put in, the blinds too", others.len(), rest.len()));
        }
        let least = rest.first().map_or(0, |&s| put(s));
        if let Some(&x) = others.iter().find(|&&x| x < least) {
            return Err(format!("folded_invested: {} is less than the ante everybody posts, which is in it", chips(x)));
        }
        folded.extend(in_blinds.into_iter().chain(rest.into_iter().skip(others.len())).map(put).filter(|&x| x > 0));
    } else if for_the_table {
        warn("ante_not_placed", "the big blind pays the ante, and the call does not say which player that is: if the big blind is still in, its ante is counted as chips that others have to match, and a short player may win too little of it. Give the blinds, and table_stacks with each player's seat or seats.in_pot".into());
    }
    let slack = Before::slack(pot, live.len());
    let told = live.iter().chain(&folded).sum::<i64>() + dead;
    let mut over = told - pot;
    if over > slack {
        if !others.is_empty() {
            return Err(format!("folded_invested: with it everybody put in {} (blinds and antes too), and the pot is {}", chips(told), chips(pot)));
        }
        if invested.iter().sum::<i64>() <= pot + slack {
            warn("pot_too_small", format!("the players put in {} with the blinds and antes of those who folded, and the pot is {}: what is too much is taken off the folded ones'. A dead small blind: seats.dead_sb", chips(told), chips(pot)));
        }
    }
    // (Off the largest: a short player's part of it is the last to go.)
    while over > 0 {
        let Some(most) = folded.iter_mut().max().filter(|x| **x > 0) else { break };
        let off = over.min(*most);
        *most -= off;
        over -= off;
    }
    // Chips that nobody matched, and no ante said that could explain them.
    if blinds.ante.is_none() || posts.is_none() && (ante == 0.0 || for_the_table) {
        let (most, rest) = (*live.iter().max().unwrap_or(&0), { let mut s = live.clone(); s.sort_unstable(); s.iter().rev().nth(1).copied().unwrap_or(0).max(folded.iter().copied().max().unwrap_or(0)) });
        if let Some(p) = live.iter().position(|&x| x == most && most > rest) {
            live[p] = rest;
            warn("invested_taken_as_ante", format!("{} put in more than anybody else: what is above the others' is taken as the ante of the big blind, dead money in the main pot. To say it: ante, ante_type, small_blind, big_blind, and table_stacks with each player's seat or seats.in_pot", name(p)));
        }
    }
    let most = live.iter().max().copied().unwrap_or(0);
    if pot - told > slack && live.iter().zip(&all_in).any(|(&x, &out)| out && x < most) {
        warn("pot_not_explained", format!("{} chips of the pot are of nobody the call names: they are taken as main pot, which a short player can win too. What players who folded put in: folded_invested (a number each), and their blinds and antes by small_blind, big_blind, ante, and table_stacks with each player's seat or seats.in_pot", chips(pot - told)));
    }
    folded.retain(|&x| x > 0);
    Ok((live, folded, warnings))
}
