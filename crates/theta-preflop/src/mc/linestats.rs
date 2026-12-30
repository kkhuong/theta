//! HRC's "Line EV Sampling" of a decision of a solved hand (the panel
//! `C_V_` of its node dialog): hands that reach the decision are dealt and
//! played out, and for every action of the decision the panel shows how
//! often it is taken and what each player's result is, plus statistics of
//! the lines played ("PFR", "CBet", "Probe", ..; HRC marks them
//! experimental).
//!
//! * [`LineStats`] and [`PlayerStats`] are the counters (`LineStatsCollector`,
//!   `PlayerLineStats`, `FrequencyCounter`), fed one played hand at a time.
//! * [`Summary`] is the running mean, extremes and deviation of a result
//!   (Commons Math's `SummaryStatistics`, same recurrences).
//! * [`LineSampler`] does the dealing and playing of the panel's worker
//!   threads, on one thread with one generator.
//!
//! In HRC mode ([`crate::compat`]) the counters mean what HRC's mean, which
//! is not the usual:
//!
//! * "PFR" counts hands in which the player raised on any street, "VPIP"
//!   those with a raise or a call on any street; both over the hands in
//!   which the player acted at all.
//! * A hand "goes to showdown" when at least two of the players who acted
//!   did not fold. "WTSD" is that over the hands in which the player saw
//!   the flop, which again means: acted on the flop or later, or showdown.
//! * The action at the sampled decision is the first whose frequency
//!   exceeds what is left of the random number, every later one the first
//!   at which the running sum reaches it ([`super::playout`]).
//!
//! Fixed (the default), the usual definitions:
//!
//! * "PFR": hands with a raise by the player before the flop, "VPIP": with a
//!   raise or a call before the flop; both over the hands in which the
//!   player had a decision before the flop (none in a postflop calculation,
//!   which has no preflop: NaN).
//! * "WTSD": went to showdown when he saw the flop. A player saw the flop if
//!   he did not fold before it and at least two players were left when it
//!   came, all-in players and players without a decision included; he went
//!   to showdown if he never folded and at least two players were left at
//!   the end (the board is then dealt out).
//! * Every action, the sampled decision's too, is drawn by the running sum.
//! * "AF" is raises over calls after the flop, "AFq" the share of streets
//!   seen on which the player raised.
//! * "CBet": the player raised last on the street before (preflop: any
//!   last raiser; later: only an unbroken run of continuation bets) and now
//!   acts; counted as a bet or as none for every action of that player on
//!   the street until a bet. "Fold CBet": the reply to such a bet when it
//!   is the only raise of the street so far. "Check-Raise": the first
//!   action of a player after checking on the same street, a raise or not.
//!   "Donk": first to put money in on a street while the last raiser, of
//!   this or the previous street, has not checked. "Probe": the same
//!   against a continuation bettor of two streets before.

use super::branch::{Branch, NoDeal, NEVER_FITS};
use super::playout::play;
use super::ranges::{deal_board_around, RangeDealer, Subtree};
use super::{combos, Deal, McSolver, NodeKind, Rng};
use crate::betting::{Action, ActionKind, Compat};
use crate::cards::CardSet;
use crate::hands::NUM_CLASSES;

/// How often something happened out of the times it could (`FrequencyCounter`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Frequency {
    pub yes: u64,
    pub no: u64,
}

impl Frequency {
    fn add(&mut self, happened: bool) {
        if happened {
            self.yes += 1;
        } else {
            self.no += 1;
        }
    }

    fn merge(&mut self, other: &Frequency) {
        self.yes += other.yes;
        self.no += other.no;
    }

    /// The share; NaN without any occasion (`m93_a`).
    pub fn share(&self) -> f64 {
        let total = self.yes as f64 + self.no as f64;
        if total == 0.0 {
            f64::NAN
        } else {
            self.yes as f64 / total
        }
    }

    /// The share over several counters, e.g. the three streets (`m97_a`).
    pub fn share_of(counters: &[Frequency]) -> f64 {
        let yes: f64 = counters.iter().map(|c| c.yes as f64).sum();
        let total: f64 = counters.iter().map(|c| (c.yes + c.no) as f64).sum();
        if total == 0.0 {
            f64::NAN
        } else {
            yes / total
        }
    }
}

/// The counters of one player (`PlayerLineStats`). Arrays are per street
/// after the flop: flop, turn, river.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerStats {
    pub raises: [u64; 3],
    pub calls: [u64; 3],
    pub folds: [u64; 3],
    pub checks: [u64; 3],
    /// Hands with a raise or call by the player.
    pub vpip: u64,
    /// Hands with a raise by the player.
    pub pfr: u64,
    /// Hands in which the player acted.
    pub hands: u64,
    /// Hands in which the player got to each street.
    pub seen: [u64; 3],
    /// Hands in which the player raised on each street.
    pub aggressive: [u64; 3],
    pub showdowns: u64,
    /// Fixed mode: hands in which the player had a decision before the flop.
    pub preflop_hands: u64,
    /// Fixed mode: hands in which the player saw the flop.
    pub saw_flop: u64,
    pub cbet: [Frequency; 3],
    pub fold_to_cbet: [Frequency; 3],
    pub check_raise: [Frequency; 3],
    pub donk: [Frequency; 3],
    pub probe: [Frequency; 3],
    /// The hand's mode: HRC's counts or the fixed ones (fixed by default).
    pub compat: Compat,
}

fn ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator == 0.0 {
        f64::NAN
    } else {
        numerator / denominator
    }
}

impl PlayerStats {
    /// One hand (`m74_a`); `player` is the seat these counters belong to.
    /// `acted` and `folded` are the seats with an action and with a fold in
    /// the hand, a bit each. Nothing is allocated here: this runs for every
    /// player of every sampled hand.
    fn add(&mut self, player: u8, actions: &[Action], acted: u64, folded: u64, players: usize, folded_preflop: u64) {
        let mine = || actions.iter().filter(move |a| a.player == player);
        for a in mine().filter(|a| a.street > 0) {
            let street = usize::from(a.street) - 1;
            match a.kind {
                ActionKind::Fold => self.folds[street] += 1,
                ActionKind::Check => self.checks[street] += 1,
                ActionKind::Call => self.calls[street] += 1,
                ActionKind::Raise => self.raises[street] += 1,
            }
        }
        let bit = 1u64 << player;
        let everybody = if players >= 64 { u64::MAX } else { (1u64 << players) - 1 };
        let hrc = self.compat.is_hrc();
        let showdown = if hrc {
            (acted & !folded).count_ones() >= 2 && folded & bit == 0
        } else {
            (everybody & !folded).count_ones() >= 2 && folded & bit == 0
        };
        let last = if showdown { 3 } else { mine().last().map_or(0, |a| usize::from(a.street)) };
        for street in 0..3 {
            if last > street {
                self.seen[street] += 1;
            }
            if mine().any(|a| usize::from(a.street) == street + 1 && a.kind == ActionKind::Raise) {
                self.aggressive[street] += 1;
            }
        }
        if showdown {
            self.showdowns += 1;
        }
        if !hrc {
            if folded_preflop & bit == 0 && (everybody & !folded_preflop).count_ones() >= 2 {
                self.saw_flop += 1;
            }
            if mine().any(|a| a.street == 0) {
                self.preflop_hands += 1;
                if mine().any(|a| a.street == 0 && a.kind == ActionKind::Raise) {
                    self.pfr += 1;
                    self.vpip += 1;
                } else if mine().any(|a| a.street == 0 && a.kind == ActionKind::Call) {
                    self.vpip += 1;
                }
            }
            if mine().next().is_some() {
                self.hands += 1;
            }
        } else if mine().next().is_some() {
            if mine().any(|a| a.kind == ActionKind::Raise) {
                self.pfr += 1;
                self.vpip += 1;
            } else if mine().any(|a| a.kind == ActionKind::Call) {
                self.vpip += 1;
            }
            self.hands += 1;
        }
    }

    /// Adds the counters of other hands.
    fn merge(&mut self, other: &PlayerStats) {
        for s in 0..3 {
            self.raises[s] += other.raises[s];
            self.calls[s] += other.calls[s];
            self.folds[s] += other.folds[s];
            self.checks[s] += other.checks[s];
            self.seen[s] += other.seen[s];
            self.aggressive[s] += other.aggressive[s];
            self.cbet[s].merge(&other.cbet[s]);
            self.fold_to_cbet[s].merge(&other.fold_to_cbet[s]);
            self.check_raise[s].merge(&other.check_raise[s]);
            self.donk[s].merge(&other.donk[s]);
            self.probe[s].merge(&other.probe[s]);
        }
        self.vpip += other.vpip;
        self.pfr += other.pfr;
        self.hands += other.hands;
        self.showdowns += other.showdowns;
        self.preflop_hands += other.preflop_hands;
        self.saw_flop += other.saw_flop;
    }

    /// Hands PFR and VPIP are counted over: those in which the player acted (HRC), or had a
    /// decision before the flop (fixed).
    fn pf_hands(&self) -> u64 {
        if self.compat.is_hrc() { self.hands } else { self.preflop_hands }
    }

    pub fn pfr_share(&self) -> f64 {
        ratio(self.pfr as f64, self.pf_hands() as f64)
    }

    pub fn vpip_share(&self) -> f64 {
        ratio(self.vpip as f64, self.pf_hands() as f64)
    }

    /// Showdowns over hands that saw the flop.
    pub fn wtsd(&self) -> f64 {
        let saw = if self.compat.is_hrc() { self.seen[0] } else { self.saw_flop };
        ratio(self.showdowns as f64, saw as f64)
    }

    /// Raises over calls: on one street (1 to 3), or on all with `None` (`m70_a`, `m72_a`).
    pub fn aggression_factor(&self, street: Option<usize>) -> f64 {
        match street {
            None => ratio(self.raises.iter().sum::<u64>() as f64, self.calls.iter().sum::<u64>() as f64),
            Some(s) => ratio(self.raises[s - 1] as f64, self.calls[s - 1] as f64),
        }
    }

    /// Streets with a raise over streets seen (`m80_b`, `m81_b`).
    pub fn aggression_frequency(&self, street: Option<usize>) -> f64 {
        match street {
            None => ratio(self.aggressive.iter().sum::<u64>() as f64, self.seen.iter().sum::<u64>() as f64),
            Some(s) => ratio(self.aggressive[s - 1] as f64, self.seen[s - 1] as f64),
        }
    }
}

/// The counters of all players over the hands added (`LineStatsCollector`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineStats {
    pub players: Vec<PlayerStats>,
}

impl LineStats {
    /// Counters for `players` seats in mode `compat` (the hand's).
    pub fn new(players: usize, compat: Compat) -> Self {
        LineStats { players: vec![PlayerStats { compat, ..PlayerStats::default() }; players] }
    }

    /// Adds the counters of other hands (those of another thread).
    pub fn merge(&mut self, other: &LineStats) {
        for (mine, theirs) in self.players.iter_mut().zip(&other.players) {
            mine.merge(theirs);
        }
    }

    /// One played hand, as its actions from the start of the hand (`m129_a`).
    pub fn add(&mut self, actions: &[Action]) {
        let raise = |a: &Action| a.kind == ActionKind::Raise;
        let mut street = 0u8;
        // Raises on the current street so far.
        let mut raises = 0;
        let mut last_raise: Option<Action> = None;
        // The player whose bet a continuation bet continues.
        let mut aggressor: Option<Action> = None;
        // Players who checked on this street, and those whose reply after that is counted.
        let (mut checked, mut replied) = (0u64, 0u64);
        for a in actions {
            if a.street != street {
                street = a.street;
                raises = 0;
                checked = 0;
                replied = 0;
            }
            let bit = 1u64 << a.player;
            let me = usize::from(a.player);
            if a.kind == ActionKind::Check {
                checked |= bit;
            } else if checked & bit != 0 && replied & bit == 0 {
                // HRC indexes by `street - 1` and would fail before the flop, where nobody acts after a check.
                if street > 0 {
                    self.players[me].check_raise[usize::from(street) - 1].add(raise(a));
                }
                replied |= bit;
            }
            if street > 0 {
                let s = usize::from(street) - 1;
                if let Some(agg) = aggressor {
                    if agg.player == a.player && agg.street == street - 1 {
                        self.players[me].cbet[s].add(raise(a));
                        if raise(a) {
                            aggressor = Some(*a);
                        }
                    }
                }
                if let Some(agg) = aggressor {
                    if agg.player != a.player && raises == 1 && agg.street == street {
                        self.players[me].fold_to_cbet[s].add(a.kind == ActionKind::Fold);
                    }
                    if agg.player != a.player && raises == 0 && checked & (1u64 << agg.player) == 0 && i32::from(agg.street) == i32::from(street) - 2 {
                        self.players[me].probe[s].add(raise(a));
                    }
                }
                if let Some(lr) = last_raise {
                    if raises == 0 && lr.player != a.player && lr.street >= street - 1 && checked & (1u64 << lr.player) == 0 {
                        self.players[me].donk[s].add(raise(a));
                    }
                }
            }
            if raise(a) {
                if a.street == 0 {
                    aggressor = Some(*a);
                }
                if a.street > 0 && aggressor.is_some_and(|agg| agg.player != a.player) {
                    aggressor = None;
                }
                last_raise = Some(*a);
                raises += 1;
            }
        }
        let (mut acted, mut folded, mut folded_preflop) = (0u64, 0u64, 0u64);
        for a in actions {
            acted |= 1u64 << a.player;
            if a.kind == ActionKind::Fold {
                folded |= 1u64 << a.player;
                if a.street == 0 {
                    folded_preflop |= 1u64 << a.player;
                }
            }
        }
        let players = self.players.len();
        for (player, stats) in self.players.iter_mut().enumerate() {
            stats.add(player as u8, actions, acted, folded, players, folded_preflop);
        }
    }
}

/// Count, mean, extremes and standard deviation of the values added, by
/// the recurrences of Commons Math's `SummaryStatistics` (`FirstMoment`,
/// `SecondMoment`), so that results agree with HRC's to the last bit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub n: u64,
    m1: f64,
    m2: f64,
    min: f64,
    max: f64,
}

impl Default for Summary {
    fn default() -> Self {
        Summary { n: 0, m1: f64::NAN, m2: f64::NAN, min: f64::NAN, max: f64::NAN }
    }
}

impl Summary {
    pub fn add(&mut self, value: f64) {
        if self.n == 0 {
            self.m1 = 0.0;
            self.m2 = 0.0;
        }
        self.n += 1;
        let n = self.n as f64;
        let dev = value - self.m1;
        let n_dev = dev / n;
        self.m1 += n_dev;
        self.m2 += (n - 1.0) * dev * n_dev;
        // `Min` and `Max` start as NaN and take the first value.
        if value < self.min || self.min.is_nan() {
            self.min = value;
        }
        if value > self.max || self.max.is_nan() {
            self.max = value;
        }
    }

    /// Takes in the values of another summary (those of another thread):
    /// count, mean, extremes and deviation of both together. The sums are
    /// combined, not replayed, so the last digits can differ from adding
    /// the values one by one.
    pub fn merge(&mut self, other: &Summary) {
        if other.n == 0 {
            return;
        }
        if self.n == 0 {
            *self = *other;
            return;
        }
        let (a, b) = (self.n as f64, other.n as f64);
        let delta = other.m1 - self.m1;
        self.m2 += other.m2 + delta * delta * a * b / (a + b);
        self.m1 += delta * b / (a + b);
        self.n += other.n;
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }

    pub fn mean(&self) -> f64 {
        self.m1
    }

    pub fn min(&self) -> f64 {
        self.min
    }

    pub fn max(&self) -> f64 {
        self.max
    }

    /// Bias-corrected: NaN without values, 0 with one.
    pub fn standard_deviation(&self) -> f64 {
        match self.n {
            0 => f64::NAN,
            1 => 0.0,
            n => (self.m2 / (n as f64 - 1.0)).sqrt(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(street: u8, player: u8, kind: ActionKind) -> Action {
        Action { street, player, kind, amount: 0, all_in: false, grain: Default::default() }
    }

    #[test]
    fn continuation_bet_and_the_replies() {
        use ActionKind::*;
        // Seat 0 raises, seat 1 calls; on the flop 1 checks, 0 bets, 1 raises, 0 folds.
        let hand = [
            action(0, 0, Raise),
            action(0, 1, Call),
            action(1, 1, Check),
            action(1, 0, Raise),
            action(1, 1, Raise),
            action(1, 0, Fold),
        ];
        let mut stats = LineStats::new(2, Compat::Hrc);
        stats.add(&hand);
        let (a, b) = (&stats.players[0], &stats.players[1]);
        // The bet is a continuation bet; once it is raised nobody is the aggressor any more.
        assert_eq!(a.cbet[0], Frequency { yes: 1, no: 0 });
        // The caller's check is "no donk bet", the raise after it a check-raise and no fold to the bet.
        assert_eq!(b.donk[0], Frequency { yes: 0, no: 1 });
        assert_eq!(b.check_raise[0], Frequency { yes: 1, no: 0 });
        assert_eq!(b.fold_to_cbet[0], Frequency { yes: 0, no: 1 });
        assert_eq!((a.pfr, a.vpip, a.hands, a.showdowns), (1, 1, 1, 0));
        assert_eq!((b.pfr, b.vpip, b.hands), (1, 1, 1));
        assert_eq!((a.seen, b.seen), ([1, 0, 0], [1, 0, 0]));
        // One raise after the flop and no call: no aggression factor.
        assert!(b.aggression_factor(None).is_nan());
        assert_eq!(a.aggression_frequency(None), 1.0);
    }

    #[test]
    fn summary_follows_commons_math() {
        let mut s = Summary::default();
        assert!(s.mean().is_nan() && s.standard_deviation().is_nan());
        s.add(2.0);
        assert_eq!((s.mean(), s.standard_deviation(), s.min(), s.max()), (2.0, 0.0, 2.0, 2.0));
        s.add(4.0);
        s.add(9.0);
        assert_eq!((s.n, s.mean(), s.min(), s.max()), (3, 5.0, 2.0, 9.0));
        assert!((s.standard_deviation() - 13f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn merged_summaries_are_the_summary_of_all_values() {
        let values: Vec<f64> = (0..200).map(|i| ((i * 37 % 101) as f64).sqrt() - 4.0).collect();
        let mut all = Summary::default();
        values.iter().for_each(|&v| all.add(v));
        for split in [0, 1, 73, 200] {
            let (mut a, mut b) = (Summary::default(), Summary::default());
            values[..split].iter().for_each(|&v| a.add(v));
            values[split..].iter().for_each(|&v| b.add(v));
            a.merge(&b);
            assert_eq!((a.n, a.min(), a.max()), (all.n, all.min(), all.max()));
            assert!((a.mean() - all.mean()).abs() < 1e-12 && (a.standard_deviation() - all.standard_deviation()).abs() < 1e-12);
        }
    }
}

enum Dealing {
    /// A decision before the flop: ranges by hand class.
    Classes(Branch),
    /// A decision after the flop: ranges by combo on the board.
    Ranges(RangeDealer),
}

/// What the hands of one random stream add up to.
#[derive(Clone)]
struct Tally {
    /// Results per action and player, then over all actions: index
    /// `action * players + player`, with `action == actions` for the total.
    values: Vec<Summary>,
    overall: LineStats,
    by_action: Vec<LineStats>,
}

impl Tally {
    fn new(players: usize, actions: usize, compat: Compat) -> Self {
        Tally {
            values: vec![Summary::default(); (actions + 1) * players],
            overall: LineStats::new(players, compat),
            by_action: vec![LineStats::new(players, compat); actions],
        }
    }

    /// A copy for a thread to count in. Threads make their copies at the
    /// same time and the allocator may lay them side by side, the end of
    /// one list in the cache line where the next begins; lists that are
    /// written all the time then slow each other down. Room that is never
    /// used at the end of each keeps them apart.
    fn apart(&self) -> Tally {
        let players = |stats: &LineStats| LineStats { players: apart(&stats.players, 1) };
        Tally { values: apart(&self.values, 8), overall: players(&self.overall), by_action: self.by_action.iter().map(players).collect() }
    }

    fn merge(&mut self, other: &Tally) {
        for (mine, theirs) in self.values.iter_mut().zip(&other.values) {
            mine.merge(theirs);
        }
        self.overall.merge(&other.overall);
        for (mine, theirs) in self.by_action.iter_mut().zip(&other.by_action) {
            mine.merge(theirs);
        }
    }
}

/// A copy of a list with unused room for `spare` more elements, see [`Tally::apart`].
fn apart<T: Clone>(list: &[T], spare: usize) -> Vec<T> {
    let mut copy = Vec::with_capacity(list.len() + spare);
    copy.extend_from_slice(list);
    copy
}

/// One random stream with what it has sampled: the state of one of the
/// panel's worker threads.
struct Stream {
    rng: Rng,
    hands: Vec<usize>,
    tally: Tally,
}

/// What every stream reads.
struct Shared<'a> {
    solver: &'a McSolver,
    node: usize,
    dealing: Dealing,
    /// Given board cards, cumulative per street; empty without.
    boards: Vec<CardSet>,
    /// The decision's strategy per hand class (a decision before the flop)
    /// or per combo; `None` for a combo the board excludes.
    strategy: Vec<Option<Vec<f64>>>,
}

/// The sampling of the panel for one decision.
///
/// It starts with one random stream, which deals and plays every hand on
/// the calling thread. [`Self::add_stream`] adds streams: hand `i` then
/// belongs to stream `i % streams`, every stream runs on a thread of its
/// own, and the counters shown are the sums over the streams. What has been
/// sampled after `k` hands so depends on the generators and on the number
/// of streams only, not on how the hands were split into calls of
/// [`Self::sample`].
pub struct LineSampler<'a> {
    shared: Shared<'a>,
    streams: Vec<Stream>,
    /// Hands sampled so far, over all streams.
    done: u64,
    /// The sums over the streams, as of the last call of [`Self::sample`].
    values: Vec<Summary>,
    /// Line statistics over all hands, and over those of each action.
    pub overall: LineStats,
    pub by_action: Vec<LineStats>,
}

impl<'a> LineSampler<'a> {
    /// `boards`: cumulative board cards `[0, flop, ..]`, required up to the
    /// decision's street and otherwise optional; a postflop calculation's
    /// own board when `None`. `buckets(street, player)` is asked for the
    /// bucket of every combo on a street of the board (-1 for none) when
    /// the decision is after the flop.
    ///
    /// As in HRC a decision that some player never reaches cannot be sampled.
    pub fn new(
        solver: &'a McSolver,
        rng: Rng,
        node: usize,
        boards: Option<&[CardSet]>,
        buckets: &mut dyn FnMut(usize, usize) -> Result<Vec<i32>, String>,
    ) -> Result<Self, String> {
        let n = solver.setup.players();
        let d = solver.nodes.get(node).and_then(|n| n.decision()).ok_or_else(|| format!("node {node} is not a decision"))?;
        let boards: Vec<CardSet> = match (boards, solver.subtree()) {
            (Some(given), Some(own)) => {
                if given.len() < own.boards.len() || given.iter().zip(&own.boards).any(|(a, b)| a != b) {
                    return Err("the board must continue the board of the calculation".into());
                }
                given.to_vec()
            }
            (Some(given), None) => given.to_vec(),
            (None, Some(own)) => own.boards.clone(),
            (None, None) => Vec::new(),
        };
        // `C_V_.m38_a`: "Select a valid board".
        if d.street > 0 && boards.len() <= d.street {
            return Err(format!("the decision is on street {}: a board of at least {} cards is needed", d.street, d.street + 2));
        }
        let unreachable = "This line can't be reached, sampling is not available.";
        let (dealing, strategy) = if d.street == 0 {
            let branch = solver.class_branch(node).map_err(|_| unreachable.to_string())?;
            branch.check_fits(&[None], boards.last().copied().unwrap_or(0), &solver.seats())?;
            let strategy = (0..NUM_CLASSES).map(|class| Some(d.average(class))).collect();
            (Dealing::Classes(branch), strategy)
        } else {
            let mut ranges = Vec::with_capacity(n);
            for player in 0..n {
                let range = solver.reach_combos(node, player, &boards, buckets)?;
                // The panel tests the sum; the sampler needs a hand left on the decision's board.
                if range.iter().sum::<f64>() <= 0.0 {
                    return Err(unreachable.into());
                }
                ranges.push(Some(range));
            }
            let mask = boards[d.street];
            let dealer = RangeDealer::with_mask(Subtree { boards: boards.clone(), ranges }, n, mask, solver.setup.compat).map_err(|_| unreachable.to_string())?;
            // `ReachRanges.m1741_a`: the strategy of every combo that has a bucket.
            let strategy = buckets(d.street, d.actor)?.iter().map(|&b| (b >= 0).then(|| d.average(b as usize))).collect();
            (Dealing::Ranges(dealer), strategy)
        };
        let actions = d.children.len();
        let tally = Tally::new(n, actions, solver.setup.compat);
        Ok(LineSampler {
            shared: Shared { solver, node, dealing, boards, strategy },
            values: tally.values.clone(),
            overall: tally.overall.clone(),
            by_action: tally.by_action.clone(),
            streams: vec![Stream { rng, hands: vec![0; n], tally }],
            done: 0,
        })
    }

    /// `stop` is asked while hands that fit together are looked for ([`Branch::stop_when`]).
    ///
    /// [`Branch::stop_when`]: super::branch::Branch::stop_when
    pub fn stop_when(&mut self, stop: super::branch::Stop) {
        if let Dealing::Classes(branch) = &mut self.shared.dealing {
            branch.stop_when(stop);
        }
    }

    /// One more random stream, with its own generator, for one more thread.
    /// To be called before the first hand is sampled.
    pub fn add_stream(&mut self, rng: Rng) {
        let n = self.shared.solver.setup.players();
        self.streams.push(Stream { rng, hands: vec![0; n], tally: Tally::new(n, self.by_action.len(), self.shared.solver.setup.compat) });
    }

    /// The number of random streams, which is the number of threads [`Self::sample`] uses.
    pub fn streams(&self) -> usize {
        self.streams.len()
    }

    /// Deals and plays `count` more hands (the loop of the panel's workers):
    /// with one stream on the calling thread, with more on a thread each.
    /// Returns the number of hands: fewer than `count` when it was stopped
    /// ([`Self::stop_when`]); nothing is to be sampled after that.
    pub fn sample(&mut self, count: u64) -> Result<u64, String> {
        let streams = self.streams.len() as u64;
        // Hands below `x` that belong to stream `t`.
        let share = |x: u64, t: u64| (x + streams - 1 - t) / streams;
        let (from, to) = (self.done, self.done + count);
        let shared = &self.shared;
        let dealt: u64 = if streams == 1 {
            shared.run(&mut self.streams[0], count)?
        } else {
            let results: Vec<Result<u64, String>> = std::thread::scope(|scope| {
                let handles: Vec<_> = self
                    .streams
                    .iter_mut()
                    .enumerate()
                    .map(|(t, stream)| {
                        let hands = share(to, t as u64) - share(from, t as u64);
                        scope.spawn(move || {
                            // On copies made by this thread: the streams' own generators and counters
                            // lie next to each other in memory, and threads writing there would slow
                            // each other down.
                            let mut own = Stream { rng: stream.rng.clone(), hands: apart(&stream.hands, 16), tally: stream.tally.apart() };
                            let result = shared.run(&mut own, hands);
                            *stream = own;
                            result
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().expect("a sampling thread panicked")).collect()
            });
            results.into_iter().sum::<Result<u64, String>>()?
        };
        self.done = from + dealt;
        let mut total = self.streams[0].tally.clone();
        for stream in &self.streams[1..] {
            total.merge(&stream.tally);
        }
        self.values = total.values;
        self.overall = total.overall;
        self.by_action = total.by_action;
        Ok(dealt)
    }

    /// The decision sampled.
    pub fn node(&self) -> usize {
        self.shared.node
    }

    /// The given board cards, cumulative per street; empty without.
    pub fn boards(&self) -> &[CardSet] {
        &self.shared.boards
    }

    /// The results of `player` in the hands where `action` was taken; over
    /// all hands with `None`.
    pub fn result(&self, action: Option<usize>, player: usize) -> &Summary {
        let n = self.overall.players.len();
        let actions = self.by_action.len();
        &self.values[action.unwrap_or(actions) * n + player]
    }
}

/// The action taken at the sampled decision for the random number `r`. HRC: the first action
/// whose frequency exceeds what is left of `r` (the last if none), which is not the rule of every
/// later decision ([`super::playout`]: the first at which the running sum reaches `r`), so the
/// two differ when a frequency is hit exactly (`compat`: HRC mode). Fixed: the running sum, as everywhere.
pub fn sampled_action(strategy: &[f64], mut r: f64, compat: Compat) -> usize {
    if !compat.is_hrc() {
        return super::playout::choose(strategy, r);
    }
    for (a, &p) in strategy.iter().enumerate() {
        if p > r {
            return a;
        }
        r -= p;
    }
    strategy.len() - 1
}

impl Shared<'_> {
    /// `count` hands of one stream, fewer when it is stopped: how many.
    fn run(&self, stream: &mut Stream, count: u64) -> Result<u64, String> {
        let solver = self.solver;
        let d = solver.nodes[self.node].decision().expect("a decision");
        let n = stream.hands.len();
        let table = combos();
        let dead = self.boards.last().copied().unwrap_or(0);
        let Stream { rng, hands, tally } = stream;
        // One deal, filled anew for every hand: its lists keep their memory.
        let mut deal =
            Deal { buckets: [Some(Vec::with_capacity(n + 16)), None, None, None], hands: Vec::with_capacity(n + 16), boards: [0; 4], strength: Vec::new(), runouts: None };
        for done in 0..count {
            let boards = match &self.dealing {
                Dealing::Classes(branch) => {
                    let used = match McSolver::deal_branch_hands(branch, rng, hands, None, dead) {
                        Ok(used) => used,
                        Err(NoDeal::Stopped) => return Ok(done),
                        Err(NoDeal::NeverFits) => return Err(NEVER_FITS.into()),
                    };
                    // `lu.a(rng, long[], long)` without a board; the same draws as around an empty one.
                    deal_board_around(rng, used, &self.boards)
                }
                Dealing::Ranges(dealer) => dealer.deal(rng, hands),
            };
            let mut classes = deal.buckets[0].take().unwrap_or_default();
            classes.clear();
            classes.extend(hands.iter().map(|&h| table.class[h] as usize));
            let key = if d.street == 0 { classes[d.actor] } else { hands[d.actor] };
            let strategy = self.strategy[key].as_ref().ok_or("a hand without a bucket was dealt (HRC fails here too)")?;
            let action = sampled_action(strategy, rng.next_double(), solver.setup.compat);
            deal.buckets = [Some(classes), None, None, None];
            deal.hands.clone_from(hands);
            deal.boards = boards;
            deal.strength.clear();
            let end_index = play(solver, rng, &mut deal, d.children[action]);
            let NodeKind::End(end) = &solver.nodes[end_index].kind else { unreachable!() };
            let outcome = deal.outcome(end);
            let equity = end.equity(outcome);
            let total = d.children.len();
            for player in 0..n {
                tally.values[action * n + player].add(equity[player]);
                tally.values[total * n + player].add(equity[player]);
            }
            let path = &solver.nodes[end_index].path;
            tally.overall.add(path);
            tally.by_action[action].add(path);
        }
        Ok(count)
    }
}
