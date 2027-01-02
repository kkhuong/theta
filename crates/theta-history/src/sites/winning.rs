//! Winning Poker Network tournaments in its three formats: "Game Hand #"
//! (`C_nO_`), "Winning Poker Network Game #" (`C_nU_`) and the older
//! "Game started at:" (`C_nR_`).

use super::{
    action, actor, after_big_blind, all_in_raises_for_less_are_calls, empty_seats, find, index_of,
    put, street_from_zero, substring, Parser, State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, DOTALL, MULTILINE};
use crate::hand_error::HandError;
use crate::jtext::{
    cards, decimal, lines, parse_double, parse_int, trim, utf16_len, utf16_prefix, Thrown,
};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::Site;
use theta_preflop::betting::ActionKind;

/// `C_nO_`.
pub(crate) struct GameHand {
    head: Pattern,
    button: Pattern,
    post: Pattern,
    seat: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    date: SimpleDateFormat,
}

impl GameHand {
    pub(crate) fn new() -> GameHand {
        GameHand {
            head: Pattern::new(
                r"()Game Hand #(\d+) - [^-]*Tournament #(\d+) - Holdem ?\(No Limit\) - Level \w+ \(([\d\,\.]+)/([\d\,\.]+)\) ?- ([\d\/\:\ ]+) \w{2,4}",
                DOTALL | MULTILINE,
            ),
            button: Pattern::new(r"Seat #(\d+) is the button", 0),
            post: Pattern::new(
                r"([^\t\n\x0B\f\r]+?) posts (ante|the small blind|the big blind) ([\d\,\.]+)",
                0,
            ),
            seat: Pattern::new(r"Seat (\d{1,2}): ([^\t\n\x0B\f\r]+?) \(([\d\,\.]+)", 0),
            action: Pattern::new(
                r"^([^\t\n\x0B\f\r]+?) (folds|calls ([\d\,\.]+)|raises ([\d\,\.]+) to ([\d\,\.]+)|bets ([\d\,\.]+)|checks)( and is all-in)?",
                0,
            ),
            dealt: Pattern::new(r"^Dealt to ([^\t\n\x0B\f\r]+?) \[([\w\ ]+)\]", 0),
            board: Pattern::new(
                r"^\*{3} (FLOP|TURN|RIVER) \*{3} (\[[\w\ ]+\] )?\[([\w\ ]+)\]",
                0,
            ),
            date: SimpleDateFormat::new("yyyy/MM/dd HH:mm:ss"),
        }
    }
}

impl Parser for GameHand {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::Winning, text);
        let mut m = self.head.matcher(text);
        if !m.find() {
            return Err(HandError::NoHandStart);
        }
        hand.id = m.group(2).map(str::to_string);
        hand.blind_chips[0] = decimal(m.group(5))?;
        hand.blind_chips[1] = decimal(m.group(4))?;
        let stamp = m.group(6).unwrap_or("");
        let date = self
            .date
            .parse_plain(stamp)
            .ok_or_else(|| HandError::Date(stamp.to_string()))?;
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(m.group(3), Some(date)));
        let mut b = self.button.matcher(text);
        if b.find() {
            parse_int(b.group(1))?;
        }

        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.find() {
            let number = parse_int(m.group(1))?;
            let stack = decimal(m.group(3))?;
            put(
                &mut seats,
                number as i64 - 1,
                Seat::new(m.group(2).unwrap_or(""), number, stack),
            )?;
        }

        let mut big_blind = None;
        hand.skip_sb = true;
        let mut m = self.post.matcher(text);
        let mut ante: f64 = 0.0;
        while m.find() {
            let what = m.group(2).unwrap_or("");
            if what.contains("ante") {
                ante = ante.max(decimal(m.group(3))?);
            } else if what.contains("small") {
                hand.skip_sb = false;
            } else if what.contains("big") {
                big_blind = m.group(1);
            }
        }
        hand.blind_chips[2] = ante;
        hand.seats = after_big_blind(&seats, big_blind)?;

        let mut begin = index_of(text, "*** HOLE CARDS ***");
        if begin < 0 {
            begin = index_of(text, "HOLE CARDS");
        }
        let mut end = index_of(text, "*** SUMMARY ***");
        if end < 0 {
            end = index_of(text, "SUMMARY");
        }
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
        hand.moving_button = true;
        Ok(hand)
    }
}

/// `C_nU_`.
pub(crate) struct Network {
    head: Pattern,
    levels: Pattern,
    stamp: Pattern,
    tournament: Pattern,
    button: Pattern,
    seat: Pattern,
    blind: Pattern,
    ante: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    buy_in: Pattern,
    date: SimpleDateFormat,
}

impl Network {
    pub(crate) fn new() -> Network {
        let f = DOTALL | MULTILINE;
        Network {
            head: Pattern::new(r"()Winning Poker Network Game #(\d+): No Limit Holdem", f),
            levels: Pattern::new(r"\(([\d,]+)/([\d,]+)\)", 0),
            stamp: Pattern::new(r"\[(\d{4}/\d{2}/\d{2} \d{2}:\d{2}:\d{2}) \w+\]", 0),
            tournament: Pattern::new(r"Tournament: (\d+)", 0),
            button: Pattern::new(r"Button is seat (\d+)", 0),
            seat: Pattern::new(r"Seat (\d{1,2}): ([^\t\n\x0B\f\r]+?) \(([\d\,]+)\)", 0),
            blind: Pattern::new(r"([^\t\n\x0B\f\r]+?): posts (small|big) blind ([\d\,]+)", 0),
            ante: Pattern::new(r"([^\t\n\x0B\f\r]+?): antes ([\d\,]+)", 0),
            action: Pattern::new(
                r"([^\t\n\x0B\f\r]+?): (folds|calls ([\d\,]+)|raises( all-in)? ([\d\,]+)|bets ([\d\,]+)|checks)",
                0,
            ),
            dealt: Pattern::new(r"([^\t\n\x0B\f\r]+?): dealt \[([\w ]+)\]", 0),
            board: Pattern::new(
                r"\*{3} (FLOP|TURN|RIVER) \*{3} (\[[\w\ ]+\] )*\[([\w\ ]+)\]",
                0,
            ),
            buy_in: Pattern::new(
                r".*?Game started at: [\d\/\:\ ]+\s+Game ID: \d+ \d+/\d+ [$€]+(\d+).*?\n+",
                f,
            ),
            date: SimpleDateFormat::new("yyyy/MM/dd HH:mm:ss"),
        }
    }
}

impl Parser for Network {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::WinningNetwork, text);
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err(HandError::NoHandStart);
        }
        hand.id = m.group(2).map(str::to_string);
        let mut m = self.levels.matcher(text);
        if m.find() {
            hand.blind_chips[0] = decimal(m.group(2))?;
            hand.blind_chips[1] = decimal(m.group(1))?;
        }
        let mut date = None;
        let mut m = self.stamp.matcher(text);
        if m.find() {
            date = Some(
                self.date
                    .parse_plain(m.group(1).unwrap_or(""))
                    .ok_or(HandError::DateWithoutTime)?,
            );
        }
        let mut tournament_id = None;
        let mut m = self.tournament.matcher(text);
        if m.find() {
            tournament_id = m.group(1).map(trim);
        }
        let mut m = self.button.matcher(text);
        if m.find() {
            parse_int(m.group(1))?;
        }
        let date = date.ok_or(HandError::Missing("date"))?;
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(tournament_id, Some(date)));

        let mut seats = empty_seats();
        let mut m = self.seat.matcher(text);
        while m.find() {
            let number = parse_int(m.group(1))?;
            let stack = decimal(m.group(3))?;
            put(
                &mut seats,
                number as i64 - 1,
                Seat::new(m.group(2).unwrap_or(""), number, stack),
            )?;
        }

        let mut m = self.ante.matcher(text);
        let mut ante: f64 = 0.0;
        while m.find() {
            ante = ante.max(decimal(m.group(2))?);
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
        hand.seats = after_big_blind(&seats, big_blind)?;

        // indexOf("*** HOLE CARDS ***") + 19: the marker and one more character.
        let marker = index_of(text, "*** HOLE CARDS ***");
        let units = if marker >= 0 {
            utf16_len(&text[..marker as usize]) + 19
        } else {
            18
        };
        let begin = utf16_prefix(text, units)?.len() as i64;
        let end = index_of(text, "*** SUMMARY ***");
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
                } else if verb.starts_with("raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(5))?,
                        false,
                    )?);
                } else if verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(6))?,
                        false,
                    )?);
                }
                continue;
            }
            let mut m = self.board.matcher(line);
            if m.matches() {
                let street = street_from_zero(m.group(1).unwrap_or(""));
                let shown = m.group(3).unwrap_or("").replace("10", "T");
                hand.events.push(Event::Board {
                    street,
                    cards: cards(Some(&shown))?,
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

/// `C_nR_`.
pub(crate) struct Legacy {
    head: Pattern,
    seat: Pattern,
    blind: Pattern,
    /// The blind posts with their amounts.
    post: Pattern,
    ante: Pattern,
    action: Pattern,
    dealt: Pattern,
    board: Pattern,
    buy_in: Pattern,
    table: Pattern,
    date: SimpleDateFormat,
}

impl Legacy {
    pub(crate) fn new() -> Legacy {
        let f = DOTALL | MULTILINE;
        Legacy {
            head: Pattern::new(
                r"()Game started at: ([\d\/\:\ ]+)(?: Tournament\#\d+)?\s+Game ID: (\d+) (\d+)/(\d+) (.*?)\n+Seat (\d+) is the button",
                f,
            ),
            seat: Pattern::new(
                r".*?(Seat (\d{1,2}): ([^\t\n\x0B\f\r]+?) \(([\d\,]+)\))(.*)",
                f,
            ),
            blind: Pattern::new(
                r".*?Player ([^\t\n\x0B\f\r]+?) has (small|big) blind \(([\d\,]+)\)\s",
                f,
            ),
            post: Pattern::new(
                r"^Player ([^\t\n\x0B\f\r]+?) has (?:small|big) blind \(([\d\,]+)\)",
                MULTILINE,
            ),
            ante: Pattern::new(r".*?Player ([^\t\n\x0B\f\r]+?) ante \(([\d\,]+)\)\s", f),
            action: Pattern::new(
                r"Player ([^\t\n\x0B\f\r]+?) (folds|calls \(([\d\,]+)\)|allin  \(([\d\,]+)\)|raises \(([\d\,]+)|bets ([\d\,]+)|checks)",
                0,
            ),
            dealt: Pattern::new(r"Player ([^\t\n\x0B\f\r]+?) received card: \[([\w]+)\]", 0),
            board: Pattern::new(
                r"\*{3} (FLOP|TURN|RIVER) \*{3}: (\[[\w\ ]+\] )?\[([\w\ ]+)\]",
                0,
            ),
            buy_in: Pattern::new(
                r".*?Game started at: [\d\/\:\ ]+\s+Game ID: \d+ \d+/\d+ [$€]+(\d+).*?\n+",
                f,
            ),
            table: Pattern::new(r", Table \d+ \(Hold.em\)", 0),
            date: SimpleDateFormat::new("yyyy/MM/dd HH:mm:ss"),
        }
    }
}

impl Parser for Legacy {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::WinningLegacy, text);
        let mut m = self.head.matcher(text);
        if !m.looking_at() {
            return Err(HandError::NoHandStart);
        }
        parse_int(m.group(7))?;
        hand.id = m.group(3).map(str::to_string);
        let name = m.group(6).unwrap_or("").replace(" - On Demand", "");
        let name = self.table.replace_all(&name, "");
        let tournament_id = trim(&name);
        hand.blind_chips[0] = decimal(m.group(5))?;
        hand.blind_chips[1] = decimal(m.group(4))?;
        let stamp = m.group(2).unwrap_or("").replace(" - ", " ");
        let date = self
            .date
            .parse_plain(&stamp)
            .ok_or_else(|| HandError::Date(stamp.to_string()))?;
        hand.date = Some(date);
        hand.tournament = Some(Tournament::new(Some(tournament_id), Some(date)));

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
        hand.seats = after_big_blind(&seats, big_blind)?;

        let begin = index_of(text, "has big blind");
        let end = index_of(text, "------ Summary ------");
        let all = lines(substring(text, begin, end)?);
        let mut i = 0;
        while i < all.len() {
            let line = all[i];
            i += 1;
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
                } else if verb.starts_with("allin") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(4))?,
                        true,
                    )?);
                } else if verb.starts_with("raises") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(5))?,
                        false,
                    )?);
                } else if verb.starts_with("bets") {
                    hand.events.push(action(
                        player,
                        ActionKind::Raise,
                        decimal(m.group(6))?,
                        false,
                    )?);
                }
                continue;
            }
            let mut m = self.board.matcher(line);
            if m.matches() {
                let street = street_from_zero(m.group(1).unwrap_or(""));
                let shown = m.group(3).unwrap_or("").replace("10", "T");
                hand.events.push(Event::Board {
                    street,
                    cards: cards(Some(&shown))?,
                });
                continue;
            }
            let mut m = self.dealt.matcher(line);
            if m.matches() {
                // One card per line: the next line is read with this one, whatever it is.
                let player = find(&hand.seats, m.group(1).unwrap_or(""))?;
                hand.hero = Some(player);
                let first = m.group(2).unwrap_or("");
                let next = *all.get(i).ok_or(HandError::HoleCardAtTheEnd)?;
                i += 1;
                let mut m = self.dealt.matcher(next);
                if m.matches() {
                    let both = format!("{first}{}", m.group(2).unwrap_or("")).replace("10", "T");
                    hand.seats[player].cards = cards(Some(&both))?;
                }
            }
        }

        let mut m = self.buy_in.matcher(text);
        if m.looking_at() {
            let value = parse_double(m.group(1))?;
            if let Some(t) = hand.tournament.as_mut() {
                t.buy_in = value;
            }
        }
        // An "allin" for no more than the bet faced is a call.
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
