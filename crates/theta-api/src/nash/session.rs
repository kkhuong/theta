//! `steps`: what a user of HRC does to a hand after its first run, in
//! order. The operations keep no hand between calls, so a session is
//! replayed: the first run by the other arguments, then each step.
//!
//! * `iterate` — run again (`FictitiousplayhandlerHandler` with its "Reset"
//!   box for the enumerated engine, `FictitiousplayhandlerHandler2` with
//!   "Reset Regret" / "Reset Strategies" for the Monte Carlo engine);
//! * `lock`, `unlock` — set an action's strategy and lock it (`PastestrategyHandler`,
//!   `EditrangeHandler`), from a range that counts the player's earlier
//!   actions (`PasteHandler`), or release it (`LockrangeHandler`);
//! * `set_strategy` — the same for every action of a decision at once;
//! * `best_response` — `BestResponseCommand`: the hands whose EV is not
//!   below the first action's;
//! * `frequency_lock`, `reset` — Monte Carlo (`FrequencylockrangeHandler`, the two resets);
//! * `prune`, `prune_children` — Monte Carlo (`PruneactionHandler`, `PrunechildrenHandler`).

use super::*;
use theta_preflop::mc::McSolver;

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

#[derive(Deserialize, Clone)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Step {
    Iterate(IterateStep),
    Lock(LockStep),
    Unlock(ActionRef),
    SetStrategy(SetStrategyStep),
    BestResponse(ActionRef),
    FrequencyLock(FrequencyLockArgs),
    Reset(ResetArg),
    Prune(ActionRef),
    PruneChildren(ActionRef),
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct IterateStep {
    pub(super) iterations: u64,
    #[serde(default)]
    reset: ResetValue,
    #[serde(default)]
    algorithm: Option<AlgorithmArg>,
    #[serde(default)]
    seed: Option<u64>,
}

/// `true`/`false` for the enumerated engine's "Reset" box; `"all"` or
/// `"sums"` for the Monte Carlo engine's two resets.
#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum ResetValue {
    Flag(bool),
    Kind(ResetArg),
}

impl Default for ResetValue {
    fn default() -> Self {
        ResetValue::Flag(false)
    }
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActionRef {
    node: Selector,
    action: Selector,
}

#[derive(Deserialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
enum LockOf {
    /// How often each hand that gets to the decision takes the action.
    #[default]
    Strategy,
    /// The hands the player takes the action with, counting how often each gets to the decision.
    Range,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct LockStep {
    node: Selector,
    action: Selector,
    #[serde(default)]
    range: String,
    #[serde(default)]
    of: LockOf,
    /// Monte Carlo, after the flop (of a whole hand or of a postflop calculation): the board `range` is mapped onto the buckets through.
    #[serde(default)]
    board: Option<String>,
    /// Monte Carlo: the frequency per bucket instead of `range`.
    #[serde(default)]
    buckets: Option<Vec<f64>>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetStrategyStep {
    node: Selector,
    /// One range per action, in the decision's order; null leaves an action as it is.
    ranges: Vec<Option<String>>,
    /// Whether the actions stay locked (as after HRC's paste) or are released again.
    #[serde(default = "d_true")]
    lock: bool,
    /// Monte Carlo, after the flop (of a whole hand or of a postflop calculation): as for a lock.
    #[serde(default)]
    board: Option<String>,
}

pub(crate) fn steps_schema() -> Value {
    let node = json!({"type": ["integer", "string"], "description": "The decision: its position among the decisions (0 = first) or its path."});
    let action = json!({"type": ["integer", "string"], "description": "The action: its index or its label."});
    let action_ref = |description: &str| {
        json!({"type": "object", "additionalProperties": false, "required": ["node", "action"], "description": description,
               "properties": {"node": node.clone(), "action": action.clone()}})
    };
    let step = |name: &str, body: Value| json!({"type": "object", "additionalProperties": false, "required": [name], "properties": {name: body}});
    json!({
        "type": "array", "default": [],
        "description": "What is done to the hand after its first run, in order, as a user of HRC would: the calls keep no \
                        hand, so a session is replayed (the enumerated engine and a seeded Monte Carlo run on one thread \
                        repeat exactly). The result is the hand after the last step.",
        "items": {"oneOf": [
            step("iterate", json!({
                "type": "object", "additionalProperties": false, "required": ["iterations"],
                "description": "Run again. Enumerated engine: HRC's \"Nash Calculation\" dialog; without reset the algorithm \
                                goes on from where it is (\"continue\"), with reset true it takes large steps again; a \
                                different algorithm starts anew. Monte Carlo: more deals over the whole tree, after an \
                                optional reset \"all\" (HRC's Reset Regret) or \"sums\" (Reset Strategies).",
                "properties": {
                    "iterations": {"type": "integer"},
                    "reset": {"enum": [false, true, "none", "sums", "all"], "default": false},
                    "algorithm": {"enum": ["fictitious_play", "cfr_plus"], "description": "Enumerated engine only."},
                    "seed": {"type": "integer", "description": "For a change to cfr_plus; default: the call's seed."}
                }
            })),
            step("lock", json!({
                "type": "object", "additionalProperties": false, "required": ["node", "action", "range"],
                "description": "Set an action's strategy and lock it, as HRC's range editor and \"Paste Strategy\" do. \
                                With of \"range\" the range counts how often each hand gets to the decision (HRC's \
                                \"Paste Range\": each weight is divided by the hand's reach, at most 1). Monte Carlo: \
                                range may be \"current\".",
                "properties": {"node": node.clone(), "action": action.clone(), "range": {"type": "string"},
                               "of": {"enum": ["strategy", "range"], "default": "strategy"},
                               "board": {"type": "string", "description": "Monte Carlo, a decision after the flop of a whole hand \
                                         or of a postflop calculation: the range (per combo or per class) is mapped onto the \
                                         decision's buckets through this board, as for an entry of locks."},
                               "buckets": {"type": "array", "items": {"type": "number"}, "description": "Monte Carlo: the \
                                         frequency per bucket of the decision instead of range."}}
            })),
            step("unlock", action_ref("Release a locked action (HRC's Lock/Unlock Range).")),
            step("set_strategy", json!({
                "type": "object", "additionalProperties": false, "required": ["node", "ranges"],
                "description": "Set the strategy of a whole decision: one range per action in order (null: leave it), each \
                                set and locked in turn as by lock; the frequencies of a hand should add up to 1.",
                "properties": {"node": node.clone(), "ranges": {"type": "array", "items": {"type": ["string", "null"]}},
                               "lock": {"type": "boolean", "default": true, "description": "false releases the actions again afterwards."},
                               "board": {"type": "string", "description": "Monte Carlo, a decision after the flop (of a whole hand or of a postflop calculation): as for lock."}}
            })),
            step("best_response", action_ref("HRC's \"Best Response\" (Alt+B): the action is played by exactly the hands whose EV is \
                                              not below that of the first action, and locked. Preflop decisions; not the first action \
                                              of a decision of the enumerated engine, which has no EVs in HRC.")),
            step("frequency_lock", json!({
                "type": "object", "additionalProperties": false, "required": ["node", "targets"],
                "description": "Monte Carlo: as an entry of frequency_locks.",
                "properties": {"node": node.clone(), "targets": {"type": "array", "items": {"type": "number"}},
                               "edge": {"type": "array", "items": {"type": "number"}}}
            })),
            step("reset", json!({"enum": ["sums", "all"], "description": "Monte Carlo: HRC's Reset Strategies (sums) or Reset Regret (all) on every decision."})),
            step("prune", action_ref("Monte Carlo: HRC's \"Prune Action\". Removes the action and everything below it. A decision \
                                      left with one action disappears (the other action's node takes its place); otherwise the \
                                      decision goes on with the remaining actions and nothing learned.")),
            step("prune_children", action_ref("Monte Carlo, preflop: HRC's \"Prune Children\". What follows the action is replaced by the \
                                               end of the hand reached by the first action (fold or check) of every decision below; \
                                               the action is locked as it is played now.")),
        ]}
    })
}

/// A range text as single-precision frequencies per class, read by the rules of the hand (its file's), whatever this program runs by.
fn parse(range: &str, hand: &HandSetup) -> Result<[f32; NUM_CLASSES], String> {
    theta_preflop::range::parse_whole(range, hand.compat)
}

/// `PasteHandler.m592_a`: a range that counts the reach, as a strategy.
fn over_reach(range: &mut [f32; NUM_CLASSES], reach: &[f64]) {
    for h in 0..NUM_CLASSES {
        if f64::from(range[h]) > 0.0 && reach[h] > 0.0 {
            range[h] = (f64::from(range[h]) / reach[h]).min(1.0) as f32;
        }
    }
}

// ---------------------------------------------------------------------------
// Enumerated engine
// ---------------------------------------------------------------------------

fn nash_decision(solver: &Solver, selector: &Selector) -> Result<usize, String> {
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

fn nash_action(solver: &Solver, node: usize, selector: &Selector) -> Result<usize, String> {
    let children = &solver.nodes[node].decision().unwrap().children;
    let action = match selector {
        Selector::Index(i) => *i,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            children
                .iter()
                .position(|&c| strip(&format_path(&solver.nodes[c].edge)).replace(' ', "") == wanted)
                .ok_or_else(|| format!("the decision has no action \"{label}\""))?
        }
    };
    if action >= children.len() {
        return Err(format!("the decision has {} actions", children.len()));
    }
    Ok(action)
}

fn nash_lock(solver: &mut Solver, node: usize, action: usize, range: &[f32; NUM_CLASSES]) -> Result<(), String> {
    let target: Vec<f64> = range.iter().map(|&x| f64::from(x)).collect();
    solver.lock(node, action, &target)
}

/// What an `iterate` step does before its iterations: another algorithm, the reset. Returns the
/// number of iterations to run.
pub(crate) fn begin_iterate(s: &IterateStep, solver: &mut Solver, seed: u64) -> Result<usize, String> {
    let mut reset = match s.reset {
        ResetValue::Flag(flag) => flag,
        ResetValue::Kind(_) => return Err("iterate.reset is true or false for the enumerated engine".into()),
    };
    if let Some(algorithm) = s.algorithm {
        let fp = matches!(algorithm, AlgorithmArg::FictitiousPlay);
        if fp != solver.is_fictitious_play() {
            solver.set_algorithm(match algorithm {
                AlgorithmArg::FictitiousPlay => AlgorithmKind::FictitiousPlay,
                AlgorithmArg::CfrPlus => AlgorithmKind::CfrPlus { seed: s.seed.unwrap_or(seed) },
            });
            reset = true;
        }
    }
    if reset {
        solver.restart();
    }
    Ok(s.iterations as usize)
}

/// Runs the steps on a hand of the enumerated engine. `seed` is the call's, `factor` that of the
/// display unit (for the progress of an `iterate` under a job). Returns whether a job's cancel
/// flag stopped an `iterate`: the steps after it are then left out.
pub(crate) fn run_nash(steps: &[Step], solver: &mut Solver, seed: u64, factor: f64) -> Result<bool, String> {
    let cancelled = run_steps(steps, solver, seed, factor)?;
    // A strategy set by hand (a step, a call's `locks` or `models`) moves the ranges the players before a showdown fold: its
    // table, which only an iteration brings up to date, is read next. No iteration is run; without folders nothing is done.
    solver.iterate(0)?;
    Ok(cancelled)
}

fn run_steps(steps: &[Step], solver: &mut Solver, seed: u64, factor: f64) -> Result<bool, String> {
    for (index, step) in steps.iter().enumerate() {
        match step {
            Step::Iterate(s) => {
                let count = begin_iterate(s, solver, seed)?;
                if super::iterate_watched(solver, count, count, &super::Watch { factor, step: Some(index) })? {
                    return Ok(true);
                }
            }
            Step::Lock(s) => {
                if s.board.is_some() || s.buckets.is_some() {
                    return Err("lock.board and lock.buckets are for the monte_carlo engine".into());
                }
                let node = nash_decision(solver, &s.node)?;
                let action = nash_action(solver, node, &s.action)?;
                let mut range = parse(&s.range, &solver.setup)?;
                if s.of == LockOf::Range {
                    let actor = solver.nodes[node].decision().unwrap().actor;
                    over_reach(&mut range, &solver.reach_classes(node, actor));
                }
                nash_lock(solver, node, action, &range)?;
            }
            Step::Unlock(s) => {
                let node = nash_decision(solver, &s.node)?;
                let action = nash_action(solver, node, &s.action)?;
                solver.unlock(node, action)?;
            }
            Step::SetStrategy(s) => {
                if s.board.is_some() {
                    return Err("set_strategy.board is for the monte_carlo engine".into());
                }
                let node = nash_decision(solver, &s.node)?;
                let n = solver.nodes[node].decision().unwrap().children.len();
                if s.ranges.len() != n {
                    return Err(format!("set_strategy: {} ranges for a decision with {n} actions", s.ranges.len()));
                }
                let before: Vec<bool> = (0..n).map(|a| solver.is_locked(node, a)).collect();
                for (action, range) in s.ranges.iter().enumerate() {
                    if let Some(range) = range {
                        nash_lock(solver, node, action, &parse(range, &solver.setup)?)?;
                    }
                }
                if !s.lock {
                    for (action, range) in s.ranges.iter().enumerate() {
                        if range.is_some() && !before[action] {
                            solver.unlock(node, action)?;
                        }
                    }
                }
            }
            Step::BestResponse(s) => {
                let node = nash_decision(solver, &s.node)?;
                let action = nash_action(solver, node, &s.action)?;
                if action == 0 {
                    return Err("best_response: the first action of a decision has no EVs (HRC fails on it too)".into());
                }
                // The steps before may have set strategies: as at the end of `run_nash`.
                solver.iterate(0)?;
                // `NashActionRange.m221_a().m2241_a(0.0F)`.
                let evs = solver.action_evs(node)?;
                let mut range = [0f32; NUM_CLASSES];
                for h in 0..NUM_CLASSES {
                    if (evs[action][h] - evs[0][h]) as f32 >= 0.0 {
                        range[h] = 1.0;
                    }
                }
                nash_lock(solver, node, action, &range)?;
            }
            Step::FrequencyLock(_) | Step::Reset(_) | Step::Prune(_) | Step::PruneChildren(_) => {
                return Err("frequency_lock, reset, prune and prune_children are steps for the monte_carlo engine".into());
            }
        }
    }
    Ok(false)
}

// ---------------------------------------------------------------------------
// Monte Carlo engine
// ---------------------------------------------------------------------------

fn mc_decision(solver: &McSolver, selector: &Selector) -> Result<usize, String> {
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

fn mc_action(solver: &McSolver, node: usize, selector: &Selector) -> Result<usize, String> {
    let children = &solver.nodes[node].decision().unwrap().children;
    let action = match selector {
        Selector::Index(i) => *i,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            children
                .iter()
                .position(|&c| strip(&format_path(&solver.nodes[c].edge)).replace(' ', "") == wanted)
                .ok_or_else(|| format!("the decision has no action \"{label}\""))?
        }
    };
    if action >= children.len() {
        return Err(format!("the decision has {} actions", children.len()));
    }
    Ok(action)
}

fn mc_lock(solver: &mut McSolver, node: usize, action: usize, range: &[f32; NUM_CLASSES]) -> Result<(), String> {
    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
    if decision.street > 0 {
        return Err("after the flop an action can only be locked as it is played now (\"current\")".into());
    }
    let target: Vec<f64> = range.iter().map(|&x| f64::from(x)).collect();
    decision.lock(action, &target)
}

/// [`mc_lock`] from a range text, also after the flop ([`mc_lock_frequencies`]).
fn mc_lock_text(solver: &mut McSolver, node: usize, action: usize, range: &str, board: Option<&str>) -> Result<(), String> {
    let target = mc_lock_frequencies(solver, node, action, range, board)?;
    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
    decision.lock(action, &target)
}

pub(super) const NODELOCKED: &str = "nodelocks, strategies or actions were changed without deals: the EVs are from before; deal on";

/// The players' EVs shown are not those of the strategies shown (`McSolver::stale`): as a spot after the flop says it.
pub(super) fn say_stale(why: Option<&str>, value: &mut Value, text: &mut String) {
    if let Some(why) = why {
        value["stale"] = json!(why);
        text.push_str(&format!("\nstale: {why}"));
    }
}

/// HRC's two resets on every decision (`McDecisionNode.m1926_a` from the root).
pub(crate) fn reset_all(solver: &mut McSolver, reset: ResetArg) {
    if reset == ResetArg::None {
        return;
    }
    solver.changed_without_deals("reset without deals: the EVs are of the strategies before it; deal on");
    let compat = solver.setup.compat;
    for node in &mut solver.nodes {
        if let theta_preflop::mc::NodeKind::Decision(decision) = &mut node.kind {
            decision.reset(reset == ResetArg::All, compat);
        }
    }
    if reset == ResetArg::All {
        solver.rare_pass = None;
        solver.notes.from_the_start();
    }
}

/// The same from one decision down, as for a run on a selected subtree.
pub(crate) fn reset_below(solver: &mut McSolver, node: usize, reset: ResetArg) {
    if reset == ResetArg::None {
        return;
    }
    let compat = solver.setup.compat;
    let mut stack = vec![node];
    while let Some(index) = stack.pop() {
        if let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[index].kind {
            decision.reset(reset == ResetArg::All, compat);
            stack.extend(decision.children.iter().copied());
        }
    }
}

/// Runs the steps on a hand of the Monte Carlo engine. `sample` samples
/// deals over the whole tree; `sampled` says whether the call has sampled
/// any before the steps.
pub(crate) fn run_mc(steps: &[Step], solver: &mut McSolver, sample: &dyn Fn(&mut McSolver, u64) -> Result<(), String>, mut sampled: bool) -> Result<(), String> {
    for step in steps {
        if !matches!(step, Step::Iterate(_) | Step::Reset(_)) {
            solver.changed_without_deals(NODELOCKED);
        }
        match step {
            Step::Iterate(s) => {
                if s.algorithm.is_some() {
                    return Err("iterate.algorithm is for the enumerated engine".into());
                }
                match s.reset {
                    ResetValue::Flag(false) => {}
                    ResetValue::Kind(kind) => reset_all(solver, kind),
                    ResetValue::Flag(true) => return Err("iterate.reset is \"sums\" or \"all\" for the monte_carlo engine".into()),
                }
                sample(solver, s.iterations)?;
                sampled |= s.iterations > 0;
            }
            Step::Lock(s) => {
                if s.of == LockOf::Strategy {
                    let lock = LockArgs::new(s.node.clone(), s.action.clone(), s.range.clone(), s.board.clone(), s.buckets.clone());
                    apply_mc_lock(solver, &lock)?;
                    continue;
                }
                if s.buckets.is_some() || s.board.is_some() {
                    return Err("lock with of \"range\" is for decisions before the flop (no board or buckets)".into());
                }
                let node = mc_decision(solver, &s.node)?;
                let action = mc_action(solver, node, &s.action)?;
                let mut range = parse(&s.range, &solver.setup)?;
                let actor = solver.nodes[node].decision().unwrap().actor;
                over_reach(&mut range, &solver.reach_classes(node, actor));
                mc_lock(solver, node, action, &range)?;
            }
            Step::Unlock(s) => {
                let node = mc_decision(solver, &s.node)?;
                let action = mc_action(solver, node, &s.action)?;
                let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
                decision.unlock(action);
            }
            Step::SetStrategy(s) => {
                let node = mc_decision(solver, &s.node)?;
                let d = solver.nodes[node].decision().unwrap();
                let n = d.children.len();
                if s.ranges.len() != n {
                    return Err(format!("set_strategy: {} ranges for a decision with {n} actions", s.ranges.len()));
                }
                let before: Vec<bool> = (0..n).map(|a| d.locked(a).is_some()).collect();
                for (action, range) in s.ranges.iter().enumerate() {
                    if let Some(range) = range {
                        mc_lock_text(solver, node, action, range, s.board.as_deref())?;
                    }
                }
                if !s.lock {
                    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
                    for (action, range) in s.ranges.iter().enumerate() {
                        if range.is_some() && !before[action] {
                            decision.unlock(action);
                        }
                    }
                }
            }
            Step::BestResponse(s) => {
                let node = mc_decision(solver, &s.node)?;
                let action = mc_action(solver, node, &s.action)?;
                let d = solver.nodes[node].decision().unwrap();
                if d.street > 0 || d.buckets() != NUM_CLASSES {
                    return Err("best_response is for preflop decisions".into());
                }
                // `McActionRange.m221_a().m2241_a(0.0F)`: the EVs of `m1555_e`, single precision.
                let mut range = [0f32; NUM_CLASSES];
                for (h, slot) in range.iter_mut().enumerate() {
                    let values = d.action_values(h).ok_or("this decision keeps no EVs (HRC fails on it too)")?;
                    if values[action] as f32 >= 0.0 {
                        *slot = 1.0;
                    }
                }
                mc_lock(solver, node, action, &range)?;
            }
            Step::FrequencyLock(lock) => apply_frequency_lock(solver, lock)?,
            Step::Reset(kind) => reset_all(solver, *kind),
            Step::Prune(s) => {
                let node = mc_decision(solver, &s.node)?;
                let action = mc_action(solver, node, &s.action)?;
                solver.prune_action(node, action, sampled)?;
            }
            Step::PruneChildren(s) => {
                let node = mc_decision(solver, &s.node)?;
                let action = mc_action(solver, node, &s.action)?;
                solver.prune_children(node, action, sampled)?;
            }
        }
    }
    Ok(())
}
