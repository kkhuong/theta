//! Plain ICM with many players left: `equity::icm` takes DE-ICM above `TABLES_UP_TO`, and the values are those of the exact tables.
//! (2026-12-26: 30 players at other tables took 51 GB, and from 64 on the tables' size overflowed.)

use theta_payout::equity::{icm, icm_by_place, icm_method, icm_with_busted, TABLES_UP_TO};
use theta_payout::mtt_de::whole_field;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn exact(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    let by_place = icm_by_place(stacks, payouts);
    (0..stacks.len()).map(|i| by_place.iter().map(|row| row[i]).sum()).collect()
}

/// 12 to 20 players, random stacks, one of them very short: a steep ladder, a satellite one seat short of everybody, and few places. Within
/// 1e-11 of the first prize, millions of times below any solve's accuracy.
#[test]
fn the_field_gives_the_exact_tables_values() {
    let mut r = Rng(20_261_226);
    let mut worst = 0.0f64;
    for n in 12..=20usize {
        for case in 0..3 {
            let mut stacks: Vec<f64> = (0..n).map(|_| 200.0 + 40_000.0 * r.next() * r.next()).collect();
            stacks[(r.next() * n as f64) as usize] = [1.0, 25.0, 0.01][case];
            let payouts: Vec<f64> = match case {
                0 => (0..n).map(|k| 1.0 / (k + 1) as f64).collect(),
                1 => vec![1.0; n - 1],
                _ => vec![1.0, 0.6, 0.35],
            };
            for (a, b) in whole_field(&stacks, &payouts).iter().zip(exact(&stacks, &payouts)) {
                worst = worst.max((a - b).abs());
            }
        }
    }
    println!("worst difference {worst:.1e} of the first prize");
    assert!(worst < 1e-11, "{worst:e}");
}

/// Up to the limit the numbers are the tables' own, bit for bit; the method is named only above it.
#[test]
fn few_players_keep_their_bits() {
    let mut r = Rng(5);
    for n in 2..=TABLES_UP_TO {
        let stacks: Vec<f64> = (0..n).map(|_| 1.0 + (1000.0 * r.next()).round()).collect();
        let payouts: Vec<f64> = (0..n / 2 + 1).map(|k| 50.0 / (k + 1) as f64).collect();
        assert!(icm(&stacks, &payouts).iter().zip(exact(&stacks, &payouts)).all(|(a, b)| a.to_bits() == b.to_bits()), "{n}");
        assert_eq!(icm_method(n), None);
    }
    assert_eq!(icm_method(TABLES_UP_TO + 1), Some("de_icm"));
}

/// Fields the tables could not hold: at once, the prizes add up, a bigger stack is worth more, players without chips share the last places.
#[test]
fn fields_of_any_size() {
    let start = std::time::Instant::now();
    for n in [17usize, 30, 63, 64, 65, 200] {
        let stacks: Vec<f64> = (0..n).map(|k| 300.0 + (k * 7919 % 9973) as f64).collect();
        for payouts in [vec![1.0; n - 1], (0..n / 5).map(|k| 1.0 / (k + 1) as f64).collect::<Vec<_>>()] {
            let e = icm(&stacks, &payouts);
            let (sum, pool) = (e.iter().sum::<f64>(), payouts.iter().sum::<f64>());
            assert!((sum - pool).abs() < 1e-9 * pool, "{n}: {sum} of {pool}");
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|&a, &b| stacks[a].total_cmp(&stacks[b]));
            assert!(order.windows(2).all(|w| e[w[0]] <= e[w[1]] + 1e-12), "{n}");
        }
    }
    // Two of thirty busted: they share places 29 and 30 (paid here), the others play for the rest.
    let mut stacks: Vec<f64> = (0..30).map(|k| 1000.0 + k as f64).collect();
    (stacks[3], stacks[20]) = (0.0, 0.0);
    let payouts: Vec<f64> = (0..30).map(|k| 30.0 - k as f64).collect();
    for e in [icm(&stacks, &payouts), icm_with_busted(&stacks, &payouts)] {
        assert_eq!((e[3], e[20]), (1.5, 1.5));
        assert!((e.iter().sum::<f64>() - 465.0).abs() < 1e-9);
    }
    assert!(icm(&vec![f64::NAN; 30], &payouts).iter().all(|x| x.is_nan()));
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

/// Stacks more than a billion times apart (the reader's case: one of 5e12 against thousands was 36 % of a prize off).
#[test]
fn stacks_a_billion_times_apart() {
    let mut r = Rng(77);
    let ladder: Vec<f64> = (0..40).map(|k| 1.0 / (k + 1) as f64).collect();
    for n in [17usize, 18, 20] {
        // Exact tables, also with nobody parted from the others by a gap; and somebody busted.
        for spread in [0.0, 2.2] {
            let mut stacks: Vec<f64> = (0..n).map(|k| (3000.0 + 5000.0 * r.next()) * 10f64.powf(-spread / 3.0 * k as f64)).collect();
            stacks[n / 2] = 5e12;
            let want = exact(&stacks, &ladder);
            assert!(icm(&stacks, &ladder).iter().zip(&want).all(|(a, b)| a.to_bits() == b.to_bits()), "{n}");
            stacks.push(0.0);
            let e = whole_field(&stacks, &ladder);
            assert!((0..n).all(|i| e[i] == want[i]) && e[n] == ladder[n], "{n} and one busted");
        }
    }
    // One more than the tables hold: the exact values from a table of 2^21 made elsewhere.
    let stacks: Vec<f64> = std::iter::once(5e12).chain((0..20).map(|k| 3000.0 + 37.0 * k as f64)).collect();
    let e = icm(&stacks, &[1.0, 0.6, 0.35]);
    for (i, want) in [(0, 0.9999999946376), (1, 0.042612496408107), (10, 0.0472472378678954), (20, 0.0523733239090945)] {
        assert!((e[i] - want).abs() < 1e-7, "{i}: {} not {want}", e[i]);
    }
    // More than the tables hold, two huge stacks among them: first and second, the others play for the places after.
    for n in [22usize, 45, 200] {
        let mut stacks: Vec<f64> = (0..n).map(|_| 3000.0 + 5000.0 * r.next()).collect();
        (stacks[4], stacks[11], stacks[n - 1]) = (5e24, 5e12, 0.0);
        let e = icm(&stacks, &ladder);
        // (A small stack does finish above a huge one, once in ten million times.)
        assert!((e[4] - ladder[0]).abs() < 1e-6 && (e[11] - ladder[1]).abs() < 1e-6, "{n}: {} {}", e[4], e[11]);
        assert_eq!(e[n - 1], ladder.get(n - 1).copied().unwrap_or(0.0), "{n}");
        let rest: Vec<usize> = (0..n - 1).filter(|&i| i != 4 && i != 11).collect();
        let want = whole_field(&rest.iter().map(|&i| stacks[i]).collect::<Vec<_>>(), &ladder[2..]);
        assert!(rest.iter().zip(&want).all(|(&i, w)| (e[i] - w).abs() < 1e-6), "{n}");
        let paid: f64 = ladder.iter().take(n).sum();
        assert!((e.iter().sum::<f64>() - paid).abs() < 1e-9, "{n}");
    }
}

/// A solve values one end after another inside its own threads: a value must not start threads (a 17-player turn took 3 s, not 0.4).
#[test]
fn many_ends_are_quick() {
    let payouts = [50.0, 30.0, 20.0];
    // The best of ten rounds, against the same values on one thread.
    let best = |value: &dyn Fn(&[f64]) -> Vec<f64>| {
        let round = |_| {
            let start = std::time::Instant::now();
            for k in 0..100 {
                let stacks: Vec<f64> = (0..17).map(|i| 1000.0 + (i * 731 + k) as f64).collect();
                assert!(value(&stacks)[0] > 0.0);
            }
            start.elapsed()
        };
        (0..10).map(round).min().unwrap()
    };
    let one = best(&|s| theta_runtime::resources::as_worker(|| whole_field(s, &payouts)));
    let ours = best(&|s| icm(s, &payouts));
    println!("100 ends of 17 players: {ours:?}, on one thread {one:?}");
    // (Threads cost about eight times; a busy machine with three cores showed 3.1 without any.)
    assert!(ours.as_secs_f64() < 5.0 * one.as_secs_f64(), "{ours:?} against {one:?}");
}

/// The tables themselves refuse before they take memory.
#[test]
#[should_panic(expected = "mtt_icm")]
fn the_tables_refuse_a_field() {
    icm_by_place(&[1.0; 64], &[1.0]);
}
