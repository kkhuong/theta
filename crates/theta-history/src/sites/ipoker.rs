//! iPoker tournaments: the network's XML files (`C_nl` with its SAX handlers
//! `C_np` and `C_nq` and its iterator `C_no`) and a text format with cards
//! written suit first, "GAME #.. Texas Hold'em .. Tournament" (`C_nr`; the
//! suit-first cards are what points to iPoker).
//!
//! The XML parser is the one place where a malformed hand can abort HRC's
//! import of the whole file: `C_no` calls the parser directly, so only
//! malformed XML is caught, and anything else (a missing attribute, an
//! unknown player, cards it cannot read) is an uncaught exception.

use super::{
    action, actor, all_in_calls_that_raise, all_in_raises_for_less_are_calls, empty_seats, find,
    from_dealer, index_of, order, put, renumber, street_from_zero, substring, Abort, Item, Parser,
    Seats, State,
};
use crate::jdate::SimpleDateFormat;
use crate::jregex::{Pattern, MULTILINE};
use crate::jtext::{
    amount, buy_in, cards, cards_suit_first, lines, parse_int, round, split, utf16_len,
    utf16_prefix, Thrown,
};
use crate::model::{Event, Hand, Seat, Tournament};
use crate::xml::{self, Attributes, Handler, Stop};
use crate::Site;
use theta_preflop::betting::ActionKind;
use theta_runtime::compat;

// ------------------------------------------------------------------ XML

pub(crate) struct IPokerXml {
    head: Pattern,
    cost: Pattern,
    dashed: SimpleDateFormat,
    dotted: SimpleDateFormat,
}

impl IPokerXml {
    pub(crate) fn new() -> IPokerXml {
        IPokerXml {
            head: Pattern::new(r#"\<game gamecode\=\"[\d\-]+\"[^\>]*\>"#, 0),
            cost: Pattern::new(r".?([\d\.\,]+)(?: ?\+ ?.?([\d\.\,]+))?", 0),
            dashed: SimpleDateFormat::new("yyyy-MM-dd HH:mm:ss"),
            dotted: SimpleDateFormat::new("dd.MM.yyyy HH:mm:ss"),
        }
    }

    /// `C_nl.m2055_a`; `None` is Java's `null`, which its callers dereference.
    fn date(&self, text: &str) -> Thrown<i64> {
        self.dashed
            .parse_plain(text)
            .or_else(|| self.dotted.parse_plain(text))
            .ok_or_else(|| format!("date \"{text}\""))
    }

    /// `C_nl.m1893_b`: one hand from the session's `<general>` block followed by one `<game>`.
    /// `Ok(None)` is a hand HRC skips, `Err` an exception it does not catch.
    fn hand(&self, text: &str) -> Thrown<Option<Hand>> {
        let text = text.replace(['\u{201D}', '\u{201C}'], "");
        if !text.contains("<tournamentname>") {
            return Ok(None);
        }
        let general = substring(
            &text,
            index_of(&text, "<general>"),
            index_of(&text, "</general>") + 10,
        )?;
        let (begin, end) = (
            index_of(&text, "<game gamecode"),
            index_of(&text, "</game>"),
        );
        if begin < 0 || end < 0 {
            return Ok(None);
        }
        let game = substring(&text, begin, end + 7)?;

        let mut session = Session {
            parser: self,
            tournament: None,
            nickname: None,
            element: None,
        };
        match xml::parse(general, &mut session) {
            Ok(()) => {}
            Err(Stop::Malformed(_)) => return Ok(None),
            Err(Stop::Thrown(e)) => return Err(e),
        }
        let mut g = Game {
            parser: self,
            nickname: session.nickname.clone(),
            round: -1,
            hand: Hand::new(Site::IPokerXml, game),
            seats: empty_seats(),
            names: Vec::new(),
            hero_name: None,
            hero_cards: None,
            kind: None,
            dealer: -1,
            small_blind: false,
            in_date: false,
            in_cards: false,
            cards_player: None,
        };
        match xml::parse(game, &mut g) {
            Ok(()) => {}
            Err(Stop::Malformed(_)) => return Ok(None),
            Err(Stop::Thrown(e)) => return Err(e),
        }
        let mut hand = g.hand;
        hand.skip_sb = !g.small_blind;
        hand.seats = from_dealer(&g.seats, g.dealer, hand.skip_sb)?;
        if let Some(name) = &g.hero_name {
            hand.hero = hand.seats.iter().rposition(|s| &s.name == name);
        }
        let Some(hero) = hand.hero else {
            return Ok(None);
        };
        renumber(&mut hand)?;
        hand.seats[hero].cards = cards(g.hero_cards.as_deref())?;
        hand.tournament = session.tournament;
        Ok(Some(hand))
    }
}

/// `C_nl.m2054_a`: "D5 S10" to "5dTs"; `None` unless the result is free of white space.
fn convert_cards(text: &str) -> Thrown<Option<String>> {
    let mut out = String::new();
    for piece in split(text, " ") {
        let mut chars = piece.chars();
        let suit = chars.next().ok_or("empty card")?;
        let rank = chars.as_str();
        out.push_str(if utf16_len(rank) == 2 { "T" } else { rank });
        out.extend(suit.to_lowercase());
    }
    let clean = !out.is_empty()
        && !out
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'));
    Ok(clean.then_some(out))
}

/// `C_np`: the session's `<general>` block.
struct Session<'a> {
    parser: &'a IPokerXml,
    tournament: Option<Tournament>,
    nickname: Option<String>,
    element: Option<String>,
}

impl Handler for Session<'_> {
    fn start(&mut self, name: &str, _: &Attributes) -> Result<(), String> {
        self.element = Some(name.to_string());
        Ok(())
    }

    fn text(&mut self, text: &str) -> Result<(), String> {
        let Some(element) = self.element.as_deref() else {
            return Ok(());
        };
        if element.eq_ignore_ascii_case("startdate") {
            if let Some(t) = self.tournament.as_mut() {
                let date = self.parser.date(text)?;
                t.first_hand = Some(date);
                t.last_hand = Some(date);
            }
        } else if element.eq_ignore_ascii_case("tablename") {
            // "Name, 123456": what follows the last comma, blank included.
            let id = text.rfind(',').map_or(text, |i| &text[i + 1..]);
            self.tournament = Some(Tournament::new(Some(id), None));
        } else if element.eq_ignore_ascii_case("nickname") {
            self.nickname = Some(text.to_string());
        } else if element.eq_ignore_ascii_case("buyin") {
            if let Some(t) = self.tournament.as_mut() {
                let mut m = self.parser.cost.matcher(text);
                if m.matches() {
                    t.buy_in = amount(m.group(1))?;
                    if m.group(2).is_some() {
                        t.fee = amount(m.group(2))?;
                    }
                }
            }
        } else if element.eq_ignore_ascii_case("totalbuyin") {
            if let Some(t) = self.tournament.as_mut() {
                let mut m = self.parser.cost.matcher(text);
                if m.matches() && t.buy_in == 0.0 {
                    t.buy_in = amount(m.group(1))?;
                }
            }
        }
        Ok(())
    }

    fn end(&mut self, _: &str) -> Result<(), String> {
        self.element = None;
        Ok(())
    }
}

/// `C_nq`: one `<game>`.
struct Game<'a> {
    parser: &'a IPokerXml,
    /// The hero's name from the session block.
    nickname: Option<String>,
    round: i32,
    hand: Hand,
    seats: Seats,
    /// Seat index by player name (a `HashMap` in HRC: the last player of a name wins).
    names: Vec<(String, usize)>,
    hero_name: Option<String>,
    hero_cards: Option<String>,
    /// The `type` attribute of the element opened last.
    kind: Option<String>,
    dealer: i64,
    small_blind: bool,
    in_date: bool,
    /// Set by the first `<cards>` and never reset, as in HRC.
    in_cards: bool,
    cards_player: Option<String>,
}

impl Game<'_> {
    fn seat_of(&self, attributes: &Attributes) -> Result<usize, String> {
        let name = attributes.get("player");
        self.names
            .iter()
            .rev()
            .find(|n| Some(n.0.as_str()) == name)
            .map(|n| n.1)
            .ok_or_else(|| format!("unknown player {name:?}"))
    }
}

impl Handler for Game<'_> {
    fn start(&mut self, name: &str, attributes: &Attributes) -> Result<(), String> {
        self.kind = attributes.get("type").map(str::to_string);
        let is = |n: &str| name.eq_ignore_ascii_case(n);
        if is("game") {
            self.hand.id = attributes.get("gamecode").map(str::to_string);
        } else if is("startdate") {
            self.in_date = true;
        } else if is("player") {
            let index = parse_int(attributes.get("seat"))? as i64 - 1;
            let stack = amount(attributes.get("chips"))?;
            let player = attributes.get("name").ok_or("player without a name")?;
            put(
                &mut self.seats,
                index,
                Seat::new(player, index as i32, stack),
            )?;
            if attributes.get("dealer") == Some("1") {
                self.dealer = index;
            }
            self.names.push((player.to_string(), index as usize));
        } else if is("round") {
            self.round = parse_int(attributes.get("no"))?;
        } else if is("cards")
            && self
                .kind
                .as_deref()
                .is_some_and(|k| k.eq_ignore_ascii_case("Pocket"))
        {
            self.cards_player = attributes.get("player").map(str::to_string);
            self.in_cards = true;
        } else if is("cards") {
            self.in_cards = true;
        } else if is("action") && self.round <= 4 {
            let sum = attributes.get("sum");
            match self.kind.as_deref() {
                Some("1") => {
                    self.seat_of(attributes)?;
                    self.small_blind = true;
                    self.hand.blind_chips[1] = amount(sum)?;
                }
                Some("2") => {
                    self.seat_of(attributes)?;
                    self.hand.blind_chips[0] = amount(sum)?;
                }
                Some("15") => {
                    let so_far = round(self.hand.blind_chips[2] * 100.0) as f64 / 100.0;
                    self.hand.blind_chips[2] = amount(sum)?.max(so_far);
                }
                kind => {
                    // (int) Math.round(sum): whole chips.
                    let chips = round(amount(sum)?) as i32;
                    let kind = match kind {
                        Some("3") => ActionKind::Call,
                        Some("4") => ActionKind::Check,
                        Some("7") | Some("23") => ActionKind::Raise,
                        Some("0") => ActionKind::Fold,
                        _ => return Ok(()),
                    };
                    let seat = self.seat_of(attributes)?;
                    self.hand
                        .events
                        .push(action(seat, kind, chips as f64, false)?);
                }
            }
        }
        Ok(())
    }

    fn text(&mut self, text: &str) -> Result<(), String> {
        if self.in_date {
            self.hand.date = Some(self.parser.date(text)?);
            return Ok(());
        }
        if !self.in_cards {
            return Ok(());
        }
        let kind_is = |k: &str| {
            self.kind
                .as_deref()
                .is_some_and(|x| x.eq_ignore_ascii_case(k))
        };
        let own = self.round == 1 && {
            let player = self
                .cards_player
                .as_deref()
                .ok_or("cards without a player")?;
            Some(player) == self.nickname.as_deref()
        };
        if own && text != "X X" {
            if let Some(converted) = convert_cards(text)? {
                self.hero_name = self.cards_player.clone();
                self.hero_cards = Some(converted);
            }
        } else if (self.round == 2 && kind_is("flop"))
            || (self.round == 3 && kind_is("turn"))
            || (self.round == 4 && kind_is("river"))
        {
            if let Some(converted) = convert_cards(text)? {
                self.hand.events.push(Event::Board {
                    street: self.round - 2,
                    cards: cards(Some(&converted))?,
                });
            }
        }
        Ok(())
    }

    fn end(&mut self, name: &str) -> Result<(), String> {
        if name.eq_ignore_ascii_case("startdate") || name.eq_ignore_ascii_case("cards") {
            self.in_date = false;
        }
        Ok(())
    }
}

impl Parser for IPokerXml {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        // `C_mS_.m1890_a` on this parser: every exception is a rejected hand.
        self.hand(text)?
            .ok_or_else(|| "not a tournament hand with a known hero".to_string())
    }

    /// `C_nl.m1889_a` with the iterator `C_no`: every `<game>` gets the
    /// session's `<general>` block in front and is cut after its `</game>`.
    fn hands(&self, text: &str, _: &mut State, limit: usize) -> Result<Vec<Item>, Abort> {
        let (open, close) = (index_of(text, "<general>"), index_of(text, "</general>"));
        if open < 0 || close < 0 {
            return Ok(Vec::new());
        }
        let general = substring(text, open, close + 10).map_err(Abort)?;
        let mut m = self.head.matcher(text);
        if !m.find() {
            return Ok(Vec::new());
        }
        let mut start = m.start();
        m.region(m.end(0), text.len());
        let mut items = Vec::new();
        while start != text.len() && items.len() < limit {
            let end = if m.find() {
                let s = m.start();
                m.region(m.end(0), text.len());
                s
            } else {
                text.len()
            };
            let piece = &text[start..end];
            let piece = match piece.find("</game>") {
                Some(i) => &piece[..i + 7],
                // indexOf is -1: substring(0, 6).
                None => utf16_prefix(piece, 6).map_err(Abort)?,
            };
            start = end;
            match self.hand(&format!("{general}{piece}")) {
                Ok(Some(hand)) => items.push(crate::antes::settled(Ok(hand))),
                Ok(None) => items.push(Err(
                    "not a tournament hand with a known hero, or malformed XML".into(),
                )),
                // HRC does not catch this: the whole file fails. Fixed, the hand is skipped
                // with the reason (the import's log of rejected hands), and the rest is read.
                Err(e) if compat::hrc() => return Err(Abort(e)),
                Err(e) => items.push(Err(format!("unexpected hand, skipped: {e}"))),
            }
        }
        Ok(items)
    }
}

// ------------------------------------------------------------------ text

/// `C_nr`.
pub(crate) struct IPokerText {
    head: Pattern,
    dealer: Pattern,
    blind: Pattern,
    ante: Pattern,
    seat: Pattern,
    dealt: Pattern,
    action: Pattern,
    board: Pattern,
    year_first: SimpleDateFormat,
    month_first: SimpleDateFormat,
    /// The same with a 24-hour clock, as the files are written (fixed mode).
    year_first_24: SimpleDateFormat,
    month_first_24: SimpleDateFormat,
}

impl IPokerText {
    pub(crate) fn new() -> IPokerText {
        IPokerText {
            head: Pattern::new(
                r"()(GAME #)(\d+).* Texas Hold'em\s+\w+\s+Tournament\s+((?:\d{4}-\d{2}-\d{2}|\d{2}-\d{2}-\d{4}) \d{2}:\d{2}:\d{2}\/[A-Z]{2,4})\s+(?:Table (?:Size|Info).*\v+)?Table (.+),? (\d+), ([\d\w\-]+) \(Tournament: .+ Buy-In: ([^\)]+)\)",
                MULTILINE,
            ),
            dealer: Pattern::new(r"Seat (\d+):.*DEALER.*", 0),
            blind: Pattern::new(r"([^:\t\n\x0B\f\r]+?): Post (S|B)B [^\d ]*([\d\,\.]+)\s", 0),
            ante: Pattern::new(r"([^:\t\n\x0B\f\r]+?): Post Ante [^\d ]*([\d\,\.]+)\s", 0),
            seat: Pattern::new(
                r"Seat (\d{1,2})\: ([^:\t\n\x0B\f\r]+?) \([^\d ]*([\d\,\.]+)(?: in chips)?\)(?: +DEALER)?",
                0,
            ),
            dealt: Pattern::new(r"Dealt to ([^:]+) \[(\w{2}|\w{3}) (\w{2}|\w{3})\]", 0),
            action: Pattern::new(
                r"([^:\t\n\x0B\f\r]+?): (Fold|Call|Raise \(NF\)|Check|Bet)(?: Allin)?(?: [^\d ]*)?([\d\.\,]+)?",
                0,
            ),
            board: Pattern::new(r"\*{3} (FLOP|TURN|RIVER) \*{3} (\[[\w ]+\])", 0),
            // Twelve-hour "hh" without AM/PM: HRC reads 12:xx as 00:xx.
            year_first: SimpleDateFormat::new("yyyy-MM-dd hh:mm:ss"),
            month_first: SimpleDateFormat::new("MM-dd-yyyy hh:mm:ss"),
            year_first_24: SimpleDateFormat::new("yyyy-MM-dd HH:mm:ss"),
            month_first_24: SimpleDateFormat::new("MM-dd-yyyy HH:mm:ss"),
        }
    }
}

impl Parser for IPokerText {
    fn head(&self) -> &Pattern {
        &self.head
    }

    fn parse(&self, text: &str, _: &mut State) -> Thrown<Hand> {
        let mut hand = Hand::new(Site::IPoker, text);
        let mut d = self.dealer.matcher(text);
        let button = if d.find() {
            parse_int(d.group(1))? as i64
        } else {
            -1
        };
        let mut m = self.head.matcher(text);
        if !m.find() {
            return Err("Hand Start not recognized.".into());
        }
        hand.id = m.group(3).map(str::to_string);
        let cost = buy_in(m.group(8))?;
        let stamp = m.group(4).unwrap_or("");
        let format = match (stamp.find('-') == Some(4), compat::hrc()) {
            (true, true) => &self.year_first,
            (false, true) => &self.month_first,
            (true, false) => &self.year_first_24,
            (false, false) => &self.month_first_24,
        };
        let date = format
            .parse_plain(stamp)
            .ok_or_else(|| format!("date \"{stamp}\""))?;
        hand.date = Some(date);
        let mut tournament = Tournament::new(m.group(7), Some(date));
        tournament.buy_in = cost[0];
        tournament.fee = cost[1];
        hand.tournament = Some(tournament);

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
        let mut ante: f64 = 0.0;
        while m.find() {
            ante = ante.max(amount(m.group(2))?);
        }
        hand.blind_chips[2] = ante;

        let mut m = self.blind.matcher(text);
        let mut big_blind = None;
        hand.skip_sb = true;
        while m.find() {
            if m.group(2) == Some("S") {
                hand.skip_sb = false;
                hand.blind_chips[1] = amount(m.group(3))?;
            } else {
                big_blind = m.group(1);
                hand.blind_chips[0] = amount(m.group(3))?;
            }
        }
        hand.seats = order(&seats, big_blind, button)?;

        let begin = index_of(text, "*** HOLE CARDS ***");
        let end = index_of(text, "*** SUMMARY ***");
        for line in lines(substring(text, begin, end)?) {
            let mut m = self.action.matcher(line);
            if m.matches() {
                let verb = m.group(2).unwrap_or("");
                let Some(player) = actor(&hand.seats, m.group(1).unwrap_or(""))? else {
                    continue;
                };
                // "Call Allin 405", "Raise (NF) Allin 2,200": HRC drops the word (no action is all-in).
                let all_in = !compat::hrc()
                    && line
                        .get(m.end(2)..)
                        .is_some_and(|r| r.starts_with(" Allin"));
                if verb.starts_with("Check") {
                    hand.events
                        .push(action(player, ActionKind::Check, 0.0, false)?);
                } else if verb.starts_with("Fold") {
                    hand.events
                        .push(action(player, ActionKind::Fold, 0.0, false)?);
                } else if verb.starts_with("Call") {
                    hand.events.push(action(
                        player,
                        ActionKind::Call,
                        amount(m.group(3))?,
                        all_in,
                    )?);
                } else if verb.starts_with("Raise") || verb.starts_with("Bet") {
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
                let shown = m.group(2).unwrap_or("").replace("10", "T");
                hand.events.push(Event::Board {
                    street,
                    cards: cards_suit_first(Some(&shown))?,
                });
                continue;
            }
            let mut m = self.dealt.matcher(line);
            if m.matches() {
                let player = find(&hand.seats, m.group(1).unwrap_or(""))?;
                hand.hero = Some(player);
                let both = format!("{}{}", m.group(2).unwrap_or(""), m.group(3).unwrap_or(""))
                    .replace("10", "T");
                hand.seats[player].cards = cards_suit_first(Some(&both))?;
            }
        }
        // Fixed mode: "Call Allin X" (X the chips added) above the bet faced is a raise, and "Raise (NF) Allin X"
        // (a street total) to no more than the bet faced a call.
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
