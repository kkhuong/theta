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

/// What the end of a hand is worth to every seat: `f(final stacks, who won each busted seat's last chips)`.
pub type SeatValue = Box<dyn Fn(&[i64], &[Option<Vec<usize>>]) -> Vec<f64>>;

/// The reference's own money beyond chips: every seat's stack behind (the players' `seat`s among them), the value of
/// an end, and what is subtracted per player.
pub struct Money3 {
    pub behind: Vec<i64>,
    pub seat: Vec<usize>,
    pub value: SeatValue,
    pub baseline: Vec<f64>,
}

/// The bunching weight of a board and one hand per player.
pub type DealWeight3 = Box<dyn Fn(&[u8], &[(u8, u8)]) -> f64>;

pub struct RefGame3 {
    pub money: Option<Money3>,
    pub deal_factor: Option<DealWeight3>,
    factor_cache: RefCell<HashMap<(u64, Vec<usize>), f64>>,
    /// Per node: the actions offered, the engine's line to it (`x-b3-/7h`; "" where the line goes through a card a
    /// reduced tree left out), and for a decision the engine node read (its address) with the row index of each hand.
    pub actions: Vec<Vec<crate::multiway::tree::Act>>,
    pub lines: Vec<Option<String>>,
    /// Cards on the board at each node.
    pub board_len: Vec<usize>,
    pub source: Vec<(usize, Vec<usize>)>,
    pub n: usize,
    pub board: Vec<u8>,
    pub hands: Vec<Vec<(u8, u8)>>,
    pub weights: Vec<Vec<f64>>,
    pub nodes: Vec<RNode3>,
    pub pot: i64,
    /// Units of a chip, for the lines' amounts ([`crate::multiway::tree::TreeConfig::chip`]).
    pub chip: i64,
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
        RefGame3::from_game_with(g, rake, pot, None, None)
    }

    /// `from_game` with the reference's own money and bunching weights (the engine's are never read).
    pub fn from_game_with(
        g: &Game,
        rake: Option<(f64, i64)>,
        pot: i64,
        money: Option<Money3>,
        deal_factor: Option<DealWeight3>,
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
            money,
            deal_factor,
            factor_cache: RefCell::new(HashMap::new()),
            actions: vec![],
            lines: vec![],
            board_len: vec![],
            source: vec![],
            n,
            board: g.ctx.cfg.board.clone(),
            hands,
            weights,
            nodes: vec![],
            pot,
            chip: g.ctx.cfg.chip,
            rake,
            cache: RefCell::new(HashMap::new()),
        };
        let mut prof = Profile3(vec![]);
        let same: [u8; 52] = std::array::from_fn(|c| c as u8);
        let mut board = rg.board.clone();
        rg.import(&g.root, &built.root, &built.ends, &mut prof, &same, &mut board, Some(String::new()))?;
        Ok((rg, prof))
    }

    /// `map`: the real cards -> the cards of the engine's (possibly reduced) tree here; `board`: the real board.
    #[allow(clippy::too_many_arguments)]
    fn import(
        &mut self,
        game: &Node,
        built: &Node,
        ends: &[EndKey],
        prof: &mut Profile3,
        map: &[u8; 52],
        board: &mut Vec<u8>,
        line: Option<String>,
    ) -> Result<usize, String> {
        let id = self.nodes.len();
        self.nodes.push(RNode3::Term {
            key: EndKey {
                invested: vec![],
                folded: vec![],
            },
        });
        self.actions.push(vec![]);
        self.source.push((0, vec![]));
        self.lines.push(line.clone());
        self.board_len.push(board.len());
        prof.0.push(vec![]);
        let step = |t: String| {
            line.as_ref()
                .map(|l| if l.is_empty() { t.clone() } else { format!("{l}-{t}") })
        };
        match (game, built) {
            (Node::Action(a), Node::Action(b)) => {
                let nh = self.hands[a.player].len();
                let k = a.actions.len();
                // Each hand's row in the engine's node: the hand with its suits as the tree names them.
                let at: Vec<usize> = self.hands[a.player]
                    .iter()
                    .map(|&(x, y)| {
                        let (x, y) = (map[x as usize], map[y as usize]);
                        self.hands[a.player]
                            .iter()
                            .position(|&h| h == (x, y) || h == (y, x))
                            .ok_or("a reduced tree on ranges that are not suit-symmetric")
                    })
                    .collect::<Result<_, _>>()?;
                let own = |row: &[f64]| -> Vec<f64> {
                    (0..k * nh).map(|i| row[i / nh * nh + at[i % nh]]).collect()
                };
                let avg: Vec<f64> = a.average_strategy(nh).iter().map(|&x| x as f64).collect();
                prof.0[id] = own(&avg);
                self.actions[id] = a.actions.iter().copied().collect();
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
                    (at.iter().map(|&h| l.mask[h]).collect(), own(&row))
                });
                self.source[id] = (&**a as *const _ as usize, at);
                let mut kids = vec![];
                for ((gc, bc), act) in a.children.iter().zip(b.children.iter()).zip(a.actions.iter()) {
                    kids.push(self.import(gc, bc, ends, prof, map, board, step(act.token(self.chip)))?);
                }
                self.nodes[id] = RNode3::Act {
                    player: a.player,
                    kids,
                    lock,
                };
            }
            (Node::Chance(c), Node::Chance(b)) => {
                let mut cards = vec![];
                for card in 0..52u8 {
                    if board.contains(&card) {
                        continue;
                    }
                    let t = map[card as usize];
                    let mut m2 = *map;
                    let (i, l) = if let Some(i) = c.cards.iter().position(|&x| x == t) {
                        (i, step(format!("/{}", crate::cards::card_str(t))))
                    } else if let Some(x) = c.iso.iter().find(|x| x.0 == t) {
                        // The card stands for another with two suits swapped, below it too.
                        let (s1, s2) = crate::multiway::tree::SWAPS[x.2 as usize];
                        for y in m2.iter_mut() {
                            let s = *y & 3;
                            *y = (*y & !3) | if s == s1 { s2 } else if s == s2 { s1 } else { s };
                        }
                        (x.1 as usize, None)
                    } else {
                        return Err(format!("the tree deals no {}", crate::cards::card_str(card)));
                    };
                    if m2[card as usize] != c.cards[i] {
                        return Err("a left-out card is not the image of the card standing for it".into());
                    }
                    board.push(card);
                    let k = self.import(&c.children[i], &b.children[i], ends, prof, &m2, board, l)?;
                    board.pop();
                    cards.push((card, k));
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

    /// The bunching weight of a deal on `board` (1 without bunching).
    pub fn weight_of(&self, board: &[u8], h: &[usize]) -> f64 {
        let Some(f) = &self.deal_factor else {
            return 1.0;
        };
        let key = (board.iter().fold(0u64, |m, &c| m | bit(c)), h.to_vec());
        if let Some(&w) = self.factor_cache.borrow().get(&key) {
            return w;
        }
        let hands: Vec<(u8, u8)> = h.iter().enumerate().map(|(p, &i)| self.hands[p][i]).collect();
        let w = f(board, &hands);
        self.factor_cache.borrow_mut().insert(key, w);
        w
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

    /// The players' starting weights of a deal, without the bunching weight.
    pub fn prior(&self, h: &[usize]) -> f64 {
        h.iter()
            .enumerate()
            .map(|(p, &i)| self.weights[p][i])
            .product()
    }

    /// A deal's share of every average: `prior` times the bunching weight on the starting board.
    pub fn deal_weight(&self, h: &[usize]) -> f64 {
        h.iter()
            .enumerate()
            .map(|(p, &i)| self.weights[p][i])
            .product::<f64>()
            * self.weight_of(&self.board, h)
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
        let mut v = self.values_with(key, &strength);
        let w = self.weight_of(board, h);
        v.iter_mut().for_each(|x| *x *= w);
        v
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
        if live.iter().any(|&p| inv[p] == 0) {
            // A player still in who put nothing in (all-in before the flop, or nobody bet): the starting pot is a layer of
            // its own, which he can win.
            levels.push(0);
        }
        levels.sort_unstable();
        levels.dedup();
        // Levels with the same winners are one pot (folded or beaten chips do not split a pot): rake and odd units are
        // worked out per pot.
        let winners_at = |hi: i64| -> Vec<usize> {
            let e: Vec<usize> = live.iter().cloned().filter(|&p| inv[p] >= hi).collect();
            let best = e.iter().map(|&p| strength[p].unwrap()).max();
            e.into_iter().filter(|&p| strength[p] == best).collect()
        };
        let all = levels.clone();
        let levels: Vec<i64> = all
            .iter()
            .enumerate()
            .filter(|&(i, &hi)| i + 1 == all.len() || winners_at(all[i + 1]) != winners_at(hi))
            .map(|x| *x.1)
            .collect();
        let mut win = vec![0i64; n];
        // Who won each player's last chips (of those with nothing left behind).
        let mut taker: Vec<Vec<usize>> = vec![vec![]; n];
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
            for p in 0..n {
                if li == 0 || inv[p] > lo {
                    taker[p] = winners.clone();
                }
            }
            for &w in &winners {
                win[w] += amount / ties;
            }
            // The odd units: to the tied winner who put in least, then the highest seat.
            winners.sort_by(|&a, &b| inv[a].cmp(&inv[b]).then(b.cmp(&a)));
            win[winners[0]] += amount % ties;
            lo = hi;
        }
        let Some(m) = &self.money else {
            return (0..n).map(|p| (win[p] - inv[p]) as f64).collect();
        };
        let mut stacks = m.behind.clone();
        let mut busted: Vec<Option<Vec<usize>>> = vec![None; stacks.len()];
        for p in 0..n {
            stacks[m.seat[p]] += win[p] - inv[p];
            if stacks[m.seat[p]] == 0 {
                let mut by: Vec<usize> = taker[p].iter().map(|&q| m.seat[q]).collect();
                by.sort_unstable();
                busted[m.seat[p]] = Some(by);
            }
        }
        let v = (m.value)(&stacks, &busted);
        (0..n).map(|p| v[m.seat[p]] - m.baseline[p]).collect()
    }

    pub fn deck_after(&self, board_len: usize) -> f64 {
        (52 - board_len - 2 * self.n) as f64
    }
}
