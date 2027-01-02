//! The bet sizes of a tree after the flop: one type for any number of players. The builders (`crate::tree`, `crate::multiway::tree`) hand it to
//! [`crate::betting_rules::Turn::plays`], which turns it into the bets of a decision; theta-study's `spots::bets` reads it from a call and writes it.

use std::borrow::Cow;

/// What one player may bet and raise on one street, in % of the pot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreetSizes {
    /// Bets when nobody has bet yet on this street.
    pub bet: Vec<f64>,
    /// Raises: % of the pot after calling. The first raise (raise level 1), and every raise level
    /// when `reraise` is empty.
    pub raise: Vec<f64>,
    /// Raise sizes of the later raise levels (% of the pot after calling): `reraise[0]` for the
    /// re-raise (level 2), `reraise[1]` for the raise after it (level 3), ...; the last list repeats
    /// for every deeper level. Empty (the default): `raise` at every level, as before raise levels
    /// existed. An empty list at a level offers no sized raise there (only the all-in, if `allin`).
    pub reraise: Vec<Vec<f64>>,
    /// Bets into the player who bet or raised last on the street before and has yet to act (`betting_rules::Turn::leads_into`).
    /// None: as `bet`.
    pub donk: Option<Vec<f64>>,
    /// Offers the all-in wherever the player may bet or raise, first bets, donk bets and every raise level alike.
    pub allin: bool,
}

impl StreetSizes {
    /// The raise sizes at raise `level` (1 = the first raise, facing the street's opening bet; 2 =
    /// the re-raise; ...): `raise` at level 1, then `reraise` with its last list repeating.
    pub fn raise_sizes(&self, level: u32) -> &[f64] {
        match self.reraise.len() {
            0 => &self.raise,
            _ if level <= 1 => &self.raise,
            n => &self.reraise[(level as usize - 2).min(n - 1)],
        }
    }

    /// Sets the raise sizes of raise `level` (1 = `raise`) and, while no deeper level is set, of
    /// every level below it in the tree. Levels skipped between the deepest one set so far and `level`
    /// get the sizes they have now (copied), so set the levels in order (`raise` first) to have
    /// them follow later changes.
    pub fn set_raise_level(&mut self, level: u32, sizes: Vec<f64>) {
        if level <= 1 {
            self.raise = sizes;
            return;
        }
        let i = level as usize - 2;
        while self.reraise.len() < i {
            let now = self.raise_sizes(self.reraise.len() as u32 + 2).to_vec();
            self.reraise.push(now);
        }
        if i < self.reraise.len() {
            self.reraise[i] = sizes;
        } else {
            self.reraise.push(sizes);
        }
    }

    /// The sizes of a bet where nobody has bet on the street; `donk`: into the aggressor of the street before.
    pub fn bet_sizes(&self, donk: bool) -> &[f64] {
        self.donk.as_ref().filter(|_| donk).unwrap_or(&self.bet)
    }

    /// These sizes and `more` beside them wherever a bet or raise of a size is offered.
    pub fn with_more(&self, more: &[f64]) -> Cow<'_, StreetSizes> {
        if more.is_empty() {
            return Cow::Borrowed(self);
        }
        let mut all = self.clone();
        let StreetSizes { bet, raise, reraise, donk, allin: _ } = &mut all;
        [bet, raise].into_iter().chain(reraise).chain(donk).for_each(|sizes| sizes.extend_from_slice(more));
        Cow::Owned(all)
    }

    /// Every raise size, of every raise level.
    pub fn raises(&self) -> impl Iterator<Item = f64> + '_ {
        self.raise
            .iter()
            .chain(self.reraise.iter().flatten())
            .copied()
    }

    /// Every size there is.
    pub fn all(&self) -> impl Iterator<Item = f64> + '_ {
        self.bet
            .iter()
            .chain(self.donk.iter().flatten())
            .copied()
            .chain(self.raises())
    }

    /// A size that is no share of a pot: 0, negative or no number.
    pub fn impossible(&self) -> Option<f64> {
        self.all().find(|x| !(*x > 0.0 && x.is_finite()))
    }
}
