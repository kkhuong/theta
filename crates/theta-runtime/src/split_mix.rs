//! SplitMix64 (Steele, Lea, Flood 2014): a small generator that gives the same numbers on every machine. For shuffles,
//! sampled training and made-up spots. How a number is brought into a range is left to who draws it, as files and
//! recorded answers depend on that too.

/// The generator. A seed starts it anywhere; [`Self::state`] is the seed that goes on from here.
#[derive(Clone, Debug)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    #[inline]
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    #[inline]
    pub fn state(&self) -> u64 {
        self.0
    }

    #[allow(clippy::should_implement_trait)] // Never ends, so an iterator's Option would only be in the way.
    #[inline]
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// One of `0..n`, for an `n` far below 2^32.
    #[inline]
    pub fn below(&mut self, n: usize) -> usize {
        (((self.next() >> 32) * n as u64) >> 32) as usize
    }

    /// From 0 up to, never, 1.
    #[inline]
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::SplitMix64;

    /// The numbers of the published generator: trainings and made-up spots are repeated from their seeds.
    #[test]
    fn the_numbers_are_those_of_the_paper() {
        let mut r = SplitMix64::new(0);
        assert_eq!([r.next(), r.next(), r.next()], [0xE220_A839_7B1D_CDAF, 0x6E78_9E6A_A1B9_65F4, 0x06C4_5D18_8009_454F]);
        let mut on = SplitMix64::new(r.state());
        assert_eq!(on.next(), r.next());
    }
}
