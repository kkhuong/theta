//! What writes nodelocks and bonuses into the tree. Private to the nodelocks: whoever changes one comes through the door ([`super::door`]), which
//! keeps the list, the bonuses, undo and the player model in step with the tree.

use super::*;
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
            // Any card on an isomorphic build; `lock_strategy` keeps the reduced tree when the
            // lock is suit-symmetric and builds the full tree otherwise.
            let (player, average) = g.strategy_at(path)?;
            let hands = g.t.hands[player].clone();
            let hand_count = hands.len();
            let action_count = average.len() / hand_count.max(1);
            if rows.len() != action_count {
                return Err(format!(
                    "{} strategy rows for {action_count} actions",
                    rows.len()
                ));
            }
            let mut strategy = vec![0f32; action_count * hand_count];
            let mut locked = vec![false; hand_count];
            for (hand, &(card1, card2)) in hands.iter().enumerate() {
                let combo = tp::cards::combo_index(card1, card2);
                for action in 0..action_count {
                    strategy[action * hand_count + hand] = rows[action][combo].max(0.0) as f32;
                }
                locked[hand] = mask.is_none_or(|mask| mask[combo]);
                let plays: f32 = (0..action_count)
                    .map(|action| strategy[action * hand_count + hand])
                    .sum();
                if locked[hand] && plays <= 0.0 {
                    // A hand the rows leave empty plays the first action.
                    strategy[hand] = 1.0;
                }
            }
            g.lock_strategy(path, &strategy, Some(&locked))
                .map_err(String::from)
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
