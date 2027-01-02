//! A drawn spot: what every draw hands over before a recipe's solve settings go in. It is said in the words of a call by
//! [`super::call`]; what a record keeps of it is the list that came of that call ([`super::form`]).

use theta_runtime::err;
use theta_runtime::error::Error;
use super::draw::Spot;
use super::draw_v3::SpotV3;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `range_format` "class169": 169 class weights (u16, 1/10,000) in theta's class order (`AA`, `AKs`, ...,
/// datagen/README.md); every combo of a class has its class's weight. Mixes that draw by class.
pub const CLASS169: &str = "class169";
/// `range_format` "combo1326": 1,326 combo weights (u16, 1/10,000) in the theta-cards-v1 combo order ([`arrays`]).
pub const COMBO1326: &str = "combo1326";

/// The payoffs a spot may have: chips; ICM of the players left (satellites and satellites with cash are ladders like any other);
/// and the valuations that are named in full in `payoff.model`: FGS, bounties, a satellite's stack target, ICM with the next hands.
pub const PAYOFFS: [&str; 6] = ["chip", "icm", "fgs", "bounty", "milestone", "continuation"];

/// The most players a table can have.
pub const MAX_PLAYERS: usize = 10;

/// The table around the pot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    /// Players dealt in, 2 to 10; None: any (the spot is drawn without a preflop).
    pub seats: Option<u32>,
    pub ante: Ante,
    pub blinds: Blinds,
    /// Every seat's chips behind when the spot starts, preflop order, the big blind last; and where each of `players` sits
    /// in it. The payoffs that play the next hands (FGS) need them.
    pub stacks_bb: Option<Vec<f64>>,
    pub places: Option<Vec<usize>>,
    /// After a player busts the button moves to a player still in (false: the dead button rule). FGS alone reads it.
    pub moving_button: bool,
}

/// The ante of the hand (already in the pot). It is always said, its size and who pays it: a spot whose recipe or file leaves
/// it out is refused, never filled in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ante {
    /// "none", "all" (every player), "bb" (the big blind posts it for the table, before its blind) or "bb_blind_first" (after it).
    pub kind: String,
    /// What each poster puts in, big blinds.
    pub bb: f64,
}

pub const ANTES: [&str; 4] = ["none", "all", "bb", "bb_blind_first"];

impl Ante {
    pub fn check(&self) -> Result<(), Error> {
        if !ANTES.contains(&self.kind.as_str()) {
            return Err(err!("the ante is {:?}: say who pays it ({})", self.kind, ANTES.join(", ")));
        }
        if !(self.bb.is_finite() && self.bb >= 0.0) || (self.kind == "none") != (self.bb == 0.0) {
            return Err(err!("an ante of {} bb paid by {:?}: a size with a payer, or 0 and \"none\"", self.bb, self.kind));
        }
        Ok(())
    }

    /// The operations' word for who pays it.
    pub fn ante_type(&self) -> &'static str {
        match self.kind.as_str() {
            "bb" => "bb_ante_first",
            "bb_blind_first" => "bb_blind_first",
            _ => "regular",
        }
    }
}

/// The blinds and the ante a recipe names for draws that start after the flop (int-v1, int-v2): the pot is dead money there,
/// and what a chip is worth is still said.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stakes {
    pub sb: f64,
    pub bb: f64,
    pub ante: Ante,
}

impl Stakes {
    pub fn check(&self) -> Result<(), Error> {
        self.ante.check()?;
        if self.bb == 1.0 && self.sb >= 0.0 && self.sb <= self.bb { Ok(()) } else { Err(err!("blinds {} / {}: big blinds, the big one 1", self.sb, self.bb)) }
    }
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
pub struct Folded {
    pub seat: String,
    /// What the player folds: 169 class weights (base64 little-endian u16, 1/10,000), theta's class order.
    pub range: String,
}

/// Whether the folded players' cards are out of the deck in the solve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CountFolded {
    /// "none" (their cards are random), "marginal", "separable" or "exact".
    pub method: String,
    /// The deals counted; 0: exactly, the folded players in groups of at most three that do not see each other.
    pub samples: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payoff {
    /// One of [`PAYOFFS`].
    pub kind: String,
    /// The prize per place, first place first (any unit).
    pub ladder: Option<Vec<f64>>,
    pub players_left: Option<u32>,
    /// Every stack left in the tournament, big blinds: the players in the pot in their order (their stacks behind; the pot
    /// is decided by the hand), then the others.
    pub stacks_bb: Option<Vec<f64>>,
    /// fgs and bounty: the valuation, in the words of the `equity` argument of `postflop_solve` (every number of it);
    /// bounties in the order of `table.stacks_bb`, else of `stacks_bb`.
    pub model: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rake {
    pub pct: f64,
    /// The most a hand pays, big blinds; None: no cap.
    pub cap_bb: Option<f64>,
    /// A pot won by a fold is raked too (the spot starts after the flop was seen, so it is in every game we know).
    pub on_folds: bool,
}

/// Where the spot comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// "invented" (drawn from shapes we made up), "tournament" (stacks, prizes or antes drawn from real tournaments), "live"
    /// (a real situation from a list).
    pub kind: String,
    /// "public", or "private": the record never leaves the machine that made it (the uploader refuses it).
    pub visibility: String,
}

/// What the draw chose (the spot itself is the rest of the inputs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawInfo {
    pub version: String,
    /// The canonical flop's index in the draw's list, its weight and the list's total (chance weight / total).
    pub flop_index: Option<usize>,
    pub flop_weight: Option<u64>,
    pub flop_total: Option<u64>,
    pub spr_centi: Option<u64>,
    /// How the rest was drawn, for reweighting and coverage audits.
    pub provenance: Value,
}

/// 1,326 solver weights from stored weights: class169 expands each class to its combos; then the floor.
pub fn floored(format: &str, w: &[u16], floor: f64) -> Result<Vec<f32>, Error> {
    let t = theta_preflop::hands::combos();
    let per_combo: Vec<u16> = match (format, w.len()) {
        (CLASS169, 169) => (0..1326).map(|i| w[t.class[i] as usize]).collect(),
        (COMBO1326, 1326) => w.to_vec(),
        _ => return Err(err!("range_format {format:?} with {} weights", w.len())),
    };
    if per_combo.iter().any(|&x| x > 10_000) {
        return Err(err!("a range weight above 10,000"));
    }
    Ok(per_combo.iter().map(|&x| ((x as f64 / 10_000.0).max(floor)).min(1.0) as f32).collect())
}

/// A spot before the mix's solve settings go in: what every draw hands over.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub board: String,
    pub canonical_board: Option<String>,
    pub suit_perm: Option<String>,
    /// (seat, chips behind, range weights).
    pub players: Vec<(String, f64, Vec<u16>)>,
    pub pot_bb: f64,
    pub table: Table,
    pub folded: Vec<Folded>,
    pub range_format: String,
    pub payoff: Payoff,
    pub rake: Option<Rake>,
    pub draw: DrawInfo,
    pub context: Option<SpotV3>,
}

impl Drawn {
    /// The spot of the two-player draws (int-v1, int-v2, int-v3).
    pub fn of_spot(version: &str, spot: &Spot, stakes: &Stakes) -> Drawn {
        let pot = spot.pot_bb as f64;
        // Each player's own chips behind: a tournament's two stacks (one covers the other), else the effective stack for
        // both; one division of the drawn hundredths, so the solver's effective stack is the smaller one to the bit.
        let behind = match &spot.tour {
            Some(t) => t.behind_centi.map(|c| c as f64 / 100.0),
            None => [(spot.spr_centi * spot.pot_bb) as f64 / 100.0; 2],
        };
        let payoff = match &spot.tour {
            Some(t) => {
                let stacks: Vec<f64> = behind.into_iter().chain(t.others_centi.iter().map(|&c| c as f64 / 100.0)).collect();
                Payoff {
                    kind: "icm".into(),
                    ladder: Some(t.payout_weights.iter().map(|&w| w as f64).collect()),
                    players_left: Some(spot.v3.as_ref().map_or(stacks.len() as u64, |c| c.players_left) as u32),
                    stacks_bb: Some(stacks),
                    model: None,
                }
            }
            None => Payoff { kind: "chip".into(), ladder: None, players_left: None, stacks_bb: None, model: None },
        };
        let (seats, ante) = (spot.v3.as_ref().map(|c| c.seats_taken as u32), stakes.ante.clone());
        let blinds = Blinds { sb: stakes.sb, bb: stakes.bb, dead_sb: false, straddle: None, other_dead_bb: 0.0 };
        Drawn {
            board: spot.board.clone(),
            canonical_board: Some(spot.canonical.clone()),
            suit_perm: Some(spot.suit_perm.clone()),
            players: ["oop", "ip"].iter().zip(behind).zip(&spot.ranges).map(|((s, b), r)| (s.to_string(), b, r.clone())).collect(),
            pot_bb: pot,
            table: Table { seats, ante, blinds, stacks_bb: None, places: None, moving_button: false },
            folded: vec![],
            range_format: spot.range_format.clone(),
            payoff,
            rake: None,
            draw: DrawInfo {
                version: version.into(),
                flop_index: Some(spot.flop_index),
                flop_weight: Some(spot.flop_weight),
                flop_total: Some(spot.flop_total),
                spr_centi: Some(spot.spr_centi),
                provenance: serde_json::to_value(&spot.provenance).expect("provenance"),
            },
            context: spot.v3.clone(),
        }
    }
}

/// Whether a drawn spot says what it must: who pays the ante and how much, the blinds, the players' chips.
impl Drawn {
    pub fn check(&self) -> Result<(), Error> {
        let t = &self.table;
        t.ante.check()?;
        if !(t.blinds.bb > 0.0 && t.blinds.bb.is_finite() && t.blinds.sb >= 0.0 && t.blinds.sb <= t.blinds.bb) {
            return Err(err!("blinds {} / {}", t.blinds.sb, t.blinds.bb));
        }
        let (n, p) = (self.players.len(), &self.payoff);
        if !(2..=MAX_PLAYERS).contains(&n) || t.seats.is_some_and(|s| !(n + self.folded.len()..=MAX_PLAYERS).contains(&(s as usize))) {
            return Err(err!("table.seats {:?} with {n} in the pot and {} folded", t.seats, self.folded.len()));
        }
        let behind: Vec<f64> = self.players.iter().map(|x| x.1).collect();
        match (&t.stacks_bb, &t.places) {
            (None, None) => {}
            (Some(s), Some(at)) => {
                let same = at.len() == n && at.iter().enumerate().all(|(p, &i)| s.get(i) == Some(&behind[p]) && !at[..p].contains(&i));
                if !same || s.len() > MAX_PLAYERS || t.seats.is_some_and(|k| k as usize != s.len()) {
                    return Err(err!("table.stacks_bb and table.places must seat every player with its chips behind"));
                }
            }
            _ => return Err(err!("table.stacks_bb and table.places go together")),
        }
        if !PAYOFFS.contains(&p.kind.as_str()) || (p.kind == "chip") != (p.ladder.is_none() && p.stacks_bb.is_none() && p.players_left.is_none() && p.model.is_none()) {
            return Err(err!("payoff {:?}: prizes, stacks and a model are a tournament payoff's, and every tournament payoff has them", p.kind));
        }
        if p.kind != "chip" {
            let (Some(stacks), Some(ladder)) = (&p.stacks_bb, &p.ladder) else { return Err(err!("a {} payoff needs stacks_bb and a ladder", p.kind)) };
            if stacks.len() < n || stacks[..n] != behind[..] || p.players_left != Some(stacks.len() as u32) {
                return Err(err!("payoff.stacks_bb must start with the players' chips behind and count players_left stacks"));
            }
            if t.seats.is_some_and(|s| s as usize > stacks.len()) {
                return Err(err!("table.seats {:?} with {} players left: everyone dealt in is still in the tournament", t.seats, stacks.len()));
            }
            if ladder.is_empty() || ladder.iter().any(|x| !(x.is_finite() && *x >= 0.0)) || stacks.iter().any(|x| !(x.is_finite() && *x > 0.0)) {
                return Err(err!("payoff: prizes at least 0 and stacks above 0"));
            }
            if (p.kind == "icm") != p.model.is_none() {
                return Err(err!("a {} payoff {} a model", p.kind, if p.kind == "icm" { "has not" } else { "needs" }));
            }
            if let Some(m) = &p.model {
                says_all(&p.kind, m)?;
                let paid = m["payouts"].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect::<Vec<_>>());
                if p.kind != "milestone" && paid.as_ref() != Some(ladder) {
                    return Err(err!("payoff.ladder says {ladder:?}, payoff.model.payouts {paid:?}"));
                }
            }
            if self.rake.is_some() {
                return Err(err!("rake goes with chips"));
            }
        }
        Ok(())
    }
}

/// A valuation of the kind its spot is filed under, with nothing left for the program to fill in: a default may change, data may not.
fn says_all(kind: &str, m: &Value) -> Result<(), Error> {
    let name = m["model"].as_str().unwrap_or("?");
    let bounty = !m["bounty"].is_null();
    let of_the_kind = match kind {
        "bounty" => bounty && ["icm", "mtt_icm", "fgs"].contains(&name),
        "milestone" => name == "satellite" && !m["milestone"].is_null(),
        other => name == other && !bounty,
    };
    if !of_the_kind {
        return Err(err!("a {kind} payoff whose model is {name}{}", if bounty { " with a bounty" } else { "" }));
    }
    let mut needs: Vec<&str> = match name {
        "fgs" => vec!["depth", "depth_3way"],
        "mtt_icm" => vec!["method", "other_stacks", "other_bounty"],
        "continuation" => vec!["players", "steps", "max_active"],
        _ => vec![],
    };
    if !m["next_level"].is_null() && m["next_level"]["ante"].is_null() {
        needs.push("next_level.ante");
    }
    if m["bounty"]["type"] == "progressive" && m["bounty"]["factor"].is_null() {
        needs.push("bounty.factor");
    }
    if let Some(k) = needs.iter().find(|k| k.contains('.') || m[**k].is_null()) {
        return Err(err!("payoff.model {name} does not say its {k}: data name every setting"));
    }
    if !m["depth_rules"].is_null() {
        return Err(err!("payoff.model.depth_rules would win over the depth it names: leave it out"));
    }
    if m["method"] == "auto" {
        return Err(err!("payoff.model.method auto: name the method (de, hrc)"));
    }
    Ok(())
}
