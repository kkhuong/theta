//! The parts of HRC around its solvers: tournament structures and the
//! structure library, the saved ranges library, the units results are shown
//! in, and the HTML and CSV exports of a range; and the Sims Library of ready-made solutions
//! (`sims`: theta's own library folder, the user's reference packs read in place, search).

pub mod archive;
/// Bubble factors: what losing an all-in costs against what winning it gains.
pub mod bubble;
pub mod export;
pub mod fetched;
pub mod gtow;
pub mod jfmt;
pub mod organize;
pub mod own_file;
/// What a library file holds, read as Gson reads it.
pub mod library_file;
pub mod ranges;
pub mod sims;
pub mod spot;
pub mod structure;
pub mod units;

theta_runtime::as_text!(
    archive::JsonError, export::ExportError, gtow::ChartError, library_file::LibraryFileError, organize::OrganizeError, sims::line::LineError,
    structure::StructureError
);
