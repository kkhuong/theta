//! The walks of a Restricted Nash Response (`solver/rnr.rs`; Johanson, Zinkevich & Bowling,
//! "Computing Robust Counter-Strategies", NIPS 2007), as a game of its own for the one loop (`street.rs`).
//!
//! The villain is one of two types, drawn once before the hand and known only to him: the *read* (the game's own rows; his locked hands play their locks)
//! with probability `p`, and the *free* villain (rows of his own beside the tree, no locks) otherwise. The hero does not know which one he faces. Since
//! terminal values are linear in the opponent's reach, a walk for the hero carries the villain's reach as two blocks (read, free, each already weighted by
//! its type's chance), as if he had twice the hands, and every end is valued against their sum, which is exact. The read's own walk is the ordinary one.
//!
//! 16-bit storage and the fast isomorphism are not supported here (`Game::set_trust` refuses or turns them off); a reduced (isomorphic) tree is fine.

use super::river::{cards_measured_by, cards_walked, seats, update_by_rule, value_end};
use super::variants::Ctx;
use super::{add_incentives, average_into, no_reach, regret_match_into, Buf, Measure, Pay, Tables};
use crate::by_decision::{ByDecision, Kept};
use crate::solver::rnr::FreeRows;
use crate::street::measure::{best_worth, come_on_average, worth, Measured, Worth};
use crate::street::{self, come_after, learn_regrets, learn_sums, played_value, DownRows, Reaches, Skipped};
use crate::tree::{ActionNode, Node};

/// Whose walk it is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::solver) enum Who {
    /// The hero's, against the two villain types.
    Hero,
    /// The free villain's, against the hero.
    FreeVillain,
}

/// A walk for `who`, the player `trav`, where the villain is one of two types.
#[derive(Clone, Copy)]
pub(in crate::solver) struct TwoTypes<'a> {
    pub g: &'a Tables,
    pub who: Who,
    pub trav: usize,
    pub free: &'a ByDecision<FreeRows>,
    pub pay: Pay<'a>,
    pub does: Does<'a>,
}

#[derive(Clone, Copy)]
pub(in crate::solver) enum Does<'a> {
    /// A round's update.
    Learns(Ctx<'a>),
    Measures(Measure<'a>),
}

impl TwoTypes<'_> {
    /// His values at `node` into `out`, his regrets and strategy sums updated on the way. `reach_o`: the opponent's, in two blocks if he is the villain.
    pub fn learn(&self, node: &mut Node, reach_t: &[f32], reach_o: &[f32], out: &mut [f32]) {
        street::enter(self, node, seats(self.trav, reach_t, reach_o), out)
    }

    /// What his hands get at `node` by the average strategies, or with his best response. The hero's locked hands keep their lock.
    pub fn values(&self, node: &Node, reach_o: &[f32], out: &mut [f32]) {
        let Does::Measures(how) = self.does else { unreachable!("a walk that measures") };
        if no_reach(reach_o) {
            return out.fill(0.0);
        }
        self.measure(node, seats(self.trav, &self.g.weights[self.trav], reach_o), [how.worth()], out)
    }

    fn behind(&self, card: crate::cards::Card) -> Self {
        TwoTypes { pay: self.pay.deal(card), ..*self }
    }

    /// The opponent's reach whatever his type.
    fn whoever(&self, reach_o: &[f32]) -> Buf {
        let (first, others) = reach_o.split_at(self.g.hands[1 - self.trav].len());
        let mut all = Buf::copy_of(first);
        for (sum, &more) in all.iter_mut().zip(others) {
            *sum += more;
        }
        all
    }

    fn rows(&self, decision: &ActionNode) -> Kept<'_, FreeRows> {
        self.free.get(decision.id)
    }

    /// Whether `decision` is the villain's, met by the hero.
    fn of_both_types(&self, decision: &ActionNode) -> bool {
        self.who == Who::Hero && decision.player != self.trav
    }
}

const ROWS: &str = "the free villain has rows at each of his decisions";

/// The two villain types after each action: the read's block of `base` by his strategy `read`, the free villain's by his own, `free`.
fn both_come(base: &[f32], read: &[f32], free: &[f32], below: &mut [f32]) {
    let hands = base.len() / 2;
    let (read_comes, free_comes) = base.split_at(hands);
    for ((row, read), free) in below.chunks_exact_mut(2 * hands).zip(read.chunks_exact(hands)).zip(free.chunks_exact(hands)) {
        let (read_row, free_row) = row.split_at_mut(hands);
        come_after(read_comes, read, read_row);
        come_after(free_comes, free, free_row);
    }
}

impl street::Game<2> for TwoTypes<'_> {
    const DISCOUNTS_WHERE_NOBODY_COMES: bool = true;
    type Node = Node;
    type Jobs = ();
    fn walker(&self) -> usize {
        self.trav
    }
    fn hands(&self, player: usize) -> usize {
        let types = if self.who == Who::Hero && player != self.trav { 2 } else { 1 };
        types * self.g.hands[player].len()
    }
    // (Node by node always: the ends of a street in phases know one opponent's reach.)
    fn in_phases(&self, _: &Node) -> bool {
        false
    }
    fn scratch(&self) -> Box<street::Scratch<()>> {
        unreachable!("no street in phases")
    }
    fn put_back(&self, _: Box<street::Scratch<()>>) {}
    fn end(&self, _: &Node, _: &[f32], _: [usize; 2], _: usize, _: &mut ()) -> bool {
        unreachable!("no street in phases")
    }
    fn value(&self, _: &mut (), _: &[f32], _: &mut [f32], _: bool) {}
    fn splits(&self, decision: &ActionNode) -> bool {
        decision.board.len() < crate::kernel::split_below() && decision.children.len() > 1
    }
    fn nothing_to_learn(&self, node: &Node) -> bool {
        matches!(node, Node::Fold { .. } | Node::Showdown { .. })
    }
    fn value_now(&self, node: &Node, reach: Reaches<'_, 2>, out: &mut [f32]) -> bool {
        matches!(node, Node::Fold { .. } | Node::Showdown { .. }) && value_end(self.g, node, self.trav, &self.whoever(reach[1 - self.trav]), self.pay, out)
    }
    fn cards(&self, node: &mut Node, reach: Reaches<'_, 2>, out: &mut [f32]) {
        cards_walked(self.g, node, self.trav, reach, out, |card, child, reach, row| street::enter(&self.behind(card), child, reach, row));
    }
    fn plays(&self, decision: &ActionNode, hands: usize, base: &[f32], unpacked: Option<&mut [f32]>, strat: &mut [f32], reach: &mut [f32]) {
        if self.of_both_types(decision) {
            let (len, hands) = (strat.len() / 2, hands / 2);
            let (read, free) = strat.split_at_mut(len);
            // (`play` with the read's block; its reach is written again below.)
            street::play(decision, hands, &base[..hands], unpacked, read, &mut reach[..len]);
            regret_match_into(&self.rows(decision).as_ref().expect(ROWS).regrets, hands, free);
            return both_come(base, read, free, reach);
        }
        if self.who == Who::FreeVillain && decision.player == self.trav {
            regret_match_into(&self.rows(decision).as_ref().expect(ROWS).regrets, hands, strat);
            return come_after(base, strat, reach);
        }
        street::play(decision, hands, base, unpacked, strat, reach)
    }
    fn update(&self, decision: &mut ActionNode, reach: Reaches<'_, 2>, down: DownRows<'_>, skipped: Skipped, action_values: &mut [f32], hand_values: &mut [f32]) {
        let Does::Learns(on) = self.does else { unreachable!("a walk that measures changes nothing") };
        if decision.incentives().is_some() {
            add_incentives(self.g, decision, self.trav, &self.whoever(reach[1 - self.trav]), self.pay.board, action_values);
        }
        if self.who == Who::Hero {
            return update_by_rule(&on, decision, down, skipped, action_values, hand_values);
        }
        let (strategy, _, reach) = down;
        played_value(action_values, strategy, hand_values);
        let mut rows = self.free.slot(decision.id);
        let rows = rows.as_deref_mut().expect(ROWS);
        learn_regrets(&mut rows.regrets, &on.step, action_values, hand_values);
        learn_sums(&mut rows.sums, None, on.step.strat, reach);
    }
}

impl Measured<2> for TwoTypes<'_> {
    fn cards_measured<const K: usize>(&self, node: &Node, reach: Reaches<'_, 2>, ask: [Worth; K], out: &mut [f32]) {
        let Does::Measures(how) = self.does else { unreachable!("a walk that measures") };
        // (Each block of the reach is an opponent of its own: two types that part twins the opposite way are not alike, whatever their sum.)
        cards_measured_by(self.g, node, self.trav, reach[1 - self.trav], how.apart, out, |card, child, reach_o, row| {
            self.behind(card).measure(child, seats(self.trav, &self.g.weights[self.trav], reach_o), ask, row)
        });
    }
    fn come(&self, decision: &ActionNode, hands: usize, base: &[f32], below: &mut [f32]) {
        if !self.of_both_types(decision) {
            return come_on_average(decision, hands, base, below);
        }
        let hands = hands / 2;
        let (mut read, mut free) = (Buf::new(below.len() / 2), Buf::new(below.len() / 2));
        street::Decision::average(decision, hands, &mut read);
        average_into(&self.rows(decision).as_ref().expect(ROWS).sums, hands, &mut free);
        both_come(base, &read, &free, below);
    }
    fn worth<const K: usize>(&self, decision: &ActionNode, ask: [Worth; K], action_values: &[f32], out: &mut [f32]) {
        if self.who == Who::Hero {
            return worth(decision, decision.children.len(), ask, action_values, out);
        }
        // The free villain has rows of his own and no lock anywhere. (One worth is asked at a time.)
        match ask[..] {
            [Worth::Best] => best_worth(action_values.chunks_exact(out.len()), out),
            [Worth::Played] => {
                let mut average = Buf::new(action_values.len());
                average_into(&self.rows(decision).as_ref().expect(ROWS).sums, out.len(), &mut average);
                played_value(action_values, &average, out);
            }
            _ => unreachable!("one worth at a time"),
        }
    }
}
