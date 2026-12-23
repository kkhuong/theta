//! The public version file's contents, sealed. Anyone can read the file (it lies in a public
//! repository), but it should not say what it is about or how many releases there have been.
//! A release, `{version, at, title}` as JSON, is encrypted with AES-256-GCM under the key of
//! `release.json`, with a fresh random IV each time: the same release never looks the same
//! twice, and the tag means that a file which was not made with the key is rejected, not
//! misread.
//!
//! One line: base64url(iv 12 bytes · tag 16 bytes · ciphertext), without padding. This is
//! byte for byte the format of VAULT's `electron/versionCode.cjs`; either program's tooling
//! opens the other's file, given the key.

use aes_gcm::aead::{AeadInPlace, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce, Tag};
use serde_json::Value;

/// What a release publishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// The program's version: a whole number, at least 1.
    pub version: u64,
    /// When it was released (ISO 8601, UTC).
    pub at: String,
    /// The first line of the release's commit message.
    pub title: String,
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// Reads base64url; like Node's reader it also takes the standard alphabet and padding.
fn from_base64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0u32);
    for byte in text.trim_end_matches('=').bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// The 32 bytes of a key given as 64 hex digits.
fn key_of(hex: &str) -> Result<[u8; 32], String> {
    let hex = hex.trim();
    let mut key = [0u8; 32];
    let ok = hex.len() == 64
        && hex.is_ascii()
        && key.iter_mut().enumerate().all(|(i, byte)| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map(|b| *byte = b).is_ok());
    if ok {
        Ok(key)
    } else {
        Err("The release key must be 32 bytes (64 hex digits).".to_string())
    }
}

/// A new random key, as `release.json` holds it.
pub fn new_key() -> Result<String, String> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| format!("no random bytes from the system: {e}"))?;
    Ok(key.iter().map(|b| format!("{b:02x}")).collect())
}

/// A release, sealed: one line of base64url.
pub fn seal(release: &Release, key_hex: &str) -> Result<String, String> {
    let key = key_of(key_hex)?;
    let mut iv = [0u8; 12];
    getrandom::fill(&mut iv).map_err(|e| format!("no random bytes from the system: {e}"))?;
    // The member order of JSON.stringify({version, at, title}).
    let mut body =
        format!("{{\"version\":{},\"at\":{},\"title\":{}}}", release.version, Value::from(release.at.as_str()), Value::from(release.title.as_str()))
            .into_bytes();
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
    let tag = cipher.encrypt_in_place_detached(Nonce::from_slice(&iv), b"", &mut body).map_err(|e| e.to_string())?;
    let mut raw = Vec::with_capacity(28 + body.len());
    raw.extend_from_slice(&iv);
    raw.extend_from_slice(&tag);
    raw.extend_from_slice(&body);
    Ok(base64url(&raw))
}

/// A sealed release opened, or `None`: not made with this key, damaged, or not a release.
pub fn open(text: &str, key_hex: &str) -> Option<Release> {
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

/// The time now as JavaScript's `new Date().toISOString()` writes it: `2026-11-14T15:00:00.000Z`.
pub fn now_iso() -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    iso(since.as_secs(), since.subsec_millis())
}

fn iso(seconds: u64, millis: u32) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since 1970-01-01 to a date of the Gregorian calendar (Howard Hinnant's civil_from_days).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

    fn release(version: u64, title: &str) -> Release {
        Release { version, at: "2026-11-14T15:00:00Z".to_string(), title: title.to_string() }
    }

    #[test]
    fn seals_the_public_file_unreadable_without_the_key_never_the_same_twice() {
        let a = seal(&release(12, "PaddleOCR reads the tables"), KEY).unwrap();
        let b = seal(&release(12, "PaddleOCR reads the tables"), KEY).unwrap();
        assert_ne!(a, b);
        assert!(a.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'), "{a}");
        assert!(!a.contains("PaddleOCR"));
        assert_eq!(open(&a, KEY), Some(release(12, "PaddleOCR reads the tables")));
        assert_eq!(open(&format!("{b}\n"), KEY).unwrap().version, 12);
        // Another key, a changed character, plain text: rejected, not misread.
        assert_eq!(open(&a, &"22".repeat(32)), None);
        let at = a.len() - 2;
        let swapped = if &a[at..=at] == "A" { "B" } else { "A" };
        assert_eq!(open(&format!("{}{swapped}{}", &a[..at], &a[at + 1..]), KEY), None);
        assert_eq!(open("12", KEY), None);
        assert_eq!(open("", KEY), None);
        assert_eq!(open("not base64 at all !", KEY), None);
        // A key that is not one seals nothing and opens nothing.
        assert!(seal(&release(1, ""), "abc").is_err());
        assert_eq!(open(&a, "abc"), None);
    }

    #[test]
    fn titles_keep_every_character() {
        let title = "Quotes \" and \\ and \u{e9}\u{4e2d} \u{1f0a1}, a tab\t";
        let sealed = seal(&release(7, title), KEY).unwrap();
        assert_eq!(open(&sealed, KEY).unwrap().title, title);
    }

    #[test]
    fn base64url_round_trips_every_length() {
        for len in 0..40usize {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 250) as u8).collect();
            let text = base64url(&bytes);
            assert!(!text.contains('='));
            assert_eq!(from_base64url(&text).unwrap(), bytes);
        }
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(from_base64url("+/8=").unwrap(), [0xfb, 0xff]);
    }

    #[test]
    fn a_new_key_is_64_hex_digits() {
        let key = new_key().unwrap();
        assert_eq!(key.len(), 64);
        assert!(key_of(&key).is_ok());
        assert_ne!(key, new_key().unwrap());
    }

    #[test]
    fn writes_the_time_as_javascript_does() {
        assert_eq!(iso(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_794_668_400, 7), "2026-11-14T15:00:00.007Z");
        assert_eq!(iso(951_782_399, 999), "2000-02-28T23:59:59.999Z");
        assert_eq!(iso(951_782_400, 0), "2000-02-29T00:00:00.000Z");
    }
}
