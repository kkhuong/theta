//! The "Bunching" tab of HRC's node dialog (`BunchingPanel`): what the
//! actions before the flop say about the cards left in the deck.
//!
//! For the line of actions that leads to a node, hands are dealt to the
//! players in the order they act and kept only while every action on the
//! line is one the solved strategy takes with the hand dealt. Each time a
//! sample passes an action, the cards not dealt to any player who has acted
//! so far are counted by rank. Folds of weak hands leave a deck richer in
//! high cards: that is the bunching effect.
//!
//! The panel is offered for a node below a decision before the flop, and
//! every strategy on the line is read per hand class.
//!
//! Every player is dealt a hand at the start of each sample, as the real deck
//! deals them: the cards counted are the deck that is left after all hands
//! are dealt (`52 - 2 x players` cards at every action), with the hands of
//! the players who have not acted yet random. (HRC deals a player's hand when
//! he first acts: docs/reference/hrc-differences.md, "Bunching".)

use crate::hands::{class_weight, combos, NUM_CLASSES, NUM_COMBOS};
use theta_runtime::compat::Compat;
use theta_runtime::jmath;

/// An action of the line: who takes it (the preflop engine's `betting::Action`).
pub trait Seat {
    fn seat(&self) -> u8;
}

/// The random numbers the sampling draws (the preflop Monte Carlo's generator).
pub trait Draw: Clone + Send {
    /// Uniform in `0..n`.
    fn below(&mut self, n: u32) -> u32;
    /// Uniform in `[0, 1)`.
    fn next_double(&mut self) -> f64;
}

/// One action of the line, with the counters of the samples that got to it (`BunchingRow`, `BunchingCounters`).
#[derive(Debug, Clone, PartialEq)]
pub struct Step<A> {
    pub action: A,
    /// How often each hand class takes the action at its decision.
    pub strategy: Vec<f64>,
    /// The share of all hands with which the player is in the line after
    /// the action (the table's "Range" column), a single-precision number.
    pub range: f32,
    /// Cards no player holds.
    pub unknown_cards: u32,
    /// Samples that got to this action.
    pub tested: u64,
    /// Those whose hand takes the action.
    pub passed: u64,
    /// Per rank (deuce first), the unknown cards of that rank summed over the samples that passed.
    pub rank_sum: [u64; 13],
    /// Per rank, how many of the samples that passed left 0, 1, 2, 3 or 4 cards of it unknown.
    pub rank_count: [[u64; 5]; 13],
}

impl<A> Step<A> {
    /// Average number of unknown cards of each rank (deuce first) after
    /// this action; all 0 before any sample passed.
    pub fn remaining(&self) -> [f64; 13] {
        std::array::from_fn(|rank| if self.passed == 0 { 0.0 } else { self.rank_sum[rank] as f64 / self.passed as f64 })
    }

    /// `[k][rank]`: how often at least `k` cards of the rank are unknown
    /// (the panel's "density" chart, bars for 0 to 4 cards drawn over each other).
    pub fn density(&self) -> [[f64; 13]; 5] {
        let mut out = [[0.0; 13]; 5];
        for rank in 0..13 {
            // The sum is taken in double precision, as HRC's stream of longs is.
            let total = self.rank_count[rank].iter().sum::<u64>() as f64;
            if total == 0.0 {
                continue;
            }
            let mut left = 1.0;
            for k in 0..5 {
                out[k][rank] = left;
                left -= self.rank_count[rank][k] as f64 / total;
            }
        }
        out
    }
}

/// The panel's state for one node.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel<A> {
    players: usize,
    pub steps: Vec<Step<A>>,
    /// Samples drawn so far.
    pub samples: u64,
}

/// What a deck without bunching gives for `unknown` unknown cards: the
/// expected number of them per rank (`BunchingPanel.m26_a`).
pub fn baseline_remaining(unknown: u32) -> f64 {
    4.0 * f64::from(unknown) / 52.0
}

fn binomial_ln(n: u32, k: u32) -> f64 {
    let mut c = 1u64;
    for i in 0..u64::from(k) {
        c = c * (u64::from(n) - i) / (i + 1);
    }
    jmath::ln(c as f64)
}

/// The same for the density chart (`BunchingPanel.m27_a` and the sums over
/// it): the probability that at least `k` of a rank's four cards are among
/// `unknown` cards drawn from 52, `k` from 0 to 4.
///
/// HRC takes the logarithms from Commons Math's `FastMath`, this from
/// Java's `Math.log`; the two can differ in the last bit.
pub fn baseline_density(unknown: u32) -> [f64; 5] {
    let all = binomial_ln(52, 4);
    let mut out = [0.0; 5];
    for k in 0..5u32 {
        if 52 - unknown >= 4 - k && unknown >= k {
            out[k as usize] = jmath::exp(binomial_ln(unknown, k) + binomial_ln(52 - unknown, 4 - k) - all);
        }
    }
    for k in (0..4).rev() {
        out[k] += out[k + 1];
    }
    out
}

impl<A: Seat + Clone + Send + Sync> Panel<A> {
    /// The panel for a line given as it is: per action, the action, how
    /// often each hand class takes it, and the weight of each class in the
    /// player's range after it. For a hand that is not in a solver (a
    /// viewer save, whose nodes HRC's panel reads the same way).
    pub fn from_line(players: usize, line: Vec<(A, Vec<f64>, Vec<f64>)>, _compat: Compat) -> Self {
        let mut steps = Vec::with_capacity(line.len());
        for (action, strategy, reach) in line {
            // `HandClasses.m1656_a` of the reach, in single precision.
            let range = (0..NUM_CLASSES).map(|c| reach[c] as f32 * class_weight(c)).sum::<f32>() / 1326.0;
            steps.push(Step {
                action,
                strategy,
                range,
                unknown_cards: 52 - 2 * players as u32,
                tested: 0,
                passed: 0,
                rank_sum: [0; 13],
                rank_count: [[0; 5]; 13],
            });
        }
        Panel { players, steps, samples: 0 }
    }

    /// One press of "Run sampling" for `count` samples (`BunchingPanel.m25_a`;
    /// HRC's button draws 9,999,999).
    pub fn sample<R: Draw>(&mut self, rng: &mut R, count: u64) {
        sample_steps(self.players, &mut self.steps, rng, count);
        self.samples += count;
    }

    /// The same on one thread per generator, each with its own random
    /// stream: sample `i` (counted over all calls) belongs to stream
    /// `i % streams`, and the counters are summed. With one generator this
    /// is [`Self::sample`].
    pub fn sample_parallel<R: Draw>(&mut self, rngs: &mut [R], count: u64) {
        if let [rng] = rngs {
            return self.sample(rng, count);
        }
        let streams = rngs.len() as u64;
        let share = |x: u64, t: u64| (x + streams - 1 - t) / streams;
        let (from, to) = (self.samples, self.samples + count);
        let players = self.players;
        let blank: Vec<Step<A>> = self
            .steps
            .iter()
            .map(|s| Step { tested: 0, passed: 0, rank_sum: [0; 13], rank_count: [[0; 5]; 13], ..s.clone() })
            .collect();
        let counted: Vec<Vec<Step<A>>> = std::thread::scope(|scope| {
            let handles: Vec<_> = rngs
                .iter_mut()
                .enumerate()
                .map(|(t, rng)| {
                    let blank = &blank;
                    let samples = share(to, t as u64) - share(from, t as u64);
                    scope.spawn(move || {
                        // Counters and generator of this thread's own: the generators lie next to
                        // each other in memory, and threads writing there would slow each other down.
                        let mut steps = blank.clone();
                        let mut own = rng.clone();
                        sample_steps(players, &mut steps, &mut own, samples);
                        *rng = own;
                        steps
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("a sampling thread panicked")).collect()
        });
        for steps in &counted {
            for (total, step) in self.steps.iter_mut().zip(steps) {
                total.tested += step.tested;
                total.passed += step.passed;
                for rank in 0..13 {
                    total.rank_sum[rank] += step.rank_sum[rank];
                    for k in 0..5 {
                        total.rank_count[rank][k] += step.rank_count[rank][k];
                    }
                }
            }
        }
        self.samples = to;
    }
}

/// `count` samples of one generator, counted into `steps`.
fn sample_steps<A: Seat, R: Draw>(players: usize, steps: &mut [Step<A>], rng: &mut R, count: u64) {
    let table = combos();
    let mut hands = vec![0; players];
    // `Dealer.m1771_a`.
    let deal = |rng: &mut R, dead: &mut u64| {
        let combo = loop {
            let c = rng.below(NUM_COMBOS as u32) as usize;
            if table.cards[c] & *dead == 0 {
                break c;
            }
        };
        *dead |= table.cards[combo];
        combo
    };
    // Everybody holds cards: those who act on the line in the order they act, then the rest.
    let mut order: Vec<usize> = Vec::with_capacity(players);
    for seat in steps.iter().map(|s| usize::from(s.action.seat())).chain(0..players) {
        if !order.contains(&seat) {
            order.push(seat);
        }
    }
    for _ in 0..count {
        let mut dead = 0u64;
        for &seat in &order {
            hands[seat] = deal(rng, &mut dead);
        }
        for step in steps.iter_mut() {
            let frequency = step.strategy[table.class[hands[usize::from(step.action.seat())]] as usize];
            // Not `frequency > 0`: HRC tests `!= 0`, and draws no number for 0 or 1.
            let plays = frequency != 0.0 && (frequency == 1.0 || rng.next_double() < frequency);
            step.tested += 1;
            if !plays {
                break;
            }
            step.passed += 1;
            let unknown = !dead;
            for rank in 0..13 {
                let left = ((unknown >> (4 * rank)) & 15).count_ones() as usize;
                step.rank_count[rank][left] += 1;
                step.rank_sum[rank] += left as u64;
            }
        }
    }
}
