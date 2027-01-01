//! A viewer save (`.hrcv`) as a tree the exports can read: HRC's "Export to
//! JSON" and "Pio export" also run on a hand opened in its viewer
//! (`ViewerHandEditorInput`, a tree of `SavedDecisionNode`s).
//!
//! A viewer save has the strategies of its first street only and ends one
//! street further: the first decisions of the street after that are listed
//! without children. What an export needs beyond that is missing; HRC ends
//! in a `NullPointerException` there and this returns an error.

use crate::nash::saved_line;
use theta_preflop::betting::{format_path, Action, HandSetup};
use theta_preflop::cards::CardSet;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::mc::{Decision, Subtree};
use theta_preflop::nash::{EquityModel, Valuation};
use theta_preflop::spot::SpotTree;
use theta_library::archive::{BucketsOf, ExportTree};
use theta_library::export::RangeTree;
use theta_save::{Body, Save};

pub(crate) struct ViewerTree<'a> {
    save: &'a Save,
    setup: HandSetup,
    valuation: Valuation,
    /// All actions from the start of the hand, per node of the file.
    paths: Vec<Vec<Action>>,
    /// The children of each decision; none where the file ends.
    children: Vec<Vec<usize>>,
    /// The decisions that have a record, as the viewer builds them.
    decisions: Vec<Option<Decision>>,
    /// Board and ranges of a postflop calculation.
    own: Option<Subtree>,
    /// The decisions in the order a walk from the root meets them.
    order: Vec<usize>,
}

impl<'a> ViewerTree<'a> {
    pub(crate) fn new(save: &'a Save) -> Result<Self, String> {
        let (setup, model) = theta_hrc::settings::hand_of(&save.settings)?;
        save.check_rows(setup.players())?;
        let own = theta_hrc::settings::subtree_of(&save.settings, setup.players())?;
        let valuation = Valuation::new(model, &setup)?;
        let count = save.nodes.len();
        let mut paths = vec![Vec::new(); count];
        let mut children = vec![Vec::new(); count];
        let mut decisions: Vec<Option<Decision>> = (0..count).map(|_| None).collect();
        let mut order = Vec::new();
        let mut stack = vec![(0usize, Vec::new())];
        while let Some((id, mut path)) = stack.pop() {
            let Some(node) = save.nodes.get(id) else { return Err(format!("the file has no node {id}")) };
            path.extend(&node.actions);
            if let Body::Decision { street, player, children: listed, data } = &node.body {
                order.push(id);
                // HRC shows a decision with a child the file leaves out as one without actions.
                if let Some(all) = listed.iter().copied().collect::<Option<Vec<usize>>>() {
                    for &child in all.iter().rev() {
                        stack.push((child, path.clone()));
                    }
                    if let Some(data) = data {
                        let values: Vec<f64> = data.values.iter().map(|&v| f64::from(v)).collect();
                        let locked: Vec<(usize, Vec<f64>)> =
                            data.locked.iter().map(|(a, f)| (*a, f.iter().map(|&x| f64::from(x)).collect())).collect();
                        let decision =
                            Decision::from_saved(usize::from(*player), usize::from(*street), all.clone(), data.kind, &values, &locked)
                                .map_err(|e| format!("after {}: {e}", format_path(&path)))?;
                        decisions[id] = Some(decision);
                    }
                    children[id] = all;
                }
            }
            paths[id] = path;
        }
        Ok(ViewerTree { save, setup, valuation, paths, children, decisions, own, order })
    }

    /// The decision a text names: its position among the decisions in the
    /// order they are listed, or its path; the first one if empty.
    pub(crate) fn decision_named(&self, text: &str) -> Result<usize, String> {
        let text = text.trim();
        let normal = |path: &str| path.trim().trim_start_matches('[').trim_end_matches(']').replace(' ', "");
        match text.parse::<usize>() {
            Ok(index) => self.order.get(index).copied().ok_or_else(|| format!("there are only {} decisions", self.order.len())),
            Err(_) if text.is_empty() => Ok(0),
            Err(_) => self
                .order
                .iter()
                .copied()
                .find(|&id| normal(&format_path(&self.paths[id])) == normal(text))
                .ok_or_else(|| format!("no decision is reached by \"{text}\"")),
        }
    }

    /// The board of a postflop calculation, as cumulative card sets.
    pub(crate) fn own_boards(&self) -> Option<&[CardSet]> {
        self.own.as_ref().map(|s| &s.boards[..])
    }

    fn shape(&self, node: usize) -> Option<(usize, usize, &[usize])> {
        match &self.save.nodes[node].body {
            Body::Decision { street, player, .. } => Some((usize::from(*player), usize::from(*street), &self.children[node][..])),
            Body::End { .. } => None,
        }
    }
}

/// The viewer's range views (`ViewerActionRange` on `SavedDecisionNode`): a decision with a
/// record answers from the `McDecisionNode` read from it, as a decision of a calculation does.
impl RangeTree for ViewerTree<'_> {
    fn stored(&self, node: usize) -> Option<&Decision> {
        self.decisions.get(node)?.as_ref()
    }
    fn class_reach(&self, node: usize, player: usize) -> Result<Vec<f64>, String> {
        saved_line::reach_classes(self.save, &saved_line::line_to(self.save, node)?, player)
    }
    fn combo_reach(&self, node: usize, player: usize, boards: &[CardSet], buckets: &mut BucketsOf) -> Result<Vec<f64>, String> {
        let line = saved_line::line_to(self.save, node)?;
        saved_line::reach_combos(self.save, &line, node, player, boards, self.own.as_ref(), buckets)
    }
}

impl ViewerTree<'_> {
    /// The hand for the range export (`export` of `load`): the decisions in the order `load`
    /// lists them, shown in `unit`.
    pub(crate) fn range_nodes(&self, unit: theta_library::units::Unit) -> crate::library::RangeNodes<'_> {
        crate::library::RangeNodes {
            tree: self,
            decisions: self.order.iter().map(|&id| (id, format_path(&self.paths[id]))).collect(),
            edge: Box::new(|node, action| format_path(&self.save.nodes[self.children[node][action]].actions)),
            unit,
            own: self.own.as_ref().map(|s| s.boards.clone()),
        }
    }

    /// Whether the file is a postflop calculation.
    pub(crate) fn is_subtree(&self) -> bool {
        self.own.is_some()
    }
}

impl ExportTree for ViewerTree<'_> {
    fn setup(&self) -> &HandSetup {
        &self.setup
    }
    fn model(&self) -> &EquityModel {
        &self.valuation.model
    }
    fn node_count(&self) -> usize {
        self.save.nodes.len()
    }
    fn path(&self, node: usize) -> &[Action] {
        &self.paths[node]
    }
    fn edge(&self, node: usize) -> &Action {
        &self.save.nodes[node].actions[0]
    }
    fn decision(&self, node: usize) -> Option<(usize, usize, &[usize])> {
        self.shape(node)
    }
    fn buckets(&self, node: usize) -> Option<usize> {
        self.decisions[node].as_ref().map(Decision::buckets)
    }
    fn played(&self, node: usize, bucket: usize) -> Vec<f64> {
        self.decisions[node].as_ref().expect("a decision with a record").shown(bucket, self.setup.compat)
    }
    fn values(&self, node: usize) -> Result<Option<Vec<Vec<f64>>>, String> {
        let d = self.decisions[node].as_ref().ok_or("the file has no strategies for this decision")?;
        Ok((0..d.buckets()).map(|bucket| d.action_values(bucket)).collect())
    }
    fn node_average(&self, node: usize) -> Option<Vec<f64>> {
        self.decisions[node].as_ref()?.node_average()
    }
    fn filter_without_average(&self) -> bool {
        true
    }
    fn reach_classes(&self, node: usize, player: usize) -> Result<Vec<f64>, String> {
        saved_line::reach_classes(self.save, &saved_line::line_to(self.save, node)?, player)
    }
    fn reach_combos(&self, node: usize, player: usize, boards: &[CardSet], buckets: &mut BucketsOf) -> Result<Vec<f64>, String> {
        let line = saved_line::line_to(self.save, node)?;
        saved_line::reach_combos(self.save, &line, node, player, boards, self.own.as_ref(), buckets)
    }
}

impl SpotTree for ViewerTree<'_> {
    fn setup(&self) -> &HandSetup {
        &self.setup
    }
    fn valuation(&self) -> &Valuation {
        &self.valuation
    }
    fn node_count(&self) -> usize {
        self.save.nodes.len()
    }
    fn path(&self, node: usize) -> &[Action] {
        &self.paths[node]
    }
    fn decision(&self, node: usize) -> Option<(usize, usize, &[usize])> {
        self.shape(node)
    }
    fn strategy(&self, node: usize, action: usize) -> Result<Vec<f64>, String> {
        let d = self.decisions[node].as_ref().ok_or("the file has no strategies for this decision")?;
        if d.street != 0 || d.buckets() != NUM_CLASSES {
            return Err("the export needs preflop strategies per hand class".into());
        }
        Ok((0..NUM_CLASSES).map(|class| theta_preflop::mc::or_nothing(d.shown(class, self.setup.compat)[action])).collect())
    }
}
