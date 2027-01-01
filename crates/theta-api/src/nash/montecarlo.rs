//! `nash` and `load` with the Monte Carlo engine: options, locks, the run, sampling and the report.

use theta_runtime::device::Wanted;
use super::called::Called;
use super::*;

pub(super) struct McOptions {
    /// `device`: auto, cpu, gpu, gpu_only (the deals on the GPU: class `preflop.mc`).
    pub(super) device: Option<Wanted>,
    pub(super) iterations: u64,
    pub(super) threads: usize,
    /// Refuse a tree above this many MB ([`theta_preflop::resources::check_memory`]).
    pub(super) memory_mb: Option<u64>,
    pub(super) sampling: SamplingArg,
    /// Boards a showdown is valued over; `None`: [`default_runouts`].
    pub(super) runouts: Option<u32>,
    pub(super) rng_state: Option<[u64; 4]>,
    pub(super) seed: u64,
    pub(super) max_active: Option<usize>,
    pub(super) check: CheckRules,
    pub(super) full: bool,
    /// Write the solved hand to this `.hrcz` file.
    pub(super) save: Option<String>,
    pub(super) abstraction: AbstractionArg,
    pub(super) locks: Vec<LockArgs>,
    pub(super) frequency_locks: Vec<FrequencyLockArgs>,
    /// Deals to sample before the locks are applied.
    pub(super) lock_after: u64,
    pub(super) reset: ResetArg,
    pub(super) subtree: Option<SubtreeArgs>,
    /// What comes after the sampling: a new branch, sampling below a node,
    /// a target for the convergence indicator, a viewer save.
    pub(super) more: branch::MoreOptions,
    /// Deals aimed at rare spots, after all of it.
    pub(super) rare_spots: Option<rarespots::RareSpotsArg>,
    /// Export a preflop decision's range as HRC's range view does.
    pub(super) export: Option<crate::library::ExportArgs>,
    /// Return the size of the tree instead of solving it, giving up after
    /// this many nodes (0: never).
    pub(super) estimate_only: Option<u64>,
    /// What else to show of the decisions, and in which unit.
    pub(super) view: detail::ViewOptions,
    /// `postflop: realization`: exact postflop values at the flop (theta-preflop `realize`).
    pub(super) realize: Option<realize::RealizeOptions>,
}

/// Puts a frequency lock on a decision of the Monte Carlo solver.
pub(super) fn apply_frequency_lock(solver: &mut theta_preflop::mc::McSolver, lock: &FrequencyLockArgs) -> Result<(), String> {
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    let node = match &lock.node {
        Selector::Index(i) => *decisions.get(*i).ok_or_else(|| format!("there are only {} decisions", decisions.len()))?,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            *decisions
                .iter()
                .find(|&&i| strip(&solver.nodes[i].path_string()).replace(' ', "") == wanted)
                .ok_or_else(|| amounts::not_found("no decision is reached by", label, decisions.iter().map(|&i| solver.nodes[i].path_string())))?
        }
    };
    // An edge is a value: under chip EV the caller's chips, which the hand may count finer.
    let edge_scale = if matches!(solver.valuation.model, EquityModel::ChipEv { .. }) { solver.setup.grain } else { Default::default() };
    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
    let actions = decision.children.len();
    if lock.targets.len() != actions || !(lock.edge.is_empty() || lock.edge.len() == actions) {
        return Err(format!("the decision has {actions} actions; a frequency lock needs a target for each (negative for none)"));
    }
    if lock.targets.iter().chain(&lock.edge).any(|x| !x.is_finite()) || lock.targets.iter().any(|&t| t > 1.0) {
        return Err("frequency targets are numbers up to 1, or negative for none".into());
    }
    let wanted: Vec<Option<f64>> = lock.targets.iter().map(|&t| (t >= 0.0).then_some(t)).collect();
    let edge = if lock.edge.is_empty() { vec![0.0; actions] } else { lock.edge.iter().map(|&e| edge_scale.inner(e)).collect() };
    decision.set_targets(&wanted, &edge)
}

/// Locks an action of the Monte Carlo solver. Unlike the enumerated engine's
/// workflow, nothing is reset: the regrets learned so far stay, as in HRC.
pub(super) fn apply_mc_lock(solver: &mut theta_preflop::mc::McSolver, lock: &LockArgs) -> Result<(), String> {
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    let node = match &lock.node {
        Selector::Index(i) => *decisions.get(*i).ok_or_else(|| format!("there are only {} decisions", decisions.len()))?,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            *decisions
                .iter()
                .find(|&&i| strip(&solver.nodes[i].path_string()).replace(' ', "") == wanted)
                .ok_or_else(|| amounts::not_found("no decision is reached by", label, decisions.iter().map(|&i| solver.nodes[i].path_string())))?
        }
    };
    let children = solver.nodes[node].decision().unwrap().children.clone();
    let action = match &lock.action {
        Selector::Index(i) => *i,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            children
                .iter()
                .position(|&c| strip(&format_path(&solver.nodes[c].edge)).replace(' ', "") == wanted)
                .ok_or_else(|| amounts::not_found("the decision has no action", label, children.iter().map(|&c| format_path(&solver.nodes[c].edge))))?
        }
    };
    if action >= children.len() {
        return Err(format!("the decision has {} actions", children.len()));
    }
    let target = match &lock.buckets {
        Some(_) if !lock.range.trim().is_empty() || lock.board.is_some() => {
            return Err("a lock takes either range (with board after the flop) or buckets".into())
        }
        Some(buckets) => buckets.clone(),
        None if lock.range.trim() == "current" => {
            let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
            return decision.lock_current(action);
        }
        None => mc_lock_frequencies(solver, node, action, &lock.range, lock.board.as_deref())?,
    };
    let theta_preflop::mc::NodeKind::Decision(decision) = &mut solver.nodes[node].kind else { unreachable!() };
    decision.lock(action, &target)
}

/// The frequencies per bucket that locking `action` of decision `node` to `range` gives.
/// Before the flop, and after it with the stand-in abstraction whose buckets are the hand
/// classes, a bucket is a class of the range. After the flop of a whole hand with a card
/// abstraction the range (per combo, per class or both) is mapped onto the buckets through
/// `board` (`theta_preflop::mc::boardlock`): a bucket that combos of the board fall into takes the
/// mean of their weights, the others keep the action's current frequency. A postflop
/// calculation's nodes are per hand: the same mapping through its own board (which `board` may
/// extend to the decision's street, and must for a decision on a later street) gives each hand
/// in the range its weight ([`subtree_lock_board`]).
pub(crate) fn mc_lock_frequencies(
    solver: &theta_preflop::mc::McSolver,
    node: usize,
    action: usize,
    range: &str,
    board: Option<&str>,
) -> Result<Vec<f64>, String> {
    let d = solver.nodes[node].decision().ok_or("not a decision")?;
    if range.trim().is_empty() {
        return Err("a lock needs a range (or buckets)".into());
    }
    let subtree_board = match solver.subtree() {
        Some(subtree) if d.street > 0 => Some(subtree_lock_board(subtree, d.street, board)?),
        _ => None,
    };
    let board = subtree_board.as_deref().or(board);
    let by_class = |range: &str| -> Result<Vec<f64>, String> {
        let range = theta_preflop::range::parse_whole(range).map_err(|e| format!("a locked range: {e}"))?;
        Ok(range.iter().map(|&x| x as f64).collect())
    };
    let Some(board) = board.map(str::trim).filter(|b| !b.is_empty()) else {
        if d.street == 0 || solver.buckets_are_classes(d.street) {
            return by_class(range);
        }
        return Err(format!(
            "this decision after the flop keeps a strategy per bucket of the card abstraction ({} buckets): give a board to map \
             the range onto them through that board, the frequencies per bucket (buckets), or \"current\"",
            d.buckets()
        ));
    };
    if d.street == 0 {
        return Err("a board is for decisions after the flop".into());
    }
    let cards = theta_preflop::cards::Board::parse(board).filter(|b| b.streets.len() > 1).ok_or("board: three to five cards, like As9c7h")?;
    let buckets = solver.board_buckets(node, &cards.streets)?;
    let per_combo = combo_weights(range)?;
    // (What is not solved has no frequency to keep: it stays open, as `lock_current` leaves it.)
    let keep: Vec<f64> = (0..d.buckets()).map(|b| d.shown(b)[action]).collect();
    let (target, reached) = theta_preflop::mc::boardlock::frequencies_on_board(&buckets, &per_combo, &keep);
    if reached == 0 {
        return Err("no combo of this board has a bucket at this decision".into());
    }
    Ok(target)
}

/// The board a range lock on a decision of a postflop calculation is mapped through: the
/// calculation's own board, or `board` when given: the whole board, starting with the
/// calculation's own street by street, or only the cards after it (`"7h"`, `"7h 2c"`). A
/// decision on a later street needs those cards.
pub(super) fn subtree_lock_board(subtree: &theta_preflop::mc::Subtree, street: usize, board: Option<&str>) -> Result<String, String> {
    use theta_preflop::cards::{parse_cards, Board};
    let own = Board { streets: subtree.boards.clone() };
    let own_text = own.to_string_by_street();
    let text = match board.map(str::trim).filter(|b| !b.is_empty()) {
        None => own_text.clone(),
        Some(text) => {
            let later = parse_cards(text).filter(|&cards| cards & own.cards() == 0 && cards.count_ones() <= 2);
            if later.is_some() {
                format!("{own_text}{}", text.replace([' ', ','], ""))
            } else {
                text.to_string()
            }
        }
    };
    let parsed = Board::parse(&text).filter(|b| b.streets.len() > 1).ok_or("board: three to five cards, like As9c7h")?;
    let fits = parsed.streets.len() >= own.streets.len() && own.streets.iter().zip(&parsed.streets).all(|(a, b)| a == b);
    let named = text.chars().filter(|c| !matches!(c, ' ' | ',')).count() / 2;
    if parsed.cards().count_ones() as usize != named {
        return Err("board: a card is there twice".into());
    }
    if !fits {
        return Err(format!("board: the calculation is played on {own_text}; give its cards first (or only the cards after them)"));
    }
    if parsed.streets.len() <= street {
        return Err(format!(
            "this decision is on the {}: give the board up to it (the calculation's board {own_text} and the cards after it)",
            ["preflop", "flop", "turn", "river"][street]
        ));
    }
    Ok(text)
}

pub(super) fn mc_sampling(sampling: SamplingArg) -> theta_preflop::mc::Sampling {
    use theta_preflop::mc::Sampling;
    match sampling {
        SamplingArg::Plain => Sampling::Plain,
        SamplingArg::Explore => Sampling::Explore,
        SamplingArg::Pruned => Sampling::Pruned,
    }
}

/// The generator of a new hand's call.
pub(super) fn mc_rng(a: &McOptions) -> Result<theta_preflop::mc::Rng, String> {
    use theta_preflop::mc::Rng;
    match a.rng_state {
        Some(_) if a.threads != 1 => Err("rng_state needs threads = 1".into()),
        Some(state) => Ok(Rng::new(state)),
        None => Ok(Rng::for_worker(a.seed, 0)),
    }
}


/// The `nash` operation with `engine: monte_carlo`.
pub(super) fn run_monte_carlo(a: &McOptions, called: &Called) -> Result<Output, String> {
    use theta_preflop::mc::McSolver;
    let Called { setup, model, rules, script, .. } = called;
    let script = script.as_deref();
    if let Some(subtree) = &a.subtree {
        return run_subtree(a, subtree, called);
    }
    // Without betting after the flop no abstraction is consulted.
    let (set, chosen) = match rules.after == PostflopRules::Off {
        true => None,
        false => abstraction_for(&a.abstraction)?,
    }
    .unzip();
    let (handdata, eqmodel) = theta_hrc::settings::hand_settings(setup, model);
    // The settings of HRC's betting setup pages where they can describe the tree; "scripted" otherwise.
    let mut settings = json!({
        "handdata": handdata,
        "eqmodel": eqmodel,
        "treeconfig": caps::with_caps(handconfig::treeconfig(&rules.before, &rules.after), &setup.caps, setup.grain),
        "engine": {"type": "montecarlo", "maxactive": rules.players_in_a_pot},
    });
    let groups = chosen.as_ref().map(|c| theta_save::groups::Groups::tables(c.0.each_ref().map(|(_, id)| id.as_str())));
    let list = called.list(None, groups, a.realize.as_ref().map(|r| realize::listed(r, a)).transpose()?)?;
    theta_save::inputs::put_list(&mut settings, &list)?;
    let abstraction = theta_save::setup::buckets(set.as_ref());
    if let Some(groups) = &chosen {
        settings["engine"]["configuration"] = groups.configuration();
    }
    // Every new save names how its flops were valued. A check-down hand writes "off", so a later
    // strategy reset is not mistaken for an old leafnet or realization file.
    settings["engine"]["flopvalues"] = match &a.realize {
        Some(r) => {
            let mut model = realize::saved_model(r)?;
            // A file says whether its flop values were those of the nodelocked game (only then: files without
            // nodelocks or with the setting off are written as before).
            if r.nodelocked_rounds(a) {
                model["nodelocks_in_rounds"] = json!(true);
            }
            model
        }
        None => json!({"type": "off"}),
    };
    let rng = mc_rng(a)?;
    let stores = McSolver::whole_hand_stores();
    let sizes = tree_sizes(a, setup, rules, &*abstraction, &[], stores);
    if a.estimate_only.is_some() {
        rules_error(script)?;
        let (size, own) = sizes?;
        return Ok(estimated(a, setup.players(), &size, &own, &theta_preflop::mc::memory::tables(model, &*abstraction)?));
    }
    check_mc_memory(a, sizes, &theta_preflop::mc::memory::tables(model, &*abstraction)?)?;
    let fgs = fgs_device(a, model, setup)?;
    let solver = fgs.build(|| theta_save::setup::monte_carlo(&list, called.scripted(), set.as_ref(), mc_sampling(a.sampling), a.seed, rng));
    // A tree built with an error is some other tree: the error comes first.
    rules_error(script)?;
    refuse_strict_realization(a)?;
    let Some(r) = &a.realize else { return finish_monte_carlo(a, solver?, settings, None, None) };
    let mut solver = solver?;
    crate::control::building_done();
    // The realization rounds sample with the run's runouts too.
    solver.set_runouts(a.runouts.unwrap_or(DEFAULT_RUNOUTS));
    // `nodelocks_in_rounds`: the nodelocks go on before the first round, and not again after the rounds.
    let nodelocked = r.nodelocked_rounds(a);
    if nodelocked {
        apply_nodelocks(a, &mut solver)?;
    }
    let report = realize::prepare(a, r, &mut solver)?;
    let mut out = finish_after_locks(a, solver, settings, None, None, nodelocked)?;
    out.text = format!("{}{}", report.text, out.text);
    out.json["realization"] = json!(report);
    Ok(out)
}

/// The `nash` operation with `subtree`: HRC's "postflop calculation", as
/// its wizard and `kq` set it up.
pub(super) fn run_subtree(a: &McOptions, args: &SubtreeArgs, called: &Called) -> Result<Output, String> {
    use theta_preflop::betting::Position;
    let setup = &called.setup;
    let n = setup.players();
    if called.rules.after == PostflopRules::Off {
        return Err("a subtree needs betting after the flop: give \"postflop\" (or a tree script)".into());
    }
    let board = Board::parse(&args.board)
        .filter(|b| b.streets.len() > 1)
        .ok_or_else(|| format!("cannot read the board \"{}\": three to five cards, like \"As9c7h\"", args.board))?;
    if args.ranges.len() != n {
        return Err(format!("{} ranges for {n} players; give one per seat (\"\" for any two cards)", args.ranges.len()));
    }
    let start = start_actions(setup, &args.start)?;
    // Who is still to act in the hand: neither folded nor all-in.
    let mut before = Position::new(setup);
    for &action in &start {
        before = before.replay(action)?;
    }
    let players: Vec<(bool, String)> = (0..n)
        .map(|p| {
            let active = !before.state.is_folded(p) && !before.state.is_all_in(p);
            // HRC gives every player a range; an empty one here means any two cards.
            let text = args.ranges[p].as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("100.0%");
            let weights = theta_preflop::mc::mask_range(&combo_weights(text)?, board.cards());
            // The settings carry the ranges as text, and the solver reads them from there.
            let text = theta_preflop::range::format_combo_range(&weights, 5);
            if text.is_empty() {
                return Err(format!("the range of player {p} ({}) has no hand left on this board", seat_names(n, setup.skip_sb)[p]));
            }
            Ok((active, text))
        })
        .collect::<Result<_, String>>()?;
    run_subtree_given(a, board, start, players, args.runout.as_deref(), called)
}

/// [`run_subtree`] once the board, the actions before it and every
/// player's range (as the text the settings carry, with whether the player
/// is still to act) are known.
pub(super) fn run_subtree_given(
    a: &McOptions,
    board: Board,
    start: Vec<theta_preflop::betting::Action>,
    players: Vec<(bool, String)>,
    runout: Option<&str>,
    called: &Called,
) -> Result<Output, String> {
    use theta_preflop::mc::McSolver;
    let Called { setup, model, rules, script, .. } = called;
    let script = script.as_deref();
    use theta_hrc::settings;
    let n = setup.players();
    let street = board.streets.len() - 1;
    let (handdata, eqmodel) = settings::hand_settings(setup, model);
    let streets = subtree_streets(&a.abstraction, street)?;
    let abstractions: Vec<Value> = streets
        .iter()
        .enumerate()
        .map(|(at, s)| match &s.id {
            Some(id) => json!({"street": at, "buckets": s.buckets, "id": id}),
            None => json!({"street": at, "buckets": s.buckets}),
        })
        .collect();
    let mut settings = json!({
        "handdata": handdata,
        "eqmodel": eqmodel,
        "treeconfig": caps::with_caps(handconfig::treeconfig_subtree(&rules.before, &rules.after), &setup.caps, setup.grain),
        "subtree": settings::subtree_settings(&board, &start, &players),
        "engine": {"type": "montecarlo", "maxactive": rules.players_in_a_pot, "configuration": {"abstractions": abstractions}},
    });
    // The fold at a check node is offered on the streets whose buckets are
    // numbered per player (`qa.a(JsonObject)` returning the policy).
    let first = rules.check.0[0];
    let policy = |at: usize| if streets[at].buckets.is_some_and(|b| b < 0) { first } else { CheckNode::Plain };
    let rules = theta_save::inputs::Rules { check: CheckRules([first, policy(1), policy(2), policy(3)]), ..rules.clone() };
    let called = &Called { rules: rules.clone(), realization: None, setup: setup.clone(), model: model.clone(), script: called.script.clone(), engine: called.engine, typed: called.typed.clone() };
    let config = settings::abstraction_config(&settings)?.ok_or("no abstractions")?;
    let set = theta_preflop::abstraction::build(&config, theta_preflop::abstraction::Registry::global())?;
    settings::write_bucket_counts(&mut settings, &set, n);
    let stores = McSolver::subtree_stores([169, set.num_buckets(1), set.num_buckets(2), set.num_buckets(3)]);
    let subtree = settings::subtree_of(&settings, n)?.ok_or("no subtree")?;
    let active: Vec<bool> = players.iter().map(|p| p.0).collect();
    let groups = theta_save::groups::Groups::of(&config.streets, &set, &subtree, &active)?;
    let list = called.list(Some(theta_save::inputs::From { board: &board, line: &start, ranges: &subtree.ranges }), Some(groups), None)?;
    theta_save::inputs::put_list(&mut settings, &list)?;
    let sizes = tree_sizes(a, setup, &rules, &set, &start, stores);
    if a.estimate_only.is_some() {
        rules_error(script)?;
        let (size, own) = sizes?;
        return Ok(estimated(a, setup.players(), &size, &own, &theta_preflop::mc::memory::tables(model, &set)?));
    }
    check_mc_memory(a, sizes, &theta_preflop::mc::memory::tables(model, &set)?)?;
    let view = SubtreeView::new(set.clone(), &subtree, runout)?;
    let rng = mc_rng(a)?;
    let fgs = fgs_device(a, model, setup)?;
    let solver = fgs.build(|| theta_save::setup::monte_carlo(&list, called.scripted(), Some(&set), mc_sampling(a.sampling), a.seed, rng));
    rules_error(script)?;
    let mut out = finish_monte_carlo(a, solver?, settings.clone(), None, Some(&view))?;
    if a.full {
        out.json["settings"] = theta_save::inputs::without_ours(&settings);
    }
    Ok(out)
}

/// The decisions of a postflop calculation with the hands behind their
/// buckets, on the board of `view`. The range with which each player reaches
/// a node is its range at the start times the strategy of its actions on
/// the way (`lq.a(DecisionNode, oj, long[], int)`).
#[allow(clippy::too_many_arguments)]
pub(super) fn subtree_nodes(
    solver: &theta_preflop::mc::McSolver,
    view: &SubtreeView,
    seats: &[String],
    full: bool,
    detail: &detail::Detail,
    index: usize,
    reach: &[Vec<f64>],
    chosen: Option<&selection::Chosen>,
    nodes: &mut Vec<Value>,
    text: &mut String,
) -> Result<(), String> {
    use theta_preflop::mc::NodeKind as McNode;
    use theta_preflop::range::format_combo_range;
    theta_preflop::interrupt::check()?;
    // A part of the tree: what is not on the way to a node shown is not looked at; the
    // decisions on the way are worked out for the ranges they pass on, and not shown.
    if chosen.is_some_and(|c| !c.on_way.contains(&index)) {
        return Ok(());
    }
    let shown = chosen.is_none_or(|c| c.shows(index));
    let mut scratch = String::new();
    let text = if shown { text } else { &mut scratch };
    let node = &solver.nodes[index];
    let path = node.path_string();
    let d = match &node.kind {
        McNode::Decision(d) => d,
        McNode::End(e) => {
            if full && shown {
                let n = seats.len();
                let equity: Vec<Vec<f64>> = (0..n).map(|p| detail.in_chips(&(0..e.outcome_count()).map(|o| e.equity(o)[p]).collect::<Vec<_>>())).collect();
                nodes.push(json!({"path": path, "type": "end", "players": e.players, "equity": equity}));
            }
            return Ok(());
        }
    };
    text.push_str(&format!("\n{path} {} to act\n", seats[d.actor]));
    let per_bucket: Vec<Vec<f64>> = (0..d.buckets()).map(|b| d.shown(b)).collect();
    let mut value = json!({
        "path": path, "type": "decision", "player": d.actor, "seat": seats[d.actor],
        "street": d.street, "visits": d.visits(), "buckets": d.buckets(),
    });
    // The bucket of every combo, when the board shown reaches this street.
    let buckets = match view.boards.get(..=d.street) {
        Some(boards) if !reach.is_empty() => view.set.combo_buckets(d.street, boards, d.actor)?,
        _ => None,
    };
    let overall = d.node_shown();
    // (Per combo: 1 where its bucket has no strategy.)
    let missing: Option<Vec<f64>> = buckets.as_ref().map(|b| b.iter().map(|&b| f64::from(b >= 0 && per_bucket[b as usize][0].is_nan())).collect());
    let mut actions = Vec::new();
    let mut below = Vec::new();
    for (i, &child) in d.children.iter().enumerate() {
        let label = format_path(&solver.nodes[child].edge);
        let label = label.trim_start_matches('[').trim_end_matches(']').to_string();
        let mut action = json!({"action": label});
        match &buckets {
            Some(buckets) => {
                let mine = &reach[d.actor];
                // How often each hand of the range takes this action: as the solver plays it, and as it is shown.
                let mut next = reach.to_vec();
                for (c, r) in next[d.actor].iter_mut().enumerate() {
                    *r *= if *r > 0.0 && buckets[c] >= 0 { d.average(buckets[c] as usize)[i] } else { 0.0 };
                }
                below.push(next);
                let shown: Vec<f64> =
                    (0..mine.len()).map(|c| if mine[c] > 0.0 && buckets[c] >= 0 { per_bucket[buckets[c] as usize][i] } else { 0.0 }).collect();
                let played: Vec<f64> = shown.iter().map(|&s| or_nothing(s)).collect();
                let frequency = if mine.iter().any(|&r| r > 0.0) { mean_of_the_solved(&shown, |c| mine[c]) } else { 0.0 };
                let range = format_combo_range(&played, 3);
                let short: String = if range.len() > 150 { format!("{}..", &range[..150]) } else { range.clone() };
                text.push_str(&format!("  {label:<8} {}  {short}\n", percent_or_none(frequency)));
                action["frequency"] = json!(frequency);
                action["range"] = json!(range);
            }
            None => {
                // Over all boards: the node's own strategy sums.
                let frequency = overall.as_ref().map_or(f64::NAN, |o| o[i]);
                text.push_str(&format!("  {label:<8} {}  (all hands and boards)\n", percent_or_none(frequency)));
                action["frequency"] = json!(frequency);
                below.push(Vec::new());
            }
        }
        if full {
            action["strategy"] = json!(per_bucket.iter().map(|row| row[i]).collect::<Vec<f64>>());
        }
        actions.push(action);
    }
    if buckets.is_some() {
        value["range"] = json!(format_combo_range(&reach[d.actor], 3));
    }
    value["actions"] = json!(actions);
    let unsolved = match &missing {
        Some(missing) => unsolved::Unsolved::of_combos(missing, &reach[d.actor]),
        None => unsolved::Unsolved::of_buckets(&per_bucket),
    };
    unsolved::Unsolved::say(unsolved, &mut value, text);
    if shown {
        detail::mc_node(solver, index, detail, &mut value)?;
        if buckets.is_some() {
            detail::combo_node(solver, index, detail, &view.boards, &view.set, &mut value)?;
        }
        nodes.push(value);
    }
    for (&child, reach) in d.children.iter().zip(&below) {
        subtree_nodes(solver, view, seats, full, detail, child, reach, chosen, nodes, text)?;
    }
    Ok(())
}

/// What the locks of a run will do to the decision with this number, reached
/// by this path, as far as its size goes: [`apply_frequency_lock`] and
/// [`apply_mc_lock`] before they happen. Two locks naming one action in
/// different ways (by number and by label) count as two.
pub(super) fn planned_locks(a: &McOptions, index: usize, path: &[theta_preflop::betting::Action]) -> theta_preflop::mc::PlannedLocks {
    let mut label = None;
    let mut here = |node: &Selector| match node {
        Selector::Index(i) => *i == index,
        Selector::Label(wanted) => {
            let label = label.get_or_insert_with(|| strip(&format_path(path)).replace(' ', ""));
            strip(wanted).replace(' ', "") == *label
        }
    };
    let mut actions: Vec<String> = Vec::new();
    for lock in &a.locks {
        if here(&lock.node) {
            actions.push(match &lock.action {
                Selector::Index(i) => format!("#{i}"),
                Selector::Label(label) => strip(label).replace(' ', ""),
            });
        }
    }
    actions.sort();
    actions.dedup();
    let mut frequency_lock = false;
    for lock in &a.frequency_locks {
        if here(&lock.node) {
            // With no target and no edge the lock is removed (`Decision::set_targets`).
            frequency_lock = lock.targets.iter().any(|&t| t >= 0.0) || lock.edge.iter().any(|&e| e != 0.0);
        }
    }
    theta_preflop::mc::PlannedLocks { locked_actions: actions.len(), frequency_lock }
}

/// Refuses a Monte Carlo tree whose predicted size (tree and lookup tables, exact to the
/// allocation) is above the memory limit ([`theta_preflop::resources::check_memory`]), before it is
/// built. A tree that could not be sized is left to the build, which reports the problem itself.
pub(super) fn check_mc_memory(
    a: &McOptions,
    sizes: Result<(theta_preflop::mc::TreeSize, theta_preflop::mc::OwnSize), String>,
    tables: &[theta_preflop::mc::memory::Table],
) -> Result<(), String> {
    let Ok((_, own)) = sizes else { return Ok(()) };
    let bytes = own.total_bytes() + tables.iter().map(|t| t.bytes).sum::<u64>();
    theta_preflop::resources::check_memory("this Monte Carlo tree", bytes, a.memory_mb)
        .map_err(|e| format!("{e} (estimate_only: true shows the size by street)"))
}

/// [`theta_preflop::mc::McSolver::tree_sizes`] with the caller's cancel flag and
/// the locks of the run, for trees of at most `estimate_limit` nodes (a
/// hundred million unless the caller says otherwise; 0: of any size).
pub(super) fn tree_sizes(
    a: &McOptions,
    setup: &HandSetup,
    rules: &theta_save::inputs::Rules,
    abstraction: &dyn theta_preflop::mc::Buckets,
    start: &[theta_preflop::betting::Action],
    stores: [theta_preflop::mc::StoreKind; 4],
) -> Result<(theta_preflop::mc::TreeSize, theta_preflop::mc::OwnSize), String> {
    use theta_preflop::mc::McSolver;
    let control = crate::control::current();
    let cancel = control.as_ref().map(|c| &*c.cancel);
    let limit = a.estimate_only.unwrap_or_else(default_estimate_limit);
    let plan = |index: usize, path: &[theta_preflop::betting::Action]| planned_locks(a, index, path);
    let locks: Option<theta_preflop::mc::LockPlan> = if a.locks.is_empty() && a.frequency_locks.is_empty() { None } else { Some(&plan) };
    McSolver::tree_sizes(setup, rules.players_in_a_pot, &rules.before, &rules.after, rules.check, abstraction, start, stores, limit, cancel, locks)
}

/// The memory of a tree as the operations return it. At the top level HRC's
/// estimate (`mp`), untouched. Under `own` what this program holds for the
/// tree: `measured` on a tree that was built, predicted otherwise (the two
/// agree to the byte for a tree as it is built). Under `tables` the lookup
/// tables of the run, measured, and under `total` the two together.
pub(super) fn memory_json(size: &theta_preflop::mc::TreeSize, own: &theta_preflop::mc::OwnSize, measured: bool, tables: &[theta_preflop::mc::memory::Table]) -> Value {
    use theta_preflop::mc::memory::{own_size_text, size_text};
    let sized = |bytes: u64| json!({"bytes": bytes, "size": own_size_text(bytes)});
    let own_streets: serde_json::Map<String, Value> = ["preflop", "flop", "turn", "river"]
        .iter()
        .enumerate()
        .map(|(s, name)| (name.to_string(), sized(own.decision_bytes[s])))
        .collect();
    let table_bytes: u64 = tables.iter().map(|t| t.bytes).sum();
    let mut own_json = sized(own.total_bytes());
    own_json["streets"] = Value::Object(own_streets);
    own_json["ends"] = sized(own.end_bytes);
    own_json["path_bytes"] = json!(own.path_bytes);
    own_json["measured"] = json!(measured);
    let mut tables_json = sized(table_bytes);
    tables_json["parts"] = tables.iter().map(|t| json!({"name": t.name, "bytes": t.bytes, "size": own_size_text(t.bytes)})).collect();
    let streets: serde_json::Map<String, Value> = ["preflop", "flop", "turn", "river"]
        .iter()
        .enumerate()
        .map(|(s, name)| {
            let bytes = size.decision_bytes[s];
            (name.to_string(), json!({"decisions": size.decisions[s], "bytes": bytes, "size": size_text(bytes)}))
        })
        .collect();
    let mut value = json!({
        "decisions": size.total_decisions(),
        "bytes": size.total_bytes(),
        "size": size_text(size.total_bytes()),
        "streets": streets,
        "ends": {"nodes": size.ends, "bytes": size.end_bytes, "size": size_text(size.end_bytes)},
        "own": own_json,
        "tables": tables_json,
        "total": sized(own.total_bytes() + table_bytes),
    });
    if measured {
        value["allocated_bytes"] = json!(own.total_bytes());
    }
    value
}

/// `estimate_only` with the time and the memory check ("estimate first"): `estimate` {memory_bytes,
/// ram_bytes, memory_limit, fits_in_memory, threads, est_seconds, est_seconds_range, method}.
/// Time: dealt hands / a rate measured on one heads-up 20bb tree with postflop play (2M deals in
/// 2.7 s on 11 threads of an M3 Pro, about 175k deals per CPU-second), scaled by players / 2;
/// a rough figure (range a third to three times).
fn estimated(a: &McOptions, players: usize, size: &theta_preflop::mc::TreeSize, own: &theta_preflop::mc::OwnSize, tables: &[theta_preflop::mc::memory::Table]) -> Output {
    let bytes = own.total_bytes() + tables.iter().map(|t| t.bytes).sum::<u64>();
    let mut out = size_output(size, own, tables);
    let ram = theta_pio::theta_postflop::estimate::physical_memory();
    // The limit a run enforces ([`check_mc_memory`]).
    let limit = theta_preflop::resources::memory_limit(a.memory_mb);
    let threads = theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::MonteCarlo, a.threads);
    let speedup = 1.0 + (threads.min(11).max(1) - 1) as f64 * 0.55;
    let cpu = a.iterations as f64 / 175_000.0 * (players.max(2) as f64 / 2.0);
    // This machine's measured speed against the model's (theta tune), within 4x either way.
    let scale = theta_preflop::tuning::speed("mc_estimate_scale").map_or(1.0, |x| x.clamp(0.25, 4.0));
    let secs = cpu / speedup * scale;
    out.json["estimate"] = json!({
        "memory_bytes": bytes, "ram_bytes": ram, "memory_limit": limit, "fits_in_memory": limit.is_none_or(|l| bytes <= l),
        "threads": threads, "iterations": a.iterations, "est_seconds": secs, "est_seconds_range": [secs / 3.0, secs * 3.0],
        "method": "dealt hands / about 175k deals per CPU-second (measured on a heads-up 20bb Monte Carlo tree with postflop play, M3 Pro), \
                   x players / 2, threads at 55% efficiency, x speed_scale (this machine's measured speed against that model, theta tune; 1 untuned); \
                   rough: a third to three times",
        "speed_scale": scale,
    });
    out.text.push_str(&format!("\nTime: about {:.0} s ({:.0} to {:.0} s) for {} hands on {} threads (rough)", secs, secs / 3.0, secs * 3.0, a.iterations, threads));
    out
}

/// The result of `estimate_only`: first what this program will use, the
/// tree and then the lookup tables, then for reference the text of HRC's
/// tree page and its tooltip.
fn size_output(size: &theta_preflop::mc::TreeSize, own: &theta_preflop::mc::OwnSize, tables: &[theta_preflop::mc::memory::Table]) -> Output {
    use theta_preflop::mc::memory::{own_size_text, size_text};
    let table_bytes: u64 = tables.iter().map(|t| t.bytes).sum();
    let mut text = format!(
        "Memory this program needs: {} ({} tree + {} lookup tables)\n",
        own_size_text(own.total_bytes() + table_bytes),
        own_size_text(own.total_bytes()),
        own_size_text(table_bytes)
    );
    text.push_str(&format!("Tree: {}, {} decisions, {} end nodes\n", own_size_text(own.total_bytes()), size.total_decisions(), size.ends));
    for (s, name) in ["Preflop", "Flop", "Turn", "River"].iter().enumerate() {
        text.push_str(&format!("\t{name}: {}, {} decisions\n", own_size_text(own.decision_bytes[s]), size.decisions[s]));
    }
    text.push_str(&format!("\tEnd nodes: {}\n", own_size_text(own.end_bytes)));
    text.push_str(&format!("Lookup tables (shared by all runs of a process): {}\n", own_size_text(table_bytes)));
    for table in tables {
        text.push_str(&format!("\t{}: {}\n", table.name, own_size_text(table.bytes)));
    }
    text.push_str("\nHRC's estimate of the same tree, for reference:\n");
    text.push_str(&format!("Total Nodes: {}\nTotal Tree Size: {}\n", size.total_decisions(), size_text(size.total_bytes())));
    for (s, name) in ["Preflop", "Flop", "Turn", "River"].iter().enumerate() {
        text.push_str(&format!("{name}:\n\t{}, {} nodes\n", size_text(size.decision_bytes[s]), size.decisions[s]));
    }
    text.push_str(&format!("\nEquity Caches:\n\t{}", size_text(size.end_bytes)));
    Output { json: json!({"engine": "monte_carlo", "estimate_only": true, "memory": memory_json(size, own, false, tables)}), text }
}

/// Samples, saves if asked to, and reports.
pub(super) fn finish_monte_carlo(
    a: &McOptions,
    solver: theta_preflop::mc::McSolver,
    settings: Value,
    earlier_ev: Option<Vec<f64>>,
    view: Option<&SubtreeView>,
) -> Result<Output, String> {
    finish_after_locks(a, solver, settings, earlier_ev, view, false)
}

/// [`finish_monte_carlo`]; `nodelocks_on`: the nodelocks are already on (put on before the realization rounds).
fn finish_after_locks(
    a: &McOptions,
    mut solver: theta_preflop::mc::McSolver,
    settings: Value,
    earlier_ev: Option<Vec<f64>>,
    view: Option<&SubtreeView>,
    nodelocks_on: bool,
) -> Result<Output, String> {
    crate::control::building_done();
    let iterations_before = solver.iterations;
    let sampled = sample_after_locks(a, &mut solver, &settings, nodelocks_on, earlier_ev.as_deref())?;
    report_monte_carlo(a, &solver, &settings, earlier_ev, view, iterations_before, sampled)
}

/// What [`sample_monte_carlo`] found on the way: the convergence indicator, whether it was
/// stopped, HRC's warnings, why a file that was asked for is not written (`theta_runtime::unsaved`), and what became of the rare spots.
pub(crate) type Sampled = (Option<f64>, bool, Vec<Value>, Option<String>, Option<rarespots::Answer>);

/// The part of [`finish_monte_carlo`] that changes the hand: locks, sampling, branches, steps,
/// and the files asked for.
impl McOptions {
    /// Whether the run has parts after its first sampling that can still fail (locks, a branch,
    /// steps): a live session then keeps a copy of the hand to go back to. (Rare spots cannot: what they refuse is refused first.)
    pub(crate) fn has_later_parts(&self) -> bool {
        !self.locks.is_empty() || !self.frequency_locks.is_empty() || self.more.has_branch() || !self.view.steps.is_empty()
    }

    /// Whether the run deals any hands.
    pub(crate) fn samples(&self) -> bool {
        self.iterations > 0 || self.more.has_branch() || self.rare_spots.is_some() || self.view.steps.iter().any(|s| matches!(s, session::Step::Iterate(_)))
    }
}

/// Boards a Monte Carlo showdown is valued over when the call does not say
/// (`results/mc_cache_2026-12-14.md`).
pub(crate) const DEFAULT_RUNOUTS: u32 = 8;

/// Deals `deals` hands as the call's sampling does (its threads and seed): on the GPU when the call's device decision
/// chose it ([`choose_device`]), else on the CPU.
fn mc_sample(a: &McOptions, solver: &mut theta_preflop::mc::McSolver, deals: u64) -> Result<(), String> {
    solver.sample_deals(deals, mc_threads(a), a.seed)
}

/// The call's CPU threads as the sampling takes them: `None` for `threads: 1` (the hand's own generator, which
/// `rng_state` sets), else the threads that share the regrets (a machine may resolve them to one).
pub(super) fn mc_threads(a: &McOptions) -> Option<usize> {
    match a.threads {
        1 => None,
        t => Some(theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::MonteCarlo, t)),
    }
}

/// What a realization hand under gpu_only means. The deals that value the flop with the realization run on the CPU only.
/// `THETA_DEVICE=gpu_only` is about the flops (all of them on the GPU, `realize::solve_flop`), so those deals run on the
/// CPU and the answer says it; the `device` argument is about this engine's deals, and the leaf net solves no flop: both
/// are refused, before the first round.
fn refuse_strict_realization(a: &McOptions) -> Result<(), String> {
    let Some(r) = &a.realize else { return Ok(()) };
    let strict = theta_runtime::device::requested(a.device)? == Wanted::GpuOnly;
    if strict && (a.device == Some(Wanted::GpuOnly) || r.settings.leafnet) {
        return Err(theta_runtime::fault::said::gpu().text(format!("{}gpu_only: the deals of a hand with equity realization at the flop run on the CPU", theta_runtime::device::DEVICE_REFUSED)));
    }
    Ok(())
}

/// The device of the call's future hands (FGS), decided before the tree is built.
fn fgs_device(a: &McOptions, model: &EquityModel, setup: &HandSetup) -> Result<super::fgsdevice::FgsDevice, String> {
    super::fgsdevice::FgsDevice::choose(model, setup, a.device, theta_preflop::mc_gpu::refusal())
}

/// The device of the call's deals, decided before the first one (every sampling checks the hand again,
/// `McSolver::sample_deals`). A call that deals nothing and names no device decides nothing: a look at a hand works
/// under `THETA_DEVICE=gpu_only` too.
fn choose_device(a: &McOptions, solver: &mut theta_preflop::mc::McSolver) -> Result<(), String> {
    let nodelocks = !a.locks.is_empty() || !a.frequency_locks.is_empty();
    let steps = a.view.steps.iter().any(|s| matches!(s, session::Step::Iterate(s) if s.iterations > 0));
    let deals = a.iterations > 0 || a.more.deals() > 0 || a.rare_spots.is_some() || steps || (nodelocks && a.lock_after > 0);
    let asked = a.device.is_some_and(|d| d != Wanted::Auto);
    if !deals && !asked {
        solver.forget_device();
        return Ok(());
    }
    let mut requested = theta_runtime::device::requested(a.device)?;
    if a.realize.is_some() && requested == Wanted::GpuOnly {
        // The flops' (`refuse_strict_realization` let it through): the deals are on the CPU, said in the answer.
        requested = Wanted::Gpu;
    }
    let why = if a.rng_state.is_some() {
        Some("rng_state is a state of the CPU's generator, to repeat a run of the CPU")
    } else if requested == Wanted::GpuOnly && (a.more.solves_branch() || a.rare_spots.is_some()) {
        Some(branch::BRANCH_ON_CPU)
    } else {
        None
    };
    solver.choose_device_with_locks(requested, why.map(String::from), nodelocks)
}

/// The call's nodelocks: `lock_after` deals, then the frequency locks and the locks, then `reset`. Nothing without a
/// nodelock.
pub(super) fn apply_nodelocks(a: &McOptions, solver: &mut theta_preflop::mc::McSolver) -> Result<(), String> {
    use theta_preflop::mc::NodeKind as McNode;
    if a.locks.is_empty() && a.frequency_locks.is_empty() {
        return Ok(());
    }
    mc_sample(a, solver, a.lock_after)?;
    solver.changed_without_deals(session::NODELOCKED);
    for lock in &a.frequency_locks {
        apply_frequency_lock(solver, lock)?;
    }
    for lock in &a.locks {
        apply_mc_lock(solver, lock)?;
    }
    if a.reset != ResetArg::None {
        for node in &mut solver.nodes {
            if let McNode::Decision(decision) = &mut node.kind {
                decision.reset(a.reset == ResetArg::All);
            }
        }
    }
    // The deals before the locks were played in another game: the seats' EVs and the deal count start again here
    // (as the enumerated engine's count after its locks); the nodes keep their updates. A call that deals
    // nothing more over the whole tree keeps them (its EVs are then the last ones there are; a branch run adds none).
    let deals_more = a.iterations > 0 || a.view.steps.iter().any(|s| matches!(s, session::Step::Iterate(s) if s.iterations > 0));
    if a.lock_after > 0 && deals_more {
        solver.count_evs_from_here();
    }
    Ok(())
}

pub(super) fn sample_monte_carlo(a: &McOptions, solver: &mut theta_preflop::mc::McSolver, settings: &Value) -> Result<Sampled, String> {
    sample_after_locks(a, solver, settings, false, None)
}

/// [`sample_monte_carlo`]; `nodelocks_on`: the nodelocks are already on, [`apply_nodelocks`] is not run again. `earlier_ev`: the EVs a
/// file keeps when this call deals nothing over the whole tree.
fn sample_after_locks(a: &McOptions, solver: &mut theta_preflop::mc::McSolver, settings: &Value, nodelocks_on: bool, earlier_ev: Option<&[f64]>) -> Result<Sampled, String> {
    // A file that cannot be written is said before the sampling, not after it.
    for path in [&a.more.save_viewer, &a.save].into_iter().flatten() {
        theta_runtime::files::check_writable(path.as_ref()).map_err(|e| format!("{path}: {e}"))?;
    }
    rarespots::check(a, solver)?;
    let (started, dealt) = (std::time::Instant::now(), solver.dealt());
    solver.set_runouts(a.runouts.unwrap_or(DEFAULT_RUNOUTS));
    choose_device(a, solver)?;
    let sample = |solver: &mut theta_preflop::mc::McSolver, deals: u64| mc_sample(a, solver, deals);
    if !nodelocks_on {
        apply_nodelocks(a, &mut *solver)?;
    }
    let (ci, mut cancelled, mut warnings) = branch::sample_more(a, &mut *solver, &sample)?;
    let sampled = solver.iterations > 0;
    session::run_mc(&a.view.steps, &mut *solver, &sample, sampled)?;
    let mut rare_spots = None;
    if let (Some(path), true, false) = (&a.save, a.rare_spots.is_some(), cancelled) {
        // (A pass can take longer than the solve, and somebody may end the program in it. Whether the file can be written is said at the end.)
        drop(write_hand(solver, settings, earlier_ev, path, FileKind::Complete));
    }
    if !cancelled {
        if let Some((done, stopped)) = rarespots::run(a, solver)? {
            (rare_spots, cancelled) = (Some(done), stopped);
        }
    }
    if a.samples() {
        note_stretch(a, solver, solver.dealt() - dealt, started.elapsed().as_secs_f64());
    }
    // Not written after all (a full disk): what was sampled or found by a step (a best response) is answered, marked as not saved. A
    // call without either was only to write the file: an error. (By what was asked, not by the solver's count of deals: a branch's
    // deals are not in it.)
    let solved = a.samples() || !a.view.steps.is_empty();
    let mut unsaved = None;
    for (path, kind) in [(&a.more.save_viewer, FileKind::Viewer), (&a.save, FileKind::Complete)] {
        if let Some(Err(e)) = path.as_ref().map(|p| write_hand(solver, settings, earlier_ev, p, kind)) {
            if !solved {
                return Err(e.into());
            }
            unsaved.get_or_insert(e.into());
        }
    }
    if a.save.is_some() && unsaved.is_none() {
        warnings.extend(solver.notes.not_carried_over().map(|said| json!({"code": "not_in_the_file", "message": said})));
    }
    Ok((ci, cancelled, warnings, unsaved, rare_spots))
}

/// What a hand is written as.
#[derive(Clone, Copy)]
enum FileKind {
    /// With all its numbers: it can be solved on.
    Complete,
    /// A viewer save: to look at.
    Viewer,
}

/// Writes the hand as it is. `earlier_ev`: the players' EVs of the file it was read from, kept where nothing was dealt since.
fn write_hand(solver: &theta_preflop::mc::McSolver, settings: &Value, earlier_ev: Option<&[f64]>, path: &str, kind: FileKind) -> Result<(), theta_runtime::error::Error> {
    let mut save = theta_save::Save::of_solver(solver, settings.clone())?;
    // (What the answer shows; `stale` says where they are of earlier strategies.)
    if let Some(ev) = earlier_ev.filter(|_| solver.iterations == 0) {
        save.set_after(ev);
    }
    match kind {
        FileKind::Complete => save.write_file(path)?,
        FileKind::Viewer => save.viewer().write_file(path)?,
    }
    Ok(())
}

/// Notes this call's deals and the machine for the hand's files (`theta_runtime::file_notes`).
fn note_stretch(a: &McOptions, solver: &mut theta_preflop::mc::McSolver, deals: u64, seconds: f64) {
    let run = solver.run_block().unwrap_or_default();
    let gpu = solver.gpu().filter(|g| g.deals() > 0).map(|g| g.device().to_string());
    let asked = a.device.filter(|d| matches!(d, Wanted::Gpu | Wanted::GpuOnly));
    let refused = match &run.gpu_failure {
        Some(e) => Some(format!("the GPU failed, the CPU went on: {e}")),
        None => run.device_note.clone().filter(|_| asked.is_some() && gpu.is_none()),
    };
    let before = solver.notes.last_stretch().iterations_to.unwrap_or(0);
    solver.notes.solved(theta_runtime::file_notes::Stretch {
        algorithm: None,
        device: if gpu.is_some() { "gpu".into() } else { "cpu".into() },
        gpu_kernel: run.gpu_kernel.filter(|_| gpu.is_some()),
        not_on_the_gpu: run.device_note.filter(|_| gpu.is_none()),
        gpu,
        threads: mc_threads(a).unwrap_or(1),
        memory_limit: theta_preflop::resources::memory_limit(a.memory_mb),
        unit: "deals",
        iterations: (before, before.saturating_add(deals)),
        seconds,
    });
    if let Some(why) = refused {
        solver.notes.changed(before, "device", "gpu", "cpu", &why);
    }
}

/// The part of [`finish_monte_carlo`] that shows the hand. `iterations_before` is the count of
/// deals before the sampling.
pub(super) fn report_monte_carlo(
    a: &McOptions,
    solver: &theta_preflop::mc::McSolver,
    settings: &Value,
    earlier_ev: Option<Vec<f64>>,
    view: Option<&SubtreeView>,
    iterations_before: u64,
    (ci, cancelled, warnings, unsaved, rare_spots): Sampled,
) -> Result<Output, String> {
    use theta_preflop::mc::NodeKind as McNode;
    let n = solver.setup.players();

    // A call that sampled nothing (a hand built or loaded) can be given up while its result is
    // made; after a sampling the result is all there is of it, and it is made to the end.
    let _results = (solver.iterations == iterations_before && a.view.steps.is_empty()).then(crate::control::results);
    let seats = seat_names(n, solver.setup.skip_sb);
    let mut start = solver.start_equity()?;
    let mut ev = match earlier_ev {
        Some(earlier) if solver.iterations == 0 && earlier.len() == n => earlier,
        _ => solver.ev(),
    };
    let detail = a.view.detail_of(&solver.valuation.model, &solver.setup, &start)?;
    detail.convert(&mut start);
    detail.convert(&mut ev);
    let mut text = String::new();
    for p in 0..n {
        text.push_str(&format!("{:<5} start {:>10.4}  ev {:>10.4}  ({:+.4})\n", seats[p], start[p], ev[p], ev[p] - start[p]));
    }
    let mut nodes = Vec::new();
    let chosen = a.view.nodes.as_ref().map(|arg| selection::choose(solver, arg));
    if let Some(view) = view {
        let reach: Vec<Vec<f64>> = view.ranges.iter().map(|r| r.clone().unwrap_or_else(|| vec![1.0; 1326])).collect();
        let dead = *view.boards.last().unwrap();
        let reach: Vec<Vec<f64>> = reach.iter().map(|r| theta_preflop::mc::mask_range(r, dead)).collect();
        subtree_nodes(&solver, view, &seats, a.full, &detail, 0, &reach, chosen.as_ref(), &mut nodes, &mut text)?;
    }
    let every: Box<dyn Iterator<Item = usize>> = match &chosen {
        Some(chosen) => Box::new(chosen.shown.iter().copied()),
        None => Box::new(0..solver.nodes.len()),
    };
    // Each node's entry is made on its own, on every core, and the entries are put together
    // in tree order: the same result as making them one after another.
    let indices: Vec<usize> = every.filter(|_| view.is_none()).collect();
    let stop = theta_preflop::interrupt::flag();
    let full = a.full;
    let lines = if view.is_none() { theta_preflop::rare::McLines::new(solver) } else { None };
    let entry = |index: usize| -> Result<(Option<Value>, String), String> {
        if stop.as_ref().is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed)) {
            return Err(theta_preflop::interrupt::STOPPED.to_string());
        }
        let mut text = String::new();
        let node = &solver.nodes[index];
        let path = node.path_string();
        let value = match &node.kind {
            McNode::Decision(d) => {
                text.push_str(&format!("\n{path} {} to act\n", seats[d.actor]));
                let per_class: Vec<Vec<f64>> = (0..d.buckets()).map(|c| d.shown(c)).collect();
                let classes = solver.buckets_are_classes(d.street);
                let actions: Vec<Value> = d
                    .children
                    .iter()
                    .enumerate()
                    .map(|(i, &child)| {
                        let strategy: Vec<f64> = per_class.iter().map(|row| row[i]).collect();
                        describe(&solver.nodes[child].edge, &strategy, classes, full, &mut text)
                    })
                    .collect();
                let mut value = json!({
                    "path": path, "type": "decision", "player": d.actor, "seat": seats[d.actor],
                    "street": d.street, "visits": d.visits(), "actions": actions,
                });
                let unsolved = match classes {
                    true => unsolved::Unsolved::of_classes(&per_class, || lines.as_ref().map_or_else(|| vec![1.0; NUM_CLASSES], |l| l.range_at(index))),
                    false => unsolved::Unsolved::of_buckets(&per_class),
                };
                unsolved::Unsolved::say(unsolved, &mut value, &mut text);
                detail::mc_node(solver, index, &detail, &mut value)?;
                Some(value)
            }
            McNode::End(e) if full => {
                let equity: Vec<Vec<f64>> =
                    (0..n).map(|p| detail.in_chips(&(0..e.outcome_count()).map(|o| e.equity(o)[p]).collect::<Vec<_>>())).collect();
                Some(json!({"path": path, "type": "end", "players": e.players, "equity": equity}))
            }
            McNode::End(_) => None,
        };
        Ok((value, text))
    };
    for made in in_order_on_every_core(&indices, entry) {
        theta_preflop::interrupt::check()?;
        let (value, part) = made?;
        text.push_str(&part);
        nodes.extend(value);
    }
    if let Some(lines) = &lines {
        detail::mark_rare_mc(solver, lines, &detail, start.iter().sum(), &mut nodes, &seats);
    }
    let mut value = json!({
        "seats": seats, "start_equity": start, "ev": ev, "engine": "monte_carlo",
        "iterations": solver.iterations, "nodes": nodes,
        "memory": memory_json(&solver.size(), &solver.own_size(), true, &solver.tables()?),
    });
    if let Some(chosen) = &chosen {
        value["selection"] = chosen.json(solver);
    }
    if cancelled {
        value["cancelled"] = json!(true);
    }
    if let Some(run) = solver.run_block() {
        value["run"] = run.to_json();
    }
    super::fgsdevice::describe(solver.valuation.fgs_device(), &mut value);
    if let Some(view) = view {
        value["board"] = json!(Board { streets: view.boards.clone() }.to_string_by_street());
    }
    detail.describe(&solver.setup, &mut value);
    if !warnings.is_empty() {
        value["warnings"] = Value::Array(warnings);
    }
    super::leafnet::describe(settings, &solver.valuation.model, n, &mut value, &mut text);
    session::say_stale(solver.stale.as_deref(), &mut value, &mut text);
    rarespots::say(rare_spots, solver.rare_pass, &mut value, &mut text);
    if let (Some(e), Some(m)) = (unsaved, value.as_object_mut()) {
        let warning = theta_runtime::unsaved::mark(m, &e, "", |w| json!({"kind": "not_saved", "message": w}));
        text.push_str(&format!("warning: {warning}\n"));
    }
    if a.full {
        value["ev_sum"] = json!(detail.in_chips(solver.ev_sum()));
    }
    if let Some(export) = &a.export {
        value["export"] = crate::library::export_mc(&solver, export, &settings)?;
    }
    if let Some(ci) = ci {
        // HRC's "CI: %.2f"; "CI: ~" while there is no estimate.
        value["ci"] = if ci.is_nan() { Value::Null } else { json!(ci) };
        text = format!("{}\n{text}", if ci.is_nan() { "CI: ~".to_string() } else { format!("CI: {ci:.2}") });
    }
    Ok(Output { json: value, text: text.trim_end().to_string() })
}

/// `make` of every item, worked out on every core, in the order of `items`. Each result
/// depends only on its item, so the list is the same as making them one after another.
pub(super) fn in_order_on_every_core<T, R>(items: &[T], make: impl Fn(T) -> R + Sync) -> Vec<R>
where
    T: Copy + Sync,
    R: Send,
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    let threads = theta_preflop::resources::threads().min(items.len() / 64).max(1);
    if threads <= 1 {
        return items.iter().map(|&item| make(item)).collect();
    }
    const BATCH: usize = 32;
    let next = AtomicUsize::new(0);
    let parts: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let first = next.fetch_add(BATCH, Ordering::Relaxed);
                        if first >= items.len() {
                            break done;
                        }
                        for i in first..(first + BATCH).min(items.len()) {
                            done.push((i, make(items[i])));
                        }
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("a worker panicked")).collect()
    });
    let mut out: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for (i, r) in parts.into_iter().flatten() {
        out[i] = Some(r);
    }
    out.into_iter().map(|r| r.expect("every item was made")).collect()
}
