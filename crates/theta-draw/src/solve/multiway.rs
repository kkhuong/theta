//! Sampled solver for a Badugi hand with three players.
//!
//! External-sampling Monte Carlo CFR with linear weights on a public tree read off the rules
//! engine. With three players there is no guarantee of an equilibrium, so results are
//! approximate. Players remember only the cards they hold. `bunching: none`.

use super::error::SolveError;
use crate::hands::draw_value::Rng;
use crate::hands::{combo_index, combos};
use crate::rules::{side_pots, BetAction, Hand, Phase, Setup, Street};
use crate::solve::pairs::{average, make_buckets, normalise, pick, second_choice};
use crate::solve::tree::{draw_masks, skip_to, Act};
use std::collections::HashMap;
use theta_cards::cards::{mask_of, Card};

const N: usize = 3;

#[derive(Clone, Debug)]
pub struct MultiwaySpec {
    /// Table setup with three seats. Blinds, limits and the cap come from here.
    pub setup: Setup,
    pub deck: Vec<Card>,
    /// Weighted deals, or random deals when empty.
    pub deals: Vec<([[Card; 4]; N], f64)>,
    /// Draws still to come. Earlier rounds are played passively.
    pub draws: u8,
    pub max_draw: u8,
    pub max_bets: u8,
    /// Strength buckets with the two-choice draw menu. 0 keeps every hand and every draw.
    pub buckets: u32,
    pub seed: u64,
}

impl MultiwaySpec {
    /// A full three-handed hand, blinds 5/10, cap on.
    pub fn full_hand(stack: u32, seed: u64) -> Self {
        let mut setup = Setup::six_max(seed);
        setup.stacks = vec![stack; N];
        Self {
            setup,
            deck: (0..52).collect(),
            deals: vec![],
            draws: 3,
            max_draw: 2,
            max_bets: 3,
            buckets: 100,
            seed,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Shape {
    left: u8,
    draw: bool,
    player: u8,
    contrib: [u32; N],
    put: [u32; N],
    acted: [bool; N],
    folded: [bool; N],
    counts: [u8; N],
}

enum Node {
    Decide {
        player: usize,
        left: u8,
        bets: Vec<BetAction>,
        children: Vec<usize>,
        opens: bool,
    },
    /// Pots as (chips, eligible seats), and what each seat put in.
    End {
        pots: Vec<(f64, Vec<usize>)>,
        paid: [f64; N],
    },
}

impl Node {
    fn settle(pots: &[(f64, Vec<usize>)], paid: &[f64; N], now: &[u32; N]) -> [f64; N] {
        let all = combos();
        let mut out = paid.map(|x| -x);
        for (chips, who) in pots {
            let best = who.iter().map(|&s| all[now[s] as usize].key).max().unwrap();
            let k = who
                .iter()
                .filter(|&&s| all[now[s] as usize].key == best)
                .count() as f64;
            for &s in who {
                if all[now[s] as usize].key == best {
                    out[s] += chips / k;
                }
            }
        }
        out
    }
}

fn left_of(s: Street) -> u8 {
    match s {
        Street::PreDraw => 3,
        Street::Draw1 => 2,
        Street::Draw2 => 1,
        Street::Draw3 => 0,
    }
}

fn grow(
    nodes: &mut Vec<Node>,
    seen: &mut HashMap<Shape, usize>,
    h: Hand,
    spec: &MultiwaySpec,
) -> Result<usize, SolveError> {
    let each = |f: &dyn Fn(usize) -> u32| [f(0), f(1), f(2)];
    let Some(player) = h.actor() else {
        let folded: Vec<bool> = (0..N).map(|s| h.folded(s)).collect();
        let contrib: Vec<u32> = (0..N).map(|s| h.contrib(s)).collect();
        let pots = side_pots(&contrib, &folded)
            .into_iter()
            .filter(|p| p.0 > 0 && !p.1.is_empty())
            .map(|(c, w)| (c as f64, w))
            .collect();
        nodes.push(Node::End {
            pots,
            paid: [0, 1, 2].map(|s| contrib[s] as f64),
        });
        return Ok(nodes.len() - 1);
    };
    let left = left_of(h.street());
    let i = 3 - left as usize;
    let draw = h.phase() == Phase::Drawing;
    let shape = Shape {
        left,
        draw,
        player: player as u8,
        contrib: each(&|s| h.contrib(s)),
        put: each(&|s| if draw { 0 } else { h.street_put(s) }),
        acted: [0, 1, 2].map(|s| h.has_acted(s)),
        folded: [0, 1, 2].map(|s| h.folded(s)),
        counts: [0, 1, 2].map(|s| {
            if draw {
                if h.has_acted(s) {
                    h.draw_count(s, i)
                } else {
                    9
                }
            } else if i > 0 {
                h.draw_count(s, i - 1)
            } else {
                9
            }
        }),
    };
    if let Some(&k) = seen.get(&shape) {
        return Ok(k);
    }
    if nodes.len() > 2_000_000 {
        return Err(SolveError::TreeTooLarge);
    }
    let mut bets = h.legal_bets();
    if h.bets_made() >= spec.max_bets {
        bets.retain(|a| !matches!(a, BetAction::Bet | BetAction::Raise));
    }
    let n = if draw {
        spec.max_draw as usize + 1
    } else {
        bets.len()
    };
    let id = nodes.len();
    seen.insert(shape, id);
    let opens = draw && (0..N).filter(|&s| !h.folded(s)).all(|s| !h.has_acted(s));
    nodes.push(Node::Decide {
        player,
        left,
        bets: bets.clone(),
        children: vec![],
        opens,
    });
    let mut kids = Vec::with_capacity(n);
    for c in 0..n {
        let mut x = h.clone();
        if draw {
            x.draw((1 << c) - 1)?
        } else {
            x.bet(bets[c])?
        }
        kids.push(grow(nodes, seen, x, spec)?);
    }
    if let Node::Decide { children, .. } = &mut nodes[id] {
        *children = kids;
    }
    Ok(id)
}

#[derive(Clone, Copy)]
struct Deal {
    now: [u32; N],
    used: u64,
    burned: bool,
}

struct Game {
    spec: MultiwaySpec,
    nodes: Vec<Node>,
    deck: u64,
    cum: Vec<f64>,
    all_masks: Vec<u8>,
    bucket: Vec<Vec<u16>>,
    two: Vec<Vec<u8>>,
}

type Key = (u32, u32);
type Table = HashMap<Key, Vec<f32>>;

pub struct Multiway {
    g: Game,
    t: Table,
    rng: Rng,
    iters: u64,
}

/// Where a walk reads and writes. With `base`, updates go to `upd` and reads see `base`.
struct Store<'a> {
    base: Option<&'a Table>,
    upd: &'a mut Table,
    /// Seats other than the one trained follow this table.
    fixed: Option<&'a Table>,
}

impl Store<'_> {
    fn sig(&self, key: Key, n: usize) -> [f32; 16] {
        let mut sig = [0f32; 16];
        match self.base.unwrap_or(self.upd).get(&key) {
            Some(r) => normalise(&r[..n], &mut sig[..n]),
            None => sig[..n].fill(1.0 / n as f32),
        }
        sig
    }
    fn add(&mut self, key: Key, n: usize, at: usize, v: &[f32]) {
        let row = self.upd.entry(key).or_insert_with(|| vec![0.0; 2 * n]);
        for (x, y) in row[at..].iter_mut().zip(v) {
            *x += y;
        }
    }
}

fn policy(t: &Table, key: Key, n: usize) -> [f32; 16] {
    let mut sig = [1.0 / n as f32; 16];
    if let Some(r) = t.get(&key) {
        normalise(average(r), &mut sig[..n]);
    }
    sig
}

fn merge(t: &mut Table, parts: Vec<Table>) {
    for u in parts {
        for (k, v) in u {
            match t.get_mut(&k) {
                Some(r) => r.iter_mut().zip(v).for_each(|(x, y)| *x += y),
                None => {
                    t.insert(k, v);
                }
            }
        }
    }
}

fn swap_in(hand: u32, mask: u8, fresh: &[Card]) -> u32 {
    if mask == 0 {
        return hand;
    }
    let mut c = combos()[hand as usize].cards;
    let mut it = fresh.iter();
    for (k, x) in c.iter_mut().enumerate() {
        if mask & (1 << k) != 0 {
            *x = *it.next().unwrap();
        }
    }
    combo_index(c) as u32
}

impl Multiway {
    pub fn new(spec: MultiwaySpec) -> Result<Self, SolveError> {
        if spec.setup.stacks.len() != N {
            return Err(SolveError::PlayersLeft {
                found: spec.setup.stacks.len(),
                want: N,
            });
        }
        let deck = mask_of(&spec.deck);
        let need = 4 * N + spec.draws as usize * (1 + N * spec.max_draw as usize);
        if spec.max_draw > 4 || spec.deck.len() < need {
            return Err(SolveError::DeckTooShort {
                cards: spec.deck.len(),
                need,
            });
        }
        if spec.buckets > 0 && spec.deck.len() != 52 {
            return Err(SolveError::NeedsFullDeck);
        }
        let mut cum = Vec::new();
        let mut acc = 0.0;
        for (d, w) in &spec.deals {
            let m = d.map(|x| mask_of(&x));
            if (m[0] | m[1] | m[2]).count_ones() != 12 || (m[0] | m[1] | m[2]) & !deck != 0 {
                return Err(SolveError::BadDeal);
            }
            acc += w;
            cum.push(acc);
        }
        let mut h = Hand::start(spec.setup.clone())?;
        skip_to(&mut h, spec.draws)?;
        let mut nodes = Vec::new();
        grow(&mut nodes, &mut HashMap::new(), h, &spec)?;
        let (mut bucket, mut two) = (vec![], vec![]);
        if spec.buckets > 0 {
            bucket = make_buckets(spec.buckets, false);
            two = (0..4usize)
                .map(|l| {
                    if l == 0 || l > spec.draws as usize {
                        vec![]
                    } else {
                        (0..combos().len())
                            .map(|i| second_choice(i, l, spec.max_draw))
                            .collect()
                    }
                })
                .collect();
        }
        let rng = Rng::new(spec.seed);
        Ok(Self {
            g: Game {
                all_masks: draw_masks(spec.max_draw),
                spec,
                nodes,
                deck,
                cum,
                bucket,
                two,
            },
            t: Table::new(),
            rng,
            iters: 0,
        })
    }

    pub fn iterations(&self) -> u64 {
        self.iters
    }

    pub fn nodes(&self) -> usize {
        self.g.nodes.len()
    }

    pub fn iterate(&mut self, times: u64) {
        let mut st = Store {
            base: None,
            upd: &mut self.t,
            fixed: None,
        };
        for _ in 0..times {
            self.iters += 1;
            for p in 0..N {
                let d = self.g.deal(&mut self.rng);
                self.g
                    .walk(&mut st, &mut self.rng, 0, p, d, self.iters as f32);
            }
        }
    }

    /// Run `times` iterations in batches on `threads` threads. The result depends on
    /// `batch` and not on `threads`.
    pub fn iterate_batched(&mut self, times: u64, batch: u64, threads: usize) {
        let end = self.iters + times;
        while self.iters < end {
            let k = batch.min(end - self.iters).max(1);
            let parts = self
                .g
                .batch(&self.t, None, self.rng.next(), self.iters, k, threads);
            merge(&mut self.t, parts);
            self.iters += k;
        }
    }

    /// For each seat, what a responder trained `times` iterations against the other two
    /// frozen strategies wins over this one, in chips per hand, with its standard error.
    /// A lower bound inside this solver's own buckets and draw menu.
    pub fn response_gains(
        &self,
        times: u64,
        batch: u64,
        deals: usize,
        threads: usize,
        seed: u64,
    ) -> [(f64, f64); N] {
        let mut rng = Rng::new(seed);
        let scale = (times as f32 / self.iters.max(1) as f32).powi(2);
        let mut resp: Table = self
            .t
            .iter()
            .map(|(&k, r)| {
                let n = r.len() / 2;
                let mut sig = vec![0f32; 2 * n];
                normalise(average(r), &mut sig[..n]);
                let w = 0.05 * scale * r[n..].iter().sum::<f32>();
                sig[..n].iter_mut().for_each(|x| *x *= w);
                (k, sig)
            })
            .collect();
        let mut done = 0;
        while done < times {
            let k = batch.min(times - done).max(1);
            let parts = self
                .g
                .batch(&resp, Some(&self.t), rng.next(), done, k, threads);
            merge(&mut resp, parts);
            done += k;
        }
        let (mut sum, mut sq) = ([0.0; N], [0.0; N]);
        for _ in 0..deals {
            let d = self.g.deal(&mut rng);
            let order = rng.next();
            let base = self.g.play_out([&self.t; N], d, order);
            for p in 0..N {
                let mut t = [&self.t; N];
                t[p] = &resp;
                let x = self.g.play_out(t, d, order)[p] - base[p];
                sum[p] += x;
                sq[p] += x * x;
            }
        }
        let n = deals as f64;
        [0, 1, 2].map(|p| {
            let m = sum[p] / n;
            (m, ((sq[p] / n - m * m).max(0.0) / n).sqrt())
        })
    }

    /// Mean net chips of each seat over `n` hands played out.
    pub fn sampled_values(&mut self, n: usize) -> [f64; N] {
        let mut tot = [0.0; N];
        for _ in 0..n {
            let d = self.g.deal(&mut self.rng);
            for (t, v) in tot
                .iter_mut()
                .zip(self.g.play_out([&self.t; N], d, self.rng.next()))
            {
                *t += v;
            }
        }
        tot.map(|t| t / n as f64)
    }

    /// Average strategy after `line`. None when training never reached it.
    pub fn strategy(&self, line: &[Act], now: [Card; 4]) -> Option<Vec<(Act, f64)>> {
        let mut node = 0;
        for &s in line {
            let Node::Decide { bets, children, .. } = &self.g.nodes[node] else {
                return None;
            };
            let c = match s {
                Act::Bet(b) => bets.iter().position(|&x| x == b)?,
                Act::Draw(k) if bets.is_empty() => k as usize,
                Act::Draw(_) => return None,
            };
            node = *children.get(c)?;
        }
        let Node::Decide { bets, .. } = &self.g.nodes[node] else {
            return None;
        };
        let (key, n, m) = self.g.here(node, combo_index(now) as u32);
        self.t.get(&key)?;
        let s = policy(&self.t, key, n);
        Some(
            (0..n)
                .map(|a| {
                    (
                        if bets.is_empty() {
                            Act::Draw(m[a])
                        } else {
                            Act::Bet(bets[a])
                        },
                        s[a] as f64,
                    )
                })
                .collect(),
        )
    }
}

impl Game {
    fn batch(
        &self,
        base: &Table,
        fixed: Option<&Table>,
        seed: u64,
        start: u64,
        k: u64,
        threads: usize,
    ) -> Vec<Table> {
        const PARTS: u64 = 32;
        let part = |i: u64| -> Table {
            let mut upd = Table::new();
            let mut st = Store {
                base: Some(base),
                upd: &mut upd,
                fixed,
            };
            let mut rng = Rng::new(seed ^ i.wrapping_mul(0xD1B5_4A32_D192_ED03));
            let mut j = i;
            while j < k {
                for p in 0..N {
                    let d = self.deal(&mut rng);
                    self.walk(&mut st, &mut rng, 0, p, d, (start + j + 1) as f32);
                }
                j += PARTS;
            }
            upd
        };
        let th = threads.clamp(1, PARTS as usize) as u64;
        let mut out: Vec<(u64, Table)> = std::thread::scope(|sc| {
            let part = &part;
            let hs: Vec<_> = (0..th)
                .map(|t| {
                    sc.spawn(move || {
                        (t..PARTS)
                            .step_by(th as usize)
                            .map(|i| (i, part(i)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            hs.into_iter()
                .flat_map(|h| h.join().expect("solver thread"))
                .collect()
        });
        out.sort_by_key(|x| x.0);
        out.into_iter().map(|x| x.1).collect()
    }

    fn open_draw(&self, node: usize, d: &mut Deal, rng: &mut Rng) {
        match &self.nodes[node] {
            Node::Decide { opens: true, .. } if !d.burned => {
                d.used |= 1 << self.take(rng, &mut d.used);
                d.burned = true;
            }
            Node::Decide { bets, .. } if !bets.is_empty() => d.burned = false,
            Node::End { .. } => d.burned = false,
            _ => {}
        }
    }

    fn take(&self, rng: &mut Rng, used: &mut u64) -> Card {
        let free = self.deck & !*used;
        let mut bits = free;
        for _ in 0..rng.below(free.count_ones() as usize) {
            bits &= bits - 1;
        }
        let c = bits.trailing_zeros() as u8;
        *used |= 1 << c;
        c
    }

    fn deal(&self, rng: &mut Rng) -> Deal {
        if !self.cum.is_empty() {
            let u = rng.unit() * self.cum[self.cum.len() - 1];
            return fixed(
                &self.spec.deals[self
                    .cum
                    .partition_point(|&c| c <= u)
                    .min(self.cum.len() - 1)]
                .0,
            );
        }
        let mut used = 0;
        let now = [0; N].map(|_| combo_index([0; 4].map(|_| self.take(rng, &mut used))) as u32);
        Deal {
            now,
            used,
            burned: false,
        }
    }

    /// (row key, number of actions, draw masks).
    fn here(&self, node: usize, hand: u32) -> (Key, usize, [u8; 16]) {
        let Node::Decide { left, bets, .. } = &self.nodes[node] else {
            unreachable!()
        };
        let mut m = [0u8; 16];
        let mut n = bets.len();
        let mut key = hand;
        if !self.bucket.is_empty() {
            key = self.bucket[*left as usize][hand as usize] as u32 * 8;
        }
        if n == 0 {
            if self.bucket.is_empty() {
                n = self.all_masks.len();
                m[..n].copy_from_slice(&self.all_masks);
            } else {
                m[1] = self.two[*left as usize][hand as usize];
                n = 1 + usize::from(m[1] != 0);
                key += m[1].count_ones();
            }
        }
        ((node as u32, key), n, m)
    }

    fn step(&self, node: usize, a: usize, m: &[u8; 16], fresh: &[Card], d: Deal) -> (usize, Deal) {
        let Node::Decide {
            player,
            bets,
            children,
            ..
        } = &self.nodes[node]
        else {
            unreachable!()
        };
        if !bets.is_empty() {
            return (children[a], d);
        }
        let c = m[a].count_ones() as usize;
        let mut e = d;
        e.now[*player] = swap_in(d.now[*player], m[a], fresh);
        for &f in &fresh[..c] {
            e.used |= 1 << f;
        }
        (children[c], e)
    }

    fn walk(
        &self,
        st: &mut Store,
        rng: &mut Rng,
        node: usize,
        p: usize,
        mut d: Deal,
        w: f32,
    ) -> f32 {
        let (q, draw, left) = match &self.nodes[node] {
            Node::End { pots, paid } => return Node::settle(pots, paid, &d.now)[p] as f32,
            Node::Decide {
                player, bets, left, ..
            } => (*player, bets.is_empty(), *left),
        };
        self.open_draw(node, &mut d, rng);
        let (key, n, m) = self.here(node, d.now[q]);
        let sig = match st.fixed {
            Some(f) if q != p => policy(f, key, n),
            _ => {
                let sig = st.sig(key, n);
                if q != p {
                    let mut u = [0f32; 16];
                    for a in 0..n {
                        u[a] = w * sig[a];
                    }
                    st.add(key, n, n, &u[..n]);
                }
                sig
            }
        };
        let mut fresh = [0u8; 4];
        if draw {
            let most = m[..n].iter().map(|x| x.count_ones()).max().unwrap_or(0);
            let mut used = d.used;
            for f in fresh.iter_mut().take(most as usize) {
                *f = self.take(rng, &mut used);
            }
        }
        if q != p {
            let (k, e) = self.step(node, pick(rng, &sig[..n]), &m, &fresh, d);
            return self.walk(st, rng, k, p, e, w);
        }
        let mut u = [0f32; 16];
        let ev = if draw && n > 1 && left >= 2 && st.fixed.is_none() {
            // One sampled choice, weighted by its chance of being picked.
            let mut ex = [0f32; 16];
            for a in 0..n {
                ex[a] = 0.8 * sig[a] + 0.2 / n as f32;
            }
            let a = pick(rng, &ex[..n]);
            let (k, e) = self.step(node, a, &m, &fresh, d);
            let est = self.walk(st, rng, k, p, e, w) / ex[a];
            let ev = sig[a] * est;
            for b in 0..n {
                u[b] = w * (if b == a { est } else { 0.0 } - ev);
            }
            ev
        } else {
            let mut ev = 0.0;
            for a in 0..n {
                let (k, e) = self.step(node, a, &m, &fresh, d);
                u[a] = self.walk(st, rng, k, p, e, w);
                ev += sig[a] * u[a];
            }
            for x in &mut u[..n] {
                *x = w * (*x - ev);
            }
            ev
        };
        st.add(key, n, 0, &u[..n]);
        ev
    }

    fn play_out(&self, t: [&Table; N], mut d: Deal, seed: u64) -> [f64; N] {
        let (mut rng, mut cards) = (Rng::new(seed), Rng::new(!seed));
        let mut node = 0;
        loop {
            let (q, draw) = match &self.nodes[node] {
                Node::End { pots, paid } => return Node::settle(pots, paid, &d.now),
                Node::Decide { player, bets, .. } => (*player, bets.is_empty()),
            };
            self.open_draw(node, &mut d, &mut cards);
            let (key, k, m) = self.here(node, d.now[q]);
            let a = pick(&mut rng, &policy(t[q], key, k)[..k]);
            let mut fresh = [0u8; 4];
            if draw {
                let mut used = d.used;
                for f in fresh.iter_mut().take(self.spec.max_draw as usize) {
                    *f = self.take(&mut cards, &mut used);
                }
            }
            (node, d) = self.step(node, a, &m, &fresh, d);
        }
    }
}

fn fixed(d: &[[Card; 4]; N]) -> Deal {
    Deal {
        now: d.map(|x| combo_index(x) as u32),
        used: d.iter().fold(0, |m, x| m | mask_of(x)),
        burned: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_cards::badugi::parse_hand;

    type Worlds = Vec<(Deal, f64)>;

    /// Exact value for `p` over weighted hidden deals. With `best`, `p` picks one action per
    /// hand it holds, without seeing the others' cards.
    fn exact(g: &Multiway, node: usize, p: usize, ws: &Worlds, best: bool) -> f64 {
        if ws.is_empty() {
            return 0.0;
        }
        let (q, draw) = match &g.g.nodes[node] {
            Node::End { pots, paid } => {
                return ws
                    .iter()
                    .map(|(d, w)| w * Node::settle(pots, paid, &d.now)[p])
                    .sum()
            }
            Node::Decide {
                player,
                bets,
                opens,
                ..
            } => {
                if *opens && ws.iter().any(|(d, _)| !d.burned) {
                    let mut burned = Vec::new();
                    for &(d, w) in ws {
                        let free: Vec<Card> = (0..52u8)
                            .filter(|&x| (g.g.deck & !d.used) >> x & 1 == 1)
                            .collect();
                        for &b in &free {
                            let mut e = d;
                            e.used |= 1 << b;
                            e.burned = true;
                            burned.push((e, w / free.len() as f64));
                        }
                    }
                    return exact(g, node, p, &burned, best);
                }
                (*player, bets.is_empty())
            }
        };
        // Every outcome of action `a` in one world.
        let outs = |d: Deal, a: usize, m: &[u8; 16], w: f64, into: &mut HashMap<usize, Worlds>| {
            let c = if draw { m[a].count_ones() } else { 0 };
            if c == 0 {
                let (k, e) = g.g.step(node, a, m, &[], d);
                into.entry(k).or_default().push((e, w));
                return;
            }
            assert_eq!(c, 1);
            let free: Vec<Card> = (0..52u8)
                .filter(|&x| (g.g.deck & !d.used) >> x & 1 == 1)
                .collect();
            for &f in &free {
                let (k, e) = g.g.step(node, a, m, &[f], d);
                into.entry(k).or_default().push((e, w / free.len() as f64));
            }
        };
        let sum = |kids: HashMap<usize, Worlds>| {
            kids.iter()
                .map(|(&k, w)| exact(g, k, p, w, best))
                .sum::<f64>()
        };
        if best && q == p {
            let mut groups: HashMap<u32, Worlds> = HashMap::new();
            for &(d, w) in ws {
                groups.entry(d.now[p]).or_default().push((d, w));
            }
            return groups
                .iter()
                .map(|(&hand, grp)| {
                    let (_, n, m) = g.g.here(node, hand);
                    (0..n)
                        .map(|a| {
                            let mut kids = HashMap::new();
                            for &(d, w) in grp {
                                outs(d, a, &m, w, &mut kids);
                            }
                            sum(kids)
                        })
                        .fold(f64::NEG_INFINITY, f64::max)
                })
                .sum();
        }
        let mut kids = HashMap::new();
        for &(d, w) in ws {
            let (key, n, m) = g.g.here(node, d.now[q]);
            let sig = policy(&g.t, key, n);
            for a in 0..n {
                if sig[a] > 0.0 {
                    outs(d, a, &m, w * sig[a] as f64, &mut kids);
                }
            }
        }
        sum(kids)
    }

    fn worlds(g: &Multiway) -> Worlds {
        let t: f64 = g.g.spec.deals.iter().map(|x| x.1).sum();
        g.g.spec
            .deals
            .iter()
            .map(|(d, w)| (fixed(d), w / t))
            .collect()
    }

    fn gains(g: &Multiway) -> [f64; N] {
        let ws = worlds(g);
        [0, 1, 2].map(|p| exact(g, 0, p, &ws, true) - exact(g, 0, p, &ws, false))
    }

    fn tiny(stack: u32, draws: u8) -> MultiwaySpec {
        let h = |s| parse_hand(s).unwrap();
        let pool = [h("As2h3d4c"), h("5s6h7d8c"), h("9s9h9d9c"), h("TsJhQdQc")];
        let mut deals = vec![];
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    if a != b && b != c && a != c {
                        deals.push(([pool[a], pool[b], pool[c]], 1.0));
                    }
                }
            }
        }
        let mut setup = Setup::six_max(1);
        setup.stacks = vec![stack; N];
        MultiwaySpec {
            setup,
            deck: pool.concat(),
            deals,
            draws,
            max_draw: draws.min(1),
            max_bets: 2,
            buckets: 0,
            seed: 3,
        }
    }

    #[test]
    fn settlement_matches_the_rules_engine() {
        let mut rng = Rng::new(5);
        for k in 0..300 {
            let mut spec = tiny(100, 0);
            spec.setup.stacks = (0..N).map(|_| 10 + rng.below(80) as u32).collect();
            spec.max_bets = 9;
            let mut h = Hand::start(spec.setup.clone()).unwrap();
            skip_to(&mut h, 0).unwrap();
            let Ok(g) = Multiway::new(spec) else { continue };
            let mut node = 0;
            while let Node::Decide {
                bets,
                children,
                player,
                ..
            } = &g.g.nodes[node]
            {
                assert_eq!(h.actor(), Some(*player));
                let a = if k % 2 == 0 {
                    bets.len() - 1
                } else {
                    rng.below(bets.len())
                };
                h.bet(bets[a]).unwrap();
                node = children[a];
            }
            let Node::End { pots, paid } = &g.g.nodes[node] else {
                unreachable!()
            };
            let now = [0, 1, 2].map(|s| combo_index(h.hole(s)) as u32);
            let got = Node::settle(pots, paid, &now);
            for s in 0..N {
                let want = h.payouts()[s] as f64 - h.contrib(s) as f64;
                assert!((got[s] - want).abs() <= 1.0, "{got:?} seat {s} {want}");
            }
            assert!(got.iter().sum::<f64>().abs() < 1e-9);
        }
    }

    /// The nuts against two weaker hands, one bet allowed: the nuts wins at least the pot.
    #[test]
    fn the_nuts_collects() {
        let mut spec = tiny(30, 0);
        spec.deals.truncate(1);
        let mut g = Multiway::new(spec).unwrap();
        g.iterate(20_000);
        let v = g.sampled_values(2_000);
        assert!(v[0] >= 19.0, "{v:?}");
        assert!(gains(&g).iter().all(|&x| x < 0.2), "{:?}", gains(&g));
    }

    #[test]
    fn training_lowers_the_largest_gain() {
        for (stack, draws, k) in [(50, 0, 200_000), (20, 1, 300_000)] {
            let mut spec = tiny(stack, draws);
            if draws == 1 {
                spec.deals.truncate(6);
            }
            let mut g = Multiway::new(spec).unwrap();
            let top = |g: &Multiway| gains(g).into_iter().fold(0.0, f64::max);
            let before = top(&g);
            g.iterate(k);
            let after = top(&g);
            assert!(
                after < 0.1 * before && after < 0.3,
                "{draws} draws: {before} -> {after}"
            );
            let ws = worlds(&g);
            let v = g.sampled_values(100_000);
            for p in 0..N {
                assert!((v[p] - exact(&g, 0, p, &ws, false)).abs() < 0.3);
            }
        }
    }

    fn mixed_spec(draws: u8) -> MultiwaySpec {
        let h = |s| parse_hand(s).unwrap();
        let r = [
            ["As2h3dKd", "6s7h8d8s"],
            ["2s3h5d5c", "7s9hTdJc"],
            ["4s4h6dQc", "Ah3c4dTh"],
        ];
        let mut deals = vec![];
        for i in 0..8 {
            deals.push(([h(r[0][i & 1]), h(r[1][i >> 1 & 1]), h(r[2][i >> 2])], 1.0));
        }
        let mut deck: Vec<Card> = r.concat().into_iter().flat_map(h).collect();
        deck.extend(h("5h6cKs9c"));
        let mut spec = tiny(if draws == 0 { 50 } else { 30 }, draws);
        spec.deck = deck;
        spec.deals = deals;
        spec
    }

    /// Each seat holds one of two hands, and the spare cards can improve them.
    #[test]
    fn a_mixed_three_way_game_settles() {
        for draws in [0u8, 1] {
            let spec = mixed_spec(draws);
            let mut g = Multiway::new(spec).unwrap();
            let top = |g: &Multiway| gains(g).into_iter().fold(0.0, f64::max);
            let before = top(&g);
            g.iterate(if draws == 0 { 300_000 } else { 600_000 });
            let after = top(&g);
            assert!(
                after < 0.1 * before && after < 0.5,
                "{draws} draws: {before} -> {after}"
            );
        }
    }

    #[test]
    fn batched_three_way_ignores_thread_count() {
        let (mut a, mut b) = (
            Multiway::new(mixed_spec(0)).unwrap(),
            Multiway::new(mixed_spec(0)).unwrap(),
        );
        a.iterate_batched(5_000, 500, 2);
        b.iterate_batched(5_000, 500, 5);
        assert_eq!(a.t, b.t);
        a.iterate_batched(400_000, 2_000, 8);
        assert!(gains(&a).iter().all(|&x| x < 0.5), "{:?}", gains(&a));
    }

    #[test]
    fn three_way_gain_estimate_tracks_the_exact_gain() {
        let mut g = Multiway::new(mixed_spec(0)).unwrap();
        for k in [50, 1_000, 100_000] {
            g.iterate(k);
            let want = gains(&g);
            let got = g.response_gains(60_000, 1_000, 100_000, 8, 1);
            for p in 0..N {
                let (m, se) = got[p];
                assert!(
                    m < want[p] + 4.0 * se + 0.01 && m > 0.7 * want[p] - 4.0 * se - 0.05,
                    "seat {p}: {m} vs {}",
                    want[p]
                );
            }
        }
    }

    #[test]
    #[ignore]
    fn three_way_gain() {
        let draws: u8 = std::env::var("DRAWS")
            .ok()
            .and_then(|x| x.parse().ok())
            .unwrap_or(1);
        let mut spec = MultiwaySpec::full_hand(100, 1);
        spec.draws = draws;
        let mut g = Multiway::new(spec).unwrap();
        for k in [500_000, 1_500_000, 4_000_000] {
            let t = std::time::Instant::now();
            g.iterate_batched(k, 20_000, 10);
            let el = t.elapsed();
            eprintln!(
                "M3 {draws} draws {} iters ({el:?}, {} rows): {:?}",
                g.iterations(),
                g.t.len(),
                g.response_gains(1_000_000, 20_000, 200_000, 10, 5)
            );
        }
    }

    #[test]
    fn other_table_sizes_are_refused() {
        let mut spec = MultiwaySpec::full_hand(100, 1);
        spec.setup.stacks = vec![100; 4];
        assert!(matches!(
            Multiway::new(spec),
            Err(SolveError::PlayersLeft { want: N, .. })
        ));
    }

    #[test]
    #[ignore]
    fn three_way_timing() {
        for draws in [1, 2, 3] {
            let mut spec = MultiwaySpec::full_hand(100, 1);
            spec.draws = draws;
            let t = std::time::Instant::now();
            let mut g = Multiway::new(spec).unwrap();
            eprintln!("T {draws} draws: {} nodes in {:?}", g.nodes(), t.elapsed());
            let t = std::time::Instant::now();
            g.iterate(200_000);
            eprintln!(
                "T 200k in {:?}, rows {}, values {:?}",
                t.elapsed(),
                g.t.len(),
                g.sampled_values(100_000)
            );
        }
    }
}
