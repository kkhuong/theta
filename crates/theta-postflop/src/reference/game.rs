//! The reference's game: explicit nodes in a plain `Vec`, copied once from a built `Game` (the shared GAME DEFINITION:
//! board, both ranges' hand lists and weights, the tree's menus as built (pots, stacks, caps, all-in rules), rake, and
//! the node locks), and nothing else. Everything below this file is the reference's own code.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::naive_showdown as eval;
use crate::solver::Game;
use crate::tree::Node;
use std::cell::RefCell;
use std::collections::HashMap;

pub enum RNode {
    /// A decision. `lock`: hands that must play a fixed row (a nodelock): `mask[h]`, and `row` action-major
    /// (`actions x hands` of the player), rows normalised.
    Act {
        player: usize,
        kids: Vec<usize>,
        lock: Option<(Vec<bool>, Vec<f64>)>,
    },
    /// A deal: every card that can come, with its subtree.
    Chance {
        cards: Vec<(u8, usize)>,
    },
    Fold {
        folder: usize,
        pot: f64,
        inv: [f64; 2],
    },
    Show {
        pot: f64,
        inv: [f64; 2],
    },
}

/// What a terminal is worth to a player beyond chips (ICM, bounties): `f(player, final stacks [OOP, IP])`, with each
/// player's stack behind at the root.
pub struct Utility {
    pub start: [f64; 2],
    pub value: Box<dyn Fn(usize, [f64; 2]) -> f64>,
}

/// The bunching weight of a board and a pair of hands (`fuzz::model`): every terminal's payoff is multiplied by it.
pub type DealWeight = Box<dyn Fn(&[u8], (u8, u8), (u8, u8)) -> f64>;

pub struct RefGame {
    pub utility: Option<Utility>,
    pub deal_weight: Option<DealWeight>,
    /// Per player, what the payoffs are counted from inside the sums; every value read has it added back. 0 but for a utility
    /// with bunching weights: those are each board's own and do not keep a deal's weight from street to street, so a constant in the
    /// payoffs moves the strategies, and the rule is to count from losing the starting pot (docs/reference/solver.md,
    /// results/2way_bunching_baseline_2026-12-24). Worked out from the utility here; the engine's number is never read.
    pub zero: [f64; 2],
    deal_cache: RefCell<HashMap<(u64, usize, usize), f64>>,
    pub board: Vec<u8>,
    pub hands: [Vec<(u8, u8)>; 2],
    pub weights: [Vec<f64>; 2],
    pub nodes: Vec<RNode>,
    /// The engine's path of every node (decisions: the key of its strategy in the engine); "" for the others.
    pub paths: Vec<String>,
    pub pot: f64,
    pub rake_fraction: f64,
    pub rake_cap: f64,
    pub rake_folds: bool,
    strength_cache: RefCell<HashMap<(u64, u8, u8), u32>>,
}

fn bit(c: u8) -> u64 {
    1u64 << c
}

impl RefGame {
    /// Copy the definition of a 2-player game (any build: isomorphic or full, any iteration count; the strategies
    /// are not read here, see `Profile::from_game`).
    pub fn from_game(g: &Game) -> Result<RefGame, Error> {
        if g.payoff.is_some() {
            return Err("give the reference its own utility (from_game_with)".into());
        }
        RefGame::from_game_with(g, None, None)
    }

    /// `from_game` with the reference's own terminal utility and bunching weights (the engine's are never read).
    pub fn from_game_with(
        g: &Game,
        utility: Option<Utility>,
        deal_weight: Option<DealWeight>,
    ) -> Result<RefGame, Error> {
        let hands = [g.t.hands[0].clone(), g.t.hands[1].clone()];
        let weights = [
            g.t.weights[0].iter().map(|&w| w as f64).collect(),
            g.t.weights[1].iter().map(|&w| w as f64).collect(),
        ];
        let locks: HashMap<String, (Vec<bool>, Vec<f32>)> = g
            .strategy_locks()
            .into_iter()
            .map(|(p, l)| (p, (l.mask, l.strategy)))
            .collect();
        let mut rg = RefGame {
            utility,
            deal_weight,
            zero: [0.0; 2],
            deal_cache: RefCell::new(HashMap::new()),
            board: g.cfg.board.clone(),
            hands,
            weights,
            nodes: vec![],
            paths: vec![],
            pot: g.cfg.pot,
            rake_fraction: g.rake_fraction,
            rake_cap: g.rake_cap,
            rake_folds: g.rake_folds,
            strength_cache: RefCell::new(HashMap::new()),
        };
        rg.import(g, "r:0", &locks)?;
        if rg.deal_weight.is_some() {
            rg.zero = [0, 1].map(|p| rg.losing(p));
        }
        Ok(rg)
    }

    fn import(
        &mut self,
        g: &Game,
        path: &str,
        locks: &HashMap<String, (Vec<bool>, Vec<f32>)>,
    ) -> Result<usize, Error> {
        let id = self.nodes.len();
        self.paths.push(path.to_string());
        // Placeholder, filled below (children are pushed after their parent: pre-order).
        self.nodes.push(RNode::Show {
            pot: 0.0,
            inv: [0.0; 2],
        });
        let v = g.walk_path(path)?;
        let node = match v.node {
            Node::Fold {
                folder,
                pot,
                invested,
            } => RNode::Fold {
                folder: *folder,
                pot: *pot,
                inv: *invested,
            },
            Node::Showdown { pot, invested, .. } => RNode::Show {
                pot: *pot,
                inv: *invested,
            },
            Node::Action(a) => {
                let player = a.player;
                let toks = g.children_at(path)?;
                let mut kids = vec![];
                for t in &toks {
                    kids.push(self.import(g, &format!("{path}:{t}"), locks)?);
                }
                let n = self.hands[player].len();
                let lock = locks.get(path).map(|(mask, strat)| {
                    let k = toks.len();
                    let mut row: Vec<f64> = strat.iter().map(|&x| x as f64).collect();
                    for h in 0..n {
                        let s: f64 = (0..k).map(|i| row[i * n + h]).sum();
                        for i in 0..k {
                            row[i * n + h] = if s > 0.0 {
                                row[i * n + h] / s
                            } else {
                                1.0 / k as f64
                            };
                        }
                    }
                    (mask.clone(), row)
                });
                RNode::Act { player, kids, lock }
            }
            Node::Chance(_) => {
                let toks = g.children_at(path)?;
                let mut cards = vec![];
                for t in &toks {
                    let c = crate::cards::parse_card(t).ok_or_else(|| err!("bad card {t}"))?;
                    cards.push((c as u8, self.import(g, &format!("{path}:{t}"), locks)?));
                }
                RNode::Chance { cards }
            }
        };
        self.nodes[id] = node;
        Ok(id)
    }

    /// Whether two hands (one of each player) share no card.
    pub fn compatible(&self, h0: usize, h1: usize) -> bool {
        let (a, b) = self.hands[0][h0];
        let (c, d) = self.hands[1][h1];
        a != c && a != d && b != c && b != d
    }

    /// Hand `(a, b)`'s score on a five-card board (the naive evaluator; memoised).
    pub fn strength(&self, board: &[u8], hand: (u8, u8)) -> u32 {
        assert_eq!(board.len(), 5, "a showdown has five board cards");
        let mask = board.iter().fold(0u64, |m, &c| m | bit(c));
        let key = (mask, hand.0, hand.1);
        if let Some(&s) = self.strength_cache.borrow().get(&key) {
            return s;
        }
        let mut seven = board.to_vec();
        seven.push(hand.0);
        seven.push(hand.1);
        let s = eval::seven(&seven);
        self.strength_cache.borrow_mut().insert(key, s);
        s
    }

    /// The rake taken from a pot: `min((2 * min(invested) + pot) * fraction, cap)`.
    pub fn rake(&self, pot: f64, inv: [f64; 2]) -> f64 {
        ((2.0 * inv[0].min(inv[1]) + pot) * self.rake_fraction).min(self.rake_cap)
    }

    /// Payoff of player `p` at a terminal for hands `h` (chips won or lost against the start of the hand: the
    /// winner takes the pot plus the loser's investment minus rake, the loser loses his investment, a tie splits).
    pub fn payoff(&self, node: &RNode, board: &[u8], p: usize, h: [usize; 2]) -> f64 {
        let chips = self.chips_won(node, board, p, h);
        let v = match &self.utility {
            None => chips,
            Some(u) => {
                let other = self.chips_won(node, board, 1 - p, h);
                let mut stacks = [0.0; 2];
                // `chips_won` counts a split pot's own investment as returned: a tie wins half the starting pot.
                stacks[p] = u.start[p] + chips;
                stacks[1 - p] = u.start[1 - p] + other;
                (u.value)(p, stacks)
            }
        };
        (v - self.zero[p]) * self.weight_of(board, h)
    }

    /// `p`'s utility for losing the showdown with the fewest chips put in (the starting pot's); 0 without a utility or a
    /// showdown.
    fn losing(&self, p: usize) -> f64 {
        let shows = self.nodes.iter().filter_map(|n| match n {
            RNode::Show { pot, inv } => Some((*pot, *inv)),
            _ => None,
        });
        let least = shows.min_by(|a, b| (a.1[0] + a.1[1]).total_cmp(&(b.1[0] + b.1[1])));
        let (Some(u), Some((pot, inv))) = (&self.utility, least) else {
            return 0.0;
        };
        let mut stacks = [u.start[0] - inv[0], u.start[1] - inv[1]];
        stacks[1 - p] += pot + inv[0] + inv[1] - self.rake(pot, inv);
        (u.value)(p, stacks)
    }

    /// The bunching weight of the pair on this board (1 without bunching).
    pub fn weight_of(&self, board: &[u8], h: [usize; 2]) -> f64 {
        let Some(f) = &self.deal_weight else {
            return 1.0;
        };
        let key = (board.iter().fold(0u64, |m, &c| m | bit(c)), h[0], h[1]);
        if let Some(&w) = self.deal_cache.borrow().get(&key) {
            return w;
        }
        let w = f(board, self.hands[0][h[0]], self.hands[1][h[1]]);
        self.deal_cache.borrow_mut().insert(key, w);
        w
    }

    fn chips_won(&self, node: &RNode, board: &[u8], p: usize, h: [usize; 2]) -> f64 {
        match *node {
            RNode::Fold { folder, pot, inv } => {
                if folder == p {
                    -inv[p]
                } else {
                    let paid = if self.rake_folds {
                        self.rake(pot, inv)
                    } else {
                        0.0
                    };
                    pot + inv[1 - p] - paid
                }
            }
            RNode::Show { pot, inv } => {
                // To the rounding of fractional chips (9.29 - 4.29 + 4.29).
                assert!((inv[0] - inv[1]).abs() < 1e-9, "a showdown has equal investments");
                let pot_after = pot - self.rake(pot, inv);
                let s0 = self.strength(board, self.hands[0][h[0]]);
                let s1 = self.strength(board, self.hands[1][h[1]]);
                let mine = if p == 0 { (s0, s1) } else { (s1, s0) };
                if mine.0 > mine.1 {
                    pot_after + inv[p]
                } else if mine.0 < mine.1 {
                    -inv[p]
                } else {
                    pot_after / 2.0
                }
            }
            _ => unreachable!("not a terminal"),
        }
    }

    /// Cards still in the deck for a fixed pair of hands at a deal on `board_len` cards: each of them comes with
    /// probability 1 / this.
    pub fn deck_after(&self, board_len: usize) -> f64 {
        (52 - board_len - 4) as f64
    }

    /// Sum over compatible hand pairs of the product of the weights: what every value is divided by.
    pub fn pair_weight(&self) -> f64 {
        let mut z = 0.0;
        for i in 0..self.hands[0].len() {
            for j in 0..self.hands[1].len() {
                if self.compatible(i, j) {
                    z += self.weights[0][i]
                        * self.weights[1][j]
                        * self.weight_of(&self.board, [i, j]);
                }
            }
        }
        z
    }

    pub fn card_in(&self, p: usize, h: usize, c: u8) -> bool {
        let (a, b) = self.hands[p][h];
        a == c || b == c
    }
}
