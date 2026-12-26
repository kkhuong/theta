//! The complete spot of a record (`inputs`): everything the solve read, so the record can be solved again from its own fields
//! alone (no generator code, no seed, no mixes.json). Players are a list in the order they act on the spot's first street,
//! two to ten of them; nothing is stored per side. Numbers that follow from these (ICM equities, risk premiums, a net's
//! features) are never stored: `features` works them out.

use super::arrays;
use super::draw::Spot;
use super::draw_v3::SpotV3;
use super::mixes::{Kind, Mix};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const FORMAT: &str = "theta-spot-v3";

/// `range_format` "class169": 169 class weights (u16, 1/10,000) in theta's class order (`AA`, `AKs`, ...,
/// datagen/README.md); every combo of a class has its class's weight. Allowed only for mixes that draw by class.
pub const CLASS169: &str = "class169";
/// `range_format` "combo1326": 1,326 combo weights (u16, 1/10,000) in the theta-cards-v1 combo order ([`arrays`]).
pub const COMBO1326: &str = "combo1326";

/// The payoffs a spot may have: chips; ICM of the players left (satellites and satellites with cash are ladders like any other);
/// and the valuations that are named in full in `payoff.model`: FGS, bounties, a satellite's stack target, ICM with the next hands.
pub const PAYOFFS: [&str; 6] = ["chip", "icm", "fgs", "bounty", "milestone", "continuation"];

/// The most players a table can have.
pub const MAX_PLAYERS: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inputs {
    pub format: String,
    /// The board when the spot starts (3, 4 or 5 cards) as dealt. Drawn boards: the canonical flop and the suits its
    /// c, d, h, s were dealt as.
    pub board: String,
    pub canonical_board: Option<String>,
    pub suit_perm: Option<String>,
    /// The players in the pot, in the order they act.
    pub players: Vec<Player>,
    /// The pot when the spot starts, big blinds. All of it is dead money: nobody's chips come back.
    pub pot_bb: f64,
    pub table: Table,
    /// The players who folded before the spot, where the solve or a reader may count their cards; empty: not known.
    pub folded: Vec<Folded>,
    pub bunching: Bunching,
    pub range_format: String,
    /// The solver's floor: every combo's weight is raised to at least this (a hand outside a range is still priced; 0: hands
    /// outside a range are left out) and capped at 1.
    pub floor: f64,
    pub tree: Tree,
    pub solver: SolverSettings,
    pub payoff: Payoff,
    pub rake: Option<Rake>,
    pub source: Source,
    /// The draw that made the spot (None for imported data).
    pub draw: Option<DrawInfo>,
    /// int-v3: the tournament around the spot, as drawn.
    pub context: Option<SpotV3>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Player {
    /// "oop" / "ip", or a seat's name (BB, BTN, ...).
    pub seat: String,
    /// Chips behind when the spot starts, big blinds: the player's own stack, whoever covers whom.
    pub behind_bb: f64,
    /// Base64 little-endian u16 weights in 1/10,000 (169 or 1,326, by `range_format`).
    pub range: String,
    /// The 1,326 weights the solver read, after the floor (base64 little-endian f32).
    pub solver_range: String,
    /// Prize value when the player wins nothing of the pot, and what winning all of it adds, no more chips put in. Values in
    /// `outputs` are chips of a pot-sized swing: `prize = v * swing / pot + lose`. Chip spots: 0 and the pot.
    pub lose: f64,
    pub swing: f64,
}

/// The table around the pot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// Players dealt in, 2 to 10; None: any (the spot is drawn without a preflop).
    pub seats: Option<u32>,
    pub ante: Ante,
    pub blinds: Option<Blinds>,
    /// Every seat's chips behind when the spot starts, preflop order, the big blind last; and where each of `players` sits
    /// in it. The payoffs that play the next hands (FGS) need them.
    pub stacks_bb: Option<Vec<f64>>,
    pub places: Option<Vec<usize>>,
    /// After a player busts the button moves to a player still in (false: the dead button rule). FGS alone reads it.
    pub moving_button: bool,
}

/// The ante of the hand (already in the pot).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ante {
    /// "none", "bb" (the big blind posts it for the table, before its blind), "all" (every player), or "any": the pot is
    /// drawn as dead money and stands for every ante.
    pub kind: String,
    /// What each poster puts in, big blinds.
    pub bb: f64,
}

/// Blinds and dead money of the hand, big blinds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
pub struct Bunching {
    /// "none" (their cards are random), "marginal", "separable" or "exact".
    pub method: String,
    /// The deals counted; 0: exactly, the folded players in groups of at most three that do not see each other.
    pub samples: u64,
}

/// The bet tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tree {
    /// A name for the menu ("realize-f33-t75-r-jam-cap2"; imports: the source's).
    pub menu: String,
    /// Bet sizes per street in % of the pot; raises in % of the pot after the call; donk bets (out of position
    /// leading into the last aggressor) on every street; empty: as the bets.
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

/// The settings asked for, from the mix's recipe (`engine`). What the solve really ran with is `outputs.solved_with`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SolverSettings {
    pub name: String,
    /// "fixed", or "hrc": HRC's own bugs reproduced (`theta_runtime::compat`).
    pub rules: String,
    /// The algorithm and the exponent of its averages (`t^averaging`).
    pub algorithm: String,
    pub averaging: u32,
    /// "16-bit" or "f32", and how 16-bit rows round ("none" for f32).
    pub storage: String,
    pub rounding: String,
    /// Whether river cards that no hand and no flush tells apart may be solved once.
    pub merge_rivers: bool,
    /// Iterations between exploitability checks.
    pub check_every: u32,
    /// The best-response gain that is measured against the target: "mean_gain" of the two (2-way chips) or "largest_gain", each
    /// player's gain over what the pot is worth to that player (prizes, and three or more players). `postflop_solve` stops at
    /// the mean under prizes too.
    pub stop_rule: String,
    /// Stop when that gain is at most this % of the pot, else at `max_iterations`, or `retry_max_iterations` where that is more.
    pub target_pct: f64,
    pub max_iterations: u32,
    pub retry_max_iterations: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Payoff {
    /// One of [`PAYOFFS`].
    pub kind: String,
    /// icm: "malmuth-harville" (up to 10 players left) or "de" (the integral a large field needs, `theta_payout::mtt_de`): two
    /// ways to the same values. Others: None, the model names its own.
    #[serde(default)]
    pub method: Option<String>,
    /// The prize per place, first place first (any unit; icm works in shares of the sum).
    pub ladder: Option<Vec<f64>>,
    pub players_left: Option<u32>,
    /// Every stack left in the tournament, big blinds: the players in the pot in their order (their stacks behind; the pot
    /// is decided by the hand), then the others.
    pub stacks_bb: Option<Vec<f64>>,
    /// fgs and bounty: the valuation, in the words of the `equity` argument of `postflop_solve` (every number of it);
    /// bounties in the order of `table.stacks_bb`, else of `stacks_bb`.
    pub model: Option<Value>,
}

impl Payoff {
    /// How ICM of this many players is worked out.
    fn icm_method(&self) -> Option<String> {
        let left = self.stacks_bb.as_ref().map_or(0, Vec::len);
        (self.kind == "icm").then(|| if left > MAX_PLAYERS { "de".into() } else { "malmuth-harville".into() })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// (a real situation from a list) or "import" (another project's data).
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

/// The stop rule of the label solves.
pub fn stop_rule(players: usize, payoff: &str) -> &'static str {
    if players == 2 && payoff == "chip" { "mean_gain" } else { "largest_gain" }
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
        cap: b.cap,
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
    pub fn of_spot(version: &str, spot: &Spot) -> Drawn {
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
                    method: None,
                    ladder: Some(t.payout_weights.iter().map(|&w| w as f64).collect()),
                    players_left: Some(spot.v3.as_ref().map_or(stacks.len() as u64, |c| c.players_left) as u32),
                    stacks_bb: Some(stacks),
                    model: None,
                }
            }
            None => Payoff { kind: "chip".into(), method: None, ladder: None, players_left: None, stacks_bb: None, model: None },
        };
        let (seats, ante) = match &spot.v3 {
            Some(c) => (Some(c.seats_taken as u32), Ante { kind: c.ante_type.clone(), bb: c.ante_milli_bb as f64 / 1000.0 }),
            None => (None, Ante { kind: "any".into(), bb: 0.0 }),
        };
        Drawn {
            board: spot.board.clone(),
            canonical_board: Some(spot.canonical.clone()),
            suit_perm: Some(spot.suit_perm.clone()),
            players: ["oop", "ip"].iter().zip(behind).zip(&spot.ranges).map(|((s, b), r)| (s.to_string(), b, r.clone())).collect(),
            pot_bb: pot,
            table: Table { seats, ante, blinds: None, stacks_bb: None, places: None, moving_button: false },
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

impl Inputs {
    /// Spot `n` of a mix, complete.
    pub fn new(mix: &Mix, n: u64) -> Result<Inputs, String> {
        let drawn = mix.draw.as_ref().ok_or("the mix has no draw")?.drawn(n)?;
        Inputs::of(mix, drawn)
    }

    /// The complete spot of a drawn spot under a mix.
    pub fn of(mix: &Mix, d: Drawn) -> Result<Inputs, String> {
        let (settings, engine) = (mix.solve.as_ref().ok_or("the mix is not solved by theta")?, mix.engine.as_ref().ok_or("the mix names no engine")?);
        if mix.kind != Kind::Import && d.payoff.kind != mix.tags.payoff {
            return Err(format!("the spot pays {}, the mix is tagged {}", d.payoff.kind, mix.tags.payoff));
        }
        let floor = settings.floor;
        let players = d
            .players
            .iter()
            .map(|(seat, behind, w)| {
                Ok(Player {
                    seat: seat.clone(),
                    behind_bb: *behind,
                    range: arrays::u16s(w),
                    solver_range: arrays::f32s(&floored(&d.range_format, w, floor)?),
                    lose: 0.0,
                    swing: d.pot_bb,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut out = Inputs {
            format: FORMAT.into(),
            board: d.board,
            canonical_board: d.canonical_board,
            suit_perm: d.suit_perm,
            players,
            pot_bb: d.pot_bb,
            table: d.table,
            folded: d.folded,
            bunching: engine.bunching.clone(),
            range_format: d.range_format,
            floor,
            tree: tree_of(settings),
            solver: SolverSettings {
                name: "theta-postflop".into(),
                rules: "fixed".into(),
                algorithm: engine.algorithm.clone(),
                averaging: engine.averaging,
                storage: engine.storage.clone(),
                rounding: engine.rounding.clone(),
                merge_rivers: engine.merge_rivers,
                check_every: engine.check_every,
                stop_rule: stop_rule(d.players.len(), &d.payoff.kind).into(),
                target_pct: settings.target_pct,
                max_iterations: settings.max_iterations,
                retry_max_iterations: mix.retry_max_iterations,
            },
            payoff: d.payoff,
            rake: d.rake,
            source: Source { kind: mix.tags.source.clone(), visibility: mix.tags.visibility.clone() },
            draw: Some(d.draw),
            context: d.context,
        };
        out.payoff.method = out.payoff.icm_method();
        for (p, (lose, swing)) in super::pays::worth(&out)?.into_iter().enumerate() {
            (out.players[p].lose, out.players[p].swing) = (lose, swing);
        }
        Ok(out)
    }

    /// The street the spot starts on.
    pub fn street(&self) -> &'static str {
        match self.board.len() {
            6 => "flop",
            8 => "turn",
            10 => "river",
            _ => "?",
        }
    }

    /// What a reader has to know to read this spot right: one word per property that changes what the numbers mean. A reader
    /// that does not know one of them passes the record over (`record::KNOWN`).
    pub fn requires(&self) -> Vec<String> {
        let mut out = vec![format!("start:{}", self.street()), format!("players:{}", self.players.len()), format!("payoff:{}", self.payoff.kind)];
        if self.rake.is_some() {
            out.push("rake".into());
        }
        if self.bunching.method != "none" {
            out.push(format!("bunching:{}", self.bunching.method));
        }
        out
    }

    pub fn behind(&self) -> Vec<f64> {
        self.players.iter().map(|p| p.behind_bb).collect()
    }

    /// The solver's weights per player (decoded).
    pub fn solver_weights(&self) -> Result<Vec<Vec<f32>>, String> {
        self.players.iter().map(|p| arrays::to_f32s(&p.solver_range).and_then(|v| if v.len() == 1326 { Ok(v) } else { Err("solver_range: 1,326 weights".into()) })).collect()
    }

    /// Whether these are the inputs `drawn` again: everything equal, except that each player's `lose` and `swing`, which are
    /// worked out from the stacks and the prizes, may differ in their last digits. Above 10 players left they come from
    /// DE-ICM's exponentials, whose last bit is the machine's own maths library's: a record made on a Mac is checked on Linux.
    pub fn same_spot(&self, drawn: &Inputs) -> bool {
        let mut mine = self.clone();
        if mine.players.len() != drawn.players.len() {
            return false;
        }
        for (a, b) in mine.players.iter_mut().zip(&drawn.players) {
            if (a.lose - b.lose).abs() > 1e-9 * b.lose.abs().max(1.0) || (a.swing - b.swing).abs() > 1e-6 * b.swing.abs() {
                return false;
            }
            (a.lose, a.swing) = (b.lose, b.swing);
        }
        mine == *drawn
    }

    /// The shape of every list and the names every field may take.
    pub fn check(&self) -> Result<(), String> {
        let one_of = |what: &str, x: &str, of: &[&str]| if of.contains(&x) { Ok(()) } else { Err(format!("{what} {x:?} ({})", of.join(", "))) };
        if self.format != FORMAT {
            return Err(format!("inputs format {:?}", self.format));
        }
        let cards = arrays::board_cards(&self.board)?;
        if !(3..=5).contains(&cards.len()) {
            return Err(format!("board {:?}: 3 to 5 cards", self.board));
        }
        let n = self.players.len();
        if !(2..=MAX_PLAYERS).contains(&n) {
            return Err(format!("{n} players: 2 to {MAX_PLAYERS}"));
        }
        if !(self.pot_bb.is_finite() && self.pot_bb > 0.0) {
            return Err(format!("pot_bb {}", self.pot_bb));
        }
        for p in &self.players {
            if !(p.behind_bb.is_finite() && p.behind_bb >= 0.0 && p.lose.is_finite() && p.swing.is_finite() && p.swing > 0.0) || p.seat.is_empty() {
                return Err(format!("player {:?}: behind_bb {}, lose {}, swing {}", p.seat, p.behind_bb, p.lose, p.swing));
            }
        }
        one_of("range_format", &self.range_format, &[CLASS169, COMBO1326])?;
        one_of("payoff.kind", &self.payoff.kind, &PAYOFFS)?;
        one_of("table.ante.kind", &self.table.ante.kind, &["none", "bb", "all", "any"])?;
        one_of("bunching.method", &self.bunching.method, &["none", "marginal", "separable", "exact"])?;
        one_of("source.kind", &self.source.kind, &super::mixes::SOURCES)?;
        one_of("source.visibility", &self.source.visibility, &["public", "private"])?;
        if self.bunching.method != "none" && self.folded.is_empty() {
            return Err("bunching without the folded players' ranges".into());
        }
        if self.table.seats.is_some_and(|s| !(n as u32..=MAX_PLAYERS as u32).contains(&s)) || self.table.seats.is_some_and(|s| (n + self.folded.len()) as u32 > s) {
            return Err(format!("table.seats {:?} with {n} in the pot and {} folded", self.table.seats, self.folded.len()));
        }
        match (&self.table.stacks_bb, &self.table.places) {
            (None, None) => {}
            (Some(s), Some(at)) => {
                let same = at.len() == n && at.iter().enumerate().all(|(p, &i)| s.get(i) == Some(&self.players[p].behind_bb) && !at[..p].contains(&i));
                if !same || s.len() > MAX_PLAYERS || self.table.seats.is_some_and(|k| k as usize != s.len()) {
                    return Err("table.stacks_bb and table.places must seat every player with its chips behind".into());
                }
            }
            _ => return Err("table.stacks_bb and table.places go together".into()),
        }
        let p = &self.payoff;
        if (p.kind == "chip") != (p.ladder.is_none() && p.stacks_bb.is_none() && p.players_left.is_none() && p.model.is_none()) {
            return Err("prizes, stacks and a model are a tournament payoff's, and every tournament payoff has them".into());
        }
        if p.kind != "chip" {
            let (Some(stacks), Some(ladder)) = (&p.stacks_bb, &p.ladder) else { return Err(format!("a {} payoff needs stacks_bb and a ladder", p.kind)) };
            if stacks.len() < n || stacks[..n] != self.behind()[..] || p.players_left != Some(stacks.len() as u32) {
                return Err("payoff.stacks_bb must start with the players' chips behind and count players_left stacks".into());
            }
            if ladder.is_empty() || ladder.iter().any(|x| !(x.is_finite() && *x >= 0.0)) || stacks.iter().any(|x| !(x.is_finite() && *x > 0.0)) {
                return Err("payoff: prizes at least 0 and stacks above 0".into());
            }
            if p.method != p.icm_method() {
                return Err(format!("payoff.method {:?} with {} players left: {:?}", p.method, stacks.len(), p.icm_method()));
            }
            if (p.kind == "icm") != p.model.is_none() {
                return Err(format!("a {} payoff {} a model", p.kind, if p.kind == "icm" { "has not" } else { "needs" }));
            }
        }
        if let Some(c) = &self.context {
            c.check(c.table_centi.len())?;
            if p.kind != "chip" {
                // Every player left has a stack: the table's first (the context's table_centi), then the other tables'.
                let s = p.stacks_bb.as_deref().unwrap_or(&[]);
                if s.len() as u64 != c.players_left {
                    return Err(format!("payoff.stacks_bb has {} stacks, the context {} players left", s.len(), c.players_left));
                }
                if s.iter().zip(&c.table_centi).any(|(a, b)| (a * 100.0).round() as u64 != *b) {
                    return Err("payoff.stacks_bb must start with context.table_centi (hundredths)".into());
                }
            }
            if (c.icm_model == "chip-ev") != (p.kind == "chip") {
                return Err("context.icm_model chip-ev goes with a chip payoff only".into());
            }
        }
        Ok(())
    }

    /// The effective stack: the smallest chips behind (what a 2-way solve plays for).
    pub fn eff_stack_bb(&self) -> f64 {
        self.players.iter().map(|p| p.behind_bb).fold(f64::INFINITY, f64::min)
    }

    /// Whether this build can solve it, else why not. A record this build cannot solve can still be read.
    pub fn solvable(&self) -> Result<(), String> {
        self.check()?;
        let n = self.players.len();
        if n > 4 {
            return Err(format!("{n} players to the {}: this build solves 2 to 4", self.street()));
        }
        if self.tree.per_player.is_some() || self.tree.allin_threshold_pct != 0.0 {
            return Err("sizes per player and an all-in threshold are not solved by this build yet".into());
        }
        if n > 2 && !self.tree.donk.is_empty() {
            return Err("with three or more players anyone may bet first: no donk sizes".into());
        }
        if n > 2 && self.solver.storage != "f32" {
            return Err("three or more players need f32 storage (16-bit stops improving near 0.4-0.7 % of the pot)".into());
        }
        if n == 2 && self.payoff.kind == "chip" && self.players[0].behind_bb != self.players[1].behind_bb {
            return Err("unequal chips behind in a 2-way chip game: only the smaller stack plays, give both the smaller".into());
        }
        if self.solver.stop_rule != stop_rule(n, &self.payoff.kind) {
            return Err(format!("a stop at the {:?} of {n} players: not solved by this build", self.solver.stop_rule));
        }
        if self.solver.rules != theta_runtime::compat::name() {
            return Err(format!("the spot asks for {} rules, THETA_COMPAT says {}", self.solver.rules, theta_runtime::compat::name()));
        }
        if self.rake.as_ref().is_some_and(|r| !r.on_folds) {
            return Err("rake that spares pots won by a fold: not solved by this build".into());
        }
        if self.rake.is_some() && self.payoff.kind != "chip" {
            return Err("rake goes with chips".into());
        }
        Ok(())
    }
}
