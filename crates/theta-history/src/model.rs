//! A parsed hand: HRC's `C_mQ_` (the hand), `C_mO_` (a seat), `C_mR_` (the
//! tournament), and what HRC computes from them (`C_mN_`, `C_mP_`).
//!
//! The parsers work in chips as floating-point numbers, like HRC; the
//! conversion to the engine's integer hundredths is `Math.round(x * 100)`
//! ([`Hand::stacks`], [`Hand::blinds`]).

use super::jtext::{card_names, hand_class, to_hundredths};
use super::Site;
use theta_preflop::betting::{ActionKind, AnteType, HandSetup};

/// A player at the table (`C_mO_`).
#[derive(Debug, Clone, PartialEq)]
pub struct Seat {
    pub name: String,
    /// Seat number as the site prints it (the two XML formats count differently, see their parsers).
    pub seat: i32,
    /// Chips before blinds and antes.
    pub stack: f64,
    /// Bounty on the player's head, 0 if none.
    pub bounty: f64,
    /// Hole cards in hand-history notation (see [`super::jtext::cards`]); 0 if unknown.
    pub cards: u64,
}

impl Seat {
    pub(crate) fn new(name: &str, seat: i32, stack: f64) -> Seat {
        Seat {
            name: name.to_string(),
            seat,
            stack,
            bounty: 0.0,
            cards: 0,
        }
    }

    /// Hole cards, highest first ("Ah", "Kd"); empty if unknown.
    pub fn card_names(&self) -> Vec<String> {
        card_names(self.cards)
    }

    /// Hand class of the hole cards (`C_mO_.m1877_a`), `None` if unknown.
    pub fn hand_class(&self) -> Option<usize> {
        usize::try_from(hand_class(self.cards)).ok()
    }
}

/// A player's action (`ly`). `amount` is in hundredths of a chip: for a call
/// what the site printed after "calls", for a raise the total raised to
/// (where the site prints one), for a bet the bet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerAction {
    /// Street stored with the action: 0 to 3 for PokerStars-style parsers,
    /// -1 for the others, which only mark streets by board events. HRC never
    /// reads it for imported hands; use [`Hand::street_actions`].
    pub street: i8,
    /// Index into [`Hand::seats`].
    pub player: usize,
    pub kind: ActionKind,
    pub amount: i64,
    pub all_in: bool,
}

/// One entry of a hand's action list (`lA`: `ly` or `lx`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Action(PlayerAction),
    /// Community cards were dealt (`lx`). `street` is the number the parser
    /// stored: 1 to 3 for PokerStars-style parsers, 0 to 2 (or -1) for most
    /// others; only the position of the event in the list matters to HRC.
    /// `cards` are the cards the site printed last on that line.
    Board {
        street: i32,
        cards: u64,
    },
}

/// The tournament a hand belongs to (`C_mR_`).
#[derive(Debug, Clone, PartialEq)]
pub struct Tournament {
    /// Tournament number or name, whatever the site provides; `None` if the parser found none.
    pub id: Option<String>,
    /// Date of the first and of the last imported hand (milliseconds since 1970, see [`super::jdate`]).
    pub first_hand: Option<i64>,
    pub last_hand: Option<i64>,
    /// Buy-in without the fee, 0 if unknown.
    pub buy_in: f64,
    /// Fee (rake), 0 if unknown.
    pub fee: f64,
    /// Number of entrants (PKR only), 0 if unknown.
    pub entrants: i32,
}

impl Tournament {
    pub(crate) fn new(id: Option<&str>, date: Option<i64>) -> Tournament {
        Tournament {
            id: id.map(str::to_string),
            first_hand: date,
            last_hand: date,
            buy_in: 0.0,
            fee: 0.0,
            entrants: 0,
        }
    }
}

/// One hand as a parser read it (`C_mQ_`).
#[derive(Debug, Clone, PartialEq)]
pub struct Hand {
    /// The parser that read the hand.
    pub site: Site,
    /// Hand number.
    pub id: Option<String>,
    /// Milliseconds since 1970 (see [`super::jdate`]).
    pub date: Option<i64>,
    pub tournament: Option<Tournament>,
    /// Big blind, small blind and ante in chips.
    pub blind_chips: [f64; 3],
    /// Who posts the ante, from the posts of the hand; None: the text does not say (an ante in the header and no post that was read).
    pub ante_type: Option<AnteType>,
    /// The ante each seat posted, in chips; empty where the text lists none (and in HRC mode).
    pub antes: Vec<f64>,
    /// Why the solver cannot take the hand as it was played (its antes follow no rule the solver has).
    pub unsolvable: Option<String>,
    /// Nobody posted a small blind.
    pub skip_sb: bool,
    /// The site moves the button so that nobody misses a blind (set by the PokerStars-style parsers).
    pub moving_button: bool,
    /// Players in action order, ending with the blinds (heads-up: small blind, big blind).
    pub seats: Vec<Seat>,
    /// Index of the player whose hole cards are shown.
    pub hero: Option<usize>,
    pub events: Vec<Event>,
    /// The text the hand was read from.
    pub text: String,
}

impl Hand {
    pub(crate) fn new(site: Site, text: &str) -> Hand {
        Hand {
            site,
            id: None,
            date: None,
            tournament: None,
            blind_chips: [0.0; 3],
            ante_type: None,
            antes: Vec::new(),
            unsolvable: None,
            skip_sb: false,
            moving_button: false,
            seats: Vec::new(),
            hero: None,
            events: Vec::new(),
            text: text.to_string(),
        }
    }

    /// Stacks in hundredths of a chip (`C_mN_.m1875_b`).
    pub fn stacks(&self) -> Vec<i64> {
        self.seats.iter().map(|s| to_hundredths(s.stack)).collect()
    }

    /// Big blind, small blind and ante in hundredths of a chip (`C_mN_.m1867_a`).
    pub fn blinds(&self) -> [i64; 3] {
        self.blind_chips.map(to_hundredths)
    }

    /// Whether any player has a bounty (`C_mN_.m1874_b`): a progressive knockout tournament.
    pub fn has_bounties(&self) -> bool {
        self.seats.iter().any(|s| s.bounty > 0.0)
    }

    /// Bounties per player if there are any (the `bounties` of HRC's `HandSetup`).
    pub fn bounties(&self) -> Option<Vec<f64>> {
        self.has_bounties()
            .then(|| self.seats.iter().map(|s| s.bounty).collect())
    }

    /// The hand as a solver setup (`C_mN_.m1863_a`): stacks in action order,
    /// blinds, ante and who posts it, dead small blind, moving button. No
    /// straddle, ever; bounties are separate ([`Hand::bounties`]). HRC takes every ante as every player's, so HRC mode does; else a hand whose
    /// text does not say who posted its ante has no setup of its own ([`Hand::ante_unsaid`]).
    pub fn setup(&self) -> HandSetup {
        let [big, small, ante] = self.blinds();
        let mut setup = HandSetup::new(self.stacks(), big, small, ante)
            .with_compat(theta_preflop::compat::mode());
        if !theta_runtime::compat::hrc() {
            setup.ante_type = self.ante_type.unwrap_or(AnteType::Regular);
        }
        setup.skip_sb = self.skip_sb;
        setup.moving_button = self.moving_button;
        setup
    }

    /// Whether the hand has an ante and its text does not say who posted it.
    pub fn ante_unsaid(&self) -> bool {
        self.blind_chips[2] > 0.0 && self.ante_type.is_none()
    }

    /// The seat of the hero (`C_mN_.m1864_a`).
    pub fn hero_seat(&self) -> Option<&Seat> {
        self.hero.and_then(|h| self.seats.get(h))
    }

    /// The name HRC gives a calculation started from this hand: "H-" and the
    /// hand number if that starts with a digit (`CreateCalculationJob`).
    pub fn name(&self) -> Option<String> {
        let id = self.id.as_deref()?;
        Some(if id.starts_with(|c: char| c.is_ascii_digit()) {
            format!("H-{id}")
        } else {
            id.to_string()
        })
    }

    /// Actions of one street, 0 = preflop (`C_mN_.m1869_a`): the actions
    /// after the `street`-th board event.
    pub fn street_actions(&self, street: usize) -> Vec<PlayerAction> {
        let mut boards = 0;
        let mut out = Vec::new();
        for e in &self.events {
            match e {
                Event::Board { .. } => boards += 1,
                Event::Action(a) if boards == street => out.push(*a),
                Event::Action(_) => {}
            }
        }
        out
    }

    /// Preflop actions of one player (`C_mN_.m1876_b`).
    pub fn preflop_actions_of(&self, player: usize) -> Vec<PlayerAction> {
        self.street_actions(0)
            .into_iter()
            .filter(|a| a.player == player)
            .collect()
    }

    /// Preflop actions of the hero (`C_mN_.m1862_a`).
    pub fn hero_actions(&self) -> Vec<PlayerAction> {
        self.hero
            .map_or_else(Vec::new, |h| self.preflop_actions_of(h))
    }

    /// The hero's effective stack in hundredths (`C_mP_.m1879_a`): his stack,
    /// or the largest stack he can still play against if that is smaller: the
    /// players behind him and those before him who have not folded. -1
    /// without a hero or without such opponents.
    pub fn effective_stack(&self) -> i64 {
        let Some(hero) = self.hero else { return -1 };
        let stacks = self.stacks();
        let opponents = (0..self.seats.len()).filter(|&p| {
            p > hero
                || (p < hero
                    && self
                        .preflop_actions_of(p)
                        .first()
                        .is_none_or(|a| a.kind != ActionKind::Fold))
        });
        match opponents.map(|p| stacks[p]).max() {
            Some(largest) => stacks[hero].min(largest),
            None => -1,
        }
    }

    /// `C_mP_.m1882_a`: whether the hand can be reviewed as a push-or-fold
    /// decision. The first player before or at the hero's seat who did not
    /// fold must have raised or gone all-in; with `strict` (HRC's "only
    /// hands without further action" option) nobody may have acted twice
    /// preflop and nothing may have happened on the flop.
    pub fn is_push_fold(&self, strict: bool) -> bool {
        let hero = self.hero.map_or(-1, |h| h as i64);
        let preflop = self.street_actions(0);
        let first = preflop
            .iter()
            .find(|a| a.kind != ActionKind::Fold && a.player as i64 <= hero);
        if let Some(a) = first {
            if a.kind != ActionKind::Raise && !a.all_in {
                return false;
            }
        }
        if !strict {
            return true;
        }
        let flop_action = !self.street_actions(1).is_empty();
        !(0..self.seats.len()).any(|p| self.preflop_actions_of(p).len() > 1 || flop_action)
    }
}
