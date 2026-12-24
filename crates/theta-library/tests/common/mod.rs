//! The cases of `re/harness/.../LibHarness.java`, answered by this crate: the
//! same JSON in, the same JSON out. Used by the fixture test and by the
//! `lib_cases` example, which `re/harness/compare_lib.py` runs next to HRC.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use theta_library::export::{self, RangeEv};
use theta_library::jfmt::{self, DecimalFormat};
use theta_library::ranges::{self, SavedRange};
use theta_library::structure::{self, StructureEditor, TournamentStructure};
use theta_library::units::{self, Unit};
use theta_preflop::betting::HandSetup;
use theta_preflop::nash::{AlgorithmKind, Bounty, EquityModel, NodeKind, Solver};

fn put<T: Into<Value>>(o: &mut Map<String, Value>, key: &str, v: Result<T, String>) {
    o.insert(
        key.to_string(),
        v.map(Into::into)
            .unwrap_or_else(|_| Value::String("ERR".into())),
    );
}

fn str_of<'a>(c: &'a Value, key: &str) -> &'a str {
    c[key]
        .as_str()
        .unwrap_or_else(|| panic!("case without \"{key}\""))
}

fn unit(kind: &str, factor: f64) -> Unit {
    match kind {
        "bb" => Unit::big_blinds(factor, Some(Unit::chips())),
        "prizes" => Unit::regular_prizes(factor, Some(Unit::dollars())),
        "table" => Unit::table_equity(factor, Some(Unit::dollars())),
        "chips" => Unit::chips(),
        "dollars" => Unit::dollars(),
        _ => Unit::percent(),
    }
}

fn floats(v: &Value) -> [f32; 169] {
    let a = v.as_array().expect("array");
    let mut out = [0.0f32; 169];
    for (i, x) in a.iter().enumerate() {
        // Gson's getAsFloat: the double, narrowed.
        out[i] = x.as_f64().map(|d| d as f32).unwrap_or(f32::NAN);
    }
    out
}

fn editor(e: &StructureEditor, o: &mut Map<String, Value>) {
    put(o, "json", Ok(e.structure_data("Name").to_gson().pretty()));
    put(o, "payouts", e.payouts());
    put(o, "number", Ok(e.number_prizes()));
    put(o, "bubble", Ok(e.bubble_index()));
    put(o, "total", e.total());
    if let Some(bounty) = e.bounty() {
        o.insert("bounty".into(), bounty.into());
    }
    put(o, "factor", Ok(e.progressive_factor()));
    if let Some(chips) = e.total_chips {
        o.insert("chips".into(), chips.into()); // Gson leaves a null out
    }
    put(o, "description", e.description());
    put(
        o,
        "verify",
        e.verify().map(|v| v.unwrap_or_else(|| "null".into())),
    );
    let mut prize = Map::new();
    for i in 0..8 {
        put(
            &mut prize,
            &i.to_string(),
            e.prize(i).ok_or_else(|| "throws".to_string()),
        );
    }
    o.insert("prize".into(), prize.into());
    put(
        o,
        "jumps",
        Ok((0..8).map(|i| e.is_prize_jump(i)).collect::<Vec<_>>()),
    );
}

/// `full`: pages with HRC's template around them (it must be installed)
/// instead of the section alone.
pub fn run_case(c: &Value, full: bool) -> Value {
    let mut o = Map::new();
    match str_of(c, "op") {
        "structure" => {
            let text = str_of(c, "text");
            let lib = structure::parse_structures(text);
            put(
                &mut o,
                "library",
                lib.as_ref()
                    .map(structure::save_structures)
                    .map_err(Clone::clone),
            );
            put(
                &mut o,
                "count",
                lib.as_ref()
                    .map(|f| f.structure_count())
                    .map_err(Clone::clone),
            );
            match TournamentStructure::parse(text) {
                Err(e) => put::<Value>(&mut o, "json", Err(e)),
                Ok(s) => {
                    put(&mut o, "json", Ok(s.to_gson().pretty()));
                    put(&mut o, "compact", Ok(s.to_gson().compact()));
                    put(&mut o, "name", s.name().ok_or_else(|| "null".to_string()));
                    put(&mut o, "paid", Ok(s.paid_spots()));
                    put(&mut o, "steps", Ok(s.steps()));
                    put(&mut o, "payouts", s.payouts());
                    let mut e = Map::new();
                    match StructureEditor::from_structure(&s) {
                        Err(err) => put::<Value>(&mut e, "apply", Err(err)),
                        Ok(ed) => {
                            put(&mut e, "apply", Ok("ok"));
                            editor(&ed, &mut e);
                        }
                    }
                    o.insert("editor".into(), e.into());
                }
            }
        }
        "sanitize" => put(&mut o, "s", Ok(structure::sanitize_name(str_of(c, "s")))),
        "simplify" => {
            let mut m: BTreeMap<i32, f64> = c["prizes"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.parse().unwrap(), v.as_f64().unwrap()))
                .collect();
            if m.is_empty() {
                put::<Value>(&mut o, "prizes", Err("empty".into()));
            } else {
                structure::simplify_prizes(&mut m);
                let out: Map<String, Value> =
                    m.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
                put(&mut o, "prizes", Ok(Value::Object(out)));
            }
        }
        "edit" => {
            let mut e = StructureEditor::default();
            let mut result = Ok("ok");
            for s in c["steps"].as_array().unwrap() {
                if s[0].as_i64() == Some(-1) {
                    e.remove_prize(s[1].as_i64().unwrap() as i32);
                } else if let Err(err) =
                    e.set_prize(s[0].as_i64().unwrap() as i32, s[1].as_f64().unwrap())
                {
                    result = Err(err);
                    break;
                }
            }
            put(&mut o, "steps", result);
            editor(&e, &mut o);
        }
        "add_structure" => {
            let saved = structure::parse_structures(str_of(c, "root")).and_then(|mut root| {
                let s = TournamentStructure::parse(str_of(c, "structure"))?;
                structure::add_custom_structure(&mut root, s)?;
                Ok(structure::save_structures(&root))
            });
            put(&mut o, "saved", saved);
        }
        "ranges" => {
            let f = ranges::parse_ranges(str_of(c, "text"));
            put(
                &mut o,
                "saved",
                f.as_ref().map(ranges::save_ranges).map_err(Clone::clone),
            );
            put(
                &mut o,
                "count",
                f.as_ref().map(|f| f.ranges_count()).map_err(Clone::clone),
            );
            put(
                &mut o,
                "copy",
                f.as_ref()
                    .map(|f| ranges::save_ranges(&f.copy_without_empty()))
                    .map_err(Clone::clone),
            );
        }
        "add_range" => {
            let saved = ranges::parse_ranges(str_of(c, "root")).and_then(|mut root| {
                let r = SavedRange {
                    name: c["name"].as_str().map(str::to_string),
                    range: Some(str_of(c, "range").to_string()),
                };
                ranges::add_custom_range(&mut root, r)?;
                Ok(ranges::save_ranges(&root))
            });
            put(&mut o, "saved", saved);
        }
        "fmt" => {
            let x = c["x"].as_f64().unwrap();
            let factor = c["factor"].as_f64().unwrap();
            for kind in ["bb", "prizes", "table", "chips", "dollars"] {
                let u = unit(kind, factor);
                let s = format!(
                    "{}|{}|{}|{}",
                    u.format(x, true),
                    u.format(x, false),
                    u.label(),
                    jfmt::double_to_string(u.factor)
                );
                put(&mut o, kind, Ok(s));
            }
            put(&mut o, "short", Ok(units::short_number(x)));
            put(&mut o, "f0", Ok(jfmt::fixed(x, 0, false)));
            put(&mut o, "f1", Ok(jfmt::fixed(x, 1, true)));
            put(&mut o, "f2", Ok(jfmt::fixed(x, 2, false)));
            put(&mut o, "f3", Ok(jfmt::fixed(x, 3, false)));
            put(&mut o, "d", Ok(jfmt::double_to_string(x)));
            put(&mut o, "f", Ok(jfmt::float_to_string(x as f32)));
            let df: Vec<String> = [
                "0.0#",
                "0.##",
                "0.#",
                "0.00",
                "0.0%",
                "0%",
                "0.00000",
                "+0.000;-0.000",
                "+0.00;-0.00",
            ]
            .iter()
            .map(|p| DecimalFormat::new(p).format(x))
            .collect();
            put(&mut o, "df", Ok(df));
        }
        "blinds" => {
            let b: Vec<i64> = c["b"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_i64().unwrap())
                .collect();
            put(&mut o, "s", Ok(units::blinds_text([b[0], b[1], b[2]])));
        }
        "text" => {
            let r = floats(&c["range"]);
            put(&mut o, "percent", Ok(export::threshold_text(&r, true)));
            put(&mut o, "plain", Ok(export::threshold_text(&r, false)));
        }
        "table" => {
            let r = RangeEv {
                played: floats(&c["played"]),
                ev: floats(&c["ev"]),
            };
            let u = unit(str_of(c, "unit"), c["factor"].as_f64().unwrap());
            if full {
                put(
                    &mut o,
                    "html",
                    export::template().map(|t| export::html(&t, &r, &u, str_of(c, "title"))),
                );
            } else {
                put(
                    &mut o,
                    "section",
                    Ok(export::section(&r, &u, str_of(c, "title"))),
                );
            }
            put(&mut o, "csv", Ok(export::csv(&r, &u)));
        }
        "hand" => {
            if let Err(e) = hand(c, full, &mut o) {
                o.insert("error".into(), e.into());
            }
        }
        _ => {
            o.insert("error".into(), "unknown op".into());
        }
    }
    Value::Object(o)
}

/// The enumerated hand of a "hand" case, solved as the harness solves it.
fn hand(c: &Value, full: bool, o: &mut Map<String, Value>) -> Result<(), String> {
    let longs = |v: &Value| -> Vec<i64> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect()
    };
    let stacks = longs(&c["stacks"]);
    let b = longs(&c["blinds"]);
    let eq = &c["eqmodel"];
    let chip_ev = eq["id"] == "chipev";
    let bounties: Option<Vec<f64>> = c.get("bounties").map(|v| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect()
    });
    let (model, payouts) = if chip_ev {
        (EquityModel::ChipEv { rake: None }, vec![])
    } else {
        let s = TournamentStructure::from_json(&eq["structure"])?;
        let bounty = match s.bounty_type {
            Some(structure::BountyType::Pko) => Some(Bounty::Progressive {
                bounties: bounties.clone().ok_or("bounties missing")?,
                factor: s.progressive_factor.unwrap_or(0.5),
            }),
            _ if s.bounty.unwrap_or(0.0) > 0.0 => Some(Bounty::Knockout(s.bounty.unwrap())),
            _ => None,
        };
        // The unit of "Total Regular Prizes" goes through the editor (`pj.m2232_a`).
        let shown = StructureEditor::from_structure(&s)?.payouts()?;
        (
            EquityModel::Icm {
                payouts: s.payouts()?,
                bounty,
            },
            shown,
        )
    };
    let mut setup =
        HandSetup::new(stacks, b[0], b[1], b[2]).with_compat(theta_preflop::compat::mode());
    setup.skip_sb = c["skipSb"].as_bool().unwrap_or(false);
    let mut solver = Solver::new(setup, model, 3, AlgorithmKind::FictitiousPlay)?;
    solver.iterate(c["iterations"].as_u64().unwrap_or(300) as usize)?;
    let unit = if chip_ev {
        Unit::for_chip_ev(b[0], eq["raked"].as_bool().unwrap_or(false))
    } else if c["display"] == "prizes" {
        Unit::for_regular_prizes(&payouts)
    } else {
        Unit::for_table_equity(&solver.start_equity()?)
    };
    o.insert("factor".into(), json!(unit.factor));
    o.insert("unit".into(), unit.label().into());
    let template = if full {
        Some(export::template()?)
    } else {
        None
    };
    let max = c["max"].as_u64().unwrap_or(u64::MAX) as usize;
    let mut tables = Vec::new();
    let mut decision = 0;
    // The node list is in pre-order, as the harness walks the tree.
    for (index, node) in solver.nodes.iter().enumerate() {
        let NodeKind::Decision(d) = &node.kind else {
            continue;
        };
        for action in 1..d.children.len() {
            if tables.len() >= max {
                break;
            }
            let title = format!("{} / {}", node.path_string(), action);
            let mut t = Map::new();
            t.insert("decision".into(), decision.into());
            t.insert("action".into(), action.into());
            t.insert("title".into(), title.clone().into());
            let shown = RangeEv::of_nash(&solver, index, action)?;
            match &template {
                Some(tp) => put(&mut t, "html", Ok(export::html(tp, &shown, &unit, &title))),
                None => put(
                    &mut t,
                    "section",
                    Ok(export::section(&shown, &unit, &title)),
                ),
            }
            put(
                &mut t,
                "csv",
                Ok(export::csv(
                    &RangeEv::of_nash_reached(&solver, index, action)?,
                    &unit,
                )),
            );
            tables.push(Value::Object(t));
        }
        decision += 1;
    }
    o.insert("tables".into(), tables.into());
    Ok(())
}

/// Brings HRC's answer to the form `run_case` gives: exceptions lose their class.
#[allow(dead_code)]
pub fn normalise(v: &mut Value) {
    match v {
        Value::String(s) if s.starts_with("ERR:") => *s = "ERR".into(),
        Value::Array(a) => a.iter_mut().for_each(normalise),
        Value::Object(o) => o.values_mut().for_each(normalise),
        _ => {}
    }
}
