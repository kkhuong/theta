//! `theta-tracker`: HRC's import from the PostgreSQL databases of Hold'em
//! Manager 2 and PokerTracker 4 (`C_pQ_`, `C_pR_`).
//!
//!     theta-tracker query  hem2|pt4 ['{"limit":100,"since":"2024-01-01"}']
//!     theta-tracker import hem2|pt4 "host=localhost user=postgres dbname=PT4" ['{..filter..}']
//!     theta-tracker settings  ['{"type":"PT4","host":"localhost","port":5432,"username":"postgres","password":"..","database":"PT4 DB"}']
//!     theta-tracker databases '{..settings..}'
//!     theta-tracker test      '{..settings..}'
//!
//! `query` prints the SQL HRC would send. `import` (only with the cargo
//! feature `postgres`) runs it and prints the hands as JSON, in the form
//! of the `import_hands` operation; its connection may also be the
//! settings as JSON. The filter is the JSON of the `tracker_import`
//! operation without `tracker` and `rows`.
//!
//! `settings`, `databases` and `test` are HRC's preference page "Tracker
//! Database" (`settings.rs`): `settings` connects to nothing and prints the
//! settings with HRC's defaults filled in, the URLs HRC would open and the
//! texts it would send; `databases` ("Select Database") and `test` ("Test
//! Settings") need the cargo feature `postgres`.
//!
//! The query text and the conversion of rows are checked against HRC's
//! own code (`re/harness/compare_tracker.py`). The database side of this
//! program has never been run: there was no tracker database to test with.

use theta_runtime::error::{Context, Error};
use serde_json::{json, Value};

mod settings;

use settings::Settings;

fn usage() -> Error {
    "usage: theta-tracker query hem2|pt4 [filter json]\n       \
     theta-tracker import hem2|pt4 CONNECTION|SETTINGS [filter json]   (needs the cargo feature \"postgres\")\n       \
     theta-tracker settings [settings json]                           (connects to nothing)\n       \
     theta-tracker databases SETTINGS | test SETTINGS                 (need the cargo feature \"postgres\")"
        .into()
}

fn settings_of(text: Option<&String>) -> Result<Settings, Error> {
    let value: Value = match text {
        Some(text) => {
            serde_json::from_str(text).context("the settings are not JSON")?
        }
        None => json!({}),
    };
    Settings::from_json(&value)
}

/// "Select Database": the databases of the server that can be a tracker's.
#[cfg(feature = "postgres")]
fn databases(s: &Settings) -> Result<String, Error> {
    use postgres::{Client, NoTls};
    let failed = |e: postgres::Error| Error::from_cause(e).context(settings::TEST_FAILED);
    let mut client = Client::connect(&s.connection("postgres"), NoTls).map_err(failed)?;
    let rows = client.query(settings::DATABASES_SQL, &[]).map_err(failed)?;
    let names: Vec<String> = rows
        .iter()
        .filter_map(|row| row.get::<_, Option<String>>("datname"))
        .collect();
    let message = if names.is_empty() {
        json!(settings::NO_DATABASES)
    } else {
        Value::Null
    };
    Ok(json!({"databases": names, "message": message}).to_string())
}

/// "Test Settings": connect to the selected database and ask it the tracker's probe.
#[cfg(feature = "postgres")]
fn test(s: &Settings) -> Result<String, Error> {
    use postgres::{Client, NoTls};
    if s.database.is_empty() {
        return Err(settings::NO_DATABASE.into());
    }
    let mut client = Client::connect(&s.connection(&s.database), NoTls)
        .map_err(Error::from_cause)
        .context(settings::TEST_FAILED)?;
    client
        .query(s.tracker.probe(), &[])
        .map_err(Error::from_cause)
        .context(format_args!("{}: {}", settings::TEST_FAILED, s.tracker.mismatch()))?;
    Ok(json!({"ok": true, "message": settings::TEST_OK}).to_string())
}

#[cfg(not(feature = "postgres"))]
fn databases(_: &Settings) -> Result<String, Error> {
    Err("this build has no database client; rebuild with `cargo build --release --features postgres`".into())
}

#[cfg(not(feature = "postgres"))]
fn test(s: &Settings) -> Result<String, Error> {
    if s.database.is_empty() {
        return Err(settings::NO_DATABASE.into());
    }
    Err("this build has no database client; rebuild with `cargo build --release --features postgres`".into())
}

fn arguments(tracker: &str, filter: Option<&String>) -> Result<Value, Error> {
    let mut args: Value = match filter {
        Some(text) => {
            serde_json::from_str(text).context("the filter is not JSON")?
        }
        None => json!({}),
    };
    if !args.is_object() {
        return Err("the filter must be a JSON object".into());
    }
    args["tracker"] = json!(tracker);
    Ok(args)
}

/// HRC's query wrapped so that every column arrives as text, integer or
/// double, whatever types the tracker's schema gives them.
#[cfg(feature = "postgres")]
fn typed(tracker: &str, sql: &str) -> String {
    match tracker {
        "hem2" => format!("select q.handhistory::text as handhistory, q.pokersite_id::int4 as pokersite_id from ({sql}) q"),
        _ => format!(
            "select q.history::text as history, q.id_site::int4 as id_site, q.id_tourney::int4 as id_tourney, \
             q.tourney_no::text as tourney_no, (extract(epoch from q.date_start) * 1000)::float8 as date_start, \
             (extract(epoch from q.date_end) * 1000)::float8 as date_end, q.amt_buyin::float8 as amt_buyin, \
             q.amt_fee::float8 as amt_fee, q.tourneysize::int4 as tourneysize from ({sql}) q order by q.date_played desc"
        ),
    }
}

/// The query of an import. (An answer without one is an error, no empty query.)
fn query(args: &Value) -> Result<String, Error> {
    let out = theta_api::call("tracker_import", args)?;
    out.json.pointer("/sql").and_then(Value::as_str).map(String::from).ok_or_else(|| Error::new("tracker_import: no sql in its answer"))
}

#[cfg(feature = "postgres")]
fn import(tracker: &str, connection: &str, mut args: Value) -> Result<String, Error> {
    use postgres::{Client, NoTls};
    let sql = query(&args)?;
    let mut client =
        Client::connect(connection, NoTls).map_err(Error::from_cause).context("cannot connect")?;
    // HRC's test of the database type.
    let (probe, name) = match tracker {
        "hem2" => ("select * from hand_markings limit 1", "HEM2"),
        _ => (
            "Select amt_before, position from tourney_hand_player_statistics limit 1",
            "PT4",
        ),
    };
    debug_assert!(probe == settings::HEM2_PROBE || probe == settings::PT4_PROBE);
    client
        .query(probe, &[])
        .map_err(Error::from_cause)
        .context(format_args!("Database structure does not appear to match type {name}"))?;
    let rows = client
        .query(typed(tracker, &sql).as_str(), &[])
        .map_err(Error::from_cause)
        .context("the query failed")?;
    let rows: Vec<Value> = rows
        .iter()
        .map(|row| match tracker {
            "hem2" => json!({
                "handhistory": row.get::<_, Option<String>>("handhistory").unwrap_or_default(),
                "pokersite_id": row.get::<_, Option<i32>>("pokersite_id").unwrap_or(-1),
            }),
            _ => json!({
                "history": row.get::<_, Option<String>>("history").unwrap_or_default(),
                "id_site": row.get::<_, Option<i32>>("id_site").unwrap_or(-1),
                "id_tourney": row.get::<_, Option<i32>>("id_tourney").unwrap_or(0),
                "tourney_no": row.get::<_, Option<String>>("tourney_no"),
                "date_start": row.get::<_, Option<f64>>("date_start").unwrap_or(0.0) as i64,
                "date_end": row.get::<_, Option<f64>>("date_end").unwrap_or(0.0) as i64,
                "amt_buyin": row.get::<_, Option<f64>>("amt_buyin").unwrap_or(0.0),
                "amt_fee": row.get::<_, Option<f64>>("amt_fee").unwrap_or(0.0),
                "tourneysize": row.get::<_, Option<i32>>("tourneysize").unwrap_or(0),
            }),
        })
        .collect();
    args["rows"] = json!(rows);
    Ok(theta_api::call("tracker_import", &args)?.json.to_string())
}

#[cfg(not(feature = "postgres"))]
fn import(_tracker: &str, _connection: &str, _args: Value) -> Result<String, Error> {
    Err("this build has no database client; rebuild with `cargo build --release --features postgres`".into())
}

fn run(args: &[String]) -> Result<String, Error> {
    match args.first().map(String::as_str) {
        Some("settings") => return Ok(settings_of(args.get(1))?.describe().to_string()),
        Some("databases") => return databases(&settings_of(Some(args.get(1).ok_or_else(usage)?))?),
        Some("test") => return test(&settings_of(Some(args.get(1).ok_or_else(usage)?))?),
        _ => {}
    }
    let tracker = args.get(1).map(String::as_str);
    if !matches!(tracker, Some("hem2" | "pt4")) {
        return Err(usage());
    }
    let tracker = tracker.unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("query") => {
            query(&arguments(tracker, args.get(2))?)
        }
        Some("import") => {
            let connection = args.get(2).ok_or_else(usage)?;
            // The settings of the preference page instead of a connection string.
            let connection = if connection.trim_start().starts_with('{') {
                let s = settings_of(Some(connection))?;
                if s.database.is_empty() {
                    return Err(settings::NO_DATABASE.into());
                }
                s.connection(&s.database)
            } else {
                connection.clone()
            };
            import(tracker, &connection, arguments(tracker, args.get(3))?)
        }
        _ => Err(usage()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(text) => println!("{text}"),
        Err(e) => {
            e.log();
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
