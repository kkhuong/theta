//! What the programs that set a postflop spot up beside the files give, every number at full precision: the flops of realization and of the leaf nets' labels
//! (two players and three), the devices' sizes, the subgames of a flop, Play's turns and rivers. A change of how these spots are set up must not change one
//! bit. The bits differ between machines (libm), so nothing is pinned here.
//!
//!     THETA_BITS=/tmp/before.txt cargo test --release -p theta-play --test setup_bits -- --ignored --nocapture
//!
//! before and after, then `cmp`. It says the median milliseconds of each, one thread, with and without the iterations.

use std::fmt::Write;
use theta_play::exact::ExactGame;
use theta_play::rules::{AnteType, Move, Structure, Table};
use theta_postflop::range::Range;
use theta_postflop::realize::{self, FlopBets, FlopCurve, FlopIcm, FlopRake, GenSolve, SubOptions};
use theta_postflop::{flop_device, realize3};

fn range(s: &str) -> Vec<f32> {
    Range::parse(s).unwrap().0
}

/// The median of `n` runs in milliseconds, and the last run's answer.
fn timed<T>(n: usize, mut f: impl FnMut() -> T) -> (f64, T) {
    let mut ms = vec![];
    let mut out = None;
    for _ in 0..n {
        let t = std::time::Instant::now();
        out = Some(f());
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    ms.sort_by(f64::total_cmp);
    (ms[n / 2], out.unwrap())
}

fn table(street: usize) -> Table {
    let c = |s: &str| theta_postflop::cards::parse_card(s).unwrap();
    let s = Structure { stack: 2000, small_blind: 50, big_blind: 100, ante: 0, ante_type: AnteType::None };
    let mut t = Table::new(s, 0, [[c("As"), c("Ks")], [c("Qh"), c("Qd")]], [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")]);
    t.apply(Move::RaiseTo(250)).unwrap();
    t.apply(Move::Call).unwrap();
    while t.street < street {
        t.apply(Move::Check).unwrap();
    }
    t
}

#[test]
#[ignore = "by hand, before and after a change of the setup"]
fn record() {
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let text = one.install(all);
    if let Ok(to) = std::env::var("THETA_BITS") {
        std::fs::write(to, text).unwrap();
    }
}

fn all() -> String {
    let mut out = String::new();
    let (wide, tight) = (range("AA,77,AKs,A5s,KQs:0.5,QJs"), range("KK,88,AQs,KJs:0.33333,98s"));
    let r = [&wide[..], &tight[..]];
    let bets = [
        ("one size", FlopBets { flop: vec![33.0], turn: vec![75.0], river: vec![75.0], raise: vec![60.0], donk: vec![], allin: false, cap: 2, min_bet: None }),
        ("more", FlopBets { flop: vec![33.0, 75.0], turn: vec![66.0], river: vec![75.0, 150.0], raise: vec![50.0], donk: vec![25.0], allin: true, cap: 3, min_bet: None }),
    ];
    let icm = FlopIcm { behind: [20.0, 32.5], others: vec![15.0, 41.25, 8.0], payouts: vec![50.0, 30.0, 20.0] };
    let stacks: Vec<f64> = (0..=23).map(|k| 2.0 * k as f64).collect();
    let curve = FlopCurve { behind: [20.0, 20.0], values: [stacks.iter().map(|s| s.sqrt()).collect(), stacks.iter().map(|s| (46.0 - s).sqrt()).collect()], stacks };
    let mut put = |what: &str, ms: f64, built: Option<f64>, answer: String| {
        eprintln!("{what}: {ms:.2} ms{}", built.map_or(String::new(), |b| format!(", with one iteration {b:.2} ms")));
        writeln!(out, "{what}\n{answer}").unwrap();
    };
    for board in ["Kh7d2c", "9h8h6h"] {
        for (name, b) in &bets {
            // (A pot and a stack that hundredths do not hold.)
            for (pot, eff) in [(5.5, 20.0), (7.0 / 3.0, 19.875)] {
                let what = format!("{board}, {name}, pot {pot}");
                let solve = |n: u32| realize::solve_flop_evs(board, pot, eff, b, r, 0.0, n).unwrap();
                let (ms, evs) = timed(1, || solve(6));
                let (built, _) = timed(1, || solve(1));
                put(&format!("chips: {what}"), ms, Some(built), format!("{evs:?}"));
                put(&format!("size: {what}"), 0.0, None, format!("{:?}", flop_device::class("label", board, pot, eff, b, r, false, 0.05).unwrap()));
            }
            let (ms, evs) = timed(1, || realize::solve_flop_evs_raked(board, 5.5, 20.0, b, r, 0.0, 6, FlopRake { fraction: 0.05, cap: 1.25 }).unwrap());
            put(&format!("rake: {board}, {name}"), ms, None, format!("{evs:?}"));
            let (ms, evs) = timed(1, || realize::solve_flop_evs_icm(board, 6.0, 20.0, b, r, 0.0, 6, &icm).unwrap());
            put(&format!("icm: {board}, {name}"), ms, None, format!("{evs:?}"));
            let (ms, evs) = timed(1, || realize::solve_flop_evs_curve(board, 6.0, 20.0, b, r, 0.0, 6, &curve).unwrap());
            put(&format!("curve: {board}, {name}"), ms, None, format!("{evs:?}"));
            let (ms, answer) = timed(1, || {
                let mut gen = GenSolve { subs: Some(SubOptions { cards: 2, min_reach: 0.01, seed: 7 }), ..Default::default() };
                let evs = realize::solve_flop_evs_gen(board, 5.5, 20.0, b, r, 0.0, 6, None, None, &mut gen).unwrap();
                format!("{evs:?}\n{:?}", gen.samples)
            });
            assert!(answer.contains("SubSample"), "{board}, {name}: no subgame");
            put(&format!("subgames: {board}, {name}"), ms, None, answer);
        }
        let three = [&range("AA,77,AKs")[..], &range("KK,88,AQs")[..], &range("QQ,A5s,98s")[..]];
        let (ms, answer) = timed(1, || {
            let evs = realize3::solve_flop_evs3(board, 7.5, [20.0, 32.125, 14.0], &bets[0].1, three, 0.0, 3, 3, 4 << 30, &|| ()).unwrap();
            format!("{evs:?}\n{}", realize3::estimate3(board, 7.5, [20.0, 32.125, 14.0], &bets[0].1, three).unwrap().0)
        });
        put(&format!("three players: {board}"), ms, None, answer);
    }
    for street in [2, 3] {
        for (extras, coarse) in [(&[][..], false), (&[(1, false, 41.7), (0, true, 88.8)][..], false), (&[][..], true)] {
            let root = table(street);
            let make = || ExactGame::build(&root, r, extras, coarse).unwrap();
            let (built, _) = timed(9, make);
            let (ms, answer) = timed(1, || {
                let mut g = make();
                let gain = g.solve(0.0, 30, None).unwrap().average;
                format!("{gain:?} {:?} {:?} {:?}", g.game.exploitability_fast(), g.strategy("r:0").unwrap(), g.game.memory_bytes())
            });
            eprintln!("  built alone: {built:.2} ms");
            put(&format!("play: street {street}, {} sizes more, coarse {coarse}", extras.len()), ms, None, answer);
        }
    }
    out
}
