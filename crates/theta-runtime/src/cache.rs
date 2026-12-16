//! theta's cache directory, shared by the solve cache (theta-api) and the preflop table cache
//! (theta-preflop `native::mapped`).

use std::path::PathBuf;

/// theta's cache directory: `THETA_CACHE_DIR`, else `~/Library/Caches/theta` (macOS),
/// `%LOCALAPPDATA%\theta\cache` (Windows), `$XDG_CACHE_HOME/theta` or `~/.cache/theta` (Linux
/// and other Unix). The solve cache (theta-api) and the table cache share it.
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("THETA_CACHE_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    if cfg!(target_os = "macos") {
        return std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Caches/theta"));
    }
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("theta").join("cache"));
    }
    if let Some(x) = std::env::var_os("XDG_CACHE_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(x).join("theta"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/theta"))
}
