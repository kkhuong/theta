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


/// The spots a run failed to label. A drop is never quiet (2026-12-20: a pod dropped 29 of 48 spots, seen only in its
/// logs): each is written to OUT.skipped with its reason, and once more than LEAFNET_MAX_SKIPPED (0.02) of the spots
/// tried failed, the run stops (from the third failure on, so one odd spot does not end a long run early) and ends
/// with exit code 3. The numbers stay open: resuming tries them again.
#[allow(dead_code)]
pub struct Tally {
    pub written: usize,
    pub skipped: usize,
    max_share: f64,
    path: std::path::PathBuf,
}

#[allow(dead_code)]
impl Tally {
    /// Exit code of a run that skipped too many spots.
    pub const EXIT: i32 = 3;

    pub fn new(out_path: &str, max_share: f64) -> Tally {
        Tally { written: 0, skipped: 0, max_share, path: format!("{out_path}.skipped").into() }
    }

    pub fn from_env(out_path: &str) -> Tally {
        let share = std::env::var("LEAFNET_MAX_SKIPPED").ok().filter(|v| !v.is_empty());
        Tally::new(out_path, share.map_or(0.02, |v| v.parse().unwrap_or_else(|_| panic!("LEAFNET_MAX_SKIPPED: a share, not {v}"))))
    }

    /// Counts and records a failed spot; true: stop the run.
    #[must_use]
    pub fn skip(&mut self, n: usize, why: &str) -> bool {
        use std::io::Write;
        self.skipped += 1;
        eprintln!("SKIPPED {n}: {why}");
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&self.path).expect("open the skipped-spots file");
        writeln!(f, "{}", serde_json::json!({"n": n, "error": why})).expect("write the skipped spot");
        self.skipped >= 3 && self.too_many()
    }

    pub fn too_many(&self) -> bool {
        self.skipped as f64 > self.max_share * (self.written + self.skipped) as f64
    }

    /// The run's last line; exits with [`Tally::EXIT`] when too many spots were skipped.
    pub fn finish(&self) {
        let tried = self.written + self.skipped;
        eprintln!("this run: {} spots written, {} of {tried} skipped with an error", self.written, self.skipped);
        if self.too_many() {
            eprintln!("ERROR: more than {} % of the spots failed ({}): find out why before using this data", 100.0 * self.max_share, self.path.display());
            std::process::exit(Tally::EXIT);
        }
    }
}

/// The spot numbers already in a data file.
#[allow(dead_code)]
pub fn numbers_in(path: &str) -> std::collections::HashSet<usize> {
    use std::io::BufRead;
    let Ok(f) = std::fs::File::open(path) else { return Default::default() };
    std::io::BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(&l).ok()?["n"].as_u64())
        .map(|n| n as usize)
        .collect()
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
    solve_on(r, theta_postflop::realize::FlopDevice::Cpu, theta_postflop::realize::FlopPayoff::Icm(icm))
}

/// [`solve_on_device`] without the device that solved it.
#[allow(dead_code)]
pub fn solve_on(r: &FlopRequest, device: theta_postflop::realize::FlopDevice, payoff: theta_postflop::realize::FlopPayoff) -> Result<FlopEvs, String> {
    solve_on_device(r, device, payoff).map(|(e, _)| e)
}

/// The flop of `r` solved on `device` (LEAFNET_DEVICE: the CPU's 16-bit kernel or the GPU's f32 one, the same tree,
/// target and payoffs) with `payoff`, and why the GPU refused it when the CPU solved it instead.
#[allow(dead_code)]
pub fn solve_on_device(
    r: &FlopRequest,
    device: theta_postflop::realize::FlopDevice,
    payoff: theta_postflop::realize::FlopPayoff,
) -> Result<(FlopEvs, Option<String>), String> {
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
    let s = theta_postflop::realize::solve_flop_evs_on(device, &r.board, r.pot, r.eff_stack, &bets, [&r.ranges[0], &r.ranges[1]], r.target_pct, r.max_iterations, payoff)?;
    let e = s.evs;
    Ok((FlopEvs { hands: e.hands, exploitability: e.exploitability, iterations: e.iterations }, s.gpu_refused))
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
    solve_on(r, theta_postflop::realize::FlopDevice::Cpu, theta_postflop::realize::FlopPayoff::Curve(curve))
}
