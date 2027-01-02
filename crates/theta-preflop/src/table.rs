//! The table after a line of a hand, as a reader shows it: what is behind, in front and in the middle, who is all-in, what a call costs and
//! what comes next. Everything is read off the engine's own [`Position`]; nobody outside replays blinds, antes and bets a second time.

use theta_runtime::err;
use theta_runtime::error::Error;
use crate::betting::{Action, ActionKind, HandSetup, Position};
use serde::Serialize;

/// What follows a line.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Then {
    /// A player acts.
    Decision,
    /// The betting of the street is over and goes on on the next one.
    Street,
    /// Nobody can bet any more: the cards decide.
    Showdown,
    /// One player is left.
    Win,
}

/// Amounts in the caller's chips, lists by seat (in the order they act before the flop).
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Table {
    /// What each player has behind.
    pub stacks: Vec<f64>,
    /// What each player put in on this street, blinds and straddles too, antes not; a player who folded keeps what he had put in.
    pub bets: Vec<f64>,
    pub folded: Vec<bool>,
    /// Still in the hand with nothing behind.
    pub all_in: Vec<bool>,
    /// Everything in the middle: bets, antes, a splash pot.
    pub pot: f64,
    /// The largest bet of the street.
    pub bet: f64,
    pub then: Then,
    /// What the player to act has to add to call; 0 where he may check, null where nobody acts.
    pub to_call: Option<f64>,
    /// The seats that act after the player to act if nobody raises, in order.
    pub still_to_act: Vec<usize>,
    /// What the player to act can raise to; null where he cannot, or nobody acts.
    pub raise: Option<Raise>,
}

/// The totals a player can raise to on this street. An amount below `least` is lifted to it, and one of `all_in` or more is the all-in, in this order:
/// `least` can be above `all_in`.
#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
pub struct Raise {
    pub least: f64,
    /// The whole stack, or as much as anybody left can call.
    pub all_in: f64,
}

/// A hand followed action by action.
#[derive(Clone)]
pub struct Line<'a> {
    pub at: Position<'a>,
    /// What each player had when the street began, his blind not yet taken off.
    had: Vec<i64>,
}

impl<'a> Line<'a> {
    pub fn new(setup: &'a HandSetup) -> Self {
        let at = Position::new(setup);
        let had = at.state.stacks.iter().zip(&at.state.bets).map(|(s, b)| s + b).collect();
        Line { at, had }
    }

    /// Follows a line as a result writes it (`F, R250, C150`), dealing the streets in between. The amounts are taken as they are: the tree
    /// that has them is the caller's, HRC's too.
    pub fn follow(mut self, line: &str) -> Result<Self, Error> {
        for token in line.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            self = self.take(token)?;
        }
        Ok(self)
    }

    fn take(mut self, token: &str) -> Result<Self, Error> {
        let wrong = |why: &str| err!("\"{token}\" {why}");
        while self.at.actor.is_none() {
            if self.then() != Then::Street {
                return Err(wrong("comes after the end of the hand"));
            }
            self = self.next_street();
        }
        let (setup, state) = (self.at.setup, &self.at.state);
        let seat = self.at.actor.unwrap();
        let amount = || token.get(1..).and_then(|t| t.parse::<f64>().ok()).filter(|x| x.is_finite() && *x >= 0.0).map(|x| setup.grain.units(x)).ok_or_else(|| wrong("has no amount"));
        let (own, before) = (state.stacks[seat], state.bets[seat]);
        let (kind, amount, all_in) = match token.as_bytes()[0] {
            b'F' => (ActionKind::Fold, 0, false),
            b'X' => (ActionKind::Check, 0, false),
            // (A pack of ranges names no amount.)
            b'C' if token.len() == 1 => self.at.call().actions.last().map(|a| (ActionKind::Call, a.amount, a.all_in)).unwrap(),
            b'C' => amount().map(|x| (ActionKind::Call, x, x >= own))?,
            b'R' => amount().map(|x| (ActionKind::Raise, x, x >= self.at.max_raise))?,
            _ => return Err(wrong("is no action")),
        };
        let paid = match kind {
            ActionKind::Raise => amount - before,
            _ => amount,
        };
        if !(0..=own).contains(&paid) {
            return Err(wrong("is not what the player has"));
        }
        self.at = self.at.apply(Action { street: state.street, player: seat as u8, kind, amount, all_in, grain: setup.grain });
        Ok(self)
    }

    /// The next street of the betting.
    pub fn next_street(self) -> Self {
        let at = self.at.next_street();
        Line { had: at.state.stacks.clone(), at }
    }

    pub fn then(&self) -> Then {
        let state = &self.at.state;
        match () {
            _ if state.unfolded_players().len() < 2 => Then::Win,
            // (The engine asks a player all-in from his blind too: there is nothing he decides.)
            _ if self.at.actor.is_some_and(|seat| !state.is_all_in(seat)) => Then::Decision,
            _ if state.live_players() > 1 && state.street < 3 => Then::Street,
            _ => Then::Showdown,
        }
    }

    pub fn table(&self) -> Table {
        let (state, n) = (&self.at.state, self.at.state.players());
        let chips = |x: i64| self.at.setup.grain.chips(x);
        // Whoever would still be asked if everyone from here on folded: a raiser is not, a player all-in from his blind neither.
        let mut still_to_act = vec![];
        if self.at.actor.is_some() {
            let mut at = self.at.fold();
            while let Some(seat) = at.actor {
                if !at.state.is_all_in(seat) {
                    still_to_act.push(seat);
                }
                at = at.fold();
            }
        }
        Table {
            stacks: state.stacks.iter().map(|&x| chips(x)).collect(),
            bets: self.had.iter().zip(&state.stacks).map(|(had, left)| chips(had - left)).collect(),
            folded: (0..n).map(|i| state.is_folded(i)).collect(),
            all_in: (0..n).map(|i| state.is_all_in(i) && !state.is_folded(i)).collect(),
            pot: chips(state.pot()),
            bet: chips(state.max_bet()),
            then: self.then(),
            to_call: self.at.actor.map(|_| if self.at.can_check() { 0.0 } else { chips(self.at.call().actions.last().map_or(0, |a| a.amount)) }),
            still_to_act,
            raise: self.at.actor.filter(|_| self.at.can_raise()).map(|_| Raise { least: chips(self.at.min_raise), all_in: chips(self.at.max_raise) }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::{AnteType, Straddle};

    fn hand(stacks: &[i64], ante: i64) -> HandSetup {
        HandSetup::new(stacks.iter().map(|x| x * 100).collect(), 10_000, 5_000, ante * 100)
    }

    #[test]
    fn a_raise_folds_and_a_call() {
        let h = hand(&[2000, 2000, 2000, 2000], 0);
        let t = Line::new(&h).follow("R250, F, F").unwrap().table();
        assert_eq!((t.stacks, t.bets, t.pot, t.to_call, t.then), (vec![1750.0, 2000.0, 1950.0, 1900.0], vec![250.0, 0.0, 50.0, 100.0], 400.0, Some(150.0), Then::Decision));
        assert_eq!(Line::new(&h).follow("R250").unwrap().table().still_to_act, [2, 3]);
        assert_eq!(Line::new(&h).follow("R250").unwrap().table().raise, Some(Raise { least: 400.0, all_in: 2000.0 }));
        // All-in for less than a raise, and nothing to raise with.
        assert_eq!(Line::new(&hand(&[700, 850, 2000], 0)).follow("R700").unwrap().table().raise, Some(Raise { least: 1300.0, all_in: 850.0 }));
        assert_eq!(Line::new(&hand(&[700, 700, 2000], 0)).follow("R700").unwrap().table().raise, None);
        // The raiser is not asked again.
        assert_eq!(Line::new(&h).follow("F, R250, F, R900, F").err(), None);
        assert_eq!(Line::new(&h).follow("F, R250, F, R900").unwrap().table().still_to_act, Vec::<usize>::new());
        let end = Line::new(&h).follow("R250, F, F, C150").unwrap();
        assert_eq!((end.table().then, end.table().to_call, end.next_street().table().bets), (Then::Street, None, vec![0.0; 4]));
        assert_eq!(Line::new(&h).follow("F, F, F").unwrap().then(), Then::Win);
        // The big blind is all-in from his blind: after the raise nobody decides.
        assert_eq!(Line::new(&hand(&[2000, 2000, 100], 0)).follow("F, R300").unwrap().then(), Then::Showdown);
        // An all-in for what can be called: the rest stays behind, and he is all-in.
        let jam = Line::new(&hand(&[2000, 900, 800], 0)).follow("R900, F").unwrap().table();
        assert_eq!((jam.all_in, jam.stacks, jam.still_to_act), (vec![true, false, false], vec![1100.0, 850.0, 700.0], vec![]));
        for bad in ["R9000", "Q", "R", "C-1", "F, F, F, F, F"] {
            assert!(Line::new(&h).follow(bad).is_err(), "{bad}");
        }
    }

    /// 300 hands of 2 to 9 players with every ante, straddle and uneven stacks: no chip is lost, what a table says is what the next one has.
    #[test]
    fn no_chip_is_lost_on_random_lines() {
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut ends = 0;
        for _ in 0..300 {
            let n = 2 + next(8);
            let mut h = hand(&(0..n).map(|_| 20 + 10 * next(300) as i64).collect::<Vec<_>>(), [0, 10, 100][next(3)]);
            h.ante_type = [AnteType::Regular, AnteType::BigBlindAnteFirst, AnteType::BigBlindBlindFirst][next(3)];
            h.skip_sb = n > 2 && next(4) == 0;
            if n > 3 && !h.skip_sb {
                h.straddle = [Straddle::Off, Straddle::Single, Straddle::Double, Straddle::Button][next(4)];
            }
            let whole: i64 = h.stacks.iter().sum();
            let mut line = Line::new(&h);
            let mut text: Vec<String> = vec![];
            while line.then() != Then::Win {
                if line.at.actor.is_none() {
                    if line.then() != Then::Street {
                        break;
                    }
                    line = line.next_street();
                }
                let at = &line.at;
                let step = match next(5) {
                    0 if !at.can_check() => at.fold(),
                    1 | 2 if at.can_raise() => at.raise_to(at.min_raise + next(3) as i64 * 20_000),
                    _ if at.can_check() => at.check(),
                    _ => at.call(),
                };
                let (seat, asked) = (at.actor.unwrap(), line.table());
                let done = *step.actions.last().unwrap();
                text.push(done.to_string());
                line = line.follow(&done.to_string()).unwrap();
                assert_eq!((&line.at.state, line.at.actor, line.at.actions.last()), (&step.state, step.actor, Some(&done)), "{h:?} {text:?}");
                let t = line.table();
                assert_eq!((t.pot + t.stacks.iter().sum::<f64>()) * 100.0, whole as f64, "{h:?} {text:?}");
                if done.kind == ActionKind::Call {
                    assert_eq!(asked.stacks[seat] - t.stacks[seat], asked.to_call.unwrap(), "{h:?} {text:?}");
                }
                assert_eq!(t.bet, (0..n).filter(|&i| !t.folded[i]).map(|i| t.bets[i]).fold(0.0, f64::max), "{h:?} {text:?}");
            }
            assert_eq!(Line::new(&h).follow(&text.join(", ")).unwrap().table().pot, line.table().pot, "{h:?} {text:?}");
            ends += 1;
        }
        assert_eq!(ends, 300);
    }
}
