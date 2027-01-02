//! A finished strategy: what every group of hands does at every decision, in one byte a chance. Trainers make it,
//! everyone else reads it.

use super::error::SolveError;
use super::pairs::{Game, Here, Policy, Sampler, SamplerSpec};
use super::ranges::RangeTrainer;
use super::tree::Node;

/// Something that learns a strategy, pass by pass.
pub trait Trainer {
    /// The answer depends on the passes and not on the threads.
    fn train(&mut self, passes: u64, threads: usize) -> Result<(), SolveError>;
    fn passes(&self) -> u64;
    fn strategy(self: Box<Self>) -> Strategy;
}

/// How a whole hand is trained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// One dealt pair of hands a pass: many short passes, any grouping and menu.
    Pairs,
    /// Both whole ranges a pass: few long passes, more exact for the time.
    Ranges,
}

impl Method {
    pub fn trainer(self, spec: SamplerSpec) -> Result<Box<dyn Trainer>, SolveError> {
        Ok(match self {
            Method::Pairs => Box::new(Sampler::new(spec)?),
            Method::Ranges => Box::new(RangeTrainer::new(spec)?),
        })
    }
}

/// A chance of 1. The values above it are free for [`UNSEEN`].
const ONE: f32 = 254.0;
/// No hand of the group came here in training.
const UNSEEN: u8 = 255;

pub struct Strategy {
    pub(super) g: Game,
    groups: usize,
    /// Where a decision's chances start; a hand that is over has none.
    at: Vec<usize>,
    /// For a bet, a chance for each action of each group. For a draw, each group's chance to draw, for each number
    /// of cards it may be offered beside standing pat.
    chances: Vec<u8>,
}

impl Strategy {
    /// Nothing seen yet. `groups`: how many groups the game's hands fall into.
    pub(super) fn empty(g: Game, groups: usize) -> Self {
        let mut at = Vec::with_capacity(g.tree.nodes.len());
        let mut end = 0;
        for n in &g.tree.nodes {
            at.push(end);
            end += groups * width(n, g.spec.max_draw);
        }
        Self {
            groups,
            at,
            chances: vec![UNSEEN; end],
            g,
        }
    }

    /// An empty strategy of the game of `spec`.
    pub(super) fn of_game(spec: SamplerSpec) -> Result<Self, SolveError> {
        let mut s = Sampler::new(spec)?;
        s.g.tree.grow_all()?;
        Ok(Box::new(s).strategy())
    }

    /// The first byte of a decision's chances, and how many follow. None: nothing to choose.
    fn place(&self, h: &Here) -> Option<(usize, usize)> {
        let (node, group) = (h.key.0 as usize, h.group());
        debug_assert!(group < self.groups);
        let start = self.at[node] + group * width(&self.g.tree.nodes[node], self.g.spec.max_draw);
        match h.nbets {
            0 if h.n == 1 => None,
            0 => Some((start + h.menu[1].count_ones() as usize - 1, 1)),
            n => Some((start, n)),
        }
    }

    /// Keep the weights `w` of the actions of `h`, in any scale. Below 0, as regrets can be, counts as 0.
    pub(super) fn keep(&mut self, h: &Here, w: &[f32]) {
        let sum: f32 = w.iter().map(|x| x.max(0.0)).sum();
        let Some((at, n)) = self.place(h).filter(|_| sum > 0.0) else {
            return;
        };
        // Of a draw only the second weight is kept: the other is the rest.
        for (o, x) in self.chances[at..at + n].iter_mut().zip(&w[w.len() - n..]) {
            *o = (ONE * x.max(0.0) / sum).round() as u8;
        }
    }

    pub(super) fn seen(&self, h: &Here) -> bool {
        self.place(h)
            .is_none_or(|(at, _)| self.chances[at] != UNSEEN)
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.chances
    }

    /// Take over stored chances. False when there are not as many as this game has.
    pub(super) fn fill(&mut self, bytes: &[u8]) -> bool {
        let fits = bytes.len() == self.chances.len();
        if fits {
            self.chances.copy_from_slice(bytes);
        }
        fits
    }
}

fn width(n: &Node, max_draw: u8) -> usize {
    match n {
        Node::Decide { bets, .. } if bets.is_empty() => max_draw as usize,
        Node::Decide { bets, .. } => bets.len(),
        Node::End(_) => 0,
    }
}

impl Policy for Strategy {
    fn policy(&self, h: &Here) -> [f32; 16] {
        let mut out = [1.0 / h.n as f32; 16];
        let Some((at, n)) = self.place(h).filter(|p| self.chances[p.0] != UNSEEN) else {
            return out;
        };
        let c = &self.chances[at..at + n];
        if h.nbets == 0 {
            out[1] = c[0] as f32 / ONE;
            out[0] = 1.0 - out[1];
        } else {
            let sum: f32 = c.iter().map(|&x| x as f32).sum();
            out.iter_mut()
                .zip(c)
                .for_each(|(o, &x)| *o = x as f32 / sum);
        }
        out
    }
}
