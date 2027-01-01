//! Table trainings and strategies in files: a training goes on with the same bits as if it never stopped.
//!
//! A file says what it is of ([`TableSpec::describe`]) and brings the draw each hand was offered, from which the kinds
//! of hands follow. So it can be read by a later program and on another computer.

use super::blueprint::BlueprintError;
use super::checkpoint::Sums;
use super::kinds::{kinds_with, Labels};
use super::table::{Chances, Guess, Row, TableSpec, TableStrategy, TableTrainer, View, VIEW_BYTES};
use crate::hands::classes::Classes;
use crate::hands::draw_value::Rng;
use std::collections::HashMap;
use std::io::{BufReader, Read, Seek, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// A kind of file, and the version of what is in it.
type Magic = [u8; 8];
const TRAINING: Magic = *b"THBDTT06";
/// A training whose strategy sums have half the digits. It is read, and written again as [`TRAINING`].
const SHORT_TRAINING: Magic = *b"THBDTT05";
const STRATEGY: Magic = *b"THBDTS05";

/// Actions of a view at most, in the lists of a file.
const MOST_ACTIONS: usize = 4;
/// Bytes of a description at most.
const MOST_WORDS: usize = 1 << 16;

type Output<'a> = Sums<&'a mut std::io::BufWriter<std::fs::File>>;

fn write(
    path: &Path,
    magic: Magic,
    spec: &TableSpec,
    labels: &Labels,
    numbers: &[u64],
    rows: impl FnOnce(&mut Output) -> std::io::Result<()>,
) -> Result<(), BlueprintError> {
    theta_runtime::files::write_whole_with(path, true, BlueprintError::file, |out| {
        let mut out = Sums { file: out, sum: 0 };
        (|| {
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
            rows(&mut out)?;
            let sum = out.sum;
            out.file.write_all(&sum.to_le_bytes())
        })()
        .map_err(BlueprintError::file)
    })
}

type Input = Sums<BufReader<std::fs::File>>;

/// Opens a file of one of `magics` made for `spec`: what follows, its labels, and which it is.
fn open(
    path: &Path,
    magics: &[Magic],
    spec: &TableSpec,
) -> Result<(Input, Arc<Labels>, Magic), BlueprintError> {
    let file = std::fs::File::open(path).map_err(BlueprintError::file)?;
    let mut file = Sums {
        file: BufReader::with_capacity(1 << 20, file),
        sum: 0,
    };
    let mut found = Magic::default();
    file.take(&mut found)?;
    if !magics.contains(&found) {
        return Err(BlueprintError::NotOne);
    }
    let words = file.word()? as usize;
    if words > MOST_WORDS {
        return Err(BlueprintError::Damaged);
    }
    let mut game = vec![0u8; words];
    file.take(&mut game)?;
    if game != spec.describe().as_bytes() {
        return Err(BlueprintError::OtherGame);
    }
    let mut second = vec![[0u8; 4]; Classes::get().count()];
    file.take(second.as_flattened_mut())?;
    if second.as_flattened().iter().any(|&m| m > 15) {
        return Err(BlueprintError::Damaged);
    }
    let labels = Labels::with(second);
    // The ranking of hands or the numbering of suit classes changed: the rows would belong to other hands.
    if file.word()? != labels.print() {
        return Err(BlueprintError::OtherGame);
    }
    file.word()?;
    file.word()?;
    Ok((file, Arc::new(labels), found))
}

fn view<F: Read>(file: &mut Sums<F>) -> Result<View, BlueprintError> {
    let mut b = [0u8; VIEW_BYTES];
    file.take(&mut b)?;
    Ok(View::from_bytes(&b))
}

fn sums(file: &mut Input, most: usize) -> Result<Vec<f64>, BlueprintError> {
    let n = file.word()? as usize;
    if n > most {
        return Err(BlueprintError::Damaged);
    }
    let mut bytes = vec![0u8; 8 * n];
    file.take(&mut bytes)?;
    Ok(bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| f64::from_le_bytes(*b))
        .collect())
}

fn check(mut file: Input) -> Result<std::fs::File, BlueprintError> {
    let sum = file.sum;
    if file.word()? == sum {
        Ok(file.file.into_inner())
    } else {
        Err(BlueprintError::Damaged)
    }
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
    pub fn save(&self, path: &Path) -> Result<(), BlueprintError> {
        self.save_as(path, TRAINING)
    }

    fn save_as(&self, path: &Path, magic: Magic) -> Result<(), BlueprintError> {
        if self.against.is_some() {
            return Err(BlueprintError::Unsuited);
        }
        write(
            path,
            magic,
            &self.spec,
            &self.kinds.labels,
            &[self.iters, self.rng.state(), self.rows.len() as u64],
            |out| {
                for (view, row) in sorted(self.rows.iter()) {
                    out.put(&view)?;
                    out.put_list(&row.regrets)?;
                    if magic == SHORT_TRAINING {
                        out.put_list(&row.sums.iter().map(|&x| x as f32).collect::<Vec<_>>())?;
                    } else {
                        let sums: Vec<u8> = row.sums.iter().flat_map(|x| x.to_le_bytes()).collect();
                        out.put(&(row.sums.len() as u64).to_le_bytes())?;
                        out.put(&sums)?;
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
    pub fn resume(spec: TableSpec, path: &Path) -> Result<Self, BlueprintError> {
        let (mut file, labels, magic) = open(path, &[TRAINING, SHORT_TRAINING], &spec)?;
        let mut t = TableTrainer::with(spec, kinds_with(&labels))?;
        t.iters = file.word()?;
        t.rng = Rng::new(file.word()?);
        let k = labels.len();
        for _ in 0..file.word()? {
            let view = view(&mut file)?;
            let regrets = file.take_list(MOST_ACTIONS * k)?;
            let sums = if magic == SHORT_TRAINING {
                file.take_list(MOST_ACTIONS * k)?
                    .into_iter()
                    .map(f64::from)
                    .collect()
            } else {
                sums(&mut file, MOST_ACTIONS * k)?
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
                let mut value = vec![0u8; if seen == [0; 4] { 0 } else { 2 * k }];
                file.take(&mut value)?;
                let value = value
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes(*b))
                    .collect();
                *g = Guess {
                    seen: u32::from_le_bytes(seen),
                    scale: f32::from_le_bytes(scale),
                    value,
                };
            }
            t.rows.insert(view, row);
        }
        check(file)?;
        Ok(t)
    }
}

impl TableStrategy {
    pub fn save(&self, path: &Path) -> Result<(), BlueprintError> {
        // One that lies in a file is there already.
        let Chances::Held(rows) = &self.rows else {
            return Err(BlueprintError::Unsuited);
        };
        write(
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
    pub fn open(spec: TableSpec, path: &Path) -> Result<Self, BlueprintError> {
        let mut rows = HashMap::new();
        let (s, _) = Self::read(spec, path, |view, _, row| {
            rows.insert(view, row.to_vec());
        })?;
        Ok(Self {
            rows: Chances::Held(rows),
            ..s
        })
    }

    /// The same, leaving the chances in the file: for one who looks at few decisions. The file is still checked whole.
    pub fn open_filed(spec: TableSpec, path: &Path) -> Result<Self, BlueprintError> {
        let mut at = HashMap::new();
        let (s, file) = Self::read(spec, path, |view, start, row| {
            at.insert(view, (start, row.len()));
        })?;
        Ok(Self {
            rows: Chances::Filed {
                file: Mutex::new(file),
                at,
            },
            ..s
        })
    }

    /// Goes through a file: of every view, where its chances start and what they are. Gives the strategy without them.
    fn read(
        spec: TableSpec,
        path: &Path,
        mut each: impl FnMut(View, u64, &[u8]),
    ) -> Result<(Self, std::fs::File), BlueprintError> {
        let (mut file, labels, _) = open(path, &[STRATEGY], &spec)?;
        let kinds = labels.len();
        let s = TableStrategy {
            rows: Chances::Held(HashMap::new()),
            labels,
            spec,
            passes: file.word()?,
        };
        let mut row = Vec::new();
        for _ in 0..file.word()? {
            let view = view(&mut file)?;
            let n = file.word()? as usize;
            if n == 0 || !n.is_multiple_of(kinds) || n > MOST_ACTIONS * kinds {
                return Err(BlueprintError::Damaged);
            }
            let start = file.file.stream_position().map_err(BlueprintError::file)?;
            row.resize(n, 0);
            file.take(&mut row)?;
            each(view, start, &row);
        }
        Ok((s, check(file)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            Err(BlueprintError::OtherGame)
        ));
        assert!(matches!(
            TableStrategy::open(spec.clone(), &a),
            Err(BlueprintError::NotOne)
        ));
        let mut bytes = std::fs::read(&kept).unwrap();
        let at = bytes.len() - 100;
        bytes[at] ^= 1;
        std::fs::write(&kept, &bytes).unwrap();
        assert!(matches!(
            TableStrategy::open(spec.clone(), &kept),
            Err(BlueprintError::Damaged)
        ));
        std::fs::write(&kept, &bytes[..bytes.len() / 2]).unwrap();
        assert!(matches!(
            TableStrategy::open(spec, &kept),
            Err(BlueprintError::EndsEarly)
        ));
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
