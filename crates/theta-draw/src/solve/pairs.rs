//! Sampled solver for a heads-up Badugi hand with up to three draws.
//!
//! External-sampling Monte Carlo CFR with linear weights. Each iteration deals one pair of
//! hands. The player being trained tries every action; the opponent's action and the
//! replacement cards are sampled. The public tree grows only where play goes, and a row is
//! stored only for a hand that was seen there.
//!
//! [`Cuts`] trade accuracy for size so that three draws fit. With every cut off the solver
//! is exact in the limit; sampled draw choices are not weighted back further down a line.
//!
//! Discards stay out of the deck. Games where the deck could run out are refused, so the
//! reshuffle rule never applies. `bunching: none`.

use super::error::SolveError;
use super::strategy::{Strategy, Trainer};
use crate::hands::classes::Classes;
use crate::hands::draw_value::{candidates, DrawTable, Rng};
use crate::hands::{combo_index, combos};
use crate::rules::{BetAction, Hand, Setup, Stakes};
use crate::solve::tree::{draw_masks, skip_to, Act, Memory, Node, Tree};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use theta_cards::cards::{mask_of, Card};

/// How starting hands are dealt.
#[derive(Clone, Debug)]
pub enum Deals {
    /// Any two hands from the deck.
    Random,
    /// A weighted list of (seat 0, seat 1, weight).
    List(Vec<([Card; 4], [Card; 4], f64)>),
    /// One weight per hand of [`crate::hands::all_combos`] for each player.
    Ranges(Box<[Vec<f64>; 2]>),
}

/// What a player remembers about their own cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recall {
    /// The cards held now and every card thrown.
    Full,
    /// Only the cards held now.
    Current,
}

/// Which draw choices a hand is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// Every subset up to `max_draw`.
    All,
    /// The choices of [`candidates`].
    Sensible,
    /// Stand pat, the table's best draw, and the best draw of each neighbouring count.
    Near,
    /// Stand pat and the table's best draw.
    Two,
}

/// Which hands share a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// Each hand has its own, or each suit class with [`SamplerSpec::tie_twins`].
    #[default]
    Every,
    /// So many groups by what the hand is worth to draw to. `by_draw`: hands whose best draws take different
    /// numbers of cards never share one.
    Strength { buckets: u32, by_draw: bool },
    /// The same live cards and the same draw ([`super::ranges`]).
    HandBuckets,
}

/// Savings for large games. `Cuts::default()` cuts nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cuts {
    /// Lines that reach the same round, pot, betting state and latest draw counts share rows, but for what the
    /// memory keeps apart. None: every line has its own.
    pub merge: Option<Memory>,
    /// With this many draws left or more, try one sampled draw choice per visit, weighted by
    /// its chance of being picked. 0 never samples.
    pub sample_draws_from: u8,
    /// After this many iterations, skip actions whose weighted regret is below
    /// `-prune_below` chips on 95% of visits. 0 never skips.
    pub prune_after: u64,
    pub prune_below: f32,
    pub groups: Grouping,
}

#[derive(Clone, Debug)]
pub struct SamplerSpec {
    pub deck: Vec<Card>,
    pub deals: Deals,
    /// Chips each player starts with. Seat 0 has the button.
    pub stack: u32,
    pub stakes: Stakes,
    /// Draws still to come, 0 to 3. Earlier rounds are played passively.
    pub draws: u8,
    pub max_draw: u8,
    /// Most bets per round in the tree.
    pub max_bets: u8,
    pub menu: Menu,
    pub cuts: Cuts,
    /// Suit twins share one row. Only valid for suit-symmetric deals from the full deck.
    pub tie_twins: bool,
    pub recall: Recall,
    /// Stop with an error past this many stored rows.
    pub max_rows: usize,
    pub seed: u64,
}

impl SamplerSpec {
    /// A full hand from the deal, 52 cards, up to four bets per round, with the cuts that
    /// make it fit.
    pub fn full_hand(stack: u32, seed: u64) -> Self {
        Self {
            deck: (0..52).collect(),
            deals: Deals::Random,
            stack,
            stakes: Stakes::TEN_TWENTY,
            draws: 3,
            max_draw: 3,
            max_bets: 4,
            menu: Menu::Two,
            cuts: Cuts {
                merge: Some(Memory::default()),
                sample_draws_from: 2,
                prune_after: 500_000,
                prune_below: 5000.0,
                groups: Grouping::Strength {
                    buckets: 200,
                    by_draw: true,
                },
            },
            tie_twins: true,
            recall: Recall::Current,
            max_rows: 30_000_000,
            seed,
        }
    }

    /// The same hand for [`super::strategy::Method::Ranges`]: hands grouped by bucket.
    pub fn whole_ranges(stack: u32, seed: u64) -> Self {
        let mut spec = Self::full_hand(stack, seed);
        spec.cuts.groups = Grouping::HandBuckets;
        spec
    }

    /// [`Self::whole_ranges`] for hours of training: who bet last in the round before is remembered, which pays once
    /// there is time to learn it.
    pub fn long_training(stack: u32, seed: u64) -> Self {
        let mut spec = Self::whole_ranges(stack, seed);
        spec.cuts.merge = Some(Memory {
            bettor: true,
            older_draw: false,
        });
        spec
    }
}

#[derive(Default)]
pub(super) struct Mix(u64);
impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        for &x in b {
            self.write_u64(x as u64);
        }
    }
    fn write_u32(&mut self, x: u32) {
        self.write_u64(x as u64)
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(23) ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 29;
    }
}

pub(super) type Map<K, V> = HashMap<K, V, BuildHasherDefault<Mix>>;

#[derive(Clone, Copy)]
pub(super) struct Deal {
    pub(super) now: [u32; 2],
    pub(super) thrown: [u64; 2],
    pub(super) used: u64,
    /// A burn has already been taken for the draw round now being played.
    pub(super) burned: bool,
}

/// A decision as seen by the player holding one hand.
pub(super) struct Here {
    pub(super) q: usize,
    pub(super) nbets: usize,
    pub(super) n: usize,
    /// Discard masks in the hand's own card order.
    pub(super) menu: [u8; 16],
    pub(super) key: (u32, u32, u64),
}

impl Here {
    /// The group of the hand, in a grouped game.
    pub(super) fn group(&self) -> usize {
        self.key.1 as usize / OFFERS
    }

    /// The decision a stored row of a grouped two-choice game belongs to, and its number of actions. The menu has
    /// the right number of cards, not the right ones.
    fn of_row(g: &Game, key: Key) -> Option<(Here, usize)> {
        let Node::Decide { player, bets, .. } = &g.tree.nodes[key.0 as usize] else {
            return None;
        };
        let mut menu = [0u8; 16];
        let mut n = bets.len();
        if bets.is_empty() {
            let offered = (key.1 as usize % OFFERS) >> 1;
            n = if offered == 0 { 1 } else { 2 };
            menu[1] = if offered == 0 {
                0
            } else {
                (2u8 << offered.trailing_zeros()) - 1
            };
        }
        Some((
            Here {
                q: *player,
                nbets: bets.len(),
                n,
                menu,
                key,
            },
            n,
        ))
    }
}

/// A draw row's key holds which numbers of cards were offered, one bit each for 0 to 4.
const OFFERS: usize = 32;

pub(super) type Key = (u32, u32, u64);

/// The fixed parts of a game, shared by all threads.
#[derive(Clone)]
pub(super) struct Game {
    pub(super) spec: SamplerSpec,
    pub(super) tree: Tree,
    pub(super) deck: u64,
    pub(super) cum: Vec<f64>,
    /// Cumulative weights of the second range.
    pub(super) cum1: Vec<f64>,
    /// Bucket of each hand per draws left.
    pub(super) bucket: Vec<Vec<u16>>,
    /// Precomputed two-choice menus per draws left: the draw offered beside standing pat.
    pub(super) two: Vec<Vec<u8>>,
}

/// (node, hand key, thrown) -> offset. A row is regrets then strategy sums.
#[derive(Default, Clone)]
pub(super) struct Table {
    pub(super) rows: Map<Key, u32>,
    pub(super) data: Vec<f32>,
}

impl Table {
    pub(super) fn row(&mut self, key: Key, n: usize) -> &mut [f32] {
        let len = self.data.len() as u32;
        let off = *self.rows.entry(key).or_insert(len) as usize;
        if off == len as usize {
            self.data.resize(off + 2 * n, 0.0);
        }
        &mut self.data[off..off + 2 * n]
    }
    pub(super) fn get(&self, key: Key, n: usize) -> Option<&[f32]> {
        self.rows
            .get(&key)
            .map(|&o| &self.data[o as usize..o as usize + 2 * n])
    }
    /// Each row's regrets become its average strategy, worth `chips` per unit of the row's
    /// own visit weight, and its strategy sums are cleared.
    fn seed_from_average(&mut self, chips: f32) {
        let mut offs: Vec<usize> = self.rows.values().map(|&o| o as usize).collect();
        offs.sort_unstable();
        offs.push(self.data.len());
        for w in offs.windows(2) {
            let row = &mut self.data[w[0]..w[1]];
            let n = row.len() / 2;
            let mut sig = [0f32; 16];
            normalise(average(row), &mut sig[..n]);
            let weight = chips * row[n..].iter().sum::<f32>();
            for a in 0..n {
                row[a] = weight * sig[a];
                row[n + a] = 0.0;
            }
        }
    }
    fn merge(&mut self, mut parts: Vec<(u64, Table)>) {
        parts.sort_by_key(|x| x.0);
        for (_, u) in parts {
            let mut rows: Vec<(u32, Key)> = u.rows.iter().map(|(&k, &o)| (o, k)).collect();
            rows.sort_unstable_by_key(|x| x.0);
            for (i, &(o, key)) in rows.iter().enumerate() {
                let end = rows.get(i + 1).map_or(u.data.len(), |x| x.0 as usize);
                let src = &u.data[o as usize..end];
                self.add(key, src.len() / 2, 0, src);
            }
        }
    }
}

pub struct Sampler {
    pub(super) g: Game,
    pub(super) t: Table,
    pub(super) rng: Rng,
    pub(super) iters: u64,
    pub(super) dead_share: f64,
}

/// Where one walk reads regrets and writes updates.
pub(super) trait Store {
    fn regrets(&mut self, key: Key, n: usize, out: &mut [f32; 16]);
    fn add(&mut self, key: Key, n: usize, at: usize, v: &[f32]);
    /// A fixed opponent, when training a response to one.
    fn fixed(&self) -> Option<&Table> {
        None
    }
}

impl Store for Table {
    fn regrets(&mut self, key: Key, n: usize, out: &mut [f32; 16]) {
        out[..n].copy_from_slice(&self.row(key, n)[..n]);
    }
    fn add(&mut self, key: Key, n: usize, at: usize, v: &[f32]) {
        for (x, y) in self.row(key, n)[at..].iter_mut().zip(v) {
            *x += y;
        }
    }
}

/// Reads a frozen table and collects updates.
struct Batch<'a> {
    base: &'a Table,
    upd: Table,
    fixed: Option<&'a Table>,
}

impl Store for Batch<'_> {
    fn regrets(&mut self, key: Key, n: usize, out: &mut [f32; 16]) {
        match self.base.get(key, n) {
            Some(r) => out[..n].copy_from_slice(&r[..n]),
            None => out[..n].fill(0.0),
        }
    }
    fn add(&mut self, key: Key, n: usize, at: usize, v: &[f32]) {
        self.upd.add(key, n, at, v);
    }
    fn fixed(&self) -> Option<&Table> {
        self.fixed
    }
}

/// The table's draw, or its largest draw within `max` cards.
fn capped_best(i: usize, left: usize, max: u8) -> u8 {
    let t = DrawTable::get();
    let best = t.at(i, left).0;
    if best.count_ones() <= max as u32 {
        return best;
    }
    let by = t.by_count(i, left);
    (1..=max as usize)
        .rev()
        .filter_map(|k| by.get(k).copied().flatten())
        .next()
        .unwrap_or(0)
}

/// The draw offered beside standing pat. A hand the table keeps pat may still draw its
/// cheapest single card.
pub(crate) fn second_choice(i: usize, left: usize, max: u8) -> u8 {
    match capped_best(i, left, max) {
        0 => {
            let by = DrawTable::get().by_count(i, left);
            (1..=max.min(3) as usize).find_map(|k| by[k]).unwrap_or(0)
        }
        b => b,
    }
}

fn symmetric(r: &[f64]) -> bool {
    let c = Classes::get();
    r.iter()
        .zip(&c.of)
        .all(|(&w, &k)| (w - r[c.rep[k as usize] as usize]).abs() <= 1e-9 * (1.0 + w.abs()))
}

/// Equal-weight buckets of table score over the hands that reach each round.
pub(crate) fn make_buckets(k: u32, split: bool) -> Vec<Vec<u16>> {
    let t = DrawTable::get();
    let n = combos().len();
    let mut out = vec![Vec::new(); 4];
    let mut r = vec![1.0; n];
    for left in (0..4).rev() {
        let mut order: Vec<u32> = (0..n as u32).collect();
        order.sort_by(|&a, &b| {
            t.at(a as usize, left)
                .1
                .total_cmp(&t.at(b as usize, left).1)
        });
        let total: f64 = r.iter().sum();
        let mut b = vec![0u16; n];
        let group = |i: u32| {
            if split {
                t.at(i as usize, left).0.count_ones() as usize
            } else {
                0
            }
        };
        let mut mass = [0.0; 5];
        for (i, &w) in r.iter().enumerate() {
            mass[group(i as u32)] += w;
        }
        // Each group gets buckets by its weight, at least one.
        let mut size = [0u32; 5];
        let live = mass.iter().filter(|&&m| m > 0.0).count() as u32;
        let mut spare = k - live.min(k);
        let mut top = 0;
        for g in 0..5 {
            if mass[g] > 0.0 {
                let extra = ((mass[g] / total) * (k - live.min(k)) as f64) as u32;
                size[g] = 1 + extra.min(spare);
                spare -= extra.min(spare);
            }
            if mass[g] > mass[top] {
                top = g;
            }
        }
        size[top] += spare;
        let mut base = 0;
        for g in 0..5 {
            let mut acc = 0.0;
            for &i in order.iter().filter(|&&i| group(i) == g) {
                let w = r[i as usize];
                let at = if size[g] == 0 {
                    0
                } else {
                    base + (((acc + w / 2.0) / mass[g] * size[g] as f64) as u32).min(size[g] - 1)
                };
                b[i as usize] = at.min(k - 1) as u16;
                acc += w;
            }
            base += size[g];
        }
        out[left] = b;
        if left > 0 {
            r = t.advance(&r, left, None, 2);
        }
    }
    out
}

impl Sampler {
    pub fn new(spec: SamplerSpec) -> Result<Self, SolveError> {
        let least = spec.stakes.big_blind();
        if spec.stack < least {
            return Err(SolveError::StackTooShort {
                stack: spec.stack,
                least,
            });
        }
        let mut setup = Setup::heads_up(1);
        setup.stacks = vec![spec.stack; 2];
        setup.stakes = spec.stakes;
        let mut h = Hand::start(setup)?;
        skip_to(&mut h, spec.draws)?;
        Self::from_hand(spec, h)
    }

    /// Solve the rest of `h`, which must have two players left. `spec.stack` and
    /// `spec.draws` are ignored. On a larger table player 1 acts first after the draw, and
    /// values leave out half the folded chips ([`Sampler::dead_share`]). `bunching: none`.
    pub fn from_hand(mut spec: SamplerSpec, h: Hand) -> Result<Self, SolveError> {
        let seats = crate::solve::tree::seats(&h)?;
        spec.draws = match h.street() {
            crate::rules::Street::PreDraw => 3,
            crate::rules::Street::Draw1 => 2,
            crate::rules::Street::Draw2 => 1,
            crate::rules::Street::Draw3 => 0,
        };
        spec.stack = seats
            .iter()
            .map(|&s| h.stacks()[s] + h.contrib(s))
            .min()
            .unwrap();
        let dead_share = crate::solve::tree::dead_money(&h) as f64 / 2.0;
        let deck = mask_of(&spec.deck);
        if deck.count_ones() as usize != spec.deck.len() {
            return Err(SolveError::CardTwice);
        }
        if spec.max_draw > 4 {
            return Err(SolveError::DrawLimit(spec.max_draw));
        }
        let need = 8 + spec.draws as usize * (1 + 2 * spec.max_draw as usize);
        if spec.deck.len() < need {
            return Err(SolveError::DeckTooShort {
                cards: spec.deck.len(),
                need,
            });
        }
        let even = match &spec.deals {
            Deals::Random => true,
            Deals::List(_) => false,
            Deals::Ranges(r) => r.iter().all(|r| r.len() == combos().len() && symmetric(r)),
        };
        if spec.tie_twins && (spec.deck.len() != 52 || !even || spec.recall == Recall::Full) {
            return Err(SolveError::TwinsNotAlike);
        }
        let too_many = matches!(spec.cuts.groups, Grouping::Strength { buckets, .. } if buckets == 0 || buckets > 60_000);
        if too_many
            || spec.cuts.groups != Grouping::Every && !matches!(spec.menu, Menu::Two | Menu::Near)
        {
            return Err(SolveError::GroupsNeedShortMenu);
        }
        let mut cum = Vec::new();
        let mut cum1 = Vec::new();
        if let Deals::Ranges(r) = &spec.deals {
            if spec.deck.len() != 52 {
                return Err(SolveError::NeedsFullDeck);
            }
            for (r, c) in r.iter().zip([&mut cum, &mut cum1]) {
                if r.len() != combos().len() {
                    return Err(SolveError::RangeLength {
                        found: r.len(),
                        want: combos().len(),
                    });
                }
                if r.iter().any(|w| !w.is_finite() || *w < 0.0) {
                    return Err(SolveError::RangeWeight);
                }
                let mut acc = 0.0;
                *c = r
                    .iter()
                    .map(|w| {
                        acc += w;
                        acc
                    })
                    .collect();
                if acc <= 0.0 {
                    return Err(SolveError::RangeEmpty);
                }
            }
            let first = combos()
                .iter()
                .zip(&r[0])
                .filter(|x| *x.1 > 0.0)
                .fold(u64::MAX, |m, x| m & x.0.mask);
            let fits = |m: u64| {
                combos()
                    .iter()
                    .zip(&r[1])
                    .any(|(c, &w)| w > 0.0 && c.mask & m == 0)
            };
            let some = combos()
                .iter()
                .zip(&r[0])
                .filter(|x| *x.1 > 0.0)
                .take(64)
                .any(|x| fits(x.0.mask));
            if !some && !fits(first) {
                return Err(SolveError::RangesClash);
            }
        }
        if let Deals::List(l) = &spec.deals {
            let mut acc = 0.0;
            for &(a, b, w) in l {
                let (ma, mb) = (mask_of(&a), mask_of(&b));
                if ma & mb != 0 || (ma | mb) & !deck != 0 {
                    return Err(SolveError::BadDeal);
                }
                acc += w;
                cum.push(acc);
            }
            if acc <= 0.0 {
                return Err(SolveError::NoDeals);
            }
        }
        let mut tree = Tree::new(h, spec.max_draw, spec.max_bets)?;
        if let Some(memory) = spec.cuts.merge {
            tree.merge_lines(memory);
        }
        let rng = Rng::new(spec.seed);
        let bucket = match spec.cuts.groups {
            Grouping::Every => vec![],
            Grouping::Strength { buckets, by_draw } => make_buckets(buckets, by_draw),
            Grouping::HandBuckets => vec![super::hand_buckets::bucket_of(spec.max_draw); 4],
        };
        let mut g = Game {
            spec,
            tree,
            deck,
            cum,
            cum1,
            bucket,
            two: vec![],
        };
        if g.spec.menu == Menu::Two && g.spec.deck.len() == 52 {
            g.two = (0..4u8)
                .map(|left| {
                    if left == 0 || left > g.spec.draws {
                        return vec![];
                    }
                    (0..combos().len() as u32)
                        .map(|i| {
                            let mut m = [0u8; 16];
                            g.build_menu(i, left, &mut m);
                            m[1]
                        })
                        .collect()
                })
                .collect();
        }
        Ok(Self {
            g,
            t: Table::default(),
            rng,
            iters: 0,
            dead_share,
        })
    }
}

impl Game {
    pub(super) fn build_menu(&self, hand: u32, left: u8, out: &mut [u8; 16]) -> usize {
        if self.spec.tie_twins {
            // Build on the representative so twins list their choices in the same order.
            let cl = Classes::get();
            let rep = cl.rep[cl.of[hand as usize] as usize];
            let n = self.own_menu(rep, left, out);
            for m in &mut out[..n] {
                *m = cl.map_mask(hand as usize, *m);
            }
            return n;
        }
        self.own_menu(hand, left, out)
    }

    fn own_menu(&self, hand: u32, left: u8, out: &mut [u8; 16]) -> usize {
        let mut put = |v: &[u8]| {
            out[..v.len()].copy_from_slice(v);
            v.len()
        };
        let max = self.spec.max_draw;
        let c = combos()[hand as usize].cards;
        let fits = |m: &u8| m.count_ones() <= max as u32;
        match self.spec.menu {
            Menu::All => put(&draw_masks(max)),
            Menu::Sensible => put(&candidates(c).into_iter().filter(fits).collect::<Vec<_>>()),
            Menu::Two => {
                let best = second_choice(hand as usize, left as usize, max);
                if best == 0 {
                    put(&[0])
                } else {
                    put(&[0, best])
                }
            }
            Menu::Near => {
                let by = DrawTable::get().by_count(hand as usize, left as usize);
                let best = capped_best(hand as usize, left as usize, max);
                let k = best.count_ones() as usize;
                let mut v = vec![0];
                for j in 1..=max.min(3) as usize {
                    if (j == k || j + 1 == k || j == k + 1) && by[j].is_some() {
                        v.push(by[j].unwrap());
                    }
                }
                put(&v)
            }
        }
    }

    pub(super) fn here(&self, node: usize, hand: u32, thrown: u64) -> Here {
        let (q, nbets) = match &self.tree.nodes[node] {
            Node::Decide { player, bets, .. } => (*player, bets.len()),
            Node::End(_) => unreachable!(),
        };
        let left = self.tree.shapes[node].left;
        let mut menu = [0u8; 16];
        let mut n = nbets;
        if nbets == 0 {
            if let Some(m) = self.two.get(left as usize) {
                menu[1] = m[hand as usize];
                n = 1 + usize::from(menu[1] != 0);
            } else {
                n = self.build_menu(hand, left, &mut menu);
            }
        }
        let hk = if !self.bucket.is_empty() {
            // Hands of one bucket that are offered different draw counts keep separate draw rows.
            let offered = menu[..n.min(16)]
                .iter()
                .fold(0u32, |x, m| x | 1 << m.count_ones());
            self.bucket[left as usize][hand as usize] as u32 * OFFERS as u32
                + if nbets == 0 { offered } else { 0 }
        } else if self.spec.tie_twins {
            Classes::get().of[hand as usize] as u32
        } else {
            hand
        };
        let th = if self.spec.recall == Recall::Full {
            thrown
        } else {
            0
        };
        Here {
            q,
            nbets,
            n,
            menu,
            key: (node as u32, hk, th),
        }
    }

    /// Burn one unused card at the first draw decision of a round, including a pat round.
    pub(super) fn open_draw(&self, node: usize, d: &mut Deal, rng: &mut Rng) {
        let draw = matches!(&self.tree.nodes[node], Node::Decide { bets, .. } if bets.is_empty());
        if draw && !d.burned {
            d.used |= 1 << self.take(rng, &mut d.used);
            d.burned = true;
        } else if !draw {
            d.burned = false;
        }
    }

    pub(super) fn take(&self, rng: &mut Rng, used: &mut u64) -> Card {
        let free = self.deck & !*used;
        let mut bits = free;
        for _ in 0..rng.below(free.count_ones() as usize) {
            bits &= bits - 1;
        }
        let c = bits.trailing_zeros() as u8;
        *used |= 1 << c;
        c
    }

    /// The next `n` cards, in order, that replace what is thrown at a draw.
    pub(super) fn fresh(&self, rng: &mut Rng, d: &Deal, n: usize) -> [Card; 4] {
        let (mut fresh, mut used) = ([0; 4], d.used);
        for f in fresh.iter_mut().take(n) {
            *f = self.take(rng, &mut used);
        }
        fresh
    }

    /// The same for whoever decides at `h`, as many as may be thrown. None before a bet.
    pub(super) fn fresh_at(&self, h: &Here, rng: &mut Rng, d: &Deal) -> [Card; 4] {
        let most = if h.nbets == 0 { self.spec.max_draw } else { 0 };
        self.fresh(rng, d, most as usize)
    }

    /// Net chips of whoever decides at `h` when it takes choice `a` and `t` plays on for both.
    pub(super) fn worth_of<P: Policy>(
        &self,
        t: &P,
        h: &Here,
        a: usize,
        fresh: &[Card; 4],
        d: Deal,
        seed: u64,
    ) -> f64 {
        let (k, e) = self.step(h.key.0 as usize, h, a, fresh, d);
        let v = self.play_from([t, t], k, e, seed);
        if h.q == 0 {
            v
        } else {
            -v
        }
    }

    pub(super) fn deal(&self, rng: &mut Rng) -> Deal {
        let mut used = 0;
        let hands = match &self.spec.deals {
            Deals::List(l) => {
                let u = rng.unit() * self.cum[self.cum.len() - 1];
                let (a, b, _) = l[self.cum.partition_point(|&c| c <= u).min(l.len() - 1)];
                used = mask_of(&a) | mask_of(&b);
                [a, b]
            }
            Deals::Random => [0, 1].map(|_| [0; 4].map(|_| self.take(rng, &mut used))),
            Deals::Ranges(_) => {
                let all = combos();
                let mut draw = |c: &Vec<f64>| {
                    let u = rng.unit() * c[c.len() - 1];
                    c.partition_point(|&x| x <= u).min(c.len() - 1)
                };
                // Redraw both on a clash, so pairs keep their joint weight.
                let (a, b) = loop {
                    let (a, b) = (draw(&self.cum), draw(&self.cum1));
                    if all[a].mask & all[b].mask == 0 {
                        break (a as u32, b as u32);
                    }
                };
                return Deal {
                    now: [a, b],
                    thrown: [0; 2],
                    used: all[a as usize].mask | all[b as usize].mask,
                    burned: false,
                };
            }
        };
        Deal {
            now: hands.map(|h| combo_index(h) as u32),
            thrown: [0; 2],
            used,
            burned: false,
        }
    }

    /// Whether player `me` can hold `mine` at all.
    fn can_hold(&self, me: usize, mine: u32) -> bool {
        let all = combos();
        let mask = all[mine as usize].mask;
        match &self.spec.deals {
            Deals::Random => mask & !self.deck == 0,
            Deals::List(l) => l.iter().any(|(a, b, w)| {
                let hand = if me == 0 { a } else { b };
                *w > 0.0 && combo_index(*hand) as u32 == mine
            }),
            Deals::Ranges(r) => {
                let mut other = all.iter().zip(&r[1 - me]);
                other.any(|(c, w)| *w > 0.0 && c.mask & mask == 0)
            }
        }
    }

    /// A deal in which player `me` holds `mine`, as often as the other then holds its hand. Only where
    /// [`Self::can_hold`].
    fn deal_to(&self, me: usize, mine: u32, rng: &mut Rng) -> Deal {
        let all = combos();
        let mask = all[mine as usize].mask;
        loop {
            let other = match &self.spec.deals {
                // From its own range: with another hand of `me` in the deal, what clashes with that one would be missing.
                Deals::Ranges(_) => {
                    let cum = [&self.cum, &self.cum1][1 - me];
                    let u = rng.unit() * cum[cum.len() - 1];
                    cum.partition_point(|&x| x <= u).min(cum.len() - 1) as u32
                }
                deals => {
                    let d = self.deal(rng);
                    if matches!(deals, Deals::List(_)) && d.now[me] != mine {
                        continue;
                    }
                    d.now[1 - me]
                }
            };
            let theirs = all[other as usize].mask;
            if theirs & mask == 0 {
                let mut now = [other; 2];
                now[me] = mine;
                return Deal {
                    now,
                    thrown: [0; 2],
                    used: theirs | mask,
                    burned: false,
                };
            }
        }
    }

    fn batch(
        &self,
        base: &Table,
        fixed: Option<&Table>,
        seed: u64,
        start: u64,
        k: u64,
        threads: usize,
    ) -> Vec<(u64, Table)> {
        const PARTS: u64 = 32;
        let part = |i: u64| -> Table {
            let mut b = Batch {
                base,
                upd: Table::default(),
                fixed,
            };
            let mut rng = Rng::new(seed ^ i.wrapping_mul(0xD1B5_4A32_D192_ED03));
            let mut j = i;
            while j < k {
                let w = (start + j + 1) as f32;
                for p in 0..2 {
                    let d = self.deal(&mut rng);
                    self.walk(&mut b, &mut rng, 0, p, d, w);
                }
                j += PARTS;
            }
            b.upd
        };
        let th = threads.clamp(1, PARTS as usize) as u64;
        std::thread::scope(|sc| {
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
                .flat_map(|h| h.join().expect("sampler thread"))
                .collect()
        })
    }

    /// Net chips for seat 0 of one deal played out by two tables.
    fn play_out<P: Policy>(&self, t: [&P; 2], d: Deal, seed: u64) -> f64 {
        self.play_from(t, 0, d, seed)
    }

    pub(super) fn play_from<P: Policy>(
        &self,
        t: [&P; 2],
        mut node: usize,
        mut d: Deal,
        seed: u64,
    ) -> f64 {
        let (mut rng, mut cards) = (Rng::new(seed), Rng::new(!seed));
        loop {
            if let Node::End(pay) = &self.tree.nodes[node] {
                return settle(pay, &d);
            }
            self.open_draw(node, &mut d, &mut cards);
            let q = self.actor(node);
            let h = self.here(node, d.now[q], d.thrown[q]);
            let a = pick(&mut rng, &t[q].policy(&h)[..h.n]);
            let fresh = self.fresh_at(&h, &mut cards, &d);
            (node, d) = self.step(node, &h, a, &fresh, d);
        }
    }

    pub(super) fn choice(&self, node: usize, a: Act) -> Option<usize> {
        let Node::Decide { bets, children, .. } = &self.tree.nodes[node] else {
            return None;
        };
        let c = match a {
            Act::Bet(b) => bets.iter().position(|&x| x == b)?,
            Act::Draw(k) if bets.is_empty() => k as usize,
            Act::Draw(_) => return None,
        };
        (c < children.len()).then_some(c)
    }

    pub(super) fn next(&self, node: usize, a: Act) -> Option<usize> {
        let c = self.choice(node, a)?;
        let Node::Decide { children, .. } = &self.tree.nodes[node] else {
            return None;
        };
        children[c]
    }

    pub(super) fn actor(&self, node: usize) -> usize {
        self.tree.shapes[node].player as usize
    }

    #[cfg(test)]
    pub(super) fn bets_at(&self, node: usize) -> &[BetAction] {
        match &self.tree.nodes[node] {
            Node::Decide { bets, .. } => bets,
            Node::End(_) => &[],
        }
    }

    #[cfg(test)]
    pub(super) fn draw_node(&self, node: usize) -> bool {
        matches!(&self.tree.nodes[node], Node::Decide { bets, .. } if bets.is_empty())
    }

    fn walk(
        &self,
        st: &mut impl Store,
        rng: &mut Rng,
        node: usize,
        p: usize,
        mut d: Deal,
        w: f32,
    ) -> f32 {
        if let Node::End(pay) = &self.tree.nodes[node] {
            let v = settle(pay, &d) as f32;
            return if p == 0 { v } else { -v };
        }
        self.open_draw(node, &mut d, rng);
        let q = self.actor(node);
        let h = self.here(node, d.now[q], d.thrown[q]);
        let n = h.n;
        let mut reg = [0f32; 16];
        let mut sig = [0f32; 16];
        let fixed = if q != p {
            st.fixed().map(|t| t.policy(&h))
        } else {
            None
        };
        match fixed {
            Some(f) => sig = f,
            None => {
                st.regrets(h.key, n, &mut reg);
                normalise(&reg[..n], &mut sig[..n]);
            }
        }

        // One order of replacement cards, shared by every draw choice here.
        let thrown = h.menu[..n].iter().map(|m| m.count_ones() as usize);
        let most = if h.nbets == 0 { thrown.max() } else { None };
        let fresh = self.fresh(rng, &d, most.unwrap_or(0));
        if q != p {
            if fixed.is_none() {
                let mut u = [0f32; 16];
                for a in 0..n {
                    u[a] = w * sig[a];
                }
                st.add(h.key, n, n, &u[..n]);
            }
            let a = pick(rng, &sig[..n]);
            let (k, e) = self.step(node, &h, a, &fresh, d);
            return self.walk(st, rng, k, p, e, w);
        }
        let cuts = self.spec.cuts;
        if h.nbets == 0
            && n > 1
            && st.fixed().is_none()
            && cuts.sample_draws_from > 0
            && self.tree.shapes[node].left >= cuts.sample_draws_from
        {
            // One sampled choice, with a floor so every choice keeps being tried.
            let mut ex = [0f32; 16];
            for a in 0..n {
                ex[a] = 0.8 * sig[a] + 0.2 / n as f32;
            }
            let a = pick(rng, &ex[..n]);
            let (k, e) = self.step(node, &h, a, &fresh, d);
            let v = self.walk(st, rng, k, p, e, w);
            let est = v / ex[a];
            let ev = sig[a] * est;
            let mut u = [0f32; 16];
            for b in 0..n {
                let vb = if b == a { est } else { 0.0 };
                u[b] = w * (vb - ev);
            }
            st.add(h.key, n, 0, &u[..n]);
            return ev;
        }
        let prune = cuts.prune_after > 0 && w > cuts.prune_after as f32 && rng.below(20) != 0;
        let floor = -cuts.prune_below * w;
        let mut v = [0f32; 16];
        let mut tried = [true; 16];
        let mut ev = 0.0;
        for a in 0..n {
            if prune && sig[a] == 0.0 && reg[a] < floor {
                tried[a] = false;
                continue;
            }
            let (k, e) = self.step(node, &h, a, &fresh, d);
            v[a] = self.walk(st, rng, k, p, e, w);
            ev += sig[a] * v[a];
        }
        for a in 0..n {
            v[a] = if tried[a] { w * (v[a] - ev) } else { 0.0 };
        }
        st.add(h.key, n, 0, &v[..n]);
        ev
    }

    pub(super) fn step(
        &self,
        node: usize,
        h: &Here,
        a: usize,
        fresh: &[Card; 4],
        d: Deal,
    ) -> (usize, Deal) {
        let mut e = d;
        let mut c = a;
        if h.nbets == 0 {
            let m = h.menu[a];
            c = m.count_ones() as usize;
            if m != 0 {
                let mut cards = combos()[d.now[h.q] as usize].cards;
                let mut it = fresh.iter();
                for (k, x) in cards.iter_mut().enumerate() {
                    if m & (1 << k) != 0 {
                        e.thrown[h.q] |= 1 << *x;
                        *x = *it.next().unwrap();
                        e.used |= 1 << *x;
                    }
                }
                e.now[h.q] = combo_index(cards) as u32;
            }
        }
        let Node::Decide { children, .. } = &self.tree.nodes[node] else {
            unreachable!()
        };
        (children[c].expect("tree grown"), e)
    }
}

impl Sampler {
    pub fn iterations(&self) -> u64 {
        self.iters
    }

    /// Add this to any value to get that player's net chips: half the folded chips.
    pub fn dead_share(&self) -> f64 {
        self.dead_share
    }

    /// Rows stored so far.
    pub fn rows(&self) -> usize {
        self.t.rows.len()
    }

    /// Public nodes grown so far.
    pub fn nodes(&self) -> usize {
        self.g.tree.nodes.len()
    }

    fn check_rows(&self) -> Result<(), SolveError> {
        if self.rows() > self.g.spec.max_rows {
            return Err(SolveError::TooManyRows {
                rows: self.rows(),
                limit: self.g.spec.max_rows,
                iterations: self.iters,
            });
        }
        Ok(())
    }

    /// Run `times` iterations on this thread. Each trains both players once.
    pub fn iterate(&mut self, times: u64) -> Result<(), SolveError> {
        self.g.tree.grow_all()?;
        for _ in 0..times {
            self.check_rows()?;
            self.iters += 1;
            let w = self.iters as f32;
            for p in 0..2 {
                let d = self.g.deal(&mut self.rng);
                self.g.walk(&mut self.t, &mut self.rng, 0, p, d, w);
            }
        }
        Ok(())
    }

    /// Run `times` iterations on `threads` threads, in batches of `batch`. Every walk in a
    /// batch reads the table as it was before the batch. The result depends on `batch` and
    /// not on `threads`.
    pub fn iterate_batched(
        &mut self,
        times: u64,
        batch: u64,
        threads: usize,
    ) -> Result<(), SolveError> {
        self.g.tree.grow_all()?;
        let mut done = 0;
        while done < times {
            self.check_rows()?;
            let k = batch.min(times - done).max(1);
            let seed = self.rng.next();
            let parts = self.g.batch(&self.t, None, seed, self.iters, k, threads);
            self.t.merge(parts);
            self.iters += k;
            done += k;
        }
        Ok(())
    }

    /// A lower bound on exploitability, in chips per hand, with its standard error. A
    /// responder for each seat trains `times` iterations against the frozen average
    /// strategy, then its gain is measured on `deals` fresh deals. The responder is limited
    /// to this solver's own draw menu and buckets.
    pub fn response_gain(
        &mut self,
        times: u64,
        batch: u64,
        deals: usize,
        threads: usize,
        seed: u64,
    ) -> Result<(f64, f64), SolveError> {
        self.g.tree.grow_all()?;
        let mut rng = Rng::new(seed);
        // The responder starts from the strategy it answers, so rows it rarely sees stay sane.
        let mut resp = self.t.clone();
        let scale = (times as f32 / self.iters.max(1) as f32).powi(2);
        resp.seed_from_average(0.05 * scale);
        let mut done = 0;
        while done < times {
            let k = batch.min(times - done).max(1);
            let parts = self
                .g
                .batch(&resp, Some(&self.t), rng.next(), done, k, threads);
            resp.merge(parts);
            done += k;
        }
        let (mut sum, mut sq) = (0.0, 0.0);
        for _ in 0..deals {
            let d = self.g.deal(&mut rng);
            let order = rng.next();
            let base = self.g.play_out([&self.t, &self.t], d, order);
            let g0 = self.g.play_out([&resp, &self.t], d, order) - base;
            let g1 = base - self.g.play_out([&self.t, &resp], d, order);
            let x = 0.5 * (g0 + g1);
            sum += x;
            sq += x * x;
        }
        let m = sum / deals as f64;
        Ok((
            m,
            ((sq / deals as f64 - m * m).max(0.0) / deals as f64).sqrt(),
        ))
    }

    pub(super) fn policy(&self, h: &Here) -> [f32; 16] {
        self.t.policy(h)
    }

    /// Mean net chips for seat 0 over `n` hands played out with the average strategy.
    pub fn sampled_value(&mut self, n: usize) -> f64 {
        self.g.tree.grow_all().expect("tree");
        let mut total = 0.0;
        for _ in 0..n {
            let mut d = self.g.deal(&mut self.rng);
            let mut node = 0;
            loop {
                if let Node::End(pay) = &self.g.tree.nodes[node] {
                    total += settle(pay, &d);
                    break;
                }
                self.g.open_draw(node, &mut d, &mut self.rng);
                let q = self.g.actor(node);
                let h = self.g.here(node, d.now[q], d.thrown[q]);
                let sig = self.policy(&h);
                let a = pick(&mut self.rng, &sig[..h.n]);
                let thrown = h.menu[a].count_ones() as usize;
                let fresh = self.g.fresh(&mut self.rng, &d, thrown);
                (node, d) = self.g.step(node, &h, a, &fresh, d);
            }
        }
        total / n as f64
    }

    /// Chips per hand this solver wins from `other`, and the standard error. Each deal is
    /// played twice with the seats swapped. Both must share deck, stack and bet limit.
    pub fn versus(&mut self, other: &mut Sampler, deals: usize, seed: u64) -> (f64, f64) {
        self.g.tree.grow_all().expect("tree");
        other.g.tree.grow_all().expect("tree");
        let mut rng = Rng::new(seed);
        let (mut sum, mut sq) = (0.0, 0.0);
        for _ in 0..deals {
            let d0 = self.g.deal(&mut rng);
            let order = rng.next();
            let mut x = 0.0;
            for me in 0..2 {
                let mut cards = Rng::new(order);
                let mut d = d0;
                let (mut a, mut b) = (0usize, 0usize);
                loop {
                    if let Node::End(pay) = &self.g.tree.nodes[a] {
                        let v = settle(pay, &d);
                        x += if me == 0 { v } else { -v };
                        break;
                    }
                    self.g.open_draw(a, &mut d, &mut cards);
                    let q = self.g.actor(a);
                    let (s, node) = if q == me { (&*self, a) } else { (&*other, b) };
                    let h = s.g.here(node, d.now[q], d.thrown[q]);
                    let sig = s.policy(&h);
                    let act = pick(&mut rng, &sig[..h.n]);
                    let fresh = self.g.fresh_at(&h, &mut cards, &d);
                    let (k, e) = self.g.step(a, &h, act, &fresh, d);
                    let c = if h.nbets == 0 {
                        h.menu[act].count_ones() as usize
                    } else {
                        act
                    };
                    let Node::Decide { children, .. } = &other.g.tree.nodes[b] else {
                        unreachable!()
                    };
                    b = children[c].unwrap();
                    (a, d) = (k, e);
                }
            }
            x /= 2.0;
            sum += x;
            sq += x * x;
        }
        let m = sum / deals as f64;
        (
            m,
            ((sq / deals as f64 - m * m).max(0.0) / deals as f64).sqrt(),
        )
    }

    fn follow(&mut self, line: &[Act]) -> Option<usize> {
        let mut node = 0;
        for &s in line {
            node = self.g.next(node, s)?;
        }
        Some(node)
    }

    /// Estimated net chips of each action after `line` for the player holding `now`, with
    /// standard errors. The opponent's hands are weighted by how often the strategy plays
    /// `line` with them, and both players follow the strategy afterwards. `line` must end
    /// before this player's first draw.
    pub fn action_values(
        &mut self,
        line: &[Act],
        now: [Card; 4],
        samples: usize,
        seed: u64,
    ) -> Result<Vec<(Act, f64, f64)>, SolveError> {
        self.g.tree.grow_all()?;
        let node = self.follow(line).ok_or(SolveError::NoSuchLine)?;
        let Node::Decide { bets, .. } = &self.g.tree.nodes[node] else {
            return Err(SolveError::NotADecision);
        };
        let me = self.g.actor(node);
        let mine = combo_index(now) as u32;
        if !self.g.can_hold(me, mine) {
            return Err(SolveError::HandNotInSolve);
        }
        let h = self.g.here(node, mine, 0);
        let mut path = Vec::new();
        let mut at = 0;
        for &a in line {
            let q = self.g.actor(at);
            let c = self.g.choice(at, a).unwrap();
            if q == me && matches!(a, Act::Draw(_)) {
                return Err(SolveError::AfterOwnDraw);
            }
            path.push((at, q, c));
            at = self.g.next(at, a).unwrap();
        }
        let mut rng = Rng::new(seed);
        let mut acc = vec![(0.0f64, 0.0f64); h.n];
        let (mut wsum, mut wsq) = (0.0, 0.0);
        let mut got = 0;
        while got < samples {
            let mut d = self.g.deal_to(me, mine, &mut rng);
            let mut w = 1.0;
            for &(at, q, c) in &path {
                if q == me {
                    continue;
                }
                self.g.open_draw(at, &mut d, &mut rng);
                let o = self.g.here(at, d.now[q], d.thrown[q]);
                let sig = self.t.policy(&o);
                let mut fresh = [0u8; 4];
                let a = if o.nbets > 0 {
                    w *= sig[c] as f64;
                    c
                } else {
                    let mut u = [0f32; 16];
                    for k in 0..o.n {
                        if o.menu[k].count_ones() as usize == c {
                            u[k] = sig[k];
                        }
                    }
                    let tot: f32 = u[..o.n].iter().sum();
                    w *= tot as f64;
                    if tot <= 0.0 {
                        break;
                    }
                    u[..o.n].iter_mut().for_each(|x| *x /= tot);
                    fresh = self.g.fresh(&mut rng, &d, c);
                    pick(&mut rng, &u[..o.n])
                };
                if w <= 0.0 {
                    break;
                }
                d = self.g.step(at, &o, a, &fresh, d).1;
            }
            got += 1;
            if w <= 0.0 {
                continue;
            }
            wsum += w;
            wsq += w * w;
            let order = rng.next();
            self.g.open_draw(node, &mut d, &mut rng);
            let fresh = self.g.fresh_at(&h, &mut rng, &d);
            for (a, x) in acc.iter_mut().enumerate() {
                let v = self.g.worth_of(&self.t, &h, a, &fresh, d, order);
                x.0 += w * v;
                x.1 += w * w * v * v;
            }
        }
        if wsum <= 0.0 {
            return Err(SolveError::NeverPlayed);
        }
        Ok((0..h.n)
            .map(|a| {
                let m = acc[a].0 / wsum;
                let var = (acc[a].1 / wsq - m * m).max(0.0);
                (
                    if bets.is_empty() {
                        Act::Draw(h.menu[a])
                    } else {
                        Act::Bet(bets[a])
                    },
                    m,
                    (var * wsq / (wsum * wsum)).sqrt(),
                )
            })
            .collect())
    }

    /// Average strategy after `line` for a player holding `now` who has thrown `thrown`.
    /// None when training never reached this decision.
    pub fn strategy(
        &mut self,
        line: &[Act],
        now: [Card; 4],
        thrown: u64,
    ) -> Option<Vec<(Act, f64)>> {
        let mut node = 0;
        for &a in line {
            let c = self.g.choice(node, a)?;
            node = self.g.tree.child(node, c);
        }
        let Node::Decide { bets, .. } = &self.g.tree.nodes[node] else {
            return None;
        };
        let bets: Vec<BetAction> = bets.clone();
        let h = self.g.here(node, combo_index(now) as u32, thrown);
        self.t.rows.get(&h.key)?;
        let s = self.policy(&h);
        Some(
            (0..h.n)
                .map(|a| {
                    (
                        if bets.is_empty() {
                            Act::Draw(h.menu[a])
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

/// Anything that says how often a hand takes each of its actions.
pub(super) trait Policy {
    fn policy(&self, h: &Here) -> [f32; 16];
}

impl Policy for Table {
    fn policy(&self, h: &Here) -> [f32; 16] {
        let mut sig = [1.0 / h.n as f32; 16];
        if let Some(r) = self.get(h.key, h.n) {
            normalise(average(r), &mut sig[..h.n]);
        }
        sig
    }
}

/// Passes that read the same table before their updates are added.
const BATCH: u64 = 20_000;

impl Trainer for Sampler {
    fn train(&mut self, passes: u64, threads: usize) -> Result<(), SolveError> {
        self.iterate_batched(passes, BATCH.min(passes.max(1)), threads)
    }

    fn passes(&self) -> u64 {
        self.iters
    }

    fn strategy(self: Box<Self>) -> Strategy {
        let groups = 1 + self
            .g
            .bucket
            .iter()
            .flatten()
            .max()
            .map_or(0, |&b| b as usize);
        let t = self.t;
        let mut s = Strategy::empty(self.g, groups);
        for (&key, &at) in &t.rows {
            let Some((h, n)) = Here::of_row(&s.g, key) else {
                continue;
            };
            let row = &t.data[at as usize..at as usize + 2 * n];
            s.keep(&h, average(row));
        }
        s
    }
}

pub(super) fn settle(pay: &[f64; 3], d: &Deal) -> f64 {
    let all = combos();
    pay[(all[d.now[0] as usize].key.cmp(&all[d.now[1] as usize].key) as i8 + 1) as usize]
}

pub(crate) fn pick(rng: &mut Rng, sig: &[f32]) -> usize {
    let mut u = rng.unit() as f32;
    let mut last = 0;
    for (i, &x) in sig.iter().enumerate() {
        if x > 0.0 {
            last = i;
            u -= x;
            if u < 0.0 {
                return i;
            }
        }
    }
    last
}

/// Strategy sums of a row, or its regrets while no sum has been stored.
pub(crate) fn average(row: &[f32]) -> &[f32] {
    let (r, s) = row.split_at(row.len() / 2);
    if s.iter().any(|&x| x > 0.0) {
        s
    } else {
        r
    }
}

pub(crate) fn normalise(src: &[f32], out: &mut [f32]) {
    let s: f32 = src.iter().map(|x| x.max(0.0)).sum();
    for (o, x) in out.iter_mut().zip(src) {
        *o = if s > 0.0 {
            x.max(0.0) / s
        } else {
            1.0 / src.len() as f32
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::BetAction;
    use crate::solve::referee::{Profile, TinyGame, TinySpec};
    use theta_cards::badugi::parse_hand;

    fn on(t: &TinySpec, recall: Recall, seed: u64) -> Sampler {
        Sampler::new(SamplerSpec {
            deck: t.deck.clone(),
            deals: Deals::List(t.deals.clone()),
            stack: t.stack,
            stakes: Stakes::TEN_TWENTY,
            draws: (t.max_draw > 0) as u8,
            max_draw: t.max_draw,
            max_bets: u8::MAX,
            menu: Menu::All,
            cuts: Cuts::default(),
            tie_twins: false,
            recall,
            max_rows: usize::MAX,
            seed,
        })
        .unwrap()
    }

    fn graded(g: &TinyGame, s: &mut Sampler) -> Profile {
        g.profile_from(|d| {
            let thrown = mask_of(&d.dealt) & !mask_of(&d.now);
            match s.strategy(d.line, d.now, thrown) {
                Some(st) => d
                    .actions
                    .iter()
                    .map(|a| st.iter().find(|x| x.0 == *a).map_or(0.0, |x| x.1))
                    .collect(),
                None => vec![1.0; d.actions.len()],
            }
        })
        .unwrap()
    }

    fn h(s: &str) -> [Card; 4] {
        parse_hand(s).unwrap()
    }

    fn deck(hands: &[&str]) -> Vec<Card> {
        hands.iter().flat_map(|x| h(x)).collect()
    }

    #[test]
    fn sampler_approaches_the_exact_answer() {
        let t = TinySpec::mixed();
        let mut g = TinyGame::new(&t).unwrap();
        g.iterate(150);
        let want = g.value_of(&g.profile());
        let mut s = on(&t, Recall::Full, 7);
        s.iterate(5_000).unwrap();
        let early = g.exploitability_of(&graded(&g, &mut s));
        s.iterate(300_000).unwrap();
        let prof = graded(&g, &mut s);
        let late = g.exploitability_of(&prof);
        let got = g.value_of(&prof);
        assert!(late < 0.3 * early && late < 0.1, "{early} -> {late}");
        assert!((got - want).abs() < 0.1, "{got} vs {want}");
        assert!((s.sampled_value(200_000) - got).abs() < 0.25);
    }

    #[test]
    fn two_card_draws_match_the_exact_game() {
        let t = TinySpec {
            deck: deck(&["As2h3dKd", "5s6h7d8c", "4c9dTcJh", "QsKh2c3c"]),
            deals: vec![
                (h("5s6h7d8c"), h("As2h3dKd"), 1.0),
                (h("Tc6h7d8c"), h("As2h9dKd"), 1.0),
                (h("5s9dJh8c"), h("4c2h3dKd"), 1.0),
                (h("5s6h7d8c"), h("4c2h9dJh"), 1.0),
            ],
            stack: 30,
            max_draw: 2,
        };
        let mut g = TinyGame::new(&t).unwrap();
        g.iterate(200);
        let mut s = on(&t, Recall::Full, 3);
        s.iterate(200_000).unwrap();
        let prof = graded(&g, &mut s);
        assert!(
            g.exploitability_of(&prof) < 0.3,
            "{}",
            g.exploitability_of(&prof)
        );
        assert!((g.value_of(&prof) - g.value_of(&g.profile())).abs() < 0.3);
    }

    /// Both all-in with two one-card draws left. Seat 1 needs the 4c. Discards stay out of
    /// the stub, and each draw round burns one card first.
    #[test]
    fn two_draws_keep_discards_out() {
        let t = SamplerSpec {
            deck: deck(&["As2h3dKd", "5s6h7d8c", "4c9dTdJd", "QsKh2c3c"]),
            deals: Deals::List(vec![(h("5s6h7d8c"), h("As2h3dKd"), 1.0)]),
            stack: 10,
            stakes: Stakes::TEN_TWENTY,
            draws: 2,
            max_draw: 1,
            max_bets: 0,
            menu: Menu::All,
            cuts: Cuts::default(),
            tie_twins: false,
            recall: Recall::Full,
            max_rows: usize::MAX,
            seed: 1,
        };
        let mut s = Sampler::new(t).unwrap();
        s.iterate(200_000).unwrap();
        let v = s.sampled_value(400_000);
        // Seat 1 draws the 4c one time in four, so seat 0 wins 5.
        assert!((v - 5.0).abs() < 0.15, "{v}");
    }

    #[test]
    fn full_deck_run_ties_twins_and_repeats() {
        let mut spec = SamplerSpec::full_hand(40, 11);
        spec.draws = 1;
        spec.menu = Menu::Sensible;
        spec.cuts = Cuts::default();
        let mut a = Sampler::new(spec.clone()).unwrap();
        let mut b = Sampler::new(spec).unwrap();
        a.iterate(20_000).unwrap();
        b.iterate(20_000).unwrap();
        assert_eq!(
            (a.rows(), a.nodes(), a.iterations()),
            (b.rows(), b.nodes(), b.iterations())
        );
        let line = [Act::Bet(BetAction::Check), Act::Bet(BetAction::Check)];
        let mut seen = 0;
        for i in (0..combos().len()).step_by(97) {
            let c = combos()[i].cards;
            let twin = c.map(|x| (x & !3) | ((x + 1) & 3));
            let (Some(x), Some(y)) = (a.strategy(&line, c, 0), a.strategy(&line, twin, 0)) else {
                continue;
            };
            assert_eq!(Some(&x), b.strategy(&line, c, 0).as_ref());
            let ranks = |mut cards: [Card; 4], st: &[(Act, f64)]| -> Vec<(Vec<u8>, u64)> {
                cards.sort();
                let mut v: Vec<_> = st
                    .iter()
                    .map(|&(m, p)| {
                        let Act::Draw(m) = m else { panic!() };
                        (
                            (0..4)
                                .filter(|k| m & (1 << k) != 0)
                                .map(|k| cards[k] >> 2)
                                .collect(),
                            p.to_bits(),
                        )
                    })
                    .collect();
                v.sort();
                v
            };
            assert_eq!(ranks(c, &x), ranks(twin, &y));
            seen += 1;
        }
        assert!(seen > 10);
    }

    #[test]
    fn lossless_cuts_stay_close_to_the_exact_game() {
        let t = TinySpec::mixed();
        let g = TinyGame::new(&t).unwrap();
        let base = on(&t, Recall::Current, 2).g.spec;
        let cuts = Cuts {
            merge: Some(Memory::default()),
            sample_draws_from: 1,
            prune_after: 50_000,
            prune_below: 5000.0,
            ..Cuts::default()
        };
        let mut s = Sampler::new(SamplerSpec { cuts, ..base }).unwrap();
        s.iterate(300_000).unwrap();
        let e = g.exploitability_of(&graded(&g, &mut s));
        assert!(e < 0.25, "{e}");
    }

    /// Merging lines must keep every payoff and every action list.
    #[test]
    fn merged_lines_play_out_like_separate_ones() {
        let mut spec = SamplerSpec::full_hand(60, 4);
        spec.cuts.groups = Grouping::Strength {
            buckets: 20,
            by_draw: true,
        };
        let mut a = Sampler::new(spec.clone()).unwrap();
        spec.cuts.merge = None;
        let mut b = Sampler::new(spec).unwrap();
        let mut rng = Rng::new(8);
        for _ in 0..3000 {
            let (mut x, mut y) = (0, 0);
            loop {
                match (&a.g.tree.nodes[x], &b.g.tree.nodes[y]) {
                    (Node::End(p), Node::End(q)) => {
                        assert_eq!(p, q);
                        break;
                    }
                    (
                        Node::Decide {
                            player: p,
                            bets: m,
                            children: c,
                        },
                        Node::Decide {
                            player: q,
                            bets: n,
                            children: d,
                        },
                    ) => {
                        assert_eq!((p, m, c.len()), (q, n, d.len()));
                        assert_eq!(a.g.tree.shapes[x], b.g.tree.shapes[y]);
                        let k = rng.below(c.len());
                        x = a.g.tree.child(x, k);
                        y = b.g.tree.child(y, k);
                    }
                    _ => panic!("merged tree diverged"),
                }
            }
        }
        assert!(a.nodes() < b.nodes());
    }

    #[test]
    fn longer_training_wins_on_the_full_deck() {
        let mut spec = SamplerSpec::full_hand(40, 5);
        spec.draws = 1;
        spec.cuts.groups = Grouping::Strength {
            buckets: 30,
            by_draw: true,
        };
        let mut a = Sampler::new(spec.clone()).unwrap();
        let mut b = Sampler::new(spec).unwrap();
        a.iterate(60_000).unwrap();
        b.iterate(500).unwrap();
        let (m, se) = a.versus(&mut b, 20_000, 1);
        assert!(m > 5.0 * se && m > 0.5, "{m} +- {se}");
        let mut c = Sampler::new(a.g.spec.clone()).unwrap();
        c.iterate(60_000).unwrap();
        let (m, se) = a.versus(&mut c, 20_000, 1);
        assert!(m.abs() < 4.0 * se + 1e-9, "{m} +- {se}");
    }

    #[test]
    fn batched_training_converges_and_ignores_thread_count() {
        let t = TinySpec::mixed();
        let g = TinyGame::new(&t).unwrap();
        let mut a = on(&t, Recall::Full, 3);
        let mut b = on(&t, Recall::Full, 3);
        a.iterate_batched(4_000, 500, 2).unwrap();
        b.iterate_batched(4_000, 500, 5).unwrap();
        assert_eq!(a.t.data, b.t.data);
        a.iterate_batched(600_000, 1_000, 8).unwrap();
        let e = g.exploitability_of(&graded(&g, &mut a));
        assert!(e < 0.2, "{e}");
    }

    #[test]
    fn response_gain_tracks_exact_exploitability() {
        let t = TinySpec::mixed();
        let g = TinyGame::new(&t).unwrap();
        let mut s = on(&t, Recall::Full, 3);
        for k in [300, 5_000, 200_000] {
            s.iterate(k).unwrap();
            let exact = g.exploitability_of(&graded(&g, &mut s));
            let (m, se) = s.response_gain(100_000, 1_000, 200_000, 8, 1).unwrap();
            assert!(
                m < exact + 4.0 * se && m > 0.7 * exact - 4.0 * se,
                "{m} vs {exact}"
            );
        }
    }

    #[test]
    fn limits_are_refused() {
        let mut spec = SamplerSpec::full_hand(40, 1);
        spec.max_rows = 100;
        assert!(matches!(
            Sampler::new(spec).unwrap().iterate(1000),
            Err(SolveError::TooManyRows { .. })
        ));
        let mut spec = SamplerSpec::full_hand(40, 1);
        spec.deck.truncate(20);
        assert!(Sampler::new(spec).is_err());
    }

    #[test]
    #[ignore]
    fn recall_cost() {
        let t = TinySpec::mixed();
        let g = TinyGame::new(&t).unwrap();
        for r in [Recall::Full, Recall::Current] {
            for seed in 1..4 {
                let mut s = on(&t, r, seed);
                s.iterate(1_000_000).unwrap();
                eprintln!(
                    "{r:?} seed {seed}: {:.4}",
                    g.exploitability_of(&graded(&g, &mut s))
                );
            }
        }
    }

    #[test]
    #[ignore]
    fn cut_costs() {
        let t = TinySpec::mixed();
        let g = TinyGame::new(&t).unwrap();
        let base = on(&t, Recall::Current, 1).g.spec;
        let c0 = Cuts::default();
        let cases = [
            ("none", Menu::All, c0),
            (
                "share",
                Menu::All,
                Cuts {
                    merge: Some(Memory::default()),
                    ..c0
                },
            ),
            (
                "sample",
                Menu::All,
                Cuts {
                    sample_draws_from: 1,
                    ..c0
                },
            ),
            (
                "prune",
                Menu::All,
                Cuts {
                    prune_after: 50_000,
                    prune_below: 5000.0,
                    ..c0
                },
            ),
            ("sensible", Menu::Sensible, c0),
            ("near", Menu::Near, c0),
            ("two", Menu::Two, c0),
        ];
        for (name, menu, cuts) in cases {
            let mut s = Sampler::new(SamplerSpec {
                menu,
                cuts,
                ..base.clone()
            })
            .unwrap();
            let now = std::time::Instant::now();
            s.iterate(500_000).unwrap();
            let el = now.elapsed();
            eprintln!(
                "CUT {name}: {:.4} rows {} {:?}",
                g.exploitability_of(&graded(&g, &mut s)),
                s.rows(),
                el
            );
        }
    }

    #[test]
    #[ignore]
    fn full_hand_timing() {
        DrawTable::get();
        for (draws, k) in [(1, 300_000), (2, 300_000), (3, 300_000)] {
            let mut spec = SamplerSpec::full_hand(100, 1);
            spec.draws = draws;
            let mut s = Sampler::new(spec).unwrap();
            let t = std::time::Instant::now();
            s.iterate(k).unwrap();
            eprintln!(
                "TIME {draws} draws {k}: {:?} rows {} nodes {}",
                t.elapsed(),
                s.rows(),
                s.nodes()
            );
        }
    }

    #[test]
    #[ignore]
    fn full_deck_matches() {
        DrawTable::get();
        let mut base = SamplerSpec::full_hand(100, 1);
        base.draws = 1;
        base.max_bets = 3;
        let c = Cuts {
            prune_after: 0,
            ..base.cuts
        };
        let run = |name: &str, menu: Menu, cuts: Cuts, k: u64| {
            let mut s = Sampler::new(SamplerSpec {
                menu,
                cuts,
                ..base.clone()
            })
            .unwrap();
            let t = std::time::Instant::now();
            s.iterate(k).unwrap();
            eprintln!("M {name}: {:?} rows {}", t.elapsed(), s.rows());
            s
        };
        let mut a = run("two b200", Menu::Two, c, 2_000_000);
        let mut short = run("two b200 short", Menu::Two, c, 50_000);
        eprintln!("M vs short {:?}", a.versus(&mut short, 200_000, 9));
        let mut b = run(
            "two b2000",
            Menu::Two,
            Cuts {
                groups: Grouping::Strength {
                    buckets: 2000,
                    by_draw: true,
                },
                ..c
            },
            2_000_000,
        );
        eprintln!("M b2000 vs b200 {:?}", b.versus(&mut a, 200_000, 9));
        let mut u = run(
            "two exact",
            Menu::Two,
            Cuts {
                groups: Grouping::Every,
                ..c
            },
            2_000_000,
        );
        eprintln!("M exact vs b200 {:?}", u.versus(&mut a, 200_000, 9));
        let mut nr = run(
            "near exact",
            Menu::Near,
            Cuts {
                groups: Grouping::Every,
                ..c
            },
            2_000_000,
        );
        eprintln!("M near vs two exact {:?}", nr.versus(&mut u, 200_000, 9));
        let mut se = run(
            "sensible exact",
            Menu::Sensible,
            Cuts {
                groups: Grouping::Every,
                ..c
            },
            1_000_000,
        );
        eprintln!(
            "M sensible vs two exact {:?}",
            se.versus(&mut u, 200_000, 9)
        );
    }

    #[test]
    #[ignore]
    fn full_hand_learns() {
        let spec = SamplerSpec::full_hand(200, 1);
        let mut a = Sampler::new(spec.clone()).unwrap();
        let mut b = Sampler::new(spec).unwrap();
        b.iterate(100_000).unwrap();
        let mut c = Sampler::new(a.g.spec.clone()).unwrap();
        c.iterate(1_000_000).unwrap();
        let t = std::time::Instant::now();
        a.iterate_batched(4_000_000, 20_000, 10).unwrap();
        eprintln!(
            "L 4M: {:?} rows {} nodes {} vs 100k {:?}",
            t.elapsed(),
            a.rows(),
            a.nodes(),
            a.versus(&mut b, 100_000, 3)
        );
        eprintln!("L vs 1M serial {:?}", a.versus(&mut c, 100_000, 3));
        for x in ["As2h3d4c", "As2h3dKd", "4s5h8dKc", "9s9hJdQc", "TsJhQdKc"] {
            eprintln!("L {x} {:?}", a.strategy(&[], h(x), 0));
        }
    }

    #[test]
    #[ignore]
    fn full_deck_gain() {
        for (draws, steps, r) in [
            (1u8, [500_000u64, 1_500_000, 6_000_000], 2_000_000u64),
            (3, [1_000_000, 3_000_000, 0], 2_000_000),
        ] {
            let mut spec = SamplerSpec::full_hand(if draws == 1 { 100 } else { 200 }, 1);
            spec.draws = draws;
            let mut s = Sampler::new(spec).unwrap();
            for k in steps.into_iter().filter(|&k| k > 0) {
                s.iterate_batched(k, 20_000, 10).unwrap();
                eprintln!(
                    "G {draws} draws {} iters: {:?}",
                    s.iterations(),
                    s.response_gain(r, 20_000, 300_000, 10, 5).unwrap()
                );
            }
        }
    }

    #[test]
    fn action_values_match_known_payoffs() {
        let t = TinySpec::mixed();
        let mut s = on(&t, Recall::Current, 3);
        s.iterate(20_000).unwrap();
        s.g.tree.grow_all().unwrap();
        // Find a line where the actor faces a bet: folding loses exactly what was put in.
        let me = s.g.actor(0);
        let hand = t.deals[0];
        let mine = if me == 0 { hand.0 } else { hand.1 };
        let Node::Decide { bets, .. } = s.g.tree.nodes[0].clone() else {
            panic!()
        };
        let v = s.action_values(&[], mine, 20_000, 1).unwrap();
        assert_eq!(v.len(), bets.len());
        let st = s.strategy(&[], mine, 0).unwrap();
        let mixed: f64 = v.iter().zip(&st).map(|(x, y)| x.1 * y.1).sum();
        // Same quantity from plain play-outs of deals holding this hand.
        let mut rng = Rng::new(9);
        let (mut sum, mut n) = (0.0, 0.0);
        for _ in 0..200_000 {
            let d = s.g.deal(&mut rng);
            if d.now[me] as usize == combo_index(mine) {
                let x = s.g.play_out([&s.t, &s.t], d, rng.next());
                sum += if me == 0 { x } else { -x };
                n += 1.0;
            }
        }
        assert!((mixed - sum / n).abs() < 0.8, "{mixed} vs {}", sum / n);
        let line = [Act::Bet(BetAction::Bet)];
        let theirs = if me == 0 { hand.1 } else { hand.0 };
        let v = s.action_values(&line, theirs, 1000, 1).unwrap();
        let f = v.iter().find(|x| x.0 == Act::Bet(BetAction::Fold)).unwrap();
        assert_eq!(f.1, -10.0);
    }

    /// What the other holds does not depend on what the player might have held instead. Here its own range is all but one
    /// hand, which the nuts clash with; against a range that is half the nuts and half the worst hand, a hand between them is
    /// worth the mean of what it is worth against each.
    #[test]
    fn a_hand_is_valued_against_the_whole_range_of_the_other() {
        let between = h("5c6d7h8s");
        let value = |theirs: &[&str]| {
            let range = |hands: &[(&str, f64)]| {
                let mut r = vec![0.0; combos().len()];
                hands.iter().for_each(|(x, w)| r[combo_index(h(x))] = *w);
                r
            };
            let mut spec = SamplerSpec::full_hand(200, 1);
            (spec.draws, spec.tie_twins) = (0, false);
            let other: Vec<_> = theirs.iter().map(|x| (*x, 1.0)).collect();
            let own = [("AsKsQsJs", 50.0), ("5c6d7h8s", 1.0)];
            let mut ranges = [range(&other), range(&own)];
            let me = Sampler::new(spec.clone()).unwrap().g.actor(0);
            if me == 0 {
                ranges.reverse();
            }
            spec.deals = Deals::Ranges(Box::new(ranges));
            let mut s = Sampler::new(spec).unwrap();
            let v = s.action_values(&[], between, 20_000, 1).unwrap();
            v.iter().map(|x| x.1).sum::<f64>()
        };
        let (nuts, worst) = (value(&["As2h3d4c"]), value(&["KcKdKhQc"]));
        let both = value(&["As2h3d4c", "KcKdKhQc"]);
        assert!(worst > nuts + 5.0, "{worst} {nuts}");
        assert!(
            (both - (nuts + worst) / 2.0).abs() < 1.0,
            "{both} {nuts} {worst}"
        );
    }

    /// A row without an average is kept by its regrets, and those below 0 count for nothing.
    #[test]
    fn a_kept_strategy_plays_as_the_training_does() {
        let mut spec = SamplerSpec::full_hand(45, 3);
        spec.cuts.groups = Grouping::Strength {
            buckets: 20,
            by_draw: true,
        };
        let mut s = Sampler::new(spec).unwrap();
        s.train(300, 2).unwrap();
        s.g.tree.grow_all().unwrap();
        let rows = s.t.rows.keys().filter_map(|&k| Here::of_row(&s.g, k));
        let was: Vec<_> = rows.map(|(x, _)| (s.policy(&x), x)).collect();
        let below = s.t.rows.iter().filter(|(k, &o)| {
            let n = Here::of_row(&s.g, **k).map_or(0, |x| x.1);
            let row = average(&s.t.data[o as usize..o as usize + 2 * n]);
            row.iter().any(|x| *x < 0.0) && row.iter().any(|x| *x > 0.0)
        });
        assert!(below.count() > 10);
        let kept = Box::new(s).strategy();
        for (want, x) in &was {
            let got = kept.policy(x);
            for a in 0..x.n {
                assert!(
                    (got[a] - want[a]).abs() < 0.02,
                    "{:?}: {got:?} {want:?}",
                    x.key
                );
            }
        }
    }

    /// A limper folds to a raise, leaving 15 dead chips. One player holds the nuts.
    #[test]
    fn folded_tables_solve_with_dead_money_and_ranges() {
        let mut s = Setup::six_max(1);
        s.stacks = vec![30; 6];
        let mut t = Hand::start(s).unwrap();
        for a in [
            BetAction::Call,
            BetAction::Raise,
            BetAction::Fold,
            BetAction::Fold,
            BetAction::Fold,
            BetAction::Call,
            BetAction::Fold,
        ] {
            t.bet(a).unwrap();
        }
        let seats = crate::solve::tree::seats(&t).unwrap();
        assert_eq!(seats, [4, 2]);
        let range = |x: &str| {
            let mut r = vec![0.0; combos().len()];
            r[combo_index(h(x))] = 1.0;
            r
        };
        let mut spec = SamplerSpec::full_hand(30, 1);
        spec.cuts = Cuts::default();
        spec.menu = Menu::Sensible;
        spec.deals = Deals::Ranges(Box::new([range("As2h3d4c"), range("5s6h7d8c")]));
        assert!(matches!(
            Sampler::from_hand(spec.clone(), t.clone()),
            Err(SolveError::TwinsNotAlike)
        ));
        spec.tie_twins = false;
        let mut g = Sampler::from_hand(spec, t).unwrap();
        assert_eq!(g.dead_share(), 7.5);
        g.iterate(20_000).unwrap();
        // Player 0 holds the nuts and wins at least the 20 already in plus the dead 15.
        let v = g.sampled_value(5_000) + g.dead_share();
        assert!(v > 34.0 && v <= 45.0, "{v}");
    }

    #[test]
    fn cached_menus_match_built_ones() {
        let mut spec = SamplerSpec::full_hand(40, 1);
        spec.cuts.groups = Grouping::Strength {
            buckets: 20,
            by_draw: true,
        };
        let s = Sampler::new(spec).unwrap();
        for left in 1..4u8 {
            for i in (0..combos().len() as u32).step_by(101) {
                let mut m = [0u8; 16];
                s.g.build_menu(i, left, &mut m);
                assert_eq!(s.g.two[left as usize][i as usize], m[1]);
            }
        }
    }

    #[test]
    #[ignore]
    fn abstraction_cost() {
        let mut base = SamplerSpec::full_hand(100, 1);
        base.draws = 1;
        let run = |name: &str, menu: Menu, b: u32, k: u64, seed: u64| {
            let cuts = Cuts {
                groups: Grouping::Strength {
                    buckets: b,
                    by_draw: true,
                },
                ..base.cuts
            };
            let mut s = Sampler::new(SamplerSpec {
                menu,
                cuts,
                seed,
                ..base.clone()
            })
            .unwrap();
            let t = std::time::Instant::now();
            s.iterate_batched(k, 20_000, 10).unwrap();
            eprintln!("A {name}: {:?} rows {}", t.elapsed(), s.rows());
            s
        };
        let k = 8_000_000;
        let mut a = run("two 200", Menu::Two, 200, k, 1);
        for (name, menu, b, m) in [
            ("two 200 seed2", Menu::Two, 200, 1),
            ("near 200", Menu::Near, 200, 1),
            ("two 1000", Menu::Two, 1000, 1),
            ("two 1000 x3", Menu::Two, 1000, 3),
            ("two 50", Menu::Two, 50, 1),
        ] {
            let mut c = run(name, menu, b, k * m, 2);
            eprintln!("A {name} vs base {:?}", c.versus(&mut a, 400_000, 9));
        }
    }

    #[test]
    fn split_buckets_keep_draw_counts_apart() {
        let t = DrawTable::get();
        let b = make_buckets(100, true);
        for left in 0..4 {
            let mut seen = HashMap::new();
            for i in 0..combos().len() {
                assert!(b[left][i] < 100);
                let c = t.at(i, left).0.count_ones();
                assert_eq!(*seen.entry(b[left][i]).or_insert(c), c);
            }
            assert!(seen.len() > 90);
        }
    }

    #[test]
    #[ignore]
    fn split_cost() {
        let draws: u8 = std::env::var("DRAWS")
            .ok()
            .and_then(|x| x.parse().ok())
            .unwrap_or(1);
        let k = if draws == 1 { 8_000_000 } else { 6_000_000 };
        let run = |split: bool, seed: u64| {
            let mut spec = SamplerSpec::full_hand(if draws == 1 { 100 } else { 200 }, seed);
            spec.draws = draws;
            spec.cuts.groups = Grouping::Strength {
                buckets: 200,
                by_draw: split,
            };
            let mut s = Sampler::new(spec).unwrap();
            s.iterate_batched(k, 20_000, 10).unwrap();
            s
        };
        let mut a = run(false, 1);
        let mut b = run(true, 2);
        eprintln!(
            "S {draws} draws split vs plain {:?}",
            b.versus(&mut a, 600_000, 9)
        );
        for x in ["TsJhQdKc", "9sThJdQc", "As2h3dKc"] {
            eprintln!(
                "S {x} plain {:?} {:?}",
                a.strategy(&[], h(x), 0),
                a.action_values(&[], h(x), 30_000, 3)
            );
            eprintln!(
                "S {x} split {:?} {:?}",
                b.strategy(&[], h(x), 0),
                b.action_values(&[], h(x), 30_000, 3)
            );
        }
        let mut c = run(true, 3);
        let mut d = run(false, 4);
        eprintln!(
            "S {draws} draws split vs plain, other seeds {:?}",
            c.versus(&mut d, 600_000, 9)
        );
    }

    /// One change to the full-hand cuts. `CUT` names it. The challenger is the changed spec.
    fn cut_variant(name: &str, seed: u64) -> Result<SamplerSpec, String> {
        let mut spec = SamplerSpec::full_hand(200, seed);
        spec.draws = 3;
        match name {
            "base" => {}
            "share" => spec.cuts.merge = None,
            "sample" => spec.cuts.sample_draws_from = 0,
            "prune" => spec.cuts.prune_after = 0,
            "buckets0" => spec.cuts.groups = Grouping::Every,
            "buckets1000" => {
                spec.cuts.groups = Grouping::Strength {
                    buckets: 1000,
                    by_draw: true,
                }
            }
            "near" => spec.menu = Menu::Near,
            "sensible" => spec.menu = Menu::Sensible,
            "all" => spec.menu = Menu::All,
            "sensible0" => {
                spec.menu = Menu::Sensible;
                spec.cuts.groups = Grouping::Every;
            }
            "all0" => {
                spec.menu = Menu::All;
                spec.cuts.groups = Grouping::Every;
            }
            "recall" => spec.recall = Recall::Full,
            "untied" => spec.tie_twins = false,
            "recall0" => {
                spec.recall = Recall::Full;
                spec.tie_twins = false;
            }
            _ => return Err(format!("unknown cut {name}")),
        }
        Ok(spec)
    }

    #[test]
    #[ignore]
    fn cut_fit_three() {
        let name = std::env::var("CUT").unwrap_or_else(|_| "base".into());
        let spec = cut_variant(&name, 1).unwrap();
        let t = std::time::Instant::now();
        let mut s = match Sampler::new(spec) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("F {name}: refused {e}");
                return;
            }
        };
        match s.iterate_batched(20_000, 5_000, 4) {
            Ok(()) => eprintln!(
                "F {name}: {:?} nodes {} rows {}",
                t.elapsed(),
                s.nodes(),
                s.rows()
            ),
            Err(e) => eprintln!("F {name}: failed after {:?}: {e}", t.elapsed()),
        }
    }

    #[test]
    #[ignore]
    fn cut_cost_three() {
        let name = std::env::var("CUT").expect("CUT");
        let against = std::env::var("BASE").unwrap_or_else(|_| "base".into());
        let run = |which: &str, seed: u64| {
            let spec = cut_variant(which, seed).unwrap();
            let mut s = Sampler::new(spec).unwrap();
            s.iterate_batched(6_000_000, 20_000, 10).unwrap();
            s
        };
        let mut base = run(&against, 1);
        let mut var = run(&name, 2);
        eprintln!(
            "C {name} vs {against} {:?}",
            var.versus(&mut base, 600_000, 9)
        );
        let mut var2 = run(&name, 3);
        let mut base2 = run(&against, 4);
        eprintln!(
            "C {name} vs {against}, other seeds {:?}",
            var2.versus(&mut base2, 600_000, 9)
        );
    }

    #[test]
    #[ignore]
    fn predraw_values() {
        let mut s = Sampler::new(SamplerSpec::full_hand(200, 1)).unwrap();
        let t = std::time::Instant::now();
        s.iterate_batched(4_000_000, 20_000, 10).unwrap();
        eprintln!("P trained {:?}", t.elapsed());
        for x in [
            "As2h3d4c", "As2h3d7c", "As2h3dKd", "As2h5dKd", "4s5h8dKc", "9s9hJdQc", "TsJhQdKc",
        ] {
            eprintln!(
                "P {x} {:?} {:?}",
                s.strategy(&[], h(x), 0),
                s.action_values(&[], h(x), 50_000, 3)
            );
            let l = [Act::Bet(BetAction::Raise)];
            eprintln!("P   vs raise {:?}", s.strategy(&l, h(x), 0));
            let l = [Act::Bet(BetAction::Call)];
            eprintln!("P   vs limp {:?}", s.strategy(&l, h(x), 0));
        }
        for l in [
            vec![],
            vec![Act::Bet(BetAction::Raise)],
            vec![Act::Bet(BetAction::Call)],
        ] {
            let mut tot = [0.0; 3];
            let mut names = vec![];
            let mut n = 0.0;
            for i in (0..combos().len()).step_by(53) {
                if let Some(st) = s.strategy(&l, combos()[i].cards, 0) {
                    names = st.iter().map(|x| x.0).collect();
                    for (k, x) in st.iter().enumerate() {
                        tot[k] += x.1;
                    }
                    n += 1.0;
                }
            }
            eprintln!("P overall {l:?} {names:?} {:?}", tot.map(|x| x / n));
        }
    }
}
