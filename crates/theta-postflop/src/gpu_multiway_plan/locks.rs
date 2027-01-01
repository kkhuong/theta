//! The nodelocks of a multiway game as the GPU kernels read them, for any number of players: every rule here is about one
//! decision and its player's hands (results/nodelock_gpu_2026-12-25).
//!
//! **What a lock does** is the CPU engine's (`ActionNode::apply_lock`): after regret matching, and after the suit twins are made
//! equal, a locked hand's row is replaced by the lock's, in the current strategy and in the average. The hand's regrets and sums go
//! on being updated, so that it learns on "from where the regrets are" once it is unlocked. (In a 2-way game a locked hand's
//! rows stand still: `subtree_plan::lock_entry`.) A locked hand's best response is its row too: a player's gain is what its free
//! hands and decisions could still win.
//!
//! **On the device** one kernel, `hold`, writes the locked rows over the strategy rows after `rm` / `avg` and `tie`; every other
//! kernel reads strategies from those rows alone. After a best response's `up`, `hold_best` values the locked hands of the depth's
//! locked decisions by their rows. (Kernels of their own, so that a solve without locks runs what it ran before, and nothing gets
//! another binding.) A third one, `held`, proves it: at the end of every iteration and of every
//! pass of values it reads the rows back that the passes used and adds [`word`] of each into one counter, which the host
//! compares with the same sum over the game's own locks ([`Locks::proof`]). A lock that was not uploaded right, not put on, or
//! put on for some hands only is an error, not an answer. `hold_best` adds the rows it values a locked hand by to the same counter:
//! a best response that left it out would count what the lock costs as a gain.

use theta_runtime::error::Error;
use theta_runtime::err;
use crate::multiway::tree::ActionNode;

/// A hand's flag in an entry: it learns, or it plays its locked row.
pub const FREE: f32 = 0.0;
pub const HELD: f32 = 1.0;

/// Every locked decision of a game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Locks {
    /// The decisions' entries, end to end: a flag per hand of the acting player, then its rows `[action * hands + hand]` (0
    /// where the hand learns).
    pub table: Vec<f32>,
    /// Which decisions, by their number in the caller's order, and where each one's entry starts.
    pub at: Vec<(u32, u32)>,
    /// What one run of `held` over all of them adds to its counter.
    pub proof: u32,
    /// What `hold_best` adds to it over one player's best response: that player's part of `proof`.
    pub proof_of: [u32; 3],
}

/// One locked number as `held` counts it: `bits` of the strategy at place `at` of the table, mixed (lowbias32) so that a wrong
/// number shows whatever the others are.
pub fn word(bits: u32, at: u32) -> u32 {
    let mut x = bits.wrapping_add(at.wrapping_mul(0x9E37_79B9));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

impl Locks {
    /// The same places filled again from the game as it is now, whose decisions `visit` shows in the order they were added: a lock
    /// that was lifted since holds nobody. An error: a lock on a decision that had none (its entry has no place).
    pub fn again(&self, visit: impl FnOnce(&mut dyn FnMut(u32, &ActionNode))) -> Result<Locks, Error> {
        let mut new = Locks::default();
        let (mut next, mut wrong) = (0, None);
        visit(&mut |k, a| {
            let was = self.at.get(next).filter(|&&(v, _)| v == k);
            let locked = a.lock.as_deref().is_some_and(|l| l.mask.iter().any(|&m| m));
            let done = match (was, locked) {
                (None, false) => return,
                (None, true) => Err("a nodelock on a decision that had none: the GPU solve has to be started again".into()),
                (Some(_), true) => new.add(k, a),
                (Some(&(_, at)), false) => {
                    let end = self.at.get(next + 1).map_or(self.table.len(), |&(_, at)| at as usize);
                    new.table.resize(new.table.len() + end - at as usize, FREE);
                    new.at.push((k, at));
                    Ok(())
                }
            };
            next += 1;
            wrong = wrong.take().or(done.err());
        });
        match wrong {
            Some(why) => Err(why),
            None if new.at != self.at || new.table.len() != self.table.len() => Err("the nodelocks no longer fit the GPU solve".into()),
            None => Ok(new),
        }
    }

    /// Adds decision number `k`; nothing where no hand is locked. An error: a lock that is no strategy.
    pub fn add(&mut self, k: u32, a: &ActionNode) -> Result<(), Error> {
        let Some(l) = a.lock.as_deref().filter(|l| l.mask.iter().any(|&m| m)) else { return Ok(()) };
        let (n, na) = (l.mask.len(), a.actions.len());
        if l.strategy.len() != n * na {
            return Err(err!("a nodelock of {} numbers for {na} actions of {n} hands", l.strategy.len()));
        }
        let start = self.table.len();
        if start + n * (na + 1) > u32::MAX as usize {
            return Err("the nodelocks pass 2^32 numbers".into());
        }
        self.table.extend(l.mask.iter().map(|&m| if m { HELD } else { FREE }));
        // Numbers below f32's normal range are 0 for the kernels, which may flush them.
        let number = |m: bool, x: f32| if m && x >= f32::MIN_POSITIVE { x } else { 0.0 };
        self.table.extend(l.strategy.iter().enumerate().map(|(i, &x)| number(l.mask[i % n], x)));
        for h in (0..n).filter(|&h| l.mask[h]) {
            let row = (0..na).map(|i| l.strategy[i * n + h]);
            if !row.clone().all(|x| (0.0..=1.0 + 1e-6).contains(&x)) || (row.sum::<f32>() - 1.0).abs() > 1e-4 {
                return Err(err!("a nodelock's hand {h} has no strategy"));
            }
            for i in 0..na {
                let at = start + n + i * n + h;
                let w = word(self.table[at].to_bits(), at as u32);
                self.proof = self.proof.wrapping_add(w);
                self.proof_of[a.player] = self.proof_of[a.player].wrapping_add(w);
            }
        }
        self.at.push((k, start as u32));
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    /// What the counter gains by the passes a run of `held` with `p` closes: `held`'s own part, and after a best response
    /// (mode 2) the traverser's from `hold_best`. From the game's locks and the pass alone, never from what was dispatched.
    pub fn expected(&self, p: &super::Params) -> u32 {
        self.proof.wrapping_add(if p.mode == 2 { self.proof_of[p.trav as usize] } else { 0 })
    }
}

/// Whether an entry at `at` for `n` hands and `na` actions lies in `table` and has nothing but the two flags.
pub fn entry_fits(table: &[f32], at: usize, n: usize, na: usize) -> bool {
    at + n * (na + 1) <= table.len() && table[at..at + n].iter().all(|&f| f == FREE || f == HELD)
}

/// The counter `read` after passes that should have brought it to `expected` (the sum of [`Locks::expected`]).
pub fn proven(expected: u32, read: u32) -> Result<(), Error> {
    if read == expected {
        return Ok(());
    }
    Err("the GPU solve did not hold the nodelocks: the strategies it played are not the locked ones".into())
}

// (`gpu_multiway_check` has the spots: a GPU build's.)
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
mod tests {
    use super::*;
    use crate::multiway::solver::Game;

    fn locked(g: &mut Game) -> Locks {
        let half: Vec<bool> = (0..1326).map(|c| c % 2 == 0).collect();
        let rows = [0.25, 0.75, 0.0].map(|p| vec![p; 1326]);
        g.lock("", 0, &rows, &half).unwrap();
        let mut l = Locks::default();
        let crate::multiway::tree::Node::Action(a) = &g.root else { panic!("a decision") };
        l.add(4, a).unwrap();
        l
    }

    /// The entry, by hand: flags, then the rows, the free hands' at 0; each number changed is another proof.
    #[test]
    fn an_entry_is_the_lock_and_any_change_shows() {
        let mut g = crate::gpu_multiway_check::river_growing().game(false);
        let l = locked(&mut g);
        let hands = g.ctx.hands[0].clone();
        let n = hands.len();
        assert_eq!((l.at.as_slice(), l.table.len()), ([(4, 0)].as_slice(), 4 * n));
        for (h, &c) in hands.iter().enumerate() {
            let m = f32::from(u8::from(c % 2 == 0));
            assert_eq!([0, 1, 2, 3].map(|i| l.table[i * n + h]), [m, 0.25 * m, 0.75 * m, 0.0]);
        }
        assert!(entry_fits(&l.table, 0, n, 3) && !entry_fits(&l.table, 1, n, 3) && !entry_fits(&l.table, 0, n, 4));
        // What `held` adds up, and with one number moved, one hand's lock left out, all of them.
        let count = |table: &[f32], play: &dyn Fn(usize) -> f32| {
            (0..n).filter(|&h| table[h] == HELD).flat_map(|h| (1..4).map(move |i| i * n + h)).fold(0u32, |s, at| s.wrapping_add(word(play(at).to_bits(), at as u32)))
        };
        let sum = count(&l.table, &|at| l.table[at]);
        assert_eq!((sum, [sum, 0, 0]), (l.proof, l.proof_of));
        // Player 0's best response counts its rows twice; another player's, and any other pass, once.
        let pass = |mode, trav| l.expected(&crate::gpu_multiway_plan::Params { mode, trav, ..Default::default() });
        assert_eq!([pass(0, 2), pass(1, 0), pass(2, 1), pass(2, 0)], [sum, sum, sum, sum.wrapping_mul(2)]);
        for runs in [1u32, 2, 1024] {
            proven(l.proof.wrapping_mul(runs), sum.wrapping_mul(runs)).unwrap();
            let first = l.table.iter().position(|&f| f == HELD).unwrap();
            let moved = count(&l.table, &|at| if at == n + first { 0.250_000_03 } else { l.table[at] });
            let swapped = count(&l.table, &|at| l.table[if at < 2 * n { at + n } else if at < 3 * n { at - n } else { at }]);
            let mut fewer = l.table.clone();
            fewer[first] = FREE;
            for (what, wrong) in [("moved", moved), ("swapped", swapped), ("one hand less", count(&fewer, &|at| l.table[at])), ("none", 0)] {
                assert!(proven(l.proof.wrapping_mul(runs), wrong.wrapping_mul(runs)).unwrap_err().to_string().contains("nodelocks"), "{what}, {runs} runs");
            }
        }
    }

    /// A lock without a locked hand is none; one whose numbers are no strategy is refused.
    #[test]
    fn a_lock_that_is_no_strategy_is_refused() {
        let mut g = crate::gpu_multiway_check::river_growing().game(false);
        locked(&mut g);
        let mut a = match g.root {
            crate::multiway::tree::Node::Action(a) => a,
            _ => panic!("a decision"),
        };
        type Break = fn(&mut crate::multiway::tree::Lock);
        let breaks: [Break; 4] = [|l| l.strategy.truncate(1), |l| l.strategy.fill(f32::NAN), |l| l.strategy.fill(0.0), |l| l.strategy.fill(-1.0)];
        for b in breaks {
            let kept = a.lock.clone();
            b(a.lock.as_mut().unwrap());
            assert!(Locks::default().add(0, &a).is_err());
            a.lock = kept;
        }
        a.lock.as_mut().unwrap().mask.fill(false);
        let mut l = Locks::default();
        l.add(0, &a).unwrap();
        assert!(l.is_empty() && l.table.is_empty());
    }
}
