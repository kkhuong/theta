//! Trust the read before the flop: Restricted Nash Response (Johanson, Zinkevich & Bowling,
//! "Computing Robust Counter-Strategies", NIPS 2007) on the enumerated engine.
//!
//! The idea and the readout follow GTOpen's preflop hero mode (github.com/MatthewPDingle/GTOpen,
//! Apache-2.0; docs/technical_reference.md "Trust the read (preflop hero mode)"); the code is
//! theta's own, on HRC's delta-updated tree.
//!
//! A *ruled* seat has a read: a whole strategy at every one of its decisions (theta-api's player
//! models make it). With trust `p` the seat is, for the whole hand, its read with probability `p`
//! and otherwise a *free type* that keeps learning; each ruled seat independently. Nobody else
//! knows which type they face, so the tree carries the mixture. Its behaviour at a decision is
//! the two types' strategies weighted by how likely each type is to have got there:
//!
//! ```text
//! λ(h) = p·R_read(h) / (p·R_read(h) + (1-p)·R_free(h)),   σ = λ·read + (1-λ)·free
//! ```
//!
//! with `R_type(h)` the product of that type's own strategies above the decision, so the reach
//! the end nodes receive is exactly `p·R_read + (1-p)·R_free`. The values are exact wherever a
//! player's values are linear in each opponent's reach (2-way pots, fold wins, the three-way
//! tables, chip EV and ICM on final stacks alike), since a class's EV never depends on its own
//! player's reach.
//!
//! The free type learns with the solver's algorithm (Fictitious Play or CFR+) on its own
//! strategy, step state and regrets, from its own continuation values: the bottom-up pass keeps
//! one extra EV slot per ruled seat (`ev_slots`), and the top-down pass two extra reach slots per
//! ruled seat (read and free, `reach_slots`).
//!
//! Anchors: `p = 1` plays the read at every decision of the seat, exactly as locking those
//! decisions at the read does (the hero's maximal exploit; same strategies to the last bit with
//! Fictitious Play); `p = 0` is the unlocked solve (same to the last bit when the trust is set on
//! a fresh solver).

use super::*;

/// A ruled seat's decision: its read, the free type's strategy and that type's learning state.
#[derive(Debug, Clone)]
pub(crate) struct NodeRnr {
    pub(crate) read: Vec<Hands>,
    pub(crate) free: Vec<Hands>,
    pub(crate) free_evs: Vec<Option<HandEvs>>,
    pub(crate) fp_active: Option<f64>,
    pub(crate) regrets: Option<Vec<Hands>>,
}

/// The trust level and the ruled seats (their order gives the extra slots).
#[derive(Debug, Clone)]
pub(crate) struct Rnr {
    pub(crate) p: f64,
    pub(crate) seats: Vec<usize>,
}

impl NodeRnr {
    /// Exchanges the free type's strategy and learning state with the decision's own (twice
    /// puts everything back).
    pub(crate) fn swap_into(&mut self, d: &mut Decision) {
        std::mem::swap(&mut d.strategy, &mut self.free);
        std::mem::swap(&mut d.child_evs, &mut self.free_evs);
        std::mem::swap(&mut d.fp_active, &mut self.fp_active);
        std::mem::swap(&mut d.regrets, &mut self.regrets);
    }

    /// The strategy the others face: each class's two types weighted by their reach (`None`: 1).
    pub(crate) fn mixture(&self, p: f64, read_reach: Option<&Hands>, free_reach: Option<&Hands>) -> Vec<Hands> {
        let n = self.read.len();
        let mut out = vec![vec![0.0; N]; n];
        for h in 0..N {
            let rr = read_reach.map_or(1.0, |r| r[h]);
            let rf = free_reach.map_or(1.0, |r| r[h]);
            let den = p * rr + (1.0 - p) * rf;
            let lambda = if den > 0.0 { p * rr / den } else { p };
            for i in 0..n {
                out[i][h] = lambda * self.read[i][h] + (1.0 - lambda) * self.free[i][h];
            }
        }
        out
    }
}

/// What the hero earns at one trust level, per hand, in the solver's units (final-stack equity).
#[derive(Debug, Clone)]
pub struct TrustReadout {
    pub trust: f64,
    /// Against the ruled seats playing their reads.
    pub ev_vs_read: f64,
    /// Against the mixture the solve faced (trust-weighted).
    pub ev_vs_mix: f64,
    /// Against the ruled seats playing their free types (who adapt to him).
    pub ev_vs_adapting: f64,
}

impl Solver {
    /// Players plus one EV slot per ruled seat (its free type).
    pub(crate) fn ev_slots(&self) -> usize {
        self.setup.players() + self.rnr.as_ref().map_or(0, |r| r.seats.len())
    }

    /// Players plus two reach slots per ruled seat (read, free).
    pub(crate) fn reach_slots(&self) -> usize {
        self.setup.players() + 2 * self.rnr.as_ref().map_or(0, |r| r.seats.len())
    }

    /// The seat an EV slot belongs to.
    pub(crate) fn slot_seat(&self, slot: usize) -> usize {
        let n = self.setup.players();
        if slot < n {
            slot
        } else {
            self.rnr.as_ref().map(|r| r.seats[slot - n]).expect("an extra slot without a ruled seat")
        }
    }

    /// The free type's EV slot of `seat`, when it is ruled.
    pub(crate) fn free_slot(&self, seat: usize) -> Option<usize> {
        let r = self.rnr.as_ref()?;
        r.seats.iter().position(|&s| s == seat).map(|k| self.setup.players() + k)
    }

    /// The trust level and the seat's index among the ruled seats, when it is ruled.
    pub(crate) fn rnr_of(&self, seat: usize) -> Option<(f64, usize)> {
        let r = self.rnr.as_ref()?;
        r.seats.iter().position(|&s| s == seat).map(|k| (r.p, k))
    }

    /// The decision's acting player's own reach of it: the product of their strategies above.
    pub fn own_reach(&self, node: usize) -> Result<Hands, String> {
        let actor = match self.nodes.get(node).map(|n| &n.kind) {
            Some(NodeKind::Decision(d)) => d.actor,
            _ => return Err(format!("node {node} is not a decision")),
        };
        Ok(self.reach_by(node, actor, |d| &d.strategy))
    }

    fn reach_by(&self, node: usize, player: usize, rows: impl Fn(&Decision) -> &Vec<Hands>) -> Hands {
        let mut reach = vec![1.0; N];
        let mut at = node;
        while let Some((parent, position)) = self.nodes[at].parent {
            if let NodeKind::Decision(d) = &self.nodes[parent].kind {
                if d.actor == player {
                    let row = &rows(d)[position];
                    for h in 0..N {
                        reach[h] *= row[h];
                    }
                }
            }
            at = parent;
        }
        reach
    }

    /// Sets a decision's whole strategy (`rows[action][class]`) and brings the end nodes below
    /// up to date (the reach deltas, as [`Self::lock`] does). Locks are left as they are.
    pub fn set_strategy(&mut self, node: usize, rows: &[Hands]) -> Result<(), String> {
        let (actor, children) = match self.nodes.get(node).map(|n| &n.kind) {
            Some(NodeKind::Decision(d)) => (d.actor, d.children.clone()),
            _ => return Err(format!("node {node} is not a decision")),
        };
        let n = children.len();
        ensure!(rows.len() == n && rows.iter().all(|r| r.len() == N), "node {node}: {n} rows of {N} classes");
        for h in 0..N {
            let total: f64 = (0..n).map(|i| rows[i][h]).sum();
            ensure!(rows.iter().all(|r| r[h] >= 0.0 && r[h].is_finite()) && (total - 1.0).abs() < 1e-9, "node {node}: class {h} does not add up to 1 ({total})");
        }
        let reach = self.reach_by(node, actor, |d| &d.strategy);
        let NodeKind::Decision(d) = &mut self.nodes[node].kind else { unreachable!() };
        let old = std::mem::replace(&mut d.strategy, rows.to_vec());
        let moved = d.first_moved();
        // The first child carries the player's whole reach and needs no update. A two-way showdown
        // reached by a closing check (the big blind's check after a limp) starts the checker, on a
        // fresh tree, with every hand (`initialise`) rather than his reach times the strategy, so
        // the delta there is taken from what the end node holds (stream W32: a big-blind model in
        // a tree where the small blind can limp failed with "children outweigh the node").
        for i in moved..n {
            let child = &self.nodes[children[i]];
            let closing_check = child.edge.first().is_some_and(|a| a.kind == ActionKind::Check || (a.kind == ActionKind::Call && a.amount == 0));
            let held = match (&child.kind, child.local(actor)) {
                (NodeKind::End(e), Some(local)) if closing_check && e.kind == EndKind::Showdown2 => Some(e.reach[local].clone()),
                _ => None,
            };
            let delta: Hands = match held {
                Some(held) => (0..N).map(|h| rows[i][h] * reach[h] - held[h]).collect(),
                None => (0..N).map(|h| (rows[i][h] - old[i][h]) * reach[h]).collect(),
            };
            if delta.iter().any(|&x| x != 0.0) {
                self.push_reach(children[i], actor, &delta)?;
            }
        }
        self.strategies_set();
        self.refresh_tilts(node)?;
        Ok(())
    }

    /// [`Self::set_strategy`], then every action of the decision is locked: the solver leaves it alone.
    pub fn lock_strategy(&mut self, node: usize, rows: &[Hands]) -> Result<(), String> {
        self.set_strategy(node, rows)?;
        let NodeKind::Decision(d) = &mut self.nodes[node].kind else { unreachable!() };
        d.locked = vec![true; d.children.len()];
        Ok(())
    }

    /// Turns trust the read on: `reads` is a whole strategy for every decision of each ruled seat
    /// (the seats are those decisions' players), `p` the trust (0 to 1). The free types start
    /// from the decisions' current strategies and learning state. Setting new reads replaces the
    /// old ones; to change only the level (a sweep, warm) use [`Self::set_trust_level`].
    pub fn set_trust(&mut self, reads: &[(usize, Vec<Hands>)], p: f64) -> Result<(), String> {
        ensure!((0.0..=1.0).contains(&p), "trust is between 0 and 1");
        self.clear_trust();
        let mut seats: Vec<usize> = Vec::new();
        for (node, rows) in reads {
            let Some(NodeKind::Decision(d)) = self.nodes.get(*node).map(|n| &n.kind) else {
                return Err(format!("node {node} is not a decision"));
            };
            ensure!(rows.len() == d.children.len() && rows.iter().all(|r| r.len() == N), "node {node}: the read needs {} rows of {N}", d.children.len());
            if !seats.contains(&d.actor) {
                seats.push(d.actor);
            }
        }
        // Every decision of a ruled seat needs its read.
        for (i, node) in self.nodes.iter().enumerate() {
            if let NodeKind::Decision(d) = &node.kind {
                ensure!(!seats.contains(&d.actor) || reads.iter().any(|(n, _)| *n == i), "decision {} ({}) of a ruled seat has no read", i, node.path_string());
            }
        }
        for (node, rows) in reads {
            let NodeKind::Decision(d) = &mut self.nodes[*node].kind else { unreachable!() };
            d.rnr = Some(Box::new(NodeRnr {
                read: rows.clone(),
                free: d.strategy.clone(),
                free_evs: Vec::new(),
                fp_active: d.fp_active,
                regrets: d.regrets.clone(),
            }));
        }
        self.rnr = Some(Rnr { p, seats });
        self.apply_mixture()
    }

    /// A new trust level for the reads already set; the free types keep what they learned.
    pub fn set_trust_level(&mut self, p: f64) -> Result<(), String> {
        ensure!((0.0..=1.0).contains(&p), "trust is between 0 and 1");
        let Some(r) = self.rnr.as_mut() else { return Err("trust the read is not on".into()) };
        r.p = p;
        self.apply_mixture()
    }

    /// The trust level and the ruled seats, when trust the read is on.
    pub fn trust(&self) -> Option<(f64, Vec<usize>)> {
        self.rnr.as_ref().map(|r| (r.p, r.seats.clone()))
    }

    /// Turns trust the read off; the decisions keep the strategies they play now.
    pub fn clear_trust(&mut self) {
        self.rnr = None;
        for node in &mut self.nodes {
            if let NodeKind::Decision(d) = &mut node.kind {
                d.rnr = None;
            }
        }
    }

    /// The read and the free type's strategy of a ruled decision.
    pub fn trust_rows(&self, node: usize) -> Option<(&[Hands], &[Hands])> {
        match self.nodes.get(node).map(|n| &n.kind) {
            Some(NodeKind::Decision(d)) => d.rnr.as_ref().map(|r| (r.read.as_slice(), r.free.as_slice())),
            _ => None,
        }
    }

    /// Every ruled decision plays the mixture for the current level (in tree order, so each
    /// reach above is already current).
    fn apply_mixture(&mut self) -> Result<(), String> {
        let Some(r) = self.rnr.clone() else { return Ok(()) };
        for i in 0..self.nodes.len() {
            let NodeKind::Decision(d) = &self.nodes[i].kind else { continue };
            let Some(nr) = &d.rnr else { continue };
            let actor = d.actor;
            let rr = self.reach_by(i, actor, |d| &d.rnr.as_ref().expect("ruled seat's decision").read);
            let rf = self.reach_by(i, actor, |d| &d.rnr.as_ref().expect("ruled seat's decision").free);
            let mix = nr.mixture(r.p, Some(&rr), Some(&rf));
            self.set_strategy(i, &mix)?;
        }
        Ok(())
    }

    /// What `hero` earns at the current level: against the reads, the mixture and the free types
    /// (each on a copy of the tree with the ruled decisions set to that type).
    pub fn trust_readout(&self, hero: usize) -> Result<TrustReadout, String> {
        let Some(r) = &self.rnr else { return Err("trust the read is not on".into()) };
        let ev_vs_mix = self.ev(hero)?;
        let mut copy = self.clone();
        copy.clear_trust();
        let ruled: Vec<usize> = (0..self.nodes.len()).filter(|&i| self.trust_rows(i).is_some()).collect();
        for &i in &ruled {
            copy.set_strategy(i, self.trust_rows(i).expect("ruled").0)?;
        }
        // The showdowns' bunching tables go with these strategies too, not with the mixture's.
        copy.iterate(0)?;
        let ev_vs_read = copy.ev(hero)?;
        for &i in &ruled {
            copy.set_strategy(i, self.trust_rows(i).expect("ruled").1)?;
        }
        copy.iterate(0)?;
        let ev_vs_adapting = copy.ev(hero)?;
        Ok(TrustReadout { trust: r.p, ev_vs_read, ev_vs_mix, ev_vs_adapting })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{CheckRules, SimpleRules, TreeRules};

    fn solver(algorithm: AlgorithmKind) -> Solver {
        // Heads-up 6bb: the small blind can complete, so he decides twice on a line.
        let setup = HandSetup::new(vec![60_000, 60_000], 10_000, 5_000, 1_000).with_compat(crate::betting::Compat::Hrc);
        let rules = TreeRules::Simple(SimpleRules { sb_complete: true, ..SimpleRules::default() });
        Solver::with_rules(setup, EquityModel::ChipEv { rake: None }, 3, algorithm, &rules, CheckRules::default()).unwrap()
    }

    /// A read for every decision of `seat`: tight and passive, whatever the tree.
    fn reads(s: &Solver, seat: usize) -> Vec<(usize, Vec<Hands>)> {
        let rank = crate::nash::sklansky_rank();
        s.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let d = n.decision()?;
                (d.actor == seat).then(|| {
                    let k = d.children.len();
                    let rows: Vec<Hands> = (0..k)
                        .map(|a| (0..N).map(|h| {
                            // The best 20 % of classes by Sklansky rank take the last action, the rest the first.
                            let strong = rank[h] < 34;
                            if a == k - 1 { if strong { 1.0 } else { 0.0 } } else if a == 0 { if strong { 0.0 } else { 1.0 } } else { 0.0 }
                        }).collect())
                        .collect();
                    (i, rows)
                })
            })
            .collect()
    }

    fn strategies(s: &Solver) -> Vec<Vec<Hands>> {
        s.nodes.iter().filter_map(|n| n.decision().map(|d| d.strategy.clone())).collect()
    }

    fn max_diff(a: &[Vec<Hands>], b: &[Vec<Hands>]) -> f64 {
        let mut m = 0f64;
        for (x, y) in a.iter().zip(b) {
            for (r, q) in x.iter().zip(y) {
                for (u, v) in r.iter().zip(q) {
                    m = m.max((u - v).abs());
                }
            }
        }
        m
    }

    #[test]
    fn trust_one_is_the_locked_solve_and_zero_the_unlocked() {
        for algorithm in [AlgorithmKind::FictitiousPlay, AlgorithmKind::CfrPlus { seed: 3 }] {
            let fp = matches!(algorithm, AlgorithmKind::FictitiousPlay);
            let base = solver(algorithm);
            let seat = 0;
            let r = reads(&base, seat);
            assert!(r.len() >= 2, "the small blind decides more than once");

            let mut locked = base.clone();
            for (i, rows) in &r {
                locked.lock_strategy(*i, rows).unwrap();
            }
            locked.iterate(200).unwrap();
            let mut full = base.clone();
            full.set_trust(&r, 1.0).unwrap();
            full.iterate(200).unwrap();
            let d1 = max_diff(&strategies(&locked), &strategies(&full));
            let e1 = (locked.ev(1).unwrap() - full.ev(1).unwrap()).abs();

            let mut free = base.clone();
            free.iterate(200).unwrap();
            let mut zero = base.clone();
            zero.set_trust(&r, 0.0).unwrap();
            zero.iterate(200).unwrap();
            let d0 = max_diff(&strategies(&free), &strategies(&zero));
            let e0 = (free.ev(1).unwrap() - zero.ev(1).unwrap()).abs();
            if fp {
                assert_eq!(d1, 0.0, "trust 1 = locked, bit for bit");
                assert_eq!(d0, 0.0, "trust 0 = unlocked, bit for bit");
            } else {
                // CFR+'s early random partial updates draw from one generator, which the free type shares.
                assert!(e1 < 0.02 * 10_000.0 && e0 < 0.02 * 10_000.0, "CFR+: EVs {e1} {e0}");
            }
            assert!(e1 <= 1e-9 || !fp);
            assert!(e0 <= 1e-9 || !fp);
        }
    }

    /// Each number of the readout is that of a solver with those strategies: the showdowns' bunching tables too, which hold what the ruled
    /// player folds. (Until 2026-12-25 they were the mixture's.)
    #[test]
    fn the_readout_knows_what_each_type_folds() {
        let setup = HandSetup::new(vec![120_000; 4], 10_000, 5_000, 0).with_compat(crate::betting::Compat::Fixed);
        let mut s = Solver::with_rules(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay, &TreeRules::PushFold, CheckRules::default()).unwrap();
        s.set_bunching(crate::bunching::Bunching::Folded).unwrap();
        let read = reads(&s, 0);
        s.set_trust(&read, 0.5).unwrap();
        s.iterate(60).unwrap();
        let said = s.trust_readout(3).unwrap();
        for (free, said) in [(false, said.ev_vs_read), (true, said.ev_vs_adapting)] {
            let mut of = s.clone();
            of.clear_trust();
            for (i, _) in &read {
                let (r, f) = s.trust_rows(*i).unwrap();
                of.set_strategy(*i, if free { f } else { r }).unwrap();
            }
            let stale = of.ev(3).unwrap();
            of.iterate(0).unwrap();
            let (now, before) = ((of.ev(3).unwrap() - said).abs(), (stale - said).abs());
            println!("free {free}: {before} chips off with the mixture's tables");
            // (The readout sets one type after the other: the last bits may differ.)
            assert!(now < 1e-9 && before > 1e-3, "free {free}: {now} chips off, with the mixture's tables {before}");
        }
    }

    #[test]
    fn readout_orders_the_levels() {
        let base = solver(AlgorithmKind::FictitiousPlay);
        let r = reads(&base, 0);
        let mut s = base.clone();
        s.set_trust(&r, 1.0).unwrap();
        s.iterate(300).unwrap();
        let full = s.trust_readout(1).unwrap();
        s.set_trust_level(0.5).unwrap();
        s.restart();
        s.iterate(300).unwrap();
        let half = s.trust_readout(1).unwrap();
        s.set_trust_level(0.0).unwrap();
        s.restart();
        s.iterate(300).unwrap();
        let none = s.trust_readout(1).unwrap();
        // Against the read, full trust earns most; against an adapting villain, it risks most.
        assert!(full.ev_vs_read >= half.ev_vs_read - 1.0 && half.ev_vs_read >= none.ev_vs_read - 1.0, "{full:?} {half:?} {none:?}");
        assert!(full.ev_vs_read > none.ev_vs_read, "a tight passive read is worth exploiting: {full:?} {none:?}");
        assert!((full.ev_vs_mix - full.ev_vs_read).abs() < 1e-6, "at 100 % the mixture is the read");
        assert!((none.ev_vs_mix - none.ev_vs_adapting).abs() < 1e-6, "at 0 % the mixture is the free type");
    }
}
