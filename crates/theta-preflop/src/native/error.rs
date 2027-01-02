//! Why one of theta's own data files is not read: cut off, damaged, or a file of another kind or version.

use super::VERSION;
use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataFileError {
    EndsEarly,
    NotTheta,
    OtherVersion(u16),
    /// `wanted`: "an equity table".
    OtherKind {
        kind: u16,
        wanted: &'static str,
    },
    NoSection(String),
    LargeSection,
    LargeSectionStored,
    SectionLength {
        bytes: usize,
        header: usize,
    },
    OtherCount,
    ShortBits,
    UnknownCodec(u8),
    UnknownFilter(u8),
    ElementWidth(usize),
    OtherOutcomes(usize),
    PartRecords,
    OtherTotal {
        stated: String,
        ways: usize,
        total: u64,
    },
    BucketsEndEarly,
    BucketsTooLong,
}

impl fmt::Display for DataFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use DataFileError::*;
        match self {
            EndsEarly => f.write_str("the theta data file ends early"),
            NotTheta => f.write_str("not a theta data file"),
            OtherVersion(version) => write!(
                f,
                "theta data file version {version}; this program reads version {VERSION}"
            ),
            OtherKind { kind, wanted } => {
                write!(f, "a theta data file of kind {kind}, not {wanted}")
            }
            NoSection(tag) => write!(f, "the file has no {tag} section"),
            LargeSection => f.write_str("section too large"),
            LargeSectionStored => f.write_str("a section is too large"),
            SectionLength { bytes, header } => {
                write!(f, "a section has {bytes} bytes, its header says {header}")
            }
            OtherCount => f.write_str("a section's length does not match its count"),
            ShortBits => f.write_str("bit-packed section too short"),
            UnknownCodec(codec) => write!(f, "unknown codec {codec}"),
            UnknownFilter(filter) => write!(f, "unknown filter {filter}"),
            ElementWidth(width) => write!(f, "unsupported element width {width}"),
            OtherOutcomes(outcomes) => write!(
                f,
                "{outcomes} outcomes is neither the two-way nor the three-way table"
            ),
            PartRecords => f.write_str("the counts do not fill whole records"),
            OtherTotal {
                stated,
                ways,
                total,
            } => write!(
                f,
                "the file's total {stated} is not the {ways}-way total {total}"
            ),
            BucketsEndEarly => f.write_str("the abstraction data ends early"),
            BucketsTooLong => f.write_str("the abstraction data is longer than expected"),
        }
    }
}

impl std::error::Error for DataFileError {}

impl Case for DataFileError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
