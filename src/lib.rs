//! Converts samples to FLAC with proof that nothing is lost, tidies sample libraries, and undoes it all.
pub mod audio;
pub mod classify;
pub mod duplicates;
pub mod files;
pub mod journal;
pub mod parameters;
pub mod plan;
mod protect;
pub mod report;
pub mod run;
pub mod undo;
