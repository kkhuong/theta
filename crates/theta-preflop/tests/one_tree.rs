//! Before the flop there is one tree of a hand, whoever solves it and whoever only counts it (docs/design/one_preflop_tree_2027-01.md).

mod hands;

use hands::{checked_down, played_on};
use theta_preflop::mc::{ClassBuckets, McSolver};

/// A node as both solvers see it: the line to it, and who acts with how many actions (none: the hand ends).
type Seen = (String, Option<(usize, usize)>);

/// The exact solver keeps an action nobody chooses as a node of its own, Monte Carlo joins it to the edge. But for those the two trees are one: the same
/// nodes in the same order, so the same numbers of decisions in answers and files.
#[test]
fn both_solvers_play_the_same_tree() {
    for hand in checked_down() {
        let exact = hand.exact();
        let of_the_exact: Vec<Seen> = exact
            .nodes
            .iter()
            .map(|node| {
                (
                    node.path_string(),
                    node.decision().map(|d| (d.actor, d.children.len())),
                )
            })
            .filter(|(_, decision)| decision.is_none_or(|(_, actions)| actions > 1))
            .collect();
        let of_the_sampled: Vec<Seen> = hand
            .sampled()
            .nodes
            .iter()
            .map(|node| {
                (
                    node.path_string(),
                    node.decision().map(|d| (d.actor, d.children.len())),
                )
            })
            .collect();
        assert_eq!(of_the_exact, of_the_sampled, "{}", hand.name);
    }
}

/// What a tree will take is counted before it is built, to the byte: whether it fits is decided by that.
#[test]
fn the_tree_that_is_counted_is_the_tree_that_is_built() {
    for hand in checked_down().into_iter().chain(played_on()) {
        let built = hand.sampled();
        let stores = McSolver::whole_hand_stores();
        let (_, counted) = McSolver::tree_sizes(
            &hand.setup,
            hand.most_in_a_pot,
            &hand.rules,
            &hand.postflop,
            hand.check,
            &ClassBuckets,
            &[],
            stores,
            0,
            None,
            None,
        )
        .unwrap_or_else(|why| panic!("{}: {why}", hand.name));
        assert_eq!(counted, built.own_size(), "{}", hand.name);
    }
}
