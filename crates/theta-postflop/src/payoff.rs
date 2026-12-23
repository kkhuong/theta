//! Terminal payoffs beyond chip EV: each player is paid a utility of the final chip stacks
//! (for example ICM $ equity), which makes the game general-sum.
//!
//! The utility is evaluated once per distinct terminal outcome when it is set
//! (`Game::set_utility` / `Game::set_icm`) and stored in a [`TerminalTable`]; the solve loop only
//! looks values up. A terminal pays each player its value on win / lose / tie; a showdown sweep
//! combines them as `(win - tie) * W + (lose - tie) * L + tie * matched`.

use std::collections::HashMap;

use crate::tree::Node;

/// `[player][0 = win, 1 = lose, 2 = tie]` for one terminal, from that player's side. A fold
/// stores the player's value in all three.
pub type TerminalValues = [[f64; 3]; 2];

/// Terminal kind in a table key: the folding player (0 or 1) or a showdown (2).
const SHOWDOWN: u64 = 2;

/// Utility of every terminal of a tree, keyed by the terminal's pot and investments.
#[derive(Clone, Debug, Default)]
pub struct TerminalTable {
    map: HashMap<[u64; 4], TerminalValues>,
    /// Root stacks behind for OOP and IP the table was built with.
    pub start: [f64; 2],
}

fn key(kind: u64, pot: f64, invested: [f64; 2]) -> [u64; 4] {
    [kind, pot.to_bits(), invested[0].to_bits(), invested[1].to_bits()]
}

/// What a terminal is: a fold (by `folder`) or a showdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKind {
    Fold { folder: usize },
    Showdown,
}

/// One distinct terminal outcome of the tree, as handed to a valuation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terminal {
    pub kind: TerminalKind,
    /// Dead pot at the root (theta-postflop's `pot`).
    pub pot: f64,
    /// Chips each player put in since the root.
    pub invested: [f64; 2],
    /// Rake taken from the winner's share at this terminal.
    pub rake: f64,
    /// Final chip stacks `[oop, ip]` when OOP wins, when IP wins, and on a split (a fold only
    /// has the outcome where the non-folder wins; the other entries are still filled).
    pub stacks: [[f64; 2]; 3],
}

/// `[player][0 = OOP wins, 1 = IP wins, 2 = split]`: a valuation's value of each outcome for
/// each player, in any units (ICM $, bounty $, chips, ...). Values need not be monotone in the
/// stacks.
pub type OutcomeValues = [[f64; 3]; 2];

impl TerminalTable {
    /// Ask `value` for every distinct terminal under `root` and store the result. `start` is each
    /// player's stack behind at the root; the root pot is dead money the winner takes.
    /// `rake(pot, invested, is_fold)` is taken from the winner's share.
    pub fn build_with(
        root: &Node,
        start: [f64; 2],
        rake: &dyn Fn(f64, [f64; 2], bool) -> f64,
        value: &mut dyn FnMut(&Terminal) -> OutcomeValues,
    ) -> TerminalTable {
        let mut t = TerminalTable {
            map: HashMap::new(),
            start,
        };
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            let (kind, pot, invested, code) = match n {
                Node::Action(a) => {
                    stack.extend(a.children.iter());
                    continue;
                }
                // Shared river subtrees (compact storage): every card's terminals are the shape's.
                Node::Chance(c) => {
                    match c.shape() {
                        Some(shape) => stack.push(shape),
                        None => stack.extend(c.children().iter()),
                    }
                    continue;
                }
                Node::Fold {
                    folder,
                    pot,
                    invested,
                    ..
                } => (TerminalKind::Fold { folder: *folder }, *pot, *invested, *folder as u64),
                Node::Showdown { pot, invested, .. } => (TerminalKind::Showdown, *pot, *invested, SHOWDOWN),
            };
            let k = key(code, pot, invested);
            if t.map.contains_key(&k) {
                continue;
            }
            let fold = code != SHOWDOWN;
            let r = rake(pot, invested, fold);
            let total = pot + invested[0] + invested[1] - r;
            let base = [start[0] - invested[0], start[1] - invested[1]];
            let mut stacks = [base; 3];
            stacks[0][0] += total;
            stacks[1][1] += total;
            stacks[2][0] += total / 2.0;
            stacks[2][1] += total / 2.0;
            let term = Terminal { kind, pot, invested, rake: r, stacks };
            let ov = value(&term);
            // Stored per player as [win, lose, tie].
            let mut v = [[0.0; 3]; 2];
            for p in 0..2 {
                let (win, lose) = if p == 0 { (ov[0][0], ov[0][1]) } else { (ov[1][1], ov[1][0]) };
                v[p] = match kind {
                    TerminalKind::Fold { folder } => {
                        let u = if folder == 0 { ov[p][1] } else { ov[p][0] };
                        [u; 3]
                    }
                    TerminalKind::Showdown => [win, lose, ov[p][2]],
                };
            }
            t.map.insert(k, v);
        }
        t
    }

    /// `build_with` for a valuation of the final stacks only: `utility(player, [oop, ip])`.
    pub fn build(
        root: &Node,
        start: [f64; 2],
        rake: &dyn Fn(f64, [f64; 2], bool) -> f64,
        utility: &dyn Fn(usize, [f64; 2]) -> f64,
    ) -> TerminalTable {
        TerminalTable::build_with(root, start, rake, &mut |t: &Terminal| {
            [0, 1].map(|p| [0, 1, 2].map(|o| utility(p, t.stacks[o])))
        })
    }

    /// Every distinct terminal under `root` (what `build_with` would ask about).
    pub fn terminals(root: &Node, start: [f64; 2], rake: &dyn Fn(f64, [f64; 2], bool) -> f64) -> Vec<Terminal> {
        let mut out = vec![];
        TerminalTable::build_with(root, start, rake, &mut |t: &Terminal| {
            out.push(*t);
            [[0.0; 3]; 2]
        });
        out
    }

    /// Value of `player` at a fold terminal.
    pub fn fold(&self, player: usize, folder: usize, pot: f64, invested: [f64; 2]) -> f64 {
        let v = self.map[&key(folder as u64, pot, invested)];
        v[player][0]
    }

    /// `[win, lose, tie]` of `player` at a showdown terminal.
    pub fn showdown(&self, player: usize, pot: f64, invested: [f64; 2]) -> [f64; 3] {
        self.map[&key(SHOWDOWN, pot, invested)][player]
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

impl crate::Game {
    /// ICM payoffs: OOP and IP start with `start` behind, `others` are the fixed stacks of everyone else still in the
    /// tournament, at this table or any other (field sizes in the thousands are fine), `payouts[k]` is the prize for
    /// place `k` (0 = first). Values are $ equity (payout units). Up to 10 players left the subset recursion, above it
    /// DE-ICM, the same model (`theta_payout::mtt_de::equities_with_busted`).
    pub fn set_icm(&mut self, start: [f64; 2], others: &[f64], payouts: &[f64]) -> Result<(), String> {
        if payouts.is_empty() {
            return Err("ICM needs at least one payout".into());
        }
        // All end states at once: DE-ICM works the field out once and the ends side by side.
        let ends: Vec<Vec<f64>> = self.terminals(start).iter().flat_map(|t| t.stacks.map(|s| s.to_vec())).collect();
        let values = theta_payout::mtt_de::equities_with_busted(payouts, &ends, others)?;
        // `set_terminal_values` asks in the order of `terminals`.
        let mut at = values.chunks_exact(3);
        self.set_terminal_values(start, |_| {
            let v = at.next().expect("one value per terminal");
            [0, 1].map(|p| [v[0][p], v[1][p], v[2][p]])
        })
    }
}

/// Malmuth-Harville ICM: each player's expected payout. `payouts[k]` is the prize for place `k` (0 = first);
/// missing places pay 0. Players with a zero stack finish below every live player and share those places' prizes
/// equally. theta-payout's ICM (refactor phase 1).
pub use theta_payout::equity::icm_with_busted as icm_equity;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icm_two_players_is_chip_share() {
        let e = icm_equity(&[30.0, 10.0], &[1.0]);
        assert!((e[0] - 0.75).abs() < 1e-12 && (e[1] - 0.25).abs() < 1e-12);
    }

    #[test]
    fn icm_three_players_known_value() {
        // 50/30/20 chips, payouts 0.5/0.3/0.2 (Malmuth-Harville by hand).
        let e = icm_equity(&[50.0, 30.0, 20.0], &[0.5, 0.3, 0.2]);
        let p1 = |a: f64, b: f64, c: f64| a / (a + b + c);
        let second = |i: usize, s: [f64; 3]| {
            (0..3)
                .filter(|&j| j != i)
                .map(|j| {
                    let rest: f64 = (0..3).filter(|&k| k != j).map(|k| s[k]).sum();
                    p1(s[j], s[(j + 1) % 3], s[(j + 2) % 3]) * s[i] / rest
                })
                .sum::<f64>()
        };
        let s = [50.0, 30.0, 20.0];
        for i in 0..3 {
            let first = s[i] / 100.0;
            let sec = second(i, s);
            let want = 0.5 * first + 0.3 * sec + 0.2 * (1.0 - first - sec);
            assert!((e[i] - want).abs() < 1e-12, "{i}: {} vs {want}", e[i]);
        }
        assert!((e.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn icm_busted_player_takes_last_place() {
        let e = icm_equity(&[0.0, 60.0, 40.0], &[0.5, 0.3, 0.2]);
        assert!((e[0] - 0.2).abs() < 1e-12);
        assert!((e[1] - (0.5 * 0.6 + 0.3 * 0.4)).abs() < 1e-12);
    }
}
