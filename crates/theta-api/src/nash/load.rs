//! The `load` operation: a saved hand, shown and optionally solved further.

use serde::Serialize;
use super::*;
use theta_save::inputs::Method;

/// Arguments of the `load` operation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadArgs {
    pub(super) path: String,
    #[serde(default)]
    pub(super) iterations: u64,
    /// Deal until the hand has settled, instead of a number of deals.
    #[serde(default)]
    pub(super) until_settled: bool,
    #[serde(default)]
    pub(super) threads: usize,
    #[serde(default)]
    /// None: as the file's hand was sampled, else HRC's default.
    pub(super) sampling: Option<SamplingArg>,
    /// Boards each showdown is valued over (as for `nash`); None: as the file says, else the default.
    #[serde(default)]
    pub(super) runouts: Option<u32>,
    #[serde(default)]
    pub(super) rng_state: Option<[u64; 4]>,
    /// None: a hand of the enumerated engine goes on with its own, one of the Monte Carlo engine too ([`LoadArgs::keep_method`]).
    #[serde(default)]
    pub(super) seed: Option<u64>,
    #[serde(default)]
    pub(super) full: bool,
    #[serde(default)]
    pub(super) save: Option<String>,
    /// Return the file as it is instead of a solver's view of it.
    #[serde(default)]
    pub(super) raw: bool,
    /// Before any sampling: HRC's Reset Strategies (`sums`) or Reset Regret (`all`).
    #[serde(default)]
    pub(super) reset: ResetArg,
    /// More about every decision: `evs`, `reach`, `locks`.
    #[serde(default)]
    pub(super) detail: Vec<detail::DetailArg>,
    /// Show the results in one of HRC's display units.
    #[serde(default)]
    pub(super) display: Option<String>,
    /// Only these decisions of the tree in the result (`selection`).
    #[serde(default)]
    pub(super) nodes: Option<selection::NodesArg>,
    /// What is done to the hand after its first run.
    #[serde(default)]
    pub(super) steps: Vec<session::Step>,
    /// A postflop calculation: later board cards to show its strategies on.
    #[serde(default)]
    pub(super) runout: Option<String>,
    /// Return this node only, read through the file's index.
    #[serde(default)]
    pub(super) node: Option<usize>,
    /// With `nodes`: read only the decisions shown, through the file's index.
    #[serde(default)]
    pub(super) lazy: bool,
    /// After the sampling, give a decision a new action with a tree below it.
    #[serde(default)]
    pub(super) add_branch: Option<branch::AddBranchArgs>,
    /// Then sample below one decision only.
    #[serde(default)]
    pub(super) solve_branch: Option<branch::SolveBranchArgs>,
    /// Then deals aimed at rare spots.
    #[serde(default)]
    pub(super) rare_spots: Option<rarespots::RareSpotsArg>,
    /// Stop sampling once HRC's convergence indicator is below this.
    #[serde(default)]
    pub(super) target_ci: Option<f64>,
    /// Deals between two estimates of the indicator (0: every 15 seconds).
    #[serde(default)]
    pub(super) ci_interval: u64,
    /// Also write a viewer save (`.hrcv`) to this file.
    #[serde(default)]
    pub(super) save_viewer: Option<String>,
    /// Export a preflop decision's range as HRC's range view does.
    #[serde(default)]
    pub(super) export: Option<crate::library::ExportArgs>,
}



impl LoadArgs {
    /// What only a hand of the Monte Carlo engine takes is refused for one of the enumerated engine, by its name.
    pub(super) fn refuse_monte_carlo(&self) -> Result<(), String> {
        let given = [
            ("sampling", self.sampling.is_some()), ("runouts", self.runouts.is_some()), ("rng_state", self.rng_state.is_some()), ("reset", self.reset != ResetArg::None),
            ("runout", self.runout.is_some()), ("add_branch", self.add_branch.is_some()), ("solve_branch", self.solve_branch.is_some()), ("rare_spots", self.rare_spots.is_some()), ("target_ci", self.target_ci.is_some()),
            ("until_settled", self.until_settled),
            ("save_viewer", self.save_viewer.is_some()),
        ];
        match given.iter().find(|g| g.1) {
            Some((name, _)) => Err(format!("{name}: for hands of the monte_carlo engine; this file is of the enumerated engine (every deal counted)")),
            None => Ok(()),
        }
    }

    /// The options of the run `load` does; `pre_hand` is the file's equity before the hand.
    /// Takes what it needs: the sampling, the reset and the runout stay.
    pub(super) fn options(&mut self, pre_hand: Vec<f64>) -> Result<McOptions, String> {
        if self.until_settled && (self.iterations > 0 || self.target_ci.is_some()) {
            return Err("until_settled deals as many hands as it takes: leave iterations and target_ci out".into());
        }
        let more = branch::MoreOptions::new(self.add_branch.take(), self.solve_branch.take(), self.target_ci, self.ci_interval, self.save_viewer.take(), None)?;
        Ok(McOptions {
            device: None,
            until: if self.until_settled { Until::Settled } else { more.until(self.iterations) },
            threads: self.threads,
            memory_mb: None,
            sampling: self.sampling.unwrap_or_default(),
            runouts: self.runouts,
            rng_state: self.rng_state,
            seed: self.seed.unwrap_or_else(default_seed),
            max_active: None,
            check: CheckRules::default(),
            full: self.full,
            save: self.save.take(),
            abstraction: AbstractionArg::Unset,
            locks: Vec::new(),
            frequency_locks: Vec::new(),
            lock_after: 0,
            reset: ResetArg::None,
            subtree: None,
            more,
            rare_spots: self.rare_spots.take(),
            export: self.export.take(),
            estimate_only: None,
            view: detail::ViewOptions {
                detail: std::mem::take(&mut self.detail),
                display: self.display.take(),
                nodes: self.nodes.take(),
                pre_hand: Some(pre_hand),
                steps: std::mem::take(&mut self.steps),
            },
            realize: None,
        })
    }
}

/// The `load` operation: a saved hand, shown and optionally solved further.
pub fn load(a: LoadArgs) -> Result<Output, String> {
    use theta_save::{Body, Save};
    let _building = crate::control::building();
    if exact::is_one(&a.path) {
        return exact::load(a);
    }
    if let Some(id) = a.node {
        return branch::one_node(&a.path, id);
    }
    if a.lazy {
        let file = lazy::open(&a)?;
        let mut a = a;
        let options = a.options(file.before())?;
        return lazy::view(file, &options);
    }
    let save = Save::read_file(&a.path)?;
    if a.raw {
        let nodes: Vec<Value> = save
            .nodes
            .iter()
            .map(|node| {
                let actions = format_path(&node.actions);
                match &node.body {
                    Body::Decision { street, player, children, data } => json!({
                        "type": "decision", "parent": node.parent, "actions": actions, "street": street,
                        "player": player, "children": children,
                        "data": data.as_ref().map(|d| json!({
                            "kind": d.kind, "buckets": d.buckets, "values": d.values,
                            "locked": d.locked.iter().map(|(action, f)| json!({"action": action, "frequencies": f})).collect::<Vec<_>>(),
                        })),
                    }),
                    Body::End { data, street } => {
                        let mut end = json!({ "type": "end", "parent": node.parent, "actions": actions,
                        "data": data.as_ref().map(|d| json!({"rows": d.rows, "values": d.values})),
                        });
                        // (HRC's files do not say it.)
                        if let Some(street) = street {
                            end["street"] = json!(street);
                        }
                        end
                    }
                }
            })
            .collect();
        let text = format!("{} nodes
{}", nodes.len(), serde_json::to_string_pretty(&theta_save::inputs::without_ours(&save.settings)).unwrap_or_default());
        return Ok(Output { json: json!({"settings": save.settings, "state": save.state, "nodes": nodes}), text });
    }
    let mut a = a;
    a.keep_method(Method::among(&save.settings)?);
    let options = a.options(save.before())?;
    if !save.is_complete() {
        return branch::view(&save, &options);
    }
    let (abstraction, set) = abstraction_of(&save.settings)?;
    let (mut solver, told) = save.solver_told(abstraction, mc_sampling(a.sampling.unwrap_or_default()), mc_rng(&options)?).map_err(|e| format!("{}: {e}", a.path))?;
    refuse_strategies(&options, a.reset, &solver)?;
    if options.samples() {
        realize::refuse_without_flop_values(&save.settings)?;
    }
    // `SampleDealsJob`: the resets come before any sampling.
    session::reset_all(&mut solver, a.reset);
    solver.set_rng(mc_rng_again(&options, &solver)?);
    let view = match (set, solver.subtree()) {
        (Some(set), Some(subtree)) => Some(SubtreeView::new(set, subtree, a.runout.as_deref())?),
        _ => None,
    };
    let nodelocks = nodelocks_of(&solver);
    // Until something is sampled now, what the file's last run found is the best there is.
    let earlier = save.after();
    let mut out = finish_monte_carlo(&options, solver, save.settings.clone(), Some(earlier), view.as_ref())?;
    out.json["settings"] = theta_save::inputs::without_ours(&save.settings);
    out.json["file_info"] = save.notes.told();
    if !told.is_empty() {
        out.json["file_info"]["notes"] = json!(told);
    }
    if !nodelocks.is_empty() {
        let at = |l: &Nodelocked| format!("{} ({})", l.path, l.seat.as_deref().unwrap_or(""));
        out.text += &format!("\nnodelocked in the file: {}", nodelocks.iter().map(at).collect::<Vec<_>>().join("; "));
        out.json["file_info"]["nodelocks"] = json!(nodelocks);
    }
    Ok(out)
}

/// A decision that does not play its solved strategy.
#[derive(Serialize)]
struct Nodelocked {
    path: String,
    seat: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ranges: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frequencies: Option<Vec<Asked>>,
}

#[derive(Serialize)]
struct Asked {
    action: String,
    frequency: Option<f64>,
}

/// The decisions of a file that do not play their solved strategy: per decision the actions with a nodelocked range, and the frequencies
/// asked of its actions (a frequency lock; null: left to the solve). Without it a hand with such a decision looked like any other.
fn nodelocks_of(solver: &theta_preflop::mc::McSolver) -> Vec<Nodelocked> {
    let seats = seats_of(&solver.setup);
    let of = |(i, node): (usize, &theta_preflop::mc::Node)| {
        let d = node.decision()?;
        let actions: Vec<String> = d.children.iter().enumerate().filter(|(a, _)| d.locked(*a).is_some()).map(|(_, &c)| last_action(&solver.nodes[c].path_string())).collect();
        let targets = d.targets().map(|t| t.iter().map(|t| t.0).collect::<Vec<_>>()).filter(|t| t.iter().any(Option::is_some));
        if actions.is_empty() && targets.is_none() {
            return None;
        }
        let asked = |t: Vec<Option<f64>>| d.children.iter().zip(t).map(|(&c, t)| Asked { action: last_action(&solver.nodes[c].path_string()), frequency: t.map(|t| (t * 1e6).round() / 1e6) }).collect();
        Some(Nodelocked { path: solver.nodes[i].path_string(), seat: seats.get(d.actor).cloned(), ranges: actions, frequencies: targets.map(asked) })
    };
    solver.nodes.iter().enumerate().filter_map(of).collect()
}

/// "[F, R 2.2]" -> "R 2.2".
fn last_action(path: &str) -> String {
    path.trim_matches(['[', ']']).rsplit(", ").next().unwrap_or("").to_string()
}

impl LoadArgs {
    /// A hand is sampled on as it was, unless the call says how.
    pub(super) fn keep_method(&mut self, method: Option<Method>) {
        let Some(method) = method else { return };
        let (sampling, boards) = method_of(&method);
        self.sampling = self.sampling.or(sampling);
        self.runouts = self.runouts.or(boards);
        self.seed = self.seed.or(Some(method.seed));
    }
}

/// The sampling and the boards per showdown a file names.
pub(super) fn method_of(method: &Method) -> (Option<SamplingArg>, Option<u32>) {
    let boards = Some(method.boards_per_showdown).filter(|n| (1..=MOST_RUNOUTS).contains(n));
    (serde_json::from_value(json!(method.sampling)).ok(), boards)
}

/// More boards than anyone asks for: a file's number above it is not taken.
const MOST_RUNOUTS: u32 = 1000;

/// A hand saved small has no regrets to deal on from; from the start (`reset: all`) it can be solved.
pub(super) fn refuse_strategies(a: &McOptions, reset: ResetArg, solver: &theta_preflop::mc::McSolver) -> Result<(), String> {
    match a.samples() && reset != ResetArg::All {
        true => solver.notes.may_solve_on("reset \"all\" solves the hand again from the start").map_err(String::from),
        false => Ok(()),
    }
}

/// The generator of a call on a hand that was sampled before (`load`, a run of a live session), once its resets are done:
/// `rng_state` as given, else from the seed and what the hand has learnt, so the same seed deals new hands.
pub(super) fn mc_rng_again(a: &McOptions, solver: &theta_preflop::mc::McSolver) -> Result<theta_preflop::mc::Rng, String> {
    match a.rng_state {
        Some(_) => mc_rng(a),
        None => Ok(solver.call_rng(a.seed)),
    }
}
