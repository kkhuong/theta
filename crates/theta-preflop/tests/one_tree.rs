//! Before the flop there is one tree of a hand, whoever solves it and whoever only counts it (docs/design/one_preflop_tree_2027-01.md).

mod hands;

use hands::{checked_down, played_on};
use theta_preflop::betting::{format_path, Action};
use theta_preflop::mc::{ClassBuckets, McSolver, Node, Tree};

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

/// The line to a node and the actions on it are the hand that was played there, in a tree as it was built and after every kind of change to it: nobody but the
/// tree itself says what is above a node.
#[test]
fn the_line_to_a_node_is_what_was_played() {
    let holds = |tree: &Tree, when: &str| {
        for (at, node) in tree.iter().enumerate() {
            let line = tree.line_to(at);
            let below = line
                .iter()
                .map(|&(above, action)| tree[above].decision().unwrap().children[action]);
            let played: Vec<Action> = std::iter::once(0)
                .chain(below)
                .flat_map(|on_the_way| tree[on_the_way].edge.clone())
                .collect();
            assert_eq!(format_path(&played), node.path_string(), "{when}");
        }
    };
    for hand in checked_down().into_iter().chain(played_on()) {
        let mut solver = hand.sampled();
        holds(&solver.nodes, hand.name);
        let is_wide = |node: &Node| {
            node.decision()
                .is_some_and(|decision| decision.children.len() > 2)
        };
        let Some(wide) = solver.nodes.iter().rposition(is_wide) else {
            continue;
        };
        let cut = solver.nodes[solver.nodes[wide].decision().unwrap().children[2]].edge[0];
        solver.prune_action(wide, 2, false).unwrap();
        holds(&solver.nodes, &format!("{}, an action less", hand.name));
        // (An action that ends the hand is refused, and leaves the tree as it is.)
        let put_back = solver.replace_branch(
            wide,
            cut.kind,
            cut.amount,
            hand.most_in_a_pot,
            &hand.rules,
            &hand.postflop,
            hand.check,
        );
        holds(
            &solver.nodes,
            &format!("{}, and put back: {put_back:?}", hand.name),
        );
        if solver.nodes[0].decision().unwrap().street == 0 {
            solver.prune_children(0, 1, false).unwrap();
            holds(
                &solver.nodes,
                &format!("{}, checked down after the first decision", hand.name),
            );
        }
    }
}
