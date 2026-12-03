//! End-to-end conversions: what only a real CBZ going through the whole
//! converter can show. Every converted book passes the gates — the
//! raw-byte container checks and the stored-media check (declared
//! formats and sizes match the stored bytes, page count). Two books
//! whose structure differs also compare a readable dump of the whole
//! output with a committed golden.
//!
//! Layout rules, fragment structure, JPEG parsing, ZIP reading and id
//! rendering are tested in their own crates and are not repeated here.

mod common;

use std::path::Path;

use common::*;
use ion::{syms, Sid};
use kfxread::container::{entity_payload, parse};
use kfxread::{parse_top_level, RawValue};

/// Pinned ids for every corpus conversion: id generation is random by
/// default, so the output goldens require pinning all three.
const PIN_CONTAINER_ID: &str = "CR!TESTTESTTESTTESTTESTTESTTEST";
const PIN_BOOK_ID: &str = "TestBookId0000000000000";
// a version-4 UUID as 32 uppercase hex digits
const PIN_ASIN: &str = "DEADBEEF00004000800000000000CAFE";

fn opts(input: &Path) -> cli::Options {
    let mut o = cli::Options::new(input);
    o.container_id = Some(PIN_CONTAINER_ID.into());
    o.book_id = Some(PIN_BOOK_ID.into());
    o.asin = Some(PIN_ASIN.into());
    o
}

/// Convert with `opts` as adjusted by `flags`, and read the output.
fn convert_with(input: &Path, flags: impl FnOnce(&mut cli::Options)) -> (cli::Report, Vec<u8>) {
    let mut o = opts(input);
    flags(&mut o);
    let report = cli::convert(&o).unwrap();
    let data = std::fs::read(&report.output).unwrap();
    (report, data)
}

fn convert(input: &Path) -> (cli::Report, Vec<u8>) {
    convert_with(input, |_| {})
}

/// The gates every converted book passes.
fn gates(kfx: &Path, pages: usize) {
    assert_raw_checks(kfx);
    assert_media(kfx, pages);
}

/// A one-page book in a fresh work directory named `case`.
fn one_page_cbz(case: &str) -> std::path::PathBuf {
    let cbz = workdir(case).join("book.cbz");
    simple_cbz(&cbz, 1, 400, 600);
    cbz
}

fn png_bytes(img: image::DynamicImage) -> Vec<u8> {
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// Stored bytes of page `page` (0-based, reading order) of a book
/// without thumbnails: raw media is stored one entity per page, in
/// reading order.
fn page_media(data: &[u8], page: usize) -> Vec<u8> {
    let parsed = parse(data).unwrap();
    let e = parsed
        .entries
        .iter()
        .filter(|e| e.type_sid == syms::BC_RAW_MEDIA)
        .nth(page)
        .unwrap_or_else(|| panic!("no raw media for page {page}"));
    entity_payload(data, &parsed, e).unwrap().to_vec()
}

/// Parsed Ion payload of the first entity with the given type.
fn payload_of(data: &[u8], fragment_type: Sid) -> RawValue {
    let parsed = parse(data).unwrap();
    let e = parsed
        .entries
        .iter()
        .find(|e| e.type_sid == fragment_type)
        .unwrap_or_else(|| panic!("no {fragment_type} entity"));
    parse_top_level(entity_payload(data, &parsed, e).unwrap()).unwrap()
}

/// A kindle_title_metadata value from book_metadata.
fn title_meta(data: &[u8], key: &str) -> Option<String> {
    let bm = payload_of(data, syms::BOOK_METADATA);
    let title_cat = &bm
        .field(syms::CATEGORISED_METADATA)
        .and_then(RawValue::as_list)
        .unwrap()[0];
    title_cat
        .field(syms::METADATA)
        .and_then(RawValue::as_list)
        .unwrap()
        .iter()
        .find(|e| e.field(syms::KEY).and_then(RawValue::as_str) == Some(key))
        .map(|e| {
            let value = e.field(syms::VALUE).and_then(RawValue::as_str);
            value.unwrap().to_string()
        })
}

/// All feature keys declared in content_features.
fn feature_keys(data: &[u8]) -> Vec<String> {
    payload_of(data, syms::CONTENT_FEATURES)
        .field(syms::FEATURES)
        .and_then(RawValue::as_list)
        .unwrap()
        .iter()
        .map(|e| e.field(syms::KEY).unwrap().as_str().unwrap().to_string())
        .collect()
}

fn has_feature(data: &[u8], key: &str) -> bool {
    feature_keys(data).iter().any(|k| k == key)
}

/// The book's reading direction, `syms::RTL` or `syms::LTR`.
fn direction(data: &[u8]) -> u32 {
    payload_of(data, syms::DOCUMENT_DATA)
        .field(syms::DIRECTION)
        .and_then(RawValue::as_sym)
        .unwrap()
}

/// Declared size of the first external_resource (the cover's).
fn cover_resource_size(data: &[u8]) -> (i64, i64) {
    let res = payload_of(data, syms::EXTERNAL_RESOURCE);
    let int = |f| res.field(f).and_then(RawValue::as_int).unwrap();
    (int(syms::RESOURCE_WIDTH), int(syms::RESOURCE_HEIGHT))
}

/// Five portrait JPEGs, default flags: the book every default applies to.
#[test]
fn standard_five_page_book() {
    let cbz = workdir("standard").join("book.cbz");
    let sources = simple_cbz(&cbz, 5, 900, 1350);
    let (report, data) = convert(&cbz);

    assert_eq!(report.output, cbz.with_extension("kfx"));
    assert_eq!(report.output_len, data.len() as u64);
    assert_eq!((report.pages, report.sections), (5, 4)); // cover, single, spread, single
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    gates(&report.output, 5);
    assert_golden(&report.output, "standard");

    // JFIF JPEGs are stored byte for byte
    for (i, source) in sources.iter().enumerate() {
        assert_eq!(&page_media(&data, i), source, "page {i}");
    }
    assert_eq!(direction(&data), syms::RTL.get());
    assert_eq!(
        title_meta(&data, "cde_content_type").as_deref(),
        Some("PDOC")
    );
    assert_eq!(title_meta(&data, "title").as_deref(), Some("book"));
}

/// One book of every kind of source page. Each is stored as a JPEG, the
/// cover JFIF-first, and the landscape page's dimensions reach the
/// section planner.
#[test]
fn mixed_sources_are_stored_as_jpeg() {
    let cbz = workdir("mixed").join("book.cbz");
    let jpeg = |seed| encode_jpeg(&noise_page(900, 1350, seed), 80);
    let stripped = strip_app0(&jpeg(1));
    assert!(!imaging::jpeg::parse_info(&stripped).unwrap().jfif_first);
    let exif_first = make_exif_first(&jpeg(2), true);
    let gray = encode_gray_jpeg(900, 1350, 80);

    let mut rgba = image::RgbaImage::new(900, 1350);
    for (x, y, p) in rgba.enumerate_pixels_mut() {
        *p = image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, ((x + y) % 256) as u8]);
    }
    let mut webp = Vec::new();
    image::DynamicImage::ImageRgb8(noise_page(900, 600, 3))
        .write_to(
            &mut std::io::Cursor::new(&mut webp),
            image::ImageFormat::WebP,
        )
        .unwrap();

    write_cbz(
        &cbz,
        &[
            ZipEntry::new("p1.jpg", stripped.clone()),
            // Exif first, with FF D0-D7 byte pairs in the APP1 payload:
            // data, not restart markers
            ZipEntry::new("p2.jpg", exif_first.clone()),
            ZipEntry::new("p3.webp", webp), // landscape
            ZipEntry::new("p4.jpg", gray),
            ZipEntry::new("p5.png", png_bytes(image::DynamicImage::ImageRgba8(rgba))),
            ZipEntry::new("p6.jpg", jpeg(6)),
        ],
    );
    let (report, data) = convert(&cbz);
    // cover, single, landscape single, spread, single. Were the landscape
    // page paired, there would be four sections.
    assert_eq!((report.pages, report.sections), (6, 5));
    gates(&report.output, 6);

    let info = |page| imaging::jpeg::parse_info(&page_media(&data, page)).unwrap();
    for page in [0, 2, 3, 4, 5] {
        assert!(info(page).jfif_first, "page {page} must be JFIF-first");
    }
    // the splice is lossless: the source's bytes follow the inserted APP0
    assert_eq!(&page_media(&data, 0)[20..], &stripped[2..]);
    // only the cover is spliced: an interior Exif-first JPEG is stored
    // byte for byte
    assert_eq!(page_media(&data, 1), exif_first);
    assert!(!info(1).jfif_first);
    // a grayscale JPEG stays grayscale; transcodes are 3-component color
    assert_eq!(info(3).components, 1);
    assert_eq!(info(4).components, 3);
    assert_eq!((info(2).width, info(2).height), (900, 600));
    assert!(
        !has_feature(&data, "yj_jpg_rst_marker_present"),
        "restart-marker bytes inside an APPn payload are not restart markers"
    );
}

/// Source JPEGs with genuine restart markers (the norm for real manga
/// scans) declare the feature.
#[test]
fn restart_markers_declare_the_feature() {
    let cbz = workdir("dri").join("book.cbz");
    let page = encode_jpeg_with_dri(&noise_page(400, 600, 40), 80);
    assert!(imaging::jpeg::parse_info(&page).unwrap().has_rst);
    write_cbz(&cbz, &[ZipEntry::new("p1.jpg", page)]);
    let (report, data) = convert(&cbz);
    gates(&report.output, 1);
    assert!(has_feature(&data, "yj_jpg_rst_marker_present"));
}

#[test]
fn downscale_hits_target_dimensions() {
    let cbz = workdir("downscale").join("book.cbz");
    let page = encode_jpeg(&noise_page(1000, 2000, 5), 85);
    write_cbz(&cbz, &[ZipEntry::new("p1.jpg", page)]);
    // default target height 1350
    let (report, data) = convert_with(&cbz, |o| o.downscale = true);
    gates(&report.output, 1);

    // round_half_up(1000 * 1350 / 2000) = 675
    assert_eq!(cover_resource_size(&data), (675, 1350));
    let info = imaging::jpeg::parse_info(&page_media(&data, 0)).unwrap();
    assert_eq!((info.width, info.height), (675, 1350));
}

#[test]
fn thumbnails_opt_in() {
    let cbz = workdir("thumbnails").join("book.cbz");
    simple_cbz(&cbz, 2, 900, 1350);
    let (report, data) = convert_with(&cbz, |o| o.thumbnails = true);
    gates(&report.output, 2);
    assert_golden(&report.output, "thumbnails");

    assert!(has_feature(&data, "yj_thumbnails_present"));
    // a page's thumbnail is stored before the page: 341x512, JFIF, no
    // restart markers
    assert_eq!(cover_resource_size(&data), (341, 512));
    let info = imaging::jpeg::parse_info(&page_media(&data, 0)).unwrap();
    assert!(info.jfif_first && !info.has_rst);
    assert_eq!((info.width, info.height), (341, 512));
}

#[test]
fn keep_formats_stores_png_verbatim() {
    let cbz = workdir("keep-formats").join("book.cbz");
    let png = png_bytes(image::DynamicImage::ImageRgb8(noise_page(600, 900, 3)));
    write_cbz(
        &cbz,
        &[
            ZipEntry::new("p1.jpg", encode_jpeg(&noise_page(900, 1350, 2), 80)),
            ZipEntry::new("p2.png", png.clone()),
        ],
    );
    let (report, data) = convert_with(&cbz, |o| o.keep_formats = true);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    // the media gate checks the PNG's declared format and size against
    // the stored bytes
    gates(&report.output, 2);
    assert_eq!(page_media(&data, 1), png, "PNG stored verbatim");
}

#[test]
fn comicinfo_metadata_and_direction() {
    let cbz = workdir("comicinfo").join("book.cbz");
    let xml = "\u{feff}<?xml version=\"1.0\"?>\
        <ComicInfo xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
        <Title>Cats &amp; Dogs</Title><Writer>A. Uthor</Writer>\
        <Publisher>Pub House</Publisher><LanguageISO>ja</LanguageISO>\
        <Year>2023</Year><Month>7</Month><Day>9</Day>\
        <Manga>Yes</Manga></ComicInfo>";
    write_cbz(
        &cbz,
        &[
            ZipEntry::new("p1.jpg", encode_jpeg(&noise_page(400, 600, 1), 80)),
            ZipEntry::new("ComicInfo.xml", xml.as_bytes().to_vec()),
        ],
    );
    let (report, data) = convert(&cbz);
    gates(&report.output, 1);

    let get = |k| title_meta(&data, k);
    assert_eq!(get("title").as_deref(), Some("Cats & Dogs"));
    assert_eq!(get("author").as_deref(), Some("A. Uthor"));
    assert_eq!(get("publisher").as_deref(), Some("Pub House"));
    assert_eq!(get("language").as_deref(), Some("ja"));
    assert_eq!(get("issue_date").as_deref(), Some("2023-07-09"));
    // Manga=Yes (explicit, not YesAndRightToLeft) selects left-to-right
    assert_eq!(direction(&data), syms::LTR.get());
}

/// The flags that change one declaration each.
#[test]
fn declaration_flags() {
    let cbz = one_page_cbz("flags");
    let out = |name: &str| Some(cbz.with_file_name(name));

    let (report, data) = convert_with(&cbz, |o| {
        o.ltr = true;
        o.output = out("ltr.kfx");
    });
    gates(&report.output, 1);
    assert_eq!(direction(&data), syms::LTR.get());

    let (report, data) = convert_with(&cbz, |o| {
        o.ebok = true;
        o.output = out("ebok.kfx");
    });
    gates(&report.output, 1);
    assert_eq!(
        title_meta(&data, "cde_content_type").as_deref(),
        Some("EBOK")
    );

    let (report, data) = convert_with(&cbz, |o| {
        o.publisher_panels = true;
        o.output = out("panels.kfx");
    });
    gates(&report.output, 1);
    assert!(has_feature(&data, "yj_publisher_panels"));
}

/// Unpinned conversions draw fresh random ids each run; pinning all
/// three restores byte-reproducibility and honors the pinned values
/// verbatim. The ids' exact formats are tested in `book::ids`.
#[test]
fn random_ids_fresh_per_run_and_pinnable() {
    let cbz = one_page_cbz("random-ids");
    let ids_of = |data: &[u8]| {
        (
            parse(data).unwrap().container_id,
            title_meta(data, "book_id").unwrap(),
            title_meta(data, "ASIN").unwrap(),
            title_meta(data, "content_id").unwrap(),
        )
    };

    let unpinned = |name: &str| {
        let mut o = cli::Options::new(&cbz);
        o.output = Some(cbz.with_file_name(name));
        let report = cli::convert(&o).unwrap();
        ids_of(&std::fs::read(report.output).unwrap())
    };
    let (a, b) = (unpinned("a.kfx"), unpinned("b.kfx"));
    for (cid, book_id, asin, content_id) in [&a, &b] {
        // each id comes from its own generator
        assert!(cid.starts_with("CR!") && cid.len() == 31, "{cid}");
        assert!(book_id.len() == 23 && book_id.ends_with('0'), "{book_id}");
        assert_eq!(asin.len(), 32, "{asin}");
        assert_eq!(content_id, asin);
    }
    assert_ne!(a.0, b.0, "container ids must differ across runs");
    assert_ne!(a.1, b.1, "book ids must differ across runs");
    assert_ne!(a.2, b.2, "ASINs must differ across runs");

    let (_, p1) = convert_with(&cbz, |o| o.output = Some(cbz.with_file_name("p1.kfx")));
    let (_, p2) = convert_with(&cbz, |o| o.output = Some(cbz.with_file_name("p2.kfx")));
    assert_eq!(p1, p2, "pinned runs must be byte-identical");
    let pin = |s: &str| s.to_string();
    assert_eq!(
        ids_of(&p1),
        (
            pin(PIN_CONTAINER_ID),
            pin(PIN_BOOK_ID),
            pin(PIN_ASIN),
            pin(PIN_ASIN)
        )
    );
}

/// Corruption deep in a page's scan data: only the CRC-32 check catches
/// it. The error names the entry and no output is left behind.
#[test]
fn corrupted_page_fails_with_entry_name_and_no_output() {
    let dir = workdir("corrupt");
    let cbz = dir.join("book.cbz");
    let jpg = encode_jpeg(&noise_page(400, 600, 6), 80);
    let mut entry = ZipEntry::new("page1.jpg", jpg.clone());
    entry.stored = true;
    write_cbz(&cbz, &[entry]);

    // flip bytes deep in the scan data, well past the headers
    let mut bytes = std::fs::read(&cbz).unwrap();
    let tail = &jpg[jpg.len() - 64..jpg.len() - 32];
    let pos = bytes
        .windows(tail.len())
        .position(|w| w == tail)
        .expect("stored payload must be findable");
    for b in &mut bytes[pos..pos + 16] {
        *b ^= 0x5A;
    }
    std::fs::write(&cbz, bytes).unwrap();

    let out = dir.join("book.kfx");
    let err = cli::convert(&opts(&cbz)).unwrap_err().to_string();
    assert!(
        err.contains("page1.jpg") && err.contains("CRC"),
        "error must name the entry and the CRC failure: {err}"
    );
    assert!(!out.exists(), "no partial output may remain");
}

#[test]
fn unreadable_archive_is_a_clean_error_with_no_output() {
    let dir = workdir("not-a-zip");
    for (name, bytes) in [
        (
            "truncated.cbz",
            &b"PK\x03\x04 this is not really a zip file"[..],
        ),
        ("garbage.cbz", &b"\x00\x01\x02\x03 not a zip at all"[..]),
    ] {
        let bad = dir.join(name);
        std::fs::write(&bad, bytes).unwrap();
        let err = cli::convert(&opts(&bad)).unwrap_err().to_string();
        assert!(!err.contains('\n'), "single-line message: {err:?}");
        assert!(!bad.with_extension("kfx").exists());
    }
}

/// An output path that is the input must be refused before anything is
/// created or the cleanup guard is armed — an earlier build truncated
/// and then deleted the input.
#[test]
fn output_equal_to_input_is_refused_and_input_survives() {
    let dir = workdir("self-overwrite");
    let cbz = dir.join("book.cbz");
    simple_cbz(&cbz, 1, 400, 600);
    let original = std::fs::read(&cbz).unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();

    let mut aliases = vec![
        cbz.clone(),                 // -o naming the input
        dir.join("sub/../book.cbz"), // a relative alias of it
    ];
    // a hardlink to the input: same inode, unrelated path
    #[cfg(unix)]
    {
        let hard = dir.join("hardlink.cbz");
        std::fs::hard_link(&cbz, &hard).unwrap();
        aliases.push(hard);
    }
    for alias in aliases {
        let mut o = opts(&cbz);
        o.output = Some(alias.clone());
        let err = cli::convert(&o).unwrap_err().to_string();
        assert!(!err.contains('\n'), "single-line message: {err:?}");
        assert!(err.contains("input"), "{alias:?}: {err}");
        assert_eq!(std::fs::read(&cbz).unwrap(), original, "{alias:?}");
    }

    // the default output colliding with the input (input named .kfx)
    let kfx_named = dir.join("book.kfx");
    std::fs::copy(&cbz, &kfx_named).unwrap();
    let err = cli::convert(&opts(&kfx_named)).unwrap_err().to_string();
    assert!(err.contains("input"), "{err}");
    assert_eq!(std::fs::read(&kfx_named).unwrap(), original);
}
