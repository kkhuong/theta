//! Experiments E2 / E3 / E4 (results/experiments_2026-12-14.md): convergence trajectories of the
//! fast kernel's CFR variants on the heads-up spot suite, chip EV and ICM.
//!
//!   cargo run --release -p theta-postflop --example exp_bench -- SPOT CONFIGS MAX_ITERS EVERY [REPEATS]
//!
//! SPOT: river_srp, turn_srp, flop_k72 (Kh7d2c 33/75 % + all-in, postflop-solver's benchmark
//! flop), flop_small (Kh7d2c 75 % + all-in), icm_river, icm_turn (6-max final table ICM
//! 40/25/15/10/6/4, below). CONFIGS: comma-separated `variant[/li][/prune]` (`li`: last iterate,
//! no strategy sums). Prints one TSV row per check: spot, config, rep, iteration, iterate seconds
//! (cumulative, checks excluded), gap % of the pot (chip EV: exploitability; ICM: the larger
//! player's best-response gain over the $ value of the pot), each player's gap, storage MB.
//!
//! No ante in the chip-EV spots (pot 1000 = dead money at the root). ICM spots: 6-max final
//! table, payouts 40/25/15/10/6/4 % of a $100 pool; stacks BTN 25, BB 20, CO 30, SB 15, UTG 40,
//! HJ 12 bb; BTN opens 2.5 bb, SB folds, BB calls; BB ante 1 bb posted on top of the blind (from
//! the BB's stack, not the pot's): pot 6.5 bb = 65 chips (1 chip = 0.1 bb), BB 16.5 bb behind,
//! BTN 22.5 bb behind, others 30 / 14.5 / 40 / 12 bb.

use std::time::Instant;

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, Kernel, KernelOptions, Pruning};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
pub const ICM_PAYOUTS: [f64; 6] = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0];
pub const ICM_OTHERS: [f64; 4] = [300.0, 145.0, 400.0, 120.0];

struct Spot {
    cfg: TreeConfig,
    /// ICM start stacks (OOP, IP), chips.
    icm: Option<[f64; 2]>,
}

fn spot(name: &str) -> Spot {
    let (board, pot, stack, bets, icm): (&str, f64, f64, &[f64], Option<[f64; 2]>) = match name {
        "river_srp" => ("Kh7d2c5s9h", 1000.0, 2000.0, &[33.0, 75.0], None),
        "river_polar" => ("KcQd7h4s2c", 100.0, 100.0, &[100.0], None),
        "turn_srp" => ("Kh7d2c5s", 1000.0, 2000.0, &[33.0, 75.0], None),
        "flop_k72" => ("Kh7d2c", 1000.0, 3500.0, &[33.0, 75.0], None),
        "flop_small" => ("Kh7d2c", 1000.0, 3500.0, &[75.0], None),
        "icm_river" => ("Kh7d2c5s9h", 65.0, 165.0, &[33.0, 75.0], Some([165.0, 225.0])),
        "icm_turn" => ("Kh7d2c5s", 65.0, 165.0, &[33.0, 75.0], Some([165.0, 225.0])),
        _ => panic!("unknown spot {name}"),
    };
    let sizes = StreetSizes { bet: bets.to_vec(), raise: vec![], reraise: vec![], donk: None, allin: true };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot,
        eff_stack: stack,
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
    };
    Spot { cfg, icm }
}

fn parse(c: &str) -> KernelOptions {
    let mut parts = c.split('/');
    let variant = CfrVariant::parse(parts.next().unwrap()).unwrap();
    let mut o = KernelOptions { variant, prune: None, last_iterate: false };
    for p in parts {
        match p {
            "li" => o.last_iterate = true,
            "prune" => o.prune = Some(Pruning::default()),
            _ => panic!("option {p}"),
        }
    }
    o
}

fn icm_equity(stacks: &[f64]) -> Vec<f64> {
    theta_postflop::payoff::icm_equity(stacks, &ICM_PAYOUTS)
}

/// $ value of the pot: half of (OOP's gain + IP's gain) between winning and losing it.
fn pot_value(start: [f64; 2], pot: f64) -> f64 {
    let st = |a: f64, b: f64| {
        let mut v = vec![a, b];
        v.extend_from_slice(&ICM_OTHERS);
        icm_equity(&v)
    };
    let o = st(start[0] + pot, start[1]);
    let i = st(start[0], start[1] + pot);
    ((o[0] - i[0]) + (i[1] - o[1])) / 2.0
}

fn build(name: &str) -> (Game, f64) {
    let s = spot(name);
    let (o, i) = if name == "river_polar" {
        (Range::parse("KK,65s").unwrap(), Range::parse("QQ").unwrap())
    } else {
        (Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap())
    };
    let pot = s.cfg.pot;
    let mut g = Game::with_options(s.cfg, [&o, &i], BuildOptions { compressed: false, isomorphic: std::env::var("THETA_EXP_ISO").map_or(true, |v| v != "0") }).unwrap();
    let scale = match s.icm {
        Some(start) => {
            g.set_icm(start, &ICM_OTHERS, &ICM_PAYOUTS).unwrap();
            pot_value(start, pot)
        }
        None => pot,
    };
    (g, scale)
}

fn rss_mb() -> f64 {
    let mut u: libc_rusage = unsafe { std::mem::zeroed() };
    unsafe { getrusage(0, &mut u) };
    u.ru_maxrss as f64 / (1024.0 * 1024.0)
}

#[repr(C)]
struct libc_rusage {
    ru_utime: [i64; 2],
    ru_stime: [i64; 2],
    ru_maxrss: i64,
    rest: [i64; 13],
}

extern "C" {
    fn getrusage(who: i32, usage: *mut libc_rusage) -> i32;
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = &args[0];
    let configs: Vec<&str> = args[1].split(',').collect();
    let max: u32 = args[2].parse().unwrap();
    let every: u32 = args[3].parse().unwrap();
    let reps: usize = args.get(4).map_or(1, |r| r.parse().unwrap());
    // Stop a run once it is this far below the target (THETA_EXP_STOP, % pot).
    let stop: f64 = std::env::var("THETA_EXP_STOP").ok().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let load = || std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    eprintln!("load at start {}", load());
    println!("spot\tconfig\trep\titer\tsecs\tgap_pct\tgap0_pct\tgap1_pct\tstorage_mb");
    for rep in 0..reps {
        for k in 0..configs.len() {
            let c = configs[(k + rep) % configs.len()];
            let opts = parse(c);
            // Low memory: built without strategy sums (the peak RSS is the solve's).
            let (mut g, scale) = if opts.last_iterate || opts.variant.last_iterate_only() {
                theta_postflop::tree::build_without_sums(|| build(name))
            } else {
                build(name)
            };
            g.set_kernel_options(opts);
            let mut kern = Kernel::new(opts);
            let mut secs = 0.0;
            while g.iteration < max {
                let t0 = Instant::now();
                for _ in 0..every {
                    g.iterate_with(&mut kern);
                }
                secs += t0.elapsed().as_secs_f64();
                let (gap, g0, g1) = if g.payoff.is_some() {
                    let p = g.exploitability_per_player();
                    (p[0].max(p[1]), p[0], p[1])
                } else {
                    let (e, br) = g.exploitability_fast();
                    let ev = g.ev_fast();
                    (e, br[0] - ev[0], br[1] - ev[1])
                };
                let mb = (g.storage_bytes() + kern.extra_bytes()) as f64 / 1e6;
                println!(
                    "{name}\t{c}\t{rep}\t{}\t{secs:.4}\t{:.5}\t{:.5}\t{:.5}\t{mb:.1}",
                    g.iteration,
                    100.0 * gap / scale,
                    100.0 * g0 / scale,
                    100.0 * g1 / scale
                );
                if 100.0 * gap / scale <= stop {
                    break;
                }
            }
            eprintln!("{name} {c} rep {rep}: {} it, {secs:.2}s, max rss {:.0} MB", g.iteration, rss_mb());
        }
    }
    eprintln!("load at end {}", load());
}
