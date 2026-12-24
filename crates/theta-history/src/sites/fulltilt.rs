//! Full Tilt Poker tournaments (`C_nh`).

use super::{
    action, actor, after_big_blind, empty_seats, find, index_of, put, street_from_zero, substring,
    Parser, State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::jtext::{cards, decimal, lines, parse_double, parse_int, Thrown};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;
use theta_runtime::compat;

pub(crate) struct FullTilt {
    head: Pattern,
    blind: Pattern,
    ante: Pattern,
    /// The ante pattern without HRC's slip: `(\d)+` captures the last digit only.
    ante_whole: Pattern,
    seat: Pattern,
    dealt: Pattern,
    action: Pattern,
    buy_in: Pattern,
    board: Pattern,
    button: Pattern,
    date_gap: Pattern,
    date: SimpleDateFormat,
}

impl FullTilt {
    pub(crate) fn new() -> FullTilt {
        let f = DOTALL | MULTILINE;
        FullTilt {
            head: Pattern::new(
                r"()Full ?Tilt ?Poker Game #(\d+): .*?\((\w+)\), (?:Table|Match) \d+ -(?: NL Hold.em -)? ([\d\,]+)/([\d\,]+)(?:(?: Ante |/)([\d\,]+))? - (?:No Limit Hold.em - )?(.*? - .*?)( \[.*?\])?\s",
                f,
            ),
            blind: Pattern::new(
                r".*?\s+([^:\t\n\x0B\f\r]+?) posts the (small|big) blind of ([\d\,]+)\s",
                f,
            ),
            ante: Pattern::new(r".*? antes (\d)+\s", f),
            ante_whole: Pattern::new(r".*? antes ([\d\,]+)\s", f),
            seat: Pattern::new(
                r".*?(Seat (\d{1,2}): ([^:\t\n\x0B\f\r]+?) \(([\d\,]+)\))(.*)",
                f,
            ),
            dealt: Pattern::new(r".*?Dealt to ([^:\t\n\x0B\f\r]+?) \[([\w\ ]+)\]", f),
            action: Pattern::new(
                r"([^:\t\n\x0B\f\r]+?) (folds|calls |raises to |checks|bets )([\d\,]*\d)?(?:, and is all in)?",
                f,
            ),
            buy_in: Pattern::new(r"Full Tilt Poker Game #\d+: \$([\d\.\,]+)", f),
            board: Pattern::new(r"\*{3} (FLOP|RIVER|TURN) \*{3} (?:\[.*\] )?(\[.*\]).*?", 0),
            button: Pattern::new(r".*The button is in seat #(\d+)", f),
            date_gap: Pattern::new(" .* - ", 0),
            date: SimpleDateFormat::new("HH:mm:ss - yyyy/MM/dd"),
        }
    }
}

impl Parser for FullTilt {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, original: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::FullTilt, original);
        let text = match original.find("*** SUMMARY ***") {
            Some(i) => &original[..i],
            None => original,
        };
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err("Hand Start not recognized.".into());
        }
        let plain = |g: Option<&str>| parse_double(g.map(|s| s.replace(',', "")).as_deref());
        hand.blind_chips[0] = plain(m.group(5))?;
        hand.blind_chips[1] = plain(m.group(4))?;
        if m.group(6).is_some() {
            hand.blind_chips[2] = plain(m.group(6))?;
        }
        // "19:05:12 ET - 2011/03/14": the zone is cut out.
        let stamp = self.date_gap.replace_all(m.group(7).unwrap_or(""), " - ");
        let date = self
            .date
            .parse_plain(&stamp)
            .ok_or_else(|| format!("date \"{stamp}\""))?;
        hand.id = m.group(2).map(str::to_string);
        let tournament_id = m.group(3);
        let mut b = self.button.matcher(text);
        if b.looking_at() {
            parse_int(b.group(1))?;
        }
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(tournament_id, Some(date)));

        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.looking_at() {
            let number = parse_int(m.group(2))?;
            let stack = decimal(m.group(4))?;
            put(
                &mut seats,
                number as i64 - 1,
                Seat::new(m.group(3).unwrap_or(""), number, stack),
            )?;
            m.region(m.end(1), m.end(0));
        }

        let mut m = if compat::hrc() {
            &self.ante
        } else {
            &self.ante_whole
        }
        .matcher(text);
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
        hand.seats = after_big_blind(&seats, big_blind)?;

        let begin = index_of(text, "*** HOLE CARDS ***");
        for line in lines(substring(text, begin, text.len() as i64)?) {
            let mut m = self.action.matcher(line);
            if m.matches() {
                let verb = m.group(2).unwrap_or("");
                // HRC takes "an amount is present" for "is all in"; fixed, the flag is the
                // optional ", and is all in" the line ends with.
                let flag = if compat::hrc() {
                    m.group(3).is_some()
                } else {
                    line.ends_with(", and is all in")
                };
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
                        decimal(m.group(3))?,
                        flag,
                    )?);
                } else if verb.starts_with("raises") || verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(3))?,
                        flag,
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
            let value = parse_double(m.group(1).map(|s| s.replace(',', "")).as_deref())?;
            if let Some(t) = hand.tournament.as_mut() {
                t.buy_in = value;
            }
        }
        Ok(hand)
    }
}
