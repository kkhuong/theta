//! The equity model of a postflop spot: how final stacks are paid. Exactly `nash`'s `equity`
//! argument (`chip_ev` with rake, `icm`, `mtt_icm`, `fgs`, each with `bounty`: knockout or
//! progressive), valued by theta-preflop's own `Valuation` (no payout maths here), so an agent uses
//! one vocabulary preflop and postflop.
//!
//! The table: OOP and IP (the two players in the pot) and `other_stacks`, the players not in
//! the hand, whose stacks stay as they are. Seat order for the valuation (and for `bounties` of a
//! progressive knockout) is [OOP, IP, others...]. Each player starts the hand with their chips
//! behind plus half the pot (the assumption: the pot came from the two players equally; only
//! FGS and bounties can tell the difference).
//!
//! A terminal of the postflop tree ends with final stacks `behind[p] - put_in[p] + won[p]`
//! (`put_in`: chips put in after the start of the spot; `won`: the share of the final pot). A
//! player left with nothing busted, by the other one. [`Payoffs::terminal`] gives each of the
//! two players' $ value for that, cached per end state (FGS is expensive), and
//! [`Payoffs::outcome_values`] answers the engine's per-terminal question
//! (`Game::set_terminal_values`): the game becomes general-sum.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use theta_preflop::betting::{EndState, HandSetup};
use theta_preflop::nash::{EquityModel, Valuation};

/// The table around the spot, for the equity models (`postflop_solve`'s `table`).
#[derive(serde::Deserialize, serde::Serialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct TableArgs {
    /// Chips behind of OOP and IP when the spot starts (default: the effective stack each).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stacks: Option<[f64; 2]>,
    /// Stacks of the other players at the table (not in the hand).
    #[serde(default)]
    pub other_stacks: Vec<f64>,
    /// Blinds and ante of the next hands (FGS); default a tenth of the pot and half that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub big_blind: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_blind: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ante: Option<f64>,
}

pub fn table_schema() -> Value {
    json!({"type": "object", "additionalProperties": false,
        "description": "The table, for equity models other than chip_ev. Seat order [OOP, IP, others...] (also for a progressive bounty's bounties). Each of OOP and IP starts the hand with its chips behind plus half the pot.",
        "properties": {
            "stacks": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "Chips behind of OOP and IP at the start of the spot (default: stack each)."},
            "other_stacks": {"type": "array", "items": {"type": "number"}, "description": "Stacks of the players not in the hand; they keep them."},
            "big_blind": {"type": "number", "description": "Blinds of the next hands (FGS; default a tenth of the pot)."},
            "small_blind": {"type": "number"},
            "ante": {"type": "number"},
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

/// The amounts of chips that the table is counted in, by name.
fn amounts_of(equity: &crate::equity::EquityArgs, table: &TableArgs, behind: [f64; 2], pot: f64, chip_unit: Option<f64>) -> Vec<(String, f64)> {
    let mut out = equity.amounts();
    let given = [
        ("pot", Some(pot)),
        ("stacks", Some(behind[0])),
        ("stacks", Some(behind[1])),
        ("chip_unit", chip_unit),
        ("big_blind", table.big_blind),
        ("small_blind", table.small_blind),
        ("ante", table.ante),
    ];
    out.extend(given.into_iter().filter_map(|(name, x)| Some((name.to_string(), x?))));
    out.extend(table.other_stacks.iter().map(|&s| ("other_stacks".to_string(), s)));
    out
}

/// Whether hundredths of a chip cannot hold the table of a 2-way postflop call with an equity model: until 2026-12-24 its
/// ends were valued with the nearest ones. The solve cache's key says so. Chip EV counts in doubles and has no such table.
pub fn finer_than_hundredths(args: &Value) -> bool {
    let number = |k: &str| args[k].as_f64();
    let Ok(equity) = crate::parse::<crate::equity::EquityArgs>(&args["equity"]) else { return false };
    if matches!(equity, crate::equity::EquityArgs::ChipEv { .. }) {
        return false;
    }
    let table = crate::parse::<TableArgs>(&args["table"]).unwrap_or_default();
    let (Some(pot), Some(stack)) = (number("pot"), number("stack")) else { return false };
    let behind = table.stacks.unwrap_or([stack, stack]);
    amounts_of(&equity, &table, behind, pot, number("chip_unit"))
        .iter()
        .any(|(_, x)| x.is_finite() && theta_preflop::grain::Grain::ONE.rounded(*x).is_some())
}

pub struct Payoffs {
    valuation: Valuation,
    setup: HandSetup,
    behind: [i64; 2],
    others: Vec<i64>,
    /// Amounts of the table that no count of the chips holds.
    pub warnings: Vec<String>,
    cache: Mutex<HashMap<EndState, [f64; 2]>>,
}

impl Payoffs {
    /// `equity` as nash takes it, the table, the pot, the effective stack and the chip unit of the bets of the spot. The
    /// table is counted as finely as these amounts need ([`theta_preflop::grain`]).
    pub fn new(equity: &Value, table: &TableArgs, pot: f64, stack: f64, chip_unit: Option<f64>) -> Result<Payoffs, String> {
        let args: crate::equity::EquityArgs = crate::parse(equity).map_err(|e| format!("equity: {e}"))?;
        let behind = table.stacks.unwrap_or([stack, stack]);
        if behind.iter().chain(&table.other_stacks).any(|s| !(s.is_finite() && *s >= 0.0)) {
            return Err("table: stacks must be at least 0".into());
        }
        if behind[0].min(behind[1]) + 1e-9 < stack {
            return Err(format!("table.stacks {behind:?} are smaller than the effective stack {stack}"));
        }
        let amounts = amounts_of(&args, table, behind, pot, chip_unit);
        let grain = crate::equity::grain_of(&amounts, theta_preflop::compat::mode());
        if let Some((name, x)) = amounts.iter().find(|a| a.1 > 0.0 && grain.units(a.1) == 0) {
            return Err(format!("{name}: {x} is less than {} of a chip, the smallest amount this table can hold", grain.smallest()));
        }
        let model: EquityModel = args.into_model(grain)?;
        let units = |chips: f64| grain.units(chips);
        let mut start = vec![units(behind[0] + pot / 2.0), units(behind[1] + pot / 2.0)];
        start.extend(table.other_stacks.iter().map(|&s| units(s)));
        let bb = table.big_blind.unwrap_or(pot / 10.0).max(0.01);
        let setup = HandSetup::new(start, units(bb), units(table.small_blind.unwrap_or(bb / 2.0)), units(table.ante.unwrap_or(0.0))).with_compat(theta_preflop::compat::mode()).with_grain(grain);
        let valuation = Valuation::new(model, &setup)?;
        Ok(Payoffs {
            valuation,
            setup,
            behind: [units(behind[0]), units(behind[1])],
            warnings: crate::equity::rounding_warnings(&amounts, grain).iter().filter_map(|w| w["message"].as_str().map(str::to_string)).collect(),
            others: table.other_stacks.iter().map(|&s| units(s)).collect(),
            cache: Mutex::default(),
        })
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
        let fin = [units(fin[0]).max(0), units(fin[1]).max(0)];
        let mut stacks = vec![fin[0], fin[1]];
        stacks.extend(&self.others);
        let mut busted_by = vec![None; stacks.len()];
        for p in 0..2 {
            if fin[p] <= 0 {
                busted_by[p] = Some(vec![1 - p]);
            }
        }
        let end = EndState { stacks, split, busted_by, contestants: if showdown { 2 } else { 1 } };
        if let Some(v) = self.cache.lock().unwrap().get(&end) {
            return Ok(*v);
        }
        let v = self.valuation.end(&self.setup, &end)?;
        let out = [v[0], v[1]];
        self.cache.lock().unwrap().insert(end, out);
        Ok(out)
    }

    /// What the pot is worth in the model's units: half of each player's value of winning it over
    /// losing it, with no more chips put in.
    pub fn pot_value(&self, pot: f64) -> Result<f64, String> {
        let b = self.start();
        let oop_wins = self.final_stacks([b[0] + pot, b[1]], false, false)?;
        let ip_wins = self.final_stacks([b[0], b[1] + pot], false, false)?;
        Ok((((oop_wins[0] - ip_wins[0]) + (ip_wins[1] - oop_wins[1])) / 2.0).abs().max(1e-9))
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
    pub fn units_parts(&self, pot: f64) -> Option<Result<(f64, f64), String>> {
        let (payouts, elsewhere): (&[f64], &[f64]) = match &self.valuation.model {
            EquityModel::Icm { payouts, .. } | EquityModel::Fgs { payouts, .. } | EquityModel::Continuation { payouts, .. } => (payouts, &[]),
            EquityModel::MttIcm { payouts, other_stacks, .. } => (payouts, other_stacks),
            EquityModel::ChipEv { .. } | EquityModel::Milestone { .. } => return None,
        };
        let table: i64 = self.behind.iter().chain(&self.others).sum();
        let grain = self.setup.grain;
        let chips = grain.chips(table) + elsewhere.iter().map(|&s| grain.outer(s)).sum::<f64>() + pot;
        let players = 2 + self.others.len() + elsewhere.len();
        Some(theta_preflop::evunits::prizes_left(payouts, players).map(|prizes| (chips, prizes)))
    }

    /// The stacks behind of OOP and IP at the start of the spot (chips).
    pub fn start(&self) -> [f64; 2] {
        [self.setup.grain.chips(self.behind[0]), self.setup.grain.chips(self.behind[1])]
    }

    /// The two players' values when they put in `put_in` chips after the start of the spot and
    /// take `won` of the final pot (`split`: a tie at showdown; `showdown`: nobody folded).
    #[cfg(test)]
    pub fn terminal(&self, put_in: [f64; 2], won: [f64; 2], split: bool, showdown: bool) -> Result<[f64; 2], String> {
        let units = |chips: f64| self.setup.grain.units(chips);
        let fin = [self.behind[0] - units(put_in[0]) + units(won[0]), self.behind[1] - units(put_in[1]) + units(won[1])];
        let mut stacks = vec![fin[0], fin[1]];
        stacks.extend(&self.others);
        let mut busted_by = vec![None; stacks.len()];
        for p in 0..2 {
            if fin[p] <= 0 {
                busted_by[p] = Some(vec![1 - p]);
            }
        }
        let end = EndState { stacks, split, busted_by, contestants: if showdown { 2 } else { 1 } };
        if let Some(v) = self.cache.lock().unwrap().get(&end) {
            return Ok(*v);
        }
        let v = self.valuation.end(&self.setup, &end)?;
        let out = [v[0], v[1]];
        self.cache.lock().unwrap().insert(end, out);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payoffs(equity: Value, other: Vec<f64>) -> Payoffs {
        let table = TableArgs { stacks: Some([1000.0, 2000.0]), other_stacks: other, ..Default::default() };
        Payoffs::new(&equity, &table, 100.0, 1000.0, None).unwrap()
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
        assert!(Payoffs::new(&json!({"model": "icm", "payouts": [1], "bounty": {"type": "progressive", "bounties": [1]}}), &table, 100.0, 1000.0, None).is_err());
    }
}
