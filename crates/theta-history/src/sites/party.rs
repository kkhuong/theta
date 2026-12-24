//! PartyPoker tournaments: the format with "Trny:" and "Blinds(..)" in the
//! header (`C_nF_`) and the "Tourney Texas Holdem Game Table" format (`C_nH_`).

use super::{
    action, actor, after_big_blind, empty_seats, find, from_button, index_of, order, put,
    raises_to_totals, street_from_zero, substring, Parser, State,
};
use crate::jdate::{SimpleDateFormat, StrictFormat};
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::jtext::{amount, cards, lines, parse_double, parse_int, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;
use theta_runtime::compat;

/// `C_nF_`.
pub(crate) struct Party {
    head: Pattern,
    tournament: Pattern,
    blinds: Pattern,
    seat: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    buy_in: Pattern,
    zone: Pattern,
    date: SimpleDateFormat,
    /// Blind posts, read in fixed mode only (HRC reads none in this format).
    post: Pattern,
}

impl Party {
    pub(crate) fn new() -> Party {
        let f = DOTALL | MULTILINE;
        Party {
            head: Pattern::new(
                r"()\*+ Hand History for Game (\d+) \*+\s+NL[ ]*Texas Hold\'em [^\d]*([\d\.]+)? ?(?:USD|EUR)? ?(?:Buy-in)?[^\n\r]*-[ ]*((?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday).*?)\s+Table[ ]*.*?[ ]*\([ ]*Real Money[ ]*\)\s+Seat (\d+) is the button",
                f,
            ),
            tournament: Pattern::new(r"Trny: *(\d+) *Level: *\d+", 0),
            blinds: Pattern::new(
                r"Blinds(?:-Antes)? *\(([\d\,\.\' ]+)/([\d\,\.\' ]+)(?: *- *([\d\,\.\' ]+))?\)",
                0,
            ),
            seat: Pattern::new(
                r".*?([Ss]eat (\d{1,2}): ([^\t\n\x0B\f\r]+?) . ([\d\,\.]+) .)(.*)",
                f,
            ),
            action: Pattern::new(
                r"^([^\t\n\x0B\f\r]+?) (folds|calls \[(.+?)\]|is all-In  \[(.+?)\]|raises \[(.+?)\]|bets \[(.+?)\]|checks)",
                0,
            ),
            dealt: Pattern::new(r"^Dealt to ([^\t\n\x0B\f\r]+?) \[([\w\ ,]+)\]", 0),
            board: Pattern::new(
                r"\*{2} Dealing (Flop|Turn|River) \*{2} (\[[\w\ \,]+\] )?\[([\w\ \,]+)\]",
                0,
            ),
            buy_in: Pattern::new(
                r".*?NL ?Texas Hold\'em [^\d]*([\d\.]+) (?:USD|EUR) Buy-in",
                f,
            ),
            zone: Pattern::new(" [A-Z]{2,4} ", 0),
            date: SimpleDateFormat::new("EEEE,MMMM dd,HH:mm:ss yyyy"),
            post: Pattern::new(
                r"^([^\t\n\x0B\f\r]+?) posts (?:small|big) blind \[([\d\,\.]+)\]",
                MULTILINE,
            ),
        }
    }
}

impl Parser for Party {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::PartyPoker, text);
        let mut t = self.tournament.matcher(text);
        let tournament_id = if t.find() { t.group(1) } else { None };
        let mut b = self.blinds.matcher(text);
        if b.find() {
            hand.blind_chips[0] = amount(b.group(2))?;
            hand.blind_chips[1] = amount(b.group(1))?;
            if b.group(3).is_some() {
                hand.blind_chips[2] = amount(b.group(3))?;
            }
        }
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err("Hand Start not recognized.".into());
        }
        let button = parse_int(m.group(5))?;
        hand.id = m.group(2).map(str::to_string);
        // "Sunday, July 01, 14:41:45 EDT 2007" -> "Sunday,July 01,14:41:45 2007"
        let stamp = m
            .group(4)
            .unwrap_or("")
            .replace(" - ", " ")
            .replace(", ", ",");
        let stamp = self.zone.replace_all(&stamp, " ");
        let date = self
            .date
            .parse_plain(&stamp)
            .ok_or_else(|| format!("date \"{stamp}\""))?;
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(tournament_id, Some(date)));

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
        hand.seats = from_button(&seats, button as i64)?;
        // Fixed mode: a big blind posted and no small blind (a dead small blind, three players or more): the small
        // blind is skipped and the big blind acts last, as the PokerStars reader does. HRC always orders from the
        // button, so the first player after it is taken for the small blind and the next for the big blind.
        if !compat::hrc() {
            let (mut small, mut big) = (false, None);
            let mut m = self.post.matcher(text);
            while m.find() {
                if m.group(0).is_some_and(|g| g.contains("posts small blind")) {
                    small = true;
                } else if big.is_none() {
                    big = m.group(1).map(str::to_string);
                }
            }
            let players = seats.iter().flatten().count();
            if let Some(name) = big
                .filter(|n| !small && players > 2 && seats.iter().flatten().any(|s| &s.name == n))
            {
                hand.skip_sb = true;
                hand.seats = after_big_blind(&seats, Some(&name))?;
            }
        }

        let begin = index_of(text, "** Dealing down cards **");
        for line in lines(substring(text, begin, text.len() as i64)?) {
            let mut m = self.action.matcher(line);
            if m.find() {
                let verb = m.group(2).unwrap_or("");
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
                        false,
                    )?);
                } else if verb.starts_with("is all-In") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        amount(m.group(4))?,
                        true,
                    )?);
                } else if verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        amount(m.group(6))?,
                        false,
                    )?);
                } else if verb.starts_with("raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        amount(m.group(5))?,
                        false,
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

        // "raises [900]" and "is all-In  [425]" are what the player adds.
        let mut posts = Vec::new();
        let mut m = self.post.matcher(text);
        while m.find() {
            if let Some(p) = hand
                .seats
                .iter()
                .position(|s| Some(s.name.as_str()) == m.group(1))
            {
                posts.push((p, (amount(m.group(2))? * 100.0).round() as i64));
            }
        }
        raises_to_totals(&mut hand, &posts);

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

/// `C_nH_`.
pub(crate) struct PartyTourney {
    head: Pattern,
    blind: Pattern,
    ante: Pattern,
    seat: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    buy_in: Pattern,
}

impl PartyTourney {
    pub(crate) fn new() -> PartyTourney {
        PartyTourney {
            head: Pattern::new(
                r"\*+ Hand [Hh]istory [Ff]or Game (\w+) \*+\s+([\d\,\.]+)/([\d\,\.]+) Tourney Texas Holdem Game Table \(NL\) \(([^\)]+)\) \(([^\)]+)\) - ([\w \:]+)\s+Table [^-]+ -- Seat (\d+) is the button\s+",
                MULTILINE,
            ),
            blind: Pattern::new(
                r"([^\t\n\x0B\f\r]+?) posts (small|big) blind \((.+?)\)\s",
                0,
            ),
            ante: Pattern::new(r"([^\t\n\x0B\f\r]+?) posts ante \((.+?)\)\s", 0),
            seat: Pattern::new(r"Seat (\d{1,2}): ([^\t\n\x0B\f\r]+?) \((.+?)\)\s", 0),
            action: Pattern::new(
                r"^([^\t\n\x0B\f\r]+?) (folds|calls \(([\d\,\.]+)\)|raises ([\d\,\.]+) to ([\d\,\.]+)|bets ([\d\,\.]+)|checks)",
                0,
            ),
            dealt: Pattern::new(r"^Dealt to ([^\t\n\x0B\f\r]+?) \[([\w\ ,]+)\]", 0),
            board: Pattern::new(
                r"^\*{2} Dealing (Flop|Turn|River) \*{2} :  (\[[\w\ ,]+\])",
                0,
            ),
            buy_in: Pattern::new(r"Buyin [^\d]?([\d\.\,]+) (?:\+ [^\d]?([\d\.\,]+))?", 0),
        }
    }
}

impl Parser for PartyTourney {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::PartyPokerTourney, text);
        let mut m = self.head.matcher(text);
        if !m.find() {
            return Err("Hand Start not recognized.".into());
        }
        let button = parse_int(m.group(7))?;
        hand.id = m.group(1).map(str::to_string);
        hand.blind_chips[0] = amount(m.group(3))?;
        hand.blind_chips[1] = amount(m.group(2))?;
        let stamp = m.group(6).unwrap_or("");
        let date = StrictFormat::JavaDate
            .parse(stamp)
            .ok_or_else(|| format!("date \"{stamp}\""))?;
        hand.date = Some(date);
        let cost = m.group(5).unwrap_or("");
        hand.tournament = Some(Tournament::new(m.group(4), Some(date)));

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

        let begin = index_of(text, "** Dealing down cards **");
        let end = index_of(text, "** Summary **");
        for line in lines(substring(text, begin, end)?) {
            let mut m = self.action.matcher(line);
            if m.find() {
                let verb = m.group(2).unwrap_or("");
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
                        false,
                    )?);
                } else if verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        amount(m.group(6))?,
                        false,
                    )?);
                } else if verb.starts_with("raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        amount(m.group(5))?,
                        false,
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

        let mut m = self.buy_in.matcher(cost);
        if m.find() {
            if let Some(t) = hand.tournament.as_mut() {
                t.buy_in = amount(m.group(1))?;
                if m.group(2).is_some() {
                    t.fee = amount(m.group(2))?;
                }
            }
        }
        hand.moving_button = false;
        Ok(hand)
    }
}
