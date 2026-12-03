//! CBZ (ZIP-of-page-images) reading: random-access archive generic over
//! `Read + Seek`, page selection/ordering, and ComicInfo.xml metadata.
//!
//! `std::fs::File` never appears here — the CLI constructs whatever
//! reader it wants (a browser build can supply a Blob-backed one).

#![forbid(unsafe_code)]

pub mod archive;
pub mod comicinfo;
pub mod natsort;
pub mod select;

pub use archive::{Archive, EntryMeta};
pub use comicinfo::ComicInfo;

/// Per-entry decompression cap ("sane cap" for the zip-bomb guard).
pub const ENTRY_SIZE_CAP: u64 = 256 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum CbzError {
    #[error("not a readable ZIP archive: {0}")]
    BadArchive(String),
    #[error("entry {name:?}: {msg}")]
    Entry { name: String, msg: String },
    #[error("entry {name:?}: CRC-32 mismatch (archive corrupt)")]
    CrcMismatch { name: String },
    #[error("entry {name:?}: declared size {size} exceeds the {cap}-byte cap")]
    TooLarge { name: String, size: u64, cap: u64 },
    #[error("ComicInfo.xml: {0}")]
    ComicInfo(String),
}
