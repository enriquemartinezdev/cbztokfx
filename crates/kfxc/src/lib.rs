//! KFX "main" container writer.
//!
//! The writer owns everything container-level: the order across
//! fragment types (ascending type id, raw media last), the derived `$419`
//! container_entity_map, the doc symbol table locals (the entity names
//! in storage order), and the kfxgen trailer. The order inside a type
//! and the order of dependency entries are the caller's, kept as
//! given. The reader the tests use is in the `kfxread` crate.

#![forbid(unsafe_code)]

pub mod entity;
pub mod writer;

pub use entity::{Dependencies, Entity, Payload, RawSource};
pub use writer::{write_container, Summary, WriteOpts};

/// Errors from container writing/reading.
#[derive(Debug, thiserror::Error)]
pub enum KfxcError {
    #[error("ion error: {0}")]
    Ion(#[from] ion::IonError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Invalid(String),
}
