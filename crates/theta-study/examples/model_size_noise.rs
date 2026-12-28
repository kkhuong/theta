//! Where a player model says how often a player bets but not how big, the fit scales up the sizes the solve happened to give
//! his hands (theta-study `models::postflop::fit`). How much of that is solver noise? Each spot is solved twice, by two
//! algorithms that share nothing but the game: DCFR to a usual accuracy (as a report in f32) and DCFR+ further (compact_avg's).
//! Both are fitted to the same target. Printed for every size at every decision with a choice of sizes: how often the range
//! takes it in each solve, and its share of the bets in each fit. Then the hero's EV (% of the pot) against each fit, as built and
//! with two repairs that are not built in: `one size` puts every bet of a decision with a thin size on the size bet most in the
//! solve; `range's mix` gives hands that bet under 1 % of the time the sizes the whole range bets.
//!
//!   cargo run --release -p theta-study --example model_size_noise -- CASES.json OUT.tsv [ID ...]
//!     (results/report_model_fit_2026-12-24: cases.json, chip EV cases with one size a street; LOOSE=0.3 TIGHT=0.1 % of the pot,
//!     TOLD=0.6, THIN=0.01)
//!     FIT=ev: by smallest EV loss (results/model_fit_ev_2026-12-28); else scaled: the default for bets, and what the first results have.
//!     FOLD=0.7: how often the player folds to a bet or raise is told instead (no sizes; the EVs against the fits only). FIT=ev there: `fit_folds`, the default
//!     for folds.
//!   OUT.tsv: id, path, board cards, reach, size (% of the pot), solved share DCFR, DCFR+, fitted share of the bets DCFR, DCFR+

use serde_json::Value;
use std::io::Write;
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::model_lock::ModelNode;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;
use theta_study::models::postflop::{fit, fit_ev, fit_folds, Decision};

fn env(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(default)
}

fn game(c: &Value, plus: bool) -> Game {
    let s = &c["spot"];
    let mut cfg = TreeConfig {
        board: parse_board(c["flop"].as_str().unwrap()).unwrap(),
        pot: s["pot"].as_f64().unwrap(),
        eff_stack: s["stack"].as_f64().unwrap(),
        cap: s["cap"].as_u64().unwrap() as u32 as _,
        ..Default::default()
    };
    cfg.sizes.iter_mut().flatten().for_each(|x| {
        *x = StreetSizes {
            bet: vec![75.0],
            raise: vec![],
            reraise: vec![],
            donk: None,
            allin: true,
        }
    });
    let r = |k: &str| Range::parse(s[k].as_str().unwrap()).unwrap();
    let mut g = Game::with_options(
        cfg,
        [&r("oop_range"), &r("ip_range")],
        BuildOptions {
            compressed: false,
            isomorphic: true,
        },
    )
    .unwrap();
    if plus {
        g.set_kernel_options(KernelOptions {
            variant: CfrVariant::DcfrPlus,
            prune: None,
            last_iterate: false,
        });
    }
    g
}

/// Solves to `pct` % of the pot; what it reached.
fn solve(g: &mut Game, pct: f64, most: usize) -> f64 {
    let pot = g.cfg.pot;
    for i in 1..=most {
        g.iterate();
        if i % 10 == 0 && g.exploitability_fast().0 / pot * 100.0 <= pct {
            break;
        }
    }
    g.exploitability_fast().0 / pot * 100.0
}

#[derive(Clone, Copy, PartialEq)]
enum Repair {
    None,
    OneSize(f64),
    RangeMix,
}

/// A size at a decision: % of the pot, how often the range takes it in the solve, its share of the fitted bets.
type Size = (f64, f64, f64);

/// A decision: path, board cards, the player's reach, its sizes.
type Seen = (String, usize, f64, Vec<Size>);

/// The fit of a decision nobody has bet at on this street (as `kind_of`) to `told`, and its sizes where there is a choice.
fn fitted(
    n: &ModelNode,
    avg: &[f32],
    reach: &[f32],
    told: f64,
    repair: Repair,
    band: Option<f64>,
) -> Option<(Vec<f32>, Vec<Size>)> {
    let folds = env("FOLD", -1.0);
    if folds >= 0.0 {
        let groups: Vec<u8> = n.tokens.iter().map(|t| match t.as_str() { "f" => 2, "c" => 1, _ => 0 }).collect();
        if !groups.contains(&2) {
            return None;
        }
        let rows = match band {
            Some(band) => fit_folds(&Decision { avg, reach, groups: &groups, worth: &(n.worth)(), band, kept: &[] }, None, folds, None),
            None => fit(avg, reach, reach.len(), &groups, None, Some(folds), None, &[]),
        };
        return Some((rows, vec![]));
    }
    if n.line
        .iter()
        .any(|x| x.2 == n.board_len && x.1.starts_with('b'))
    {
        return None;
    }
    let nh = reach.len();
    let groups: Vec<u8> = n
        .tokens
        .iter()
        .map(|t| {
            if t == "f" {
                2
            } else if t == "c" {
                1
            } else {
                0
            }
        })
        .collect();
    let bets: Vec<usize> = (0..groups.len()).filter(|&i| groups[i] == 0).collect();
    let total: f64 = reach.iter().map(|&x| x as f64).sum();
    let share = |rows: &[f32], i: usize| {
        (0..nh)
            .map(|h| reach[h] as f64 * rows[i * nh + h] as f64)
            .sum::<f64>()
            / total.max(1e-12)
    };
    let solved: Vec<f64> = bets.iter().map(|&i| share(avg, i)).collect();
    let now: f64 = solved.iter().sum();
    // `band`: by EV loss, closer EVs being one to the solve.
    let worth = band.map(|_| (n.worth)());
    let fit = |size: Option<usize>| match (&worth, band) {
        (Some(worth), Some(band)) => fit_ev(&Decision { avg, reach, groups: &groups, worth, band, kept: &[] }, Some(told), None, size),
        _ => fit(avg, reach, nh, &groups, Some(told), None, size, &[]),
    };
    let mut rows = fit(None);
    if bets.len() < 2 || total <= 0.0 || told <= now {
        return Some((rows, vec![]));
    }
    match repair {
        Repair::None => {}
        Repair::OneSize(thin) => {
            if solved.iter().any(|&x| x < thin) {
                let most = (0..bets.len())
                    .max_by(|&a, &b| solved[a].total_cmp(&solved[b]).then(b.cmp(&a)))
                    .unwrap();
                rows = fit(Some(bets[most]));
            }
        }
        Repair::RangeMix => {
            for h in 0..nh {
                let own: f64 = bets.iter().map(|&i| avg[i * nh + h] as f64).sum();
                if own < 0.01 {
                    let all: f32 = bets.iter().map(|&i| rows[i * nh + h]).sum();
                    for (k, &i) in bets.iter().enumerate() {
                        rows[i * nh + h] = all
                            * if now > 0.0 {
                                solved[k] / now
                            } else {
                                (k == 0) as u8 as f64
                            } as f32;
                    }
                }
            }
        }
    }
    let base = n.pot + n.invested[0] + n.invested[1];
    let all: f64 = bets.iter().map(|&i| share(&rows, i)).sum();
    let sizes = bets
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            (
                (n.tokens[i][1..].parse::<f64>().unwrap() - n.invested[n.player]) / base * 100.0,
                solved[k],
                share(&rows, i) / all,
            )
        })
        .collect();
    Some((rows, sizes))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(&args[0]).unwrap()).unwrap();
    let mut out = std::io::BufWriter::new(
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&args[1])
            .unwrap(),
    );
    let (loose, tight, told, thin) = (
        env("LOOSE", 0.3),
        env("TIGHT", 0.1),
        env("TOLD", 0.6),
        env("THIN", 0.01),
    );
    for c in cases
        .iter()
        .filter(|c| args[2..].iter().any(|a| c["id"] == a.as_str()))
    {
        let id = c["id"].as_str().unwrap();
        let p = usize::from(c["player"] != "oop");
        let mut seen: Vec<Vec<Seen>> = vec![];
        let mut evs = vec![];
        for (pct, plus) in [(loose, false), (tight, true)] {
            let mut g = game(c, plus);
            solve(&mut g, pct, 3000);
            let mut file = vec![];
            theta_postflop::save::save(
                &g,
                "{}",
                std::io::Cursor::new(&mut file),
                Default::default(),
            )
            .unwrap();
            let by_ev = std::env::var("FIT").is_ok_and(|x| x == "ev");
            let band = by_ev.then(|| g.gains(theta_runtime::gains::Rule::Worst, true).gain.iter().fold(0.0f64, |m, &x| m.max(x)));
            let range: f64 = g.t.weights[p].iter().map(|&x| x as f64).sum();
            let look = |n: &ModelNode, avg: &[f32], reach: &[f32]| {
                let sizes = fitted(n, avg, reach, told, Repair::None, band)
                    .map(|x| x.1)
                    .unwrap_or_default();
                (
                    None,
                    (!sizes.is_empty()).then(|| {
                        (
                            n.path.to_string(),
                            n.board_len,
                            reach.iter().map(|&x| x as f64).sum::<f64>() / range,
                            sizes,
                        )
                    }),
                )
            };
            seen.push(
                g.lock_player_with(p, &|_| false, &look)
                    .unwrap()
                    .notes
                    .into_iter()
                    .flatten()
                    .collect(),
            );
            drop(g);
            let repairs = if env("FOLD", -1.0) >= 0.0 { vec![Repair::None] } else { vec![Repair::None, Repair::OneSize(thin), Repair::RangeMix] };
            for repair in repairs {
                let mut m = game(c, plus);
                theta_postflop::save::install(&mut m, &mut std::io::Cursor::new(&file)).unwrap();
                m.lock_player_with(p, &|_| false, &|n, avg, reach| {
                    (fitted(n, avg, reach, told, repair, band).map(|x| x.0), ())
                })
                .unwrap();
                m.restart_cold_hero(1 - p).unwrap();
                let left = solve(&mut m, 0.15, 3000);
                evs.push(format!(
                    "{:.2} ({left:.2})",
                    m.ev_fast()[1 - p] / m.cfg.pot * 100.0
                ));
            }
        }
        let far: std::collections::HashMap<&str, _> =
            seen[1].iter().map(|s| (s.0.as_str(), &s.3)).collect();
        for (path, cards, reach, sizes) in &seen[0] {
            // A decision the other solve bets more often than told is not scaled up there.
            let Some(f) = far.get(path.as_str()) else {
                continue;
            };
            for (a, b) in sizes.iter().zip(f.iter()) {
                writeln!(
                    out,
                    "{id}\t{path}\t{cards}\t{reach:.5}\t{:.0}\t{:.7}\t{:.7}\t{:.5}\t{:.5}",
                    a.0, a.1, b.1, a.2, b.2
                )
                .unwrap();
            }
        }
        // DCFR as built, one size, range's mix; DCFR+ the same.
        println!("{id}\t{}", evs.join("\t"));
    }
}
