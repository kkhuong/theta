//! What HRC does with the per-hand EVs of one range (`RangeWithEv`,
//! `ClassRangeEvReach`) outside its solvers:
//!
//! * `filter_by_edge` — the range editor's "Filter by Edge" (`FilterByEdgeDialog`,
//!   `RangeWithEv.m2241_a`): the hands whose EV is at least an edge;
//! * `ev_graph` — the Quick Graph view (`QuickGraphView`): the hands in
//!   order of EV against the share of all hands, and the cumulative EV.
//!
//! Both take the `ev` array of an action as `nash` and `load` return it with
//! `detail: ["evs"]`.
//!
//! Moved from theta-api in refactor phase 6 (the operations, their arguments and schemas beside the work, as the other
//! study services); theta-api names the operations and dispatches them.

use crate::Output;
use theta_preflop::hands::{class_name, class_weight, NUM_CLASSES};
use theta_preflop::range::{format_range, fraction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_runtime::err;
use theta_runtime::error::Error;

fn evs_schema() -> Value {
    json!({
        "type": "array", "items": {"type": ["number", "null"]}, "minItems": 169, "maxItems": 169,
        "description": "The EV of each hand class, as an action's \"ev\" of nash or load with detail [\"evs\"] (null: none)."
    })
}

fn factor_schema() -> Value {
    json!({
        "type": "number", "default": 1,
        "description": "The factor of the display unit the EVs are in (\"unit.factor\" of the result they come from); 1 without display."
    })
}

pub fn filter_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["ev", "edge"],
        "properties": {
            "ev": evs_schema(),
            "edge": {"type": "number", "description": "Keep the hands whose EV is at least this, in the unit of ev."},
            "factor": factor_schema()
        }
    })
}

pub fn graph_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["ev"],
        "properties": {
            "ev": evs_schema(),
            "reach": {
                "type": "array", "items": {"type": "number"}, "minItems": 169, "maxItems": 169,
                "description": "The decision's \"reach\" (detail [\"reach\"]): the cumulative EV then weights each hand by its share \
                                of the reach, as HRC does for a decision; without it by its share of all hands."
            },
            "factor": factor_schema()
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterArgs {
    ev: Vec<Option<f64>>,
    edge: f64,
    #[serde(default = "one")]
    factor: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphArgs {
    ev: Vec<Option<f64>>,
    #[serde(default)]
    reach: Option<Vec<f64>>,
    #[serde(default = "one")]
    factor: f64,
}

fn one() -> f64 {
    1.0
}

/// The EVs in the engine's unit and single precision, as `RangeWithEv` holds them.
fn engine_evs(ev: &[Option<f64>], factor: f64) -> Result<Vec<f32>, Error> {
    if ev.len() != NUM_CLASSES {
        return Err(err!("ev: {} values, expected one per hand class ({NUM_CLASSES})", ev.len()));
    }
    if !(factor.is_finite() && factor != 0.0) {
        return Err(err!("factor must be a number other than 0"));
    }
    Ok(ev.iter().map(|e| e.map_or(f32::NAN, |e| (e / factor) as f32)).collect())
}

/// `DoubleStream.min`/`max`: not a number as soon as one value is.
fn stream_extreme(values: &[f64], max: bool) -> f64 {
    let mut out = if max { f64::NEG_INFINITY } else { f64::INFINITY };
    for &v in values {
        if v.is_nan() {
            return f64::NAN;
        }
        out = if max { out.max(v) } else { out.min(v) };
    }
    out
}

/// `Math.min` and `Math.max` of doubles.
fn java_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

/// The `filter_by_edge` operation.
pub fn filter_by_edge(a: FilterArgs) -> Result<Output, String> {
    if !a.edge.is_finite() {
        return Err("edge must be a number".into());
    }
    let ev = engine_evs(&a.ev, a.factor)?;
    // `RangeWithEv.m2241_a((float) edge)`: the dialog divides what is typed by the unit's factor.
    let threshold = (a.edge / a.factor) as f32;
    let mut range = [0f32; NUM_CLASSES];
    for h in 0..NUM_CLASSES {
        if ev[h] >= threshold {
            range[h] = 1.0;
        }
    }
    // The dialog's slider (`FilterByEdgeDialog`): 100 steps from the lowest EV (or 0) up.
    let doubles: Vec<f64> = ev.iter().map(|&e| f64::from(e)).collect();
    let low = java_min(0.0, stream_extreme(&doubles, false));
    let step = java_max(-low, stream_extreme(&doubles, true) - low) / 100.0;
    let combos: f64 = (0..NUM_CLASSES).map(|c| f64::from(range[c]) * f64::from(class_weight(c))).sum();
    let notation = format_range(&range);
    let hands: serde_json::Map<String, Value> =
        (0..NUM_CLASSES).filter(|&c| range[c] > 0.0).map(|c| (class_name(c), json!(range[c]))).collect();
    let text = format!("{:.1}% ({:.0} combos)\n{}", f64::from(fraction(&range)) * 100.0, combos, notation);
    Ok(Output {
        json: json!({
            "fraction": combos / 1326.0, "combos": combos, "notation": notation, "hands": hands,
            "strategy": range.to_vec(),
            "slider": {"min": low * a.factor, "step": step * a.factor, "steps": 100,
                       "start": (java_max(0.0, -low) / step).round()},
        }),
        text,
    })
}

/// A hand class on the graph, the best first.
#[derive(Serialize)]
struct Point {
    hand: String,
    class: usize,
    x: f64,
    y: f64,
    /// (None: the range is empty.)
    #[serde(skip_serializing_if = "Option::is_none")]
    cumulative: Option<f64>,
}

/// The `ev_graph` operation.
pub fn ev_graph(a: GraphArgs) -> Result<Output, String> {
    let ev = engine_evs(&a.ev, a.factor)?;
    let reach: Option<Vec<f32>> = match &a.reach {
        Some(r) if r.len() != NUM_CLASSES => return Err(format!("reach: {} values, expected {NUM_CLASSES}", r.len())),
        Some(r) => Some(r.iter().map(|&x| x as f32).collect()),
        None => None,
    };
    // `C_iH_`: by EV from the highest down, `Double.compare` on the widened floats; the sort is stable.
    let key = |h: usize| {
        let d = f64::from(ev[h]);
        if d.is_nan() { 0x7ff8_0000_0000_0000u64 as i64 } else { d.to_bits() as i64 }
    };
    let compare = |x: usize, y: usize| {
        let (p, q) = (f64::from(ev[x]), f64::from(ev[y]));
        if p < q {
            std::cmp::Ordering::Less
        } else if p > q {
            std::cmp::Ordering::Greater
        } else {
            key(x).cmp(&key(y))
        }
    };
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&x, &y| compare(y, x));
    let total: f32 = reach.as_ref().map_or(0.0, |r| r.iter().sum());
    // Java's Double.MAX_VALUE and Double.MIN_VALUE (the smallest positive double).
    let (mut low, mut high) = (f64::MAX, f64::from_bits(1));
    let untouched = (low, high);
    let (mut x, mut sum) = (0.0f64, 0.0f64);
    let mut points = Vec::with_capacity(NUM_CLASSES);
    let mut have_cumulative = true;
    for &h in &order {
        x += f64::from(class_weight(h) / 1326.0f32);
        let y = a.factor * f64::from(ev[h]);
        if y > high {
            high = y;
        }
        if y < low {
            low = y;
        }
        let share = match &reach {
            None => Some(f64::from(class_weight(h) / 1326.0f32)),
            Some(r) if total > 0.0 => Some(f64::from(r[h] / total)),
            Some(_) => None,
        };
        let mut point = Point { hand: class_name(h).to_string(), class: h, x, y, cumulative: None };
        match share {
            Some(share) => {
                sum += share * y;
                if sum > high {
                    high = sum;
                }
                if sum < low {
                    low = sum;
                }
                point.cumulative = Some(sum);
            }
            None => have_cumulative = false,
        }
        points.push(point);
    }
    // HRC starts its upper limit at the smallest positive double, so nothing sets it unless some
    // value is above zero; it then clears both series and the view stays empty.
    let hrc_shows = high != untouched.1 && low != untouched.0;
    if !hrc_shows {
        // The limits of what there is.
        let values = points.iter().flat_map(|p| [Some(p.y), p.cumulative]).flatten().filter(|v| v.is_finite());
        let (least, most) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, m), v| (l.min(v), m.max(v)));
        (low, high) = if least <= most { (least, most) } else { (-1.0, 1.0) };
    }
    let span = high - low;
    let text = points
        .iter()
        .map(|p| format!("{:<4} {:>7.4} {:>10.4} {:>10.4}", p.hand, p.x, p.y, p.cumulative.unwrap_or(f64::NAN)))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Output {
        json: json!({
            "points": points,
            "cumulative": have_cumulative,
            "x_range": [-0.03, 1.03],
            "y_range": [low - span * 0.03, high + span * 0.03],
            "hrc_shows": hrc_shows,
        }),
        text,
    })
}
