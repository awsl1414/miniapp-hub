mod candidates;
pub(crate) mod health;
pub(crate) mod health_budget;
mod parse_csv;
pub mod sync;
mod types;
pub use candidates::{Candidate, CandidateSnapshot};
pub use types::*;

pub struct Catalog;

#[cfg(test)]
mod tests;
