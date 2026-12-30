//! The wizard page "MTT Stacks": the stack generator, the summary table and
//! the discrepancy warnings (`theta_preflop::mttstacks`).

use crate::Output;
use theta_preflop::mttstacks::{discrepancy, summary, Generator, GeneratorSettings};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MttStacksArgs {
    stacks: Vec<f64>,
    #[serde(default)]
    big_blind: Option<f64>,
    #[serde(default)]
    other_stacks: Option<Vec<f64>>,
    #[serde(default)]
    structure_chips: Option<f64>,
    #[serde(default)]
    total_chips: Option<f64>,
    #[serde(default)]
    average: Option<f64>,
    #[serde(default)]
    players: Option<i64>,
    #[serde(default)]
    shape: Option<f64>,
    #[serde(default)]
    randomize: bool,
    #[serde(default = "one")]
    seed: u64,
    #[serde(default)]
    bounties: Option<Vec<f64>>,
    #[serde(default)]
    other_bounty: Option<f64>,
}

fn one() -> u64 {
    1
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["stacks"],
        "properties": {
            "stacks": {"type": "array", "items": {"type": "number"}, "description": "The stacks of the active table, in chips."},
            "big_blind": {"type": "number", "description": "For the summary's \"Avg. Blinds\"."},
            "other_stacks": {
                "type": "array", "items": {"type": "number"},
                "description": "Stacks at the other tables that are already there (edited or pasted): nothing is generated, \
                                only the summary and the warning for them are returned."
            },
            "structure_chips": {"type": "number", "description": "The chips of the tournament structure, if it has them: the dialog then opens with them as Total Chips."},
            "total_chips": {"type": "number", "description": "\"Total Chips\": all chips in the tournament. Entering it sets Remaining Players to total / the active table's average (at least one more than the table)."},
            "average": {"type": "number", "description": "\"Chip Avg.\": the average stack of all players. Instead of total_chips."},
            "players": {"type": "integer", "description": "\"Remaining Players\", the active table included; more than the table has. Default: twice the table, or what total_chips implies."},
            "shape": {"type": "number", "minimum": 0, "maximum": 2, "description": "\"Shape\" of the log-normal distribution; higher values spread the stacks more, 0 gives everybody the average. Left out: \"Auto Shape\", estimated from the chip average and the active table's stacks."},
            "randomize": {"type": "boolean", "default": false, "description": "\"Randomize\": a random sample of the distribution instead of its evenly spaced quantiles."},
            "seed": {"type": "integer", "default": 1, "description": "For randomize (HRC seeds from the clock)."},
            "bounties": {"type": "array", "items": {"type": "number"}, "description": "Progressive knockout: the bounties of the active table's players."},
            "other_bounty": {"type": "number", "description": "... and the average bounty at the other tables (default: the active table's average)."}
        }
    })
}

/// xoshiro256** from a SplitMix64 seed, and Box-Muller for the normal numbers.
struct Gaussian {
    state: [u64; 4],
    spare: Option<f64>,
}

impl Gaussian {
    fn new(seed: u64) -> Self {
        let mut z = seed;
        let mut next = || {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^ (x >> 31)
        };
        Gaussian { state: [next(), next(), next(), next()], spare: None }
    }

    fn uniform(&mut self) -> f64 {
        let s = &mut self.state;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        (result >> 11) as f64 / (1u64 << 53) as f64
    }

    fn next(&mut self) -> f64 {
        if let Some(spare) = self.spare.take() {
            return spare;
        }
        let (u, v) = (1.0 - self.uniform(), self.uniform());
        let radius = (-2.0 * libm::log(u)).sqrt();
        let angle = 2.0 * std::f64::consts::PI * v;
        self.spare = Some(radius * libm::sin(angle));
        radius * libm::cos(angle)
    }
}

pub fn run(a: MttStacksArgs) -> Result<Output, String> {
    if a.stacks.len() < 2 {
        return Err(theta_runtime::fault::said::players().text("Enter two or more stacks"));
    }
    let all = a.stacks.iter().chain(a.other_stacks.iter().flatten()).chain(a.bounties.iter().flatten());
    if all.clone().any(|x| !x.is_finite() || *x <= 0.0) {
        return Err("stacks and bounties must be positive numbers".into());
    }
    if all.clone().any(|&x| x >= theta_study::equity::MOST_CHIPS) {
        return Err("stacks and bounties must be below 1e13".into());
    }
    let given = [("big_blind", a.big_blind), ("structure_chips", a.structure_chips), ("total_chips", a.total_chips), ("average", a.average), ("other_bounty", a.other_bounty)];
    for (name, value) in given {
        let floor = if name == "other_bounty" { 0.0 } else { f64::MIN_POSITIVE };
        if value.is_some_and(|x| !x.is_finite() || x < floor || x >= theta_study::equity::MOST_CHIPS) {
            return Err(format!("{name} must be a positive number below 1e13"));
        }
    }
    // The generator (HRC's) counts whole hundredths; a table that needs finer amounts is given to it in larger chips.
    let mut amounts: Vec<(String, f64)> = a.stacks.iter().enumerate().map(|(i, &s)| (format!("stacks[{i}]"), s)).collect();
    amounts.extend([("structure_chips", a.structure_chips), ("total_chips", a.total_chips)].into_iter().filter_map(|(name, x)| Some((name.to_string(), x?))));
    let grain = theta_study::equity::grain_of(&amounts, a.big_blind, theta_preflop::compat::mode());
    let units = |chips: f64| grain.units(chips);
    if let Some((name, x)) = amounts.iter().find(|a| units(a.1) == 0) {
        return Err(format!("{name}: {x} is less than {} of a chip, the smallest amount this table can hold", grain.smallest()));
    }
    let active: Vec<i64> = a.stacks.iter().map(|&s| units(s)).collect();
    let mut value = json!({});
    let others = match &a.other_stacks {
        Some(given) => given.iter().map(|&s| grain.inner(s)).collect(),
        None => {
            let generator = Generator::new(
                &active,
                &GeneratorSettings {
                    structure_chips: a.structure_chips.map(units),
                    total_chips: a.total_chips.map(units),
                    average: a.average.map(|x| grain.inner(x)),
                    players: a.players,
                    shape: a.shape,
                    randomize: a.randomize,
                    compat: theta_preflop::compat::mode(),
                },
            )?;
            let mut gaussian = Gaussian::new(a.seed);
            let stacks = generator.stacks(&active, &mut || gaussian.next())?;
            value["settings"] = json!({
                "players": generator.players,
                "total_chips": grain.chips(generator.total()),
                "average": grain.value(generator.average()),
                "shape": generator.shape,
                "auto_shape": generator.auto_shape,
                "randomize": generator.randomize,
            });
            stacks
        }
    };
    let (n, m) = (active.len(), others.len());
    let mut s = summary(&active, &others);
    for x in [&mut s.active_average, &mut s.other_average, &mut s.total_average] {
        *x = grain.value(*x);
    }
    let blinds = |chips: f64| a.big_blind.map(|bb| chips / bb);
    let row = |players: usize, average: f64| json!({"players": players, "chips": players as f64 * average, "avg_chips": average, "avg_blinds": blinds(average)});
    let mut table = json!({"other": row(m, s.other_average), "active": row(n, s.active_average), "total": row(n + m, s.total_average)});
    if let Some(bounties) = &a.bounties {
        if bounties.len() != n {
            return Err(format!("{} bounties for {n} players", bounties.len()));
        }
        // `jG`: the average bounty of the table, and of the others unless one is given.
        let own = theta_preflop::mttstacks::stream_average(bounties);
        let other = a.other_bounty.unwrap_or(own);
        let other_pool = if m > 0 { m as f64 * other } else { 0.0 };
        table["other"]["bounty_pool"] = json!(other_pool);
        table["other"]["avg_bounty"] = json!(other);
        table["active"]["bounty_pool"] = json!(own * n as f64);
        table["active"]["avg_bounty"] = json!(own);
        table["total"]["bounty_pool"] = json!(m as f64 * other + n as f64 * own);
        table["total"]["avg_bounty"] = json!((m as f64 * other + n as f64 * own) / (n + m) as f64);
    }
    let warning = discrepancy(&active, &others, a.bounties.as_deref().map(|b| (b, a.other_bounty)));
    let others: Vec<f64> = match a.other_stacks {
        Some(given) => given,
        None => others.into_iter().map(|x| grain.value(x)).collect(),
    };
    value["other_stacks"] = json!(others);
    value["summary"] = table;
    let rounded = theta_study::equity::rounding_warnings(&amounts, grain);
    if !rounded.is_empty() {
        value["warnings"] = json!(rounded);
    }
    value["warning"] = json!(warning.map(|w| w.message()));
    let mut text = format!(
        "{m} stacks at other tables, average {:.2} (active table {:.2}, all {:.2})",
        s.other_average, s.active_average, s.total_average
    );
    if let Some(w) = warning {
        text.push_str(&format!("\n{}", w.message()));
    }
    // HRC's clipboard form: one stack per line, four decimals.
    let lines: Vec<String> = others.iter().map(|x| format!("{x:.4}")).collect();
    value["text"] = json!(lines.join("\n"));
    Ok(Output { json: value, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_and_warn() {
        let args = |extra: Value| -> MttStacksArgs {
            let mut a = json!({"stacks": [1500, 900, 600], "big_blind": 100});
            for (k, v) in extra.as_object().unwrap() {
                a[k] = v.clone();
            }
            serde_json::from_value(a).unwrap()
        };
        let out = run(args(json!({"players": 30, "total_chips": 30000, "shape": 0.5}))).unwrap();
        let stacks = out.json["other_stacks"].as_array().unwrap();
        assert_eq!(stacks.len(), 27);
        assert!((out.json["summary"]["total"]["chips"].as_f64().unwrap() - 30000.0).abs() < 1e-6);
        assert_eq!(out.json["warning"], Value::Null);
        // The same settings sampled: another list, the same total.
        let sampled = run(args(json!({"players": 30, "total_chips": 30000, "shape": 0.5, "randomize": true}))).unwrap();
        assert_ne!(sampled.json["other_stacks"], out.json["other_stacks"]);
        assert!((sampled.json["summary"]["total"]["chips"].as_f64().unwrap() - 30000.0).abs() < 1e-6);
        // Stacks given: only the check.
        let warned = run(args(json!({"other_stacks": [9000, 8000, 7000]}))).unwrap();
        assert!(warned.json["warning"].as_str().unwrap().starts_with("Stacks:"));
        let bounty = run(args(json!({"other_stacks": [1000, 1000], "bounties": [10, 10, 10], "other_bounty": 30}))).unwrap();
        assert!(bounty.json["warning"].as_str().unwrap().starts_with("Bounties:"));
        assert_eq!(bounty.json["summary"]["total"]["bounty_pool"], 90.0);
    }
}
