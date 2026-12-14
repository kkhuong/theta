//! Heads-up postflop game tree: configuration, building, node paths.
//!
//! Money model: `pot` is the pot at the root (dead money for this tree). `invested[p]` is what
//! player `p` has put in since the root. Player 0 = OOP acts first on every street.
//! A player's payoff at a leaf is what they take from the pot minus what they put in since the
//! root, so the two payoffs always sum to `pot`.

use std::collections::HashMap;
use std::sync::Arc;

use crate::cards::{board_str, card_str, mask_of, Card};
use crate::eval::eval;

pub const OOP: usize = 0;
pub const IP: usize = 1;

/// Bet menu for one player on one street. Sizes are % of the pot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreetSizes {
    /// Bets when nobody has bet yet on this street.
    pub bet: Vec<f64>,
    /// Raises: % of the pot after calling.
    pub raise: Vec<f64>,
    /// OOP only: a lead into the previous street's aggressor. None = same as `bet`.
    pub donk: Option<Vec<f64>>,
    /// Always offer an all-in.
    pub allin: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeConfig {
    pub board: Vec<Card>,
    pub pot: f64,
    pub eff_stack: f64,
    /// [player][street] with street 0 = flop, 1 = turn, 2 = river.
    pub sizes: [[StreetSizes; 3]; 2],
    /// Bets and raises per street (the first bet counts as one).
    pub cap: u32,
    /// A bet leaving less than this fraction of the pot behind becomes an all-in.
    pub allin_threshold: f64,
}

impl Default for TreeConfig {
    fn default() -> Self {
        TreeConfig {
            board: vec![],
            pot: 0.0,
            eff_stack: 0.0,
            sizes: Default::default(),
            cap: 4,
            allin_threshold: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Fold,
    Check,
    Call,
    /// Bet or raise; the value is the actor's total for this street after the action.
    Bet(f64),
}

impl Action {
    pub fn token(&self) -> String {
        match self {
            Action::Fold => "f".into(),
            Action::Check | Action::Call => "c".into(),
            Action::Bet(x) => format!("b{}", fmt_chips(*x)),
        }
    }
    pub fn label(&self) -> String {
        match self {
            Action::Fold => "FOLD".into(),
            Action::Check => "CHECK".into(),
            Action::Call => "CALL".into(),
            Action::Bet(x) => format!("BET {}", fmt_chips(*x)),
        }
    }
}

pub fn fmt_chips(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{}", x.round() as i64)
    } else {
        format!("{:.2}", x)
    }
}

/// Per-river-board showdown data: hand strengths and the order to sweep them in.
pub struct Showdown {
    pub strength: [Vec<u32>; 2],
    /// Hand indices that don't touch the board, weakest first.
    pub order: [Vec<u32>; 2],
}

pub struct ActionNode {
    pub player: usize,
    pub actions: Vec<Action>,
    pub children: Vec<Node>,
    /// `actions.len() * hands[player]`, action-major.
    pub regrets: Vec<f32>,
    pub strat_sum: Vec<f32>,
    pub pot: f64,
    pub invested: [f64; 2],
    pub board: Vec<Card>,
    /// Whole-node lock (`lock_node` / `lock_line` / `lock_up_to`). DCFR leaves
    /// `regrets` and `strat_sum` as they were and keeps playing the regret-match.
    /// Flag bit 0. It wins over `combo_lock` in `show_locked_combos`.
    pub locked: bool,
    /// Combo mask (`combo_lock_node`) when flag bit 7 is set and bit 0 is
    /// clear. `None` is bit 7 clear. 1326 low bytes. DCFR does not read it.
    /// A v4 walk skips a hand whose byte is nonzero and still plays it.
    pub combo_lock: Option<Vec<u8>>,
    /// Per-action incentive floats (`set_incentives_node` / `set_incentives_line`).
    /// `None` is the clear bit: `show_incentives` says they are not used.
    pub incentives: Option<Vec<f32>>,
    /// `mark_node` sets node-flag bit `0x20000`. Nothing in DCFR reads it.
    pub marked: bool,
    /// `kill_branch` sets flag bit `0x10000` (`DEAD_BRANCH`). DCFR does not read it.
    pub dead_branch: bool,
    /// Packed `v4_small` row for two through sixteen actions. `None` until the
    /// first visit. DCFR does not read it. Seventeen or more actions stay `None`.
    pub(crate) v4: Option<V4Small>,
    /// f32 planes for `iterate_v4_large`. `None` until that walk visits a
    /// node with two through sixteen actions. DCFR does not read it.
    pub(crate) v4_large: Option<V4Large>,
}

/// Packed row used by `iterate_v4_small` for two through sixteen actions.
///
/// `front_*` is the strategy the next iteration plays. `anchor_*` is the
/// second copy. For two actions each hand is one u16 and a byte, and an
/// even row is u16 `65535` with byte `0`. For three through sixteen actions
/// each hand stores `n_act - 1` u16s (action-major) and a byte: the byte
/// names the large action and the words are the other probabilities, in
/// action order. An even row stores the pack of `1/n_act` with byte `0`.
/// `bf` is one halfword per action per hand, action-major, and starts at 0.
/// `g` starts at 0.
#[derive(Clone, Debug)]
pub(crate) struct V4Small {
    pub front_word: Vec<u16>,
    pub front_byte: Vec<u8>,
    pub anchor_word: Vec<u16>,
    pub anchor_byte: Vec<u8>,
    pub bf: Vec<u16>,
    pub g: f32,
}

/// Row for `iterate_v4_large`. Two through sixteen use the callees.
/// Seventeen or more use the same plane layout in the inline body.
///
/// `(3A - 2)` planes of `n` floats: front actions `0..A-2`, running `x` for
/// every action, then anchor actions `0..A-2`. The last action is
/// `max(1 - sum, 0)` and is not stored. A fresh row is front = anchor =
/// `1/A` and `x` = 0, the fill of `0x1401977f0`.
#[derive(Clone, Debug)]
pub(crate) struct V4Large {
    pub planes: Vec<f32>,
}

pub struct ChanceNode {
    pub cards: Vec<Card>,
    pub children: Vec<Node>,
    /// 1 / number of cards that can come for a fixed pair of hands.
    pub weight: f64,
    pub board: Vec<Card>,
    /// `mark_node` sets node-flag bit `0x20000` on whatever node the path finds.
    pub marked: bool,
    /// `kill_branch` sets flag bit `0x10000` (`DEAD_BRANCH`). DCFR does not read it.
    pub dead_branch: bool,
}

pub enum Node {
    Action(ActionNode),
    Chance(ChanceNode),
    Fold {
        folder: usize,
        pot: f64,
        invested: [f64; 2],
        marked: bool,
        dead_branch: bool,
    },
    Showdown {
        pot: f64,
        invested: [f64; 2],
        table: Arc<Showdown>,
        marked: bool,
        dead_branch: bool,
    },
}

impl Node {
    /// Pio's qword at `node+0`. Bit 31 is the packed `v4` row and bit 30 is
    /// `v4_large`. Both stay null until a visit stores them. Any other flag
    /// uses the float block allocated with the node.
    pub fn payload_qword_is_null(&self, flags: u64) -> bool {
        let Node::Action(a) = self else {
            return true;
        };
        if flags & 0x8000_0000 != 0 {
            a.v4.is_none()
        } else if flags & 0x4000_0000 != 0 {
            a.v4_large.is_none()
        } else {
            false
        }
    }

    pub fn count(&self) -> (usize, usize) {
        // (nodes, strategy entries)
        match self {
            Node::Action(a) => a.children.iter().fold((1, a.regrets.len()), |(n, e), c| {
                let (cn, ce) = c.count();
                (n + cn, e + ce)
            }),
            Node::Chance(ch) => ch.children.iter().fold((1, 0), |(n, e), c| {
                let (cn, ce) = c.count();
                (n + cn, e + ce)
            }),
            _ => (1, 0),
        }
    }
}

#[derive(Clone)]
struct State {
    board: Vec<Card>,
    invested: [f64; 2],
    street_bet: [f64; 2],
    to_act: usize,
    bets_this_street: u32,
    /// Who made the last bet or raise on the previous street (for donk bets).
    last_aggressor_prev: Option<usize>,
    last_aggressor: Option<usize>,
    acted: [bool; 2],
}

pub struct Builder<'a> {
    pub cfg: &'a TreeConfig,
    pub hands: &'a [Vec<(Card, Card)>; 2],
    showdowns: HashMap<u64, Arc<Showdown>>,
}

impl<'a> Builder<'a> {
    pub fn new(cfg: &'a TreeConfig, hands: &'a [Vec<(Card, Card)>; 2]) -> Self {
        Builder {
            cfg,
            hands,
            showdowns: HashMap::new(),
        }
    }

    pub fn build(&mut self) -> Node {
        let s = State {
            board: self.cfg.board.clone(),
            invested: [0.0; 2],
            street_bet: [0.0; 2],
            to_act: OOP,
            bets_this_street: 0,
            last_aggressor_prev: None,
            last_aggressor: None,
            acted: [false; 2],
        };
        self.action(s)
    }

    fn street(board: &[Card]) -> usize {
        board.len() - 3
    }

    fn remaining(&self, s: &State, p: usize) -> f64 {
        self.cfg.eff_stack - s.invested[p]
    }

    fn pot_now(&self, s: &State) -> f64 {
        self.cfg.pot + s.invested[0] + s.invested[1]
    }

    /// Turn a wanted street total into a legal one: whole chips, all-in when (nearly) the stack.
    fn clamp_total(&self, s: &State, p: usize, total: f64, after_pot: f64) -> f64 {
        let max_total = s.street_bet[p] + self.remaining(s, p);
        let mut t = total.round().max(s.street_bet[p] + 1.0);
        let behind = max_total - t;
        if t >= max_total || behind < self.cfg.allin_threshold * (after_pot + (t - s.street_bet[p]))
        {
            t = max_total;
        }
        t
    }

    fn action(&mut self, s: State) -> Node {
        let p = s.to_act;
        let o = 1 - p;
        let street = Self::street(&s.board);
        let menu = &self.cfg.sizes[p][street];
        let facing = s.street_bet[o] - s.street_bet[p];
        let pot_now = self.pot_now(&s);
        let max_total = s.street_bet[p] + self.remaining(&s, p);
        let mut actions = Vec::new();
        if facing <= 0.0 {
            actions.push(Action::Check);
            if self.remaining(&s, p) > 0.0 && s.bets_this_street < self.cfg.cap {
                let donk = p == OOP && s.last_aggressor_prev == Some(IP) && s.bets_this_street == 0;
                let sizes = if donk {
                    menu.donk.as_ref().unwrap_or(&menu.bet)
                } else {
                    &menu.bet
                };
                for &pct in sizes {
                    actions.push(Action::Bet(self.clamp_total(
                        &s,
                        p,
                        s.street_bet[p] + pct / 100.0 * pot_now,
                        pot_now,
                    )));
                }
                if menu.allin {
                    actions.push(Action::Bet(max_total));
                }
            }
        } else {
            actions.push(Action::Fold);
            actions.push(Action::Call);
            let can_raise = self.remaining(&s, p) > facing
                && self.remaining(&s, o) > 0.0
                && s.bets_this_street < self.cfg.cap;
            if can_raise {
                let after_call = pot_now + facing;
                for &pct in &menu.raise {
                    let want = s.street_bet[o] + pct / 100.0 * after_call;
                    let t = self.clamp_total(&s, p, want, pot_now);
                    if t > s.street_bet[o] {
                        actions.push(Action::Bet(t));
                    }
                }
                if menu.allin {
                    actions.push(Action::Bet(max_total));
                }
            }
        }
        // Drop duplicate sizes; a raise can't exceed what the opponent can call: cap at all-in.
        let mut seen: Vec<Action> = Vec::new();
        for a in actions {
            if !seen
                .iter()
                .any(|b| matches!((a, b), (Action::Bet(x), Action::Bet(y)) if (x - y).abs() < 1e-9))
            {
                seen.push(a);
            }
        }
        let actions = seen;
        let children = actions.iter().map(|&a| self.after(&s, a)).collect();
        let n = actions.len() * self.hands[p].len();
        Node::Action(ActionNode {
            player: p,
            actions,
            children,
            regrets: vec![0.0; n],
            strat_sum: vec![0.0; n],
            pot: self.cfg.pot,
            invested: s.invested,
            board: s.board.clone(),
            locked: false,
            combo_lock: None,
            incentives: None,
            marked: false,
            dead_branch: false,
            v4: None,
            v4_large: None,
        })
    }

    fn after(&mut self, s: &State, a: Action) -> Node {
        let p = s.to_act;
        let o = 1 - p;
        let mut n = s.clone();
        n.acted[p] = true;
        match a {
            Action::Fold => Node::Fold {
                folder: p,
                pot: self.cfg.pot,
                invested: s.invested,
                marked: false,
                dead_branch: false,
            },
            Action::Check => {
                if n.acted[o] {
                    self.street_end(n)
                } else {
                    n.to_act = o;
                    self.action(n)
                }
            }
            Action::Call => {
                let facing = (s.street_bet[o] - s.street_bet[p]).min(self.remaining(s, p));
                n.invested[p] += facing;
                n.street_bet[p] += facing;
                self.street_end(n)
            }
            Action::Bet(total) => {
                let add = total - s.street_bet[p];
                n.invested[p] += add;
                n.street_bet[p] = total;
                n.bets_this_street += 1;
                n.last_aggressor = Some(p);
                n.to_act = o;
                self.action(n)
            }
        }
    }

    fn street_end(&mut self, s: State) -> Node {
        if s.board.len() == 5 {
            let table = self.showdown(&s.board);
            return Node::Showdown {
                pot: self.cfg.pot,
                invested: s.invested,
                table,
                marked: false,
                dead_branch: false,
            };
        }
        let allin = self.remaining(&s, 0) <= 0.0 || self.remaining(&s, 1) <= 0.0;
        let used = mask_of(&s.board);
        let cards: Vec<Card> = (0..52u8).filter(|c| used & (1u64 << c) == 0).collect();
        let weight = 1.0 / (52 - s.board.len() - 4) as f64;
        let mut children = Vec::with_capacity(cards.len());
        for &c in &cards {
            let mut n = s.clone();
            n.board.push(c);
            n.street_bet = [0.0; 2];
            n.bets_this_street = 0;
            n.last_aggressor_prev = s.last_aggressor;
            n.last_aggressor = None;
            n.acted = [false; 2];
            n.to_act = OOP;
            children.push(if allin {
                self.street_end(n)
            } else {
                self.action(n)
            });
        }
        Node::Chance(ChanceNode {
            cards,
            children,
            weight,
            board: s.board.clone(),
            marked: false,
            dead_branch: false,
        })
    }

    fn showdown(&mut self, board: &[Card]) -> Arc<Showdown> {
        let key = mask_of(board);
        if let Some(t) = self.showdowns.get(&key) {
            return t.clone();
        }
        let mut strength: [Vec<u32>; 2] = [vec![], vec![]];
        let mut order: [Vec<u32>; 2] = [vec![], vec![]];
        let mut seven = [0u8; 7];
        seven[..5].copy_from_slice(board);
        for p in 0..2 {
            for (i, &(a, b)) in self.hands[p].iter().enumerate() {
                if key & (1u64 << a | 1u64 << b) != 0 {
                    strength[p].push(0);
                    continue;
                }
                seven[5] = a;
                seven[6] = b;
                strength[p].push(eval(&seven));
                order[p].push(i as u32);
            }
            let st = &strength[p];
            order[p].sort_by_key(|&i| st[i as usize]);
        }
        let t = Arc::new(Showdown { strength, order });
        self.showdowns.insert(key, t.clone());
        t
    }
}

/// Follow a node path such as `r:0:c:b50:2c:c`. Tokens after `r:0` are `f`, `c`,
/// `bN`, and dealt cards. `bN` is the larger of the two chip shorts on the child.
pub fn find<'n>(root: &'n Node, path: &str) -> Result<&'n Node, String> {
    let toks = path_tokens(path)?;
    let mut n = root;
    for t in toks {
        n = step(n, &t).ok_or_else(|| format!("no child '{t}' in path '{path}'"))?;
    }
    Ok(n)
}

pub fn find_mut<'n>(root: &'n mut Node, path: &str) -> Result<&'n mut Node, String> {
    let toks = path_tokens(path)?;
    let mut n = root;
    for t in toks {
        let idx = child_index(n, &t).ok_or_else(|| format!("no child '{t}' in path '{path}'"))?;
        n = match n {
            Node::Action(a) => &mut a.children[idx],
            Node::Chance(c) => &mut c.children[idx],
            _ => unreachable!(),
        };
    }
    Ok(n)
}

fn path_tokens(path: &str) -> Result<Vec<String>, String> {
    let mut it = path.split(':');
    if it.next() != Some("r") || it.next() != Some("0") {
        return Err(format!("node path must start with r:0 ('{path}')"));
    }
    Ok(it.filter(|s| !s.is_empty()).map(String::from).collect())
}

fn child_index(n: &Node, t: &str) -> Option<usize> {
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .position(|c| child_id(a.invested, c) == t),
        Node::Chance(c) => c
            .cards
            .iter()
            .position(|&x| card_str(x).eq_ignore_ascii_case(t)),
        _ => None,
    }
}

fn step<'n>(n: &'n Node, t: &str) -> Option<&'n Node> {
    let i = child_index(n, t)?;
    match n {
        Node::Action(a) => Some(&a.children[i]),
        Node::Chance(c) => Some(&c.children[i]),
        _ => None,
    }
}

/// Child tokens of a node (for `show_children`).
pub fn child_tokens(n: &Node) -> Vec<String> {
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .map(|c| child_id(a.invested, c))
            .collect(),
        Node::Chance(c) => c.cards.iter().map(|&x| card_str(x)).collect(),
        _ => vec![],
    }
}

fn chip_short(x: f64) -> u32 {
    x.round().clamp(0.0, 65535.0) as u32
}

/// `show_effective_stack` when the dword at `*(node+8)+8` is 0.
///
/// A decision is the max over every child. A chance follows child 0.
/// A fold or showdown is the unsigned max of its two chip shorts.
/// An empty decision is 0.
pub fn effective_stack_word(n: &Node) -> u32 {
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .map(effective_stack_word)
            .max()
            .unwrap_or(0),
        Node::Chance(c) => c.children.first().map(effective_stack_word).unwrap_or(0),
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => {
            chip_short(invested[0]).max(chip_short(invested[1]))
        }
    }
}

fn child_chips(n: &Node) -> [u32; 2] {
    match n {
        Node::Action(a) => [chip_short(a.invested[0]), chip_short(a.invested[1])],
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => {
            [chip_short(invested[0]), chip_short(invested[1])]
        }
        Node::Chance(c) => c.children.first().map(child_chips).unwrap_or([0, 0]),
    }
}

/// `0x14002bc30` names a child `b%d` of the larger short when the shorts change
/// the lead, `c` when the two shorts are equal, and `f` on an unequal fold.
/// The shorts are the chips invested since the root.
pub fn child_id(parent_invested: [f64; 2], child: &Node) -> String {
    let parent = [chip_short(parent_invested[0]), chip_short(parent_invested[1])];
    let chips = child_chips(child);
    let bet = if parent[0] <= parent[1] {
        if chips[1] < chips[0] {
            true
        } else if parent[0] != parent[1] {
            false
        } else {
            chips[1] > chips[0]
        }
    } else {
        chips[1] > chips[0]
    };
    let fold = matches!(child, Node::Fold { .. });
    if bet && !fold {
        format!("b{}", chips[0].max(chips[1]))
    } else if chips[0] == chips[1] {
        "c".into()
    } else if fold {
        "f".into()
    } else {
        String::new()
    }
}

pub fn describe(n: &Node) -> String {
    match n {
        Node::Action(a) => format!(
            "{} {} pot {} invested {} {}",
            if a.player == OOP { "OOP_DEC" } else { "IP_DEC" },
            board_str(&a.board),
            fmt_chips(a.pot),
            fmt_chips(a.invested[0]),
            fmt_chips(a.invested[1])
        ),
        Node::Chance(c) => format!("CHANCE {} {} cards", board_str(&c.board), c.cards.len()),
        Node::Fold { folder, .. } => format!(
            "END_NODE {} folds",
            if *folder == OOP { "OOP" } else { "IP" }
        ),
        Node::Showdown { .. } => "END_NODE showdown".into(),
    }
}
