//! Test support: reads back what the converter writes. Nothing here is
//! part of the `cbztokfx` binary — the other crates use it only as a
//! dev-dependency.
//!
//! [`parse_top_level`] decodes the Ion subset the `ion` crate encodes
//! and errors on everything else. [`container`] parses a raw container
//! without normalizing it, so storage order can be checked. [`dump`]
//! renders a container as text for the output goldens.

#![forbid(unsafe_code)]

pub mod container;
pub mod dump;
pub mod value;

pub use value::{parse_top_level, RawValue};

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("malformed Ion at byte {0}: {1}")]
    Ion(usize, String),
    #[error("{0}")]
    Container(String),
}
