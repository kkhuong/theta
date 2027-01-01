//! What the bot thinks with: one solve of the betting round being played, and how ranges follow what was done.

use std::fmt;
use std::sync::{Arc, Mutex};
use theta_draw::hands::draw_value::{DrawTable, Rng, OFF_POLICY};
use theta_draw::hands::range;
use theta_draw::rules::Street;
use theta_draw::solve::last_round::LastRound;
use theta_draw::solve::showdown::Kernel;
use theta_draw::solve::tree::Act;

/// Who the human plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotKind {
    /// Solves each betting round as it comes.
    Quick,
    /// Follows a strategy for the whole hand, and solves the last round.
    Blueprint,
}

impl BotKind {
    pub fn word(self) -> &'static str {
        match self {
            BotKind::Quick => "quick",
            BotKind::Blueprint => "blueprint",
        }
    }
}

impl fmt::Display for BotKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// How hard the bot thinks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub last_iters: usize,
    pub street_iters: usize,
    /// Bets per round in the bot's tree. A raise past it makes the bot re-solve from there.
    pub max_bets: u8,
    /// Play-outs behind each reviewed blueprint decision.
    pub review_samples: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            last_iters: 40,
            street_iters: 20,
            max_bets: 4,
            review_samples: 4000,
        }
    }
}

pub(super) struct Solved {
    #[cfg(test)]
    pub(super) ids: Option<Vec<usize>>,
    pub(super) game: Arc<LastRound>,
    pub(super) line: Vec<usize>,
    pub(super) street: Street,
}

impl Solved {
    pub(super) fn new(game: Arc<LastRound>, street: Street) -> Self {
        Self {
            #[cfg(test)]
            ids: None,
            game,
            line: Vec::new(),
            street,
        }
    }

    pub(super) fn freq(&self, node: usize, ai: usize) -> Vec<f32> {
        let f = self.game.action_freq(node, ai);
        #[cfg(test)]
        if let Some(ids) = &self.ids {
            let cl = theta_draw::hands::classes::Classes::get();
            let mut per = vec![0f32; cl.count()];
            for (&i, &x) in ids.iter().zip(&f) {
                per[cl.of[i] as usize] = x;
            }
            return cl.spread(&per);
        }
        f
    }
}

pub(super) fn leaf_for(s: Street) -> Option<Kernel> {
    let left = s.draws_left();
    (left > 0).then(|| DrawTable::get().leaf(left))
}

/// Pre-draw solves by button, effective stack and budget: that round starts the same every hand.
pub(super) type PreDrawKey = (usize, u32, Budget);
pub(super) static PREDRAW: Mutex<Vec<(PreDrawKey, Arc<LastRound>)>> = Mutex::new(Vec::new());

pub(super) fn sample(rng: &mut Rng, st: &[(Act, f64)]) -> Act {
    let mut u = rng.unit() * st.iter().map(|x| x.1).sum::<f64>();
    for &(a, p) in st {
        u -= p;
        if u < 0.0 {
            return a;
        }
    }
    st[st.len() - 1].0
}

/// Keep a little of every hand, so an unexpected action leaves a range.
pub(super) fn weigh(r: &mut [f64], freq: impl Iterator<Item = f64>) {
    for (x, f) in r.iter_mut().zip(freq) {
        *x *= (1.0 - OFF_POLICY) * f + OFF_POLICY;
    }
    range::scale(r);
}
