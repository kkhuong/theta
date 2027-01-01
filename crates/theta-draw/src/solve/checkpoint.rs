//! The whole state of a [`RangeTrainer`] in a file, so that a long training goes on where it stopped, with the same
//! bits as if it never had.

use super::blueprint::{checksum, fingerprint};
use super::error::StoreError;
use super::pairs::SamplerSpec;
use super::ranges::RangeTrainer;
use crate::hands::draw_value::Rng;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"THBDGT01";

/// Every list of a node starts with its length, which is at most this many times the hand buckets.
const MOST_ROWS: usize = 32;

/// Numbers written and read while a running sum is kept of them.
pub(super) struct Sums<F> {
    pub file: F,
    pub sum: u64,
}

pub(super) type Output<'a> = Sums<&'a mut BufWriter<File>>;
pub(super) type Input = Sums<BufReader<File>>;

/// Writes a file whose last word is the sum of all before it. The file at `path` is replaced only once the new one is whole.
pub(super) fn write(
    path: &Path,
    fill: impl FnOnce(&mut Output) -> std::io::Result<()>,
) -> Result<(), StoreError> {
    theta_runtime::files::write_whole_with(path, true, StoreError::file, |file| {
        let mut out = Sums { file, sum: 0 };
        fill(&mut out).map_err(StoreError::file)?;
        let sum = out.sum.to_le_bytes();
        out.file.write_all(&sum).map_err(StoreError::file)
    })
}

impl Input {
    pub fn open(path: &Path) -> Result<Input, StoreError> {
        let file = File::open(path).map_err(StoreError::file)?;
        Ok(Sums {
            file: BufReader::with_capacity(1 << 20, file),
            sum: 0,
        })
    }

    /// Reads the last word, and gives the file back if it is the sum of all before it.
    pub fn end(mut self) -> Result<File, StoreError> {
        let sum = self.sum;
        if self.word()? == sum {
            Ok(self.file.into_inner())
        } else {
            Err(StoreError::Damaged)
        }
    }
}

impl<F> Sums<F> {
    fn add(&mut self, bytes: &[u8]) {
        self.sum = self.sum.rotate_left(7) ^ checksum(bytes);
    }
}

impl<F: Write> Sums<F> {
    pub fn put(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.add(bytes);
        self.file.write_all(bytes)
    }

    /// A list of numbers, each as its bytes, and before them how many they are.
    pub fn put_list<const N: usize>(
        &mut self,
        v: impl ExactSizeIterator<Item = [u8; N]>,
    ) -> std::io::Result<()> {
        self.put(&(v.len() as u64).to_le_bytes())?;
        self.put(&v.flatten().collect::<Vec<u8>>())
    }
}

impl<F: Read> Sums<F> {
    pub fn take(&mut self, bytes: &mut [u8]) -> Result<(), StoreError> {
        self.file
            .read_exact(bytes)
            .map_err(|_| StoreError::EndsEarly)?;
        self.add(bytes);
        Ok(())
    }

    pub fn word(&mut self) -> Result<u64, StoreError> {
        let mut b = [0u8; 8];
        self.take(&mut b)?;
        Ok(u64::from_le_bytes(b))
    }

    /// `n` numbers of `N` bytes each.
    pub fn take_row<const N: usize, T>(
        &mut self,
        n: usize,
        of: impl Fn([u8; N]) -> T,
    ) -> Result<Vec<T>, StoreError> {
        let mut bytes = vec![0u8; N * n];
        self.take(&mut bytes)?;
        Ok(bytes.as_chunks::<N>().0.iter().map(|&b| of(b)).collect())
    }

    /// What [`Self::put_list`] wrote, of at most `most` numbers.
    pub fn take_list<const N: usize, T>(
        &mut self,
        most: usize,
        of: impl Fn([u8; N]) -> T,
    ) -> Result<Vec<T>, StoreError> {
        let n = self.word()? as usize;
        if n > most {
            return Err(StoreError::Damaged);
        }
        self.take_row(n, of)
    }
}

impl RangeTrainer {
    /// Write everything learned. The file at `path` is replaced only once the new one is whole.
    pub fn save(&self, path: &Path) -> Result<(), StoreError> {
        write(path, |out| {
            out.put(MAGIC)?;
            for x in [fingerprint(&self.s.g), self.iters, self.s.rng.state()] {
                out.put(&x.to_le_bytes())?;
            }
            for (rows, guess) in self.rows.iter().zip(&self.guess) {
                out.put_list(rows.iter().map(|x| x.to_le_bytes()))?;
                for g in guess {
                    out.put(&u64::from(g.seen).to_le_bytes())?;
                    out.put_list(g.value.iter().map(|x| x.to_le_bytes()))?;
                }
            }
            Ok(())
        })
    }

    /// Go on with the training of `spec` that [`Self::save`] wrote.
    pub fn resume(spec: SamplerSpec, path: &Path) -> Result<Self, StoreError> {
        let mut t = RangeTrainer::new(spec)?;
        let mut file = Input::open(path)?;
        let mut magic = [0u8; 8];
        file.take(&mut magic)?;
        if &magic != MAGIC {
            return Err(StoreError::NotOne);
        }
        if file.word()? != fingerprint(&t.s.g) {
            return Err(StoreError::OtherGame);
        }
        t.iters = file.word()?;
        t.s.rng = Rng::new(file.word()?);
        let most = MOST_ROWS * t.buckets.len();
        for (rows, guess) in t.rows.iter_mut().zip(&mut t.guess) {
            *rows = file.take_list(most, f32::from_le_bytes)?;
            for g in guess {
                g.seen = file.word()? as u32;
                g.value = file.take_list(most, f32::from_le_bytes)?;
            }
        }
        file.end()?;
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::super::strategy::Trainer;
    use super::super::tree::Memory;
    use super::*;
    use theta_runtime::tempdir::TempDir;

    #[test]
    fn a_stopped_training_goes_on_as_if_it_never_had() {
        let mut spec = SamplerSpec::whole_ranges(100, 5);
        spec.draws = 1;
        spec.cuts.merge = Some(Memory {
            bettor: true,
            older_draw: false,
        });
        let dir = TempDir::new("badugi-checkpoint");
        let path = dir.path().join("half");
        let mut whole = RangeTrainer::new(spec.clone()).unwrap();
        whole.train(8, 2).unwrap();
        whole.save(&path).unwrap();
        let mut again = RangeTrainer::resume(spec.clone(), &path).unwrap();
        whole.train(8, 2).unwrap();
        again.train(8, 1).unwrap();
        assert_eq!((again.iters, &again.rows), (16, &whole.rows));

        // Another game, a damaged file, a short one.
        let mut other = spec.clone();
        other.cuts.merge = Some(Memory::default());
        assert!(matches!(
            RangeTrainer::resume(other, &path),
            Err(StoreError::OtherGame)
        ));
        let mut bytes = std::fs::read(&path).unwrap();
        let at = bytes.len() - 100;
        bytes[at] ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            RangeTrainer::resume(spec.clone(), &path),
            Err(StoreError::Damaged)
        ));
        std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        assert!(matches!(
            RangeTrainer::resume(spec, &path),
            Err(StoreError::EndsEarly)
        ));
    }
}
