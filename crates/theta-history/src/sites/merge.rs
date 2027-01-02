//! Merge network tournaments, an XML format (`C_nu` with its SAX handler `C_nv`).
//! Seats are numbered from 0 here and kept that way in [`Seat::seat`].

use super::{
    action, empty_seats, from_dealer, index_of, put, renumber, substring, Parser, Seats, State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::hand_error::HandError;
use crate::jtext::{cards, decimal, parse_double, parse_int, round, split, utf16_len, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::xml::{self, Attributes, Handler};
use crate::Site;
use theta_preflop::betting::ActionKind;

pub(crate) struct Merge {
    head: Pattern,
    dollars: Pattern,
    slashed: SimpleDateFormat,
    compact: SimpleDateFormat,
}

impl Merge {
    pub(crate) fn new() -> Merge {
        Merge {
            head: Pattern::new(r#"()\<game[^\>]*id\="[\d\-]+"[^\>]*\>"#, DOTALL | MULTILINE),
            dollars: Pattern::new(r"\$([\d\.\,]+)", 0),
            slashed: SimpleDateFormat::new("yyyy/MM/dd HH:mm:ss Z"),
            compact: SimpleDateFormat::new("yyyyMMddHHmmss"),
        }
    }
}

/// `C_nv`.
struct Game<'a> {
    parser: &'a Merge,
    round: Option<String>,
    hand: Hand,
    seats: Seats,
    hero_seat: i64,
    dealer: i64,
    small_blind: bool,
    /// Events of the current round; at its end the boards go first.
    pending: Vec<Event>,
}

impl Game<'_> {
    fn round_is(&self, name: &str) -> bool {
        self.round
            .as_deref()
            .is_some_and(|r| r.eq_ignore_ascii_case(name))
    }

    /// `new ly(Integer.parseInt(player), ..)`: the index is stored in a byte.
    fn act(
        &mut self,
        attributes: &Attributes,
        kind: ActionKind,
        chips: f64,
        all_in: bool,
    ) -> Thrown<()> {
        let player = parse_int(attributes.get("player"))?;
        if player < 0 || (player as i8) < 0 {
            return Err(HandError::PlayerIndex(player));
        }
        self.pending
            .push(action(player as i8 as usize, kind, chips, all_in)?);
        Ok(())
    }
}

/// `DecimalFormat.parse` inside a try block: a missing attribute throws, an unreadable number is 0.
fn lenient(text: Option<&str>) -> Thrown<f64> {
    let text = text.ok_or(HandError::Missing("amount"))?;
    Ok(decimal(Some(text)).unwrap_or(0.0))
}

impl Handler for Game<'_> {
    fn start(&mut self, name: &str, a: &Attributes) -> Thrown<()> {
        let is = |n: &str| name.eq_ignore_ascii_case(n);
        let kind = a.get("type");
        let kind_is = |k: &str| kind.is_some_and(|x| x.eq_ignore_ascii_case(k));
        if is("game") {
            self.hand.id = a.get("id").map(str::to_string);
            // data="date|name ($buy-in)|tournament id|.."
            let data = split(a.get("data").ok_or(HandError::Missing("data"))?, "|");
            let mut tournament = Tournament::new(Some(data.get(2).ok_or(HandError::ShortData)?), None);
            let mut m = self.parser.dollars.matcher(data[1]);
            if m.looking_at() {
                tournament.buy_in =
                    parse_double(m.group(1).map(|s| s.replace(',', "")).as_deref())?;
            }
            let start = a.get("starttime").ok_or(HandError::Missing("starttime"))?;
            let format = if start.contains('/') {
                &self.parser.slashed
            } else {
                &self.parser.compact
            };
            // A date that does not parse is only logged by HRC.
            if let Some(date) = format.parse_plain(start) {
                tournament.first_hand = Some(date);
                tournament.last_hand = Some(date);
                self.hand.date = Some(date);
            }
            self.hand.tournament = Some(tournament);
        } else if is("players") {
            self.dealer = parse_int(a.get("dealer"))? as i64;
        } else if is("player") {
            let balance = a.get("balance").ok_or(HandError::Missing("balance"))?.replace('$', "");
            // A balance that does not parse skips the player (the exception is caught around both steps).
            if let Ok(stack) = decimal(Some(&balance)) {
                let number = parse_int(a.get("seat"))?;
                let nickname = a.get("nickname").ok_or(HandError::PlayerWithoutName)?;
                put(
                    &mut self.seats,
                    number as i64,
                    Seat::new(nickname, number, stack),
                )?;
            }
        } else if is("round") {
            self.round = a.get("id").map(str::to_string);
        } else if is("cards") && kind_is("HOLE") {
            let shown = a.get("cards").ok_or(HandError::Missing("cards"))?.replace(',', "");
            self.hero_seat = parse_int(a.get("player"))? as i64;
            let seat = usize::try_from(self.hero_seat)
                .ok()
                .and_then(|i| self.seats.get_mut(i))
                .ok_or(HandError::SeatOutside)?;
            seat.as_mut().ok_or(HandError::CardsForEmptySeat)?.cards = cards(Some(&shown))?;
        } else if is("cards") && kind_is("COMMUNITY") {
            let shown = a.get("cards").ok_or(HandError::Missing("cards"))?.replace(',', "");
            // "POSTFLOP", "POSTTURN", "POSTRIVER": the fifth letter tells the street.
            let round = self.round.as_deref().ok_or(HandError::Missing("round"))?;
            let letter = round.chars().nth(4).ok_or(HandError::ShortRoundId)?;
            let last = || {
                let n = utf16_len(&shown);
                if n < 2 || !shown.is_char_boundary(shown.len() - 2) {
                    return Err(HandError::ShortBoard);
                }
                cards(Some(&shown[shown.len() - 2..]))
            };
            match letter {
                'F' => self.pending.push(Event::Board {
                    street: 0,
                    cards: cards(Some(&shown))?,
                }),
                'R' => self.pending.push(Event::Board {
                    street: 2,
                    cards: last()?,
                }),
                'T' => self.pending.push(Event::Board {
                    street: 1,
                    cards: last()?,
                }),
                _ => {}
            }
        } else if is("event") {
            if self.round_is("BLINDS") {
                let chips = match a.get("amount") {
                    Some(text) => decimal(Some(text)).unwrap_or(0.0),
                    None => 0.0,
                };
                if kind_is("SMALL_BLIND") {
                    self.small_blind = parse_int(a.get("player"))? >= 0;
                    self.hand.blind_chips[1] = chips;
                } else if kind_is("BIG_BLIND") {
                    parse_int(a.get("player"))?;
                    self.hand.blind_chips[0] = chips;
                } else if kind_is("ANTE") {
                    let so_far = round(self.hand.blind_chips[2] * 100.0) as f64 / 100.0;
                    self.hand.blind_chips[2] = chips.max(so_far);
                }
            } else if ["PREFLOP", "POSTFLOP", "POSTTURN", "POSTRIVER"]
                .iter()
                .any(|r| self.round_is(r))
            {
                if kind_is("CALL") {
                    let chips = lenient(a.get("amount"))?;
                    self.act(a, ActionKind::Call, chips, false)?;
                } else if kind_is("FOLD") {
                    self.act(a, ActionKind::Fold, 0.0, false)?;
                } else if kind_is("ALL_IN") {
                    let chips = lenient(a.get("amount"))?;
                    self.act(a, ActionKind::Raise, chips, true)?;
                } else if kind_is("RAISE") || kind_is("BET") {
                    let chips = lenient(a.get("amount"))?;
                    self.act(a, ActionKind::Raise, chips, false)?;
                } else if kind_is("CHECK") {
                    self.act(a, ActionKind::Check, 0.0, false)?;
                }
            }
        }
        Ok(())
    }

    fn text(&mut self, _: &str) -> Thrown<()> {
        Ok(())
    }

    fn end(&mut self, name: &str) -> Thrown<()> {
        if name.eq_ignore_ascii_case("round") {
            let (boards, actions): (Vec<Event>, Vec<Event>) = self
                .pending
                .drain(..)
                .partition(|e| matches!(e, Event::Board { .. }));
            self.hand.events.extend(boards);
            self.hand.events.extend(actions);
        }
        Ok(())
    }
}

impl Parser for Merge {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let (open, close) = (index_of(text, "<game"), index_of(text, "</game>"));
        if open < 0 || close < 0 {
            return Err(HandError::NoGameElement);
        }
        let game = substring(text, open, close + 7)?;
        let mut g = Game {
            parser: self,
            round: Some(String::new()),
            hand: Hand::new(Site::Merge, game),
            seats: empty_seats(),
            hero_seat: -1,
            dealer: -1,
            small_blind: false,
            pending: Vec::new(),
        };
        // Malformed XML and an exception in the handler both end in a rejected hand here.
        xml::parse(game, &mut g).map_err(|stop| HandError::Xml(Box::new(stop)))?;
        let mut hand = g.hand;
        hand.skip_sb = !g.small_blind;
        hand.seats = from_dealer(&g.seats, g.dealer, hand.skip_sb)?;
        if g.seats
            .iter()
            .flatten()
            .any(|s| s.seat as i64 == g.hero_seat)
        {
            hand.hero = hand
                .seats
                .iter()
                .rposition(|s| s.seat as i64 == g.hero_seat);
        }
        renumber(&mut hand)?;
        Ok(hand)
    }
}
