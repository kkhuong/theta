//! How fast the two preflop solvers go over their trees, on one thread: deals over the whole tree, deals to one decision (the way the rare spots are
//! dealt), iterations of the exact solver. Before and after a change of the tree's types (docs/design/one_preflop_tree_2027-01.md).
//!
//!     cargo run --release -p theta-preflop --example preflop_tree_speed -- [REPEATS]
//!
//! One line for each: the median and the fastest of the repeats, and a sum of the bits of every strategy: the same sum is the same answer.

#[path = "../tests/hands/mod.rs"]
mod hands;

use hands::{checked_down, played_on, Hand};
use std::time::Instant;
use theta_preflop::mc::McSolver;
use theta_preflop::nash::Solver;

const WHOLE_TREE_DEALS: u64 = 500_000;
const ONE_DECISION_DEALS: u64 = 500_000;
const EXACT_ITERATIONS: usize = 200;

/// Adds the bits of a number to a sum that depends on their order.
fn mixed(sum: u64, x: f64) -> u64 {
    (sum ^ x.to_bits()).wrapping_mul(0x100_0000_01b3)
}

fn bits_of(solver: &McSolver) -> u64 {
    let decisions = solver.nodes.iter().filter_map(|n| n.decision());
    decisions.flat_map(|d| d.values()).fold(1, mixed)
}

/// Runs `work` on a fresh `start` each time; what one unit of it costs.
fn timed<T>(
    name: &str,
    unit: &str,
    count: u64,
    repeats: usize,
    start: impl Fn() -> T,
    work: impl Fn(&mut T),
    sum: impl Fn(&T) -> u64,
) {
    let mut seconds = vec![];
    let mut answer = 0;
    for _ in 0..repeats {
        let mut state = start();
        let begun = Instant::now();
        work(&mut state);
        seconds.push(begun.elapsed().as_secs_f64());
        answer = sum(&state);
    }
    seconds.sort_by(f64::total_cmp);
    let per_second = |s: f64| count as f64 / s;
    println!(
        "{name}\t{:.0}\t{:.0}\t{unit} a second\t{answer:016x}",
        per_second(seconds[repeats / 2]),
        per_second(seconds[0])
    );
}

fn main() {
    let repeats = std::env::args()
        .nth(1)
        .map_or(5, |x| x.parse().expect("how many repeats"));
    println!("what\tmedian\tfastest\tunit\tanswer");
    let all: Vec<Hand> = checked_down().into_iter().chain(played_on()).collect();
    let named = |name: &str| {
        all.iter()
            .find(|hand| hand.name == name)
            .unwrap_or_else(|| panic!("no hand is called {name}"))
    };
    for hand in [
        "two players, raises",
        "six players, raises",
        "eight players, played on",
    ]
    .map(named)
    {
        let fresh = || hand.sampled();
        timed(
            &format!("{}: whole tree", hand.name),
            "deals",
            WHOLE_TREE_DEALS,
            repeats,
            fresh,
            |solver| solver.run(WHOLE_TREE_DEALS),
            bits_of,
        );
        // The first decision of the last seat, the big blind: everybody's play leads there.
        let learnt = || {
            let mut solver = fresh();
            solver.run(20_000);
            let last = hand.setup.players() - 1;
            let node = (0..solver.nodes.len())
                .find(|&node| {
                    solver.nodes[node]
                        .decision()
                        .is_some_and(|decision| decision.actor == last)
                })
                .unwrap();
            let branch = solver.branch(node).unwrap();
            (solver, branch)
        };
        let to_one = |(solver, branch): &mut (McSolver, _)| {
            assert_eq!(
                solver.run_branch(branch, ONE_DECISION_DEALS).unwrap(),
                ONE_DECISION_DEALS
            )
        };
        timed(
            &format!("{}: one decision", hand.name),
            "deals",
            ONE_DECISION_DEALS,
            repeats,
            learnt,
            to_one,
            |(solver, _)| bits_of(solver),
        );
    }
    for hand in ["three players, raises", "six players, all-in or fold"].map(named) {
        let strategies = |solver: &Solver| {
            solver
                .nodes
                .iter()
                .filter_map(|node| node.decision())
                .flat_map(|decision| decision.own.strategy.iter().flatten().copied())
                .fold(1, mixed)
        };
        timed(
            &format!("{}: exact", hand.name),
            "iterations",
            EXACT_ITERATIONS as u64,
            repeats,
            || hand.exact(),
            |solver| solver.iterate(EXACT_ITERATIONS).unwrap(),
            strategies,
        );
    }
}
