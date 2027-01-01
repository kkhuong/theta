//! The public version file's contents, signed. Anyone can read the file (it lies in a public
//! repository); only the holder of the release signing key can write one that a copy believes.
//! A release, `{version, at, title}` as JSON, is signed with Ed25519; the public half of the key is
//! built into the program ([`PUBLIC_KEY`]). A file that is unsigned, signed with another key, damaged,
//! or in the old AES-sealed format is rejected, not misread: no forged "update available" banner.
//!
//! One line: `theta1.` then base64url(signature 64 bytes · release JSON), without padding. The
//! signature covers [`CONTEXT`] followed by the JSON bytes. The private key (32 bytes, 64 hex
//! digits) never lies in the repository: releases read it from `UPDATE_SIGNING_KEY`.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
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

pub(crate) fn base64url(bytes: &[u8]) -> String {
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
pub(crate) fn from_base64url(text: &str) -> Option<Vec<u8>> {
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

/// The public half of the release signing key (Ed25519, 64 hex digits). The private half is
/// kept outside the repository (the GitHub secret `UPDATE_SIGNING_KEY`, and the releaser's
/// `~/.theta-keys/update-ed25519.key`).
pub const PUBLIC_KEY: &str = "256dd8545ae122f02cc5540fd8938f1bb1168a810e4af8c1958ef04acdf7678f";

/// The environment variable a release reads the private key from.
pub const SIGNING_KEY_ENV: &str = "UPDATE_SIGNING_KEY";

/// What the signature covers before the release JSON: a signature made for anything else never
/// passes as a release.
pub const CONTEXT: &[u8] = b"theta-update release v1\n";

const PREFIX: &str = "theta1.";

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
        Err("A release key must be 32 bytes (64 hex digits).".into())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A new random key pair: (private, public), each 64 hex digits.
pub fn new_key_pair() -> Result<(String, String), Error> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(Error::from_cause).context("no random bytes from the system")?;
    let key = SigningKey::from_bytes(&seed);
    seed.fill(0);
    Ok((hex(key.as_bytes()), hex(key.verifying_key().as_bytes())))
}

/// The public key of a private key (both 64 hex digits).
pub fn public_key_of(private_hex: &str) -> Result<String, Error> {
    Ok(hex(SigningKey::from_bytes(&key_of(private_hex)?).verifying_key().as_bytes()))
}

/// The private key in `UPDATE_SIGNING_KEY`; it must be the one [`PUBLIC_KEY`] belongs to unless
/// `public_hex` names another (tests).
pub fn signing_key_from_env(public_hex: &str) -> Result<String, Error> {
    let private = std::env::var(SIGNING_KEY_ENV).map_err(|_| err!("{SIGNING_KEY_ENV} is not set: the release signing key is needed to publish."))?;
    let private = private.trim().to_string();
    if !public_key_of(&private)?.eq_ignore_ascii_case(public_hex.trim()) {
        return Err(err!("{SIGNING_KEY_ENV} is not the key the program checks releases with."));
    }
    Ok(private)
}

fn body_of(release: &Release) -> String {
    format!("{{\"version\":{},\"at\":{},\"title\":{}}}", release.version, Value::from(release.at.as_str()), Value::from(release.title.as_str()))
}

/// A release, signed with the private key: one line.
pub fn seal(release: &Release, private_hex: &str) -> Result<String, Error> {
    let key = SigningKey::from_bytes(&key_of(private_hex)?);
    let body = body_of(release).into_bytes();
    let mut message = Vec::with_capacity(CONTEXT.len() + body.len());
    message.extend_from_slice(CONTEXT);
    message.extend_from_slice(&body);
    let signature = key.sign(&message);
    let mut raw = Vec::with_capacity(64 + body.len());
    raw.extend_from_slice(&signature.to_bytes());
    raw.extend_from_slice(&body);
    Ok(format!("{PREFIX}{}", base64url(&raw)))
}

/// A signed release checked against `public_hex` and read, or `None`: unsigned, signed with
/// another key, damaged, the old sealed format, or not a release.
pub fn open(text: &str, public_hex: &str) -> Option<Release> {
    let key = VerifyingKey::from_bytes(&key_of(public_hex).ok()?).ok()?;
    let raw = from_base64url(text.trim().strip_prefix(PREFIX)?)?;
    if raw.len() < 65 {
        return None;
    }
    let signature = Signature::from_bytes(raw[..64].try_into().ok()?);
    let body = &raw[64..];
    let mut message = Vec::with_capacity(CONTEXT.len() + body.len());
    message.extend_from_slice(CONTEXT);
    message.extend_from_slice(body);
    key.verify_strict(&message, &signature).ok()?;
    let release: Value = serde_json::from_slice(body).ok()?;
    let version = match &release["version"] {
        Value::Number(n) => n.as_u64(),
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

    fn keys() -> (String, String) {
        let private = "11".repeat(32);
        let public = public_key_of(&private).unwrap();
        (private, public)
    }

    fn release(version: u64, title: &str) -> Release {
        Release { version, at: "2026-11-14T15:00:00Z".to_string(), title: title.to_string() }
    }

    #[test]
    fn a_valid_signature_is_accepted() {
        let (private, public) = keys();
        let a = seal(&release(12, "PaddleOCR reads the tables"), &private).unwrap();
        assert!(a.starts_with(PREFIX));
        assert!(a[PREFIX.len()..].bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'), "{a}");
        assert_eq!(open(&a, &public), Some(release(12, "PaddleOCR reads the tables")));
        assert_eq!(open(&format!("{a}\n"), &public).unwrap().version, 12);
    }

    #[test]
    fn a_tampered_payload_is_refused() {
        let (private, public) = keys();
        let a = seal(&release(12, "Real"), &private).unwrap();
        // Every single changed character, anywhere in the line, is refused.
        for at in PREFIX.len()..a.len() {
            let swapped = if &a[at..=at] == "A" { "B" } else { "A" };
            let changed = format!("{}{swapped}{}", &a[..at], &a[at + 1..]);
            if let Some(r) = open(&changed, &public) {
                // A last character can differ only in padding bits that decode to the same bytes.
                assert_eq!(r, release(12, "Real"), "{changed}");
            }
        }
        // A new payload under the old signature: refused.
        let raw = from_base64url(&a[PREFIX.len()..]).unwrap();
        let mut forged = raw[..64].to_vec();
        forged.extend_from_slice(body_of(&release(99, "Real")).as_bytes());
        assert_eq!(open(&format!("{PREFIX}{}", base64url(&forged)), &public), None);
        // Signed with another key, unsigned, or not a key: refused.
        let other = seal(&release(12, "Real"), &"22".repeat(32)).unwrap();
        assert_eq!(open(&other, &public), None);
        assert_eq!(open(&format!("{PREFIX}{}", base64url(body_of(&release(12, "Real")).as_bytes())), &public), None);
        assert_eq!(open(&a, "abc"), None);
        assert!(seal(&release(1, ""), "abc").is_err());
        assert_eq!(open("12", &public), None);
        assert_eq!(open("", &public), None);
        assert_eq!(open("not base64 at all !", &public), None);
    }

    #[test]
    fn the_old_aes_format_is_refused() {
        // The public theta-version.txt as the last AES-256-GCM release wrote it (iv · tag ·
        // ciphertext, base64url), and the same bytes behind the new prefix.
        let old = "gsQ2C20OxRXtlklJx_QAeE3uHi6bDNGNXOKjHXiKXsSKe6H5d-51hVKgXeKHnxgErnDHPdI9kpoJBGYD_r7p4CnfzleMeqx1FqLfxDipiwft9K8y1X9S7uYpGgCpVPq4yxm9gJt2aS14SzqqeW6QMP8tibTGZpc";
        let (_, public) = keys();
        assert_eq!(open(old, &public), None);
        assert_eq!(open(old, PUBLIC_KEY), None);
        assert_eq!(open(&format!("{PREFIX}{old}"), PUBLIC_KEY), None);
    }

    #[test]
    fn titles_keep_every_character() {
        let (private, public) = keys();
        let title = "Quotes \" and \\ and \u{e9}\u{4e2d} \u{1f0a1}, a tab\t";
        let sealed = seal(&release(7, title), &private).unwrap();
        assert_eq!(open(&sealed, &public).unwrap().title, title);
    }

    #[test]
    fn key_pairs_and_the_built_in_public_key() {
        let (private, public) = new_key_pair().unwrap();
        assert_eq!(public_key_of(&private).unwrap(), public);
        assert_ne!(private, new_key_pair().unwrap().0);
        assert!(VerifyingKey::from_bytes(&key_of(PUBLIC_KEY).unwrap()).is_ok());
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
    fn writes_the_time_as_javascript_does() {
        assert_eq!(iso(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_794_668_400, 7), "2026-11-14T15:00:00.007Z");
        assert_eq!(iso(951_782_399, 999), "2000-02-28T23:59:59.999Z");
        assert_eq!(iso(951_782_400, 0), "2000-02-29T00:00:00.000Z");
    }
}
