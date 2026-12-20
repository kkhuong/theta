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
    let street = |bet: &Vec<f64>| StreetSizes { bet: bet.clone(), raise: bets.raise.clone(), reraise: vec![], donk: donk.clone(), allin: bets.allin };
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
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, None)
}

/// Tournament payouts for [`solve_flop_evs_icm`]: the two players' stacks behind at the flop
/// (out of position first; at least the effective stack), everyone else's stack and the payouts,
/// all in big blinds / prize units.
#[derive(Clone, Debug, PartialEq)]
pub struct FlopIcm {
    pub behind: [f64; 2],
    pub others: Vec<f64>,
    pub payouts: Vec<f64>,
}

impl FlopIcm {
    /// Player `p`'s ICM value when `winner` takes the pot and `extra` more chips from the other.
    fn value(&self, pot: f64, p: usize, winner: usize, extra: f64) -> f64 {
        let mut stacks = vec![self.behind[0], self.behind[1]];
        stacks[winner] += pot + extra;
        stacks[1 - winner] -= extra;
        stacks.extend_from_slice(&self.others);
        crate::payoff::icm_equity(&stacks, &self.payouts)[p]
    }

    /// What winning the pot is worth over losing it, per player ($).
    pub fn swing(&self, pot: f64) -> [f64; 2] {
        [0, 1].map(|p| self.value(pot, p, p, 0.0) - self.value(pot, p, 1 - p, 0.0))
    }
}

/// [`solve_flop_evs`] with ICM payoffs (`Game::set_icm` on both games). Every EV is given in
/// chips of a pot-sized swing: `pot * ($EV - $ if the player loses the pot) / swing`, so that
/// (postflop - check-down) / pot is the player's gain as a share of what the pot is worth to him
/// in prize money (the leaf net's ICM target, `theta_preflop::realize::leafnet`). The
/// exploitability is scaled the same way (by the mean swing).
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs_icm(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    icm: &FlopIcm,
) -> Result<FlopEvs, String> {
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(icm))
}

#[allow(clippy::too_many_arguments)]
fn solve_flop_evs_with(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    icm: Option<&FlopIcm>,
) -> Result<FlopEvs, String> {
    let ranges = [Range(ranges[0].to_vec()), Range(ranges[1].to_vec())];
    let board = crate::cards::parse_board(board)?;
    let base = TreeConfig { board, pot, eff_stack, cap: bets.cap, chip_unit: 0.01, ..Default::default() };
    let mut game = Game::with_options(TreeConfig { sizes: sizes(bets), ..base.clone() }, [&ranges[0], &ranges[1]], SMALL)?;
    game.set_fast_isomorphism(true);
    // Under ICM: $ per chip of the pot, from the mean swing.
    let scale = match icm {
        Some(i) => {
            game.set_icm(i.behind, &i.others, &i.payouts)?;
            let s = i.swing(pot);
            (s[0] + s[1]) / 2.0 / pot
        }
        None => 1.0,
    };
    let target = target_pct / 100.0 * pot * scale;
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
    // Chips of a pot-sized swing (identity without ICM).
    let mut to_chips = [(0.0, 1.0); 2];
    if let Some(i) = icm {
        check.set_icm(i.behind, &i.others, &i.payouts)?;
        let s = i.swing(pot);
        to_chips = [0, 1].map(|p| (i.value(pot, p, 1 - p, 0.0), pot / s[p]));
    }
    let mut hands: [Vec<(usize, f64, f64)>; 2] = [Vec::new(), Vec::new()];
    for (p, out) in hands.iter_mut().enumerate() {
        let post = game.hand_evs_fast(p);
        let down = check.hand_evs_fast(p);
        let (lose, k) = to_chips[p];
        let chips = |x: f64| if icm.is_some() { (x - lose) * k } else { x };
        *out = game.t.hands[p].iter().zip(post.iter().zip(&down)).map(|(&(a, b), (&x, &y))| (crate::cards::combo_index(a, b), chips(x), chips(y))).collect();
    }
    Ok(FlopEvs { hands, exploitability: expl / scale, iterations: game.iteration })
}
