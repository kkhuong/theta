//! One flop of equity realization (theta-preflop's `realize`, which values the flop of its Monte
//! Carlo preflop solver with exact postflop solves): a heads-up flop solved with a small bet tree,
//! and every hand's postflop EV next to its check-down EV (the same game without bets). Plain
//! arguments, so that theta-preflop does not depend on this crate; theta-api passes this to
//! theta-preflop as its flop solver (refactor phase 2; it was theta-realize's `solve_flops`).

use crate::range::Range;
use crate::solver::BuildOptions;
use crate::{Game, StreetSizes, TreeConfig};

/// The bet tree of a flop: the same for both players and every street's raises, bets in % of the
/// pot, raises in % of the pot after calling (empty: all-in is the only raise when `allin`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlopBets {
    pub flop: Vec<f64>,
    pub turn: Vec<f64>,
    pub river: Vec<f64>,
    pub raise: Vec<f64>,
    /// Leads of the player out of position into the previous street's aggressor (turn and river),
    /// % of the pot; empty: the street's bet sizes.
    pub donk: Vec<f64>,
    pub allin: bool,
    /// Bets and raises per street.
    pub cap: u32,
}

/// What [`solve_flop_evs`] gives.
#[derive(Clone, Debug)]
pub struct FlopEvs {
    /// Per player (0 out of position), per hand of its range on the board in the solver's order:
    /// the combo (theta-cards' combo index), its postflop EV and its check-down EV, in chips.
    pub hands: [Vec<(usize, f64, f64)>; 2],
    /// Exploitability of the postflop solve (chips) when it stopped, and its iterations.
    pub exploitability: f64,
    pub iterations: u32,
}

/// How the flop games are built: 16-bit storage and only one turn / river card per suit-isomorphic
/// class (`BuildOptions`; exact, up to 3.4x less memory on a monotone flop).
const SMALL: BuildOptions = BuildOptions { compressed: true, isomorphic: true };

fn sizes(bets: &FlopBets) -> [[StreetSizes; 3]; 2] {
    let donk = if bets.donk.is_empty() { None } else { Some(bets.donk.clone()) };
    let street = |bet: &Vec<f64>| StreetSizes { bet: bet.clone(), raise: bets.raise.clone(), donk: donk.clone(), allin: bets.allin };
    let one = [street(&bets.flop), street(&bets.turn), street(&bets.river)];
    [one.clone(), one]
}

/// Solves the heads-up flop `board` (pot and effective stack in big blinds, `ranges`: 1326 combo
/// weights per player, out of position first) with `bets`, 20 iterations at a time until the
/// exploitability is at most `target_pct` % of the pot or `max_iterations` are done, and reads
/// every hand's EV; then the same game without bets (the check-down) for the check-down EVs.
/// Both games are built 16-bit and suit-isomorphic, with the fast isomorphism; the solve splits its
/// work over the threads of the rayon pool it is called in.
pub fn solve_flop_evs(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
) -> Result<FlopEvs, String> {
    let ranges = [Range(ranges[0].to_vec()), Range(ranges[1].to_vec())];
    let board = crate::cards::parse_board(board)?;
    let base = TreeConfig { board, pot, eff_stack, cap: bets.cap, chip_unit: 0.01, ..Default::default() };
    let mut game = Game::with_options(TreeConfig { sizes: sizes(bets), ..base.clone() }, [&ranges[0], &ranges[1]], SMALL)?;
    game.set_fast_isomorphism(true);
    let target = target_pct / 100.0 * pot;
    let mut expl = f64::INFINITY;
    while game.iteration < max_iterations {
        for _ in 0..20 {
            game.iterate();
        }
        expl = game.exploitability_fast().0;
        if expl <= target {
            break;
        }
    }
    let mut check = Game::with_options(base, [&ranges[0], &ranges[1]], SMALL)?;
    check.set_fast_isomorphism(true);
    let mut hands: [Vec<(usize, f64, f64)>; 2] = [Vec::new(), Vec::new()];
    for (p, out) in hands.iter_mut().enumerate() {
        let post = game.hand_evs_fast(p);
        let down = check.hand_evs_fast(p);
        *out = game.t.hands[p].iter().zip(post.iter().zip(&down)).map(|(&(a, b), (&x, &y))| (crate::cards::combo_index(a, b), x, y)).collect();
    }
    Ok(FlopEvs { hands, exploitability: expl, iterations: game.iteration })
}
