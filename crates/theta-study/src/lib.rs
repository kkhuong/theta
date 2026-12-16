//! theta-study: the study services (layer 3, docs/ARCHITECTURE.md; refactor phase 4 moved them out of
//! theta-api). They depend on the engines, the compatibility crates and theta-runtime, never on theta-api or
//! theta-play; theta-api's operations name them, give the schemas and wrap their results.
//!
//! - [`review`]: the review of imported hands against push/fold Nash ranges (HRC's Quick Analyze).

pub mod review;
