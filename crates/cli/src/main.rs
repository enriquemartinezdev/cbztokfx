//! `cbztokfx` — convert a CBZ to a fixed-layout KFX.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    match cli::convert(&cli::Options::parse()) {
        Ok(report) => {
            for w in &report.warnings {
                eprintln!("warning: {w}");
            }
            println!(
                "{}: {} pages, {} sections, {} bytes",
                report.output.display(),
                report.pages,
                report.sections,
                report.output_len
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            // clean single-line message; no backtraces
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}
