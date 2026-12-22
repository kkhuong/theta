//! Several runouts per showdown: variance reduction for the Monte Carlo engine (theta's own,
//! not in HRC).
//!
//! A deal's value at a showdown depends on board cards that no decision on the way saw: after
//! an all-in before the flop, all five; after a pot checked down from the flop by the tree's
//! rules, the turn and the river. Those cards are pure chance noise for every regret on the
//! line (an all-in call is worth about +-half the pot per deal on the board alone). With
//! [`McSolver::set_runouts`]`(k)` such a showdown is valued at the mean over the dealt board and
//! `k - 1` more boards that keep the cards seen so far and draw the rest from the cards nobody
//! holds (folded hands included, so card removal is exact). That is the conditional
//! expectation's estimate with `k` samples instead of one: unbiased, the same in expectation
//! as one runout, with the board part of the variance divided by `k`.
//!
//! The extra boards are drawn from a generator of their own, once per deal and street, and
//! shared by every showdown of the deal; the main generator deals the same cards as without
//! them. HRC mode always plays one runout (HRC's sampler, to the bit).
//!
//! [`McSolver::set_runouts`]: super::McSolver::set_runouts

use super::{Deal, End, McSolver, NodeKind, Rng};
use crate::eval::evaluate;
use crate::hands::combos;

/// The extra boards of one deal and the hand strengths on them, per street of the last
/// decision before the showdown (0 preflop, 1 flop, 2 turn). A strength is evaluated when a
/// showdown first needs it (most showdowns are heads-up: two players of the table).
pub(super) struct Runouts {
    rng: Rng,
    /// Extra boards per street (`runouts - 1`).
    extra: usize,
    done: [bool; 3],
    /// `boards[street][k]`.
    boards: [Vec<u64>; 3],
    /// `strengths[street][k * players + player]`; [`UNKNOWN`] until evaluated.
    strengths: [Vec<i16>; 3],
}

const UNKNOWN: i16 = i16::MIN;

impl Runouts {
    pub(super) fn new(rng: Rng, runouts: u32) -> Box<Self> {
        Box::new(Runouts {
            rng,
            extra: runouts.saturating_sub(1) as usize,
            done: [false; 3],
            boards: Default::default(),
            strengths: Default::default(),
        })
    }

    /// A new deal: the boards of the last one are forgotten.
    pub(super) fn clear(&mut self) {
        self.done = [false; 3];
    }

    /// The extra boards that keep the cards of `boards[street]`, drawn on first use in a deal,
    /// and room for the strengths on them.
    fn draw(&mut self, street: usize, hands: &[usize], boards: &[u64; 4]) {
        if self.done[street] {
            return;
        }
        let table = combos();
        let mut used = boards[street];
        for &h in hands {
            used |= table.cards[h];
        }
        let need = 5 - boards[street].count_ones();
        let out = &mut self.boards[street];
        out.clear();
        for _ in 0..self.extra {
            let (mut board, mut taken) = (boards[street], used);
            for _ in 0..need {
                let card = loop {
                    let c = 1u64 << self.rng.below(52);
                    if c & taken == 0 {
                        break c;
                    }
                };
                taken |= card;
                board |= card;
            }
            out.push(board);
        }
        let strengths = &mut self.strengths[street];
        strengths.clear();
        strengths.resize(self.extra * hands.len(), UNKNOWN);
        self.done[street] = true;
    }

    /// The strengths of `players` on every extra board of `street` (the others' may stay unknown).
    fn strengths(&mut self, street: usize, hands: &[usize], boards: &[u64; 4], players: &[usize]) -> &[i16] {
        self.draw(street, hands, boards);
        let n = hands.len();
        let cards = &combos().cards;
        let (list, out) = (&self.boards[street], &mut self.strengths[street]);
        for &p in players {
            if out[p] == UNKNOWN {
                for (k, &board) in list.iter().enumerate() {
                    out[k * n + p] = evaluate(board | cards[hands[p]]);
                }
            }
        }
        out
    }
}

/// Street of the last decision before each end node (`u8::MAX` for the root or a node that is
/// not an end); an end reached after a river decision has nothing left to draw.
pub(super) fn end_streets(nodes: &[super::Node]) -> Vec<u8> {
    let mut out = vec![u8::MAX; nodes.len()];
    for node in nodes {
        if let NodeKind::Decision(d) = &node.kind {
            for &child in &d.children {
                if matches!(nodes[child].kind, NodeKind::End(_)) {
                    out[child] = d.street as u8;
                }
            }
        }
    }
    out
}

impl McSolver {
    /// Showdowns are valued over `runouts` boards (1, HRC's sampler, by default). See
    /// [`runouts`](self). Ignored in HRC mode and in calculations that start after the flop.
    pub fn set_runouts(&mut self, runouts: u32) {
        self.runouts = runouts.max(1);
    }

    /// The runouts the sampling plays: 1 in HRC mode or a calculation from a given board.
    pub fn runouts(&self) -> u32 {
        if self.setup.compat.is_hrc() || self.dealer.is_some() {
            1
        } else {
            self.runouts
        }
    }

    /// Prepares a sampling call: the table of end streets, if more than one runout is played.
    pub(super) fn prepare_runouts(&mut self) {
        if self.runouts() > 1 {
            if self.end_street.len() != self.nodes.len() {
                self.end_street = end_streets(&self.nodes);
            }
        } else {
            self.end_street = Vec::new();
        }
    }

    /// The extra boards of a worker whose main generator starts as `main`: a generator of their
    /// own, seeded from that state and the deals so far, so a run is repeatable and one thread of
    /// [`McSolver::run_parallel`] draws what [`McSolver::run`] draws.
    pub(super) fn runouts_for(&self, main: &Rng) -> Option<Box<Runouts>> {
        (!self.end_street.is_empty()).then(|| {
            let seed = main.state[0] ^ main.state[2].rotate_left(17) ^ 0x5275_6E6F_7574_7321;
            Runouts::new(Rng::for_worker(seed, self.warm_up + self.iterations), self.runouts())
        })
    }

    /// `player`'s share at end `index`, whose outcome on the dealt board is `outcome`: with
    /// several runouts, the mean over the dealt board and the extra ones (a showdown after the
    /// river, or with one player left, has nothing to draw).
    #[inline]
    pub(super) fn showdown(&self, index: usize, end: &End, outcome: usize, player: usize, deal: &mut Deal) -> f64 {
        let first = end.equity(outcome)[player];
        let Some(runouts) = deal.runouts.as_deref_mut() else { return first };
        let street = self.end_street.get(index).copied().unwrap_or(u8::MAX) as usize;
        if street >= 3 || end.players.len() < 2 {
            return first;
        }
        let n = deal.hands.len();
        let strengths = runouts.strengths(street, &deal.hands, &deal.boards, &end.players);
        let boards = strengths.len() / n;
        let mut sum = first;
        for k in 0..boards {
            sum += end.equity(end.outcome(&strengths[k * n..(k + 1) * n]))[player];
        }
        sum / (boards + 1) as f64
    }
}
