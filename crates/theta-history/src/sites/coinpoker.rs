//! The "Game #..: Table .. - blinds - time date / X has the button" format
//! (`C_nJ_`). By elimination against HRC's list of supported sites this is
//! CoinPoker; the class itself does not name the site.

use super::{
    action, all_in_calls_that_raise, all_in_raises_for_less_are_calls, empty_seats, find, index_of,
    order, put, street_from_zero, substring, Parser, State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, MULTILINE};
use crate::jtext::{amount, cards, lines, parse_int, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;
use theta_runtime::compat;

pub(crate) struct CoinPoker {
    head: Pattern,
    blind: Pattern,
    ante: Pattern,
    seat: Pattern,
    dealt: Pattern,
    action: Pattern,
    shows: Pattern,
    board: Pattern,
    date: SimpleDateFormat,
}

impl CoinPoker {
    pub(crate) fn new() -> CoinPoker {
        CoinPoker {
            head: Pattern::new(
                r"Game #([0-9]+): Table ([€$0-9\.]+)?.* - ([0-9\.]+)\/([0-9\.]+)[\w\s\-']+?([€$0-9\.]+)? - ([0-9\:\s\/]+)[\r\n\*\w\s:()\.\-€$]+?([\w0-9\_\-]+) has the button",
                MULTILINE,
            ),
            blind: Pattern::new(
                r"([^:\t\n\x0B\f\r]+?) posts (small|big) blind ([0-9]+)\s",
                0,
            ),
            ante: Pattern::new(r"([^:\t\n\x0B\f\r]+?) posts ante ([0-9]+)\s", 0),
            seat: Pattern::new(
                r"Seat (\d{1,2})\: ([^:\t\n\x0B\f\r]+?) \(([^\)]+)\)( - ([€$0-9\.\,]+) bounty)?",
                0,
            ),
            dealt: Pattern::new(r"Dealt to ([^:\t\n\x0B\f\r]+?) \[(\w{2}) (\w{2})\]", 0),
            action: Pattern::new(
                r"([^:\t\n\x0B\f\r]+?) (folds|calls|raises|checks|bets) ?([0-9]+)?(.+)?",
                0,
            ),
            shows: Pattern::new(r"([^:\t\n\x0B\f\r]+?) shows ", 0),
            board: Pattern::new(
                r"\*{3} (Flop|Turn|River) \*{3}[\]\[\w\s]+?\[([\w\s]+)\]$",
                0,
            ),
            date: SimpleDateFormat::new("HH:mm:ss yyyy/MM/dd"),
        }
    }
}

impl Parser for CoinPoker {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::CoinPoker, text);
        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.find() {
            let number = parse_int(m.group(1))?;
            let mut seat = Seat::new(m.group(2).unwrap_or(""), number, amount(m.group(3))?);
            if m.group(4).is_some() {
                seat.bounty = amount(m.group(5))?;
            }
            put(&mut seats, number as i64 - 1, seat)?;
        }

        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err("Hand Start not recognized.".into());
        }
        // The button is given by name.
        let holder = m.group(7).unwrap_or("");
        let button = seats
            .iter()
            .rposition(|s| s.as_ref().is_some_and(|s| s.name == holder))
            .map_or(-1, |i| i as i64 + 1);
        hand.id = m.group(1).map(str::to_string);
        hand.blind_chips[0] = amount(m.group(4))?;
        hand.blind_chips[1] = amount(m.group(3))?;
        let buy_in = if m.group(2).is_some() {
            amount(m.group(2))?
        } else {
            0.0
        };
        let stamp = m.group(6).unwrap_or("");
        let date = self
            .date
            .parse_plain(stamp)
            .ok_or_else(|| format!("date \"{stamp}\""))?;
        hand.date = Some(date);
        let mut tournament = Tournament::new(None, Some(date));
        tournament.buy_in = buy_in;
        hand.tournament = Some(tournament);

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
        hand.seats = order(&seats, big_blind, button)?;

        // Players whose cards are shown at showdown are not the hero. The pattern has
        // to match a whole line, so this only catches a line that ends with "shows ".
        let showdown = index_of(text, "*** Showdown ***");
        let summary = index_of(text, "*** Summary ***");
        let mut shown: Vec<&str> = Vec::new();
        if showdown >= 0 {
            for line in lines(substring(text, showdown, summary)?) {
                let mut m = self.shows.matcher(line);
                if m.matches() {
                    shown.extend(m.group(1));
                }
            }
        }

        let begin = index_of(text, "*** Hole cards ***");
        for line in lines(substring(text, begin, summary)?) {
            let mut m = self.action.matcher(line);
            if m.matches() {
                let verb = m.group(2).unwrap_or("");
                // HRC takes an unknown name for the first player; fixed, the line is skipped (a chat line, or
                // someone not seated, acts for nobody).
                let player = match find(&hand.seats, m.group(1).unwrap_or("")) {
                    Ok(p) => p,
                    Err(_) if compat::hrc() => 0,
                    Err(_) => continue,
                };
                // "calls 405 and is all-in": HRC never reads the words (no action is all-in).
                let all_in = !compat::hrc() && m.group(4).is_some_and(|r| r.contains("all-in"));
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
                } else if verb.starts_with("raises") || verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        amount(m.group(3))?,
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
                let name = m.group(1).unwrap_or("");
                let player = find(&hand.seats, name)?;
                let both = format!("{}{}", m.group(2).unwrap_or(""), m.group(3).unwrap_or(""));
                hand.seats[player].cards = cards(Some(&both))?;
                if !shown.contains(&name) {
                    hand.hero = Some(player);
                }
            }
        }
        // Fixed mode: an all-in "call" above the bet faced is a raise; an all-in raise to no more is a call.
        let mut posts = Vec::new();
        let mut m = self.blind.matcher(text);
        while m.find() {
            if let Ok(p) = find(&hand.seats, m.group(1).unwrap_or("")) {
                posts.push((p, (amount(m.group(3))? * 100.0).round() as i64));
            }
        }
        all_in_calls_that_raise(&mut hand, &posts);
        all_in_raises_for_less_are_calls(&mut hand, &posts);
        Ok(hand)
    }
}
