//! The same two-player spot in both postflop solvers, timed (docs/design/one_solver_2027-01.md): `two` is the two-player solver, `many` the one for two to
//! four players. Same tree, ranges, storage and update rule (DCFR), so what differs is how each walks the tree.
//!
//!   cargo run --release -p theta-postflop --example one_solver_bench -- two|many BOARD f32|16bit REDUCED ROUNDS
//!   cargo run --release -p theta-postflop --example one_solver_bench -- two|many BOARD f32|16bit REDUCED to TARGET_PCT...
//!
//! REDUCED: `full` every suit written out, `suits` suit twins once, `default` also dead-card rivers (only `two` has them).
//! BB against a BTN open, no ante (the pot is dead money): pot 1000, 2000 behind on the turn and river (bets 33 / 75 % and all-in),
//! 3500 on the flop (bet 75 % and all-in); raises all-in only, two bets and raises a street. Threads: `RAYON_NUM_THREADS`. Prints one JSON line.
//! The gain is the mean of both players' best-response gains in both, in % of the pot.

use std::sync::Arc;
use std::time::Instant;

use theta_postflop::inputs;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::solver::Build;
use theta_postflop::multiway::{self, showdown::Kind, tree as many};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_runtime::error::Error;

const BB: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const POT: f64 = 1000.0;
const MEMORY_LIMIT_BYTES: usize = 12 << 30;

struct ChipEv;
impl EndValue for ChipEv {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end
            .stacks
            .iter()
            .map(|&s| s as f64 / many::UNIT as f64)
            .collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

enum Solver {
    Two(Box<theta_postflop::Game>),
    Many(Box<multiway::Game>),
}

impl Solver {
    fn iterate(&mut self) {
        match self {
            Solver::Two(g) => g.iterate(),
            Solver::Many(g) => g.iterate(),
        }
    }

    fn gain_pct_of_pot(&self) -> f64 {
        match self {
            Solver::Two(g) => 100.0 * g.exploitability_fast().0 / POT,
            Solver::Many(g) => 100.0 * g.gains().average / POT,
        }
    }

    fn memory_mb(&self) -> f64 {
        let bytes = match self {
            Solver::Two(g) => g.held_bytes(),
            Solver::Many(g) => g.memory_bytes,
        };
        bytes as f64 / 1e6
    }
}

fn spot(board: &str) -> TreeConfig {
    let board = theta_postflop::cards::parse_board(board).expect("a board");
    let flop = board.len() == 3;
    let sizes = StreetSizes {
        bet: if flop { vec![75.0] } else { vec![33.0, 75.0] },
        raise: vec![],
        reraise: vec![],
        donk: None,
        allin: true,
    };
    let streets = [sizes.clone(), sizes.clone(), sizes];
    let mut tree = inputs::plain(
        board,
        POT,
        if flop { 3500.0 } else { 2000.0 },
        [streets.clone(), streets],
        2,
        1.0,
    );
    tree.caps.min_bet = Some(1.0);
    tree
}

fn two(tree: TreeConfig, sixteen: bool, reduced: &str) -> Solver {
    let ranges = [BB, BTN].map(|text| Range::parse(text).unwrap());
    let options = BuildOptions {
        compressed: sixteen,
        isomorphic: reduced != "full",
    };
    let spot = inputs::Spot {
        tree,
        ranges,
        rake: None,
    };
    Solver::Two(Box::new(
        spot.game(options, Some(reduced == "default")).unwrap(),
    ))
}

fn many_players(two: TreeConfig, sixteen: bool, reduced: &str) -> Solver {
    let units = |chips: f64| (chips * many::UNIT as f64).round() as i64;
    let stacks = vec![units(two.eff_stack); 2];
    let menu = two.sizes[0].clone().map(|m| many::StreetMenu {
        bet: m.bet,
        raise: m.raise,
        allin: m.allin,
    });
    let mut tree = multiway::inputs::plain(
        two.board,
        units(two.pot),
        stacks.clone(),
        menu,
        two.cap,
        many::UNIT,
        [reduced != "full"; 6],
    );
    tree.round_to = units(two.chip_unit);
    tree.caps.min_bet = two.caps.min_bet.map(units);
    let payoff = PayoffModel::new(
        Arc::new(ChipEv),
        vec![0, 1],
        stacks,
        tree.pot,
        Default::default(),
        None,
        many::UNIT,
    )
    .unwrap();
    let ranges = [BB, BTN].map(|text| Range::parse(text).unwrap().0);
    let spot = multiway::inputs::Spot {
        tree: &tree,
        ranges: &ranges,
        payoff: &payoff,
    };
    Solver::Many(Box::new(
        spot.game(&Build::without_bunching(
            Kind::Fast,
            MEMORY_LIMIT_BYTES,
            Some(sixteen),
        ))
        .unwrap(),
    ))
}

fn median(mut seconds: Vec<f64>) -> f64 {
    seconds.sort_by(f64::total_cmp);
    seconds[seconds.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [which, board, storage, reduced, rest @ ..] = &args[..] else {
        panic!("one_solver_bench two|many BOARD f32|16bit full|suits|default ROUNDS | to TARGET_PCT...")
    };
    let started = Instant::now();
    let build = if which == "two" { two } else { many_players };
    let mut solver = build(spot(board), storage == "16bit", reduced);
    let build_s = started.elapsed().as_secs_f64();
    let head = format!("{{\"solver\":\"{which}\",\"board\":\"{board}\",\"storage\":\"{storage}\",\"reduced\":\"{reduced}\",\"threads\":{},\"memory_mb\":{:.1},\"build_s\":{build_s:.3}", rayon::current_num_threads(), solver.memory_mb());
    if rest[0] != "to" {
        let rounds: usize = rest[0].parse().unwrap();
        let mut seconds = vec![];
        for _ in 0..rounds {
            let t = Instant::now();
            solver.iterate();
            seconds.push(t.elapsed().as_secs_f64());
        }
        let first_ms = 1e3 * seconds[0];
        let t = Instant::now();
        let gain = solver.gain_pct_of_pot();
        let check_ms = 1e3 * t.elapsed().as_secs_f64();
        println!("{head},\"rounds\":{rounds},\"first_ms\":{first_ms:.3},\"round_ms\":{:.3},\"check_ms\":{check_ms:.3},\"gain_pct_of_pot\":{gain:.9}}}", 1e3 * median(seconds));
        return;
    }
    let (mut reached, mut gains) = (vec![], vec![]);
    let (mut done, mut iterate_s) = (0, 0.0);
    for target in rest[1..].iter().map(|x| x.parse::<f64>().unwrap()) {
        let mut gain = f64::INFINITY;
        while gain > target && done < 5000 {
            let t = Instant::now();
            (0..10).for_each(|_| solver.iterate());
            iterate_s += t.elapsed().as_secs_f64();
            done += 10;
            gain = solver.gain_pct_of_pot();
            gains.push(format!("{gain:.5}"));
        }
        reached.push(format!("{{\"target_pct\":{target},\"rounds\":{done},\"iterate_s\":{iterate_s:.3},\"gain_pct_of_pot\":{gain:.9}}}"));
    }
    println!(
        "{head},\"reached\":[{}],\"gains_every_10_rounds\":[{}]}}",
        reached.join(","),
        gains.join(",")
    );
}
