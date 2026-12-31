//! The int-v3 draw (`draw: "int-v3"`): int-v2's flop, ranges and SPR (the same code, the same numbers for a seed) plus the
//! tournament around the spot, drawn from a second integer stream (seed xor a constant, spot number), so the board
//! and ranges of a spot do not depend on the tournament draw. Design and the owner's decisions of 2026-12-23:
//! datagen/icm_data_design.md (branch theta-fleet-schedule), datagen/README.md here.
//!
//! What a spot gets (all in [`SpotV3`], stored in the record's `beside.context`):
//! - **stage and share of the field left** (nine stages, shares in the recipe; players left log-uniform inside a stage;
//!   field 1,000 or 2,000, 12.5 % or 15 % paid, min cash about 2 buy-ins);
//! - **live or online** (half and half): live posts a big-blind ante of 1 bb, online every player antes, ACR style, a share
//!   of the big blind by stage from `datagen/antes/online_antes.json` (placeholder);
//! - **table format and seats taken** (9/8/6-max; full, one empty or two or more empty); final tables and heads-up keep
//!   their format and seat everyone left;
//! - **a ladder** from `datagen/ladders/ladders.json` (placeholder: theta-payout's standard fitted ladder, one per field and
//!   share paid; real ladders are new rows in that file), with its source and a placeholder flag;
//! - **stacks of the others at the table** from the owner's online hand histories (`datagen/field_stacks/field_stacks.json`,
//!   quantiles by stage), falling back to int-v2's log-normal where a stage's data is thin (see [`DrawV3::stack_source`]);
//!   who covers whom; places to the next pay jump; bounties (none in v3: kind and an empty list).
//!
//! The two players in the pot keep int-v2's way: the pot is 10 bb of dead money, both have SPR x pot behind (log-uniform
//! SPR), one covers the other by 1 + 2 u1 u2; so SPR is covered evenly whatever the stage. Stacks are as at the start of
//! the hand (before antes).
//!
//! Recipes: `icm` (regular), `chip` (the same stage draw, valued in chips), `invented` (deliberately off-shape: extreme
//! chip leaders, micro stacks, everyone short or deep, flat / top-heavy / satellite-like / small-bubble ladders, unusual
//! antes, 3- to 9-handed tables).
//!
//! ICM model: [`MH`] (Malmuth-Harville, exact) when the table is the whole field left (final tables, heads-up, invented
//! spots), otherwise [`MTT`] (the solve's DE-ICM above 10 players left, the exact recursion up to 10): such a spot draws
//! the stacks at the other tables too, from the same stage shape, after the table's.

use super::draw::{exp_milli, log_uniform, DrawV2, IntRng, Spot, TourV1};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The stages, in tournament order.
pub const STAGES: [&str; 9] = [
    "early",
    "middle",
    "approach",
    "bubble",
    "in_money",
    "deep",
    "tables_3_2",
    "final_table",
    "heads_up",
];
/// ICM model tags of a record.
pub const MH: &str = "malmuth-harville";
pub const MTT: &str = "mtt-icm";
pub const CHIP: &str = "chip-ev";
/// The stage name of invented spots.
pub const INVENTED_STAGE: &str = "invented";

const LADDERS_JSON: &str = include_str!("../../../../datagen/ladders/ladders.json");
const ANTES_JSON: &str = include_str!("../../../../datagen/antes/online_antes.json");
const FIELD_STACKS_JSON: &str = include_str!("../../../../datagen/field_stacks/field_stacks.json");

/// A stack-shape row of field_stacks.json is "thin" below these (recipe: `fallback.min_tournaments` / `min_hands`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FallbackV3 {
    /// int-v2's log-normal for thin stages: average of the others in hundredths of a bb, spread in 1/1,000.
    pub average_centi: [u64; 2],
    pub spread_permille: u64,
    pub min_tournaments: u64,
    pub min_hands: u64,
}

/// One venue's table: shares in 1/1,000.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VenueV3 {
    /// (max seats, share).
    pub formats_permille: Vec<[u64; 2]>,
    /// Tables full, and one seat empty (the rest: two or more empty, down to 5 seated, 6-max down to 4).
    pub full_permille: u64,
    pub one_empty_permille: u64,
}

/// The sha256 of the data files the draw reads: a changed file is a new mix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataPins {
    pub ladders_sha256: String,
    pub antes_sha256: String,
    pub field_stacks_sha256: String,
}

/// The invented-spots recipe's parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InventedV3 {
    /// (players left, share): 3 to 9.
    pub players_permille: Vec<[u64; 2]>,
    /// Stack shapes: chip_leader, micro_stacks, all_short, all_deep, wide.
    pub shapes_permille: Vec<(String, u64)>,
    /// Ladders: flat, top_heavy, satellite, small_bubble, winner_take_all.
    pub ladders_permille: Vec<(String, u64)>,
    /// A small bubble's prizes (first place first): its top places.
    pub top_weights: Vec<u64>,
    /// Antes in thousandths of a bb: (type, size, share); type none, bb (live) or all (online).
    pub live_antes_permille: Vec<(String, u64, u64)>,
    pub online_antes_permille: Vec<(String, u64, u64)>,
}

/// The draw parameters of an int-v3 mix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawV3 {
    /// "int-v3".
    pub version: String,
    pub seed: u64,
    /// Named in every record (`beside.context.recipe_version`).
    pub recipe_version: String,
    /// icm, chip or invented.
    pub recipe: String,
    // int-v2's flop and range parameters.
    pub class_order: Vec<usize>,
    pub width_bp: [u64; 2],
    pub capped_permille: [u64; 2],
    pub cap_bp: [u64; 2],
    pub mixed_from_bp: u64,
    pub noise_permille: u64,
    pub spr_centi: [u64; 2],
    pub pot_bb: u64,
    pub combo_noise_permille: u64,
    pub suit_offset_permille: u64,
    pub combo_jitter_permille: u64,
    /// (stage, share) for the nine stages; sums to 1,000. Unused by `invented`.
    pub stages_permille: Vec<(String, u64)>,
    /// (entries, share) and (paid share in 1/1,000, share).
    pub fields_permille: Vec<[u64; 2]>,
    pub paid_permille: Vec<[u64; 2]>,
    /// Min cash in hundredths of the average buy-in (the ladders' own; recorded).
    pub min_cash_centi: u64,
    /// Share of live spots, 1/1,000.
    pub live_permille: u64,
    pub live: VenueV3,
    pub online: VenueV3,
    /// The live big-blind ante, thousandths of a bb.
    pub live_ante_milli: u64,
    /// Small and big blind, thousandths of a bb (the ante is each spot's own, `context`).
    pub blinds_milli: [u64; 2],
    pub fallback: FallbackV3,
    pub data: DataPins,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invented: Option<InventedV3>,
}

/// The tournament around a drawn spot (the record's `beside.context`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpotV3 {
    pub recipe: String,
    pub recipe_version: String,
    /// One of [`STAGES`], or "invented".
    pub stage: String,
    pub field_size: u64,
    pub places_paid: u64,
    /// Share of the field paid, 1/1,000 (0 for invented ladders), and the min cash in hundredths of the buy-in.
    pub paid_permille: u64,
    pub min_cash_buyins_centi: u64,
    pub players_left: u64,
    /// Players left over the field, 1/10,000.
    pub share_left_bp: u64,
    /// live or online.
    pub venue: String,
    /// bb (the big blind posts it), all (every player), none; size in thousandths of a bb per payer.
    pub ante_type: String,
    pub ante_milli_bb: u64,
    pub max_seats: u64,
    pub seats_taken: u64,
    pub ladder_id: Option<String>,
    pub ladder_source: Option<String>,
    pub ladder_placeholder: Option<bool>,
    /// malmuth-harville (the table is the whole field left), mtt-icm (the payoff also lists the other tables) or chip-ev.
    pub icm_model: String,
    /// Where the others' stacks came from: "field_stacks:<bin>" or "lognormal:<why>".
    pub stack_source: String,
    /// Everyone seated at the hand, hundredths of a bb at the start of the hand: out of position, in position, the others.
    pub table_centi: Vec<u64>,
    /// Busts that pay the same as the next one: places to the next pay jump (None for chip spots: no ladder).
    pub places_to_jump: Option<u64>,
    /// Which of the two in the pot has more chips: oop, ip or equal.
    pub covering: String,
    /// none in v3 (later: fixed, mystery, pko); and each player's bounty in the order of `table_centi`.
    pub bounty_kind: String,
    pub bounties_centi: Vec<u64>,
}

/// A ladder of the data file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ladder {
    pub id: String,
    pub source: String,
    pub placeholder: bool,
    pub entries: u64,
    pub paid_permille: u64,
    pub min_cash_buyins_centi: u64,
    /// Units of one buy-in; the prize pool is entries x this.
    pub buyin_units: u64,
    /// Prizes in those units, first place first.
    pub prizes: Vec<u64>,
}

#[derive(Deserialize)]
struct LaddersFile {
    ladders: Vec<Ladder>,
}

#[derive(Deserialize)]
struct AntesFile {
    ante_permille_of_bb: BTreeMap<String, u64>,
}

/// Quantiles of a stage's stacks: 0, 10, 25, 50, 75, 90, 100 % in hundredths of a bb.
#[derive(Clone, Debug)]
struct Shape {
    q: [u64; 7],
}

struct Data {
    ladders: Vec<Ladder>,
    antes: BTreeMap<String, u64>,
    shapes: BTreeMap<String, (Shape, u64, u64)>,
}

fn data() -> Result<&'static Data, String> {
    static D: OnceLock<Result<Data, String>> = OnceLock::new();
    D.get_or_init(load).as_ref().map_err(|e| e.clone())
}

/// What is read of field_stacks.json.
#[derive(Deserialize)]
struct FieldStacks {
    online_by_stage: BTreeMap<String, OfAStage>,
}

#[derive(Deserialize)]
struct OfAStage {
    tournaments: u64,
    hands: u64,
    /// The opponents' stacks in big blinds.
    stacks_opp: Quantiles,
}

/// Null: too few stacks to say it.
#[derive(Deserialize)]
struct Quantiles {
    p10: Option<f64>,
    p25: Option<f64>,
    p50: Option<f64>,
    p75: Option<f64>,
    p90: Option<f64>,
}

fn centi(x: Option<f64>) -> Option<u64> {
    x.filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| (v * 100.0).round() as u64)
}

fn load() -> Result<Data, String> {
    let l: LaddersFile =
        serde_json::from_str(LADDERS_JSON).map_err(|e| format!("ladders.json: {e}"))?;
    let mut seen = std::collections::BTreeSet::new();
    for x in &l.ladders {
        if !seen.insert(x.id.clone()) {
            return Err(format!("ladders.json: ladder {} listed twice", x.id));
        }
        if x.source.trim().is_empty()
            || x.prizes.is_empty()
            || x.prizes.contains(&0)
            || x.prizes.windows(2).any(|w| w[1] > w[0])
        {
            return Err(format!("ladders.json: ladder {} needs a source and positive prizes, first place first, not rising", x.id));
        }
        if x.prizes.len() as u64 != (x.entries * x.paid_permille + 500) / 1000 {
            return Err(format!(
                "ladders.json: ladder {} has {} places, {} entries at {} / 1,000 paid",
                x.id,
                x.prizes.len(),
                x.entries,
                x.paid_permille
            ));
        }
        if x.prizes.iter().sum::<u64>() != x.entries * x.buyin_units {
            return Err(format!(
                "ladders.json: ladder {} sums to {}, the prize pool is {}",
                x.id,
                x.prizes.iter().sum::<u64>(),
                x.entries * x.buyin_units
            ));
        }
    }
    let a: AntesFile =
        serde_json::from_str(ANTES_JSON).map_err(|e| format!("online_antes.json: {e}"))?;
    let f: FieldStacks =
        serde_json::from_str(FIELD_STACKS_JSON).map_err(|e| format!("field_stacks.json: {e}"))?;
    let mut shapes = BTreeMap::new();
    for (name, v) in f.online_by_stage {
        let s = v.stacks_opp;
        let [p10, p25, p50, p75, p90] = [s.p10, s.p25, s.p50, s.p75, s.p90].map(centi);
        let (Some(p10), Some(p25), Some(p50), Some(p75), Some(p90)) = (p10, p25, p50, p75, p90)
        else {
            continue;
        };
        // The tails: below p10 down to 40 % of it (at least 1 bb), above p90 by twice the p75-p90 gap.
        let lo = (p10 * 4 / 10).max(100);
        let hi = p90 + 2 * p90.saturating_sub(p75);
        let q = [lo, p10, p25, p50, p75, p90, hi];
        if q.windows(2).any(|w| w[1] < w[0]) {
            return Err(format!(
                "field_stacks.json: {name}: quantiles not ascending"
            ));
        }
        shapes.insert(name, (Shape { q }, v.tournaments, v.hands));
    }
    Ok(Data {
        ladders: l.ladders,
        antes: a.ante_permille_of_bb,
        shapes,
    })
}

/// The ladders of the data file (for tests and the coverage tool).
pub fn ladders() -> Result<&'static [Ladder], String> {
    Ok(&data()?.ladders)
}

/// The online antes of the data file, thousandths of a bb by stage.
pub fn online_antes() -> Result<&'static BTreeMap<String, u64>, String> {
    Ok(&data()?.antes)
}

/// The field_stacks.json bin a stage and share left read, if the file has one.
pub fn stack_bin(stage: &str, share_left_bp: u64) -> Option<&'static str> {
    Some(match stage {
        "early" if share_left_bp > 7500 => "100-75",
        "early" => "75-50",
        "middle" if share_left_bp > 3000 => "50-30",
        "middle" => "30-20",
        "approach" => "20-14",
        "bubble" => "14-12.5 bubble",
        "in_money" => "12.5-8",
        "deep" => "8-3",
        "tables_3_2" => "3/2 tables",
        "final_table" => "final table",
        "heads_up" => "heads-up",
        _ => return None,
    })
}

/// Players left in a stage (inclusive), for a field, its places paid and the format's seats. None for an unknown stage.
pub fn stage_range(stage: &str, field: u64, paid: u64, max_seats: u64) -> Option<(u64, u64)> {
    Some(match stage {
        "early" => (field / 2, field),
        "middle" => (paid * 16 / 10, field / 2 - 1),
        "approach" => (paid * 112 / 100 + 1, paid * 16 / 10 - 1),
        "bubble" => (paid + 1, paid * 112 / 100),
        "in_money" => (paid * 64 / 100, paid),
        "deep" => (28, paid * 64 / 100 - 1),
        "tables_3_2" => (10, 27),
        "final_table" => (3, max_seats),
        "heads_up" => (2, 2),
        _ => return None,
    })
}

/// The fewest seats a format plays with (before the final table): 9- and 8-max down to 5, 6-max down to 4.
pub fn min_seats(max_seats: u64) -> u64 {
    if max_seats <= 6 {
        4
    } else {
        5
    }
}

fn pick<T: Clone>(rng: &mut IntRng, items: &[(T, u64)]) -> T {
    let total: u64 = items.iter().map(|x| x.1).sum();
    let mut x = rng.below(total);
    for (v, w) in items {
        if x < *w {
            return v.clone();
        }
        x -= w;
    }
    items.last().expect("a non-empty list").0.clone()
}

fn pick2(rng: &mut IntRng, items: &[[u64; 2]]) -> u64 {
    pick(rng, &items.iter().map(|x| (x[0], x[1])).collect::<Vec<_>>())
}

/// The log-normal stack of int-v2's others: average x e^((u1 + u2 + u3 - 1.5) x spread), at least 1 bb.
fn lognormal(rng: &mut IntRng, average: u64, spread_permille: u64) -> u64 {
    let u = rng.below(1001) + rng.below(1001) + rng.below(1001);
    let g = (u as i64 - 1500) * spread_permille as i64 / 1000;
    ((average as u128 * exp_milli(g)) >> 40).max(100) as u64
}

/// A stack from a shape's quantiles (piecewise linear between them), hundredths of a bb.
fn from_quantiles(rng: &mut IntRng, q: &[u64; 7]) -> u64 {
    const AT: [u64; 7] = [0, 1000, 2500, 5000, 7500, 9000, 10_000];
    let u = rng.below(10_001);
    let k = (0..6).find(|&k| u <= AT[k + 1]).unwrap_or(5);
    let (x0, x1) = (AT[k], AT[k + 1]);
    (q[k] + (q[k + 1] - q[k]) * (u - x0) / (x1 - x0)).max(100)
}

impl DrawV3 {
    pub fn check(&self) -> Result<(), String> {
        if self.version != "int-v3" {
            return Err(format!("draw version {:?}: int-v3 expected", self.version));
        }
        if !["icm", "chip", "invented"].contains(&self.recipe.as_str())
            || self.recipe_version.is_empty()
        {
            return Err("recipe must be icm, chip or invented, with a recipe_version".into());
        }
        self.base().check()?;
        let sum = |v: Vec<u64>| v.iter().sum::<u64>();
        let stages: Vec<&str> = self.stages_permille.iter().map(|s| s.0.as_str()).collect();
        if stages != STAGES || sum(self.stages_permille.iter().map(|s| s.1).collect()) != 1000 {
            return Err("stages_permille: the nine stages in order, summing to 1,000".into());
        }
        if sum(self.fields_permille.iter().map(|x| x[1]).collect()) != 1000
            || sum(self.paid_permille.iter().map(|x| x[1]).collect()) != 1000
        {
            return Err("fields_permille and paid_permille must each sum to 1,000".into());
        }
        if self.live_permille > 1000 || self.live_ante_milli == 0 {
            return Err("live_permille above 1,000, or no live ante".into());
        }
        if self.blinds_milli[1] != 1000 || self.blinds_milli[0] > 1000 {
            return Err(format!("blinds_milli {:?}: the big blind is 1,000", self.blinds_milli));
        }
        for (name, v) in [("live", &self.live), ("online", &self.online)] {
            if sum(v.formats_permille.iter().map(|x| x[1]).collect()) != 1000
                || v.full_permille + v.one_empty_permille > 1000
                || v.formats_permille.iter().any(|x| !(4..=10).contains(&x[0]))
            {
                return Err(format!("{name}: formats_permille sum to 1,000, full + one empty at most 1,000, max seats 4-10"));
            }
        }
        let d = data()?;
        let pins = [
            (&self.data.ladders_sha256, LADDERS_JSON, "ladders.json"),
            (&self.data.antes_sha256, ANTES_JSON, "online_antes.json"),
            (
                &self.data.field_stacks_sha256,
                FIELD_STACKS_JSON,
                "field_stacks.json",
            ),
        ];
        for (want, text, name) in pins {
            let got = super::mixes::sha256_hex(text.as_bytes());
            if *want != got {
                return Err(format!("{name} changed (sha256 {got}, the recipe pins {want}): a changed data file is a new mix"));
            }
        }
        if self.recipe != "invented" {
            for s in STAGES {
                if !d.antes.contains_key(s) {
                    return Err(format!("online_antes.json has no {s}"));
                }
            }
        }
        if self.recipe == "icm" {
            for f in &self.fields_permille {
                for p in &self.paid_permille {
                    if !d
                        .ladders
                        .iter()
                        .any(|l| l.entries == f[0] && l.paid_permille == p[0])
                    {
                        return Err(format!(
                            "no ladder for {} entries with {} / 1,000 paid",
                            f[0], p[0]
                        ));
                    }
                }
            }
        }
        match (&self.invented, self.recipe == "invented") {
            (Some(i), true) => {
                if i.players_permille.iter().any(|x| !(3..=9).contains(&x[0]))
                    || i.top_weights.len() < 8
                    || i.top_weights.contains(&0)
                {
                    return Err("invented: players 3-9 and at least 8 top_weights".into());
                }
                let known = [
                    "flat",
                    "top_heavy",
                    "satellite",
                    "small_bubble",
                    "winner_take_all",
                ];
                let shapes = [
                    "chip_leader",
                    "micro_stacks",
                    "all_short",
                    "all_deep",
                    "wide",
                ];
                if i.ladders_permille
                    .iter()
                    .any(|l| !known.contains(&l.0.as_str()))
                    || i.shapes_permille
                        .iter()
                        .any(|l| !shapes.contains(&l.0.as_str()))
                {
                    return Err("invented: unknown ladder or shape name".into());
                }
                for l in [&i.live_antes_permille, &i.online_antes_permille] {
                    if l.is_empty()
                        || l.iter()
                            .any(|a| !["none", "bb", "all"].contains(&a.0.as_str()))
                    {
                        return Err("invented: antes are none, bb or all".into());
                    }
                }
            }
            (None, false) => {}
            _ => {
                return Err(
                    "an invented block is for the invented recipe only (and required there)".into(),
                )
            }
        }
        if self.fallback.average_centi[0] == 0
            || self.fallback.average_centi[0] > self.fallback.average_centi[1]
            || self.fallback.spread_permille > 3000
        {
            return Err("fallback average_centi / spread_permille out of range".into());
        }
        Ok(())
    }

    /// The flop, ranges and SPR come from int-v2's code under this draw's seed.
    fn base(&self) -> DrawV2 {
        DrawV2 {
            // (Each spot's own ante is in its tournament, `context`; the shapes drawn here read none of this.)
            stakes: super::drawn::Stakes { sb: self.blinds_milli[0] as f64 / 1000.0, bb: 1.0, ante: super::drawn::Ante { kind: "none".into(), bb: 0.0 } },
            version: "int-v2".into(),
            seed: self.seed,
            class_order: self.class_order.clone(),
            width_bp: self.width_bp,
            capped_permille: self.capped_permille,
            cap_bp: self.cap_bp,
            mixed_from_bp: self.mixed_from_bp,
            noise_permille: self.noise_permille,
            spr_centi: self.spr_centi,
            pot_bb: self.pot_bb,
            combo_noise_permille: self.combo_noise_permille,
            suit_offset_permille: self.suit_offset_permille,
            combo_jitter_permille: self.combo_jitter_permille,
            tournament: None,
        }
    }

    /// The model of a spot with `players_left` of whom `seats` sit at the table.
    fn model(&self, players_left: u64, seats: u64) -> &'static str {
        if self.recipe == "chip" {
            CHIP
        } else if players_left == seats && seats <= 9 {
            MH
        } else {
            MTT
        }
    }

    /// Where a stage's stacks come from and the shape, if the data is not thin.
    fn stack_source(&self, stage: &str, share_left_bp: u64) -> (String, Option<Shape>) {
        let Some(bin) = stack_bin(stage, share_left_bp) else {
            return ("lognormal:no data bin".into(), None);
        };
        match data().ok().and_then(|d| d.shapes.get(bin)) {
            None => (format!("lognormal:no {bin} row"), None),
            Some((_, tours, hands))
                if *tours < self.fallback.min_tournaments || *hands < self.fallback.min_hands =>
            {
                (
                    format!("lognormal:{bin} thin ({tours} tournaments, {hands} hands)"),
                    None,
                )
            }
            Some((s, _, _)) => (format!("field_stacks:{bin}"), Some(s.clone())),
        }
    }

    /// `count` stacks of the others at a stage (hundredths of a bb) and where they came from.
    pub fn others(
        &self,
        rng: &mut IntRng,
        stage: &str,
        share_left_bp: u64,
        count: usize,
    ) -> (Vec<u64>, String) {
        let (source, shape) = self.stack_source(stage, share_left_bp);
        match shape {
            Some(s) => (
                (0..count).map(|_| from_quantiles(rng, &s.q)).collect(),
                source,
            ),
            None => {
                let average = rng.between(
                    self.fallback.average_centi[0],
                    self.fallback.average_centi[1],
                );
                (
                    (0..count)
                        .map(|_| lognormal(rng, average, self.fallback.spread_permille))
                        .collect(),
                    source,
                )
            }
        }
    }

    /// Spot `n`. Call [`DrawV3::check`] once first.
    pub fn draw(&self, n: u64) -> Spot {
        let mut spot = self.base().draw(n);
        let mut rng = IntRng::for_spot(self.seed ^ 0x5EED_0003_1D2C_B3A9, n);
        let eff = spot.spr_centi * self.pot_bb;
        let v3 = if self.recipe == "invented" {
            self.invented_context(&mut rng, eff)
        } else {
            self.regular_context(&mut rng, eff)
        };
        if self.recipe != "chip" {
            let tour = v3.1;
            spot.provenance.tournament_kind = Some(v3.0.stage.clone());
            spot.tour = Some(tour);
        }
        spot.v3 = Some(v3.0);
        spot
    }

    /// The two in the pot: SPR x pot behind, one covers the other by 1 + 2 u1 u2 (int-v2's rule).
    fn pot_players(rng: &mut IntRng, eff: u64) -> [u64; 2] {
        let (a, b) = (rng.below(10_001), rng.below(10_001));
        let cover = 10_000 + 2 * a * b / 10_000;
        let big = eff * cover / 10_000;
        if rng.below(2) == 0 {
            [eff, big]
        } else {
            [big, eff]
        }
    }

    fn regular_context(&self, rng: &mut IntRng, eff: u64) -> (SpotV3, TourV1) {
        let d = data().expect("data checked");
        let live = rng.below(1000) < self.live_permille;
        let venue = if live { &self.live } else { &self.online };
        let stage = pick(rng, &self.stages_permille);
        let field = pick2(rng, &self.fields_permille);
        let paid_permille = pick2(rng, &self.paid_permille);
        let ladder = if self.recipe == "icm" {
            let cands: Vec<&Ladder> = d
                .ladders
                .iter()
                .filter(|l| l.entries == field && l.paid_permille == paid_permille)
                .collect();
            Some(cands[rng.below(cands.len() as u64) as usize])
        } else {
            None
        };
        let paid = ladder
            .map(|l| l.prizes.len() as u64)
            .unwrap_or((field * paid_permille + 500) / 1000);
        let max_seats = pick2(rng, &venue.formats_permille);
        let (lo, hi) = stage_range(&stage, field, paid, max_seats).expect("a known stage");
        let left = if lo == hi {
            lo
        } else {
            log_uniform(rng, lo, hi)
        };
        let seats = if stage == "final_table" || stage == "heads_up" {
            left
        } else {
            let x = rng.below(1000);
            let empty = if x < venue.full_permille {
                0
            } else if x < venue.full_permille + venue.one_empty_permille {
                1
            } else {
                rng.between(2, (max_seats - min_seats(max_seats)).max(2))
            };
            max_seats - empty.min(max_seats - min_seats(max_seats))
        };
        let share_bp = left * 10_000 / field;
        let ante_milli = if live {
            self.live_ante_milli
        } else {
            d.antes[stage.as_str()]
        };
        let behind = Self::pot_players(rng, eff);
        // The others at the table and, when the spot is valued by the whole tournament, everyone at the other tables:
        // the table's stacks come first, so they are the same numbers with or without the rest of the field.
        let model = self.model(left, seats);
        let count = if model == MTT { left } else { seats } as usize - 2;
        let (others, stack_source) = self.others(rng, &stage, share_bp, count);
        let prizes = ladder.map(|l| l.prizes.as_slice());
        let ctx = SpotV3 {
            recipe: self.recipe.clone(),
            recipe_version: self.recipe_version.clone(),
            stage,
            field_size: field,
            places_paid: paid,
            paid_permille,
            min_cash_buyins_centi: self.min_cash_centi,
            players_left: left,
            share_left_bp: share_bp,
            venue: if live { "live" } else { "online" }.into(),
            ante_type: if live { "bb" } else { "all" }.into(),
            ante_milli_bb: ante_milli,
            max_seats,
            seats_taken: seats,
            ladder_id: ladder.map(|l| l.id.clone()),
            ladder_source: ladder.map(|l| l.source.clone()),
            ladder_placeholder: ladder.map(|l| l.placeholder),
            icm_model: model.into(),
            stack_source,
            table_centi: [behind.as_slice(), &others[..seats as usize - 2]].concat(),
            places_to_jump: prizes.map(|p| places_to_jump(p, left)),
            covering: covering(behind),
            bounty_kind: "none".into(),
            bounties_centi: vec![],
        };
        let weights = prizes
            .map(|p| p[..(left as usize).min(p.len())].to_vec())
            .unwrap_or_default();
        (
            ctx.clone(),
            TourV1 {
                kind: ctx.stage.clone(),
                behind_centi: behind,
                others_centi: others,
                payout_weights: weights,
            },
        )
    }

    fn invented_context(&self, rng: &mut IntRng, eff: u64) -> (SpotV3, TourV1) {
        let inv = self.invented.as_ref().expect("checked");
        let live = rng.below(1000) < self.live_permille;
        let ladder_kind = pick(rng, &inv.ladders_permille);
        let (left, prizes): (u64, Vec<u64>) = match ladder_kind.as_str() {
            "small_bubble" => {
                let paid = rng.between(2, 8);
                (paid + 1, inv.top_weights[..paid as usize].to_vec())
            }
            kind => {
                let left = pick2(rng, &inv.players_permille);
                match kind {
                    "winner_take_all" => (left, vec![1]),
                    "flat" => (left, vec![1; rng.between(2, left - 1) as usize]),
                    "satellite" => (
                        left,
                        vec![1; (left - 1 - rng.below(2).min(left - 3)).max(1) as usize],
                    ),
                    _ => {
                        let paid = rng.between(2, left.min(8));
                        (left, (0..paid).map(|i| 1u64 << (paid - 1 - i)).collect())
                    }
                }
            }
        };
        let formats: Vec<u64> = [6u64, 8, 9].into_iter().filter(|&f| f >= left).collect();
        let max_seats = formats[rng.below(formats.len() as u64) as usize];
        let shape = pick(rng, &inv.shapes_permille);
        let (ante_type, ante_milli, _) = pick(
            rng,
            &(if live {
                &inv.live_antes_permille
            } else {
                &inv.online_antes_permille
            })
            .iter()
            .map(|a| (a.clone(), a.2))
            .collect::<Vec<_>>(),
        );
        let behind = Self::pot_players(rng, eff);
        let count = left as usize - 2;
        let (average, spread) = match shape.as_str() {
            "all_short" => (rng.between(300, 1000), 600),
            "all_deep" => (rng.between(8000, 20_000), 600),
            "wide" => (
                rng.between(
                    self.fallback.average_centi[0],
                    self.fallback.average_centi[1],
                ),
                2400,
            ),
            _ => (
                rng.between(
                    self.fallback.average_centi[0],
                    self.fallback.average_centi[1],
                ),
                self.fallback.spread_permille,
            ),
        };
        let mut others: Vec<u64> = (0..count)
            .map(|_| lognormal(rng, average, spread))
            .collect();
        match shape.as_str() {
            // One other stack of 5 to 10 times the average.
            "chip_leader" if count > 0 => others[0] = average * rng.between(5, 10),
            // About half of the others are 1 to 3 bb.
            "micro_stacks" => others.iter_mut().for_each(|s| {
                if rng.below(2) == 0 {
                    *s = rng.between(100, 300);
                }
            }),
            _ => {}
        }
        let ctx = SpotV3 {
            recipe: "invented".into(),
            recipe_version: self.recipe_version.clone(),
            stage: INVENTED_STAGE.into(),
            field_size: left,
            places_paid: prizes.len() as u64,
            paid_permille: 0,
            min_cash_buyins_centi: 0,
            players_left: left,
            share_left_bp: 10_000,
            venue: if live { "live" } else { "online" }.into(),
            ante_type: ante_type.clone(),
            ante_milli_bb: if ante_type == "none" { 0 } else { ante_milli },
            max_seats,
            seats_taken: left,
            ladder_id: Some(format!("invented-{}", ladder_kind.replace('_', "-"))),
            ladder_source: Some(
                "invented by the recipe (deliberately off-shape; not a real payout structure)"
                    .into(),
            ),
            ladder_placeholder: Some(false),
            icm_model: MH.into(),
            stack_source: format!("invented:{shape}"),
            table_centi: [behind.to_vec(), others.clone()].concat(),
            places_to_jump: Some(places_to_jump(&prizes, left)),
            covering: covering(behind),
            bounty_kind: "none".into(),
            bounties_centi: vec![],
        };
        (
            ctx.clone(),
            TourV1 {
                kind: ctx.stage.clone(),
                behind_centi: behind,
                others_centi: others,
                payout_weights: prizes[..(left as usize).min(prizes.len())].to_vec(),
            },
        )
    }
}

fn covering(b: [u64; 2]) -> String {
    match b[0].cmp(&b[1]) {
        std::cmp::Ordering::Greater => "oop",
        std::cmp::Ordering::Less => "ip",
        std::cmp::Ordering::Equal => "equal",
    }
    .into()
}

/// Busts that pay the same as the next one (places to the next pay jump): above the money, the places left above the
/// last paid one; inside it, the run of equal prizes ending at the place `left`.
pub fn places_to_jump(prizes: &[u64], left: u64) -> u64 {
    let paid = prizes.len() as u64;
    if left > paid {
        return left - paid;
    }
    let l = left as usize;
    let mut j = l;
    while j > 1 && prizes[j - 2] == prizes[l - 1] {
        j -= 1;
    }
    (l - j + 1) as u64
}

impl SpotV3 {
    /// The rules every spot keeps; a record that breaks one is refused.
    pub fn check(&self, table_players: usize) -> Result<(), String> {
        let bad = |s: String| Err(format!("context: {s}"));
        if !["icm", "chip", "invented"].contains(&self.recipe.as_str())
            || self.recipe_version.is_empty()
        {
            return bad(format!(
                "recipe {:?} / version {:?}",
                self.recipe, self.recipe_version
            ));
        }
        if !["live", "online"].contains(&self.venue.as_str()) {
            return bad(format!("venue {:?}", self.venue));
        }
        if self.seats_taken < 2
            || self.seats_taken > self.max_seats
            || self.seats_taken > self.players_left
            || self.table_centi.len() as u64 != self.seats_taken
            || table_players as u64 != self.seats_taken
        {
            return bad(format!(
                "{} seats taken of {} max, {} players left, {} stacks",
                self.seats_taken,
                self.max_seats,
                self.players_left,
                self.table_centi.len()
            ));
        }
        if self.table_centi.contains(&0)
            || (self.bounty_kind == "none") != self.bounties_centi.is_empty()
        {
            return bad(
                "stacks must be positive; bounties are empty exactly when the kind is none".into(),
            );
        }
        if self.field_size == 0
            || self.players_left == 0
            || self.players_left > self.field_size
            || self.share_left_bp != self.players_left * 10_000 / self.field_size
        {
            return bad(format!(
                "{} of {} left is not {} / 10,000",
                self.players_left, self.field_size, self.share_left_bp
            ));
        }
        match (
            self.ante_type.as_str(),
            self.venue.as_str(),
            self.recipe.as_str(),
        ) {
            ("bb", "live", _) | ("all", "online", _) | ("none", _, "invented") => {}
            (t, v, _) => return bad(format!("ante type {t:?} does not match a {v} event")),
        }
        if self.ante_type == "none" && self.ante_milli_bb != 0 || self.ante_milli_bb > 4000 {
            return bad(format!("ante size {} / 1,000 bb", self.ante_milli_bb));
        }
        if self.recipe == "chip" {
            if self.icm_model != CHIP || self.ladder_id.is_some() || self.places_to_jump.is_some() {
                return bad("a chip spot has no ladder and the chip-ev model".into());
            }
        } else if self.ladder_id.is_none()
            || self.ladder_source.is_none()
            || self.ladder_placeholder.is_none()
            || ![MH, MTT].contains(&self.icm_model.as_str())
        {
            return bad("an ICM spot names its ladder, source and model".into());
        }
        if self.icm_model == MH && self.players_left != self.seats_taken {
            return bad("Malmuth-Harville values only a table that is the whole field left".into());
        }
        if self.recipe != "invented" {
            let Some((lo, hi)) = stage_range(
                &self.stage,
                self.field_size,
                self.places_paid,
                self.max_seats,
            ) else {
                return bad(format!("stage {:?}", self.stage));
            };
            if !(lo..=hi).contains(&self.players_left) {
                return bad(format!(
                    "{} players left is outside the {} stage ({lo}-{hi} of {} entries, {} paid)",
                    self.players_left, self.stage, self.field_size, self.places_paid
                ));
            }
            if self.stage != "final_table"
                && self.stage != "heads_up"
                && self.seats_taken < min_seats(self.max_seats)
            {
                return bad(format!(
                    "{} seats taken is below the {}-max floor",
                    self.seats_taken, self.max_seats
                ));
            }
        } else if self.stage != INVENTED_STAGE || self.field_size != self.players_left {
            return bad("an invented spot is its own tournament".into());
        }
        Ok(())
    }
}
