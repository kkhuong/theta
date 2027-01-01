//! The tree before any calculation: the "Preview" tab of HRC's betting setup
//! page (`TreeConfigPage`) with its columns Action, Amt [BB], Player and
//! Street (`bC`, `bD`), the rows it shows under each node (`bB`), and the
//! node counts of its "Tree Statistics".
//!
//! The two are not the same tree. The preview lists the nodes of the tree
//! specification (`GameTreeSpec`, `PreviewDecisionNode`), in which a player
//! with a single continuation is a node too: the big blind who can only
//! check when everybody has folded to him. The statistics come from the
//! builder of the engine's tree (`TreeConfigPage`: `McTreeBuilder.m1939_a`
//! with a `TreeMemoryEstimate`), which makes no node there and joins the
//! action to the edge; that is the tree `estimate_only` measures and a
//! solved hand shows. So `counts` leaves the decisions with one action out,
//! and `preview_decisions` says how many the list has.

use super::{rules_error, seats_of, NashArgs};
use crate::Output;
use theta_preflop::betting::{format_path, Action, ActionKind};
use theta_preflop::tree::preview::{preview, Decision};
use theta_library::jfmt::{fixed, DecimalFormat};
use serde::{Deserialize, Serialize};
use theta_runtime::objects::placed;
use theta_runtime::warnings::Warning;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewArgs {
    nash: Value,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    lines: bool,
}

fn default_limit() -> usize {
    200_000
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["nash"],
        "properties": {
            "nash": {
                "type": "object",
                "description": "Arguments of the nash operation. The hand (stacks, blinds, antes, straddle), equity (for the \
                                bounty rule of check_nodes), engine, max_active, check_nodes, tree and postflop decide the \
                                tree; everything else is checked and ignored."
            },
            "limit": {"type": "integer", "default": 200000, "description": "Give up above this many decisions."},
            "lines": {"type": "boolean", "default": false, "description": "Also return every decision as one line, \"<actions so far>|<seat to act>|<action>;<action>;..\"."}
        }
    })
}

/// `NumberFormats.a(double)` (`pJ`): two decimals below 10, else one.
fn amount_text(big_blinds: f64) -> String {
    if big_blinds < 10.0 {
        DecimalFormat::new("0.00").format(big_blinds)
    } else {
        fixed(big_blinds, 1, false)
    }
}

/// `TreeWalker.a(TreeNode)` (`lj`): the number of the bet an action is on its
/// street, the blinds being the first before the flop.
fn bet_count(decisions: &[Decision], at: usize, action: usize) -> usize {
    let street = decisions[at].street;
    let raises = |actions: &[Action]| actions.iter().filter(|a| a.kind == ActionKind::Raise && a.street == street).count();
    let mut count = usize::from(street == 0) + raises(&decisions[at].edges[action].actions);
    let mut node = at;
    while let Some((parent, edge)) = decisions[node].parent {
        if decisions[parent].street != street {
            break;
        }
        count += raises(&decisions[parent].edges[edge].actions);
        node = parent;
    }
    count
}

/// `bC.a(TreeNode)`: the text of the Action column.
fn label(decisions: &[Decision], at: usize, action: usize) -> String {
    match decisions[at].edges[action].actions[0].kind {
        ActionKind::Fold => "F".to_string(),
        ActionKind::Check => "X".to_string(),
        ActionKind::Call => "C".to_string(),
        ActionKind::Raise => match bet_count(decisions, at, action) {
            1 => "B".to_string(),
            2 => "R ".to_string(),
            n => format!("{n}B "),
        },
    }
}

/// `bB.getChildren`: the rows HRC lists under a node, each an action of some
/// decision. Before the flop a node's rows are its actions but the first
/// (the fold), followed by those of the decision the fold leads to, and so
/// on until a decision that has a check among them; after the flop they are
/// the node's own actions, without a fold that is offered beside a check.
fn rows(decisions: &[Decision], start: usize) -> Vec<[usize; 2]> {
    let mut out = Vec::new();
    let mut at = start;
    loop {
        let d = &decisions[at];
        let kind = |i: usize| d.edges[i].actions[0].kind;
        if d.street != 0 {
            let first = usize::from(d.edges.len() > 1 && kind(1) == ActionKind::Check);
            out.extend((first..d.edges.len()).map(|i| [at, i]));
            break;
        }
        out.extend((1..d.edges.len()).map(|i| [at, i]));
        if (1..d.edges.len()).any(|i| kind(i) == ActionKind::Check) {
            break;
        }
        match d.edges[0].child {
            Some(next) => at = next,
            None => break,
        }
    }
    out
}

/// The tree of a hand, as the operation answers it.
#[derive(Serialize)]
pub struct Preview {
    seats: Vec<String>,
    positions: Vec<String>,
    big_blind: f64,
    start_equity: Vec<f64>,
    columns: [&'static str; 4],
    counts: Counts,
    preview_decisions: usize,
    root_rows: Vec<[usize; 2]>,
    pub decisions: Vec<DecisionShown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lines: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<Warning>,
}

/// Nodes of the engine's tree.
#[derive(Serialize)]
struct Counts {
    preflop: usize,
    flop: usize,
    turn: usize,
    river: usize,
    decisions: usize,
    ends: usize,
    nodes: usize,
}

#[derive(Serialize)]
pub struct DecisionShown {
    index: usize,
    pub path: String,
    parent: Option<[usize; 2]>,
    player: usize,
    seat: String,
    position: String,
    street: u8,
    street_name: &'static str,
    pub actions: Vec<ActionShown>,
    rows: Vec<[usize; 2]>,
}

#[derive(Serialize)]
pub struct ActionShown {
    pub action: String,
    #[serde(serialize_with = "kind_in_words")]
    pub kind: ActionKind,
    label: String,
    amount: f64,
    pub amount_bb: f64,
    amount_text: String,
    pub all_in: bool,
    /// The decision it leads to; None: an end.
    pub child: Option<usize>,
}

fn kind_in_words<S: serde::Serializer>(kind: &ActionKind, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(match kind {
        ActionKind::Fold => "fold",
        ActionKind::Check => "check",
        ActionKind::Call => "call",
        ActionKind::Raise => "raise",
    })
}

/// The tree of `nash`, the operation's arguments, for another operation. (What its ranges are warned of is that one's to say.)
pub fn of(nash: Value, limit: usize) -> Result<Preview, String> {
    theta_preflop::range_warn::collect(|| shown(PreviewArgs { nash, limit, lines: false })).0
}

pub fn run(a: PreviewArgs) -> Result<Output, String> {
    let p = shown(a)?;
    let Counts { preflop, flop, turn, river, decisions, ends, .. } = p.counts;
    let mut text = format!("{decisions} decisions (preflop {preflop}, flop {flop}, turn {turn}, river {river}), {ends} ends\n");
    if decisions == 0 {
        text.push_str("The tree has zero nodes with nothing left to calculate.");
    }
    // The first two levels, as HRC's preview opens.
    for &[at, action] in &p.root_rows {
        let d = &p.decisions[at];
        let row = &d.actions[action];
        text.push_str(&format!("{:<4} {:>8} {:<5} {}\n", row.label, row.amount_text, d.position, d.street_name));
    }
    Ok(Output { json: json!(p), text: text.trim_end().to_string() })
}

fn shown(a: PreviewArgs) -> Result<Preview, String> {
    let mut args: NashArgs = placed(&a.nash).map_err(|e| format!("invalid nash arguments: {e}"))?;
    let rounded = super::rounding_warnings(&args);
    let super::called::Called { setup, model, rules, script, .. } = super::called::called(&mut args)?;
    let players = setup.players();
    // Each player's equity before the hand (the wizard's "Calculating Equity Model" step).
    let mut start_equity = theta_preflop::nash::Valuation::new(model.clone(), &setup)?.start(&setup)?;
    if matches!(model, theta_preflop::nash::EquityModel::ChipEv { .. }) {
        start_equity.iter_mut().for_each(|v| *v = setup.grain.value(*v));
    }
    let built = preview(&setup, rules.players_in_a_pot, &rules.before, &rules.after, &rules.check, a.limit);
    rules_error(script.as_deref())?;
    let (decisions, ends) = built?;

    let seats = seats_of(&setup, theta_preflop::compat::mode());
    let positions = theta_preflop::positions::hrc_names(players, setup.skip_sb).ok_or("between 1 and 10 players")?;
    const STREETS: [&str; 4] = ["PRE", "FLOP", "TURN", "RIVER"];
    let big_blind = setup.big_blind as f64;
    let mut per_street = [0usize; 4];
    let mut listed = Vec::with_capacity(decisions.len());
    let mut lines = Vec::new();
    for (index, d) in decisions.iter().enumerate() {
        // A position with a single continuation is a row of the preview, not a node of the tree.
        if d.edges.len() > 1 {
            per_street[d.street as usize] += 1;
        }
        let actions = d
            .edges
            .iter()
            .enumerate()
            .map(|(i, edge)| {
                let first = edge.actions[0];
                let amount_bb = first.amount as f64 / big_blind;
                ActionShown {
                    action: format_path(&edge.actions).trim_matches(['[', ']']).into(),
                    kind: first.kind,
                    label: label(&decisions, index, i),
                    amount: setup.grain.chips(first.amount),
                    amount_bb,
                    amount_text: format!("{} ", amount_text(amount_bb)),
                    all_in: first.all_in,
                    child: edge.child,
                }
            })
            .collect();
        listed.push(DecisionShown {
            index,
            path: format_path(&d.path),
            parent: d.parent.map(|(p, e)| [p, e]),
            player: d.actor,
            seat: seats[d.actor].clone(),
            position: positions[d.actor].clone(),
            street: d.street,
            street_name: STREETS[d.street as usize],
            actions,
            rows: rows(&decisions, index),
        });
        if a.lines {
            let edges: Vec<String> = d.edges.iter().map(|e| format_path(&e.actions)).collect();
            lines.push(format!("{}|{}|{}", format_path(&d.path), d.actor, edges.join(";")));
        }
    }
    let [preflop, flop, turn, river] = per_street;
    let counted = preflop + flop + turn + river;
    Ok(Preview {
        seats,
        positions,
        big_blind: setup.grain.chips(setup.big_blind),
        start_equity,
        columns: ["Action", "Amt [BB]", "Player", "Street"],
        counts: Counts { preflop, flop, turn, river, decisions: counted, ends, nodes: counted + ends },
        preview_decisions: decisions.len(),
        root_rows: if decisions.is_empty() { Vec::new() } else { rows(&decisions, 0) },
        decisions: listed,
        lines: a.lines.then_some(lines),
        warnings: rounded,
    })
}

// ---------------------------------------------------------------- preflop_memory

/// `preflop_memory`: before a preflop build, the RAM and GPU memory the game needs and where it
/// will solve (GPU or CPU). The tree is counted here (Monte Carlo: `nash` with `estimate_only`;
/// enumerated: `tree_preview`) and priced by theta-preflop's `memory` module.
///
/// Where it solves: on the CPU. theta's Metal path is the postflop DCFR kernel only
/// (theta-postflop `gpu`); the preflop engines (enumerated and Monte Carlo) have no GPU path, so a
/// large game cannot be solved on the GPU a part at a time either ("large-game mode" in GTOpen).
/// The GPU part of the answer says so, with the GPU and its memory (Apple silicon: the RAM,
/// shared), so the GUI can show it before the build.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MemoryArgs {
    nash: Value,
}

pub(crate) fn memory_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["nash"],
        "properties": {
            "nash": {"type": "object", "description": "The nash operation's arguments (the game to build). Nothing is solved."},
        }
    })
}

/// The engine a call names.
#[derive(Deserialize)]
struct Engine {
    #[serde(default)]
    engine: super::EngineArg,
}

/// What `nash` answers under `estimate_only`.
#[derive(Deserialize)]
struct Estimated {
    memory: Memory,
}

#[derive(Deserialize)]
struct Memory {
    decisions: u64,
    ends: Ends,
    own: Bytes,
    tables: Bytes,
}

#[derive(Deserialize)]
struct Ends {
    nodes: u64,
}

#[derive(Deserialize)]
struct Bytes {
    bytes: u64,
}

fn gb(b: u64) -> String {
    if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64) } else { format!("{:.0} MB", b as f64 / (1u64 << 20) as f64) }
}

pub(crate) fn memory_run(args: &Value) -> Result<Output, String> {
    use theta_preflop::memory::{exact_tree, mc_tables_peak, needed_bytes, BASE_BYTES};
    let a: MemoryArgs = crate::parse(args)?;
    let mut nash = a.nash.clone();
    let m = nash.as_object_mut().ok_or("nash: an object of the nash operation's arguments")?;
    for k in ["save", "estimate_only", "plots", "export", "pio_export", "json_export"] {
        m.remove(k);
    }
    let Engine { engine } = placed(&nash).map_err(|e| format!("invalid nash arguments: {e}"))?;
    let monte_carlo = matches!(engine, super::EngineArg::MonteCarlo);
    let (tree_bytes, tables_bytes, detail) = if monte_carlo {
        let mut q = nash.clone();
        q["estimate_only"] = json!(true);
        let Estimated { memory } = theta_runtime::words::part(&crate::call("nash", &q)?.json).map_err(|e| format!("the estimate: {e}"))?;
        (memory.own.bytes, mc_tables_peak(memory.tables.bytes), json!({"decisions": memory.decisions, "ends": memory.ends.nodes, "method": "the tree is counted, not built (nash estimate_only): bytes as this program holds them, and the run's lookup tables"}))
    } else {
        let p = of(nash, 2_000_000)?;
        let actions: usize = p.decisions.iter().map(|d| d.actions.len()).sum();
        let ends = p.counts.ends;
        let (tree, tables) = exact_tree(actions as u64, ends as u64, p.seats.len());
        (tree, tables, json!({"decisions": p.counts.decisions, "actions": actions, "ends": ends,
            "method": "decisions, actions and end nodes counted (tree_preview), priced per node: 4 rows of 169 doubles per action, reach and outcome rows per end; plus the equity tables"}))
    };
    let needed = needed_bytes(tree_bytes, tables_bytes);
    let total = theta_preflop::sysinfo::total_memory();
    let available = theta_preflop::sysinfo::available_memory();
    let limit = theta_preflop::resources::memory_limit(None);
    let fits = limit.or(total).is_none_or(|l| needed <= l);
    let gpu_name = theta_preflop::sysinfo::gpu();
    let apple = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let why_cpu = "theta's GPU (Metal) path is the postflop DCFR kernel only; the preflop engines (enumerated and Monte Carlo) solve on the CPU, so there is no GPU mode for a preflop game, whole or a part at a time";
    let value = json!({
        "engine": if monte_carlo { "monte_carlo" } else { "enumerated" },
        "ram": {"needed_bytes": needed, "needed": gb(needed), "tree_bytes": tree_bytes, "tables_bytes": tables_bytes, "program_bytes": BASE_BYTES,
                "total_bytes": total, "available_bytes": available, "limit_bytes": limit, "fits": fits},
        "gpu": {"name": gpu_name, "unified_memory": apple, "memory_bytes": if apple { total } else { None },
                "needed_bytes": 0, "used": false, "large_game_mode": false},
        "solve_on": "cpu",
        "why_cpu": why_cpu,
        "tree": detail,
    });
    let text = format!(
        "Needs about {} of RAM ({} tree, {} tables, {} program){}; solves on the CPU: {}{}.",
        gb(needed),
        gb(tree_bytes),
        gb(tables_bytes),
        gb(BASE_BYTES),
        match (total, available) {
            (Some(t), Some(av)) => format!(" of {} ({} free)", gb(t), gb(av)),
            (Some(t), None) => format!(" of {}", gb(t)),
            _ => String::new(),
        },
        why_cpu,
        if fits { "" } else { ". It does NOT fit in memory" }
    );
    Ok(Output { json: value, text })
}

#[cfg(test)]
mod memory_tests {
    use super::*;
    use theta_preflop::memory::{BASE_BYTES, TABLE_2WH};

    #[test]
    fn preflop_memory_both_engines() {
        let pf = memory_run(&json!({"nash": {"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0}})).unwrap().json;
        assert_eq!(pf["solve_on"], "cpu");
        assert_eq!(pf["gpu"]["used"], false);
        assert!(pf["ram"]["needed_bytes"].as_u64().unwrap() >= BASE_BYTES + TABLE_2WH);
        assert_eq!(pf["ram"]["fits"], true);
        let mc = memory_run(&json!({"nash": {"stacks": [20, 20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 1000}})).unwrap().json;
        assert_eq!(mc["engine"], "monte_carlo");
        assert!(mc["ram"]["tree_bytes"].as_u64().unwrap() > 0);
    }
}
