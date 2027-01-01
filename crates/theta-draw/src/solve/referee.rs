//! Tiny exact Badugi game: the referee for sampled solvers.
//!
//! A heads-up hand from the betting round after the second draw: one betting round, the last
//! draw, and the last betting round. The deck is a short list of cards and the deals are a
//! weighted list. Every replacement card is enumerated.
//!
//! The public tree and all payoffs are read off [`Hand`]. Seat 0 has the button; seat 1 acts
//! and draws first. Each player remembers the hand they were dealt, so recall is perfect.
//! Payoffs are net chips for the whole hand, the same convention as [`crate::LastRound`].

use super::error::SolveError;
use crate::hands::draw_value::Rng;
use crate::hands::Combo;
use crate::rules::{BetAction, Hand, Phase, Setup};
use crate::solve::tree::{self, draw_masks, skip_to, Tree};
use std::cell::RefCell;
use std::collections::HashMap;
use theta_cards::badugi::parse_hand;
use theta_cards::cards::{mask_of, Card};

/// What the tiny game is played with.
#[derive(Clone, Debug)]
pub struct TinySpec {
    /// Every card in play. Cards not dealt form the stub.
    pub deck: Vec<Card>,
    /// Starting hands of seat 0 and seat 1, with a weight.
    pub deals: Vec<([Card; 4], [Card; 4], f64)>,
    /// Chips each player started the hand with. 10 each is in the pot when the game starts.
    pub stack: u32,
    /// Most cards a player may draw. 0 skips straight to the last betting round.
    pub max_draw: u8,
}

fn cards(s: &str) -> Vec<Card> {
    s.as_bytes()
        .chunks(2)
        .map(|c| theta_cards::cards::parse_card(std::str::from_utf8(c).unwrap()).unwrap())
        .collect()
}

fn hand(s: &str) -> [Card; 4] {
    parse_hand(s).unwrap()
}

/// Every compatible pair of two ranges, weighted by the product.
pub fn cross(r0: &[(&str, f64)], r1: &[(&str, f64)]) -> Vec<([Card; 4], [Card; 4], f64)> {
    let mut out = Vec::new();
    for &(a, wa) in r0 {
        for &(b, wb) in r1 {
            let (a, b) = (hand(a), hand(b));
            if mask_of(&a) & mask_of(&b) == 0 {
                out.push((a, b, wa * wb));
            }
        }
    }
    out
}

impl TinySpec {
    /// Eleven cards, one-card draws, one bet behind.
    pub fn small() -> Self {
        let r = [
            ("As2h3d4c", 1.0),
            ("As2h3d3s", 1.0),
            ("5s6h7d8c", 1.0),
            ("2h3d6h8c", 1.0),
            ("5s6h6c7d", 1.0),
            ("3s4c5s6c", 1.0),
            ("As4c8c8d", 1.0),
        ];
        Self {
            deck: cards("As2h3d3s4c5s6h6c7d8c8d"),
            deals: cross(&r, &r),
            stack: 30,
            max_draw: 1,
        }
    }

    /// A harder game: twelve cards, sixteen deals from a fixed random pool, two bets behind.
    pub fn mixed() -> Self {
        let deck = cards("Ac2d3h4s5c6d7h8s9cTdJhKs");
        let mut rng = Rng::new(2026);
        let mut deals = Vec::new();
        let mut pool = Vec::new();
        for _ in 0..10 {
            let mut d = deck.clone();
            for i in 0..4 {
                let j = i + rng.below(12 - i);
                d.swap(i, j);
            }
            pool.push([d[0], d[1], d[2], d[3]]);
        }
        for &a in &pool {
            for &b in &pool {
                if mask_of(&a) & mask_of(&b) == 0 {
                    deals.push((a, b, 1.0));
                }
            }
        }
        Self {
            deck,
            deals,
            stack: 50,
            max_draw: 1,
        }
    }
}

pub use crate::solve::tree::Act as TinyAction;

#[derive(Clone, Debug)]
enum Node {
    Decide {
        player: usize,
        stage: usize,
        children: Vec<usize>,
        actions: Vec<TinyAction>,
        draw: bool,
    },
    /// Net chips for seat 0 when it loses, ties, wins.
    End { stage: usize, pay: [f64; 3] },
}

/// One joint private history.
#[derive(Clone, Copy, Debug)]
struct Hist {
    start: [u16; 2],
    now: [u16; 2],
    dead: u64,
    parent: u32,
    /// Action index the parent took to get here.
    act: u8,
    /// Chance weight, deal included.
    w: f64,
    /// Number of equally likely outcomes of this draw.
    outs: u16,
}

/// Infosets of one decision node.
#[derive(Clone, Default)]
struct Info {
    of: Vec<u32>,
    keys: Vec<(u16, u16)>,
    draws: Vec<Vec<u8>>,
    off: Vec<usize>,
}

/// A strategy for every decision of one tiny game.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    p: Vec<f64>,
}

/// One decision as an outside solver sees it.
pub struct Decision<'a> {
    pub line: &'a [TinyAction],
    pub player: usize,
    pub dealt: [Card; 4],
    pub now: [Card; 4],
    pub actions: Vec<TinyAction>,
}

#[derive(Default)]
struct Train {
    regret: Vec<f64>,
    sum: Vec<f64>,
    /// Per stage, the histories kept this iteration. Empty keeps all.
    keep: Vec<Vec<bool>>,
    pos: f64,
    avg: f64,
    weight: f64,
    plus: bool,
}

pub struct TinyGame {
    combos: Vec<Combo>,
    nodes: Vec<Node>,
    lines: Vec<Vec<TinyAction>>,
    stages: Vec<Vec<Hist>>,
    info: Vec<Info>,
    train: RefCell<Train>,
    iters: usize,
}

#[derive(Clone, Copy)]
enum Mode<'a> {
    Train,
    Average(&'a [f64]),
    Best(&'a [f64]),
}

fn passive(h: &mut Hand) {
    while h.phase() == Phase::Betting {
        let l = h.legal_bets();
        h.bet(if l.contains(&BetAction::Check) {
            BetAction::Check
        } else {
            BetAction::Call
        })
        .unwrap();
    }
}

fn normalise(src: &[f64], out: &mut [f64]) {
    let s: f64 = src.iter().map(|x| x.max(0.0)).sum();
    for (o, x) in out.iter_mut().zip(src) {
        *o = if s > 0.0 {
            x.max(0.0) / s
        } else {
            1.0 / src.len() as f64
        };
    }
}

fn subsets(stub: &[Card], k: usize) -> Vec<Vec<Card>> {
    if k == 0 {
        return vec![vec![]];
    }
    let mut out = Vec::new();
    for i in 0..stub.len() {
        for mut rest in subsets(&stub[i + 1..], k - 1) {
            rest.push(stub[i]);
            out.push(rest);
        }
    }
    out
}

impl TinyGame {
    pub fn new(spec: &TinySpec) -> Result<Self, SolveError> {
        let deck = mask_of(&spec.deck);
        if deck.count_ones() as usize != spec.deck.len() {
            return Err(SolveError::CardTwice);
        }
        let burns = usize::from(spec.max_draw > 0);
        if spec.max_draw > 4 || spec.deck.len() < 8 + burns + 2 * spec.max_draw as usize {
            return Err(SolveError::DeckTooShort {
                cards: spec.deck.len(),
                need: 8 + burns + 2 * spec.max_draw as usize,
            });
        }
        if spec.stack < 10 {
            return Err(SolveError::StackTooShort {
                stack: spec.stack,
                least: 10,
            });
        }
        let total: f64 = spec.deals.iter().map(|d| d.2).sum();
        if spec.deals.is_empty() || total <= 0.0 {
            return Err(SolveError::NoDeals);
        }
        let mut g = TinyGame {
            combos: vec![],
            nodes: vec![],
            lines: vec![],
            stages: vec![],
            info: vec![],
            train: RefCell::default(),
            iters: 0,
        };
        let mut index: HashMap<u64, u16> = HashMap::new();
        let mut id = |g: &mut TinyGame, c: [Card; 4]| -> u16 {
            *index.entry(mask_of(&c)).or_insert_with(|| {
                g.combos.push(Combo::new(c));
                (g.combos.len() - 1) as u16
            })
        };
        let mut root = Vec::new();
        for &(a, b, w) in &spec.deals {
            let (ma, mb) = (mask_of(&a), mask_of(&b));
            if ma & mb != 0 || (ma | mb) & !deck != 0 {
                return Err(SolveError::BadDeal);
            }
            let s = [id(&mut g, a), id(&mut g, b)];
            root.push(Hist {
                start: s,
                now: s,
                dead: ma | mb,
                parent: 0,
                act: 0,
                w: w / total,
                outs: 1,
            });
        }
        g.stages.push(root);

        let mut setup = Setup::heads_up(1);
        setup.stacks = vec![spec.stack; 2];
        let mut h = Hand::start(setup)?;
        skip_to(&mut h, (spec.max_draw > 0) as u8)?;

        // Histories after each draw, in the order the rules engine asks for them.
        let mut probe = h.clone();
        passive(&mut probe);
        let masks = draw_masks(spec.max_draw);
        let mut opening = true;
        while probe.phase() == Phase::Drawing {
            let p = probe.actor().unwrap();
            let prev = g.stages.last().unwrap().clone();
            let mut next = Vec::new();
            for (i, hist) in prev.iter().enumerate() {
                let held = g.combos[hist.now[p] as usize].cards;
                let burns: Vec<Option<Card>> = if opening {
                    spec.deck
                        .iter()
                        .copied()
                        .filter(|&c| hist.dead & (1 << c) == 0)
                        .map(Some)
                        .collect()
                } else {
                    vec![None]
                };
                let burn_w = burns.len() as f64;
                for burn in burns {
                    let dead = hist.dead | burn.map_or(0, |b| 1 << b);
                    let stub: Vec<Card> = spec
                        .deck
                        .iter()
                        .copied()
                        .filter(|&c| dead & (1 << c) == 0)
                        .collect();
                    for (ai, &m) in masks.iter().enumerate() {
                        let outs = subsets(&stub, m.count_ones() as usize);
                        for o in &outs {
                            let mut c = held;
                            let mut it = o.iter();
                            for (k, x) in c.iter_mut().enumerate() {
                                if m & (1 << k) != 0 {
                                    *x = *it.next().unwrap();
                                }
                            }
                            let mut n = *hist;
                            n.now[p] = id(&mut g, c);
                            n.dead = dead | mask_of(o);
                            n.parent = i as u32;
                            n.act = ai as u8;
                            n.w = hist.w / burn_w / outs.len() as f64;
                            n.outs = outs.len() as u16;
                            next.push(n);
                        }
                    }
                }
            }
            opening = false;
            g.stages.push(next);
            probe.draw(0)?;
        }
        let mut tree = Tree::new(h, spec.max_draw, u8::MAX)?;
        g.build(&mut tree, 0, 0, &mut Vec::new());
        g.make_infos(&masks);
        Ok(g)
    }

    fn build(
        &mut self,
        tree: &mut Tree,
        at: usize,
        stage: usize,
        line: &mut Vec<TinyAction>,
    ) -> usize {
        let idx = self.nodes.len();
        self.lines.push(line.clone());
        match tree.nodes[at].clone() {
            tree::Node::End(pay) => self.nodes.push(Node::End { stage, pay }),
            tree::Node::Decide {
                player,
                bets,
                children,
            } => {
                self.nodes.push(Node::End {
                    stage,
                    pay: [0.0; 3],
                });
                let draw = bets.is_empty();
                let mut kids = Vec::new();
                for c in 0..children.len() {
                    line.push(if draw {
                        TinyAction::Draw(c as u8)
                    } else {
                        TinyAction::Bet(bets[c])
                    });
                    let k = tree.child(at, c);
                    kids.push(self.build(tree, k, stage + draw as usize, line));
                    line.pop();
                }
                self.nodes[idx] = Node::Decide {
                    player,
                    stage,
                    children: kids,
                    actions: bets.into_iter().map(TinyAction::Bet).collect(),
                    draw,
                };
            }
        }
        idx
    }

    fn make_infos(&mut self, masks: &[u8]) {
        let mut off = 0;
        for n in &self.nodes {
            let mut info = Info::default();
            if let Node::Decide {
                player,
                stage,
                actions,
                draw,
                ..
            } = n
            {
                let mut map = HashMap::new();
                for h in &self.stages[*stage] {
                    let k = (h.start[*player], h.now[*player]);
                    let next = info.keys.len() as u32;
                    let i = *map.entry(k).or_insert_with(|| {
                        info.keys.push(k);
                        info.off.push(off);
                        if *draw {
                            off += masks.len();
                            info.draws.push(masks.to_vec());
                        } else {
                            off += actions.len();
                        }
                        next
                    });
                    info.of.push(i);
                }
                info.off.push(off);
            }
            self.info.push(info);
        }
        let t = self.train.get_mut();
        t.regret = vec![0.0; off];
        t.sum = vec![0.0; off];
    }

    pub fn iterations(&self) -> usize {
        self.iters
    }

    fn actions(&self, n: usize, i: usize) -> Vec<TinyAction> {
        match &self.nodes[n] {
            Node::Decide { draw: true, .. } => self.info[n].draws[i]
                .iter()
                .map(|&m| TinyAction::Draw(m))
                .collect(),
            Node::Decide { actions, .. } => actions.clone(),
            Node::End { .. } => vec![],
        }
    }

    /// The average strategy so far.
    pub fn profile(&self) -> Profile {
        let t = self.train.borrow();
        let mut p = vec![0.0; t.sum.len()];
        for info in &self.info {
            for w in info.off.windows(2) {
                normalise(&t.sum[w[0]..w[1]], &mut p[w[0]..w[1]]);
            }
        }
        Profile { p }
    }

    /// Fill a profile from an outside strategy. `f` returns one weight per action.
    pub fn profile_from(
        &self,
        mut f: impl FnMut(&Decision) -> Vec<f64>,
    ) -> Result<Profile, SolveError> {
        let mut p = vec![0.0; self.train.borrow().sum.len()];
        for (n, node) in self.nodes.iter().enumerate() {
            let Node::Decide { player, .. } = node else {
                continue;
            };
            let info = &self.info[n];
            for (i, &(s, c)) in info.keys.iter().enumerate() {
                let d = Decision {
                    line: &self.lines[n],
                    player: *player,
                    dealt: self.combos[s as usize].cards,
                    now: self.combos[c as usize].cards,
                    actions: self.actions(n, i),
                };
                let w = f(&d);
                if w.len() != d.actions.len()
                    || w.iter().any(|x| !x.is_finite() || *x < 0.0)
                    || w.iter().sum::<f64>() <= 0.0
                {
                    return Err(SolveError::OtherActions(format!("at {:?}", d.line)));
                }
                normalise(&w, &mut p[info.off[i]..info.off[i + 1]]);
            }
        }
        Ok(Profile { p })
    }

    /// Strategy of one decision, found by public line and the actor's cards.
    pub fn strategy(
        &self,
        prof: &Profile,
        line: &[TinyAction],
        dealt: [Card; 4],
        now: [Card; 4],
    ) -> Option<Vec<(TinyAction, f64)>> {
        let n = (0..self.nodes.len())
            .find(|&n| self.lines[n] == line && matches!(self.nodes[n], Node::Decide { .. }))?;
        let (a, b) = (mask_of(&dealt), mask_of(&now));
        let info = &self.info[n];
        let i = info.keys.iter().position(|&(s, c)| {
            self.combos[s as usize].mask == a && self.combos[c as usize].mask == b
        })?;
        Some(
            self.actions(n, i)
                .into_iter()
                .zip(prof.p[info.off[i]..info.off[i + 1]].iter().copied())
                .collect(),
        )
    }

    /// Exact full-tree iterations (discounted CFR, alternating).
    pub fn iterate(&mut self, times: usize) {
        for _ in 0..times {
            self.iters += 1;
            let t = self.iters as f64;
            let ta = t.powf(1.5);
            {
                let tr = self.train.get_mut();
                (tr.pos, tr.avg, tr.weight, tr.plus) =
                    (ta / (ta + 1.0), (t / (t + 1.0)).powi(2), 1.0, false);
            }
            self.pass();
        }
    }

    /// Iterations that keep one sampled outcome per history and draw action (linear CFR+).
    /// A first customer of the referee; judge it with [`Self::exploitability`].
    pub fn iterate_sampled(&mut self, times: usize, rng: &mut Rng) {
        for _ in 0..times {
            self.iters += 1;
            let keep = self.draw_sample(rng);
            {
                let tr = self.train.get_mut();
                (tr.pos, tr.avg, tr.weight, tr.plus) = (1.0, 1.0, self.iters as f64, true);
                tr.keep = keep;
            }
            self.pass();
        }
        self.train.get_mut().keep.clear();
    }

    fn pass(&self) {
        let ones = vec![1.0; self.stages[0].len()];
        for p in 0..2 {
            self.walk(0, p, &ones, &ones, Mode::Train);
        }
    }

    fn draw_sample(&self, rng: &mut Rng) -> Vec<Vec<bool>> {
        let mut out = vec![vec![true; self.stages[0].len()]];
        for s in 1..self.stages.len() {
            let hs = &self.stages[s];
            let mut keep = vec![false; hs.len()];
            let mut i = 0;
            while i < hs.len() {
                if out[s - 1][hs[i].parent as usize] {
                    keep[i + rng.below(hs[i].outs as usize)] = true;
                }
                i += hs[i].outs as usize;
            }
            out.push(keep);
        }
        out
    }

    /// Net chips for seat 0 under `prof`.
    pub fn value_of(&self, prof: &Profile) -> f64 {
        self.eval(0, Mode::Average(&prof.p))
    }

    /// Best-response value for `p` against the other player's side of `prof`.
    pub fn best_response(&self, p: usize, prof: &Profile) -> f64 {
        self.eval(p, Mode::Best(&prof.p))
    }

    /// Exact exploitability in chips: half the sum of best-response gains. The game is
    /// zero-sum, so that is half the sum of the two best-response values.
    pub fn exploitability_of(&self, prof: &Profile) -> f64 {
        0.5 * (self.best_response(0, prof) + self.best_response(1, prof))
    }

    pub fn exploitability(&self) -> f64 {
        self.exploitability_of(&self.profile())
    }

    fn eval(&self, p: usize, mode: Mode) -> f64 {
        let ones = vec![1.0; self.stages[0].len()];
        self.walk(0, p, &ones, &ones, mode).iter().sum()
    }

    /// Counterfactual value of each history for `p`, chance weight included.
    fn walk(&self, node: usize, p: usize, own: &[f64], opp: &[f64], mode: Mode) -> Vec<f64> {
        match &self.nodes[node] {
            Node::End { stage, pay } => {
                let sign = if p == 0 { 1.0 } else { -1.0 };
                self.stages[*stage]
                    .iter()
                    .zip(opp)
                    .map(|(h, &o)| {
                        let r = self.combos[h.now[0] as usize]
                            .key
                            .cmp(&self.combos[h.now[1] as usize].key)
                            as i8
                            + 1;
                        sign * pay[r as usize] * h.w * o
                    })
                    .collect()
            }
            Node::Decide {
                player,
                stage,
                children,
                draw,
                ..
            } => {
                let info = &self.info[node];
                let hs = &self.stages[*stage];
                let base = info.off[0];
                let len = info.off[info.keys.len()] - base;
                let mine = *player == p;
                let best = mine && matches!(mode, Mode::Best(_));
                let sig: Vec<f64> = match mode {
                    Mode::Train => {
                        let t = self.train.borrow();
                        let mut s = vec![0.0; len];
                        for w in info.off.windows(2) {
                            normalise(&t.regret[w[0]..w[1]], &mut s[w[0] - base..w[1] - base]);
                        }
                        s
                    }
                    _ if best => vec![1.0; len],
                    Mode::Average(s) | Mode::Best(s) => s[base..base + len].to_vec(),
                };
                let at = |h: usize, a: usize| info.off[info.of[h] as usize] - base + a;
                let mut v = vec![0.0; hs.len()];
                let mut q = vec![0.0; len];
                let mut child_vals: Vec<Vec<f64>> = Vec::new();
                let keep = if matches!(mode, Mode::Train) && *draw {
                    self.train.borrow().keep.get(*stage + 1).cloned()
                } else {
                    None
                };

                for (c, &child) in children.iter().enumerate() {
                    // Map each child history to (parent history, action, chance scale).
                    let links: Vec<(usize, usize, f64)> = if *draw {
                        self.stages[*stage + 1]
                            .iter()
                            .enumerate()
                            .map(|(j, h)| {
                                let live = info.draws[0][h.act as usize].count_ones() as usize == c;
                                let scale = match (&keep, live) {
                                    (_, false) => 0.0,
                                    (None, true) => 1.0,
                                    (Some(k), true) => {
                                        if k[j] {
                                            h.outs as f64
                                        } else {
                                            0.0
                                        }
                                    }
                                };
                                (h.parent as usize, h.act as usize, scale)
                            })
                            .collect()
                    } else {
                        (0..hs.len()).map(|j| (j, c, 1.0)).collect()
                    };
                    let (mut o2, mut r2) = (vec![0.0; links.len()], vec![0.0; links.len()]);
                    for (j, &(i, a, s)) in links.iter().enumerate() {
                        let f = sig[at(i, a)];
                        if mine {
                            o2[j] = own[i] * f * s;
                            r2[j] = opp[i] * s;
                        } else {
                            o2[j] = own[i] * s;
                            r2[j] = opp[i] * f * s;
                        }
                    }
                    // Training walks every branch: a skipped one would keep stale strategy sums.
                    let cv = if r2.iter().all(|&x| x == 0.0) && !matches!(mode, Mode::Train) {
                        vec![0.0; links.len()]
                    } else {
                        self.walk(child, p, &o2, &r2, mode)
                    };
                    let mut back = vec![0.0; hs.len()];
                    for (j, &(i, a, s)) in links.iter().enumerate() {
                        if s == 0.0 {
                            continue;
                        }
                        if mine {
                            q[at(i, a)] += cv[j];
                            v[i] += sig[at(i, a)] * cv[j];
                            back[i] += cv[j];
                        } else {
                            v[i] += cv[j];
                        }
                    }
                    if best {
                        child_vals.push(back);
                    }
                }
                if !mine {
                    return v;
                }
                if best {
                    // One choice per infoset, shared by every history in it.
                    let pick: Vec<usize> = (0..info.keys.len())
                        .map(|k| {
                            let r = info.off[k] - base..info.off[k + 1] - base;
                            let mut b = 0;
                            for a in 1..r.len() {
                                if q[r.start + a] > q[r.start + b] {
                                    b = a;
                                }
                            }
                            b
                        })
                        .collect();
                    if !*draw {
                        return (0..hs.len())
                            .map(|i| child_vals[pick[info.of[i] as usize]][i])
                            .collect();
                    }
                    // Draw actions of one count share a child, so walk the chosen ones again.
                    let mut out = vec![0.0; hs.len()];
                    for (c, &child) in children.iter().enumerate() {
                        let next = &self.stages[*stage + 1];
                        let r2: Vec<f64> = next
                            .iter()
                            .map(|h| {
                                let i = h.parent as usize;
                                let chosen = pick[info.of[i] as usize] == h.act as usize
                                    && info.draws[0][h.act as usize].count_ones() as usize == c;
                                if chosen {
                                    opp[i]
                                } else {
                                    0.0
                                }
                            })
                            .collect();
                        if r2.iter().any(|&x| x != 0.0) {
                            let cv = self.walk(child, p, &r2, &r2, mode);
                            for (h, x) in next.iter().zip(cv) {
                                out[h.parent as usize] += x;
                            }
                        }
                    }
                    return out;
                }
                if matches!(mode, Mode::Train) {
                    let mut reach = vec![0.0; info.keys.len()];
                    for (i, h) in hs.iter().enumerate() {
                        reach[info.of[i] as usize] += own[i] * h.w;
                    }
                    let mut t = self.train.borrow_mut();
                    let Train {
                        regret,
                        sum,
                        pos,
                        avg,
                        weight,
                        plus,
                        ..
                    } = &mut *t;
                    for k in 0..info.keys.len() {
                        let r = info.off[k]..info.off[k + 1];
                        let ev: f64 = r.clone().map(|x| sig[x - base] * q[x - base]).sum();
                        for x in r {
                            let d = (q[x - base] - ev) * *weight;
                            if *plus {
                                regret[x] = (regret[x] + d).max(0.0);
                            } else {
                                regret[x] =
                                    regret[x] * if regret[x] > 0.0 { *pos } else { 0.5 } + d;
                            }
                            sum[x] = sum[x] * *avg + reach[k] * sig[x - base] * *weight;
                        }
                    }
                }
                v
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::last_round::{Hands, LastRound, LastRoundSpot};
    use TinyAction::{Bet, Draw};

    fn mask(h: [Card; 4], c: &str) -> u8 {
        let c = cards(c)[0];
        1 << Combo::new(h).cards.iter().position(|&x| x == c).unwrap()
    }

    fn freq(s: &[(TinyAction, f64)], a: TinyAction) -> f64 {
        s.iter().find(|x| x.0 == a).unwrap().1
    }

    /// Both all-in. Seat 1 holds A23 with a dead king against a pat 8. The stub is 4c, 9d and Qc.
    /// One card is burned, then the draw is dealt. Throwing the king or the 3 makes the wheel
    /// one time in three; anything else loses.
    fn good(s: &[(TinyAction, f64)]) -> f64 {
        let h = hand("As2h3dKd");
        freq(s, Draw(mask(h, "Kd"))) + freq(s, Draw(mask(h, "3d")))
    }

    fn all_in_draw() -> TinySpec {
        TinySpec {
            deck: cards("As2h3dKd5s6h7d8c4c9dQc"),
            deals: vec![(hand("5s6h7d8c"), hand("As2h3dKd"), 1.0)],
            stack: 10,
            max_draw: 1,
        }
    }

    #[test]
    fn all_in_draw_has_the_hand_computed_value() {
        let mut g = TinyGame::new(&all_in_draw()).unwrap();
        let h = hand("As2h3dKd");
        let pat = g
            .profile_from(|d| {
                d.actions
                    .iter()
                    .map(|&a| (a == Draw(0)) as u8 as f64)
                    .collect()
            })
            .unwrap();
        assert!((g.value_of(&pat) - 10.0).abs() < 1e-9);
        assert!((g.best_response(1, &pat) + 10.0 / 3.0).abs() < 1e-9);
        assert!((g.exploitability_of(&pat) - 10.0 / 3.0).abs() < 1e-9);
        g.iterate(200);
        let prof = g.profile();
        // Seat 1 draws the wheel one time in three, so seat 0's net is 10/3.
        assert!((g.value_of(&prof) - 10.0 / 3.0).abs() < 0.15);
        assert!(good(&g.strategy(&prof, &[], h, h).unwrap()) > 0.99);
    }

    #[test]
    fn chance_weights_hold_and_discards_stay_out() {
        let mut spec = all_in_draw();
        spec.deck.extend(cards("TcJh"));
        spec.max_draw = 2;
        let g = TinyGame::new(&spec).unwrap();
        for s in 1..3 {
            let mut tot: HashMap<(u32, u8), f64> = HashMap::new();
            for h in &g.stages[s] {
                let par = g.stages[s - 1][h.parent as usize];
                let (a, b) = (
                    g.combos[h.now[0] as usize].mask,
                    g.combos[h.now[1] as usize].mask,
                );
                assert_eq!(a & b, 0);
                let thrown = (g.combos[h.start[0] as usize].mask
                    | g.combos[h.start[1] as usize].mask)
                    & !(a | b);
                let drawn = (a | b)
                    & !(g.combos[par.now[0] as usize].mask | g.combos[par.now[1] as usize].mask);
                assert_eq!(drawn & par.dead, 0);
                assert_eq!(drawn & thrown, 0);
                *tot.entry((h.parent, h.act)).or_default() += h.w / par.w;
            }
            assert!(tot.values().all(|t| (t - 1.0).abs() < 1e-9));
        }
    }

    #[test]
    fn without_draws_it_agrees_with_the_last_round_solver() {
        let r0 = [("As2h3d4c", 1.0), ("KcKdKhKs", 1.0), ("5s6h7d8c", 0.5)];
        let r1 = [("7s8h9dTc", 1.0), ("Ah2c3s5c", 0.7), ("9s9hQcJc", 0.6)];
        let deck: Vec<Card> = r0.iter().chain(&r1).flat_map(|x| hand(x.0)).collect();
        let mut g = TinyGame::new(&TinySpec {
            deck,
            deals: cross(&r0, &r1),
            stack: 50,
            max_draw: 0,
        })
        .unwrap();
        g.iterate(1500);
        let combos: Vec<Combo> = r0
            .iter()
            .chain(&r1)
            .map(|x| Combo::new(hand(x.0)))
            .collect();
        let w: Vec<f64> = r0.iter().chain(&r1).map(|x| x.1).collect();
        let a: Vec<f64> = (0..6).map(|i| if i < 3 { w[i] } else { 0.0 }).collect();
        let b: Vec<f64> = (0..6).map(|i| if i >= 3 { w[i] } else { 0.0 }).collect();
        let spot = LastRoundSpot {
            pot: 20.0,
            bet: 20.0,
            stack0: 40.0,
            stack1: 40.0,
            cap: None,
        };
        let mut lr =
            LastRound::build(Hands::new(combos), None, spot, 1, [0.0; 2], [a.clone(), b]).unwrap();
        lr.iterate(1500);
        let ev = lr.root_ev().0;
        let want: f64 = (0..3).map(|i| a[i] * ev[i]).sum::<f64>() / a.iter().sum::<f64>();
        let got = g.value_of(&g.profile());
        assert!((got - want).abs() < 0.05, "{got} vs {want}");

        // Carry the other solver's strategy over and grade it here.
        let prof = g
            .profile_from(|d| {
                assert_eq!(d.dealt, d.now);
                assert_eq!(lr.actor_at(lr.root()), Some(1));
                if d.line.is_empty() {
                    assert_eq!(d.player, 1);
                }
                let mut path = Vec::new();
                let mut node = lr.root();
                for &s in d.line {
                    let Bet(x) = s else { unreachable!() };
                    path.push(lr.action_index(node, x).unwrap());
                    node = lr.follow(&path).unwrap();
                }
                let s = lr.strategy_for(node, d.now).unwrap();
                d.actions
                    .iter()
                    .map(|&x| {
                        let Bet(x) = x else { unreachable!() };
                        s.iter().find(|y| y.0 == x).unwrap().1
                    })
                    .collect()
            })
            .unwrap();
        assert!((g.value_of(&prof) - want).abs() < 1e-4);
        assert!((g.exploitability_of(&prof) - lr.exploitability()).abs() < 1e-4);
    }

    #[test]
    fn small_game_converges_and_draws_sensibly() {
        let mut g = TinyGame::new(&TinySpec::small()).unwrap();
        g.iterate(10);
        let early = g.exploitability();
        g.iterate(400);
        let late = g.exploitability();
        assert!(late < early && late < 0.05, "{early} -> {late}");
        let prof = g.profile();
        assert!(
            (g.eval(0, Mode::Average(&prof.p)) + g.eval(1, Mode::Average(&prof.p))).abs() < 1e-9
        );
        let line = [Bet(BetAction::Check), Bet(BetAction::Check)];
        let nuts = hand("As2h3d4c");
        assert!(freq(&g.strategy(&prof, &line, nuts, nuts).unwrap(), Draw(0)) > 0.95);
    }

    #[test]
    fn harder_game_converges() {
        let mut g = TinyGame::new(&TinySpec::mixed()).unwrap();
        g.iterate(100);
        assert!(g.exploitability() < 0.02, "{}", g.exploitability());
    }

    /// Seat 1 cannot tell the two deals apart, so it must pick one draw for both.
    #[test]
    fn best_response_matches_trying_every_pure_strategy() {
        let spec = TinySpec {
            deck: cards("As2h3dKd5s6h7d8c4c9dQc"),
            deals: vec![
                (hand("5s6h7d8c"), hand("As2h3dKd"), 1.0),
                (hand("4c6h7d8c"), hand("As2h3dKd"), 2.0),
            ],
            stack: 10,
            max_draw: 1,
        };
        let mut g = TinyGame::new(&spec).unwrap();
        g.iterate(3);
        let prof = g.profile();
        // Seat 1 has one decision with five actions.
        let mut top = f64::NEG_INFINITY;
        for k in 0..5 {
            let mut alt = prof.clone();
            let info = &g.info[0];
            for a in 0..5 {
                alt.p[info.off[0] + a] = (a == k) as u8 as f64;
            }
            top = top.max(-g.value_of(&alt));
        }
        assert!((top - g.best_response(1, &prof)).abs() < 1e-9);
    }

    #[test]
    fn sampled_training_is_graded_on_the_exact_tree() {
        let mut g = TinyGame::new(&all_in_draw()).unwrap();
        g.iterate_sampled(400, &mut Rng::new(5));
        // Seat 0 never trains against draws seat 1 stopped taking, so grade seat 1 alone.
        let h = hand("As2h3dKd");
        assert!(good(&g.strategy(&g.profile(), &[], h, h).unwrap()) > 0.99);
        let mut a = TinyGame::new(&TinySpec::small()).unwrap();
        a.iterate_sampled(1500, &mut Rng::new(1));
        let mut b = TinyGame::new(&TinySpec::small()).unwrap();
        b.iterate(1);
        assert!(
            a.exploitability() < 0.4 && a.exploitability() < b.exploitability(),
            "{}",
            a.exploitability()
        );
        let mut c = TinyGame::new(&TinySpec::small()).unwrap();
        c.iterate_sampled(1500, &mut Rng::new(1));
        assert_eq!(c.iterations(), 1500);
        assert_eq!(a.profile(), c.profile());
    }
}
