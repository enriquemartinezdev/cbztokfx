//! Image pipeline: JPEG byte-level surgery (JFIF splice, segment-aware
//! restart-marker detection), transcode/downscale, and thumbnails.
//! No I/O — callers hand in bytes.

#![forbid(unsafe_code)]

pub mod jpeg;
pub mod pipeline;

/// Declared-pixel bomb guard: error before full decode past this.
pub const BOMB_PIXEL_LIMIT: u64 = 120_000_000;

#[derive(Debug, thiserror::Error)]
pub enum ImagingError {
    #[error("not a recognized image format")]
    UnknownFormat,
    #[error("malformed JPEG: {0}")]
    BadJpeg(String),
    #[error("declared size {width}x{height} exceeds the {}-megapixel decode guard", BOMB_PIXEL_LIMIT / 1_000_000)]
    TooLarge { width: u32, height: u32 },
    #[error("decode failed: {0}")]
    Decode(String),
    #[error("encode failed: {0}")]
    Encode(String),
}
