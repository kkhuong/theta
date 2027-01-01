//! HRC's "Pio export" of a preflop spot (`PioexportHandler`, with its job
//! `PioExportJob`, obfuscated `eL`): what a postflop solver needs to go on
//! from a 2-way pot of a solved hand.
//!
//! The export describes the moment the flop is dealt with exactly two
//! players left, both with chips: the pot, each player's stack and the
//! range he arrives with, and "utilities": what each of the two is worth
//! under the hand's equity model for a series of final stacks, so that the
//! other program can value its own end states without knowing ICM. The
//! final stacks are those of a showdown (first player wins, split, second
//! wins) with nothing more bet, with bets of one tenth of the pot, two
//! tenths and so on up to the effective stack, and with a bet just short of
//! it.
//!
//! [`export_node`] is the handler's choice of the node for a selection,
//! [`export`] the document. The file's text is written by `theta-library`
//! (`spot::to_json`).

use crate::betting::{end_states_of, Action, ActionKind, BettingState, EndState, HandSetup};
use crate::hands::NUM_CLASSES;
use crate::jmath;
use crate::mc::{or_nothing, McSolver};
use crate::nash::{EquityModel, Solver, Valuation};

/// What the export reads from a solved tree; both engines provide it.
pub trait SpotTree {
    fn setup(&self) -> &HandSetup;
    fn valuation(&self) -> &Valuation;
    fn node_count(&self) -> usize;
    /// All actions from the start of the hand to the node.
    fn path(&self, node: usize) -> &[Action];
    /// For a decision: who acts, on which street, and the child nodes.
    fn decision(&self, node: usize) -> Option<(usize, usize, &[usize])>;
    /// How often each hand class takes the `action`-th action of a preflop decision.
    /// A hand that is not solved there ([`crate::mc::Decision::shown`]) takes none.
    fn strategy(&self, node: usize, action: usize) -> Result<Vec<f64>, String>;
}

impl SpotTree for Solver {
    fn setup(&self) -> &HandSetup {
        &self.setup
    }
    fn valuation(&self) -> &Valuation {
        &self.valuation
    }
    fn node_count(&self) -> usize {
        self.nodes.len()
    }
    fn path(&self, node: usize) -> &[Action] {
        &self.nodes[node].path
    }
    fn decision(&self, node: usize) -> Option<(usize, usize, &[usize])> {
        self.nodes[node].decision().map(|d| (d.actor, 0, &d.children[..]))
    }
    fn strategy(&self, node: usize, action: usize) -> Result<Vec<f64>, String> {
        Ok(self.nodes[node].decision().expect("a decision").strategy[action].clone())
    }
}

impl SpotTree for McSolver {
    fn setup(&self) -> &HandSetup {
        &self.setup
    }
    fn valuation(&self) -> &Valuation {
        &self.valuation
    }
    fn node_count(&self) -> usize {
        self.nodes.len()
    }
    fn path(&self, node: usize) -> &[Action] {
        &self.nodes[node].path
    }
    fn decision(&self, node: usize) -> Option<(usize, usize, &[usize])> {
        self.nodes[node].decision().map(|d| (d.actor, d.street, &d.children[..]))
    }
    fn strategy(&self, node: usize, action: usize) -> Result<Vec<f64>, String> {
        let decision = self.nodes[node].decision().expect("a decision");
        if decision.street != 0 || !self.buckets_are_classes(0) || decision.buckets() != NUM_CLASSES {
            return Err("the export needs preflop strategies per hand class".into());
        }
        Ok((0..NUM_CLASSES).map(|class| or_nothing(decision.shown(class, self.setup.compat)[action])).collect())
    }
}

/// One of the two players of the spot.
#[derive(Debug, Clone, PartialEq)]
pub struct SpotPlayer {
    pub seat: usize,
    /// Stack at the start of the hand, in hundredths of a chip.
    pub starting_stack: i64,
    /// Stack when the flop is dealt.
    pub remaining_stack: i64,
    /// How often he gets here with each hand class, rounded to three decimals.
    pub range: Vec<f64>,
}

/// The value of one way the hand can end.
#[derive(Debug, Clone, PartialEq)]
pub struct Utility {
    /// Final stacks of the two players, in hundredths of a chip.
    pub stacks: [i64; 2],
    /// Their equity under the hand's model.
    pub equity: [f64; 2],
}

/// The contents of the export file.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    /// The node exported (see [`export_node`]).
    pub node: usize,
    /// The pot when the flop is dealt, in hundredths of a chip.
    pub pot: i64,
    /// First the player who acts first after the flop.
    pub players: [SpotPlayer; 2],
    /// By the first player's final stack, ascending.
    pub utilities: Vec<Utility>,
    /// What HRC asks to confirm before it exports: the equity model used
    /// in place of the hand's, if it is not exported as it is.
    pub replaced_model: Option<&'static str>,
}

/// HRC's message for a selection that cannot be exported.
pub const NOT_EXPORTABLE: &str = "The selected action can not be exported. Export to Pio is limited to spots with exactly \
two players in the pot when dealing the Flop. For Preflop nodes: there must be exactly two players involved in the pot; \
players who are still to act Preflop will be folded. For Postflop nodes: the export will only use the Preflop action \
sequence and ranges; postflop actions will not be considered.";

fn parents(tree: &dyn SpotTree) -> Vec<Option<(usize, usize)>> {
    let mut parents = vec![None; tree.node_count()];
    for node in 0..tree.node_count() {
        if let Some((_, _, children)) = tree.decision(node) {
            for (i, &child) in children.iter().enumerate() {
                parents[child] = Some((node, i));
            }
        }
    }
    parents
}

/// The chips after the actions of a path (`lC.a(List)`).
fn state_at(setup: &HandSetup, path: &[Action]) -> BettingState {
    let mut state = BettingState::new(setup);
    for action in path {
        while action.street > state.street {
            state = state.next_street();
        }
        state = state.apply(*action);
    }
    state
}

/// The node HRC exports when `selected` is chosen in its range view
/// (`PioexportHandler.execute`). A node after the flop stands for the flop
/// decision above it; from a preflop decision the first action (the fold,
/// or the check) is followed until the betting before the flop is over.
/// That node must have exactly two players left, both with chips, and
/// nobody all-in.
///
/// Where a player may check, the first action of HRC's trees is the fold
/// they offer beside the check, which leaves one player, so a limped or
/// checked pot cannot be exported from its last decision. That stays so in
/// HRC mode (the hand's [`HandSetup::compat`]); otherwise the check is followed there.
pub fn export_node(tree: &dyn SpotTree, selected: usize) -> Result<usize, String> {
    if selected >= tree.node_count() {
        return Err(format!("there is no node {selected}"));
    }
    if tree.decision(0).is_some_and(|(_, street, _)| street > 0) {
        return Err("Pio export is currently only available for preflop calculations.".into());
    }
    let parents = parents(tree);
    let street_of = |node: usize| tree.decision(node).map_or(0, |(_, street, _)| street);
    // HRC selects an action, which is the node below it; its code fails on the root.
    if parents[selected].is_none() {
        return Err("select a node below the root: HRC exports the range of an action".into());
    }
    let mut node = selected;
    loop {
        while let Some((parent, _)) = parents[node] {
            if street_of(parent) == 0 {
                break;
            }
            node = parent;
        }
        let state = state_at(tree.setup(), tree.path(node));
        if state.stacks.iter().any(|&s| s == 0) {
            return Err(NOT_EXPORTABLE.into());
        }
        let two_left = state.live_players() == 2;
        match tree.decision(node) {
            None => return if two_left { Ok(node) } else { Err(NOT_EXPORTABLE.into()) },
            Some((_, 1, _)) => return if two_left { Ok(node) } else { Err(NOT_EXPORTABLE.into()) },
            Some((_, _, children)) => {
                let depth = tree.path(node).len();
                let check = children.iter().copied().find(|&c| tree.path(c).get(depth).is_some_and(|a| a.kind == ActionKind::Check));
                node = match check {
                    Some(check) if !tree.setup().compat.is_hrc() => check,
                    _ => children[0],
                };
            }
        }
    }
}

/// How often `seat` reaches `node` with each hand class (the product of his own preflop strategies
/// along the way), for callers outside this module (theta-api's `eq` detail, `crate::eqr`).
pub fn class_reach(tree: &dyn SpotTree, node: usize, seat: usize) -> Result<Vec<f64>, String> {
    reach(tree, &parents(tree), node, seat)
}

/// How often `seat` reaches `node` with each hand class (`TreeNode.f(int)`):
/// the product of his own strategies along the way, from the root down.
fn reach(tree: &dyn SpotTree, parents: &[Option<(usize, usize)>], node: usize, seat: usize) -> Result<Vec<f64>, String> {
    let mut steps = Vec::new();
    let mut at = node;
    while let Some((parent, action)) = parents[at] {
        steps.push((parent, action));
        at = parent;
    }
    let mut range = vec![1.0f64; NUM_CLASSES];
    for &(parent, action) in steps.iter().rev() {
        if tree.decision(parent).is_some_and(|(actor, _, _)| actor == seat) {
            let strategy = tree.strategy(parent, action)?;
            for (r, s) in range.iter_mut().zip(&strategy) {
                *r *= s;
            }
        }
    }
    Ok(range)
}

/// The export of `node`, which must be one [`export_node`] returns
/// (`PioexportHandler.a(TreeNode, lC, .., int[], ..)`).
///
/// HRC does not export two kinds of equity model as they are and asks
/// first: a hand under Future Game Simulation is exported with plain ICM
/// values, and a raked chip-EV hand with unraked values (of final stacks
/// from which the rake has been taken all the same). Here that happens
/// without asking and [`Spot::replaced_model`] says so. Outside HRC mode
/// (the hand's [`HandSetup::compat`]) the final stacks of a raked hand are unraked too, so
/// that the utilities are those of the model named, chip EV without rake,
/// throughout, and the postflop solver takes its own rake once.
pub fn export(tree: &dyn SpotTree, node: usize) -> Result<Spot, String> {
    let setup = tree.setup();
    let n = setup.players();
    let state = state_at(setup, tree.path(node));
    let mut seats: Vec<usize> = (0..n).filter(|&p| state.stacks[p] != 0 && !state.is_folded(p)).collect();
    if seats.len() != 2 {
        return Err(NOT_EXPORTABLE.into());
    }
    // The player who acts first after the flop comes first.
    let button = setup.button();
    let order = |seat: usize| if seat > button { seat - button } else { seat + n - button };
    if order(seats[0]) > order(seats[1]) {
        seats.swap(0, 1);
    }
    let seats = [seats[0], seats[1]];
    let parents = parents(tree);
    let player = |seat: usize| -> Result<SpotPlayer, String> {
        let range = reach(tree, &parents, node, seat)?;
        Ok(SpotPlayer {
            seat,
            starting_stack: setup.stacks[seat],
            remaining_stack: state.stacks[seat],
            range: range.iter().map(|&x| jmath::round(x * 1000.0) as f64 / 1000.0).collect(),
        })
    };
    let players = [player(seats[0])?, player(seats[1])?];

    let model = &tree.valuation().model;
    let (replaced, replaced_model) = match model {
        EquityModel::Fgs { payouts, bounty, .. } => {
            (Some(EquityModel::Icm { payouts: payouts.clone(), bounty: bounty.clone() }), Some("ICM instead of FGS"))
        }
        EquityModel::ChipEv { rake: Some(_) } => (Some(EquityModel::ChipEv { rake: None }), Some("chip EV without rake")),
        _ => (None, None),
    };
    let replaced = replaced.map(|model| Valuation::new(model, setup)).transpose()?;
    let valuation = replaced.as_ref().unwrap_or(tree.valuation());
    // In HRC mode the rake stays the hand's, also when the values are the unraked ones.
    let rake = if setup.compat.is_hrc() { model.rake() } else { valuation.model.rake() };

    if state.acted | state.folded != (1u32 << n) - 1 {
        return Err("Not all players have acted yet.".into());
    }
    let flop = state.next_street();
    let mut ends: Vec<EndState> = Vec::new();
    let mut add = |state: &BettingState| {
        for end in end_states_of(state, rake, tree.path(node)) {
            if !ends.contains(&end) {
                ends.push(end);
            }
        }
    };
    add(&flop);
    // The first player bets, the second calls (`PioexportHandler.a(lC, int[], long)`).
    let bet = |amount: i64| {
        let action = |player: usize, kind| Action { street: flop.street, player: player as u8, kind, amount, all_in: false, grain: setup.grain };
        flop.apply(action(seats[0], ActionKind::Raise)).apply(action(seats[1], ActionKind::Call))
    };
    let effective = state.stacks[seats[0]].min(state.stacks[seats[1]]);
    let step = state.pot() / 10;
    if step == 0 {
        // HRC's loop does not end here.
        return Err("the pot is too small to export".into());
    }
    let mut amount = 0;
    loop {
        amount = (amount + step).min(effective);
        add(&bet(amount));
        if amount >= effective {
            break;
        }
    }
    if effective > 0 {
        let margin = ((setup.stacks[seats[0]] + setup.stacks[seats[1]]) / 100_000).max(1);
        add(&bet((effective - margin).max(1)));
    }
    ends.sort_by_key(|end| end.stacks[seats[0]]);
    let mut utilities = Vec::new();
    for end in &ends {
        let equity = valuation.end(setup, end)?;
        utilities.push(Utility {
            stacks: [end.stacks[seats[0]], end.stacks[seats[1]]],
            equity: [equity[seats[0]], equity[seats[1]]],
        });
    }
    Ok(Spot { node, pot: state.pot(), players, utilities, replaced_model })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nash::AlgorithmKind;
    use crate::tree::{CheckRules, GeneralRules, TreeRules};

    #[test]
    fn heads_up_limped_pot() {
        // 30 big blinds each; the small blind may limp and the big blind check.
        let setup = HandSetup::new(vec![300_000, 300_000], 10_000, 5_000, 0).with_compat(crate::betting::Compat::Hrc);
        let model = EquityModel::ChipEv { rake: None };
        let rules = TreeRules::General(GeneralRules::default());
        let mut solver =
            Solver::with_rules(setup, model, 2, AlgorithmKind::FictitiousPlay, &rules, CheckRules::default()).unwrap();
        solver.iterate(30).unwrap();
        // The limp leads to the big blind's decision. Its first action is the fold HRC's trees
        // offer next to a check, which leaves one player: no export from there.
        let limp = solver.nodes[0].decision().unwrap().children[1];
        assert_eq!(solver.nodes[limp].path_string(), "[C50]");
        assert_eq!(export_node(&solver, limp).unwrap_err(), NOT_EXPORTABLE);
        // Limp and check: the end of the betting, two players with chips.
        let checked = (0..solver.nodes.len())
            .find(|&i| {
                let path = &solver.nodes[i].path;
                path.len() == 2 && path[0].kind == ActionKind::Call && path[1].kind == ActionKind::Check
            })
            .unwrap();
        let node = export_node(&solver, checked).unwrap();
        assert_eq!(node, checked);
        let spot = export(&solver, node).unwrap();
        // The big blind's range is whatever checks; the small blind's what limps.
        assert!(spot.players[1].range.iter().any(|&x| x > 0.0));
        assert_eq!(spot.pot, 20_000);
        // After the flop the big blind acts first heads-up.
        assert_eq!([spot.players[0].seat, spot.players[1].seat], [1, 0]);
        assert_eq!(spot.players[0].remaining_stack, 290_000);
        // Chip EV: a player's utility is his stack, and the stacks add up.
        for u in &spot.utilities {
            assert_eq!(u.stacks[0] + u.stacks[1], 600_000);
            assert!((u.equity[0] - u.stacks[0] as f64 / 100.0).abs() < 1e-9 && (u.equity[1] - u.stacks[1] as f64 / 100.0).abs() < 1e-9);
        }
        assert!(spot.utilities.windows(2).all(|w| w[0].stacks[0] < w[1].stacks[0]));
        assert!(export_node(&solver, 0).is_err());
    }
}
