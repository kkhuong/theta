//! Why a `.theta` file is not read, as far as every kind of file has it in common.

use super::header::VERSION;
use crate::error::Case;
use crate::fault::{said, Fault};
use std::fmt;

#[derive(Debug)]
pub enum FileError {
    // The start.
    NotTheta,
    EndsEarly(std::io::Error),
    /// With our version in the place of its own the checksum fits.
    VersionDamaged,
    SummaryLength(u32),
    StartDamaged,
    SummaryUnread(serde_json::Error),
    NotesDamaged,
    // Another Theta's.
    Newer { version: u16 },
    BeforeTheFirstRelease,
    /// Bytes of the header that are 0 today.
    SomethingNew,
    UnknownKind(u16),
    /// `needs` of the file, which is asked before the rest.
    Needs(String),
    UnknownSetting(String),
    /// Parts of a decision's record.
    UnknownNumbers,
    // Another file than was asked for.
    OtherKind { is: &'static str, page: Option<&'static str>, want: &'static str },
    /// The strategies alone: nothing to solve on from. `again`: how to solve it from the start.
    StrategiesOnly { again: String },
    // The directory, and the parts it lists.
    DirectoryWithoutSize,
    /// A small frame that says it unpacks to a large one.
    DirectoryTooLarge { unpacked: u64, packed: usize },
    Directory(Box<FileError>),
    DirectoryEndsEarly,
    DirectoryWords(serde_json::Error),
    PartsOverlap,
    NoChunk,
    PartTooLarge { unpacked: u64 },
    PartDamaged(std::io::Error),
    PartLength { unpacked: usize, said: u64 },
    /// More than the memory allowed here. `instead`: what can be done with the file all the same.
    Memory { need_mb: f64, limit_mb: f64, instead: String },
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use FileError::*;
        match self {
            NotTheta => f.write_str("not a .theta file"),
            EndsEarly(e) => write!(f, "the file ends early: {e}"),
            VersionDamaged => f.write_str("the start of the file is damaged (its version)"),
            SummaryLength(bytes) => write!(f, "the file's summary is damaged (it says it has {bytes} bytes)"),
            StartDamaged => f.write_str("the start of the file is damaged (its checksum does not fit)"),
            SummaryUnread(e) => write!(f, "the file's summary: {e}"),
            NotesDamaged => f.write_str("the notes in the file are damaged and cannot be read; the solve is not touched by it"),
            Newer { version } => write!(f, "a .theta file of a newer version ({version}; this Theta reads version {VERSION}): update Theta"),
            BeforeTheFirstRelease => f.write_str("saved by a Theta from before the first release: solve the spot again"),
            SomethingNew => f.write_str("the file has something this Theta does not know: update Theta"),
            UnknownKind(kind) => write!(f, "a kind of file this Theta does not know ({kind}): update Theta"),
            Needs(what) => write!(f, "the file needs something this Theta does not have ({what}): update Theta"),
            UnknownSetting(name) => write!(f, "the file has a setting this Theta does not know ({name}): a newer version made it, update Theta"),
            UnknownNumbers => f.write_str("the file has numbers this Theta does not know: update Theta"),
            OtherKind { is, want, .. } => write!(f, "a .theta file of {is}, not of {want}"),
            StrategiesOnly { again } => write!(f, "this file holds the strategies only (contents \"strategy\"), without the regrets a solve goes on from: {again}"),
            DirectoryWithoutSize => f.write_str("the directory is damaged: it has no size"),
            DirectoryTooLarge { unpacked, packed } => write!(f, "the directory says it is {:.0} MB unpacked, from {packed} bytes: the file is damaged", *unpacked as f64 / 1e6),
            Directory(e) => write!(f, "the directory: {e}"),
            DirectoryEndsEarly => f.write_str("the directory is damaged: it ends early"),
            DirectoryWords(_) => f.write_str("the directory is damaged: its words cannot be read"),
            PartsOverlap => f.write_str("the file's parts do not lie one behind the other: it is damaged"),
            NoChunk => f.write_str("a decision points to a missing chunk"),
            PartTooLarge { unpacked } => write!(f, "a part of the file says it is {:.0} GB unpacked: the file is damaged", *unpacked as f64 / 1e9),
            PartDamaged(_) => f.write_str("a part of the file is damaged and cannot be unpacked"),
            PartLength { unpacked, said } => write!(f, "a part of the file has the wrong length ({unpacked} bytes unpacked, {said} said): the file is damaged"),
            Memory { need_mb, limit_mb, instead } => {
                let setting = crate::environment::MEMORY_MB.name;
                write!(f, "the file needs about {need_mb:.0} MB of memory, more than the {limit_mb:.0} MB allowed here ({setting}, or the memory available){instead}")
            }
        }
    }
}

impl std::error::Error for FileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FileError::EndsEarly(e) | FileError::PartDamaged(e) => Some(e),
            FileError::SummaryUnread(e) | FileError::DirectoryWords(e) => Some(e),
            FileError::Directory(e) => e.source(),
            _ => None,
        }
    }
}

impl Case for FileError {
    fn fault(&self) -> Option<Fault> {
        use FileError::*;
        Some(match self {
            NotTheta | EndsEarly(_) | VersionDamaged | SummaryLength(_) | StartDamaged | SummaryUnread(_) | NotesDamaged | DirectoryWithoutSize
            | DirectoryTooLarge { .. } | Directory(_) | DirectoryEndsEarly | DirectoryWords(_) | PartsOverlap => said::file_unreadable("This file"),
            Newer { .. } | SomethingNew | UnknownKind(_) | Needs(_) | UnknownSetting(_) | UnknownNumbers => said::file_version(Some(true)),
            BeforeTheFirstRelease => said::file_version(Some(false)),
            OtherKind { is, page, .. } => said::file_kind(is, *page),
            StrategiesOnly { .. } => said::strategy_only(),
            Memory { need_mb, limit_mb, .. } => said::memory_file(*need_mb, *limit_mb),
            // (Whoever reads the part says what it is of.)
            NoChunk | PartTooLarge { .. } | PartDamaged(_) | PartLength { .. } => return None,
        })
    }
}
