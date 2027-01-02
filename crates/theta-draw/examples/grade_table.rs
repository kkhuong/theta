//! How far a saved table strategy is from unbeatable: for each seat, a player is trained against the others' fixed
//! play, then wins what it can over the strategy itself on the same deals. A lower bound, in chips a hand.
//!
//!     cargo run --release -p theta-draw --example grade_table -- FILE PLAYERS MINUTES_A_SEAT HANDS [THREADS] [OLDER_FILE | STREET] [STACK]
//!
//! With STREET (pre-draw, draw 1, draw 2, draw 3) the responder plays the strategy itself before it, so its win is what
//! is lost from there on.
//! STACK: big blinds each, for a table of another depth than Theta's usual one ("-" before it for no OLDER_FILE or STREET).
//! With OLDER_FILE, first what one player of FILE wins at a table of OLDER_FILE, and the other way round.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use theta_cards::cards::Card;
use theta_draw::hands::draw_value::Rng;
use theta_draw::rules::{Hand, Setup, Street};
use theta_draw::solve::table::{play, Player, TableSpec, TableStrategy, TableTrainer};
use theta_draw::solve::tree::Act;

const STEP: u64 = 8;

/// A responder, who plays the strategy itself where its own training never was.
struct Responder<'a>(TableStrategy, &'a TableStrategy);

impl Player for Responder<'_> {
    fn chances(&self, h: &Hand, hole: [Card; 4]) -> Option<Vec<(Act, f64)>> {
        self.0.chances(h, hole).or_else(|| self.1.chances(h, hole))
    }
}

/// What `one` wins in `seat` over `all`, who sit in the other seats, on the same deals: mean, standard error, and
/// decisions without an answer per hand.
fn gain(
    spec: &TableSpec,
    one: &(dyn Player + Sync),
    all: &(dyn Player + Sync),
    seat: usize,
    hands: u64,
    threads: u64,
) -> (f64, f64, f64) {
    let n = spec.setup.stacks.len();
    let part = |t: u64| {
        let (mut sum, mut squares, mut lost) = (0.0, 0.0, 0u64);
        for i in (t..hands).step_by(threads as usize) {
            let start = Hand::start(Setup {
                seed: 1_000_003 + i,
                ..spec.setup.clone()
            })
            .expect("a hand");
            let run = |who: &(dyn Player + Sync)| {
                let players: Vec<&dyn Player> = (0..n)
                    .map(|s| {
                        if s == seat {
                            who as &dyn Player
                        } else {
                            all as &dyn Player
                        }
                    })
                    .collect();
                play(&start, &players, &mut Rng::new(i))
            };
            let (a, b) = (run(one), run(all));
            let d = a.0[seat] - b.0[seat];
            sum += d;
            squares += d * d;
            lost += u64::from(a.1);
        }
        (sum, squares, lost)
    };
    let parts: Vec<_> = std::thread::scope(|sc| {
        let part = &part;
        let hs: Vec<_> = (0..threads).map(|t| sc.spawn(move || part(t))).collect();
        hs.into_iter()
            .map(|h| h.join().expect("a match thread"))
            .collect()
    });
    let (sum, squares, lost) = parts
        .iter()
        .fold((0.0, 0.0, 0), |s, x| (s.0 + x.0, s.1 + x.1, s.2 + x.2));
    let m = hands as f64;
    (
        sum / m,
        ((squares / m - (sum / m).powi(2)) / m).sqrt(),
        lost as f64 / m,
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, players, minutes, hands, rest @ ..] = &args[..] else {
        eprintln!(
            "grade_table FILE PLAYERS MINUTES_A_SEAT HANDS [THREADS] [OLDER_FILE | STREET] [STACK]"
        );
        std::process::exit(2);
    };
    let (players, minutes, hands) = (
        players.parse::<usize>()?,
        minutes.parse::<f64>()?,
        hands.parse::<u64>()?,
    );
    let threads = rest.first().map_or(Ok(2), |t| t.parse::<u64>())?.max(1);
    let spec = match rest.get(2) {
        Some(stack) => TableSpec::kept_with(players, stack.parse()?),
        None => TableSpec::kept(players),
    };
    let s = Arc::new(TableStrategy::open(spec.clone(), Path::new(file))?);
    println!("{players} players, {} passes", s.passes());
    let streets = [Street::PreDraw, Street::Draw1, Street::Draw2, Street::Draw3];
    let street = rest
        .get(1)
        .and_then(|x| streets.into_iter().find(|s| s.word() == x));
    if let Some(older) = rest.get(1).filter(|x| street.is_none() && *x != "-") {
        let old = TableStrategy::open(spec.clone(), Path::new(older))?;
        for seat in 0..players {
            let (new, back) = (
                gain(&spec, &*s, &old, seat, hands, threads),
                gain(&spec, &old, &*s, seat, hands, threads),
            );
            println!(
                "seat {seat}: wins {:.3} ± {:.3} among {} passes, which win {:.3} ± {:.3} among it",
                new.0,
                new.1,
                old.passes(),
                back.0,
                back.1
            );
        }
    }
    for seat in (0..players).filter(|_| minutes > 0.0) {
        let mut r = TableTrainer::responder(s.clone(), seat, 9)?;
        r.respond_from(street.unwrap_or(Street::PreDraw));
        let (at, end) = (Instant::now(), Duration::from_secs_f64(60.0 * minutes));
        while at.elapsed() < end {
            r.train(STEP, threads as usize);
        }
        let g = gain(
            &spec,
            &Responder(r.strategy(), &s),
            &*s,
            seat,
            hands,
            threads,
        );
        println!("seat {seat}: a responder of {} passes wins {:.3} ± {:.3}, {:.3} decisions a hand without an answer", r.passes(), g.0, g.1, g.2);
    }
    Ok(())
}
