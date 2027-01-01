//! Files a spot goes through inside one session: set aside for want of memory (the resource manager, [`spots`]) and a ladder's private copy.
//!
//! Each has a name of its own, never one made of the spot's: until 2026-12-25 it was the handle with every character but ASCII letters,
//! digits, - and _ as _, so "BTN vs BB" and "BTN_vs_BB" shared a file and the first came back as the second. What the file says of its spot is
//! kept in memory too and compared on reading ([`Aside::check`]).

use super::*;
use std::path::PathBuf;

/// The file of a spot of this session. It goes with this value.
pub(super) struct Aside {
    pub(super) file: PathBuf,
    /// All the file says beside the numbers: settings, iterations, results, nodelocks.
    says: Value,
    /// Bytes the tree held in memory.
    pub(super) bytes: u64,
}

impl Aside {
    /// Writes `spot` (`.theta`, f32: exact). Also what of the spot is not in the file (`saving::left_out`; None: nothing).
    pub(super) fn write(spot: &mut Spot) -> Result<(Self, Option<Vec<String>>), String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let dir = theta_runtime::cache::cache_dir().unwrap_or_else(std::env::temp_dir).join("spill").join(std::process::id().to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut aside = Aside { file: dir.join(format!("{}.theta", NEXT.fetch_add(1, Ordering::Relaxed))), says: Value::Null, bytes: spot.resident_bytes() };
        // Every file says its ante. This one is nobody's but this session's: a spot that does not say it gets none in here, and has its own word back on
        // reading ([`Spot::read_aside`]).
        let own = (spot.kept.inputs.clone(), spot.kept.typed.clone());
        if spot.kept.inputs.as_ref().is_some_and(|i| i.ante.is_none()) {
            saving::say_ante(spot, Some(0.0), None)?;
        }
        let written = save_spot(spot, &aside.file.to_string_lossy(), false);
        (spot.kept.inputs, spot.kept.typed) = own;
        let left_out = written?.warnings;
        aside.says = aside.read()?.meta;
        Ok((aside, left_out))
    }

    fn read(&self) -> Result<theta_postflop::save::Index, String> {
        let mut file = std::fs::File::open(&self.file).map_err(|e| format!("{}: {e}", self.file.display()))?;
        theta_postflop::save::Index::read(&mut file).map_err(String::from)
    }

    /// An error where the file is no longer the one written.
    fn check(&self) -> Result<(), String> {
        if self.read()?.meta == self.says {
            return Ok(());
        }
        Err(format!("{}, where this spot was set aside, holds another spot now: solve this one again", self.file.display()))
    }

    /// The storage the file's numbers were in (None: strategies alone, as well in any).
    fn storage(&self) -> Result<Option<KeptIn>, String> {
        let mut file = std::fs::File::open(&self.file).map_err(|e| format!("{}: {e}", self.file.display()))?;
        Ok(theta_postflop::save::Index::read(&mut file)?.built()?.storage)
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

impl Spot {
    /// Bytes the spot's tree holds in memory (0 when spilled).
    pub(super) fn resident_bytes(&self) -> u64 {
        if self.spilled.is_some() {
            return 0;
        }
        self.engine.with_game(|g| g.held_bytes() as u64).unwrap_or(0)
    }

    /// Whether the spot can go through a `.theta` file and come back the same.
    pub(super) fn spillable(&self) -> bool {
        self.spilled.is_none() && self.fast && self.kept.typed.is_some() && !self.device.gpu && !self.upi_touched
    }

    /// Writes the spot to a file and frees its tree.
    pub(super) fn spill(&mut self) -> Result<(), String> {
        if !self.spillable() {
            return Err("this spot stays in memory".into());
        }
        self.spilled = Some(Aside::write(self)?.0);
        self.engine = Engine::new();
        Ok(())
    }

    /// The spot in `aside`, its own file: the tree is built from its settings and the file's numbers put in.
    pub(super) fn read_aside(&self, aside: &Aside) -> Result<Spot, String> {
        aside.check()?;
        let mut spot = opening::read_back(self, &aside.file.to_string_lossy())?;
        if self.kept.inputs.as_ref().is_some_and(|i| i.ante.is_none()) {
            spot.kept.inputs = self.kept.inputs.clone();
            if let Some(a) = &mut spot.kept.typed {
                (a.ante, a.ante_type) = (None, None);
            }
        }
        Ok(spot)
    }

    /// Reads a spilled spot back.
    pub(super) fn reload(&mut self) -> Result<(), String> {
        let Some(aside) = self.spilled.take() else { return Ok(()) };
        let read = self.read_aside(&aside).and_then(|s| Ok((s, aside.storage()?)));
        let (mut loaded, set_aside) = match read {
            Ok(r) => r,
            Err(e) => {
                self.spilled = Some(aside);
                return Err(e);
            }
        };
        self.engine = std::mem::replace(&mut loaded.engine, Engine::new());
        let now = self.engine.with_game(|g| g.storage())?;
        if set_aside.is_some_and(|s| s != now) && self.exact.is_none() {
            let note = format!("set aside for want of memory in {} and read back in {}: the exact numbers are in {} until this spot is closed", set_aside.map_or("its storage", KeptIn::name), now.name(), aside.file.display());
            self.exact = Some((aside, note));
        }
        Ok(())
    }
}

/// Spills the spots over the budget (not `keep`, none in use).
pub(super) fn make_room(keep: Option<&str>) {
    for (handle, spot) in spots().over_budget(keep) {
        let Ok(mut s) = spot.try_lock() else { continue };
        if s.spill().is_ok() {
            spots().set_bytes(handle.as_str(), 0);
        }
    }
}
