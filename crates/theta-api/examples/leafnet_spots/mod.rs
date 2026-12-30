//! Old generator, its lines are refused by the trainers; use `theta datagen` (datagen/README.md, "To remove").
//!
//! The spot sampler shared by `leafnet_data` (training data) and `leafnet_icm_eval` (accuracy
//! against exact ICM solves): random preflop ranges, tournaments around a 2-way pot, and the
//! ICM flop solver.

use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::{FlopEvs, FlopRequest};
use theta_runtime::gains::Rule;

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
    /// Where the flop was drawn in the 44 classes' total weight, 0 to 1 ([`Labels::flops`]).
    pub flop_at: f64,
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
    let flop_at = rng.next();
    let flop = flop_from(flop_at * total_weight);
    let tour = icm_mode.then(|| tournament(&mut rng, spr * pot));
    Drawn { oop, ip, spr, flop, flop_at, tour }
}

/// The flop class at `x` of the 44 classes' cumulative weight.
#[allow(dead_code)]
fn flop_from(mut x: f64) -> &'static str {
    use theta_preflop::realize::FLOPS44;
    for (f, w) in FLOPS44 {
        if x < w as f64 {
            return f;
        }
        x -= w as f64;
    }
    FLOPS44[0].0
}

/// How a spot is labelled (results/leafnet_teacher_2026-12-21), read from the environment. LEAFNET_FLOPS=K (1): the
/// label averages K flops, drawn systematically from the spot's own flop on (points 1/K of the classes' total weight
/// apart, so each flop still comes up by its weight); LEAFNET_FLOPS_SKIP=J leaves the first J out (their labels exist
/// already). LEAFNET_LABEL=NAME marks the lines, e.g. `teacher` for a tight LEAFNET_TARGET / LEAFNET_MAXIT.
#[allow(dead_code)]
pub struct Labels {
    pub count: usize,
    pub skip: usize,
    pub name: Option<String>,
}

#[allow(dead_code)]
impl Labels {
    pub fn from_env() -> Labels {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let whole = |k: &str, d: usize| env(k).map_or(d, |v| v.parse().unwrap_or_else(|_| panic!("{k}: a whole number, not {v}")));
        let l = Labels { count: whole("LEAFNET_FLOPS", 1), skip: whole("LEAFNET_FLOPS_SKIP", 0), name: env("LEAFNET_LABEL") };
        assert!(l.count >= 1 && l.skip < l.count, "LEAFNET_FLOPS must be at least 1 and more than LEAFNET_FLOPS_SKIP");
        l
    }

    /// Whether the lines differ from `leafnet_data`'s usual ones.
    pub fn active(&self) -> bool {
        self.count > 1 || self.name.is_some()
    }

    /// The flops to solve for a spot whose own flop was drawn at `at`; a class drawn twice counts twice.
    pub fn flops(&self, at: f64) -> Vec<(String, f64)> {
        let total: f64 = theta_preflop::realize::FLOPS44.iter().map(|f| f.1 as f64).sum();
        let mut out: Vec<(String, f64)> = Vec::new();
        for i in self.skip..self.count {
            // i = 0 exactly the spot's own draw.
            let p = if i == 0 { at } else { (at + i as f64 / self.count as f64).fract() };
            let f = flop_from(p * total);
            match out.iter_mut().find(|x| x.0 == f) {
                Some(x) => x.1 += 1.0,
                None => out.push((f.to_string(), 1.0)),
            }
        }
        out
    }

    /// Adds the label mode to a line: its name and flops, CPU time, and each flop's own values (`parts`), from which any
    /// smaller set of flops and the spread between flops can be read.
    pub fn annotate(&self, line: &mut serde_json::Value, solves: &[theta_preflop::realize::FlopSolve], flops: &[(String, f64)], pot: f64, cpu: f64) {
        let parts: Vec<serde_json::Value> = solves
            .iter()
            .zip(flops)
            .map(|(s, (_, times))| {
                let delta: Vec<Vec<f64>> = (0..2)
                    .map(|p| (0..NUM_CLASSES).map(|c| if s.weight[p][c] > 0.0 { (s.post[p][c] - s.down[p][c]) / s.weight[p][c] / pot } else { 0.0 }).collect())
                    .collect();
                serde_json::json!({"flop": s.flop, "times": times, "delta": delta, "weight": s.weight,
                    "exploitability_pct": s.exploitability / pot * 100.0, "iterations": s.iterations})
            })
            .collect();
        line["label"] = serde_json::json!({"name": self.name, "flops": self.count, "skip": self.skip,
            "cpu_seconds": cpu, "parts": parts});
    }
}

/// The weight of each class on a label's flops, averaged over them.
#[allow(dead_code)]
pub fn mean_weight(solves: &[theta_preflop::realize::FlopSolve], flops: &[(String, f64)]) -> [Vec<f64>; 2] {
    let total: f64 = flops.iter().map(|f| f.1).sum();
    std::array::from_fn(|p| (0..NUM_CLASSES).map(|c| solves.iter().zip(flops).map(|(s, f)| f.1 * s.weight[p][c]).sum::<f64>() / total).collect())
}


/// Spot numbers of the accuracy test sets: `leafnet_icm_eval` draws its ICM test spots from 9,000,000 (the shipped
/// nets were judged on 9,000,000-9,000,032; results/leafnet_teacher_2026-12-21's truth is 9,000,000-9,000,023). A spot
/// is a function of its number in every mode (chips, ICM and FGS draw the same ranges, stack-to-pot ratio, flop and
/// table), so no training line may carry one of these numbers: `leafnet_data` refuses them and `leafnet_train`
/// (its own copy of this range) stops on them.
#[allow(dead_code)]
pub const TEST_SPOTS: std::ops::Range<usize> = 9_000_000..9_100_000;

/// Refuses a label that is not all numbers: serde_json writes NaN and infinities as `null`, which a reader takes for
/// a value (the trainer read 0, the check-down). Checks the per-class values and weights and the exploitability.
#[allow(dead_code)]
pub fn finite_label(delta: &[Vec<f64>], weight: &[Vec<f64>], exploitability_pct: f64) -> Result<(), String> {
    if !exploitability_pct.is_finite() {
        return Err(format!("exploitability {exploitability_pct}"));
    }
    for (what, v) in [("delta", delta), ("weight", weight)] {
        if let Some((p, c)) = v.iter().enumerate().find_map(|(p, r)| r.iter().position(|x| !x.is_finite()).map(|c| (p, c))) {
            return Err(format!("{what} of player {p}, class {c}: {}", v[p][c]));
        }
    }
    Ok(())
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

    /// [`Tally::skip`] for a run fed by the spot ledger: the failure goes to the ledger too (which hands the number out
    /// again only after `retry`).
    #[must_use]
    pub fn fail(&mut self, feed: Option<&mut theta_ledger::Feed>, n: usize, why: &str) -> bool {
        if let Some(f) = feed {
            f.failed(n as u64, why);
        }
        self.skip(n, why)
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

/// What decides a label's value besides its spot; every data and truth line carries it as `label_version`:
/// - `rounding`: the 16-bit rounding of the store that solved it. 2-way solves pass
///   `theta_postflop::tree::rounding_name()`, 3-way solves `theta_postflop::multiway::tree::rounding_name()` (their
///   store ignores the 2-way setting), so it is the caller's to say;
/// - `target_pct`, `max_iterations`: the stop rule; `accuracy_of`: what the target is held against, left out for the mean (every line until
///   2026-12-28 of a solve for chips);
/// - `tree`: the bet menu (`theta_preflop::realize::Bets::name` of `settings.bets`, which must be the menu solved: a
///   3-way caller fills it in). 2-way lines without it used `realize::FIRST_LABEL_TREE`;
/// - `engine_commit`: what THETA_ENGINE_COMMIT named when the program was built (a stale binary then cannot claim the
///   checkout's commit); null when the build did not say.
#[allow(dead_code)]
pub fn label_version(rounding: &str, settings: &theta_preflop::realize::Settings) -> serde_json::Value {
    let v = serde_json::json!({"rounding": rounding, "target_pct": settings.target_pct, "max_iterations": settings.max_iterations,
        "tree": settings.bets.name(), "engine_commit": option_env!("THETA_ENGINE_COMMIT").filter(|c| !c.is_empty())});
    with_rule(v, settings)
}

/// The settings an accuracy-test truth line was solved at (flops, stop target, iteration cap, SPR range, bet sizes,
/// rounding): a truth file is reused across runs, and a line solved at other settings is another answer.
#[allow(dead_code)]
pub fn truth_settings(n_flops: usize, spr_max: f64, settings: &theta_preflop::realize::Settings) -> serde_json::Value {
    let v = serde_json::json!({"flops": n_flops, "spr_max": spr_max, "target_pct": settings.target_pct, "max_iterations": settings.max_iterations,
        "tree": settings.bets.name(), "rounding": theta_postflop::tree::rounding_name()});
    with_rule(v, settings)
}

#[allow(dead_code)]
fn with_rule(mut v: serde_json::Value, settings: &theta_preflop::realize::Settings) -> serde_json::Value {
    if settings.accuracy_of != Rule::BEFORE {
        v[Rule::KEY] = serde_json::json!(settings.accuracy_of);
    }
    v
}

/// Whether a truth line may be reused for spot `spr` at `want` ([`truth_settings`]): its recorded settings must equal
/// them. A line from before they were recorded is checked on what it carries (its SPR, which follows the SPR range, and
/// its `label_version`); its flop count is unknown, so it is refused unless `legacy_ok` (LEAFNET_LEGACY_TRUTH=1).
#[allow(dead_code)]
pub fn truth_reusable(line: &serde_json::Value, spr: f64, want: &serde_json::Value, legacy_ok: bool) -> Result<(), String> {
    let n = &line["n"];
    if let Some(have) = line.get("truth_settings") {
        return if have == want { Ok(()) } else { Err(format!("truth line {n} was solved at {have}, this run is {want}")) };
    }
    let line_spr = line["spr"].as_f64().unwrap_or(f64::NAN);
    if (line_spr - spr).abs() > 1e-9 * spr.abs().max(1.0) {
        return Err(format!("truth line {n} has SPR {line_spr}, this run draws {spr} (another LEAFNET_SPR_MAX)"));
    }
    let lv = &line["label_version"];
    if lv.get(Rule::KEY) != want.get(Rule::KEY) {
        return Err(format!("truth line {n} was solved by {}, this run by {}", lv[Rule::KEY], want[Rule::KEY]));
    }
    for k in ["target_pct", "max_iterations", "tree", "rounding"] {
        if let Some(v) = lv.get(k) {
            if v != &want[k] {
                return Err(format!("truth line {n} was solved at {k} {v}, this run is {}", want[k]));
            }
        }
    }
    if legacy_ok {
        Ok(())
    } else {
        Err(format!("truth line {n} does not record its settings (flop count unknown): set LEAFNET_LEGACY_TRUTH=1 to reuse it, or start a new truth file"))
    }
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


/// LEAFNET_ICM=1: a tournament around the 2-way pot (`FlopIcm`: stacks behind, the other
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
        min_bet: r.min_bet,
    };
    let s = theta_postflop::realize::solve_flop_evs_on(device, &r.board, r.pot, r.eff_stack, &bets, [&r.ranges[0], &r.ranges[1]], r.target, r.max_iterations, payoff)?;
    let e = s.evs;
    Ok((FlopEvs { hands: e.hands, exploitability: e.exploitability, largest_gain: e.largest, iterations: e.iterations }, s.gpu_refused))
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

/// The opt-in speed-ups of `leafnet_data` (results/leafnet_fast_2026-12-21), read from the environment:
/// LEAFNET_WARM (`strategy` or `regrets`: seed each solve from the last solve on the same flop,
/// `theta_postflop::warm::transfer_from_neighbour`; LEAFNET_WARM_EQ the iterations the seed's strategy stands for,
/// default 2; LEAFNET_WARM_WEIGHT the regret method's weight, default 0.3), LEAFNET_CHECK_EVERY (iterations between
/// exploitability checks, default 20), LEAFNET_SUBS (turn cards read per flop line as extra samples, chip spots only;
/// LEAFNET_SUB_MIN_REACH, default 0.05, the share of both flop ranges a line needs). None of them changes the stop
/// rule (the target or LEAFNET_MAXIT iterations after the seed).
#[allow(dead_code)]
pub struct Gen {
    pub warm: Option<theta_postflop::warm::WarmOptions>,
    pub check_every: u32,
    pub subs: usize,
    pub sub_min_reach: f64,
    /// The last solved game and its board (the next seed when the board is the same).
    pub seed: std::sync::Mutex<Option<(String, theta_postflop::Game)>>,
    pub last: std::sync::Mutex<GenOut>,
}

/// What the last [`Gen::solve`] did besides its answer.
#[allow(dead_code)]
#[derive(Default)]
pub struct GenOut {
    pub warm_iterations: u32,
    pub warm_seconds: f64,
    pub warmed: bool,
    pub samples: Vec<theta_postflop::realize::SubSample>,
    /// Every exploitability check: (iterations since the seed, exploitability in chips).
    pub curve: Vec<(u32, f64)>,
}

#[allow(dead_code)]
impl Gen {
    pub fn from_env() -> Gen {
        use theta_postflop::warm::{Method, WarmOptions};
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let envf = |k: &str, d: f64| env(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let warm = env("LEAFNET_WARM").map(|m| {
            let method = match m.as_str() {
                "regrets" => Method::Regrets,
                "as-regrets" => Method::StrategyAsRegrets,
                _ => Method::Strategy,
            };
            WarmOptions {
                method,
                weight: envf("LEAFNET_WARM_WEIGHT", theta_postflop::warm::DEFAULT_WEIGHT),
                equivalent: envf("LEAFNET_WARM_EQ", theta_postflop::warm::DEFAULT_EQUIVALENT as f64) as u32,
                ..Default::default()
            }
        });
        Gen {
            warm,
            check_every: envf("LEAFNET_CHECK_EVERY", 0.0) as u32,
            subs: envf("LEAFNET_SUBS", 0.0) as usize,
            sub_min_reach: envf("LEAFNET_SUB_MIN_REACH", 0.05),
            seed: std::sync::Mutex::new(None),
            last: std::sync::Mutex::new(GenOut::default()),
        }
    }

    /// Whether any speed-up is on (else `leafnet_data` runs exactly as before).
    pub fn active(&self) -> bool {
        self.warm.is_some() || self.check_every != 0 || self.subs > 0
    }

    /// `leafnet_data`'s spot numbers with a speed-up on: worker `worker` of `workers`, `count` each from `offset`,
    /// those already in `out_path` left out (resuming goes by number); with a warm start, in blocks of `block` spots,
    /// each block by flop and then stack-to-pot ratio (`draw(n)`), so every solve is seeded by the last on its flop.
    #[allow(clippy::too_many_arguments)]
    pub fn order(
        &self,
        out_path: &str,
        offset: usize,
        worker: usize,
        workers: usize,
        count: usize,
        block: usize,
        draw: impl Fn(usize) -> (&'static str, f64),
    ) -> Vec<usize> {
        let have = numbers_in(out_path);
        let todo: Vec<usize> = (offset + worker..offset + count * workers.max(1)).step_by(workers.max(1)).filter(|n| !have.contains(n)).collect();
        if self.warm.is_none() {
            return todo;
        }
        let mut v = Vec::with_capacity(todo.len());
        for chunk in todo.chunks(block.max(1)) {
            let mut c: Vec<(usize, &str, f64)> = chunk.iter().map(|&n| { let (flop, spr) = draw(n); (n, flop, spr) }).collect();
            c.sort_by(|a, b| a.1.cmp(b.1).then(a.2.total_cmp(&b.2)));
            v.extend(c.into_iter().map(|x| x.0));
        }
        v
    }

    /// Adds what the last solve did to `leafnet_data`'s line (`iterations`, `cpu_seconds` since `cpu0`,
    /// `check_every`, `warm`, `subs`) and writes its subgame lines within the target to `sub_file`.
    #[allow(clippy::too_many_arguments)]
    pub fn annotate(
        &self,
        line: &mut serde_json::Value,
        n: u64,
        flop: &str,
        settings: &theta_preflop::realize::Settings,
        iterations: u32,
        cpu0: f64,
        sub_file: Option<&mut std::fs::File>,
        sub_path: &str,
    ) {
        use std::io::Write;
        let last = std::mem::take(&mut *self.last.lock().unwrap());
        line["iterations"] = serde_json::json!(iterations);
        line["cpu_seconds"] = serde_json::json!(theta_runtime::os::process_cpu_seconds() - cpu0);
        line["check_every"] = serde_json::json!(if self.check_every == 0 { theta_postflop::realize::CHECK_EVERY } else { self.check_every });
        if self.warm.is_some() {
            line["warm"] = serde_json::json!({"seeded": last.warmed, "iterations": last.warm_iterations, "seconds": last.warm_seconds});
        }
        if let Some(f) = sub_file {
            let (mut kept, mut dropped) = (0, 0);
            for s in &last.samples {
                match sub_line(s, n, flop, settings) {
                    Some(l) if l["within_bar"].as_bool() == Some(true) => {
                        writeln!(f, "{l}").expect("write a subgame line");
                        kept += 1;
                    }
                    _ => dropped += 1,
                }
            }
            f.flush().ok();
            line["subs"] = serde_json::json!({"kept": kept, "dropped": dropped, "file": sub_path});
        }
    }

    /// Forget the seed (a new block of spots, or a cold reference solve).
    pub fn reset(&self) {
        *self.seed.lock().unwrap() = None;
    }

    /// Solves `r` (chips, ICM or a value curve) with the speed-ups; `n` seeds the subgame card draw.
    pub fn solve(
        &self,
        r: &FlopRequest,
        n: u64,
        icm: Option<&theta_postflop::realize::FlopIcm>,
        curve: Option<&theta_postflop::realize::FlopCurve>,
    ) -> Result<FlopEvs, String> {
        let b = &r.bets;
        let bets = theta_postflop::realize::FlopBets {
            flop: b.flop.clone(),
            turn: b.turn.clone(),
            river: b.river.clone(),
            raise: b.raise.clone(),
            donk: b.donk.clone(),
            allin: b.allin,
            cap: b.cap,
            min_bet: r.min_bet,
        };
        let mut g = theta_postflop::realize::GenSolve { check_every: self.check_every, keep: self.warm.is_some(), ..Default::default() };
        if let Some(w) = self.warm {
            let prev = self.seed.lock().unwrap().take();
            if let Some((_, game)) = prev.filter(|(board, _)| *board == r.board) {
                g.seed = Some(game);
                g.warm = Some(w);
            }
        }
        let warmed = g.seed.is_some();
        if self.subs > 0 && icm.is_none() && curve.is_none() {
            g.subs = Some(theta_postflop::realize::SubOptions { cards: self.subs, min_reach: self.sub_min_reach, seed: n });
        }
        let e = theta_postflop::realize::solve_flop_evs_gen(&r.board, r.pot, r.eff_stack, &bets, [&r.ranges[0], &r.ranges[1]], r.target, r.max_iterations, icm, curve, &mut g)?;
        if let Some(game) = g.game.take() {
            *self.seed.lock().unwrap() = Some((r.board.clone(), game));
        }
        *self.last.lock().unwrap() = GenOut { warm_iterations: g.warm_iterations, warm_seconds: g.warm_seconds, warmed, samples: std::mem::take(&mut g.samples), curve: std::mem::take(&mut g.curve) };
        Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, largest_gain: e.largest, iterations: e.iterations })
    }
}

/// The 169-class line of a turn subgame (`source: sub`) for the leaf-net trainer, in the parent line's form
/// (its `label_version` is the parent solve's):
/// class weights at the node (each class's mean reach over its combos left on the board: the flop range weight
/// times the flop line's probabilities), the node's stack-to-pot ratio, per player the class's postflop minus
/// check-down value as a share of the node's pot and its weight. None when a player has no reach.
#[allow(dead_code)]
pub fn sub_line(
    s: &theta_postflop::realize::SubSample,
    parent: u64,
    flop: &str,
    settings: &theta_preflop::realize::Settings,
) -> Option<serde_json::Value> {
    let t = theta_preflop::hands::combos();
    let mut class_of = vec![0usize; 1326];
    for c in 0..1326 {
        class_of[theta_preflop::cards::combo_index(t.high[c], t.low[c])] = t.class[c] as usize;
    }
    let mut ranges = [vec![0.0; NUM_CLASSES], vec![0.0; NUM_CLASSES]];
    let mut weight = [vec![0.0; NUM_CLASSES], vec![0.0; NUM_CLASSES]];
    let mut delta = [vec![0.0; NUM_CLASSES], vec![0.0; NUM_CLASSES]];
    let mut down = [vec![0.0; NUM_CLASSES], vec![0.0; NUM_CLASSES]];
    for p in 0..2 {
        let mut count = vec![0.0; NUM_CLASSES];
        for &(c, reach, post, dn) in &s.hands[p] {
            if !post.is_finite() || !dn.is_finite() {
                continue;
            }
            let k = class_of[c];
            count[k] += 1.0;
            ranges[p][k] += reach;
            weight[p][k] += reach;
            delta[p][k] += reach * (post - dn) / s.pot;
            down[p][k] += reach * dn / s.pot;
        }
        if weight[p].iter().sum::<f64>() <= 0.0 {
            return None;
        }
        for k in 0..NUM_CLASSES {
            if weight[p][k] > 0.0 {
                delta[p][k] /= weight[p][k];
                down[p][k] /= weight[p][k];
            }
            if count[k] > 0.0 {
                ranges[p][k] /= count[k];
            }
        }
    }
    let (expl_pct, largest_pct) = (s.exploitability / s.pot * 100.0, s.largest_gain / s.pot * 100.0);
    let held = if settings.accuracy_of == Rule::Worst { largest_pct } else { expl_pct };
    Some(serde_json::json!({
        "n": parent, "source": "sub", "parent": parent, "path": s.path, "board": s.board, "flop": flop,
        "spr": s.behind / s.pot, "pot": s.pot, "oop": ranges[0], "ip": ranges[1],
        "delta": delta, "weight": weight, "checkdown": down, "exploitability_pct": expl_pct, "largest_gain_pct": largest_pct,
        "within_bar": held <= settings.target_pct,
        "label_version": label_version(theta_postflop::tree::rounding_name(), settings),
    }))
}
