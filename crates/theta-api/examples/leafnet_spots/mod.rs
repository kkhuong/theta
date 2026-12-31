//! What `leafnet_icm_eval` (accuracy against exact ICM solves) needs of the data generator removed on 2026-12-31:
//! random preflop ranges, tournaments around a 2-way pot, the ICM flop solver, and the settings its exact solves are
//! kept with. New data: `theta datagen` (datagen/README.md).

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

/// The spots a run failed to label. A drop is never quiet (2026-12-20: a pod dropped 29 of 48 spots, seen only in its
/// logs): each is written to OUT.skipped with its reason, and once more than LEAFNET_MAX_SKIPPED (0.02) of the spots
/// tried failed, the run stops (from the third failure on, so one odd spot does not end a long run early) and ends
/// with exit code 3. The numbers stay open: resuming tries them again.
pub struct Tally {
    pub written: usize,
    pub skipped: usize,
    max_share: f64,
    path: std::path::PathBuf,
}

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

/// What decides a label's value besides its spot; every truth line carries it as `label_version`:
/// - `rounding`: the 16-bit rounding of the store that solved it. 2-way solves pass
///   `theta_postflop::tree::rounding_name()`, 3-way solves `theta_postflop::multiway::tree::rounding_name()` (their
///   store ignores the 2-way setting), so it is the caller's to say;
/// - `target_pct`, `max_iterations`: the stop rule; `accuracy_of`: what the target is held against, left out for the mean (every line until
///   2026-12-28 of a solve for chips);
/// - `tree`: the bet menu (`theta_preflop::realize::Bets::name` of `settings.bets`, which must be the menu solved: a
///   3-way caller fills it in). 2-way lines without it used `realize::FIRST_LABEL_TREE`;
/// - `engine_commit`: what THETA_ENGINE_COMMIT named when the program was built (a stale binary then cannot claim the
///   checkout's commit); null when the build did not say.
pub fn label_version(rounding: &str, settings: &theta_preflop::realize::Settings) -> serde_json::Value {
    let v = serde_json::json!({"rounding": rounding, "target_pct": settings.target_pct, "max_iterations": settings.max_iterations,
        "tree": settings.bets.name(), "engine_commit": option_env!("THETA_ENGINE_COMMIT").filter(|c| !c.is_empty())});
    with_rule(v, settings)
}

/// The settings an accuracy-test truth line was solved at (flops, stop target, iteration cap, SPR range, bet sizes,
/// rounding): a truth file is reused across runs, and a line solved at other settings is another answer.
pub fn truth_settings(n_flops: usize, spr_max: f64, settings: &theta_preflop::realize::Settings) -> serde_json::Value {
    let v = serde_json::json!({"flops": n_flops, "spr_max": spr_max, "target_pct": settings.target_pct, "max_iterations": settings.max_iterations,
        "tree": settings.bets.name(), "rounding": theta_postflop::tree::rounding_name()});
    with_rule(v, settings)
}

fn with_rule(mut v: serde_json::Value, settings: &theta_preflop::realize::Settings) -> serde_json::Value {
    if settings.accuracy_of != Rule::BEFORE {
        v[Rule::KEY] = serde_json::json!(settings.accuracy_of);
    }
    v
}

/// Whether a truth line may be reused for spot `spr` at `want` ([`truth_settings`]): its recorded settings must equal
/// them. A line from before they were recorded is checked on what it carries (its SPR, which follows the SPR range, and
/// its `label_version`); its flop count is unknown, so it is refused unless `legacy_ok` (LEAFNET_LEGACY_TRUTH=1).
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

/// A tournament around the 2-way pot (`FlopIcm`: stacks behind, the other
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

/// The flop of `r` solved under the tournament `icm`.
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
        min_bet: r.min_bet,
    };
    let e = theta_postflop::realize::solve_flop_evs_icm(&r.board, r.pot, r.eff_stack, &bets, [&r.ranges[0], &r.ranges[1]], r.target, r.max_iterations, icm)?;
    Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, largest_gain: e.largest, iterations: e.iterations })
}
