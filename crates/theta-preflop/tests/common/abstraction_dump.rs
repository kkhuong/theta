//! The Rust side of `re/harness/.../AbstractionHarness.java`: reads the same
//! cases and prints the same lines, so the two outputs can be compared as
//! text. Used by `tests/abstraction_fixtures.rs` and by
//! `examples/abstraction_dump.rs`.
#![allow(dead_code)]

use theta_runtime::err;
use theta_runtime::error::Error;
use theta_preflop::abstraction::{build, AbstractionConfig, PlayerConfig, Registry, StreetConfig, SubtreeConfig};
use serde_json::Value;

/// The part of a calculation's settings that HRC `qa.a(JsonObject, pg)`
/// reads, as the configuration of the port.
pub fn config_from_settings(settings: &Value) -> Result<AbstractionConfig, Error> {
    let list = settings["engine"]["configuration"]["abstractions"].as_array().ok_or_else(|| err!("no abstractions in the settings"))?;
    let street = |a: &Value| StreetConfig {
        buckets: a["buckets"].as_i64().map(|b| b as i32),
        id: a["id"].as_str().map(str::to_string),
        effective: a["effective"].as_array().map(|e| e.iter().map(|x| x.as_i64().unwrap_or(-1) as i32).collect()),
    };
    let subtree = match settings.get("subtree") {
        None => None,
        Some(s) => {
            let players = s["players"].as_object().ok_or_else(|| err!("no players in the subtree"))?;
            let player = |i: usize| -> Result<PlayerConfig, Error> {
                let p = players.get(&i.to_string()).ok_or_else(|| err!("no player {i} in the subtree"))?;
                Ok(PlayerConfig {
                    active: p["active"].as_bool().ok_or_else(|| err!("no \"active\""))?,
                    range: p["range"].as_str().unwrap_or_default().to_string(),
                })
            };
            Some(SubtreeConfig {
                street: s["street"].as_u64().ok_or_else(|| err!("no street in the subtree"))? as usize,
                board: s["board"].as_str().ok_or_else(|| err!("no board in the subtree"))?.to_string(),
                players: (0..players.len()).map(player).collect::<Result<_, _>>()?,
                river_suits: Default::default(),
            })
        }
    };
    Ok(AbstractionConfig { streets: list.iter().map(street).collect(), subtree })
}

/// Cumulative boards from five card indices.
fn boards(cards: &[Value]) -> [u64; 4] {
    let mut boards = [0u64; 4];
    for (i, card) in cards.iter().take(5).enumerate() {
        boards[i.saturating_sub(1).max(1)] |= 1u64 << card.as_u64().unwrap_or(0);
    }
    boards[2] |= boards[1];
    boards[3] |= boards[2];
    boards
}

fn join(values: Result<Option<Vec<i32>>, Error>) -> String {
    match values {
        Err(_) => "E".into(),
        Ok(None) => "null".into(),
        Ok(Some(v)) => v.iter().map(i32::to_string).collect::<Vec<_>>().join(" "),
    }
}

/// Count of buckets, largest bucket and FNV-1a hash of a table.
fn digest(values: &[i32]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for v in values {
        for b in v.to_le_bytes() {
            hash = (hash ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    let count = values.iter().filter(|&&v| v >= 0).count();
    format!("{count} {} {hash:x}", values.iter().copied().max().unwrap_or(-1))
}

/// The output lines of one case (see `AbstractionHarness.java`).
pub fn dump_case(case: &Value, registry: &Registry) -> Vec<String> {
    let mut out = vec![format!("C {}", case["name"].as_str().unwrap_or_default())];
    let players = case["players"].as_u64().unwrap_or(0) as usize;
    let set = match config_from_settings(&case["settings"]).and_then(|config| build(&config, registry)) {
        Ok(set) => set,
        Err(e) => {
            eprintln!("{}: {e}", case["name"]);
            out.push("E".into());
            return out;
        }
    };
    let counts = |f: &dyn Fn(usize) -> usize| (0..players).map(|p| format!(" {}", f(p))).collect::<String>();
    for street in 0..4 {
        out.push(match set.street(street) {
            None => format!("S {street} null"),
            Some(a) => format!(
                "S {street} {} {} {} {}{}",
                a.street(),
                a.num_buckets(),
                a.is_shared() as u8,
                a.id().unwrap_or("-"),
                counts(&|p| a.player_buckets(p))
            ),
        });
        out.push(format!("N {street} {}{}", set.num_buckets(street), counts(&|p| set.player_buckets(street, p))));
    }
    let empty = Vec::new();
    for (i, deal) in case["deals"].as_array().unwrap_or(&empty).iter().enumerate() {
        let deal = deal.as_array().unwrap();
        let hands: Vec<i32> = deal[..players].iter().map(|h| h.as_i64().unwrap() as i32).collect();
        let boards = boards(&deal[players..]);
        for street in 0..4 {
            out.push(format!("D {i} {street} {}", join(set.hand_buckets(street, &boards, &hands))));
        }
    }
    let digests = case["digest"].as_bool().unwrap_or(false);
    for (i, table) in case["tables"].as_array().unwrap_or(&empty).iter().enumerate() {
        let table = table.as_array().unwrap();
        let (street, player) = (table[0].as_u64().unwrap() as usize, table[1].as_u64().unwrap() as usize);
        let line = match set.combo_buckets(street, &boards(&table[2..]), player) {
            Ok(Some(t)) if digests => digest(&t),
            other => join(other),
        };
        out.push(format!("T {i} {line}"));
    }
    out
}
