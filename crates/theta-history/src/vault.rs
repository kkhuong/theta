//! The VAULT reader: the owner's hand database (`~/Code/hand-vault`; the SQLite file
//! `~/Library/Application Support/Hand Vault/hand-vault.db`, table `hands`: one row per hand with the whole
//! hand as JSON), opened **read-only** through the `sqlite3` program (`mode=ro`; when the file's folder
//! cannot take SQLite's lock files, `immutable=1`), with `query_only` on: nothing is ever written. Study
//! only: no HUD, no overlay, no site connector. The model builder that replays the hands
//! (`model_from_vault`) is theta-study's (refactor phase 4: both were theta-api's `models/vault.rs`).

use std::path::PathBuf;

/// VAULT's database: `VAULT_DB`, else `~/Library/Application Support/Hand Vault/hand-vault.db`.
pub fn default_db() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VAULT_DB").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support/Hand Vault/hand-vault.db"))
}

/// Runs a read-only query with the `sqlite3` program; one line per row, columns split by tabs.
pub fn query(db: &std::path::Path, sql: &str) -> Result<Vec<String>, String> {
    if !db.is_file() {
        return Err(format!(
            "no VAULT database at {} (give db, or set VAULT_DB)",
            db.display()
        ));
    }
    let path = db
        .to_string_lossy()
        .replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23");
    let mut last = String::new();
    for mode in ["mode=ro", "mode=ro&immutable=1"] {
        let out = std::process::Command::new("sqlite3")
            .args([
                "-readonly",
                "-batch",
                "-noheader",
                "-separator",
                "\t",
                "-cmd",
                "PRAGMA query_only=1;",
            ])
            .arg(format!("file:{path}?{mode}"))
            .arg(sql)
            .output()
            .map_err(|e| {
                format!("VAULT is read with the sqlite3 program, which did not run: {e}")
            })?;
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::to_string)
                .collect());
        }
        last = String::from_utf8_lossy(&out.stderr).trim().to_string();
    }
    Err(format!("reading VAULT ({}): {last}", db.display()))
}

/// An SQL string literal.
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// VAULT's position names (U7, U8, U9 for the seats before the lojack) as a model's keys.
pub fn position_key(p: &str) -> &str {
    match p {
        "BTN" | "BU" => "BTN",
        "CO" | "HJ" | "LJ" | "SB" | "BB" => p,
        _ => "EP",
    }
}
