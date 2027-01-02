//! The equity model of a postflop spot: how final stacks are paid. Exactly `nash`'s `equity`
//! argument (`chip_ev` with rake, `icm`, `mtt_icm`, `fgs`, each with `bounty`: knockout or
//! progressive), valued by theta-preflop's own `Valuation` (no payout maths here), so an agent uses
//! one vocabulary preflop and postflop.
//!
//! The table is given in one of two ways ([`TableArgs`]):
//! - `stacks` of OOP and IP and `other_stacks`, the players not in the hand. The order of the players
//!   (`bounties` of a progressive knockout) is then [OOP, IP, others...]. That is no seating.
//! - `table_stacks`, every seat in preflop order (the big blind last), and `seats`, the seats of OOP and IP.
//!   `bounties` are then in that order.
//!
//! FGS and the continuation model play the next hands from the seating (the blinds move on from this hand's), so with
//! three or more players at the table they need the second form. With exactly two the seating is known: IP is the button
//! and small blind, OOP the big blind. The other models do not need it.
//!
//! The players not in the hand keep their stacks. OOP and IP start the hand with their chips
//! behind plus half the pot (the assumption: the pot came from the two players equally; only
//! FGS and bounties can tell the difference).
//!
//! A terminal of the postflop tree ends with final stacks `behind[p] - put_in[p] + won[p]`
//! (`put_in`: chips put in after the start of the spot; `won`: the share of the final pot). A
//! player left with nothing busted, by the other one. [`Payoffs::terminal`] gives each of the
//! two players' $ value for that, cached per end state (FGS is expensive), and
//! [`Payoffs::outcome_values`] answers the engine's per-terminal question
//! (`Game::set_terminal_values`): the game becomes general-sum.

use theta_preflop::evunits::UnitsError;
use super::blinds::Blinds;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use theta_preflop::betting::{EndState, HandSetup};
use theta_preflop::grain::Grain;
use theta_preflop::nash::{Bounty, EquityModel, Valuation};
use theta_preflop::positions::Table;
use theta_runtime::fault::said;

/// The table around the spot, for the equity models (`postflop_solve`'s `table`).
#[derive(serde::Deserialize, serde::Serialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct TableArgs {
    /// Chips behind of OOP and IP when the spot starts (default: their stacks in `table_stacks`, else the effective
    /// stack each).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stacks: Option<[f64; 2]>,
    /// Stacks of the other players at the table (not in the hand), without a seating.
    #[serde(default)]
    pub other_stacks: Vec<f64>,
    /// Every player's chips behind when the spot starts, in preflop order: the big blind last. FGS and the
    /// continuation model need it with three or more players (with `seats`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_stacks: Option<Vec<f64>>,
    /// The places of OOP and IP in `table_stacks` (from 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seats: Option<[usize; 2]>,
    /// The button always moves to a player still in (default: the dead button rule).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving_button: Option<bool>,
}

impl TableArgs {
    /// How many sit at the table; `None`: it names nobody but the two in the pot, who may not be all. `next_hands`: the equity model plays on from the table,
    /// which then is all there is.
    fn players(&self, next_hands: bool) -> Option<usize> {
        let alone = self.other_stacks.iter().all(|&s| s <= 0.0);
        self.table_stacks.as_ref().map(Vec::len).or((next_hands && alone).then_some(2))
    }
}

/// How many were dealt in to a spot of two players, as far as its folds (`bunching`) or its table say it.
pub(super) fn dealt_in(table: Option<&TableArgs>, equity: Option<&Value>, bunching: Option<&Value>) -> Option<usize> {
    if bunching.is_some_and(super::bunching::nobody_folded) {
        return Some(2);
    }
    let next_hands = equity.is_some_and(|e| crate::equity::EquityArgs::read(e).is_ok_and(|e| e.plays_next_hands()));
    table.unwrap_or(&TableArgs::default()).players(next_hands)
}

pub fn table_schema() -> Value {
    json!({"type": "object", "additionalProperties": false,
        "description": "The table, for equity models other than chip_ev: either stacks and other_stacks (a progressive bounty's bounties are then in the order OOP, IP, others), or table_stacks and seats (bounties in the order of table_stacks). fgs and continuation play the next hands from the seating, so with three or more players at the table they need table_stacks and seats; with two, IP is the button and small blind and OOP the big blind. Each of OOP and IP starts the hand with its chips behind plus half the pot.",
        "properties": {
            "stacks": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "Chips behind of OOP and IP at the start of the spot (default: theirs in table_stacks, else stack each)."},
            "other_stacks": {"type": "array", "items": {"type": "number"}, "description": "Stacks of the players not in the hand; they keep them. Not with table_stacks."},
            "table_stacks": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 10, "description": "Every player's chips behind at the start of the spot, in preflop order, the big blind last: [.., BU, SB, BB], after a dead small blind [.., BU, BB], heads-up [SB, BB]. Leave empty seats out."},
            "seats": {"type": "array", "items": {"type": "integer", "minimum": 0}, "minItems": 2, "maxItems": 2, "description": "Where OOP and IP sit in table_stacks, from 0: [OOP, IP]. BTN against BB at a 6-handed table: [5, 3]."},
            "moving_button": {"type": "boolean", "description": "How the blinds move after a bust-out (FGS), as in nash; left out: the dead button rule."},
        }})
}

/// `nash`'s schema of `equity`, so the two operations take the same JSON.
pub fn schema() -> Value {
    let mut s = crate::equity::schema();
    s["description"] = json!(
        "How final stacks are valued: the same JSON as nash's equity (chip_ev with rake; icm, mtt_icm, fgs, satellite; bounty \
         knockout or progressive), with the stacks in table. Every terminal's end state is valued by the preflop engine's equity models and the postflop engine \
         solves the general-sum game (algorithm theta); values are then in payout units."
    );
    s
}

/// The amounts of chips that the table is counted in, by name. `stack`: the effective stack of the spot.
fn amounts_of(equity: &crate::equity::EquityArgs, table: &TableArgs, blinds: Blinds, stack: f64, pot: f64, chip_unit: Option<f64>) -> Vec<(String, f64)> {
    let mut out = equity.amounts();
    let mut push = |name: &str, x: f64| out.push((name.to_string(), x));
    push("pot", pot);
    // Every seat, or OOP and IP; and what the all-ins of the spot are, where it is no player's stack.
    let behind = match &table.table_stacks {
        Some(all) => ("table_stacks", all.clone()),
        None => ("stacks", table.stacks.unwrap_or([stack, stack]).to_vec()),
    };
    behind.1.iter().for_each(|&s| push(behind.0, s));
    if !behind.1.contains(&stack) {
        push("stack", stack);
    }
    // (The other models play no next hands: their blinds are words.)
    let next_hands = matches!(equity, crate::equity::EquityArgs::Fgs { .. } | crate::equity::EquityArgs::Continuation { .. });
    let blind = |x: f64| next_hands.then_some(x);
    let rest = [("chip_unit", chip_unit), ("big_blind", blind(blinds.big)), ("small_blind", blind(blinds.small)), ("ante", blinds.ante.filter(|_| next_hands))];
    rest.into_iter().filter_map(|(name, x)| Some((name, x?))).for_each(|(name, x)| push(name, x));
    table.other_stacks.iter().for_each(|&s| push("other_stacks", s));
    out
}

/// How finely the table of a new 2-way postflop call with an equity model is counted, for the solve cache's key and for the settings a file gives back. Chip
/// EV counts in doubles and has no such table: hundredths, as for a call that cannot be read.
pub fn grain_of_call(args: &Value) -> Grain {
    let Some((amounts, blinds)) = table_of_call(args) else { return Grain::ONE };
    let given = Counted::deserialize(args).ok().and_then(|c| c.parts_of_a_chip);
    given.unwrap_or_else(|| crate::equity::grain_of(&amounts, blinds.big_if_named()))
}

/// What a call says itself of how finely it is counted.
#[derive(Deserialize)]
struct Counted {
    #[serde(default, deserialize_with = "crate::equity::parts_given")]
    parts_of_a_chip: Option<Grain>,
}

/// The same by the table's amounts alone: how it was counted before the big blind had a say (2026-12-30).
pub fn grain_of_amounts(args: &Value) -> Grain {
    table_of_call(args).map_or(Grain::ONE, |(amounts, _)| crate::equity::grain_of(&amounts, None))
}

fn table_of_call(args: &Value) -> Option<(Vec<(String, f64)>, Blinds)> {
    // (One that cannot be read is refused by the solve.)
    let Counts { equity, table, pot, stack, chip_unit } = crate::parse(args).ok()?;
    if matches!(equity, crate::equity::EquityArgs::ChipEv { .. }) {
        return None;
    }
    let blinds = Blinds::of(args).ok()?;
    Some((amounts_of(&equity, &table.unwrap_or_default(), blinds, stack, pot, chip_unit), blinds))
}

/// What of a call its table is counted by, besides the blinds.
#[derive(Deserialize)]
struct Counts {
    equity: crate::equity::EquityArgs,
    table: Option<TableArgs>,
    pot: f64,
    stack: f64,
    chip_unit: Option<f64>,
}

/// The table as the valuation takes it.
#[derive(Debug, PartialEq)]
struct Seating {
    /// Chips behind of every player, in the valuation's order.
    behind: Vec<f64>,
    /// The places of OOP and IP in it.
    seats: [usize; 2],
    /// For each place, the player's place in the order the table was given in (that of the bounties).
    given: Vec<usize>,
    /// How many players the table was given with.
    count: usize,
}

/// [`theta_preflop::positions::check_places`] of `seats`, places in `table_stacks` of `n` players. `given`: how the call lists them.
pub fn in_order(seats: &[usize], n: usize, dead_sb: bool, given: &str) -> Result<(), String> {
    theta_preflop::positions::check_places(seats, n, dead_sb).map_err(|e| format!("table: {e}: {given}, and the last seat of table_stacks is the big blind"))
}

/// Seats the table of a spot. `next_hands`: the model plays on from the seating, and is refused without one.
fn seat(table: &TableArgs, stack: f64, next_hands: bool) -> Result<Seating, String> {
    let bad = |s: &f64| !(s.is_finite() && *s >= 0.0);
    if table.stacks.iter().flatten().chain(&table.other_stacks).chain(table.table_stacks.iter().flatten()).any(bad) {
        return Err(said::other_stacks(if table.table_stacks.is_some() { "table.table_stacks" } else { "table.other_stacks" }).text("table: stacks must be at least 0"));
    }
    let out = match (&table.table_stacks, table.seats) {
        (None, Some(_)) => return Err("table: seats are places in table_stacks (every player's stack in preflop order, the big blind last): give it too".into()),
        (Some(_), None) => return Err("table: with table_stacks, give seats: the places of OOP and IP in it, from 0".into()),
        (Some(all), Some(seats)) => {
            let n = all.len();
            if !table.other_stacks.is_empty() {
                return Err("table: give either table_stacks or other_stacks, not both".into());
            }
            if let Some(s) = seats.iter().find(|s| **s >= n) {
                return Err(format!("table: no seat {s} in table_stacks: {n} players, seats 0 to {}", n.max(1) - 1));
            }
            let [oop, ip] = seats;
            if oop == ip {
                return Err(format!("table: OOP and IP are both in seat {oop}"));
            }
            if (0..n).any(|i| i != oop && i != ip && all[i] <= 0.0) {
                return Err("table: a player in table_stacks has no chips: leave empty seats out".into());
            }
            in_order(&seats, n, Table::of_two_places(None, n, seats[1]).dead_sb, "seats is [OOP, IP]")?;
            for (p, name) in ["OOP", "IP"].into_iter().enumerate() {
                if let Some(given) = table.stacks.filter(|s| (s[p] - all[seats[p]]).abs() > 1e-6) {
                    return Err(format!("table: {name} has {} in stacks and {} in table_stacks (seat {}): chips behind as the spot starts in both, or leave stacks out", given[p], all[seats[p]], seats[p]));
                }
            }
            if next_hands {
                Seating { behind: all.clone(), seats, given: (0..n).collect(), count: n }
            } else {
                // The order the other form gives: the same table is the same numbers to the last bit.
                let given: Vec<usize> = [oop, ip].into_iter().chain((0..n).filter(|&i| i != oop && i != ip)).collect();
                Seating { behind: given.iter().map(|&i| all[i]).collect(), seats: [0, 1], given, count: n }
            }
        }
        (None, None) => {
            let mut behind = table.stacks.unwrap_or([stack, stack]).to_vec();
            behind.extend(&table.other_stacks);
            let count = behind.len();
            if !next_hands {
                Seating { given: (0..count).collect(), behind, seats: [0, 1], count }
            } else if table.other_stacks.iter().all(|s| *s <= 0.0) {
                // Two players: the button is the small blind and in position after the flop.
                Seating { behind: vec![behind[1], behind[0]], seats: [1, 0], given: vec![1, 0], count }
            } else {
                return Err(said::seating().text(
                    "the fgs and continuation models play the next hands from the seating, and with three or more players at the table it must be given: \
                     table.table_stacks (every player's chips behind, preflop order, the big blind last) and table.seats (the places \
                     of OOP and IP in it, from 0) instead of other_stacks",
                ));
            }
        }
    };
    let [oop, ip] = out.seats.map(|s| out.behind[s]);
    if oop.min(ip) + theta_runtime::amount::CHIPS_APART < stack {
        return Err(said::icm_stacks_short().text(format!("table: the stacks of OOP and IP, {oop} and {ip}, are smaller than the effective stack {stack}")));
    }
    Ok(out)
}

/// The bounties of `model` (one per player, in the order the table was given in) in the order of `seating`.
fn seat_bounties(model: &mut EquityModel, seating: &Seating) -> Result<(), String> {
    if let EquityModel::Icm { bounty, .. } | EquityModel::MttIcm { bounty, .. } | EquityModel::Fgs { bounty, .. } = model {
        if let Some(Bounty::Progressive { bounties, .. }) = bounty {
            if bounties.len() != seating.count {
                return Err(format!(
                    "one bounty per player is required: {} for {} players (in the order of table.table_stacks, else OOP, IP, others)",
                    bounties.len(),
                    seating.count
                ));
            }
            *bounties = seating.given.iter().map(|&i| bounties[i]).collect();
        }
    }
    Ok(())
}

/// What [`Payoffs`] are built from: the table and the model with everything filled in (`resolved` saves it).
#[derive(Clone)]
pub(super) struct Seated {
    pub setup: HandSetup,
    /// The spot's, as they were given (`setup` counts them in its units).
    pub blinds: Blinds,
    pub model: EquityModel,
    pub behind: Vec<i64>,
    pub seats: [usize; 2],
}

pub struct Payoffs {
    valuation: Valuation,
    /// The hand, its stacks in the valuation's order.
    setup: HandSetup,
    blinds: Blinds,
    /// Chips behind at the start of the spot, in that order.
    behind: Vec<i64>,
    /// The places of OOP and IP in it.
    seats: [usize; 2],
    /// Amounts of the table that no count of the chips holds.
    pub warnings: Vec<String>,
    cache: Mutex<HashMap<EndState, [f64; 2]>>,
}

impl Payoffs {
    /// `equity` as nash takes it, the table, the blinds, the pot, the effective stack and the chip unit of the bets of the spot. The
    /// table is counted as finely as these amounts need ([`theta_preflop::grain`]).
    pub fn new(equity: &Value, table: &TableArgs, blinds: Blinds, pot: f64, stack: f64, chip_unit: Option<f64>) -> Result<Payoffs, String> {
        let (seated, warnings) = Self::seat(equity, table, blinds, pot, stack, chip_unit, None)?;
        Self::build(seated, warnings)
    }

    /// The table of a call, what it leaves out filled in; and the amounts no count of the chips holds. `given`: how finely it is counted, where the call says it.
    pub(super) fn seat(equity: &Value, table: &TableArgs, blinds: Blinds, pot: f64, stack: f64, chip_unit: Option<f64>, given: Option<Grain>) -> Result<(Seated, Vec<String>), String> {
        let args: crate::equity::EquityArgs = crate::equity::EquityArgs::read(equity)?;
        let next_hands = matches!(args, crate::equity::EquityArgs::Fgs { .. } | crate::equity::EquityArgs::Continuation { .. });
        let seating = seat(table, stack, next_hands)?;
        if next_hands {
            blinds.for_next_hands(args.raised_ante())?;
        }
        let amounts = amounts_of(&args, table, blinds, stack, pot, chip_unit);
        let grain = given.unwrap_or_else(|| crate::equity::grain_of(&amounts, blinds.big_if_named()));
        if let Some((name, x)) = amounts.iter().find(|a| a.1 > 0.0 && grain.units(a.1) == 0) {
            return Err(format!("{name}: {x} is less than {} of a chip, the smallest amount this table can hold", grain.smallest()));
        }
        let units = |chips: f64| grain.units(chips);
        let players = (0..seating.behind.len()).filter(|i| seating.seats.contains(i) || seating.behind[*i] > 0.0).count();
        let mut model: EquityModel = args.into_model(players, grain)?;
        seat_bounties(&mut model, &seating)?;
        let behind: Vec<i64> = seating.behind.iter().map(|&s| units(s)).collect();
        let mut start = behind.clone();
        for &s in &seating.seats {
            start[s] = units(seating.behind[s] + pot / 2.0);
        }
        let filled = crate::defaults::now();
        let mut setup = HandSetup::new(start, blinds.units(blinds.big, grain, next_hands)?, blinds.units(blinds.small, grain, next_hands)?, blinds.units(blinds.ante.unwrap_or(0.0), grain, next_hands)?).with_grain(grain);
        setup.ante_type = blinds.ante_type.unwrap_or_default().into();
        setup.moving_button = table.moving_button.unwrap_or(filled.moving_button);
        model.check_stacks(&setup, &|at| {
            let given = seating.given[at];
            let name = match seating.seats.iter().position(|&s| s == at) {
                Some(p) => ["OOP", "IP"][p].to_string(),
                None if table.table_stacks.is_some() => format!("Seat {}", given + 1),
                None => format!("Player {} of the others at the table", given - 1),
            };
            let field = match (&table.table_stacks, seating.seats.contains(&at)) {
                (Some(_), _) => "table.table_stacks",
                (None, false) => "table.other_stacks",
                (None, true) if table.stacks.is_some() => "table.stacks",
                (None, true) => "stack",
            };
            (name, field.into())
        })?;
        let mut warnings = crate::equity::roundings(&amounts, grain);
        if next_hands && !blinds.named {
            warnings.push(super::blinds::not_named());
        }
        let shorter = seating.seats.map(|s| seating.behind[s]).into_iter().fold(f64::INFINITY, f64::min);
        if !matches!(model, EquityModel::ChipEv { .. }) && units(shorter) > units(stack) {
            warnings.push(format!("stack {stack}: both players have at least {shorter} behind in table, so an all-in leaves each of them chips and nobody can be knocked out; the effective stack is the shorter of the two"));
        }
        Ok((Seated { setup, blinds, model, behind, seats: seating.seats }, warnings))
    }

    /// Makes the ends of a tree pay this model's values (general-sum), before its first iteration.
    pub fn put_on(&self, game: &mut theta_postflop::Game) -> Result<(), String> {
        let mut failed: Option<String> = None;
        // A player who has the effective stack is all-in with it, though the table's count may be a little under it (14 and a third).
        let (stack, grain) = (game.cfg.eff_stack, self.setup.grain);
        let start = self.start().map(|s| if grain.units(s) == grain.units(stack) { stack } else { s });
        game.set_terminal_values(start, |t| match self.outcome_values(t) {
            Ok(v) => v,
            Err(err) => {
                failed.get_or_insert(err);
                [[0.0; 3]; 2]
            }
        })?;
        failed.map_or(Ok(()), |err| Err(format!("equity: {err}")))
    }

    pub(super) fn build(seated: Seated, warnings: Vec<String>) -> Result<Payoffs, String> {
        let Seated { setup, blinds, model, behind, seats } = seated;
        let valuation = Valuation::new(model, &setup)?;
        Ok(Payoffs { valuation, setup, blinds, behind, seats, warnings, cache: Mutex::default() })
    }

    /// The payoff model with every number it was solved with.
    pub fn in_words(&self) -> Value {
        theta_preflop::named::payoff(&self.setup, &self.valuation.model)
    }

    /// How plain ICM valued more players than its exact tables take (`theta_preflop::named::icm_method`).
    pub fn icm_method(&self) -> Option<&'static str> {
        theta_preflop::named::icm_method(&self.setup, &self.valuation.model)
    }

    /// The `tournament` block of a file (`theta_preflop::named`).
    pub fn tournament(&self, automatic_depth: bool, before: &Value) -> Value {
        self.known(theta_preflop::named::tournament(&self.setup, &self.valuation.model, 0.0, automatic_depth, before))
    }

    fn known(&self, mut words: Value) -> Value {
        let b = self.blinds;
        theta_preflop::named::blinds(&mut words, &self.valuation.model, [b.small, b.big], b.named, b.ante);
        words
    }

    /// The table in words for a file: every stack behind when the spot starts, whose of them the players' are (`seats`, in the order they act), the blinds of the hands that follow.
    pub fn table_in_words(&self) -> Value {
        let c = |u: i64| self.setup.grain.chips(u);
        self.known(json!({
            "stacks": self.behind.iter().map(|&s| c(s)).collect::<Vec<_>>(), "seats": self.seats,
            "small_blind": c(self.setup.small_blind), "big_blind": c(self.setup.big_blind), "ante": c(self.setup.ante),
            "ante_type": theta_preflop::named::payer(&self.setup, &self.valuation.model), "moving_button": self.setup.moving_button,
        }))
    }

    pub fn is_chip_ev(&self) -> bool {
        matches!(self.valuation.model, EquityModel::ChipEv { .. })
    }

    /// The engine's question for one terminal: each player's value when OOP wins, when IP wins
    /// and on a split, from the final stacks the engine computed (rake already taken).
    pub fn outcome_values(&self, t: &super::engine::Terminal) -> Result<super::engine::OutcomeValues, String> {
        let showdown = matches!(t.kind, super::engine::TerminalKind::Showdown);
        let mut out = [[0.0; 3]; 2];
        for o in 0..3 {
            let v = self.final_stacks([t.stacks[o][0], t.stacks[o][1]], o == 2, showdown)?;
            out[0][o] = v[0];
            out[1][o] = v[1];
        }
        Ok(out)
    }

    /// The two players' values for final stacks (chips) of OOP and IP.
    pub fn final_stacks(&self, fin: [f64; 2], split: bool, showdown: bool) -> Result<[f64; 2], String> {
        let units = |chips: f64| self.setup.grain.units(chips);
        self.end([units(fin[0]).max(0), units(fin[1]).max(0)], split, showdown)
    }

    /// The two players' values when OOP and IP end the hand with `fin` (in the units of the hand) and the others with
    /// what they have.
    fn end(&self, fin: [i64; 2], split: bool, showdown: bool) -> Result<[f64; 2], String> {
        let mut stacks = self.behind.clone();
        let mut busted_by = vec![None; stacks.len()];
        for p in 0..2 {
            stacks[self.seats[p]] = fin[p];
            if fin[p] <= 0 {
                busted_by[self.seats[p]] = Some(vec![self.seats[1 - p]]);
            }
        }
        let end = EndState { stacks, split, busted_by, contestants: if showdown { 2 } else { 1 } };
        if let Some(v) = self.cache.lock().unwrap().get(&end) {
            return Ok(*v);
        }
        let v = self.valuation.end(&self.setup, &end)?;
        let out = self.seats.map(|s| v[s]);
        self.cache.lock().unwrap().insert(end, out);
        Ok(out)
    }

    /// The players' values when each of them (OOP, IP) takes the pot and no more chips go in.
    fn pot_won(&self, pot: f64) -> Result<[[f64; 2]; 2], String> {
        let b = self.start();
        Ok([self.final_stacks([b[0] + pot, b[1]], false, false)?, self.final_stacks([b[0], b[1] + pot], false, false)?])
    }

    /// What both have when each of them takes the pot with no more chips put in, and when both are all-in (by winner, then by player): a file's
    /// `pot_worth`. The second shows what only a player who goes broke changes, a bounty.
    pub fn pot_worth(&self, pot: f64) -> Result<super::resolved::PotWorth, String> {
        let b = self.start();
        let put_in = b[0].min(b[1]);
        let all_in = |w: usize| {
            let mut fin = [b[0] - put_in, b[1] - put_in];
            fin[w] += pot + 2.0 * put_in;
            self.final_stacks(fin, false, true)
        };
        let rows = |x: [[f64; 2]; 2]| x.map(|r| r.to_vec()).to_vec();
        Ok(super::resolved::PotWorth { won_by: rows(self.pot_won(pot)?), all_in_won_by: rows([all_in(0)?, all_in(1)?]) })
    }

    /// What a pot of `pot` chips is worth to `player` (OOP 0, IP 1) with `behind` in front of the two: [`theta_preflop::pot::pot_swing`].
    pub fn pot_swing(&self, player: usize, behind: [f64; 2], pot: f64) -> Result<Option<f64>, theta_runtime::error::Error> {
        let [oop, ip] = behind;
        let won_by = [(0, [oop + pot, ip]), (1, [oop, ip + pot])];
        let won_by: Result<Vec<_>, theta_runtime::error::Error> = won_by.into_iter().map(|(winner, stacks)| Ok((winner, self.final_stacks(stacks, false, false)?.to_vec()))).collect();
        Ok(theta_preflop::pot::pot_swing(player, &won_by?))
    }

    /// Where the pot is worth nothing to both, the most that one of them holds ([`Self::pot_value`] is then only something to divide by, and is not said).
    pub fn held_if_the_pot_is_nothing(&self, pot: f64) -> Option<f64> {
        let worth_something = |player: usize| self.pot_swing(player, self.start(), pot).map_or(true, |swing| swing.is_some());
        let ends = self.pot_won(pot).ok()?;
        (!worth_something(0) && !worth_something(1)).then(|| ends.iter().flatten().fold(0.0f64, |most, value| most.max(value.abs())))
    }

    /// What the pot is worth in the model's units: half of each player's value of winning it over
    /// losing it, with no more chips put in; at least a trillionth of what the players hold (`MIN_POT_WORTH`: below it the
    /// equities have no digits of the pot), so that a pot worth nothing still divides. A share, not an amount: the answer
    /// may not depend on the unit the prizes are given in.
    pub fn pot_value(&self, pot: f64) -> Result<f64, String> {
        let [oop_wins, ip_wins] = self.pot_won(pot)?;
        let held = oop_wins.iter().chain(&ip_wins).fold(0.0f64, |m, v| m.max(v.abs()));
        let least = if held > 0.0 { theta_postflop::realize::MIN_POT_WORTH * held } else { 1.0 };
        Ok((((oop_wins[0] - ip_wins[0]) + (ip_wins[1] - oop_wins[1])) / 2.0).abs().max(least))
    }

    /// `player`'s value (payout units) if he folds now: he keeps his chips behind, the other player
    /// takes the pot. `invested`: the chips each put in since the start of the spot; `pot_now`: the
    /// pot at this node (the spot's pot plus both `invested`). The zero of the ICM EV units ($EV
    /// against folding, as GTO Wizard counts it).
    pub fn fold_value(&self, player: usize, invested: [f64; 2], pot_now: f64) -> Result<f64, String> {
        if player > 1 {
            return Err(format!("fold_value: player {player} is not OOP (0) or IP (1)"));
        }
        let b = self.start();
        let mut fin = [b[0] - invested[0], b[1] - invested[1]];
        fin[1 - player] += pot_now;
        Ok(self.final_stacks(fin, false, false)?[player])
    }

    /// Chips in play and prizes left for the ICM EV units (theta_preflop::evunits): every stack behind
    /// (OOP, IP, the others at the table and, for MTT ICM, the players at the other tables) plus `pot`,
    /// the spot's pot (chips are conserved, so this is the same at every node); and the ladder's prizes
    /// for places 1 to the players left (bounties not included). `None` for models without a plain
    /// ladder (chip EV, milestone satellites).
    pub fn units_parts(&self, pot: f64) -> Option<Result<(f64, f64), UnitsError>> {
        let grain = self.setup.grain;
        let at_table = grain.chips(self.behind.iter().sum()) + pot;
        crate::equity::chips_and_prizes(&self.valuation.model, grain, at_table, self.behind.len())
    }

    /// The stacks behind of OOP and IP at the start of the spot (chips).
    pub fn start(&self) -> [f64; 2] {
        self.seats.map(|s| self.setup.grain.chips(self.behind[s]))
    }

    /// The two players' values when they put in `put_in` chips after the start of the spot and
    /// take `won` of the final pot (`split`: a tie at showdown; `showdown`: nobody folded).
    #[cfg(test)]
    pub fn terminal(&self, put_in: [f64; 2], won: [f64; 2], split: bool, showdown: bool) -> Result<[f64; 2], String> {
        let units = |chips: f64| self.setup.grain.units(chips);
        let fin = [0, 1].map(|p| self.behind[self.seats[p]] - units(put_in[p]) + units(won[p]));
        self.end(fin, split, showdown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_preflop::betting::AnteType;

    fn units(chips: f64) -> i64 {
        Grain::ONE.units(chips)
    }

    fn payoffs(equity: Value, other: Vec<f64>) -> Payoffs {
        let table = TableArgs { stacks: Some([1000.0, 2000.0]), other_stacks: other, ..Default::default() };
        Payoffs::new(&equity, &table, BLINDS, 100.0, 1000.0, None).unwrap()
    }

    #[test]
    fn chip_ev_icm_and_bounties() {
        let chips = payoffs(json!({"model": "chip_ev"}), vec![]);
        assert!(chips.is_chip_ev());
        let a = chips.terminal([0.0, 0.0], [100.0, 0.0], false, false).unwrap();
        let b = chips.terminal([0.0, 0.0], [0.0, 100.0], false, false).unwrap();
        assert!(a[0] > b[0] && a[1] < b[1]);

        let others = vec![1500.0, 500.0];
        let icm = payoffs(json!({"model": "icm", "payouts": [50, 30, 20]}), others.clone());
        assert!(!icm.is_chip_ev());
        let ko0 = payoffs(json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 0}}), others.clone());
        let ko = payoffs(json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 10}}), others.clone());
        let pko = payoffs(
            json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 10, 10, 10], "factor": 0.5}}),
            others.clone(),
        );
        // IP (2000 behind) covers OOP (1000): both all in, IP wins the 2100 pot, OOP busts.
        let ip_wins = |p: &Payoffs| p.terminal([1000.0, 1000.0], [0.0, 2100.0], false, true).unwrap();
        let (plain, zero) = (ip_wins(&icm), ip_wins(&ko0));
        assert!((plain[0] - zero[0]).abs() < 1e-9 && (plain[1] - zero[1]).abs() < 1e-9, "KO 0 is ICM: {plain:?} {zero:?}");
        assert!(plain[1] > plain[0]);
        // A bounty makes busting OOP worth more to IP than plain ICM.
        assert!(ip_wins(&ko)[1] > plain[1] + 1.0, "{:?} {plain:?}", ip_wins(&ko));
        assert!(ip_wins(&pko)[1] > plain[1] + 1.0, "{:?} {plain:?}", ip_wins(&pko));
        // No bust: KO 0 and ICM agree there too.
        let small = |p: &Payoffs| p.terminal([50.0, 50.0], [200.0, 0.0], false, true).unwrap();
        assert!((small(&icm)[0] - small(&ko0)[0]).abs() < 1e-9);
        assert_eq!(ip_wins(&pko), ip_wins(&pko));
        // A progressive bounty needs one bounty per player.
        let table = TableArgs { stacks: Some([1000.0, 1000.0]), ..Default::default() };
        assert!(Payoffs::new(&json!({"model": "icm", "payouts": [1], "bounty": {"type": "progressive", "bounties": [1]}}), &table, BLINDS, 100.0, 1000.0, None).is_err());
    }

    const TABLE: [f64; 4] = [1500.0, 2000.0, 500.0, 1000.0];

    /// [CO, BTN, SB, BB]; OOP is the BB (1000 behind), IP the BTN (2000).
    const BLINDS: Blinds = Blinds { small: 50.0, big: 100.0, named: true, ante: Some(10.0), ante_type: Some(crate::equity::AnteKind::Regular) };

    fn seated() -> TableArgs {
        TableArgs { table_stacks: Some(TABLE.to_vec()), seats: Some([3, 1]), ..Default::default() }
    }

    fn loose(others: &[f64]) -> TableArgs {
        TableArgs { stacks: Some([1000.0, 2000.0]), other_stacks: others.to_vec(), ..Default::default() }
    }

    /// Ends of a 100-chip pot with 1000 and 2000 behind: a fold each way, a split, and all-in with each winner.
    fn ends(p: &Payoffs) -> Vec<[f64; 2]> {
        [([0.0, 0.0], [100.0, 0.0]), ([0.0, 0.0], [0.0, 100.0]), ([400.0, 400.0], [450.0, 450.0]), ([1000.0, 1000.0], [2100.0, 0.0]), ([1000.0, 1000.0], [0.0, 2100.0])]
            .into_iter()
            .map(|(put_in, won)| p.terminal(put_in, won, won[0] == won[1], put_in[0] > 0.0).unwrap())
            .collect()
    }

    /// The value of those ends worked out preflop: the hand `setup` with the players in preflop order.
    fn preflop(model: EquityModel, setup: &HandSetup, behind: &[f64], [oop, ip]: [usize; 2]) -> Vec<[f64; 2]> {
        let valuation = Valuation::new(model, setup).unwrap();
        [([1100.0, 2000.0], false, 1), ([1000.0, 2100.0], false, 1), ([1050.0, 2050.0], true, 2), ([2100.0, 1000.0], false, 2), ([0.0, 3100.0], false, 2)]
            .into_iter()
            .map(|(fin, split, contestants)| {
                let mut stacks: Vec<i64> = behind.iter().map(|&s| units(s)).collect();
                let mut busted_by = vec![None; stacks.len()];
                (stacks[oop], stacks[ip]) = (units(fin[0]), units(fin[1]));
                if fin[0] == 0.0 {
                    busted_by[oop] = Some(vec![ip]);
                }
                let v = valuation.end(setup, &EndState { stacks, split, busted_by, contestants }).unwrap();
                [v[oop], v[ip]]
            })
            .collect()
    }

    fn fgs(payouts: &[f64], bounty: Option<Bounty>) -> EquityModel {
        EquityModel::Fgs { payouts: payouts.to_vec(), bounty, depth: 2, depth_3way: 1, next_level: None }
    }

    /// Two players: IP is the button and small blind, OOP the big blind, however the table is given. OOP as the small
    /// blind (the order [OOP, IP] taken as preflop order, until 2026-12-24) posted the big blind twice in a row.
    #[test]
    fn heads_up_ip_is_the_small_blind() {
        let equity = json!({"model": "fgs", "payouts": [60, 40], "depth": 2});
        let new = |table: &TableArgs| ends(&Payoffs::new(&equity, table, BLINDS, 100.0, 1000.0, None).unwrap());
        let got = new(&loose(&[]));
        let hand = HandSetup::new(vec![units(2050.0), units(1050.0)], 10_000, 5_000, 1_000);
        assert_eq!(got, preflop(fgs(&[60.0, 40.0], None), &hand, &[2000.0, 1000.0], [1, 0]));
        let wrong = HandSetup::new(vec![units(1050.0), units(2050.0)], 10_000, 5_000, 1_000);
        let wrong = preflop(fgs(&[60.0, 40.0], None), &wrong, &[1000.0, 2000.0], [0, 1]);
        assert!(got.iter().zip(&wrong).any(|(a, b)| (a[0] - b[0]).abs() > 0.01), "{got:?} {wrong:?}");
        // Empty seats, and the table given in preflop order.
        assert_eq!(got, new(&loose(&[0.0, 0.0])));
        let table = TableArgs { table_stacks: Some(vec![2000.0, 1000.0]), seats: Some([1, 0]), ..loose(&[]) };
        assert_eq!(got, new(&TableArgs { stacks: None, ..table }));
        for end in got {
            assert!((end[0] + end[1] - 100.0).abs() < 1e-6, "{end:?}");
        }
    }

    /// Three or more: FGS is refused without the seating, and with it values a hand as the same hand preflop. The blinds'
    /// kind of ante and the button rule reach the next hands.
    #[test]
    fn a_table_is_seated_as_given() {
        let equity = |bounty: Value| json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 2, "bounty": bounty});
        let err = Payoffs::new(&equity(Value::Null), &loose(&[1500.0, 500.0]), BLINDS, 100.0, 1000.0, None).err().unwrap();
        assert!(err.contains("table.table_stacks") && err.contains("table.seats"), "{err}");

        let hand = HandSetup::new([1500.0, 2050.0, 500.0, 1050.0].map(units).to_vec(), 10_000, 5_000, 1_000);
        let heads = vec![1.0, 2.0, 4.0, 8.0];
        for (json_bounty, bounty) in [
            (Value::Null, None),
            (json!({"type": "knockout", "amount": 5}), Some(Bounty::Knockout(5.0))),
            // In the order of table_stacks: the BB (OOP), with 8 on his head, is the last.
            (json!({"type": "progressive", "bounties": heads}), Some(Bounty::Progressive { bounties: heads.clone(), factor: 0.5 })),
        ] {
            let got = ends(&Payoffs::new(&equity(json_bounty), &seated(), BLINDS, 100.0, 1000.0, None).unwrap());
            assert_eq!(got, preflop(fgs(&[50.0, 30.0, 20.0], bounty), &hand, &TABLE, [3, 1]));
        }
        let plain = ends(&Payoffs::new(&equity(Value::Null), &seated(), BLINDS, 100.0, 1000.0, None).unwrap());
        for (table, blinds, change) in [
            (TableArgs { moving_button: Some(true), ..seated() }, BLINDS, (true, AnteType::Regular)),
            (seated(), Blinds { ante_type: Some(crate::equity::AnteKind::BbBlindFirst), ..BLINDS }, (false, AnteType::BigBlindBlindFirst)),
        ] {
            let got = ends(&Payoffs::new(&equity(Value::Null), &table, blinds, 100.0, 1000.0, None).unwrap());
            let mut hand = hand.clone();
            (hand.moving_button, hand.ante_type) = change;
            assert_eq!(got, preflop(fgs(&[50.0, 30.0, 20.0], None), &hand, &TABLE, [3, 1]));
            assert_ne!(got, plain, "{change:?} changes nothing");
        }
    }

    /// The models that value stacks alone give the same bits with the seating as without; the bounties are in the order
    /// the table is given in.
    #[test]
    fn other_models_do_not_read_the_seats() {
        let both = |equity: Value, seated_equity: Value| {
            let a = ends(&Payoffs::new(&equity, &loose(&[1500.0, 500.0]), BLINDS, 100.0, 1000.0, None).unwrap());
            let b = ends(&Payoffs::new(&seated_equity, &seated(), BLINDS, 100.0, 1000.0, None).unwrap());
            assert_eq!(a.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>(), b.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>(), "{equity}");
        };
        for equity in [
            json!({"model": "icm", "payouts": [50, 30, 20]}),
            json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 7}}),
            json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10, 5], "other_stacks": [700, 900, 2500]}),
            json!({"model": "satellite", "seats": 2, "seat_value": 100}),
        ] {
            both(equity.clone(), equity);
        }
        // OOP 8, IP 2, then the CO's 1 and the SB's 4.
        let pko = |bounties: [u32; 4]| json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": bounties}});
        both(pko([8, 2, 1, 4]), pko([1, 2, 4, 8]));
        let err = Payoffs::new(&json!({"model": "icm", "payouts": [1], "bounty": {"type": "progressive", "bounties": [1, 2, 3]}}), &seated(), BLINDS, 100.0, 1000.0, None).err().unwrap();
        assert!(err.contains("one bounty per player"), "{err}");
    }

    #[test]
    fn seatings_that_cannot_be_are_refused() {
        let new = |table: TableArgs| Payoffs::new(&json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1}), &table, BLINDS, 100.0, 1000.0, None).map(|_| ());
        assert_eq!(new(seated()), Ok(()));
        // The SB against the BB; a dead small blind: the last but one is the button, in position on everybody.
        assert_eq!(new(TableArgs { table_stacks: Some(vec![1000.0; 4]), seats: Some([2, 3]), ..seated() }), Ok(()));
        assert_eq!(new(TableArgs { table_stacks: Some(vec![1000.0; 4]), seats: Some([3, 2]), ..seated() }), Ok(()));
        for (table, says) in [
            (TableArgs { seats: None, ..seated() }, "give seats"),
            (TableArgs { table_stacks: None, ..seated() }, "give it too"),
            (TableArgs { other_stacks: vec![5.0], ..seated() }, "not both"),
            (TableArgs { seats: Some([4, 1]), ..seated() }, "no seat 4"),
            (TableArgs { seats: Some([1, 1]), ..seated() }, "both in seat 1"),
            (TableArgs { seats: Some([1, 3]), ..seated() }, "acts before"),
            (TableArgs { table_stacks: Some(vec![1000.0; 2]), seats: Some([0, 1]), ..seated() }, "acts before"),
            (TableArgs { table_stacks: Some(vec![0.0, 2000.0, 500.0, 1000.0]), ..seated() }, "empty seats"),
            (TableArgs { stacks: Some([1000.0, 1900.0]), ..seated() }, "IP has 1900"),
            (TableArgs { table_stacks: Some(vec![1500.0, 900.0, 500.0, 1000.0]), ..seated() }, "smaller than the effective stack"),
        ] {
            let err = new(table).unwrap_err();
            assert!(err.contains(says), "{says}: {err}");
        }
    }

    /// The continuation model plays on from the seats too: refused without them for three or more players, and the value of
    /// the same hand preflop with them; two players are seated as for FGS.
    #[test]
    fn the_continuation_model_is_seated_too() {
        let equity = |payouts: Value, steps: usize| json!({"model": "continuation", "payouts": payouts, "steps": steps});
        let err = Payoffs::new(&equity(json!([50, 30, 20]), 12), &loose(&[1500.0]), BLINDS, 100.0, 1000.0, None).err().unwrap();
        assert!(err.contains("continuation") && err.contains("table.table_stacks"), "{err}");
        let model = |payouts: &[f64], steps: usize| EquityModel::Continuation {
            payouts: payouts.to_vec(),
            options: theta_preflop::continuation::Options { players: 0, steps, max_active: 0 },
            table: Default::default(),
        };
        let hand = |stacks: &[f64]| HandSetup::new(stacks.iter().map(|&s| units(s)).collect(), 10_000, 5_000, 1_000);

        let two = ends(&Payoffs::new(&equity(json!([60, 40]), 40), &loose(&[]), BLINDS, 100.0, 1000.0, None).unwrap());
        assert_eq!(two, preflop(model(&[60.0, 40.0], 40), &hand(&[2050.0, 1050.0]), &[2000.0, 1000.0], [1, 0]));
        let wrong = preflop(model(&[60.0, 40.0], 40), &hand(&[1050.0, 2050.0]), &[1000.0, 2000.0], [0, 1]);
        assert!(two.iter().zip(&wrong).any(|(a, b)| (a[0] - b[0]).abs() > 0.01), "{two:?} {wrong:?}");

        // [BTN, SB, BB], the BB against the BTN.
        let table = TableArgs { table_stacks: Some(vec![2000.0, 1500.0, 1000.0]), seats: Some([2, 0]), ..seated() };
        let three = ends(&Payoffs::new(&equity(json!([50, 30, 20]), 12), &table, BLINDS, 100.0, 1000.0, None).unwrap());
        assert_eq!(three, preflop(model(&[50.0, 30.0, 20.0], 12), &hand(&[2050.0, 1500.0, 1050.0]), &[2000.0, 1500.0, 1000.0], [2, 0]));
    }

    /// A table is counted as finely as its finest amount needs, the effective stack too where no player has it. Stacks that cannot be are refused.
    #[test]
    fn every_amount_of_the_table_says_how_finely_it_is_counted() {
        let finer = |more: Value| {
            let mut v = json!({"pot": 100, "stack": 1000, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [1000, 2000], "other_stacks": [500]}});
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let amounts: Vec<f64> = table_of_call(&v).unwrap().0.into_iter().map(|a| a.1).collect();
            Grain::for_hand(&amounts, None) != Grain::ONE
        };
        assert!(!finer(json!({})));
        for more in [json!({"pot": 100.125}), json!({"stack": 999.875}), json!({"chip_unit": 0.125}), json!({"table": {"stacks": [1000.125, 2000]}}), json!({"table": {"stacks": [1000, 2000], "other_stacks": [0.125]}})] {
            assert!(finer(more.clone()), "{more}");
        }
        for bad in [-5.0, f64::NAN, f64::INFINITY] {
            let e = Payoffs::new(&json!({"model": "icm", "payouts": [50, 30, 20]}), &loose(&[bad]), BLINDS, 100.0, 1000.0, None).err().unwrap();
            assert!(e.contains("at least 0"), "{bad}: {e}");
        }
    }

    /// What the pot is worth of the whole spot is the mean of what it is worth to each of the two.
    #[test]
    fn the_pots_worth_is_the_mean_of_the_two_swings() {
        let payoffs = payoffs(json!({"model": "icm", "payouts": [50, 30, 20]}), vec![300.0]);
        let swing = |player: usize| payoffs.pot_swing(player, payoffs.start(), 60.0).unwrap().unwrap();
        assert!(swing(0) > 0.0 && ((swing(0) + swing(1)) / 2.0 - payoffs.pot_value(60.0).unwrap()).abs() < 1e-9);
    }

    /// What a file says the pot is worth, all-in too, is what those ends pay; a pot worth nothing (every place pays the same) is worth a trillionth of what is held.
    #[test]
    fn the_pot_is_worth_what_its_ends_pay() {
        let p = payoffs(json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 10}}), vec![1500.0, 500.0]);
        let end = |put_in: f64, won: [f64; 2]| p.terminal([put_in; 2], won, false, put_in > 0.0).unwrap();
        let worth = p.pot_worth(100.0).unwrap();
        assert_eq!(json!(worth.won_by), json!([end(0.0, [100.0, 0.0]), end(0.0, [0.0, 100.0])]));
        assert_eq!(json!(worth.all_in_won_by), json!([end(1000.0, [2100.0, 0.0]), end(1000.0, [0.0, 2100.0])]));
        assert_eq!(p.icm_method(), None);
        let nothing = payoffs(json!({"model": "icm", "payouts": [10, 10]}), vec![]).pot_value(100.0).unwrap();
        assert!((nothing / 1e-11 - 1.0).abs() < 1e-3, "{nothing:e}");
        let said = |payouts: serde_json::Value| payoffs(json!({"model": "icm", "payouts": payouts}), vec![]).held_if_the_pot_is_nothing(100.0);
        assert_eq!([said(json!([10, 10])), said(json!([10, 5]))], [Some(10.0), None]);
    }
}
