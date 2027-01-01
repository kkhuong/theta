//! What a pot of three or more players is built from, as far as this crate goes: as [`crate::inputs`] for two, whose hands and rake these are. A file holds
//! [`Tree`] in its list (`theta_api::postflop::multiway::inputs`); [`Spot::game`] makes the game, of a file, a call or a program's own.

use crate::tree_error::TreeError;
use theta_runtime::error::Error;
use theta_runtime::err;
use super::payoff::PayoffModel;
use super::showdown::Kind;
use super::solver::Game;
use super::tree::{Caps as TreeCaps, StreetMenu, TreeConfig};
use crate::cards::{card_str, parse_board, Card};
use crate::inputs::named;
use serde::{Deserialize, Serialize};

/// Chips, sizes in % of the pot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    pub board: String,
    pub pot: f64,
    /// By player: chips behind.
    pub stacks: Vec<f64>,
    /// By player, then flop, turn, river.
    pub bets: Vec<[Menu; 3]>,
    pub bets_and_raises_per_street: u32,
    pub allin_threshold: f64,
    pub chip_unit: f64,
    pub caps: Caps,
    /// By player: can only fold at the first decision.
    pub sits_out: Vec<bool>,
    /// Parts of a chip that are counted: 100, 10,000 or 1,000,000; under chip EV also a multiple of them (300 where bets go in steps of 1/3).
    pub parts_of_a_chip: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    pub bet: Vec<f64>,
    pub raise: Vec<f64>,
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

/// A rake without a cap, in the engine's units.
pub const NO_CAP: i64 = i64::MAX / 4;

impl Tree {
    pub fn of(cfg: &TreeConfig) -> Tree {
        // (Taken apart by name: a setting added to the tree does not compile until it is saved.)
        let TreeConfig { board, pot, stacks, menus, cap, allin_threshold, caps, round_to, sit_out, chip, iso_swaps: _ } = cfg.clone();
        let TreeCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = caps;
        let menu = |m: &StreetMenu| {
            let StreetMenu { bet, raise, allin } = m.clone();
            Menu { bet, raise, allin }
        };
        let count = chip as f64;
        let chips = |u: i64| u as f64 / count;
        Tree {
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
        }
    }

    /// The settings for the engine. `amount`: chips in the parts that are counted (refused where they are no amount).
    pub fn config(&self, amount: &dyn Fn(f64) -> Result<i64, Error>, isomorphism: bool) -> Result<TreeConfig, Error> {
        let t = self;
        let n = t.stacks.len();
        if [t.bets.len(), t.sits_out.len()] != [n; 2] {
            return Err(err!("{n} stacks and {} menus of bets: one of each per player", t.bets.len()));
        }
        let some = |x: Option<f64>| x.map(amount).transpose();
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
        check(&cfg)?;
        Ok(cfg)
    }
}

/// Refuses settings of a tree that cannot be, typed or read from a file.
pub fn check(t: &TreeConfig) -> Result<(), TreeError> {
    let sizes = t.menus.iter().flatten().flat_map(|m| m.bet.iter().chain(&m.raise));
    if let Some(x) = sizes.copied().find(|x| !(*x > 0.0 && x.is_finite())) {
        return Err(TreeError::Size(x));
    }
    if !(t.allin_threshold >= 0.0 && t.allin_threshold.is_finite()) {
        return Err(TreeError::AllinThreshold(t.allin_threshold));
    }
    Ok(())
}

/// The settings of a tree with one menu for everybody, a number of raises, and nothing else: no all-in rule, no caps, nobody sits out. In parts of a chip,
/// `chip` to one, bets in steps of one part. `iso_swaps`: suits that may be swapped (`TreeConfig::iso_swaps`).
pub fn plain(board: Vec<Card>, pot: i64, stacks: Vec<i64>, menu: [StreetMenu; 3], cap: u32, chip: i64, iso_swaps: [bool; 6]) -> TreeConfig {
    // (Every setting by name: one added to the tree does not compile until somebody has decided what it is here.)
    let n = stacks.len();
    TreeConfig {
        board, pot, stacks, cap, chip, iso_swaps,
        menus: vec![menu; n],
        allin_threshold: 0.0,
        caps: TreeCaps { max_bet: None, max_bet_total: None, max_raises: None, bet_increment: None, min_bet: None },
        round_to: 1,
        sit_out: vec![false; n],
    }
}

/// A pot in the engine's own values.
pub struct Spot<'a> {
    pub tree: &'a TreeConfig,
    /// By player: 1326 weights.
    pub ranges: &'a [Vec<f32>],
    /// The rake too.
    pub payoff: &'a PayoffModel,
}

impl Spot<'_> {
    /// `compress`: as `Game::new_with`.
    pub fn game(&self, kind: Kind, max_memory: usize, compress: Option<bool>) -> Result<Game, Error> {
        let (t, n) = (self.tree, self.tree.stacks.len());
        check(t)?;
        if t.pot <= 0 || t.chip <= 0 || t.stacks.iter().any(|s| *s < 0) {
            return Err(err!("a pot of {} and stacks of {:?} in parts of 1/{} of a chip: they cannot be", t.pot, t.stacks, t.chip));
        }
        if [self.ranges.len(), t.menus.len(), t.sit_out.len()] != [n; 3] {
            return Err(err!("{n} stacks, {} menus of bets, {} players' hands: one of each per player", t.menus.len(), self.ranges.len()));
        }
        let names: Vec<String> = (1..=n).map(|p| format!("player {p}")).collect();
        crate::inputs::weights(&names.iter().map(String::as_str).collect::<Vec<_>>(), &self.ranges.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
        Game::new_with(self.tree.clone(), self.ranges, self.payoff, kind, max_memory, compress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As two players' (`crate::inputs`): every setting another than its neighbours and the usual one, and back from the words of a file as it was.
    #[test]
    fn a_tree_comes_back_from_its_words() {
        let menu = |x: f64| StreetMenu { bet: vec![x, x + 1.0], raise: vec![x + 2.0], allin: x < 40.0 };
        let config = TreeConfig {
            board: parse_board("Kh9h5d2d").unwrap(), pot: 1_250, stacks: vec![2_000, 3_500, 6_000], menus: [0.0, 30.0, 60.0].map(|p| [10.0, 20.0, 30.0].map(|s| menu(s + p))).to_vec(), cap: 3,
            allin_threshold: 0.2, caps: TreeCaps { max_bet: Some(900), max_bet_total: Some(1_200), max_raises: Some(2), bet_increment: Some(50), min_bet: Some(150) },
            round_to: 25, sit_out: vec![false, true, false], chip: 100, iso_swaps: [true; 6],
        };
        let back = Tree::of(&config).config(&|x| Ok((x * 100.0).round() as i64), true).unwrap();
        assert_eq!(format!("{back:?}"), format!("{config:?}"));
    }

    #[test]
    fn sizes_that_cannot_be_are_refused() {
        let with = |bet: f64, raise: f64, allin_threshold: f64| {
            let menu = || StreetMenu { bet: vec![bet], raise: vec![raise], allin: true };
            let tree = plain(parse_board("Kh9h5d2d7c").unwrap(), 1_000, vec![2_000; 3], [menu(), menu(), menu()], 2, 100, [false; 6]);
            check(&TreeConfig { allin_threshold, ..tree })
        };
        with(50.0, 60.0, 0.2).unwrap();
        for (bet, raise, threshold) in [(-50.0, 60.0, 0.2), (0.0, 60.0, 0.2), (50.0, f64::INFINITY, 0.2), (50.0, 60.0, -0.1), (50.0, 60.0, f64::NAN)] {
            assert!(with(bet, raise, threshold).is_err(), "{bet} {raise} {threshold}");
        }
    }
}
