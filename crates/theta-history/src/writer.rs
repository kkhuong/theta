//! Hand histories in PokerStars format, as HRC writes the hands it plays
//! out from a solved tree (`StarsHistoryWriter`, obfuscated `nX`, and its
//! cash-game variant `StarsCashHistoryWriter`, `nY`; driven by `C_et`).
//!
//! A hand is written from the setup, the dealt cards and the actions; pots
//! and winners are worked out here, with HRC's pot rules. The text is
//! HRC's character for character, including its quirks:
//!
//! - Players are named after their positions ("BU", "SB", ..) between a
//!   prefix and a postfix, and seated in action order: seat 1 acts first.
//! - A raise the tree marks as all-in although the player has chips left
//!   (HRC caps an all-in at what an opponent can call) is written as an
//!   ordinary raise, and lifted to the minimum raise if it is below it.
//! - "Main pot" is the first pot in the lines of the showdown and the last
//!   one in the summary; an odd chip of a split pot is credited to the last
//!   of the tied players, while HRC's stacks give it to the first.
//! - A player who cannot cover the ante is charged the full ante in the
//!   writer's bookkeeping, so the blind he posts next is printed negative.
//! - Bounty lines appear only after a showdown.
//! - A player all-in from the ante "calls 0" (the tree gives him that
//!   decision).
//!
//! These are HRC mode ([`theta_runtime::compat`]). Fixed, the writer follows the
//! hand: an all-in raise is written as the whole stack going in (the part
//! nobody can call comes back as an uncalled bet), the pots are named as
//! PokerStars names them (main pot first, side pots in the order they were
//! made, in the showdown and the summary alike, the side pots collected
//! first), the odd chips go where the stacks put them (one each, from the worst
//! position on), a short ante is all the player posts (and an all-in player's
//! empty call is not written), and bounty lines follow any elimination.
//! Hands with a straddle or a seat that never acts are refused in both modes.

use std::fmt::Write;
use theta_preflop::betting::{
    Action, ActionKind, AnteType, BettingState, HandSetup, Position, Rake, Straddle,
};
use theta_preflop::cards::cards_to_string;
use theta_preflop::eval::evaluate;
use theta_preflop::grain::Grain;
use theta_preflop::hands::combos;
use theta_preflop::nash::Bounty;
use theta_runtime::compat;

/// Which of HRC's two formats to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `nX`: "PokerStars Hand #..: Tournament #..", amounts as plain numbers.
    Tournament,
    /// `nY`: "PokerStars Game #..", amounts in dollars.
    Cash,
}

/// What a writer needs besides the hands (`nX`'s fields).
#[derive(Debug, Clone, PartialEq)]
pub struct Writer {
    pub format: Format,
    /// Number of the next hand. HRC starts at the time in seconds shifted left by 32 bits.
    pub next_hand: i64,
    /// HRC's tournament number is this (the time the writer was made, in
    /// milliseconds) plus the number of the output file.
    pub created: i64,
    /// Text put before and after every position name; HRC's default prefix is `HRC|`.
    pub prefix: Option<String>,
    pub postfix: Option<String>,
    /// The time printed in every header, e.g. `2026/01/02 03:04:05 UTC`.
    pub date: String,
    /// Bounties of the hand's equity model; a progressive one adds the bounty to the seat lines.
    pub bounty: Option<Bounty>,
    /// Rake of a raked chip-EV model.
    pub rake: Option<Rake>,
    /// How finely the hands' amounts are counted: [`HandSetup::grain`] of all of them.
    pub grain: Grain,
}

/// One hand to write (`C_mk`).
#[derive(Debug, Clone, Copy)]
pub struct PlayedHand<'a> {
    pub setup: &'a HandSetup,
    /// Hole cards per seat as combo indices.
    pub hands: &'a [usize],
    /// The board after flop, turn and river; `boards[0]` is empty.
    pub boards: &'a [u64; 4],
    pub actions: &'a [Action],
}

/// A hand counted finer than hundredths whose stacks, blinds and ante are whole hundredths, as a history has it: in hundredths, as sites write them. The bets
/// between two hundredths are written as the nearest, and the pots add up from what is written. None: it is in hundredths already, or its own
/// amounts need more decimals ([`Writer::amount`]).
pub struct InHundredths(HandSetup);

impl InHundredths {
    pub fn of(setup: &HandSetup) -> Option<InHundredths> {
        let times = setup.grain.times();
        let own = [&setup.big_blind, &setup.small_blind, &setup.ante, &setup.splash];
        if setup.grain == Grain::ONE || setup.stacks.iter().chain(own).any(|x| x % times != 0) {
            return None;
        }
        let mut coarse = setup.clone().with_grain(Grain::ONE);
        coarse.stacks.iter_mut().chain([&mut coarse.big_blind, &mut coarse.small_blind, &mut coarse.ante, &mut coarse.splash]).for_each(|x| *x /= times);
        // (Limits of the bets: the hand is played.)
        coarse.caps = Default::default();
        Some(InHundredths(coarse))
    }

    pub fn setup(&self) -> &HandSetup {
        &self.0
    }

    /// The rake with its cap in hundredths.
    pub fn rake(&self, rake: Rake, grain: Grain) -> Rake {
        Rake { cap: Grain::ONE.units(grain.chips(rake.cap)), ..rake }
    }

    /// The hand's actions in hundredths: a call pays what the written bet asks.
    pub fn actions(&self, actions: &[Action]) -> Result<Vec<Action>, String> {
        let mut pos = Position::new(&self.0);
        let mut out = Vec::with_capacity(actions.len());
        for given in actions {
            while pos.state.street < given.street {
                pos = pos.next_street();
            }
            let amount = match given.kind {
                ActionKind::Call if pos.actor == Some(given.player as usize) => pos.call().actions.last().map_or(0, |a| a.amount),
                _ => Grain::ONE.units(given.grain.chips(given.amount)),
            };
            let action = Action { amount, grain: Grain::ONE, ..*given };
            pos = apply(&pos, action)?;
            out.push(action);
        }
        Ok(out)
    }
}

const FOLDED_WHEN: [&str; 4] = [
    "before the Flop",
    "before the Turn",
    "before the River",
    "on the River",
];
const STREET_NAMES: [&str; 4] = ["", "FLOP", "TURN", "RIVER"];

/// The players' names (`nX.a(String[], String, String)` over the position names).
pub fn player_names(
    players: usize,
    skip_sb: bool,
    prefix: Option<&str>,
    postfix: Option<&str>,
) -> Result<Vec<String>, String> {
    if !(1..=10).contains(&players) {
        return Err("position names exist for 1 to 10 players".into());
    }
    Ok(theta_preflop::named::shown_names(players, skip_sb, compat::mode())
        .iter()
        .map(|name| format!("{}{name}{}", prefix.unwrap_or(""), postfix.unwrap_or("")))
        .collect())
}

/// Java's `String.format("%.2f", x)`: the shortest decimal that reads back as `x`, rounded half up.
pub fn java_two_decimals(x: f64) -> String {
    if !x.is_finite() {
        return if x.is_nan() {
            "NaN".into()
        } else if x > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    let text = format!("{}", x.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes().chain(std::iter::repeat(b'0')).take(2))
        .map(|b| b - b'0')
        .collect();
    if fraction.as_bytes().get(2).is_some_and(|&d| d >= b'5') {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let split = digits.len() - 2;
    let text: String = digits.iter().map(|d| (d + b'0') as char).collect();
    format!(
        "{}{}.{}",
        if x.is_sign_negative() { "-" } else { "" },
        &text[..split],
        &text[split..]
    )
}

/// Card names with a space between cards (`nX.b(long)`).
fn spaced(cards: u64) -> String {
    let names = cards_to_string(cards);
    names
        .as_bytes()
        .chunks(2)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect::<Vec<_>>()
        .join(" ")
}

/// One pot of the showdown (`lG`).
struct Pot {
    won: Vec<i64>,
    rake: i64,
}

impl Pot {
    fn total(&self) -> i64 {
        self.won.iter().sum()
    }
}

/// The pots of a finished hand and who busted whom (`lH.a(lK, int[], List, boolean)`
/// with pot details). `state` has all bets collected; `ranks` are those of the unfolded players.
fn pots(
    state: &BettingState,
    ranks: &[i32],
    rake: Option<&Rake>,
    actions: &[Action],
) -> (Vec<Pot>, Vec<Option<Vec<usize>>>) {
    let n = state.players();
    let mut stacks = state.stacks.clone();
    let mut bets = state.bets.clone();
    let mut invested: Vec<i64> = (0..n).map(|p| state.committed[p] + bets[p]).collect();
    // A bet nobody matched goes back first.
    let mut top = 0;
    for p in 0..n {
        if invested[top] < invested[p] {
            top = p;
        }
    }
    let second = (0..n)
        .filter(|&p| p != top)
        .map(|p| invested[p])
        .fold(0, i64::max);
    if invested[top] > second {
        let back = (invested[top] - second).min(bets[top]);
        bets[top] -= back;
        stacks[top] += back;
        invested[top] -= back;
    }
    let unfolded = state.unfolded_players();
    let showdown = unfolded.len() > 1 || state.street > 0;
    // Best hand first; among equals the smaller investment, then the higher seat.
    let mut order: Vec<(i32, i64, usize)> = unfolded
        .iter()
        .zip(ranks)
        .map(|(&p, &rank)| (rank, invested[p], p))
        .collect();
    order.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(b.2.cmp(&a.2)));
    let mut place = vec![None; n];
    for (i, e) in order.iter().enumerate() {
        place[e.2] = Some(i);
    }
    let mut busted_by: Vec<Option<Vec<usize>>> = vec![None; n];
    let mut result = Vec::new();
    let (mut level, mut raked) = (0i64, 0i64);
    for i in 0..order.len() {
        if i != 0 && order[i].1 <= level {
            continue;
        }
        let ties = 1 + order[i + 1..]
            .iter()
            .take_while(|e| e.0 == order[i].0)
            .count();
        let winners: Vec<usize> = order[i..i + ties].iter().map(|e| e.2).collect();
        let mut pot = if i == 0 { state.dead } else { 0 };
        let mut contributors = 0;
        for p in 0..n {
            if i == 0 || invested[p] - level > 0 {
                pot += (invested[p] - level).min(order[i].1 - level);
                contributors += 1;
                let beaten = place[p].is_none_or(|q: usize| order[q].0 < order[i].0);
                if stacks[p] == 0 && invested[p] <= order[i].1 && beaten {
                    busted_by[p] = Some(winners.clone());
                }
            }
        }
        level = order[i].1;
        let mut entry = Pot {
            won: vec![0; n],
            rake: 0,
        };
        if contributors > 1 {
            if let Some(r) = rake {
                let fee = r.take(pot, raked, showdown, actions);
                pot -= fee;
                raked += fee;
                entry.rake = fee;
            }
        }
        // HRC's stacks give all the odd chips to the first of the tied players, its pot record to the
        // last; fixed, the record follows the stacks (`BettingState::shares`).
        if compat::hrc() {
            winners.iter().for_each(|&w| entry.won[w] += pot / ties as i64);
            entry.won[winners[ties - 1]] += pot % ties as i64;
        } else {
            state.shares(pot, &winners).for_each(|(w, share)| entry.won[w] += share);
        }
        result.push(entry);
    }
    for list in busted_by.iter_mut().flatten() {
        list.sort_unstable();
    }
    (result, busted_by)
}

impl Writer {
    /// An amount in hundredths of a chip (`nX.a(long)`, `nY.a(long)`); of a hand counted finer, the caller's chips with
    /// the decimals they need.
    fn amount(&self, hundredths: i64) -> String {
        let dollar = if self.format == Format::Cash { "$" } else { "" };
        if self.grain != Grain::ONE {
            return format!("{dollar}{}", self.grain.chips(hundredths));
        }
        if hundredths % 100 == 0 {
            format!("{dollar}{}", hundredths / 100)
        } else {
            format!("{dollar}{}", java_two_decimals(hundredths as f64 / 100.0))
        }
    }

    /// `nX.a(String, String[], long, long[], int)`.
    fn post(
        &self,
        what: &str,
        names: &[String],
        amount: i64,
        stacks: &mut [i64],
        seat: usize,
    ) -> String {
        if stacks[seat] == 0 || amount == 0 {
            return String::new();
        }
        let paid = amount.min(stacks[seat]);
        // HRC deducts the whole amount, so a short ante leaves the stack negative.
        stacks[seat] -= if compat::hrc() { amount } else { paid };
        format!(
            "{}: posts {what} {}{}\n",
            names[seat],
            self.amount(paid),
            if stacks[seat] == 0 {
                " and is all-in"
            } else {
                ""
            }
        )
    }

    /// The board line of a street (`nX.a(lV, int)`).
    fn board_line(boards: &[u64; 4], street: usize) -> String {
        let new = cards_to_string(boards[street] ^ boards[street - 1]);
        match street {
            1 => format!("[{}]", spaced(boards[1])),
            2 => format!("[{}] [{new}]", spaced(boards[1])),
            _ => format!(
                "[{} {}] [{new}]",
                spaced(boards[1]),
                spaced(boards[2] ^ boards[1])
            ),
        }
    }

    /// The actions as they are written (`nX.a(mk)`).
    fn normalize(hand: &PlayedHand) -> Result<Vec<Action>, String> {
        if !hand.actions.iter().any(|a| a.all_in) {
            return Ok(hand.actions.to_vec());
        }
        let mut out = Vec::new();
        let mut pos = Position::new(hand.setup);
        for &given in hand.actions {
            let mut action = given;
            while pos.state.street < action.street {
                pos = pos.next_street();
            }
            let p = action.player as usize;
            let everything = pos.state.bets[p] + pos.state.stacks[p];
            if !compat::hrc() && action.kind == ActionKind::Raise && action.all_in {
                // The tree caps an all-in at what an opponent can call; the player puts in
                // his whole stack and the rest comes back uncalled.
                action.amount = everything;
            } else if action.kind == ActionKind::Raise
                && action.all_in
                && action.amount < pos.state.stacks[p]
            {
                if action.amount < pos.min_raise {
                    action.amount = pos.min_raise;
                    action.all_in = pos.min_raise - pos.state.bets[p] >= pos.state.stacks[p];
                } else {
                    action.all_in = false;
                }
            }
            if pos.state.unfolded_players().len() > 1 {
                pos = apply(&pos, action)?;
                out.push(action);
            }
        }
        Ok(out)
    }

    /// Writes one hand, with a blank line after it, as part of output file
    /// number `file` (1 for `1.txt`), and advances the hand number.
    // Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn write_hand(
        &mut self,
        out: &mut String,
        hand: &PlayedHand,
        file: i64,
    ) -> Result<(), String> {
        let setup = hand.setup;
        let n = setup.players();
        let actions = Self::normalize(hand)?;
        let names = player_names(
            n,
            setup.skip_sb,
            self.prefix.as_deref(),
            self.postfix.as_deref(),
        )?;
        let table = combos();
        let button = if n == 2 {
            Some(0)
        } else if setup.skip_sb {
            n.checked_sub(2)
        } else {
            n.checked_sub(3)
        };
        let small_blind = if setup.skip_sb {
            None
        } else {
            n.checked_sub(2)
        };
        let big_blind = n - 1;

        // Header (`nX.a(StringBuffer, mk, int)`).
        let number = self.next_hand;
        self.next_hand += 1;
        let (small, big) = (self.amount(setup.small_blind), self.amount(setup.big_blind));
        let program = if compat::hrc() { "HRC" } else { "THETA" };
        let table_name = match self.format {
            Format::Tournament => {
                let _ = writeln!(
                    out,
                    "PokerStars Hand #{number}: Tournament #{}, $100+$5 USD {program} TOURNAMENT SELFPLAY Hold'em No Limit - \
                     Level I ({small}/{big}) - {}",
                    self.created + file,
                    self.date
                );
                "1".to_string()
            }
            Format::Cash => {
                let _ = writeln!(
                    out,
                    "PokerStars Game #{number}:  Hold'em No Limit ({small}/{big}) - {}",
                    self.date
                );
                format!("{program} CASHGAME SELFPLAY")
            }
        };
        let _ = writeln!(
            out,
            "Table '{table_name}' {n}-max Seat #{} is the button",
            button.map_or(0, |b| b as i64 + 1)
        );

        // Seats (`nX.a(StringBuffer, mk, String[])`).
        let progressive = match (&self.bounty, self.format) {
            (Some(Bounty::Progressive { bounties, .. }), Format::Tournament) => Some(bounties),
            _ => None,
        };
        for seat in 0..n {
            let chips = self.amount(setup.stacks[seat]);
            match progressive {
                Some(bounties) => {
                    let _ = writeln!(
                        out,
                        "Seat {}: {} ({chips} in chips, ${} bounty)",
                        seat + 1,
                        names[seat],
                        java_two_decimals(bounties[seat])
                    );
                }
                None => {
                    let _ = writeln!(out, "Seat {}: {} ({chips} in chips)", seat + 1, names[seat]);
                }
            }
        }

        // Antes and blinds (`nX.b(StringBuffer, mk, String[])`).
        if setup.straddle != Straddle::Off {
            return Err("Straddle HHs not supported yet".into());
        }
        let mut stacks = setup.stacks.clone();
        match setup.ante_type {
            AnteType::Regular => {
                for seat in 0..n {
                    out.push_str(&self.post("the ante", &names, setup.ante, &mut stacks, seat));
                }
            }
            AnteType::BigBlindAnteFirst => {
                out.push_str(&self.post("the ante", &names, setup.ante, &mut stacks, big_blind))
            }
            AnteType::BigBlindBlindFirst => {}
        }
        if let Some(sb) = small_blind {
            out.push_str(&self.post("small blind", &names, setup.small_blind, &mut stacks, sb));
        }
        out.push_str(&self.post("big blind", &names, setup.big_blind, &mut stacks, big_blind));
        if setup.ante_type == AnteType::BigBlindBlindFirst {
            out.push_str(&self.post("the ante", &names, setup.ante, &mut stacks, big_blind));
        }

        out.push_str("*** HOLE CARDS ***\n");
        for (seat, name) in names.iter().enumerate().take(n) {
            let _ = writeln!(
                out,
                "Dealt to {} [{}]",
                name,
                spaced(table.cards[hand.hands[seat]])
            );
        }

        // Actions (`nX.a(StringBuffer, mk, String[])` returning the final position).
        let mut pos = Position::new(setup);
        for &action in &actions {
            while pos.state.street < action.street {
                pos = pos.next_street();
                let street = pos.state.street as usize;
                let _ = writeln!(
                    out,
                    "*** {} *** {}",
                    STREET_NAMES[street],
                    Self::board_line(hand.boards, street)
                );
            }
            // Fixed: a player with no chips left (all-in from the ante) "calls 0"; not written.
            let empty = !compat::hrc()
                && pos.state.stacks[action.player as usize] == 0
                && matches!(action.kind, ActionKind::Call | ActionKind::Check)
                && action.amount == 0;
            if pos.state.unfolded_players().len() > 1 && !empty {
                let name = &names[action.player as usize];
                let all_in = if action.all_in { " and is all-in" } else { "" };
                match action.kind {
                    ActionKind::Fold => {
                        let _ = writeln!(out, "{name}: folds");
                    }
                    ActionKind::Check => {
                        let _ = writeln!(out, "{name}: checks");
                    }
                    ActionKind::Call => {
                        let _ =
                            writeln!(out, "{name}: calls {}{all_in}", self.amount(action.amount));
                    }
                    ActionKind::Raise if pos.state.raises == 0 => {
                        let _ =
                            writeln!(out, "{name}: bets {}{all_in}", self.amount(action.amount));
                    }
                    ActionKind::Raise => {
                        let by = action.amount - pos.state.max_bet();
                        let _ = writeln!(
                            out,
                            "{name}: raises {} to {}{all_in}",
                            self.amount(by),
                            self.amount(action.amount)
                        );
                    }
                }
            }
            pos = apply(&pos, action)?;
        }
        let total = |s: &BettingState, p: usize| s.bets[p] + s.committed[p];
        let uncalled = |s: &BettingState| {
            let mut all: Vec<i64> = (0..n).map(|p| total(s, p)).collect();
            all.sort_unstable();
            if n >= 2 {
                all[n - 1] - all[n - 2]
            } else {
                0
            }
        };
        let back = uncalled(&pos.state);
        if back > 0 {
            let mut who = 0;
            for p in 1..n {
                if total(&pos.state, who) < total(&pos.state, p) {
                    who = p;
                }
            }
            let _ = writeln!(
                out,
                "Uncalled bet ({}) returned to {}",
                self.amount(back),
                names[who]
            );
        }
        let unfolded = pos.state.unfolded_players();
        if unfolded.len() > 1 {
            while pos.state.street < 3 {
                pos = pos.next_street();
                let street = pos.state.street as usize;
                let _ = writeln!(
                    out,
                    "*** {} *** {}",
                    STREET_NAMES[street],
                    Self::board_line(hand.boards, street)
                );
            }
        }

        // Result and summary (`nX.a(StringBuffer, mk, String[], lB)`).
        // The bets are collected and an unmatched bet goes back (`lC.c()`).
        let mut settled = pos.state.clone();
        for p in 0..n {
            settled.committed[p] += settled.bets[p];
            settled.bets[p] = 0;
        }
        if back > 0 {
            let mut who: Option<usize> = None;
            for &p in &unfolded {
                if who.is_none_or(|w| settled.committed[p] > settled.committed[w]) {
                    who = Some(p);
                }
            }
            let who = who.ok_or("nobody is left in the hand")?;
            settled.committed[who] -= back;
            settled.stacks[who] += back;
        }
        let ranks: Vec<i32> = unfolded
            .iter()
            .map(|&p| evaluate(hand.boards[3] | table.cards[hand.hands[p]]) as i32)
            .collect();
        let (pots, busted_by) = pots(&settled, &ranks, self.rake.as_ref(), &actions);
        let won = |p: usize| pots.iter().map(|pot| pot.won[p]).sum::<i64>();
        let showdown = unfolded.len() != 1;
        if !showdown {
            let _ = writeln!(
                out,
                "{} collected {} from pot",
                names[unfolded[0]],
                self.amount(won(unfolded[0]))
            );
        } else {
            out.push_str("*** SHOW DOWN ***\n");
            for &p in &unfolded {
                let _ = writeln!(
                    out,
                    "{}: shows [{}]",
                    names[p],
                    spaced(table.cards[hand.hands[p]])
                );
            }
            // HRC: main pot first. Fixed: as PokerStars, the last side pot first.
            let order: Vec<usize> = if compat::hrc() {
                (0..pots.len()).collect()
            } else {
                (0..pots.len()).rev().collect()
            };
            for i in order {
                let pot = &pots[i];
                let label = if pots.len() == 1 {
                    "pot".to_string()
                } else if i == 0 {
                    "main pot".to_string()
                } else {
                    format!("side pot-{i}")
                };
                for &p in &unfolded {
                    if pot.won[p] > 0 {
                        let _ = writeln!(
                            out,
                            "{} collected {} from {label}",
                            names[p],
                            self.amount(pot.won[p])
                        );
                    }
                }
            }
        }
        if showdown || !compat::hrc() {
            if let (Some(bounty), Format::Tournament) = (&self.bounty, self.format) {
                let current = |p: usize| match bounty {
                    Bounty::Knockout(amount) => *amount,
                    Bounty::Progressive { bounties, .. } => bounties[p],
                };
                let paid_out = |p: usize| match bounty {
                    Bounty::Knockout(amount) => *amount,
                    Bounty::Progressive { bounties, factor } => bounties[p] * factor,
                };
                let mut own: Vec<f64> = (0..n).map(current).collect();
                for p in 0..n {
                    let Some(winners) = &busted_by[p] else {
                        continue;
                    };
                    if !(current(p) > 0.0) {
                        continue;
                    }
                    let paid = paid_out(p) / winners.len() as f64;
                    let kept = (current(p) - paid_out(p)) / winners.len() as f64;
                    for &w in winners {
                        let _ = write!(
                            out,
                            "{} wins ${} for{} the elimination of {}",
                            names[w],
                            java_two_decimals(paid),
                            if winners.len() > 1 { " splitting" } else { "" },
                            names[p]
                        );
                        if kept > 0.0 {
                            own[w] += kept;
                            let _ = writeln!(
                                out,
                                " and their own bounty increases by ${} to ${}",
                                java_two_decimals(kept),
                                java_two_decimals(own[w])
                            );
                        } else {
                            out.push('\n');
                        }
                    }
                }
            }
        }

        out.push_str("*** SUMMARY ***\n");
        let total_pot = self.amount(settled.pot());
        if pots.len() == 1 {
            let _ = writeln!(
                out,
                "Total pot {total_pot} | Rake {}",
                self.amount(pots[0].rake)
            );
        } else {
            if compat::hrc() {
                // The last pot is called the main pot here, the first one in the showdown.
                let last = pots.last().ok_or("a hand without a pot")?;
                let _ = write!(
                    out,
                    "Total pot {total_pot} Main pot {}.",
                    self.amount(last.total())
                );
                for i in (0..pots.len() - 1).rev() {
                    let _ = write!(
                        out,
                        " Side pot-{} {}.",
                        pots.len() - i - 1,
                        self.amount(pots[i].total())
                    );
                }
            } else {
                let _ = write!(
                    out,
                    "Total pot {total_pot} Main pot {}.",
                    self.amount(pots[0].total())
                );
                for (i, pot) in pots.iter().enumerate().skip(1) {
                    let _ = write!(out, " Side pot-{i} {}.", self.amount(pot.total()));
                }
            }
            let _ = writeln!(
                out,
                " | Rake {}",
                self.amount(pots.iter().map(|p| p.rake).sum())
            );
        }
        let last_action = actions
            .last()
            .ok_or("HRC fails on a hand without actions (NoSuchElementException)")?;
        let board_street = if showdown {
            3
        } else {
            last_action.street as usize
        };
        if board_street > 0 {
            let cards: Vec<String> = (1..=board_street)
                .map(|s| spaced(hand.boards[s] & !hand.boards[s - 1]))
                .filter(|s| !s.is_empty())
                .collect();
            let _ = writeln!(out, "Board [{}]", cards.join(" "));
        }
        for (p, name) in names.iter().enumerate().take(n) {
            let own: Vec<&Action> = actions.iter().filter(|a| a.player as usize == p).collect();
            let last = own.last().ok_or_else(|| {
                format!("seat {} never acts in this hand; HRC fails on it (NoSuchElementException) and writes no archive", p + 1)
            })?;
            let marks = format!(
                "{}{}{}",
                if Some(p) == button { "(button) " } else { "" },
                if Some(p) == small_blind {
                    "(small blind) "
                } else {
                    ""
                },
                if p == big_blind { "(big blind) " } else { "" }
            );
            let seat = p + 1;
            if pos.state.is_folded(p) {
                let bet = own.iter().any(|a| a.kind != ActionKind::Fold)
                    || Some(p) == small_blind
                    || p == big_blind;
                let _ = writeln!(
                    out,
                    "Seat {seat}: {name} {marks}folded {}{}",
                    FOLDED_WHEN[last.street as usize],
                    if bet { "" } else { " (didn't bet)" }
                );
            } else if showdown && won(p) > 0 {
                let _ = writeln!(
                    out,
                    "Seat {seat}: {name} {marks}showed [{}] and won ({})",
                    spaced(table.cards[hand.hands[p]]),
                    self.amount(won(p))
                );
            } else if showdown {
                let _ = writeln!(
                    out,
                    "Seat {seat}: {name} {marks}showed [{}] and lost",
                    spaced(table.cards[hand.hands[p]])
                );
            } else {
                let _ = writeln!(
                    out,
                    "Seat {seat}: {name} {marks}collected ({})",
                    self.amount(won(p))
                );
            }
        }
        out.push('\n');
        Ok(())
    }
}

/// `lB.a(ly)`: the action as given, without checking that the tree would offer it.
fn apply<'a>(pos: &Position<'a>, action: Action) -> Result<Position<'a>, String> {
    if pos.actor != Some(action.player as usize) {
        return Err(format!(
            "{action} by seat {} is out of turn",
            action.player + 1
        ));
    }
    Ok(pos.apply(action))
}

/// `yyyy/MM/dd HH:mm:ss UTC`, HRC's header time, for milliseconds since 1970.
pub fn header_date(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    let seconds = millis.rem_euclid(86_400_000) / 1000;
    // Civil date from a day number (proleptic Gregorian).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:03}/{month:02}/{day:02} {:02}:{:02}:{:02} UTC",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_decimals_round_half_up_on_the_shortest_digits() {
        assert_eq!(java_two_decimals(1.005), "1.01"); // C's printf gives 1.00
        assert_eq!(java_two_decimals(0.125), "0.13");
        assert_eq!(java_two_decimals(2.5), "2.50");
        assert_eq!(java_two_decimals(9.999), "10.00");
        assert_eq!(java_two_decimals(-5.5), "-5.50");
        assert_eq!(java_two_decimals(12.0), "12.00");
        assert_eq!(java_two_decimals(0.004), "0.00");
    }

    #[test]
    fn dates() {
        assert_eq!(header_date(0), "1970/01/01 00:00:00 UTC");
        assert_eq!(header_date(1_767_323_045_000), "2026/01/02 03:04:05 UTC");
    }

    #[test]
    fn names() {
        assert_eq!(
            player_names(3, false, Some("HRC|"), None).unwrap(),
            ["HRC|BU", "HRC|SB", "HRC|BB"]
        );
        assert_eq!(
            player_names(3, true, None, Some("!")).unwrap(),
            ["CO!", "BU!", "BB!"]
        );
        assert!(player_names(11, false, None, None).is_err());
    }
}
