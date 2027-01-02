//! What a postflop spot is built from, for any number of players, as far as this crate goes: the tree, the hands and the rake, everything said and nothing filled in. The one place that
//! makes a [`Game`] for a solve that is not a user's typed Pio session: [`Spot::game`]. What a file holds of it is [`Tree`], [`Hands`] and [`Rake`]
//! (`theta_study::spots::resolved` has the whole list, with the table of a tournament and who folded); a program that solves thousands of spots of its own
//! gives the engine's own values and goes through no text.

use crate::tree_error::{TreeError, LEAST_UNIT};
use theta_runtime::error::Error;
use theta_runtime::err;
use crate::cards::{card_str, combo_str, parse_card, Card};
use crate::range::Range;
use crate::solver::{BuildOptions, Game};
use crate::multiway::tree as many;
use crate::tree::{self as pt, TreeConfig};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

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
pub struct Rake {
    pub fraction: f64,
    /// Chips; null: none.
    #[serde(deserialize_with = "named")]
    pub cap: Option<f64>,
    /// A pot won by a fold is raked too.
    pub on_folds: bool,
}

/// The settings of a tree for any number of players, by player in the order they act after the flop: chips, sizes in % of the pot. Two builders read it
/// (`crate::tree` for two players, `crate::multiway::tree` for two to four): [`Tree::for_two`], [`Tree::for_many`]. Each refuses what it can't play.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    pub board: String,
    pub pot: f64,
    /// What each player can still put in. Between two it is the smaller stack for both.
    pub stacks: Vec<f64>,
    /// By player, then flop, turn, river.
    pub bets: Vec<[Menu; 3]>,
    pub bets_and_raises_per_street: u32,
    pub allin_threshold: f64,
    pub allin_commit: [f64; 3],
    pub chip_unit: f64,
    pub caps: Caps,
    pub runout_rules: Vec<RunoutRule>,
    /// By player: can only fold at the first decision.
    pub sits_out: Vec<bool>,
    /// Parts of a chip that are counted: 100, 10,000 or 1,000,000; with three or more under chip EV also a multiple of them (300 where bets go in steps
    /// of 1/3). Two players: always [`PARTS_FOR_TWO`].
    pub parts_of_a_chip: i64,
}

/// What the tree of two players counts a chip in.
pub const PARTS_FOR_TWO: i64 = 1_000_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    pub bet: Vec<f64>,
    pub raise: Vec<f64>,
    /// Later raise levels, the last repeating; empty: as `raise`.
    pub reraise: Vec<Vec<f64>>,
    /// Null: as `bet`.
    #[serde(deserialize_with = "named")]
    pub donk: Option<Vec<f64>>,
    pub allin: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Caps {
    #[serde(deserialize_with = "named")]
    pub max_bet: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub max_bet_total: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub max_raises: Option<u32>,
    #[serde(deserialize_with = "named")]
    pub bet_increment: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub min_bet: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RunoutRule {
    /// "turn" or "river".
    pub street: String,
    /// Null: any card.
    pub cards: Vec<Option<String>>,
    /// Without its cards (`crate::line`); null: any line.
    #[serde(deserialize_with = "named")]
    pub line: Option<String>,
    /// Stack to pot when the street begins, from and below (null: without end).
    #[serde(deserialize_with = "named")]
    pub spr: Option<(f64, Option<f64>)>,
    /// By player; null: as the tree's.
    pub bets: Vec<Option<Menu>>,
}

/// A list of inputs read from a file: its version first, as a newer list may hold fields this one has no name for.
pub fn read<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, Error> {
    if let Some(n) = v["version"].as_u64().filter(|n| *n != u64::from(VERSION)) {
        let newer = n > u64::from(VERSION);
        return Err(theta_runtime::fault::said::file_version(Some(newer)).error(format!("what the spot is built from is of version {n}, this Theta knows version {VERSION}: update Theta")));
    }
    theta_runtime::poker::solved(v)?;
    // (One of the two words missing: a damaged file, named as that.)
    if v.as_object().is_some_and(|list| list.contains_key("tree") && !["dealt_in", "seats"].iter().any(|word| list.contains_key(*word))) {
        return Err(theta_runtime::fault::said::earlier_theta("one list of inputs for two players and more", "solve the spot again"));
    }
    T::deserialize(v).map_err(|e| theta_runtime::fault::said::file_unreadable("This file").error(format!("what the spot is built from: {e}")).caused_by(e))
}

// ---------------------------------------------------------------- hands

pub fn hands_of(r: &Range) -> Hands {
    let mut out: Vec<(f32, Vec<String>)> = vec![];
    for (i, &w) in r.0.iter().enumerate().filter(|(_, w)| **w != 0.0) {
        let name = combo_str(crate::cards::combo_cards(i));
        match out.iter_mut().find(|x| x.0 == w) {
            Some(x) => x.1.push(name),
            None => out.push((w, vec![name])),
        }
    }
    // (The shortest number that is this weight again.)
    out.into_iter().map(|(w, names)| (format!("{w}").parse().unwrap_or(f64::from(w)), names.join(" "))).collect()
}

pub fn range_of(hands: &Hands) -> Result<Range, Error> {
    let mut r = Range::default();
    let mut met = vec![false; r.0.len()];
    for (w, names) in hands {
        if !(*w > 0.0 && *w <= 1.0) {
            return Err(theta_runtime::fault::said::file_unreadable("This spot").error(format!("a hand with the weight {w}: above 0, 1 at most")));
        }
        for name in names.split_whitespace() {
            let cards = name.get(..2).zip(name.get(2..)).and_then(|(a, b)| Some((parse_card(a)?, parse_card(b)?))).filter(|(a, b)| a != b);
            let (a, b) = cards.ok_or_else(|| err!("no hand: {name}"))?;
            let i = crate::cards::combo_index(a, b);
            if std::mem::replace(&mut met[i], true) {
                return Err(err!("{name} is there twice"));
            }
            r.0[i] = *w as f32;
        }
    }
    Ok(r)
}

// ---------------------------------------------------------------- the tree

/// (Taken apart by name: a size added to the menu does not compile until it is saved.)
pub(crate) fn menu(s: &pt::StreetSizes) -> Menu {
    let pt::StreetSizes { bet, raise, reraise, donk, allin } = s.clone();
    Menu { bet, raise, reraise, donk, allin }
}

pub(crate) fn sizes(m: &Menu) -> pt::StreetSizes {
    let Menu { bet, raise, reraise, donk, allin } = m.clone();
    pt::StreetSizes { bet, raise, reraise, donk, allin }
}

pub(crate) const STREETS: [&str; 3] = ["flop", "turn", "river"];

impl Tree {
    /// The settings of two players' tree.
    pub fn of_two(c: &TreeConfig) -> Result<Tree, Error> {
        // (Taken apart by name: a setting added to the tree does not compile until it is saved.)
        let pt::TreeConfig { board, pot, eff_stack, sizes, cap, allin_threshold, caps, chip_unit, allin_commit, runout, pio_rounding: _, inside } = c; // (pio_rounding: the algorithm says it, `setup::set_up_tree`)
        if inside.is_some() {
            return Err("a tree that begins inside a hand is not a spot of its own: the file is the whole hand's".into());
        }
        let pt::StreetCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = *caps;
        let rule = |r: &pt::RunoutRule| {
            let pt::RunoutRule { street, cards, line, spr, sizes } = r;
            Ok::<_, Error>(RunoutRule {
                street: STREETS[*street].into(),
                cards: cards.iter().map(|c| c.map(card_str)).collect(),
                line: line.as_ref().map(|l| crate::line::to_file(&l.join(":"))).transpose()?,
                spr: spr.map(|(lo, hi)| (lo, hi.is_finite().then_some(hi))),
                bets: sizes.iter().map(|s| s.as_ref().map(menu)).collect(),
            })
        };
        Ok(Tree {
            board: board.iter().map(|&c| card_str(c)).collect(),
            pot: *pot,
            stacks: vec![*eff_stack; 2],
            bets: sizes.iter().map(|player| player.each_ref().map(menu)).collect(),
            bets_and_raises_per_street: *cap,
            allin_threshold: *allin_threshold,
            allin_commit: *allin_commit,
            chip_unit: *chip_unit,
            caps: Caps { max_bet, max_bet_total, max_raises, bet_increment, min_bet },
            runout_rules: runout.rules.iter().map(rule).collect::<Result<_, _>>()?,
            sits_out: vec![false; 2],
            parts_of_a_chip: PARTS_FOR_TWO,
        })
    }

    /// The settings of a tree of the builder for two to four players.
    pub fn of_many(c: &many::TreeConfig) -> Tree {
        // (Taken apart by name, as in `of_two`.)
        let many::TreeConfig { board, pot, stacks, menus, cap, allin_threshold, allin_commit, caps, round_to, sit_out, chip, iso_swaps: _ } = c;
        let many::Caps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = *caps;
        let chips = |units: i64| units as f64 / *chip as f64;
        Tree {
            board: board.iter().map(|&c| card_str(c)).collect(),
            pot: chips(*pot),
            stacks: stacks.iter().map(|&s| chips(s)).collect(),
            bets: menus.iter().map(|player| player.each_ref().map(menu)).collect(),
            bets_and_raises_per_street: *cap,
            allin_threshold: *allin_threshold,
            allin_commit: *allin_commit,
            chip_unit: chips(*round_to),
            caps: Caps { max_bet: max_bet.map(chips), max_bet_total: max_bet_total.map(chips), max_raises, bet_increment: bet_increment.map(chips), min_bet: min_bet.map(chips) },
            runout_rules: vec![],
            sits_out: sit_out.clone(),
            parts_of_a_chip: *chip,
        }
    }
}

pub fn too_fine(unit: f64) -> bool {
    unit < LEAST_UNIT
}

impl Tree {
    /// How many players; an error where a list is not of as many.
    pub fn players(&self) -> Result<usize, TreeError> {
        let n = self.stacks.len();
        let (menus, sits_out) = (self.bets.len(), self.sits_out.len());
        if [menus, sits_out] == [n; 2] && self.runout_rules.iter().all(|r| r.bets.len() == n) { Ok(n) } else { Err(TreeError::ByPlayer { stacks: n, menus, sits_out }) }
    }

    /// The settings for the builder of two players.
    pub fn for_two(&self) -> Result<TreeConfig, Error> {
        let t = self;
        let Caps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = t.caps;
        let players = t.players()?;
        let ([a, b], [oop, ip], [false, false], PARTS_FOR_TWO) = (&t.stacks[..], &t.bets[..], &t.sits_out[..], t.parts_of_a_chip) else {
            return Err(if players == 2 { TreeError::NotForTwo.into() } else { TreeError::Stacks(players).into() });
        };
        let (a, b) = (*a, *b);
        let rule = |r: &RunoutRule| {
            Ok::<_, Error>(pt::RunoutRule {
                street: STREETS.iter().position(|s| *s == r.street).ok_or_else(|| TreeError::RuleStreetName(r.street.clone()))?,
                cards: r.cards.iter().map(|c| c.as_deref().map(|c| parse_card(c).ok_or_else(|| TreeError::RuleCardName(c.into()))).transpose()).collect::<Result<_, _>>()?,
                line: r.line.as_ref().map(|l| Ok::<_, Error>(crate::line::from_file(l)?.split(':').skip(2).map(String::from).collect())).transpose()?,
                spr: r.spr.map(|(lo, hi)| (lo, hi.unwrap_or(f64::INFINITY))),
                sizes: [0, 1].map(|p| r.bets[p].as_ref().map(sizes)),
            })
        };
        if !(a.is_finite() && b.is_finite()) {
            return Err(TreeError::StackNoNumber(a, b).into());
        }
        let config = pt::TreeConfig {
            board: crate::cards::parse_board(&t.board)?,
            pot: t.pot,
            eff_stack: a.min(b),
            sizes: [oop, ip].map(|player| player.each_ref().map(sizes)),
            cap: t.bets_and_raises_per_street,
            allin_threshold: t.allin_threshold,
            caps: pt::StreetCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet },
            chip_unit: t.chip_unit,
            allin_commit: t.allin_commit,
            runout: pt::RunoutSizes { rules: t.runout_rules.iter().map(rule).collect::<Result<_, _>>()? },
            pio_rounding: false,
            inside: None,
        };
        check(&config)?;
        Ok(config)
    }

    /// The settings for the builder of two to four players. `amount`: chips in the parts that are counted (refused where they are no amount).
    pub fn for_many(&self, amount: &dyn Fn(f64) -> Result<i64, Error>, isomorphism: bool) -> Result<many::TreeConfig, Error> {
        let t = self;
        let Caps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = t.caps;
        t.players()?;
        if !t.runout_rules.is_empty() {
            return Err(TreeError::RulesForMany.into());
        }
        let some = |x: Option<f64>| x.map(amount).transpose();
        let config = many::TreeConfig {
            board: crate::cards::parse_board(&t.board)?,
            pot: amount(t.pot)?,
            stacks: t.stacks.iter().map(|&s| amount(s)).collect::<Result<_, _>>()?,
            menus: t.bets.iter().map(|player| player.each_ref().map(sizes)).collect(),
            cap: t.bets_and_raises_per_street,
            allin_threshold: t.allin_threshold,
            allin_commit: t.allin_commit,
            caps: many::Caps { max_bet: some(max_bet)?, max_bet_total: some(max_bet_total)?, max_raises, bet_increment: some(bet_increment)?, min_bet: some(min_bet)? },
            round_to: amount(t.chip_unit)?.max(1),
            chip: t.parts_of_a_chip,
            sit_out: t.sits_out.clone(),
            iso_swaps: [isomorphism; 6],
        };
        crate::multiway::inputs::check(&config)?;
        Ok(config)
    }
}

/// Refuses settings of a tree that cannot be, typed or read from a file.
pub fn check(t: &TreeConfig) -> Result<(), TreeError> {
    let good = |x: f64| x.is_finite() && x >= 0.0;
    if !(t.pot > 0.0 && good(t.pot) && good(t.eff_stack) && good(t.chip_unit)) {
        return Err(TreeError::Amounts { pot: t.pot, stack: t.eff_stack, chip_unit: t.chip_unit });
    }
    if too_fine(t.chip_unit) {
        return Err(TreeError::UnitTooFine(t.chip_unit));
    }
    // (A new solve goes through here too: the engine takes any number, and solved a bet of -50% of the pot.)
    let mut menus = t.sizes.iter().flatten().chain(t.runout.rules.iter().flat_map(|r| r.sizes.iter().flatten()));
    if let Some(x) = menus.find_map(pt::StreetSizes::impossible) {
        return Err(TreeError::Size(x));
    }
    if !good(t.allin_threshold) {
        return Err(TreeError::AllinThreshold(t.allin_threshold));
    }
    check_commit(t.allin_commit)?;
    let c = &t.caps;
    for (name, cap) in [("max_bet", c.max_bet), ("max_bet_total", c.max_bet_total), ("bet_increment", c.bet_increment), ("min_bet", c.min_bet)] {
        if let Some(x) = cap.filter(|x| !(*x > 0.0 && x.is_finite())) {
            return Err(TreeError::Cap { name, value: x });
        }
    }
    Ok(())
}

/// Refuses shares of the chips behind (`allin_commit`) that cannot be.
pub(crate) fn check_commit(shares: [f64; 3]) -> Result<(), TreeError> {
    if shares.iter().all(|x| (0.0..=1.0).contains(x)) { Ok(()) } else { Err(TreeError::AllinCommit(shares)) }
}

// ---------------------------------------------------------------- the game

impl Rake {
    pub fn check(&self) -> Result<(), Error> {
        if (0.0..1.0).contains(&self.fraction) && self.cap.is_none_or(|c| c >= 0.0) { Ok(()) } else { Err(theta_runtime::fault::said::rake().error(format!("rake: fraction in [0, 1) and cap at least 0, not fraction {} and cap {}", self.fraction, self.cap.map_or("none".into(), |c| c.to_string())))) }
    }

    /// The rake that Pio's command reads, whose numbers have 32 bits (0.05 is 0.05000000074505806), and which is taken from every pot: what a spot of
    /// Pio's algorithms is solved with, so what its list says.
    pub fn as_pio_reads(self) -> Rake {
        Rake { fraction: f64::from(self.fraction as f32), cap: self.cap.map(|c| f64::from(c as f32)), on_folds: true }
    }

    /// Whether `game` has this rake, to the bit (None: whether it has none).
    pub fn is_of(rake: Option<&Rake>, game: &Game) -> bool {
        match rake.filter(|r| r.fraction != 0.0) {
            None => game.rake_fraction == 0.0,
            Some(r) => (r.fraction, r.cap.unwrap_or(1e9), r.on_folds) == (game.rake_fraction, game.rake_cap, game.rake_folds),
        }
    }

    /// On a game before its first iteration.
    pub fn put_on(&self, game: &mut Game) -> Result<(), Error> {
        self.check()?;
        game.rake_fraction = self.fraction;
        game.rake_cap = self.cap.unwrap_or(1e9);
        game.rake_folds = self.on_folds;
        Ok(())
    }
}

/// The settings of a tree with bet sizes, a number of raises and a chip unit, and nothing else: no all-in rules, no caps, one menu on every runout.
pub fn plain(board: Vec<Card>, pot: f64, eff_stack: f64, sizes: [[pt::StreetSizes; 3]; 2], cap: u32, chip_unit: f64) -> TreeConfig {
    // (Every setting by name, no default: one added to the tree does not compile until somebody has decided what it is here.)
    TreeConfig {
        board, pot, eff_stack, sizes, cap, chip_unit,
        allin_threshold: 0.0,
        caps: pt::StreetCaps { max_bet: None, max_bet_total: None, max_raises: None, bet_increment: None, min_bet: None },
        allin_commit: [0.0; 3],
        runout: pt::RunoutSizes { rules: vec![] },
        pio_rounding: false,
        inside: None,
    }
}

/// Refuses hands' weights that are no share of a hand: below 0, above 1 (but for the last digits of a product of frequencies) or no number.
pub(crate) fn weights(names: &[&str], ranges: &[&[f32]]) -> Result<(), Error> {
    let wrong = |r: &[f32]| r.iter().copied().find(|w| !(*w >= 0.0 && *w <= 1.0 + 1e-4));
    match ranges.iter().zip(names).find_map(|(r, who)| Some((who, wrong(r)?))) {
        Some((who, w)) => Err(err!("{who} has a hand with the weight {w}: 0 to 1")),
        None => Ok(()),
    }
}

/// A spot of two players in the engine's own values.
#[derive(Clone, Debug)]
pub struct Spot {
    pub tree: TreeConfig,
    /// OOP, IP.
    pub ranges: [Range; 2],
    pub rake: Option<Rake>,
}

impl Spot {
    /// The tree with its hands and its rake; prizes and folded players are put on it by who knows them, before the first iteration. `dead_rivers`: as
    /// `Game::with_dead_rivers` (None: by `THETA_DEAD_RIVERS`).
    pub fn game(&self, options: BuildOptions, dead_rivers: Option<bool>) -> Result<Game, Error> {
        check(&self.tree)?;
        weights(&["OOP", "IP"], &[&self.ranges[0].0, &self.ranges[1].0])?;
        self.rake.iter().try_for_each(Rake::check)?;
        let ranges = [&self.ranges[0], &self.ranges[1]];
        let mut game = match dead_rivers {
            Some(on) => Game::with_dead_rivers(self.tree.clone(), ranges, options, on),
            None => Game::with_options(self.tree.clone(), ranges, options),
        }?;
        self.rake.iter().try_for_each(|r| r.put_on(&mut game))?;
        Ok(game)
    }

    /// What it takes, nothing built.
    pub fn estimate(&self, threads: usize, target_pct: f64, dead_rivers: bool) -> Result<crate::estimate::Estimate, Error> {
        check(&self.tree)?;
        crate::estimate::estimate_with(&self.tree, [&self.ranges[0], &self.ranges[1]], threads, target_pct, dead_rivers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sized(x: f64) -> pt::StreetSizes {
        pt::StreetSizes { bet: vec![x, x + 1.0], raise: vec![x + 2.0], reraise: vec![vec![x + 3.0], vec![x + 4.0]], donk: Some(vec![x + 5.0]), allin: x < 40.0 }
    }

    /// Every setting of a tree, each another than its neighbours and the usual one, comes back from the words of a file as it was. Among them where a
    /// rule for some runouts ends (`spr`), which until 2026-12-27 no test looked at.
    #[test]
    fn a_tree_comes_back_from_its_words() {
        let rule = |spr, line: Option<&[&str]>| pt::RunoutRule {
            street: 2, cards: vec![], line: line.map(|l| l.iter().map(|x| x.to_string()).collect()), spr, sizes: [Some(sized(80.0)), None],
        };
        let config = TreeConfig {
            board: crate::cards::parse_board("Kh9h5d2d").unwrap(), pot: 5.5, eff_stack: 21.25, sizes: [0.0, 1.0].map(|p| [10.0, 20.0, 30.0].map(|s| sized(s + p * 30.0))), cap: 3, allin_threshold: 0.2,
            caps: pt::StreetCaps { max_bet: Some(9.0), max_bet_total: Some(12.0), max_raises: Some(2), bet_increment: Some(0.5), min_bet: Some(1.5) },
            chip_unit: 0.25, allin_commit: [0.5, 0.6, 0.7],
            runout: pt::RunoutSizes { rules: vec![rule(Some((0.5, 1.5)), None), rule(Some((1.5, f64::INFINITY)), None), rule(None, Some(&["c", "c"]))] }, pio_rounding: false,
            inside: None,
        };
        assert_eq!(Tree::of_two(&config).unwrap().for_two().unwrap(), config);
    }

    /// What no spot can have is refused: an amount, a weight.
    #[test]
    fn what_cannot_be_is_refused() {
        let good = TreeConfig { board: crate::cards::parse_board("Kh9h5d2d7c").unwrap(), pot: 10.0, eff_stack: 30.0, ..Default::default() };
        check(&good).unwrap();
        for bad in [-1.0, f64::INFINITY, f64::NAN] {
            assert!(check(&TreeConfig { eff_stack: bad, ..good.clone() }).is_err(), "a stack of {bad}");
            assert!(check(&TreeConfig { pot: bad, ..good.clone() }).is_err(), "a pot of {bad}");
            assert!(check(&TreeConfig { chip_unit: bad, ..good.clone() }).is_err(), "a chip unit of {bad}");
        }
        for (weight, fine) in [(0.0, false), (0.5, true), (1.0, true), (1.5, false), (-1.0, false)] {
            assert_eq!(range_of(&vec![(weight, "AcAd".into())]).is_ok(), fine, "a weight of {weight}");
        }
    }

    /// Between two the smaller stack counts, whoever has it.
    #[test]
    fn the_smaller_stack_is_the_effective_one() {
        let mut tree = Tree::of_two(&TreeConfig { board: crate::cards::parse_board("Kh9h5d2d7c").unwrap(), pot: 10.0, eff_stack: 30.0, ..Default::default() }).unwrap();
        for stacks in [[30.0, 20.0], [20.0, 30.0]] {
            tree.stacks = stacks.to_vec();
            assert_eq!(tree.for_two().unwrap().eff_stack, 20.0, "{stacks:?}");
        }
    }
}
