//! Bovada, Ignition and Bodog tournaments (`C_na`). Players are anonymous and
//! named by position; the hero is the one marked "[ME]" and is renamed "Hero".

use super::{
    action, actor, all_in_calls_that_raise, empty_seats, find, index_of, put, street_from_zero,
    substring, Parser, State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::jtext::{buy_in, cards, decimal, lines, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;

pub(crate) struct Bovada {
    head: Pattern,
    buy_in: Pattern,
    blind: Pattern,
    /// Blind posts with their amounts, read in fixed mode only.
    post: Pattern,
    ante: Pattern,
    seat: Pattern,
    action: Pattern,
    board: Pattern,
    dealt: Pattern,
    date: SimpleDateFormat,
}

impl Bovada {
    pub(crate) fn new() -> Bovada {
        Bovada {
            head: Pattern::new(
                r"(Bovada|Ignition|Bodog.com) (?:Game|Hand) #(\d+): HOLDEM Tournament #([^ ]+) .*?Level \d+ \((\d+)/(\d+)\) [^-]*- ([\d\-\:\ ]{19})",
                DOTALL | MULTILINE,
            ),
            buy_in: Pattern::new(r"^Table Info:.*, Buyin:([^,]+),", MULTILINE),
            blind: Pattern::new(r"^([^:]+?) : (Big [Bb]lind|Small [Bb]lind)", MULTILINE),
            post: Pattern::new(r"^([^:]+?) : (?:Big|Small) [Bb]lind ([\d,]+)", MULTILINE),
            ante: Pattern::new(r"^([^:]+?) : (Ante chip) ([\d,]+)\s", MULTILINE),
            seat: Pattern::new(r"Seat (\d+): ([^:]+?) \(([\d\,]+) in chips\)", 0),
            action: Pattern::new(
                r"([^:]+?) : (Folds?|Call ([\d\,]+)|All-in ([\d\,]+)|Raises [\d\,]+ to ([\d\,]+)|Bets ([\d\,]+)|All-in\(raise\) [\d\,]+ to ([\d\,]+)|Checks)",
                0,
            ),
            board: Pattern::new(
                r"\*{3} (FLOP|TURN|RIVER) \*{3} (\[[\w\ ]+\] )?\[([\w\ ]+)\]",
                0,
            ),
            dealt: Pattern::new(r"([^:]+?) \[ME\] : Card dealt to a spot \[([\w\ ]+)\]", 0),
            date: SimpleDateFormat::new("yyyy-MM-dd HH:mm:ss"),
        }
    }
}

impl Parser for Bovada {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::Bovada, text);
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err("Hand Start not recognized.".into());
        }
        hand.id = m.group(2).map(str::to_string);
        hand.blind_chips[0] = decimal(m.group(5))?;
        hand.blind_chips[1] = decimal(m.group(4))?;
        let stamp = m.group(6).unwrap_or("").replace(" - ", " ");
        let date = self
            .date
            .parse_plain(&stamp)
            .ok_or_else(|| format!("date \"{stamp}\""))?;
        hand.date = Some(date);
        let mut tournament = Tournament::new(m.group(3), Some(date));
        let mut m = self.buy_in.matcher(text);
        if m.find() {
            let cost = buy_in(m.group(1))?;
            tournament.buy_in = cost[0];
            tournament.fee = cost[1];
        }
        hand.tournament = Some(tournament);

        // The seat numbers are ignored: players are numbered as they are listed.
        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        let mut number = 1;
        while m.find() {
            let stack = decimal(m.group(3))?;
            put(
                &mut seats,
                number - 1,
                Seat::new(m.group(2).unwrap_or(""), number as i32, stack),
            )?;
            number += 1;
        }
        let hero_index = seats
            .iter()
            .rposition(|s| s.as_ref().is_some_and(|s| s.name.ends_with("[ME]")));

        let mut m = self.ante.matcher(text);
        let mut ante: f64 = 0.0;
        while m.find() {
            ante = ante.max(decimal(m.group(3))?);
        }
        hand.blind_chips[2] = ante;

        let mut m = self.blind.matcher(text);
        let mut big_blind = None;
        hand.skip_sb = true;
        while m.find() {
            if m.group(2)
                .unwrap_or("")
                .to_lowercase()
                .contains("small blind")
            {
                hand.skip_sb = false;
            } else {
                big_blind = m.group(1);
            }
        }
        let big_blind = big_blind.unwrap_or("Big Blind");
        let big_blind_index = seats
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| s.name == big_blind))
            .map_or(-1, |i| i as i64);
        if let Some(i) = hero_index {
            if let Some(seat) = seats[i].as_mut() {
                seat.name = "Hero".to_string();
            }
        }
        let len = seats.len() as i64;
        for k in 1..=len {
            let i = ((big_blind_index + k) % len) as usize;
            if let Some(seat) = seats[i].clone() {
                if Some(i) == hero_index {
                    hand.hero = Some(hand.seats.len());
                }
                hand.seats.push(seat);
            }
        }

        let begin = index_of(text, "*** HOLE CARDS ***");
        let end = index_of(text, "*** SUMMARY ***");
        let section = substring(text, begin, end)?.replace("(timeout)", "");
        for line in lines(&section) {
            let mut m = self.action.matcher(line);
            if m.find() {
                let verb = m.group(2).unwrap_or("");
                let Some(player) = actor(&hand.seats, m.group(1).unwrap_or(""))? else {
                    continue;
                };
                if verb.starts_with("Checks") {
                    hand.events
                        .push(action(player, ActionKind::Check, 0.0, false)?);
                } else if verb.starts_with("Fold") {
                    hand.events
                        .push(action(player, ActionKind::Fold, 0.0, false)?);
                } else if verb.starts_with("Call") {
                    hand.events.push(action(
                        player,
                        ActionKind::Call,
                        decimal(m.group(3))?,
                        false,
                    )?);
                } else if verb.starts_with("All-in(raise)") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(7))?,
                        true,
                    )?);
                } else if verb.starts_with("All-in") {
                    // An all-in that is not marked as a raise counts as a call, whatever it was.
                    hand.events.push(action(
                        player,
                        ActionKind::Call,
                        decimal(m.group(4))?,
                        true,
                    )?);
                } else if verb.starts_with("Bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(6))?,
                        false,
                    )?);
                } else if verb.starts_with("Raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(5))?,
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
            if m.find() {
                let hero = hand.hero.ok_or("hero cards without a hero")?;
                hand.seats[hero].cards = cards(m.group(2))?;
            }
        }
        // "All-in 8720" opening the pot is a raise, not a call (fixed mode).
        let mut posts = Vec::new();
        let mut m = self.post.matcher(text);
        while m.find() {
            if let Ok(p) = find(&hand.seats, m.group(1).unwrap_or("")) {
                posts.push((p, (decimal(m.group(2))? * 100.0).round() as i64));
            }
        }
        all_in_calls_that_raise(&mut hand, &posts);
        Ok(hand)
    }
}
