//! What the program fills in where a call names nothing, for everything that decides the game a postflop spot is: one table, read where a call is
//! resolved and nowhere else (results/format_1_2026-12-26). A file holds what was filled in, so that opening it asks nothing here.
//!
//! In a program with debug assertions a test can put [`OTHERS`] in its place ([`use_others`]): a file that opens otherwise then has left something out.
//! What a solve only runs with (accuracy, iterations, threads, storage, device) is not here: it does not change the game.

use std::sync::atomic::{AtomicBool, Ordering};

pub struct Defaults {
    /// Bets of a street the call gives none for, in % of the pot; its raises.
    pub bet: &'static str,
    pub raise: &'static str,
    /// Bets and raises per street.
    pub cap: u32,
    /// The chip unit where whole chips would move a bet.
    pub fine_chip_unit: f64,
    /// A pot won by a fold is raked.
    pub rake_folds: bool,
    /// The blinds of the hands that follow (FGS, continuation): how many of the big one the pot is, the small one as a part of the big one.
    pub big_blinds_in_the_pot: f64,
    pub small_blind_of_the_big: f64,
    pub moving_button: bool,
    /// FGS: hands ahead by the players at the table (`theta_hrc::fgsdepth`), and with three in a pot.
    pub fgs_depth: &'static str,
    pub fgs_depth_3way: usize,
    pub mtt_method: theta_preflop::mtt_de::MttMethod,
    /// The part of a progressive bounty that is paid out.
    pub bounty_factor: f64,
    /// Steps of the continuation model (0: the model's own, 60).
    pub continuation_steps: usize,
    /// Deals counted for the folded hands (None: by the method, `theta_cards::bunching::auto_samples`).
    pub deals: Option<u64>,
    /// The depth whose folding charts a spot of some depth takes, as a multiple of it.
    pub chart_depth: f64,
}

pub const TODAY: Defaults = Defaults {
    bet: "33,75",
    raise: "60",
    cap: 4,
    fine_chip_unit: 0.01,
    rake_folds: true,
    big_blinds_in_the_pot: 10.0,
    small_blind_of_the_big: 0.5,
    moving_button: false,
    fgs_depth: "auto",
    fgs_depth_3way: 1,
    mtt_method: theta_preflop::mtt_de::MttMethod::Auto,
    bounty_factor: 0.5,
    continuation_steps: 0,
    deals: None,
    chart_depth: 1.0,
};

/// Every one another, for tests.
pub const OTHERS: Defaults = Defaults {
    bet: "45",
    raise: "90",
    cap: 2,
    fine_chip_unit: 0.05,
    rake_folds: false,
    big_blinds_in_the_pot: 3.0,
    small_blind_of_the_big: 0.25,
    moving_button: true,
    fgs_depth: "2,10,2",
    fgs_depth_3way: 2,
    mtt_method: theta_preflop::mtt_de::MttMethod::De,
    bounty_factor: 0.25,
    continuation_steps: 12,
    deals: Some(50_000),
    chart_depth: 2.5,
};

static OTHER: AtomicBool = AtomicBool::new(false);

/// The program's defaults.
pub fn now() -> &'static Defaults {
    if cfg!(debug_assertions) && OTHER.load(Ordering::Relaxed) { &OTHERS } else { &TODAY }
}

/// For a test program of its own: every default is another (`false`: as they are). Without debug assertions nothing happens, and the answer is false.
pub fn use_others(on: bool) -> bool {
    OTHER.store(on, Ordering::Relaxed);
    cfg!(debug_assertions)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_engines_own_defaults_are_the_same() {
        let tree = theta_postflop::tree::TreeConfig::default();
        assert_eq!((super::TODAY.cap, tree.chip_unit), (tree.cap, 1.0));
        assert_eq!(super::TODAY.mtt_method, Default::default());
    }
}
