//! Experiment E4 step 1 (results/experiments_2026-12-14.md): where each player's best-response
//! gain plateaus when push/fold hands are solved under payoffs that are not chip EV (ICM, FGS),
//! for theta's two push/fold algorithms (Fictitious Play, CFR+).
//!
//!   cargo run --release -p theta-preflop --example plateau_preflop -- SPOT MODEL ITERS EVERY
//!
//! SPOT: ft6 (6-handed final table: 18 / 12.5 / 25 / 14 / 21 / 16.5 bb, BB 1, SB 0.5, BB ante
//! 1 bb posted before the blind, prizes 50 / 32 / 22 / 16 / 12.5 / 10, as fgs_bench), ft3
//! (3-handed: 12 / 20 / 15 bb, blinds 0.5 / 1, ante 0.125 bb from every stack, prizes 50/30/20).
//! MODEL: icm, fgs1, fgs2. Prints iteration, seconds, each player's exploitability ($) and the
//! largest as % of the pot's chips valued at the average $ per chip of the field.

use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (spot, model, iters, every) = (a[0].as_str(), a[1].as_str(), a[2].parse::<usize>().unwrap(), a[3].parse::<usize>().unwrap());
    let bb = 2_000_i64 * 100;
    let bbs = |v: &[f64]| v.iter().map(|&x| (x * bb as f64) as i64).collect::<Vec<i64>>();
    let (setup, payouts) = match spot {
        "ft6" => {
            let mut s = HandSetup::new(bbs(&[18.0, 12.5, 25.0, 14.0, 21.0, 16.5]), bb, bb / 2, bb).with_compat(theta_preflop::compat::mode());
            s.ante_type = AnteType::BigBlindAnteFirst;
            (s, vec![50.0, 32.0, 22.0, 16.0, 12.5, 10.0])
        }
        "ft3" => (HandSetup::new(bbs(&[12.0, 20.0, 15.0]), bb, bb / 2, bb / 8).with_compat(theta_preflop::compat::mode()), vec![50.0, 30.0, 20.0]),
        _ => panic!("spot"),
    };
    let m = match model {
        "icm" => EquityModel::Icm { payouts: payouts.clone(), bounty: None },
        "fgs1" => EquityModel::Fgs { payouts: payouts.clone(), bounty: None, depth: 1, depth_3way: 1, next_level: None },
        "fgs2" => EquityModel::Fgs { payouts: payouts.clone(), bounty: None, depth: 2, depth_3way: 1, next_level: None },
        _ => panic!("model"),
    };
    // The pot: blinds + antes; $ per chip: the prizes of the players at the table over their chips.
    let n = setup.players();
    let antes = match setup.ante_type {
        AnteType::Regular => setup.ante * n as i64,
        _ => setup.ante,
    };
    let pot_chips = (setup.big_blind + setup.small_blind + antes) as f64;
    let total: f64 = setup.stacks.iter().map(|&s| s as f64).sum();
    let dollars_per_chip = payouts.iter().take(n).sum::<f64>() / total;
    let pot_value = pot_chips * dollars_per_chip;
    println!("spot\tmodel\talgorithm\titer\tsecs\tmax_gain_usd\tmax_gain_pct_pot\tgains");
    for (name, alg) in [("fp", AlgorithmKind::FictitiousPlay), ("cfr+", AlgorithmKind::CfrPlus { seed: 1 })] {
        let t0 = std::time::Instant::now();
        let mut s = Solver::new(setup.clone(), m.clone(), 3, alg).unwrap();
        let mut done = 0;
        while done < iters {
            s.iterate(every).unwrap();
            done += every;
            let g: Vec<f64> = (0..n).map(|p| s.exploitability(p).unwrap()).collect();
            let mx = g.iter().cloned().fold(0.0, f64::max);
            println!(
                "{spot}\t{model}\t{name}\t{done}\t{:.2}\t{mx:.5}\t{:.4}\t{}",
                t0.elapsed().as_secs_f64(),
                100.0 * mx / pot_value,
                g.iter().map(|x| format!("{x:.5}")).collect::<Vec<_>>().join(",")
            );
        }
    }
}
