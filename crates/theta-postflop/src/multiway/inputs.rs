//! A pot for the builder of two to four players: [`Spot::game`] makes the game, of a file, a call or a program's own. What a file holds of it is
//! [`crate::inputs::Tree`], the one for any number of players.

use crate::tree_error::TreeError;
use theta_runtime::error::Error;
use theta_runtime::err;
use super::payoff::PayoffModel;
use super::solver::{Build, Game};
use super::tree::{Caps as TreeCaps, TreeConfig};
use crate::street_sizes::StreetSizes;
use crate::cards::Card;
use crate::inputs::check_commit;

/// A rake without a cap, in the engine's units.
pub const NO_CAP: i64 = i64::MAX / 4;

/// Refuses settings of a tree that cannot be, typed or read from a file.
pub fn check(t: &TreeConfig) -> Result<(), TreeError> {
    if let Some(x) = t.menus.iter().flatten().find_map(StreetSizes::impossible) {
        return Err(TreeError::Size(x));
    }
    if !(t.allin_threshold >= 0.0 && t.allin_threshold.is_finite()) {
        return Err(TreeError::AllinThreshold(t.allin_threshold));
    }
    check_commit(t.allin_commit)
}

/// The settings of a tree with one menu for everybody, a number of raises, and nothing else: no all-in rule, no caps, nobody sits out. In parts of a chip,
/// `chip` to one, bets in steps of one part. `iso_swaps`: suits that may be swapped (`TreeConfig::iso_swaps`).
pub fn plain(board: Vec<Card>, pot: i64, stacks: Vec<i64>, menu: [StreetSizes; 3], cap: u32, chip: i64, iso_swaps: [bool; 6]) -> TreeConfig {
    // (Every setting by name: one added to the tree does not compile until somebody has decided what it is here.)
    let n = stacks.len();
    TreeConfig {
        board, pot, stacks, cap, chip, iso_swaps,
        menus: vec![menu; n],
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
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
    pub fn game(&self, how: &Build) -> Result<Game, Error> {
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
        Game::build(self.tree.clone(), self.ranges, self.payoff, how)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::inputs::Tree;

    /// As two players' (`crate::inputs`): every setting another than its neighbours and the usual one, and back from the words of a file as it was.
    #[test]
    fn a_tree_comes_back_from_its_words() {
        let menu = |x: f64| StreetSizes { bet: vec![x, x + 1.0], raise: vec![x + 2.0], reraise: vec![vec![x + 3.0], vec![x + 4.0]], donk: Some(vec![x + 5.0]), allin: x < 40.0 };
        let config = TreeConfig {
            board: parse_board("Kh9h5d2d").unwrap(), pot: 1_250, stacks: vec![2_000, 3_500, 6_000], menus: [0.0, 30.0, 60.0].map(|p| [10.0, 20.0, 30.0].map(|s| menu(s + p))).to_vec(), cap: 3,
            allin_threshold: 0.2, allin_commit: [0.5, 0.6, 0.7], caps: TreeCaps { max_bet: Some(900), max_bet_total: Some(1_200), max_raises: Some(2), bet_increment: Some(50), min_bet: Some(150) },
            round_to: 25, sit_out: vec![false, true, false], chip: 100, iso_swaps: [true; 6],
        };
        let back = Tree::of_many(&config).for_many(&|x| Ok((x * 100.0).round() as i64), true).unwrap();
        assert_eq!(format!("{back:?}"), format!("{config:?}"));
    }

    #[test]
    fn sizes_that_cannot_be_are_refused() {
        let with = |bet: f64, raise: f64, allin_threshold: f64| {
            let menu = || StreetSizes { bet: vec![bet], raise: vec![raise], allin: true, ..Default::default() };
            let tree = plain(parse_board("Kh9h5d2d7c").unwrap(), 1_000, vec![2_000; 3], [menu(), menu(), menu()], 2, 100, [false; 6]);
            check(&TreeConfig { allin_threshold, ..tree })
        };
        with(50.0, 60.0, 0.2).unwrap();
        for (bet, raise, threshold) in [(-50.0, 60.0, 0.2), (0.0, 60.0, 0.2), (50.0, f64::INFINITY, 0.2), (50.0, 60.0, -0.1), (50.0, 60.0, f64::NAN)] {
            assert!(with(bet, raise, threshold).is_err(), "{bet} {raise} {threshold}");
        }
    }
}
