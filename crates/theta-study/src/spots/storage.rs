//! `postflop_solve`'s `storage`: how theta's kernel keeps a solve's numbers, and "auto" (the default), which picks
//! the first storage whose estimate fits the memory limit: f32, else 16-bit, else compact (Kevin 2026-12-18). Every
//! tree that fits in f32 is solved in f32 exactly as before; a tree that did not fit, and was refused, is now solved
//! in a smaller storage.
//!
//! - `f32`: regrets and strategy sums as f32, 8 bytes per entry (with `low_memory`: regrets only, 4).
//! - `16bit`: postflop-solver's i16 regrets and u16 strategy sums with a scale per decision (theta-postflop
//!   `tree::build_16bit`): 4 bytes per entry, DCFR's average strategy kept. Not with `low_memory` (no sums to drop).
//! - `compact`: no sums, the last iterate (DCFR+), the river's regrets in 8 bits (theta-postflop `tree::build_compact`):
//!   about 1 byte per entry.

/// A storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    F32,
    Sixteen,
    Compact,
}

impl Storage {
    pub fn name(self) -> &'static str {
        match self {
            Storage::F32 => "f32",
            Storage::Sixteen => "16bit",
            Storage::Compact => "compact",
        }
    }

    /// The `storage` argument: None for "auto" (or absent).
    pub fn parse(arg: Option<&str>) -> Result<Option<Storage>, String> {
        match arg {
            None | Some("auto") => Ok(None),
            Some("f32") => Ok(Some(Storage::F32)),
            Some("16bit") => Ok(Some(Storage::Sixteen)),
            Some("compact") => Ok(Some(Storage::Compact)),
            Some(x) => Err(format!("storage {x:?}: auto, f32, 16bit or compact")),
        }
    }
}

/// The estimate of each storage (bytes; f32 is regrets only with `low_memory`) and which ones the call can use.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub bytes: [u64; 3],
    /// 16-bit and compact need theta's kernel; 16-bit is not offered with `low_memory`, compact not with a CFR
    /// variant that lets regrets go below 0 (`cfr_variant` dcfr, dcfr-pf, linear given).
    pub sixteen_ok: bool,
    pub compact_ok: bool,
}

/// The storage of a solve and why: the one asked, or with "auto" the first of f32, 16-bit and compact that fits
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
    for s in [Storage::F32, Storage::Sixteen, Storage::Compact] {
        let ok = match s {
            Storage::F32 => true,
            Storage::Sixteen => o.sixteen_ok,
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

#[cfg(test)]
mod tests {
    use super::*;

    const O: Options = Options { bytes: [8_000_000_000, 4_000_000_000, 1_100_000_000], sixteen_ok: true, compact_ok: true };

    #[test]
    fn auto_picks_the_first_that_fits() {
        assert_eq!(choose(None, O, 9000.0).0, Storage::F32);
        assert_eq!(choose(None, O, 8000.0).0, Storage::F32);
        let (s, b, why) = choose(None, O, 5000.0);
        assert_eq!((s, b), (Storage::Sixteen, 4_000_000_000));
        assert_eq!(why, "auto: f32 needs 8000 MB over the 5000 MB memory limit; 16bit 4000 MB fits");
        assert_eq!(choose(None, O, 2000.0).0, Storage::Compact);
        assert_eq!(choose(None, Options { sixteen_ok: false, ..O }, 5000.0).0, Storage::Compact);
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
        assert_eq!(Storage::parse(None).unwrap(), None);
        assert_eq!(Storage::parse(Some("auto")).unwrap(), None);
        assert_eq!(Storage::parse(Some("16bit")).unwrap(), Some(Storage::Sixteen));
        assert!(Storage::parse(Some("f16")).is_err());
    }
}
