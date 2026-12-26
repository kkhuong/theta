//! Time per iteration and the largest gain after 50, 100, 200 .. iterations of solves with the bunching effect
//! (results/preflop_fold_bias_2026-12-24).
//!
//!     cargo run --release -p theta-preflop --example bunching_convergence -- PLAYERS IN_POT SIZES FLATS STACK_BB ITERATIONS
//!
//! Chip EV in chips of 1/100bb, equal stacks, big blind ante 1bb posted after the blind; SIZES 0: all-in or fold, else 2.2bb, 3x,
//! 2.3x in turn; FLATS callers allowed after a raise.

use std::time::Instant;
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::bunching::Bunching;
use theta_preflop::compat::Compat;
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::tree::{CheckRules, SimpleRules, Sizings, TreeRules};

fn main() {
    let a: Vec<usize> = std::env::args()
        .skip(1)
        .map(|x| x.parse().unwrap())
        .collect();
    let (n, active, sizes, flats, bb, its) = (a[0], a[1], a[2], a[3], a[4], a[5]);
    let mut setup = HandSetup::new(vec![bb as i64 * 10_000; n], 10_000, 5_000, 10_000)
        .with_compat(Compat::Fixed);
    setup.ante_type = AnteType::BigBlindBlindFirst;
    let all = ["2.2bb", "3x", "2.3x"];
    let rules = if sizes == 0 {
        TreeRules::PushFold
    } else {
        TreeRules::Simple(SimpleRules {
            sizes: all[..sizes]
                .iter()
                .map(|x| Some(Sizings::parse(x).unwrap()))
                .collect(),
            flats: vec![0, flats as u32, flats as u32],
            ..Default::default()
        })
    };
    let mut s = Solver::with_rules(
        setup,
        EquityModel::ChipEv { rake: None },
        active,
        AlgorithmKind::FictitiousPlay,
        &rules,
        CheckRules::app(false),
    )
    .unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    let mut done = 0;
    let mut spent = 0.0;
    let mut line = format!(
        "{n} players {active} in a pot {sizes} sizes {flats} flats {bb}bb: {} nodes",
        s.nodes.len()
    );
    for to in [50, 100, 200, 400, 800, 1600] {
        if to > its {
            break;
        }
        let t = Instant::now();
        s.iterate(to - done).unwrap();
        spent += t.elapsed().as_secs_f64();
        let x: f64 = (0..n)
            .map(|p| s.exploitability(p).unwrap())
            .fold(0.0, f64::max);
        line += &format!(
            " | {to}: {:.1} ms/it, gain {x:.4}",
            1e3 * t.elapsed().as_secs_f64() / (to - done) as f64
        );
        done = to;
    }
    println!("{line} | total {spent:.1} s");
}
