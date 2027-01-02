//! Why the numbers of a hand of the enumerated engine are not written or read.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumbersError {
    // Saving.
    /// The solve holds an infinity or a NaN.
    NotFiniteInTheSolve,
    /// Chips are counted in less than 64 bits there.
    StackTooLarge,
    /// The hand's list names another engine than the one that solved it.
    ListOfMonteCarlo,
    /// The hand's list names another way to count the folded cards than the solve has.
    ListOfOtherFoldedCards,
    // Reading.
    OtherAlgorithm,
    FrameSize,
    /// The checksum is another.
    Checksum,
    NoWholeWords,
    EndEarly,
    NotFiniteInTheFile,
    MoreThanTheSolve,
}

impl fmt::Display for NumbersError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use NumbersError::*;
        f.write_str(match self {
            NotFiniteInTheSolve => "the solve holds something that is no number: it cannot be saved",
            StackTooLarge => "a stack this large cannot be saved: a file holds amounts below 1.4e12 chips",
            ListOfMonteCarlo => "the list is of a hand of the Monte Carlo engine",
            ListOfOtherFoldedCards => "the list names another way of counting the folded cards than the solve has",
            OtherAlgorithm => "they are not of the algorithm the file names",
            FrameSize => "frames: a frame of no size of a frame",
            Checksum => {
                "they are damaged, or belong to another hand: sha256 is another over settings.inputs, settings.fingerprint, state (eqpre, eqpost), \
                 the words beside them (accuracy: gains, largest_gain; nodelocks: line, actions; player_models) and the numbers (frames)"
            }
            NoWholeWords => "no whole words",
            EndEarly => "the numbers of the solve end early",
            NotFiniteInTheFile => "the numbers of the solve hold something that is no number",
            MoreThanTheSolve => "the file has more numbers than the solve",
        })
    }
}

impl std::error::Error for NumbersError {}

impl Case for NumbersError {
    /// (Who reads the file says what it means: a file that cannot be read.)
    fn fault(&self) -> Option<Fault> {
        None
    }
}
