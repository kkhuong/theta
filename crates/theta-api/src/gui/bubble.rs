//! The texts of HRC's "Bubble Factors" dialog (`BubbleFactorsDialog`):
//! "Copy BF as CSV", "Copy RP as CSV", "Copy as JSON" and "Export Grid".

use theta_preflop::nash::EquityModel;

use crate::Output;
use theta_preflop::jmath;
use theta_library::jfmt::{double_to_string, Gson};
use serde_json::{json, Value};

pub fn schema() -> Value {
    let mut schema = crate::archive::bubble_schema();
    let properties = schema["properties"].as_object_mut().expect("an object schema");
    properties.insert(
        "format".into(),
        json!({
            "enum": ["bf_csv", "rp_csv", "json"],
            "description": "bf_csv: \"Copy BF as CSV\", the grid of bubble factors rounded to two decimals. rp_csv: \"Copy RP as CSV\", \
                            the risk premiums in percent, 100 * (bf / (bf + 1) - 0.5), to one decimal. json: \"Copy as JSON\", the \
                            stacks in big blinds and the unrounded factors. Default: by the extension of file (.csv is bf_csv), else json."
        }),
    );
    properties.insert("file".into(), json!({"type": "string", "description": "\"Export Grid\": write the text to this file (.json or .csv)."}));
    schema
}

/// `BubbleFactorsDialog.a(double)`: the risk premium in percent.
fn risk_premium(factor: f64) -> f64 {
    100.0 * (factor / (factor + 1.0) - 0.5)
}

/// A CSV record as Commons CSV's `CSVFormat.EXCEL` prints these cells: none of them needs quotes.
fn record(cells: &[String]) -> String {
    format!("{}\r\n", cells.join(","))
}

/// `BubbleFactorsDialog.b()` and `c()`: a header `PLAYER,<names>`, then a
/// row per player; a cell is empty where the factor is negative (the
/// diagonal's -1).
fn csv(names: &[String], factors: &[Vec<f64>], cell: &dyn Fn(f64) -> f64) -> String {
    let mut header = vec!["PLAYER".to_string()];
    header.extend(names.iter().cloned());
    let mut out = record(&header);
    for (i, row) in factors.iter().enumerate() {
        let mut cells = vec![names[i].clone()];
        cells.extend(row.iter().map(|&x| if x < 0.0 { String::new() } else { double_to_string(cell(x)) }));
        out.push_str(&record(&cells));
    }
    out
}

/// What is taken here of the hand, whose arguments `bubble_factors` has read and checked.
#[derive(serde::Deserialize)]
struct Hand {
    path: Option<String>,
    stacks: Option<Vec<f64>>,
    big_blind: Option<f64>,
    equity: Option<theta_study::equity::EquityArgs>,
}

pub fn run(args: &Value) -> Result<Output, String> {
    let mut rest = args.as_object().cloned().ok_or("invalid arguments: expected an object")?;
    let format = rest.remove("format");
    let file = rest.remove("file");
    let file = match &file {
        None | Some(Value::Null) => None,
        Some(Value::String(file)) => Some(file.clone()),
        Some(_) => return Err("invalid arguments: file must be a string".into()),
    };
    let format = match (&format, &file) {
        (Some(Value::String(f)), _) => f.clone(),
        (None | Some(Value::Null), Some(file)) if file.to_ascii_lowercase().ends_with(".csv") => "bf_csv".to_string(),
        (None | Some(Value::Null), _) => "json".to_string(),
        _ => return Err("invalid arguments: format must be bf_csv, rp_csv or json".into()),
    };
    let hand = Value::Object(rest);
    let base = crate::call("bubble_factors", &hand)?;
    let names: Vec<String> = serde_json::from_value(base.json["seats"].clone()).map_err(|e| e.to_string())?;
    let number = |v: &Value| match v.as_str() {
        Some("NaN") => f64::NAN,
        Some("Infinity") => f64::INFINITY,
        Some("-Infinity") => f64::NEG_INFINITY,
        _ => v.as_f64().unwrap_or(f64::NAN),
    };
    let factors: Vec<Vec<f64>> = base.json["bubble_factors"]
        .as_array()
        .map(|rows| rows.iter().map(|row| row.as_array().map(|r| r.iter().map(number).collect()).unwrap_or_default()).collect())
        .unwrap_or_default();
    // The stacks in big blinds, as the dialog's constructor has them.
    let (stacks, big_blind, model): (Vec<i64>, i64, EquityModel) = match crate::parse(&hand)? {
        Hand { path: Some(path), .. } => {
            let (setup, model) = theta_hrc::settings::hand_of(&theta_hrc::files::settings_of_file(&path)?)?;
            (setup.stacks, setup.big_blind, model)
        }
        Hand { stacks, big_blind, equity, .. } => {
            let (stacks, big_blind) = (stacks.unwrap_or_default(), big_blind.unwrap_or(0.0));
            let mut amounts: Vec<(String, f64)> = stacks.iter().map(|&s| (String::new(), s)).collect();
            amounts.push((String::new(), big_blind));
            let grain = theta_study::equity::grain_of(&amounts, Some(big_blind), theta_preflop::compat::mode());
            let model = equity.ok_or("missing field `equity`")?.into_model(stacks.len(), grain)?;
            (stacks.into_iter().map(|s| grain.units(s)).collect(), grain.units(big_blind), model)
        }
    };
    let stacks_bb: Vec<f64> = stacks.iter().map(|&s| s as f64 / big_blind as f64).collect();
    if nothing_at_stake(&model, stacks.len()) {
        return Err("nothing is at stake: everybody left is already paid the same, so no all-in wins or loses prize money and there are no bubble factors".into());
    }
    let text = match format.as_str() {
        "bf_csv" => csv(&names, &factors, &|x| jmath::round(x * 100.0) as f64 / 100.0),
        "rp_csv" => csv(&names, &factors, &|x| jmath::round(10.0 * risk_premium(x)) as f64 / 10.0),
        "json" => {
            if stacks_bb.iter().chain(factors.iter().flatten()).any(|x| !x.is_finite()) {
                // Gson refuses such a number; HRC's "Copy as JSON" then does nothing.
                return Err("a stack in big blinds or a bubble factor is not a finite number, which JSON cannot hold (HRC's JSON copy fails too); use a CSV format".into());
            }
            let doubles = |row: &[f64]| Gson::Arr(row.iter().map(|&x| Gson::Double(x)).collect());
            Gson::Obj(vec![
                ("stacksBB".to_string(), doubles(&stacks_bb)),
                ("bubbleFactors".to_string(), Gson::Arr(factors.iter().map(|row| doubles(row)).collect())),
            ])
            .pretty()
        }
        other => return Err(format!("format \"{other}\": bf_csv, rp_csv or json")),
    };
    let premiums: Vec<Vec<Value>> = factors
        .iter()
        .map(|row| row.iter().map(|&x| if x < 0.0 || !risk_premium(x).is_finite() { Value::Null } else { json!(risk_premium(x)) }).collect())
        .collect();
    let mut value = json!({"format": format, "text": text, "seats": names, "risk_premiums": premiums});
    if stacks_bb.iter().all(|x| x.is_finite()) {
        value["stacks_bb"] = json!(stacks_bb);
    }
    if let Some(file) = &file {
        std::fs::write(file, &text).map_err(|e| format!("{file}: {e}"))?;
        value["file"] = json!(file);
    }
    Ok(Output { json: value, text })
}

/// Whether everybody left is paid the same whatever happens. (Asked of the prizes: the factors are then rounding over rounding.)
fn nothing_at_stake(model: &EquityModel, players: usize) -> bool {
    let (payouts, left) = match model {
        EquityModel::Icm { payouts, bounty: None } | EquityModel::Fgs { payouts, bounty: None, .. } => (payouts, players),
        EquityModel::MttIcm { payouts, other_stacks, bounty: None, .. } => (payouts, players + other_stacks.len()),
        _ => return false,
    };
    payouts.len() >= left && payouts[..left].windows(2).all(|p| p[0] == p[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everybody has a seat already: said in those words, not as a number JSON cannot hold.
    #[test]
    fn everybody_already_paid() {
        for (stacks, seats) in [(json!([800, 1500, 1000]), 3), (json!([1500, 1200, 490, 777]), 4), (json!([1234, 4321]), 2), (json!([1500, 1200, 490, 777]), 6)] {
            for format in ["json", "bf_csv", "rp_csv"] {
                let hand = json!({"stacks": stacks, "big_blind": 100, "small_blind": 50, "format": format, "equity": {"model": "satellite", "seats": seats, "seat_value": 215}});
                let e = run(&hand).unwrap_err();
                assert!(e.contains("nothing is at stake") && !e.contains("JSON"), "{stacks} {seats} {format}: {e}");
            }
        }
        // One seat short, or cash that differs: something is.
        for equity in [json!({"model": "satellite", "seats": 2, "seat_value": 215}), json!({"model": "satellite", "seats": 1, "seat_value": 215, "extra": [100, 50]})] {
            run(&json!({"stacks": [800, 1500, 1000], "big_blind": 100, "small_blind": 50, "format": "json", "equity": equity})).unwrap();
        }
    }

    #[test]
    fn texts() {
        let hand = json!({"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "equity": {"model": "icm", "payouts": [50, 30, 20]}});
        let with = |format: &str| {
            let mut a = hand.clone();
            a["format"] = json!(format);
            run(&a).unwrap()
        };
        let bf = with("bf_csv").text;
        let lines: Vec<&str> = bf.split("\r\n").collect();
        assert_eq!(lines[0], "PLAYER,BU,SB,BB");
        assert!(lines[1].starts_with("BU,,1.") && lines.len() == 5 && lines[4].is_empty(), "{bf}");
        let rp = with("rp_csv").text;
        assert!(rp.lines().nth(2).unwrap().starts_with("SB,"), "{rp}");
        let parsed: Value = serde_json::from_str(&with("json").text).unwrap();
        assert_eq!(parsed["stacksBB"], json!([15.0, 12.0, 4.9]));
        assert_eq!(parsed["bubbleFactors"][0][0], -1.0);
        assert!(run(&json!({"stacks": [1500, 1200], "big_blind": 100, "small_blind": 50, "format": "bf_csv"})).unwrap_err().contains("missing field"));
    }
}
