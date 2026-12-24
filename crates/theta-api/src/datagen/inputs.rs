//! The complete spot of a record (record v1, `inputs`): everything the solve read, so the record can be solved
//! again from its own fields alone (no generator code, no seed, no mixes.json). Per-player fields are lists in
//! action order (`order`; 2 or 3 players). Derived numbers (ICM equities, risk premiums) are never stored here.

use super::arrays;
use super::draw::{Provenance, Spot};
use super::draw_v3::SpotV3;
use super::mixes::{Kind, Mix};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const FORMAT: &str = "theta-flop-spot-v1";
/// Record v2 inputs: v1 plus `context`.
pub const FORMAT_V2: &str = "theta-flop-spot-v2";

/// `range_format` "class169": 169 class weights (u16, 1/10,000) in theta's class order (`AA`, `AKs`, ...,
/// datagen/README.md); every combo of a class has its class's weight. Allowed only for mixes that draw by class.
pub const CLASS169: &str = "class169";
/// `range_format` "combo1326": 1,326 combo weights (u16, 1/10,000) in the theta-cards-v1 combo order
/// ([`arrays`]).
pub const COMBO1326: &str = "combo1326";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub format: String,
    /// The flop as dealt, the canonical flop and the suits its c, d, h, s were dealt as.
    pub board: String,
    pub canonical_board: String,
    pub suit_perm: String,
    /// Position names in action order (first to act first).
    pub order: Vec<String>,
    /// Chips behind of each player at the flop, big blinds, in `order` (each player's own stack: under ICM one may
    /// cover the other; the solve plays for the smaller, `eff_stack_bb`).
    pub behind_bb: Vec<f64>,
    /// The pot at the flop and the dead money in it (all of it: postflop the pot is dead money), big blinds.
    pub pot_bb: f64,
    pub dead_bb: f64,
    /// The ante structure behind the pot.
    pub ante: String,
    /// The blinds behind the pot (provenance and reweighting; the solve sees pot and stacks). None when the mix
    /// draws the flop pot directly with no preflop behind it.
    pub blinds: Option<Blinds>,
    pub range_format: String,
    /// Per player in `order`: base64 little-endian u16 weights in 1/10,000 (169 or 1,326).
    pub ranges: Vec<String>,
    /// The solver's floor: every combo's weight is raised to at least this (a hand outside a range is still
    /// priced) and capped at 1.
    pub floor: f64,
    /// Per player: the 1,326 weights the solver read, after the floor (base64 little-endian f32).
    pub solver_ranges: Vec<String>,
    pub tree: Tree,
    pub solver: SolverSettings,
    pub payoff: Payoff,
    /// Cash games: the rake.
    pub rake: Option<Rake>,
    /// The draw that made the spot (None for imported data).
    pub draw: Option<DrawInfo>,
    /// Record v2 (int-v3): the tournament around the spot. Absent in v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<SpotV3>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extras: BTreeMap<String, Value>,
}

/// The bet tree: the same sizes for every player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    /// A name for the menu ("realize-f33-t75-r-jam-cap2"; imports: the source's).
    pub menu: String,
    /// Bet sizes per street in % of the pot; raises in % of the pot after the call; donk bets (out of position
    /// leading into the last aggressor) per street.
    pub flop: Vec<f64>,
    pub turn: Vec<f64>,
    pub river: Vec<f64>,
    pub raise: Vec<f64>,
    pub donk: Vec<f64>,
    /// All-in always offered; bets and raises per street at most `cap`; a size within `allin_threshold_pct` of the
    /// stack becomes all-in (0: never); chips rounded to `chip_unit` big blinds.
    pub allin: bool,
    pub cap: u32,
    pub allin_threshold_pct: f64,
    pub chip_unit: f64,
    /// Sizes per player when they differ (None: every player has the sizes above).
    pub per_player: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolverSettings {
    /// "theta-postflop" and its algorithm.
    pub name: String,
    pub algorithm: String,
    /// Stop at this exploitability (% of the pot: for chips the mean of the players' best-response gains, under ICM the larger, each
    /// in chips of its own pot-sized swing) or after
    /// `max_iterations`; a solve that stops above the target runs again with `retry_max_iterations`.
    pub target_pct: f64,
    pub max_iterations: u32,
    pub retry_max_iterations: u32,
    /// Iterations between exploitability checks.
    pub check_every: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payoff {
    /// chip, icm or fgs.
    pub kind: String,
    /// ICM: the prize per place, first place first (any unit; the solver uses shares of the sum).
    pub ladder: Option<Vec<f64>>,
    pub players_left: Option<u32>,
    /// ICM: every player's stack, big blinds: the players in the pot in `order` (their stacks behind at the flop;
    /// the pot is decided by the hand), then the others.
    pub stacks_bb: Option<Vec<f64>>,
    pub bounties: Option<Vec<f64>>,
    /// Per player in `order`: $ when losing the pot and the $ swing of the pot (in ladder shares), the solver's
    /// map of $ to chips of a pot-sized swing: chips = ($ - lose) * pot / swing. Chip spots: 0 and the pot.
    pub lose: Vec<f64>,
    pub swing: Vec<f64>,
}

/// Blinds and dead money of the hand, big blinds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blinds {
    pub sb: f64,
    pub bb: f64,
    /// The small blind is dead (no small-blind player: its chips are in the pot, nobody acts as SB).
    pub dead_sb: bool,
    pub straddle: Option<f64>,
    /// Any other dead money (missed blinds, a dead button's chips), big blinds.
    pub other_dead_bb: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rake {
    pub pct: f64,
    pub cap_bb: f64,
}

/// What the draw chose, as integers (the spot itself is the rest of the inputs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawInfo {
    pub version: String,
    /// The canonical flop's index in the draw's list, its weight and the list's total (chance weight / total).
    pub flop_index: usize,
    pub flop_weight: u64,
    pub flop_total: u64,
    pub spr_centi: u64,
    pub provenance: Provenance,
}

/// The ante of an int-v3 spot, as text.
fn ante_text(c: &SpotV3) -> String {
    let bb = c.ante_milli_bb as f64 / 1000.0;
    match c.ante_type.as_str() {
        "bb" => format!("big-blind ante {bb} bb (posted first by the big blind, from its stack); {} event", c.venue),
        "all" => format!("ante {bb} bb from every player ({} event); stacks as at the start of the hand", c.venue),
        _ => format!("no ante ({} event)", c.venue),
    }
}

/// The bets of a mix's solve settings as a [`Tree`].
pub fn tree_of(s: &theta_preflop::realize::Settings) -> Tree {
    let b = &s.bets;
    let pcts = |v: &[f64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("-");
    Tree {
        menu: format!("realize-f{}-t{}-r{}{}-cap{}", pcts(&b.flop), pcts(&b.turn), pcts(&b.river), if b.allin { "-jam" } else { "" }, b.cap),
        flop: b.flop.clone(),
        turn: b.turn.clone(),
        river: b.river.clone(),
        raise: b.raise.clone(),
        donk: b.donk.clone(),
        allin: b.allin,
        cap: b.cap as u32,
        allin_threshold_pct: 0.0,
        chip_unit: 0.01,
        per_player: None,
    }
}

/// 1,326 solver weights from stored weights: class169 expands each class to its combos; then the floor.
pub fn floored(format: &str, w: &[u16], floor: f64) -> Result<Vec<f32>, String> {
    let t = theta_preflop::hands::combos();
    let per_combo: Vec<u16> = match (format, w.len()) {
        (CLASS169, 169) => (0..1326).map(|i| w[t.class[i] as usize]).collect(),
        (COMBO1326, 1326) => w.to_vec(),
        _ => return Err(format!("range_format {format:?} with {} weights", w.len())),
    };
    if per_combo.iter().any(|&x| x > 10_000) {
        return Err("a range weight above 10,000".into());
    }
    Ok(per_combo.iter().map(|&x| ((x as f64 / 10_000.0).max(floor)).min(1.0) as f32).collect())
}

impl Inputs {
    /// The complete spot of a drawn spot under a mix.
    pub fn new(mix: &Mix, spot: &Spot) -> Result<Inputs, String> {
        let settings = mix.solve.as_ref().ok_or("the mix is not solved by theta")?;
        let icm = spot.flop_icm();
        let worth = icm.as_ref().map(|t| t.worth(spot.pot_bb as f64)).transpose()?;
        if (mix.kind == Kind::HuIcm) != icm.is_some() {
            return Err("the spot's tournament does not match the mix".into());
        }
        let pot = spot.pot_bb as f64;
        // Each player's own chips behind: a tournament's two stacks (one covers the other), else the effective
        // stack for both; one division of the drawn hundredths, so the solver's effective stack is the smaller
        // tournament stack to the bit.
        let behind_bb = match &spot.tour {
            Some(t) => t.behind_centi.iter().map(|&c| c as f64 / 100.0).collect(),
            None => vec![(spot.spr_centi * spot.pot_bb) as f64 / 100.0; 2],
        };
        let payoff = match (&icm, &worth, &spot.tour) {
            (Some(t), Some(w), Some(tour)) => {
                let mut stacks = vec![t.behind[0], t.behind[1]];
                stacks.extend(&t.others);
                Payoff {
                    kind: "icm".into(),
                    ladder: Some(tour.payout_weights.iter().map(|&w| w as f64).collect()),
                    players_left: Some(spot.v3.as_ref().map_or(stacks.len() as u64, |c| c.players_left) as u32),
                    stacks_bb: Some(stacks),
                    bounties: None,
                    lose: w.map(|w| w.base + w.lose).to_vec(),
                    swing: w.map(|w| w.swing).to_vec(),
                }
            }
            _ => Payoff { kind: "chip".into(), ladder: None, players_left: None, stacks_bb: None, bounties: None, lose: vec![0.0; 2], swing: vec![pot; 2] },
        };
        let floor = settings.floor;
        let solver_ranges = spot.ranges.iter().map(|w| floored(&spot.range_format, w, floor).map(|f| arrays::f32s(&f))).collect::<Result<Vec<_>, _>>()?;
        Ok(Inputs {
            format: if spot.v3.is_some() { FORMAT_V2 } else { FORMAT }.into(),
            board: spot.board.clone(),
            canonical_board: spot.canonical.clone(),
            suit_perm: spot.suit_perm.clone(),
            order: vec!["oop".into(), "ip".into()],
            behind_bb,
            pot_bb: pot,
            dead_bb: pot,
            ante: match &spot.v3 {
                Some(c) => ante_text(c),
                None => mix.tags.ante.clone(),
            },
            blinds: None,
            range_format: spot.range_format.clone(),
            ranges: spot.ranges.iter().map(|w| arrays::u16s(w)).collect(),
            floor,
            solver_ranges,
            tree: tree_of(settings),
            solver: SolverSettings {
                name: "theta-postflop".into(),
                algorithm: "DCFR (theta-postflop Game::iterate), suit-isomorphic; CPU 16-bit storage, GPU f32".into(),
                target_pct: settings.target_pct,
                max_iterations: settings.max_iterations,
                retry_max_iterations: mix.retry_max_iterations,
                check_every: 20,
            },
            payoff,
            rake: None,
            draw: Some(DrawInfo {
                version: mix.draw.as_ref().map(|d| d.version().to_string()).unwrap_or_default(),
                flop_index: spot.flop_index,
                flop_weight: spot.flop_weight,
                flop_total: spot.flop_total,
                spr_centi: spot.spr_centi,
                provenance: spot.provenance.clone(),
            }),
            context: spot.v3.clone(),
            extras: BTreeMap::new(),
        })
    }

    pub fn players(&self) -> usize {
        self.order.len()
    }

    /// The solver's weights per player (decoded `solver_ranges`).
    pub fn solver_weights(&self) -> Result<Vec<Vec<f32>>, String> {
        self.solver_ranges.iter().map(|s| arrays::to_f32s(s).and_then(|v| if v.len() == 1326 { Ok(v) } else { Err("solver_ranges: 1,326 weights".into()) })).collect()
    }

    /// The tournament for the solver (None for chips).
    pub fn flop_icm(&self) -> Result<Option<theta_postflop::realize::FlopIcm>, String> {
        let p = &self.payoff;
        match p.kind.as_str() {
            "chip" => Ok(None),
            "icm" => {
                let stacks = p.stacks_bb.as_ref().ok_or("icm without stacks_bb")?;
                let ladder = p.ladder.as_ref().ok_or("icm without a ladder")?;
                if stacks.len() < 2 {
                    return Err("icm: at least two stacks".into());
                }
                if p.players_left != Some(stacks.len() as u32) {
                    return Err("icm: players_left must count stacks_bb".into());
                }
                let sum: f64 = ladder.iter().sum();
                Ok(Some(theta_postflop::realize::FlopIcm { behind: [stacks[0], stacks[1]], others: stacks[2..].to_vec(), payouts: ladder.iter().map(|x| x / sum).collect() }))
            }
            other => Err(format!("payoff {other:?}: this solver takes chip or icm")),
        }
    }

    /// Whether these are the inputs `drawn` again: everything equal, except that `payoff.lose` and `payoff.swing`, which are
    /// worked out from the stacks and the ladder, may differ in their last digits. Above 10 players left they come from
    /// DE-ICM's exponentials, whose last bit is the machine's own maths library's: a record made on a Mac is checked on Linux.
    pub fn same_spot(&self, drawn: &Inputs) -> bool {
        let near = |a: &[f64], b: &[f64], close: fn(f64, f64) -> bool| a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| x == y || close(x, y));
        let (a, b) = (&self.payoff, &drawn.payoff);
        if !near(&a.lose, &b.lose, |x, y| (x - y).abs() <= 1e-9) || !near(&a.swing, &b.swing, |x, y| (x - y).abs() <= 1e-6 * y.abs()) {
            return false;
        }
        let mut mine = self.clone();
        mine.payoff.lose.clone_from(&b.lose);
        mine.payoff.swing.clone_from(&b.swing);
        mine == *drawn
    }

    /// The shape of every per-player list and the formats.
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT && self.format != FORMAT_V2 {
            return Err(format!("inputs format {:?}", self.format));
        }
        if (self.format == FORMAT_V2) != self.context.is_some() {
            return Err("inputs format v2 and `context` go together (v1 has none)".into());
        }
        if let Some(c) = &self.context {
            c.check(c.table_centi.len())?;
            if self.payoff.kind != "chip" {
                // Every player left has a stack: the table's first (the context's table_centi), then the other tables'.
                let s = self.payoff.stacks_bb.as_deref().unwrap_or(&[]);
                if s.len() as u64 != c.players_left || self.payoff.players_left.map(u64::from) != Some(c.players_left) {
                    return Err(format!("payoff.stacks_bb has {} stacks, the context {} players left", s.len(), c.players_left));
                }
                if s.iter().zip(&c.table_centi).any(|(a, b)| (a * 100.0).round() as u64 != *b) {
                    return Err("payoff.stacks_bb must start with context.table_centi (hundredths)".into());
                }
                if s.iter().any(|x| !(x.is_finite() && *x > 0.0)) {
                    return Err("payoff.stacks_bb must be positive".into());
                }
            }
            if (c.icm_model == "chip-ev") != (self.payoff.kind == "chip") {
                return Err("context.icm_model chip-ev goes with a chip payoff only".into());
            }
        }
        let n = self.order.len();
        if !(2..=3).contains(&n) || self.behind_bb.len() != n || self.ranges.len() != n || self.solver_ranges.len() != n || self.payoff.lose.len() != n || self.payoff.swing.len() != n {
            return Err("every per-player list must have one entry per player in `order` (2 or 3)".into());
        }
        if self.range_format != CLASS169 && self.range_format != COMBO1326 {
            return Err(format!("range_format {:?}: {CLASS169} or {COMBO1326}", self.range_format));
        }
        Ok(())
    }

    /// The effective stack: the smallest chips behind of the players (what the flop solver plays for).
    pub fn eff_stack_bb(&self) -> f64 {
        self.behind_bb.iter().cloned().fold(f64::INFINITY, f64::min)
    }

    /// Whether the flop solver of this build can solve it (two players, no rake or bounties; under chips equal
    /// stacks, under ICM the stacks are the tournament's own).
    pub fn solvable(&self) -> Result<(), String> {
        self.check()?;
        if self.players() != 2 {
            return Err("this build solves flops with 2 players to the flop only".into());
        }
        if self.rake.is_some() || self.payoff.bounties.is_some() {
            return Err("rake and bounties are not solved by this build yet".into());
        }
        if self.payoff.kind == "chip" && self.behind_bb[0] != self.behind_bb[1] {
            return Err("unequal chips behind in a chip game: the flop solver takes one effective stack".into());
        }
        if let Some(st) = &self.payoff.stacks_bb {
            if st.len() < 2 || st[..2] != self.behind_bb[..] {
                return Err("payoff.stacks_bb must start with the players' chips behind (behind_bb)".into());
            }
        }
        Ok(())
    }
}
