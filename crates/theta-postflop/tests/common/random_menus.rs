//! Random bet menus for the tests of the tree builders.
#![allow(dead_code)]

pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    pub fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }

    /// One of them, or none, as often as not.
    pub fn maybe<T: Copy>(&mut self, of: &[T]) -> Option<T> {
        (self.below(2) == 0).then(|| self.pick(of))
    }

    /// Up to `most` sizes in % of the pot, in any order.
    pub fn sizes(&mut self, most: usize) -> Vec<f64> {
        (0..self.below(most as u64 + 1)).map(|_| self.pick(&[0.0, 10.0, 25.0, 33.0, 50.0, 66.7, 75.0, 120.0, 250.0])).collect()
    }
}
