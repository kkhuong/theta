//! Versions and updates (README.md, "Updates").
//!
//! The program's version is the whole number in `version.txt`. A release publishes it to a
//! public file, signed ([`code`]: `release.json` names the file; the public key is built in); every
//! copy reads that file with a plain web request and, when the number there is higher than
//! its own, offers to update itself: `git pull --ff-only`, `cargo build --release`, restart
//! ([`updater`]). [`release`] and [`publish`] are the releasing side (`theta-release ship`).
//!
//! The mechanism and the format of the public file are those of VAULT, the author's other
//! program; the two share the public repository, each with a file and a key of its own.

pub mod code;
pub mod legacy;
pub mod publish;
pub mod release;
mod run;
pub mod updater;

pub use code::{open, seal, Release};
pub use updater::{fetch_url, local_version, parse_version, Applied, Failed, Fetched, State, Status, Updater};

use serde_json::Value;
use std::path::{Path, PathBuf};

/// The version the running program was built from: `version.txt` when it was compiled.
pub fn built_version() -> Option<u64> {
    parse_version(include_str!("../../../version.txt"))
}

/// `release.json`: where releases are published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The public version file, read by every copy.
    pub version_url: String,
    /// The repository that file lies in, written by a release.
    pub version_repo: String,
    /// TRANSITION ONLY (remove after 2027-03-31): the old AES-sealed file and its (public) key,
    /// still written by a release so installs from before signatures update once. Never read by
    /// the program: [`Updater`] trusts only the signed file at `version_url`.
    pub legacy: Option<Legacy>,
    /// The git remote a release from inside a monorepo pushes the program's folder to (subtree split).
    pub mirror_remote: String,
    /// Where that remote points, for the error that tells how to add it.
    pub mirror_url: String,
}

/// The old version file of [`Config::legacy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Legacy {
    /// Its name in the public repository (`theta-version.txt`).
    pub file: String,
    /// The old AES key, 64 hex digits.
    pub key: String,
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| format!("release.json is not JSON: {e}"))?;
        let member = |name: &str| value[name].as_str().map(str::to_string).ok_or(format!("release.json has no \"{name}\""));
        let optional = |name: &str, default: &str| value[name].as_str().unwrap_or(default).to_string();
        Ok(Config {
            version_url: member("versionUrl")?,
            version_repo: member("versionRepo")?,
            legacy: match (value["legacyVersionFile"].as_str(), value["legacyVersionKey"].as_str()) {
                (Some(file), Some(key)) => Some(Legacy { file: file.to_string(), key: key.to_string() }),
                _ => None,
            },
            mirror_remote: optional("mirrorRemote", "mirror-theta"),
            mirror_url: optional("mirrorUrl", ""),
        })
    }

    /// `release.json` of the copy at `root`; the one this program was built with if that
    /// copy has none (a program that was copied away from its repository can still say that
    /// there is a newer version). `THETA_VERSION_URL` replaces the address of the version file.
    pub fn load(root: Option<&Path>) -> Result<Config, String> {
        let on_disk = root.and_then(|root| std::fs::read_to_string(root.join("release.json")).ok());
        let mut config = Config::parse(on_disk.as_deref().unwrap_or(include_str!("../../../release.json")))?;
        if let Some(url) = std::env::var("THETA_VERSION_URL").ok().filter(|url| !url.trim().is_empty()) {
            config.version_url = url.trim().to_string();
        }
        Ok(config)
    }

    /// The name of the public file: the last part of its address.
    pub fn file_name(&self) -> &str {
        let path = self.version_url.split(['?', '#']).next().unwrap_or("");
        path.rsplit('/').next().unwrap_or(path)
    }
}

fn is_root(dir: &Path) -> bool {
    dir.join("version.txt").is_file() && dir.join("Cargo.toml").is_file() && dir.join("crates").is_dir()
}

/// `path` with symbolic links resolved, as `canonicalize`, but without Windows' verbatim prefix (`\\?\C:\...` becomes
/// `C:\...`, `\\?\UNC\server\share` becomes `\\server\share`): git and other programs refuse the verbatim form
/// ("cannot mkdir \\?\C:\...", the public CI's first Windows test run, 2026-12-18). Elsewhere `canonicalize` itself.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let p = path.canonicalize()?;
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{rest}")));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            if rest.as_bytes().get(1) == Some(&b':') {
                return Ok(PathBuf::from(rest));
            }
        }
    }
    Ok(p)
}

/// The copy of the program this executable belongs to: `THETA_UPDATE_ROOT`, else the directory
/// above the executable that holds `version.txt` (`<root>/target/release/theta-website`), else
/// the directory it was built in, if that is still there.
pub fn find_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("THETA_UPDATE_ROOT").filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let exe = std::env::current_exe().ok().and_then(|exe| canonical(&exe).ok());
    if let Some(root) = exe.as_deref().and_then(|exe| exe.ancestors().skip(1).find(|dir| is_root(dir))) {
        return Some(root.to_path_buf());
    }
    let built_in = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    canonical(&built_in).ok().filter(|dir| is_root(dir))
}

/// The updater of this copy of the program ([`find_root`], its `release.json`).
pub fn updater() -> Result<Updater, String> {
    let root = find_root();
    let config = Config::load(root.as_deref())?;
    // Without a copy to update, the check still works against a directory that is none.
    let root = root.unwrap_or_else(|| std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).unwrap_or_default());
    let mut updater = Updater::new(root, config.version_url, code::PUBLIC_KEY);
    updater.built = built_version();
    Ok(updater)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_release_json() {
        let config = Config::parse(include_str!("../../../release.json")).unwrap();
        assert_eq!(config.file_name(), "theta-version-signed.txt");
        assert!(config.version_url.starts_with("https://raw.githubusercontent.com/"));
        assert!(config.version_repo.ends_with("software-version.git"));
        // No key in release.json any more: the old AES key is gone for good.
        assert!(!include_str!("../../../release.json").contains("\"versionKey\""));
        assert_eq!(config.legacy.as_ref().map(|l| l.file.as_str()), Some("theta-version.txt"));
        assert!(Config::parse("{}").unwrap_err().contains("versionUrl"));
        assert!(Config::parse("nonsense").is_err());
    }

    #[test]
    fn this_program_has_a_version_and_a_root() {
        assert!(built_version().is_some_and(|v| v >= 1));
        let root = find_root().expect("the tests run inside the repository");
        assert!(root.join("version.txt").is_file());
        assert_eq!(local_version(&root), built_version());
    }
}
