//! Table trainings and strategies in files: a training goes on with the same bits as if it never stopped.
//!
//! A file says what it is of ([`TableSpec::describe`]) and brings the draw each hand was offered, from which the buckets
//! of hands follow. So it can be read by a later program and on another computer.

use super::super::checkpoint::{write, Input, Output, Sums};
use super::super::error::StoreError;
use super::super::hand_buckets::{buckets_with, Labels};
use super::spec::TableSpec;
use super::strategy::{Chances, TableStrategy};
use super::trainer::{Guess, Row, TableTrainer, AVERAGE};
use super::view::{View, VIEW_BYTES};
use crate::hands::classes::Classes;
use crate::hands::draw_value::Rng;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// A kind of file, and the version of what is in it.
type Magic = [u8; 8];
const TRAINING: Magic = *b"THBDTT07";
/// A training that does not say how its strategy is averaged. Like the next, it is read, and written again as [`TRAINING`].
const UNSAID_TRAINING: Magic = *b"THBDTT06";
/// And one whose strategy sums have half the digits.
const SHORT_TRAINING: Magic = *b"THBDTT05";
const STRATEGY: Magic = *b"THBDTS05";

/// Actions of a view at most, in the lists of a file.
const MOST_ACTIONS: usize = 4;
/// Bytes of a description at most.
const MOST_WORDS: usize = 1 << 16;

fn write_of(
    path: &Path,
    magic: Magic,
    spec: &TableSpec,
    labels: &Labels,
    numbers: &[u64],
    rows: impl FnOnce(&mut Output) -> std::io::Result<()>,
) -> Result<(), StoreError> {
    write(path, |out| {
        out.put(&magic)?;
        let game = spec.describe();
        out.put(&(game.len() as u64).to_le_bytes())?;
        out.put(game.as_bytes())?;
        out.put(labels.second.as_flattened())?;
        out.put(&labels.print().to_le_bytes())?;
        // For the record: how the training went about it. Another computer may choose otherwise.
        out.put(&spec.batch.to_le_bytes())?;
        out.put(&u64::from(spec.sample_draws_from).to_le_bytes())?;
        numbers.iter().try_for_each(|x| out.put(&x.to_le_bytes()))?;
        rows(out)
    })
}

/// Opens a file of one of `magics` made for `spec`: what follows, its labels, and which it is.
fn open(
    path: &Path,
    magics: &[Magic],
    spec: &TableSpec,
) -> Result<(Input, Arc<Labels>, Magic), StoreError> {
    let mut file = Input::open(path)?;
    let mut found = Magic::default();
    file.take(&mut found)?;
    if !magics.contains(&found) {
        // The same word with a higher version after it.
        let newer = |known: &Magic| known[..6] == found[..6] && known[6..] < found[6..];
        if magics.iter().any(newer) {
            return Err(StoreError::Newer);
        }
        return Err(StoreError::NotOne);
    }
    let words = file.word()? as usize;
    if words > MOST_WORDS {
        return Err(StoreError::Damaged);
    }
    let mut game = vec![0u8; words];
    file.take(&mut game)?;
    if game != spec.describe().as_bytes() {
        return Err(StoreError::OtherGame);
    }
    let mut second = vec![[0u8; 4]; Classes::get().count()];
    file.take(second.as_flattened_mut())?;
    if second.as_flattened().iter().any(|&m| m > 15) {
        return Err(StoreError::Damaged);
    }
    let labels = Labels::with(second);
    // The ranking of hands or the numbering of suit classes changed: the rows would belong to other hands.
    if file.word()? != labels.print() {
        return Err(StoreError::OtherGame);
    }
    file.word()?;
    file.word()?;
    Ok((file, Arc::new(labels), found))
}

fn view<F: Read>(file: &mut Sums<F>) -> Result<View, StoreError> {
    let mut b = [0u8; VIEW_BYTES];
    file.take(&mut b)?;
    Ok(View::from_bytes(&b))
}

/// Views in an order of their own, so that the same training makes the same file.
fn sorted<'a, T: 'a>(
    rows: impl Iterator<Item = (&'a View, &'a T)>,
) -> Vec<([u8; VIEW_BYTES], &'a T)> {
    let mut v: Vec<_> = rows.map(|(v, r)| (v.to_bytes(), r)).collect();
    v.sort_unstable_by_key(|x| x.0);
    v
}

impl TableTrainer {
    /// Write everything learned. The file at `path` is replaced only once the new one is whole. A responder is not
    /// kept: read back, it would pass for a strategy of its own.
    pub fn save(&self, path: &Path) -> Result<(), StoreError> {
        self.save_as(path, TRAINING)
    }

    fn save_as(&self, path: &Path, magic: Magic) -> Result<(), StoreError> {
        if self.against.is_some() {
            return Err(StoreError::Unsuited);
        }
        let mut numbers = vec![self.iters, self.rng.state()];
        if magic == TRAINING {
            numbers.push(u32::from_le_bytes(AVERAGE).into());
        }
        numbers.push(self.rows.len() as u64);
        write_of(
            path,
            magic,
            &self.spec,
            &self.buckets.labels,
            &numbers,
            |out| {
                for (view, row) in sorted(self.rows.iter()) {
                    out.put(&view)?;
                    out.put_list(row.regrets.iter().map(|x| x.to_le_bytes()))?;
                    if magic == SHORT_TRAINING {
                        out.put_list(row.sums.iter().map(|&x| (x as f32).to_le_bytes()))?;
                    } else {
                        out.put_list(row.sums.iter().map(|x| x.to_le_bytes()))?;
                    }
                    for g in &row.guess[..self.spec.setup.stacks.len()] {
                        out.put(&g.seen.to_le_bytes())?;
                        out.put(&g.scale.to_le_bytes())?;
                        let bytes: Vec<u8> = g.value.iter().flat_map(|x| x.to_le_bytes()).collect();
                        out.put(&bytes)?;
                    }
                }
                Ok(())
            },
        )
    }

    /// Go on with the training of `spec` that [`Self::save`] wrote.
    pub fn resume(spec: TableSpec, path: &Path) -> Result<Self, StoreError> {
        let (mut file, labels, magic) =
            open(path, &[TRAINING, UNSAID_TRAINING, SHORT_TRAINING], &spec)?;
        let mut t = TableTrainer::with(spec, buckets_with(&labels))?;
        t.iters = file.word()?;
        t.rng = Rng::new(file.word()?);
        let said = (magic == TRAINING).then(|| file.word()).transpose()?;
        let k = labels.len();
        for _ in 0..file.word()? {
            let view = view(&mut file)?;
            let regrets = file.take_list(MOST_ACTIONS * k, f32::from_le_bytes)?;
            let sums = if magic == SHORT_TRAINING {
                file.take_list(MOST_ACTIONS * k, |b| f64::from(f32::from_le_bytes(b)))?
            } else {
                file.take_list(MOST_ACTIONS * k, f64::from_le_bytes)?
            };
            let mut row = Row {
                regrets,
                sums,
                ..Row::default()
            };
            for g in &mut row.guess[..t.spec.setup.stacks.len()] {
                let (mut seen, mut scale) = ([0u8; 4], [0u8; 4]);
                file.take(&mut seen)?;
                file.take(&mut scale)?;
                let value = if seen == [0; 4] { 0 } else { k };
                let value = file.take_row(value, i16::from_le_bytes)?;
                *g = Guess {
                    seen: u32::from_le_bytes(seen),
                    scale: f32::from_le_bytes(scale),
                    value,
                };
            }
            t.rows.insert(view, row);
        }
        file.end()?;
        let said = said.map(|x| (x as u32).to_le_bytes());
        t.averaged_by(said.unwrap_or_else(|| [t.power_of_sums(); 4]));
        Ok(t)
    }
}

impl TableStrategy {
    pub fn save(&self, path: &Path) -> Result<(), StoreError> {
        // One that lies in a file is there already.
        let Chances::Held(rows) = &self.rows else {
            return Err(StoreError::Unsuited);
        };
        write_of(
            path,
            STRATEGY,
            &self.spec,
            &self.labels,
            &[self.passes, rows.len() as u64],
            |out| {
                for (view, row) in sorted(rows.iter()) {
                    out.put(&view)?;
                    out.put(&(row.len() as u64).to_le_bytes())?;
                    out.put(row)?;
                }
                Ok(())
            },
        )
    }

    /// Read a strategy of `spec`. A file from another game or grouping is refused.
    pub fn open(spec: TableSpec, path: &Path) -> Result<Self, StoreError> {
        Self::read(
            spec,
            path,
            |_, row| row.to_vec(),
            |_, rows| Chances::Held(rows),
        )
    }

    /// The same, leaving the chances in the file: for one who looks at few decisions. The file is still checked whole.
    pub fn open_filed(spec: TableSpec, path: &Path) -> Result<Self, StoreError> {
        let filed = |file, at| Chances::Filed {
            file: Mutex::new(file),
            at,
        };
        Self::read(spec, path, |start, row| (start, row.len()), filed)
    }

    /// Goes through a file: `keep` says what to keep of every view, from where its chances start and what they are, and
    /// `chances` what is made of all that and the file.
    fn read<T>(
        spec: TableSpec,
        path: &Path,
        keep: impl Fn(u64, &[u8]) -> T,
        chances: impl FnOnce(File, HashMap<View, T>) -> Chances,
    ) -> Result<Self, StoreError> {
        let (mut file, labels, _) = open(path, &[STRATEGY], &spec)?;
        let buckets = labels.len();
        let passes = file.word()?;
        let (mut kept, mut row) = (HashMap::new(), Vec::new());
        for _ in 0..file.word()? {
            let view = view(&mut file)?;
            let n = file.word()? as usize;
            if n == 0 || !n.is_multiple_of(buckets) || n > MOST_ACTIONS * buckets {
                return Err(StoreError::Damaged);
            }
            let start = file.file.stream_position().map_err(StoreError::file)?;
            row.resize(n, 0);
            file.take(&mut row)?;
            kept.insert(view, keep(start, &row));
        }
        Ok(TableStrategy {
            rows: chances(file.end()?, kept),
            unread: AtomicBool::new(false),
            labels,
            spec,
            passes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::SolveError;
    use theta_runtime::tempdir::TempDir;

    /// The words files are recognised by. They may gain a version, never change: files of hours of training would no
    /// longer open.
    #[test]
    fn a_file_says_what_it_is_of() {
        assert_eq!(
            TableSpec::deep(6).describe(),
            concat!(
                r#"{"game":"badugi","betting":"fixed limit","table":"6-max","stacks":[400, 400, 400, 400, 400, 400],"button":0,"#,
                r#""blinds":[5,10],"limits":[10,20],"ante":0,"bets_a_round":4,"heads_up_event":false,"draws":3,"#,
                r#""most_cards_a_draw":3,"values":"chips","seats":"grouped","two_way":{"pots":"steps of 25%","last_bettor":true},"#,
                r#""multiway":{"pots":"steps of 50%","last_bettor":false},"view_rules":1}"#
            )
        );
    }

    #[test]
    fn a_stopped_table_training_goes_on_as_if_it_never_had() {
        let spec = TableSpec {
            draws: 1,
            ..TableSpec::whole_hand(3, 45, 5)
        };
        let dir = TempDir::new("badugi-table");
        let (half, a, b, kept) = (
            dir.path().join("half"),
            dir.path().join("a"),
            dir.path().join("b"),
            dir.path().join("kept"),
        );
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
        assert_eq!(read.passes(), 16);
        let (Chances::Held(made), Chances::Held(got)) = (&s.rows, &read.rows) else {
            panic!("both are in memory")
        };
        assert_eq!(made, got);
        // Left in the file, the same chances.
        let filed = TableStrategy::open_filed(spec.clone(), &kept).unwrap();
        assert!(made
            .iter()
            .all(|(view, row)| filed.rows.get(view).unwrap().as_deref() == Some(&row[..])));

        let other = TableSpec {
            max_bets: 2,
            ..spec.clone()
        };
        assert!(matches!(
            TableTrainer::resume(other, &a),
            Err(StoreError::OtherGame)
        ));
        assert!(matches!(
            TableStrategy::open(spec.clone(), &a),
            Err(StoreError::NotOne)
        ));
        let mut bytes = std::fs::read(&kept).unwrap();
        let at = bytes.len() - 100;
        bytes[at] ^= 1;
        std::fs::write(&kept, &bytes).unwrap();
        assert!(matches!(
            TableStrategy::open(spec.clone(), &kept),
            Err(StoreError::Damaged)
        ));
        std::fs::write(&kept, &bytes[..bytes.len() / 2]).unwrap();
        assert!(matches!(
            TableStrategy::open(spec, &kept),
            Err(StoreError::EndsEarly)
        ));
    }

    /// Sums averaged otherwise weigh, after they are taken up, what so many passes weigh now: none is lost, and those to come
    /// are not lost beside them.
    #[test]
    fn a_training_averaged_otherwise_goes_on() {
        let spec = TableSpec {
            draws: 1,
            ..TableSpec::whole_hand(3, 45, 5)
        };
        let dir = TempDir::new("badugi-average");
        let path = dir.path().join("t4");
        let mut whole = TableTrainer::new(spec.clone()).unwrap();
        whole.train(200, 2);
        let all = |t: &TableTrainer| -> f64 { t.rows.iter().flat_map(|r| &r.1.sums).sum() };
        let now = all(&whole);
        // As it would stand there by the fourth power everywhere, and the file not saying so.
        let fourth = (200f64.powi(5) / 5.0) / (200f64.powi(2) / 2.0);
        // But one view, which nobody met since the training went over to it.
        let weight = |r: &Row| r.sums.iter().sum::<f64>();
        let met = whole.rows.iter().filter(|r| weight(r.1) > 0.0);
        let old = *met
            .min_by(|a, b| weight(a.1).total_cmp(&weight(b.1)))
            .unwrap()
            .0;
        for map in whole.rows.0.iter_mut() {
            map.iter_mut()
                .filter(|(view, _)| **view != old)
                .for_each(|(_, r)| r.sums.iter_mut().for_each(|x| *x *= fourth));
        }
        let of_old = whole.rows.get(&old).unwrap().sums.clone();
        assert_eq!(whole.power_of_sums(), 4);
        whole.save_as(&path, UNSAID_TRAINING).unwrap();
        let again = TableTrainer::resume(spec, &path).unwrap();
        assert!((all(&again) / now - 1.0).abs() < 1e-3);
        assert_eq!(again.rows.get(&old).unwrap().sums, of_old);
        assert_eq!(again.power_of_sums(), 1);
    }

    /// A disk that fails, or a file cut short while it is open: that is said, and never taken for a spot that was not trained.
    #[test]
    fn a_strategy_that_cannot_be_read_any_more_says_so() {
        // The whole hand, for a line is read from its start.
        let spec = TableSpec::whole_hand(3, 45, 5);
        let dir = TempDir::new("badugi-unread");
        let path = dir.path().join("s");
        let mut trainer = TableTrainer::new(spec.clone()).unwrap();
        trainer.train(20, 2);
        trainer.strategy().save(&path).unwrap();
        let filed = TableStrategy::open_filed(spec.clone(), &path).unwrap();
        filed.line(&[]).map(|_| ()).unwrap();
        filed.still_read().unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(1).unwrap();
        assert!(matches!(filed.line(&[]), Err(SolveError::StrategyFile)));
        std::fs::write(&path, b"THBDTS99").unwrap();
        let newer = TableStrategy::open(spec, &path);
        assert!(matches!(newer, Err(StoreError::Newer)));
        let hole = [0, 5, 10, 15];
        let tried = filed.tried(&[], hole, 0, None, 250, 1);
        assert!(matches!(tried, Err(SolveError::StrategyFile)));
        assert!(filed.still_read().is_err());
    }

    /// The first long trainings were kept with half the digits in their sums. They go on from where they were.
    #[test]
    fn a_training_with_shorter_sums_goes_on() {
        let spec = TableSpec {
            draws: 1,
            ..TableSpec::whole_hand(3, 45, 5)
        };
        let dir = TempDir::new("badugi-short");
        let path = dir.path().join("short");
        let mut whole = TableTrainer::new(spec.clone()).unwrap();
        whole.train(8, 2);
        whole.save_as(&path, SHORT_TRAINING).unwrap();
        let mut again = TableTrainer::resume(spec, &path).unwrap();
        assert_eq!((again.passes(), again.views()), (8, whole.views()));
        whole.train(8, 2);
        again.train(8, 2);
        for (view, row) in whole.rows.iter() {
            let other = again.rows.get(view).unwrap();
            assert_eq!((&row.regrets, &row.guess), (&other.regrets, &other.guess));
            assert!(row
                .sums
                .iter()
                .zip(&other.sums)
                .all(|(a, b)| (a - b).abs() <= 1e-6 * a.abs()));
        }
    }
}
