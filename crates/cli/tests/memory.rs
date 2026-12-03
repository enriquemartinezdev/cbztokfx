//! Memory-discipline gate: converting a 100-page archive must stay at
//! O(one page) peak, not O(archive). A counting global allocator
//! measures live-bytes peaks around the conversion calls (test-only —
//! the shipped crates all `forbid(unsafe_code)`).

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use common::*;

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn measure_conversion(pages: usize) -> (usize, u64) {
    let dir = workdir(&format!("memory-{pages}"));
    let cbz = dir.join("book.cbz");
    simple_cbz(&cbz, pages, 400, 600);
    let archive_len = std::fs::metadata(&cbz).unwrap().len();

    PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
    let baseline = LIVE.load(Ordering::Relaxed);
    let report = cli::convert(&cli::Options::new(&cbz)).unwrap();
    let peak = PEAK.load(Ordering::Relaxed) - baseline;
    assert_eq!(report.pages, pages);
    (peak, archive_len)
}

#[test]
fn peak_memory_is_o_page_not_o_archive() {
    let (peak_small, _) = measure_conversion(10);
    let (peak_large, archive_len) = measure_conversion(100);

    eprintln!(
        "peak(10 pages) = {peak_small}, peak(100 pages) = {peak_large}, archive = {archive_len}"
    );

    // a few pages' worth, not the archive
    assert!(
        peak_large < archive_len as usize / 4,
        "peak {peak_large} on a {archive_len}-byte archive"
    );
    // what does grow with the page count is bookkeeping (archive entries
    // and fragments), a small fraction of a page per page
    let per_page = peak_large.saturating_sub(peak_small) / 90;
    let page_len = archive_len as usize / 100;
    assert!(
        per_page < page_len / 4,
        "peak grows {per_page} bytes per page; a page is {page_len} bytes"
    );
}
