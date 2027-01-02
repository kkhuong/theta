//! 888poker (Pacific) tournaments (`C_mY_`).

use super::{
    action_at, actor, empty_seats, find, index_of, order, put, raises_to_totals, substring, Parser,
    State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::hand_error::HandError;
use crate::jtext::{amount, cards, lines, parse_int, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;

pub(crate) struct Pacific {
    head: Pattern,
    blind: Pattern,
    ante: Pattern,
    seat: Pattern,
    dealt: Pattern,
    action: Pattern,
    board: Pattern,
    date: SimpleDateFormat,
}

impl Pacific {
    pub(crate) fn new() -> Pacific {
        Pacific {
            head: Pattern::new(
                r"([\*]+) [-\w\s\.\ ]+Hand History for Game (\d+) [\*]+\s+(.*?)\/(.*?) Blinds No Limit Holdem - [\*]+ ?([\d\ \:]{19})?\s+Tournament \#(\d+) (?:(?:Free|(.+?)(?: \+ (.+?))?))(?: - Table \#(\d+))?(?: \d+ Max)? \(Real Money\)\s+Seat (\d+) is the button\s+",
                MULTILINE,
            ),
            blind: Pattern::new(
                r"([^:\t\n\x0B\f\r]+?) posts (small|big) blind \[(.+?)\]\s",
                0,
            ),
            ante: Pattern::new(r"([^:\t\n\x0B\f\r]+?) posts ante \[(.+?)\]\s", 0),
            seat: Pattern::new(
                r".*?(Seat (\d{1,2})\: ([^:\t\n\x0B\f\r]+?) \((.+?)\))(.*)",
                DOTALL | MULTILINE,
            ),
            dealt: Pattern::new(r"Dealt to ([^:\t\n\x0B\f\r]+?) \[ (\w{2}), (\w{2}) \]", 0),
            action: Pattern::new(
                r"([^:\t\n\x0B\f\r]+?) (folds|calls|raises|checks|bets)( \[(.+?)\])?",
                0,
            ),
            board: Pattern::new(
                r"\*{2} Dealing (flop|turn|river) \*{2} (\[\ [\w\, ]+\])?",
                0,
            ),
            date: SimpleDateFormat::new("dd MM yyyy HH:mm:ss"),
        }
    }
}

impl Parser for Pacific {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::Pacific, text);
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err(HandError::NoHandStart);
        }
        let button = parse_int(m.group(10))?;
        hand.id = m.group(2).map(str::to_string);
        hand.blind_chips[0] = amount(m.group(4))?;
        hand.blind_chips[1] = amount(m.group(3))?;
        let mut tournament = Tournament::new(m.group(6), None);
        if m.group(7).is_some() {
            tournament.buy_in = amount(m.group(7))?;
            if m.group(8).is_some() {
                tournament.fee = amount(m.group(8))?;
            }
        }
        // Without a date in the header HRC uses the time of the import; here the hand has none.
        if let Some(stamp) = m.group(5) {
            let stamp = stamp.replace(" - ", " ");
            let date = self
                .date
                .parse_plain(&stamp)
                .ok_or_else(|| HandError::Date(stamp.to_string()))?;
            hand.date = Some(date);
            tournament.first_hand = Some(date);
            tournament.last_hand = Some(date);
        }
        hand.tournament = Some(tournament);

        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.looking_at() {
            let number = parse_int(m.group(2))?;
            let stack = amount(m.group(4))?;
            put(
                &mut seats,
                number as i64 - 1,
                Seat::new(m.group(3).unwrap_or(""), number, stack),
            )?;
            m.region(m.end(1), m.end(0));
        }

        let mut m = self.ante.matcher(text);
        let mut ante = 0.0;
        while m.find() {
            ante = amount(m.group(2))?;
            m.region(m.end(1), m.end(0));
        }
        hand.blind_chips[2] = ante;

        let mut m = self.blind.matcher(text);
        let mut big_blind = None;
        hand.skip_sb = true;
        while m.find() {
            if m.group(2) == Some("small") {
                hand.skip_sb = false;
            } else {
                big_blind = m.group(1);
            }
            m.region(m.end(3), text.len());
        }
        hand.seats = order(&seats, big_blind, button as i64)?;
        // The blinds each player posted, for the street totals of the raises.
        let mut posts = Vec::new();
        let mut m = self.blind.matcher(text);
        while m.find() {
            if let Some(p) = hand
                .seats
                .iter()
                .position(|s| Some(s.name.as_str()) == m.group(1))
            {
                posts.push((p, (amount(m.group(3))? * 100.0).round() as i64));
            }
            m.region(m.end(3), text.len());
        }

        let begin = index_of(text, "** Dealing down cards **").max(0);
        let end = index_of(text, "** Summary **");
        let mut street: i8 = 0;
        for line in lines(substring(text, begin, end)?) {
            let mut m = self.action.matcher(line);
            if m.matches() {
                let verb = m.group(2).unwrap_or("");
                let Some(player) = actor(&hand.seats, m.group(1).unwrap_or("")) else {
                    continue;
                };
                // (long) (chips * 100.0): truncated, not rounded.
                let chips = |g: Option<&str>| Ok::<i64, HandError>((amount(g)? * 100.0) as i64);
                if verb.starts_with("checks") {
                    hand.events
                        .push(action_at(street, player, ActionKind::Check, 0, false)?);
                } else if verb.starts_with("folds") {
                    hand.events
                        .push(action_at(street, player, ActionKind::Fold, 0, false)?);
                } else if verb.starts_with("calls") {
                    hand.events.push(action_at(
                        street,
                        player,
                        ActionKind::Call,
                        chips(m.group(4))?,
                        false,
                    )?);
                } else if verb.starts_with("raises") || verb.starts_with("bets") {
                    hand.events.push(action_at(
                        street,
                        player,
                        ActionKind::Raise,
                        chips(m.group(4))?,
                        false,
                    )?);
                }
                continue;
            }
            let mut m = self.board.matcher(line);
            if m.matches() {
                street = match m.group(1).unwrap_or("").chars().next() {
                    Some('f') => 1,
                    Some('t') => 2,
                    Some('r') => 3,
                    _ => street,
                };
                hand.events.push(Event::Board {
                    street: street as i32,
                    cards: cards(m.group(2))?,
                });
                continue;
            }
            let mut m = self.dealt.matcher(line);
            if m.matches() {
                let player = find(&hand.seats, m.group(1).unwrap_or(""))?;
                hand.hero = Some(player);
                let both = format!("{}{}", m.group(2).unwrap_or(""), m.group(3).unwrap_or(""));
                hand.seats[player].cards = cards(Some(&both))?;
            }
        }
        // "raises [600]" is what the player adds.
        raises_to_totals(&mut hand, &posts);
        Ok(hand)
    }
}
