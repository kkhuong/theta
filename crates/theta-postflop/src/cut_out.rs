//! The part of a hand from one decision on, cut out of the solved hand as a game of its own ([`Game::cut_out`]), solved, and put back
//! ([`Game::put_back`]) or only read. docs/design/solve_on_from_here_2027-01-01.md.
//!
//! The cut-out has the hand's own menus, payouts, rake, folded players' cards and nodelocks, and an end of the hand in it is the same end of
//! the whole hand (chips put in count from the hand's beginning). Its ranges are those that come to the decision by the hand's strategies. It is
//! always held in f32 with averages, whatever the hand is held in.
//!
//! **Ranges that are taken as they come are no safe ground:** a strategy that is right against them may lose to a player who comes here
//! with other hands. [`Entrance::Guarded`] solves for one player at a time while the other may also come with any hand he was dealt, unless
//! that hand was worth more to him in the hand as it stood (the resolving gadget: Burch, Johanson & Bowling, "Solving Imperfect Information
//! Games Using Decomposition", AAAI 2014; Moravčík et al., "Refining Subgames in Large Imperfect Information Games", AAAI 2016; Brown &
//! Sandholm, "Safe and Nested Subgame Solving for Imperfect-Information Games", NeurIPS 2017; with the ranges that do come as the prior, after
//! Kubíček, Lisý & Sandholm, arXiv 2601.17131, 2026).

use std::sync::atomic::AtomicU64;

use super::problem::{attach_below, same_tree, LeftOut};
use super::{fast, Frame, Game, PathNode};
use crate::cards::{parse_card, Card};
use crate::kernel::{CfrVariant, Step};
use crate::run::{self, Grid, Limits, Solve};
use crate::settle::{Settle, SettleConfig};
use crate::tree::{path_tokens, ActionNode, Inside, NoNode, Node, Packed, TreeConfig};
use theta_runtime::err;
use theta_runtime::error::Error;

/// Who may come to the decision a cut-out begins at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entrance {
    /// Both players with the ranges of the solved hand.
    AsTheyCome,
    /// The strategy of `player` is solved; the other may come with any hand, or keep what the hand was worth to him. Where the other has not acted yet he
    /// cannot choose what he comes with, and comes as he comes.
    Guarded { player: usize },
}

/// How much of a hand the other player may bring to a guarded decision beside what comes there, as a share of the largest weight of his range
/// there (measured: docs/design/solve_on_from_here_2027-01-01.md).
pub const GUARD_WEIGHT: f32 = 1.0;

/// A cut-out's averages weigh iteration `t` by `t^4`, as a solve that starts on the turn (`CfrVariant::automatic`).
const VARIANT: CfrVariant = CfrVariant::DcfrG4;

/// The other player's choice at a guarded entrance, hand by hand: come, or stay with what the hand was worth.
struct Guard {
    player: usize,
    /// What each hand was worth (the walks' values: summed over the hands it meets).
    stays: Vec<f32>,
    /// The most of each hand that may come beside his range.
    most: Vec<f32>,
    /// Regrets of coming and of staying.
    regrets: [Vec<f32>; 2],
    /// Sum of the weights of coming over the iterations, and how much that sum counts.
    came: Vec<f32>,
    counted: f32,
}

impl Guard {
    /// The share of the choice that comes, now.
    fn comes(&self, hand: usize) -> f32 {
        let [come, stay] = [0, 1].map(|choice| self.regrets[choice][hand].max(0.0));
        if come + stay > 0.0 { come / (come + stay) } else { 0.5 }
    }

    fn came_on_average(&self, hand: usize) -> f32 {
        if self.counted > 0.0 { self.came[hand] / self.counted } else { self.comes(hand) }
    }

    /// His range at the entrance when each hand comes with `share`.
    fn range(&self, comes_anyway: &[f32], share: impl Fn(&Self, usize) -> f32) -> Vec<f32> {
        comes_anyway.iter().enumerate().map(|(hand, &anyway)| anyway + self.most[hand] * share(self, hand)).collect()
    }

    /// His choice learns from `values`, what each hand is worth when it comes.
    fn learn(&mut self, values: &[f32], step: &Step) {
        self.counted = self.counted * step.strat + 1.0;
        for (hand, &comes) in values.iter().enumerate() {
            let share = self.comes(hand);
            self.came[hand] = self.came[hand] * step.strat + share;
            let mean = share * comes + (1.0 - share) * self.stays[hand];
            for (regrets, value) in self.regrets.iter_mut().zip([comes, self.stays[hand]]) {
                let regret = regrets[hand];
                regrets[hand] = regret * if regret > 0.0 { step.pos } else { step.neg } + (value - mean);
            }
        }
    }
}

/// A hand from one decision on ([`Game::cut_out`]).
pub struct CutOut {
    /// The game: its root is the decision, its weights are the ranges there (the largest weight of each 1).
    pub game: Game,
    /// Per player 1 for a hand that can be held here, else 0: what a player learns with, so that hands his range never brings have an
    /// answer too.
    held: [Vec<f32>; 2],
    /// The largest weight of each range in the hand.
    largest: [f32; 2],
    guard: Option<Guard>,
    /// Whose strategy [`Game::put_back`] takes; None: both players'.
    solved_for: Option<usize>,
}

/// How exact a solved hand is from one decision on ([`Game::gains_at`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GainsAt {
    /// What each player could still win from here on by his best response to the other's strategy, per deal that comes here, in the
    /// payoffs' units. Rounding can put it just below 0. None: no two hands of the ranges come here together, so there is nothing to win.
    pub gain: Option<[f64; 2]>,
    /// The share of each player's hands that come here: those that can be held on this board, by their starting weights.
    pub comes: [f64; 2],
    /// Chips in the pot, bets of this street too.
    pub pot: f64,
}

impl GainsAt {
    /// How often the betting comes here, the cards given: both players' shares multiplied.
    pub fn reached(&self) -> f64 {
        if self.gain.is_some() { self.comes[0] * self.comes[1] } else { 0.0 }
    }
}

/// The numbers of a part of a hand ([`Game::numbers_from`]): per decision its regrets, its strategy sums and, in a smaller storage, its own rows.
pub struct Numbers {
    rows: Vec<(Vec<f32>, Vec<f32>, Option<Packed>)>,
}

fn decision<'a>(at: &PathNode<'a>, path: &str) -> Result<&'a ActionNode, Error> {
    match at.node {
        Node::Action(action) => Ok(action),
        _ => Err(NoNode::NotADecision { path: path.into() }.into()),
    }
}

/// 1 for each hand of `weights` that is in the range and holds no card of `board`, else 0.
fn held_on(hands: &[(Card, Card)], weights: &[f32], board: &[Card]) -> Vec<f32> {
    hands.iter().zip(weights).map(|(&(one, two), &weight)| f32::from(u8::from(weight > 0.0 && !board.contains(&one) && !board.contains(&two)))).collect()
}

/// Whether anything is attached to a decision from `n` on; an error where it is a lock only the rows know (a PioSolver command's).
fn attached(node: &Node) -> Result<bool, Error> {
    let any = |list: &[Node]| list.iter().try_fold(false, |any, child| Ok::<_, Error>(attached(child)? | any));
    match node {
        Node::Action(action) if action.locked || action.frozen().is_some() => Err("a decision from here on is locked by a PioSolver command".into()),
        Node::Action(action) => Ok(any(&action.children)? | action.extra.is_some()),
        // (Shared river subtrees hold no attachments.)
        Node::Chance(chance) => any(chance.built_children()),
        _ => Ok(false),
    }
}

impl Game {
    /// How exact this hand is from the decision at `path` on: both players' best responses there against the strategies of the whole hand,
    /// the ranges those bring. Any storage, payouts, folded players' cards, nodelocks (a locked hand has no better play).
    pub fn gains_at(&self, path: &str) -> Result<GainsAt, Error> {
        let here = self.walk_path(path)?;
        let action = decision(&here, path)?;
        let pot = action.pot + action.invested[0] + action.invested[1];
        let comes = self.comes(&here);
        let mut gains = [0.0; 2];
        for (player, gain) in gains.iter_mut().enumerate() {
            let ((best, weights), (now, _)) = (self.node_hand_values(path, player, true)?, self.node_hand_values(path, player, false)?);
            let met = || weights.iter().enumerate().filter(|(_, &weight)| weight > 0.0);
            let deals: f64 = met().map(|(_, &weight)| weight).sum();
            if deals <= 0.0 {
                return Ok(GainsAt { gain: None, comes, pot });
            }
            *gain = met().map(|(hand, &weight)| weight * (best[hand] - now[hand])).sum::<f64>() / deals;
        }
        Ok(GainsAt { gain: Some(gains), comes, pot })
    }

    /// How often the betting comes to the decision at `path`, as [`GainsAt::reached`], and the chips in the pot there, without what can be won there: on a flop that takes seconds, this
    /// does not. (Ranges of which no two hands fit together are not told apart here.)
    pub fn reached_at(&self, path: &str) -> Result<(f64, f64), Error> {
        let here = self.walk_path(path)?;
        let action = decision(&here, path)?;
        let [oop, ip] = self.comes(&here);
        Ok((oop * ip, action.pot + action.invested[0] + action.invested[1]))
    }

    /// [`GainsAt::comes`].
    fn comes(&self, here: &PathNode) -> [f64; 2] {
        [0, 1].map(|player| {
            let held = held_on(&self.t.hands[player], &self.t.weights[player], &here.board);
            let sum = |of: &[f32]| of.iter().zip(&held).map(|(&weight, &holds)| (weight * holds) as f64).sum::<f64>();
            sum(&here.reach[player]) / sum(&self.t.weights[player])
        })
    }

    /// The way in for who cuts a part out or writes into it: the path in this tree of what `path` names ([`Self::own_path`]), that decision and all below it made
    /// nodes of their own, where the storage shares them (`crate::rivers`).
    pub fn open_from(&mut self, path: &str) -> Result<String, Error> {
        if self.t.fast_iso {
            self.sync_isomorphic();
        }
        let own = self.own_path(path)?;
        self.unshare_from(&own)?;
        Ok(own)
    }

    /// The path in this tree of what `path` names: below a card the tree left out, its twin's. What is solved there is solved for both.
    pub fn own_path(&self, path: &str) -> Result<String, Error> {
        let (mut asked, mut own) = (String::from("r:0"), String::from("r:0"));
        for tok in path_tokens(path)? {
            let here = self.walk_path(&asked)?;
            asked = format!("{asked}:{tok}");
            let name = match here.node {
                Node::Chance(chance) => {
                    let card = parse_card(&tok).map(|card| here.map[card as usize]).ok_or_else(|| crate::tree::missing(here.node, &tok, path))?;
                    let stands_for_it = chance.mirrors.iter().find(|mirror| mirror.card == card).map_or(card, |mirror| chance.cards[mirror.rep]);
                    crate::cards::card_str(stands_for_it)
                }
                _ => tok,
            };
            own = format!("{own}:{name}");
        }
        Ok(own)
    }

    /// Who has acted on the way to `path`: only they can come with other hands than they do.
    fn who_acted(&self, path: &str) -> Result<[bool; 2], Error> {
        let (mut at, mut acted) = (String::from("r:0"), [false; 2]);
        for tok in path_tokens(path)? {
            if let Node::Action(action) = self.walk_path(&at)?.node {
                acted[action.player] = true;
            }
            at = format!("{at}:{tok}");
        }
        Ok(acted)
    }

    /// The parts to solve at `path` and put back one after the other, so that no player can win more against the hand by coming there with other hands:
    /// one for each player, or one for both where nobody has acted yet.
    pub fn safe_parts(&self, path: &str) -> Result<Vec<Entrance>, Error> {
        Ok(match self.who_acted(path)? {
            [false, false] => vec![Entrance::AsTheyCome],
            _ => vec![Entrance::Guarded { player: 0 }, Entrance::Guarded { player: 1 }],
        })
    }

    /// The hand from the decision at `path` on as a game of its own, not solved yet. `more_sizes`: bets (raises, where there is a bet) offered at
    /// this decision beside its menu, in % of the pot; then the caller sets the payouts again, as the new ends of the hand have none
    /// (`set_terminal_values`). This game stays as it is.
    pub fn cut_out(&self, path: &str, more_sizes: &[f64], entrance: Entrance) -> Result<CutOut, Error> {
        if self.trust.is_some() {
            return Err("the hand is solved with a trusted read: a part of it cannot be solved on its own".into());
        }
        let entry = self.walk_path(path)?;
        let from = decision(&entry, path)?;
        let attachments = attached(entry.node)?;
        if !more_sizes.is_empty() && from.extra.is_some() {
            return Err("this decision is nodelocked or has a bonus on an action, and other sizes have no place in that: take the nodelock or the bonus off first".into());
        }
        let held = [0, 1].map(|player| held_on(&self.t.hands[player], &self.t.weights[player], &entry.board));
        let [(oop, most_oop), (ip, most_ip)] = [0, 1].map(|player| {
            let here: Vec<f32> = entry.reach[player].iter().zip(&held[player]).map(|(reach, holds)| reach * holds).collect();
            let largest = here.iter().copied().fold(0.0, f32::max);
            (here.iter().map(|reach| reach / largest).collect(), largest)
        });
        let largest = [most_oop, most_ip];
        if largest.iter().any(|&most| most <= 0.0) {
            return Err(err!("no hand of the range comes to {path}"));
        }
        let cfg = self.config_from(&entry, path, more_sizes)?;
        // Attachments can tell suit twins apart, and folded players' cards rivers that are alike without them.
        let (reduced, dead) = (!attachments, self.t.bunching.is_none());
        let mut game = Game::of_hands(cfg, self.t.hands.clone(), [oop, ip], false, reduced, Some(reduced && dead && crate::dead_rivers::on_cpu()))?;
        (game.rake_fraction, game.rake_cap, game.rake_folds) = (self.rake_fraction, self.rake_cap, self.rake_folds);
        game.payoff = self.payoff.clone();
        game.t.bunching = self.t.bunching.clone();
        game.verify_twins()?;
        game.kernel.opts.variant = VARIANT;
        game.averaging = VARIANT.averaging().expect("averages that weigh by a power of t");
        let frame = entry.perm.clone().map(|perm| Frame { cards: entry.map, perm });
        attach_below(&mut game.root, entry.node, &self.t, frame.as_ref())?;
        let solved_for = match entrance {
            Entrance::AsTheyCome => None,
            Entrance::Guarded { player } => Some(player),
        };
        let acted = self.who_acted(path)?;
        let guard = solved_for.filter(|player| acted[1 - player]).map(|player| self.guard_at(&entry, player, &held[1 - player], largest[player]));
        Ok(CutOut { game, held, largest, guard, solved_for })
    }

    /// What the other player may choose at `v` while the play of `player` is solved: `held`, the other's hands that can be held there; `largest`, the largest
    /// weight of `player`'s range there, which is 1 in the cut-out.
    fn guard_at(&self, entry: &PathNode<'_>, player: usize, held: &[f32], largest: f32) -> Guard {
        let other = 1 - player;
        // What he could win at best with each hand in the hand as it stands, against the same range as the cut-out's.
        let best = self.node_raw_values(entry, other, true, false);
        let hands = best.len();
        let dealt = &self.t.weights[other];
        let most_dealt = dealt.iter().copied().fold(0.0, f32::max);
        Guard {
            player,
            stays: best.iter().map(|value| value / largest).collect(),
            most: held.iter().zip(dealt).map(|(holds, weight)| holds * weight / most_dealt * GUARD_WEIGHT).collect(),
            regrets: [vec![0.0; hands], vec![0.0; hands]],
            came: vec![0.0; hands],
            counted: 0.0,
        }
    }

    /// The bytes a cut-out at `path` takes: its numbers and its nodes (every card built, where twins may be told apart).
    pub fn cut_out_bytes(&self, path: &str, more_sizes: &[f64]) -> Result<u64, Error> {
        let cfg = self.config_from(&self.walk_path(path)?, path, more_sizes)?;
        let builder = crate::tree::Builder::new(&cfg, &self.t.hands);
        builder.begins()?;
        let count = builder.count();
        // (Regrets and strategy sums, f32.)
        Ok(count.entries * 8 + count.meta_bytes)
    }

    /// The settings of the tree that begins at `path`.
    fn config_from(&self, entry: &PathNode<'_>, path: &str, more_sizes: &[f64]) -> Result<TreeConfig, Error> {
        let inside = Inside { first_cards: self.cfg.first_cards(), path: path_tokens(path)?, more_sizes: more_sizes.to_vec() };
        Ok(TreeConfig { board: entry.board.clone(), inside: Some(inside), ..self.cfg.clone() })
    }

    /// The numbers from the decision at `path` ([`Self::own_path`]) on as they are now, to go back to ([`Self::go_back`]).
    pub fn numbers_from(&self, path: &str) -> Result<Numbers, Error> {
        let mut rows = vec![];
        self.walk_path(path)?.node.each_decision(&mut |here| rows.push((here.regrets.to_vec(), here.strat_sum.to_vec(), here.packed.as_deref().cloned())));
        Ok(Numbers { rows })
    }

    /// The numbers from `path` on as [`Self::numbers_from`] found them, whatever was put there since.
    pub fn go_back(&mut self, path: &str, to: Numbers) -> Result<(), Error> {
        let mut rows = to.rows.into_iter();
        crate::tree::find_mut(&mut self.root, path)?.each_decision_mut(&mut |here| {
            let (regrets, sums, packed) = rows.next().expect("the same decisions");
            here.regrets.copy_from_slice(&regrets);
            here.strat_sum.copy_from_slice(&sums);
            if let (Some(now), Some(was)) = (here.packed.as_deref_mut(), packed) {
                *now = was;
            }
        });
        self.restarts += 1;
        Ok(())
    }

    /// Puts the strategies of a solved cut-out of this hand at `path` ([`Self::own_path`]) into it: those of the player it was solved for, or both players'. The rest of the hand stays as it is. Solving the whole hand on goes on from them.
    pub fn put_back(&mut self, path: &str, piece: &CutOut) -> Result<(), Error> {
        if self.walk_path(path)?.perm.is_some() {
            return Err(err!("{path} is read from its twin in this tree"));
        }
        self.open_from(path)?;
        let parked = self.parked;
        self.unpark_last_iterate();
        // As much as the hand's own iterations would have left for a hand that always comes.
        let sums = self.iteration.max(1) as f32 / (self.averaging as f32 + 1.0);
        let solved = &piece.game;
        let node = crate::tree::find_mut(&mut self.root, path)?;
        let same = same_tree(node, &solved.root, &solved.t, None, LeftOut::Any);
        if same {
            let of = [0, 1].map(|side| piece.solved_for.is_none_or(|player| player == side));
            let by = crate::warm::WrittenAs { hands: [0, 1].map(|side| solved.t.hands[side].len()), of, sums, regrets: [piece.largest[1], piece.largest[0]] };
            crate::warm::put_strategies(node, &solved.root, &solved.t, None, &by);
        }
        if parked {
            self.park_last_iterate();
        }
        if !same {
            return Err(err!("the part solved on its own is not the one at {path}"));
        }
        self.tie_suit_twins();
        // (Another state at the same iteration, for whoever compares.)
        self.strategies_of = None;
        self.restarts += 1;
        Ok(())
    }
}

impl CutOut {
    pub fn iterations(&self) -> u32 {
        self.game.iteration
    }

    /// Whether the other player may come with other hands than he does.
    pub fn is_guarded(&self) -> bool {
        self.guard.is_some()
    }

    /// The ranges the decision is solved against: what comes, and what the guarded player's opponent brings beside it.
    fn range(&self, player: usize, share: impl Fn(&Guard, usize) -> f32) -> Vec<f32> {
        let comes = &self.game.t.weights[player];
        match &self.guard {
            Some(guard) if guard.player != player => guard.range(comes, share),
            _ => comes.clone(),
        }
    }

    /// One iteration: DCFR, OOP then IP, as `Game::iterate`.
    pub fn iterate(&mut self) {
        self.game.iteration += 1;
        let (t, step) = (self.game.iteration, VARIANT.step(self.game.iteration));
        for player in 0..2 {
            let other = self.range(1 - player, Guard::comes);
            let mut out = vec![0.0f32; self.held[player].len()];
            let game = &mut self.game;
            let kind = fast::PayKind::of(game.payoff.as_deref(), super::Rake { fraction: game.rake_fraction, cap: game.rake_cap }, game.rake_folds);
            let pay = fast::Pay::new(kind, &game.cfg.board);
            fast::variants::walk_unpruned(&game.t, &mut game.root, &game.kernel, t, player, &self.held[player], &other, pay, &mut out);
            game.broke_down.look(t, &out, &self.held[player]);
            if let Some(guard) = self.guard.as_mut().filter(|guard| guard.player != player) {
                guard.learn(&out, &step);
            }
        }
        self.game.tie_suit_twins();
    }

    /// What each player could still win in the game being solved, per deal that comes here, in the payoffs' units: 0 for both when it is solved.
    /// As they come, this is how exact the decision is; guarded, the other player's choice at the entrance counts too.
    pub fn gains(&self) -> [f64; 2] {
        let game = &self.game;
        let apart = AtomicU64::new(0);
        let deals = game.pair_weight();
        [0, 1].map(|player| {
            let other = self.range(1 - player, Guard::came_on_average);
            let values = |avg: bool| {
                let mut out = vec![0.0f32; self.held[player].len()];
                fast::br_walk(&game.t, &game.root, player, &other, game.pay(), fast::Measure { avg, apart: &apart }, &mut out);
                out
            };
            let (best, now) = (values(false), values(true));
            let comes = |hand: usize| game.t.weights[player][hand] as f64 * (best[hand] as f64 - now[hand] as f64);
            let choice = |guard: &Guard, hand: usize| {
                let share = guard.came_on_average(hand) as f64;
                let mean = share * now[hand] as f64 + (1.0 - share) * guard.stays[hand] as f64;
                guard.most[hand] as f64 * (best[hand].max(guard.stays[hand]) as f64 - mean)
            };
            let guard = self.guard.as_ref().filter(|guard| guard.player != player);
            (0..best.len()).map(|hand| comes(hand) + guard.map_or(0.0, |guard| choice(guard, hand))).sum::<f64>() / deals
        })
    }

    /// Iterates until each player's gain is at most `target` (the payoffs' units), `cap` iterations are done or `stop` says so; looked at before the first
    /// iteration and every `every`. Returns the larger gain.
    pub fn solve(&mut self, target: f64, cap: u32, every: u32, stop: &dyn Fn() -> bool) -> Result<f64, Error> {
        let mut part = Solving { part: self, stop };
        // (The loop looks after iterating only, and what comes here can be solved already.)
        let now = part.measure()?;
        if now <= target {
            return Ok(now);
        }
        let limits = Limits::new(cap as u64, Some(target), Grid::Multiples(every.max(1) as u64));
        Ok(run::solve(&mut part, &limits, &mut Settle::new(SettleConfig::OFF))?.reached)
    }
}

/// A cut-out as the solve loop takes it.
struct Solving<'a> {
    part: &'a mut CutOut,
    stop: &'a dyn Fn() -> bool,
}

impl Solve for Solving<'_> {
    type Fault = Error;
    fn iterations(&self) -> u64 {
        self.part.iterations() as u64
    }
    fn iterate(&mut self, times: u64, _: bool) -> Result<(), Error> {
        (0..times).for_each(|_| self.part.iterate());
        Ok(())
    }
    /// The larger gain (the payoffs' units).
    fn measure(&mut self) -> Result<f64, Error> {
        self.part.game.broke_down.check()?;
        theta_runtime::gains::worst_gain(&self.part.gains())
    }
    fn watched(&self) -> bool {
        true
    }
    fn cancelled(&self) -> bool {
        (self.stop)()
    }
}
