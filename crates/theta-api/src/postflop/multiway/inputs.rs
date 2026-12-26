//! What a spot of three or more players is built from, everything filled in: [`Inputs`] (two players: `theta_study::spots::resolved`, whose hands, table,
//! rake and folded players these are). `super::parse` fills it in from a call, a file holds it, and [`Inputs::build`] builds from it alone and asks no
//! default: a file is the game that was solved, whatever the program fills in by then.
//!
//! Lists by player are in the order the players act, for any number of them: how many this Theta solves is [`SOLVES`]'s to say.

use super::amounts::grain_and_parts;
use super::{Parsed, PreflopValue};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use theta_postflop::cards::{card_str, parse_board};
use theta_postflop::multiway::payoff::{PayoffModel, RakeRule};
use theta_postflop::multiway::tree::{Caps as TreeCaps, EndKey, StreetMenu, TreeConfig};
use theta_postflop::range::Range;
use theta_preflop::betting::HandSetup;
use theta_preflop::nash::{EquityModel, Valuation};
use theta_study::spots::blinds::Blinds;
use theta_study::spots::resolved::{self, named, Folds, Hand, Hands, Rake, Table};

/// The players this Theta solves a pot of (the engine's own limit; a file may have more).
pub const SOLVES: std::ops::RangeInclusive<usize> = 2..=4;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    /// `resolved::VERSION`: of this list, whatever it lies in.
    version: u32,
    /// "fixed", or "hrc" (HRC's own bugs reproduced).
    rules: String,
    /// Chips, as a two-player list's: what a chip is worth.
    small_blind: f64,
    big_blind: f64,
    /// As a two-player list's: else the program filled them in.
    blinds_given: bool,
    #[serde(deserialize_with = "named")]
    ante: Option<f64>,
    #[serde(deserialize_with = "named")]
    ante_type: Option<String>,
    tree: Tree,
    /// By player.
    hands: Vec<Hands>,
    #[serde(deserialize_with = "named")]
    rake: Option<Rake>,
    /// Null: chip EV.
    #[serde(deserialize_with = "named")]
    payoffs: Option<Table>,
    #[serde(deserialize_with = "named")]
    pub bunching: Option<Folds>,
}

/// Chips, sizes in % of the pot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Tree {
    board: String,
    pot: f64,
    /// By player: chips behind.
    stacks: Vec<f64>,
    /// By player, then flop, turn, river.
    bets: Vec<[Menu; 3]>,
    bets_and_raises_per_street: u32,
    allin_threshold: f64,
    chip_unit: f64,
    caps: Caps,
    /// By player: can only fold at the first decision.
    sits_out: Vec<bool>,
    /// Parts of a chip that are counted: 100, 10,000 or 1,000,000; under chip EV also a multiple of them (300 where bets go in steps of 1/3).
    parts_of_a_chip: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Menu {
    bet: Vec<f64>,
    raise: Vec<f64>,
    allin: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Caps {
    #[serde(deserialize_with = "named")]
    max_bet: Option<f64>,
    #[serde(deserialize_with = "named")]
    max_bet_total: Option<f64>,
    #[serde(deserialize_with = "named")]
    max_raises: Option<u32>,
    #[serde(deserialize_with = "named")]
    bet_increment: Option<f64>,
    #[serde(deserialize_with = "named")]
    min_bet: Option<f64>,
}

/// A rake without a cap, in the engine's units.
const NO_CAP: i64 = i64::MAX / 4;

/// A call as `super::parse` read it: what [`Inputs::of`] writes down.
pub(super) struct Read {
    pub cfg: TreeConfig,
    pub ranges: Vec<Vec<f32>>,
    pub setup: HandSetup,
    pub model: EquityModel,
    pub seats: Vec<usize>,
    pub behind: Vec<i64>,
    pub blinds: Blinds,
    pub rake: Option<RakeRule>,
    pub folds: Option<Folds>,
}

impl Inputs {
    pub(super) fn of(r: Read) -> Result<Inputs, String> {
        let count = r.cfg.chip as f64;
        let chips = |u: i64| u as f64 / count;
        // (Taken apart by name: a setting added to the tree does not compile until it is saved.)
        let TreeConfig { board, pot, stacks, menus, cap, allin_threshold, caps, round_to, sit_out, chip, iso_swaps: _ } = r.cfg;
        let TreeCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = caps;
        let menu = |m: &StreetMenu| {
            let StreetMenu { bet, raise, allin } = m.clone();
            Menu { bet, raise, allin }
        };
        Ok(Inputs {
            version: resolved::VERSION,
            rules: if r.setup.compat.is_hrc() { "hrc" } else { "fixed" }.into(),
            small_blind: r.blinds.small,
            big_blind: r.blinds.big,
            blinds_given: r.blinds.named,
            ante: r.blinds.ante,
            ante_type: r.blinds.kind_of_a_list(),
            tree: Tree {
                board: board.iter().map(|&c| card_str(c)).collect(),
                pot: chips(pot),
                stacks: stacks.iter().map(|&s| chips(s)).collect(),
                bets: menus.iter().map(|p| [0, 1, 2].map(|s| menu(&p[s]))).collect(),
                bets_and_raises_per_street: cap,
                allin_threshold,
                chip_unit: chips(round_to),
                caps: Caps { max_bet: max_bet.map(chips), max_bet_total: max_bet_total.map(chips), max_raises, bet_increment: bet_increment.map(chips), min_bet: min_bet.map(chips) },
                sits_out: sit_out,
                parts_of_a_chip: chip,
            },
            hands: r.ranges.iter().map(|w| resolved::hands_of(&Range(w.clone()))).collect(),
            // (Every pot is raked, one won by a fold too: docs/reference/multiway.md.)
            rake: r.rake.map(|k| Rake { fraction: k.fraction, cap: (k.cap < NO_CAP).then(|| chips(k.cap)), on_folds: true }),
            payoffs: match &r.model {
                EquityModel::ChipEv { .. } => None,
                m => Some(resolved::table_from(&r.setup, m, &r.behind, &r.seats)?),
            },
            bunching: r.folds,
        })
    }

    pub fn parse(v: &Value) -> Result<Inputs, String> {
        resolved::read(v)
    }

    /// By player: 1326 weights.
    pub fn ranges(&self) -> Result<Vec<Vec<f32>>, String> {
        self.hands.iter().map(|h| Ok(resolved::range_of(h)?.0)).collect()
    }

    pub fn blinds(&self) -> Result<Blinds, String> {
        Blinds::of_a_list(self.small_blind, self.big_blind, self.blinds_given, self.ante, &self.ante_type)
    }

    pub fn rules(&self) -> &str {
        &self.rules
    }

    /// The game. `depth_ruled`: for the words of the tournament alone (whether the call named FGS's depth).
    pub(super) fn build(self, isomorphism: bool, depth_ruled: bool) -> Result<Parsed, String> {
        let t = &self.tree;
        let n = t.stacks.len();
        if !SOLVES.contains(&n) {
            return Err(theta_runtime::fault::said::file_version(Some(true)).text(format!("this Theta does not solve {n} players: pots of {} to {} can be solved and opened. The file is whole; a newer Theta may open it", SOLVES.start(), SOLVES.end())));
        }
        if [t.bets.len(), t.sits_out.len(), self.hands.len()] != [n; 3] {
            return Err(format!("{n} stacks, {} menus of bets, {} players' hands: one of each per player", t.bets.len(), self.hands.len()));
        }
        let count = t.parts_of_a_chip;
        let (grain, parts) = grain_and_parts(count).filter(|(_, parts)| *parts == 1 || self.payoffs.is_none()).ok_or("parts_of_a_chip: 100, 10000 or 1000000")?;
        let amount = |x: f64| if x.is_finite() && x >= 0.0 { Ok(if parts == 1 { grain.units(x) } else { (x * count as f64).round() as i64 }) } else { Err(format!("an amount of {x} chips")) };
        let limits = [t.caps.max_bet, t.caps.max_bet_total, t.caps.bet_increment, t.caps.min_bet];
        resolved::countable(t.stacks.iter().copied().chain([t.pot, t.chip_unit]).chain(limits.into_iter().flatten()), grain)?;
        // (Who folded counts by each hand's weight alone with three and more.)
        if let Some(f) = self.bunching.as_ref().filter(|f| f.method() != "marginal") {
            return Err(theta_runtime::fault::said::file_version(Some(true)).text(format!("bunching: this Theta solves three and more players by the marginal method, not by {}", f.method())));
        }
        let some = |x: Option<f64>| x.map(amount).transpose();
        let sizes = |l: &[f64]| l.iter().all(|x| *x > 0.0 && x.is_finite());
        if t.bets.iter().flatten().any(|m| !sizes(&m.bet) || !sizes(&m.raise)) {
            return Err("bets and raises: % of the pot, above 0".into());
        }
        if !(t.allin_threshold >= 0.0 && t.allin_threshold.is_finite()) {
            return Err(format!("allin_threshold {}: 0 or more", t.allin_threshold));
        }
        let rules = resolved::rules_of(&self.rules)?;
        let menu = |m: &Menu| StreetMenu { bet: m.bet.clone(), raise: m.raise.clone(), allin: m.allin };
        let cfg = TreeConfig {
            board: parse_board(&t.board)?,
            pot: amount(t.pot)?,
            stacks: t.stacks.iter().map(|&s| amount(s)).collect::<Result<_, _>>()?,
            menus: t.bets.iter().map(|p| [0, 1, 2].map(|s| menu(&p[s]))).collect(),
            cap: t.bets_and_raises_per_street,
            allin_threshold: t.allin_threshold,
            caps: TreeCaps { max_bet: some(t.caps.max_bet)?, max_bet_total: some(t.caps.max_bet_total)?, max_raises: t.caps.max_raises, bet_increment: some(t.caps.bet_increment)?, min_bet: some(t.caps.min_bet)? },
            round_to: amount(t.chip_unit)?.max(1),
            chip: t.parts_of_a_chip,
            sit_out: t.sits_out.clone(),
            iso_swaps: [isomorphism; 6],
        };
        let ranges = self.ranges()?;
        let rake = match &self.rake {
            Some(r) if !(0.0..=1.0).contains(&r.fraction) || r.cap.is_some_and(|c| !(c >= 0.0)) => {
                return Err(theta_runtime::fault::said::rake().text("rake needs a fraction between 0 and 1 and a cap of at least 0"));
            }
            Some(r) if !r.on_folds => return Err("rake: pots won by a fold are raked in this Theta (on_folds)".into()),
            Some(r) => Some(RakeRule { fraction: r.fraction, cap: some(r.cap)?.unwrap_or(NO_CAP) }),
            None => None,
        };
        let blinds = self.blinds()?;
        let hand = match &self.payoffs {
            Some(t) => resolved::hand_of(t, blinds, rules)?,
            // Chips: the table is the pot's players, and its values need no blinds.
            None => Hand {
                setup: HandSetup::new(cfg.stacks.iter().map(|s| s + 1).collect(), grain.units(1.0), 0, 0).with_compat(rules).with_grain(grain),
                model: EquityModel::ChipEv { rake: None },
                behind: cfg.stacks.clone(),
                seats: (0..n).collect(),
            },
        };
        if hand.seats.len() != n || hand.setup.grain != grain || (0..n).any(|p| hand.behind[hand.seats[p]] != cfg.stacks[p]) {
            return Err("the table of the payoffs has other players or stacks than the pot".into());
        }
        let Hand { setup, model, behind, seats } = hand;
        let chip_ev = matches!(model, EquityModel::ChipEv { .. });
        let valuation = Valuation::new(model, &setup)?;
        let payoffs = theta_preflop::named::payoff(&setup, &valuation.model);
        let put_in: i64 = seats.iter().map(|&s| setup.stacks[s] - behind[s]).sum();
        let dead = (cfg.pot - if chip_ev { 0 } else { put_in }).max(0) as f64 / count as f64;
        let mut tournament = theta_preflop::named::tournament(&setup, &valuation.model, dead, depth_ruled, &Value::Null);
        theta_preflop::named::blinds(&mut tournament, &valuation.model, [blinds.small, blinds.big], blinds.named, blinds.ante);
        let pot = cfg.pot;
        // Every model's payoffs are net of a baseline taken off in f64; the engine adds it back to the EVs it reports.
        let payoff = PayoffModel::new(Arc::new(PreflopValue { setup, valuation, parts }), seats, behind, pot, rake, count)?;
        Ok(Parsed { cfg, ranges, names: (0..n).map(|i| format!("P{i}")).collect(), payoff, chip_ev, warnings: vec![], payoffs, tournament, inputs: self })
    }
}

/// What everybody has when a player takes the pot at a showdown with no more chips put in, and with everybody all-in, rake taken: by the player who wins (the
/// others tie for what he cannot win), then by player. Null: chip EV.
pub(super) fn pot_worth(p: &Parsed) -> Result<Value, String> {
    if p.chip_ev {
        return Ok(Value::Null);
    }
    let n = p.cfg.stacks.len();
    let won_by = |invested: Vec<i64>| {
        let key = EndKey { invested, folded: vec![false; n] };
        (0..n)
        .map(|w| {
            let strength: Vec<Option<u32>> = (0..n).map(|q| Some(u32::from(q == w))).collect();
            let values = p.payoff.value.value(&p.payoff.end_state(&key, &strength).0)?;
            Ok(p.payoff.seat.iter().map(|&s| values[s]).collect::<Vec<f64>>())
        })
        .collect::<Result<Vec<_>, String>>()
    };
    Ok(json!({"won_by": won_by(vec![0; n])?, "all_in_won_by": won_by(p.cfg.stacks.clone())?}))
}

/// What the pot is worth to a player at most: having it or not, in what the payoffs pay.
pub(super) fn swing(p: &Parsed) -> Result<f64, String> {
    let (now, n) = (pot_worth(p)?, p.cfg.stacks.len());
    let of = |w: usize, q: usize| now["won_by"][w][q].as_f64().unwrap_or(0.0);
    let pot = p.cfg.pot as f64 / p.cfg.chip as f64;
    Ok(if now.is_null() { pot } else { (0..n).map(|q| of(q, q) - of((q + 1) % n, q)).fold(0.0, f64::max) }.max(f64::MIN_POSITIVE))
}

/// As the two-player file's: what a file says the pot is worth against what this program pays.
pub(super) fn paid_otherwise(said: &Value, p: &Parsed) -> Result<Option<String>, String> {
    let now = pot_worth(p)?;
    if now.is_null() {
        return Ok(None);
    }
    let n = p.cfg.stacks.len();
    let of = |v: &Value, w: usize, q: usize, end: &str| v[end][w][q].as_f64().ok_or("the file does not say what the pot is worth (pot_worth)");
    for (q, end) in (0..n).flat_map(|q| ["won_by", "all_in_won_by"].map(|e| (q, e))) {
        let swing = (of(&now, q, q, end)? - of(&now, (q + 1) % n, q, end)?).abs();
        for w in 0..n {
            let (here, there) = (of(&now, w, q, end)?, of(said, w, q, end)?);
            if (here - there).abs() > 1e-6 * swing.max(1e-3 * here.abs()) {
                return Ok(Some(format!(
                    "this Theta pays the ends otherwise than the one that solved the file: with the pot won{} by player {} player {} has {there:.4} there and {here:.4} here. All EVs and gains shown are measured by this Theta's; the strategies are the ones that fitted the old values: solve on, or solve the spot again",
                    if end == "won_by" { "" } else { " all-in" }, w + 1, q + 1
                )));
            }
        }
    }
    Ok(None)
}
