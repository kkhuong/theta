//! The game a table plays, and how closely its lines are told apart.

use super::super::tree::Act;
use crate::rules::{BetAction, Hand, Setup};

/// The most cards a player may throw in one draw here.
pub(super) const MAX_DRAW: usize = 3;
/// Chips at limit 10/20 that four bets in each of the four rounds (240) do not use up.
pub const DEEP_STACK: u32 = 400;

/// How closely the pot is looked at where lines are merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pots {
    Exact,
    /// Pots that differ by less than this many percent, roughly, are treated alike.
    Steps(u32),
}

/// What is remembered of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Detail {
    pub pots: Pots,
    /// Who bet last in the round before.
    pub bettor: bool,
    /// How many draws before the latest one are remembered, card counts of every seat.
    pub earlier_draws: u8,
}

/// How closely the other seats are looked at where lines are merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Crowd {
    /// Every seat by its place, chips and cards drawn.
    Exact,
    /// For larger tables. With two players in, as [`Crowd::Exact`]. With more, seats count after the first draw in the
    /// order they act, whoever folded between them, drawing two cards or more is one thing, and a player owes chips
    /// or does not. With more than three, the others count after the first draw only by how many of them drew and owe
    /// what; with more than four, only by who stood pat.
    Grouped,
}

#[derive(Clone, Debug)]
pub struct TableSpec {
    /// Seats, stacks and stakes.
    pub setup: Setup,
    /// Draws still to come. Earlier rounds are played passively.
    pub draws: u8,
    pub max_draw: u8,
    /// Bets and raises a round. The rules may stop earlier. The owner plays four, a bet and three raises; the WSOP
    /// allows five (2025 rules, 100b).
    pub max_bets: u8,
    pub crowd: Crowd,
    /// What is remembered where two players are left.
    pub two_way: Detail,
    /// What is remembered where more are.
    pub multiway: Detail,
    /// With this many draws left or more, the trained player's own draw is sampled. 0: never.
    pub sample_draws_from: u8,
    /// Passes that read the same tables before what they learned is added: as many threads can work at once. The
    /// answer depends on it.
    pub batch: u64,
    pub seed: u64,
}

impl TableSpec {
    /// A whole hand for `players`, each with `stack` chips.
    pub fn whole_hand(players: usize, stack: u32, seed: u64) -> Self {
        const FULL: Detail = Detail {
            pots: Pots::Exact,
            bettor: true,
            earlier_draws: 0,
        };
        let setup = Setup {
            stacks: vec![stack; players],
            players_left_in_event: players,
            ..Setup::six_max(seed)
        };
        Self {
            setup,
            draws: 3,
            max_draw: 3,
            max_bets: 4,
            crowd: Crowd::Exact,
            two_way: FULL,
            multiway: FULL,
            sample_draws_from: 2,
            batch: 4,
            seed,
        }
    }

    /// The end of a tournament: two players, 20 big blinds each, raises without a limit (eight are kept; more teach
    /// nothing worth their memory).
    pub fn heads_up() -> Self {
        Self {
            max_bets: 8,
            ..Self::whole_hand(2, 200, 1)
        }
    }

    /// How the rows of a file are to be read: the rules by which a [`View`] is made, and what a row holds. Raise it with
    /// any change to them; `views_are_made_as_they_always_were` fails until then. In version 1:
    /// - seats count from the button; in a grouped crowd after the first draw, from the first to act, and with more than
    ///   three in, the others are sorted by what shows of them;
    /// - a pot (without the chips that live seats show) of `b` big blinds is step `round(ln(b) / ln(1 + step))`;
    /// - `behind` is a stack at the start of the round, at most what can still be bet;
    /// - a row has one list of buckets per bet, in the order fold, check, call, bet, raise of those allowed, or two for a
    ///   draw: standing pat, and the draw the file offers the hand. Buckets are numbered by strength, then cards drawn.
    const VIEW_RULES: u32 = 1;

    /// The game and what is remembered of it, in words and numbers that stay the same when the program changes. Files
    /// carry it: two trainings are the same one only if it is the same.
    pub fn describe(&self) -> String {
        let s = &self.setup;
        let detail = |d: &Detail| {
            let pots = match d.pots {
                Pots::Exact => "exact".to_string(),
                Pots::Steps(x) => format!("steps of {x}%"),
            };
            // Named only where there are any: files made before it could be said have none.
            let earlier = match d.earlier_draws {
                0 => String::new(),
                n => format!(r#","earlier_draws":{n}"#),
            };
            format!(r#"{{"pots":"{pots}","last_bettor":{}{earlier}}}"#, d.bettor)
        };
        let crowd = match self.crowd {
            Crowd::Exact => "exact",
            Crowd::Grouped => "grouped",
        };
        format!(
            concat!(
                r#"{{"game":"badugi","betting":"fixed limit","table":"{}-max","stacks":{:?},"button":{},"#,
                r#""blinds":[{},{}],"limits":[{},{}],"ante":0,"bets_a_round":{},"heads_up_event":{},"draws":{},"#,
                r#""most_cards_a_draw":{},"values":"chips","seats":"{}","two_way":{},"multiway":{},"view_rules":{}}}"#
            ),
            s.stacks.len(),
            s.stacks,
            s.button,
            s.stakes.small_blind(),
            s.stakes.big_blind(),
            s.stakes.small_bet(),
            s.stakes.big_bet(),
            self.max_bets,
            s.players_left_in_event == 2,
            self.draws,
            self.max_draw,
            crowd,
            detail(&self.two_way),
            detail(&self.multiway),
            Self::VIEW_RULES,
        )
    }

    /// What is remembered with `live` players still in.
    pub(super) fn detail(&self, live: usize) -> Detail {
        if live > 2 {
            self.multiway
        } else {
            self.two_way
        }
    }

    /// The hand Theta keeps a strategy of for `players`.
    pub fn kept(players: usize) -> Self {
        if players == 2 {
            Self::heads_up()
        } else {
            Self::deep(players)
        }
    }

    /// Whether no line of play puts anyone all in: two rounds of small bets and two of big ones, all raised to the most.
    pub fn never_all_in(&self) -> bool {
        self.setup.stacks.iter().all(|&x| x > self.most_bet())
    }

    /// The most chips a player can put in. Every stack above it plays alike.
    pub fn most_bet(&self) -> u32 {
        let s = &self.setup.stakes;
        2 * u32::from(self.max_bets) * (s.small_bet() + s.big_bet())
    }

    /// [`Self::kept`] with other stacks, in big blinds, everyone the same.
    pub fn kept_with(players: usize, big_blinds: u32) -> Self {
        let mut spec = Self::kept(players);
        let chips = big_blinds.saturating_mul(spec.setup.stakes.big_blind());
        spec.setup.stacks.fill(chips);
        spec
    }

    /// The hand of a larger table: so deep that nobody is ever all in, which makes it that of
    /// every deeper stack too. Looked at as closely as memory and hours of training allow.
    pub fn deep(players: usize) -> Self {
        let small = players <= 3;
        let crowd = if small { Crowd::Exact } else { Crowd::Grouped };
        let two_way = Detail {
            pots: Pots::Steps(25),
            bettor: true,
            earlier_draws: 0,
        };
        let multiway = Detail {
            pots: Pots::Steps(50),
            bettor: small,
            earlier_draws: 0,
        };
        Self {
            crowd,
            two_way,
            multiway,
            batch: if small { 4 } else { 10 },
            ..Self::whole_hand(players, DEEP_STACK, 1)
        }
    }
}

/// The bets a player may choose from.
pub(in crate::solve) fn bets(h: &Hand, spec: &TableSpec) -> Vec<BetAction> {
    let mut b = h.legal_bets();
    if h.bets_made() >= spec.max_bets {
        b.retain(|a| !matches!(a, BetAction::Bet | BetAction::Raise));
    }
    b
}

/// All a player may do at a decision: its bets, or at a `draw` each number of cards.
pub(super) fn acts(h: &Hand, draw: bool, spec: &TableSpec) -> Vec<Act> {
    if draw {
        (0..=spec.max_draw).map(Act::Draw).collect()
    } else {
        bets(h, spec).into_iter().map(Act::Bet).collect()
    }
}

pub(in crate::solve) fn after(h: &Hand, a: Act) -> Hand {
    let mut x = h.clone();
    match a {
        Act::Bet(b) => x.bet(b),
        // Which cards go does not matter: only the number is seen.
        Act::Draw(count) => x.draw((1 << count) - 1),
    }
    .expect("an action the rules offered");
    x
}
