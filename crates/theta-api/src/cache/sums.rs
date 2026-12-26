//! The small parts of the answer cache's names and checks: sums of files and texts, a name part of one's own, the rounding settings in a key.

use sha2::{Digest, Sha256};
use std::path::Path;

/// The sum of a file, read in pieces: a solved flop is gigabytes.
pub(super) fn sha256_of_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut sum = Sha256::new();
    std::io::copy(&mut file, &mut sum)?;
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A name part no other writer of the cache folder uses at the same time (this process, this call): two processes or
/// threads solving the same key wrote the same `KEY.tmp.theta` / `KEY.json.tmp`, and the second rename found its file
/// gone (repeat_runs side_by_side: "saving ...tmp.theta: No such file or directory").
pub(super) fn unique() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// The process-wide 16-bit rounding settings that change answers but are not call arguments (`THETA_STOCHASTIC_ROUNDING`,
/// `THETA_MULTIWAY_STOCHASTIC`, `THETA_EXACT_DITHER`), part of every key: a run with one of them changed must not be
/// answered from a run without it (the 3-player rows round stochastically by default since 2026-12-22).
pub fn rounding_identity() -> String {
    format!(
        "rounding {} {} exact {}",
        theta_postflop::tree::rounding_name(),
        theta_postflop::multiway::tree::rounding_name(),
        theta_postflop::tree::exact_dither() as u8
    )
}
