//! By what a spot of any number of players is solved, a variant of CFR ([`CfrVariant`]; which engine has which: `support.rs`), or one of Pio's algorithms; and in what storage
//! a spot of two keeps its numbers.

use theta_runtime::err;
use theta_runtime::error::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use theta_runtime::choice::{self, Choice};
use theta_runtime::fault::said;

/// The page that names the methods nothing offers.
pub const RESEARCH_METHODS: &str = "docs/reference/research-methods.md";

/// How regrets are discounted and strategies averaged, and how hands are dealt to learn from: every one this Theta has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CfrVariant {
    /// Discounted CFR: alpha 1.5, beta 0, averages weighted by t^2.
    #[default]
    Dcfr,
    /// `Dcfr` with averaging weights `t^3` / `t^4` in place of `t^2` (results/averaging_weight_2026-12-23; the idea of
    /// raising it on 2-way flops and turns: GTOpen 1.66.1, re-implemented).
    DcfrG3,
    DcfrG4,
    /// postflop-solver's DCFR schedule: gamma 3 counted from the last power of 4 (the strategy sums restart at iterations 4, 16, 64, ..),
    /// so that early strategies leave the average sooner.
    DcfrPf,
    /// Regrets and averages weighted by t.
    Linear,
    /// Plain CFR, uniform averages.
    Vanilla,
    /// Regrets floored at 0, averages weighted by t.
    CfrPlus,
    /// Xu et al. 2024: positive regrets discounted with alpha 1.5, floored at 0, gamma 4.
    DcfrPlus,
    /// Farina, Kroer & Sandholm 2021: regret matching on regrets and the last instantaneous ones, floored at 0, quadratic averages.
    PcfrPlus,
    PdcfrPlus,
    /// Meng et al. 2025 (arXiv 2503.12770): `PcfrPlus` with the prediction's step 1/3.
    SapcfrPlus,
    /// The same paper: a step per hand that adapts, 5 at most.
    ApcfrPlus,
    /// The same, appendix C: with discounts.
    ApdcfrPlus,
    SapdcfrPlus,
    /// Scale-invariant (the kernel's `Si`).
    IroPrmPlus,
    IregPrmPlus,
    /// Monte Carlo CFR: some deals are sampled for each player in an iteration, in place of all of them.
    Mccfr,
}

/// (Written by its name; `_plus` for `+`, `_` for `-`, capitals and `lcfr` are taken too.)
impl Choice for CfrVariant {
    const ALL: &'static [CfrVariant] = &CfrVariant::ALL;
    const ALSO: &'static [(&'static str, CfrVariant)] = &[("lcfr", CfrVariant::Linear)];

    fn name(self) -> &'static str {
        CfrVariant::name(self)
    }

    fn unknown(word: &str) -> Error {
        err!("unknown cfr variant '{word}' ({}; research methods: {RESEARCH_METHODS})", CfrVariant::SHOWN.map(CfrVariant::name).join(", "))
    }

    fn tidy(word: &str) -> Cow<'_, str> {
        word.trim().to_ascii_lowercase().replace("_plus", "+").replace('_', "-").into()
    }
}

impl Serialize for CfrVariant {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        choice::write(self, s)
    }
}

impl<'de> Deserialize<'de> for CfrVariant {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<CfrVariant, D::Error> {
        choice::take(d)
    }
}

impl CfrVariant {
    pub const ALL: [CfrVariant; 17] = [
        CfrVariant::Dcfr,
        CfrVariant::DcfrG3,
        CfrVariant::DcfrG4,
        CfrVariant::DcfrPf,
        CfrVariant::Linear,
        CfrVariant::Vanilla,
        CfrVariant::CfrPlus,
        CfrVariant::DcfrPlus,
        CfrVariant::PcfrPlus,
        CfrVariant::PdcfrPlus,
        CfrVariant::SapcfrPlus,
        CfrVariant::ApcfrPlus,
        CfrVariant::ApdcfrPlus,
        CfrVariant::SapdcfrPlus,
        CfrVariant::IroPrmPlus,
        CfrVariant::IregPrmPlus,
        CfrVariant::Mccfr,
    ];

    /// Those menus and schemas name, and errors, of what an engine has (`support::shown`). The others are research methods
    /// (docs/reference/research-methods.md): taken by name, solved and saved like these, and never offered.
    pub const SHOWN: [CfrVariant; 7] =
        [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4, CfrVariant::CfrPlus, CfrVariant::DcfrPlus, CfrVariant::Vanilla, CfrVariant::Mccfr];

    /// Name as the API and CLI spell it.
    pub fn name(self) -> &'static str {
        match self {
            CfrVariant::Dcfr => "dcfr",
            CfrVariant::DcfrG3 => "dcfr-g3",
            CfrVariant::DcfrG4 => "dcfr-g4",
            CfrVariant::DcfrPf => "dcfr-pf",
            CfrVariant::Linear => "linear",
            CfrVariant::Vanilla => "vanilla",
            CfrVariant::CfrPlus => "cfr+",
            CfrVariant::DcfrPlus => "dcfr+",
            CfrVariant::PcfrPlus => "pcfr+",
            CfrVariant::PdcfrPlus => "pdcfr+",
            CfrVariant::SapcfrPlus => "sapcfr+",
            CfrVariant::ApcfrPlus => "apcfr+",
            CfrVariant::ApdcfrPlus => "apdcfr+",
            CfrVariant::SapdcfrPlus => "sapdcfr+",
            CfrVariant::IroPrmPlus => "iro-prm+",
            CfrVariant::IregPrmPlus => "ireg-prm+",
            CfrVariant::Mccfr => "mccfr",
        }
    }

    pub fn parse(s: &str) -> Result<CfrVariant, Error> {
        Choice::read(s)
    }

    /// Whether the variant stores a prediction (one more f32 per regret entry).
    pub fn predictive(self) -> bool {
        matches!(
            self,
            CfrVariant::PcfrPlus
                | CfrVariant::PdcfrPlus
                | CfrVariant::SapcfrPlus
                | CfrVariant::ApcfrPlus
                | CfrVariant::ApdcfrPlus
                | CfrVariant::SapdcfrPlus
                | CfrVariant::IroPrmPlus
                | CfrVariant::IregPrmPlus
        )
    }

    /// What a 2-way solve with no choice of variant runs, by the cards on the board it starts from (3: a flop, 5: a river)
    /// and, on a flop, the pots behind: `stack` (the effective stack, the shorter one) over `pot`, both at the root and in
    /// the same unit. The one place that decides it.
    ///
    /// - **Turns**: t^4 (551 turns: about 9 % less time, 1.6 % of them over 10 % slower;
    ///   results/averaging_weight_fast_2026-12-24).
    /// - **Flops with one pot or more behind**: t^4 (156 fresh flops: 9 to 10 % less time, none over 10 % slower at 0.3 % of
    ///   the pot and two at 0.1 %; results/averaging_flop_check_2026-12-24). Exactly one pot counts as one; a stack short of the
    ///   pot by less than a millionth of it is a rounded sum (5.5 - 2.2 behind a pot of 1.1 + 2.2), not a shorter stack.
    /// - **Flops with less behind**: t^2 (at half a pot 4 of 36 were over 10 % slower with t^4). So are **rivers** (polar ones
    ///   have a slow tail with t^4).
    pub fn automatic(board_cards: usize, pot: f64, stack: f64) -> CfrVariant {
        match board_cards {
            4 => CfrVariant::DcfrG4,
            3 if stack >= pot * (1.0 - 1e-6) => CfrVariant::DcfrG4,
            _ => CfrVariant::Dcfr,
        }
    }

    /// The variant whose averages are weighted by `t^g` (the inverse of [`CfrVariant::averaging`]).
    pub fn of_averaging(g: u8) -> Option<CfrVariant> {
        CfrVariant::ALL.into_iter().find(|v| v.averaging() == Some(g))
    }

    /// The exponent of the averaging weight, for plain DCFR and its two other weights (`crate::solver`'s `averaging.rs`).
    pub fn averaging(self) -> Option<u8> {
        match self {
            CfrVariant::Dcfr => Some(2),
            CfrVariant::DcfrG3 => Some(3),
            CfrVariant::DcfrG4 => Some(4),
            _ => None,
        }
    }

    /// Whether the variant has only a last iterate (no strategy sums: `IregPrmPlus`).
    pub fn last_iterate_only(self) -> bool {
        self == CfrVariant::IregPrmPlus
    }

    /// Whether the prediction step is adaptive (APCFR+, APDCFR+: two f32 per decision hand).
    pub fn adaptive(self) -> bool {
        matches!(self, CfrVariant::ApcfrPlus | CfrVariant::ApdcfrPlus)
    }

    /// Whether its averages are weighted by a power of t that no other's may be mixed with.
    pub fn averages_apart(self) -> bool {
        matches!(self, CfrVariant::DcfrG3 | CfrVariant::DcfrG4)
    }
}

/// The storage of a 2-way game, as a file names it (`low_memory`: f32 without sums).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptIn {
    F32,
    LowMemory,
    Sixteen,
    Compact,
    CompactAvg,
}

impl KeptIn {
    pub const ALL: [KeptIn; 5] = [KeptIn::F32, KeptIn::LowMemory, KeptIn::Sixteen, KeptIn::Compact, KeptIn::CompactAvg];

    pub fn name(self) -> &'static str {
        match self {
            KeptIn::F32 => "f32",
            KeptIn::LowMemory => "low_memory",
            KeptIn::Sixteen => "16bit",
            KeptIn::Compact => "compact",
            KeptIn::CompactAvg => "compact_avg",
        }
    }

    /// Whether there are strategy sums, and so averages; else the last iterate is the answer.
    pub fn has_sums(self) -> bool {
        match self {
            KeptIn::F32 | KeptIn::Sixteen | KeptIn::CompactAvg => true,
            KeptIn::LowMemory | KeptIn::Compact => false,
        }
    }

    /// Whether numbers are rounded to fewer than 32 bits.
    pub fn rounds(self) -> bool {
        match self {
            KeptIn::Sixteen | KeptIn::Compact | KeptIn::CompactAvg => true,
            KeptIn::F32 | KeptIn::LowMemory => false,
        }
    }

    /// Whether DCFR+ is the variant of a solve in it that names none.
    pub fn takes_dcfr_plus(self) -> bool {
        match self {
            KeptIn::LowMemory | KeptIn::Compact | KeptIn::CompactAvg => true,
            KeptIn::F32 | KeptIn::Sixteen => false,
        }
    }
}

impl Choice for KeptIn {
    const ALL: &'static [KeptIn] = &KeptIn::ALL;

    fn name(self) -> &'static str {
        KeptIn::name(self)
    }

    fn unknown(word: &str) -> Error {
        said::file_version(Some(true)).error(format!("the file's storage {word:?} is not one this Theta knows: a newer version made it; update Theta"))
    }
}

impl Serialize for KeptIn {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        choice::write(self, s)
    }
}

impl<'de> Deserialize<'de> for KeptIn {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<KeptIn, D::Error> {
        choice::take(d)
    }
}

/// Pio's algorithms, by the names of its `set_algorithm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pio {
    /// Pio's own choice.
    Auto,
    OriginalPio,
    PioCfr,
    V4Large,
    V4Small,
}

impl Pio {
    pub const ALL: [Pio; 5] = [Pio::Auto, Pio::OriginalPio, Pio::PioCfr, Pio::V4Large, Pio::V4Small];

    pub fn name(self) -> &'static str {
        match self {
            Pio::Auto => "auto",
            Pio::OriginalPio => "original_pio",
            Pio::PioCfr => "pio_cfr",
            Pio::V4Large => "v4_large",
            Pio::V4Small => "v4_small",
        }
    }

    /// Whether it keeps counters of its own in the tree, which no file has.
    pub fn keeps_counters(self) -> bool {
        match self {
            Pio::Auto | Pio::V4Large | Pio::V4Small => true,
            Pio::OriginalPio | Pio::PioCfr => false,
        }
    }
}

/// `algorithm` of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    Theta,
    Pio(Pio),
}

impl Choice for Algorithm {
    const ALL: &'static [Algorithm] = &[
        Algorithm::Theta,
        Algorithm::Pio(Pio::Auto),
        Algorithm::Pio(Pio::OriginalPio),
        Algorithm::Pio(Pio::PioCfr),
        Algorithm::Pio(Pio::V4Large),
        Algorithm::Pio(Pio::V4Small),
    ];

    fn name(self) -> &'static str {
        match self {
            Algorithm::Theta => "theta",
            Algorithm::Pio(p) => p.name(),
        }
    }

    fn unknown(word: &str) -> Error {
        err!("\"{word}\": theta, {}", Pio::ALL.map(Pio::name).join(", "))
    }
}

/// `method.algorithm` of a file: what its numbers were solved by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolvedBy {
    Variant(CfrVariant),
    Pio(Pio),
}

impl SolvedBy {
    pub fn name(self) -> &'static str {
        match self {
            SolvedBy::Variant(v) => v.name(),
            // (Beside the variants "auto" would say nothing.)
            SolvedBy::Pio(Pio::Auto) => "pio_auto",
            SolvedBy::Pio(p) => p.name(),
        }
    }

    pub fn read(word: &str) -> Result<SolvedBy, Error> {
        let pios = Pio::ALL.map(SolvedBy::Pio).into_iter().find(|p| p.name() == word);
        // (Which of them a number of players has is `file_words::Words::read`'s.)
        let variant = || CfrVariant::parse(word).ok();
        pios.or_else(|| variant().map(SolvedBy::Variant)).ok_or_else(|| {
            said::file_version(Some(true)).error(format!("the file was solved with an algorithm this Theta does not know ({word}): update Theta"))
        })
    }
}

impl Serialize for Algorithm {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        choice::write(self, s)
    }
}

impl<'de> Deserialize<'de> for Algorithm {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Algorithm, D::Error> {
        choice::take(d)
    }
}

impl Serialize for SolvedBy {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for SolvedBy {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<SolvedBy, D::Error> {
        SolvedBy::read(&String::deserialize(d)?).map_err(theta_runtime::error::for_serde)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_update_rules_round_trip() {
        for v in CfrVariant::ALL {
            assert_eq!(CfrVariant::parse(v.name()).unwrap(), v);
        }
        assert_eq!(CfrVariant::parse("PCFR_PLUS").unwrap(), CfrVariant::PcfrPlus);
        assert_eq!(CfrVariant::parse("dcfr_pf").unwrap(), CfrVariant::DcfrPf);
        assert!(CfrVariant::parse("nope").is_err());
        let spelled = CfrVariant::ALL.map(|v| (v.name().replace('+', "_plus").replace('-', "_").to_uppercase(), v));
        choice::check_words::<CfrVariant>(&spelled.each_ref().map(|(w, v)| (w.as_str(), *v)));
    }

    #[test]
    fn every_word_is_read_as_it_is_written() {
        choice::check_words::<Algorithm>(&[]);
        choice::check_words::<KeptIn>(&[]);
        let all = Pio::ALL.map(SolvedBy::Pio).into_iter().chain(crate::support::variants(crate::support::Solver::Cpu).map(SolvedBy::Variant));
        for m in all {
            assert_eq!(serde_json::from_value::<SolvedBy>(serde_json::json!(m)).unwrap(), m);
        }
        // (A file never says "auto": which one it was is what it is for.)
        assert!(SolvedBy::read("auto").unwrap_err().to_string().contains("update Theta"));
    }
}
