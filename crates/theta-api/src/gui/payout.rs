//! `payout_ladder`: the quick tournament form's payouts (theta-payout `ladder`): a lobby's prizes by
//! place as an exact ladder, or a standard ladder for a field (12.5 % paid, WSOP 15 %).

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};
use theta_payout::ladder;

/// The prize of a place, or of each place from `first` to `last`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Band {
    first: usize,
    #[serde(default)]
    last: Option<usize>,
    prize: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PayoutLadderArgs {
    #[serde(default)]
    prizes: Option<Vec<Band>>,
    #[serde(default)]
    entries: Option<u64>,
    #[serde(default)]
    prize_pool: Option<f64>,
    #[serde(default)]
    paid_share: Option<f64>,
    #[serde(default)]
    wsop: bool,
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "prizes": {
                "type": "array", "minItems": 1,
                "description": "The lobby's ladder by place, in any order, without gaps: {\"first\": 1, \"prize\": 1234567}, {\"first\": 10, \"last\": 12, \"prize\": 40000}. \
                                The real ladder always wins over a standard one.",
                "items": {"type": "object", "additionalProperties": false, "required": ["first", "prize"], "properties": {
                    "first": {"type": "integer", "minimum": 1}, "last": {"type": "integer", "minimum": 1, "description": "Default: first, one place."}, "prize": {"type": "number", "minimum": 0}
                }}
            },
            "entries": {"type": "integer", "minimum": 1, "description": "Without prizes: the field's entries (a Day 1 flight: that flight's entries)."},
            "prize_pool": {"type": "number", "description": "Without prizes: the prize pool to pay out (a Day 1 flight: what that flight collected)."},
            "paid_share": {"type": "number", "description": "Share of the field paid, 0 to 1. Default 0.125 (12.5 %), or 0.15 with wsop."},
            "wsop": {"type": "boolean", "default": false, "description": "A WSOP event: 15 % of the field paid."}
        }
    })
}

pub fn run(a: PayoutLadderArgs) -> Result<Output, String> {
    let (payouts, source, share) = match &a.prizes {
        Some(bands) => (ladder::given(bands.iter().map(|b| (b.first, b.last.unwrap_or(b.first), b.prize)).collect())?, "lobby", None),
        None => {
            let entries = a.entries.ok_or("missing field `prizes` (the lobby's, by place), or `entries` and `prize_pool` for a standard ladder")?;
            let pool = a.prize_pool.ok_or("missing field `prize_pool`: a standard ladder needs it")?;
            let share = a.paid_share.unwrap_or(if a.wsop { ladder::WSOP_PAID_SHARE } else { ladder::DEFAULT_PAID_SHARE });
            (ladder::standard(entries as usize, pool, share)?, "standard", Some(share))
        }
    };
    let total: f64 = payouts.iter().sum();
    let places = |a: usize, b: usize| if a == b { a.to_string() } else { format!("{a}-{b}") };
    let bands = ladder::bands(&payouts);
    let mut text = format!(
        "{} ladder: {} places paid, {} in prizes{}",
        source,
        payouts.len(),
        num(total),
        share.map(|s| format!(" ({}% of {} entries)", num(s * 100.0), a.entries.unwrap_or(0))).unwrap_or_default()
    );
    for &(a, b, prize) in &bands {
        text.push_str(&format!("\n{:>9}  {}", places(a, b), num(prize)));
    }
    let bands: Vec<Value> = bands.into_iter().map(|(a, b, prize)| json!({"places": places(a, b), "first": a, "last": b, "prize": prize})).collect();
    let mut value = json!({
        "source": source,
        "payouts": payouts,
        "places_paid": payouts.len(),
        "prize_pool": total,
        "bands": bands,
    });
    if let Some(s) = share {
        value["paid_share"] = json!(s);
        value["entries"] = json!(a.entries);
    }
    Ok(Output { json: value, text })
}

fn num(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        format!("{r:.0}")
    } else {
        format!("{r:.2}")
    }
}

#[cfg(test)]
mod tests {
    use crate::call;
    use serde_json::json;

    #[test]
    fn a_lobbys_and_a_standard_one() {
        let o = call("payout_ladder", &json!({"prizes": [{"first": 1, "prize": 1000}, {"first": 2, "prize": 600}, {"first": 3, "last": 4, "prize": 200}]})).unwrap();
        assert_eq!(o.json["payouts"], json!([1000.0, 600.0, 200.0, 200.0]));
        assert_eq!(o.json["source"], "lobby");
        assert_eq!(o.json["bands"][2]["places"], "3-4");
        let o = call("payout_ladder", &json!({"entries": 1000, "prize_pool": 100000})).unwrap();
        assert_eq!(o.json["places_paid"], 125);
        assert!((o.json["prize_pool"].as_f64().unwrap() - 100000.0).abs() < 1e-6);
        let o = call("payout_ladder", &json!({"entries": 1000, "prize_pool": 100000, "wsop": true})).unwrap();
        assert_eq!(o.json["places_paid"], 150);
        assert!(call("payout_ladder", &json!({"entries": 1000})).is_err());
    }
}
