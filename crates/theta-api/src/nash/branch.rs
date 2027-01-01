//! What the Monte Carlo operations can do besides sampling a whole tree:
//!
//! * `add_branch` — HRC's "Add or Replace Action" (`js`, `jt`);
//! * `solve_branch` — its "Selected Subtree" sampling (`mn` on an inner node);
//! * `target_ci` — sampling until its convergence indicator is low enough (`mq`);
//! * `save_viewer` and opening viewer saves (`.hrcv`);
//! * the `subtree_from` operation — its "Create Postflop Calculation" from a
//!   decision of a solved hand (`PostflopSetupWizard`, `kq`, `lq`).

use theta_hrc::HrcSave;
use super::*;
use theta_preflop::betting::ActionKind;
use theta_preflop::mc::McSolver;
use theta_save::inputs::without_ours;
use std::rc::Rc;

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct SolveBranchArgs {
    node: Selector,
    iterations: u64,
    /// Before the sampling, from the decision down: HRC's two resets.
    #[serde(default)]
    reset: ResetArg,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddBranchArgs {
    node: Selector,
    /// `F`, `X`, `C`, or `R` with the total raised to in chips.
    pub(super) action: String,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub(super) tree: Option<TreeArgs>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub(super) postflop: Option<PostflopArgs>,
    #[serde(default)]
    max_active: Option<usize>,
    #[serde(default)]
    check_nodes: Option<CheckNodesArg>,
    /// Deals to sample over the whole tree once the branch is in place.
    #[serde(default)]
    iterations: u64,
}

struct AddBranch {
    node: Selector,
    action: String,
    rules: TreeRules,
    postflop: PostflopRules,
    script: Option<Rc<theta_script::ScriptRules>>,
    max_active: Option<usize>,
    /// The policy for a player who may check or raise, on the first street.
    check: Option<CheckNode>,
    check_arg: Option<CheckNodesArg>,
    iterations: u64,
}

/// Why the deals of a `solve_branch` never run on the GPU.
pub(super) const BRANCH_ON_CPU: &str = "the deals of a solve_branch run on the CPU only";

/// See the fields of the same names in the operations' arguments.
pub(super) struct MoreOptions {
    add_branch: Option<AddBranch>,
    solve_branch: Option<SolveBranchArgs>,
    target_ci: Option<f64>,
    ci_interval: u64,
    pub(super) save_viewer: Option<String>,
}

/// The rules a calculation was built with, as defaults for a new branch.
type OwnRules<'a> = (&'a TreeRules, &'a PostflopRules, Option<usize>, CheckRules);

impl MoreOptions {
    /// Whether a branch is added or solved after the main sampling: a part that can fail after
    /// the hand has changed.
    pub(super) fn has_branch(&self) -> bool {
        self.add_branch.is_some() || self.solve_branch.is_some()
    }

    /// Deals of the call's branches.
    pub(super) fn deals(&self) -> u64 {
        self.add_branch.as_ref().map_or(0, |b| b.iterations).saturating_add(self.solve_branch.as_ref().map_or(0, |b| b.iterations))
    }

    /// Whether the call deals below one decision only (the CPU's walk, [`BRANCH_ON_CPU`]).
    pub(super) fn solves_branch(&self) -> bool {
        self.solve_branch.as_ref().is_some_and(|b| b.iterations > 0)
    }

    /// When a sampling of `deals` deals ends: then, or under the call's `target_ci` before.
    pub(super) fn until(&self, deals: u64) -> Until {
        match self.target_ci {
            Some(target) => Until::Indicator { target, interval: self.ci_interval, most: deals },
            None => Until::Deals(deals),
        }
    }

    pub(super) fn new(
        add: Option<AddBranchArgs>,
        solve: Option<SolveBranchArgs>,
        target_ci: Option<f64>,
        ci_interval: u64,
        save_viewer: Option<String>,
        own: Option<OwnRules>,
    ) -> Result<Self, String> {
        if target_ci.is_some_and(|t| !(t > 0.0)) {
            return Err("target_ci must be a positive number".into());
        }
        let add_branch = match add {
            None => None,
            Some(add) => {
                let given = super::caps::of_arguments(
                    add.tree.as_ref().unwrap_or(&TreeArgs::PushFold),
                    add.postflop.as_ref().unwrap_or(&PostflopArgs::Off),
                    Default::default(),
                )?;
                if !given.is_off() {
                    return Err("bet caps belong to the hand: give them in the calculation's tree and postflop, not in add_branch".into());
                }
                let script = match &add.tree {
                    Some(tree) => tree.script_rules()?,
                    None => None,
                };
                let (rules, postflop) = match (&script, add.tree, add.postflop) {
                    (Some(_), _, Some(_)) => return Err("a tree script supplies the postflop rules too: leave \"postflop\" out".into()),
                    (Some(script), _, None) => (script.tree_rules(), script.postflop_rules()),
                    (None, tree, postflop) => (
                        match tree {
                            Some(tree) => tree.into_rules()?,
                            None => own.map_or(TreeRules::PushFold, |o| o.0.clone()),
                        },
                        match postflop {
                            Some(postflop) => postflop.into_rules()?,
                            None => own.map_or(PostflopRules::Off, |o| o.1.clone()),
                        },
                    ),
                };
                Some(AddBranch {
                    node: add.node,
                    action: add.action,
                    rules,
                    postflop,
                    script,
                    max_active: add.max_active.or(own.and_then(|o| o.2)),
                    check: own.filter(|_| add.check_nodes.is_none()).map(|o| o.3 .0[0]),
                    check_arg: add.check_nodes,
                    iterations: add.iterations,
                })
            }
        };
        Ok(MoreOptions { add_branch, solve_branch: solve, target_ci, ci_interval, save_viewer })
    }
}

/// Index of the decision a selector names: its position among the decisions
/// in the order they are listed, or its path.
fn find_decision(solver: &McSolver, selector: &Selector) -> Result<usize, String> {
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    match selector {
        Selector::Index(i) => decisions.get(*i).copied().ok_or_else(|| format!("there are only {} decisions", decisions.len())),
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            decisions
                .iter()
                .copied()
                .find(|&i| strip(&solver.nodes[i].path_string()).replace(' ', "") == wanted)
                .ok_or_else(|| super::amounts::not_found("no decision is reached by", label, decisions.iter().map(|&i| solver.nodes[i].path_string())))
        }
    }
}

/// [`find_decision`] for a selector given as text: a number is the position
/// among the decisions, anything else a path; the first decision if empty.
pub(crate) fn decision_named(solver: &McSolver, text: &str) -> Result<usize, String> {
    let text = text.trim();
    let selector = match text.parse::<usize>() {
        Ok(index) => Selector::Index(index),
        Err(_) if text.is_empty() => Selector::Index(0),
        Err(_) => Selector::Label(text.to_string()),
    };
    find_decision(solver, &selector)
}

/// An amount given to a hand that is already set up, whose chips are counted as they are: one between two steps is refused
/// (HRC mode rounds it, as HRC does).
fn on_grain(name: &str, chips: f64, setup: &theta_preflop::betting::HandSetup) -> Result<(), String> {
    match setup.grain.rounded(chips) {
        Some(kept) if !setup.compat.is_hrc() => Err(format!(
            "{name} of {chips}: this hand is counted in steps of {} chips; the nearest is {kept}. Solve the hand with that size in its call to count it finer",
            setup.grain.smallest()
        )),
        _ => Ok(()),
    }
}

/// `"F"`, `"X"`, `"C"` or `"R500"` (the total raised to, in chips).
fn parse_action(text: &str, setup: &theta_preflop::betting::HandSetup) -> Result<(ActionKind, i64), String> {
    let text = strip(text).trim();
    let bad = || format!("cannot read the action \"{text}\": F, X, C, or R with the amount raised to, like R500");
    let mut chars = text.chars();
    let kind = chars.next().ok_or_else(bad)?.to_ascii_uppercase();
    let rest = chars.as_str().trim();
    match (kind, rest.is_empty()) {
        ('F', true) => Ok((ActionKind::Fold, 0)),
        ('X', true) => Ok((ActionKind::Check, 0)),
        ('C', true) => Ok((ActionKind::Call, 0)),
        ('R', false) => {
            let chips: f64 = rest.parse().map_err(|_| bad())?;
            if !chips.is_finite() || chips <= 0.0 {
                return Err(bad());
            }
            on_grain("the raise", chips, setup)?;
            Ok((ActionKind::Raise, setup.grain.units(chips)))
        }
        _ => Err(bad()),
    }
}

/// The check-node policy of each street for a tree built into `solver`
/// (`qa.a(JsonObject)` returning the policy): `first` before the flop and on
/// the streets whose buckets are numbered per player, none elsewhere.
fn check_rules(solver: &McSolver, first: CheckNode) -> CheckRules {
    let of = |street: usize| if solver.shared_buckets(street) == 0 { first } else { CheckNode::Plain };
    CheckRules([first, of(1), of(2), of(3)])
}

fn apply_add_branch(solver: &mut McSolver, add: &AddBranch) -> Result<(), String> {
    let node = find_decision(solver, &add.node)?;
    let (kind, amount) = parse_action(&add.action, &solver.setup)?;
    let bounty = solver.valuation.model.has_bounty();
    let first = match (add.check, add.check_arg) {
        (Some(first), _) => first,
        (None, Some(arg)) => arg.rules(bounty).0[0],
        (None, None) => CheckRules::app(bounty).0[0],
    };
    let check = check_rules(solver, first);
    let max_active = add.max_active.unwrap_or(solver.setup.players());
    let done = solver.replace_branch(node, kind, amount, max_active, &add.rules, &add.postflop, check);
    // A script that failed has built some other tree: its error comes first.
    super::rules_error(add.script.as_deref())?;
    done.map(|_| ())
}

/// Samples below `root` until it is enough ([`McSolver::sample_until`]),
/// watched by the caller's [`crate::control::Control`] if there is one.
/// Returns the convergence indicator and whether the run was stopped; a failed step (a gpu_only run's) ends it.
fn sample_until(
    solver: &mut McSolver,
    root: usize,
    until: Until,
    threads: Option<usize>,
    phase: &str,
    step: &dyn Fn(&mut McSolver, u64, u64) -> Result<(), String>,
) -> Result<(f64, bool), String> {
    let control = crate::control::current();
    let (setup, learnt_before) = (solver.setup.clone(), theta_preflop::mc::live::deals(solver));
    let mut tell = |p: &theta_preflop::mc::Progress| {
        if let Some(progress) = control.as_ref().and_then(|c| c.progress.as_ref()) {
            let mut said = crate::control::progress_json(p, phase);
            if until == Until::Settled {
                said["until_settled"] = json!(true);
                said["status"] = json!(super::quality::settling(p, learnt_before, &setup));
            }
            progress(&said);
        }
    };
    let mut run = theta_preflop::mc::RunControl { threads: threads.unwrap_or(1), ..Default::default() };
    if let Some(control) = &control {
        run.cancel = Some(control.cancel.clone());
        if control.progress.is_some() {
            run.progress = Some(&mut tell);
        }
    }
    let report = solver.sample_until(root, until, step, &mut run)?;
    Ok((report.ci, report.cancelled))
}

/// Everything after the locks: the sampling of the whole tree, then
/// `add_branch`, then `solve_branch`. Returns the convergence indicator if
/// one was asked for (not a number if nothing was sampled), whether the
/// caller's [`crate::control::Control`] stopped the sampling, and the warnings
/// HRC would have shown on the way.
pub(super) fn sample_more(
    a: &McOptions,
    solver: &mut McSolver,
    sample: &dyn Fn(&mut McSolver, u64) -> Result<(), String>,
) -> Result<(Option<f64>, bool, Vec<Value>), String> {
    let mut warnings = Vec::new();
    let more = &a.more;
    // Each chunk of a run on several threads needs random numbers of its own.
    let chunk_seed = |chunk: u64| a.seed.wrapping_add(chunk.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let watched = crate::control::current().is_some();
    let mut ci = None;
    // (A number of deals that nobody watches is dealt in one go.)
    if !matches!(a.until, Until::Deals(n) if n == 0 || !watched) {
        let step = |solver: &mut McSolver, deals: u64, chunk: u64| {
            solver.sample_deals(deals, mc_threads(a), chunk_seed(chunk))?;
            crate::control::chunk_done(solver);
            Ok(())
        };
        let (found, cancelled) = sample_until(solver, 0, a.until, mc_threads(a), "tree", &step)?;
        ci = more.target_ci.map(|_| found);
        if cancelled {
            return Ok((ci, true, warnings));
        }
    } else {
        sample(solver, a.until.least())?;
    }
    if let Some(add) = &more.add_branch {
        apply_add_branch(solver, add)?;
        sample(solver, add.iterations)?;
    }
    if let Some(branch) = &more.solve_branch {
        let node = find_decision(solver, &branch.node)?;
        if let Some(warning) = rarely_reached(solver, node)? {
            warnings.push(warning);
        }
        solver.evs_are_from_before("dealt below one decision only: the players' EVs are from before; deal over the whole tree");
        session::reset_below(solver, node, branch.reset);
        if more.solves_branch() {
            solver.leave_gpu(BRANCH_ON_CPU.into())?;
        }
        let mut prepared = solver.branch(node)?;
        if let Some(control) = crate::control::current() {
            // Ranges that seldom fit together: a stop is seen in the middle of a chunk too.
            prepared.stop_when(control.stopped());
        }
        let cut_short = std::cell::Cell::new(false);
        let step = |solver: &mut McSolver, deals: u64, chunk: u64| {
            let dealt = match mc_threads(a) {
                None => solver.run_branch(&prepared, deals),
                Some(t) => solver.run_branch_parallel(&prepared, deals, t, chunk_seed(chunk)),
            }?;
            if dealt < deals {
                cut_short.set(true);
            }
            crate::control::chunk_done(solver);
            Ok(())
        };
        if more.target_ci.is_none() {
            // HRC's runner on a branch takes its first snapshot when it is set up, target or
            // not, and that brings the nodes' update counters up to date.
            theta_preflop::mc::Convergence::new(solver, node);
        }
        let (found, cancelled) =
            sample_until(solver, node, more.until(branch.iterations), mc_threads(a), "branch", &step)?;
        if more.target_ci.is_some() {
            ci = Some(found);
        }
        if cancelled || cut_short.get() {
            return Ok((ci, true, warnings));
        }
    }
    Ok((ci, false, warnings))
}

/// The check of HRC's sampling dialog before a run on a selected subtree
/// (`FictitiousplayhandlerHandler2`): a player none of whose hands gets to
/// the decision more than 0.5% of the time makes the line "rarely reached",
/// which HRC asks about and this returns as a warning; if a player's reach
/// over all hands is below 0.0001 the line is "never reached" and refused.
pub(super) fn rarely_reached(solver: &McSolver, node: usize) -> Result<Option<Value>, String> {
    let n = solver.setup.players();
    let line = solver.line_to(node);
    if line.iter().any(|&(parent, _)| solver.nodes[parent].decision().is_some_and(|d| d.street > 0)) {
        return Ok(None);
    }
    let reach: Vec<Vec<f64>> = (0..n).map(|p| solver.reach_classes(node, p)).collect();
    let rare: Vec<usize> = (0..n).filter(|&p| reach[p].iter().cloned().fold(f64::NEG_INFINITY, f64::max) < 0.005).collect();
    if rare.is_empty() {
        return Ok(None);
    }
    let seats = seat_names(n, solver.setup.skip_sb);
    let names: Vec<&str> = rare.iter().map(|&p| seats[p].as_str()).collect();
    let players = names.join(", ");
    if reach.iter().any(|r| theta_library::structure::stream_sum(r) < 1.0e-4) {
        return Err(format!(
            "The selected decision is never reached when applying the current strategies of {players}. If this line is of \
             interest then override previous actions such that this spot is reached."
        ));
    }
    Ok(Some(json!({
        "code": "rarely_reached",
        "players": names,
        "message": format!(
            "The selected decision is rarely ever reached when applying the current strategies of {players}. If this line is \
             of interest then it's recommended to override previous actions such that this spot is reached more frequently."
        ),
    })))
}

/// A number as Java's `String.format("%.nf")` writes it: the shortest
/// decimal form of the double, rounded half up to `decimals` places.
fn java_fixed(value: f64, decimals: usize) -> String {
    let shortest = format!("{value}");
    let (whole, fraction) = shortest.split_once('.').unwrap_or((&shortest, ""));
    if fraction.len() <= decimals {
        return format!("{whole}.{fraction:0<decimals$}");
    }
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes().take(decimals)).map(|b| b - b'0').collect();
    if fraction.as_bytes()[decimals] >= b'5' {
        let mut at = digits.len();
        loop {
            if at == 0 {
                digits.insert(0, 1);
                break;
            }
            at -= 1;
            if digits[at] == 9 {
                digits[at] = 0;
            } else {
                digits[at] += 1;
                break;
            }
        }
    }
    let text: String = digits.iter().map(|d| (d + b'0') as char).collect();
    let (whole, fraction) = text.split_at(text.len() - decimals);
    format!("{whole}.{fraction}")
}

/// 1326 combo weights as HRC's wizard writes them into a postflop
/// calculation (`lz.a(double[], int)`): weights that round to nothing are
/// left out, those that round to 1 have no number.
fn format_combo_range_java(weights: &[f64], decimals: usize) -> String {
    use theta_preflop::cards::cards_to_string;
    let eps = 0.5 * 10f64.powi(-(decimals as i32));
    let table = theta_preflop::hands::combos();
    (0..weights.len())
        .filter(|&i| weights[i] >= eps)
        .map(|i| {
            let name = cards_to_string(table.cards[i]);
            if weights[i] >= 1.0 - eps {
                name
            } else {
                format!("{name}:{}", java_fixed(weights[i], decimals))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Arguments of the `subtree_from` operation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubtreeFromArgs {
    path: String,
    node: Selector,
    board: String,
    #[serde(default = "d_round")]
    round: usize,
    #[serde(default)]
    runout: Option<String>,
    #[serde(default, deserialize_with = "theta_runtime::objects::one")]
    tree: TreeArgs,
    #[serde(default, deserialize_with = "theta_runtime::objects::one")]
    postflop: PostflopArgs,
    #[serde(default)]
    check_nodes: CheckNodesArg,
    #[serde(default)]
    max_active: Option<usize>,
    #[serde(default)]
    abstraction: AbstractionArg,
    #[serde(default)]
    iterations: Option<u64>,
    #[serde(default)]
    threads: usize,
    #[serde(default)]
    sampling: SamplingArg,
    #[serde(default)]
    rng_state: Option<[u64; 4]>,
    #[serde(default = "default_seed")]
    seed: u64,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    save: Option<String>,
    #[serde(default)]
    target_ci: Option<f64>,
    #[serde(default)]
    ci_interval: u64,
    #[serde(default)]
    save_viewer: Option<String>,
}

fn d_round() -> usize {
    2
}

pub fn subtree_from_schema() -> Value {
    let nash = schema();
    let take = |name: &str| nash["properties"][name].clone();
    json!({
        "type": "object",
        "required": ["path", "node", "board", "postflop"],
        "additionalProperties": false,
        "properties": {
            "path": {"type": "string", "description": "A .hrcz file: the solved hand (or postflop calculation) to start from."},
            "node": {
                "type": ["integer", "string"],
                "description": "The decision the new calculation starts at: its position among the decisions (0 = first) \
                                or its path, e.g. \"R250, C\" for the first decision on the flop after a raise and a call. \
                                It must be a decision after the flop; the new calculation covers its street from the \
                                street's first action on, as in HRC."
            },
            "board": {"type": "string", "description": "The board on the decision's street: three cards for a flop decision, four for the turn, five for the river."},
            "round": {
                "type": "integer", "default": 2, "minimum": 1, "maximum": 5,
                "description": "HRC's \"Round Range Weights\": decimals kept of each hand's weight in the ranges copied over; hands that round to 0 are dropped."
            },
            "runout": {"type": "string", "description": "As nash's subtree.runout."},
            "tree": take("tree"),
            "postflop": take("postflop"),
            "check_nodes": take("check_nodes"),
            "max_active": {"type": "integer", "description": "Players allowed in a pot; default: as in the file."},
            "abstraction": take("abstraction"),
            "iterations": {"type": "integer", "default": theta_study::mode::MC_DEALS, "description": "Deals to sample."},
            "threads": take("threads"),
            "sampling": take("sampling"),
            "rng_state": take("rng_state"),
            "seed": take("seed"),
            "full": take("full"),
            "save": take("save"),
            "target_ci": take("target_ci"),
            "ci_interval": take("ci_interval"),
            "save_viewer": take("save_viewer")
        }
    })
}

/// The abstraction of a saved hand, in the form that tells the bucket of
/// every combo on a board; `None` for the stand-in (the hand class).
pub(crate) use theta_hrc::settings::card_groups as bucket_source;

/// The `subtree_from` operation: HRC's "Create Postflop Calculation" on a
/// decision of a saved hand (`PostflopSetupWizard.a()`): the actions before
/// the decision's street become the start of the new calculation and each
/// player's range is the one that reaches the decision on the board given
/// (`lq`), rounded.
pub fn subtree_from(a: SubtreeFromArgs) -> Result<Output, String> {
    let _building = crate::control::building();
    use theta_preflop::betting::Position;
    use theta_preflop::mc::{Rng, Sampling};
    // "live:<id>": the hand of a live session, read where it is.
    let held = crate::live::live_hand(&a.path)?;
    let live = held.as_ref().map(|h| h.read()).transpose()?;
    let save = match &live {
        Some(hand) => hand.header(),
        None => theta_save::Save::read_file(&a.path)?,
    };
    if !(1..=5).contains(&a.round) {
        return Err("round is 1 to 5 decimals".into());
    }
    let set = bucket_source(&save.settings)?;
    let (mut setup, model) = theta_hrc::settings::hand_of(&save.settings)?;
    // Bet caps given here replace the file's.
    for (name, chips) in super::caps::amounts(&a.tree, &a.postflop) {
        on_grain(&name, chips, &setup)?;
    }
    let caps = super::caps::of_arguments(&a.tree, &a.postflop, setup.grain)?;
    if !caps.is_off() {
        setup.caps = caps;
    }
    let n = setup.players();
    let seats = seat_names(n, setup.skip_sb);
    let own = theta_hrc::settings::subtree_of(&save.settings, n)?;
    let check_board = |street: usize| -> Result<Board, String> {
        if street == 0 {
            return Err("the decision is before the flop; choose one on the flop, turn or river".into());
        }
        let board = Board::parse(&a.board)
            .filter(|b| b.streets.len() == street + 1)
            .ok_or_else(|| format!("the decision is on street {street}: give a board of exactly {} cards", street + 2))?;
        if let Some(own) = &own {
            if own.boards.iter().zip(&board.streets).any(|(a, b)| a != b) {
                return Err("the board must continue the board of the calculation in the file".into());
            }
        }
        Ok(board)
    };
    let class = &theta_preflop::hands::combos().class;
    let buckets_on = |board: &Board, street: usize, player: usize| -> Result<Vec<i32>, String> {
        match &set {
            None => Ok(class.iter().map(|&c| i32::from(c)).collect()),
            Some(set) => set
                .combo_buckets(street, &board.streets[..=street], player)?
                .ok_or_else(|| format!("the abstraction has no buckets on street {street}")),
        }
    };
    // The decision, its board, the actions that lead to it and each player's range there.
    let (street, board, path, reach): (usize, Board, Vec<theta_preflop::betting::Action>, Vec<Vec<f64>>) = if save.is_complete() {
        let abstraction = theta_save::setup::buckets(set.as_ref());
        let solver = crate::live::Solved::of(live.as_ref(), || save.solver(abstraction, Sampling::Pruned, Rng::new([1, 2, 3, 4])))?;
        let node = find_decision(&solver, &a.node)?;
        let street = solver.nodes[node].decision().unwrap().street;
        let board = check_board(street)?;
        let mut buckets = |street: usize, player: usize| buckets_on(&board, street, player);
        let reach = (0..n).map(|p| solver.reach_combos(node, p, &board.streets, &mut buckets)).collect::<Result<_, _>>()?;
        (street, board, solver.nodes[node].path.clone(), reach)
    } else {
        // A viewer save: HRC's wizard runs on it too (`PostflopSetupWizard` takes either kind of
        // editor), as far as the file has the strategies the ranges need.
        let decisions = super::saved_line::decisions(&save);
        let decision = super::saved_line::find(&decisions, &a.node)?;
        let board = check_board(decision.street)?;
        let line = super::saved_line::line_to(&save, decision.id)?;
        let mut buckets = |street: usize, player: usize| buckets_on(&board, street, player);
        let reach = (0..n)
            .map(|p| super::saved_line::reach_combos(&save, &line, decision.id, p, &board.streets, own.as_ref(), &mut buckets))
            .collect::<Result<_, _>>()?;
        (decision.street, board, decision.path.clone(), reach)
    };
    let start: Vec<theta_preflop::betting::Action> = path.iter().copied().filter(|action| usize::from(action.street) < street).collect();
    let mut before = Position::new(&setup);
    for &action in &start {
        before = before.replay(action)?;
    }
    let mut players = Vec::with_capacity(n);
    for (p, range) in reach.iter().enumerate() {
        let text = format_combo_range_java(range, a.round);
        // The wizard's check (`PostflopBoardPage`): the rounded range must have a hand on this board.
        let left = theta_preflop::range::parse_combo_range(&text).map(|r| theta_preflop::mc::mask_range(&r, board.cards()));
        if !left.is_some_and(|r| r.iter().sum::<f64>() > 0.0) {
            return Err(format!("this node is never reached: check the ranges of player {p} ({})", seats[p]));
        }
        players.push((!before.state.is_folded(p) && !before.state.is_all_in(p), text));
    }
    let ranges: Vec<String> = players.iter().map(|(_, text)| text.clone()).collect();

    let script = a.tree.script_rules()?;
    let (before, after) = match &script {
        Some(script) => {
            if !matches!(a.postflop, PostflopArgs::Off) {
                return Err("a tree script supplies the postflop rules too: leave \"postflop\" out".into());
            }
            (script.tree_rules(), script.postflop_rules())
        }
        None => (a.tree.into_rules()?, a.postflop.into_rules()?),
    };
    if after == PostflopRules::Off {
        return Err("a postflop calculation needs betting after the flop: give \"postflop\" (or a tree script)".into());
    }
    let max_active =
        a.max_active.or(theta_hrc::settings::players_in_a_pot(&save.settings)?).unwrap_or(n).clamp(2, n);
    let more = MoreOptions::new(None, None, a.target_ci, a.ci_interval, a.save_viewer, None)?;
    let options = McOptions {
        device: None,
        until: more.until(a.iterations.unwrap_or(theta_study::mode::MC_DEALS)),
        threads: a.threads,
        memory_mb: None,
        sampling: a.sampling,
        runouts: None,
        rng_state: a.rng_state,
        seed: a.seed,
        max_active: Some(max_active),
        check: a.check_nodes.rules(model.has_bounty()),
        full: a.full,
        save: a.save,
        abstraction: a.abstraction,
        locks: Vec::new(),
        frequency_locks: Vec::new(),
        lock_after: 0,
        reset: ResetArg::None,
        subtree: None,
        more,
        export: None,
        estimate_only: None,
        view: detail::ViewOptions::default(),
        realize: None,
    };
    let start_text = format_path(&start);
    let rules = theta_save::inputs::Rules { before, after, players_in_a_pot: max_active, check: options.check };
    let called = super::called::Called { setup, model, rules, script, engine: theta_save::inputs::Engine::MonteCarlo, realization: None, typed: vec![] };
    let mut out = run_subtree_given(&options, board, start, players, a.runout.as_deref(), &called)?;
    out.json["start"] = json!(start_text.trim_start_matches('[').trim_end_matches(']'));
    out.json["ranges"] = json!(ranges);
    Ok(out)
}

/// The `load` operation for a file without its whole tree or data (a
/// viewer save): what is there, shown from the stored numbers as HRC's
/// viewer does (`bU`, `qf`). Such a hand cannot be sampled further.
pub(super) fn view(save: &theta_save::Save, a: &McOptions) -> Result<Output, String> {
    use theta_save::Body;
    let more = &a.more;
    if a.until.deals() || a.save.is_some() || more.add_branch.is_some() || more.solve_branch.is_some() || more.save_viewer.is_some() {
        return Err("this is a viewer save: it lacks part of the tree and the equities at its ends, \
                    so it can be looked at but not sampled, changed or saved again"
            .into());
    }
    if !a.view.steps.is_empty() {
        return Err("steps: this is a viewer save, which can be looked at but not changed (HRC's viewer is read-only too)".into());
    }
    let (setup, model) = theta_hrc::settings::hand_of(&save.settings)?;
    let n = setup.players();
    save.check_rows(n)?;
    let seats = seat_names(n, setup.skip_sb);
    let (mut start, mut ev) = (save.before(), save.after());
    // The unit is made from the equities the file has (`CalculationInput.m247_c`).
    let detail = a.view.detail_of(&model, &setup, &start)?;
    detail.convert(&mut start);
    detail.convert(&mut ev);
    // The decisions as the viewer's range views read them, and for a postflop calculation its
    // abstractions and board.
    let tree = if detail.any() || a.export.is_some() { Some(crate::viewed::ViewerTree::new(save)?) } else { None };
    let shown_on = match &tree {
        Some(tree) if tree.is_subtree() && (detail.evs || detail.reach) => match (bucket_source(&save.settings)?, tree.own_boards()) {
            (Some(set), Some(boards)) => Some((set, boards.to_vec())),
            _ => None,
        },
        _ => None,
    };
    let mut text = String::from("viewer save: the first street's strategies, and the lines one street further\n");
    for p in 0..n.min(start.len()).min(ev.len()) {
        text.push_str(&format!("{:<5} start {:>10.4}  ev {:>10.4}  ({:+.4})\n", seats[p], start[p], ev[p], ev[p] - start[p]));
    }
    let subtree = theta_hrc::settings::starts_later(&save.settings)?;
    let configured = theta_hrc::settings::has_card_groups(&save.settings)?;
    let mut nodes = Vec::new();
    // Walk from the root, with the path so far.
    let mut stack = vec![(0usize, Vec::new())];
    while let Some((id, mut path)) = stack.pop() {
        let Some(node) = save.nodes.get(id) else { continue };
        path.extend(&node.actions);
        let Body::Decision { street, player, children, data } = &node.body else { continue };
        let label = format_path(&path);
        let seat = seats.get(usize::from(*player)).cloned().unwrap_or_default();
        text.push_str(&format!("\n{label} {seat} to act\n"));
        let mut value = json!({"path": label, "type": "decision", "player": player, "seat": seat, "street": street});
        if children.iter().any(Option::is_none) {
            // HRC shows such a decision without actions.
            text.push_str("  (the file ends here)\n");
            value["cut"] = json!(true);
            nodes.push(value);
            continue;
        }
        let edges: Vec<&[theta_preflop::betting::Action]> =
            children.iter().map(|c| save.nodes.get(c.unwrap()).map_or(&[][..], |n| &n.actions[..])).collect();
        let mut actions = Vec::new();
        match data {
            Some(data) => {
                let values: Vec<f64> = data.values.iter().map(|&v| f64::from(v)).collect();
                let locked: Vec<(usize, Vec<f64>)> =
                    data.locked.iter().map(|(action, f)| (*action, f.iter().map(|&x| f64::from(x)).collect())).collect();
                let all = children.iter().flatten().copied().collect();
                let d = theta_preflop::mc::Decision::from_saved((*player).into(), (*street).into(), all, data.kind, &values, &locked)
                    .map_err(|e| format!("the node after {label}: {e}"))?;
                let per_bucket: Vec<Vec<f64>> = (0..data.buckets).map(|bucket| d.shown(bucket, setup.compat)).collect();
                // The buckets are hand classes before the flop, and after it with the stand-in abstraction.
                let classes = *street == 0 || (!subtree && !configured && data.buckets == NUM_CLASSES);
                for (i, edge) in edges.iter().enumerate() {
                    let strategy: Vec<f64> = per_bucket.iter().map(|row| row[i]).collect();
                    actions.push(describe(edge, &strategy, classes, a.full, &mut text));
                }
                let unsolved = match classes {
                    true => unsolved::Unsolved::of_classes(&per_bucket, || {
                        let line = super::saved_line::line_to(save, id);
                        let reach = line.and_then(|l| super::saved_line::reach_classes(save, &l, (*player).into()));
                        reach.unwrap_or_else(|_| vec![1.0; NUM_CLASSES])
                    }),
                    false => unsolved::Unsolved::of_buckets(&per_bucket),
                };
                unsolved::Unsolved::say(unsolved, &mut value, &mut text);
                value["visits"] = json!(values.get(theta_preflop::mc::saved_prefix(data.kind, children.len())).copied().unwrap_or(0.0) as u64);
            }
            None => {
                for edge in &edges {
                    let name = format_path(edge);
                    let name = name.trim_start_matches('[').trim_end_matches(']').to_string();
                    text.push_str(&format!("  {name:<8} (no strategy in the file)\n"));
                    // `SavedDecisionNode.m1547_a`: no record, no lock shown.
                    actions.push(if detail.locks { json!({"action": name, "locked": false}) } else { json!({"action": name}) });
                }
            }
        }
        value["actions"] = json!(actions);
        if let (Some(tree), true) = (&tree, data.is_some()) {
            use super::detail::{combo_node, stored_node, Shown};
            let shown = Shown::Viewer { below_root: node.parent.is_some() };
            stored_node(tree, setup.compat, id, &detail, !tree.is_subtree(), shown, &mut value)?;
            if let Some((set, boards)) = shown_on.as_ref().filter(|(_, boards)| boards.len() > usize::from(*street)) {
                combo_node(tree, setup.compat, id, &detail, boards, set, &mut value)?;
            }
        }
        nodes.push(value);
        for child in children.iter().rev().flatten() {
            stack.push((*child, path.clone()));
        }
    }
    let mut json = json!({
        "seats": seats, "start_equity": start, "ev": ev, "engine": "monte_carlo", "viewer": true,
        "nodes": nodes, "settings": without_ours(&save.settings),
    });
    detail.describe(&setup, &mut json);
    super::leafnet::describe(&save.settings, &model, setup.players(), &mut json, &mut text);
    session::say_stale(save.stale(), &mut json, &mut text);
    let quality = super::quality::of_save(save)?;
    if let (Some(export), Some(tree)) = (&a.export, &tree) {
        // `CalculationInput.m247_c`: the equities before the hand are the file's.
        let unit = crate::library::export_unit(&model, setup.big_blind, export.display(), || Ok(save.before()))?;
        json["export"] = crate::library::export_ranges(&tree.range_nodes(unit), export, &save.settings, &quality)?;
    }
    let mut text = text.trim_end().to_string();
    quality.put(&mut json, &mut text);
    Ok(Output { json, text })
}

/// The `load` operation with `node`: one node of the file, read through its
/// index as HRC's viewer does, without loading the rest.
pub(super) fn one_node(path: &str, id: usize) -> Result<Output, String> {
    use theta_save::Body;
    let mut viewer = theta_hrc::viewer::Viewer::open(path)?;
    let node = viewer.node(id)?;
    let actions = format_path(&node.actions);
    let json = match &node.body {
        Body::Decision { street, player, children, data } => json!({
            "id": id, "nodes": viewer.len(), "type": "decision", "parent": node.parent, "actions": actions,
            "street": street, "player": player, "children": children,
            "data": data.as_ref().map(|d| json!({
                "kind": d.kind, "buckets": d.buckets, "values": d.values,
                "locked": d.locked.iter().map(|(action, f)| json!({"action": action, "frequencies": f})).collect::<Vec<_>>(),
            })),
        }),
        Body::End { data, street } => {
                        let mut end = json!({
            "id": id, "nodes": viewer.len(), "type": "end", "parent": node.parent, "actions": actions,
            "data": data.as_ref().map(|d| json!({"rows": d.rows, "values": d.values})),
                        });
                        // (HRC's files do not say it.)
                        if let Some(street) = street {
                            end["street"] = json!(street);
                        }
                        end
                    }
    };
    let text = serde_json::to_string_pretty(&json).unwrap_or_default();
    Ok(Output { json, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_rounding() {
        assert_eq!(java_fixed(0.125, 2), "0.13");
        assert_eq!(java_fixed(0.285, 2), "0.29");
        assert_eq!(java_fixed(0.2849999, 2), "0.28");
        assert_eq!(java_fixed(0.5, 2), "0.50");
        assert_eq!(java_fixed(0.996, 2), "1.00");
        assert_eq!(java_fixed(0.00001, 3), "0.000");
        assert_eq!(java_fixed(0.0449, 1), "0.0");
    }

    #[test]
    fn actions() {
        let setup = theta_preflop::betting::HandSetup::new(vec![100_000; 2], 10_000, 5_000, 0);
        assert_eq!(parse_action("R 250", &setup).unwrap(), (ActionKind::Raise, 25000));
        assert_eq!(parse_action("x", &setup).unwrap(), (ActionKind::Check, 0));
        assert!(parse_action("R", &setup).is_err());
        assert!(parse_action("C100", &setup).is_err());
    }
}
