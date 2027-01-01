//! The range tools and the export for postflop solvers: range against range
//! equity for two or three ranges (HRC's equity view), filling a range by a
//! ranking (the range editor's slider and percent field), and the "Pio
//! export" of a 2-way pot at the flop. The arithmetic is in
//! `theta_preflop::rangetools` and `theta_preflop::spot`.

use theta_runtime::error::Error;
use theta_runtime::quality::Quality;
use theta_hrc::HrcSave;
use theta_preflop::hands::{class_name, NUM_CLASSES};
use theta_preflop::rangetools::{self, RankedFiller, OUTCOMES_2, OUTCOMES_3};
use theta_preflop::spot::{self, SpotTree};
use theta_preflop::range;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::Output;

/// The `equity` operation: two ranges, or three with `third`.
pub(crate) fn equity_op(a: crate::EquityArgs) -> Result<Output, String> {
    let parse = |name: &str, text: &str| range::parse_range(text, theta_preflop::compat::mode()).ok_or(format!("{name} is not a valid range"));
    let hero = parse("hero", &a.hero)?;
    let villain = parse("villain", &a.villain)?;
    let third = a.third.as_deref().map(|text| parse("third", text)).transpose()?;
    let (outcomes, labels): (Vec<f64>, &[u16]) = match &third {
        None => (rangetools::two_way(&hero, &villain, theta_preflop::compat::mode()).to_vec(), &OUTCOMES_2),
        Some(third) => (rangetools::three_way(&hero, &villain, third, theta_preflop::compat::mode())?.to_vec(), &OUTCOMES_3),
    };
    if outcomes[0].is_nan() {
        return Err("these ranges cannot be dealt against each other".into());
    }
    let equities = rangetools::equities(&outcomes);
    let by_outcome: Map<String, Value> = labels.iter().zip(&outcomes).map(|(l, o)| (l.to_string(), json!(o))).collect();
    let mut value = json!({"equity": equities[0], "equities": equities, "outcomes": by_outcome});
    let names = ["hero", "villain", "third"];
    let mut text = String::new();
    if third.is_none() {
        // Outcomes 11, 12, 21: split, hero wins, villain wins.
        value["win"] = json!(outcomes[1]);
        value["tie"] = json!(outcomes[0]);
        value["lose"] = json!(outcomes[2]);
        text = format!(
            "equity {:.2}%  (win {:.2}%, tie {:.2}%, lose {:.2}%)",
            equities[0] * 100.0,
            outcomes[1] * 100.0,
            outcomes[0] * 100.0,
            outcomes[2] * 100.0
        );
    } else {
        for (name, e) in names.iter().zip(&equities) {
            text.push_str(&format!("{name:<8} {:.2}%\n", e * 100.0));
        }
        text.push_str("outcomes (places of hero, villain, third):");
        for (label, o) in labels.iter().zip(&outcomes) {
            text.push_str(&format!("\n{label}  {:.2}%", o * 100.0));
        }
    }
    if a.by_hand {
        let mut rows = Vec::new();
        for class in (0..NUM_CLASSES).filter(|&c| hero[c] > 0.0) {
            if let Some(e) = rangetools::class_equity(class, &villain, third.as_ref(), theta_preflop::compat::mode())? {
                rows.push((class_name(class), e));
            }
        }
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (name, e) in &rows {
            text.push_str(&format!("\n{name:<4} {:.2}%", e * 100.0));
        }
        value["by_hand"] = rows.into_iter().map(|(n, e)| (n, json!(e))).collect::<Map<_, _>>().into();
    }
    Ok(Output { json: value, text })
}

/// The `fill` arguments of the `range` operation: the range after HRC's
/// range editor brought it to a share of all hands.
pub(crate) fn fill(a: &crate::RangeArgs, current: &range::Range) -> Result<range::Range, String> {
    let share = a.fill.expect("fill is given");
    if !(0.0..=1.0).contains(&share) {
        return Err("fill: a share of all hands between 0 and 1".into());
    }
    let filler = match &a.ranking {
        None => RankedFiller::sklansky(),
        Some(values) => {
            if values.len() != NUM_CLASSES {
                return Err(format!("ranking: {NUM_CLASSES} values, one per hand class (null for none); got {}", values.len()));
            }
            let mut v = [f32::NAN; NUM_CLASSES];
            for (slot, given) in v.iter_mut().zip(values) {
                *slot = given.map_or(f32::NAN, |x| x as f32);
            }
            RankedFiller::new(&v)
        }
    };
    match a.fill_mode.as_deref() {
        None | Some("exact") => filler.top(share as f32, theta_preflop::compat::mode()).ok_or_else(|| "fill: the share is above all hands".to_string()),
        Some("slider") => Ok(filler.slide(share as f32, current)),
        Some(other) => Err(format!("fill_mode: \"{other}\" is neither \"exact\" nor \"slider\"")),
    }
}

pub(crate) fn fill_schema() -> Value {
    json!({
        "fill": {"type": "number", "description": "Bring the range to this share of all hands (0 to 1) by a ranking, as HRC's range editor does."},
        "fill_mode": {"type": "string", "enum": ["exact", "slider"], "default": "exact", "description":
            "exact: HRC's percent field; the best hands in full and one hand class in part, the given range is ignored. \
             slider: HRC's slider; whole hand classes are added to the given range from the top of the ranking, or removed from the bottom."},
        "ranking": {"type": "array", "items": {"type": ["number", "null"]}, "description":
            "A value per hand class (169, in theta's class index order: the order of the classes in range's hands), higher is better: HRC ranks by the EV of each hand \
             in the range being edited. Classes with null come last, in the order of HRC's sklansky.range, which is the ranking without this."},
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PioArgs {
    /// A `.hrcz` file.
    path: String,
    /// A node: its path as the tree lists it, or its index.
    #[serde(default)]
    node: Option<Value>,
    /// Without `node`: try every node.
    #[serde(default)]
    all: bool,
    /// Write the export here.
    #[serde(default)]
    output: Option<String>,
}

/// The `pio_export` argument of `nash` (enumerated engine).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PioNashArgs {
    node: Value,
    #[serde(default)]
    output: Option<String>,
}

pub(crate) fn pio_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["path"], "properties": {
        "path": {"type": "string", "description": "A .hrcz file of a hand solved from before the flop."},
        "node": {"type": ["string", "integer"], "description":
            "The node selected: its actions as the tree lists them (\"R250, C150\") or its index in the tree. As in HRC, a decision \
             before the flop stands for the node reached when everybody still to act folds, and a node after the flop for the flop above it."},
        "all": {"type": "boolean", "default": false, "description": "Without node: list every node with its export or the reason there is none."},
        "output": {"type": "string", "description": "Write the export to this file."},
    }})
}

pub(crate) fn pio_nash_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["node"], "description":
        "Enumerated engine: HRC's Pio export of a node (see the pio_export operation); the result has the file's text under pio_export.",
        "properties": {
            "node": {"type": ["string", "integer"], "description": "The node selected: its actions (\"R250, C150\") or its index."},
            "output": {"type": "string", "description": "Write the export to this file."},
        }})
}

fn normal(path: &str) -> String {
    path.chars().filter(|c| !c.is_whitespace() && *c != '[' && *c != ']').collect::<String>().to_uppercase()
}

fn find_node(tree: &dyn SpotTree, selector: &Value) -> Result<usize, String> {
    match selector {
        Value::Number(n) => {
            let index = n.as_u64().ok_or("node: an index is a whole number from 0")? as usize;
            if index < tree.node_count() { Ok(index) } else { Err(format!("node: the tree has {} nodes", tree.node_count())) }
        }
        Value::String(text) => {
            let wanted = normal(text);
            (0..tree.node_count())
                .find(|&i| normal(&theta_preflop::betting::format_path(tree.path(i))) == wanted)
                .ok_or_else(|| format!("node: no node is reached by \"{text}\""))
        }
        _ => Err("node: a path of actions or an index".into()),
    }
}

#[derive(Serialize)]
struct PioExport {
    node: usize,
    path: String,
    export_node: usize,
    export_path: String,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    replaced_model: Option<Value>,
}

/// The export of one selected node: the node HRC takes for it and the file's text.
fn pio_one(tree: &dyn SpotTree, selected: usize) -> Result<PioExport, String> {
    let node = spot::export_node(tree, selected)?;
    let spot = spot::export(tree, node)?;
    let setup = tree.setup();
    let text = {
        let chip_ev = matches!(tree.valuation().model, theta_preflop::nash::EquityModel::ChipEv { .. });
        theta_library::spot::to_json(&spot, setup, chip_ev)?
    };
    let path = |i: usize| theta_preflop::betting::format_path(tree.path(i));
    Ok(PioExport { node: selected, path: path(selected), export_node: node, export_path: path(node), text, replaced_model: spot.replaced_model.map(|m| json!(m)) })
}

fn write_out(output: &Option<String>, made: &PioExport) -> Result<(), String> {
    if let Some(path) = output {
        std::fs::write(path, &made.text).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}

/// `pio_export` of the `nash` operation.
pub(crate) fn pio_of_nash(solver: &theta_preflop::nash::Solver, a: &PioNashArgs) -> Result<Value, String> {
    let value = pio_one(solver, find_node(solver, &a.node)?)?;
    write_out(&a.output, &value)?;
    Ok(json!(value))
}

/// The `pio_export` operation, for a saved Monte Carlo hand.
pub(crate) fn pio_export(a: PioArgs) -> Result<Output, String> {
    let (mut out, quality) = pio_export_of(a)?;
    // (The text is the other program's: how good it is stands in the JSON.)
    out.json["quality"] = json!(quality);
    Ok(out)
}

fn pio_export_of(a: PioArgs) -> Result<(Output, Quality), Error> {
    use crate::nash::quality;
    use theta_preflop::mc::{Rng, Sampling};
    // "live:<id>": the hand of a live session, read where it is.
    if let Some(held) = crate::live::live_hand(&a.path)? {
        let hand = held.read()?;
        return Ok((pio_of_tree(&hand.solver, &a)?, quality::of_solver(&hand.solver)?));
    }
    if crate::nash::exact::is_one(&a.path) {
        let solver = crate::nash::exact::open(&a.path)?.solver;
        return Ok((pio_of_tree(&solver, &a)?, quality::of_exact(&solver)?));
    }
    let save = theta_save::Save::read_file(&a.path)?;
    if !save.is_complete() {
        // A viewer save: HRC's handler runs on a hand opened in its viewer too.
        return Ok((pio_of_tree(&crate::viewed::ViewerTree::new(&save)?, &a)?, quality::of_save(&save)?));
    }
    let (abstraction, _) = crate::nash::abstraction_of(&save.settings)?;
    let solver = save.solver(abstraction, Sampling::default(), Rng::new([1, 2, 3, 4]))?;
    Ok((pio_of_tree(&solver, &a)?, quality::of_save(&save)?))
}

fn pio_of_tree(tree: &dyn SpotTree, a: &PioArgs) -> Result<Output, String> {
    let solver = tree;
    if let Some(selector) = &a.node {
        let value = pio_one(solver, find_node(solver, selector)?)?;
        write_out(&a.output, &value)?;
        return Ok(Output { json: json!(value), text: value.text });
    }
    if !a.all {
        return Err("give a node, or all: true to list every node".into());
    }
    // The child indices from the root to each node, to name nodes without labels.
    let mut steps: Vec<Vec<usize>> = vec![Vec::new(); solver.node_count()];
    for node in 0..solver.node_count() {
        if let Some((_, _, children)) = solver.decision(node) {
            for (i, &child) in children.iter().enumerate() {
                let mut path = steps[node].clone();
                path.push(i);
                steps[child] = path;
            }
        }
    }
    let mut rows = Vec::new();
    let mut text = String::new();
    for node in 1..solver.node_count() {
        let mut row = match pio_one(solver, node) {
            Ok(made) => {
                text.push_str(&format!("{node:>5}  {}  ->  {}\n", made.path, made.export_path));
                json!(made)
            }
            Err(error) => json!({"node": node, "path": theta_preflop::betting::format_path(solver.path(node)), "error": error}),
        };
        row["children"] = json!(steps[node]);
        rows.push(row);
    }
    if text.is_empty() {
        text = "no node of this hand can be exported".into();
    }
    Ok(Output { json: json!({"nodes": rows}), text: text.trim_end().to_string() })
}

#[cfg(test)]
mod tests {
    use crate::call;
    use serde_json::json;

    #[test]
    fn equity_of_three() {
        if theta_preflop::preflop3::table(theta_preflop::compat::mode()).is_err() {
            eprintln!("3wh.dat not available; skipping");
            return;
        }
        let out = call("equity", &json!({"hero": "AA", "villain": "KK", "third": "QQ", "by_hand": true})).unwrap();
        let e: Vec<f64> = out.json["equities"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert!((e.iter().sum::<f64>() - 1.0).abs() < 1e-7 && e[0] > 0.6, "{e:?}");
        assert_eq!(out.json["outcomes"].as_object().unwrap().len(), 13);
        assert!(out.json["by_hand"]["AA"].is_number());
        assert!(call("equity", &json!({"hero": "AA", "villain": "AA", "third": "AA"})).unwrap_err().contains("cannot be dealt"));
    }

    #[test]
    fn range_fill() {
        let top = call("range", &json!({"range": "", "fill": 0.15})).unwrap();
        assert!((top.json["fraction"].as_f64().unwrap() - 0.15).abs() < 1e-6);
        assert_eq!(top.json["hands"]["AA"], 1.0);
        let slid = call("range", &json!({"range": "22+", "fill": 0.1, "fill_mode": "slider"})).unwrap();
        // Whole classes only, and the pairs stay.
        assert!(slid.json["hands"].as_object().unwrap().values().all(|v| v == 1.0));
        assert_eq!(slid.json["hands"]["22"], 1.0);
        assert!(slid.json["fraction"].as_f64().unwrap() >= 0.1);
        let mut values = vec![serde_json::Value::Null; 169];
        values[0] = json!(1.5);
        let ranked = call("range", &json!({"range": "", "fill": 0.001, "ranking": values})).unwrap();
        assert_eq!(ranked.json["hands"].as_object().unwrap().len(), 1);
        assert!(ranked.json["hands"]["22"].is_number());
        assert!(call("range", &json!({"range": "", "fill": 1.5})).is_err());
    }

    #[test]
    fn pio_export_of_a_nash_hand() {
        let tree = json!({"type": "general"});
        let args = json!({"stacks": [3000, 3000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20, "max_active": 2,
            "tree": tree, "pio_export": {"node": "C50, X"}});
        let out = call("nash", &args).unwrap();
        let text = out.json["pio_export"]["text"].as_str().unwrap();
        assert!(text.starts_with("{\n  \"formatType\": \"HRC Spot Export\",\n  \"formatVersion\": \"0.9.0\",\n  \"pot\": 200.0,"), "{text}");
        let doc: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(doc["players"][0]["name"], "BB");
        assert_eq!(doc["players"][1]["remainingStack"], 2900.0);
        assert_eq!(doc["players"][0]["range"].as_object().unwrap().len(), 169);
        assert!(doc["utilities"].as_array().unwrap().len() > 10);
    }
}
