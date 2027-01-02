//! What tells this run of a server from the one before. A name it hands out for something it holds in memory ("pf1") counts from 1 in every
//! run, so a page or an agent that kept one over a restart got another spot under it, without an error. A server [`mark`]s its start, and its
//! names end in the mark ("pf1-k3x9"); a program that answers one call and ends has no run to be mixed up with and keeps the short names.

use std::sync::OnceLock;

/// Names and numbers of this run.
struct Run {
    start: u64,
    end: String,
}

static RUN: OnceLock<Run> = OnceLock::new();

/// How many starts are told apart: as many as six letters and digits write. They come round after 25 days, to the millisecond.
const STARTS: u64 = 36u64.pow(6);
/// The numbers from one start to the next. (More in a run are fine: another run would have to begin in that very millisecond to meet them.)
const NUMBERS_A_START: u64 = 1000;

/// This process is a server's run, from now on.
pub fn mark() {
    RUN.get_or_init(|| {
        let now = crate::running::since_1970(std::time::SystemTime::now());
        Run::new(now, std::process::id())
    });
}

/// The end of a name of this run: "-k3x9m", or "" where none is marked.
pub fn end() -> &'static str {
    RUN.get().map_or("", |run| &run.end)
}

/// The `count`th thing of a kind that this run numbers, as no other run numbers one (exact in JSON); `count` itself where no run is marked.
pub fn number(count: u64) -> u64 {
    RUN.get().map_or(count, |run| run.number(count))
}

impl Run {
    /// By the time in milliseconds and the process.
    fn new(millis: u64, process: u32) -> Run {
        let start = millis.wrapping_add(u64::from(process).wrapping_mul(1_000_003)) % STARTS;
        let mut rest = start;
        let mut letters = [b'0'; 6];
        for letter in letters.iter_mut().rev() {
            *letter = b"0123456789abcdefghijklmnopqrstuvwxyz"[(rest % 36) as usize];
            rest /= 36;
        }
        Run {
            start,
            end: format!("-{}", String::from_utf8_lossy(&letters)),
        }
    }

    fn number(&self, count: u64) -> u64 {
        self.start * NUMBERS_A_START + count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_starts_have_two_names_and_other_numbers() {
        let millis = 1_798_262_247_900;
        let run = Run::new(millis, 7);
        assert_eq!(run.end.len(), 7);
        for other in [
            Run::new(millis + 1, 7),
            Run::new(millis, 8),
            Run::new(millis + 86_400_000, 7),
        ] {
            assert_ne!(run.end, other.end);
            assert_ne!(run.number(5), other.number(5));
        }
        let largest = Run {
            start: STARTS - 1,
            end: String::new(),
        };
        assert!(
            largest.number(1_000_000_000) < 1 << 53,
            "a page reads it exactly"
        );
    }
}
