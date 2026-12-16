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

use super::{rules_error, seat_names, EngineArg, NashArgs, PostflopArgs};
use crate::Output;
use theta_preflop::betting::{format_path, Action, ActionKind};
use theta_preflop::tree::preview::{preview, Decision};
use theta_preflop::tree::PostflopRules;
use theta_library::jfmt::{fixed, DecimalFormat};
use serde::Deserialize;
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

pub fn run(a: PreviewArgs) -> Result<Output, String> {
    let args: NashArgs = NashArgs::deserialize(&a.nash).map_err(|e| format!("invalid nash arguments: {e}"))?;
    let setup = super::handconfig::hand_of_arguments(&args)?;
    let players = setup.players();
    let auto_depth = super::fgsdepth::of_arguments(&args.equity, players)?;
    let mut model = args.equity.into_model()?;
    super::fgsdepth::apply(&mut model, auto_depth);
    let monte_carlo = args.engine == EngineArg::MonteCarlo;
    let script = args.tree.script_rules()?;
    let (rules, postflop) = match &script {
        Some(script) => {
            if !matches!(args.postflop, PostflopArgs::Off) {
                return Err("a tree script supplies the postflop rules too: leave \"postflop\" out".into());
            }
            (script.tree_rules(), if monte_carlo { script.postflop_rules() } else { PostflopRules::Off })
        }
        None => (args.tree.into_rules()?, args.postflop.into_rules()?),
    };
    if !monte_carlo && postflop != PostflopRules::Off {
        return Err("betting after the flop needs the monte_carlo engine".into());
    }
    let check = args.check_nodes.rules(model.has_bounty());
    // Each player's equity before the hand (the wizard's "Calculating Equity Model" step).
    let start_equity = theta_preflop::nash::Valuation::new(model.clone(), &setup)?.start(&setup)?;
    let max_active = args.max_active.unwrap_or(if monte_carlo { players } else { 3 });
    let built = preview(&setup, max_active, &rules, &postflop, &check, a.limit);
    rules_error(script.as_deref())?;
    let (decisions, ends) = built?;

    let seats = seat_names(players, setup.skip_sb);
    let positions = theta_library::units::position_names(players, setup.skip_sb).ok_or("between 1 and 10 players")?;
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
        let actions: Vec<Value> = d
            .edges
            .iter()
            .enumerate()
            .map(|(i, edge)| {
                let first = edge.actions[0];
                let kind = match first.kind {
                    ActionKind::Fold => "fold",
                    ActionKind::Check => "check",
                    ActionKind::Call => "call",
                    ActionKind::Raise => "raise",
                };
                let big_blinds = first.amount as f64 / big_blind;
                json!({
                    "action": format_path(&edge.actions).trim_matches(['[', ']']),
                    "kind": kind,
                    "label": label(&decisions, index, i),
                    "amount": first.amount as f64 / 100.0,
                    "amount_bb": big_blinds,
                    "amount_text": format!("{} ", amount_text(big_blinds)),
                    "all_in": first.all_in,
                    "child": edge.child,
                })
            })
            .collect();
        listed.push(json!({
            "index": index,
            "path": format_path(&d.path),
            "parent": d.parent.map(|(p, e)| [p, e]),
            "player": d.actor,
            "seat": seats[d.actor],
            "position": positions[d.actor],
            "street": d.street,
            "street_name": STREETS[d.street as usize],
            "actions": actions,
            "rows": rows(&decisions, index),
        }));
        if a.lines {
            let edges: Vec<String> = d.edges.iter().map(|e| format_path(&e.actions)).collect();
            lines.push(format!("{}|{}|{}", format_path(&d.path), d.actor, edges.join(";")));
        }
    }
    let counted: usize = per_street.iter().sum();
    let mut value = json!({
        "seats": seats,
        "positions": positions,
        "big_blind": setup.big_blind as f64 / 100.0,
        "start_equity": start_equity,
        "columns": ["Action", "Amt [BB]", "Player", "Street"],
        "counts": {
            "preflop": per_street[0], "flop": per_street[1], "turn": per_street[2], "river": per_street[3],
            "decisions": counted, "ends": ends, "nodes": counted + ends,
        },
        "preview_decisions": decisions.len(),
        "root_rows": if decisions.is_empty() { Vec::new() } else { rows(&decisions, 0) },
        "decisions": listed,
    });
    if a.lines {
        value["lines"] = json!(lines);
    }
    let mut text = format!(
        "{} decisions (preflop {}, flop {}, turn {}, river {}), {} ends\n",
        counted,
        per_street[0],
        per_street[1],
        per_street[2],
        per_street[3],
        ends
    );
    if counted == 0 {
        text.push_str("The tree has zero nodes with nothing left to calculate.");
    }
    // The first two levels, as HRC's preview opens.
    for [at, action] in value["root_rows"].as_array().cloned().unwrap_or_default().iter().filter_map(|r| serde_json::from_value::<[usize; 2]>(r.clone()).ok()) {
        let row = &value["decisions"][at]["actions"][action];
        text.push_str(&format!(
            "{:<4} {:>8} {:<5} {}\n",
            row["label"].as_str().unwrap_or(""),
            row["amount_text"].as_str().unwrap_or(""),
            positions[decisions[at].actor],
            STREETS[decisions[at].street as usize]
        ));
    }
    Ok(Output { json: value, text: text.trim_end().to_string() })
}
