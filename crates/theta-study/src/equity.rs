//! The `equity` argument of `nash` and `postflop_solve` (one vocabulary preflop and postflop): how final stacks are
//! valued (chip EV with rake, ICM, MTT ICM, satellites, FGS; bounties) and its conversion into theta-preflop's
//! `EquityModel`. Moved here from theta-api's `nash` in refactor phase 6, so that the postflop sessions take the same
//! argument without theta-api.

use serde::Deserialize;
use serde_json::{json, Value};
use theta_runtime::warnings::Warning;
use theta_preflop::betting::{AnteType, Rake, RakeType};
use theta_preflop::nash::{Bounty, EquityModel};

#[derive(Deserialize)]
#[serde(tag = "model", rename_all = "snake_case", deny_unknown_fields)]
pub enum EquityArgs {
    ChipEv {
        #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
        rake: Option<RakeArgs>,
    },
    Icm {
        payouts: Vec<f64>,
        #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
        bounty: Option<BountyArgs>,
    },
    MttIcm {
        payouts: Vec<f64>,
        other_stacks: Vec<f64>,
        #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
        bounty: Option<BountyArgs>,
        #[serde(default)]
        other_bounty: f64,
        #[serde(default)]
        method: MttMethodArg,
    },
    /// A satellite: flat seat prizes (theta_preflop::satellite::payouts), ICM of the table or the field.
    Satellite {
        seats: usize,
        seat_value: f64,
        #[serde(default)]
        extra: Vec<f64>,
        #[serde(default)]
        other_stacks: Option<Vec<f64>>,
        #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
        bounty: Option<BountyArgs>,
        #[serde(default)]
        other_bounty: f64,
        #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
        milestone: Option<MilestoneArgs>,
    },
    Fgs {
        payouts: Vec<f64>,
        /// Hands simulated; none: the depth rules by the number of players (`fgs_depth`).
        #[serde(default)]
        depth: Option<usize>,
        #[serde(default = "default_depth_3way")]
        depth_3way: usize,
        #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
        next_level: Option<NextLevelArgs>,
        #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
        bounty: Option<BountyArgs>,
        /// HRC's "Auto Depth" with other rules than its own; they win over `depth`.
        #[serde(default)]
        depth_rules: Option<String>,
    },
    /// Tournament continuation values (experiment E1, theta_preflop::continuation).
    Continuation {
        payouts: Vec<f64>,
        #[serde(default)]
        players: usize,
        #[serde(default)]
        steps: usize,
        #[serde(default)]
        max_active: usize,
    },
}

/// How tournament ICM is computed (`method` of `mtt_icm`).
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MttMethodArg {
    #[default]
    Auto,
    Hrc,
    De,
}

pub fn default_depth_3way() -> usize {
    crate::defaults::now().fgs_depth_3way
}

/// The FGS depth of an `equity` argument at a table of `players`: `depth_rules` if given, else `depth`, else HRC's
/// default rules ("Auto Depth": 2 to 4 players 3 hands ahead, 5 to 7 players 2, more players 1).
pub fn fgs_depth(depth: Option<usize>, rules: Option<&str>, players: usize) -> Result<usize, String> {
    let rules = match (rules, depth) {
        (None, Some(depth)) => return Ok(depth),
        (rules, _) => theta_hrc::fgsdepth::rules_of(rules.unwrap_or(crate::defaults::now().fgs_depth))?,
    };
    let (depth, _) = theta_hrc::fgsdepth::depth_for(&rules, players);
    usize::try_from(depth).map_err(|_| format!("the depth rules give a depth of {depth}"))
}

/// Who posts the ante (`ante_type` of `nash` and of every postflop spot).
#[derive(Deserialize, serde::Serialize, Default, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnteKind {
    #[default]
    Regular,
    BbAnteFirst,
    BbBlindFirst,
}

impl From<AnteKind> for AnteType {
    fn from(kind: AnteKind) -> Self {
        match kind {
            AnteKind::Regular => AnteType::Regular,
            AnteKind::BbAnteFirst => AnteType::BigBlindAnteFirst,
            AnteKind::BbBlindFirst => AnteType::BigBlindBlindFirst,
        }
    }
}

/// The players at the table of a solving call: `nash`'s `stacks`, the 3-way solver's `table_stacks` or a spot's
/// `table.table_stacks`, else a spot's two players and `table.other_stacks` (as `spots::icm::Payoffs::new` counts them:
/// a seat without chips is no player).
fn table_players(args: &Value) -> usize {
    let len = |v: &Value| v.as_array().map(Vec::len);
    let seats = || [&args["table_stacks"], &args["table"]["table_stacks"]].into_iter().find_map(|v| len(v).filter(|n| *n > 0));
    let given = len(&args["stacks"]).or_else(seats);
    let others = || args["table"]["other_stacks"].as_array().map_or(0, |s| s.iter().filter(|s| s.as_f64() > Some(0.0)).count());
    given.unwrap_or_else(|| 2 + others())
}

/// The FGS `equity` of a call's arguments or, in a report's, of its `spot`, with the players at that table.
fn fgs_equity(args: &mut Value) -> Option<(&mut serde_json::Map<String, Value>, usize)> {
    let args = if args["equity"].is_null() && args["spot"].is_object() { &mut args["spot"] } else { args };
    let players = table_players(args);
    let equity = args.get_mut("equity")?.as_object_mut()?;
    (equity.get("model").and_then(Value::as_str) == Some("fgs")).then_some((equity, players))
}

/// Writes the FGS depth these arguments mean as `depth` (and drops `depth_rules`): for files, which must open with the
/// depth they were solved with whatever the default becomes, and for the cache's key, where the same depth said in
/// different ways is one question. Arguments the solver refuses stay as they are.
pub fn name_fgs_depth(args: &mut Value) {
    let Some((equity, players)) = fgs_equity(args) else { return };
    let get = |k: &str| equity.get(k).filter(|v| !v.is_null());
    let depth = match get("depth") {
        None => None,
        Some(d) => match d.as_u64().or_else(|| d.as_f64().filter(|d| *d >= 0.0 && d.fract() == 0.0).map(|d| d as u64)) {
            Some(d) => Some(d as usize),
            None => return,
        },
    };
    let rules = match get("depth_rules") {
        None => None,
        Some(Value::String(rules)) => Some(rules.as_str()),
        Some(_) => return,
    };
    if let Ok(depth) = fgs_depth(depth, rules, players) {
        equity.insert("depth".into(), json!(depth));
        equity.remove("depth_rules");
    }
}

/// A call's `equity` for a file, with the FGS depth it is solved with at this table: `stacks`, under the name the call has them.
pub fn with_fgs_depth(equity: &Option<Value>, (name, stacks): (&str, Value)) -> Option<Value> {
    let mut args = json!({"equity": equity.as_ref()?, name: stacks});
    name_fgs_depth(&mut args);
    args.as_object_mut()?.remove("equity")
}

/// The rake a call names under `equity`; none where it names none there, or one that its reader refuses.
pub fn rake_of(equity: &Value) -> Option<crate::spots::RakeArgs> {
    #[derive(Deserialize)]
    struct Raked {
        rake: Option<crate::spots::RakeArgs>,
    }
    Raked::deserialize(equity).ok()?.rake
}

/// Refuses the arguments of a file that do not name the FGS depth it was solved with, as every file does ([`name_fgs_depth`]): today's default would be a guess.
pub fn saved_fgs_depth(args: &mut Value) -> Result<(), String> {
    let named = |k: &str, equity: &serde_json::Map<String, Value>| equity.get(k).is_some_and(|v| !v.is_null());
    match fgs_equity(args) {
        Some((equity, _)) if !named("depth", equity) || named("depth_rules", equity) => {
            Err(theta_runtime::fault::said::file_version(Some(false)).text("saved by an earlier Theta, before files named the FGS depth they were solved with: solve it again"))
        }
        _ => Ok(()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NextLevelArgs {
    pub at_depth: usize,
    pub big_blind: f64,
    pub small_blind: f64,
    /// To be given (`spots::blinds::ante_is_said`).
    #[serde(default)]
    pub ante: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MilestoneArgs {
    pub target: f64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum BountyArgs {
    Knockout { amount: f64 },
    Progressive { bounties: Vec<f64>, #[serde(default = "default_factor")] factor: f64 },
}

pub fn default_factor() -> f64 {
    crate::defaults::now().bounty_factor
}

impl EquityArgs {
    /// The `equity` argument of a call, by its reader's words.
    pub fn read(v: &Value) -> Result<EquityArgs, String> {
        theta_runtime::objects::one(v).map_err(|e: serde_json::Error| format!("equity: invalid arguments: {e}"))
    }

    /// Refuses the `equity` of a file that no solve could read, or that leaves its FGS depth to the default of the day.
    pub fn check(v: &Value) -> Result<(), String> {
        match theta_runtime::words::part::<EquityArgs>(v)? {
            EquityArgs::Fgs { depth: None, .. } => Err("missing field `depth`".into()),
            _ => Ok(()),
        }
    }

    /// The amounts of chips the engine keeps in whole units (stacks elsewhere and a milestone's target are numbers, and
    /// rounded nowhere).
    pub fn amounts(&self) -> Vec<(String, f64)> {
        match self {
            EquityArgs::ChipEv { rake: Some(rake) } => vec![("rake.cap".into(), rake.cap)],
            EquityArgs::Fgs { next_level: Some(l), .. } => vec![
                ("next_level.big_blind".into(), l.big_blind),
                ("next_level.small_blind".into(), l.small_blind),
                ("next_level.ante".into(), l.ante.unwrap_or(0.0)),
            ],
            _ => Vec::new(),
        }
    }

    /// Whether the model plays the next hands, with this hand's blinds and ante.
    pub fn plays_next_hands(&self) -> bool {
        matches!(self, EquityArgs::Fgs { .. } | EquityArgs::Continuation { .. })
    }

    /// The ante of FGS's raised level: None without such a level, Some(None) where it does not say.
    pub fn raised_ante(&self) -> Option<Option<f64>> {
        match self {
            EquityArgs::Fgs { next_level: Some(l), .. } => Some(l.ante),
            _ => None,
        }
    }

    /// The engine's equity model for these arguments, for a hand of `players` counted in `grain`.
    pub fn into_model(self, players: usize, grain: Grain) -> Result<EquityModel, String> {
        Ok(match self {
            EquityArgs::Icm { payouts, bounty } => {
                check_payouts(&payouts)?;
                check_bounty(&bounty, 0.0)?;
                EquityModel::Icm { payouts, bounty: bounty.map(Into::into) }
            }
            EquityArgs::MttIcm { payouts, other_stacks, bounty, other_bounty, method } => {
                check_payouts(&payouts)?;
                check_bounty(&bounty, other_bounty)?;
                let method = match method {
                    MttMethodArg::Auto => crate::defaults::now().mtt_method,
                    MttMethodArg::Hrc => theta_preflop::mtt_de::MttMethod::Hrc,
                    MttMethodArg::De => theta_preflop::mtt_de::MttMethod::De,
                };
                EquityModel::MttIcm {
                    payouts,
                    other_stacks: other_stacks.into_iter().map(|s| grain.inner(s)).collect(),
                    bounty: bounty.map(Into::into),
                    other_bounty,
                    method,
                }
            }
            EquityArgs::Satellite { seats, seat_value, extra, other_stacks, bounty, other_bounty, milestone } => {
                if seats > 1_000_000 {
                    return Err("a satellite has at most a million seats".into());
                }
                check_bounty(&bounty, other_bounty)?;
                if let Some(MilestoneArgs { target }) = milestone {
                    if !(target.is_finite() && target > 0.0) {
                        return Err("milestone.target must be a positive number of chips".into());
                    }
                    if other_stacks.is_some() || bounty.is_some() {
                        return Err("a milestone satellite takes seats, seat_value, extra and milestone only (no other_stacks or bounty yet)".into());
                    }
                    return Ok(EquityModel::Milestone { seats, seat_value, extra, target: grain.inner(target) });
                }
                let payouts = theta_preflop::satellite::payouts(seats, seat_value, &extra);
                check_payouts(&payouts)?;
                match other_stacks {
                    Some(other_stacks) => {
                        if other_stacks.iter().any(|s| !s.is_finite() || *s <= 0.0) {
                            return Err(theta_runtime::fault::said::other_stacks("equity.other_stacks").text("other_stacks must be positive numbers"));
                        }
                        EquityModel::MttIcm {
                            payouts,
                            other_stacks: other_stacks.into_iter().map(|s| grain.inner(s)).collect(),
                            bounty: bounty.map(Into::into),
                            other_bounty,
                            method: crate::defaults::now().mtt_method,
                        }
                    }
                    None => EquityModel::Icm { payouts, bounty: bounty.map(Into::into) },
                }
            }
            EquityArgs::Fgs { payouts, depth, depth_3way, next_level, bounty, depth_rules } => {
                check_payouts(&payouts)?;
                let depth = fgs_depth(depth, depth_rules.as_deref(), players)?;
                check_bounty(&bounty, 0.0)?;
                let next_level = next_level
                    .map(|l| {
                        check_table(&[], l.big_blind, l.small_blind, l.ante.unwrap_or(0.0), 0.0, grain).map_err(|e| format!("next_level: {e}"))?;
                        Ok::<_, String>(theta_preflop::fgs::NextLevel {
                            at_depth: l.at_depth,
                            big_blind: grain.units(l.big_blind),
                            small_blind: grain.units(l.small_blind),
                            ante: grain.units(l.ante.unwrap_or(0.0)),
                        })
                    })
                    .transpose()?;
                EquityModel::Fgs { payouts, bounty: bounty.map(Into::into), depth, depth_3way, next_level }
            }
            EquityArgs::Continuation { payouts, players, steps, max_active } => {
                check_payouts(&payouts)?;
                EquityModel::Continuation {
                    payouts,
                    options: theta_preflop::continuation::Options { players, steps: if steps == 0 { crate::defaults::now().continuation_steps } else { steps }, max_active },
                    table: Default::default(),
                }
            }
            EquityArgs::ChipEv { rake } => EquityModel::ChipEv {
                rake: rake
                    .map(|r| {
                        if !(0.0..=1.0).contains(&r.fraction) || !r.cap.is_finite() || r.cap < 0.0 {
                            return Err("rake needs a fraction between 0 and 1 and a cap of at least 0".to_string());
                        }
                        if r.cap > 0.0 && grain.units(r.cap) == 0 {
                            return Err(format!("rake.cap: {} is less than {} of a chip, the smallest amount this hand can hold", r.cap, grain.smallest()));
                        }
                        Ok(r)
                    })
                    .transpose()?
                    .map(|r| Rake {
                    fraction: r.fraction,
                    cap: grain.units(r.cap),
                    kind: match r.kind {
                        RakeKind::NoFlopNoDrop => RakeType::NoFlopNoDrop,
                        RakeKind::GgNetwork => RakeType::GgNetwork,
                        RakeKind::Full => RakeType::Full,
                    },
                }),
            },
        })
    }
}

impl Default for EquityArgs {
    fn default() -> Self {
        EquityArgs::ChipEv { rake: None }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RakeArgs {
    pub fraction: f64,
    pub cap: f64,
    #[serde(default, rename = "type")]
    pub kind: RakeKind,
}

#[derive(Deserialize, serde::Serialize, Default, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum RakeKind {
    /// No rake unless there is a showdown.
    NoFlopNoDrop,
    /// Without a showdown, only re-raised pots are raked.
    GgNetwork,
    #[default]
    Full,
}

/// Payouts as the equity models take them: at least one, none negative.
pub fn check_payouts(payouts: &[f64]) -> Result<(), String> {
    if payouts.is_empty() || payouts.iter().any(|p| !p.is_finite() || *p < 0.0) {
        return Err(theta_runtime::fault::said::payouts("equity.payouts").text("payouts must be non-negative numbers"));
    }
    Ok(())
}

impl From<BountyArgs> for Bounty {
    fn from(b: BountyArgs) -> Self {
        match b {
            BountyArgs::Knockout { amount } => Bounty::Knockout(amount),
            BountyArgs::Progressive { bounties, factor } => Bounty::Progressive { bounties, factor },
        }
    }
}

/// The largest amount of chips taken ([`theta_preflop::grain`]).
pub use theta_preflop::grain::{Grain, MOST_CHIPS};

/// What the pot is worth to `player` under a tournament's payoffs, before and after the flop: what he has with it won, less what he has on average with it
/// won by one of the others; at least a trillionth of what he holds (`MIN_POT_WORTH`, as `spots::icm::Payoffs::pot_value`: below it equities have no
/// digits of the pot), so that a pot worth nothing, where every place pays the same, still divides. `won_by`: of each player who can win it, his place and what everyone then has. None: nobody else can win it.
pub fn pot_swing(player: usize, won_by: &[(usize, Vec<f64>)]) -> Option<f64> {
    let own = |takes_it: bool| won_by.iter().filter(move |(winner, _)| (*winner == player) == takes_it).map(|(_, equities)| equities[player]);
    let lost: Vec<f64> = own(false).collect();
    let held = own(true).next()?;
    let swing = held - lost.iter().sum::<f64>() / lost.len() as f64;
    swing.is_finite().then(|| swing.max(theta_postflop::realize::MIN_POT_WORTH * held.abs()))
}

/// What chip-scaled tournament equity (CSTE, `theta_preflop::evunits`) is made of: every chip in play, and the prizes left for the players still
/// in, without the bounties. `at_table`: the chips of the table's `players`, in the stacks and in the pot. `None`: a model without a plain
/// ladder (chip EV, a satellite with a target stack).
pub fn chips_and_prizes(model: &EquityModel, grain: Grain, at_table: f64, players: usize) -> Option<Result<(f64, f64), String>> {
    let (payouts, elsewhere): (&[f64], &[f64]) = match model {
        EquityModel::Icm { payouts, .. } | EquityModel::Fgs { payouts, .. } | EquityModel::Continuation { payouts, .. } => (payouts, &[]),
        EquityModel::MttIcm { payouts, other_stacks, .. } => (payouts, other_stacks),
        EquityModel::ChipEv { .. } | EquityModel::Milestone { .. } => return None,
    };
    // In whole units: doubles added up would give one hand in two sizes of chips two sums (67.64250000000001 and 6764.25).
    let chips = grain.chips(grain.units(at_table) + elsewhere.iter().map(|&stack| grain.units(grain.outer(stack))).sum::<i64>());
    Some(theta_preflop::evunits::prizes_left(payouts, players + elsewhere.len()).map(|prizes| (chips, prizes)))
}

/// `chips` as an amount of a hand (0 or more) counted in `grain`: a number the engine can count.
pub fn amount(name: &str, chips: f64, grain: Grain) -> Result<i64, String> {
    if !chips.is_finite() || chips < 0.0 {
        return Err(format!("{name} must be a finite number of chips, 0 or more"));
    }
    if chips >= MOST_CHIPS {
        return Err(format!("{name}: {chips} chips are too many (below 1e13)"));
    }
    if chips > 0.0 && grain.units(chips) == 0 {
        return Err(format!("{name}: {chips} is less than {} of a chip, the smallest amount this hand can hold; give amounts in chips", grain.smallest()));
    }
    Ok(grain.units(chips))
}

/// The grain of a new hand with these amounts of chips and this big blind (None: nobody named one), [`Grain::for_hand`].
pub fn grain_of(amounts: &[(String, f64)], big_blind: Option<f64>) -> Grain {
    let big_blind = big_blind.filter(|b| b.is_finite() && *b > 0.0);
    Grain::for_hand(&amounts.iter().map(|a| a.1).filter(|x| x.is_finite()).collect::<Vec<_>>(), big_blind)
}

/// `parts_of_a_chip` of a call: how finely its hand is counted, instead of a new hand's choice ([`grain_of`]). A file's hand is solved again so.
pub fn parts_given<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Grain>, D::Error> {
    let Some(parts) = Option::<i64>::deserialize(d)? else { return Ok(None) };
    Grain::of_parts(parts).map(Some).ok_or_else(|| serde::de::Error::custom(format!("parts_of_a_chip {parts}: 100, 10000 or 1000000")))
}

/// What the settings that a file gives back say as `parts_of_a_chip`: nothing where a new hand of them (`new`) is counted as the file's (`solved`).
pub fn parts_of_a_file(solved: Grain, new: Grain) -> Option<Value> {
    (solved != new).then(|| solved.per_chip().into())
}

/// Into the settings of a spot that a file gives back: how finely it was counted (`solved`), where a new call of them would be counted otherwise
/// (`new`). Under chip EV between two players there is none.
pub fn put_parts_back(settings: &mut Value, solved: Option<Grain>, new: impl Fn(&Value) -> Grain) {
    let parts = solved.and_then(|g| parts_of_a_file(g, new(settings)));
    if let Some((m, parts)) = settings.as_object_mut().zip(parts) {
        m.insert("parts_of_a_chip".into(), parts);
    }
}

pub fn parts_schema() -> Value {
    let smallest = theta_preflop::grain::SMALLEST_OF_BIG_BLIND;
    serde_json::json!({"type": "integer", "enum": Grain::ALL.map(Grain::per_chip), "description": format!("How finely chips are counted: parts of a chip. Left out, a hand is counted in the coarsest of these that holds its amounts and is at most {smallest} of the big blind. The settings of a file name it where the file's hand was counted otherwise, so that it is solved again as it was.")})
}

/// The amounts of a table by name, as the checks and the warnings call them.
pub fn table_amounts(stacks: &[f64], big_blind: f64, small_blind: f64, ante: f64, splash: f64) -> Vec<(String, f64)> {
    let table = [("big_blind", big_blind), ("small_blind", small_blind), ("ante", ante), ("splash", splash)];
    table.into_iter().map(|(name, x)| (name.to_string(), x)).chain(stacks.iter().enumerate().map(|(i, &s)| (format!("stacks[{i}]"), s))).collect()
}

/// The amounts of a table before a hand is set up from them ([`amount`] of each): positive stacks and big blind, a small
/// blind no larger than the big blind, at most ten players.
pub fn check_table(stacks: &[f64], big_blind: f64, small_blind: f64, ante: f64, splash: f64, grain: Grain) -> Result<(), String> {
    use theta_runtime::fault::said;
    if stacks.len() > 10 {
        return Err(said::players().text(format!("stacks: {} players are too many (2 to 10)", stacks.len())));
    }
    for (i, &s) in stacks.iter().enumerate() {
        let n = amount(&format!("stacks[{i}]"), s, grain).map_err(|e| if s > 0.0 { e } else { said::seat_stacks().text(e) })?;
        if n == 0 {
            return Err(said::seat_stacks().text(format!("stacks[{i}] must be a positive number of chips")));
        }
    }
    let blind = |name: &str, x: f64| amount(name, x, grain).map_err(|e| if x > 0.0 { e } else { said::blinds(name).text(e) });
    let (bb, sb) = (blind("big_blind", big_blind)?, blind("small_blind", small_blind)?);
    if bb == 0 {
        return Err(said::blinds("big_blind").text("big_blind must be a positive number of chips"));
    }
    if sb > bb {
        return Err(said::small_over_big().text(format!("small_blind ({small_blind}) is larger than big_blind ({big_blind})")));
    }
    blind("ante", ante)?;
    amount("splash", splash, grain)?;
    Ok(())
}

/// The [`roundings`] as an answer's warnings.
pub fn rounding_warnings(amounts: &[(String, f64)], grain: Grain) -> Vec<Warning> {
    roundings(amounts, grain).into_iter().map(|message| Warning { code: "amount_rounded", message }).collect()
}

/// A warning for each amount that `grain` cannot hold: the hand is played with the nearest one.
pub(crate) fn roundings(amounts: &[(String, f64)], grain: Grain) -> Vec<String> {
    amounts
        .iter()
        .filter_map(|(name, x)| {
            let kept = grain.rounded(*x)?;
            Some(format!("{name}: {x} was played as {kept}. The finest amount is a millionth of a chip, less with very large stacks."))
        })
        .collect()
}

fn check_bounty(bounty: &Option<BountyArgs>, other: f64) -> Result<(), String> {
    let bad = |x: f64| !x.is_finite() || x < 0.0;
    let wrong = match bounty {
        None => false,
        Some(BountyArgs::Knockout { amount }) => bad(*amount),
        Some(BountyArgs::Progressive { bounties, .. }) => bounties.iter().any(|&b| bad(b)),
    };
    if wrong || bad(other) {
        return Err("bounties must be non-negative numbers".into());
    }
    Ok(())
}

/// The JSON schema of the `equity` argument (`nash`'s, and `postflop_solve`'s through the postflop sessions).
pub fn schema() -> Value {
    let bounty = json!({
        "description": "Bounty tournament. Bounties are in the same unit as the payouts.",
        "oneOf": [
            {
                "type": "object", "additionalProperties": false, "required": ["type", "amount"],
                "properties": {
                    "type": {"const": "knockout"},
                    "amount": {"type": "number", "description": "Bounty on every player, paid in full to whoever busts them."}
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["type", "bounties"],
                "properties": {
                    "type": {"const": "progressive"},
                    "bounties": {"type": "array", "items": {"type": "number"}, "description": "Current bounty on each player, in seat order."},
                    "factor": {"type": "number", "default": 0.5, "description": "Share of a busted player's bounty paid out; the rest goes onto the winner's bounty."}
                }
            }
        ]
    });
    json!({
        "description": "How final stacks are valued. Default is chip EV without rake.",
        "default": {"model": "chip_ev"},
        "oneOf": [
            {
                "type": "object", "additionalProperties": false, "required": ["model"],
                "properties": {
                    "model": {"const": "chip_ev"},
                    "rake": {
                        "type": "object", "additionalProperties": false, "required": ["fraction", "cap"],
                        "properties": {
                            "fraction": {"type": "number", "minimum": 0, "exclusiveMaximum": 1, "description": "Share of the pot, e.g. 0.05."},
                            "cap": {"type": "number", "description": "Largest rake per hand, in chips."},
                            "type": {
                                "enum": ["no_flop_no_drop", "gg_network", "full"], "default": "full",
                                "description": "Which pots without a showdown are raked."
                            }
                        }
                    }
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["model", "seats", "seat_value"],
                "description": "A satellite: the top seats places each win a seat worth seat_value, then extra \
                                (bubble cash, best first). ICM with those flat prizes: of this table, or with \
                                other_stacks of the whole field (as mtt_icm).",
                "properties": {
                    "model": {"const": "satellite"},
                    "seats": {"type": "integer", "minimum": 1, "description": "Places that win a seat."},
                    "seat_value": {"type": "number"},
                    "extra": {"type": "array", "items": {"type": "number"}, "default": []},
                    "other_stacks": {"type": "array", "items": {"type": "number", "exclusiveMinimum": 0}, "description": "Stacks at the other tables: the whole field (mtt_icm)."},
                    "bounty": bounty,
                    "other_bounty": {"type": "number", "default": 0},
                    "milestone": {"type": "object", "additionalProperties": false, "required": ["target"],
                                  "description": "A milestone (American) satellite: a stack reaching target chips (in chips, like stacks) wins a seat at once and leaves; the seats left go to the others under ICM.",
                                  "properties": {"target": {"type": "number", "exclusiveMinimum": 0}}}
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["model", "payouts", "other_stacks"],
                "description": "ICM for one table of a larger tournament.",
                "properties": {
                    "model": {"const": "mtt_icm"},
                    "payouts": {"type": "array", "items": {"type": "number"}, "description": "All prizes from first place down."},
                    "other_stacks": {"type": "array", "items": {"type": "number", "exclusiveMinimum": 0}, "description": "Stacks of the players at the other tables, in chips."},
                    "bounty": bounty,
                    "other_bounty": {"type": "number", "default": 0, "description": "With a progressive bounty: average bounty on the players at the other tables."},
                    "method": {"enum": ["auto", "hrc", "de"], "default": "auto", "description": "\"auto\": DE-ICM with more than 20 players left in all (this table and the others), HRC's exact integral with 20 or fewer. \"hrc\": HRC's computation (exact integral up to 99 players at other tables, a skewed normal approximation from 100), which reproduces HRC. \"de\": DE-ICM (Inariba 2026, arXiv:2610.06028) at any size: accurate to about 1e-11 of the prize pool and about ten times faster per value in large fields, but not HRC's numbers. \"auto\" is decided anew for every solve; \"hrc\" and \"de\" stay, whatever the field. A saved hand names the method it was solved with and whether it was automatic (HRC passes over both); going on with it keeps the method."}
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["model", "payouts"],
                "description": "Tournament continuation values (experiment E1, results/experiments_2026-12-14.md): \
                                the stacks after the hand are valued by solving the rest of the tournament \
                                (push/fold at these blinds and ante, value iteration over a grid of stacks) for \
                                the last 2 to 4 players instead of the ICM formula; with more players left, ICM. \
                                The table is solved when the hand is (about a minute for 3 players on 11 cores) \
                                and kept for this process. Better than ICM and FGS when evaluated in that model.",
                "properties": {
                    "model": {"const": "continuation"},
                    "payouts": {"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down."},
                    "players": {"type": "integer", "minimum": 2, "maximum": 4, "description": "Most players solved (default: the players at the table, at most 3; 4 takes much longer)."},
                    "steps": {"type": "integer", "minimum": 6, "maximum": 400, "default": 60, "description": "Grid steps of the chips in play with 3 players (heads-up 8/3 as many, 4 players 24); stacks between grid points are interpolated."},
                    "max_active": {"type": "integer", "minimum": 2, "maximum": 3, "default": 2, "description": "Players in a pot in the solved future hands (2: about 10x faster, a third player folds after a jam and a call)."}
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["model", "payouts"],
                "description": "Future Game Simulation: ICM after playing out the next hands with approximate \
                                strategies, so that upcoming blinds are accounted for. Slower with each level of depth.",
                "properties": {
                    "model": {"const": "fgs"},
                    "payouts": {"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down."},
                    "depth": {"type": "integer", "minimum": 0, "maximum": 20, "description": "Number of future hands simulated, 0 to 20 (0: ICM on the end states). Left out: automatic by the number of players at the table, as in HRC (2 to 4 players: 3, 5 to 7: 2, more: 1). Each level multiplies the work: deep depths with many players can take very long; a job can be cancelled."},
                    "depth_3way": {"type": "integer", "default": 1, "description": "Three-way pots are followed up only while the depth is below this."},
                    "depth_rules": {
                        "type": "string",
                        "description": "Your own rules for the automatic depth, used instead of depth. \"auto\" (the same as giving \
                                        neither) uses HRC's default rules (2 to 4 players: 3, 5 to 7: 2, \
                                        otherwise 1); or give rules as \"min players,max players,depth;..\", the first \
                                        that matches counts (see the fgs_depth operation)."
                    },
                    "next_level": {
                        "type": "object", "additionalProperties": false, "required": ["at_depth", "big_blind", "small_blind", "ante"],
                        "description": "Blinds go up for the simulated hands from this depth on.",
                        "properties": {
                            "at_depth": {"type": "integer", "minimum": 1, "description": "The future hand (1: the next one) from which these blinds count."},
                            "big_blind": {"type": "number"}, "small_blind": {"type": "number"}, "ante": {"type": "number", "minimum": 0, "description": "0: none. Above 0, the call's ante_type says who posts it, also where the ante of this hand is 0."}
                        }
                    },
                    "bounty": bounty
                }
            },
            {
                "type": "object", "additionalProperties": false, "required": ["model", "payouts"],
                "properties": {
                    "model": {"const": "icm"},
                    "payouts": {"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down."},
                    "bounty": bounty
                }
            }
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a call says of the other tables' bounty and of a satellite's extra prizes is in the model that is solved, with two players and with more.
    #[test]
    fn a_calls_prizes_and_bounties_reach_the_model() {
        let model = |v: Value| crate::parse::<EquityArgs>(&v).unwrap().into_model(3, Grain::ONE).unwrap();
        let bounty = json!({"type": "progressive", "bounties": [1, 2, 3], "factor": 0.25});
        let EquityModel::MttIcm { other_bounty, bounty: Some(Bounty::Progressive { bounties, factor }), .. } =
            model(json!({"model": "mtt_icm", "payouts": [50, 30], "other_stacks": [30], "bounty": bounty, "other_bounty": 3}))
        else {
            panic!("mtt_icm")
        };
        assert_eq!((other_bounty, bounties, factor), (3.0, vec![1.0, 2.0, 3.0], 0.25));
        let seats = json!({"model": "satellite", "seats": 2, "seat_value": 100, "extra": [20]});
        let EquityModel::Icm { payouts, .. } = model(seats.clone()) else { panic!("satellite") };
        assert_eq!(payouts, [100.0, 100.0, 20.0]);
        let mut field = seats;
        field["other_stacks"] = json!([30]);
        let EquityModel::MttIcm { payouts, .. } = model(field) else { panic!("satellite of a field") };
        assert_eq!(payouts, [100.0, 100.0, 20.0]);
    }

    /// The two kinds of big blind ante differ only for a big blind who cannot pay both, so few results show a mix-up.
    #[test]
    fn each_kind_of_ante_is_its_own() {
        for (name, kind) in [("regular", AnteType::Regular), ("bb_ante_first", AnteType::BigBlindAnteFirst), ("bb_blind_first", AnteType::BigBlindBlindFirst)] {
            let parsed: AnteKind = serde_json::from_value(json!(name)).unwrap();
            assert_eq!(AnteType::from(parsed), kind, "{name}");
        }
        assert_eq!(AnteType::from(AnteKind::default()), AnteType::Regular);
    }
}
