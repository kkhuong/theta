//! The safe Rust twin of the preflop Monte Carlo kernel: the kernel's operations, in its order, in plain Rust (no
//! `unsafe`, checked indexes). It is the kernel's specification: Metal's and CubeCL's logs must equal this one's entry for
//! entry, bit for bit (`mc_gpu::tests`), and it runs on any machine.
//!
//! Written the way the kernels are: 32-bit integers and f32 only (no u64, no recursion: an explicit stack), the same
//! counter-based random stream per deal, the same lowbias32 mixing, the same order of draws.
//!
//! One deal (`walk_deal`), as `McSolver::iterate`: deal the hole cards and the board; `walk_all` down a sampled line,
//! `walk_one` for every other action of each decision on it (see `mc.rs`); every update becomes a log entry.

use theta_runtime::error::Error;
use super::*;

/// lowbias32 (Chris Wellons): a bijection on u32 with good avalanche; the whole generator is this and a counter.
#[inline]
pub fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// The stream of one deal: `key` and a counter, which starts anywhere: 64 bits say which deal it is. (Until 2026-12-24 the
/// counter started at 0, so there were 2^32 deals in all and a run of 100 million repeated about 1.2 million of them.)
#[derive(Clone, Copy, Debug)]
pub struct Stream {
    pub key: u32,
    pub ctr: u32,
}

impl Stream {
    /// The stream of deal `deal` of a launch keyed `key`: distinct for every deal (`mix` is a bijection).
    #[inline]
    pub fn of_deal(key: [u32; 2], deal: u32) -> Stream {
        Stream {
            key: mix(key[0] ^ mix(deal ^ key[1])),
            ctr: mix(key[1] ^ mix(deal ^ key[0] ^ 0xA511_E9B3)),
        }
    }

    /// The deal's second stream (the extra runouts' boards), from the first one's start.
    #[inline]
    pub fn second(self) -> Stream {
        Stream {
            key: mix(self.key ^ 0xC2B2_AE35),
            ctr: mix(self.ctr ^ 0x27D4_EB2F),
        }
    }

    #[inline]
    pub fn word(&mut self) -> u32 {
        self.ctr = self.ctr.wrapping_add(0x9E37_79B9);
        mix(self.key ^ mix(self.ctr))
    }

    /// Uniform in `[0, 1)` with 24 bits.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.word() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform in `0..n` for `n < 65536`: the high word of `x * n`, worked out in 32 bits (exactly `x * n >> 32`).
    #[inline]
    pub fn below(&mut self, n: u32) -> u32 {
        let x = self.word();
        (((x >> 16) * n) + (((x & 0xFFFF) * n) >> 16)) >> 16
    }
}

/// A set of cards 0..52 as two words.
#[derive(Clone, Copy, Debug, Default)]
struct Cards {
    lo: u32,
    hi: u32,
}

impl Cards {
    #[inline]
    fn has(&self, c: u32) -> bool {
        if c < 32 {
            (self.lo >> c) & 1 != 0
        } else {
            (self.hi >> (c - 32)) & 1 != 0
        }
    }

    #[inline]
    fn add(&mut self, c: u32) {
        if c < 32 {
            self.lo |= 1 << c;
        } else {
            self.hi |= 1 << (c - 32);
        }
    }
}

/// The seven-card evaluator on card indexes (`rank * 4 + suit`): `theta_cards::eval::evaluate` in 32-bit words. A
/// strength, 1..=7462.
pub fn strength7(cards: &[u32; 7], evtab: &[u32], hashoff: &[u32]) -> u32 {
    let table = |i: u32| (evtab[(i >> 1) as usize] >> ((i & 1) * 16)) & 0xFFFF;
    let mut suit = [0u32; 4];
    let mut suits = [0u32; 4];
    let mut cnt = [0u32; 13];
    for &c in cards {
        suit[(c & 3) as usize] |= 1 << (c >> 2);
        suits[(c & 3) as usize] += 1;
        cnt[(c >> 2) as usize] += 1;
    }
    for s in 0..4 {
        if suits[s] >= 5 {
            // The CPU compresses the suit's rank bits (every fourth bit of 52) into 13 adjacent ones; rank r lands on bit
            // 4r mod 13.
            let mut r = 0u32;
            for rank in 0..13u32 {
                if (suit[s] >> rank) & 1 != 0 {
                    r |= 1 << ((4 * rank) % 13);
                }
            }
            return table(111_541 ^ r);
        }
    }
    // The 4-bit count of each rank, as two words (ranks 0..8, then 8..13), and the quads' signature.
    let (mut clo, mut chi, mut xlo, mut xhi) = (0u32, 0u32, 0u32, 0u32);
    let mut quads = false;
    for r in 0..13u32 {
        let v = cnt[r as usize];
        let (at, lowword) = if r < 8 {
            (4 * r, true)
        } else {
            (4 * (r - 8), false)
        };
        if lowword {
            clo |= v << at;
        } else {
            chi |= v << at;
        }
        // x: bit 4r for one to three cards of the rank, bit 4r + 1 for four.
        let bits = if v == 4 {
            quads = true;
            2
        } else if v > 0 {
            1
        } else {
            0
        };
        if lowword {
            xlo |= bits << at;
        } else {
            xhi |= bits << at;
        }
    }
    let sig = if quads {
        let y = xlo | (xlo >> 26) | (xhi << 6);
        ((!y) & 0x1FF_FFFF) >> 1
    } else {
        (clo | (clo >> 26) | (chi << 6)) & 0xFF_FFFF
    };
    table(sig ^ hashoff[((sig >> 18) & 63) as usize])
}

/// The log of one launch while it is built (the kernel's atomic counter and array).
struct Log {
    entries: Vec<u32>,
    count: u32,
    capacity: u32,
    stride: usize,
}

const ALL: u32 = 0;
const ONE: u32 = 1;
const ENTER: u32 = 0;
const LOOP: u32 = 1;

/// The twin as a backend.
#[derive(Default)]
pub struct Reference;

impl Backend for Reference {
    fn name(&self) -> String {
        "safe Rust reference twin (CPU)".into()
    }

    fn prepare(&mut self, plan: &Plan) -> Result<(), Error> {
        plan.check()
    }

    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, Error> {
        bounds::Proven::of(plan)?.admit(plan, snap, launch)?;
        Ok(run(plan, snap, launch))
    }
}

/// A launch: every deal of it, in order.
pub fn run(plan: &Plan, snap: &Snapshot, launch: &Launch) -> BatchOut {
    let mut log = Log {
        entries: Vec::new(),
        count: 0,
        capacity: launch.capacity,
        stride: plan.stride(),
    };
    let mut ev = vec![0f32; launch.deals as usize * plan.seats];
    let mut fault = 0;
    for deal in 0..launch.deals {
        let at = deal as usize * plan.seats;
        fault |= walk_deal(
            plan,
            snap,
            Stream::of_deal(launch.key, deal),
            deal,
            &mut ev[at..at + plan.seats],
            &mut log,
        );
    }
    if log.count > log.capacity {
        fault |= FAULT_LOG;
    }
    BatchOut {
        ev,
        count: log.count,
        entries: log.entries,
        fault,
    }
}

/// The per-deal state of the walk.
struct Walk<'a> {
    plan: &'a Plan,
    rng: Stream,
    rng2: Stream,
    hands: [u32; MAX_SEATS],
    board: [u32; 5],
    /// Strengths on the dealt board per seat (`NONE`: not evaluated yet).
    main: [u32; MAX_SEATS],
    /// The extra boards (5 cards each), drawn on first use, and the strengths on them (`k * seats + seat`).
    extra_drawn: bool,
    extra: [u32; 5 * (MAX_RUNOUTS as usize - 1)],
    extra_str: [u32; MAX_SEATS * (MAX_RUNOUTS as usize - 1)],
    /// Fault bits of the extra boards' draws.
    fault: u32,
}

impl Walk<'_> {
    /// Strength of `seat` with the hole cards of its combo on `board` (the dealt one or an extra one).
    fn strength(&self, seat: usize, board: &[u32]) -> u32 {
        let c = self.hands[seat] as usize;
        let cards = [
            self.plan.combos[3 * c],
            self.plan.combos[3 * c + 1],
            board[0],
            board[1],
            board[2],
            board[3],
            board[4],
        ];
        strength7(&cards, &self.plan.evtab, &self.plan.hashoff)
    }

    /// The outcome of the showdown at end `node` over strengths `str_of` (per seat), as `End::outcome`.
    fn outcome(&self, node: usize, str_of: &dyn Fn(usize) -> u32) -> usize {
        let w = &self.plan.nodes[node * NODE_STRIDE..(node + 1) * NODE_STRIDE];
        let (k, off) = (w[1] as usize, w[2] as usize);
        if k < 2 {
            return 0;
        }
        let (players, order) = (
            &self.plan.ends[off..off + k],
            &self.plan.ends[off + k..off + 2 * k],
        );
        let mut index = 0usize;
        let mut best = str_of(players[order[0] as usize] as usize);
        for i in 1..k {
            let mine = str_of(players[order[i] as usize] as usize);
            index = index * 3
                + if mine > best {
                    2
                } else if mine == best {
                    1
                } else {
                    0
                };
            if mine > best {
                best = mine;
            }
        }
        index
    }

    /// The outcome of end `node` on the dealt board (strengths evaluated on first need, once per deal each).
    fn main_outcome(&mut self, node: usize) -> usize {
        let w = &self.plan.nodes[node * NODE_STRIDE..(node + 1) * NODE_STRIDE];
        let (k, off) = (w[1] as usize, w[2] as usize);
        if k < 2 {
            return 0;
        }
        for i in 0..k {
            let p = self.plan.ends[off + i] as usize;
            if self.main[p] == NONE {
                self.main[p] = self.strength(p, &self.board);
            }
        }
        let main = self.main;
        self.outcome(node, &|s| main[s])
    }

    /// Draws the extra boards: the cards nobody holds, five each, from the deal's second stream.
    fn draw_extra(&mut self) {
        let mut used = Cards::default();
        for seat in 0..self.plan.seats {
            let c = self.hands[seat] as usize;
            used.add(self.plan.combos[3 * c]);
            used.add(self.plan.combos[3 * c + 1]);
        }
        let mut fault = 0;
        for k in 0..self.plan.runouts as usize - 1 {
            let (board, bad) = draw_board(&mut self.rng2, used);
            fault |= bad;
            self.extra[5 * k..5 * k + 5].copy_from_slice(&board);
            for seat in 0..self.plan.seats {
                self.extra_str[k * self.plan.seats + seat] = NONE;
            }
        }
        self.extra_drawn = true;
        self.fault |= fault;
    }

    /// `player`'s share at end `node` whose dealt-board outcome is `out`: the mean over the dealt board and the extra
    /// ones (`McSolver::showdown`).
    fn equity(&mut self, node: usize, out: usize, player: usize) -> f32 {
        let w = &self.plan.nodes[node * NODE_STRIDE..(node + 1) * NODE_STRIDE];
        let (k, off, eq) = (w[1] as usize, w[2] as usize, w[3] as usize);
        let seats = self.plan.seats;
        let first = self.plan.eq[eq + out * seats + player];
        if self.plan.runouts < 2 || k < 2 {
            return first;
        }
        if !self.extra_drawn {
            self.draw_extra();
        }
        let mut sum = first;
        for b in 0..self.plan.runouts as usize - 1 {
            for i in 0..k {
                let p = self.plan.ends[off + i] as usize;
                if self.extra_str[b * seats + p] == NONE {
                    let board: [u32; 5] = std::array::from_fn(|j| self.extra[5 * b + j]);
                    self.extra_str[b * seats + p] = self.strength(p, &board);
                }
            }
            let strengths: Vec<u32> = self.extra_str[b * seats..(b + 1) * seats].to_vec();
            let o = self.outcome(node, &|s| strengths[s]);
            sum += self.plan.eq[eq + o * seats + player];
        }
        sum * self.plan.inv_runouts
    }
}

/// A free card from `rng`: the drawn one, or after [`DEAL_TRIES`] misses the first free one with the fault flag.
fn draw_card(rng: &mut Stream, taken: &Cards) -> (u32, bool) {
    for _ in 0..DEAL_TRIES {
        let c = rng.below(52);
        if !taken.has(c) {
            return (c, false);
        }
    }
    let first = (0..52).find(|&c| !taken.has(c)).unwrap_or(0);
    (first, true)
}

/// Five free cards for an extra board beside `used`, and the fault bits ([`FAULT_DEAL`]).
fn draw_board(rng: &mut Stream, mut used: Cards) -> ([u32; 5], u32) {
    let mut fault = 0;
    let board = std::array::from_fn(|_| {
        let (card, bad) = draw_card(rng, &used);
        used.add(card);
        if bad {
            fault |= FAULT_DEAL;
        }
        card
    });
    (board, fault)
}

/// The weights of the current strategy of a decision (regret matching, `match_regrets`) and their total:
/// `w[a] = max(regret, 0)`, or the fallbacks the CPU engine uses when no regret is positive.
fn weights(r: &[f32], never_first: bool, w: &mut [f32]) -> f32 {
    let n = r.len();
    let first = usize::from(never_first);
    let mut total = 0f32;
    for a in 0..n {
        w[a] = if a < first { 0.0 } else { r[a].max(0.0) };
        total += w[a];
    }
    if total > 0.0 {
        return total;
    }
    if !never_first {
        w[..n].fill(1.0);
        return n as f32;
    }
    w[..n].fill(0.0);
    if n == 2 {
        w[1] = 1.0;
        1.0
    } else if n == 3 && r[1] == r[2] {
        w[1] = 1.0;
        w[2] = 1.0;
        2.0
    } else {
        let mut best = 1;
        for a in 2..n {
            if r[a] > r[best] {
                best = a;
            }
        }
        w[best] = 1.0;
        1.0
    }
}

/// `McSolver::sample`: an exploration draw, a sure action without a draw, else one draw against the cumulative weights.
fn sample(plan: &Plan, rng: &mut Stream, pexp: f32, w: &[f32], total: f32) -> usize {
    let n = w.len();
    if plan.sampling != PLAIN {
        let u = rng.unit();
        if u < pexp {
            return rng.below(n as u32) as usize;
        }
    }
    let (mut positive, mut last) = (0, 0);
    for (a, &x) in w.iter().enumerate() {
        if x > 0.0 {
            positive += 1;
            last = a;
        }
    }
    if positive == 1 {
        return last;
    }
    let t = rng.unit() * total;
    let mut cum = 0f32;
    for (a, &x) in w.iter().enumerate() {
        cum += x;
        if x > 0.0 && t < cum {
            return a;
        }
    }
    last
}

/// Appends one entry (the kernel: `slot = atomic_add(count, 1)`, written only below the capacity).
#[allow(clippy::too_many_arguments)]
fn push(
    log: &mut Log,
    node: usize,
    deal: u32,
    class: u32,
    kind: u32,
    n: usize,
    w: &[f32],
    vals: &[f32],
) {
    let slot = log.count;
    log.count += 1;
    if slot >= log.capacity {
        return;
    }
    let at = log.entries.len();
    log.entries.resize(at + log.stride, 0);
    let e = &mut log.entries[at..];
    e[0] = node as u32;
    e[1] = deal;
    e[2] = class | (kind << 16);
    let amax = (log.stride - 3) / 2;
    for a in 0..n {
        e[3 + a] = w[a].to_bits();
        e[3 + amax + a] = vals[a].to_bits();
    }
}

/// One deal: dealt, walked, logged. Returns the fault bits.
fn walk_deal(
    plan: &Plan,
    snap: &Snapshot,
    rng: Stream,
    deal: u32,
    ev: &mut [f32],
    log: &mut Log,
) -> u32 {
    let seats = plan.seats;
    let amax = plan.amax;
    let mut fault = 0;
    let mut walk = Walk {
        plan,
        rng,
        rng2: rng.second(),
        hands: [0; MAX_SEATS],
        board: [0; 5],
        main: [NONE; MAX_SEATS],
        extra_drawn: false,
        extra: [0; 5 * (MAX_RUNOUTS as usize - 1)],
        extra_str: [NONE; MAX_SEATS * (MAX_RUNOUTS as usize - 1)],
        fault: 0,
    };
    // Deal: hole cards (a combo free of the cards taken so far), then the board.
    let mut taken = Cards::default();
    for seat in 0..seats {
        let mut chosen = NONE;
        for _ in 0..DEAL_TRIES {
            let c = walk.rng.below(COMBOS as u32);
            let (a, b) = (plan.combos[3 * c as usize], plan.combos[3 * c as usize + 1]);
            if !taken.has(a) && !taken.has(b) {
                chosen = c;
                break;
            }
        }
        if chosen == NONE {
            fault |= FAULT_DEAL;
            chosen = (0..COMBOS as u32)
                .find(|&c| {
                    !taken.has(plan.combos[3 * c as usize])
                        && !taken.has(plan.combos[3 * c as usize + 1])
                })
                .unwrap_or(0);
        }
        walk.hands[seat] = chosen;
        taken.add(plan.combos[3 * chosen as usize]);
        taken.add(plan.combos[3 * chosen as usize + 1]);
    }
    for j in 0..5 {
        let (card, bad) = draw_card(&mut walk.rng, &taken);
        if bad {
            fault |= FAULT_DEAL;
        }
        taken.add(card);
        walk.board[j] = card;
    }
    let class_of = |walk: &Walk, seat: usize| plan.combos[3 * walk.hands[seat] as usize + 2];

    // The explicit stack.
    let d = plan.dmax;
    let mut st_node = vec![0usize; d];
    let mut st_kind = vec![0u32; d];
    let mut st_player = vec![0usize; d];
    let mut st_own = vec![0u32; d];
    let mut st_sampled = vec![0usize; d];
    let mut st_a = vec![0usize; d];
    let mut st_state = vec![0u32; d];
    let mut st_ren = vec![0usize; d];
    let mut st_rout = vec![0usize; d];
    let mut st_class = vec![0u32; d];
    let mut w = vec![0f32; d * amax];
    let mut vals = vec![0f32; d * amax];
    let (mut ret_val, mut ret_kind, mut r_end, mut r_out) = (0f32, ALL, 0usize, 0usize);

    st_node[0] = 0;
    st_kind[0] = ALL;
    st_state[0] = ENTER;
    let mut sp = 1usize;
    while sp > 0 && fault & FAULT_STACK == 0 {
        let t = sp - 1;
        let node = st_node[t];
        let nw = &plan.nodes[node * NODE_STRIDE..(node + 1) * NODE_STRIDE];
        let returned = if st_state[t] == ENTER && nw[0] & 0xFF == END {
            let out = walk.main_outcome(node);
            if st_kind[t] == ALL {
                r_end = node;
                r_out = out;
                ret_kind = ALL;
            } else {
                ret_val = walk.equity(node, out, st_player[t]);
                ret_kind = ONE;
            }
            true
        } else {
            let n = (nw[1] & 0xFF) as usize;
            let actor = (nw[1] >> 8) as usize;
            let kids = nw[2] as usize;
            if st_state[t] == ENTER {
                let class = class_of(&walk, actor);
                // A nodelocked decision's rows are its strategy, then how often the class is explored.
                let given = nw[0] & FLAG_GIVEN != 0;
                let base = nw[3] as usize + class as usize * (n + usize::from(given));
                let pexp = if given {
                    snap.regrets[base + n]
                } else {
                    snap.pexp[node]
                };
                let total = weights(
                    &snap.regrets[base..base + n],
                    nw[0] & FLAG_FOLD_DESPITE_CHECK != 0,
                    &mut w[t * amax..t * amax + n],
                );
                let sampled = sample(plan, &mut walk.rng, pexp, &w[t * amax..t * amax + n], total);
                st_class[t] = class;
                st_sampled[t] = sampled;
                st_a[t] = 0;
                if st_kind[t] == ALL {
                    st_state[t] = LOOP;
                } else if actor == st_player[t] {
                    let prune = plan.sampling == PRUNED && walk.rng.below(2 + st_own[t]) == 0;
                    if prune {
                        st_own[t] += 1;
                        st_node[t] = plan.kids[kids + sampled] as usize;
                    } else {
                        st_state[t] = LOOP;
                    }
                } else {
                    st_node[t] = plan.kids[kids + sampled] as usize;
                }
                false
            } else if st_a[t] == n {
                // Done with the actions: the update, and the return.
                push(
                    log,
                    node,
                    deal,
                    st_class[t],
                    st_kind[t],
                    n,
                    &w[t * amax..t * amax + n],
                    &vals[t * amax..t * amax + n],
                );
                if st_kind[t] == ALL {
                    r_end = st_ren[t];
                    r_out = st_rout[t];
                    ret_kind = ALL;
                } else {
                    ret_val = vals[t * amax + st_sampled[t]];
                    ret_kind = ONE;
                }
                true
            } else {
                // The next action's value: a child frame.
                let a = st_a[t];
                let (kind, player, own) = if st_kind[t] == ALL {
                    if a == st_sampled[t]
                        || (a == 0 && nw[0] & FLAG_CHECK_CONTINUES != 0 && walk.rng.unit() < 0.01)
                    {
                        (ALL, 0, 0)
                    } else {
                        (ONE, actor, 0)
                    }
                } else {
                    (ONE, st_player[t], st_own[t])
                };
                if sp >= d {
                    fault |= FAULT_STACK;
                } else {
                    st_node[sp] = plan.kids[kids + a] as usize;
                    st_kind[sp] = kind;
                    st_player[sp] = player;
                    st_own[sp] = own;
                    st_state[sp] = ENTER;
                    sp += 1;
                }
                false
            }
        };
        if returned {
            sp -= 1;
            if sp > 0 {
                // Deliver the value to the parent's pending action.
                let p = sp - 1;
                let pw = &plan.nodes[st_node[p] * NODE_STRIDE..(st_node[p] + 1) * NODE_STRIDE];
                let a = st_a[p];
                let value = if ret_kind == ALL {
                    if a == st_sampled[p] {
                        st_ren[p] = r_end;
                        st_rout[p] = r_out;
                    }
                    walk.equity(r_end, r_out, (pw[1] >> 8) as usize)
                } else {
                    ret_val
                };
                vals[p * amax + a] = value;
                st_a[p] = a + 1;
            }
        }
    }
    for (seat, e) in ev.iter_mut().enumerate() {
        *e = if fault & FAULT_STACK == 0 {
            walk.equity(r_end, r_out, seat)
        } else {
            0.0
        };
    }
    fault | walk.fault
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernels raise the dealing flag from the extra boards' draws too (`draw_extra` in mc.metal and the CubeCL
    /// kernel); until 2026-12-23 the twin dropped it there. A real deal never gets there, so the draw is tried on a deck
    /// with no card left, and with five.
    #[test]
    fn an_extra_board_that_cannot_be_dealt_raises_the_flag() {
        let mut rng = Stream { key: 1, ctr: 0 };
        let deck = |left: u32| {
            let mut used = Cards::default();
            (left..52).for_each(|c| used.add(c));
            used
        };
        assert_eq!(draw_board(&mut rng, deck(0)).1, FAULT_DEAL);
        assert_eq!(draw_board(&mut rng, deck(4)).1, FAULT_DEAL);
        let (mut board, fault) = draw_board(&mut rng, deck(30));
        board.sort_unstable();
        assert_eq!(fault, 0);
        assert!(board.windows(2).all(|w| w[0] < w[1]) && board[4] < 30);
    }
}
