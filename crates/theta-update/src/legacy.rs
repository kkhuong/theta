//! TRANSITION ONLY (remove after 2027-03-31, docs/reference/updates.md "Signed releases").
//!
//! The old AES-256-GCM sealed version file, written (never read) so that installs from before
//! signed releases still see "update available" once and update; after that update they check
//! signatures ([`crate::code`]). Its key is the old public `versionKey` (now `legacyVersionKey` in
//! release.json): it was never secret, which is why it is no longer trusted. Nothing in the
//! program opens this format.

use theta_runtime::error::{Context, Error};
use crate::code::{base64url, Release};
use aes_gcm::aead::{AeadInPlace, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use serde_json::Value;

/// The 32 bytes of a key given as 64 hex digits.
fn key_of(hex: &str) -> Result<[u8; 32], Error> {
    let hex = hex.trim();
    let mut key = [0u8; 32];
    let ok = hex.len() == 64
        && hex.is_ascii()
        && key.iter_mut().enumerate().all(|(i, byte)| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map(|b| *byte = b).is_ok());
    if ok {
        Ok(key)
    } else {
        Err("The release key must be 32 bytes (64 hex digits).".into())
    }
}

/// A release, sealed: one line of base64url.
pub fn seal_legacy(release: &Release, key_hex: &str) -> Result<String, Error> {
    let key = key_of(key_hex)?;
    let mut iv = [0u8; 12];
    getrandom::fill(&mut iv).map_err(Error::from_cause).context("no random bytes from the system")?;
    // The member order of JSON.stringify({version, at, title}).
    let mut body =
        format!("{{\"version\":{},\"at\":{},\"title\":{}}}", release.version, Value::from(release.at.as_str()), Value::from(release.title.as_str()))
            .into_bytes();
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| Error::new(e.to_string()))?;
    let tag = cipher.encrypt_in_place_detached(Nonce::from_slice(&iv), b"", &mut body).map_err(|e| Error::new(e.to_string()))?;
    let mut raw = Vec::with_capacity(28 + body.len());
    raw.extend_from_slice(&iv);
    raw.extend_from_slice(&tag);
    raw.extend_from_slice(&body);
    Ok(base64url(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::from_base64url;
    use aes_gcm::Tag;

    /// A sealed release opened, or `None`: not made with this key, damaged, or not a release.
    fn open_legacy(text: &str, key_hex: &str) -> Option<Release> {
        let key = key_of(key_hex).ok()?;
        let raw = from_base64url(text.trim())?;
        if raw.len() < 29 {
            return None;
        }
        let mut body = raw[28..].to_vec();
        let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
        cipher.decrypt_in_place_detached(Nonce::from_slice(&raw[..12]), b"", &mut body, Tag::from_slice(&raw[12..28])).ok()?;
        let release: Value = serde_json::from_slice(&body).ok()?;
        let version = match &release["version"] {
            Value::Number(n) => n.as_u64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && *f >= 1.0 && *f < 9e15).map(|f| f as u64)),
            _ => None,
        }
        .filter(|v| *v > 0)?;
        let text_of = |value: &Value| match value {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        Some(Release { version, at: text_of(&release["at"]), title: text_of(&release["title"]) })
    }


    const OLD_KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

    fn release() -> Release {
        Release { version: 12, at: "2026-11-14T15:00:00Z".into(), title: "Twelve".into() }
    }

    #[test]
    fn old_installs_still_open_the_legacy_line() {
        let line = seal_legacy(&release(), OLD_KEY).unwrap();
        assert_eq!(open_legacy(&line, OLD_KEY), Some(release()));
    }

    #[test]
    fn the_new_app_ignores_the_legacy_line() {
        let line = seal_legacy(&release(), OLD_KEY).unwrap();
        assert_eq!(crate::code::open(&line, crate::code::PUBLIC_KEY), None);
        let private = "33".repeat(32);
        assert_eq!(crate::code::open(&line, &crate::code::public_key_of(&private).unwrap()), None);
    }
}
