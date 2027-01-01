//! Table trainings and strategies in files: a training goes on with the same bits as if it never stopped.

use super::blueprint::{checksum, fnv, BlueprintError};
use super::checkpoint::Sums;
use super::kinds::kind_of;
use super::table::{Row, TableSpec, TableStrategy, TableTrainer, View, VIEW_BYTES};
use crate::hands::draw_value::Rng;
use std::io::{BufReader, Read, Write};
use std::path::Path;

/// A kind of file, and the version of what is in it.
type Magic = [u8; 8];
const TRAINING: Magic = *b"THBDTT03";
const STRATEGY: Magic = *b"THBDTS03";

/// Actions of a view at most, in the lists of a file.
const MOST_ACTIONS: usize = 4;

/// Everything a stored row's meaning depends on.
fn fingerprint(spec: &TableSpec, kind_of: &[u16]) -> u64 {
    let s = &spec.setup;
    let game = (&s.stacks, s.button, s.stakes, s.players_left_in_event, (spec.draws, spec.max_draw, spec.max_bets, spec.pots, spec.crowd, spec.bettor));
    let mut h = checksum(format!("{game:?}").as_bytes());
    kind_of.iter().for_each(|&k| fnv(&mut h, k as u64));
    h
}

fn write(path: &Path, magic: Magic, head: &[u64], rows: impl FnOnce(&mut dyn Output) -> std::io::Result<()>) -> Result<(), BlueprintError> {
    theta_runtime::files::write_whole_with(path, true, BlueprintError::file, |out| {
        let mut out = Sums { file: out, sum: 0 };
        (|| {
            out.put(&magic)?;
            head.iter().try_for_each(|x| out.put(&x.to_le_bytes()))?;
            rows(&mut out)?;
            let sum = out.sum;
            out.file.write_all(&sum.to_le_bytes())
        })()
        .map_err(BlueprintError::file)
    })
}

/// Where rows are written to.
trait Output {
    fn bytes(&mut self, b: &[u8]) -> std::io::Result<()>;
    fn list(&mut self, v: &[f32]) -> std::io::Result<()>;
}

impl<F: Write> Output for Sums<F> {
    fn bytes(&mut self, b: &[u8]) -> std::io::Result<()> {
        self.put(b)
    }
    fn list(&mut self, v: &[f32]) -> std::io::Result<()> {
        self.put_list(v)
    }
}

type Input = Sums<BufReader<std::fs::File>>;

/// Opens a file of `magic` made for the game `print`.
fn open(path: &Path, magic: Magic, print: u64) -> Result<Input, BlueprintError> {
    let file = std::fs::File::open(path).map_err(BlueprintError::file)?;
    let mut file = Sums { file: BufReader::with_capacity(1 << 20, file), sum: 0 };
    let mut found = Magic::default();
    file.take(&mut found)?;
    if found != magic {
        return Err(BlueprintError::NotOne);
    }
    if file.word()? != print {
        return Err(BlueprintError::OtherGame);
    }
    Ok(file)
}

fn view<F: Read>(file: &mut Sums<F>) -> Result<View, BlueprintError> {
    let mut b = [0u8; VIEW_BYTES];
    file.take(&mut b)?;
    Ok(View::from_bytes(&b))
}

fn check(mut file: Input) -> Result<(), BlueprintError> {
    let sum = file.sum;
    if file.word()? == sum { Ok(()) } else { Err(BlueprintError::Damaged) }
}

/// Views in an order of their own, so that the same training makes the same file.
fn sorted<T>(rows: &std::collections::HashMap<View, T>) -> Vec<([u8; VIEW_BYTES], &T)> {
    let mut v: Vec<_> = rows.iter().map(|(v, r)| (v.to_bytes(), r)).collect();
    v.sort_unstable_by_key(|x| x.0);
    v
}

impl TableTrainer {
    /// Write everything learned. The file at `path` is replaced only once the new one is whole. A responder is not
    /// kept: read back, it would pass for a strategy of its own.
    pub fn save(&self, path: &Path) -> Result<(), BlueprintError> {
        if self.against.is_some() {
            return Err(BlueprintError::Unsuited);
        }
        let head = [fingerprint(&self.spec, &self.kinds.of), self.iters, self.rng.state(), self.rows.len() as u64];
        write(path, TRAINING, &head, |out| {
            for (view, row) in sorted(&self.rows) {
                out.bytes(&view)?;
                out.list(&row.regrets)?;
                out.list(&row.sums)?;
                for g in &row.guess[..self.spec.setup.stacks.len()] {
                    out.bytes(&u64::from(g.seen).to_le_bytes())?;
                    out.list(&g.value)?;
                }
            }
            Ok(())
        })
    }

    /// Go on with the training of `spec` that [`Self::save`] wrote.
    pub fn resume(spec: TableSpec, path: &Path) -> Result<Self, BlueprintError> {
        let mut t = TableTrainer::new(spec)?;
        let mut file = open(path, TRAINING, fingerprint(&t.spec, &t.kinds.of))?;
        t.iters = file.word()?;
        t.rng = Rng::new(file.word()?);
        let most = MOST_ACTIONS * t.kinds.len();
        for _ in 0..file.word()? {
            let view = view(&mut file)?;
            let mut row = Row { regrets: file.take_list(most)?, sums: file.take_list(most)?, ..Row::default() };
            for g in &mut row.guess[..t.spec.setup.stacks.len()] {
                g.seen = file.word()? as u32;
                g.value = file.take_list(most)?;
            }
            t.rows.insert(view, row);
        }
        check(file)?;
        Ok(t)
    }
}

impl TableStrategy {
    pub fn save(&self, path: &Path) -> Result<(), BlueprintError> {
        write(path, STRATEGY, &[fingerprint(&self.spec, &self.kind_of), self.passes, self.rows.len() as u64], |out| {
            for (view, row) in sorted(&self.rows) {
                out.bytes(&view)?;
                out.bytes(&(row.len() as u64).to_le_bytes())?;
                out.bytes(row)?;
            }
            Ok(())
        })
    }

    /// Read a strategy of `spec`. A file from another game or grouping is refused.
    pub fn open(spec: TableSpec, path: &Path) -> Result<Self, BlueprintError> {
        let kind_of = kind_of(spec.max_draw);
        let kinds = kind_of.iter().max().map_or(0, |&k| k as usize + 1);
        let mut file = open(path, STRATEGY, fingerprint(&spec, &kind_of))?;
        let mut s = TableStrategy { rows: Default::default(), kind_of, spec, passes: file.word()? };
        for _ in 0..file.word()? {
            let view = view(&mut file)?;
            let n = file.word()? as usize;
            if n == 0 || n % kinds != 0 || n > MOST_ACTIONS * kinds {
                return Err(BlueprintError::Damaged);
            }
            let mut row = vec![0u8; n];
            file.take(&mut row)?;
            s.rows.insert(view, row);
        }
        check(file)?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_runtime::tempdir::TempDir;

    #[test]
    fn a_stopped_table_training_goes_on_as_if_it_never_had() {
        let spec = TableSpec { draws: 1, ..TableSpec::whole_hand(3, 45, 5) };
        let dir = TempDir::new("badugi-table");
        let (half, a, b, kept) = (dir.path().join("half"), dir.path().join("a"), dir.path().join("b"), dir.path().join("kept"));
        let mut whole = TableTrainer::new(spec.clone()).unwrap();
        whole.train(8, 2);
        whole.save(&half).unwrap();
        let mut again = TableTrainer::resume(spec.clone(), &half).unwrap();
        whole.train(8, 2);
        again.train(8, 1);
        whole.save(&a).unwrap();
        again.save(&b).unwrap();
        assert!(std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap());

        let s = whole.strategy();
        s.save(&kept).unwrap();
        let read = TableStrategy::open(spec.clone(), &kept).unwrap();
        assert_eq!((read.passes(), &read.rows), (16, &s.rows));

        let other = TableSpec { bettor: false, ..spec.clone() };
        assert!(matches!(TableTrainer::resume(other, &a), Err(BlueprintError::OtherGame)));
        assert!(matches!(TableStrategy::open(spec.clone(), &a), Err(BlueprintError::NotOne)));
        let mut bytes = std::fs::read(&kept).unwrap();
        let at = bytes.len() - 100;
        bytes[at] ^= 1;
        std::fs::write(&kept, &bytes).unwrap();
        assert!(matches!(TableStrategy::open(spec.clone(), &kept), Err(BlueprintError::Damaged)));
        std::fs::write(&kept, &bytes[..bytes.len() / 2]).unwrap();
        assert!(matches!(TableStrategy::open(spec, &kept), Err(BlueprintError::EndsEarly)));
    }
}
