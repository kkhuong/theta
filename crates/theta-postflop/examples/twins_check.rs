//! The suit check's price and its bits (results/suit_check_2026-12-24). Only public calls that older versions have too, so
//! the same file builds before and after the change.
//!
//!   twins_check bits            one line per spot: the bits of every measured number of a solved game
//!   twins_check time [REPS]     per spot: medians of a build, a check and a whole solve, in ms of processor time (Linux: a busy
//!                               machine disturbs it less than the clock; elsewhere the clock). RAYON_NUM_THREADS=1.
use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_compact, build_without_sums, StreetSizes, TreeConfig};
use theta_postflop::Game;

const OOP: &str = "77+,ATs+,A5s-A2s,KTs+,QJs,JTs,T9s,98s,AJo+,KQo";
const IP: &str = "22+,A2s+,K9s+,QTs+,JTs,98s,87s,ATo+,KJo+";
const STORAGES: [&str; 5] = ["f32", "16bit", "low_memory", "compact", "compact_avg"];
const EXTRAS: [&str; 7] = ["chips", "rake", "icm", "marginal", "separable", "exact", "nodelock"];

fn game(board: &str, storage: &str, extra: &str, wide: bool) -> Option<Game> {
    let board = parse_board(board).unwrap();
    let flop = board.len() == 3;
    let mut cfg = TreeConfig { board, pot: 1000.0, eff_stack: 2500.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = StreetSizes {
                bet: if flop && st > 0 && !wide { vec![75.0] } else { vec![33.0, 75.0] },
                raise: if flop { vec![] } else { vec![60.0] },
                allin: st == 2,
                ..Default::default()
            };
        }
    }
    let r = if wide { [OOP, IP] } else { ["TT+,AQs+,AQo+,KQs,A5s", "99+,AJs+,KQs,AKo,87s"] };
    let r = r.map(|x| Range::parse(x).unwrap());
    let mk = || Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed: storage == "16bit", isomorphic: true }).unwrap();
    let mut g = match storage {
        "low_memory" => build_without_sums(mk),
        "compact" | "compact_avg" => build_compact(mk),
        _ => mk(),
    };
    if storage == "compact_avg" && g.enable_compact_sums().is_err() {
        return None;
    }
    if !["f32", "16bit"].contains(&storage) {
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: storage != "compact_avg" });
    }
    let bunch = |g: &mut Game, m| {
        let folds: Vec<Range> = ["22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+", "22+,A8s+,KTs+,AJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
        let b = Bunching::new(&folds, &g.cfg.board, m).unwrap();
        g.set_bunching(&b).unwrap();
    };
    match extra {
        "rake" => (g.rake_fraction, g.rake_cap) = (0.05, 100.0),
        "icm" => g.set_icm([3000.0, 2500.0], &[4000.0, 900.0], &[50.0, 30.0, 20.0]).unwrap(),
        "marginal" => bunch(&mut g, BunchingMethod::Marginal),
        "separable" => bunch(&mut g, BunchingMethod::Separable),
        "exact" => bunch(&mut g, BunchingMethod::Exact),
        "nodelock" => {
            // By rank: suit twins get the same row, the tree stays reduced. 16-bit storage takes no nodelock.
            if storage == "16bit" {
                return None;
            }
            let (p, st) = g.strategy_at("r:0").unwrap();
            let hands = g.t.hands[p].clone();
            let row: Vec<f32> = (0..st.len()).map(|k| (1 + ((hands[k % hands.len()].0 >> 2) as usize + k / hands.len()) % 4) as f32).collect();
            g.lock_strategy("r:0", &row, None).unwrap();
        }
        _ => {}
    }
    Some(g)
}

fn hash(bits: impl IntoIterator<Item = u64>) -> u64 {
    bits.into_iter().fold(0xcbf29ce484222325, |h, b| (h ^ b).wrapping_mul(0x100000001b3).rotate_left(23))
}

fn bits() {
    for board in ["Ks7s2c4c", "KsKd2c4h", "8s6s5s2s", "AsTs6d3d", "Ks7d2c4h", "7s7d7c", "Ks7s2s", "Ts9s4d"] {
        for storage in STORAGES {
            for extra in EXTRAS {
                let flop = parse_board(board).unwrap().len() == 3;
                if flop && !["chips", "marginal"].contains(&extra) {
                    continue;
                }
                let Some(mut g) = game(board, storage, extra, false) else { continue };
                (0..if flop { 6 } else { 25 }).for_each(|_| g.iterate());
                let mut b: Vec<u64> = vec![g.exploitability_fast().0.to_bits()];
                b.extend(g.exploitability_per_player().map(f64::to_bits));
                b.extend(g.ev_fast().map(f64::to_bits));
                b.extend(g.exploitability().1.map(f64::to_bits));
                b.extend(g.ev().map(f64::to_bits));
                for p in 0..2 {
                    b.extend(g.hand_evs(p).into_iter().chain(g.hand_evs_fast(p)).map(f64::to_bits));
                    b.extend(g.node_hand_evs("r:0:c", p).unwrap().0.into_iter().map(f64::to_bits));
                }
                if !["16bit", "compact"].contains(&storage) {
                    b.extend(g.results_line().map(f64::to_bits));
                    b.extend(g.node_ev_weight_at("r:0:c", 0).unwrap().0.into_iter().map(f64::to_bits));
                }
                println!("{board}\t{storage}\t{extra}\t{}\t{:.6}\t{:016x}", if g.is_isomorphic() { "reduced" } else { "full" }, g.exploitability_fast().0, hash(b));
            }
        }
    }
}

/// Milliseconds this process has run on a processor, all threads.
fn cpu_ms() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let of = |p: std::path::PathBuf| std::fs::read_to_string(p.join("schedstat")).ok()?.split(' ').next()?.parse::<f64>().ok();
    match std::fs::read_dir("/proc/self/task") {
        Ok(d) => d.flatten().filter_map(|t| of(t.path())).sum::<f64>() / 1e6,
        Err(_) => START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1e3,
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn time(reps: usize) {
    println!("board\tstorage\textra\tbuild ms\tcheck ms\tsolve ms (checks every 10)");
    for (board, storage, extra, iters) in [
        ("Ks7s2c4c", "f32", "chips", 100),
        ("8s6s5s2s", "f32", "chips", 100),
        ("8s6s5s2s", "16bit", "icm", 100),
        ("Ks7s2c4c", "compact", "chips", 100),
        ("Ks7s2c4c", "f32", "separable", 20),
        ("Ks7s2s", "16bit", "chips", 10),
        ("Ts9s4d", "f32", "chips", 10),
    ] {
        let (mut b, mut c, mut s) = (vec![], vec![], vec![]);
        for _ in 0..reps {
            let t = cpu_ms();
            let mut g = game(board, storage, extra, true).unwrap();
            b.push(cpu_ms() - t);
            let t = cpu_ms();
            for i in 1..=iters {
                g.iterate();
                if i % 10 == 0 {
                    std::hint::black_box(g.exploitability_fast());
                }
            }
            s.push(cpu_ms() - t);
            // Many short checks at a time: the kernel's clock of a running thread moves in steps.
            let k = if g.cfg.board.len() == 3 { 1 } else { 40 };
            for _ in 0..3 {
                let t = cpu_ms();
                (0..k).for_each(|_| _ = std::hint::black_box(g.exploitability_fast()));
                c.push((cpu_ms() - t) / k as f64);
            }
        }
        println!("{board}\t{storage}\t{extra}\t{:.2}\t{:.3}\t{:.1}", median(b), median(c), median(s));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("bits") => bits(),
        Some("time") => time(a.get(2).map_or(5, |x| x.parse().unwrap())),
        _ => panic!("twins_check bits | time [REPS]"),
    }
}
