//! The `tracker_import` operation: HRC's import from Hold'em Manager 2 and
//! PokerTracker 4 databases, without the database. It returns the SQL HRC
//! would send for a filter and, given the rows that query returns, the
//! hands. `crates/theta-tracker` runs the query against PostgreSQL.

use theta_runtime::err;
use theta_runtime::error::Error;
use crate::Output;
use theta_history::tracker::{self, Filter, Hem2Row, Pt4Row};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {
    tracker: String,
    #[serde(default)]
    since: Option<String>,
    #[serde(default)]
    until: Option<String>,
    #[serde(default)]
    time_offset: Option<i32>,
    #[serde(default)]
    limit: Option<i32>,
    #[serde(default)]
    range: Option<String>,
    #[serde(default)]
    min_bb: Option<f64>,
    #[serde(default)]
    max_bb: Option<f64>,
    #[serde(default)]
    min_buyin: Option<f64>,
    #[serde(default)]
    max_buyin: Option<f64>,
    #[serde(default)]
    hero: Option<i32>,
    #[serde(default)]
    effective_bb: Option<i32>,
    #[serde(default)]
    players_min: Option<i32>,
    #[serde(default)]
    players_max: Option<i32>,
    #[serde(default)]
    marked_only: bool,
    #[serde(default)]
    now: Option<i64>,
    #[serde(default)]
    rows: Option<Vec<Value>>,
    #[serde(default)]
    include_text: bool,
}

pub fn schema() -> Value {
    let number = |description: &str| json!({"type": "number", "description": description});
    let integer = |description: &str| json!({"type": "integer", "description": description});
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["tracker"],
        "properties": {
            "tracker": {"type": "string", "enum": ["hem2", "pt4"], "description": "Hold'em Manager 2 or PokerTracker 4."},
            "since": {"type": "string", "description": "Earliest day, yyyy-mm-dd. Unlike HRC's dialog, which starts at today, the default is no limit."},
            "until": {"type": "string", "description": "Latest day, yyyy-mm-dd; never later than tomorrow."},
            "time_offset": integer("Hours added to the tracker's times."),
            "limit": integer("At most this many hands, newest first (HRC's dialog: 5000)."),
            "range": {"type": "string", "description": "PT4 only: hands in which the hero held one of these hand classes."},
            "min_bb": number("PT4 only: smallest big blind."),
            "max_bb": number("PT4 only: largest big blind."),
            "min_buyin": number("PT4 only: smallest buy-in including fee."),
            "max_buyin": number("PT4 only: largest buy-in including fee."),
            "hero": integer("PT4 only: the hero's player id in the tracker; default is the tracker's hero flag."),
            "effective_bb": integer("PT4 only: hero's effective stack below this many big blinds."),
            "players_min": integer("PT4 only: fewest players at the table."),
            "players_max": integer("PT4 only: most players at the table."),
            "marked_only": {"type": "boolean", "default": false, "description": "PT4 only: hands with a note or tag."},
            "now": integer("Current time in milliseconds since 1970, for a repeatable query; default: the clock."),
            "rows": {
                "type": "array", "items": {"type": "object"},
                "description": "Rows the query returned, to be converted to hands. hem2: {handhistory, pokersite_id}. \
                                pt4: {history, id_site, id_tourney, tourney_no, date_start, date_end (milliseconds), \
                                amt_buyin, amt_fee, tourneysize}."
            },
            "include_text": {
                "type": "boolean", "default": false,
                "description": "With rows: also return the text each hand was read from, as import_hands does (for review_hands)."
            }
        }
    })
}

/// `yyyy-mm-dd` as milliseconds since 1970 (midnight UTC).
fn day(text: &str, name: &str) -> Result<i64, Error> {
    let parts: Vec<i64> = text.split('-').map(|p| p.parse().map_err(|_| ())).collect::<Result<_, _>>().unwrap_or_default();
    let [y, m, d] = parts[..] else { return Err(err!("{name}: \"{text}\" is not yyyy-mm-dd")) };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Err(err!("{name}: \"{text}\" is not a date"));
    }
    // Days from civil date (proleptic Gregorian).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Ok((era * 146_097 + doe - 719_468) * 86_400_000)
}

fn field<'a>(row: &'a Value, name: &str) -> Result<&'a Value, Error> {
    row.get(name).ok_or_else(|| err!("rows: a row has no \"{name}\""))
}

fn text(row: &Value, name: &str) -> Result<String, Error> {
    field(row, name)?.as_str().map(str::to_string).ok_or_else(|| err!("rows: \"{name}\" must be text"))
}

fn int(row: &Value, name: &str) -> Result<i64, Error> {
    field(row, name)?.as_i64().ok_or_else(|| err!("rows: \"{name}\" must be an integer"))
}

fn number(row: &Value, name: &str) -> Result<f64, Error> {
    field(row, name)?.as_f64().ok_or_else(|| err!("rows: \"{name}\" must be a number"))
}

pub fn run(a: Args) -> Result<Output, String> {
    let now = a.now.unwrap_or_else(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
    });
    let range = match &a.range {
        None => None,
        Some(text) => Some(theta_preflop::range::parse_range(text).ok_or_else(|| err!("range: not a valid range"))?),
    };
    let filter = Filter {
        since: a.since.as_deref().map(|s| day(s, "since")).transpose()?,
        until: a.until.as_deref().map(|s| day(s, "until")).transpose()?,
        time_offset: a.time_offset,
        limit: a.limit,
        range,
        min_bb: a.min_bb,
        max_bb: a.max_bb,
        min_buyin: a.min_buyin,
        max_buyin: a.max_buyin,
        hero: a.hero,
        effective_bb: a.effective_bb,
        players_min: a.players_min,
        players_max: a.players_max,
        marked_only: a.marked_only,
    };
    let offset = a.time_offset.unwrap_or(0);
    let (sql, converted) = match a.tracker.as_str() {
        "hem2" => {
            let converted = match &a.rows {
                None => None,
                Some(rows) => {
                    let rows = rows
                        .iter()
                        .map(|r| Ok(Hem2Row { handhistory: text(r, "handhistory")?, pokersite_id: int(r, "pokersite_id")? as i32 }))
                        .collect::<Result<Vec<_>, Error>>()?;
                    Some(tracker::convert_hem2(&rows, offset))
                }
            };
            (tracker::hem2_query(&filter, now), converted)
        }
        "pt4" => {
            let converted = match &a.rows {
                None => None,
                Some(rows) => {
                    let rows = rows
                        .iter()
                        .map(|r| {
                            Ok(Pt4Row {
                                history: text(r, "history")?,
                                id_site: int(r, "id_site")? as i32,
                                id_tourney: int(r, "id_tourney")? as i32,
                                tourney_no: r.get("tourney_no").and_then(Value::as_str).map(str::to_string),
                                date_start: int(r, "date_start")?,
                                date_end: int(r, "date_end")?,
                                amt_buyin: number(r, "amt_buyin")?,
                                amt_fee: number(r, "amt_fee")?,
                                tourneysize: int(r, "tourneysize")? as i32,
                            })
                        })
                        .collect::<Result<Vec<_>, Error>>()?;
                    Some(tracker::convert_pt4(&rows, offset))
                }
            };
            (tracker::pt4_query(&filter, now), converted)
        }
        other => return Err(err!("tracker: \"{other}\" is neither \"hem2\" nor \"pt4\"").into()),
    };
    let mut result = json!({"sql": sql});
    let mut lines = vec![sql];
    if let Some(converted) = converted {
        let hands: Vec<Value> = converted.hands.iter().map(|h| theta_history::view::hand_json(h, a.include_text)).collect();
        lines.push(format!("{} hands", hands.len()));
        if !converted.log.is_empty() {
            lines.push(converted.log.clone());
        }
        result["hands"] = json!(hands);
        result["log"] = json!(converted.log);
        // Milliseconds as HRC keeps them, for comparing with it.
        result["dates"] = json!(converted
            .hands
            .iter()
            .map(|h| json!({
                "date": h.date,
                "first": h.tournament.as_ref().and_then(|t| t.first_hand),
                "last": h.tournament.as_ref().and_then(|t| t.last_hand),
            }))
            .collect::<Vec<_>>());
    }
    Ok(Output { json: result, text: lines.join("\n") })
}
