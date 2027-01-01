//! Terminal payoffs beyond chip EV: each player is paid a utility of the final chip stacks
//! (for example ICM $ equity), which makes the game general-sum.
//!
//! The utility is evaluated once per distinct terminal outcome when it is set
//! (`Game::set_utility` / `Game::set_icm`) and stored in a [`TerminalTable`]; the solve loop only
//! looks values up. A terminal pays each player its value on win / lose / tie; a showdown sweep
//! combines them as `(win - tie) * W + (lose - tie) * L + tie * matched`.
//!
//! **A pot worth little to a player.** The kernels compute in f32 (and store in 16 bits), about 7 digits. Where the pot is a
//! millionth of what the player holds anyway (a big stack in a satellite), values that carry the whole equity have none left
//! for the pot. A table therefore stores each player's values counted from a [`TerminalTable::zero`]: 0, or where the pot is
//! under a [`FAR`]th of the player's value the value of losing it. The strategies, best-response gains and the splits of a gain only see
//! differences of values of one player; the readers of values (`Game::ev_fast`, `node_hand_evs`, ...) add the zero back.
//!
//! **Bunching.** The bunching weights are each board's own, and do not keep a deal's weight from street to street: a
//! constant in the payoffs is worth more on a hand that ends now or later, and whole equities would move the strategies and
//! EVs, by up to about 1 % of the pot's worth (results/2way_bunching_baseline_2026-12-24; the far larger errors there needed
//! suit twins drifting apart as well, `Game::tie_suit_twins`). With bunching a table always counts from losing the pot
//! (`Game::count_payoffs_from_losing`), as chip EV counts from the stack behind.

use theta_runtime::error::Error;
use std::collections::HashMap;

use crate::tree::Node;

/// `[player][0 = win, 1 = lose, 2 = tie]` for one terminal, from that player's side. A fold
/// stores the player's value in all three.
pub type TerminalValues = [[f64; 3]; 2];

/// Terminal kind in a table key: the folding player (0 or 1) or a showdown (2).
const SHOWDOWN: u64 = 2;

/// Utility of every terminal of a tree, keyed by the terminal's pot and investments.
#[derive(Clone, Debug, Default)]
pub struct TerminalTable {
    map: HashMap<[u64; 4], TerminalValues>,
    /// Root stacks behind for OOP and IP the table was built with.
    pub start: [f64; 2],
    /// Per player, the value its stored numbers are counted from: the utility is `zero + stored`.
    zero: [f64; 2],
    /// Per player, winning the root's pot over losing it (NaN in a tree without a showdown).
    swing: [f64; 2],
    /// Per player, the stored value of losing the root's pot (NaN in a tree without a showdown).
    losing: [f64; 2],
}

/// Where losing the pot leaves a player with more than this many times what the pot is worth to them, the table counts the
/// player's values from there (`TerminalTable::zero`). Below it the whole values are fine: f32 keeps them to 6e-8, so to
/// about 6e-6 of the pot at worst, a hundredth of the tightest solve's target; and an ordinary spot keeps its answers to the
/// last bit.
pub const FAR: f64 = 100.0;

fn key(kind: u64, pot: f64, invested: [f64; 2]) -> [u64; 4] {
    [kind, pot.to_bits(), invested[0].to_bits(), invested[1].to_bits()]
}

/// What a terminal is: a fold (by `folder`) or a showdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKind {
    Fold { folder: usize },
    Showdown,
}

/// One distinct terminal outcome of the tree, as handed to a valuation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terminal {
    pub kind: TerminalKind,
    /// Dead pot at the root (theta-postflop's `pot`).
    pub pot: f64,
    /// Chips each player put in since the root.
    pub invested: [f64; 2],
    /// Rake taken from the winner's share at this terminal.
    pub rake: f64,
    /// Final chip stacks `[oop, ip]` when OOP wins, when IP wins, and on a split (a fold only
    /// has the outcome where the non-folder wins; the other entries are still filled).
    pub stacks: [[f64; 2]; 3],
}

/// `[player][0 = OOP wins, 1 = IP wins, 2 = split]`: a valuation's value of each outcome for
/// each player, in any units (ICM $, bounty $, chips, ...). Values need not be monotone in the
/// stacks.
pub type OutcomeValues = [[f64; 3]; 2];

impl TerminalTable {
    /// Ask `value` for every distinct terminal under `root` and store the result. `start` is each
    /// player's stack behind at the root; the root pot is dead money the winner takes.
    /// `rake(pot, invested, is_fold)` is taken from the winner's share.
    pub fn build_with(
        root: &Node,
        start: [f64; 2],
        rake: &dyn Fn(f64, [f64; 2], bool) -> f64,
        value: &mut dyn FnMut(&Terminal) -> OutcomeValues,
    ) -> TerminalTable {
        TerminalTable::build_less(root, start, rake, [0.0; 2], value)
    }

    /// [`Self::build_with`] where `value` gives each player's utility less `base` (known to more digits than the utility
    /// itself: `theta_payout::mtt_de::equities_less`).
    pub fn build_less(
        root: &Node,
        start: [f64; 2],
        rake: &dyn Fn(f64, [f64; 2], bool) -> f64,
        base: [f64; 2],
        value: &mut dyn FnMut(&Terminal) -> OutcomeValues,
    ) -> TerminalTable {
        let mut t = TerminalTable {
            map: HashMap::new(),
            start,
            zero: base,
            swing: [f64::NAN; 2],
            losing: [f64::NAN; 2],
        };
        // The showdown with the fewest chips put in: its pot is the root's.
        let mut first: Option<(f64, TerminalValues)> = None;
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            let (kind, pot, invested, code) = match n {
                Node::Action(a) => {
                    stack.extend(a.children.iter());
                    continue;
                }
                // Shared river subtrees (compact storage): every card's terminals are the shape's.
                Node::Chance(c) => {
                    match c.shape() {
                        Some(shape) => stack.push(shape),
                        None => stack.extend(c.children().iter()),
                    }
                    continue;
                }
                Node::Fold {
                    folder,
                    pot,
                    invested,
                    ..
                } => (TerminalKind::Fold { folder: *folder }, *pot, *invested, *folder as u64),
                Node::Showdown { pot, invested, .. } => (TerminalKind::Showdown, *pot, *invested, SHOWDOWN),
            };
            let k = key(code, pot, invested);
            if t.map.contains_key(&k) {
                continue;
            }
            let fold = code != SHOWDOWN;
            let r = rake(pot, invested, fold);
            let total = pot + invested[0] + invested[1] - r;
            let base = [start[0] - invested[0], start[1] - invested[1]];
            let mut stacks = [base; 3];
            stacks[0][0] += total;
            stacks[1][1] += total;
            stacks[2][0] += total / 2.0;
            stacks[2][1] += total / 2.0;
            let term = Terminal { kind, pot, invested, rake: r, stacks };
            let ov = value(&term);
            // Stored per player as [win, lose, tie].
            let mut v = [[0.0; 3]; 2];
            for p in 0..2 {
                let (win, lose) = if p == 0 { (ov[0][0], ov[0][1]) } else { (ov[1][1], ov[1][0]) };
                v[p] = match kind {
                    TerminalKind::Fold { folder } => {
                        let u = if folder == 0 { ov[p][1] } else { ov[p][0] };
                        [u; 3]
                    }
                    TerminalKind::Showdown => [win, lose, ov[p][2]],
                };
            }
            let put_in = invested[0] + invested[1];
            if !fold && first.as_ref().is_none_or(|f| put_in < f.0) {
                first = Some((put_in, v));
            }
            t.map.insert(k, v);
        }
        if let Some((_, v)) = first {
            t.count_from_losing(v);
        }
        t
    }

    /// Counts the values of each player to whom the pot is worth little (`v`: the showdown for the root's pot) from the
    /// value of losing it ([`FAR`]).
    fn count_from_losing(&mut self, v: TerminalValues) {
        for p in 0..2 {
            let [win, lose, _] = v[p];
            self.swing[p] = win - lose;
            self.losing[p] = lose;
            if (self.zero[p] + lose).abs() > FAR * (win - lose).abs() {
                self.shift(p);
            }
        }
    }

    /// Count `p`'s values from losing the pot.
    fn shift(&mut self, p: usize) {
        let lose = self.losing[p];
        if lose.is_finite() && lose != 0.0 {
            self.zero[p] += lose;
            self.losing[p] = 0.0;
            self.map.values_mut().for_each(|x| x[p].iter_mut().for_each(|x| *x -= lose));
        }
    }

    /// What `player`'s stored values are counted from (add it to a value to have the utility).
    pub fn zero(&self, player: usize) -> f64 {
        self.zero[player]
    }

    /// `build_with` for a valuation of the final stacks only: `utility(player, [oop, ip])`.
    pub fn build(
        root: &Node,
        start: [f64; 2],
        rake: &dyn Fn(f64, [f64; 2], bool) -> f64,
        utility: &dyn Fn(usize, [f64; 2]) -> f64,
    ) -> TerminalTable {
        TerminalTable::build_with(root, start, rake, &mut |t: &Terminal| {
            [0, 1].map(|p| [0, 1, 2].map(|o| utility(p, t.stacks[o])))
        })
    }

    /// Every distinct terminal under `root` (what `build_with` would ask about).
    pub fn terminals(root: &Node, start: [f64; 2], rake: &dyn Fn(f64, [f64; 2], bool) -> f64) -> Vec<Terminal> {
        let mut out = vec![];
        TerminalTable::build_with(root, start, rake, &mut |t: &Terminal| {
            out.push(*t);
            [[0.0; 3]; 2]
        });
        out
    }

    /// What the root's pot is worth to `player`: winning it at showdown over losing it, no more chips put in.
    pub fn swing(&self, player: usize) -> f64 {
        self.swing[player]
    }

    /// Value of `player` at a fold terminal, less [`Self::zero`].
    pub fn fold(&self, player: usize, folder: usize, pot: f64, invested: [f64; 2]) -> f64 {
        let v = self.map[&key(folder as u64, pot, invested)];
        v[player][0]
    }

    /// `[win, lose, tie]` of `player` at a showdown terminal, less [`Self::zero`].
    pub fn showdown(&self, player: usize, pot: f64, invested: [f64; 2]) -> [f64; 3] {
        self.map[&key(SHOWDOWN, pot, invested)][player]
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// A terminal's coefficients for each traverser, as fast.rs's `Pay`: a fold `[u, 0, 0, 0]` (the traverser's value of
/// it), a showdown `[0, cw, cl, cm]` (value = cw * W + cl * L + cm * matched). Chip EV with rake, or the game's utility
/// table (ICM, bounties, ...). Other nodes: zeros.
pub fn terminal_coefs(game: &crate::Game, node: &Node) -> [[f32; 4]; 2] {
    let rake = crate::solver::Rake { fraction: game.rake_fraction, cap: game.rake_cap };
    let mut coef = [[0f32; 4]; 2];
    for (trav, c) in coef.iter_mut().enumerate() {
        *c = match node {
            Node::Fold { folder, pot, invested } => {
                let u = if let Some(t) = &game.payoff {
                    t.fold(trav, *folder, *pot, *invested)
                } else if *folder == trav {
                    -invested[trav]
                } else {
                    let paid = if game.rake_folds { rake.taken(*pot, *invested) } else { 0.0 };
                    pot + invested[1 - trav] - paid
                };
                [u as f32, 0.0, 0.0, 0.0]
            }
            Node::Showdown { pot, invested, .. } => match &game.payoff {
                Some(t) => {
                    let [w, l, tie] = t.showdown(trav, *pot, *invested);
                    [0.0, (w - tie) as f32, (l - tie) as f32, tie as f32]
                }
                None => {
                    let pot = pot - rake.taken(*pot, *invested);
                    let a = pot / 2.0 + invested[trav];
                    [0.0, a as f32, -a as f32, (pot / 2.0) as f32]
                }
            },
            _ => [0.0; 4],
        };
    }
    coef
}

impl crate::Game {
    /// A value of player `p` read off the payoff table's numbers in the game's payoff units: the table's zero added back
    /// (`TerminalTable::zero`). Every reader of values does this; gains (differences of one player's values) need not.
    pub(crate) fn in_payoff_units(&self, p: usize, v: f64) -> f64 {
        let zero = self.payoff_zero(p);
        // Nothing to add: the value's own bits.
        if zero == 0.0 { v } else { zero + v }
    }

    /// Per-hand best-response value of `p` at the root against the opponent's average strategy, less the payoff table's zero
    /// (as [`Self::hand_evs_from_zero`]). Each hand's EV under the average strategies is at most this: the gap is that
    /// hand's share of the exploitability.
    pub(crate) fn hand_br_values_from_zero(&self, p: usize) -> Vec<f64> {
        self.stored_hand_evs(p, &self.fast_values(p, true))
    }

    /// [`Self::ev_fast`] less the payoff table's zero.
    pub(crate) fn ev_from_zero(&self, p: usize) -> f64 {
        self.per_pair(p, &self.fast_values(p, false))
    }

    /// [`Self::hand_evs_fast`] in chips whatever the payoffs (`set_icm` / `set_utility` set aside for the walk):
    /// the chip EV of the strategies solved under a utility.
    pub fn hand_chip_evs_fast(&mut self, p: usize) -> Vec<f64> {
        let kept = self.payoff.take();
        let evs = self.hand_evs_fast(p);
        self.payoff = kept;
        evs
    }

    /// With bunching: the payoff table counts from losing the pot whatever that is worth (see the module comment). Called
    /// wherever the weights or the payoffs are set; nothing without both.
    pub(crate) fn count_payoffs_from_losing(&mut self) {
        if let (Some(t), true) = (&mut self.payoff, self.t.bunching.is_some()) {
            let t = std::sync::Arc::make_mut(t);
            (0..2).for_each(|p| t.shift(p));
        }
    }

    /// What the payoff table counts `p`'s values from (0 for chips).
    pub(crate) fn payoff_zero(&self, p: usize) -> f64 {
        self.payoff.as_deref().map_or(0.0, |t| t.zero(p))
    }

    /// ICM payoffs: OOP and IP start with `start` behind, `others` are the fixed stacks of everyone else still in the
    /// tournament, at this table or any other (field sizes in the thousands are fine), `payouts[k]` is the prize for
    /// place `k` (0 = first). Values are $ equity (payout units). Up to 10 players left the subset recursion, above it
    /// DE-ICM, the same model (`theta_payout::mtt_de::equities_with_busted`).
    pub fn set_icm(&mut self, start: [f64; 2], others: &[f64], payouts: &[f64]) -> Result<(), Error> {
        if payouts.is_empty() {
            return Err("ICM needs at least one payout".into());
        }
        // All end states at once: DE-ICM works the field out once and the ends side by side.
        let ends: Vec<Vec<f64>> = self.terminals(start).iter().flat_map(|t| t.stacks.map(|s| s.to_vec())).collect();
        // A player almost sure of a prize: values as the small difference from it, to all their digits.
        let base = theta_payout::mtt_de::pot_worth(payouts, start, self.cfg.pot, others)?.map(|w| w.base);
        let less = |base: f64| theta_payout::mtt_de::equities_less(payouts, &ends, others, base);
        let oop = less(base[0])?;
        let ip = if base[1] == base[0] { None } else { Some(less(base[1])?) };
        let values = [&oop, ip.as_ref().unwrap_or(&oop)];
        // The table asks in the order of `terminals`.
        let mut k = 0;
        self.set_terminal_values_less(start, base, |_| {
            k += 3;
            [0, 1].map(|p| [0, 1, 2].map(|o| values[p][k - 3 + o][p]))
        })
    }
}

/// Malmuth-Harville ICM: each player's expected payout. `payouts[k]` is the prize for place `k` (0 = first);
/// missing places pay 0. Players with a zero stack finish below every live player and share those places' prizes
/// equally. theta-payout's ICM (refactor phase 1).
pub use theta_payout::equity::icm_with_busted as icm_equity;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::open_decision::PlaysOn;

    /// Every reader of values adds the table's zero back. A big stack almost sure of a seat, paid three ways: `set_icm`; the
    /// same whole equities through `set_terminal_values` (a study solve); and the prizes one seat lower (0 for a seat, -1 for
    /// none), whose values the f32 kernel holds as they are. Gains, strategies and the splits of a gain are the same three times, and the
    /// EVs differ by the seat.
    #[test]
    fn readers_give_whole_values_where_the_pot_is_worth_little() {
        use theta_payout::mtt_de::equities_with_busted;
        let mut cfg = crate::TreeConfig { board: crate::cards::parse_board("Ks 7d 2c 5h 9s").unwrap(), pot: 6.0, eff_stack: 20.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = crate::range::Range::parse("AA,KK,QQ,77,AK,AQ,KQ,QJ,JT,T9s,98s,86s").unwrap();
        let others: Vec<f64> = (0..148).map(|k| 10.0 + (k * 53 % 60) as f64).collect();
        let start = [400.0, 500.0];
        let solve = |kind: usize| {
            let mut g = crate::Game::new(cfg.clone(), [&r, &r]).unwrap();
            if kind == 0 {
                g.set_icm(start, &others, &[1.0; 100]).unwrap();
            } else {
                let less = if kind == 1 { 0.0 } else { 1.0 };
                let prizes: Vec<f64> = (0..150).map(|k| if k < 100 { 1.0 - less } else { -less }).collect();
                g.set_terminal_values(start, |t| {
                    let e = equities_with_busted(&prizes, &t.stacks.map(|s| s.to_vec()), &others).unwrap();
                    [0, 1].map(|p| [0, 1, 2].map(|o| e[o][p]))
                })
                .unwrap();
            }
            for _ in 0..200 {
                g.iterate();
            }
            g
        };
        let mut games = [0, 1, 2].map(solve);
        let table = games[2].payoff.clone().unwrap();
        assert_eq!([table.zero(0), table.zero(1)], [0.0; 2]);
        let swing = [table.swing(0), table.swing(1)];
        assert!(swing.iter().all(|&s| s > 1e-9 && s < 1e-5), "{swing:?}");
        games[2].set_trust(0, 0.5).unwrap();
        let [a, b, exact] = &mut games;
        for g in [a, b] {
            assert!((0..2).all(|p| g.payoff.as_ref().unwrap().zero(p) != 0.0));
            g.set_trust(0, 0.5).unwrap();
            // The same as in the exact game to 1 % of the pot (two solves with other rounding); `seat` 1 for a value, 0 for
            // a gain. The whole equities would be off by about a pot in f32.
            let same = |p: usize, x: f64, y: f64, seat: f64, what: &str| {
                assert!((x.is_nan() && y.is_nan()) || ((x - seat - y) / swing[p]).abs() < 1e-2, "{what}, player {p}: {x} vs {y} (swing {:e})", swing[p]);
            };
            let (now, now2) = (g.gains(crate::solver::Rule::Average, true), exact.gains(crate::solver::Rule::Average, true));
            same(0, now.average, now2.average, 0.0, "exploitability");
            for p in 0..2 {
                same(p, now.best[p], now2.best[p], 1.0, "best response");
                same(p, g.ev_fast()[p], exact.ev_fast()[p], 1.0, "EV");
                same(p, now.gain[p], now2.gain[p], 0.0, "gain");
                let rows = [
                    (g.hand_evs_fast(p), exact.hand_evs_fast(p)),
                    (g.hand_evs_from(p, &now.root[p]), exact.hand_evs_from(p, &now2.root[p])),
                    (g.node_hand_evs("r:0", p).unwrap().0, exact.node_hand_evs("r:0", p).unwrap().0),
                    (g.node_hand_values("r:0:c", p, true).unwrap().0, exact.node_hand_values("r:0:c", p, true).unwrap().0),
                ];
                for (x, y) in rows.iter().flat_map(|(x, y)| x.iter().zip(y)) {
                    same(p, *x, *y, 1.0, "a hand's value");
                }
            }
            let (x, y) = (g.node_best_response("r:0", 0).unwrap().0, exact.node_best_response("r:0", 0).unwrap().0);
            for (x, y) in x.iter().flatten().zip(y.iter().flatten()) {
                same(0, *x, *y, 1.0, "an action's best-response value");
            }
            // What one action gains over another, against each group of hands.
            let gains = |g: &crate::Game| -> Vec<f64> {
                let at = g.open_decision("r:0").unwrap();
                let groups = at.smallest_groups();
                let values = |action| at.values(&[action], &groups, PlaysOn::AsSolved).unwrap().concat();
                let weight = (0..groups.len()).flat_map(|_| at.met.iter());
                values(1).iter().zip(&values(0)).zip(weight).map(|((x, y), met)| (x - y) as f64 / met).collect()
            };
            for (x, y) in gains(&*g).iter().zip(&gains(&*exact)) {
                same(0, *x, *y, 0.0, "a gain against a group");
            }
            let (x, y) = (g.trust_readout().unwrap(), exact.trust_readout().unwrap());
            for (x, y) in [(x.ev_vs_read, y.ev_vs_read), (x.ev_vs_free, y.ev_vs_free), (x.ev_vs_mix, y.ev_vs_mix)] {
                same(0, x, y, 1.0, "EV against the read");
            }
            same(1, x.villain_best, y.villain_best, 1.0, "the opponent's best");
            same(0, x.gap_hero, y.gap_hero, 0.0, "the trust game's gain");
        }
    }

    /// An ordinary spot's table holds the utility itself (its answers stay what they were, to the last bit).
    #[test]
    fn an_ordinary_table_counts_from_zero() {
        let r = crate::range::Range::parse("AA,KQ").unwrap();
        let cfg = crate::TreeConfig { board: crate::cards::parse_board("Ks 7d 2c 5h 9s").unwrap(), pot: 6.0, eff_stack: 20.0, cap: 1, ..Default::default() };
        let mut g = crate::Game::new(cfg, [&r, &r]).unwrap();
        let others: Vec<f64> = (0..178).map(|k| 5.0 + (k * 37 % 60) as f64).collect();
        let prizes: Vec<f64> = (0..27).map(|k| 1.0 / (k + 3) as f64).collect();
        for (others, prizes) in [(&others[..], &prizes[..]), (&others[..26], &prizes[..]), (&[25.0, 12.0], &[0.5, 0.3, 0.2])] {
            g.set_icm([20.0, 32.0], others, prizes).unwrap();
            let t = g.payoff.clone().unwrap();
            assert_eq!([t.zero(0), t.zero(1)], [0.0; 2]);
            for x in g.terminals([20.0, 32.0]) {
                if x.kind == TerminalKind::Showdown {
                    let e = theta_payout::mtt_de::equities_with_busted(prizes, &x.stacks.map(|s| s.to_vec()), others).unwrap();
                    assert_eq!(t.showdown(0, x.pot, x.invested), [e[0][0], e[1][0], e[2][0]]);
                }
            }
        }
    }

    #[test]
    fn icm_two_players_is_chip_share() {
        let e = icm_equity(&[30.0, 10.0], &[1.0]);
        assert!((e[0] - 0.75).abs() < 1e-12 && (e[1] - 0.25).abs() < 1e-12);
    }

    #[test]
    fn icm_three_players_known_value() {
        // 50/30/20 chips, payouts 0.5/0.3/0.2 (Malmuth-Harville by hand).
        let e = icm_equity(&[50.0, 30.0, 20.0], &[0.5, 0.3, 0.2]);
        let p1 = |a: f64, b: f64, c: f64| a / (a + b + c);
        let second = |i: usize, s: [f64; 3]| {
            (0..3)
                .filter(|&j| j != i)
                .map(|j| {
                    let rest: f64 = (0..3).filter(|&k| k != j).map(|k| s[k]).sum();
                    p1(s[j], s[(j + 1) % 3], s[(j + 2) % 3]) * s[i] / rest
                })
                .sum::<f64>()
        };
        let s = [50.0, 30.0, 20.0];
        for i in 0..3 {
            let first = s[i] / 100.0;
            let sec = second(i, s);
            let want = 0.5 * first + 0.3 * sec + 0.2 * (1.0 - first - sec);
            assert!((e[i] - want).abs() < 1e-12, "{i}: {} vs {want}", e[i]);
        }
        assert!((e.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn icm_busted_player_takes_last_place() {
        let e = icm_equity(&[0.0, 60.0, 40.0], &[0.5, 0.3, 0.2]);
        assert!((e[0] - 0.2).abs() < 1e-12);
        assert!((e[1] - (0.5 * 0.6 + 0.3 * 0.4)).abs() < 1e-12);
    }
}
