//! What a spot after the flop is built from, for any number of players, with everything filled in: [`Inputs`]. For two players [`of`] makes it from a call and is the only
//! place that asks `crate::defaults` (more: theta-api's `postflop/multiway/inputs.rs`); [`set_tree`], [`Inputs::payoffs`], `rake` and `bunching` are what `build_and_solve` builds from, and ask nothing. A solve goes through
//! both, a file holds the `Inputs` and goes through the second alone: so a file is the game that was solved, whatever the program fills in by then.
//!
//! Every field is needed, null where there is nothing: a field left out, or one this program does not know, is an error by its name.

use super::blinds::Blinds;
use super::*;
use theta_postflop::inputs::Tree;
pub use theta_postflop::inputs::{hands_of, named, range_of, read, Hands, Rake, VERSION};
pub(super) use theta_postflop::inputs::too_fine;
use theta_postflop::tree as pt;
use theta_preflop::betting::HandSetup;
use theta_preflop::bounty::Bounty as Prize;
use theta_preflop::grain::Grain;
use theta_preflop::positions::Position;
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_preflop::nash::EquityModel;
use theta_postflop::range::Range;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    /// [`VERSION`]: of this list, whatever it lies in.
    version: u32,
    /// The cards (`theta_runtime::poker`): "holdem". And how bets are made: "no_limit". A file of another game is refused by its name.
    poker_game: String,
    betting: String,
    /// Chips (`blinds`): what a chip is worth. No answer under chip EV depends on them, and they are not in the fingerprint.
    pub small_blind: f64,
    pub big_blind: f64,
    /// The call or its cash game named them; else the program filled them in, and what a chip is worth is a guess. Words only.
    blinds_given: bool,
    /// Chips: 0 for none; None: nobody said, which no file has. As the blinds: words where no next hand is played.
    #[serde(deserialize_with = "named")]
    pub ante: Option<f64>,
    /// "every_player", "big_blind_ante_first" or "big_blind_blind_first"; null where nothing is posted and nobody said who would.
    #[serde(deserialize_with = "named")]
    ante_type: Option<String>,
    /// Players dealt in, those who folded too; null: nobody said. With `seats` it says who was who before the flop. Words only: the lists by player are in the
    /// order they act.
    #[serde(deserialize_with = "named")]
    pub dealt_in: Option<usize>,
    /// By player, the seat's name; null: nobody said all of them.
    #[serde(deserialize_with = "named")]
    pub seats: Option<Vec<String>>,
    /// Its lists, and `hands`, are by player in the order they act after the flop.
    pub tree: Tree,
    pub hands: Vec<Hands>,
    /// What was put into the pot before the board, which says who can win which part of it (`multiway::payoff::Before`). There where a player has no chips
    /// behind, and only there: else everybody can win all of it.
    #[serde(deserialize_with = "named")]
    pub invested: Option<PutIn>,
    #[serde(deserialize_with = "named")]
    pub rake: Option<Rake>,
    /// Null: chip EV.
    #[serde(deserialize_with = "named")]
    pub payoffs: Option<Table>,
    #[serde(deserialize_with = "named")]
    pub bunching: Option<Folds>,
}

/// Chips put in before the board that count against each other. All that is in the pot beside them is the main pot's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PutIn {
    /// By player, without the ante the big blind pays for the table.
    pub by_player: Vec<f64>,
    /// What is known of the players who folded: their blinds, and the ante where everybody pays one.
    pub folded: Vec<f64>,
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

// ---------------------------------------------------------------- payoffs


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

/// What every player has with the pot won by each and no more chips put in, and with all of them all-in, by winner, then by player: `settings.pot_worth` of a file.
/// The second shows what only a player who goes broke changes, a bounty.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PotWorth {
    pub won_by: Vec<Vec<f64>>,
    pub all_in_won_by: Vec<Vec<f64>>,
}

impl PotWorth {
    /// By player: what the player has with the pot lost (to the next player of the list) and with it won.
    pub fn lose_win(&self) -> Vec<[f64; 2]> {
        let n = self.won_by.len();
        (0..n).map(|p| [self.won_by[(p + 1) % n][p], self.won_by[p][p]]).collect()
    }

    pub fn square(&self) -> bool {
        let n = self.won_by.len();
        self.all_in_won_by.len() == n && self.won_by.iter().chain(&self.all_in_won_by).all(|r| r.len() == n && r.iter().all(|x| x.is_finite()))
    }

    pub fn at(&self, all_in: bool, winner: usize, player: usize) -> Result<f64, String> {
        let rows = if all_in { &self.all_in_won_by } else { &self.won_by };
        rows.get(winner).and_then(|r| r.get(player)).copied().ok_or_else(|| "settings.pot_worth: a value for every winner and player".into())
    }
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
        moving_button: setup.moving_button,
        parts_of_a_chip: setup.grain.per_chip(),
        model,
    })
}

fn seated(t: &Table, blinds: Blinds) -> Result<icm::Seated, String> {
    let Hand { setup, model, behind, seats } = hand_of(t, blinds)?;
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

pub fn hand_of(t: &Table, blinds: Blinds) -> Result<Hand, String> {
    let grain = Grain::of_parts(t.parts_of_a_chip).ok_or("parts_of_a_chip: 100, 10000 or 1000000")?;
    let Blinds { small: small_blind, big: big_blind, .. } = blinds;
    super::blinds::checked(small_blind, big_blind)?;
    if let Model::Fgs { .. } | Model::Continuation { .. } = &t.model {
        blinds.plays_on(match &t.model {
            Model::Fgs { next_level: Some(l), .. } => Some(l.ante),
            _ => None,
        })?;
    }
    // (Nobody said it: no hand is played with it.)
    let ante = blinds.ante.unwrap_or(0.0);
    let n = t.stacks.len();
    let amounts = || t.behind.iter().chain(&t.stacks).chain([&big_blind, &small_blind, &ante]);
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
    let mut setup = HandSetup::new(t.stacks.iter().map(|&x| units(x)).collect(), blinds.units(big_blind, grain, next_hands)?, blinds.units(small_blind, grain, next_hands)?, blinds.units(ante, grain, next_hands)?).with_grain(grain);
    setup.ante_type = blinds.ante_type.unwrap_or_default().into();
    setup.moving_button = t.moving_button;
    Ok(Hand { setup, model, behind: t.behind.iter().map(|&x| units(x)).collect(), seats: t.seats.clone() })
}

/// `t` as a file gives it back: a solve is valued at the very table its file will have.
pub(super) fn through_a_file(t: &icm::Seated) -> Result<icm::Seated, String> {
    seated(&table_of(t)?, t.blinds)
}

// ---------------------------------------------------------------- all of it

/// A share of the pot, and the most it takes.
pub type Share = (f64, Option<f64>);

/// The rake of a call that can say it in `rake` and in `equity.rake`. `prizes`: the spot is a tournament's, which has none.
pub fn rake_of(rake: Option<Share>, equity: Option<Share>, prizes: bool) -> Result<Option<Share>, theta_runtime::error::Error> {
    if rake.is_some() && equity.is_some() && rake != equity {
        return Err(said::rake().error("rake and equity.rake say different rakes: give one of them"));
    }
    let one = rake.or(equity);
    if prizes && one.is_some_and(|(fraction, _)| fraction != 0.0) {
        return Err(said::rake_and_prizes());
    }
    Ok(one)
}

/// Everything the spot of the call `a` is built from. `payoffs`: its table as seated (None: chip EV).
pub(super) fn of(e: &mut Engine, a: &SolveArgs, payoffs: Option<&icm::Seated>, bunching: Option<&Value>) -> Result<Inputs, String> {
    // nash's chip_ev rake (equity.rake) is the same rake.
    let share = |r: &RakeArgs| (r.fraction, r.cap);
    let equity_rake = a.equity.as_ref().and_then(crate::equity::rake_of);
    let rake = rake_of(a.rake.as_ref().map(share), equity_rake.as_ref().map(share), payoffs.is_some())?.map(|(fraction, cap)| Rake { fraction, cap, on_folds: crate::defaults::now().rake_folds });
    let rake = if a.thetas() { rake } else { rake.map(Rake::as_pio_reads) };
    let (cfg, ranges) = e.tree_inputs();
    Inputs::of_parts(Parts {
        seats: a.seats.as_ref().and_then(|s| s.of_two(a.at_the_table())).map(Vec::from),
        dealt_in: a.seats.as_ref().and_then(|s| s.players).or(a.at_the_table()),
        tree: Tree::of_two(&cfg)?,
        hands: ranges.iter().map(hands_of).collect(),
        invested: None,
        rake,
        blinds: a.blinds()?,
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

/// Refuses amounts of chips that together are more than can be counted exactly in the parts of `grain` (2^53 of them: 9,000 million chips in millionths).
pub fn countable(amounts: impl Iterator<Item = f64>, grain: Grain) -> Result<(), String> {
    let all: f64 = amounts.sum();
    let most = (1u64 << 53) as f64 / grain.per_chip() as f64;
    if all.is_finite() && all <= most { Ok(()) } else { Err(format!("{all:e} chips in all: at most {most:.0} can be counted in parts of 1/{} of a chip", grain.per_chip())) }
}

/// Of a file: each player and each who folded has a hand at least.
pub fn some_hands(hands: &[Hands], folds: Option<&Folds>) -> Result<(), (&'static str, String)> {
    let none = |of: &[Hands]| of.iter().position(|h| h.is_empty()).map(|i| format!("number {} has none", i + 1));
    match (none(hands), folds.and_then(|f| none(&f.folded))) {
        (Some(e), _) => Err(("hands", e)),
        (_, Some(e)) => Err(("bunching.folded", e)),
        _ => Ok(()),
    }
}

/// Refuses a file's list whose board is none of a flop, a turn or a river.
pub fn board_of_a_file(board: &str) -> Result<(), String> {
    let unreadable = |e: String| theta_runtime::fault::said::file_unreadable("This file").text(e);
    match theta_postflop::cards::parse_board(board).map_err(|e| unreadable(e.into()))?.len() {
        3..=5 => Ok(()),
        n => Err(unreadable(format!("what the spot is built from: the board '{board}' has {n} cards: 3 to 5"))),
    }
}

/// A spot for a program that sets up its own: everything said. No default is asked, no call is read.
pub struct Parts {
    /// [`Inputs::seats`], [`Inputs::dealt_in`].
    pub seats: Option<Vec<String>>,
    pub dealt_in: Option<usize>,
    pub tree: Tree,
    pub hands: Vec<Hands>,
    pub invested: Option<PutIn>,
    pub rake: Option<Rake>,
    pub blinds: Blinds,
    /// [`table_from`]; None: chip EV.
    pub payoffs: Option<Table>,
    pub bunching: Option<Folds>,
}

impl Inputs {
    pub fn of_parts(p: Parts) -> Result<Inputs, String> {
        let list = Inputs {
            version: VERSION,
            poker_game: theta_runtime::poker::GAME.into(),
            betting: theta_runtime::poker::BETTING.into(),
            small_blind: p.blinds.small,
            big_blind: p.blinds.big,
            blinds_given: p.blinds.named,
            ante: p.blinds.ante,
            ante_type: p.blinds.kind_of_a_list(),
            dealt_in: p.dealt_in,
            seats: p.seats,
            tree: p.tree,
            hands: p.hands,
            invested: p.invested,
            rake: p.rake,
            payoffs: p.payoffs,
            bunching: p.bunching,
        };
        list.fits()?;
        Ok(list)
    }

    /// The list of a `postflop_solve` call, by the code its solve runs, nothing solved: for programs that solve many spots and say each as a call.
    pub fn of_call(args: &Value) -> Result<Inputs, String> {
        let a = read_call(args)?;
        if !a.thetas() {
            return Err("the list of a call is of theta's own algorithm".into());
        }
        if a.bunching.as_ref().is_some_and(super::bunching::is_the_programs) {
            return Err("bunching: name the method and the count (a solve that chooses its own may settle on another than the list would say)".into());
        }
        check_amounts(&a)?;
        let (seated, _) = seat_and_pay(&a)?;
        let (_, list) = read_inputs(&mut Engine::new(), &a, true, seated.as_ref(), folded_of(&a)?)?;
        Ok(Arc::unwrap_or_clone(list))
    }

    /// Refuses a table that is not the tree's: a player with less behind than the tree lets him put in (he would end with less than nothing, which the
    /// payoffs take for nothing), or more chips put in than there are in the pot.
    fn fits(&self) -> Result<(), String> {
        let Some(t) = &self.payoffs else { return Ok(()) };
        // (The table's amounts are rounded to the parts it counts; what each put in may be typed, as 6.67 of 20.)
        let near = 2.0 / t.parts_of_a_chip.max(1) as f64 + 1e-9;
        for (player, (&s, &stack)) in t.seats.iter().zip(&self.tree.stacks).enumerate() {
            let behind = t.behind.get(s).copied().unwrap_or(0.0);
            if behind + near < stack {
                return Err(theta_runtime::fault::said::icm_stacks_short().text(format!("the table has {behind} behind for {}, less than the {stack} it has in the tree", self.player_name(player))));
            }
        }
        let put_in = t.stacks.iter().zip(&t.behind).map(|(a, b)| a - b);
        if put_in.clone().any(|x| x < -near) || put_in.clone().sum::<f64>() > self.tree.pot + near.max(self.tree.pot / 100.0).max(self.players() as f64 / t.parts_of_a_chip.max(1) as f64) {
            return Err(format!("the table's players put in {} and the pot is {}: their stacks are the chips behind and what each put into it", put_in.sum::<f64>(), self.tree.pot));
        }
        Ok(())
    }

    /// How many players are in the pot.
    pub fn players(&self) -> usize {
        self.tree.stacks.len()
    }

    /// What player `player` is called in a sentence: the seat; of two whose seats nobody gave OOP and IP; else the number.
    pub fn player_name(&self, player: usize) -> String {
        let seat = self.seats.as_ref().and_then(|seats| seats.get(player));
        match (seat, self.players()) {
            (Some(seat), _) => seat.clone(),
            (None, 2) => ["OOP", "IP"][player.min(1)].into(),
            (None, _) => format!("player {}", player + 1),
        }
    }

    /// Two players' game of the list, ready for its first iteration, for programs that solve many: the tree, hands, rake, prizes and folded players of the game that
    /// `postflop_solve` solves with theta's kernel. How it is solved is not in the list and not set here: the kernel, the averaging (`cfr_variant`), the
    /// storage beyond `options`, the last iterate. Refused as a call is: also where no hands can be dealt.
    pub fn game(&self, options: theta_postflop::solver::BuildOptions) -> Result<theta_postflop::Game, String> {
        let (tree, ranges) = self.tree()?;
        let folds = self.bunching()?;
        let (names, weights) = (["OOP", "IP"], [&ranges[0].0[..], &ranges[1].0[..]]);
        theta_postflop::deals::check_cards(&names, &weights, &tree.board, &bunching::folded_hands(folds.as_ref())?)?;
        let tables = folds.map(|b| bunching::build(&b, &self.tree.board, false)).transpose()?.map(|b| b.0);
        if let Some(b) = &tables {
            theta_postflop::deals::check(&names, &weights, &tree.board, Some(&**b))?;
        }
        let mut game = theta_postflop::inputs::Spot { tree, ranges, rake: self.rake.clone() }.game(options, None)?;
        if let Some(p) = self.paid()? {
            p.put_on(&mut game)?;
        }
        if let Some(b) = &tables {
            game.set_bunching(b)?;
        }
        Ok(game)
    }

    /// The fingerprint a file of `game`, this list's, has.
    pub fn fingerprint(&self, game: &theta_postflop::Game) -> String {
        theta_postflop::save::fingerprint_of(game, &json!(self))
    }

    /// What the ends pay; None: chips.
    pub fn paid(&self) -> Result<Option<icm::Payoffs>, String> {
        self.payoffs()?.map(|t| icm::Payoffs::build(t, vec![])).transpose()
    }

    /// Of a file. (A spot in memory may leave its ante unsaid, a file may not.)
    pub fn parse(v: &Value) -> Result<Inputs, String> {
        let list: Inputs = read(v)?;
        super::blinds::of_a_file(list.ante)?;
        board_of_a_file(&list.tree.board)?;
        list.by_player().map_err(|e| {
            let why = format!("settings.inputs: {e}");
            said::file_unreadable("This file").error(why).caused_by(e)
        })?;
        Ok(list)
    }

    /// Refuses lists by player that are not of as many players, a seat that is none, and fewer dealt in than are in the pot: of every list, a file's and a
    /// program's own.
    pub fn by_player(&self) -> Result<(), Error> {
        let players = self.tree.players().map_err(|e| Error::new(e).context("tree"))?;
        let by_player = [("hands", Some(self.hands.len())), ("seats", self.seats.as_ref().map(Vec::len)), ("invested", self.invested.as_ref().map(|x| x.by_player.len()))];
        if let Some((name, n)) = by_player.iter().find_map(|(name, n)| Some((name, n.filter(|n| *n != players)?))) {
            return Err(err!("{name}: {n} of them, and {players} players: one of each per player"));
        }
        for seat in self.seats.iter().flatten() {
            Position::read(seat).map_err(|e| err!("seats: {e}"))?;
        }
        match self.dealt_in.filter(|&n| n < players) {
            Some(n) => Err(err!("dealt_in: {n}, and {players} are in the pot")),
            None => Ok(()),
        }
    }

    /// Refuses what this Theta counts with three and more players alone.
    fn for_two(&self) -> Result<(), String> {
        match self.invested {
            Some(_) => Err("invested: what each player put in is counted with three and more players; of two the smaller stack counts".into()),
            None => Ok(()),
        }
    }

    /// The board, the pot and the stack as `a` typed them, where they are the list's, else the list's: nothing after this goes by another number than the
    /// tree has. (Pio's walks build whole chips: 97.5 typed is 97 there, and stays so in words.)
    pub(super) fn typed(&self, a: &SolveArgs) -> Result<(String, f64, f64), String> {
        let (t, cards) = (self.tree.for_two()?, |b: &str| theta_postflop::cards::parse_board(b).unwrap_or_default());
        let same = |x: f64, y: f64| (x - y).abs() <= 1e-9 * y.abs();
        Ok((
            if cards(&a.board) == t.board { a.board.clone() } else { self.tree.board.clone() },
            if same(a.pot, t.pot) { a.pot } else { t.pot },
            if same(tree_stack(a), t.eff_stack) { a.stack } else { t.eff_stack },
        ))
    }

    /// Whether the engine `e` still has the game this list describes: raw commands (`upi`) may have changed it since, and its file would be of another.
    pub(super) fn still(&self, e: &mut Engine) -> Result<(), String> {
        // (The game itself, not the settings of the next one: a setting may be changed, the tree built, and the setting put back.)
        let ranges = self.two_ranges()?;
        let (tree, same_hands, same_rake, others) = e.with_game(|g| {
            let blocked = |i: usize| <[u8; 2]>::from(theta_postflop::cards::combo_cards(i)).iter().any(|c| g.cfg.board.contains(c));
            let same_hands = (0..2).all(|p| {
                let ours = ranges[p].0.iter().enumerate().filter(|(i, w)| **w > 0.0 && !blocked(*i)).count();
                let is = |(&(a, b), w): (&(u8, u8), &f32)| ranges[p].0[theta_postflop::cards::combo_index(a, b)] == *w;
                g.t.hands[p].len() == ours && g.t.hands[p].iter().zip(&g.t.weights[p]).all(is)
            });
            // (A tree that Pio's command built pays chips, and knows nobody who folded.)
            (Tree::of_two(&g.cfg), same_hands, Rake::is_of(self.rake.as_ref(), g), [g.payoff.is_some() == self.payoffs.is_some(), g.bunching().is_some() == self.bunching.is_some()])
        })?;
        let what = if tree? != self.tree {
            "tree settings"
        } else if !same_hands {
            "ranges"
        // (To the bit: the fingerprint is of the game's numbers, and opening builds the list's.)
        } else if !same_rake {
            "rake"
        } else if !others[0] {
            "prizes"
        } else if !others[1] {
            "folded players"
        } else {
            return Ok(());
        };
        Err(format!("a PioSolver command (upi) changed this spot's {what} after it was built, and a .theta file could not be opened again: solve the spot with the new {what}, then save it"))
    }

    pub(super) fn tree_in_words(&self) -> Value {
        json!(self.tree)
    }

    /// Two players' tree and ranges, for the engine.
    pub fn tree(&self) -> Result<(pt::TreeConfig, [Range; 2]), String> {
        self.blinds()?;
        self.for_two()?;
        Ok((self.tree.for_two()?, self.two_ranges()?))
    }

    fn two_ranges(&self) -> Result<[Range; 2], String> {
        let [oop, ip] = &self.hands[..] else { return Err(format!("hands: of {} players, and two are in the pot", self.hands.len())) };
        Ok([range_of(oop)?, range_of(ip)?])
    }

    /// How finely the table of the ends is counted; None: chip EV (whose chips the tree counts, `Tree::parts_of_a_chip`).
    pub fn grain(&self) -> Option<Grain> {
        self.payoffs.as_ref().and_then(|t| Grain::of_parts(t.parts_of_a_chip))
    }

    /// The same spot, its ante said.
    pub fn with_ante(&self, blinds: Blinds) -> Inputs {
        Inputs { ante: blinds.ante, ante_type: blinds.kind_of_a_list(), ..self.clone() }
    }

    /// Of a file: every part by itself, so that what is wrong with one is said by its name.
    pub(super) fn check(&self) -> Result<(), (&'static str, String)> {
        let named = |k: &'static str| move |e: String| (k, e);
        self.blinds().map_err(named("small_blind, big_blind, ante, ante_type"))?;
        self.tree.for_two().map_err(String::from).map_err(named("tree (pot, stacks, chip_unit, ...)"))?;
        self.hands.iter().try_for_each(|h| range_of(h).map(drop)).map_err(String::from).map_err(named("hands"))?;
        some_hands(&self.hands, self.bunching.as_ref())?;
        self.for_two().map_err(named("invested"))?;
        self.payoffs().map_err(named("payoffs (stacks, behind, parts_of_a_chip, ...)"))?;
        let folds = self.bunching().map_err(named("bunching (folded, method)"))?;
        folds.as_ref().map_or(Ok(None), super::bunching::method).map_err(named("bunching.method"))?;
        Ok(())
    }

    pub fn blinds(&self) -> Result<Blinds, String> {
        Blinds::of_a_list(self.small_blind, self.big_blind, self.blinds_given, self.ante, &self.ante_type)
    }

    /// Solved without the cards of players who folded.
    pub fn nobody_folded(&self) -> bool {
        self.bunching.is_none()
    }

    pub(super) fn payoffs(&self) -> Result<Option<icm::Seated>, String> {
        self.fits()?;
        self.payoffs.as_ref().map(|t| seated(t, self.blinds()?)).transpose()
    }

    /// The players who folded as `bunching` takes them, nothing left to fill in.
    pub fn bunching(&self) -> Result<Option<Value>, String> {
        self.bunching.as_ref().map(Folds::argument).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a call refuses, a program that sets up its own spots is refused too: nothing is solved that cannot be.
    #[test]
    fn a_spot_of_a_programs_own_is_refused_as_a_call_is() {
        let v = json!({"board": "Kh9h5d2d3c", "pot": 100, "ante": 0, "stack": 150, "oop_range": "QQ", "ip_range": "AA", "bets": {"river": {"bet": "66"}}, "max_iterations": 1, "threads": 1, "device": "cpu",
            "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [150, 900], "other_stacks": [400]}});
        let spot = build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0;
        let list = json!(**spot.kept.inputs.as_ref().unwrap());
        let game = |change: &dyn Fn(&mut Value)| {
            let mut v = list.clone();
            change(&mut v);
            Inputs::parse(&v).unwrap().game(Default::default()).map(|_| ())
        };
        game(&|_| ()).unwrap();
        let refused = |why: &str, change: &dyn Fn(&mut Value)| {
            let e = game(change).unwrap_err();
            assert!(e.contains(why), "{why}: {e}");
        };
        refused("less than the 200 it has in the tree", &|v| v["tree"]["stacks"] = json!([200, 200]));
        refused("less than the 200 it has in the tree", &|v| (v["tree"]["stacks"], v["tree"]["chip_unit"]) = (json!([200, 200]), json!(100)));
        refused("the pot is 60", &|v| v["tree"]["pot"] = json!(60));
        refused("the table's players put in", &|v| v["payoffs"]["stacks"][2] = json!(390));
        refused("no pair of live hands can be dealt", &|v| v["hands"] = json!([[[1.0, "AcAd"]], [[1.0, "AcAh"]]]));
        refused("no pair of live hands can be dealt", &|v| {
            v["hands"] = json!([[[1.0, "AcAd"]], [[1.0, "QcQd"]]]);
            v["bunching"] = json!({"folded": [[[1.0, "AcKc"]]], "method": "marginal", "counted": {"groups_of": 1, "deals": null}});
        });
        // The parts themselves.
        let (tree, ranges) = Inputs::parse(&list).unwrap().tree().unwrap();
        let mut own = theta_postflop::inputs::Spot { tree, ranges, rake: None };
        own.ranges[0].0.iter_mut().for_each(|w| *w *= 1.5);
        assert!(own.game(Default::default(), None).err().unwrap().to_string().contains("OOP has a hand with the weight 1.5"));
        own.ranges[0].0.iter_mut().for_each(|w| *w /= 1.5);
        let mut game = own.game(Default::default(), None).unwrap();
        assert!(Rake { fraction: 1.5, cap: None, on_folds: true }.put_on(&mut game).is_err() && game.rake_fraction == 0.0);
        let short = Parts {
            seats: None, dealt_in: None, invested: None, rake: None,
            tree: { let mut t = own.tree.clone(); t.eff_stack = 200.0; Tree::of_two(&t).unwrap() }, hands: own.ranges.iter().map(hands_of).collect(),
            blinds: Inputs::parse(&list).unwrap().blinds().unwrap(), payoffs: Inputs::parse(&list).unwrap().payoffs, bunching: None,
        };
        assert!(Inputs::of_parts(short).unwrap_err().contains("less than the 200 it has in the tree"));
    }

    /// Tables that a file may say and no hand can have; the most players each model takes; the amounts of FGS's raised level are counted with the others.
    #[test]
    fn a_table_that_cannot_be_is_refused() {
        let blinds = Blinds::filled(Some(0.5), Some(1.0)).unwrap().with_ante(Some(1.0), Some(crate::equity::AnteKind::BbAnteFirst)).unwrap();
        let refused = |stacks: usize, behind: usize, model: Model| {
            let t = Table { behind: vec![20.0; behind], stacks: vec![21.0; stacks], seats: (0..stacks.min(2)).collect(), moving_button: false, parts_of_a_chip: 100, model };
            hand_of(&t, blinds).err()
        };
        let icm = || Model::Icm { payouts: vec![50.0, 30.0], bounty: None };
        let level = |big_blind| Some(NextLevel { at_depth: 1, big_blind, small_blind: 1.0, ante: 2.0 });
        let fgs = |big| Model::Fgs { payouts: vec![50.0, 30.0], bounty: None, depth: 1, depth_3way: 1, next_level: level(big) };
        for (stacks, behind, model) in [(2, 2, icm()), (1_000, 1_000, icm()), (10, 10, fgs(2.0))] {
            assert_eq!(refused(stacks, behind, model), None);
        }
        for (stacks, behind, model, why) in [(1, 1, icm(), "cannot be"), (3, 2, icm(), "cannot be"), (1_001, 1_001, icm(), "up to 1000"), (11, 11, fgs(2.0), "up to 10 "), (2, 2, fgs(1e14), "can be counted")] {
            let e = refused(stacks, behind, model).unwrap();
            assert!(e.contains(why), "{why}: {e}");
        }
    }

    /// The numbers of a form stay as they were typed where the tree has them, but for a double's own error, and are the tree's where it has others. And whether
    /// anybody folded is the list's to say.
    #[test]
    fn what_was_typed_stays_where_it_is_the_trees() {
        let v = json!({"board": "Kh9h5d2d3c", "pot": 1e6, "ante": 0, "stack": 150, "oop_range": "QQ", "ip_range": "AA", "bets": {"river": {"bet": "66"}}, "bunching": "none"});
        let list = Inputs::of_call(&v).unwrap();
        let typed = |pot: f64, stack: f64| {
            let mut v = v.clone();
            (v["pot"], v["stack"]) = (json!(pot), json!(stack));
            list.typed(&crate::parse(&v).unwrap()).unwrap()
        };
        let near = 1e6 + 1e-4;
        assert_eq!(typed(near, 150.0), ("Kh9h5d2d3c".into(), near, 150.0));
        assert_eq!(typed(1e6 + 0.5, 150.5), ("Kh9h5d2d3c".into(), 1e6, 150.0));
        assert!(list.nobody_folded());
        let mut v = v.clone();
        v["bunching"] = json!({"folded": [{"seat": "HJ", "range": "22+"}], "method": "marginal", "counting": {"groups": 1}});
        assert!(!Inputs::of_call(&v).unwrap().nobody_folded());
    }

    /// Every payoff model's table comes back from the words of a file as it was, in the units it is counted in: a satellite's target and its extra prizes, the
    /// other tables' stacks and bounty, the raised level, who pays the ante, how the button moves. (Amounts of a
    /// thousandth of a chip: counted in hundredths some of them are the same number in both units.)
    #[test]
    fn a_table_comes_back_from_its_words() {
        use theta_preflop::continuation::Options;
        use theta_preflop::mtt_de::MttMethod;
        let grain = Grain::for_hand(&[2.002], None);
        assert_eq!(grain.per_chip(), 10_000);
        let ko = || Some(Prize::Progressive { bounties: vec![1.0, 2.0, 3.0], factor: 0.25 });
        let payouts = || vec![50.0, 30.0, 20.0];
        let blinds = Blinds::filled(Some(0.4), Some(1.5)).unwrap().with_ante(Some(0.25), Some(crate::equity::AnteKind::BbAnteFirst)).unwrap();
        for model in [
            EquityModel::Icm { payouts: payouts(), bounty: ko() },
            EquityModel::Icm { payouts: payouts(), bounty: Some(Prize::Knockout(7.0)) },
            EquityModel::MttIcm { payouts: payouts(), other_stacks: vec![grain.inner(3.003), grain.inner(5.5)], bounty: ko(), other_bounty: 1.5, method: MttMethod::Hrc },
            EquityModel::Milestone { seats: 2, seat_value: 100.0, extra: vec![40.0, 10.0], target: grain.inner(10.01) },
            EquityModel::Fgs { payouts: payouts(), bounty: ko(), depth: 2, depth_3way: 2, next_level: Some(theta_preflop::fgs::NextLevel { at_depth: 1, big_blind: 31_010, small_blind: 12_000, ante: 3_500 }) },
            EquityModel::Continuation { payouts: payouts(), options: Options { players: 3, steps: 24, max_active: 2 }, table: Default::default() },
        ] {
            let mut setup = HandSetup::new(vec![20_520, 40_250, 15_100], 15_000, 4_000, 2_500).with_grain(grain);
            (setup.ante_type, setup.moving_button) = (theta_preflop::betting::AnteType::BigBlindAnteFirst, true);
            let table = table_from(&setup, &model, &[18_020, 40_250, 12_600], &[2, 0]).unwrap();
            let back = hand_of(&table, blinds).unwrap();
            assert!(back.setup == setup, "{model:?}");
            assert_eq!(table_from(&back.setup, &back.model, &back.behind, &back.seats).unwrap(), table);
            if let (EquityModel::Milestone { target, .. }, EquityModel::Milestone { target: was, .. }) = (&back.model, &model) {
                assert_eq!(target, was);
            }
        }
    }

    /// What a program builds from the list by itself is what a solve of the call builds: the same game, and after the same iterations the same bits.
    #[test]
    fn a_game_of_the_list_is_the_one_a_call_solves() {
        let icm = json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 20, 15]}});
        let fgs = json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1});
        for (what, more) in [
            ("a rake", json!({"rake": {"fraction": 0.05, "cap": 3.3}})),
            ("a rake without a cap", json!({"rake": {"fraction": 0.05}})),
            ("prizes and a bounty", json!({"equity": icm, "table": {"stacks": [200, 900], "other_stacks": [400]}})),
            ("the next hands", json!({"equity": fgs, "table": {"table_stacks": [400, 200, 900], "seats": [1, 2]}, "big_blind": 20, "ante": 3, "ante_type": "regular"})),
            ("players who folded", json!({"bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+"}], "method": "marginal"}})),
            ("caps, a donk bet, fine chips", json!({"pot": 5.5, "stack": 21.25, "chip_unit": 0.01, "caps": {"max_bet": 9, "min_bet": 1}, "allin_threshold": 0.2, "bets": {"river": {"oop": {"bet": "33,75", "donk": "20"}, "ip": {"bet": "66"}}}})),
        ] {
            let mut v = json!({"board": "Kh9h5d2d", "pot": 100, "ante": 0, "stack": 200, "oop_range": "QQ+,AKs,A5s:0.3", "ip_range": "QQ+,AKs", "bets": {"turn": {"bet": "66"}, "river": {"bet": "66", "raise": "50"}}, "bunching": "none",
                "cfr_variant": "dcfr", "max_iterations": 20, "accuracy": 0, "threads": 1, "device": "cpu", "storage": "f32"});
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            if what.starts_with("caps") {
                v["bets"] = json!({"oop": {"turn": {"bet": "66"}, "river": {"bet": "33,75", "donk": "20"}}, "ip": {"turn": {"bet": "50"}, "river": {"bet": "66"}}});
            }
            let spot = build_and_solve(&crate::parse(&crate::spots::with_cash(&v).unwrap()).unwrap(), None).unwrap_or_else(|e| panic!("{what}: {e}")).0;
            assert_eq!(Inputs::of_call(&v).unwrap(), **spot.kept.inputs.as_ref().unwrap(), "{what}");
            // (Through its text, as a file gives it back.)
            let list = Inputs::parse(&serde_json::from_str(&json!(**spot.kept.inputs.as_ref().unwrap()).to_string()).unwrap()).unwrap();
            let mut game = list.game(theta_postflop::solver::BuildOptions::default()).unwrap();
            (0..20).for_each(|_| game.iterate());
            let ours = (list.fingerprint(&game), format!("{:?}", game.exploitability_fast()), format!("{:?}", game.strategy_at("r:0").unwrap()));
            let theirs = spot.engine.with_game(|g| (spot.kept.inputs.as_ref().unwrap().fingerprint(g), format!("{:?}", g.exploitability_fast()), format!("{:?}", g.strategy_at("r:0").unwrap()))).unwrap();
            assert!(ours == theirs, "{what}: {:?} {:?}", (&ours.0, &ours.1), (&theirs.0, &theirs.1));
            assert_eq!(list.paid().unwrap().is_some(), v["equity"].is_object(), "{what}");
        }
    }
}
