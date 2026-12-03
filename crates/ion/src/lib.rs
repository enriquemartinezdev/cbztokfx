//! The Amazon Ion 1.0 binary subset this converter writes into KFX
//! containers: int, symbol, string, list, struct, and annotation
//! wrappers, plus the KFX document symbol table.
//!
//! Encoding only: the decoder the tests use is in the `kfxread` crate.
//! Where KFX departs from the Ion spec is recorded in docs/ion.md.

#![forbid(unsafe_code)]

pub mod syms;
pub mod symtab;
pub mod value;
pub mod write;

pub use symtab::SymTable;
pub use value::{Sid, Value};

/// Errors from Ion encoding.
#[derive(Debug, thiserror::Error)]
pub enum IonError {
    #[error("undefined symbol: {0}")]
    UndefinedSymbol(String),
    #[error("invalid input: {0}")]
    Invalid(String),
}
