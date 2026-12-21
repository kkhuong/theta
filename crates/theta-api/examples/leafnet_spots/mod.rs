//! The spot sampler shared by `leafnet_data` (training data) and `leafnet_icm_eval` (accuracy
//! against exact ICM solves): random preflop ranges, tournaments around a heads-up pot, and the
//! ICM flop solver.

use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::{FlopEvs, FlopRequest};

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}


/// One training spot of `leafnet_data`, drawn from its number alone (so every tool that reads spot `n` sees the
/// same spot): both ranges, the stack-to-pot ratio, the flop (from [`theta_preflop::realize::FLOPS44`] by weight)
/// and, with `icm_mode`, the tournament around the pot. The draws are in leafnet_data's original order.
#[allow(dead_code)]
pub struct Drawn {
    pub oop: Vec<f64>,
    pub ip: Vec<f64>,
    pub spr: f64,
    pub flop: &'static str,
    pub tour: Option<(theta_postflop::realize::FlopIcm, &'static str)>,
}

/// [`Drawn`] for spot `n`; `order` the 169 classes strongest first, the pot 10 big blinds.
#[allow(dead_code)]
pub fn draw(n: usize, order: &[usize], spr_max: f64, icm_mode: bool) -> Drawn {
    use theta_preflop::realize::FLOPS44;
    let total_weight: f64 = FLOPS44.iter().map(|f| f.1 as f64).sum();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (n as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
    for _ in 0..4 {
        rng.next();
    }
    // Out of position: often the wider caller (BB defence), in position the raiser; both ways.
    let oop = range(&mut rng, order, 0.4);
    let ip = range(&mut rng, order, 0.15);
    let spr = (0.6f64.ln() + rng.next() * (spr_max.max(0.7).ln() - 0.6f64.ln())).exp();
    let pot = 10.0;
    let mut x = rng.next() * total_weight;
    let mut flop = FLOPS44[0].0;
    for (f, w) in FLOPS44 {
        if x < w as f64 {
            flop = f;
            break;
        }
        x -= w as f64;
    }
    let tour = icm_mode.then(|| tournament(&mut rng, spr * pot));
    Drawn { oop, ip, spr, flop, tour }
}


/// What decides a label's value besides its spot; every data and truth line carries it as `label_version`:
/// - `rounding`: the 16-bit rounding of the store that solved it. Heads-up solves pass
///   `theta_postflop::tree::rounding_name()`, 3-way solves `theta_postflop::multiway::tree::rounding_name()` (their
///   store ignores the heads-up setting), so it is the caller's to say;
/// - `target_pct`, `max_iterations`: the stop rule;
/// - `tree`: the bet menu (`theta_preflop::realize::Bets::name` of `settings.bets`, which must be the menu solved: a
///   3-way caller fills it in). Heads-up lines without it used `realize::FIRST_LABEL_TREE`;
/// - `engine_commit`: what THETA_ENGINE_COMMIT named when the program was built (a stale binary then cannot claim the
///   checkout's commit); null when the build did not say.
#[allow(dead_code)]
pub fn label_version(rounding: &str, settings: &theta_preflop::realize::Settings) -> serde_json::Value {
    serde_json::json!({"rounding": rounding, "target_pct": settings.target_pct, "max_iterations": settings.max_iterations,
        "tree": settings.bets.name(), "engine_commit": option_env!("THETA_ENGINE_COMMIT").filter(|c| !c.is_empty())})
}

/// A random preflop range: 169 weights.
pub fn range(rng: &mut Rng, order: &[usize], capped_chance: f64) -> Vec<f64> {
    let width = 0.06 + rng.next() * 0.59;
    let share: Vec<f64> = {
        let t = theta_preflop::hands::combos();
        (0..NUM_CLASSES).map(|c| t.class_combos[c].len() as f64 / 1326.0).collect()
    };
    let cap = if rng.next() < capped_chance { 0.02 + rng.next() * 0.08 } else { 0.0 };
    let mut w = vec![0.0; NUM_CLASSES];
    let mut cum = 0.0;
    for &c in order {
        let mid = cum + share[c] / 2.0;
        cum += share[c];
        if mid < cap || mid > width {
            continue;
        }
        // The last tenth of the range is mixed.
        w[c] = if mid > width * 0.9 { 0.5 } else { 1.0 };
        if rng.next() < 0.3 {
            w[c] *= 0.5 + 0.5 * rng.next();
        }
    }
    w
}


/// LEAFNET_ICM=1: a tournament around the heads-up pot (`FlopIcm`: stacks behind, the other
/// players' stacks, payouts) and its kind, drawn from `rng`. Kinds: a final table (everyone
/// paid, top-heavy), its bubble (one fewer paid), a satellite (equal seats for all but one or
/// two) and winner-take-all (ICM = chips: features 0).
pub fn tournament(rng: &mut Rng, eff: f64) -> (theta_postflop::realize::FlopIcm, &'static str) {
    let left = 3 + (rng.next() * 7.0) as usize; // 3-9 players
    let top = [1.0, 0.68, 0.5, 0.38, 0.3, 0.24, 0.2, 0.17, 0.15];
    let x = rng.next();
    let (kind, mut payouts): (&str, Vec<f64>) = if x < 0.4 {
        ("final_table", top[..left].to_vec())
    } else if x < 0.75 {
        ("bubble", top[..left - 1].to_vec())
    } else if x < 0.92 {
        let seats = left - 1 - usize::from(left > 4 && rng.next() < 0.5);
        ("satellite", vec![1.0; seats])
    } else {
        ("winner_take_all", vec![1.0])
    };
    let sum: f64 = payouts.iter().sum();
    payouts.iter_mut().for_each(|p| *p /= sum);
    // Who covers whom, by how much; the others around an average stack of 8-60 big blinds.
    let cover = 1.0 + 2.0 * rng.next() * rng.next();
    let behind = if rng.next() < 0.5 { [eff, eff * cover] } else { [eff * cover, eff] };
    let average = 8.0 + 52.0 * rng.next();
    let others = (0..left - 2)
        .map(|_| {
            // A log-normal spread (sigma about 0.6) from three uniforms.
            let g = (rng.next() + rng.next() + rng.next() - 1.5) * 1.2;
            (average * g.exp()).max(1.0)
        })
        .collect();
    (theta_postflop::realize::FlopIcm { behind, others, payouts }, kind)
}

/// `theta_api::realize_solve_flop` under the tournament `icm`.
#[allow(dead_code)]
pub fn solve_icm(r: &FlopRequest, icm: &theta_postflop::realize::FlopIcm) -> Result<FlopEvs, String> {
    let b = &r.bets;
    let bets = theta_postflop::realize::FlopBets {
        flop: b.flop.clone(),
        turn: b.turn.clone(),
        river: b.river.clone(),
        raise: b.raise.clone(),
        donk: b.donk.clone(),
        allin: b.allin,
        cap: b.cap,
    };
    let e = theta_postflop::realize::solve_flop_evs_icm(&r.board, r.pot, r.eff_stack, &bets, [&r.ranges[0], &r.ranges[1]], r.target_pct, r.max_iterations, icm)?;
    Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, iterations: e.iterations })
}


/// LEAFNET_FGS=1: the tournament `icm` valued by FGS instead of ICM (`depth` next hands, then ICM):
/// a table of the two players (in position on the button, out of position in the big blind) and the
/// others, blinds 0.5 / 1 with a BB ante of 1bb posted first from the stack, the pot `pot` big blinds;
/// its value curve (`theta_preflop::realize::value_curve`), the payoffs of `solve_curve`.
#[allow(dead_code)]
pub fn fgs_curve(icm: &theta_postflop::realize::FlopIcm, pot: f64, depth: usize) -> Result<theta_postflop::realize::FlopCurve, String> {
    use theta_preflop::betting::{AnteType, HandSetup};
    let n = icm.others.len() + 2;
    let bb = 10_000.0;
    let chips = |x: f64| (x * bb).round() as i64;
    let (oop, ip) = (n - 1, n - 3);
    let mut behind = vec![0i64; n];
    let mut others = icm.others.iter();
    for (seat, b) in behind.iter_mut().enumerate() {
        *b = if seat == oop { chips(icm.behind[0]) } else if seat == ip { chips(icm.behind[1]) } else { chips(*others.next().unwrap()) };
    }
    let pot_chips = chips(pot);
    let mut start = behind.clone();
    start[oop] += pot_chips / 2;
    start[ip] += pot_chips - pot_chips / 2;
    let mut setup = HandSetup::new(start, bb as i64, bb as i64 / 2, bb as i64);
    setup.ante_type = AnteType::BigBlindAnteFirst;
    let model = theta_preflop::nash::EquityModel::Fgs { payouts: icm.payouts.clone(), bounty: None, depth, depth_3way: 1, next_level: None };
    let valuation = theta_preflop::nash::Valuation::new(model, &setup)?;
    let c = theta_preflop::realize::value_curve(&setup, &valuation, &behind, [oop, ip], pot_chips, theta_preflop::realize::CURVE_POINTS)?
        .ok_or("no value curve")?;
    Ok(theta_postflop::realize::FlopCurve { behind: c.behind, stacks: c.stacks, values: c.values })
}

/// `theta_api::realize_solve_flop` with the payoffs of `curve`.
#[allow(dead_code)]
pub fn solve_curve(r: &FlopRequest, curve: &theta_postflop::realize::FlopCurve) -> Result<FlopEvs, String> {
    let b = &r.bets;
    let bets = theta_postflop::realize::FlopBets {
        flop: b.flop.clone(),
        turn: b.turn.clone(),
        river: b.river.clone(),
        raise: b.raise.clone(),
        donk: b.donk.clone(),
        allin: b.allin,
        cap: b.cap,
    };
    let e = theta_postflop::realize::solve_flop_evs_curve(&r.board, r.pot, r.eff_stack, &bets, [&r.ranges[0], &r.ranges[1]], r.target_pct, r.max_iterations, curve)?;
    Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, iterations: e.iterations })
}
