//! How much of a long job its next part takes, by how long the part before took. A job is done in parts so that each
//! ends soon: a sampling can then be stopped, and a graphics card's driver does not end a command for its length.

use std::ops::RangeInclusive;

/// A part shorter than this is taken to have lasted this long, seconds: a clock too coarse for it says 0.
const SHORTEST_S: f64 = 1e-6;

/// The size of the next part, so that it lasts about `aim_s` seconds: a part of `size` took `took_s`. Never outside
/// `allowed`.
pub fn next_size(size: u64, took_s: f64, aim_s: f64, allowed: RangeInclusive<u64>) -> u64 {
    let wanted = size as f64 * aim_s / took_s.max(SHORTEST_S);
    (wanted as u64).clamp(*allowed.start(), *allowed.end())
}

#[cfg(test)]
mod tests {
    use super::next_size;

    #[test]
    fn the_next_part_lasts_as_long_as_wanted() {
        // 10 took a second: 5 take half a second.
        assert_eq!(next_size(10, 1.0, 0.5, 1..=50), 5);
        // Never more or less than allowed, and a part that took no time at all is no division by 0.
        assert_eq!(next_size(10, 1000.0, 0.5, 1..=50), 1);
        assert_eq!(next_size(10, 0.001, 0.5, 1..=50), 50);
        assert_eq!(next_size(10, 0.0, 0.5, 1..=50), 50);
    }
}
