//! `.cfr` files and report files are parked: no operation opens or saves one (docs/reference/cfr-parked.md, reports-parked.md). The tests of the code behind call it here, by theta-study's own
//! door (`spots::cfr_parked`, `report_file::inside`); everything else goes to the operations.

use serde_json::{json, Value};
use theta_api::Output;
use theta_study::spots::cfr_parked;

pub fn call(op: &str, args: &Value) -> Result<Output, String> {
    let cfr = |k: &str| args[k].as_str().is_some_and(|p| p.ends_with(".cfr"));
    match op {
        "postflop_save" if cfr("save") => cfr_parked::save(args).map(ours),
        "postflop_load" if cfr("file") => cfr_parked::load(args).map(ours),
        "postflop_solve" if cfr("save") => {
            let mut solve = args.clone();
            let save = solve.as_object_mut().unwrap().remove("save");
            let mut out = theta_api::call(op, &solve)?;
            out.json["saved"] = cfr_parked::save(&json!({"handle": out.json["handle"], "save": save}))?.json;
            Ok(out)
        }
        "postflop_node" if cfr("file") => {
            let mut node = args.clone();
            let file = node.as_object_mut().unwrap().remove("file");
            node["handle"] = cfr_parked::load(&json!({"file": file}))?.json["handle"].take();
            theta_api::call(op, &node)
        }
        "postflop_report_save" => theta_study::report_file::inside::save(args).map(ours),
        "postflop_report_load" => theta_study::report_file::inside::load(args).map(ours),
        _ => theta_api::call(op, args),
    }
}

fn ours(o: theta_study::Output) -> Output {
    Output { json: o.json, text: o.text }
}
