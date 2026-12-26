//! GGPoker tournaments (`C_nk`).

use super::{
    action, actor, empty_seats, find, index_of, order, put, street_from_zero, substring, Parser,
    State,
};
use crate::jdate::StrictFormat;
use crate::jregex::{Pattern, MULTILINE};
use crate::jtext::{amount, blinds, buy_in, cards, lines, parse_int, split, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;
use theta_runtime::compat;

pub(crate) struct Gg {
    head: Pattern,
    blind: Pattern,
    ante: Pattern,
    seat: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
}

impl Gg {
    pub(crate) fn new() -> Gg {
        Gg {
            head: Pattern::new(
                r"Poker Hand #(\w+): Tournament #(\w+), (.*?([\d\.\,]*)) Hold'em No Limit +- Level\d+ ?\(([^\(\)]+)(?:\([^\)]*\))?\) - (.*)\s+Table .* Seat #(\d+) is the button",
                MULTILINE,
            ),
            blind: Pattern::new(r"([^\t\n\x0B\f\r]+?): posts (small|big) blind (.+)\s", 0),
            ante: Pattern::new(r"([^\t\n\x0B\f\r]+?): posts the ante (.+)\s", 0),
            seat: Pattern::new(
                r"Seat (\d{1,2}): ([^\t\n\x0B\f\r]+?) \(([\d\,]+) in chips\)",
                0,
            ),
            action: Pattern::new(
                r"^([^\t\n\x0B\f\r]+?): (folds|calls ([\d\,\.]+)|raises ([\d\,\.]+) to ([\d\,\.]+)|bets ([\d\,\.]+)|checks)( and is all-in)?",
                0,
            ),
            dealt: Pattern::new(r"^Dealt to ([^\t\n\x0B\f\r]+?) \[([\w\ ,]+)\]", 0),
            board: Pattern::new(r"^\*{3} (FLOP|TURN|RIVER) \*{3} (\[[\w\ ,]+\])", 0),
        }
    }
}

impl Parser for Gg {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::GgPoker, text);
        let mut m = self.head.matcher(text);
        if !m.find() {
            return Err("Hand Start not recognized.".into());
        }
        let button = parse_int(m.group(7))?;
        hand.id = m.group(1).map(str::to_string);
        let tournament_id = format!("{} {}", m.group(2).unwrap_or(""), m.group(3).unwrap_or(""));
        // "small/big" or "small/big/ante"; anything else fails further down in HRC.
        let levels = blinds(&split(m.group(5).unwrap_or(""), "/"))?;
        let stamp = m.group(6).unwrap_or("");
        let date = StrictFormat::SlashedHour2
            .parse(stamp)
            .ok_or_else(|| format!("date \"{stamp}\""))?;
        let cost = m.group(4);
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(Some(&tournament_id), Some(date)));

        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.find() {
            let number = parse_int(m.group(1))?;
            let stack = amount(m.group(3))?;
            put(
                &mut seats,
                number as i64 - 1,
                Seat::new(m.group(2).unwrap_or(""), number, stack),
            )?;
        }

        let mut m = self.ante.matcher(text);
        let mut ante = 0.0;
        while m.find() {
            ante = amount(m.group(2))?;
            m.region(m.end(1), m.end(0));
        }
        hand.blind_chips = levels.ok_or("blinds not recognized")?;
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

        let begin = index_of(text, "** HOLE CARDS **");
        let end = index_of(text, "** SUMMARY **");
        for line in lines(substring(text, begin, end)?) {
            let mut m = self.action.matcher(line);
            if m.find() {
                let verb = m.group(2).unwrap_or("");
                // "and is all-in": HRC never reads it (every action is not all-in); fixed, it is kept.
                let all_in = !compat::hrc() && m.group(7).is_some();
                let Some(player) = actor(&hand.seats, m.group(1).unwrap_or(""))? else {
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
                        amount(m.group(3))?,
                        all_in,
                    )?);
                } else if verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        amount(m.group(6))?,
                        all_in,
                    )?);
                } else if verb.starts_with("raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        amount(m.group(5))?,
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

        let cost = buy_in(cost)?;
        if let Some(t) = hand.tournament.as_mut() {
            t.buy_in = cost[0];
            t.fee = cost[1];
        }
        hand.moving_button = false;
        Ok(hand)
    }
}
