//! A set of u64 numbers kept as disjoint, non-touching half-open ranges (millions of finished spots stay a few ranges).

use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntervalSet {
    m: BTreeMap<u64, u64>, // start -> end (exclusive)
}

impl IntervalSet {
    pub fn insert(&mut self, a: u64, b: u64) {
        if a >= b {
            return;
        }
        let (mut s, mut e) = (a, b);
        if let Some((&ps, &pe)) = self.m.range(..=s).next_back() {
            if pe >= s {
                s = ps;
                e = e.max(pe);
                self.m.remove(&ps);
            }
        }
        let keys: Vec<u64> = self.m.range(s..=e).map(|(k, _)| *k).collect();
        for k in keys {
            if let Some(ke) = self.m.remove(&k) {
                e = e.max(ke);
            }
        }
        self.m.insert(s, e);
    }

    pub fn contains(&self, n: u64) -> bool {
        self.m.range(..=n).next_back().is_some_and(|(_, &e)| n < e)
    }

    /// How many numbers of [a, b) are in the set.
    pub fn overlap(&self, a: u64, b: u64) -> u64 {
        if a >= b {
            return 0;
        }
        let from = self.m.range(..=a).next_back().map(|(k, _)| *k).unwrap_or(a);
        self.m
            .range(from..b)
            .map(|(&s, &e)| e.min(b).saturating_sub(s.max(a)))
            .sum()
    }

    pub fn len(&self) -> u64 {
        self.m.iter().map(|(s, e)| e - s).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.m.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.m.iter().map(|(&s, &e)| (s, e))
    }

    pub fn end(&self) -> Option<u64> {
        self.m.iter().next_back().map(|(_, &e)| e)
    }
}

/// Sorts and merges ranges (touching ranges join).
pub fn merge(mut v: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    v.retain(|r| r.0 < r.1);
    v.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(v.len());
    for (a, b) in v {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_merges_overlapping_and_touching() {
        let mut s = IntervalSet::default();
        s.insert(10, 20);
        s.insert(30, 40);
        s.insert(20, 30);
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![(10, 40)]);
        s.insert(5, 12);
        s.insert(100, 101);
        s.insert(0, 200);
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![(0, 200)]);
        assert_eq!(s.len(), 200);
    }

    #[test]
    fn contains_and_overlap() {
        let mut s = IntervalSet::default();
        s.insert(10, 20);
        s.insert(30, 40);
        assert!(
            s.contains(10) && s.contains(19) && !s.contains(20) && !s.contains(9) && s.contains(35)
        );
        assert_eq!(s.overlap(0, 100), 20);
        assert_eq!(s.overlap(15, 35), 10);
        assert_eq!(s.overlap(20, 30), 0);
        assert_eq!(s.overlap(12, 13), 1);
    }

    #[test]
    fn merge_sorts_and_joins() {
        assert_eq!(
            merge(vec![(5, 6), (1, 3), (3, 4), (9, 9)]),
            vec![(1, 4), (5, 6)]
        );
    }
}
