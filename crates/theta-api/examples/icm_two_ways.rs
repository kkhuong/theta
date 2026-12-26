//! ICM worked out as the difference from a prize the player almost has (`theta_payout::mtt_de::pot_worth`, the label solve's
//! way) against whole prizes subtracted afterwards (`theta_study::spots::icm::Payoffs`, a study solve's way): how far apart
//! what a pot is worth is, and what that does to a solve's EVs and gains.
//!   cargo run --profile fast-test -p theta-api --example icm_two_ways [SPOTS]

use serde_json::json;
use std::sync::Arc;
use theta_api::datagen::{mixes, pays};
use theta_postflop::kernel::CfrVariant;
use theta_postflop::realize::{solve_flop_full, EndPays, FlopBets, FlopDevice, FlopIcm, FlopPayoff, FullAsk};
use theta_study::spots::icm::{Payoffs, TableArgs};

/// The whole prizes of a table, as `postflop_solve` values it. `method`: tournament ICM's (large fields).
fn whole(t: &FlopIcm, pot: f64, method: &str) -> Result<EndPays, String> {
    let model = if t.others.len() > 8 {
        json!({"model": "mtt_icm", "payouts": t.payouts, "other_stacks": t.others, "method": method})
    } else {
        json!({"model": "icm", "payouts": t.payouts})
    };
    let table: TableArgs = serde_json::from_value(if t.others.len() > 8 { json!({"stacks": t.behind}) } else { json!({"stacks": t.behind, "other_stacks": t.others}) }).map_err(|e| e.to_string())?;
    let p = Payoffs::new(&model, &table, pot, t.behind[0].min(t.behind[1]), Some(0.01))?;
    let b = t.behind;
    let (won, lost) = (p.final_stacks([b[0] + pot, b[1]], false, false)?, p.final_stacks([b[0], b[1] + pot], false, false)?);
    let worth = [(lost[0], won[0]), (won[1], lost[1])].map(|(lose, win)| theta_payout::mtt_de::PotWorth { base: 0.0, lose, swing: win - lose });
    Ok(EndPays { behind: b, worth, value: Arc::new(move |t| p.outcome_values(t)) })
}

/// The larger relative error of the pot's worth, and the smaller worth as a share of the pool.
fn error(t: &FlopIcm, pot: f64, method: &str) -> Result<(f64, f64), String> {
    let (exact, w) = (t.worth(pot)?, whole(t, pot, method)?.worth);
    let pool: f64 = t.payouts.iter().sum();
    Ok(((0..2).map(|p| (w[p].swing / exact[p].swing - 1.0).abs()).fold(0.0, f64::max), exact.iter().map(|x| x.swing / pool).fold(f64::INFINITY, f64::min)))
}

/// Solves one spot both ways: (largest EV difference, largest gain difference), % of the pot, and the iterations.
fn solves(t: &FlopIcm, pot: f64, method: &str) -> Result<(f64, f64, [u32; 2], [f64; 2]), String> {
    let r = |s: &str| theta_postflop::range::Range::parse(s).map(|r| r.0.to_vec());
    let (a, b) = (r("22+,A2s+,K9s+,QTs+,JTs,T9s,98s,A9o+,KTo+")?, r("55+,A8s+,KTs+,QJs,ATo+,KQo")?);
    let bets = FlopBets { flop: vec![], turn: vec![66.0], river: vec![75.0], raise: vec![], donk: vec![], allin: true, cap: 2 };
    let ends = whole(t, pot, method)?;
    let ask = |payoff| FullAsk {
        device: FlopDevice::Cpu, board: "Ks7d2c9h", pot, eff_stack: t.behind[0].min(t.behind[1]), bets: &bets, ranges: [&a, &b], target_pct: 0.3, max_iterations: 400, check_every: 20, payoff,
        rake: None, bunching: None, variant: CfrVariant::of_averaging(2).expect("t^2"), merge_rivers: true,
    };
    let (x, y) = (solve_flop_full(&ask(FlopPayoff::Icm(t)))?, solve_flop_full(&ask(FlopPayoff::Ends(&ends)))?);
    let far = |f: fn(&theta_postflop::realize::FlopFull) -> &Vec<Vec<f64>>| f(&x).iter().flatten().zip(f(&y).iter().flatten()).filter(|(a, b)| a.is_finite() && b.is_finite()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) / pot * 100.0;
    let gains = (0..2).map(|p| (x.gains[p] - y.gains[p]).abs()).fold(0.0, f64::max) / pot * 100.0;
    Ok((far(|f| &f.ev), gains, [x.iterations, y.iterations], [x.exploitability, y.exploitability].map(|e| e / pot * 100.0)))
}

/// A satellite with a third of the others' number in seats: one player with `big` against one with 20, the others with 8 to 38.
fn satellite(others: usize, big: f64) -> FlopIcm {
    let seats = (others / 3).max(2);
    FlopIcm { behind: [big, 20.0], others: (0..others).map(|k| 8.0 + (k % 13) as f64 * 2.5).collect(), payouts: vec![1.0 / seats as f64; seats] }
}

fn main() {
    let spots: u64 = std::env::args().nth(1).and_then(|x| x.parse().ok()).unwrap_or(1000);
    theta_runtime::compat::set(theta_runtime::compat::Compat::Fixed);
    for (id, what) in [(6u32, "invented tournaments (mix 6)"), (8, "odd tables (mix 8)"), (2, "3 to 9 left (mix 2)")] {
        for (method, small) in [("auto", true), ("de", true)] {
            let mix = mixes::find(mixes::builtin(), id).unwrap();
            let mut all: Vec<(f64, f64, FlopIcm, f64)> = Vec::new();
            for n in 0..spots {
                let i = theta_api::datagen::inputs::Inputs::new(mix, 7_000_000 + n).unwrap();
                let t = pays::flop_icm(&i).unwrap().unwrap();
                if small && (id == 6 || method == "auto") {
                    match error(&t, i.pot_bb, method) {
                        Ok((e, w)) => all.push((e, w, t, i.pot_bb)),
                        Err(e) => println!("  spot {n}: {e}"),
                    }
                }
            }
            if all.is_empty() {
                continue;
            }
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            let q = |x: f64| all[((all.len() - 1) as f64 * x) as usize].0;
            println!("{what}, {method}: {} spots; relative error of the pot's worth: worst {:.1e}, 1 % {:.1e}, median {:.1e}", all.len(), all[0].0, q(0.01), q(0.5));
            for (e, w, t, pot) in all.iter().take(2) {
                println!("  {e:.1e}: pot {pot}, behind {:?}, {} others, the pot is worth {w:.1e} of the pool; solves (EV and gain differ by at most %, iterations, exploitability %): {:?}", t.behind, t.others.len(), solves(t, *pot, method));
            }
        }
    }
    // The smallest cases with both numbers, and the subset recursion as a third way where the table is small enough for it.
    for (others, big) in [(9usize, 1000.0), (9, 3000.0), (40, 1000.0), (40, 3000.0)] {
        let t = satellite(others, big);
        let (de, auto) = (whole(&t, 10.0, "de").unwrap().worth, whole(&t, 10.0, "auto").unwrap().worth);
        println!("satellite, {} seats, {} left, {big} bb against 20, pot 10: winning the pot adds, of the pool, DE-ICM {:.6e} and {:.6e}; the default method {:.6e} and {:.6e}", t.payouts.len(), others + 2, de[0].swing, de[1].swing, auto[0].swing, auto[1].swing);
        if others < 12 {
            let end = |a: f64, b: f64| theta_payout::equity::icm_with_busted(&[vec![a, b], t.others.clone()].concat(), &t.payouts);
            let (won, lost) = (end(big + 10.0, 20.0), end(big, 30.0));
            println!("  subset recursion: {:.6e} and {:.6e}", won[0] - lost[0], lost[1] - won[1]);
        }
    }
    // Seats nearly safe: a satellite of 10 seats, one player far ahead.
    for others in [5usize, 9, 40, 150, 1000] {
        for big in [100.0, 300.0, 1000.0, 3000.0] {
            let t = satellite(others, big);
            let seats = t.payouts.len();
            let line = |m: &str| error(&t, 10.0, m).map_or_else(|e| e, |(e, w)| format!("{e:.1e} (worth {w:.1e} of the pool)"));
            println!("satellite, {seats} seats, {} left, {big} bb against 20: auto {}, de {}; solves {:?}", others + 2, line("auto"), line("de"), solves(&t, 10.0, "auto"));
        }
    }
}
