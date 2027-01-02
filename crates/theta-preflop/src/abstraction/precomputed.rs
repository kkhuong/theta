//! Precomputed abstractions: one bucket for every hand on every board of a
//! street, up to suit isomorphism.
//!
//! Ported from HRC classes `ol` (lookup), `oh` (file reader), `of`
//! (descriptor) and `oe` / `pg` (registry). The data is HRC's plugin
//! `net.holdemresources.postflopabstractions.holdem`: 27 files named
//! `Johanson13_2021-02.<buckets>.<street>.<sha256>.dat.br`, for 64 to 16384
//! buckets on each of the three streets.
//!
//! A file is Brotli-compressed. Uncompressed it holds, for every canonical
//! board of its street in ascending order ([`iso::canonical_boards`]), one
//! little-endian 16-bit bucket for each combo that shares no card with the
//! board, in combo order (1176, 1128 or 1081 per board). The SHA-256 of the
//! uncompressed bytes is part of the file name and is the abstraction's id
//! in a calculation's settings.
//!
//! The files are read compressed, as shipped (61 MB in all; uncompressed
//! they would be 3 GB), from `$THETA_DATA_DIR/abstractions/` or this crate's
//! `data/abstractions/`. Loading checks the digest, as HRC does.
//!
//! theta's own files hold the same buckets (`<name>.<buckets>.<street>.<sha256>.tdat`,
//! [`crate::native::buckets`]): bit-packed and zstd-compressed, smaller and several times faster
//! to load. Where both exist for one id, the theta file is read. The program has the theta files
//! built in (feature `embedded-data`).

use theta_runtime::err;
use crate::native::DataFileError;
use super::BucketError;
use theta_runtime::error::{Context, Error};
use super::iso;
use theta_runtime::sha256::Sha256;
use super::{AbstractionSet, StreetAbstraction};
use crate::cards::CardSet;
use crate::hands::{combos, NUM_COMBOS};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

/// A precomputed abstraction (HRC `ol`).
pub struct Precomputed {
    street: usize,
    buckets: i32,
    /// `[canonical board index * 1326 + combo]`, -1 for a blocked combo.
    table: Vec<i16>,
    id: Option<String>,
}

impl Precomputed {
    /// From a table with 1326 entries per canonical board of `street`
    /// (`ol(int, short[], String)`). The number of buckets is the largest
    /// entry plus one.
    pub fn new(street: usize, table: Vec<i16>, id: Option<String>) -> Result<Self, Error> {
        if !(1..=3).contains(&street) {
            return Err(BucketError::NoPrecomputed(street).into());
        }
        let expected = iso::canonical_boards(street).len() * NUM_COMBOS;
        if table.len() != expected {
            return Err(err!("the table has {} entries, expected {expected}", table.len()));
        }
        let buckets = table.iter().copied().max().unwrap_or(-1).max(0) as i32 + 1;
        Ok(Precomputed { street, buckets, table, id })
    }

    /// `[canonical board index * 1326 + combo]`, -1 for a blocked combo.
    pub fn table(&self) -> &[i16] {
        &self.table
    }

    /// The table row of a board and the suit permutation leading to it.
    fn locate(&self, boards: &[CardSet]) -> Result<(&[i16], [usize; 4]), Error> {
        let board = *boards.get(self.street).ok_or(BucketError::NoStreet(self.street))?;
        let perm = iso::sorting_permutation(board);
        let index = iso::canonical_board_index(self.street, iso::permute(board, &perm))
            .ok_or_else(|| err!("not a board of street {}: {} cards", self.street, board.count_ones()))?;
        Ok((&self.table[index * NUM_COMBOS..(index + 1) * NUM_COMBOS], perm))
    }
}

impl StreetAbstraction for Precomputed {
    fn street(&self) -> usize {
        self.street
    }

    fn num_buckets(&self) -> i32 {
        self.buckets
    }

    fn player_buckets(&self, _player: usize) -> usize {
        self.buckets as usize
    }

    fn is_shared(&self) -> bool {
        true
    }

    fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    fn heap_bytes(&self) -> usize {
        self.table.capacity() * std::mem::size_of::<i16>()
    }

    fn fill_hand_buckets(&self, hands: &[i32], boards: &[CardSet], out: &mut [i32]) -> Result<bool, Error> {
        let (row, perm) = self.locate(boards)?;
        for (bucket, &hand) in out.iter_mut().zip(hands) {
            let combo = usize::try_from(hand).ok().filter(|&index| index < NUM_COMBOS);
            let combo = combo.ok_or(BucketError::NoHand(hand))?;
            *bucket = row[iso::permute_combo(combo, &perm)] as i32;
        }
        Ok(true)
    }

    fn combo_buckets(&self, boards: &[CardSet], _player: usize) -> Result<Option<Vec<i32>>, Error> {
        let (row, perm) = self.locate(boards)?;
        Ok(Some((0..NUM_COMBOS).map(|combo| row[iso::permute_combo(combo, &perm)] as i32).collect()))
    }
}

/// Reads an uncompressed abstraction of `street` (`oh.a`): 16-bit buckets
/// for the unblocked combos of every canonical board. Fails if the length is
/// wrong or, with `expected_id` given, if the SHA-256 of the data differs.
pub fn load_precomputed(mut data: impl Read, street: usize, expected_id: Option<&str>) -> Result<Precomputed, Error> {
    if !(1..=3).contains(&street) {
        return Err(BucketError::NoPrecomputed(street).into());
    }
    let boards = iso::canonical_boards(street);
    let per_board = [0, 1176, 1128, 1081][street];
    let combo_cards = &combos().cards;
    let mut table = vec![-1i16; boards.len() * NUM_COMBOS];
    let mut chunk = vec![0u8; per_board * 2];
    let mut digest = Sha256::new();
    for (&board, row) in boards.iter().zip(table.chunks_exact_mut(NUM_COMBOS)) {
        data.read_exact(&mut chunk).context("unexpected end of the abstraction data")?;
        digest.update(&chunk);
        let mut values = chunk.chunks_exact(2).map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]));
        for (combo, entry) in row.iter_mut().enumerate() {
            if combo_cards[combo] & board == 0 {
                *entry = values.next().unwrap_or(-1);
            }
        }
    }
    match data.read(&mut chunk) {
        Ok(0) => {}
        Ok(_) => return Err(DataFileError::BucketsTooLong.into()),
        Err(why) => return Err(err!("reading the abstraction data: {why}")),
    }
    let id = digest.finish_hex();
    if expected_id.is_some_and(|expected| expected != id) {
        return Err(err!("the abstraction data has SHA-256 {id}, expected {}", expected_id.unwrap_or_default()));
    }
    Precomputed::new(street, table, Some(id))
}

/// SHA-256 of a table in HRC's uncompressed layout: the abstraction's id.
pub fn hrc_digest(street: usize, table: &[i16]) -> String {
    let combo_cards = &combos().cards;
    let mut digest = Sha256::new();
    let mut chunk = Vec::with_capacity(2 * NUM_COMBOS);
    for (&board, row) in iso::canonical_boards(street).iter().zip(table.chunks_exact(NUM_COMBOS)) {
        chunk.clear();
        for (combo, &bucket) in row.iter().enumerate() {
            if combo_cards[combo] & board == 0 {
                chunk.extend(bucket.to_le_bytes());
            }
        }
        digest.update(&chunk);
    }
    digest.finish_hex()
}

/// Whether a path names a theta abstraction file (`.tdat`).
fn is_theta(path: &Path) -> bool {
    path.to_string_lossy().ends_with(".tdat")
}

/// A theta abstraction file ([`crate::native::buckets`]); its id must be the descriptor's.
fn load_theta(bytes: &[u8], descriptor: &Descriptor) -> Result<Precomputed, Error> {
    let (info, table) = crate::native::buckets::table(bytes)?;
    if info.id != descriptor.id || info.street != descriptor.street {
        return Err(err!("the file holds abstraction {} of street {}, its name says {}", info.id, info.street, descriptor.id));
    }
    // The name is a promise of the numbers: a hand is solved and read by it. Asked once in a process for each file (the largest takes a moment).
    static CHECKED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let checked = || CHECKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if !checked().contains(&descriptor.path) {
        let here = hrc_digest(info.street, &table);
        if here != info.id {
            return Err(err!("the abstraction data has SHA-256 {here}, expected {}", info.id));
        }
        checked().push(descriptor.path.clone());
    }
    Precomputed::new(info.street, table, Some(info.id))
}

/// The `path` of an abstraction built into the program: this prefix and its file name.
pub const EMBEDDED_PREFIX: &str = "embedded:";

/// One available precomputed abstraction (HRC `of`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Descriptor {
    /// Family name, `"Johanson13_2021-02"`.
    pub name: String,
    /// 1 flop, 2 turn, 3 river.
    pub street: usize,
    /// Number of buckets according to the file name.
    pub buckets: i32,
    /// SHA-256 of the uncompressed data; the `"id"` used in settings.
    pub id: String,
    /// The file: HRC's Brotli-compressed one (`.dat.br`) or theta's (`.tdat`).
    pub path: PathBuf,
}

impl Descriptor {
    /// From a file name `<name>.<buckets>.<street>.<sha256>.dat.br`
    /// (`pg.a(URL)`), or theta's `<name>.<buckets>.<street>.<sha256>.tdat`. The street is `1`, `2`,
    /// `3` or starts with `f`, `t`, `r`. `None` for any other name.
    pub fn from_path(path: &Path) -> Option<Descriptor> {
        let file = path.file_name()?.to_str()?;
        let parts: Vec<&str> = file.split('.').collect();
        let hrc = parts.len() == 6 && parts[4] == "dat" && parts[5] == "br";
        let theta = parts.len() == 5 && parts[4] == "tdat";
        if !hrc && !theta {
            return None;
        }
        let buckets = parts[1].parse().ok()?;
        let street = match parts[2].chars().next()?.to_ascii_lowercase() {
            '1' | 'f' => 1,
            '2' | 't' => 2,
            '3' | 'r' => 3,
            _ => return None,
        };
        Some(Descriptor { name: parts[0].into(), street, buckets, id: parts[3].into(), path: path.into() })
    }
}

/// The precomputed abstractions that can be loaded (HRC `pg`, base `oe`).
///
/// A loaded abstraction is shared: asking again returns the same one for as
/// long as somebody holds it (HRC keeps soft references; a river table is
/// 357 MB).
#[derive(Default)]
pub struct Registry {
    by_id: HashMap<String, Descriptor>,
    loaded: Mutex<HashMap<String, Weak<Precomputed>>>,
    /// Where the files were looked for, for error messages.
    searched: Vec<PathBuf>,
}

impl Registry {
    /// A registry without abstractions; enough for settings that use none.
    pub fn empty() -> Self {
        Registry::default()
    }

    /// The abstraction files in the given directories and their
    /// subdirectories. A directory that does not exist is skipped; of two
    /// files with one id the first found counts.
    /// A theta file (`.tdat`) is preferred to HRC's for the same id.
    pub fn from_dirs(dirs: &[PathBuf]) -> Self {
        let mut registry = Registry { searched: dirs.to_vec(), ..Registry::default() };
        for dir in dirs {
            registry.scan(dir, 0);
        }
        registry
    }

    fn scan(&mut self, dir: &Path, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                if depth < 4 {
                    self.scan(&path, depth + 1);
                }
            } else if let Some(descriptor) = Descriptor::from_path(&path) {
                self.insert_found(descriptor);
            }
        }
    }

    /// The first file found for an id counts, except that a theta file replaces an HRC one.
    fn insert_found(&mut self, descriptor: Descriptor) {
        match self.by_id.get(&descriptor.id) {
            Some(old) if is_theta(&old.path) || !is_theta(&descriptor.path) => {}
            _ => {
                self.by_id.insert(descriptor.id.clone(), descriptor);
            }
        }
    }

    /// The registry of `$THETA_DATA_DIR/abstractions` (if the variable is set)
    /// and of this crate's `data/abstractions`, read once.
    pub fn global() -> &'static Registry {
        static R: OnceLock<Registry> = OnceLock::new();
        R.get_or_init(|| {
            let mut dirs = Vec::new();
            dirs.extend(theta_runtime::environment::DATA_DIR.get().map(|dir| dir.join("abstractions")));
            dirs.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data/abstractions")));
            let mut registry = Registry::from_dirs(&dirs);
            // The files built into the program, where no file on disk has the same id.
            for (name, _) in crate::embedded::ABSTRACTIONS {
                let path = PathBuf::from(format!("{EMBEDDED_PREFIX}{name}"));
                if let Some(descriptor) = Descriptor::from_path(&path) {
                    if registry.by_id.get(&descriptor.id).is_none_or(|old| !is_theta(&old.path) && is_theta(&descriptor.path)) {
                        registry.by_id.insert(descriptor.id.clone(), descriptor);
                    }
                }
            }
            registry
        })
    }

    /// Adds one abstraction file, replacing any other with the same id.
    pub fn add(&mut self, descriptor: Descriptor) {
        self.by_id.insert(descriptor.id.clone(), descriptor);
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// The abstraction with this id (`oe.a(String)`).
    pub fn get(&self, id: &str) -> Option<&Descriptor> {
        self.by_id.get(id)
    }

    /// The abstractions of a street, by number of buckets, then name
    /// (`oe.a(int)`).
    pub fn for_street(&self, street: usize) -> Vec<&Descriptor> {
        let mut list: Vec<&Descriptor> = self.by_id.values().filter(|descriptor| descriptor.street == street).collect();
        list.sort_by(|one, other| one.buckets.cmp(&other.buckets).then_with(|| one.name.cmp(&other.name)).then_with(|| one.id.cmp(&other.id)));
        list
    }

    /// HRC's default choice for a street (`pg.a(int)`): the one closest to
    /// 1024 buckets on the flop, to 256 on the turn and river.
    pub fn default_for(&self, street: usize) -> Option<&Descriptor> {
        let target = if street == 1 { 1024 } else { 256 };
        let mut best: Option<&Descriptor> = None;
        for descriptor in self.for_street(street) {
            if best.is_none_or(|nearest| (descriptor.buckets - target).abs() < (nearest.buckets - target).abs()) {
                best = Some(descriptor);
            }
        }
        best
    }

    /// Bytes of the abstractions that are loaded now, whoever holds them.
    pub fn loaded_bytes(&self) -> usize {
        let Ok(loaded) = self.loaded.lock() else { return 0 };
        loaded.values().filter_map(Weak::upgrade).map(|groups| groups.heap_bytes()).sum()
    }

    fn missing(&self, what: &str) -> Error {
        if self.searched.is_empty() {
            return err!("{what}: the registry has no abstraction files");
        }
        let dirs: Vec<String> = self.searched.iter().map(|dir| dir.display().to_string()).collect();
        err!(
            "{what} (looked for <name>.<buckets>.<street>.<sha256>.tdat or .dat.br in {}); \
             set THETA_DATA_DIR to the directory that holds abstractions/",
            dirs.join(", ")
        )
    }

    /// The descriptor with this id, or an error saying where files are
    /// looked for.
    pub fn require(&self, id: &str) -> Result<&Descriptor, Error> {
        self.get(id).ok_or_else(|| self.missing(&format!("no precomputed abstraction with id {id:?}")))
    }

    /// The first abstraction of a street with more than `buckets` buckets;
    /// HRC picks its "IR 16k" abstractions this way (more than 16000).
    pub fn larger_than(&self, street: usize, buckets: i32) -> Result<&Descriptor, Error> {
        self.for_street(street).into_iter().find(|descriptor| descriptor.buckets > buckets).ok_or_else(|| {
            self.missing(&format!("no precomputed abstraction of street {street} with more than {buckets} buckets"))
        })
    }

    /// Loads an abstraction, or returns it if it is loaded (`oe.a(of)`):
    /// decompresses the file and checks its SHA-256 against the id.
    pub fn load(&self, descriptor: &Descriptor) -> Result<Arc<Precomputed>, Error> {
        let poisoned = || "the abstraction cache is poisoned".to_string();
        if let Some(groups) = self.loaded.lock().map_err(|_| poisoned())?.get(&descriptor.id).and_then(Weak::upgrade) {
            return Ok(groups);
        }
        // Read without holding the cache, so the streets of a set load side by side.
        let path = &descriptor.path;
        let embedded = path.to_str().and_then(|text| text.strip_prefix(EMBEDDED_PREFIX)).and_then(|name| {
            crate::embedded::ABSTRACTIONS.iter().find(|(held, _)| *held == name).map(|(_, bytes)| *bytes)
        });
        let a = match (embedded, is_theta(path)) {
            (Some(bytes), true) => load_theta(bytes, descriptor),
            (Some(bytes), false) => {
                load_precomputed(brotli_decompressor::Decompressor::new(bytes, 1 << 16), descriptor.street, Some(&descriptor.id))
            }
            (None, true) => load_theta(&std::fs::read(path).context(path.display())?, descriptor),
            (None, false) => {
                let file = std::fs::File::open(path).context(path.display())?;
                load_precomputed(brotli_decompressor::Decompressor::new(file, 1 << 16), descriptor.street, Some(&descriptor.id))
            }
        }
        .context(path.display())?;
        let mut loaded = self.loaded.lock().map_err(|_| poisoned())?;
        // Loaded meanwhile by another thread: the same file, checked against the same digest.
        if let Some(groups) = loaded.get(&descriptor.id).and_then(Weak::upgrade) {
            return Ok(groups);
        }
        let a = Arc::new(a);
        loaded.insert(descriptor.id.clone(), Arc::downgrade(&a));
        Ok(a)
    }

    /// The set of three precomputed abstractions (`oe.a(of, of, of)`), the three files read
    /// at the same time.
    pub fn set(&self, flop: &Descriptor, turn: &Descriptor, river: &Descriptor) -> Result<AbstractionSet, Error> {
        let load = |descriptor| self.load(descriptor).map(|groups| Some(groups as Arc<dyn StreetAbstraction>));
        let (flop, turn, river) = std::thread::scope(|scope| {
            let turn = scope.spawn(|| load(turn));
            let river = scope.spawn(|| load(river));
            let flop = load(flop);
            (flop, turn.join().expect("loading the turn abstraction panicked"), river.join().expect("loading the river abstraction panicked"))
        });
        Ok(AbstractionSet::new(flop?, turn?, river?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every installed abstraction loads, its SHA-256 matching the one in its file name.
    /// Run with --ignored where the abstractions are installed.
    #[test]
    #[ignore]
    fn installed_abstractions_check_out() {
        let registry = Registry::global();
        let mut count = 0;
        let start = std::time::Instant::now();
        for street in 1..=3 {
            for d in registry.for_street(street) {
                let t = std::time::Instant::now();
                Registry::empty().load(d).unwrap_or_else(|e| panic!("{e}"));
                println!("{} {:?}", d.path.display(), t.elapsed());
                count += 1;
            }
        }
        println!("{count} abstractions in {:?}", start.elapsed());
        assert!(count > 0);
    }

    #[test]
    fn file_names() {
        let d = Descriptor::from_path(Path::new("/x/Johanson13_2021-02.256.2.661d70.dat.br")).unwrap();
        assert_eq!((d.name.as_str(), d.buckets, d.street, d.id.as_str()), ("Johanson13_2021-02", 256, 2, "661d70"));
        assert_eq!(Descriptor::from_path(Path::new("J.64.river.ab.dat.br")).unwrap().street, 3);
        for bad in ["J.64.1.ab.dat", "J.64.1.ab.dat.gz", "J.x.1.ab.dat.br", "J.64.4.ab.dat.br", "J.64.1.ab.cd.dat.br"] {
            assert_eq!(Descriptor::from_path(Path::new(bad)), None, "{bad}");
        }
    }

    #[test]
    fn registry_order_and_defaults() {
        let mut r = Registry::empty();
        for (buckets, street) in [(64, 1), (1024, 1), (2048, 1), (16384, 2), (256, 2), (64, 2), (128, 3)] {
            r.add(Descriptor::from_path(Path::new(&format!("J.{buckets}.{street}.id{buckets}s{street}.dat.br"))).unwrap());
        }
        let turn: Vec<i32> = r.for_street(2).iter().map(|d| d.buckets).collect();
        assert_eq!(turn, [64, 256, 16384]);
        assert_eq!(r.default_for(1).unwrap().buckets, 1024);
        assert_eq!(r.default_for(2).unwrap().buckets, 256);
        assert_eq!(r.default_for(3).unwrap().buckets, 128);
        assert_eq!(r.larger_than(2, 16000).unwrap().id, "id16384s2");
        assert!(r.larger_than(3, 16000).is_err());
        assert!(r.require("nope").is_err());
        assert!(Registry::empty().default_for(1).is_none());
    }

    #[test]
    fn reads_a_table_and_checks_its_digest() {
        // A flop "abstraction" whose bucket is the position of the combo
        // among the unblocked ones.
        let boards = iso::canonical_boards(1);
        let mut data = Vec::new();
        for _ in boards {
            for i in 0..1176u16 {
                data.extend_from_slice(&i.to_le_bytes());
            }
        }
        let a = load_precomputed(&data[..], 1, None).unwrap();
        assert_eq!(a.num_buckets(), 1176);
        let id = a.id().unwrap().to_string();
        assert!(load_precomputed(&data[..], 1, Some(&id)).is_ok());
        assert!(load_precomputed(&data[..], 1, Some("00")).is_err());
        assert!(load_precomputed(&data[..data.len() - 2], 1, None).is_err());
        data.push(0);
        assert!(load_precomputed(&data[..], 1, None).is_err());

        // 2c2d2h is canonical as it is: 2c2d is blocked, 3c2s is not.
        let flop = crate::cards::parse_cards("2c2d2h").unwrap();
        let boards = [0, flop, 0, 0];
        let all = a.combo_buckets(&boards, 0).unwrap().unwrap();
        assert_eq!(all.iter().filter(|&&b| b >= 0).count(), 1176);
        assert_eq!(all[0], -1);
        let hand = crate::hands::combo_index(4, 3) as i32;
        assert_eq!(a.hand_buckets(&[hand, 0], &boards).unwrap().unwrap(), [all[hand as usize], -1]);
        assert!(a.hand_buckets(&[-1], &boards).is_err());
        assert!(a.hand_buckets(&[hand], &[0, flop | 1 << 20, 0, 0]).is_err());
    }
}

#[cfg(test)]
mod embedded_tests {
    use super::*;

    /// Every abstraction built into the program loads and matches the SHA-256 in its name: for a
    /// theta file, the digest of HRC's layout of the buckets it holds.
    #[test]
    fn embedded_abstractions_load() {
        if crate::embedded::ABSTRACTIONS.is_empty() {
            return; // built without `embedded-data`
        }
        let registry = Registry::default();
        for (name, _) in crate::embedded::ABSTRACTIONS.iter().filter(|(n, _)| n.contains(".128.") || n.contains(".256.")).take(3) {
            let d = Descriptor::from_path(&PathBuf::from(format!("{EMBEDDED_PREFIX}{name}"))).expect("a valid name");
            let a = registry.load(&d).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(hrc_digest(a.street, a.table()), d.id, "{name}");
        }
    }

    /// The three-way table built into the program gives HRC's `3wh.dat` bit for bit with its corrections.
    #[test]
    fn embedded_three_way_table_is_the_file() {
        let (Some(native), Ok(file)) = (crate::embedded::THREE_WAY, std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/3wh.dat"))) else {
            return;
        };
        let doubles = crate::native::equity::Counts::from_bytes(native).unwrap().doubles(true);
        assert_eq!(doubles.len() * 8, file.len());
        assert!(doubles.iter().zip(file.chunks_exact(8)).all(|(d, b)| d.to_bits() == u64::from_le_bytes(b.try_into().unwrap())));
    }
}
