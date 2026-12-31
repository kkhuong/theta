//! `payout_ladder`: the quick tournament form's payouts (theta-payout `ladder`): a pasted lobby
//! payout table read into an exact ladder, or a standard ladder for a field (12.5 % paid, WSOP 15 %).

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};
use theta_payout::ladder;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PayoutLadderArgs {
    #[serde(default)]
    text: Option<String>,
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
            "text": {
                "type": "string",
                "description": "A lobby's payout table pasted as text: one place or range of places per line, then the \
                                prize (\"1  $1,234,567\", \"10-12  $40,000\", \"1st: €12.500,00\", tabs or commas, any \
                                currency; \"25%\" with prize_pool). Read into the exact ladder; the real ladder always \
                                wins over a standard one."
            },
            "entries": {"type": "integer", "minimum": 1, "description": "Without text: the field's entries (a Day 1 flight: that flight's entries)."},
            "prize_pool": {"type": "number", "description": "Without text: the prize pool to pay out (a Day 1 flight: what that flight collected). With text: turns percentages into amounts."},
            "paid_share": {"type": "number", "description": "Share of the field paid, 0 to 1. Default 0.125 (12.5 %), or 0.15 with wsop."},
            "wsop": {"type": "boolean", "default": false, "description": "A WSOP event: 15 % of the field paid."}
        }
    })
}

pub fn run(a: PayoutLadderArgs) -> Result<Output, String> {
    let (payouts, source, share) = match &a.text {
        Some(text) if !text.trim().is_empty() => (ladder::parse_lobby(text, a.prize_pool)?, "pasted", None),
        _ => {
            let entries = a.entries.ok_or("missing field `text` (the payout table), or `entries` and `prize_pool` for a standard ladder")?;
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
    fn pasted_and_standard() {
        let o = call("payout_ladder", &json!({"text": "1  $1,000\n2  $600\n3-4  $200"})).unwrap();
        assert_eq!(o.json["payouts"], json!([1000.0, 600.0, 200.0, 200.0]));
        assert_eq!(o.json["source"], "pasted");
        assert_eq!(o.json["bands"][2]["places"], "3-4");
        let o = call("payout_ladder", &json!({"entries": 1000, "prize_pool": 100000})).unwrap();
        assert_eq!(o.json["places_paid"], 125);
        assert!((o.json["prize_pool"].as_f64().unwrap() - 100000.0).abs() < 1e-6);
        let o = call("payout_ladder", &json!({"entries": 1000, "prize_pool": 100000, "wsop": true})).unwrap();
        assert_eq!(o.json["places_paid"], 150);
        assert!(call("payout_ladder", &json!({"entries": 1000})).is_err());
    }
}
