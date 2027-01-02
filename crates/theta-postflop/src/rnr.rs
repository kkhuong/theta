//! "Trust the read": Restricted Nash Response (Johanson, Zinkevich & Bowling, "Computing Robust
//! Counter-Strategies", NIPS 2007), and the exploit view (a player's best response at a node).
//!
//! The villain's node locks are the read. With trust `p`, the villain plays the read with
//! probability `p` and is otherwise a free player who keeps learning against the hero; the hero
//! does not know which, and solves against both. `p = 1` is the locked solve (the hero's
//! maximal exploit, the read's open nodes re-adapting), `p = 0` the unlocked equilibrium; in
//! between, the hero gives up some of the exploit for a better worst case. The idea and the
//! readout follow GTOpen's `Solver::set_trust` (github.com/MatthewPDingle/GTOpen, Apache-2.0;
//! docs/technical_reference.md "Trust the read"), reimplemented on theta's kernel: the free
//! villain's regrets and strategy sums live in an `Alt` tree beside the game's (the read keeps
//! the game's arenas), the walks are in `rnr_walk.rs`.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::fast::{self, rnr_walk};
use super::{Gains, Game, Node};

/// The free villain's arenas: a tree of the game's shape holding his regrets and strategy sums
/// at his decisions (empty at the hero's).
pub(super) enum Alt {
    Action { regrets: Vec<f32>, strat_sum: Vec<f32>, children: Vec<Alt> },
    Chance(Vec<Alt>),
    Leaf,
}

/// One [`Alt`] node: itself in its parent's list and its heap blocks (the rows and the children), 32 bytes of slack each
/// (`estimate::trusted_read_bytes`).
pub(crate) const NODE_BYTES: u64 = (std::mem::size_of::<Alt>() + 3 * 32) as u64;

impl Alt {
    /// A copy of the villain's arenas of `node` (the free villain starts where the read is).
    fn of(node: &Node, villain: usize) -> Alt {
        match node {
            Node::Action(a) => Alt::Action {
                regrets: if a.player == villain { a.regrets.to_vec() } else { Vec::new() },
                strat_sum: if a.player == villain { a.strat_sum.to_vec() } else { Vec::new() },
                children: a.children.iter().map(|c| Alt::of(c, villain)).collect(),
            },
            Node::Chance(c) => Alt::Chance(c.children_iter().map(|(_, c)| c.with(|c| Alt::of(c, villain))).collect()),
            _ => Alt::Leaf,
        }
    }

    /// The villain's rows by decision in the order of the tree (a decision of the hero: none), for a file.
    pub(crate) fn rows<'a>(&'a self, out: &mut Vec<Option<(&'a [f32], &'a [f32])>>) {
        match self {
            Alt::Action { regrets, strat_sum, children } => {
                out.push((!regrets.is_empty()).then_some((regrets, strat_sum)));
                children.iter().for_each(|c| c.rows(out));
            }
            Alt::Chance(c) => c.iter().for_each(|c| c.rows(out)),
            Alt::Leaf => {}
        }
    }

    /// Puts a file's rows back, in the same order. False where they are of another tree.
    fn put(&mut self, held: &mut impl Iterator<Item = Option<(Vec<f32>, Vec<f32>)>>) -> bool {
        match self {
            Alt::Action { regrets, strat_sum, children } => {
                let fits = match held.next() {
                    Some(Some((r, s))) if (r.len(), s.len()) == (regrets.len(), strat_sum.len()) => {
                        (*regrets, *strat_sum) = (r, s);
                        true
                    }
                    Some(None) => regrets.is_empty(),
                    _ => false,
                };
                fits && children.iter_mut().all(|c| c.put(held))
            }
            Alt::Chance(c) => c.iter_mut().all(|c| c.put(held)),
            Alt::Leaf => true,
        }
    }

    fn clear_sums(&mut self) {
        match self {
            Alt::Action { strat_sum, children, .. } => {
                strat_sum.fill(0.0);
                children.iter_mut().for_each(Alt::clear_sums);
            }
            Alt::Chance(c) => c.iter_mut().for_each(Alt::clear_sums),
            Alt::Leaf => {}
        }
    }

    fn bytes(&self) -> usize {
        match self {
            Alt::Action { regrets, strat_sum, children } => {
                4 * (regrets.len() + strat_sum.len()) + children.iter().map(Alt::bytes).sum::<usize>()
            }
            Alt::Chance(c) => c.iter().map(Alt::bytes).sum(),
            Alt::Leaf => 0,
        }
    }
}

/// The trust dial of a game (`Game::set_trust`).
pub(super) struct Trust {
    hero: usize,
    p: f32,
    pub(super) alt: Alt,
}

/// What a trust level buys and costs (per hand pair, the game's units: chips, or the payoff
/// table's).
#[derive(Clone, Copy, Debug, Default)]
pub struct TrustReadout {
    pub hero: usize,
    pub trust: f64,
    /// The hero's EV against the read (the villain as locked).
    pub ev_vs_read: f64,
    /// Against the free villain as he has learned to play.
    pub ev_vs_free: f64,
    /// Against the mixture the hero solved for: `trust * read + (1 - trust) * free`.
    pub ev_vs_mix: f64,
    /// The free villain's best-response value against the hero (the villain unlocked everywhere).
    pub villain_best: f64,
    /// The hero's EV when the villain best-responds (chip EV without rake: the pot minus
    /// `villain_best`); `None` where the game is not constant-sum (rake, payoff tables).
    pub worst_case: Option<f64>,
    /// Best-response gains: the hero's against the mixture, the read's (his open nodes), the
    /// free villain's; and the trust game's exploitability, `(hero + p * read + (1 - p) * free) / 2`.
    pub gap_hero: f64,
    pub gap_read: f64,
    pub gap_free: f64,
    pub exploitability: f64,
    /// Left-out cards these walks valued on their own, because suit twins did not play alike (`Gains::apart`).
    pub apart: u64,
}

impl TrustReadout {
    /// The trust game's gains in the check `now` of the same strategies. The villain's is his read's and his free play's, weighed by
    /// the trust, so that the average is `exploitability`.
    pub fn gains(&self, now: Gains) -> Gains {
        if now.average.is_nan() {
            return now;
        }
        let mut gain = vec![self.gap_hero; 2];
        gain[1 - self.hero] = 2.0 * self.exploitability - self.gap_hero;
        Gains { gain, average: self.exploitability, apart: now.apart + self.apart, ..now }
    }
}

/// A row of values per action, one for each hand, and the hands' weights.
type ValuesOfHands = (Vec<Vec<f64>>, Vec<f64>);

impl Game {
    /// Turn the trust dial on (or move it): `hero` (0 OOP, 1 IP) solves against a villain who
    /// plays his locks (the read) with probability `p` and plays freely otherwise. Keep calling
    /// `iterate`. The free villain starts from the villain's current arenas; a new level restarts
    /// the averages (`restart_averaging(10)`), as a lock does, so a sweep warm-starts from the
    /// last level. 16-bit storage is refused; the fast isomorphism is synced and turned off.
    pub fn set_trust(&mut self, hero: usize, p: f64) -> Result<(), Error> {
        if hero > 1 {
            return Err(err!("hero: 0 (OOP) or 1 (IP), not {hero}"));
        }
        if !(0.0..=1.0).contains(&p) || !p.is_finite() {
            return Err(err!("trust {p}: between 0 and 1"));
        }
        if self.is_compressed() || self.last_iterate || self.is_compact() {
            return Err(theta_runtime::fault::said::storage_lock().error(crate::support::TRUST_NEEDS_SUMS));
        }
        if self.t.fast_iso {
            self.sync_isomorphic();
            self.t.fast_iso = false;
        }
        let same_hero = self.trust.as_ref().is_some_and(|t| t.hero == hero);
        if !same_hero {
            let alt = Alt::of(&self.root, 1 - hero);
            self.trust = Some(Box::new(Trust { hero, p: p as f32, alt }));
        } else if let Some(t) = self.trust.as_mut() {
            t.p = p as f32;
        }
        if self.iteration > 0 {
            self.restart_pending = true;
        }
        Ok(())
    }

    /// The dial as a file has it: `rows` the free villain's by decision (`Alt::rows`; of a file of strategies alone his averages, without
    /// regrets). Whether the averages start again is the caller's to set.
    pub(crate) fn install_trust(&mut self, hero: usize, p: f64, rows: Vec<Option<(Vec<f32>, Vec<f32>)>>) -> Result<(), Error> {
        let pending = self.restart_pending;
        self.set_trust(hero, p)?;
        self.restart_pending = pending;
        if self.trust.as_mut().is_some_and(|t| !t.alt.put(&mut rows.into_iter())) {
            return Err("the free player of the file's trusted read is missing or of another tree".into());
        }
        Ok(())
    }

    /// The free villain's rows by decision (`Alt::rows`); empty while the dial is off.
    pub(crate) fn trust_rows(&self) -> Vec<Option<(&[f32], &[f32])>> {
        let mut out = vec![];
        if let Some(t) = &self.trust {
            t.alt.rows(&mut out);
        }
        out
    }

    /// Turn the dial off: the game is the plain locked game again (the free villain is dropped).
    pub fn clear_trust(&mut self) {
        if self.trust.take().is_some() && self.iteration > 0 {
            self.restart_pending = true;
        }
    }

    /// The free villain's strategy sums start again (with the game's, `restart_pending`).
    pub(super) fn clear_trust_sums(&mut self) {
        if let Some(t) = self.trust.as_mut() {
            t.alt.clear_sums();
        }
    }

    /// `(hero, trust)` while the dial is on.
    pub fn trust(&self) -> Option<(usize, f64)> {
        self.trust.as_ref().map(|t| (t.hero, t.p as f64))
    }

    /// Bytes the free villain's arenas take.
    pub fn trust_bytes(&self) -> usize {
        self.trust.as_ref().map_or(0, |t| t.alt.bytes())
    }

    /// The tree changed shape (`expand_isomorphic`): the free villain starts again from the read.
    pub(super) fn rebuild_trust(&mut self) {
        if let Some(t) = self.trust.as_mut() {
            t.alt = Alt::of(&self.root, 1 - t.hero);
        }
    }

    /// One RNR iteration: in the alternating order of `iterate`, the hero's pass against both
    /// villain types, then (at the villain's turn) the read's ordinary pass and the free one's.
    pub(super) fn iterate_rnr(&mut self) {
        let step = self.next_step();
        let rake = super::Rake { fraction: self.rake_fraction, cap: self.rake_cap };
        let table = self.payoff.clone();
        let kind = match table.as_deref() {
            Some(t) => fast::PayKind::Table(t),
            None => fast::PayKind::Chips(rake, self.rake_folds),
        };
        let pay = fast::Pay::new(kind, &self.cfg.board);
        let mut trust = self.trust.take().expect("trust");
        let (hero, villain, p) = (trust.hero, 1 - trust.hero, trust.p);
        for trav in 0..2 {
            let mut out = vec![0.0f32; self.t.hands[trav].len()];
            if trav == hero {
                let w = &self.t.weights[villain];
                let mut ro = Vec::with_capacity(2 * w.len());
                ro.extend(w.iter().map(|&x| x * p));
                ro.extend(w.iter().map(|&x| x * (1.0 - p)));
                rnr_walk::hero_walk(&self.t, &mut self.root, &trust.alt, hero, &self.t.weights[hero], &ro, &step, pay, &mut out);
            } else {
                let ctx = fast::variants::Ctx { step, prune: None, k: &self.kernel };
                fast::river::walk(&self.t, &mut self.root, villain, &self.t.weights[villain], &self.t.weights[hero], ctx, pay, &mut out);
                self.broke_down.look(self.iteration, &out, &self.t.weights[villain]);
                rnr_walk::free_walk(&self.t, &self.root, &mut trust.alt, villain, &self.t.weights[villain], &self.t.weights[hero], &step, pay, &mut out);
            }
            self.broke_down.look(self.iteration, &out, &self.t.weights[trav]);
        }
        self.trust = Some(trust);
        self.tie_suit_twins();
    }

    /// The trust level's numbers (`TrustReadout`); `None` while the dial is off.
    pub fn trust_readout(&self) -> Option<TrustReadout> {
        let t = self.trust.as_deref()?;
        let before = self.left_out_walks();
        let (hero, villain, p) = (t.hero, 1 - t.hero, t.p as f64);
        let pay = self.pay();
        let w = &self.t.weights[villain];
        let hero_at = |a: f32, b: f32, br: bool| {
            let mut ro = Vec::with_capacity(2 * w.len());
            ro.extend(w.iter().map(|&x| x * a));
            ro.extend(w.iter().map(|&x| x * b));
            let mut out = vec![0.0f32; self.t.hands[hero].len()];
            rnr_walk::values(&self.t, &self.root, &t.alt, rnr_walk::Who::Hero, hero, &ro, pay, self.measure(!br), &mut out);
            self.per_pair(hero, &out)
        };
        let villain_at = |br: bool| {
            let mut out = vec![0.0f32; self.t.hands[villain].len()];
            rnr_walk::values(&self.t, &self.root, &t.alt, rnr_walk::Who::FreeVillain, villain, &self.t.weights[hero], pay, self.measure(!br), &mut out);
            self.per_pair(villain, &out)
        };
        let ev_vs_read = hero_at(1.0, 0.0, false);
        let ev_vs_free = hero_at(0.0, 1.0, false);
        let ev_vs_mix = p * ev_vs_read + (1.0 - p) * ev_vs_free;
        let br_mix = hero_at(t.p, 1.0 - t.p, true);
        let gap_hero = br_mix - ev_vs_mix;
        // The read's gain: a best response where his strategy is not locked (br_walk keeps locks).
        let read_br = self.per_pair(villain, &self.fast_values(villain, true));
        let read_ev = self.per_pair(villain, &self.fast_values(villain, false));
        let gap_read = read_br - read_ev;
        let villain_best = villain_at(true);
        let gap_free = villain_best - villain_at(false);
        let constant_sum = self.payoff.is_none() && self.rake_fraction == 0.0 && self.t.bunching.is_none();
        Some(TrustReadout {
            hero,
            trust: p,
            ev_vs_read: self.in_payoff_units(hero, ev_vs_read),
            ev_vs_free: self.in_payoff_units(hero, ev_vs_free),
            ev_vs_mix: self.in_payoff_units(hero, ev_vs_mix),
            villain_best: self.in_payoff_units(villain, villain_best),
            worst_case: constant_sum.then(|| self.cfg.pot - villain_best),
            gap_hero,
            gap_read,
            gap_free,
            exploitability: (gap_hero + p * gap_read + (1.0 - p) * gap_free) / 2.0,
            apart: self.left_out_walks() - before,
        })
    }

    /// Per-action incentives at the decision `path` (Pio's `set_incentives_node`: each action's
    /// value gains incentive x matchup in the fast DCFR's regret update; `None` clears them). The
    /// full tree is built first when the incentives break the reduced one's suit symmetry (`symmetry`).
    pub fn set_incentives(&mut self, path: &str, incentives: Option<Vec<f32>>) -> Result<(), Error> {
        // Clearing a row that is there changes nothing the tree's shape depends on.
        if incentives.is_some() {
            self.attach_at(path, &crate::tree::NodeExtra { incentives: incentives.clone(), ..Default::default() })?;
        } else if self.reduced && self.walk_path(path)?.perm.is_some() {
            // Below a left-out card nothing was ever set.
            return Ok(());
        }
        let node = crate::tree::find_mut(&mut self.root, path)?;
        let Node::Action(a) = node else {
            return Err(crate::tree::NoNode::NotADecision { path: path.into() }.into());
        };
        if incentives.as_ref().is_some_and(|v| v.len() != a.actions.len()) {
            return Err(err!("{} incentives for {} actions", incentives.map_or(0, |v| v.len()), a.actions.len()));
        }
        a.set_incentives_row(incentives);
        Ok(())
    }

    /// The exploit view: at the decision `path` of `player`, each hand's best-response value of
    /// every action (the player best-responds from there on to the opponent's average strategy,
    /// locks included; his own locked hands keep their lock below) and the matchup weight, in
    /// this game's hand order, as `node_hand_evs` (value per unit of the opponent's compatible
    /// reach, NaN where that is 0). The opponent reaches the node by his average strategy.
    pub fn node_best_response(&self, path: &str, player: usize) -> Result<(Vec<Vec<f64>>, Vec<f64>), Error> {
        self.best_response_from(self.walk_path(path)?, path, player)
    }

    /// [`Self::node_best_response`] against a range that is filled up where the opponent hardly ever makes the bet faced (the last action of
    /// `path`): made less than `at_least` of the time (a share), his hands make it more often, all by as much, but those of `as_they_are` (by
    /// hand). Below the node he plays as he does. None: nothing was to be filled.
    pub fn node_best_response_filled(&self, path: &str, player: usize, at_least: f32, as_they_are: &[bool]) -> Result<Option<ValuesOfHands>, Error> {
        let (there, filled) = self.walk_path_filled(path, at_least, as_they_are)?;
        filled.then(|| self.best_response_from(there, path, player)).transpose()
    }

    /// Of every hand of `player` at `path` the first of its suit twins (itself: none before it): hands the starting position does not tell apart. A
    /// nodelock since may: ask whether they are worth the same too.
    pub fn first_suit_twins(&self, path: &str, player: usize) -> Result<Vec<u32>, Error> {
        let hands = self.t.hands[player].len();
        let board = self.walk_path(path)?.board;
        Ok(self.t.twins().first_twins(player, &board, hands))
    }

    fn best_response_from(&self, v: super::PathNode<'_>, path: &str, player: usize) -> Result<ValuesOfHands, Error> {
        let Node::Action(a) = v.node else {
            return Err(crate::tree::NoNode::NotADecision { path: path.into() }.into());
        };
        if a.player != player {
            return Err(err!("{path} is the other player's decision"));
        }
        let opp = &v.reach[1 - player];
        let tree_board: Vec<_> = v.board.iter().map(|&c| v.map[c as usize]).collect();
        let pay = self.pay_at(&tree_board);
        let n = self.t.hands[player].len();
        let m = self.match_weights(player, opp, &v.board);
        let mut rows = Vec::with_capacity(a.children.len());
        for child in &a.children {
            let mut out = vec![0.0f32; n];
            match &v.perm {
                None => fast::br_walk(&self.t, child, player, opp, pay, self.measure(false), &mut out),
                Some(q) => {
                    let o = super::permute_in(opp, &q[1 - player]);
                    let mut w = vec![0.0f32; n];
                    fast::br_walk(&self.t, child, player, &o, pay, self.measure(false), &mut w);
                    for (h, x) in out.iter_mut().enumerate() {
                        *x = w[q[player][h] as usize];
                    }
                }
            }
            rows.push(out.iter().zip(&m).map(|(&x, &d)| self.in_payoff_units(player, x as f64 / d)).collect());
        }
        let w = m.iter().zip(&v.reach[player]).map(|(&d, &r)| d * r as f64).collect();
        Ok((rows, w))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Node, Rule};
    use super::Alt;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;
    use crate::Game;

    fn river() -> Game {
        let mut cfg = TreeConfig { board: parse_board("Ks9d5c2h2d").unwrap(), pot: 20.0, eff_stack: 40.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            cfg.sizes[p][2].bet = vec![50.0, 100.0];
            cfg.sizes[p][2].raise = vec![100.0];
        }
        let oop = Range::parse("AA-22,AK-A2,KQ-K9,QJ,JT,T9,98").unwrap();
        let ip = Range::parse("AA-22,AK-A8,KQ-KT,QJ,JT,T9,87s").unwrap();
        Game::new(cfg, [&oop, &ip]).unwrap()
    }

    /// The villain (IP) locked to always check back / call: a station.
    fn lock_station(g: &mut Game) {
        // IP's decision after OOP checks.
        let (player, avg) = g.strategy_at("r:0:c").unwrap();
        let n = g.t.hands[player].len();
        let n_act = avg.len() / n;
        let mut st = vec![0.0f32; n_act * n];
        st[..n].fill(1.0); // check
        g.lock_strategy("r:0:c", &st, None).unwrap();
    }

    fn strategies(g: &Game) -> Vec<f32> {
        let (_, a) = g.strategy_at("r:0").unwrap();
        let (_, b) = g.strategy_at("r:0:c").unwrap();
        a.into_iter().chain(b).collect()
    }

    #[test]
    fn trust_one_is_the_locked_solve_and_zero_the_unlocked() {
        // p = 1: the hero (OOP) solves against the read only: the same as the plain locked solve.
        let mut a = river();
        lock_station(&mut a);
        let mut b = river();
        lock_station(&mut b);
        b.set_trust(0, 1.0).unwrap();
        for _ in 0..60 {
            a.iterate();
            b.iterate();
        }
        let (sa, sb) = (strategies(&a), strategies(&b));
        let diff = sa.iter().zip(&sb).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
        assert!(diff < 1e-5, "p = 1 differs from the locked solve by {diff}");
        // p = 0: the hero's strategy is the unlocked solve's.
        let mut c = river();
        let mut d = river();
        lock_station(&mut d);
        d.set_trust(0, 0.0).unwrap();
        for _ in 0..60 {
            c.iterate();
            d.iterate();
        }
        let (_, sc) = c.strategy_at("r:0").unwrap();
        let (_, sd) = d.strategy_at("r:0").unwrap();
        let diff = sc.iter().zip(&sd).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
        assert!(diff < 1e-5, "p = 0 differs from the unlocked solve by {diff}");
    }

    #[test]
    fn sweep_trades_exploit_for_safety() {
        let mut g = river();
        lock_station(&mut g);
        let mut points = Vec::new();
        for p in [1.0, 0.5, 0.0] {
            g.set_trust(0, p).unwrap();
            for _ in 0..300 {
                g.iterate();
            }
            let r = g.trust_readout().unwrap();
            println!("{p}: {r:?}");
            assert!(r.exploitability < 0.02 * 20.0, "trust {p}: gap {}", r.exploitability);
            points.push(r);
        }
        // Against the read, more trust earns more; in the worst case, less.
        assert!(points[0].ev_vs_read >= points[1].ev_vs_read - 0.05 && points[1].ev_vs_read >= points[2].ev_vs_read - 0.05, "{points:?}");
        let wc: Vec<f64> = points.iter().map(|r| r.worst_case.unwrap()).collect();
        assert!(wc[0] <= wc[1] + 0.05 && wc[1] <= wc[2] + 0.05, "{wc:?}");
        // Trust 0 is the equilibrium: its worst case is the game value.
        assert!((wc[2] - points[2].ev_vs_free).abs() < 0.3, "{wc:?}");
    }

    #[test]
    fn best_response_view_dominates_average() {
        let mut g = river();
        lock_station(&mut g);
        for _ in 0..100 {
            g.iterate();
        }
        // OOP at the root: the best value of each hand is at least its average EV.
        let (rows, w) = g.node_best_response("r:0", 0).unwrap();
        let (ev, _) = g.node_hand_evs("r:0", 0).unwrap();
        for h in 0..w.len() {
            if w[h] <= 0.0 || !ev[h].is_finite() {
                continue;
            }
            let best = rows.iter().map(|r| r[h]).fold(f64::NEG_INFINITY, f64::max);
            assert!(best >= ev[h] - 1e-3, "hand {h}: best {best} < average {}", ev[h]);
        }
    }

    /// Separable bunching on a suit-reduced turn: the villain's first decision (IP's after a check) read by rank, twins alike.
    fn trusted_with_bunching((board, stack, icm, hero, p): (&str, f64, bool, usize, f64), iters: u32) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 10.0, eff_stack: stack, cap: 2, ..Default::default() };
        for p in 0..2 {
            cfg.sizes[p][1].bet = vec![75.0];
            cfg.sizes[p][1].raise = vec![100.0];
            cfg.sizes[p][2].bet = vec![50.0, 150.0];
            cfg.sizes[p][2].allin = true;
        }
        let oop = Range::parse("AA,AK,KQ,QJ,T9s,77").unwrap();
        let ip = Range::parse("KQ,QJ,T9s,AJs,88,66,A8s").unwrap();
        let mut g = Game::with_options(cfg, [&oop, &ip], crate::solver::BuildOptions::default()).unwrap();
        if icm {
            g.set_icm([stack, 3.0 * stack], &[20.0, 45.0, 110.0], &[40.0, 25.0, 15.0, 10.0, 6.0]).unwrap();
        }
        let folds = vec![Range::parse("22-44,A2s-A7s,K2s-K8s,Q2s-Q9s,J2s-J8s,A2o-A9o,K2o-KTo,Q2o-QTo,J2o-JTo,T2o+,92o+,82o+,72o+").unwrap(); 5];
        let b = crate::bunching::Bunching::new(&folds, &g.cfg.board, crate::bunching::BunchingMethod::Separable).unwrap();
        g.set_bunching(&b).unwrap();
        let read = if hero == 0 { "r:0:c" } else { "r:0" };
        let (player, avg) = g.strategy_at(read).unwrap();
        let hands = &g.t.hands[player];
        let row: Vec<f32> = (0..avg.len()).map(|k| (1 + ((hands[k % hands.len()].0 >> 2) as usize + k / hands.len()) % 4) as f32).collect();
        g.lock_strategy(read, &row, None).unwrap();
        g.set_trust(hero, p).unwrap();
        for i in 0..iters {
            g.iterate();
            if i == 50 {
                nudge(&mut g);
            }
        }
        assert!(g.is_isomorphic(), "{board}: the full tree");
        g
    }

    type EachRow<'a> = dyn FnMut((usize, bool), &mut [f32], &[u32]) + 'a;

    /// Calls `f(regrets, twin)` on the rows of every turn decision with suit twins (`twin[h]`: hand `h` with the suits swapped),
    /// the free villain's too. `f` hears whose rows they are: the player, and whether he is the free villain.
    fn twin_rows(g: &mut Game, f: &mut EachRow) {
        fn go(t: &crate::solver::Tables, n: &mut Node, free: &mut Alt, f: &mut EachRow) {
            if let (Node::Action(a), Alt::Action { regrets, strat_sum, children }) = (n, free) {
                let a = &mut **a;
                for k in (0..6).filter(|&k| t.sym[k]) {
                    let twin = t.suit_perm[a.player][k].as_ref().unwrap();
                    for (i, rows) in [&mut a.regrets[..], &mut a.strat_sum[..], regrets, strat_sum].into_iter().enumerate() {
                        rows.chunks_exact_mut(twin.len()).for_each(|r| f((a.player, i > 1), r, twin));
                    }
                }
                a.children.iter_mut().zip(children).for_each(|(c, x)| go(t, c, x, f));
            }
        }
        go(&g.t, &mut g.root, &mut g.trust.as_mut().unwrap().alt, f);
    }

    /// One of each two twins gets rows a rounding error higher: what the separable sweep does now and then, at iterations that
    /// differ from machine to machine.
    fn nudge(g: &mut Game) {
        twin_rows(g, &mut |_, r, twin| {
            for h in (0..r.len()).filter(|&h| h < twin[h] as usize) {
                r[h] *= 1.0 + 2.0 * f32::EPSILON;
            }
        });
    }

    /// The trust game's answer on the full tree, the free villain's too. `carrier`: the same game unsolved; it takes his rows
    /// through the expansion, which starts the free villain from the villain's own.
    fn written_out(mut g: Game, mut carrier: Game) -> Game {
        fn free_rows(n: &mut Node, alt: &Alt) {
            match (n, alt) {
                (Node::Action(a), Alt::Action { regrets, strat_sum, children }) => {
                    if !regrets.is_empty() {
                        a.regrets.copy_from_slice(regrets);
                        a.strat_sum.copy_from_slice(strat_sum);
                    }
                    a.children.iter_mut().zip(children).for_each(|(c, x)| free_rows(c, x));
                }
                (Node::Chance(c), Alt::Chance(k)) => c.children_mut().iter_mut().zip(k).for_each(|(c, x)| free_rows(c, x)),
                _ => {}
            }
        }
        free_rows(&mut carrier.root, &g.trust.as_ref().unwrap().alt);
        carrier.expand_isomorphic();
        g.expand_isomorphic();
        g.trust.as_mut().unwrap().alt = carrier.trust.take().unwrap().alt;
        g
    }

    /// Suit twins stay tied in the read's tree and in the free villain's: the trust game's gain is the one its answer has on
    /// the full tree. (Untied, AsTs6d3d reports 0.00019 where it gives up 0.00117.)
    #[test]
    fn trust_with_separable_bunching_reports_the_true_gain() {
        for spot in [("AsTs6d3d", 12.0, true, 1, 0.3), ("KsKh4d7c", 25.0, false, 0, 0.7)] {
            let mut g = trusted_with_bunching(spot, 1000);
            let mut apart = 0.0f32;
            twin_rows(&mut g, &mut |_, r, twin| apart = r.iter().zip(twin).fold(apart, |m, (x, &q)| m.max((x - r[q as usize]).abs())));
            let said = g.trust_readout().unwrap();
            let full = written_out(g, trusted_with_bunching(spot, 0));
            assert!(!full.is_isomorphic());
            let truly = full.trust_readout().unwrap();
            println!("| {spot:?} | {:.8} | {:.8} | free {:.8} {:.8} | {apart:.1e}", said.exploitability, truly.exploitability, said.gap_free, truly.gap_free);
            for (x, y) in [(said.exploitability, truly.exploitability), (said.gap_hero, truly.gap_hero), (said.gap_free, truly.gap_free), (said.ev_vs_free, truly.ev_vs_free)] {
                assert!((x - y).abs() < 1e-5, "{spot:?}: {x} reported, {y} on the full tree");
            }
            assert_eq!(apart, 0.0, "{spot:?}: suit twins apart");
        }
    }

    /// Suit twins set apart by hand, of the hero, of the read or of the free villain alone, or of all three: every number of the
    /// readout is the one the answer has with every suit written out. Tied, no left-out card is walked on its own.
    #[test]
    fn a_trusted_read_is_measured_as_twins_play() {
        for spot in [("AsTs6d3d", 12.0, true, 1, 0.3), ("KsKh4d7c", 25.0, false, 0, 0.7)] {
            let (hero, villain) = (spot.3, 1 - spot.3);
            for parted in [vec![(hero, false)], vec![(villain, false)], vec![(villain, true)], vec![(hero, false), (villain, false), (villain, true)]] {
                let mut g = trusted_with_bunching(spot, 40);
                assert_eq!(g.trust_readout().unwrap().apart, 0, "{spot:?}: tied twins are read from each other");
                // The free villain's go the other way round than the read's.
                let mut row = 0;
                twin_rows(&mut g, &mut |who, r, twin| {
                    row += 1;
                    if parted.contains(&who) {
                        for h in (0..r.len()).filter(|&h| (h < twin[h] as usize) != who.1 && h != twin[h] as usize) {
                            r[h] *= [0.05, 1.0, 20.0][row % 3];
                        }
                    }
                });
                let said = g.trust_readout().unwrap();
                assert!(said.apart > 0, "{spot:?}, {parted:?}: went unnoticed");
                // As the app's loop reads it: the average is the trust game's, and what the check walked is told with it.
                let (now, both) = (g.gains(Rule::Average, true), said.gains(g.gains(Rule::Average, true)));
                assert_eq!((both.average, both.gain[hero], both.apart), (said.exploitability, said.gap_hero, now.apart + said.apart), "{spot:?}, {parted:?}");
                let truly = written_out(g, trusted_with_bunching(spot, 0)).trust_readout().unwrap();
                println!("{spot:?} {parted:?}: {:.6} reported, {:.6} true", said.exploitability, truly.exploitability);
                let all = |r: &super::TrustReadout| [r.exploitability, r.ev_vs_read, r.ev_vs_free, r.ev_vs_mix, r.villain_best, r.gap_hero, r.gap_read, r.gap_free];
                for (i, (x, y)) in all(&said).into_iter().zip(all(&truly)).enumerate() {
                    assert!((x - y).abs() < 3e-5, "{spot:?}, {parted:?}, number {i}: {x} reported, {y} on the full tree");
                }
            }
        }
    }
}
