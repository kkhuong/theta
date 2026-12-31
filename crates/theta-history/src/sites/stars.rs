//! PokerStars tournaments (`C_nI_`) and the same format without a blind
//! level in the header (`C_ng`, the last parser HRC tries).

use super::{
    action_at, actor, after_big_blind, button_slot, dead_small_blind, empty_seats, find, index_of,
    put, rotate, substring, Parser, Seats, State,
};
use crate::jdate::StrictFormat;
use crate::jregex::{Pattern, MULTILINE};
use crate::jtext::{
    amount, buy_in, cards, lines, parse_double, parse_int, round, strip, utf16_prefix, Thrown,
};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;

pub(crate) struct Stars {
    site: Site,
    head: Pattern,
    ante: Pattern,
    seat: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    /// Blind posts.
    blind: Pattern,
}

impl Stars {
    fn with_head(site: Site, head: &str) -> Stars {
        Stars {
            site,
            head: Pattern::new(head, MULTILINE),
            ante: Pattern::new(r"^([^\t\n\x0B\f\r]+?) posts the ante ([\d\,]+)$", MULTILINE),
            seat: Pattern::new(
                r"Seat (\d{1,2}): ([^\t\n\x0B\f\r]+?) \([^ 0-9]*([\d\,\.]+) in chips(?:, [^\d ]*([\d\,\.]+) bounty)?\)( is sitting out | out of hand )?",
                0,
            ),
            action: Pattern::new(
                r"^([^\t\n\x0B\f\r]+?): (folds|calls [^ 0-9]*([\d\,\.]+)|raises [^ 0-9]*([\d\,\.]+) to [^ 0-9]*([\d\,\.]+)|bets [^ 0-9]*([\d\,\.]+)|checks)( and is all-in)?",
                0,
            ),
            dealt: Pattern::new(r"^Dealt to ([^\t\n\x0B\f\r]+?) \[([\w\ ]+)\]", 0),
            board: Pattern::new(
                r"^\*{3} (FLOP|TURN|RIVER) \*{3} (\[[\w\ ]+\] )?\[([\w\ ]+)\]",
                0,
            ),
            blind: Pattern::new(r"^([^\t\n\x0B\f\r]+?): posts (small|big) blind ", MULTILINE),
        }
    }

    /// `C_nI_`.
    pub(crate) fn new() -> Stars {
        Stars::with_head(
            Site::PokerStars,
            r"(\w{1,30}) (?:Home Game )?(?:Game|Hand) #(\d+):.* Tournament .*?#(\d+), (.*?)Hold.em No Limit[^-]*- (?:Match Round .*)?Level.*\(([\d\,\.]+)/([\d\,\.]+)(?: - Ante [^\)]*)?(?:\([^\)]*\))?\)[^-]*- (.*?)(?: \[.*?\])?\s+Table \'(.*?)\'.*? Seat #(\d+) is the button",
        )
    }

    /// `C_ng`.
    pub(crate) fn without_level() -> Stars {
        Stars::with_head(
            Site::StarsFormat,
            r"(\w{1,30} )?(?:Home Game )?(?:Game|Hand) #(\d+):.* Tournament .*?#(\d+), (.*?)Hold.em No Limit \(([\d\,\.]+)/([\d\,\.]+)[^\)]*\) (.*?)(?: \[.*?\])?\s+Table \'(.*?)\'.*? Seat #(\d+) is the button",
        )
    }

    /// `C_nI_.m2022_a`: the seats, without players sitting out.
    fn seats(&self, text: &str) -> Thrown<Seats> {
        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.find() {
            if m.group(5).is_none() {
                let number = parse_int(m.group(1))?;
                let mut seat = Seat::new(m.group(2).unwrap_or(""), number, amount(m.group(3))?);
                if m.group(4).is_some() {
                    seat.bounty = parse_double(m.group(4))?;
                }
                put(&mut seats, number as i64 - 1, seat)?;
            }
        }
        Ok(seats)
    }

    /// `C_nI_.m2025_a`: action order from the button's seat number. If that
    /// seat is empty (the button busted), the occupied seat before it stands in.
    fn from_button(seats: &Seats, button: i32) -> Thrown<Vec<Seat>> {
        let players = seats.iter().flatten().count();
        let mut index = seats
            .iter()
            .rposition(|s| s.as_ref().is_some_and(|s| s.seat == button));
        if index.is_none() {
            let mut best_seat = -1;
            for (i, seat) in seats.iter().enumerate() {
                if let Some(seat) = seat {
                    let n = seat.seat;
                    if index.is_none()
                        || (best_seat > button && (n < button || n > best_seat))
                        || (best_seat < button && n < button && n > best_seat)
                    {
                        index = Some(i);
                        best_seat = n;
                    }
                }
            }
        }
        let index = index.ok_or("no players")?;
        Ok(rotate(seats, index, button_slot(players)))
    }

    /// The players in action order: after the big blind where the small blind is dead
    /// (`skip_sb`), else from the button.
    fn order(&self, hand: &mut Hand, seats: &Seats, button: i32, text: &str) -> Thrown<Vec<Seat>> {
        let (mut small, mut big) = (false, None);
        let mut m = self.blind.matcher(text);
        while m.find() {
            if m.group(2) == Some("small") {
                small = true;
            } else if big.is_none() {
                big = m.group(1).map(str::to_string);
            }
        }
        match dead_small_blind(seats, small, big) {
            Some(name) => {
                hand.skip_sb = true;
                after_big_blind(seats, Some(&name))
            }
            None => Stars::from_button(seats, button),
        }
    }

    /// `C_nI_.m2023_a`: hole cards, actions and boards between the two markers.
    fn actions(&self, hand: &mut Hand, text: &str) -> Thrown<()> {
        let mut begin = index_of(text, "*** HOLE CARDS ***");
        if begin < 0 {
            begin = index_of(text, "HOLE CARDS");
        }
        let mut end = index_of(text, "*** SUMMARY ***");
        if end < 0 {
            end = index_of(text, "SUMMARY");
        }
        let mut street: i8 = 0;
        for line in lines(substring(text, begin, end)?) {
            let mut m = self.action.matcher(line);
            if m.find() {
                let verb = m.group(2).unwrap_or("");
                let all_in = m.group(7).is_some();
                let Some(player) = actor(&hand.seats, m.group(1).unwrap_or("")) else {
                    continue;
                };
                let chips = |g: usize| Ok::<i64, String>(round(amount(m.group(g))? * 100.0));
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
                        chips(3)?,
                        all_in,
                    )?);
                } else if verb.starts_with("bets") {
                    hand.events.push(action_at(
                        street,
                        player,
                        ActionKind::Raise,
                        chips(6)?,
                        all_in,
                    )?);
                } else if verb.starts_with("raises") {
                    hand.events.push(action_at(
                        street,
                        player,
                        ActionKind::Raise,
                        chips(5)?,
                        all_in,
                    )?);
                }
                continue;
            }
            let mut m = self.board.matcher(line);
            if m.matches() {
                street = match m.group(1).unwrap_or("").chars().next() {
                    Some('F') => 1,
                    Some('T') => 2,
                    Some('R') => 3,
                    _ => street,
                };
                hand.events.push(Event::Board {
                    street: street as i32,
                    cards: cards(m.group(3))?,
                });
                continue;
            }
            let mut m = self.dealt.matcher(line);
            if m.matches() {
                let player = find(&hand.seats, m.group(1).unwrap_or(""))?;
                // A history may deal every player (theta's Play exports: "Hero" first, then "theta";
                // HRC's self-play files): the first is the hero and the others only get their cards.
                if hand.hero.is_none() {
                    hand.hero = Some(player);
                }
                hand.seats[player].cards = cards(m.group(2))?;
            }
        }
        Ok(())
    }
}

impl Parser for Stars {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(self.site, text);
        let mut m = self.head.matcher(text);
        if !m.find() {
            return Err("Hand Start not recognized.".into());
        }
        let button = parse_int(m.group(9))?;
        hand.id = m.group(2).map(str::to_string);
        hand.blind_chips[0] = amount(m.group(6))?;
        hand.blind_chips[1] = amount(m.group(5))?;
        let cost = buy_in(m.group(4))?;
        // "2021/03/14 19:05:12 ET": the first 19 characters without letters.
        let stamp: String = utf16_prefix(m.group(7).unwrap_or(""), 19)?
            .chars()
            .filter(|c| !c.is_ascii_alphabetic())
            .collect();
        let date = StrictFormat::SlashedHour1
            .parse(strip(&stamp))
            .ok_or_else(|| format!("date \"{stamp}\""))?;
        hand.date = Some(date);
        let mut tournament = Tournament::new(m.group(3), Some(date));
        tournament.buy_in = cost[0];
        tournament.fee = cost[1];
        hand.tournament = Some(tournament);
        let seats = self.seats(text)?;
        // `C_nI_.m2024_a`: the first ante posted is the ante.
        let mut a = self.ante.matcher(text);
        hand.blind_chips[2] = if a.find() { amount(a.group(2))? } else { 0.0 };
        hand.seats = self.order(&mut hand, &seats, button, text)?;
        self.actions(&mut hand, text)?;
        hand.moving_button = true;
        Ok(hand)
    }
}
