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
//! * `frequency_lock` (enumerated: theta's own, `theta_study::preflop_lock`), `reset` (Monte Carlo) — (`FrequencylockrangeHandler`, the two resets);
//! * `prune`, `prune_children` — Monte Carlo (`PruneactionHandler`, `PrunechildrenHandler`).

use theta_runtime::err;
use theta_runtime::error::Error;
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
                "description": "As an entry of frequency_locks. Enumerated engine: the EVs are those of the solve as it stands; -1 everywhere takes the decision's nodelocks away.",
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

/// `PasteHandler.m592_a`: a range that counts the reach, as a strategy.
fn over_reach(range: &mut [f32; NUM_CLASSES], reach: &[f64]) {
    for h in 0..NUM_CLASSES {
        if f64::from(range[h]) > 0.0 && reach[h] > 0.0 {
            range[h] = (f64::from(range[h]) / reach[h]).min(1.0) as f32;
        }
    }
}

/// Typed shares of a hand may come to this much more or less than all of the time (rounded numbers); they are made to fit.
const SUM_MAY_BE_OFF: f64 = 0.01;

/// The play (`[action][hand]`) of a decision with every range of a `set_strategy` step in it at once. One nodelocked after the other, each would make
/// room for the next, and none but the last would be what was asked for. `play`: how it is played now; `fixed`: the actions nodelocked already.
///
/// The actions that are `given` get their numbers. The others share what a hand has left: the nodelocked ones keep theirs while it is enough, in
/// proportion where it is not, and the rest is the free ones', in proportion to what they play. A hand that no range names stays as it plays where every
/// action is given. Refused: a hand with more than all of the time, or with less where no action is left to take the rest.
fn set_together(play: &[Vec<f64>], fixed: &[bool], given: &[Option<Vec<f64>>]) -> Result<Vec<Vec<f64>>, Error> {
    let mut set = play.to_vec();
    let (named, others): (Vec<usize>, Vec<usize>) = (0..given.len()).partition(|&action| given[action].is_some());
    let (held, free): (Vec<usize>, Vec<usize>) = others.iter().partition(|&&action| fixed[action]);
    let hands = play.first().map_or(0, Vec::len);
    // `actions` take `share` of a hand, in proportion to what they play of it.
    let share_out = |set: &mut [Vec<f64>], actions: &[usize], hand: usize, share: f64| {
        let played: f64 = actions.iter().map(|&action| play[action][hand]).sum();
        for &action in actions {
            set[action][hand] = share * if played > 0.0 { play[action][hand] / played } else { 1.0 / actions.len() as f64 };
        }
    };
    for hand in 0..hands {
        let asked = |action: usize| given[action].as_ref().map_or(0.0, |row| row[hand]);
        let sum: f64 = named.iter().map(|&action| asked(action)).sum();
        if sum == 0.0 && others.is_empty() {
            continue;
        }
        if sum.is_nan() {
            // (A bucket without a strategy: it stays open.)
            named.iter().for_each(|&action| set[action][hand] = f64::NAN);
            continue;
        }
        if sum > 1.0 + SUM_MAY_BE_OFF || others.is_empty() && sum < 1.0 - SUM_MAY_BE_OFF {
            let who = if hands == NUM_CLASSES { theta_preflop::hands::class_name(hand) } else { format!("bucket {hand}") };
            return Err(err!("set_strategy: the actions of a hand have to come to 100 % in all, and {who} has {:.1} %: nothing is set", sum * 100.0));
        }
        let scale = if others.is_empty() || sum > 1.0 { sum } else { 1.0 };
        named.iter().for_each(|&action| set[action][hand] = asked(action) / scale);
        let left = (1.0 - sum).max(0.0);
        let keep: f64 = held.iter().map(|&action| play[action][hand]).sum();
        if free.is_empty() || keep > left {
            share_out(&mut set, &held, hand, left);
            free.iter().for_each(|&action| set[action][hand] = 0.0);
        } else {
            share_out(&mut set, &free, hand, left - keep);
        }
    }
    Ok(set)
}

// ---------------------------------------------------------------------------
// Enumerated engine
// ---------------------------------------------------------------------------

fn nash_lock(solver: &mut Solver, node: usize, action: usize, range: &[f32; NUM_CLASSES]) -> Result<(), Error> {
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

/// What the steps of one call leave behind, for the answer and for the steps after them.
#[derive(Default)]
pub(crate) struct Heard {
    /// What there is to say of them.
    pub warnings: Vec<Warning>,
    /// Since the last iteration the EVs said which hands to choose for a share, before a nodelock changed what the others have to answer.
    evs_carried: bool,
}

impl Heard {
    /// Iterations are run: the others answer the nodelocks.
    pub fn iterated(&mut self) {
        self.evs_carried = false;
    }
}

/// Runs the steps on a hand of the enumerated engine. `seed` is the call's, `factor` that of the
/// display unit (for the progress of an `iterate` under a job). Returns whether a job's cancel
/// flag stopped an `iterate`: the steps after it are then left out. `heard`: gets what there is to say of them.
pub(crate) fn run_nash(steps: &[Step], solver: &mut Solver, seed: u64, factor: f64, heard: &mut Heard) -> Result<bool, String> {
    let cancelled = run_steps(steps, solver, seed, factor, heard)?;
    // A strategy set by hand (a step, a call's `locks` or `models`) moves the ranges the players before a showdown fold: its
    // table, which only an iteration brings up to date, is read next. No iteration is run; without folders nothing is done.
    solver.iterate(0)?;
    Ok(cancelled)
}

fn run_steps(steps: &[Step], solver: &mut Solver, seed: u64, factor: f64, heard: &mut Heard) -> Result<bool, String> {
    for (index, step) in steps.iter().enumerate() {
        // (A nodelock after another: the EVs are those from before it, and only then can it be told whether they carried.)
        if !heard.evs_carried && matches!(step, Step::Lock(_) | Step::SetStrategy(_) | Step::BestResponse(_)) && solver.iterations > 0 {
            solver.iterate(0)?;
            heard.evs_carried = theta_study::preflop_lock::evs_carry(solver, &[]).is_ok();
        }
        match step {
            Step::Iterate(s) => {
                heard.iterated();
                let count = begin_iterate(s, solver, seed)?;
                if super::iterate_watched(solver, count, count, &super::Watch { factor, step: Some(index) })? {
                    return Ok(true);
                }
            }
            Step::Lock(s) => {
                if s.board.is_some() || s.buckets.is_some() {
                    return Err("lock.board and lock.buckets are for the monte_carlo engine".into());
                }
                let node = selection::decision(solver, &s.node)?;
                let action = selection::action(solver, node, &s.action)?;
                let mut range = theta_preflop::range::parse_whole(&s.range)?;
                if s.of == LockOf::Range {
                    let actor = solver.nodes[node].decision().unwrap().actor;
                    over_reach(&mut range, &solver.reach_classes(node, actor));
                }
                nash_lock(solver, node, action, &range)?;
            }
            Step::Unlock(s) => {
                let node = selection::decision(solver, &s.node)?;
                let action = selection::action(solver, node, &s.action)?;
                solver.unlock(node, action)?;
            }
            Step::SetStrategy(s) => {
                if s.board.is_some() {
                    return Err("set_strategy.board is for the monte_carlo engine".into());
                }
                let node = selection::decision(solver, &s.node)?;
                let n = solver.nodes[node].decision().unwrap().children.len();
                if s.ranges.len() != n {
                    return Err(format!("set_strategy: {} ranges for a decision with {n} actions", s.ranges.len()));
                }
                let before: Vec<bool> = (0..n).map(|a| solver.is_locked(node, a)).collect();
                if s.ranges.iter().flatten().count() == 1 {
                    for (action, range) in s.ranges.iter().enumerate() {
                        if let Some(range) = range {
                            nash_lock(solver, node, action, &theta_preflop::range::parse_whole(range)?)?;
                        }
                    }
                } else {
                    let read = |range: &Option<String>| -> Result<Option<Vec<f64>>, Error> {
                        let Some(range) = range else { return Ok(None) };
                        Ok(Some(theta_preflop::range::parse_whole(range)?.iter().map(|&often| f64::from(often)).collect()))
                    };
                    let given = s.ranges.iter().map(read).collect::<Result<Vec<_>, _>>()?;
                    let set = set_together(&solver.nodes[node].decision().unwrap().own.strategy, &before, &given)?;
                    solver.set_strategy(node, &set)?;
                    for action in (0..n).filter(|&action| given[action].is_some()) {
                        solver.set_locked(node, action, true)?;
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
                let node = selection::decision(solver, &s.node)?;
                let action = selection::action(solver, node, &s.action)?;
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
            Step::FrequencyLock(lock) => {
                // The steps before may have set strategies, and the hands are chosen by EV: as at the end of `run_nash`.
                solver.iterate(0)?;
                if !heard.evs_carried && lock.wanted().iter().any(Option::is_some) {
                    let node = selection::decision(solver, &lock.node)?;
                    heard.warnings.extend(theta_study::preflop_lock::evs_carry(solver, &[node])?);
                    heard.evs_carried = true;
                }
                heard.warnings.extend(super::lock_to_shares(solver, lock)?);
            }
            Step::Reset(_) | Step::Prune(_) | Step::PruneChildren(_) => {
                return Err("reset, prune and prune_children are steps for the monte_carlo engine".into());
            }
        }
    }
    Ok(false)
}

// ---------------------------------------------------------------------------
// Monte Carlo engine
// ---------------------------------------------------------------------------

fn mc_lock(solver: &mut McSolver, node: usize, action: usize, range: &[f32; NUM_CLASSES]) -> Result<(), Error> {
    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
    if decision.street > 0 {
        return Err(err!("after the flop an action can only be locked as it is played now (\"current\")"));
    }
    let target: Vec<f64> = range.iter().map(|&x| f64::from(x)).collect();
    decision.lock(action, &target)
}

/// [`mc_lock`] from a range text, also after the flop ([`mc_lock_frequencies`]).
fn mc_lock_text(solver: &mut McSolver, node: usize, action: usize, range: &str, board: Option<&str>) -> Result<(), Error> {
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
    for node in &mut solver.nodes {
        if let theta_preflop::mc::NodeKind::Decision(decision) = &mut node.kind {
            decision.reset(reset == ResetArg::All);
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
    let mut stack = vec![node];
    while let Some(index) = stack.pop() {
        if let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[index].kind {
            decision.reset(reset == ResetArg::All);
            stack.extend(decision.children.iter().copied());
        }
    }
}

/// Runs the steps on a hand of the Monte Carlo engine. `deal` deals over the whole tree and says whether it was stopped: the steps after it are then left
/// out, and this says so too. `sampled`: whether the call has dealt any before the steps.
pub(crate) fn run_mc(steps: &[Step], solver: &mut McSolver, deal: &dyn Fn(&mut McSolver, u64) -> Result<bool, Error>, mut sampled: bool) -> Result<bool, Error> {
    for step in steps {
        if !matches!(step, Step::Iterate(_) | Step::Reset(_)) {
            solver.changed_without_deals(NODELOCKED);
        }
        match step {
            Step::Iterate(s) => {
                if s.algorithm.is_some() {
                    return Err(err!("iterate.algorithm is for the enumerated engine"));
                }
                match s.reset {
                    ResetValue::Flag(false) => {}
                    ResetValue::Kind(kind) => reset_all(solver, kind),
                    ResetValue::Flag(true) => return Err(err!("iterate.reset is \"sums\" or \"all\" for the monte_carlo engine")),
                }
                if deal(solver, s.iterations)? {
                    return Ok(true);
                }
                sampled |= s.iterations > 0;
            }
            Step::Lock(s) => {
                if s.of == LockOf::Strategy {
                    let lock = LockArgs::new(s.node.clone(), s.action.clone(), s.range.clone(), s.board.clone(), s.buckets.clone());
                    apply_mc_lock(solver, &lock)?;
                    continue;
                }
                if s.buckets.is_some() || s.board.is_some() {
                    return Err(err!("lock with of \"range\" is for decisions before the flop (no board or buckets)"));
                }
                let node = selection::decision(solver, &s.node)?;
                let action = selection::action(solver, node, &s.action)?;
                let mut range = theta_preflop::range::parse_whole(&s.range)?;
                let actor = solver.nodes[node].decision().unwrap().actor;
                over_reach(&mut range, &solver.reach_classes(node, actor));
                mc_lock(solver, node, action, &range)?;
            }
            Step::Unlock(s) => {
                let node = selection::decision(solver, &s.node)?;
                let action = selection::action(solver, node, &s.action)?;
                let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
                decision.unlock(action);
            }
            Step::SetStrategy(s) => {
                let node = selection::decision(solver, &s.node)?;
                let d = solver.nodes[node].decision().unwrap();
                let n = d.children.len();
                if s.ranges.len() != n {
                    return Err(err!("set_strategy: {} ranges for a decision with {n} actions", s.ranges.len()));
                }
                let before: Vec<bool> = (0..n).map(|a| d.locked(a).is_some()).collect();
                if s.ranges.iter().flatten().count() == 1 {
                    for (action, range) in s.ranges.iter().enumerate() {
                        if let Some(range) = range {
                            mc_lock_text(solver, node, action, range, s.board.as_deref())?;
                        }
                    }
                } else {
                    let read = |(action, range): (usize, &Option<String>)| range.as_ref().map(|range| mc_lock_frequencies(solver, node, action, range, s.board.as_deref())).transpose();
                    let given = s.ranges.iter().enumerate().map(read).collect::<Result<Vec<_>, _>>()?;
                    let buckets: Vec<Vec<f64>> = (0..d.buckets()).map(|bucket| d.average(bucket)).collect();
                    let play: Vec<Vec<f64>> = (0..n).map(|action| buckets.iter().map(|bucket| bucket[action]).collect()).collect();
                    let mut set = set_together(&play, &before, &given)?;
                    for action in (0..n).filter(|&action| given[action].is_none()) {
                        // (A bucket that the nodelock had left open stays open.)
                        let open = |bucket: usize| d.locked(action).is_some_and(|locked| locked[bucket].is_nan());
                        (0..d.buckets()).filter(|&bucket| open(bucket)).for_each(|bucket| set[action][bucket] = f64::NAN);
                    }
                    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
                    // (All off first: a nodelock beside another one makes it smaller where they come to more than all of the time.)
                    (0..n).for_each(|action| decision.unlock(action));
                    for action in (0..n).filter(|&action| before[action] || given[action].is_some()) {
                        decision.lock(action, &set[action])?;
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
                let node = selection::decision(solver, &s.node)?;
                let action = selection::action(solver, node, &s.action)?;
                let d = solver.nodes[node].decision().unwrap();
                if d.street > 0 || d.buckets() != NUM_CLASSES {
                    return Err(err!("best_response is for preflop decisions"));
                }
                // `McActionRange.m221_a().m2241_a(0.0F)`: the EVs of `m1555_e`, single precision.
                let mut range = [0f32; NUM_CLASSES];
                for (h, slot) in range.iter_mut().enumerate() {
                    let values = d.action_values(h).ok_or_else(|| err!("this decision keeps no EVs (HRC fails on it too)"))?;
                    if values[action] as f32 >= 0.0 {
                        *slot = 1.0;
                    }
                }
                mc_lock(solver, node, action, &range)?;
            }
            Step::FrequencyLock(lock) => apply_frequency_lock(solver, lock)?,
            Step::Reset(kind) => reset_all(solver, *kind),
            Step::Prune(s) => {
                let node = selection::decision(solver, &s.node)?;
                let action = selection::action(solver, node, &s.action)?;
                solver.prune_action(node, action, sampled)?;
            }
            Step::PruneChildren(s) => {
                let node = selection::decision(solver, &s.node)?;
                let action = selection::action(solver, node, &s.action)?;
                solver.prune_children(node, action, sampled)?;
            }
        }
    }
    Ok(false)
}
