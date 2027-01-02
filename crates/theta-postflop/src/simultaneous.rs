//! Simultaneous updates (speed-queue item 3, results/speed_exp_2026-12-22): one DCFR iteration in which both players
//! update against the strategies the iteration started with, instead of the default alternating order (OOP first,
//! then IP against OOP's new regrets).
//!
//! An experiment, off: nothing calls it. It measures the convergence side only (iterations to a target): it runs the
//! two traversals of `iterate` and hides OOP's new regrets from IP's traversal by swapping the iteration's
//! starting regrets back in for it, so it costs two walks plus two copies of OOP's regrets. A fused one-walk kernel
//! would be built only if the iteration count stayed close enough to alternating's for the shared walk to pay.

use theta_runtime::error::Error;
use super::fast;
use super::{Game, Node};

/// Call `f` on the regret row of every decision of `player` (depth-first, the same order on every call).
fn regret_rows(n: &mut Node, player: usize, f: &mut dyn FnMut(&mut [f32])) {
    match n {
        Node::Action(a) => {
            if a.player == player {
                f(&mut a.regrets);
            }
            a.children.iter_mut().for_each(|c| regret_rows(c, player, f));
        }
        Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| regret_rows(c, player, f)),
        _ => {}
    }
}

/// Whether every decision keeps plain f32 rows (no 16-bit storage) and no river subtree is shared.
fn plain_rows(n: &Node) -> bool {
    match n {
        Node::Action(a) => a.packed.is_none() && a.children.iter().all(plain_rows),
        Node::Chance(c) => !c.is_shared() && c.built_children().iter().all(plain_rows),
        _ => true,
    }
}

impl Game {
    /// One DCFR iteration with simultaneous updates (module docs). Only the plain kernel (`KernelOptions::default()`)
    /// on f32 storage, without a trusted read; anything else is refused.
    pub fn iterate_simultaneous(&mut self) -> Result<(), Error> {
        if self.trust.is_some() || self.kernel.opts != crate::kernel::KernelOptions::default() {
            return Err("simultaneous updates: only the plain DCFR kernel".into());
        }
        self.unpark_last_iterate();
        self.settle();
        if !plain_rows(&self.root) {
            return Err("simultaneous updates: only f32 storage with built river subtrees".into());
        }
        // OOP's starting regrets, in one allocation of the exact size (growing it by doubling left the allocator
        // holding several times the rows on a flop).
        let mut len = 0;
        regret_rows(&mut self.root, 0, &mut |r| len += r.len());
        let mut start = Vec::with_capacity(len);
        regret_rows(&mut self.root, 0, &mut |r| start.extend_from_slice(r));
        let step = self.next_step();
        let rake = super::Rake { fraction: self.rake_fraction, cap: self.rake_cap };
        let table = self.payoff.clone();
        let kind = match table.as_deref() {
            Some(t) => fast::PayKind::Table(t),
            None => fast::PayKind::Chips(rake, self.rake_folds),
        };
        let pay = fast::Pay::new(kind, &self.cfg.board);
        let swap = |root: &mut Node, buf: &mut Vec<f32>| {
            let mut at = 0;
            regret_rows(root, 0, &mut |r| {
                r.swap_with_slice(&mut buf[at..at + r.len()]);
                at += r.len();
            });
            debug_assert_eq!(at, buf.len());
        };
        for trav in 0..2 {
            if trav == 1 {
                // IP plays against OOP's regrets as the iteration found them.
                swap(&mut self.root, &mut start);
            }
            let mut out = vec![0.0f32; self.t.hands[trav].len()];
            let ctx = fast::variants::Ctx { step, prune: None, k: &self.kernel };
            fast::river::walk(&self.t, &mut self.root, trav, &self.t.weights[trav], &self.t.weights[1 - trav], ctx, pay, &mut out);
            self.broke_down.look(self.iteration, &out, &self.t.weights[trav]);
        }
        // OOP's updated regrets back.
        swap(&mut self.root, &mut start);
        self.tie_suit_twins();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::solver::{BuildOptions, Game};
    use crate::tree::{StreetSizes, TreeConfig};

    fn river() -> Game {
        let none = StreetSizes::default();
        let r = StreetSizes { bet: vec![50.0, 100.0], raise: vec![100.0], allin: true, ..Default::default() };
        let cfg = TreeConfig {
            board: parse_board("Ks7d2c4h9s").unwrap(),
            pot: 100.0,
            eff_stack: 300.0,
            cap: 3,
            sizes: [[none.clone(), none.clone(), r.clone()], [none.clone(), none, r]],
            ..Default::default()
        };
        let oop = Range::parse("22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+").unwrap();
        let ip = Range::parse("55+,A5s+,KTs+,QJs,AJo+,KQo").unwrap();
        Game::with_options(cfg, [&oop, &ip], BuildOptions { compressed: false, isomorphic: false }).unwrap()
    }

    #[test]
    fn simultaneous_updates_converge() {
        // Slower than alternating (results/speed_exp_2026-12-22), but it converges.
        let mut g = river();
        let mut at = vec![];
        for i in 1..=300 {
            g.iterate_simultaneous().unwrap();
            if i == 30 || i == 300 {
                at.push(g.exploitability_fast().0 / g.cfg.pot);
            }
        }
        assert!(at.iter().all(|e| e.is_finite()));
        assert!(at[1] < 0.03 && at[1] < at[0] / 3.0, "exploitability {at:?} of the pot after 30 and 300 simultaneous iterations");
    }

    #[test]
    fn ip_sees_the_iterations_starting_regrets() {
        // After one iteration from zero regrets both players played uniform: IP's regrets must be those of an
        // alternating iteration whose OOP still plays uniform, i.e. of IP's own walk against OOP's starting rows.
        let mut a = river();
        a.iterate_simultaneous().unwrap();
        let mut b = river();
        b.iterate();
        // OOP's first-iteration regrets are the same in both orders (OOP goes first either way).
        let rows = |g: &mut Game, p: usize| {
            let mut v = Vec::new();
            super::regret_rows(&mut g.root, p, &mut |r| v.extend_from_slice(r));
            v
        };
        assert_eq!(rows(&mut a, 0), rows(&mut b, 0));
        // IP's differ: alternating IP answered OOP's updated strategy.
        assert_ne!(rows(&mut a, 1), rows(&mut b, 1));
        // And a refused storage.
        let mut c = river();
        c.set_compression(true);
        assert!(c.iterate_simultaneous().is_err());
    }
}
