//! Cake Poker tournaments (`C_nd`). Which site this format belongs to is
//! inferred from HRC's list of supported sites; the class does not say.

use super::{
    action, actor, all_in_raises_for_less_are_calls, empty_seats, find, index_of, order, put,
    street_from_zero, substring, Parser, State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::hand_error::HandError;
use crate::jtext::{cards, decimal, lines, parse_double, parse_int, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;

pub(crate) struct Cake {
    head: Pattern,
    blind: Pattern,
    /// The blind posts with their amounts.
    post: Pattern,
    ante: Pattern,
    seat: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    buy_in: Pattern,
    date: SimpleDateFormat,
}

impl Cake {
    pub(crate) fn new() -> Cake {
        let f = DOTALL | MULTILINE;
        Cake {
            head: Pattern::new(
                r"()Hand\#([\w\d]+) - [^\n]* T(\d+) [^\n]*-- [\$\€]([\d\.]+) \+ [\$\€]([\d\.]+) [^\n]*-- (\d+)\/(\d+)\/(\d+) NL Hold\'em -- ([^\n]+)\nDealer: Seat (\d+)",
                f,
            ),
            blind: Pattern::new(
                r".*?\s+([^\n\x0B\f\r]+?): posts (small|big) blind ([\d\,]+)\s",
                f,
            ),
            post: Pattern::new(
                r"^([^\n\x0B\f\r]+?): posts (?:small|big) blind ([\d\,]+)",
                MULTILINE,
            ),
            ante: Pattern::new(r".*? posts ante of ([\d\,]+)\s", f),
            seat: Pattern::new(
                r".*?(Seat (\d{1,2}): ([^\n\x0B\f\r]+?) \(([\d\,\.]+) in chips\))(.*)",
                f,
            ),
            action: Pattern::new(
                r"^([^\n\x0B\f\r]+?): (folds|calls ([\d\,]+)|raises to ([\d\,]+)|bets ([\d\,]+)|checks|is all in ([\d\,]+))",
                0,
            ),
            dealt: Pattern::new(r"Dealt to ([^\n\x0B\f\r]+?) \[([\w\ \,]+)\]", 0),
            board: Pattern::new(
                r"\*{3} (FLOP|TURN|RIVER) \*{3} (\[[\w\,]+\],)?\[([\w\,]+)\]",
                0,
            ),
            buy_in: Pattern::new(
                r"Hand\#[\w\d]+ - [^\n]* T\d+ [^\n]*-- [\$\€]([\d\.]+) \+ [\$\€]([\d\.]+) [^\n]*-- (\d+)\/(\d+)\/(\d+) NL Hold\'em -- ([^\n]+)",
                f,
            ),
            date: SimpleDateFormat::new("yyyy/MM/dd - HH:mm:ss"),
        }
    }
}

impl Parser for Cake {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::Cake, text);
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err(HandError::NoHandStart);
        }
        let button = parse_int(m.group(10))?;
        hand.id = m.group(2).map(str::to_string);
        hand.blind_chips[0] = decimal(m.group(8))?;
        hand.blind_chips[1] = decimal(m.group(7))?;
        let stamp = m.group(9).unwrap_or("").replace('.', "/");
        let date = self
            .date
            .parse_plain(&stamp)
            .ok_or_else(|| HandError::Date(stamp.to_string()))?;
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(m.group(3), Some(date)));

        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.looking_at() {
            let number = parse_int(m.group(2))?;
            let digits = m.group(4).unwrap_or("").replace(['.', ','], "");
            let stack = decimal(Some(&digits))?;
            put(
                &mut seats,
                number as i64 - 1,
                Seat::new(m.group(3).unwrap_or(""), number, stack),
            )?;
            m.region(m.end(1), m.end(0));
        }

        let mut m = self.ante.matcher(text);
        let mut ante: f64 = 0.0;
        while m.looking_at() {
            ante = ante.max(decimal(m.group(1))?);
            m.region(m.end(1), m.end(0));
        }
        hand.blind_chips[2] = ante;

        let mut m = self.blind.matcher(text);
        let mut big_blind = None;
        hand.skip_sb = true;
        while m.looking_at() {
            if m.group(2) == Some("small") {
                hand.skip_sb = false;
            } else {
                big_blind = m.group(1);
            }
            m.region(m.end(3), text.len());
        }
        hand.seats = order(&seats, big_blind, button as i64)?;

        let begin = index_of(text, "Dealt to ");
        let end = index_of(text, "***SHOW DOWN***");
        for line in lines(substring(text, begin, end)?) {
            let mut m = self.action.matcher(line);
            if m.find() {
                let verb = m.group(2).unwrap_or("");
                let Some(player) = actor(&hand.seats, m.group(1).unwrap_or("")) else {
                    continue;
                };
                if verb.starts_with("checks") {
                    hand.events
                        .push(action(player, ActionKind::Check, 0.0, false)?);
                } else if verb.starts_with("folds") {
                    hand.events
                        .push(action(player, ActionKind::Fold, 0.0, false)?);
                } else if verb.starts_with("calls") {
                    hand.events.push(action(
                        player,
                        ActionKind::Call,
                        decimal(m.group(3))?,
                        false,
                    )?);
                } else if verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(5))?,
                        false,
                    )?);
                } else if verb.starts_with("raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(4))?,
                        false,
                    )?);
                } else if verb.starts_with("is all in") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(6))?,
                        true,
                    )?);
                }
                continue;
            }
            let mut m = self.board.matcher(line);
            if m.matches() {
                let street = street_from_zero(m.group(1).unwrap_or(""));
                hand.events.push(Event::Board {
                    street,
                    cards: cards(m.group(3))?,
                });
                continue;
            }
            let mut m = self.dealt.matcher(line);
            if m.matches() {
                let player = find(&hand.seats, m.group(1).unwrap_or(""))?;
                hand.hero = Some(player);
                hand.seats[player].cards = cards(m.group(2))?;
            }
        }

        let mut m = self.buy_in.matcher(text);
        if m.looking_at() {
            let buy_in = parse_double(m.group(1))?;
            let fee = parse_double(m.group(2))?;
            if let Some(t) = hand.tournament.as_mut() {
                t.buy_in = buy_in;
                t.fee = fee;
            }
        }
        // "is all in X" (a street total) for no more than the bet faced is a call.
        let mut posts = Vec::new();
        let mut m = self.post.matcher(text);
        while m.find() {
            if let Ok(p) = find(&hand.seats, m.group(1).unwrap_or("")) {
                posts.push((p, (decimal(m.group(2))? * 100.0).round() as i64));
            }
        }
        all_in_raises_for_less_are_calls(&mut hand, &posts);
        Ok(hand)
    }
}
