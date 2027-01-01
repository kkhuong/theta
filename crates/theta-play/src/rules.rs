//! Heads-up no-limit hold'em rules for Play vs theta: blinds, antes, min-raise, all-in for less,
//! who may re-raise, street changes, run-outs, side money (the uncalled part) and split pots.
//!
//! Integer chips throughout (Play uses a 200-chip big blind). Seats are fixed for the
//! session (0 = the human, 1 = theta); the button moves every hand. Heads-up the button posts
//! the small blind, acts first before the flop and last after it.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;
use serde::{Deserialize, Serialize};
use theta_postflop::cards::Card;

/// A move the rules do not allow now. Amounts in chips, of the whole bet ("to").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAllowed {
    HandOver,
    NotYourTurn,
    NothingToFoldTo,
    FacingABet,
    NothingToCall,
    /// No chips beyond the call, nobody left to raise, or an all-in for less that opens nothing again.
    NoRaise,
    TooMuch { to: i64, most: i64 },
    TooLittle { to: i64, least: i64, is_bet: bool },
}

impl fmt::Display for NotAllowed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotAllowed::HandOver => f.write_str("the hand is over"),
            NotAllowed::NotYourTurn => f.write_str("it is not your turn"),
            NotAllowed::NothingToFoldTo => f.write_str("nothing to fold to: check instead"),
            NotAllowed::FacingABet => f.write_str("facing a bet: call, raise or fold"),
            NotAllowed::NothingToCall => f.write_str("nothing to call: check instead"),
            NotAllowed::NoRaise => f.write_str("raising is not allowed here"),
            NotAllowed::TooMuch { to, most } => write!(f, "{to} is more than the stack allows (at most {most})"),
            NotAllowed::TooLittle { to, least, is_bet } => {
                write!(f, "{to} is too little: the smallest {} is to {least}", if *is_bet { "bet" } else { "raise" })
            }
        }
    }
}

impl std::error::Error for NotAllowed {}

impl Case for NotAllowed {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

/// Who posts an ante.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AnteType {
    #[default]
    None,
    /// Both players post the ante.
    Regular,
    /// The big blind posts the ante for the table (a "BB ante"; heads-up, one ante), after the blind:
    /// the blind first, then the ante from what is left (the 2024 TDA order and theta's default,
    /// 2026-12-16). Also read as "bb_blind_first".
    #[serde(alias = "bb_blind_first")]
    Bb,
    /// A BB ante posted before the blind (HRC's "ante first"): a big blind short of blind + ante pays
    /// the whole ante and is all-in for part of the blind.
    BbAnteFirst,
}

/// The table's chip structure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Structure {
    /// Stack of each player at the start of every hand, in chips (antes "on top" included).
    pub stack: i64,
    pub small_blind: i64,
    pub big_blind: i64,
    /// Ante per poster in chips (0: none).
    pub ante: i64,
    pub ante_type: AnteType,
}

/// One move a player may make. `RaiseTo` is a bet or a raise *to* that total for the street.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "to", rename_all = "snake_case")]
pub enum Move {
    Fold,
    Check,
    Call,
    RaiseTo(i64),
}

/// What happened, as the log keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Ante,
    SmallBlind,
    BigBlind,
    Fold,
    Check,
    Call,
    Bet,
    Raise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Act {
    pub seat: usize,
    /// 0 preflop .. 3 river.
    pub street: usize,
    pub kind: Kind,
    /// Chips this action put in.
    pub amount: i64,
    /// The player's total for the street after it (bets and raises: the "to").
    pub to: i64,
    /// For a raise: the bet it raised (the highest street total before it).
    pub over: i64,
    pub allin: bool,
}

/// What the player to act may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Legal {
    pub seat: usize,
    pub fold: bool,
    pub check: bool,
    /// Chips to add to call (all-in for less when it is the whole stack).
    pub call: Option<i64>,
    /// Smallest and largest total ("raise to") for a bet or raise. The smallest may be below a
    /// full raise only when it is the whole stack (all-in for less).
    pub raise: Option<(i64, i64)>,
    /// True when nobody has bet on this street yet (a bet, not a raise); preflop it is a raise.
    pub is_bet: bool,
}

/// One hand in progress or finished.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Table {
    pub structure: Structure,
    /// Seat of the button (small blind).
    pub button: usize,
    /// Chips behind.
    pub stacks: [i64; 2],
    /// Stacks at the start of the hand, before antes and blinds.
    pub start: [i64; 2],
    /// Chips put in during this street (blinds count preflop).
    pub street_bet: [i64; 2],
    /// Chips put in over the hand, without antes.
    pub committed: [i64; 2],
    /// Antes in the pot (dead money).
    pub dead: i64,
    pub street: usize,
    /// The last full bet or raise increment on this street (the minimum raise).
    pub last_inc: i64,
    /// Whether each player has acted since the last full bet or raise.
    pub acted: [bool; 2],
    pub to_act: Option<usize>,
    pub folded: Option<usize>,
    pub hole: [[Card; 2]; 2],
    /// Flop, turn and river as they will come; `board()` shows what has been dealt.
    pub runout: [Card; 5],
    pub log: Vec<Act>,
    pub finished: bool,
    /// Chips won or lost by each seat once the hand is over (final stack minus start).
    pub net: [i64; 2],
    /// Chips each seat took from the pot at the end.
    pub won: [i64; 2],
    /// An uncalled bet returned: (seat, chips).
    pub uncalled: Option<(usize, i64)>,
    /// Whether the hand reached a showdown.
    pub showdown: bool,
}

pub fn other(seat: usize) -> usize {
    1 - seat
}

impl Table {
    /// Post antes and blinds and deal: `hole[seat]` and the five board cards to come.
    pub fn new(
        structure: Structure,
        button: usize,
        hole: [[Card; 2]; 2],
        runout: [Card; 5],
    ) -> Table {
        let s = structure.stack;
        Table::with_stacks(structure, button, hole, runout, [s, s])
    }

    /// The same with each seat's own stack (a tournament between hands).
    pub fn with_stacks(
        structure: Structure,
        button: usize,
        hole: [[Card; 2]; 2],
        runout: [Card; 5],
        stacks: [i64; 2],
    ) -> Table {
        let mut t = Table {
            structure: structure.clone(),
            button,
            stacks,
            start: stacks,
            street_bet: [0; 2],
            committed: [0; 2],
            dead: 0,
            street: 0,
            last_inc: structure.big_blind,
            acted: [false; 2],
            to_act: None,
            folded: None,
            hole,
            runout,
            log: vec![],
            finished: false,
            net: [0; 2],
            won: [0; 2],
            uncalled: None,
            showdown: false,
        };
        let bb = other(button);
        // Antes before the blinds, except a BB ante posted blind first (the default `Bb`), which the
        // big blind pays after its blind from what is left.
        let (antes_first, antes_after): (Vec<usize>, Vec<usize>) = match structure.ante_type {
            AnteType::None => (vec![], vec![]),
            AnteType::Regular => (vec![button, bb], vec![]),
            AnteType::BbAnteFirst => (vec![bb], vec![]),
            AnteType::Bb => (vec![], vec![bb]),
        };
        t.post_antes(&antes_first);
        for (p, blind, kind) in [
            (button, structure.small_blind, Kind::SmallBlind),
            (bb, structure.big_blind, Kind::BigBlind),
        ] {
            let a = blind.min(t.stacks[p]);
            t.stacks[p] -= a;
            t.street_bet[p] = a;
            t.committed[p] = a;
            t.log.push(Act {
                seat: p,
                street: 0,
                kind,
                amount: a,
                to: a,
                over: 0,
                allin: t.stacks[p] == 0,
            });
        }
        t.post_antes(&antes_after);
        t.to_act = Some(button);
        // A player all-in from the blinds: nothing to decide beyond the other's call.
        t.settle_if_needed();
        t
    }

    /// Each poster pays the ante (dead money), at most what is left of the stack.
    fn post_antes(&mut self, posters: &[usize]) {
        if self.structure.ante <= 0 {
            return;
        }
        for &p in posters {
            if self.stacks[p] == 0 {
                continue; // all-in from the blind: nothing left for the ante
            }
            let a = self.structure.ante.min(self.stacks[p]);
            self.stacks[p] -= a;
            self.dead += a;
            self.log.push(Act {
                seat: p,
                street: 0,
                kind: Kind::Ante,
                amount: a,
                to: 0,
                over: 0,
                allin: self.stacks[p] == 0,
            });
        }
    }

    pub fn board(&self) -> &[Card] {
        match self.street {
            0 => &[],
            1 => &self.runout[..3],
            2 => &self.runout[..4],
            _ => &self.runout[..5],
        }
    }

    /// The pot now: antes plus everything committed.
    pub fn pot(&self) -> i64 {
        self.dead + self.committed[0] + self.committed[1]
    }

    /// The pot at the start of the current street.
    pub fn pot_at_street_start(&self) -> i64 {
        self.pot() - self.street_bet[0] - self.street_bet[1]
    }

    pub fn max_bet(&self) -> i64 {
        self.street_bet[0].max(self.street_bet[1])
    }

    pub fn legal(&self) -> Option<Legal> {
        let p = self.to_act?;
        let o = other(p);
        let facing = self.max_bet() - self.street_bet[p];
        let stack = self.stacks[p];
        // A bet beyond what the opponent can call is capped there (the rest would come back
        // uncalled): the bigger stack's "all-in" is the effective stack.
        let all_in_to = (self.street_bet[p] + stack).min(self.street_bet[o] + self.stacks[o]);
        let mut l = Legal {
            seat: p,
            fold: facing > 0,
            check: facing <= 0,
            call: None,
            raise: None,
            is_bet: false,
        };
        if facing > 0 {
            l.call = Some(facing.min(stack));
        }
        // A raise needs chips beyond the call, an opponent with chips, and the right to raise:
        // a player who has acted and faces only an incomplete (all-in for less) raise may not.
        let reopened = !self.acted[p];
        if stack > facing && self.stacks[o] > 0 && reopened && all_in_to > self.max_bet() {
            let min_to = (self.max_bet() + self.last_inc).min(all_in_to);
            l.raise = Some((min_to, all_in_to));
            l.is_bet = self.street > 0 && self.max_bet() == 0;
        }
        Some(l)
    }

    /// Apply the move of the player to act.
    pub fn apply(&mut self, m: Move) -> Result<(), NotAllowed> {
        let l = self.legal().ok_or(NotAllowed::HandOver)?;
        let p = l.seat;
        let o = other(p);
        let before = self.max_bet();
        match m {
            Move::Fold => {
                if !l.fold {
                    return Err(NotAllowed::NothingToFoldTo);
                }
                self.log.push(Act {
                    seat: p,
                    street: self.street,
                    kind: Kind::Fold,
                    amount: 0,
                    to: self.street_bet[p],
                    over: 0,
                    allin: false,
                });
                self.folded = Some(p);
                self.acted[p] = true;
                self.to_act = None;
                self.finish();
                return Ok(());
            }
            Move::Check => {
                if !l.check {
                    return Err(NotAllowed::FacingABet);
                }
                self.log.push(Act {
                    seat: p,
                    street: self.street,
                    kind: Kind::Check,
                    amount: 0,
                    to: self.street_bet[p],
                    over: 0,
                    allin: false,
                });
                self.acted[p] = true;
            }
            Move::Call => {
                let Some(c) = l.call else {
                    return Err(NotAllowed::NothingToCall);
                };
                self.put(p, c);
                self.log.push(Act {
                    seat: p,
                    street: self.street,
                    kind: Kind::Call,
                    amount: c,
                    to: self.street_bet[p],
                    over: 0,
                    allin: self.stacks[p] == 0,
                });
                self.acted[p] = true;
            }
            Move::RaiseTo(to) => {
                let Some((min_to, max_to)) = l.raise else {
                    return Err(NotAllowed::NoRaise);
                };
                if to > max_to {
                    return Err(NotAllowed::TooMuch { to, most: max_to });
                }
                if to < min_to {
                    return Err(NotAllowed::TooLittle { to, least: min_to, is_bet: l.is_bet });
                }
                let add = to - self.street_bet[p];
                self.put(p, add);
                let inc = to - before;
                let full = inc >= self.last_inc;
                if full {
                    self.last_inc = inc;
                    self.acted = [false, false];
                }
                let kind = if before == 0 { Kind::Bet } else { Kind::Raise };
                self.log.push(Act {
                    seat: p,
                    street: self.street,
                    kind,
                    amount: add,
                    to,
                    over: before,
                    allin: self.stacks[p] == 0,
                });
                self.acted[p] = true;
                let _ = o;
            }
        }
        self.advance(p);
        Ok(())
    }

    fn put(&mut self, p: usize, chips: i64) {
        self.stacks[p] -= chips;
        self.street_bet[p] += chips;
        self.committed[p] += chips;
    }

    /// After `p` acted (not a fold): next player, next street or the end.
    fn advance(&mut self, p: usize) {
        let o = other(p);
        let matched = self.street_bet[0] == self.street_bet[1];
        let short_allin =
            (0..2).any(|q| self.stacks[q] == 0 && self.street_bet[q] < self.max_bet());
        let round_over = (matched && self.acted[0] && self.acted[1])
            || (short_allin && self.street_bet[p] <= self.street_bet[o] && self.acted[p])
            || (matched && self.stacks[o] == 0 && self.acted[p]);
        if !round_over {
            // The other player acts unless they are all-in and have nothing to answer.
            if self.stacks[o] == 0 && self.street_bet[o] >= self.street_bet[p] {
                self.end_street();
            } else {
                self.to_act = Some(o);
            }
            return;
        }
        self.end_street();
    }

    fn end_street(&mut self) {
        self.to_act = None;
        if self.street == 3 {
            self.finish();
            return;
        }
        self.street += 1;
        self.street_bet = [0; 2];
        self.acted = [false; 2];
        self.last_inc = self.structure.big_blind;
        if self.stacks[0] == 0 || self.stacks[1] == 0 {
            // Nobody can bet any more: run the board out.
            self.street = 3;
            self.finish();
            return;
        }
        self.to_act = Some(other(self.button));
    }

    /// Blinds that put a player all-in before anyone acts.
    fn settle_if_needed(&mut self) {
        let p = self.button;
        let o = other(p);
        if self.stacks[p] == 0 && self.stacks[o] == 0 {
            self.street = 3;
            self.to_act = None;
            self.finish();
        } else if (self.stacks[p] == 0 && self.street_bet[p] <= self.street_bet[o])
            || (self.stacks[o] == 0 && self.street_bet[p] >= self.street_bet[o])
        {
            // A blind is all-in and covered: nothing to decide, run it out.
            self.street = 3;
            self.to_act = None;
            self.finish();
        }
    }

    /// Settle the pot: uncalled chips go back, then fold or showdown (an odd chip of a split
    /// goes to the big blind, the worst position).
    fn finish(&mut self) {
        self.to_act = None;
        self.finished = true;
        // Regular antes are each player's own money: a player all-in from a short ante wins from the other only as
        // much ante as he put in; the rest of the other's ante comes back.
        for p in 0..2 {
            let back = self.ante_returned(p);
            self.dead -= back;
            self.stacks[p] += back;
        }
        let contested = self.committed[0].min(self.committed[1]);
        for p in 0..2 {
            let extra = self.committed[p] - contested;
            if extra > 0 {
                self.uncalled = Some((p, extra));
                self.stacks[p] += extra;
                self.committed[p] -= extra;
            }
        }
        let pot = self.pot();
        if let Some(f) = self.folded {
            self.won[other(f)] = pot;
        } else {
            self.street = 3;
            self.showdown = true;
            let s = [0, 1].map(|p| self.strength(p));
            if s[0] > s[1] {
                self.won[0] = pot;
            } else if s[1] > s[0] {
                self.won[1] = pot;
            } else {
                let in_order = [other(self.button), self.button];
                in_order.into_iter().zip(theta_postflop::pots::chop(pot, 2)).for_each(|(p, share)| self.won[p] = share);
            }
        }
        for p in 0..2 {
            self.stacks[p] += self.won[p];
            self.net[p] = self.stacks[p] - self.start[p];
        }
    }

    /// Antes `p` posted (the log's ante lines).
    fn ante_posted(&self, p: usize) -> i64 {
        self.log
            .iter()
            .filter(|a| a.seat == p && a.kind == Kind::Ante)
            .map(|a| a.amount)
            .sum()
    }

    /// The part of `p`'s ante that the other player, all-in from a shorter regular ante, cannot win: it goes back
    /// to `p` when the hand ends. 0 for BB antes (dead money of the main pot) and equal antes.
    pub fn ante_returned(&self, p: usize) -> i64 {
        if self.structure.ante_type != AnteType::Regular {
            return 0;
        }
        (self.ante_posted(p) - self.ante_posted(other(p))).max(0)
    }

    /// The ante `p` paid in the end: what was posted less what came back ([`Table::ante_returned`]).
    pub fn ante_paid(&self, p: usize) -> i64 {
        self.ante_posted(p)
            - if self.finished {
                self.ante_returned(p)
            } else {
                0
            }
    }

    /// Seven-card strength of a seat with the whole board.
    pub fn strength(&self, p: usize) -> u32 {
        let mut cards = self.runout.to_vec();
        cards.extend_from_slice(&self.hole[p]);
        theta_postflop::eval::eval(&cards)
    }

    /// Whether the hand went all-in with cards still to come (for all-in adjusted EV): the
    /// street the money went in on, else None.
    pub fn allin_street(&self) -> Option<usize> {
        if self.folded.is_some() {
            return None;
        }
        let last = self
            .log
            .iter()
            .rev()
            .find(|a| !matches!(a.kind, Kind::Ante))?;
        let street = last.street;
        if (self.log.iter().any(|a| a.allin)) && street < 3 {
            Some(street)
        } else {
            None
        }
    }

    /// The street totals of everything on `street` in order, for the policy's lines.
    pub fn actions_on(&self, street: usize) -> Vec<Act> {
        self.log
            .iter()
            .filter(|a| {
                a.street == street
                    && !matches!(a.kind, Kind::Ante | Kind::SmallBlind | Kind::BigBlind)
            })
            .copied()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_postflop::cards::parse_card;

    fn c(s: &str) -> Card {
        parse_card(s).unwrap()
    }

    fn table(stack: i64, ante: i64, ante_type: AnteType, button: usize) -> Table {
        let s = Structure {
            stack,
            small_blind: 50,
            big_blind: 100,
            ante,
            ante_type,
        };
        Table::new(
            s,
            button,
            [[c("As"), c("Ks")], [c("Qh"), c("Qd")]],
            [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")],
        )
    }

    #[test]
    fn blinds_order_and_min_raise() {
        let mut t = table(10000, 0, AnteType::None, 0);
        assert_eq!(t.to_act, Some(0));
        let l = t.legal().unwrap();
        assert_eq!(l.call, Some(50));
        assert_eq!(l.raise, Some((200, 10000)));
        assert!(t.apply(Move::RaiseTo(150)).is_err());
        t.apply(Move::RaiseTo(250)).unwrap();
        // BB faces 250: min re-raise is 250 + 150.
        assert_eq!(t.legal().unwrap().raise, Some((400, 10000)));
        t.apply(Move::Call).unwrap();
        // Flop: the big blind (seat 1) acts first.
        assert_eq!(t.street, 1);
        assert_eq!(t.to_act, Some(1));
        assert_eq!(t.pot(), 500);
        let l = t.legal().unwrap();
        assert!(l.check && l.is_bet);
        assert_eq!(l.raise, Some((100, 9750)));
    }

    #[test]
    fn limp_gives_big_blind_the_option() {
        let mut t = table(10000, 0, AnteType::None, 1);
        t.apply(Move::Call).unwrap();
        assert_eq!(t.street, 0);
        assert_eq!(t.to_act, Some(0));
        let l = t.legal().unwrap();
        assert!(l.check);
        assert_eq!(l.raise, Some((200, 10000)));
        t.apply(Move::Check).unwrap();
        assert_eq!(t.street, 1);
        assert_eq!(t.to_act, Some(0), "big blind first after the flop");
    }

    #[test]
    fn all_in_for_less_does_not_reopen() {
        let s = Structure {
            stack: 10000,
            small_blind: 50,
            big_blind: 100,
            ante: 0,
            ante_type: AnteType::None,
        };
        let mut t = Table::new(
            s,
            0,
            [[c("As"), c("Ks")], [c("Qh"), c("Qd")]],
            [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")],
        );
        t.stacks[1] = 700; // the big blind has 700 behind after posting
        t.start[1] = 800;
        t.apply(Move::RaiseTo(600)).unwrap(); // SB raises to 600 (inc 500)
                                              // BB all-in to 800: inc 200 < 500, incomplete.
        t.apply(Move::RaiseTo(800)).unwrap();
        let l = t.legal().unwrap();
        assert_eq!(l.seat, 0);
        assert_eq!(l.call, Some(200));
        assert_eq!(
            l.raise, None,
            "an incomplete raise does not reopen the betting"
        );
        t.apply(Move::Call).unwrap();
        assert!(t.finished);
        assert!(t.showdown);
        // Contested 800 each; QQ loses to... board 2c7d9hTc3s: QQ beats AK high.
        assert_eq!(t.net[1], 800);
        assert_eq!(t.net[0], -800);
    }

    #[test]
    fn uncalled_bet_returns_and_fold() {
        let mut t = table(10000, 0, AnteType::None, 0);
        t.apply(Move::RaiseTo(10000)).unwrap();
        t.apply(Move::Fold).unwrap();
        assert_eq!(t.uncalled, Some((0, 9900)));
        assert_eq!(t.net, [100, -100]);
    }

    #[test]
    fn antes_regular_and_bb() {
        let t = table(10000, 10, AnteType::Regular, 0);
        assert_eq!(t.pot(), 170);
        assert_eq!(t.stacks, [9940, 9890]);
        let t = table(10000, 100, AnteType::Bb, 0);
        assert_eq!(t.pot(), 250);
        assert_eq!(t.stacks, [9950, 9800]);
        // Deep stacks: both BB orders post the same chips; only the log order differs.
        let a = table(10000, 100, AnteType::BbAnteFirst, 0);
        assert_eq!((a.pot(), a.stacks), (250, [9950, 9800]));
        let kinds = |t: &Table| t.log.iter().map(|x| x.kind).collect::<Vec<_>>();
        assert_eq!(kinds(&t), [Kind::SmallBlind, Kind::BigBlind, Kind::Ante]);
        assert_eq!(kinds(&a), [Kind::Ante, Kind::SmallBlind, Kind::BigBlind]);
        // A BB ante that takes more than the stack, posted ante first: the whole ante, half the blind.
        let s = Structure {
            stack: 150,
            small_blind: 50,
            big_blind: 100,
            ante: 100,
            ante_type: AnteType::BbAnteFirst,
        };
        let t = Table::new(
            s,
            0,
            [[c("As"), c("Ks")], [c("Qh"), c("Qd")]],
            [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")],
        );
        assert_eq!(t.committed[1], 50);
        assert_eq!(t.pot(), 200);
        // QQ wins the 200: +50 for the big blind.
        assert_eq!(t.net, [-50, 50]);
        // The small blind faces nothing more than a call of 0: blind covered, runs out.
        assert!(t.finished);
    }

    /// The default BB ante (`Bb`, the live preset) is posted blind first (the owner 2026-12-16, the 2024 TDA
    /// order): a big blind with 1.5bb at a 1bb blind + 1bb ante posts a live 1bb blind and 0.5bb of ante;
    /// ante first (`BbAnteFirst`) it posts the whole 1bb ante and 0.5bb of blind.
    #[test]
    fn short_big_blind_blind_first_by_default() {
        let short = |ante_type| {
            let s = Structure {
                stack: 300,
                small_blind: 100,
                big_blind: 200,
                ante: 200,
                ante_type,
            };
            Table::new(
                s,
                0,
                [[c("As"), c("Ks")], [c("Qh"), c("Qd")]],
                [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")],
            )
        };
        // Blind first: a live big blind of 1bb, 0.5bb dead; the small blind decides (call 0.5bb or fold).
        let t = short(AnteType::Bb);
        assert_eq!(
            (t.committed[1], t.street_bet[1], t.dead, t.stacks[1]),
            (200, 200, 100, 0)
        );
        assert_eq!(t.pot(), 400);
        assert!(!t.finished);
        let l = t.legal().unwrap();
        assert_eq!((l.seat, l.call, l.raise), (0, Some(100), None));
        let ante = t.log.iter().find(|a| a.kind == Kind::Ante).unwrap();
        assert_eq!((ante.amount, ante.allin), (100, true));
        // Ante first: the whole 1bb ante, 0.5bb of blind; the small blind's 0.5bb covers it and the hand runs out.
        let t = short(AnteType::BbAnteFirst);
        assert_eq!((t.committed[1], t.dead), (100, 200));
        assert!(t.finished);
        // "bb" (the default, also the live preset) and "bb_blind_first" both read as blind first.
        assert_eq!(
            serde_json::from_str::<AnteType>("\"bb\"").unwrap(),
            AnteType::Bb
        );
        assert_eq!(
            serde_json::from_str::<AnteType>("\"bb_blind_first\"").unwrap(),
            AnteType::Bb
        );
        assert_eq!(
            serde_json::from_str::<AnteType>("\"bb_ante_first\"").unwrap(),
            AnteType::BbAnteFirst
        );
    }

    #[test]
    fn stack_below_ante_wins_only_the_ante_it_matched() {
        // Only the stack-below-the-ante case (the full-ante case is full_ante_all_in_for_less_keeps_every_ante). The button has 50 chips at a 100 ante: all-in from the ante, nothing for the blind. It can win 50 of the
        // big blind's ante, not 100; the big blind's blind and the other 50 come back.
        let s = Structure {
            stack: 10000,
            small_blind: 50,
            big_blind: 100,
            ante: 100,
            ante_type: AnteType::Regular,
        };
        for (hole, button_wins) in [
            ([[c("As"), c("Ah")], [c("7c"), c("2d")]], true),
            ([[c("7c"), c("2d")], [c("As"), c("Ah")]], false),
        ] {
            let t = Table::with_stacks(
                s.clone(),
                0,
                hole,
                [c("Kc"), c("Qd"), c("9h"), c("5s"), c("3c")],
                [50, 10000],
            );
            assert!(t.finished);
            assert_eq!(t.pot(), 100);
            assert_eq!(t.net, if button_wins { [50, -50] } else { [-50, 50] });
            assert_eq!(t.stacks[0] + t.stacks[1], 10050);
            assert_eq!((t.ante_paid(0), t.ante_paid(1)), (50, 50));
            // The hand history says what came back (the blind and 50 of the ante), so its chips add up on import.
            let hh = crate::hh::write(&t, 1, 1, "2026/12/22 01:00:00 UTC", "ante 100 each", 1);
            assert!(
                hh.contains("Uncalled bet (150) returned to theta\n"),
                "{hh}"
            );
        }
    }

    /// The owner's rule: a player who posted the full ante and is then all-in for less than a bet still plays for
    /// every ante (dead money of the main pot); only the unmatched part of the bet comes back.
    #[test]
    fn full_ante_all_in_for_less_keeps_every_ante() {
        for (ante_type, antes) in [
            (AnteType::Regular, 200),
            (AnteType::Bb, 100),
            (AnteType::BbAnteFirst, 100),
        ] {
            let s = Structure {
                stack: 10000,
                small_blind: 50,
                big_blind: 100,
                ante: 100,
                ante_type,
            };
            // The button (small blind) has 450: after its ante (regular) 350 or 450 behind its blind.
            let mut t = Table::with_stacks(
                s,
                0,
                [[c("As"), c("Ah")], [c("7c"), c("2d")]],
                [c("Kc"), c("Qd"), c("9h"), c("5s"), c("3c")],
                [450, 10000],
            );
            t.apply(Move::Call).unwrap();
            // A bet above what the button can call is capped at its stack in heads-up (the rest would come back).
            let max = t.legal().unwrap().raise.unwrap().1;
            t.apply(Move::RaiseTo(max)).unwrap();
            t.apply(Move::Call).unwrap();
            assert!(t.finished, "{ante_type:?}");
            let matched = t.committed[0];
            assert_eq!(
                t.committed[1], matched,
                "{ante_type:?}: the unmatched raise came back"
            );
            assert_eq!(
                t.pot(),
                antes + 2 * matched,
                "{ante_type:?}: every ante stays in the pot"
            );
            assert_eq!(
                (t.ante_returned(0), t.ante_returned(1)),
                (0, 0),
                "{ante_type:?}"
            );
            assert_eq!(t.won[0], t.pot(), "{ante_type:?}: aces win all of it");
            assert_eq!(t.stacks[0] + t.stacks[1], 10450, "{ante_type:?}");
        }
    }

    #[test]
    fn split_pot_odd_chip_to_big_blind() {
        let s = Structure {
            stack: 10000,
            small_blind: 50,
            big_blind: 100,
            ante: 5,
            ante_type: AnteType::Bb,
        };
        // Both play the board: a straight on the board.
        let mut t = Table::new(
            s,
            0,
            [[c("2c"), c("3d")], [c("2h"), c("3s")]],
            [c("9c"), c("Td"), c("Jh"), c("Qc"), c("Ks")],
        );
        t.apply(Move::Call).unwrap();
        t.apply(Move::Check).unwrap();
        for _ in 0..3 {
            t.apply(Move::Check).unwrap();
            t.apply(Move::Check).unwrap();
        }
        assert!(t.finished && t.showdown);
        assert_eq!(t.pot(), 205);
        assert_eq!(t.won, [102, 103]);
        assert_eq!(t.net[0] + t.net[1], 0);
    }

    #[test]
    fn bets_are_capped_at_what_the_opponent_can_call() {
        let s = Structure {
            stack: 1000,
            small_blind: 50,
            big_blind: 100,
            ante: 0,
            ante_type: AnteType::None,
        };
        let mut t = Table::with_stacks(
            s,
            0,
            [[c("As"), c("Ks")], [c("Qh"), c("Qd")]],
            [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")],
            [3000, 800],
        );
        // The button (3000) can raise to the big blind's 800 at most.
        assert_eq!(t.legal().unwrap().raise, Some((200, 800)));
        t.apply(Move::RaiseTo(800)).unwrap();
        t.apply(Move::Call).unwrap();
        assert!(t.finished);
        assert_eq!(t.pot(), 1600);
        assert_eq!(t.net[0] + t.net[1], 0);
    }

    #[test]
    fn checks_through_and_bet_call() {
        let mut t = table(10000, 0, AnteType::None, 0);
        t.apply(Move::Call).unwrap();
        t.apply(Move::Check).unwrap();
        t.apply(Move::RaiseTo(100)).unwrap(); // BB bets 100 on the flop
        assert_eq!(t.legal().unwrap().raise, Some((200, 9900)));
        t.apply(Move::Call).unwrap();
        assert_eq!(t.street, 2);
        assert_eq!(t.pot(), 400);
        assert!(
            t.apply(Move::RaiseTo(50)).is_err(),
            "a bet below the big blind"
        );
    }
}
