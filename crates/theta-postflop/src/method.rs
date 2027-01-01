//! In what storage a 2-way spot keeps its numbers, and by what it is solved: Theta's kernel, by a variant of CFR (`kernel::CfrVariant`), or one of Pio's algorithms.

use theta_runtime::err;
use theta_runtime::error::Error;
use crate::kernel::CfrVariant;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use theta_runtime::choice::{self, Choice};
use theta_runtime::fault::said;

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
        pios.or_else(|| CfrVariant::parse(word).ok().map(SolvedBy::Variant)).ok_or_else(|| {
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
    fn every_word_is_read_as_it_is_written() {
        choice::check_words::<Algorithm>(&[]);
        choice::check_words::<KeptIn>(&[]);
        let all = Pio::ALL.map(SolvedBy::Pio).into_iter().chain(CfrVariant::ALL.map(SolvedBy::Variant));
        for m in all {
            assert_eq!(serde_json::from_value::<SolvedBy>(serde_json::json!(m)).unwrap(), m);
        }
        // (A file never says "auto": which one it was is what it is for.)
        assert!(SolvedBy::read("auto").unwrap_err().to_string().contains("update Theta"));
    }
}
