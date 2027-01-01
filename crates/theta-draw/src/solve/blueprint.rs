//! A trained full-hand strategy kept for Play: saved to disk, read without changing it.
//!
//! Seat 0 of a blueprint is the button. Decisions are found by their [`Shape`], so a table
//! with other stacks still matches while the chips in play and the actions are the same.

use super::error::SolveError;
use super::pairs::{Deal, Here, Key, Map, Menu, Recall, Sampler, SamplerSpec};
use super::tree::{Act, Node};
use crate::hands::draw_value::{DrawTable, Rng, advance_with, fallback_mask, unsort, OFF_POLICY};
use super::tree::Shape;
use crate::hands::{combo_index, combos};
use crate::rules::{BetAction, Hand};
use theta_cards::cards::Card;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Why a blueprint is not trained, saved or read.
#[derive(Clone, Debug)]
pub enum BlueprintError {
    Solve(SolveError),
    /// Settings that no blueprint can be kept of.
    Unsuited,
    NotOne,
    EndsEarly,
    Damaged,
    OtherGame,
    Misfit,
    File(Arc<std::io::Error>),
    /// The training panicked.
    Fault,
}

impl BlueprintError {
    fn file(e: std::io::Error) -> Self {
        Self::File(Arc::new(e))
    }
}

impl fmt::Display for BlueprintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use BlueprintError::*;
        match self {
            Solve(e) => e.fmt(f),
            Unsuited => f.write_str("a blueprint needs the full deck, groups of hands, merged lines and the two-choice menu"),
            NotOne => f.write_str("not a Badugi blueprint"),
            EndsEarly => f.write_str("the blueprint file ends early"),
            Damaged => f.write_str("the blueprint file is damaged"),
            OtherGame => f.write_str("the blueprint was made for another game"),
            Misfit => f.write_str("a row of the blueprint does not fit the tree"),
            File(e) => write!(f, "the blueprint file: {e}"),
            Fault => f.write_str("training stopped on a fault"),
        }
    }
}

impl std::error::Error for BlueprintError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            BlueprintError::Solve(e) => Some(e),
            BlueprintError::File(e) => Some(&**e),
            _ => None,
        }
    }
}

impl From<SolveError> for BlueprintError {
    fn from(e: SolveError) -> Self {
        Self::Solve(e)
    }
}

const MAGIC: &[u8; 8] = b"THBDG001";
/// Bumped when training changes in a way the fingerprint does not see.
const VERSION: u32 = 3;
const BATCH: u64 = 20_000;

/// Iterations of the Play blueprint.
pub const PLAY_ITERS: u64 = 8_000_000;

/// A frozen strategy. Only bucketed, merged, full-deck games with the two-choice menu.
pub struct Blueprint {
    pub(super) s: Sampler,
    /// Lower bound on exploitability in chips per hand and its standard error, if measured.
    pub gain: Option<(f64, f64)>,
}

fn fnv(h: &mut u64, x: u64) {
    for b in x.to_le_bytes() {
        *h = (*h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
}

fn checksum(bytes: &[u8]) -> u64 {
    let mut sum = 0xcbf2_9ce4_8422_2325u64;
    for c in bytes.chunks(8) {
        let mut w = [0u8; 8];
        w[..c.len()].copy_from_slice(c);
        sum = (sum ^ u64::from_le_bytes(w)).wrapping_mul(0x100_0000_01b3).rotate_left(5);
    }
    sum
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], BlueprintError> {
        if self.0.len() < N {
            return Err(BlueprintError::EndsEarly);
        }
        let (a, b) = self.0.split_at(N);
        self.0 = b;
        Ok(a.try_into().unwrap())
    }
    fn u64(&mut self) -> Result<u64, BlueprintError> {
        self.take().map(u64::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32, BlueprintError> {
        self.take().map(u32::from_le_bytes)
    }
}

impl Blueprint {
    fn check(spec: &SamplerSpec) -> Result<(), BlueprintError> {
        if spec.menu != Menu::Two || spec.cuts.buckets == 0 || !spec.cuts.share_lines || spec.deck.len() != 52 || spec.recall != Recall::Current {
            return Err(BlueprintError::Unsuited);
        }
        Ok(())
    }

    /// Train a blueprint. `progress` hears the iterations done so far.
    pub fn train(spec: SamplerSpec, iters: u64, threads: usize, mut progress: impl FnMut(u64)) -> Result<Self, BlueprintError> {
        Self::check(&spec)?;
        let mut s = Sampler::new(spec)?;
        let batch = BATCH.min((iters / 20).max(1));
        while s.iterations() < iters {
            s.iterate_batched(batch.min(iters - s.iterations()), batch, threads)?;
            progress(s.iterations());
        }
        Ok(Self { s, gain: None })
    }

    /// Measure and keep a lower bound on exploitability.
    pub fn measure(&mut self, iters: u64, deals: usize, threads: usize) -> Result<(f64, f64), BlueprintError> {
        let g = self.s.response_gain(iters, BATCH.min((iters / 20).max(1)), deals, threads, 5)?;
        self.gain = Some(g);
        Ok(g)
    }

    pub fn iterations(&self) -> u64 {
        self.s.iters
    }

    pub fn stack(&self) -> u32 {
        self.s.g.spec.stack
    }

    pub fn buckets(&self) -> u32 {
        self.s.g.spec.cuts.buckets
    }

    /// Everything a stored row's meaning depends on.
    fn fingerprint(s: &Sampler) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325;
        let g = &s.g;
        fnv(&mut h, VERSION as u64);
        fnv(&mut h, g.spec.stack as u64);
        fnv(&mut h, g.spec.cuts.buckets as u64);
        for n in &g.tree.nodes {
            match n {
                Node::End(p) => p.iter().for_each(|x| fnv(&mut h, x.to_bits())),
                Node::Decide { player, bets, children } => {
                    fnv(&mut h, *player as u64);
                    bets.iter().for_each(|&b| fnv(&mut h, 100 + b as u64));
                    children.iter().for_each(|c| fnv(&mut h, c.map_or(u64::MAX, |c| c as u64)));
                }
            }
        }
        for b in &g.bucket {
            b.iter().for_each(|&x| fnv(&mut h, x as u64));
        }
        for m in &g.two {
            m.iter().for_each(|&x| fnv(&mut h, x as u64));
        }
        h
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let t = &self.s.t;
        let mut out = Vec::with_capacity(64 + t.rows.len() * 9 + t.data.len() * 4);
        out.extend_from_slice(MAGIC);
        let (g, e) = self.gain.unwrap_or((f64::NAN, f64::NAN));
        for x in [Self::fingerprint(&self.s), self.s.iters, self.s.rng.state(), g.to_bits(), e.to_bits(), t.rows.len() as u64] {
            out.extend_from_slice(&x.to_le_bytes());
        }
        let mut rows: Vec<(u32, Key)> = t.rows.iter().map(|(&k, &o)| (o, k)).collect();
        rows.sort_unstable_by_key(|x| x.0);
        for (i, &(o, k)) in rows.iter().enumerate() {
            let end = rows.get(i + 1).map_or(t.data.len(), |x| x.0 as usize);
            out.extend_from_slice(&k.0.to_le_bytes());
            out.extend_from_slice(&k.1.to_le_bytes());
            out.push(((end - o as usize) / 2) as u8);
            for x in &t.data[o as usize..end] {
                out.extend_from_slice(&x.to_le_bytes());
            }
        }
        let sum = checksum(&out);
        out.extend_from_slice(&sum.to_le_bytes());
        out
    }

    /// Read a blueprint of `spec`. A file from another game, tree or bucketing is refused.
    pub fn from_bytes(spec: SamplerSpec, bytes: &[u8]) -> Result<Self, BlueprintError> {
        Self::check(&spec)?;
        if bytes.len() < 64 || &bytes[..8] != MAGIC {
            return Err(BlueprintError::NotOne);
        }
        let (body, tail) = bytes.split_at(bytes.len() - 8);
        let sum = checksum(body);
if sum.to_le_bytes() != tail {
            return Err(BlueprintError::Damaged);
        }
        let mut r = Reader(&body[8..]);
        let mut s = Sampler::new(spec)?;
        s.g.tree.grow_all()?;
        if r.u64()? != Self::fingerprint(&s) {
            return Err(BlueprintError::OtherGame);
        }
        s.iters = r.u64()?;
        s.rng = Rng::new(r.u64()?);
        let (g, e) = (f64::from_bits(r.u64()?), f64::from_bits(r.u64()?));
        let rows = r.u64()?;
        for _ in 0..rows {
            let (node, hk) = (r.u32()?, r.u32()?);
            let n = r.take::<1>()?[0] as usize;
            let fits = match s.g.tree.nodes.get(node as usize) {
                Some(Node::Decide { bets, .. }) => if bets.is_empty() { (1..=2).contains(&n) } else { n == bets.len() },
                _ => false,
            };
            if !fits {
                return Err(BlueprintError::Misfit);
            }
            for x in s.t.row((node, hk, 0), n) {
                *x = f32::from_le_bytes(r.take()?);
            }
        }
        Ok(Self { s, gain: (!g.is_nan()).then_some((g, e)) })
    }

    pub fn save(&self, path: &Path) -> Result<(), BlueprintError> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(BlueprintError::file)?;
        }
        theta_runtime::files::write_whole(path, self.to_bytes()).map_err(BlueprintError::file)
    }

    /// The blueprint decision that matches the table, if there is one with the same actions.
    pub fn find(&self, h: &Hand) -> Option<usize> {
        let node = self.s.g.tree.find(&Shape::of(h)?)?;
        let Node::Decide { bets, .. } = &self.s.g.tree.nodes[node] else { return None };
        let legal = h.legal_bets();
        (!bets.iter().any(|b| !legal.contains(b))).then_some(node)
    }

    pub fn next(&self, node: usize, a: Act) -> Option<usize> {
        self.s.g.next(node, a)
    }

    fn here(&self, node: usize, i: usize) -> Here {
        self.s.g.here(node, i as u32, 0)
    }

    fn act(bets: &[BetAction], h: &Here, a: usize) -> Act {
        if bets.is_empty() { Act::Draw(h.menu[a]) } else { Act::Bet(bets[a]) }
    }

    fn bets(&self, node: usize) -> &[BetAction] {
        match &self.s.g.tree.nodes[node] {
            Node::Decide { bets, .. } => bets,
            Node::End(_) => &[],
        }
    }

    fn trained(&self, h: &Here) -> bool {
        self.s.t.get(h.key, h.n).is_some_and(|r| r.iter().any(|&x| x > 0.0))
    }

    /// Strategy for `hole`, draw masks in `hole` order. None when training never saw it.
    pub fn strategy(&self, node: usize, hole: [Card; 4]) -> Option<Vec<(Act, f64)>> {
        if !matches!(self.s.g.tree.nodes[node], Node::Decide { .. }) {
            return None;
        }
        let h = self.here(node, combo_index(hole));
        if !self.trained(&h) {
            return None;
        }
        let sig = self.s.t.policy(&h);
        let bets = self.bets(node);
        Some((0..h.n).map(|a| (Self::act(bets, &h, a), sig[a] as f64)).map(|(a, p)| (in_order(hole, a), p)).collect())
    }

    /// How often each hand takes bet `a` at `node`.
    pub fn bet_freq(&self, node: usize, a: BetAction) -> Option<Vec<f64>> {
        let c = self.s.g.choice(node, Act::Bet(a))?;
        let b = &self.s.g.bucket[self.s.g.tree.shapes[node].left as usize];
        let mut per = vec![f64::NAN; self.buckets() as usize];
        Some(
            b.iter()
                .enumerate()
                .map(|(i, &k)| {
                    let k = k as usize;
                    if per[k].is_nan() {
                        let h = self.here(node, i);
                        per[k] = self.s.t.policy(&h)[c] as f64;
                    }
                    per[k]
                })
                .collect(),
        )
    }

    /// `range` after its owner was seen to draw `count` cards at `node`.
    pub fn advance(&self, node: usize, range: &[f64], count: u8) -> Vec<f64> {
        self.advance_as(node, range, count, OFF_POLICY, 3)
    }

    /// [`Self::advance`] with `off` of every hand drawing `count` whatever the strategy says. To grade the
    /// strategy `off` is 0: it is not to blame for hands it never brings. More `samples` make a smoother range.
    pub fn advance_as(&self, node: usize, range: &[f64], count: u8, off: f64, samples: usize) -> Vec<f64> {
        let left = self.s.g.tree.shapes[node].left as usize;
        let t = DrawTable::get();
        let mut seen: Map<u32, [f32; 16]> = Map::default();
        let mut out = vec![(0u8, 0.0); range.len()];
        for (i, &w) in range.iter().enumerate() {
            if w <= 0.0 {
                continue;
            }
            let h = self.here(node, i);
            let sig = *seen.entry(h.key.1).or_insert_with(|| self.s.t.policy(&h));
            let (mask, p) = match (0..h.n).find(|&a| h.menu[a].count_ones() == count as u32) {
                Some(a) => (h.menu[a], sig[a] as f64),
                None => (t.by_count(i, left).get(count as usize).copied().flatten().unwrap_or_else(|| fallback_mask(combos()[i].cards, count)), 0.0),
            };
            out[i] = (mask, (1.0 - off) * p + off);
        }
        advance_with(range, left, samples, |i| out[i])
    }

    /// Estimated net chips of each action at `node` for `hole` against `opp`, with the
    /// standard error of its gap to the first action. `dead` are cards `hole`'s owner threw.
    /// None when no opponent hand fits.
    pub fn values(&self, node: usize, hole: [Card; 4], dead: u64, opp: &[f64], samples: usize, seed: u64) -> Option<Vec<(Act, f64, f64)>> {
        let g = &self.s.g;
        let i = combo_index(hole);
        let mine = combos()[i].mask | dead;
        let h = self.here(node, i);
        let mut cum = Vec::with_capacity(opp.len());
        let mut acc = 0.0;
        for (c, &w) in combos().iter().zip(opp) {
            if c.mask & mine == 0 {
                acc += w;
            }
            cum.push(acc);
        }
        if acc <= 0.0 {
            return None;
        }
        let mut rng = Rng::new(seed);
        let mut sum = vec![(0.0f64, 0.0f64, 0.0f64); h.n];
        for _ in 0..samples {
            let u = rng.unit() * acc;
            let j = cum.partition_point(|&c| c <= u).min(cum.len() - 1);
            let mut d = Deal { now: [j as u32; 2], thrown: [0; 2], used: mine | combos()[j].mask, burned: false };
            d.now[h.q] = i as u32;
            d.thrown[h.q] = dead;
            g.open_draw(node, &mut d, &mut rng);
            let mut fresh = [0u8; 4];
            if h.nbets == 0 {
                let mut used = d.used;
                for f in fresh.iter_mut().take(g.spec.max_draw as usize) {
                    *f = g.take(&mut rng, &mut used);
                }
            }
            let order = rng.next();
            let mut first = 0.0;
            for (a, x) in sum.iter_mut().enumerate() {
                let (k, e) = g.step(node, &h, a, &fresh, d);
                let v = g.play_from([&self.s.t, &self.s.t], k, e, order);
                let v = if h.q == 0 { v } else { -v };
                if a == 0 {
                    first = v;
                }
                x.0 += v;
                x.1 += v - first;
                x.2 += (v - first) * (v - first);
            }
        }
        let n = samples as f64;
        let bets = self.bets(node);
        Some((0..h.n).map(|a| {
            let m = sum[a].1 / n;
            (in_order(hole, Self::act(bets, &h, a)), sum[a].0 / n, ((sum[a].2 / n - m * m).max(0.0) / n).sqrt())
        }).collect())
    }
}

fn in_order(hole: [Card; 4], a: Act) -> Act {
    match a {
        Act::Draw(m) => Act::Draw(unsort(hole, m)),
        b => b,
    }
}

/// Where the shared Play blueprint stands.
#[derive(Clone)]
pub enum Shared {
    Missing,
    Training { done: u64, of: u64 },
    Ready(Arc<Blueprint>),
    Failed(BlueprintError),
}

static SHARED: Mutex<Shared> = Mutex::new(Shared::Missing);

fn shared_file(stack: u32) -> Option<PathBuf> {
    if theta_runtime::cache::disabled_by_env() {
        return None;
    }
    Some(theta_runtime::cache::cache_dir()?.join("badugi").join(format!("blueprint-v{VERSION}-{stack}-{PLAY_ITERS}.bin")))
}

/// The shared Play blueprint for `stack`. The first call reads it from the cache or starts
/// training it in the background.
pub fn shared(stack: u32) -> Shared {
    let mut st = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(*st, Shared::Missing) {
        let spec = SamplerSpec::full_hand(stack, 1);
        let file = shared_file(stack);
        let read = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| Blueprint::from_bytes(spec.clone(), &b).ok());
        *st = match read {
            Some(b) => Shared::Ready(Arc::new(b)),
            None => {
                std::thread::spawn(move || {
                    let set = |x| *SHARED.lock().unwrap_or_else(|e| e.into_inner()) = x;
                    let threads = theta_runtime::resources::threads().saturating_sub(2).max(1);
                    let train = || {
                        let mut b = Blueprint::train(spec, PLAY_ITERS, threads, |done| set(Shared::Training { done, of: PLAY_ITERS }))?;
                        b.measure(2_000_000, 200_000, threads)?;
                        Ok(b)
                    };
                    // A fault here would otherwise show "training" for ever.
                    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(train)).unwrap_or_else(|_| Err(BlueprintError::Fault));
                    match made {
                        Ok(b) => {
                            if let Some(f) = &file {
                                let _ = b.save(f);
                            }
                            set(Shared::Ready(Arc::new(b)));
                        }
                        Err(e) => set(Shared::Failed(e)),
                    }
                });
                Shared::Training { done: 0, of: PLAY_ITERS }
            }
        };
    }
    st.clone()
}

#[cfg(test)]
pub fn small() -> Arc<Blueprint> {
    static B: std::sync::OnceLock<Arc<Blueprint>> = std::sync::OnceLock::new();
    B.get_or_init(|| {
        let mut spec = SamplerSpec::full_hand(200, 3);
        spec.cuts.buckets = 20;
        Arc::new(Blueprint::train(spec, 40_000, 4, |_| {}).unwrap())
    })
    .clone()
}

#[cfg(test)]
pub(super) mod tests {
    use crate::hands::classes::Classes;
    use crate::rules::Setup;
    use super::*;
    use theta_cards::badugi::parse_hand;

    #[test]
    fn a_saved_blueprint_reads_back_and_others_are_refused() {
        let b = small();
        let bytes = b.to_bytes();
        let spec = b.s.g.spec.clone();
        let c = Blueprint::from_bytes(spec.clone(), &bytes).unwrap();
        assert_eq!(c.to_bytes(), bytes);
        let mut other = spec.clone();
        other.cuts.buckets = 21;
        assert!(matches!(Blueprint::from_bytes(other, &bytes), Err(BlueprintError::OtherGame)));
        let mut unsplit = spec.clone();
        unsplit.cuts.split = false;
        assert!(matches!(Blueprint::from_bytes(unsplit, &bytes), Err(BlueprintError::OtherGame)));
        let mut bad = bytes.clone();
        bad[200] ^= 1;
        assert!(matches!(Blueprint::from_bytes(spec, &bad), Err(BlueprintError::Damaged)));
    }

    #[test]
    fn table_states_match_from_either_seat() {
        let b = small();
        for button in 0..2 {
            let mut setup = Setup::heads_up(1);
            setup.stacks = vec![200, 200];
            setup.button = button;
            let mut h = Hand::start(setup).unwrap();
            let mut node = 0;
            for a in [Act::Bet(BetAction::Raise), Act::Bet(BetAction::Call), Act::Draw(1), Act::Draw(0), Act::Bet(BetAction::Check), Act::Bet(BetAction::Bet)] {
                assert_eq!(b.find(&h), Some(node));
                assert_eq!(b.s.g.actor(node), (h.actor().unwrap() + 2 - button) % 2);
                match a {
                    Act::Bet(x) => h.bet(x).unwrap(),
                    Act::Draw(k) => h.draw((1 << k) - 1).unwrap(),
                }
                node = b.next(node, a).unwrap();
            }
            assert_eq!(b.find(&h), Some(node));
        }
    }

    #[test]
    fn draw_masks_follow_the_card_order() {
        let b = small();
        let node = b.next(b.next(0, Act::Bet(BetAction::Call)).unwrap(), Act::Bet(BetAction::Check)).unwrap();
        let hole = parse_hand("KdAs3d2h").unwrap();
        let st = b.strategy(node, hole).unwrap();
        let Act::Draw(m) = st[1].0 else { panic!() };
        assert_eq!(crate::hands::draw_value::discard_text(hole, m), "Kd");
    }

    #[test]
    fn values_agree_with_the_line_estimate() {
        let b = small();
        let hole = parse_hand("As2h3dKd").unwrap();
        let mut s = Blueprint::from_bytes(b.s.g.spec.clone(), &b.to_bytes()).unwrap().s;
        let want = s.action_values(&[], hole, 20_000, 1).unwrap();
        let got = b.values(0, hole, 0, &vec![1.0; combos().len()], 20_000, 2).unwrap();
        assert_eq!(got[0].1, -5.0);
        for (x, y) in want.iter().zip(&got) {
            assert!((x.1 - y.1).abs() < 5.0 * (x.2 + y.2) + 0.01, "{x:?} {y:?}");
        }
    }

    #[test]
    #[ignore]
    fn train_play_blueprint() {
        let b = loop {
            match shared(200) {
                Shared::Ready(b) => break b,
                Shared::Failed(e) => panic!("{e}"),
                Shared::Training { done, of } => {
                    eprintln!("T {done}/{of}");
                    std::thread::sleep(std::time::Duration::from_secs(5));
                }
                Shared::Missing => std::thread::sleep(std::time::Duration::from_secs(1)),
            }
        };
        eprintln!("T gain {:?}", b.gain);
        eprintln!("T file {:?}", shared_file(200));
    }

    /// Carry the shared blueprint's play after the third draw into the exact solver, on the
    /// ranges the blueprint brings there.
    #[test]
    #[ignore]
    fn last_round_against_exact() {
        let Shared::Ready(b) = shared(200) else { panic!("train the blueprint first") };
        grade_last_rounds(&b);
    }

    pub(in crate::solve) fn grade_last_rounds(b: &Blueprint) {
        use crate::solve::last_round::{for_hand, Hands};
        use BetAction::*;
        let cl = Classes::get();
        // One hand per class keeps the exact solve quick.
        let pick: Vec<usize> = cl.rep.iter().map(|&i| i as usize).collect();
        let hands = Hands::new(pick.iter().map(|&i| combos()[i]).collect());
        for (pre, mid) in [(vec![Call, Check], vec![Check, Check]), (vec![Raise, Call], vec![Check, Check]), (vec![Raise, Call], vec![Check, Bet, Call])] {
            for counts in [[1u8, 1], [0, 1], [1, 2], [2, 1]] {
                let mut setup = Setup::heads_up(1);
                setup.stacks = vec![200, 200];
                let mut h = Hand::start(setup).unwrap();
                let mut r = [vec![1.0; combos().len()], vec![1.0; combos().len()]];
                let mut node = 0;
                let mut ok = true;
                let mut k = 0;
                while h.street() != crate::rules::Street::Draw3 {
                    let q = h.actor().unwrap();
                    let a = if h.phase() == crate::rules::Phase::Drawing {
                        k = 0;
                        let c = counts[q];
                        r[q] = b.advance_as(node, &r[q], c, 0.0, 40);
                        h.draw((1 << c) - 1).unwrap();
                        Act::Draw(c)
                    } else {
                        let l = if h.street() == crate::rules::Street::PreDraw { &pre } else { &mid };
                        let a = l[k];
                        k += 1;
                        let f = b.bet_freq(node, a).unwrap();
                        r[q].iter_mut().zip(f).for_each(|(x, f)| *x *= f);
                        h.bet(a).unwrap();
                        Act::Bet(a)
                    };
                    node = b.next(node, a).unwrap();
                    for x in r.iter_mut() {
                        let m = x.iter().copied().fold(0.0, f64::max);
                        if m <= 0.0 { ok = false; } else { x.iter_mut().for_each(|v| *v /= m); }
                    }
                    if !ok { break; }
                }
                if !ok { continue; }
                let sub = [0, 1].map(|q| cl.mean(&r[q]).iter().zip(&cl.size).map(|(m, &z)| m * z as f64).collect::<Vec<f64>>());
                let mut g = for_hand(&h, hands.clone(), None, sub, Some(4)).unwrap();
                g.load_strategy(|line, _| {
                    let mut at = node;
                    for &a in line {
                        at = b.next(at, Act::Bet(a)).ok_or(SolveError::NoSuchLine)?;
                    }
                    Ok(b.bets(at).iter().map(|&a| {
                        let f = b.bet_freq(at, a).unwrap();
                        (a, pick.iter().map(|&i| f[i]).collect())
                    }).collect())
                }).unwrap();
                let e = g.exploitability();
                g.iterate(200);
                eprintln!("X {pre:?} {mid:?} {counts:?} pot {}: blueprint {:.2}% exact {:.2}%", g.pot(), 100.0 * e / g.pot(), 100.0 * g.exploitability() / g.pot());
            }
        }
    }
}
