//! Expected values and best responses of a solved tree, from its strategies alone.
//!
//! The game the enumerated engine documents: the players who put chips in (or checked) are dealt hands together, a
//! player who folded without acting leaves no trace, and the first action of a decision gets whatever weight the other
//! actions leave. With two players that is hold'em exactly.

use theta_preflop::compat::Compat;
use theta_preflop::hands::{class_weight, NUM_CLASSES as N};
use theta_preflop::nash::{EndKind, NodeKind, Solver};
use theta_preflop::{preflop, preflop3};

pub struct Values<'a> {
    s: &'a Solver,
    /// `[node][player][class]`: how often each class comes to the node, over the player's own actions.
    reach: Vec<Vec<Vec<f64>>>,
    prior: Vec<f64>,
    /// Weights and ends by node and player: the same ones are asked for again and again.
    known: std::cell::RefCell<std::collections::HashMap<(bool, usize, usize), Vec<f64>>>,
}

/// Value and weight.
type Vw = (f64, f64);

impl<'a> Values<'a> {
    pub fn new(s: &'a Solver) -> Values<'a> {
        let n = s.setup.players();
        let mut reach = vec![vec![vec![1.0; N]; n]; s.nodes.len()];
        for at in 0..s.nodes.len() {
            if let NodeKind::Decision(d) = &s.nodes[at].kind {
                for (i, &child) in d.children.iter().enumerate() {
                    let mut r = reach[at].clone();
                    for (r, s) in r[d.actor].iter_mut().zip(&d.strategy[i]) {
                        *r *= s;
                    }
                    reach[child] = r;
                }
            }
        }
        Values { s, reach, prior: (0..N).map(|c| class_weight(c) as f64 / 1326.0).collect(), known: Default::default() }
    }

    /// Who is dealt a hand at the node: everyone who has checked, called or raised on the way.
    fn dealt(&self, node: usize) -> Vec<usize> {
        let mut who: Vec<usize> = self.s.nodes[node]
            .path
            .iter()
            .filter(|a| a.kind != theta_preflop::betting::ActionKind::Fold)
            .map(|a| a.player as usize)
            .collect();
        who.sort_unstable();
        who.dedup();
        who
    }

    /// The weight of the node for each class of `p`, over the hands of the others (their reach; not `p`'s own).
    fn weights(&self, node: usize, p: usize) -> Vec<f64> {
        self.once(false, node, p, || self.work_out_weights(node, p))
    }

    fn end(&self, node: usize, p: usize) -> Vec<f64> {
        self.once(true, node, p, || self.work_out_end(node, p))
    }

    fn once(&self, end: bool, node: usize, p: usize, f: impl FnOnce() -> Vec<f64>) -> Vec<f64> {
        if let Some(v) = self.known.borrow().get(&(end, node, p)) {
            return v.clone();
        }
        let v = f();
        self.known.borrow_mut().insert((end, node, p), v.clone());
        v
    }

    fn work_out_weights(&self, node: usize, p: usize) -> Vec<f64> {
        let who = self.dealt(node);
        let r = &self.reach[node];
        let others: Vec<usize> = who.iter().copied().filter(|&q| q != p).collect();
        // A player still to act holds a hand too, which takes cards from the others' ranges; one who folded without
        // acting leaves no trace.
        let gone = !who.contains(&p) && self.s.nodes[node].path.iter().any(|a| a.player as usize == p);
        match if gone && !others.is_empty() { 9 } else { others.len() } {
            0 => self.prior.clone(),
            1 => (0..N)
                .map(|h| (0..N).map(|o| preflop::matchup(h, o, Compat::Fixed).frequency() * r[others[0]][o]).sum())
                .collect(),
            2 => {
                let t = preflop3::table(Compat::Fixed).unwrap();
                (0..N)
                    .map(|h| {
                        let mut sum = 0.0;
                        for a in (0..N).filter(|&a| r[others[0]][a] > 0.0) {
                            for b in (0..N).filter(|&b| r[others[1]][b] > 0.0) {
                                sum += t.frequency(h, a, b) * r[others[0]][a] * r[others[1]][b];
                            }
                        }
                        sum
                    })
                    .collect()
            }
            // Four hands: no table; the class of the fourth tells nothing.
            _ => {
                let w = self.weights(node, others[0]);
                let total: f64 = (0..N).map(|h| w[h] * r[others[0]][h]).sum();
                self.prior.iter().map(|x| x * total).collect()
            }
        }
    }

    /// Value of an end for each class of `p`.
    fn work_out_end(&self, node: usize, p: usize) -> Vec<f64> {
        let NodeKind::End(e) = &self.s.nodes[node].kind else { unreachable!() };
        let r = &self.reach[node];
        let eq = &e.equity[p];
        let who = &self.s.nodes[node].players;
        match e.kind {
            EndKind::Showdown2 => {
                let (a, b) = (who[0], who[1]);
                let of = |x: usize, y: usize| {
                    let m = preflop::matchup(x, y, Compat::Fixed);
                    [m.tie, m.win, m.lose]
                };
                if p != a && p != b {
                    let (mut v, mut w) = (0.0, 0.0);
                    for x in 0..N {
                        for y in 0..N {
                            for (k, f) in of(x, y).into_iter().enumerate() {
                                v += f * r[a][x] * r[b][y] * eq[k];
                                w += f * r[a][x] * r[b][y];
                            }
                        }
                    }
                    return vec![if w > 0.0 { v / w } else { 0.0 }; N];
                }
                (0..N)
                    .map(|h| {
                        let (mut v, mut w) = (0.0, 0.0);
                        let other = if p == a { &r[b] } else { &r[a] };
                        for (o, ro) in other.iter().enumerate() {
                            let f = if p == a { of(h, o) } else { of(o, h) };
                            for k in 0..3 {
                                v += f[k] * ro * eq[k];
                                w += f[k] * ro;
                            }
                        }
                        if w > 0.0 { v / w } else { 0.0 }
                    })
                    .collect()
            }
            EndKind::Showdown3 => {
                let t = preflop3::table(Compat::Fixed).unwrap();
                let mine = who.iter().position(|&q| q == p);
                let mut v = vec![0.0; N];
                let mut w = vec![0.0; N];
                let live: Vec<Vec<usize>> = (0..3).map(|i| (0..N).filter(|&h| mine == Some(i) || r[who[i]][h] > 0.0).collect()).collect();
                for &x in &live[0] {
                    for &y in &live[1] {
                        for &z in &live[2] {
                            let hands = [x, y, z];
                            let mut f = 1.0;
                            for i in 0..3 {
                                if mine != Some(i) {
                                    f *= r[who[i]][hands[i]];
                                }
                            }
                            let at = mine.map_or(0, |i| hands[i]);
                            for (k, q) in t.results(x, y, z).into_iter().enumerate() {
                                if q > 0.0 {
                                    v[at] += q * f * eq[k];
                                    w[at] += q * f;
                                }
                            }
                        }
                    }
                }
                if mine.is_none() {
                    return vec![if w[0] > 0.0 { v[0] / w[0] } else { 0.0 }; N];
                }
                (0..N).map(|h| if w[h] > 0.0 { v[h] / w[h] } else { 0.0 }).collect()
            }
            _ => vec![eq[0]; N],
        }
    }

    /// Value of the node for each class of `p` and its weight; `best`: with `p` playing their best action everywhere.
    pub fn classes(&self, node: usize, p: usize, best: bool) -> (Vec<f64>, Vec<f64>) {
        let w = self.weights(node, p);
        let NodeKind::Decision(d) = &self.s.nodes[node].kind else { return (self.end(node, p), w) };
        let kids: Vec<(Vec<f64>, Vec<f64>)> = d.children.iter().map(|&c| self.classes(c, p, best)).collect();
        let mut v = vec![0.0; N];
        for h in 0..N {
            v[h] = if d.actor == p {
                if best {
                    // Nodelocked actions keep their share; the rest goes to the best of the others.
                    let locked = |i: usize| self.s.is_locked(node, i);
                    let fixed: f64 = (0..kids.len()).filter(|&i| locked(i)).map(|i| d.strategy[i][h]).sum();
                    let kept: f64 = (0..kids.len()).filter(|&i| locked(i)).map(|i| d.strategy[i][h] * kids[i].0[h]).sum();
                    let top = (0..kids.len()).filter(|&i| !locked(i)).map(|i| kids[i].0[h]).fold(f64::NEG_INFINITY, f64::max);
                    kept + if top.is_finite() { (1.0 - fixed) * top } else { 0.0 }
                } else {
                    kids.iter().zip(&d.strategy).map(|(k, s)| k.0[h] * s[h]).sum()
                }
            } else {
                let taken: f64 = kids[1..].iter().map(|k| k.1[h]).sum();
                let sum: f64 = kids[1..].iter().map(|k| k.0[h] * k.1[h]).sum::<f64>() + kids[0].0[h] * (w[h] - taken).max(0.0);
                if w[h] > 1e-15 { sum / w[h] } else { 0.0 }
            };
        }
        (v, w)
    }

    /// `p`'s value at the root, and with their best response: over all hands together, as the engine documents it
    /// (with three hands in, a fold's share is what the calls leave of the whole, not class by class).
    pub fn root(&self, p: usize, best: bool) -> f64 {
        self.whole(0, p, best).0
    }

    fn whole(&self, node: usize, p: usize, best: bool) -> Vw {
        let average = |v: &[f64], w: &[f64]| v.iter().zip(w).map(|(v, w)| v * w).sum::<f64>() / w.iter().sum::<f64>().max(1e-300);
        let who = self.dealt(node);
        let total: f64 = match who.first() {
            None => 1.0,
            Some(&q) => self.weights(node, q).iter().zip(&self.reach[node][q]).map(|(w, r)| w * r).sum(),
        };
        let NodeKind::Decision(d) = &self.s.nodes[node].kind else {
            let NodeKind::End(e) = &self.s.nodes[node].kind else { unreachable!() };
            if e.states.len() == 1 {
                return (e.equity[p][0], total);
            }
            let v = if !self.s.nodes[node].players.contains(&p) {
                self.end(node, p)[0]
            } else {
                // `p`'s own value for each class, weighted by how often the class is in this showdown.
                let v = self.end(node, p);
                let w = self.showdown_weights(node, p);
                average(&v, &w)
            };
            return (v, total);
        };
        let kids: Vec<Vw> = d.children.iter().map(|&c| self.whole(c, p, best && d.actor != p)).collect();
        let taken: f64 = kids[1..].iter().map(|k| k.1).sum();
        let sum = kids[1..].iter().map(|k| k.0 * k.1).sum::<f64>() + kids[0].0 * (total - taken).max(0.0);
        let mut v = if total > 1e-15 { sum / total } else { 0.0 };
        if best && d.actor == p {
            let (own, w) = self.classes(node, p, false);
            let (top, _) = self.classes(node, p, true);
            v += average(&top, &w) - average(&own, &w);
        }
        (v, total)
    }

    /// How often each class of `p` is in the showdown `node`, only the showdown's players counted.
    fn showdown_weights(&self, node: usize, p: usize) -> Vec<f64> {
        let who = &self.s.nodes[node].players;
        let r = &self.reach[node];
        let o: Vec<usize> = who.iter().copied().filter(|&q| q != p).collect();
        (0..N)
            .map(|h| {
                let mut sum = 0.0;
                for a in (0..N).filter(|&a| r[o[0]][a] > 0.0) {
                    if o.len() == 1 {
                        sum += preflop::matchup(h, a, Compat::Fixed).frequency() * r[o[0]][a];
                    } else {
                        let t = preflop3::table(Compat::Fixed).unwrap();
                        for b in (0..N).filter(|&b| r[o[1]][b] > 0.0) {
                            sum += t.frequency(h, a, b) * r[o[0]][a] * r[o[1]][b];
                        }
                    }
                }
                sum * r[p][h]
            })
            .collect()
    }
}
