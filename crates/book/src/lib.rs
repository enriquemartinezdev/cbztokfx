//! Section planning, fragment building and id allocation for the
//! fixed-layout book described in docs/book.md.
//!
//! No I/O and no sorting here: the builder returns fragment/media
//! *descriptions* that the CLI binds to sources, and storage ordering is
//! the container writer's job.

#![forbid(unsafe_code)]

pub mod build;
pub mod ids;
pub mod layout;

pub use build::{
    build, BookEntity, BookMeta, BuildOpts, BuiltBook, CdeContentType, EntityContent, MediaRef,
    PageInfo, StoredFormat,
};
