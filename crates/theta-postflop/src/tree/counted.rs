//! A tree's amounts, counted ([`Amount`]): made here from [`TreeConfig`], added and compared by the builder, and turned into chips for the nodes.

use theta_runtime::error::Error;
use super::{Action, TreeConfig};
use crate::betting_rules::{self, Chips, Limits};
use theta_runtime::amount::{Amount, Step};

/// `TreeConfig`'s amounts.
pub(super) struct Counted<'a> {
    cfg: &'a TreeConfig,
    pub pot: Amount,
    pub stack: Amount,
    /// Bets are multiples of it (`chip_unit`).
    unit: Step,
    /// `caps.bet_increment`, else the unit.
    increment: Step,
    pub limits: Limits<Amount>,
    /// The stack as given: a third of a chip is no whole number of units, and an all-in leaves nothing of it.
    given_stack: f64,
}

/// An action of the menu, its bet counted.
pub(super) type Play = betting_rules::Play<Amount>;

impl<'a> Counted<'a> {
    pub fn new(cfg: &'a TreeConfig) -> Self {
        let unit = if cfg.chip_unit > 0.0 { cfg.chip_unit } else { 1.0 };
        let caps = &cfg.caps;
        let increment = Step::new(caps.bet_increment.filter(|&x| x > 0.0).unwrap_or(unit));
        // (In steps where they are whole numbers of it: three thirds are the bet of 1 that is legal.)
        let given = |x: f64| increment.count(x);
        let step = Step::new(unit);
        Counted {
            cfg,
            pot: given(cfg.pot),
            stack: given(cfg.eff_stack),
            unit: step,
            increment,
            limits: Limits {
                wagers: betting_rules::most_wagers(cfg.cap, caps.max_raises),
                least: given(unit),
                min_bet: caps.min_bet.map_or(Amount::ZERO, |x| given(step.chips(step.up(step.count(x))))),
                max_bet: caps.max_bet.map(given),
                max_total: caps.max_bet_total.map(given),
                capped: !caps.is_off(),
                any_raise: caps.is_off(),
                no_call: Some(step.one()),
            },
            given_stack: cfg.eff_stack,
        }
    }

    /// An amount of chips in the tree, counted.
    pub fn count(&self, chips: f64) -> Amount {
        self.increment.count(chips)
    }

    /// Chips put in since the root, for a node.
    pub fn invested(&self, x: Amount) -> f64 {
        if x == self.stack { self.given_stack } else { self.increment.chips(x) }
    }

    /// The node's action; `before`: what the player had in when the street began.
    pub fn action(&self, a: Play, before: Amount) -> Action {
        match a {
            Play::Fold => Action::Fold,
            Play::Check => Action::Check,
            Play::Call => Action::Call,
            // (What it adds to the chips of the streets before, so that both names of a bet follow from each other: `line::name_of`.)
            Play::Bet(t) => Action::Bet(Amount::near(self.invested(before + t) - self.invested(before)).chips()),
        }
    }
}

impl Chips<Amount> for Counted<'_> {
    fn share(&self, base: Amount, percent: f64, of: Amount) -> Amount {
        let total = base.chips() + percent / 100.0 * of.chips();
        if self.cfg.pio_rounding { self.unit.nearest_of_doubles(total) } else { self.unit.nearest_share(total) }
    }

    fn near_all_in(&self, behind: Amount, pot: Amount) -> bool {
        near_all_in(self.cfg, behind, pot)
    }

    fn whole(&self, x: Amount) -> Amount {
        self.unit.down(x)
    }

    fn down(&self, x: Amount) -> Amount {
        self.increment.down(x)
    }

    fn up(&self, x: Amount) -> Amount {
        self.increment.up(x)
    }
}

/// The amounts of `cfg` that cannot be counted, in words.
pub(crate) fn check(cfg: &TreeConfig) -> Result<(), Error> {
    let caps = &cfg.caps;
    let given = [("pot", Some(cfg.pot)), ("effective stack", Some(cfg.eff_stack)), ("chip_unit", Some(cfg.chip_unit)), ("max_bet", caps.max_bet), ("max_bet_total", caps.max_bet_total),
        ("min_bet", caps.min_bet), ("bet_increment", caps.bet_increment)];
    given.into_iter().filter_map(|(what, x)| Some((what, x?))).try_for_each(|(what, x)| Amount::of(what, x).map(drop))?;
    let unit = if cfg.chip_unit > 0.0 { cfg.chip_unit } else { 1.0 };
    betting_rules::check_limits([caps.max_bet, caps.max_bet_total], unit)?;
    // Every raise of every menus, the runout rules' too.
    let menus = cfg.sizes.iter().flatten().chain(cfg.runout.rules.iter().flat_map(|r| r.sizes.iter().flatten()));
    let raises = menus.flat_map(|m| m.raise.iter().chain(m.reraise.iter().flatten()).copied());
    let step = unit.max(caps.min_bet.unwrap_or(0.0));
    crate::raises::check(cfg.pot, cfg.eff_stack, step, raises, betting_rules::most_wagers(cfg.cap, caps.max_raises))
}

/// Whether a bet that leaves `behind` in a pot of `pot` with it becomes the all-in: less than `allin_threshold` of the pot, to the nearest unit, so that
/// blinds and chips decide alike. Pio's algorithms (`TreeConfig::pio_rounding`) compare the product as it is.
pub fn near_all_in(cfg: &TreeConfig, behind: Amount, pot: Amount) -> bool {
    let least = cfg.allin_threshold;
    behind <= Amount::ZERO || if cfg.pio_rounding { behind.chips() < least * pot.chips() } else { behind < pot.times(least) }
}
