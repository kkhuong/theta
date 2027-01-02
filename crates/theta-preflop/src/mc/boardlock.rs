//! Locks of the decisions after the flop of a whole hand, given per combo on a board.
//!
//! Such a decision keeps one strategy per bucket of the card abstraction, and a bucket holds
//! combos of many boards (HRC's 1024 flop and 256 turn and river buckets). A lock is per
//! bucket, as the node stores it ([`super::Decision::lock`]). A range given per combo or per
//! hand class is mapped onto the buckets through one board: every bucket that combos of that
//! board fall into takes the mean of their frequencies, and the buckets that no combo of the
//! board reaches keep the frequency given for them (the action's current one, by the caller).
//! The lock then holds for every board, wherever those buckets appear.
//!
//! This is the port's own: HRC accepts a lock on such a node but fails when it shows it.

use theta_runtime::err;
use crate::node_error::NodeError;
use theta_runtime::error::Error;
use super::McSolver;
use crate::cards::CardSet;
use crate::hands::{combos, NUM_COMBOS};

impl McSolver {
    /// The bucket of each of the 1326 combos of the player of decision `node` on `board`
    /// (cumulative card sets per street as [`crate::cards::Board`] has them: `board[0]` empty,
    /// then the flop, with the turn, with the river); `None` for a combo the board blocks.
    pub fn board_buckets(&self, node: usize, board: &[CardSet]) -> Result<Vec<Option<usize>>, Error> {
        let d = self.nodes.get(node).and_then(|n| n.decision()).ok_or(NodeError::NoDecision)?;
        let street = d.street;
        if street == 0 {
            return Err(err!("a decision before the flop has no buckets of a board"));
        }
        if board.len() <= street {
            return Err(err!("the decision is on street {street}: give a board of {} cards", street + 2));
        }
        let mut boards = [0u64; 4];
        for (s, cards) in boards.iter_mut().enumerate().skip(1) {
            *cards = board[s.min(street)];
        }
        let dead = board[street];
        let table = combos();
        let n = self.setup.players();
        let count = d.buckets();
        (0..NUM_COMBOS)
            .map(|combo| {
                if table.cards[combo] & dead != 0 {
                    return Ok(None);
                }
                // Every player holds the combo: the bucket of one hand does not depend on the others'.
                let bucket = self.abstraction.of(street, &vec![combo; n], &boards)[d.actor];
                // A hand outside the range an abstraction was built for has none.
                Ok((bucket < count).then_some(bucket))
            })
            .collect()
    }
}

/// Per-bucket frequencies of an action from per-combo ones on one board (see the module): a
/// bucket that combos of the board fall into takes the mean of their `per_combo` values, the
/// others keep `keep`. Also returns how many buckets the board reached.
pub fn frequencies_on_board(buckets: &[Option<usize>], per_combo: &[f64], keep: &[f64]) -> (Vec<f64>, usize) {
    let mut sum = vec![0.0; keep.len()];
    let mut count = vec![0usize; keep.len()];
    for (combo, bucket) in buckets.iter().enumerate() {
        if let Some(b) = *bucket {
            sum[b] += per_combo[combo];
            count[b] += 1;
        }
    }
    let reached = count.iter().filter(|&&c| c > 0).count();
    let out = (0..keep.len()).map(|b| if count[b] > 0 { sum[b] / count[b] as f64 } else { keep[b] }).collect();
    (out, reached)
}

#[cfg(test)]
mod tests {
    use super::frequencies_on_board;

    #[test]
    fn buckets_take_the_mean_of_their_combos_on_the_board() {
        let buckets = [Some(0), Some(0), None, Some(2)];
        let (out, reached) = frequencies_on_board(&buckets, &[1.0, 0.5, 1.0, 0.25], &[0.1, 0.2, 0.3]);
        assert_eq!(out, [0.75, 0.2, 0.25]);
        assert_eq!(reached, 2);
    }
}
