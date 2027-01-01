//! The whole state of a [`RangeTrainer`] in a file, so that a long training goes on where it stopped, with the same
//! bits as if it never had.

use super::blueprint::{checksum, fingerprint, BlueprintError};
use super::pairs::SamplerSpec;
use super::ranges::RangeTrainer;
use crate::hands::draw_value::Rng;
use std::io::{BufReader, Read, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"THBDGT01";

/// Every list of a node starts with its length, which is at most this many times the kinds of hand.
const MOST_ROWS: usize = 32;

/// Numbers written and read while a running sum is kept of them.
pub(super) struct Sums<F> {
    pub file: F,
    pub sum: u64,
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

    pub fn put_list(&mut self, v: &[f32]) -> std::io::Result<()> {
        self.put(&(v.len() as u64).to_le_bytes())?;
        let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.put(&bytes)
    }
}

impl<F: Read> Sums<F> {
    pub fn take(&mut self, bytes: &mut [u8]) -> Result<(), BlueprintError> {
        self.file
            .read_exact(bytes)
            .map_err(|_| BlueprintError::EndsEarly)?;
        self.add(bytes);
        Ok(())
    }

    pub fn word(&mut self) -> Result<u64, BlueprintError> {
        let mut b = [0u8; 8];
        self.take(&mut b)?;
        Ok(u64::from_le_bytes(b))
    }

    pub fn take_list(&mut self, most: usize) -> Result<Vec<f32>, BlueprintError> {
        let n = self.word()? as usize;
        if n > most {
            return Err(BlueprintError::Damaged);
        }
        let mut bytes = vec![0u8; 4 * n];
        self.take(&mut bytes)?;
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect())
    }
}

impl RangeTrainer {
    /// Write everything learned. The file at `path` is replaced only once the new one is whole.
    pub fn save(&self, path: &Path) -> Result<(), BlueprintError> {
        theta_runtime::files::write_whole_with(path, true, BlueprintError::file, |out| {
            let mut out = Sums { file: out, sum: 0 };
            (|| {
                out.put(MAGIC)?;
                for x in [fingerprint(&self.s.g), self.iters, self.s.rng.state()] {
                    out.put(&x.to_le_bytes())?;
                }
                for (rows, guess) in self.rows.iter().zip(&self.guess) {
                    out.put_list(rows)?;
                    for g in guess {
                        out.put(&u64::from(g.seen).to_le_bytes())?;
                        out.put_list(&g.value)?;
                    }
                }
                let sum = out.sum;
                out.file.write_all(&sum.to_le_bytes())
            })()
            .map_err(BlueprintError::file)
        })
    }

    /// Go on with the training of `spec` that [`Self::save`] wrote.
    pub fn resume(spec: SamplerSpec, path: &Path) -> Result<Self, BlueprintError> {
        let mut t = RangeTrainer::new(spec)?;
        let file = std::fs::File::open(path).map_err(BlueprintError::file)?;
        let mut file = Sums {
            file: BufReader::with_capacity(1 << 20, file),
            sum: 0,
        };
        let mut magic = [0u8; 8];
        file.take(&mut magic)?;
        if &magic != MAGIC {
            return Err(BlueprintError::NotOne);
        }
        if file.word()? != fingerprint(&t.s.g) {
            return Err(BlueprintError::OtherGame);
        }
        t.iters = file.word()?;
        t.s.rng = Rng::new(file.word()?);
        let most = MOST_ROWS * t.kinds.len();
        for (rows, guess) in t.rows.iter_mut().zip(&mut t.guess) {
            *rows = file.take_list(most)?;
            for g in guess {
                g.seen = file.word()? as u32;
                g.value = file.take_list(most)?;
            }
        }
        let sum = file.sum;
        if file.word()? != sum {
            return Err(BlueprintError::Damaged);
        }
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
            Err(BlueprintError::OtherGame)
        ));
        let mut bytes = std::fs::read(&path).unwrap();
        let at = bytes.len() - 100;
        bytes[at] ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            RangeTrainer::resume(spec.clone(), &path),
            Err(BlueprintError::Damaged)
        ));
        std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        assert!(matches!(
            RangeTrainer::resume(spec, &path),
            Err(BlueprintError::EndsEarly)
        ));
    }
}
