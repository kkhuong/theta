//! The reference for 3 layers (2 to 4 work): the same independence rules as the heads-up reference (`game`, `solve`).
//!
//! Shared with the engine: the game definition (board, hand lists and weights, the explicit betting tree with each
//! terminal's investments and folds, rake, locks). Its own: the recursion over explicit nodes, the regret and strategy
//! storage, the card removal (every deal of mutually disjoint hands is enumerated, with no node skipped for any reach),
//! the showdown (`eval`) and the side-pot payoff below, and the best response.
//!
//! Payoff of a terminal, in the tree's integer units: the largest investment's uncalled part comes back; the pot is cut
//! in layers at the distinct investment levels (the starting pot in the first layer); a layer goes to the best hand among
//! the players who did not fold and put in at least the layer's top (ties split, the odd units to the tied player who
//! put in least, then the highest seat); rake is `round(layer * fraction)` capped at what is left of the cap, taken from
//! layers with more than one contributor, layer by layer from the bottom. A player's value is what he wins minus what he
//! put in (chip EV, net of his stack).

use super::naive_showdown as eval;
use crate::cards::combo_cards;
use crate::multiway::solver::Game;
use crate::multiway::tree::{build, EndKey, Node};
use std::cell::RefCell;
use std::collections::HashMap;

pub enum RNode3 {
    Act {
        player: usize,
        kids: Vec<usize>,
        lock: Option<(Vec<bool>, Vec<f64>)>,
    },
    Chance {
        cards: Vec<(u8, usize)>,
    },
    Term {
        key: EndKey,
    },
}

pub struct RefGame3 {
    pub n: usize,
    pub board: Vec<u8>,
    pub hands: Vec<Vec<(u8, u8)>>,
    pub weights: Vec<Vec<f64>>,
    pub nodes: Vec<RNode3>,
    pub pot: i64,
    /// (fraction, cap in units).
    pub rake: Option<(f64, i64)>,
    cache: RefCell<HashMap<(u64, u8, u8), u32>>,
}

/// Strategy table of every node (`actions x hands`, action-major), empty for non-decisions.
#[derive(Clone)]
pub struct Profile3(pub Vec<Vec<f64>>);

fn bit(c: u8) -> u64 {
    1u64 << c
}

impl RefGame3 {
    /// Copy the definition (and the average strategies) of a 3-player game. `rake` is the payoff model's.
    pub fn from_game(
        g: &Game,
        rake: Option<(f64, i64)>,
        pot: i64,
    ) -> Result<(RefGame3, Profile3), String> {
        let n = g.ctx.n;
        let hands: Vec<Vec<(u8, u8)>> = (0..n)
            .map(|p| {
                g.ctx.hands[p]
                    .iter()
                    .map(|&c| {
                        let (a, b) = combo_cards(c as usize);
                        (a, b)
                    })
                    .collect()
            })
            .collect();
        let weights = (0..n)
            .map(|p| g.ctx.init[p].iter().map(|&w| w as f64).collect())
            .collect();
        let built = build(&g.ctx.cfg, usize::MAX)?;
        let mut rg = RefGame3 {
            n,
            board: g.ctx.cfg.board.clone(),
            hands,
            weights,
            nodes: vec![],
            pot,
            rake,
            cache: RefCell::new(HashMap::new()),
        };
        let mut prof = Profile3(vec![]);
        rg.import(&g.root, &built.root, &built.ends, &mut prof)?;
        Ok((rg, prof))
    }

    fn import(
        &mut self,
        game: &Node,
        built: &Node,
        ends: &[EndKey],
        prof: &mut Profile3,
    ) -> Result<usize, String> {
        let id = self.nodes.len();
        self.nodes.push(RNode3::Term {
            key: EndKey {
                invested: vec![],
                folded: vec![],
            },
        });
        prof.0.push(vec![]);
        match (game, built) {
            (Node::Action(a), Node::Action(b)) => {
                let nh = self.hands[a.player].len();
                let k = a.actions.len();
                prof.0[id] = a.average_strategy(nh).iter().map(|&x| x as f64).collect();
                let lock = a.lock.as_ref().map(|l| {
                    let mut row: Vec<f64> = l.strategy.iter().map(|&x| x as f64).collect();
                    for h in 0..nh {
                        let s: f64 = (0..k).map(|i| row[i * nh + h]).sum();
                        if l.mask[h] {
                            for i in 0..k {
                                row[i * nh + h] = if s > 0.0 {
                                    row[i * nh + h] / s
                                } else {
                                    1.0 / k as f64
                                };
                            }
                        }
                    }
                    (l.mask.clone(), row)
                });
                let mut kids = vec![];
                for (gc, bc) in a.children.iter().zip(b.children.iter()) {
                    kids.push(self.import(gc, bc, ends, prof)?);
                }
                self.nodes[id] = RNode3::Act {
                    player: a.player,
                    kids,
                    lock,
                };
            }
            (Node::Chance(c), Node::Chance(b)) => {
                if !c.iso.is_empty() {
                    return Err("an isomorphic deal: the reference needs the full tree".into());
                }
                let mut cards = vec![];
                for ((card, gc), bc) in c.cards.iter().zip(c.children.iter()).zip(b.children.iter())
                {
                    cards.push((*card, self.import(gc, bc, ends, prof)?));
                }
                self.nodes[id] = RNode3::Chance { cards };
            }
            (Node::Terminal(_), Node::Terminal(t)) => {
                self.nodes[id] = RNode3::Term {
                    key: ends[t.pay as usize].clone(),
                };
            }
            _ => return Err("the game's tree and a fresh build differ in shape".into()),
        }
        Ok(id)
    }

    /// Whether hands (one of each player, `h[p]`) share no card.
    pub fn disjoint(&self, h: &[usize]) -> bool {
        let mut used = 0u64;
        for (p, &i) in h.iter().enumerate() {
            let (a, b) = self.hands[p][i];
            if used & (bit(a) | bit(b)) != 0 {
                return false;
            }
            used |= bit(a) | bit(b);
        }
        true
    }

    /// Every deal (one hand per player, no shared card) at the root board.
    pub fn deals(&self) -> Vec<Vec<usize>> {
        let mut out = vec![];
        let mut cur = vec![0usize; self.n];
        fn rec(rg: &RefGame3, p: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            if p == rg.n {
                out.push(cur.clone());
                return;
            }
            for i in 0..rg.hands[p].len() {
                cur[p] = i;
                if rg.disjoint(&cur[..=p]) {
                    rec(rg, p + 1, cur, out);
                }
            }
        }
        rec(self, 0, &mut cur, &mut out);
        out
    }

    pub fn deal_weight(&self, h: &[usize]) -> f64 {
        h.iter()
            .enumerate()
            .map(|(p, &i)| self.weights[p][i])
            .product()
    }

    pub fn strength(&self, board: &[u8], hand: (u8, u8)) -> u32 {
        let mask = board.iter().fold(0u64, |m, &c| m | bit(c));
        let key = (mask, hand.0, hand.1);
        if let Some(&s) = self.cache.borrow().get(&key) {
            return s;
        }
        let mut seven = board.to_vec();
        seven.push(hand.0);
        seven.push(hand.1);
        let s = eval::seven(&seven);
        self.cache.borrow_mut().insert(key, s);
        s
    }

    /// Every player's value (units) at a terminal for the deal `h` on `board`.
    pub fn values(&self, key: &EndKey, board: &[u8], h: &[usize]) -> Vec<f64> {
        let live = key.folded.iter().filter(|&&f| !f).count();
        let strength: Vec<Option<u32>> = (0..self.n)
            .map(|p| {
                if key.folded[p] {
                    None
                } else if live > 1 {
                    Some(self.strength(board, self.hands[p][h[p]]))
                } else {
                    Some(0)
                }
            })
            .collect();
        self.values_with(key, &strength)
    }

    /// The same from the players' strengths (`None` = folded; bigger wins).
    pub fn values_with(&self, key: &EndKey, strength: &[Option<u32>]) -> Vec<f64> {
        let n = self.n;
        let mut inv = key.invested.clone();
        // The uncalled part of the biggest investment comes back (the top investor is the lowest seat on a tie).
        let top = (0..n)
            .max_by_key(|&p| (inv[p], std::cmp::Reverse(p)))
            .unwrap();
        let second = (0..n)
            .filter(|&p| p != top)
            .map(|p| inv[p])
            .max()
            .unwrap_or(0);
        if inv[top] > second {
            inv[top] = second;
        }
        let live: Vec<usize> = (0..n).filter(|&p| !key.folded[p]).collect();
        let mut levels: Vec<i64> = inv.iter().cloned().filter(|&x| x > 0).collect();
        levels.sort_unstable();
        levels.dedup();
        if levels.is_empty() {
            // Nobody put anything in: one layer, the starting pot, for the best hand among everyone still in.
            levels.push(0);
        }
        let mut win = vec![0i64; n];
        let mut raked = 0i64;
        let mut lo = 0i64;
        for (li, &hi) in levels.iter().enumerate() {
            let mut amount = if li == 0 { self.pot } else { 0 };
            let mut contributors = if li == 0 { n } else { 0 };
            for &x in &inv {
                let c = (x - lo).clamp(0, hi - lo);
                amount += c;
                if li != 0 && c > 0 {
                    contributors += 1;
                }
            }
            let eligible: Vec<usize> = live.iter().cloned().filter(|&p| inv[p] >= hi).collect();
            if eligible.is_empty() {
                // Nobody left to win this layer (cannot happen in a legal tree): it goes back to its contributors.
                for p in 0..n {
                    win[p] += (inv[p] - lo).clamp(0, hi - lo);
                }
                lo = hi;
                continue;
            }
            if contributors > 1 {
                if let Some((fraction, cap)) = self.rake {
                    if fraction > 0.0 && cap - raked > 0 {
                        let fee = ((amount as f64 * fraction).round() as i64).min(cap - raked);
                        amount -= fee;
                        raked += fee;
                    }
                }
            }
            let best = eligible
                .iter()
                .map(|&p| strength[p].unwrap())
                .max()
                .unwrap();
            let mut winners: Vec<usize> = eligible
                .iter()
                .cloned()
                .filter(|&p| strength[p].unwrap() == best)
                .collect();
            let ties = winners.len() as i64;
            for &w in &winners {
                win[w] += amount / ties;
            }
            // The odd units: to the tied winner who put in least, then the highest seat.
            winners.sort_by(|&a, &b| inv[a].cmp(&inv[b]).then(b.cmp(&a)));
            win[winners[0]] += amount % ties;
            lo = hi;
        }
        (0..n).map(|p| (win[p] - inv[p]) as f64).collect()
    }

    pub fn deck_after(&self, board_len: usize) -> f64 {
        (52 - board_len - 2 * self.n) as f64
    }
}
