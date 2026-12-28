//! Exact turn and river solving for Play vs theta: theta-postflop's DCFR game from the start of
//! the street, with both players' ranges there, the street's bet menu plus the human's exact
//! sizes (as shares of the pot, for the human only), theta's earlier decisions on the street
//! locked to the strategy it actually played, iterated until 0.5% of the pot or the time budget.

use crate::rules::{other, Move, Table};
use crate::tree::Step;
use theta_postflop::cards::{all_combos, card_str, Card};
use theta_postflop::inputs::{plain, Spot};
use theta_postflop::range::Range;
use theta_postflop::settle::{Settle, SettleConfig};
use theta_postflop::tree::{Action, Node, StreetSizes};
use theta_runtime::gains::{Reached, Target};
use theta_postflop::Game;

pub struct ExactGame {
    pub game: Game,
    /// Seat out of position (the big blind): game player 0.
    pub oop_seat: usize,
}

/// Bet menus: (bets % pot, raises % pot after calling) of the turn and the river; `coarse` is the
/// smaller fallback for trees above the memory budget.
pub fn menu(street: usize, coarse: bool) -> (Vec<f64>, Vec<f64>) {
    match (street, coarse) {
        // The flop (only for measuring the depth-limited flop against a full tree).
        (1, false) => (vec![33.0, 75.0], vec![60.0]),
        (1, true) => (vec![50.0], vec![]),
        (2, false) => (vec![50.0, 100.0], vec![60.0]),
        (2, true) => (vec![66.0], vec![]),
        (_, false) => (vec![33.0, 75.0, 150.0], vec![60.0]),
        (_, true) => (vec![75.0], vec![]),
    }
}

/// The share of the pot (bet) or of the pot after calling (raise), in %, that gives exactly the
/// human's `to` at the state `t` (before the move).
pub fn size_pct(t: &Table, to: i64) -> (bool, f64) {
    let p = t.to_act.unwrap();
    let pot = t.pot() as f64;
    let max = t.max_bet();
    if max == 0 {
        (false, (to - t.street_bet[p]) as f64 / pot * 100.0)
    } else {
        let facing = (max - t.street_bet[p]) as f64;
        (true, (to - max) as f64 / (pot + facing) * 100.0)
    }
}

impl ExactGame {
    /// `root`: the table at the start of the turn or river; `ranges` per seat (1326);
    /// `extras`: (seat, is_raise, %) sizes to add for that seat on this street.
    pub fn build(
        root: &Table,
        ranges: [&[f32]; 2],
        extras: &[(usize, bool, f64)],
        coarse: bool,
    ) -> Result<ExactGame, String> {
        let oop_seat = other(root.button);
        let street = root.street; // 2 turn, 3 river
        let (bets, raises) = menu(street, coarse);
        let mut sizes: [[StreetSizes; 3]; 2] = Default::default();
        for seat in 0..2 {
            let player = if seat == oop_seat { 0 } else { 1 };
            for st in street..=3 {
                // Later streets of this tree get the coarse menu: they are solved again, with the full
                // menu, when they come; a smaller tree converges within the time budget.
                let (b, r) = menu(st, coarse || st > street);
                let mut s = StreetSizes {
                    bet: b,
                    raise: r,
                    reraise: vec![],
                    donk: None,
                    allin: true,
                };
                if st == street {
                    for &(xs, raise, pct) in extras {
                        if xs == seat {
                            if raise {
                                s.raise.push(pct)
                            } else {
                                s.bet.push(pct)
                            }
                        }
                    }
                }
                sizes[player][st - 1] = s;
            }
        }
        let _ = (bets, raises);
        // Whole chips, three bets and raises a street.
        let tree = plain(root.board().to_vec(), root.pot() as f64, root.stacks[0].min(root.stacks[1]) as f64, sizes, 3, 1.0);
        let ranges = [Range(ranges[oop_seat].to_vec()), Range(ranges[other(oop_seat)].to_vec())];
        let game = Spot { tree, ranges, rake: None }.game(Default::default(), None)?;
        Ok(ExactGame { game, oop_seat })
    }

    pub fn player(&self, seat: usize) -> usize {
        if seat == self.oop_seat {
            0
        } else {
            1
        }
    }

    /// The Pio path of a line of this street (None when a step is not in the tree).
    pub fn path(&self, steps: &[Step]) -> Option<String> {
        let mut path = "r:0".to_string();
        for s in steps {
            let (i, tok) = self.child(&path, s.mv)?;
            let _ = i;
            path.push(':');
            path.push_str(&tok);
        }
        Some(path)
    }

    /// The position and token of the child of the decision at `path` that `mv` takes.
    pub fn child(&self, path: &str, mv: Move) -> Option<(usize, String)> {
        let v = self.game.walk_path(path).ok()?;
        let Node::Action(a) = v.node else { return None };
        let i = a.actions.iter().position(|x| match (x, mv) {
            (Action::Fold, Move::Fold)
            | (Action::Check, Move::Check)
            | (Action::Call, Move::Call) => true,
            (Action::Bet(t), Move::RaiseTo(to)) => (t - to as f64).abs() < 0.5,
            _ => false,
        })?;
        let tokens = theta_postflop::tree::child_tokens(v.node);
        Some((i, tokens[i].clone()))
    }

    pub fn actions(&self, path: &str) -> Vec<Action> {
        match self.game.walk_path(path).map(|v| v.node) {
            Ok(Node::Action(a)) => a.actions.to_vec(),
            _ => vec![],
        }
    }

    pub fn hand_index(&self, seat: usize, combo: usize) -> Option<usize> {
        let (a, b) = theta_postflop::cards::combo_cards(combo);
        self.game.t.hands[self.player(seat)]
            .iter()
            .position(|&(x, y)| (x, y) == (a, b) || (x, y) == (b, a))
    }

    /// A seat's strategy at a decision (actions x its hands).
    pub fn strategy(&self, path: &str) -> Result<Vec<f32>, String> {
        Ok(self.game.strategy_at(path)?.1)
    }

    /// Per action, the EV of every hand of the seat to act at `path` (chips, the game's frame).
    pub fn action_evs(&self, path: &str, seat: usize) -> Result<Vec<Vec<f64>>, String> {
        let tokens = self.game.children_at(path)?;
        tokens
            .iter()
            .map(|t| {
                self.game
                    .node_hand_evs(&format!("{path}:{t}"), self.player(seat))
                    .map(|x| x.0)
            })
            .collect()
    }

    /// A seat's reach on 1326 combos at `path` (a path may end with the next street's card).
    pub fn range_at(&self, path: &str, seat: usize) -> Result<Vec<f32>, String> {
        let v = self.game.walk_path(path)?;
        let p = self.player(seat);
        let mut out = vec![0.0f32; 1326];
        let index: std::collections::HashMap<(Card, Card), usize> = all_combos()
            .into_iter()
            .enumerate()
            .map(|(i, c)| (c, i))
            .collect();
        for (k, &(a, b)) in self.game.t.hands[p].iter().enumerate() {
            let i = index
                .get(&(a, b))
                .or_else(|| index.get(&(b, a)))
                .copied()
                .unwrap();
            out[i] = v.reach[p][k];
        }
        Ok(out)
    }

    /// A seat's EV per combo (1326, NaN where absent) of each action at `path`.
    pub fn action_evs_combos(&self, path: &str, seat: usize) -> Result<Vec<Vec<f64>>, String> {
        let p = self.player(seat);
        let index: std::collections::HashMap<(Card, Card), usize> = all_combos()
            .into_iter()
            .enumerate()
            .map(|(i, c)| (c, i))
            .collect();
        Ok(self
            .action_evs(path, seat)?
            .into_iter()
            .map(|e| {
                let mut out = vec![f64::NAN; 1326];
                for (k, &(a, b)) in self.game.t.hands[p].iter().enumerate() {
                    let i = index
                        .get(&(a, b))
                        .or_else(|| index.get(&(b, a)))
                        .copied()
                        .unwrap();
                    out[i] = e[k];
                }
                out
            })
            .collect())
    }

    pub fn card_token(c: Card) -> String {
        card_str(c)
    }

    /// Iterate to `target` (% of the pot, and by which rule), `max_iter` or the deadline; returns
    /// how exact it is as % of the pot; an error where that is not a number.
    pub fn solve(
        &mut self,
        target: impl Into<Target>,
        max_iter: u32,
        deadline: Option<std::time::Instant>,
    ) -> Result<Reached, String> {
        self.solve_settled(
            target,
            max_iter,
            deadline,
            &mut Settle::new(SettleConfig::OFF),
        )
    }

    /// [`ExactGame::solve`] with the settled-root check (theta_postflop::settle): the target stops the solve only
    /// once `settle` says the first decisions have settled (it records their frequencies on the default check
    /// spacing, [`Settle::due`]). Off, the same solve as `solve`.
    pub fn solve_settled(
        &mut self,
        target: impl Into<Target>,
        max_iter: u32,
        deadline: Option<std::time::Instant>,
        settle: &mut Settle,
    ) -> Result<Reached, String> {
        let (pot, target) = (self.game.cfg.pot, target.into());
        let mut now = Reached { average: f64::NAN, largest: None };
        let mut checked = None;
        let tracked = if settle.on() { self.tracked() } else { vec![] };
        while self.game.iteration < max_iter {
            self.game.iterate();
            if self.game.iteration.is_multiple_of(10) || self.game.iteration == max_iter {
                let gains = self.game.gains(target.rule, false);
                let held = gains.held()? / pot * 100.0;
                (now, checked) = (gains.reached().pct_of(pot), Some(self.game.iteration));
                let it = self.game.iteration as u64;
                if settle.on() && settle.due(it) {
                    settle.record(
                        it,
                        tracked.iter().map(|p| self.frequencies(p)).collect(),
                        false,
                    );
                }
                if held <= target.pct && settle.settled() {
                    break;
                }
            }
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                break;
            }
        }
        // The deadline can fall between two checks: the answer's number is its own strategy's, not the last check's.
        if checked != Some(self.game.iteration) {
            let gains = self.game.gains(target.rule, false);
            gains.held()?;
            now = gains.reached().pct_of(pot);
        }
        Ok(now)
    }

    /// The settled-root check's decisions: the street's first decision and, where it is one, the other
    /// player's decision after its check.
    pub fn tracked(&self) -> Vec<String> {
        ["r:0", "r:0:c"]
            .iter()
            .filter(|p| matches!(self.game.walk_path(p).map(|v| v.node), Ok(Node::Action(_))))
            .map(|p| p.to_string())
            .collect()
    }

    /// The range-weighted action frequencies of the decision at `path` (empty if it cannot be read).
    pub fn frequencies(&self, path: &str) -> Vec<f64> {
        let (Ok((player, st)), Ok(v)) = (self.game.strategy_at(path), self.game.walk_path(path))
        else {
            return vec![];
        };
        theta_postflop::settle::range_frequencies(&st, &v.reach[player])
    }
}
