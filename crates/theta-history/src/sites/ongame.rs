//! Ongame tournaments (`C_nz`).

use super::{
    action, actor, empty_seats, find, index_of, order, put, street_from_zero, substring, Parser,
    State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::hand_error::HandError;
use crate::jtext::{cards, decimal, lines, parse_double, parse_int, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;

pub(crate) struct Ongame {
    head: Pattern,
    blind: Pattern,
    ante: Pattern,
    seat: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    buy_in: Pattern,
    date: SimpleDateFormat,
}

impl Ongame {
    pub(crate) fn new() -> Ongame {
        let f = DOTALL | MULTILINE;
        Ongame {
            head: Pattern::new(
                r"()[\*]* History for hand T5-(\d+)-(\d+) \(.*?[\$\€]([\d\.\,]*)\) [\*]*\s+Start hand: (.*?)\s+Table: Table #\d+ \[\d+\] \(NO_LIMIT TEXAS_HOLDEM (\d+)/(\d+),(?: ante: (\d+),)? (?:Chips|TC)\)\s+User: (.*?)\s+Button: seat (\d+)",
                f,
            ),
            blind: Pattern::new(
                r".*?\s+([^:\t\n\x0B\f\r]+?) posts (small|big) blind \((\d+)\)",
                f,
            ),
            ante: Pattern::new(r".*?\s+([^:\t\n\x0B\f\r]+?) posts ante ([\d\,]+)\s", f),
            seat: Pattern::new(r".*?Seat (\d{1,2}): ([^:\t\n\x0B\f\r]+?) \((\d+)\)(.*)", f),
            action: Pattern::new(
                r"([^:\t\n\x0B\f\r]+?) (folds|calls ([\d\,]+)|raises ([\d\,]+) to ([\d\,]+)|bets ([\d\,]+)|checks)( \[all in\])?",
                0,
            ),
            dealt: Pattern::new(r".*?Dealing to ([^:\t\n\x0B\f\r]+?): \[([\w\ ,]+)\]", f),
            board: Pattern::new(r"\-{3} Dealing (flop|turn|river) \[([\w\ ,]+)\]", 0),
            buy_in: Pattern::new(
                r".*?[\*]* History for hand T5-\d+-\d+ \(.*[\$\€]([\d\.\,]*)\) [\*]*\s+",
                f,
            ),
            date: SimpleDateFormat::new("EEE MMM dd HH:mm:ss z yyyy"),
        }
    }
}

impl Parser for Ongame {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, original: &str, state: &mut State) -> Thrown<Hand> {
        let text = substring(original, 0, index_of(original, "Rake taken:"))?;
        let mut hand = Hand::new(Site::Ongame, text);
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err(HandError::NoHandStart);
        }
        let button = parse_int(m.group(10))?;
        let tournament_id = m.group(2);
        hand.id = Some(format!(
            "T5-{}-{}",
            m.group(2).unwrap_or(""),
            m.group(3).unwrap_or("")
        ));
        hand.blind_chips[0] = decimal(m.group(7))?;
        hand.blind_chips[1] = decimal(m.group(6))?;
        if m.group(8).is_some() {
            hand.blind_chips[2] = decimal(m.group(8))?;
        }
        let stamp = m.group(5).unwrap_or("").replace(" - ", " ");
        let date = self
            .date
            .parse(&stamp, &mut state.ongame_zone)
            .ok_or_else(|| HandError::Date(stamp.to_string()))?;
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(tournament_id, Some(date)));

        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.looking_at() {
            let number = parse_int(m.group(1))?;
            let stack = decimal(m.group(3))?;
            put(
                &mut seats,
                number as i64 - 1,
                Seat::new(m.group(2).unwrap_or(""), number, stack),
            )?;
            m.region(m.end(1), m.end(0));
        }

        let mut m = self.ante.matcher(text);
        let mut ante: f64 = 0.0;
        while m.looking_at() {
            ante = ante.max(decimal(m.group(2))?);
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

        let begin = index_of(text, "Dealing pocket cards");
        let end = index_of(text, "Summary:");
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
                    cards: cards(m.group(2))?,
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
            let value = parse_double(m.group(1))?;
            if let Some(t) = hand.tournament.as_mut() {
                t.buy_in = value;
            }
        }
        Ok(hand)
    }
}
