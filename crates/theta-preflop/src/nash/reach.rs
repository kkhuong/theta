//! A change of one player's strategy (a nodelock, a player model, a plot) brought to the end nodes below it.

use super::{EndKind, Hands, NodeKind, Solver, N};
use crate::preflop3;

impl Solver {
    /// The change that brings `held`, what an end node has of `player`'s reach, to the strategies as they are: `delta`,
    /// except where the end node was not up to date. A fresh tree starts a showdown behind a check with every hand of
    /// whoever checked ([`Self::initialise`]) until the first iteration; a nodelock set before it would add to that and
    /// have hands there more than once.
    fn settle_delta(&self, index: usize, player: usize, held: &[f64], delta: &[f64]) -> Hands {
        if self.setup.compat.is_hrc() {
            return delta.to_vec();
        }
        let mut want = vec![1.0; N];
        let mut at = index;
        while let Some((above, position)) = self.nodes[at].parent {
            if let NodeKind::Decision(d) = &self.nodes[above].kind {
                if d.actor == player && position >= d.first_moved() {
                    for (w, s) in want.iter_mut().zip(&d.strategy[position]) {
                        *w *= s;
                    }
                }
            }
            at = above;
        }
        if (0..N).all(|h| (held[h] + delta[h] - want[h]).abs() < 1e-9) {
            delta.to_vec()
        } else {
            (0..N).map(|h| want[h] - held[h]).collect()
        }
    }

    /// Applies a change in `player`'s reach to everything below a node (`qZ.a(int, double[])`). The strategies are the
    /// new ones already.
    pub(super) fn push_reach(&mut self, index: usize, player: usize, delta: &[f64]) -> Result<(), String> {
        let compat = self.setup.compat;
        // What an end node needs, for the showdown and for the three ranges of a third player who folded.
        let (own, third) = match &self.nodes[index].kind {
            NodeKind::End(end) => {
                let node = &self.nodes[index];
                let own = node.local(player).filter(|_| end.kind != EndKind::UncontestedTriple);
                let third = end.triple.as_ref().and_then(|t| t.players.iter().position(|&p| p == player).map(|l| &t.reach[l]));
                (own.map(|l| self.settle_delta(index, player, &end.reach[l], delta)), third.map(|held| self.settle_delta(index, player, held, delta)))
            }
            NodeKind::Decision(_) => (None, None),
        };
        let node = &mut self.nodes[index];
        let local = node.local(player);
        match &mut node.kind {
            NodeKind::Decision(d) => {
                let children = d.children.clone();
                if d.actor == player {
                    let moved = d.first_moved();
                    let scaled: Vec<Hands> =
                        (moved..children.len()).map(|i| (0..N).map(|h| delta[h] * d.strategy[i][h]).collect()).collect();
                    for &child in &children[..moved] {
                        self.push_reach(child, player, delta)?;
                    }
                    for (child, delta) in children[moved..].iter().zip(&scaled) {
                        self.push_reach(*child, player, delta)?;
                    }
                } else if local.is_some() {
                    for child in children {
                        self.push_reach(child, player, delta)?;
                    }
                }
            }
            NodeKind::End(end) => {
                if let (Some(local), Some(delta)) = (local, &own) {
                    match end.kind {
                        EndKind::Uncontested => end.update_uncontested(local, delta),
                        EndKind::UncontestedPair => end.update_uncontested_pair(local, delta, compat),
                        EndKind::Showdown2 => end.update_two_way(local, delta, compat)?,
                        EndKind::Showdown3 => end.update_three_way(local, delta, preflop3::table(compat)?)?,
                        EndKind::UncontestedTriple => {}
                    }
                }
                if let (Some(triple), Some(delta)) = (&mut end.triple, &third) {
                    if let Some(local) = triple.players.iter().position(|&p| p == player) {
                        triple.update(local, delta, compat)?;
                    }
                }
            }
        }
        Ok(())
    }
}
