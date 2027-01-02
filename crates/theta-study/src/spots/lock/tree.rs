//! What writes nodelocks and bonuses into the tree. Private to the nodelocks: whoever changes one comes through the door ([`super::door`]), which
//! keeps the list, the bonuses, undo and the player model in step with the tree.

use super::*;
use crate::spots::engine::NodeLock;
use theta_postflop as tp;

impl Engine {
    /// Locks the decision at `path` for the fast kernel: `rows` are the action-major strategy
    /// rows in Pio's 1326-hand order (`show_strategy`), `mask` the hands to lock (all if None).
    pub(super) fn fast_lock(
        &self,
        path: &str,
        rows: &[Vec<f64>],
        mask: Option<&[bool]>,
    ) -> Result<(), Error> {
        self.may_edit_locks()?;
        Ok(self.game_at(path, |g| {
            let mut lock = in_the_trees_order(g, path, rows, mask)?;
            let hand_count = lock.mask.len();
            for hand in (0..hand_count).filter(|&hand| lock.mask[hand]) {
                let plays: f32 = lock.strategy.iter().skip(hand).step_by(hand_count).sum();
                if plays <= 0.0 {
                    // A hand the rows leave empty plays the first action.
                    lock.strategy[hand] = 1.0;
                }
            }
            // Any card on an isomorphic build; `lock_strategy` keeps the reduced tree when the
            // lock is suit-symmetric and builds the full tree otherwise.
            g.lock_strategy(path, &lock.strategy, Some(&lock.mask))
        })??)
    }

    /// Puts a lock back that the decision at `path` had ([`Engine::lock_at`]), to the bit.
    pub(super) fn lock_as_it_was(&self, path: &str, lock: &NodeLock) -> Result<(), Error> {
        self.may_edit_locks()?;
        let (rows, hands) = lock;
        Ok(self.game_at(path, |g| {
            let lock = in_the_trees_order(g, path, rows, Some(hands))?;
            g.put_lock_back(path, lock)
        })??)
    }

    pub(super) fn fast_unlock(&self, path: &str) -> Result<bool, Error> {
        self.may_edit_locks()?;
        Ok(self.game_at(path, |g| g.unlock_strategy(path))??)
    }

    /// The same of a spot of Pio's algorithms, by Pio's own commands.
    pub(super) fn lock_by_command(
        &mut self,
        path: &str,
        rows: &[Vec<f64>],
        mask: Option<&[bool]>,
    ) -> Result<(), Error> {
        let number = |x: &f64| {
            if x.is_finite() {
                x.to_string()
            } else {
                "0".into()
            }
        };
        let numbers: Vec<String> = rows.iter().flatten().map(number).collect();
        self.cmd(&format!("set_strategy {path} {}", numbers.join(" ")))?;
        match mask {
            Some(mask) => {
                let mask: Vec<&str> = mask.iter().map(|x| if *x { "1" } else { "0" }).collect();
                self.cmd(&format!("combo_lock_node {path} {}", mask.join(" ")))?;
            }
            None => drop(self.cmd(&format!("lock_node {path}"))?),
        }
        Ok(())
    }

    /// Takes away the lock a command of Pio's set at `path`, on a spot of Theta's kernel; the averages begin again.
    pub(super) fn unlock_raw(&mut self, path: &str) -> Result<(), Error> {
        self.cmd(&format!("unlock_node {path}"))?;
        self.game(|g| {
            if g.iteration > 0 {
                g.restart_averaging(10)
            }
        })?;
        Ok(self.look_for_raw_locks()?)
    }

    /// Per-action incentives at `path` (theta-postflop `Game::set_incentives`), or none.
    pub(super) fn set_incentives(
        &self,
        path: &str,
        incentives: Option<Vec<f32>>,
    ) -> Result<(), Error> {
        self.may_edit_locks()?;
        Ok(self.game_at(path, |g| g.set_incentives(path, incentives))??)
    }

    /// Everything attached to `from`'s game, set on this one too (`Game::attach_from`).
    pub(super) fn attach_from(&self, from: &Engine) -> Result<(), Error> {
        from.may_edit_locks()?;
        Ok(from.game(|f| self.game(|g| g.attach_from(f)))???)
    }
}

/// Rows and hands in Pio's 1326-hand order as the tree has them: the hands of who acts at `path`.
fn in_the_trees_order(
    g: &tp::Game,
    path: &str,
    rows: &[Vec<f64>],
    mask: Option<&[bool]>,
) -> Result<tp::tree::NodeLock, Error> {
    let (player, average) = g.strategy_at(path)?;
    let hands = &g.t.hands[player];
    let action_count = average.len() / hands.len().max(1);
    if rows.len() != action_count {
        return Err(theta_runtime::err!(
            "{} strategy rows for {action_count} actions",
            rows.len()
        ));
    }
    let combos: Vec<usize> = hands
        .iter()
        .map(|&(card1, card2)| tp::cards::combo_index(card1, card2))
        .collect();
    let strategy = rows
        .iter()
        .flat_map(|action| combos.iter().map(|&combo| action[combo].max(0.0) as f32))
        .collect();
    let mask = combos
        .iter()
        .map(|&combo| mask.is_none_or(|mask| mask[combo]))
        .collect();
    Ok(tp::tree::NodeLock { strategy, mask })
}
