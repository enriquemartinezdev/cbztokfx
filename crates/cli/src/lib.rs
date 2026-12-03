//! Conversion orchestration: binds the CBZ archive to the fragment
//! builder and the container writer. This is the only crate that
//! touches `std::fs`.

#![forbid(unsafe_code)]

pub mod convert;

use std::path::PathBuf;

use clap::Parser;

pub use convert::{convert, Report};

/// Convert a CBZ (ZIP of page images) into a fixed-layout KFX file.
#[derive(Parser, Clone, Debug, PartialEq)]
#[command(name = "cbztokfx", version, about)]
pub struct Options {
    /// Input .cbz file
    pub input: PathBuf,

    /// Output path (default: input with .kfx)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Title (default: ComicInfo Title/Series, else file stem)
    #[arg(long)]
    pub title: Option<String>,

    /// Author (default: ComicInfo Writer; omitted when empty)
    #[arg(long)]
    pub author: Option<String>,

    /// Publisher (default: ComicInfo Publisher; omitted when empty)
    #[arg(long)]
    pub publisher: Option<String>,

    /// Language (default: ComicInfo LanguageISO, else en)
    #[arg(long)]
    pub language: Option<String>,

    /// Issue date YYYY-MM-DD (default: ComicInfo Year/Month/Day)
    #[arg(long)]
    pub issue_date: Option<String>,

    /// ASIN — sets both ASIN and content_id (default: random v4 UUID as
    /// 32 uppercase hex digits)
    #[arg(long)]
    pub asin: Option<String>,

    /// Pin the book id (default: random; pin all three ids for
    /// byte-reproducible output)
    #[arg(long)]
    pub book_id: Option<String>,

    /// Pin the container id (default: random; pin all three ids for
    /// byte-reproducible output)
    #[arg(long)]
    pub container_id: Option<String>,

    /// Left-to-right reading direction (default: RTL)
    #[arg(long)]
    pub ltr: bool,

    /// Pair interior pages immediately
    #[arg(long)]
    pub pair_all: bool,

    /// Every interior page becomes a single page (no spreads)
    #[arg(long)]
    pub no_spreads: bool,

    /// Emit thumbnail resources (default off)
    #[arg(long)]
    pub thumbnails: bool,

    /// Recompress pages taller than --target-height
    #[arg(long)]
    pub downscale: bool,

    /// Downscale target height
    #[arg(long, default_value_t = 1350)]
    pub target_height: u32,

    /// JPEG quality for re-encodes and thumbnails, 1 to 100 (values
    /// outside are clamped)
    #[arg(long, default_value_t = 90)]
    pub quality: u8,

    /// Store PNG sources verbatim
    #[arg(long)]
    pub keep_formats: bool,

    /// Mark as a Kindle Store book (cde_content_type EBOK) instead of
    /// the personal-document default (PDOC)
    #[arg(long)]
    pub ebok: bool,

    /// Declare publisher panels (Kindle's Guided View) instead of
    /// enabling the virtual panel view. Declaration only: the book
    /// carries no panel data
    #[arg(long)]
    pub publisher_panels: bool,
}

impl Options {
    /// The options of `cbztokfx <input>`: every flag at its default.
    ///
    /// The defaults come from the command-line definition, by parsing a
    /// fixed placeholder input — which cannot be rejected — and then
    /// setting the real one. `input` itself never reaches the parser,
    /// which exits the process on input it rejects.
    pub fn new(input: impl Into<PathBuf>) -> Options {
        let mut opts = Options::parse_from(["cbztokfx", "input"]);
        opts.input = input.into();
        opts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_takes_any_input_and_the_command_line_defaults() {
        assert_eq!(
            Options::new("book.cbz"),
            Options::parse_from(["cbztokfx", "book.cbz"])
        );
        // inputs the parser would reject (and exit on) are fine here
        assert_eq!(Options::new("").input, PathBuf::new());
        assert_eq!(Options::new("--help").input, PathBuf::from("--help"));
    }
}
