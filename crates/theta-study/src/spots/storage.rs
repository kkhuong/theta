//! `postflop_solve`'s `storage`: how theta's kernel keeps a solve's numbers, and "auto" (the default), which picks
//! the first storage whose estimate fits the memory limit: f32, else 16-bit, else compact (the owner 2026-12-18). Every
//! tree that fits in f32 is solved in f32 exactly as before; a tree that did not fit, and was refused, is now solved
//! in a smaller storage.
//!
//! - `f32`: regrets and strategy sums as f32, 8 bytes per entry (with `low_memory`: regrets only, 4).
//! - `16bit`: postflop-solver's i16 regrets and u16 strategy sums with a scale per decision (theta-postflop
//!   `tree::build_16bit`): 4 bytes per entry, DCFR's average strategy kept. Not with `low_memory` (no sums to drop).
//! - `compact`: no sums, the last iterate (DCFR+), the river's regrets in 8 bits (theta-postflop `tree::build_compact`):
//!   about 1 byte per entry.
//! - `compact_avg`: `compact` without its memory levers plus strategy sums, so DCFR+'s average is the answer: about 3
//!   bytes per entry. CPU only. Automatic only for a report against a player model ([`After::Nodelocks`]), which is
//!   fitted to the solved strategy: the average where it fits, the last strategy only where nothing else does.

use theta_runtime::error::Error;
use theta_postflop::estimate::{self, memory, Estimate, decision_lock_bytes, trusted_read_bytes};
use theta_postflop::method::KeptIn;
use theta_postflop::support::{self, refusal, Method, Rows, Solver};
use theta_postflop::tree::{CompactLevers, TreeCount};
use theta_runtime::choice::{self, Choice};

/// What the caller does with the solves of this thread afterwards, which the automatic storage must allow
/// ([`with_storage_for`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// Nothing that depends on the storage.
    Any,
    /// Nodelocks a player model on this player, 0 OOP or 1 IP (`Game::lock_decisions` refuses 16-bit): f32, else
    /// compact_avg, else compact, each with room for the locks ([`with_locks`]).
    Nodelocks(usize),
    /// Nodelocks and a partly trusted read of this player (`Game::set_trust` walks f32 rows with sums): f32, with room for
    /// the locks and the free villain's own rows.
    TrustedRead(usize),
}

impl After {
    /// The player the nodelocks go on.
    pub fn player(self) -> Option<usize> {
        match self {
            After::Any => None,
            After::Nodelocks(p) | After::TrustedRead(p) => Some(p),
        }
    }

    /// Bytes this adds to a solve of the tree `count`: the model's nodelocks, and for a partly trusted read the free
    /// villain's own rows.
    pub fn bytes(self, count: &TreeCount, hands: [usize; 2]) -> u64 {
        match self {
            After::Any => 0,
            After::Nodelocks(p) => decision_lock_bytes(count, hands, p).game,
            After::TrustedRead(p) => decision_lock_bytes(count, hands, p).game + trusted_read_bytes(count, hands, p),
        }
    }
}

thread_local! {
    static AFTER: std::cell::Cell<After> = const { std::cell::Cell::new(After::Any) };
}

/// Runs `f` with its solves' automatic storage one that allows `after` (a report's `villain_model`: else the refusal comes
/// after the solve). A storage asked for by name is kept.
pub fn with_storage_for<R>(after: After, f: impl FnOnce() -> R) -> R {
    struct Restore(After);
    impl Drop for Restore {
        fn drop(&mut self) {
            AFTER.with(|a| a.set(self.0));
        }
    }
    let _restore = Restore(AFTER.with(|a| a.replace(after)));
    f()
}

/// What this thread's solves must allow afterwards.
pub(super) fn after() -> After {
    AFTER.with(|a| a.get())
}

/// A storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    F32,
    Sixteen,
    CompactAvg,
    Compact,
}

/// The memory limit where the call gives none: `THETA_MEMORY_MB`, else the memory available.
pub(super) fn default_limit_mb(available_mb: Option<f64>) -> f64 {
    theta_preflop::resources::default_memory_limit().map_or(available_mb.unwrap_or(f64::INFINITY), |b| b as f64 / 1e6)
}

impl Storage {
    pub fn name(self) -> &'static str {
        match self {
            Storage::F32 => "f32",
            Storage::Sixteen => "16bit",
            Storage::CompactAvg => "compact_avg",
            Storage::Compact => "compact",
        }
    }

    /// What a game in it is said to keep its numbers in, with sums or (`low_memory`) without in f32.
    pub fn kept_in(self, low_memory: bool) -> KeptIn {
        match self {
            Storage::F32 if low_memory => KeptIn::LowMemory,
            Storage::F32 => KeptIn::F32,
            Storage::Sixteen => KeptIn::Sixteen,
            Storage::CompactAvg => KeptIn::CompactAvg,
            Storage::Compact => KeptIn::Compact,
        }
    }
}

impl Choice for Storage {
    const ALL: &'static [Storage] = &[Storage::F32, Storage::Sixteen, Storage::CompactAvg, Storage::Compact];

    fn name(self) -> &'static str {
        Storage::name(self)
    }

    fn unknown(word: &str) -> Error {
        theta_runtime::fault::said::storage(word, "auto, f32, 16bit or compact").error(format!("storage {word:?}: auto, f32, 16bit, compact_avg or compact"))
    }
}

impl serde::Serialize for Storage {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        choice::write(self, s)
    }
}

impl<'de> serde::Deserialize<'de> for Storage {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Storage, D::Error> {
        choice::take(d)
    }
}

/// The estimate of each storage (bytes; f32 is regrets only with `low_memory`) and which ones the call can use.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// In `Storage`'s order.
    pub bytes: [u64; 4],
    /// 16-bit and compact need theta's kernel; 16-bit is not offered with `low_memory`, compact not with a CFR
    /// variant that lets regrets go below 0 (`cfr_variant` dcfr, dcfr-g3, dcfr-g4, dcfr-pf, linear given).
    pub sixteen_ok: bool,
    /// compact_avg is automatic only where the solve is nodelocked to a model afterwards.
    pub compact_avg_ok: bool,
    pub compact_ok: bool,
}

/// The storage of a solve and why: the one asked, or with "auto" the first of f32, 16-bit, compact_avg and compact that is offered and fits
/// `limit_mb`. When none fits it is f32, whose size the caller's refusal names ("needs about N MB", as before auto:
/// the app reads it), with the others' in the reason. Returns the storage, its estimated bytes and the reason.
pub fn choose(asked: Option<Storage>, o: Options, limit_mb: f64) -> (Storage, u64, String) {
    let mb = |s: Storage| o.bytes[s as usize] as f64 / 1e6;
    let fits = |s: Storage| mb(s) <= limit_mb;
    let limit = if limit_mb.is_finite() { format!("the {limit_mb:.0} MB memory limit") } else { "no memory limit".into() };
    if let Some(s) = asked {
        return (s, o.bytes[s as usize], format!("asked; {:.0} MB of {limit}", mb(s)));
    }
    let mut tried = Vec::new();
    for s in [Storage::F32, Storage::Sixteen, Storage::CompactAvg, Storage::Compact] {
        let ok = match s {
            Storage::F32 => true,
            Storage::Sixteen => o.sixteen_ok,
            Storage::CompactAvg => o.compact_avg_ok,
            Storage::Compact => o.compact_ok,
        };
        if !ok {
            continue;
        }
        if fits(s) {
            let why = if tried.is_empty() {
                format!("auto: {:.0} MB fits {limit}", mb(s))
            } else {
                format!("auto: {} over {limit}; {} {:.0} MB fits", tried.join(", "), s.name(), mb(s))
            };
            return (s, o.bytes[s as usize], why);
        }
        tried.push(format!("{} needs {:.0} MB", s.name(), mb(s)));
    }
    (Storage::F32, o.bytes[0], format!("auto: nothing fits {limit} ({})", tried.join(", ")))
}

/// The compact storage's memory levers (theta-postflop `tree::CompactLevers`, results/compact_river_2026-12-19): river
/// rows without the hands the turn and river cards block (`trim`) and one river subtree shape per river deal
/// (`share`). They save 7-18 % of a flop's memory but cost time per iteration, so they are for fitting, not a default
/// (the owner 2026-12-19: theta is never slower than it was): off when the compact tree fits the limit without them, else
/// the first of `LEVER_ORDER` (cheapest in time first) that fits, else both (the smallest; the caller refuses it).
/// `forced` (THETA_COMPACT_LEVERS) is kept. `bytes`: the estimate under each set, in `CompactLevers::ALL`'s order.
/// Returns the levers, their estimated bytes and the reason.
pub fn choose_levers(forced: Option<CompactLevers>, bytes: [u64; 4], limit_mb: f64) -> (CompactLevers, u64, String) {
    let at = |l: CompactLevers| bytes[CompactLevers::ALL.iter().position(|&x| x == l).expect("every set is listed")];
    let mb = |l: CompactLevers| at(l) as f64 / 1e6;
    if let Some(l) = forced {
        return (l, at(l), format!("{} (THETA_COMPACT_LEVERS); {:.0} MB", l.name(), mb(l)));
    }
    let limit = if limit_mb.is_finite() { format!("the {limit_mb:.0} MB memory limit") } else { "no memory limit".into() };
    let off = CompactLevers::OFF;
    if mb(off) <= limit_mb {
        return (off, at(off), format!("off: {:.0} MB fits {limit} without them", mb(off)));
    }
    for l in LEVER_ORDER {
        if mb(l) <= limit_mb {
            return (l, at(l), format!("{}: {:.0} MB without them is over {limit}; {:.0} MB with them fits", l.name(), mb(off), mb(l)));
        }
    }
    let on = CompactLevers::ON;
    (on, at(on), format!("on: over {limit} even with them ({:.0} MB without, {:.0} MB with both)", mb(off), mb(on)))
}

/// What a solve asks of its storage.
#[derive(Clone, Copy, Debug)]
pub struct Ask {
    /// The storage by name; None: automatic.
    pub asked: Option<Storage>,
    /// theta's kernel (Pio's algorithms take f32 only).
    pub fast: bool,
    pub low_memory: bool,
    /// Solved on the GPU or refused.
    pub gpu_required: bool,
    /// A save being opened whose storage is `asked`: kept where it fits, else another that can hold its numbers. Some(averages).
    pub opened: Option<bool>,
    /// None: automatic.
    pub variant: Option<theta_postflop::kernel::CfrVariant>,
    /// Held beside the tree in every storage (`bunching::Cost`), and the least any storage takes (the most before the tree is built).
    pub beside: u64,
    pub least: u64,
}

/// The storage of a solve, with its estimate and why.
#[derive(Clone, Debug)]
pub struct Plan {
    pub storage: Storage,
    pub bytes: u64,
    pub reason: String,
    pub levers: CompactLevers,
    pub levers_reason: String,
    /// Of `bytes`, what a player model's nodelocks take afterwards ([`After::bytes`]).
    pub lock_bytes: u64,
}

/// The storage of the solve estimated in `est` (the suit-isomorphic tree or the full one) under `limit_mb`: the one asked for
/// or the first that fits ([`choose`]). What a player model nodelocked onto the solve adds afterwards ([`with_storage_for`])
/// counts in every storage, before anything is solved.
pub fn plan(est: &Estimate, isomorphic: bool, board_len: usize, ask: Ask, limit_mb: f64) -> Result<Plan, String> {
    use theta_postflop::kernel::CfrVariant;
    // The compact storages do not merge dead-card rivers.
    let (count, unmerged) = if isomorphic { (&est.count_isomorphic, &est.count_isomorphic_unmerged) } else { (&est.count, &est.count) };
    let (f32_bytes, low_memory_bytes, sixteen_bytes, mut levers_bytes) = if isomorphic {
        (est.bytes_isomorphic, est.bytes_isomorphic_low_memory, est.bytes_isomorphic_compressed, est.bytes_isomorphic_compact_levers)
    } else {
        (est.bytes_uncompressed, est.bytes_low_memory, est.bytes_compressed, est.bytes_compact_levers)
    };
    let after = after();
    let lock_bytes = after.bytes(count, est.hands);
    if after != After::Any {
        levers_bytes = with_locks(levers_bytes, lock_bytes);
    }
    // The compact storage's memory levers: off (the fastest) when the compact tree fits without them.
    let (levers, compact_bytes, levers_reason) = choose_levers(forced_levers(), levers_bytes.map(|b| (b + ask.beside).max(ask.least)), limit_mb);
    let compact_avg_bytes = memory(unmerged, est.hands, board_len, est.threads, estimate::Storage::CompactSums).total() + lock_bytes;
    // What the CPU can do in each storage with what comes afterwards. (DCFR+ where the call names no variant: the compact storages' own.)
    let method = Method::Two(ask.variant.unwrap_or(CfrVariant::DcfrPlus));
    let trust = matches!(after, After::TrustedRead(_));
    let can = |rows, sums| ask.fast && refusal(&support::Ask { rows, sums, method, locks: after.player().is_some(), trust, ..support::Ask::PLAIN }, Solver::Cpu).is_none();
    let options = Options {
        bytes: [if ask.low_memory { low_memory_bytes } else { f32_bytes } + lock_bytes, sixteen_bytes, compact_avg_bytes, compact_bytes - ask.beside.min(compact_bytes)]
            .map(|b| (b + ask.beside).max(ask.least)),
        sixteen_ok: !ask.low_memory && can(Rows::Sixteen, true),
        // No GPU kernel keeps its sums: not where the GPU is required.
        compact_avg_ok: !ask.low_memory && !ask.gpu_required && matches!(after, After::Nodelocks(_)) && can(Rows::CompactSums, true),
        compact_ok: ask.opened != Some(true) && can(Rows::Compact, false),
    };
    let fits = |s: Storage| options.bytes[s as usize] as f64 / 1e6 <= limit_mb;
    let asked = ask.asked.filter(|&s| ask.opened.is_none() || fits(s));
    let (storage, bytes, reason) = choose(asked, options, limit_mb);
    Ok(if storage == Storage::CompactAvg {
        let reason = if ask.asked.is_some() { format!("compact_avg (prototype): {reason}") } else { reason };
        Plan { storage, bytes, reason, levers: CompactLevers::OFF, levers_reason: "off: compact_avg is built without them".into(), lock_bytes }
    } else {
        Plan { storage, bytes, reason, levers, levers_reason, lock_bytes }
    })
}

/// The chosen storage's estimate by part (`estimate.memory_parts`); `locks`: a player model's nodelocks (`After::bytes`).
#[allow(clippy::too_many_arguments)]
pub fn parts(count: &TreeCount, hands: [usize; 2], board_len: usize, threads: usize, storage: Storage, levers: CompactLevers, low_memory: bool, locks: u64) -> serde_json::Value {
    let kind = match storage {
        Storage::Compact => estimate::Storage::Compact(levers),
        Storage::CompactAvg => estimate::Storage::CompactSums,
        Storage::Sixteen => estimate::Storage::Sixteen,
        Storage::F32 if low_memory => estimate::Storage::F32NoSums,
        Storage::F32 => estimate::Storage::F32,
    };
    let m = memory(count, hands, board_len, threads, kind);
    let mut parts = serde_json::json!({"rows": m.rows, "metadata": m.metadata, "tables": m.tables, "scratch": m.scratch, "base": m.base});
    if locks > 0 {
        parts["model_locks"] = serde_json::json!(locks);
    }
    parts
}

/// The compact estimates (`CompactLevers::ALL`'s order) of a tree a player model is nodelocked onto afterwards: `locks`
/// bytes more (up to 4.5 per entry of that player, where a river row takes 1), and no gain from sharing the river's
/// subtrees, which the locks build for good (`Game::unshare_rivers`).
pub fn with_locks(bytes: [u64; 4], locks: u64) -> [u64; 4] {
    std::array::from_fn(|i| {
        let unshared = CompactLevers { share: false, ..CompactLevers::ALL[i] };
        bytes[CompactLevers::ALL.iter().position(|&x| x == unshared).expect("every set is listed")] + locks
    })
}

/// THETA_COMPACT_LEVERS; None: `choose_levers` decides.
fn forced_levers() -> Option<CompactLevers> {
    use theta_runtime::environment::Levers;
    theta_runtime::environment::COMPACT_LEVERS.get().map(|l| match l {
        Levers::Off => CompactLevers::OFF,
        Levers::Trim => CompactLevers { trim: true, share: false },
        Levers::Share => CompactLevers { trim: false, share: true },
        Levers::On => CompactLevers::ON,
    })
}

/// The lever sets `choose_levers` tries after "off", cheapest in time first (results/compact_river_2026-12-19,
/// "Levers on demand").
pub const LEVER_ORDER: [CompactLevers; 3] = [CompactLevers { trim: false, share: true }, CompactLevers { trim: true, share: false }, CompactLevers::ON];

#[cfg(test)]
mod tests {
    use super::*;

    const O: Options = Options { bytes: [8_000_000_000, 4_000_000_000, 3_000_000_000, 1_100_000_000], sixteen_ok: true, compact_avg_ok: false, compact_ok: true };

    /// With a model's locks: more of every set, and sharing is never what makes the tree fit.
    #[test]
    fn locks_undo_the_shared_rivers() {
        let bytes = CompactLevers::ALL.map(|l| match (l.share, l.trim) {
            (false, false) => 400_000_000u64,
            (true, false) => 300_000_000,
            (false, true) => 350_000_000,
            (true, true) => 250_000_000,
        });
        let locked = with_locks(bytes, 100_000_000);
        for (l, b) in CompactLevers::ALL.iter().zip(locked) {
            assert_eq!(b, if l.trim { 450_000_000 } else { 500_000_000 }, "{l:?}");
        }
        assert_eq!(choose_levers(None, locked, 460.0).0, CompactLevers { trim: true, share: false });
    }

    #[test]
    fn every_word_is_read_as_it_is_written() {
        choice::check_words::<Storage>(&[]);
        assert_eq!(serde_json::from_value(serde_json::json!("auto")).ok(), Some(choice::Asked::<Storage>::Auto));
    }

    #[test]
    fn auto_picks_the_first_that_fits() {
        assert_eq!(choose(None, O, 9000.0).0, Storage::F32);
        assert_eq!(choose(None, O, 8000.0).0, Storage::F32);
        let (s, b, why) = choose(None, O, 5000.0);
        assert_eq!((s, b), (Storage::Sixteen, 4_000_000_000));
        assert_eq!(why, "auto: f32 needs 8000 MB over the 5000 MB memory limit; 16bit 4000 MB fits");
        assert_eq!(choose(None, O, 2000.0).0, Storage::Compact);
        assert_eq!(choose(None, Options { sixteen_ok: false, ..O }, 5000.0).0, Storage::Compact);
        // Nodelocked to a model afterwards: compact_avg before compact.
        let model = Options { sixteen_ok: false, compact_avg_ok: true, ..O };
        for (limit, want) in [(9000.0, Storage::F32), (5000.0, Storage::CompactAvg), (3000.0, Storage::CompactAvg), (2000.0, Storage::Compact)] {
            assert_eq!(choose(None, model, limit).0, want, "{limit}");
        }
        assert_eq!(choose(None, model, 2000.0).2, "auto: f32 needs 8000 MB, compact_avg needs 3000 MB over the 2000 MB memory limit; compact 1100 MB fits");
        // Nothing fits: f32 (the caller refuses it, naming f32's size), the others' sizes in the reason.
        let (s, b, why) = choose(None, O, 1000.0);
        assert_eq!((s, b), (Storage::F32, 8_000_000_000));
        assert_eq!(why, "auto: nothing fits the 1000 MB memory limit (f32 needs 8000 MB, 16bit needs 4000 MB, compact needs 1100 MB)");
        assert_eq!(choose(None, O, f64::INFINITY).2, "auto: 8000 MB fits no memory limit");
    }

    #[test]
    fn asked_is_kept() {
        assert_eq!(choose(Some(Storage::Compact), O, 9000.0).0, Storage::Compact);
        assert_eq!(choose(Some(Storage::F32), O, 10.0).0, Storage::F32);
    }

    /// The levers follow the fit: off whenever the compact tree fits without them, the cheapest set that fits
    /// otherwise, both (the smallest) when nothing fits; THETA_COMPACT_LEVERS is kept.
    #[test]
    fn levers_follow_the_fit() {
        // off, share, trim, on (CompactLevers::ALL's order).
        let b = [1_700_000_000, 1_490_000_000, 1_590_000_000, 1_390_000_000];
        let (l, n, why) = choose_levers(None, b, 1800.0);
        assert_eq!((l, n), (CompactLevers::OFF, 1_700_000_000));
        assert_eq!(why, "off: 1700 MB fits the 1800 MB memory limit without them");
        assert_eq!(choose_levers(None, b, f64::INFINITY).0, CompactLevers::OFF);
        assert_eq!(choose_levers(None, b, 1700.0).0, CompactLevers::OFF);
        // Over without them: the first of LEVER_ORDER that fits.
        for limit in [1650.0, 1500.0, 1400.0] {
            let (l, n, why) = choose_levers(None, b, limit);
            let want = LEVER_ORDER.into_iter().find(|&x| b[CompactLevers::ALL.iter().position(|&y| y == x).unwrap()] as f64 / 1e6 <= limit).unwrap();
            assert_eq!(l, want, "{limit}");
            assert!(n as f64 / 1e6 <= limit && why.starts_with(&format!("{}: 1700 MB without them is over", l.name())), "{why}");
        }
        let (l, n, why) = choose_levers(None, b, 1000.0);
        assert_eq!((l, n), (CompactLevers::ON, 1_390_000_000));
        assert_eq!(why, "on: over the 1000 MB memory limit even with them (1700 MB without, 1390 MB with both)");
        // Forced: kept whatever the fit.
        assert_eq!(choose_levers(Some(CompactLevers::ON), b, f64::INFINITY).0, CompactLevers::ON);
        assert_eq!(choose_levers(Some(CompactLevers::OFF), b, 10.0).1, 1_700_000_000);
    }
}
