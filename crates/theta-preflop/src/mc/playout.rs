//! Hands played out from a solved tree: HRC's "Create hand histories"
//! deals cards, lets every player follow the strategy the tree shows for
//! his hand, and writes down what happened (`C_et`; the walk is
//! `McDecisionNode.m1922_a` / `McEndNode.m1922_a`, the result `C_mk`).
//!
//! One generator serves a whole output file. Per hand it deals hole cards
//! and the board, then from the starting decision on draws one number in
//! `[0, 1)` at every decision and takes the first action at which the
//! running sum of the node's strategy for the dealt bucket reaches it. The
//! strategy is the one HRC displays ([`Decision::average`]).
//!
//! How the cards are dealt depends on where the hands start and whether
//! board cards are given, as in `C_et`:
//!
//! * A whole hand from its first decision, no board ("Full Hand"): as a
//!   solver iteration deals ([`McSolver::deal`]).
//! * From a later decision, no board ("Before / After Selected Sequence";
//!   `McRunner.m1950_a`): every player's hand is drawn from the range by
//!   hand class with which the player gets to that decision, then the board.
//! * With board cards given, and always for a postflop calculation, whose
//!   board is given (`McRunner.m1955_b`): every player's hand is drawn from
//!   the range by combo that reaches the decision on that board
//!   ([`McSolver::reach_combos`], HRC's `ReachRanges`), then the missing
//!   board cards.
//!
//! The actions of a played hand are the whole line from the start of the
//! hand, so the written history shows the actions before the starting
//! decision too.

use super::branch::{deal_board, Branch, NoDeal, NEVER_FITS};
use super::ranges::{RangeDealer, Subtree};
use super::{combos, Action, Deal, McSolver, NodeKind, Rng, Worker};
use crate::cards::CardSet;

/// One hand as it was played (`C_mk`).
#[derive(Debug, Clone, PartialEq)]
pub struct Playout {
    /// Hole cards of each seat, as combo indices ([`crate::hands::combos`]).
    pub hands: Vec<usize>,
    /// The board after the flop, turn and river (`boards[0]` is empty). All
    /// five cards are dealt even when the hand ends earlier.
    pub boards: [u64; 4],
    /// The actions from the first decision to the end of the hand.
    pub actions: Vec<Action>,
    /// Index of the end node reached.
    pub end: usize,
}

/// Where the cards of a hand come from.
#[derive(Clone)]
enum Dealing {
    /// Any cards for everybody.
    Whole,
    /// Hole cards from ranges by hand class, any board.
    Classes(Branch),
    /// Hole cards from ranges by combo, around the given board cards.
    Ranges(RangeDealer),
}

/// Plays hands from a solver's tree with one generator.
pub struct SelfPlay<'a> {
    solver: &'a McSolver,
    worker: Worker,
    start: usize,
    dealing: Dealing,
}

impl<'a> SelfPlay<'a> {
    /// Hands from the first decision: of a whole hand with any cards, of a
    /// postflop calculation on its board with its ranges.
    pub fn new(solver: &'a McSolver, rng: Rng) -> Result<Self, String> {
        Self::from_node(solver, rng, 0, None, &mut |_, _| Err("no abstraction is needed at the first decision".into()))
    }

    /// Hands that start at the decision `node`.
    ///
    /// `boards` fixes board cards: the cumulative boards `[0, flop]`,
    /// `[0, flop, turn]` or all four; a postflop calculation's own board
    /// when `None`, and one that continues it otherwise. `buckets(street,
    /// player)` gives the bucket of every combo on that street of the board
    /// (-1 for none) as the calculation's abstraction has it; it is asked
    /// only with a board, for decisions after the flop on the way to `node`.
    ///
    /// Refused where HRC fails or deals nonsense: without a board, a node
    /// whose parent is a decision after the flop (HRC: an exception), and a
    /// player who never gets to the node (HRC: an exception without a
    /// board; with one, it silently deals any cards to everybody).
    pub fn from_node(
        solver: &'a McSolver,
        rng: Rng,
        node: usize,
        boards: Option<&[CardSet]>,
        buckets: &mut dyn FnMut(usize, usize) -> Result<Vec<i32>, String>,
    ) -> Result<Self, String> {
        let n = solver.setup.players();
        if solver.nodes.get(node).and_then(|n| n.decision()).is_none() {
            return Err(format!("node {node} is not a decision"));
        }
        let own = solver.subtree().map(|s| s.boards.clone());
        let boards = match (boards, own) {
            (Some(given), Some(own)) => {
                // `McHandEditorInput.m251_a` refuses any other board.
                if given.len() < own.len() || given.iter().zip(&own).any(|(a, b)| a != b) {
                    return Err("the board must continue the board of the calculation".into());
                }
                Some(given.to_vec())
            }
            (Some(given), None) => Some(given.to_vec()),
            (None, own) => own,
        };
        let dealing = match boards {
            None if node == 0 => Dealing::Whole,
            None => {
                let mut branch = solver.branch_ranges(node)?;
                branch.check_fits(&[None], 0, &solver.seats())?;
                Dealing::Classes(branch)
            }
            Some(boards) => {
                let mut ranges = Vec::with_capacity(n);
                for player in 0..n {
                    let range = solver.reach_combos(node, player, &boards, buckets)?;
                    if range.iter().all(|&w| w == 0.0) {
                        return Err(format!("{} never gets here on this board", solver.seats()[player]));
                    }
                    ranges.push(Some(range));
                }
                Dealing::Ranges(RangeDealer::new(Subtree { boards, ranges }, n)?)
            }
        };
        Ok(SelfPlay { solver, worker: Worker { weight: 1.0, rng, shared: true, buffer: Vec::new(), hands: vec![0; n], runouts: None, spare: None }, start: node, dealing })
    }

    /// The same hands to play, with another generator (for another output
    /// file, which may be written on another thread).
    pub fn with_rng(&self, rng: Rng) -> SelfPlay<'a> {
        let hands = vec![0; self.worker.hands.len()];
        SelfPlay { solver: self.solver, worker: Worker { weight: 1.0, rng, shared: true, buffer: Vec::new(), hands, runouts: None, spare: None }, start: self.start, dealing: self.dealing.clone() }
    }

    /// `stop` is asked while hands that fit together are looked for ([`Branch::stop_when`]).
    ///
    /// [`Branch::stop_when`]: super::branch::Branch::stop_when
    pub fn stop_when(&mut self, stop: super::branch::Stop) {
        if let Dealing::Classes(branch) = &mut self.dealing {
            branch.stop_when(stop);
        }
    }

    /// Deals and plays one hand. An error when it was stopped while it looked for a deal.
    pub fn next_hand(&mut self) -> Result<Playout, String> {
        let solver = self.solver;
        let boards = match &self.dealing {
            Dealing::Whole => McSolver::deal(&mut self.worker),
            Dealing::Classes(branch) => {
                let used = McSolver::deal_branch_hands(branch, &branch.dealings[0], &mut self.worker.rng, &mut self.worker.hands).map_err(|e| match e {
                    NoDeal::Stopped => theta_runtime::interrupt::STOPPED,
                    NoDeal::NeverFits => NEVER_FITS,
                })?;
                deal_board(&mut self.worker.rng, used)
            }
            Dealing::Ranges(dealer) => dealer.deal(&mut self.worker.rng, &mut self.worker.hands),
        };
        let table = combos();
        let classes = self.worker.hands.iter().map(|&h| table.class[h] as usize).collect();
        let mut deal =
            Deal { buckets: [Some(classes), None, None, None], hands: self.worker.hands.clone(), boards, strength: Vec::new(), runouts: None };
        let end = play(solver, &mut self.worker.rng, &mut deal, self.start);
        Ok(Playout { hands: deal.hands, boards, actions: solver.nodes[end].path.clone(), end })
    }
}

/// The action for the random number `r` in `[0, 1)`: the first at which the running sum of the
/// frequencies reaches it, the first action if rounding leaves the sum short.
pub(super) fn choose(strategy: &[f64], mut r: f64) -> usize {
    for (a, p) in strategy.iter().enumerate() {
        r -= p;
        if r <= 0.0 {
            return a;
        }
    }
    0
}

/// Follows the strategies from node `index` to the end of the hand
/// (`McDecisionNode.m1922_a`) and returns the end node reached.
pub(super) fn play(solver: &McSolver, rng: &mut Rng, deal: &mut Deal, mut index: usize) -> usize {
    loop {
        match &solver.nodes[index].kind {
            NodeKind::End(_) => return index,
            NodeKind::Decision(d) => {
                let bucket = deal.bucket(&*solver.abstraction, d.street, d.actor);
                let strategy = d.average(bucket);
                index = d.children[choose(&strategy, rng.next_double())];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sampled decision is drawn by the rule of every decision, also where a frequency is hit exactly.
    #[test]
    fn the_running_sum_decides() {
        for (r, action) in [(0.5, 0), (0.25, 0), (0.75, 1)] {
            assert_eq!(choose(&[0.5, 0.5], r), action, "{r}");
        }
    }
}
