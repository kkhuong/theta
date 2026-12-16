//! Bounties on the players' heads (HRC `lj`, `lk`, `kB`; moved from theta-preflop's `nash.rs`): knockout,
//! progressive knockout (PKO) and mystery bounties.

use crate::equity::NextHand;

/// Bounties on the players' heads (`lj`, `lk`, `kB`).
#[derive(Debug, Clone, PartialEq)]
pub enum Bounty {
    /// Every player carries the same bounty, paid in full to whoever busts them.
    Knockout(f64),
    /// Progressive knockout: `factor` of a busted player's bounty is paid
    /// out, the rest is added to the winner's own bounty.
    Progressive { bounties: Vec<f64>, factor: f64 },
}

impl Bounty {
    /// What the winners of each busted player's chips collect now, and what is added to their own bounty
    /// (`kB`). `busted_by[p]`: the players who won busted player `p`'s last chips (`None`: not busted).
    pub fn awards(&self, busted_by: &[Option<Vec<usize>>]) -> (Vec<f64>, Vec<f64>) {
        let n = busted_by.len();
        let (mut paid, mut kept) = (vec![0.0; n], vec![0.0; n]);
        for (loser, winners) in busted_by.iter().enumerate() {
            let Some(winners) = winners else { continue };
            for &w in winners {
                match self {
                    Bounty::Knockout(amount) => paid[w] += amount / winners.len() as f64,
                    Bounty::Progressive { bounties, factor } => {
                        paid[w] += bounties[loser] * factor / winners.len() as f64;
                        kept[w] += bounties[loser] * (1.0 - factor) / winners.len() as f64;
                    }
                }
            }
        }
        (paid, kept)
    }

    /// The bounties after the hand, in next-hand seat order.
    pub fn after(&self, kept: &[f64], next: &NextHand) -> Bounty {
        match self {
            Bounty::Knockout(amount) => Bounty::Knockout(*amount),
            Bounty::Progressive { bounties, factor } => {
                let mut by_seat = vec![0.0; next.stacks.len()];
                for (i, seat) in next.seat_map.iter().enumerate() {
                    if let Some(s) = seat {
                        by_seat[*s] = bounties[i] + kept[i];
                    }
                }
                Bounty::Progressive { bounties: by_seat, factor: *factor }
            }
        }
    }

    /// All the bounty money still in play among `players` players.
    pub fn pool(&self, players: usize) -> f64 {
        match self {
            Bounty::Knockout(amount) => players as f64 * amount,
            Bounty::Progressive { bounties, .. } => bounties.iter().sum(),
        }
    }
}

/// The bounties still in play, shared out in proportion to chips (`ll.b`), added to `out` (the ICM equities of
/// `stacks`, in hundredths of a chip).
pub fn add_bounty_pool(out: &mut [f64], stacks: &[i64], bounty: Option<&Bounty>) {
    let pool = match bounty {
        None => return,
        Some(b) => b.pool(stacks.len()),
    };
    let total: i64 = stacks.iter().sum();
    for (i, e) in out.iter_mut().enumerate() {
        *e += pool * stacks[i] as f64 / total as f64;
    }
}

/// The value of a knockout in a mystery-bounty tournament: the average envelope still in the draw. Each
/// knockout draws one envelope at random, so its expected value is the money left in the envelopes divided by
/// their number, the same for every player busted. `None` unless the pool is 0 or more and there is at least
/// one envelope.
pub fn mystery_knockout_value(pool: f64, envelopes: f64) -> Option<f64> {
    if !(pool.is_finite() && pool >= 0.0) || !(envelopes.is_finite() && envelopes >= 1.0) {
        return None;
    }
    Some(pool / envelopes)
}
