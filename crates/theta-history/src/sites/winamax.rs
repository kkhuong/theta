//! Winamax tournaments (`C_nL_`).

use super::{
    action, actor, after_big_blind, empty_seats, find, index_of, put, street_from_zero, substring,
    Parser, State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::hand_error::HandError;
use crate::jtext::{cards, decimal, lines, parse_double, parse_int, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;

pub(crate) struct Winamax {
    head: Pattern,
    seat: Pattern,
    blind: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    buy_in: Pattern,
    bold: Pattern,
    date: SimpleDateFormat,
}

impl Winamax {
    pub(crate) fn new() -> Winamax {
        let f = DOTALL | MULTILINE;
        Winamax {
            head: Pattern::new(
                r"()Winamax Poker - Tournament .*? HandId: #((?:\d+\-)*\d+) - Holdem no limit \((?:(\d+)\/)?(\d+)\/(\d+)\) - (.*?) UTC\s+Table: \'[^\(]*\((\d+)\)(?:#\d+)?\' [^#]*? Seat #(\d+) is the button",
                f,
            ),
            seat: Pattern::new(
                r"Seat (\d{1,2}): ([^\t\n\x0B\f\r]+?) \(([\d\,\.]+)(?:, ([\d\,\.]+)[^\d]* bounty)?\)",
                0,
            ),
            blind: Pattern::new(
                r".*?\s+([^\t\n\x0B\f\r]+?) posts (small|big) blind ([\d\,]+)\s",
                f,
            ),
            action: Pattern::new(
                r"([^\t\n\x0B\f\r]+?) (folds|calls ([\d\,]+)|raises ([\d\,]+) to ([\d\,]+)|bets ([\d\,]+)|checks)( and is all-in)?",
                0,
            ),
            dealt: Pattern::new(r"Dealt to ([^\t\n\x0B\f\r]+?) \[([\w\ ]+)\]", 0),
            board: Pattern::new(
                r"\*{3} (FLOP|TURN|RIVER) \*{3} (\[[\w\ ]+\] )?\[([\w\ ]+)\]",
                0,
            ),
            buy_in: Pattern::new(
                r".*?Winamax Poker - Tournament .*? buyIn: ([\d\,\.]+)[$€]?.{3}([\d\,\.]+)[$€]?.*?",
                f,
            ),
            bold: Pattern::new(r"\[\/?b\]", 0),
            date: SimpleDateFormat::new("yyyy/MM/dd HH:mm:ss"),
        }
    }
}

impl Parser for Winamax {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, original: &str, _: &mut State) -> Thrown<Hand> {
        // Hands pasted from a forum carry [b] tags around the street markers.
        let replaced = self.bold.replace_all(original, " *** ");
        let text = replaced.as_str();
        let mut hand = Hand::new(Site::Winamax, text);
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err(HandError::NoHandStart);
        }
        parse_int(m.group(8))?;
        hand.id = m.group(2).map(str::to_string);
        hand.blind_chips[0] = decimal(m.group(5))?;
        hand.blind_chips[1] = decimal(m.group(4))?;
        if m.group(3).is_some() {
            hand.blind_chips[2] = decimal(m.group(3))?;
        }
        let stamp = m.group(6).unwrap_or("").replace(" - ", " ");
        let date = self
            .date
            .parse_plain(&stamp)
            .ok_or_else(|| HandError::Date(stamp.to_string()))?;
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(m.group(7), Some(date)));

        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.find() {
            let number = parse_int(m.group(1))?;
            let mut seat = Seat::new(m.group(2).unwrap_or(""), number, decimal(m.group(3))?);
            if m.group(4).is_some() {
                seat.bounty = parse_double(m.group(4))?;
            }
            put(&mut seats, number as i64 - 1, seat)?;
        }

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
        hand.seats = after_big_blind(&seats, big_blind)?;

        let begin = index_of(text, "*** ANTE/BLINDS ***");
        let end = index_of(text, "*** SUMMARY ***");
        for line in lines(substring(text, begin, end)?) {
            let mut m = self.action.matcher(line);
            if m.find() {
                let verb = m.group(2).unwrap_or("");
                let all_in = m.group(7).is_some();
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
                        all_in,
                    )?);
                } else if verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(6))?,
                        all_in,
                    )?);
                } else if verb.starts_with("raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(5))?,
                        all_in,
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
            let comma = |g: Option<&str>| parse_double(g.map(|s| s.replace(',', ".")).as_deref());
            let buy_in = comma(m.group(1))?;
            let fee = comma(m.group(2))?;
            if let Some(t) = hand.tournament.as_mut() {
                t.buy_in = buy_in;
                t.fee = fee;
            }
        }
        Ok(hand)
    }
}
