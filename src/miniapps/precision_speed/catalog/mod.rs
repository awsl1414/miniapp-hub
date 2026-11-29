mod candidates;
mod parse_csv;
pub mod sync;
mod types;
pub use candidates::{Candidate, CandidateSnapshot};
pub use types::*;

pub struct Catalog;

#[cfg(test)]
mod tests;
