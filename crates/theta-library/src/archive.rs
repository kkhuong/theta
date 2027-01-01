//! HRC's "Export to JSON" (`JsonExportDialog`, run by its job
//! `JsonExportJob`) of a hand of either engine or of a viewer save, each
//! seen through [`ExportTree`]: an archive with
//!
//! - `settings.json`: the hand's settings as the save file has them;
//! - `equity.json` (not for chip EV): the unit of the EVs, which is percent
//!   of the table's equity before the hand (in fixed mode, see
//!   [`theta_preflop::compat`], percent of the regular prizes when that is the
//!   display asked for), the factors that turn it into prize money and
//!   percent of the regular prizes, each player's equity before the hand
//!   and the bubble factors ([`theta_preflop::bubble`]);
//! - `nodes/N.json` per exported decision: player, street, the actions that
//!   lead to it, its actions (with the number of the exported node each
//!   leads to) and per hand the weight with which the player gets here,
//!   how often each action is played and the EV of each action.
//!
//! HRC's bugs, kept in HRC mode only: the EVs of a hand that never gets to a
//! decision are written as 0 (`Math.round` of NaN; fixed: `null`); the EVs are
//! in percent of the table's equity whatever HRC displays (fixed: the display
//! asked for, named in `equityUnit`); a decision after the flop without the
//! board cards of its street becomes a file containing `null` (fixed: an
//! error that says so).
//!
//! [`nodes`] is the dialog's choice of decisions, with its filter for
//! lines played too rarely; [`files`] writes the archive's entries and
//! [`text`] the dialog's other format, a plain-text list of ranges.
//!
//! The upload of the same archive to the Pairrd trainer (`PairrdExportDialog`,
//! `PairrdUploadJob`) is deliberately not ported: it sends the user's licence
//! key to a web service.

use crate::jfmt::{double_to_string, float_to_string, Gson};
use crate::structure::stream_sum;
use theta_preflop::positions::hrc_names;
use theta_preflop::betting::{Action, ActionKind, HandSetup};
use theta_preflop::cards::{cards_to_string, CardSet};
use theta_preflop::compat;
use theta_preflop::hands::{class_name, combos, NUM_CLASSES, NUM_COMBOS};
use theta_preflop::jmath;
use theta_preflop::mc::{or_nothing, McSolver};
use theta_preflop::nash::{EquityModel, Solver};
use theta_preflop::range::{format_range, fraction, Range};

/// The bucket of every combo on a street's board for a player (-1: none).
pub type BucketsOf<'a> = dyn FnMut(usize, usize) -> Result<Vec<i32>, String> + 'a;

/// What the export reads from a hand. HRC's dialog runs on its three kinds of
/// calculation: a hand of the Monte Carlo engine (`McHandEditorInput`), one
/// of the enumerated engine (`NashCalculation`) and a viewer save
/// (`ViewerHandEditorInput`).
pub trait ExportTree {
    fn setup(&self) -> &HandSetup;
    fn model(&self) -> &EquityModel;
    fn node_count(&self) -> usize;
    /// All actions from the start of the hand to the node (`TreeNode.m1708_d`).
    fn path(&self, node: usize) -> &[Action];
    /// The action that leads to the node from its parent (`TreeNode.m1704_a`).
    fn edge(&self, node: usize) -> &Action;
    /// For a decision: who acts, on which street, and the child nodes. A
    /// decision at which a viewer save ends has no children.
    fn decision(&self, node: usize) -> Option<(usize, usize, &[usize])>;
    /// The number of buckets the decision has strategies for; `None` for a
    /// decision of a viewer save without a record.
    fn buckets(&self, node: usize) -> Option<usize>;
    /// How often a bucket takes each action (`DecisionNode.m1553_c`); NaN where it is not solved
    /// ([`theta_preflop::mc::Decision::shown`]).
    fn played(&self, node: usize, bucket: usize) -> Vec<f64>;
    /// The EV of each action per bucket (`DecisionNode.m1554_d`), or `None`
    /// for a decision that keeps none.
    fn values(&self, node: usize) -> Result<Option<Vec<Vec<f64>>>, String>;
    /// How the player acts at a decision after the flop over all hands
    /// (`NodeStrategyStore.m1818_b`), if the node keeps that.
    fn node_average(&self, node: usize) -> Option<Vec<f64>>;
    /// The node filter on a decision below one without [`Self::node_average`]:
    /// HRC's viewer lets it through, its editor fails.
    fn filter_without_average(&self) -> bool {
        false
    }
    /// The weight of each hand class in a player's range at a node (`TreeNode.m1709_f`).
    fn reach_classes(&self, node: usize, player: usize) -> Result<Vec<f64>, String>;
    /// The weight of each combo in a player's range at a decision after the flop (`ReachRanges.m1739_a`).
    fn reach_combos(
        &self,
        node: usize,
        player: usize,
        boards: &[CardSet],
        buckets: &mut BucketsOf,
    ) -> Result<Vec<f64>, String>;
    /// How often each bucket takes an action of a decision (`DecisionNode.m1551_b`), as a range has it: a hand that is not
    /// solved is not in it.
    fn action_strategy(&self, node: usize, action: usize) -> Result<Vec<f64>, String> {
        let buckets = self
            .buckets(node)
            .ok_or("the file has no strategies for this decision (HRC's export fails here too)")?;
        Ok((0..buckets)
            .map(|bucket| or_nothing(self.played(node, bucket)[action]))
            .collect())
    }
}

impl ExportTree for McSolver {
    fn setup(&self) -> &HandSetup {
        &self.setup
    }
    fn model(&self) -> &EquityModel {
        &self.valuation.model
    }
    fn node_count(&self) -> usize {
        self.nodes.len()
    }
    fn path(&self, node: usize) -> &[Action] {
        &self.nodes[node].path
    }
    fn edge(&self, node: usize) -> &Action {
        &self.nodes[node].edge[0]
    }
    fn decision(&self, node: usize) -> Option<(usize, usize, &[usize])> {
        self.nodes[node]
            .decision()
            .map(|d| (d.actor, d.street, &d.children[..]))
    }
    fn buckets(&self, node: usize) -> Option<usize> {
        self.nodes[node].decision().map(|d| d.buckets())
    }
    fn played(&self, node: usize, bucket: usize) -> Vec<f64> {
        self.nodes[node]
            .decision()
            .expect("a decision")
            .shown(bucket, self.setup.compat)
    }
    fn values(&self, node: usize) -> Result<Option<Vec<Vec<f64>>>, String> {
        let d = self.nodes[node].decision().ok_or("not a decision")?;
        Ok((0..d.buckets())
            .map(|bucket| d.action_values(bucket))
            .collect())
    }
    fn node_average(&self, node: usize) -> Option<Vec<f64>> {
        self.nodes[node].decision()?.node_average()
    }
    fn reach_classes(&self, node: usize, player: usize) -> Result<Vec<f64>, String> {
        Ok(McSolver::reach_classes(self, node, player))
    }
    fn reach_combos(
        &self,
        node: usize,
        player: usize,
        boards: &[CardSet],
        buckets: &mut BucketsOf,
    ) -> Result<Vec<f64>, String> {
        McSolver::reach_combos(self, node, player, boards, buckets)
    }
}

/// A hand of the enumerated engine (`NashDecisionNode`): every decision is
/// before the flop, and the EV of an action is the EV of the node it leads
/// to, not a difference to the first action.
impl ExportTree for Solver {
    fn setup(&self) -> &HandSetup {
        &self.setup
    }
    fn model(&self) -> &EquityModel {
        &self.valuation.model
    }
    fn node_count(&self) -> usize {
        self.nodes.len()
    }
    fn path(&self, node: usize) -> &[Action] {
        &self.nodes[node].path
    }
    fn edge(&self, node: usize) -> &Action {
        &self.nodes[node].edge[0]
    }
    fn decision(&self, node: usize) -> Option<(usize, usize, &[usize])> {
        self.nodes[node]
            .decision()
            .map(|d| (d.actor, 0, &d.children[..]))
    }
    fn buckets(&self, node: usize) -> Option<usize> {
        self.nodes[node].decision().map(|_| NUM_CLASSES)
    }
    fn played(&self, node: usize, bucket: usize) -> Vec<f64> {
        self.nodes[node]
            .decision()
            .expect("a decision")
            .strategy
            .iter()
            .map(|s| s[bucket])
            .collect()
    }
    fn values(&self, node: usize) -> Result<Option<Vec<Vec<f64>>>, String> {
        let d = self.nodes[node].decision().ok_or("not a decision")?;
        let per_action = d
            .children
            .iter()
            .map(|&child| self.hand_evs_at(child, d.actor))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(
            (0..NUM_CLASSES)
                .map(|class| per_action.iter().map(|evs| evs[class]).collect())
                .collect(),
        ))
    }
    fn node_average(&self, _node: usize) -> Option<Vec<f64>> {
        None
    }
    fn reach_classes(&self, node: usize, player: usize) -> Result<Vec<f64>, String> {
        let mut steps = Vec::new();
        let mut at = node;
        while let Some((parent, child)) = self.nodes[at].parent {
            steps.push((parent, child));
            at = parent;
        }
        let mut reach = vec![1.0f64; NUM_CLASSES];
        for &(parent, child) in steps.iter().rev() {
            let p = self.nodes[parent]
                .decision()
                .ok_or("a parent is a decision")?;
            if p.actor == player {
                for (r, s) in reach.iter_mut().zip(&p.strategy[child]) {
                    *r *= s;
                }
            }
        }
        Ok(reach)
    }
    fn reach_combos(
        &self,
        _node: usize,
        _player: usize,
        _boards: &[CardSet],
        _buckets: &mut BucketsOf,
    ) -> Result<Vec<f64>, String> {
        Err("a hand of the enumerated engine has no decisions after the flop".into())
    }
}

/// Which decisions are exported (the dialog's "scope" list, `JsonExportScope`).
#[derive(Debug, Clone, PartialEq)]
pub enum Scope {
    /// Exactly these decisions, in this order; no filter applies.
    Selected(Vec<usize>),
    /// Every decision the filter lets through.
    All,
    /// Those at most `depth` actions deep; folds before the flop do not count.
    Depth(usize),
    /// As `Depth`, and only decisions on a line through `node` (above or below it).
    Through { node: usize, depth: usize },
}

/// A hand as the export reads it.
pub struct Hand<'a> {
    pub tree: &'a dyn ExportTree,
    /// The text of the save file's `settings.json`.
    pub settings: &'a str,
    /// Each player's equity before the hand (`eqpre` of the save file).
    pub pre_hand: &'a [f64],
    /// Cumulative boards `[0, flop, ..]`: those of a postflop calculation,
    /// or the board chosen for a whole hand (HRC: in the editor); empty for none.
    pub boards: &'a [CardSet],
    /// Whether the hand is a postflop calculation (which has a board of its own).
    pub subtree: bool,
    /// Whether the EVs are wanted in percent of the regular prizes rather than of the table's
    /// equity (HRC's display). HRC's export ignores it, and so does HRC mode.
    pub regular_prizes: bool,
}

fn parents(tree: &dyn ExportTree) -> Vec<Option<(usize, usize)>> {
    let mut parents = vec![None; tree.node_count()];
    for index in 0..tree.node_count() {
        if let Some((_, _, children)) = tree.decision(index) {
            for (action, &child) in children.iter().enumerate() {
                parents[child] = Some((index, action));
            }
        }
    }
    parents
}

fn street_of(tree: &dyn ExportTree, node: usize) -> usize {
    tree.decision(node).expect("a parent is a decision").1
}

/// `JsonExportDialog.m148_a`: the actions on the way to a node, without the folds before the flop.
fn depth_of(tree: &dyn ExportTree, parents: &[Option<(usize, usize)>], mut node: usize) -> usize {
    let mut depth = 0;
    while let Some((parent, _)) = parents[node] {
        if street_of(tree, parent) > 0 || tree.edge(node).kind != ActionKind::Fold {
            depth += 1;
        }
        node = parent;
    }
    depth
}

/// `JsonExportDialog.m150_a`: whether `a` is `b` or above it.
fn above(parents: &[Option<(usize, usize)>], a: usize, mut b: usize) -> bool {
    while a != b {
        match parents[b] {
            Some((parent, _)) => b = parent,
            None => return false,
        }
    }
    true
}

/// The dialog's node filter (`JsonExportDialog.m132_a`) for one decision.
///
/// `threshold` is a share (the dialog shows it in percent, 0.1 by default):
/// a decision is left out when the action that leads to it is played with
/// less than that share of all hands: before the flop the share of the 1326
/// combos in the action's strategy, after it the node's overall frequency of
/// the action. As the walk does not go below a node that is left out, a
/// line with one rare action is cut off there. In a viewer save, a decision
/// below one after the flop that keeps no such frequency always passes.
fn passes(
    hand: &Hand,
    parents: &[Option<(usize, usize)>],
    scope: &Scope,
    threshold: f64,
    node: usize,
) -> Result<bool, String> {
    let tree = hand.tree;
    let Some((_, street, _)) = tree.decision(node) else {
        return Ok(false);
    };
    let (through, limit) = match scope {
        Scope::Depth(depth) => (None, Some(*depth)),
        Scope::Through { node, depth } => (Some(*node), Some(*depth)),
        _ => (None, None),
    };
    // HRC compares with `depth - 1` only when that is not negative: a depth of 0 is no limit.
    if let Some(limit) = limit.filter(|&l| l >= 1) {
        if depth_of(tree, parents, node) > limit - 1 {
            return Ok(false);
        }
    }
    if let Some(through) = through {
        if !above(parents, node, through) && !above(parents, through, node) {
            return Ok(false);
        }
    }
    let frequent = match parents[node] {
        None => true,
        Some(_) if threshold <= 0.0 => true,
        Some((parent, action)) => {
            if street_of(tree, parent) == 0 {
                let strategy = tree.action_strategy(parent, action)?;
                if strategy.len() != NUM_CLASSES {
                    return Err("a preflop decision without hand classes".into());
                }
                let mut range: Range = [0.0; NUM_CLASSES];
                for (r, s) in range.iter_mut().zip(strategy) {
                    *r = s as f32;
                }
                threshold <= f64::from(fraction(&range))
            } else {
                match tree.node_average(parent) {
                    Some(average) => threshold <= average[action],
                    None if tree.filter_without_average() => true,
                    // HRC has no such frequencies for some stores and fails there (a null array).
                    None => {
                        return Err("the node filter needs the overall action frequencies of a decision after the flop, which \
                                    this hand does not keep (HRC's export fails here too); use threshold 0"
                            .into())
                    }
                }
            }
        }
    };
    // The dialog's second filter: before the flop only, or for a postflop calculation up to its board's street.
    let last_street = if hand.subtree {
        hand.boards.len().saturating_sub(1)
    } else {
        0
    };
    Ok(frequent && street <= last_street)
}

fn check_scope(hand: &Hand, scope: &Scope) -> Result<(), String> {
    let count = hand.tree.node_count();
    let decision = |node: usize| {
        if node < count && hand.tree.decision(node).is_some() {
            Ok(())
        } else {
            Err(format!("node {node} is not a decision"))
        }
    };
    match scope {
        Scope::Selected(nodes) => nodes.iter().try_for_each(|&n| decision(n)),
        Scope::Through { node, .. } => decision(*node),
        _ => Ok(()),
    }
}

/// The decisions the dialog exports (`JsonExportDialog.m131_a`), in the
/// archive's order: the selection as given, or the tree from the root down
/// (`TreeWalker.m1694_a`), not going below a decision the filter refuses.
pub fn nodes(hand: &Hand, scope: &Scope, threshold: f64) -> Result<Vec<usize>, String> {
    check_scope(hand, scope)?;
    let mut out = Vec::new();
    if let Scope::Selected(selected) = scope {
        for &node in selected {
            if !out.contains(&node) {
                out.push(node);
            }
        }
        return Ok(out);
    }
    let parents = parents(hand.tree);
    let mut stack = vec![0usize];
    while let Some(node) = stack.pop() {
        if !passes(hand, &parents, scope, threshold, node)? {
            continue;
        }
        out.push(node);
        let (_, _, children) = hand
            .tree
            .decision(node)
            .expect("the filter passes decisions only");
        stack.extend(children.iter().rev());
    }
    Ok(out)
}

/// The factor from the engine's values to the export's: big blinds for chip
/// EV, percent of the table's equity before the hand otherwise. HRC takes
/// the table-equity unit here also when its display is set to percent of
/// the regular prizes.
fn unit_factor(hand: &Hand) -> (f64, bool) {
    let setup = hand.tree.setup();
    match hand.tree.model() {
        EquityModel::ChipEv { .. } => (100.0 / setup.big_blind as f64, true),
        EquityModel::Icm { payouts, .. }
        | EquityModel::MttIcm { payouts, .. }
        | EquityModel::Fgs { payouts, .. }
            if regular_prizes(hand) =>
        {
            (100.0 / stream_sum(payouts), false)
        }
        _ => (
            1.0 / stream_sum(&hand.pre_hand[..setup.players().min(hand.pre_hand.len())]) * 100.0,
            false,
        ),
    }
}

/// Whether the EVs are written in percent of the regular prizes (fixed mode, when asked for).
fn regular_prizes(hand: &Hand) -> bool {
    hand.regular_prizes && !compat::hrc()
}

/// `Math.round(x * scale) / scale`.
fn rounded(x: f64, scale: f64) -> Gson {
    Gson::Double(jmath::round(x * scale) as f64 / scale)
}

fn kind_letter(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Fold => "F",
        ActionKind::Check => "X",
        ActionKind::Call => "C",
        ActionKind::Raise => "R",
    }
}

fn member(name: &str, value: Gson) -> (String, Gson) {
    (name.to_string(), value)
}

/// `Cards.m1768_a(boards, street, true)`: the cards of each street in turn.
fn board_text(boards: &[CardSet], street: usize) -> String {
    (1..=street)
        .map(|s| cards_to_string(boards[s] & !boards[s - 1]))
        .collect()
}

/// The document of one decision (the lambda in `JsonExportDialog.m153_a`).
/// `None` where HRC writes `null`: a decision after the flop without board
/// cards for its street.
fn node_document(
    hand: &Hand,
    node: usize,
    ids: &[(usize, usize)],
    factor: f64,
    buckets: &mut BucketsOf,
) -> Result<Option<Gson>, String> {
    let tree = hand.tree;
    let (actor, street, children) = tree
        .decision(node)
        .ok_or_else(|| format!("node {node} is not a decision"))?;
    if street > 0 && hand.boards.len() <= street {
        return Ok(None);
    }
    let actions = children.len();
    let mut out = vec![
        member("player", Gson::Int(actor as i64)),
        member("street", Gson::Int(street as i64)),
        member("children", Gson::Int(actions as i64)),
    ];
    if street > 0 {
        if hand.boards[0] != 0 {
            return Err("the first board must be empty".into());
        }
        out.push(member("board", Gson::Str(board_text(hand.boards, street))));
    }
    let sequence = tree
        .path(node)
        .iter()
        .map(|a| {
            Gson::Obj(vec![
                member("player", Gson::Int(i64::from(a.player))),
                member("type", Gson::Str(kind_letter(a.kind).into())),
                member("amount", Gson::Int(a.amount)),
                member("street", Gson::Int(i64::from(a.street))),
            ])
        })
        .collect();
    out.push(member("sequence", Gson::Arr(sequence)));
    let listed = children
        .iter()
        .map(|&child| {
            let a = tree.edge(child);
            let mut o = vec![
                member("type", Gson::Str(kind_letter(a.kind).into())),
                member("amount", Gson::Int(a.amount)),
            ];
            if let Some(&(_, id)) = ids.iter().find(|&&(n, _)| n == child) {
                o.push(member("node", Gson::Int(id as i64)));
            }
            Gson::Obj(o)
        })
        .collect();
    out.push(member("actions", Gson::Arr(listed)));
    let played = |bucket: usize| {
        Gson::Arr(
            tree.played(node, bucket)
                .iter()
                .map(|&x| if x.is_nan() { Gson::Raw("null".into()) } else { rounded(x, 10000.0) })
                .collect(),
        )
    };
    // HRC writes an EV that is not a number (a hand that never gets here) as 0.
    let ev = |x: f64| {
        if x.is_nan() && !compat::hrc() {
            Gson::Raw("null".into())
        } else {
            rounded(x * factor, 100000.0)
        }
    };
    let evs = |values: &[f64]| Gson::Arr(values.iter().map(|&x| ev(x)).collect());
    let mut hands = Vec::new();
    if street == 0 {
        let weight = tree.reach_classes(node, actor)?;
        match tree.buckets(node) {
            Some(NUM_CLASSES) => {}
            Some(_) => return Err("a preflop decision without hand classes".into()),
            None => {
                return Err(
                    "the file has no strategies for this decision (HRC's export fails here too)"
                        .into(),
                )
            }
        }
        // HRC fails on a node whose store keeps no EVs (a null array).
        let values = tree
            .values(node)?
            .ok_or("this decision keeps no EVs (HRC's export fails on it too)")?;
        for class in 0..NUM_CLASSES {
            let evs = evs(&values[class]);
            hands.push((
                class_name(class),
                Gson::Obj(vec![
                    member("weight", rounded(weight[class], 10000.0)),
                    member("played", played(class)),
                    member("evs", evs),
                ]),
            ));
        }
    } else {
        // `ReachRanges.m1740_a`: the range the player gets here with, and strategy and EVs of each combo's bucket.
        if hand.boards.len() < 2 {
            return Err("the board has no flop".into());
        }
        let weight = tree.reach_combos(node, actor, hand.boards, buckets)?;
        // A decision of a viewer save without a record has no hands: HRC finds no strategy for any combo.
        if let Some(count) = tree.buckets(node) {
            let bucket = buckets(street, actor)?;
            let values = tree.values(node)?;
            let dead = hand.boards[street];
            let table = combos();
            for combo in 0..NUM_COMBOS {
                if table.cards[combo] & dead != 0 || bucket[combo] < 0 {
                    continue;
                }
                let b = bucket[combo] as usize;
                if b >= count {
                    return Err("the abstraction has more buckets than the node".into());
                }
                let mut o = vec![
                    member("weight", rounded(weight[combo], 10000.0)),
                    member("played", played(b)),
                ];
                if let Some(values) = &values {
                    o.push(member("evs", evs(&values[b])));
                }
                hands.push((cards_to_string(table.cards[combo]), Gson::Obj(o)));
            }
        }
    }
    out.push(member("hands", Gson::Obj(hands)));
    Ok(Some(Gson::Obj(out)))
}

/// `equity.json`; `None` for a chip-EV hand.
fn equity_document(hand: &Hand, factor: f64) -> Result<Option<Gson>, String> {
    let tree = hand.tree;
    let payouts = match tree.model() {
        EquityModel::ChipEv { .. } => return Ok(None),
        EquityModel::Milestone { .. } => {
            return Err("HRC's JSON export has no milestone satellites".into())
        }
        EquityModel::Icm { payouts, .. }
        | EquityModel::MttIcm { payouts, .. }
        | EquityModel::Fgs { payouts, .. } => payouts,
        EquityModel::Continuation { .. } => {
            return Err("HRC's JSON export has no continuation model".into())
        }
    };
    let n = tree.setup().players();
    if hand.pre_hand.len() < n {
        return Err("the hand has no equities before the hand".into());
    }
    // Both factors are single-precision numbers in HRC.
    let float = |x: f64| Gson::Raw(float_to_string(x as f32));
    let mut out = vec![
        member(
            "equityUnit",
            Gson::Str(
                if regular_prizes(hand) {
                    "REGULAR_PRIZE_PERCENT"
                } else {
                    "TABLE_EQUITY_PERCENT"
                }
                .into(),
            ),
        ),
        member(
            "conversionFactors",
            Gson::Obj(vec![
                member("toUSD", float(1.0 / factor)),
                member(
                    "toRegularPrizePercent",
                    float(100.0 / factor / stream_sum(payouts)),
                ),
            ]),
        ),
        member(
            "preHandEquity",
            Gson::Arr(
                hand.pre_hand[..n]
                    .iter()
                    .map(|&x| rounded(x * factor, 100000.0))
                    .collect(),
            ),
        ),
    ];
    let bubble = theta_preflop::bubble::bubble_factors(tree.setup(), tree.model())?;
    let rows = bubble.iter().map(|row| {
        Gson::Arr(
            row.iter()
                .map(|&x| Gson::Double(jmath::round(1000.0 * x) as f64 / 1000.0))
                .collect(),
        )
    });
    out.push(member("bubbleFactors", Gson::Arr(rows.collect())));
    Ok(Some(Gson::Obj(out)))
}

/// The entries of the archive (`JsonExportDialog.m153_a`), name and text:
/// `settings.json`, `equity.json` unless the hand is chip EV, and
/// `nodes/N.json` for the `N`-th of `nodes`. `pretty` is the dialog's
/// "PrettyPrint JSON".
pub fn files(
    hand: &Hand,
    nodes: &[usize],
    pretty: bool,
    buckets: &mut BucketsOf,
) -> Result<Vec<(String, String)>, String> {
    let write = |document: &Gson| {
        if pretty {
            document.pretty()
        } else {
            document.compact()
        }
    };
    let mut ids: Vec<(usize, usize)> = Vec::new();
    for &node in nodes {
        if !ids.iter().any(|&(n, _)| n == node) {
            ids.push((node, ids.len()));
        }
    }
    let (factor, _) = unit_factor(hand);
    let mut out = vec![(
        "settings.json".to_string(),
        write(&parse_gson(hand.settings)?),
    )];
    if !compat::hrc() {
        // HRC writes a decision after the flop without the board cards of its street as `null`.
        for &(node, _) in &ids {
            if let Some((_, street, _)) = hand.tree.decision(node) {
                if street > 0 && hand.boards.len() <= street {
                    return Err(format!(
                        "decision {} is on the {} and needs board cards up to that street (board)",
                        theta_preflop::betting::format_path(hand.tree.path(node)),
                        ["preflop", "flop", "turn", "river"][street.min(3)]
                    ));
                }
            }
        }
    }
    if let Some(equity) = equity_document(hand, factor)? {
        out.push(("equity.json".to_string(), write(&equity)));
    }
    for &(node, id) in &ids {
        let text = match node_document(hand, node, &ids, factor, buckets)? {
            Some(document) => write(&document),
            None => "null".to_string(),
        };
        out.push((format!("nodes/{id}.json"), text));
    }
    Ok(out)
}

/// The dialog's plain-text format (`JsonExportDialog.m152_a`): one line per
/// action that is not a fold, indented by its depth, with the action's
/// letter, its amount in big blinds, the seat and the range that takes it;
/// below every preflop decision the filter lets through, folds last.
pub fn text(hand: &Hand, scope: &Scope, threshold: f64) -> Result<String, String> {
    check_scope(hand, scope)?;
    let tree = hand.tree;
    let parents = parents(tree);
    let setup = tree.setup();
    let names = hrc_names(setup.players(), setup.skip_sb)
        .ok_or("HRC has no seat names for this many players")?;
    let mut out = String::new();
    // Nodes still to visit, last first.
    let mut stack = vec![0usize];
    while let Some(node) = stack.pop() {
        if let Some((parent, action)) = parents[node] {
            let a = tree.edge(node);
            if a.kind != ActionKind::Fold {
                for _ in 1..depth_of(tree, &parents, node) {
                    out.push('\t');
                }
                let (actor, street, _) = tree.decision(parent).expect("a parent is a decision");
                let range = if street == 0 && tree.buckets(parent) == Some(NUM_CLASSES) {
                    let reach = tree.reach_classes(parent, actor)?;
                    let mut range: Range = [0.0; NUM_CLASSES];
                    for (class, s) in tree
                        .action_strategy(parent, action)?
                        .into_iter()
                        .enumerate()
                    {
                        range[class] = (s * reach[class]) as f32;
                    }
                    range
                } else {
                    return Err("the text format lists ranges per hand class, which only decisions before the flop have".into());
                };
                out.push_str(&format!(
                    "{}\t{}\t{}\t{}\n",
                    kind_letter(a.kind),
                    double_to_string(a.amount as f64 / setup.big_blind as f64),
                    names[usize::from(a.player)],
                    format_range(&range)
                ));
            }
        }
        if !passes(hand, &parents, scope, threshold, node)? {
            continue;
        }
        let (_, street, children) = tree
            .decision(node)
            .expect("the filter passes decisions only");
        if street > 0 {
            continue;
        }
        let fold = |&&child: &&usize| tree.edge(child).kind == ActionKind::Fold;
        // Pushed in reverse: the actions that are not folds come off the stack first, in order.
        stack.extend(children.iter().filter(fold).rev());
        stack.extend(children.iter().filter(|c| !fold(c)).rev());
    }
    Ok(out)
}

/// A JSON text as Gson's `JsonParser` holds it and writes it again: numbers
/// keep their spelling, object members that are `null` are left out (Gson
/// does not write them), and of two members with the same name the last
/// value stays in the first one's place.
pub fn parse_gson(text: &str) -> Result<Gson, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let value = parse_value(&chars, &mut at)?.unwrap_or(Gson::Raw("null".into()));
    skip_space(&chars, &mut at);
    if at != chars.len() {
        return Err(format!("JSON: unexpected text at character {at}"));
    }
    Ok(value)
}

fn skip_space(chars: &[char], at: &mut usize) {
    while chars.get(*at).is_some_and(|c| c.is_whitespace()) {
        *at += 1;
    }
}

fn parse_string(chars: &[char], at: &mut usize) -> Result<String, String> {
    let mut out = String::new();
    *at += 1;
    loop {
        let c = *chars.get(*at).ok_or("JSON: unterminated string")?;
        *at += 1;
        match c {
            '"' => return Ok(out),
            '\\' => {
                let e = *chars.get(*at).ok_or("JSON: unterminated string")?;
                *at += 1;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'u' => {
                        let unit = |at: &mut usize| -> Result<u32, String> {
                            let hex: String = chars
                                .get(*at..*at + 4)
                                .ok_or("JSON: bad \\u escape")?
                                .iter()
                                .collect();
                            *at += 4;
                            u32::from_str_radix(&hex, 16)
                                .map_err(|_| "JSON: bad \\u escape".to_string())
                        };
                        let mut code = unit(at)?;
                        if (0xd800..0xdc00).contains(&code)
                            && chars.get(*at) == Some(&'\\')
                            && chars.get(*at + 1) == Some(&'u')
                        {
                            *at += 2;
                            let low = unit(at)?;
                            code = 0x10000
                                + ((code - 0xd800) << 10)
                                + (low.wrapping_sub(0xdc00) & 0x3ff);
                        }
                        out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                    }
                    other => out.push(other),
                }
            }
            c => out.push(c),
        }
    }
}

/// `None` for `null`.
fn parse_value(chars: &[char], at: &mut usize) -> Result<Option<Gson>, String> {
    skip_space(chars, at);
    match chars.get(*at) {
        None => Err("JSON: unexpected end".into()),
        Some('"') => Ok(Some(Gson::Str(parse_string(chars, at)?))),
        Some('[') => {
            *at += 1;
            let mut items = Vec::new();
            loop {
                skip_space(chars, at);
                if chars.get(*at) == Some(&']') {
                    *at += 1;
                    return Ok(Some(Gson::Arr(items)));
                }
                if !items.is_empty() {
                    if chars.get(*at) != Some(&',') {
                        return Err(format!("JSON: expected , at character {at}"));
                    }
                    *at += 1;
                }
                items.push(parse_value(chars, at)?.unwrap_or(Gson::Raw("null".into())));
            }
        }
        Some('{') => {
            *at += 1;
            // A member that is null keeps its place for a later value of the same name.
            let mut members: Vec<(String, Option<Gson>)> = Vec::new();
            loop {
                skip_space(chars, at);
                if chars.get(*at) == Some(&'}') {
                    *at += 1;
                    return Ok(Some(Gson::Obj(
                        members
                            .into_iter()
                            .filter_map(|(k, v)| Some((k, v?)))
                            .collect(),
                    )));
                }
                if !members.is_empty() {
                    if chars.get(*at) != Some(&',') {
                        return Err(format!("JSON: expected , at character {at}"));
                    }
                    *at += 1;
                    skip_space(chars, at);
                }
                if chars.get(*at) != Some(&'"') {
                    return Err(format!("JSON: expected a name at character {at}"));
                }
                let name = parse_string(chars, at)?;
                skip_space(chars, at);
                if chars.get(*at) != Some(&':') {
                    return Err(format!("JSON: expected : at character {at}"));
                }
                *at += 1;
                let value = parse_value(chars, at)?;
                match members.iter_mut().find(|(k, _)| *k == name) {
                    Some(member) => member.1 = value,
                    None => members.push((name, value)),
                }
            }
        }
        Some(_) => {
            let start = *at;
            while chars
                .get(*at)
                .is_some_and(|c| !c.is_whitespace() && !",]}:".contains(*c))
            {
                *at += 1;
            }
            let word: String = chars[start..*at].iter().collect();
            Ok(match word.as_str() {
                "null" => None,
                "true" | "false" => Some(Gson::Raw(word)),
                // Gson's lenient reader takes a bare word that is no number for a string.
                _ if word.parse::<f64>().is_err() || word.contains(['N', 'i', 'I']) => {
                    Some(Gson::Str(word))
                }
                _ => Some(Gson::Raw(word)),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_keep_their_numbers() {
        let text = r#"{"a": 1.50, "b": null, "c": [null, 1E-4, true], "d": "x<y", "a": 2, "e": {}, "f": NaN}"#;
        let g = parse_gson(text).unwrap();
        // Gson escapes `<` (its HTML-safe default).
        let escaped = format!("x{}u003cy", '\\');
        assert_eq!(
            g.compact(),
            format!(r#"{{"a":2,"c":[null,1E-4,true],"d":"{escaped}","e":{{}},"f":"NaN"}}"#)
        );
        assert_eq!(g.pretty(), "{\n  \"a\": 2,\n  \"c\": [\n    null,\n    1E-4,\n    true\n  ],\n  \"d\": \"x\\u003cy\",\n  \"e\": {},\n  \"f\": \"NaN\"\n}");
    }
}
