//! What tells this run of a server from the one before. A name it hands out for something it holds in memory ("pf1") counts from 1 in every
//! run, so a page or an agent that kept one over a restart got another spot under it, without an error. A server [`mark`]s its start, and its
//! names end in the mark ("pf1-k3x9"); a program that answers one call and ends has no run to be mixed up with and keeps the short names.

use std::sync::OnceLock;

static MARK: OnceLock<String> = OnceLock::new();

/// This process is a server's run, from now on.
pub fn mark() {
    MARK.get_or_init(|| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        of(now, std::process::id())
    });
}

/// The end of a name of this run: "-k3x9m", or "" where none is marked.
pub fn end() -> &'static str {
    MARK.get().map_or("", String::as_str)
}

/// Six letters and digits of the time in milliseconds and the process: they come round after 25 days, to the millisecond.
fn of(millis: u64, process: u32) -> String {
    let mut x = millis.wrapping_add(u64::from(process).wrapping_mul(1_000_003)) % 36u64.pow(6);
    let mut out = [b'0'; 6];
    for c in out.iter_mut().rev() {
        *c = b"0123456789abcdefghijklmnopqrstuvwxyz"[(x % 36) as usize];
        x /= 36;
    }
    format!("-{}", String::from_utf8_lossy(&out))
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_starts_have_two_names() {
        let start = 1_798_262_247_900;
        assert_eq!(super::of(start, 7).len(), 7);
        assert_ne!(super::of(start, 7), super::of(start + 1, 7));
        assert_ne!(super::of(start, 7), super::of(start, 8));
        assert_ne!(super::of(start, 7), super::of(start + 86_400_000, 7));
    }
}
