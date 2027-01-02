//! The f64 walks that measure a strategy (`Game::ev`, `exploitability`, `player_results`, node EVs; the f32 ones are
//! `fast::br_walk`), and what every measuring walk checks of suit twins (`crate::twins`,
//! results/suit_check_2026-12-24).

use theta_runtime::error::Error;
use std::sync::atomic::AtomicU64;

use rayon::prelude::*;

use super::{average, fast, fold_values, showdown_values, Game, Rake, Tables};
use crate::cards::Card;
use crate::tree::{ActionNode, Node};
use crate::twins::left_out;

impl Game {
    /// How a measuring walk of this game runs: the average strategy or a best response, its count kept here.
    pub(super) fn measure(&self, avg: bool) -> fast::Measure<'_> {
        fast::Measure { avg, apart: &self.apart }
    }

    /// How many left-out cards the measuring walks of this game (exploitability, EVs) have valued on their own, all told: 0 while
    /// matching hands (suit twins) play alike and every left-out card is read from its twin. Read before and after a check:
    /// more after means the strategy treats matching hands differently, and the check measured it with every suit written
    /// out, which is what it gives up in the real game.
    pub fn left_out_walks(&self) -> u64 {
        self.apart.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The suit swaps this game reads through, checked against its hands, its tree and its bunching weights
    /// (`twins::of_a_game`, `GameBunching::twins_alike`): what no walk could notice. Run when a game is built, before
    /// a file goes into it, and when bunching weights are set.
    pub fn verify_twins(&self) -> Result<(), Error> {
        fn deals(n: &Node, check: &mut impl FnMut(&crate::tree::ChanceNode) -> Result<(), Error>) -> Result<(), Error> {
            match n {
                Node::Action(a) if a.board.len() < 5 => a.children.iter().try_for_each(|c| deals(c, check)),
                Node::Chance(c) => {
                    check(c)?;
                    // A river deal's subtrees deal no more cards.
                    if c.board.len() == 3 { c.children().iter().try_for_each(|c| deals(c, check)) } else { Ok(()) }
                }
                _ => Ok(()),
            }
        }
        let t = &self.t;
        let seats = [0, 1].map(|p| crate::twins::Seat { hands: &t.hands[p], weights: &t.weights[p], swaps: &t.suit_perm[p] });
        let root = &self.cfg.board;
        crate::twins::of_a_game(root, &t.sym, &seats, |check| deals(&self.root, &mut |c| check(&c.board, &c.cards, &c.mirrors)))?;
        match t.bunching.as_deref() {
            Some(w) => w.twins_alike(root, &t.sym, &seats),
            None => Ok(()),
        }
    }
}

/// Sum of a chance node's per-card rows (f64 walks) in card order, each card left out by the isomorphic
/// build (`mirrors`) taking its representative's row with the hands permuted, or its own (`own(i)` for the `i`-th:
/// `twins::left_out`), permuted alike. Times the chance of a card.
pub(super) fn chance_rows_sum<'r>(
    g: &Tables,
    trav: usize,
    ch: &crate::tree::ChanceNode,
    row: impl Fn(usize) -> &'r [f64],
    own: impl Fn(usize) -> Option<&'r [f64]>,
) -> Vec<f64> {
    let mut sum = vec![0.0; g.hands[trav].len()];
    for i in 0..ch.cards.len() {
        for (s, x) in sum.iter_mut().zip(row(i)) {
            *s += x;
        }
    }
    for (i, m) in ch.mirrors.iter().enumerate() {
        let perm = g.suit_perm[trav][m.pair as usize].as_ref().expect("mirror of an asymmetric range");
        let twin = own(i).unwrap_or_else(|| row(m.rep));
        for (s, &q) in sum.iter_mut().zip(perm) {
            *s += twin[q as usize];
        }
    }
    sum.iter_mut().for_each(|s| *s *= ch.weight);
    sum
}

/// What a player's strategy is asked to be worth.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    /// The average strategy.
    Average,
    /// The best action everywhere. A hand whose play is fixed (a nodelock, Pio's lock, a frozen hand) plays that: as the fast walk, `fast::br_walk`.
    BestResponse,
    /// Pio's MES, as Pio shows it: a locked decision plays its average and so does a nodelock's hand, but a frozen hand takes the best action.
    PioMes,
}

/// A river decision's actions are split over threads from this many hands on. With 62 hands and a small tree the threads cost ten times what they save
/// (0.06 ms for 0.006); with 235 hands and many bets they halve the time.
const RIVER_HANDS: usize = 100;

/// What `trav` gets by hand against the opponent's average strategy, for each thing asked, in one walk.
///
/// `par` splits the deals over threads, and the actions: until a river card is dealt, and on a river root from `RIVER_HANDS` hands on; the sums stay in the order of the cards and the actions.
/// `apart` counts the left-out cards walked on their own (`twins::left_out`).
#[allow(clippy::too_many_arguments)]
pub(super) fn values<const K: usize>(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    ask: [Mode; K],
    rake: Rake,
    par: bool,
    apart: &AtomicU64,
) -> [Vec<f64>; K] {
    // An end is worth the same whatever is asked.
    let alike = |v: Vec<f64>| -> [Vec<f64>; K] {
        let mut all = [const { vec![] }; K];
        let (last, others) = all.split_last_mut().expect("something is asked");
        others.iter_mut().for_each(|o| o.clone_from(&v));
        *last = v;
        all
    };
    let nt = g.hands[trav].len();
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        return alike(vec![0.0; nt]);
    }
    match node {
        Node::Fold { folder, pot, invested, .. } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav { -invested[trav] } else { *pot + invested[1 - trav] - paid };
            alike(fold_values(g, trav, reach_o, u))
        }
        Node::Showdown { pot, invested, table, .. } => {
            alike(showdown_values(g, table, trav, reach_o, *pot - rake.taken(*pot, *invested), invested[trav]))
        }
        Node::Chance(ch) => {
            let child_par = par && ch.board.len() == 3;
            // (Shared river subtrees as instances, `crate::rivers`.)
            let card = |i: usize, reach_o: &[f32]| {
                let c: Card = ch.cards[i];
                let mut ro = reach_o.to_vec();
                for &h in &g.card_hands[1 - trav][c as usize] {
                    ro[h as usize] = 0.0;
                }
                let mut rows = ch.child(i).with(|child| values(g, child, trav, &ro, ask, rake, child_par, apart));
                for row in &mut rows {
                    for &h in &g.card_hands[trav][c as usize] {
                        row[h as usize] = 0.0;
                    }
                }
                rows
            };
            let rows = each(ch.cards.len(), par || !ch.mirrors.is_empty(), |i| card(i, reach_o));
            let own = left_out(&[reach_o], |_, q| fast::opponent_swap(g, trav, q), ch.mirrors.iter().copied(), apart, |m, r| card(m.rep, &r[0]));
            std::array::from_fn(|k| chance_rows_sum(g, trav, ch, |i| &rows[i][k], |i| own.row(i).map(|r| &r[k][..])))
        }
        Node::Action(a) => {
            let n = g.hands[a.player].len();
            let avg = average(&a.sums(), a.actions.len(), n);
            let split = par && (a.board.len() < crate::kernel::split_below() || nt >= RIVER_HANDS);
            if a.player == trav {
                let rows = each(a.children.len(), split, |i| values(g, &a.children[i], trav, reach_o, ask, rake, par, apart));
                return std::array::from_fn(|k| own_worth(a, n, &avg, ask[k], |i| &rows[i][k]));
            }
            let rows = each(a.children.len(), split, |i| {
                let r: Vec<f32> = reach_o.iter().zip(&avg[i * n..(i + 1) * n]).map(|(r, s)| r * s).collect();
                values(g, &a.children[i], trav, &r, ask, rake, par, apart)
            });
            let mut sum = alike(vec![0.0; nt]);
            for rows in rows {
                for (sum, row) in sum.iter_mut().zip(rows) {
                    for (s, x) in sum.iter_mut().zip(row) {
                        *s += x;
                    }
                }
            }
            sum
        }
    }
}

/// `f` of `0..n` in order, over threads where `split`.
fn each<T: Send>(n: usize, split: bool, f: impl Fn(usize) -> T + Sync + Send) -> Vec<T> {
    if split && n > 1 {
        (0..n).into_par_iter().map(f).collect()
    } else {
        (0..n).map(f).collect()
    }
}

/// What the player's decision `a` is worth to its `n` hands, from the worth of its actions (`row`) and its average strategy `avg`.
fn own_worth<'r>(a: &ActionNode, n: usize, avg: &[f32], mode: Mode, row: impl Fn(usize) -> &'r [f64]) -> Vec<f64> {
    let actions = a.children.len();
    let played = |strategy: &[f32], h: usize| (0..actions).map(|i| strategy[i * n + h] as f64 * row(i)[h]).sum::<f64>();
    if mode == Mode::Average || mode == Mode::PioMes && a.locked {
        let mut v = vec![0.0; n];
        for i in 0..actions {
            for ((v, &s), x) in v.iter_mut().zip(&avg[i * n..(i + 1) * n]).zip(row(i)) {
                *v += s as f64 * x;
            }
        }
        return v;
    }
    let mut v = vec![f64::NEG_INFINITY; n];
    for i in 0..actions {
        for (v, &x) in v.iter_mut().zip(row(i)) {
            *v = theta_runtime::gains::max64(*v, x);
        }
    }
    // A best answer cannot deviate where the play is fixed.
    if let (Mode::BestResponse, Some(held)) = (mode, a.plays_its_rows()) {
        for h in (0..n).filter(|&h| held(h)) {
            v[h] = played(avg, h);
        }
    }
    if let Some(l) = a.strategy_lock() {
        for h in (0..n).filter(|&h| l.mask[h]) {
            v[h] = played(&l.strategy, h);
        }
    }
    v
}

/// What `trav` gets by hand with the average strategy, and Pio's MES (`Mode::PioMes`), in one walk.
pub fn both_values(
    g: &Tables,
    node: &Node,
    trav: usize,
    reach_o: &[f32],
    rake: Rake,
    par: bool,
) -> (Vec<f64>, Vec<f64>) {
    let [ev, mes] = values(g, node, trav, reach_o, [Mode::Average, Mode::PioMes], rake, par, &AtomicU64::new(0));
    (ev, mes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::range::Range;
    use crate::street_sizes::StreetSizes;
    use crate::tree::TreeConfig;

    /// Asked together the answers are those asked alone, split over threads or not; a frozen hand keeps its play in the best response and not in Pio's MES.
    #[test]
    fn answers_together_are_the_answers_alone() {
        let sizes = StreetSizes { bet: vec![75.0], allin: true, ..Default::default() };
        let cfg = TreeConfig { board: crate::cards::parse_board("Ks7h2c4d").unwrap(), pot: 100.0, eff_stack: 300.0, cap: 2, sizes: std::array::from_fn(|_| std::array::from_fn(|_| sizes.clone())), ..Default::default() };
        let mut g = Game::new(cfg, [&Range::parse("99+,AQs+,76s").unwrap(), &Range::parse("TT+,KQs,A5s").unwrap()]).unwrap();
        (0..3).for_each(|_| g.iterate());
        let rake = Rake { fraction: 0.05, cap: 10.0 };
        let all = |g: &Game, par: bool| values(&g.t, &g.root, 0, &g.t.weights[1], [Mode::Average, Mode::BestResponse, Mode::PioMes], rake, par, &AtomicU64::new(0));
        let free = all(&g, false);
        assert_eq!(free[1], free[2], "nothing is fixed");
        let Node::Action(a) = &mut g.root else { unreachable!("the first player acts") };
        a.set_frozen(Some(vec![true; g.t.hands[0].len()]));
        let together = all(&g, false);
        assert_eq!(together, all(&g, true));
        for (mode, answer) in [Mode::Average, Mode::BestResponse, Mode::PioMes].into_iter().zip(&together) {
            let [alone] = values(&g.t, &g.root, 0, &g.t.weights[1], [mode], rake, true, &AtomicU64::new(0));
            assert_eq!(&alone, answer);
        }
        // A decision locked as a whole plays its average in every answer.
        let Node::Action(a) = &mut g.root else { unreachable!("the first player acts") };
        a.set_frozen(None);
        a.locked = true;
        let locked = all(&g, true);
        assert_eq!(locked[1], locked[2], "both keep the play of a locked decision");
        let sum = |v: &[f64]| v.iter().sum::<f64>();
        assert!(sum(&locked[1]) < sum(&free[1]), "and give up what it gives up");
        assert_eq!(together[2], free[2], "Pio's MES lets a frozen hand deviate");
        assert!(sum(&together[1]) < sum(&together[2]), "the best response does not");
    }
}
