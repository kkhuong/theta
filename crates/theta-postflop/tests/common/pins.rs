//! The table of `pinned_answers` (theta-postflop, theta-play and theta-study read this one file): a row per case, compared
//! with the file, or written to it with `PINS_UPDATE=1`.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::Mutex;

/// FNV-1a over 64-bit words: the same on every system and in every version of Rust.
pub struct Hash(u64);

impl Default for Hash {
    fn default() -> Self {
        Hash(0xcbf2_9ce4_8422_2325)
    }
}

impl Hash {
    pub fn add(&mut self, word: u64) {
        for b in word.to_le_bytes() {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    /// Strategy sums (`actions` x `hands`) as the strategy they mean; a hand without any plays every action alike.
    pub fn strategy(&mut self, sums: &[f32], actions: usize, hands: usize) {
        assert_eq!(sums.len(), actions * hands);
        for h in 0..hands {
            let total: f32 = (0..actions).map(|a| sums[a * hands + h]).sum();
            for a in 0..actions {
                let x = if total > 0.0 { sums[a * hands + h] / total } else { 1.0 / actions as f32 };
                self.add(x.to_bits() as u64);
            }
        }
    }

    pub fn value(&self) -> u64 {
        self.0
    }

    pub fn text(&self) -> String {
        format!("{:016x}", self.0)
    }
}

pub struct Row {
    name: String,
    cells: Vec<(String, String)>,
}

impl Row {
    pub fn new(name: &str) -> Row {
        Row { name: name.into(), cells: vec![] }
    }

    fn put(&mut self, k: &str, v: String) -> &mut Row {
        self.cells.push((k.into(), v));
        self
    }

    pub fn count(&mut self, k: &str, n: u64) -> &mut Row {
        self.put(k, n.to_string())
    }

    /// All the digits an f64 needs.
    pub fn num(&mut self, k: &str, x: f64) -> &mut Row {
        assert!(x.is_finite(), "{}: {k} is {x}", self.name);
        self.put(k, format!("{x:e}"))
    }

    pub fn nums(&mut self, k: &str, xs: &[f64]) -> &mut Row {
        xs.iter().enumerate().for_each(|(i, &x)| {
            self.num(&format!("{k}{i}"), x);
        });
        self
    }

    pub fn text(&mut self, k: &str, v: String) -> &mut Row {
        self.put(k, v)
    }
}

/// Tests of one program that write the same file take turns.
static FILE: Mutex<()> = Mutex::new(());

pub struct Table {
    path: String,
    group: String,
    known: BTreeMap<String, Vec<(String, String)>>,
    seen: Vec<Row>,
    failed: Vec<String>,
}

fn read(path: &str) -> BTreeMap<String, Vec<(String, String)>> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut w = l.split('\t');
            let name = w.next().unwrap().to_string();
            (name, w.map(|c| c.split_once('=').expect("name=value")).map(|(k, v)| (k.to_string(), v.to_string())).collect())
        })
        .collect()
}

fn updating() -> bool {
    std::env::var_os("PINS_UPDATE").is_some()
}

/// Whether two cells say the same. Hashes: only where the bits are known to repeat.
fn same(k: &str, was: &str, is: &str) -> bool {
    if was == is {
        return true;
    }
    if k == "strategies" || k == "values" {
        let recorded_here = cfg!(all(target_os = "linux", target_arch = "x86_64"));
        return !(recorded_here || std::env::var_os("PINS_BITS").is_some());
    }
    match (was.contains('e'), was.parse::<f64>(), is.parse::<f64>()) {
        // 9 significant digits; under 1e-9 of the pot (all spots: pots of 9 and more) a gain is rounding.
        (true, Ok(a), Ok(b)) => (a - b).abs() <= (5e-9 * a.abs()).max(1e-8),
        _ => false,
    }
}

impl Table {
    pub fn open(path: &str, group: &str) -> Table {
        Table { path: path.into(), group: group.into(), known: read(path), seen: vec![], failed: vec![] }
    }

    pub fn row(&mut self, r: Row) {
        assert!(r.name.starts_with(&format!("{}/", self.group)), "{} in group {}", r.name, self.group);
        match self.known.get(&r.name) {
            None => self.failed.push(format!("{}: not in the table", r.name)),
            Some(was) => {
                if was.len() != r.cells.len() {
                    self.failed.push(format!("{}: {} columns, {} in the table", r.name, r.cells.len(), was.len()));
                }
                for ((k, a), (j, b)) in was.iter().zip(&r.cells) {
                    if k != j || !same(k, a, b) {
                        self.failed.push(format!("{}: {k} was {a}, {j} is {b}", r.name));
                    }
                }
            }
        }
        self.seen.push(r);
    }

    /// Writes the rows (`PINS_UPDATE`), or fails with every difference at once.
    pub fn done(mut self) {
        if updating() {
            let _turn = FILE.lock().unwrap_or_else(|e| e.into_inner());
            let mut all = read(&self.path);
            all.retain(|k, _| !k.starts_with(&format!("{}/", self.group)));
            for r in self.seen {
                all.insert(r.name, r.cells);
            }
            let mut text = String::from("# Written by the test of the same name with PINS_UPDATE=1 (Linux x86-64). Do not edit by hand.\n");
            for (name, cells) in all {
                text += &name;
                cells.iter().for_each(|(k, v)| text += &format!("\t{k}={v}"));
                text.push('\n');
            }
            std::fs::create_dir_all(std::path::Path::new(&self.path).parent().unwrap()).unwrap();
            std::fs::write(&self.path, text).unwrap();
            return;
        }
        // A row nothing asked for: a case that was dropped, not one that still holds.
        for name in self.known.keys().filter(|k| k.starts_with(&format!("{}/", self.group)) && !self.seen.iter().any(|r| r.name == **k)) {
            self.failed.push(format!("{name}: in the table, and no test measured it"));
        }
        assert!(self.failed.is_empty(), "{} answers are not today's ({}):\n{}", self.failed.len(), self.path, self.failed.join("\n"));
    }
}
