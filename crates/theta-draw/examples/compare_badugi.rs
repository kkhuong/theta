//! Plays two saved heads-up strategies against each other, every deal from both seats.
//!
//!     cargo run --release -p theta-draw --example compare_badugi -- FILE_A FILE_B HANDS [THREADS]

use theta_draw::hands::draw_value::Rng;
use theta_draw::rules::{Hand, Setup};
use theta_draw::solve::blueprint::{Blueprint, PLAY_STACK};
use theta_draw::solve::pairs::SamplerSpec;
use theta_draw::solve::table::{play, Player};
use theta_draw::solve::StoreError;

/// A strategy of either way of training.
fn read(path: &str) -> Result<Blueprint, StoreError> {
    let bytes = std::fs::read(path).map_err(|e| StoreError::File(e.into()))?;
    Blueprint::from_bytes(SamplerSpec::long_training(PLAY_STACK, 1), &bytes)
        .or_else(|_| Blueprint::from_bytes(SamplerSpec::whole_ranges(PLAY_STACK, 1), &bytes))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [a, b, hands, rest @ ..] = &args[..] else {
        eprintln!("compare_badugi FILE_A FILE_B HANDS [THREADS]");
        std::process::exit(2);
    };
    let (a, b, hands) = (read(a)?, read(b)?, hands.parse::<u64>()?);
    let threads = rest.first().map_or(Ok(2), |t| t.parse::<u64>())?.max(1);
    let part = |t: u64| {
        let (mut sum, mut squares, mut lost) = (0.0, 0.0, 0);
        for i in (t..hands).step_by(threads as usize) {
            let mut setup = Setup::heads_up(1_000_003 + i);
            setup.stacks = vec![PLAY_STACK; 2];
            let start = Hand::start(setup).expect("a heads-up hand");
            let run = |players: [&dyn Player; 2]| play(&start, &players, &mut Rng::new(i));
            let (first, second) = (run([&a, &b]), run([&b, &a]));
            let won = (first.0[0] + second.0[1]) / 2.0;
            sum += won;
            squares += won * won;
            lost += first.1 + second.1;
        }
        (sum, squares, lost)
    };
    let parts: Vec<_> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let part = &part;
                sc.spawn(move || part(t))
            })
            .collect();
        hs.into_iter()
            .map(|h| h.join().expect("a match thread"))
            .collect()
    });
    let (sum, squares, lost) = parts
        .iter()
        .fold((0.0, 0.0, 0), |s, x| (s.0 + x.0, s.1 + x.1, s.2 + x.2));
    let n = hands as f64;
    let mean = sum / n;
    println!("A ({} passes) wins {mean:.3} ± {:.3} chips a hand from B ({} passes), {hands} deals, {lost} decisions without an answer", a.passes(), ((squares / n - mean * mean) / n).sqrt(), b.passes());
    Ok(())
}
