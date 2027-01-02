//! PKR tournaments (`C_nC_`).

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

pub(crate) struct Pkr {
    head: Pattern,
    seat: Pattern,
    blind: Pattern,
    ante: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    date: SimpleDateFormat,
}

impl Pkr {
    pub(crate) fn new() -> Pkr {
        let f = DOTALL | MULTILINE;
        Pkr {
            head: Pattern::new(
                r"()(?:Table[^\d]*(\d+)([^\n\r]*)[\n\r]+)?Starting Hand \#(\d+)[\n\r]+(?:Table[^\d]*(\d+)([^\n\r]*)[\n\r]+)?(?:Table Size: \d+ seats[\n\r]+)?Start time of hand: ([\w\:\ ]+)[\n\r]+Last Hand (?:n/a|#\d+)[\n\r]+Game Type\: HOLD\'EM[\n\r]+Limit Type\: NO LIMIT[\n\r]+Table Type\: TOURNAMENT[\n\r]+Money Type\: (?:TOURNAMENT CHIPS|Tournament chips)[\n\r]+(?:Tournament Buy-in\: [\€\$]([\d\,\.]+)(?:\+[\€\$]([\d\,\.]+))[\n\r]+)?(?:Tournament Runners\: (\d+)[\n\r]+)?Blinds are now ([\d\,]+) / ([\d\,]+)[\n\r]+Button is at seat (\d+)[\n\r]+(?:Seat \d+\: [^\n\r]+[\n\r]+)*(?:Shuffling Deck[\n\r]+)?Moving Button to seat (\d+)[\n\r]+",
                f,
            ),
            seat: Pattern::new(
                r".*?(Seat (\d{1,2}): ([^\t\n\x0B\f\r]+?) \- ([\d\,]+))(.*)",
                f,
            ),
            blind: Pattern::new(
                r".*?\s+([^\t\n\x0B\f\r]+?) posts (small|big) blind \(([\d\,]+)\)\s",
                f,
            ),
            ante: Pattern::new(r".*? posts ante of ([\d\,]+)\s", f),
            action: Pattern::new(
                r"([^\t\n\x0B\f\r]+?) (folds|calls ([\d\,]+)|raises to ([\d\,]+)|bets ([\d\,]+)|checks)( \(all-in\))?",
                0,
            ),
            dealt: Pattern::new(
                r"Dealing (\[[\w\ ]+\]\[[\w\ ]+\]) to ([^\t\n\x0B\f\r]+?)",
                0,
            ),
            board: Pattern::new(r"Dealing (Flop|Turn|River) (\[[\w\ ]+\] )?\[([\w\ ]+)\]", 0),
            date: SimpleDateFormat::new("dd MMM yyyy HH:mm:ss"),
        }
    }
}

impl Parser for Pkr {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::Pkr, text);
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err(HandError::NoHandStart);
        }
        let button = parse_int(m.group(14))?;
        hand.id = m.group(4).map(str::to_string);
        // The table line, before or after "Starting Hand", names the tournament.
        let name = m.group(3).or(m.group(6)).unwrap_or("");
        let name = name.strip_prefix(" - ").unwrap_or(name);
        hand.blind_chips[0] = decimal(m.group(12))?;
        hand.blind_chips[1] = decimal(m.group(11))?;
        let stamp = m.group(7).unwrap_or("");
        let date = self
            .date
            .parse_plain(stamp)
            .ok_or_else(|| HandError::Date(stamp.to_string()))?;
        hand.date = Some(date);
        let mut tournament = Tournament::new(Some(name), Some(date));
        let plain = |g: Option<&str>| parse_double(g.map(|s| s.replace(',', "")).as_deref());
        if m.group(8).is_some() {
            tournament.buy_in = plain(m.group(8))?;
            if m.group(9).is_some() {
                tournament.fee = plain(m.group(9))?;
            }
        }
        if m.group(10).is_some() {
            tournament.entrants = parse_int(m.group(10))?;
        }
        hand.tournament = Some(tournament);

        // A seat is listed again in the summary; the first mention counts.
        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.looking_at() {
            let number = parse_int(m.group(2))?;
            let slot = usize::try_from(number as i64 - 1)
                .ok()
                .and_then(|i| seats.get(i));
            if slot.ok_or(HandError::SeatOutside)?.is_none() {
                let stack = decimal(m.group(4))?;
                put(
                    &mut seats,
                    number as i64 - 1,
                    Seat::new(m.group(3).unwrap_or(""), number, stack),
                )?;
            }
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

        let begin = index_of(text, "Dealing Cards");
        let end = index_of(text, "End of Hand");
        for line in lines(substring(text, begin, end)?) {
            let mut m = self.action.matcher(line);
            if m.find() {
                let verb = m.group(2).unwrap_or("");
                let all_in = m.group(6).is_some();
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
                        decimal(m.group(5))?,
                        all_in,
                    )?);
                } else if verb.starts_with("raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(4))?,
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
                let player = find(&hand.seats, m.group(2).unwrap_or(""))?;
                hand.hero = Some(player);
                hand.seats[player].cards = cards(m.group(1))?;
            }
        }
        Ok(hand)
    }
}
