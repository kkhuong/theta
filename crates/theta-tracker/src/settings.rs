//! The connection settings of HRC's preference page "Tracker Database"
//! (`TrackerDatabasePrefPage`), its "Select Database" list (`gl`) and its
//! "Test Settings" button (`gm`).
//!
//! Nothing in this file talks to a database: it holds the settings, the
//! texts HRC sends and the messages it shows. The client behind the cargo
//! feature `postgres` (in `main.rs`) uses them.

#![cfg_attr(not(feature = "postgres"), allow(dead_code))]

use theta_runtime::error::Error;
use theta_runtime::err;

use serde_json::{json, Value};

/// The query behind "Select Database", sent to the database `postgres`.
pub const DATABASES_SQL: &str =
    "select datname from pg_database where datname<>'postgres' and datname not like 'template%';";
/// What "Test Settings" asks a database of each type (`pQ`, `pR`).
pub const HEM2_PROBE: &str = "select * from hand_markings limit 1";
pub const PT4_PROBE: &str =
    "Select amt_before, position from tourney_hand_player_statistics limit 1";

pub const NO_DATABASE: &str = "Please select a database name first.";
pub const TEST_OK: &str = "Successfully connected to PostgreSQL database";
pub const TEST_FAILED: &str = "Connection to PostgreSQL database failed";
pub const NO_DATABASES: &str = "Successfully connected to PostgreSQL, but found no valid database.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tracker {
    /// "PokerTracker 4", stored as `PT4`.
    Pt4,
    /// "HoldemManager 2 [Limited Support]", stored as `HM2`.
    Hem2,
}

impl Tracker {
    pub fn parse(text: &str) -> Option<Tracker> {
        match text.to_ascii_lowercase().as_str() {
            "pt4" => Some(Tracker::Pt4),
            "hm2" | "hem2" => Some(Tracker::Hem2),
            _ => None,
        }
    }

    /// The value of HRC's preference `trackerdb.type`.
    pub fn preference(self) -> &'static str {
        match self {
            Tracker::Pt4 => "PT4",
            Tracker::Hem2 => "HM2",
        }
    }

    /// The name the `tracker_import` operation and this program's commands use.
    pub fn name(self) -> &'static str {
        match self {
            Tracker::Pt4 => "pt4",
            Tracker::Hem2 => "hem2",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tracker::Pt4 => "PokerTracker 4",
            Tracker::Hem2 => "HoldemManager 2 [Limited Support]",
        }
    }

    pub fn probe(self) -> &'static str {
        match self {
            Tracker::Pt4 => PT4_PROBE,
            Tracker::Hem2 => HEM2_PROBE,
        }
    }

    /// The message when the probe fails.
    pub fn mismatch(self) -> &'static str {
        match self {
            Tracker::Pt4 => "Database structure does not appear to match type PT4",
            Tracker::Hem2 => "Database structure does not appear to match type HEM2",
        }
    }
}

/// The page's fields, with the defaults HRC ships (`plugin_customization.ini`).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub tracker: Tracker,
    pub host: String,
    /// 1 to 65535.
    pub port: u16,
    pub username: String,
    pub password: String,
    /// Empty until a database is selected.
    pub database: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            tracker: Tracker::Pt4,
            host: "localhost".into(),
            port: 5432,
            username: "postgres".into(),
            password: "postgrespass".into(),
            database: String::new(),
        }
    }
}

impl Settings {
    /// From JSON: `{"type": "PT4"|"HM2", "host", "port", "username",
    /// "password", "database"}`; what is left out keeps HRC's default.
    /// HRC's preference names (`trackerdb.type`, .., `trackerdb.name`) are read too.
    pub fn from_json(value: &Value) -> Result<Settings, Error> {
        let object = value
            .as_object()
            .ok_or("the settings must be a JSON object")?;
        let mut s = Settings::default();
        for (key, v) in object {
            let key = key.strip_prefix("trackerdb.").unwrap_or(key);
            let text = || {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| err!("{key} must be a string"))
            };
            match key {
                "type" | "tracker" => {
                    s.tracker = Tracker::parse(&text()?).ok_or("type must be PT4 or HM2")?
                }
                "host" => s.host = text()?,
                "port" => {
                    let port = v
                        .as_u64()
                        .or_else(|| v.as_str().and_then(|t| t.parse().ok()))
                        .ok_or("port must be a number")?;
                    s.port = u16::try_from(port)
                        .ok()
                        .filter(|&p| p >= 1)
                        .ok_or("port must be between 1 and 65535")?;
                }
                "username" | "user" => s.username = text()?,
                "password" => s.password = text()?,
                "database" | "name" | "dbname" => s.database = text()?,
                other => {
                    return Err(err!(
                    "unknown setting \"{other}\": type, host, port, username, password, database"
                ))
                }
            }
        }
        Ok(s)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "type": self.tracker.preference(), "host": self.host, "port": self.port,
            "username": self.username, "password": self.password, "database": self.database,
        })
    }

    /// HRC's connection URL (`TrackerDatabasePrefPage.a(String, int, String, String, String)`).
    pub fn jdbc_url(&self, database: &str) -> String {
        format!("jdbc:postgresql://{}:{}/{}", self.host, self.port, database)
    }

    /// The same connection as a libpq-style string, as the Rust client
    /// takes it. As in HRC, no user name means no password either.
    pub fn connection(&self, database: &str) -> String {
        let quote = |v: &str| format!("'{}'", v.replace('\\', "\\\\").replace('\'', "\\'"));
        let mut out = format!(
            "host={} port={} dbname={}",
            quote(&self.host),
            self.port,
            quote(database)
        );
        if !self.username.is_empty() {
            out.push_str(&format!(" user={}", quote(&self.username)));
            if !self.password.is_empty() {
                out.push_str(&format!(" password={}", quote(&self.password)));
            }
        }
        out
    }

    /// What the commands print for these settings without connecting:
    /// the settings, HRC's URLs and the texts that would be sent.
    pub fn describe(&self) -> Value {
        let mut settings = self.to_json();
        // Never echo the password.
        settings["password"] = json!(if self.password.is_empty() { "" } else { "***" });
        json!({
            "settings": settings,
            "tracker": self.tracker.name(),
            "label": self.tracker.label(),
            "databases": {"url": self.jdbc_url("postgres"), "sql": DATABASES_SQL},
            "test": if self.database.is_empty() {
                json!({"error": NO_DATABASE})
            } else {
                json!({"url": self.jdbc_url(&self.database), "sql": self.tracker.probe()})
            },
            "defaults": {"type": "PT4", "host": "localhost", "port": 5432, "username": "postgres"},
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings() {
        let s = Settings::from_json(&json!({})).unwrap();
        assert_eq!(s, Settings::default());
        assert_eq!(
            s.jdbc_url("postgres"),
            "jdbc:postgresql://localhost:5432/postgres"
        );
        assert_eq!(s.describe()["test"]["error"], NO_DATABASE);
        let s = Settings::from_json(&json!({"type": "HM2", "trackerdb.host": "10.0.0.5", "port": "5433", "username": "", "database": "it's"})).unwrap();
        assert_eq!((s.tracker, s.port), (Tracker::Hem2, 5433));
        assert_eq!(
            s.connection(&s.database),
            "host='10.0.0.5' port=5433 dbname='it\\'s'"
        );
        assert_eq!(s.describe()["test"]["sql"], HEM2_PROBE);
        assert_eq!(s.describe()["settings"]["password"], "***");
        assert!(
            Settings::from_json(&json!({"port": 0})).is_err()
                && Settings::from_json(&json!({"type": "HM3"})).is_err()
        );
        assert!(Settings::from_json(&json!({"hots": "x"})).is_err());
    }
}
