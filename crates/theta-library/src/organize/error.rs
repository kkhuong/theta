//! Why a library of ranges or structures is not changed as asked: no such node, a name that will not do, a move that cannot be.

use super::Address;
use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrganizeError {
    /// The text given for an address.
    NoAddress(String),
    NoFolder {
        address: Address,
        /// How many folders the one above it has.
        above: usize,
    },
    NoItem(Address),
    NothingSelected,
    EmptyName,
    LongName,
    /// `item`: "range" or "structure".
    Unnamed {
        item: &'static str,
    },
    /// No part of the name has two characters, as a folder or an item needs.
    ShortName {
        item: &'static str,
    },
    UnnamedCopy,
    UnnamedFolder,
    /// As `UnnamedFolder`, met by an import.
    UnnamedFolderAtImport,
    UnnamedImport,
    RootRemoved,
    RootMoved,
    BesideRoot,
    OntoSelection,
}

impl fmt::Display for OrganizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use OrganizeError::*;
        match self {
            NoAddress(given) => write!(
                f,
                "\"{given}\" is not an address (\"\" for the root, \"0.2\" for a folder, \"0.2#1\" for an item)"
            ),
            NoFolder { address, above } => write!(
                f,
                "no folder \"{}\" (the folder above has {above})",
                address.text()
            ),
            NoItem(address) => write!(f, "no item \"{}\"", address.text()),
            NothingSelected => f.write_str("nothing is selected"),
            EmptyName => f.write_str("Enter a name."),
            LongName => f.write_str("Name is too long."),
            Unnamed { item } => write!(f, "the {item} has no name"),
            ShortName { item } => write!(f, "the {item}'s name is too short"),
            UnnamedCopy => {
                f.write_str("a structure without a name cannot be copied (HRC fails there)")
            }
            UnnamedFolder => f.write_str("a folder of the library has no name"),
            UnnamedFolderAtImport => {
                f.write_str("a folder of the library has no name (HRC fails there)")
            }
            UnnamedImport => f.write_str("a file's folder has no name (HRC fails there)"),
            RootRemoved => f.write_str("the root cannot be removed"),
            RootMoved => f.write_str("the library's root cannot be moved"),
            BesideRoot => f.write_str("nothing can be put before or after the root"),
            OntoSelection => {
                f.write_str("the node dropped on is part of the selection and not its last node")
            }
        }
    }
}

impl std::error::Error for OrganizeError {}

impl Case for OrganizeError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
