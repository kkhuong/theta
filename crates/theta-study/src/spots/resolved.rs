//! What a 2-way spot is built from, with everything filled in: [`Inputs`]. [`of`] makes it from a call and is the only place that asks
//! `crate::defaults`; [`set_tree`], [`Inputs::payoffs`], `rake` and `bunching` are what `build_and_solve` builds from, and ask nothing. A solve goes through
//! both, a file holds the `Inputs` and goes through the second alone: so a file is the game that was solved, whatever the program fills in by then.
//!
//! Every field is needed, null where there is nothing: a field left out, or one this program does not know, is an error by its name.

use super::blinds::Blinds;
use super::*;
use serde::Deserializer;
use theta_postflop::cards::{card_str, combo_str, parse_card};
use theta_postflop::tree as pt;
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::bounty::Bounty as Prize;
use theta_preflop::grain::Grain;
use theta_preflop::nash::EquityModel;
use theta_postflop::range::Range;

/// The version of the list of [`Inputs`], apart from the file around it. It changes only when a field's meaning does; a new field is known by its name.
pub const VERSION: u32 = 1;

/// An option that has to be there: null, not left out.
pub fn named<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

/// Hands by weight: each weight with the hands that have it, by name. Those that are not there have none.
pub type Hands = Vec<(f64, String)>;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Inputs {
    /// [`VERSION`]: of this list, whatever it lies in.
    version: u32,
    /// "fixed", or "hrc": HRC's own bugs reproduced (`theta_runtime::compat`).
    rules: String,
    /// Chips (`blinds`): what a chip is worth. No answer under chip EV depends on them, and they are not in the fingerprint.
    pub small_blind: f64,
    pub big_blind: f64,
    /// The call or its cash game named them; else the program filled them in, and what a chip is worth is a guess. Words only.
    blinds_given: bool,
    tree: Tree,
    /// OOP, IP.
    hands: [Hands; 2],
    #[serde(deserialize_with = "named")]
    pub rake: Option<Rake>,
    #[serde(deserialize_with = "named")]
    payoffs: Option<Table>,
    #[serde(deserialize_with = "named")]
    bunching: Option<Folds>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rake {
    pub fraction: f64,
    /// Chips; null: none.
    #[serde(deserialize_with = "named")]
    pub cap: Option<f64>,
    /// A pot won by a fold is raked too.
    pub on_folds: bool,
}

/// `theta_postflop::tree::TreeConfig`: chips, sizes in % of the pot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Tree {
    board: String,
    pot: f64,
    /// What each player can still put in (OOP, IP). Between two it is the smaller stack for both.
    stacks: Vec<f64>,
    /// Per player (OOP, IP) and street (flop, turn, river).
    bets: [[Menu; 3]; 2],
    bets_and_raises_per_street: u32,
    allin_threshold: f64,
    allin_commit: [f64; 3],
    chip_unit: f64,
    caps: Caps,
    runout_rules: Vec<RunoutRule>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Menu {
    bet: Vec<f64>,
    raise: Vec<f64>,
    /// Later raise levels, the last repeating; empty: as `raise`.
    reraise: Vec<Vec<f64>>,
    /// Null: as `bet`.
    #[serde(deserialize_with = "named")]
    donk: Option<Vec<f64>>,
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct RunoutRule {
    /// "turn" or "river".
    street: String,
    /// Null: any card.
    cards: Vec<Option<String>>,
    /// Without its cards (`theta_postflop::line`); null: any line.
    #[serde(deserialize_with = "named")]
    line: Option<String>,
    /// Stack to pot when the street begins, from and below (null: without end).
    #[serde(deserialize_with = "named")]
    spr: Option<(f64, Option<f64>)>,
    bets: [Option<Menu>; 2],
}

/// The table the ends are valued at, chips.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Table {
    /// Behind when the spot begins, and with the player's share of the pot, in the order the model seats them.
    behind: Vec<f64>,
    stacks: Vec<f64>,
    /// The place of each player of the pot, in the order they act.
    seats: Vec<usize>,
    ante: f64,
    /// "every_player", "big_blind_ante_first" or "big_blind_blind_first".
    ante_type: String,
    moving_button: bool,
    /// Parts of a chip that are counted: 100, 10,000 or 1,000,000.
    parts_of_a_chip: i64,
    model: Model,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "name", rename_all = "snake_case", deny_unknown_fields)]
enum Model {
    Icm { payouts: Vec<f64>, #[serde(deserialize_with = "named")] bounty: Option<BountyForm> },
    MttIcm { payouts: Vec<f64>, other_stacks: Vec<f64>, #[serde(deserialize_with = "named")] bounty: Option<BountyForm>, other_bounty: f64,
        /// "hrc" or "de"; "auto" gave it, or somebody chose it "by_hand".
        method: String, method_chosen: String },
    Milestone { seats: usize, seat_value: f64, extra: Vec<f64>, target: f64 },
    Fgs { payouts: Vec<f64>, #[serde(deserialize_with = "named")] bounty: Option<BountyForm>, depth: usize, depth_3way: usize, #[serde(deserialize_with = "named")] next_level: Option<NextLevel> },
    Continuation { payouts: Vec<f64>, players: usize, steps: usize, max_active: usize },
}

impl Model {
    /// The blinds and ante of FGS's next level.
    fn next_blinds(&self) -> impl Iterator<Item = f64> {
        let level = match self {
            Model::Fgs { next_level: Some(l), .. } => [l.big_blind, l.small_blind, l.ante],
            _ => [0.0; 3],
        };
        level.into_iter()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum BountyForm {
    Knockout { amount: f64 },
    Progressive { bounties: Vec<f64>, factor: f64 },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct NextLevel {
    at_depth: usize,
    big_blind: f64,
    small_blind: f64,
    ante: f64,
}

/// The players who folded and how their hands are counted.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Folds {
    /// Each player's hands (who they were does not matter to the game).
    folded: Vec<Hands>,
    method: String,
    counted: Counted,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Counted {
    /// Exactly, in groups of at most this many players; null: by dealt hands.
    #[serde(deserialize_with = "named")]
    groups_of: Option<usize>,
    /// This many dealt hands (the same ones on every machine); null: exactly.
    #[serde(deserialize_with = "named")]
    deals: Option<u64>,
}

// ---------------------------------------------------------------- hands

pub fn hands_of(r: &Range) -> Hands {
    let mut out: Vec<(f32, Vec<String>)> = vec![];
    for (i, &w) in r.0.iter().enumerate().filter(|(_, w)| **w != 0.0) {
        let name = combo_str(theta_postflop::cards::combo_cards(i));
        match out.iter_mut().find(|x| x.0 == w) {
            Some(x) => x.1.push(name),
            None => out.push((w, vec![name])),
        }
    }
    // (The shortest number that is this weight again.)
    out.into_iter().map(|(w, names)| (format!("{w}").parse().unwrap_or(f64::from(w)), names.join(" "))).collect()
}

pub fn range_of(hands: &Hands) -> Result<Range, String> {
    let mut r = Range::default();
    let mut met = vec![false; r.0.len()];
    for (w, names) in hands {
        if !(*w > 0.0 && *w <= 1.0) {
            return Err(theta_runtime::fault::said::file_unreadable("This spot").text(format!("a hand with the weight {w}: above 0, 1 at most")));
        }
        for name in names.split_whitespace() {
            let cards = name.get(..2).zip(name.get(2..)).and_then(|(a, b)| Some((parse_card(a)?, parse_card(b)?))).filter(|(a, b)| a != b);
            let (a, b) = cards.ok_or_else(|| format!("no hand: {name}"))?;
            let i = theta_postflop::cards::combo_index(a, b);
            if std::mem::replace(&mut met[i], true) {
                return Err(format!("{name} is there twice"));
            }
            r.0[i] = *w as f32;
        }
    }
    Ok(r)
}

// ---------------------------------------------------------------- the tree

fn menu(s: &pt::StreetSizes) -> Menu {
    let pt::StreetSizes { bet, raise, reraise, donk, allin } = s.clone();
    Menu { bet, raise, reraise, donk, allin }
}

fn sizes(m: &Menu) -> pt::StreetSizes {
    let Menu { bet, raise, reraise, donk, allin } = m.clone();
    pt::StreetSizes { bet, raise, reraise, donk, allin }
}

const STREETS: [&str; 3] = ["flop", "turn", "river"];

fn tree_of(c: &pt::TreeConfig) -> Result<Tree, String> {
    // (Taken apart by name: a setting added to the tree does not compile until it is saved.)
    let pt::TreeConfig { board, pot, eff_stack, sizes, cap, allin_threshold, caps, chip_unit, allin_commit, runout, pio_rounding: _ } = c; // (the algorithm says it: `setup::set_up_tree`)
    let pt::StreetCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = *caps;
    let rule = |r: &pt::RunoutRule| {
        let pt::RunoutRule { street, cards, line, spr, sizes } = r;
        Ok::<_, String>(RunoutRule {
            street: STREETS[*street].into(),
            cards: cards.iter().map(|c| c.map(card_str)).collect(),
            line: line.as_ref().map(|l| theta_postflop::line::to_file(&l.join(":"))).transpose()?,
            spr: spr.map(|(lo, hi)| (lo, hi.is_finite().then_some(hi))),
            bets: [sizes[0].as_ref().map(menu), sizes[1].as_ref().map(menu)],
        })
    };
    Ok(Tree {
        board: board.iter().map(|&c| card_str(c)).collect(),
        pot: *pot,
        stacks: vec![*eff_stack; 2],
        bets: [0, 1].map(|p| [0, 1, 2].map(|s| menu(&sizes[p][s]))),
        bets_and_raises_per_street: *cap,
        allin_threshold: *allin_threshold,
        allin_commit: *allin_commit,
        chip_unit: *chip_unit,
        caps: Caps { max_bet, max_bet_total, max_raises, bet_increment, min_bet },
        runout_rules: runout.rules.iter().map(rule).collect::<Result<_, _>>()?,
    })
}

/// The smallest unit of bets: names of bets have six decimals (`theta_postflop::line`), and bets this far apart are never one to them.
const LEAST_UNIT: f64 = 0.0001;

pub(super) fn least_unit(unit: f64) -> String {
    format!("chip_unit {unit}: {LEAST_UNIT} of a chip or more")
}

pub(super) fn too_fine(unit: f64) -> bool {
    unit < LEAST_UNIT
}

fn config_of(t: &Tree) -> Result<pt::TreeConfig, String> {
    let Caps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = t.caps;
    let rule = |r: &RunoutRule| {
        Ok::<_, String>(pt::RunoutRule {
            street: STREETS.iter().position(|s| *s == r.street).ok_or_else(|| format!("no street: {}", r.street))?,
            cards: r.cards.iter().map(|c| c.as_deref().map(|c| parse_card(c).ok_or_else(|| format!("no card: {c}"))).transpose()).collect::<Result<_, _>>()?,
            line: r.line.as_ref().map(|l| Ok::<_, String>(theta_postflop::line::from_file(l)?.split(':').skip(2).map(String::from).collect())).transpose()?,
            spr: r.spr.map(|(lo, hi)| (lo, hi.unwrap_or(f64::INFINITY))),
            sizes: [r.bets[0].as_ref().map(sizes), r.bets[1].as_ref().map(sizes)],
        })
    };
    let good = |x: f64| x.is_finite() && x >= 0.0;
    let [a, b] = t.stacks[..] else { return Err(format!("stacks: {} of them for two players", t.stacks.len())) };
    if !(t.pot > 0.0 && good(t.pot) && good(a) && good(b) && good(t.chip_unit)) {
        return Err("a pot, a stack or a chip unit that cannot be".into());
    }
    if t.chip_unit < LEAST_UNIT {
        return Err(least_unit(t.chip_unit));
    }
    // (A new solve goes through here too: the engine takes any number, and solved a bet of -50% of the pot.)
    let menus = || t.bets.iter().flatten().chain(t.runout_rules.iter().flat_map(|r| r.bets.iter().flatten()));
    let wrong_size = |l: &Vec<f64>| l.iter().any(|x| !(*x > 0.0 && x.is_finite()));
    if menus().any(|m| wrong_size(&m.bet) || wrong_size(&m.raise) || m.reraise.iter().any(wrong_size) || m.donk.as_ref().is_some_and(wrong_size)) {
        return Err("bets and raises: % of the pot, above 0".into());
    }
    if !(good(t.allin_threshold) && t.allin_commit.iter().all(|x| good(*x) && *x <= 1.0)) {
        return Err(format!("allin_threshold {} (0 or more) or allin_commit {:?} (0 to 1)", t.allin_threshold, t.allin_commit));
    }
    if [max_bet, max_bet_total, bet_increment, min_bet].iter().flatten().any(|x| !(*x > 0.0 && x.is_finite())) {
        return Err("caps: amounts above 0".into());
    }
    Ok(pt::TreeConfig {
        board: theta_postflop::cards::parse_board(&t.board)?,
        pot: t.pot,
        eff_stack: a.min(b),
        sizes: [0, 1].map(|p| [0, 1, 2].map(|s| sizes(&t.bets[p][s]))),
        cap: t.bets_and_raises_per_street,
        allin_threshold: t.allin_threshold,
        caps: pt::StreetCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet },
        chip_unit: t.chip_unit,
        allin_commit: t.allin_commit,
        runout: pt::RunoutSizes { rules: t.runout_rules.iter().map(rule).collect::<Result<_, _>>()? },
        pio_rounding: false,
    })
}

// ---------------------------------------------------------------- payoffs

const ANTES: [(&str, AnteType); 3] = [("every_player", AnteType::Regular), ("big_blind_ante_first", AnteType::BigBlindAnteFirst), ("big_blind_blind_first", AnteType::BigBlindBlindFirst)];

fn bounty_of(b: &Option<Prize>) -> Option<BountyForm> {
    b.as_ref().map(|b| match b {
        Prize::Knockout(x) => BountyForm::Knockout { amount: *x },
        Prize::Progressive { bounties, factor } => BountyForm::Progressive { bounties: bounties.clone(), factor: *factor },
    })
}

fn prize(b: &Option<BountyForm>) -> Option<Prize> {
    b.as_ref().map(|b| match b {
        BountyForm::Knockout { amount } => Prize::Knockout(*amount),
        BountyForm::Progressive { bounties, factor } => Prize::Progressive { bounties: bounties.clone(), factor: *factor },
    })
}

fn table_of(p: &icm::Seated) -> Result<Table, String> {
    table_from(&p.setup, &p.model, &p.behind, &p.seats)
}

/// A hand's table for a file: `setup` with everybody's stacks, what is behind of them, the places of the pot's players.
pub fn table_from(setup: &HandSetup, model: &EquityModel, behind: &[i64], seats: &[usize]) -> Result<Table, String> {
    let chips = |u: i64| setup.grain.chips(u);
    // The method of tournament ICM as it was used: "auto" says nothing to another program.
    let model = match &model.clone().with_method(setup) {
        EquityModel::ChipEv { .. } => return Err("chip EV has no table".into()),
        EquityModel::Icm { payouts, bounty } => Model::Icm { payouts: payouts.clone(), bounty: bounty_of(bounty) },
        EquityModel::MttIcm { payouts, other_stacks, bounty, other_bounty, method } => Model::MttIcm {
            payouts: payouts.clone(), other_stacks: other_stacks.iter().map(|x| setup.grain.outer(*x)).collect(), bounty: bounty_of(bounty), other_bounty: *other_bounty,
            method: method.names().0.into(), method_chosen: method.names().1.into(),
        },
        EquityModel::Milestone { seats, seat_value, extra, target } => Model::Milestone { seats: *seats, seat_value: *seat_value, extra: extra.clone(), target: setup.grain.outer(*target) },
        EquityModel::Fgs { payouts, bounty, depth, depth_3way, next_level } => Model::Fgs {
            payouts: payouts.clone(), bounty: bounty_of(bounty), depth: *depth, depth_3way: *depth_3way,
            next_level: next_level.as_ref().map(|l| NextLevel { at_depth: l.at_depth, big_blind: chips(l.big_blind), small_blind: chips(l.small_blind), ante: chips(l.ante) }),
        },
        EquityModel::Continuation { payouts, options, .. } => {
            let (players, steps, max_active) = options.filled(setup.players());
            Model::Continuation { payouts: payouts.clone(), players, steps, max_active }
        }
    };
    Ok(Table {
        behind: behind.iter().map(|&u| chips(u)).collect(),
        stacks: setup.stacks.iter().map(|&u| chips(u)).collect(),
        seats: seats.to_vec(),
        ante: chips(setup.ante),
        ante_type: ANTES.iter().find(|a| a.1 == setup.ante_type).ok_or("an ante without a name")?.0.into(),
        moving_button: setup.moving_button,
        parts_of_a_chip: setup.grain.per_chip(),
        model,
    })
}

fn seated(t: &Table, blinds: Blinds, rules: theta_preflop::betting::Compat) -> Result<icm::Seated, String> {
    let Hand { setup, model, behind, seats } = hand_of(t, blinds, rules)?;
    let seats = <[usize; 2]>::try_from(seats).map_err(|s| format!("seats: {} of them for two players", s.len()))?;
    Ok(icm::Seated { setup, blinds, model, behind, seats })
}

/// A [`Table`] and the spot's blinds as the engines take them.
pub struct Hand {
    pub setup: HandSetup,
    pub model: EquityModel,
    pub behind: Vec<i64>,
    pub seats: Vec<usize>,
}

pub fn hand_of(t: &Table, blinds: Blinds, rules: theta_preflop::betting::Compat) -> Result<Hand, String> {
    let grain = Grain::of_times(t.parts_of_a_chip / 100).filter(|g| g.per_chip() == t.parts_of_a_chip).ok_or("parts_of_a_chip: 100, 10000 or 1000000")?;
    let Blinds { small: small_blind, big: big_blind, .. } = blinds;
    super::blinds::checked(small_blind, big_blind)?;
    let n = t.stacks.len();
    let amounts = || t.behind.iter().chain(&t.stacks).chain([&big_blind, &small_blind, &t.ante]);
    // (Plain ICM, a satellite with a target stack too, takes everybody left, the other tables too: a call may give them as `table.other_stacks`.)
    let most = if matches!(t.model, Model::Icm { .. } | Model::Milestone { .. }) { 1_000 } else { 10 };
    if n > most {
        return Err(format!("a table of {n} players: this Theta values up to {most} with this equity model (the players at other tables: mtt_icm, other_stacks)"));
    }
    if t.behind.len() != n || n < 2 || (1..t.seats.len()).any(|i| t.seats[..i].contains(&t.seats[i])) || t.seats.iter().any(|s| *s >= n) || amounts().any(|x| !(x.is_finite() && *x >= 0.0)) {
        return Err("a table that cannot be".into());
    }
    countable(amounts().copied().chain(t.model.next_blinds()), grain)?;
    let units = |x: f64| grain.units(x);
    let next_hands = matches!(t.model, Model::Fgs { .. } | Model::Continuation { .. });
    let model = match &t.model {
        Model::Icm { payouts, bounty } => EquityModel::Icm { payouts: payouts.clone(), bounty: prize(bounty) },
        Model::MttIcm { payouts, other_stacks, bounty, other_bounty, method, method_chosen } => EquityModel::MttIcm {
            payouts: payouts.clone(), other_stacks: other_stacks.iter().map(|x| grain.inner(*x)).collect(), bounty: prize(bounty), other_bounty: *other_bounty,
            method: theta_preflop::mtt_de::MttMethod::named(method, method_chosen)?,
        },
        Model::Milestone { seats, seat_value, extra, target } => EquityModel::Milestone { seats: *seats, seat_value: *seat_value, extra: extra.clone(), target: grain.inner(*target) },
        Model::Fgs { payouts, bounty, depth, depth_3way, next_level } => EquityModel::Fgs {
            payouts: payouts.clone(), bounty: prize(bounty), depth: *depth, depth_3way: *depth_3way,
            next_level: next_level.as_ref().map(|l| theta_preflop::fgs::NextLevel { at_depth: l.at_depth, big_blind: units(l.big_blind), small_blind: units(l.small_blind), ante: units(l.ante) }),
        },
        Model::Continuation { payouts, players, steps, max_active } => EquityModel::Continuation {
            payouts: payouts.clone(), options: theta_preflop::continuation::Options { players: *players, steps: *steps, max_active: *max_active }, table: Default::default(),
        },
    };
    if let EquityModel::Icm { bounty, .. } | EquityModel::MttIcm { bounty, .. } | EquityModel::Fgs { bounty, .. } = &model {
        if matches!(bounty, Some(Prize::Progressive { bounties, .. }) if bounties.len() != n) {
            return Err("one bounty per player".into());
        }
    }
    let mut setup = HandSetup::new(t.stacks.iter().map(|&x| units(x)).collect(), blinds.units(big_blind, grain, next_hands)?, blinds.units(small_blind, grain, next_hands)?, units(t.ante)).with_compat(rules).with_grain(grain);
    setup.ante_type = ANTES.iter().find(|a| a.0 == t.ante_type).ok_or_else(|| format!("no way to post an ante: {}", t.ante_type))?.1;
    setup.moving_button = t.moving_button;
    Ok(Hand { setup, model, behind: t.behind.iter().map(|&x| units(x)).collect(), seats: t.seats.clone() })
}

/// `t` as a file gives it back: a solve is valued at the very table its file will have.
pub(super) fn through_a_file(t: &icm::Seated) -> Result<icm::Seated, String> {
    seated(&table_of(t)?, t.blinds, t.setup.compat)
}

// ---------------------------------------------------------------- all of it

/// Everything the spot of the call `a` is built from. `payoffs`: its table as seated (None: chip EV).
pub(super) fn of(e: &mut Engine, a: &SolveArgs, payoffs: Option<&icm::Seated>, bunching: Option<&Value>) -> Result<Inputs, String> {
    let equity_rake: Option<RakeArgs> = a.equity.as_ref().and_then(|e| e.get("rake")).and_then(|r| serde_json::from_value(r.clone()).ok());
    // nash's chip_ev rake (equity.rake) is the same rake.
    let rake = a.rake.as_ref().or(equity_rake.as_ref()).map(|r| Rake { fraction: r.fraction, cap: r.cap, on_folds: crate::defaults::now().rake_folds });
    let (cfg, ranges) = e.tree_inputs();
    let blinds = a.blinds()?;
    Ok(Inputs {
        version: VERSION,
        rules: theta_preflop::compat::name().into(),
        small_blind: blinds.small,
        big_blind: blinds.big,
        blinds_given: blinds.named,
        tree: tree_of(&cfg)?,
        hands: [hands_of(&ranges[0]), hands_of(&ranges[1])],
        rake,
        payoffs: payoffs.map(table_of).transpose()?,
        bunching: bunching.map(|b| Folds::of(b, false)).transpose()?,
    })
}

impl Folds {
    /// A `bunching` argument with nothing left to fill in. `many`: three players and more, always by the marginal method and with the finer count.
    pub fn of(b: &Value, many: bool) -> Result<Folds, String> {
        let (folded, method, counted) = bunching::in_full(b, many)?;
        Ok(Folds {
            folded: folded.iter().map(|(_, r)| hands_of(r)).collect(),
            method,
            counted: match counted {
                theta_postflop::bunching::Counting::Groups(n) => Counted { groups_of: Some(n), deals: None },
                theta_postflop::bunching::Counting::Sampled(n) => Counted { groups_of: None, deals: Some(n) },
                theta_postflop::bunching::Counting::Auto => return Err("a count without a number".into()),
            },
        })
    }

    pub fn method(&self) -> &str {
        &self.method
    }

    /// The players who folded as `bunching` takes them, nothing left to fill in.
    pub fn argument(&self) -> Result<Value, String> {
        // (Taken as "nobody folded" without a word, it would be another game than the file's.)
        if self.folded.is_empty() || self.method == "none" {
            return Err("bunching: null where nobody folded or it does not count, else the players who folded and a method".into());
        }
        let folded: Vec<Value> = self.folded.iter().enumerate().map(|(i, x)| Ok(json!({"seat": format!("folded {}", i + 1), "range": {"combos": range_of(x)?.0}}))).collect::<Result<_, String>>()?;
        let counting = match (self.counted.groups_of, self.counted.deals) {
            (Some(n), None) => json!({"groups": n}),
            (None, Some(n)) if n > 0 => json!({"samples": n}),
            _ => return Err("counted: groups_of or deals, one of them".into()),
        };
        Ok(json!({"folded": folded, "method": self.method, "counting": counting}))
    }
}

/// A list of inputs read from a file: its version first, as a newer list may hold fields this one has no name for.
pub fn read<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    if let Some(n) = v["version"].as_u64().filter(|n| *n != u64::from(VERSION)) {
        let newer = n > u64::from(VERSION);
        return Err(theta_runtime::fault::said::file_version(Some(newer)).text(format!("what the spot is built from is of version {n}, this Theta knows version {VERSION}: update Theta")));
    }
    T::deserialize(v).map_err(|e| theta_runtime::fault::said::file_unreadable("This file").text(format!("what the spot is built from: {e}")))
}

/// Refuses amounts of chips that together are more than can be counted exactly in the parts of `grain` (2^53 of them: 9,000 million chips in millionths).
pub fn countable(amounts: impl Iterator<Item = f64>, grain: Grain) -> Result<(), String> {
    let all: f64 = amounts.sum();
    let most = (1u64 << 53) as f64 / grain.per_chip() as f64;
    if all.is_finite() && all <= most { Ok(()) } else { Err(format!("{all:e} chips in all: at most {most:.0} can be counted in parts of 1/{} of a chip", grain.per_chip())) }
}

/// The rules a list names.
pub fn rules_of(rules: &str) -> Result<theta_preflop::betting::Compat, String> {
    match rules {
        "fixed" => Ok(theta_preflop::betting::Compat::Fixed),
        "hrc" => Ok(theta_preflop::betting::Compat::Hrc),
        other => Err(format!("no rules: {other}")),
    }
}

impl Inputs {
    pub fn parse(v: &Value) -> Result<Inputs, String> {
        read(v)
    }

    /// The board, the pot and the stack as `a` typed them, where they are the list's, else the list's: nothing after this goes by another number than the
    /// tree has. (Pio's walks build whole chips: 97.5 typed is 97 there, and stays so in words.)
    pub fn typed(&self, a: &SolveArgs) -> Result<(String, f64, f64), String> {
        let (t, cards) = (config_of(&self.tree)?, |b: &str| theta_postflop::cards::parse_board(b).unwrap_or_default());
        let same = |x: f64, y: f64| (x - y).abs() <= 1e-9 * y.abs();
        Ok((
            if cards(&a.board) == t.board { a.board.clone() } else { self.tree.board.clone() },
            if same(a.pot, t.pot) { a.pot } else { t.pot },
            if same(tree_stack(a), t.eff_stack) { a.stack } else { t.eff_stack },
        ))
    }

    /// Whether the engine `e` still has the game this list describes: raw commands (`upi`) may have changed it since, and its file would be of another.
    pub fn still(&self, e: &mut Engine) -> Result<(), String> {
        let (cfg, ranges) = e.tree_inputs();
        let rake = e.with_game(|g| (g.rake_fraction, g.rake_cap, g.rake_folds))?;
        let ours = self.rake.as_ref().map_or((0.0, None), |r| (r.fraction, r.cap));
        let what = if tree_of(&cfg)? != self.tree {
            "tree settings"
        } else if [hands_of(&ranges[0]), hands_of(&ranges[1])] != self.hands {
            "ranges"
        // (The command that sets a rake reads 32-bit numbers.)
        } else if rake.0 as f32 != ours.0 as f32 || rake.0 > 0.0 && (rake.1 as f32 != ours.1.unwrap_or(1e9) as f32 || self.rake.as_ref().is_some_and(|r| r.on_folds != rake.2)) {
            "rake"
        } else {
            return Ok(());
        };
        Err(format!("a PioSolver command (upi) changed this spot's {what} after it was built, and a .theta file could not be opened again: solve the spot with the new {what}, then save it"))
    }

    pub fn rules(&self) -> &str {
        &self.rules
    }

    fn compat(&self) -> Result<theta_preflop::betting::Compat, String> {
        rules_of(&self.rules)
    }

    /// The tree's settings and the two ranges, for the engine.
    pub fn tree(&self) -> Result<(pt::TreeConfig, [Range; 2]), String> {
        self.blinds()?;
        Ok((config_of(&self.tree)?, [range_of(&self.hands[0])?, range_of(&self.hands[1])?]))
    }

    pub fn blinds(&self) -> Result<Blinds, String> {
        Blinds::of_a_list(self.small_blind, self.big_blind, self.blinds_given)
    }

    /// Solved without the cards of players who folded.
    pub fn nobody_folded(&self) -> bool {
        self.bunching.is_none()
    }

    pub fn payoffs(&self) -> Result<Option<icm::Seated>, String> {
        self.payoffs.as_ref().map(|t| seated(t, self.blinds()?, self.compat()?)).transpose()
    }

    /// The players who folded as `bunching` takes them, nothing left to fill in.
    pub fn bunching(&self) -> Result<Option<Value>, String> {
        self.bunching.as_ref().map(Folds::argument).transpose()
    }
}
