//! Depth-limited flop solving for Play vs theta: the flop's betting is solved with the matrix
//! solver (`theta_preflop::play_matrix`) and every line that sees the turn with chips behind ends in a leaf
//! valued by the hands' equity over all turn and river cards, with the out-of-position
//! player's realization discount (`FLOP_DISCOUNT`, scaled by the stack-to-pot ratio). The
//! turn and river are solved exactly when they come (`exact.rs`).

use rayon::prelude::*;
use theta_postflop::cards::{all_combos, Card};
use theta_postflop::settle::Settle;
use theta_runtime::gains::{Reached, Rule};
use theta_preflop::play_matrix::{MGame, Matrix};

pub const FLOP_DISCOUNT: f64 = 0.06;

/// The hands of a range that do not touch the board, with their weights.
pub fn hands_of(range: &[f32], board: &[Card]) -> (Vec<(Card, Card)>, Vec<f32>, Vec<usize>) {
    let mask = theta_postflop::cards::mask_of(board);
    let mut hands = vec![];
    let mut w = vec![];
    let mut idx = vec![];
    for (i, (a, b)) in all_combos().into_iter().enumerate() {
        if range[i] > 0.0 && mask & (1u64 << a | 1u64 << b) == 0 {
            hands.push((a, b));
            w.push(range[i]);
            idx.push(i);
        }
    }
    (hands, w, idx)
}

/// Pair weights (1 when two hands share no card) and player 0's equity over every way the board
/// can be completed (flop: turn and river; turn: river; river: the board itself).
pub fn equity_matrix(
    board: &[Card],
    h0: &[(Card, Card)],
    h1: &[(Card, Card)],
) -> (Vec<f32>, Vec<f32>) {
    let used = theta_postflop::cards::mask_of(board);
    let rest: Vec<Card> = (0..52u8).filter(|c| used & (1u64 << c) == 0).collect();
    // Every way to complete the board to five cards (a river board: the board itself).
    let mut runouts: Vec<Vec<Card>> = vec![];
    match board.len() {
        3 => {
            for i in 0..rest.len() {
                for j in i + 1..rest.len() {
                    runouts.push(vec![rest[i], rest[j]]);
                }
            }
        }
        4 => runouts.extend(rest.iter().map(|&c| vec![c])),
        _ => runouts.push(vec![]),
    }
    let strengths = |hands: &[(Card, Card)]| -> Vec<Vec<u32>> {
        runouts
            .par_iter()
            .map(|extra| {
                let m = theta_postflop::cards::mask_of(extra);
                let mut cards = board.to_vec();
                cards.extend_from_slice(extra);
                cards.push(0);
                cards.push(0);
                hands
                    .iter()
                    .map(|&(a, b)| {
                        if m & (1u64 << a | 1u64 << b) != 0 {
                            0
                        } else {
                            let mut c = cards.clone();
                            c[5] = a;
                            c[6] = b;
                            theta_postflop::eval::eval(&c) + 1
                        }
                    })
                    .collect()
            })
            .collect()
    };
    let s0 = strengths(h0);
    let s1 = strengths(h1);
    let n1 = h1.len();
    let rows: Vec<(Vec<f32>, Vec<f32>)> = (0..h0.len())
        .into_par_iter()
        .map(|h| {
            let (a, b) = h0[h];
            let hm = 1u64 << a | 1u64 << b;
            let mut cnt = vec![0u32; n1];
            let mut win = vec![0u32; n1]; // twice the wins plus ties
            for k in 0..runouts.len() {
                let sh = s0[k][h];
                if sh == 0 {
                    continue;
                }
                let row = &s1[k];
                for v in 0..n1 {
                    let sv = row[v];
                    let live = (sv != 0) as u32;
                    cnt[v] += live;
                    win[v] += live * (2 * (sh > sv) as u32 + (sh == sv) as u32);
                }
            }
            let mut w = vec![0.0f32; n1];
            let mut e = vec![0.0f32; n1];
            for v in 0..n1 {
                let (c, d) = h1[v];
                if hm & (1u64 << c | 1u64 << d) == 0 && cnt[v] > 0 {
                    w[v] = 1.0;
                    e[v] = win[v] as f32 / (2.0 * cnt[v] as f32);
                }
            }
            (w, e)
        })
        .collect();
    let mut w = Vec::with_capacity(h0.len() * n1);
    let mut e = Vec::with_capacity(h0.len() * n1);
    for (rw, re) in rows {
        w.extend(rw);
        e.extend(re);
    }
    (w, e)
}

/// `equity_matrix` through a small cache (the last 4 boards and hand lists): a re-solve of the
/// same street (an off-tree size) reuses the matrix.
pub fn cached_equity(
    board: &[Card],
    h0: &[(Card, Card)],
    h1: &[(Card, Card)],
) -> (Vec<f32>, Vec<f32>) {
    use std::sync::{Arc, OnceLock};
    use theta_runtime::registry::{Limits, Registry};
    type Key = (Vec<Card>, Vec<(Card, Card)>, Vec<(Card, Card)>);
    type Cache = Registry<Key, Arc<(Vec<f32>, Vec<f32>)>>;
    // The resource manager's registry `play.equity`: the last 4 stored (a lookup does not refresh one).
    static CACHE: OnceLock<&'static Cache> = OnceLock::new();
    let c = CACHE.get_or_init(|| {
        Registry::new(
            "play.equity",
            Limits {
                max_entries: 4,
                ..Default::default()
            },
        )
        .global()
    });
    let key: Key = (board.to_vec(), h0.to_vec(), h1.to_vec());
    if let Some(v) = c.peek(&key) {
        return (v.0.clone(), v.1.clone());
    }
    let v = Arc::new(equity_matrix(board, h0, h1));
    c.insert(key, v.clone(), 0);
    (v.0.clone(), v.1.clone())
}

/// A flop game: seat-indexed hand lists (player p of the matrix game is seat p).
pub struct FlopGame {
    pub board: Vec<Card>,
    pub hands: [Vec<(Card, Card)>; 2],
    pub combo: [Vec<usize>; 2],
    pub tree: crate::tree::StreetTree,
    pub game: MGame,
    /// The street's line before this game's root (empty for a solve from the street's start;
    /// a safe re-solve starts after the human's off-tree action).
    pub prefix: Vec<crate::tree::Step>,
}

impl FlopGame {
    /// A safe re-solve (`theta_preflop::play_matrix::Gadget`): `alt` is the gadget player's alternative value per
    /// combo (1326, chips in this subgame's frame).
    // The arguments are separate inputs of one routine; a struct would only rename them.
    #[allow(clippy::too_many_arguments)]
    pub fn with_gadget(
        board: &[Card],
        ranges: [&[f32]; 2],
        tree: crate::tree::StreetTree,
        oop_seat: usize,
        kind: theta_preflop::play_matrix::GadgetKind,
        player: usize,
        alt: &[f32],
        tremble: f32,
        prefix: Vec<crate::tree::Step>,
    ) -> Result<FlopGame, String> {
        let (h0, w0, i0) = hands_of(ranges[0], board);
        let (h1, w1, i1) = hands_of(ranges[1], board);
        if h0.is_empty() || h1.is_empty() {
            return Err("a range is empty here".into());
        }
        let (w, e) = cached_equity(board, &h0, &h1);
        let idx = if player == 0 { &i0 } else { &i1 };
        let g = theta_preflop::play_matrix::Gadget {
            kind,
            player,
            alt: idx.iter().map(|&c| alt[c]).collect(),
            tremble,
        };
        let game = MGame::with_gadget(
            tree.nodes.clone(),
            Matrix::new(h0.len(), h1.len(), w, &e),
            [w0, w1],
            oop_seat,
            g,
        );
        Ok(FlopGame {
            board: board.to_vec(),
            hands: [h0, h1],
            combo: [i0, i1],
            tree,
            game,
            prefix,
        })
    }

    /// The game's path (child positions from node 0) of a line of the street, which must start
    /// with `prefix`; through the gadget's "enter" when there is one.
    pub fn path(&self, line: &[crate::tree::Step]) -> Option<Vec<usize>> {
        let rest = line.strip_prefix(self.prefix.as_slice())?;
        let p = crate::tree::path_of(&self.tree, rest)?;
        Some(if self.game.sub_root == 2 {
            std::iter::once(1).chain(p).collect()
        } else {
            p
        })
    }

    /// The tree (moves) node of a game path.
    pub fn tree_node(&self, path: &[usize]) -> usize {
        let p = if self.game.sub_root == 2 {
            &path[1..]
        } else {
            path
        };
        p.iter().fold(0, |i, &a| self.tree.nodes[i].children[a])
    }
    pub fn new(
        board: &[Card],
        ranges: [&[f32]; 2],
        tree: crate::tree::StreetTree,
        oop_seat: usize,
    ) -> Result<FlopGame, String> {
        let (h0, w0, i0) = hands_of(ranges[0], board);
        let (h1, w1, i1) = hands_of(ranges[1], board);
        if h0.is_empty() || h1.is_empty() {
            return Err("a range is empty on this flop".into());
        }
        let (w, e) = cached_equity(board, &h0, &h1);
        let game = MGame::new(
            tree.nodes.clone(),
            Matrix::new(h0.len(), h1.len(), w, &e),
            [w0, w1],
            oop_seat,
        );
        Ok(FlopGame {
            board: board.to_vec(),
            hands: [h0, h1],
            combo: [i0, i1],
            tree,
            game,
            prefix: vec![],
        })
    }

    /// Position of a combo (1326 index) in a seat's hand list.
    pub fn hand_index(&self, seat: usize, combo: usize) -> Option<usize> {
        self.combo[seat].iter().position(|&c| c == combo)
    }

    /// A seat's EV per combo of each action at the decision `path` (`[action][1326]`, NaN where
    /// the combo is not in the game), in this game's frame.
    pub fn action_evs_combos(&self, path: &[usize]) -> Vec<Vec<f64>> {
        let i = self.game.node_at(path);
        let p = self.game.nodes[i].player.unwrap();
        self.game
            .action_evs(path)
            .into_iter()
            .map(|e| {
                let mut out = vec![f64::NAN; 1326];
                for (k, &c) in self.combo[p].iter().enumerate() {
                    out[c] = e[k];
                }
                out
            })
            .collect()
    }

    /// Iterates to `target` (chips) as `MGame::solve` does (a check every `every` iterations, `max_iter`, the
    /// deadline), `rule`'s number held against it, with the settled-root check (theta_postflop::settle): the target stops the solve only once
    /// `settle` says the first decisions have settled. Returns how exact it is in chips; an error where that is not a number.
    // A zero `every` is a caller's mistake: `%` stops on it, `is_multiple_of` would skip every check.
    #[allow(clippy::manual_is_multiple_of)]
    pub fn solve_settled(
        &mut self,
        target: f64,
        rule: Rule,
        max_iter: u32,
        deadline: Option<std::time::Instant>,
        every: u32,
        settle: &mut Settle,
    ) -> Result<Reached, String> {
        let tracked = if settle.on() { self.tracked() } else { vec![] };
        let mut now = Reached { average: f64::INFINITY, largest: None };
        let mut checked = None;
        while self.game.iteration < max_iter {
            self.game.iterate();
            if self.game.iteration % every == 0 || self.game.iteration == max_iter {
                let gains = self.game.gains(rule);
                let held = gains.held()?;
                (now, checked) = (gains.reached(), Some(self.game.iteration));
                let it = self.game.iteration as u64;
                if settle.on() && settle.due(it) {
                    settle.record(
                        it,
                        tracked.iter().map(|p| self.frequencies(p)).collect(),
                        false,
                    );
                }
                if held <= target && settle.settled() {
                    break;
                }
            }
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                break;
            }
        }
        // The deadline can fall between two checks: the answer's number is its own strategy's, not the last check's.
        if checked != Some(self.game.iteration) {
            let gains = self.game.gains(rule);
            gains.held()?;
            now = gains.reached();
        }
        Ok(now)
    }

    /// The settled-root check's decisions as game paths: this game's first decision and, where it is one, the
    /// other player's decision after its check.
    pub fn tracked(&self) -> Vec<Vec<usize>> {
        let Some(root) = self.path(&self.prefix) else {
            return vec![];
        };
        let mut out = vec![];
        if self.game.nodes[self.game.node_at(&root)].player.is_none() {
            return out;
        }
        out.push(root.clone());
        if let Some(c) = self.tree.moves[self.tree_node(&root)]
            .iter()
            .position(|m| *m == crate::rules::Move::Check)
        {
            let mut p = root;
            p.push(c);
            if self.game.nodes[self.game.node_at(&p)].player.is_some() {
                out.push(p);
            }
        }
        out
    }

    /// The range-weighted action frequencies of the decision at the game path `path`.
    pub fn frequencies(&self, path: &[usize]) -> Vec<f64> {
        let i = self.game.node_at(path);
        let Some(p) = self.game.nodes[i].player else {
            return vec![];
        };
        theta_postflop::settle::range_frequencies(&self.game.average(i), &self.game.reach(path)[p])
    }

    /// A seat's reach on 1326 combos at `path`.
    pub fn range_at(&self, path: &[usize], seat: usize) -> Vec<f32> {
        let r = self.game.reach(path);
        let mut out = vec![0.0f32; 1326];
        for (k, &c) in self.combo[seat].iter().enumerate() {
            out[c] = r[seat][k];
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_postflop::cards::{combo_index, parse_board, parse_card};

    #[test]
    fn equity_of_a_set_against_an_overpair() {
        let board = parse_board("7h7d2c").unwrap();
        let c = |s: &str| parse_card(s).unwrap();
        let h0 = vec![(c("Ah"), c("Ad"))];
        let h1 = vec![(c("Ks"), c("Kc")), (c("Ac"), c("7s"))];
        let (w, e) = equity_matrix(&board, &h0, &h1);
        assert_eq!(w, vec![1.0, 1.0]);
        // AA vs KK on 772: about 91%; AA vs A7 (trips): about 7%.
        assert!((e[0] - 0.91).abs() < 0.02, "{}", e[0]);
        assert!(e[1] < 0.12, "{}", e[1]);
        let _ = combo_index(0, 1);
    }
}
