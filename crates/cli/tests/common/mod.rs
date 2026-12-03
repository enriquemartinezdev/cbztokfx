//! Shared fixture builders and gates for the conversion tests.

#![allow(dead_code)] // shared across multiple test binaries

use std::io::Write as _;
use std::path::{Path, PathBuf};

use image::{Rgb, RgbImage};
use zip::write::SimpleFileOptions;

/// Deterministic page with per-seed 8×8 block brightness (so different
/// seeds are visibly different) plus mild noise for realistic JPEG
/// entropy.
pub fn noise_page(w: u32, h: u32, seedling: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let cell = (x * 8 / w) + (y * 8 / h) * 8;
        let base = ((cell.wrapping_mul(37)).wrapping_add(seedling.wrapping_mul(101)) % 200) as u8;
        let n = x
            .wrapping_mul(31)
            .wrapping_add(y.wrapping_mul(17))
            .wrapping_mul(2654435761);
        let jitter = ((n >> 24) % 32) as u8;
        Rgb([
            base.saturating_add(jitter),
            base.saturating_add(jitter / 2),
            base.saturating_add(jitter / 3),
        ])
    })
}

pub fn encode_jpeg(img: &RgbImage, quality: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, quality);
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    enc.encode(
        img.as_raw(),
        img.width() as u16,
        img.height() as u16,
        jpeg_encoder::ColorType::Rgb,
    )
    .unwrap();
    out
}

/// JPEG with genuine restart markers (DRI + RSTn in scan data).
pub fn encode_jpeg_with_dri(img: &RgbImage, quality: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, quality);
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    enc.set_restart_interval(4);
    enc.encode(
        img.as_raw(),
        img.width() as u16,
        img.height() as u16,
        jpeg_encoder::ColorType::Rgb,
    )
    .unwrap();
    out
}

/// Grayscale (1-component) JPEG.
pub fn encode_gray_jpeg(w: u32, h: u32, quality: u8) -> Vec<u8> {
    let img = image::GrayImage::from_fn(w, h, |x, y| image::Luma([((x + y) % 251) as u8]));
    let mut out = Vec::new();
    let enc = jpeg_encoder::Encoder::new(&mut out, quality);
    enc.encode(
        img.as_raw(),
        w as u16,
        h as u16,
        jpeg_encoder::ColorType::Luma,
    )
    .unwrap();
    out
}

/// Remove the JFIF APP0 segment from a JPEG (stripped-APP0 fixture).
pub fn strip_app0(jpeg: &[u8]) -> Vec<u8> {
    assert_eq!(&jpeg[0..2], &[0xFF, 0xD8]);
    assert_eq!(&jpeg[2..4], &[0xFF, 0xE0], "fixture expects APP0 first");
    let seg_len = u16::from_be_bytes([jpeg[4], jpeg[5]]) as usize;
    let mut out = jpeg[0..2].to_vec();
    out.extend_from_slice(&jpeg[2 + 2 + seg_len..]);
    out
}

/// Insert an APP1/Exif segment (optionally containing FF D0-D7 byte
/// pairs, which are not restart markers) before everything else.
pub fn make_exif_first(jpeg: &[u8], rst_bytes_in_payload: bool) -> Vec<u8> {
    let stripped = strip_app0(jpeg);
    let mut payload = b"Exif\0\0MM\0\x2A\0\0\0\x08".to_vec();
    if rst_bytes_in_payload {
        payload.extend_from_slice(&[0x01, 0xFF, 0xD5, 0x22, 0xFF, 0xD0, 0x99]);
    }
    let mut out = stripped[0..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(&stripped[2..]);
    out
}

pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
    pub stored: bool,
}

impl ZipEntry {
    pub fn new(name: &str, data: Vec<u8>) -> Self {
        ZipEntry {
            name: name.into(),
            data,
            stored: false,
        }
    }
}

/// Build a CBZ at `path` from entries.
pub fn write_cbz(path: &Path, entries: &[ZipEntry]) {
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    for e in entries {
        let o = SimpleFileOptions::default();
        let o = if e.stored {
            o.compression_method(zip::CompressionMethod::Stored)
        } else {
            o.compression_method(zip::CompressionMethod::Deflated)
        };
        z.start_file(&e.name, o).unwrap();
        z.write_all(&e.data).unwrap();
    }
    z.finish().unwrap();
}

/// Simple N-page portrait CBZ of JPEGs.
pub fn simple_cbz(path: &Path, n: usize, w: u32, h: u32) -> Vec<Vec<u8>> {
    let mut jpegs = Vec::new();
    let entries: Vec<ZipEntry> = (0..n)
        .map(|i| {
            let jpg = encode_jpeg(&noise_page(w, h, i as u32), 80);
            jpegs.push(jpg.clone());
            ZipEntry::new(&format!("p{:03}.jpg", i + 1), jpg)
        })
        .collect();
    write_cbz(path, &entries);
    jpegs
}

pub fn workdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("cbztokfx-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The raw container conventions (`kfxread::container`), with this
/// build's generator strings.
pub fn assert_raw_checks(kfx: &Path) {
    let data = std::fs::read(kfx).unwrap();
    kfxread::container::assert_conventions(
        &data,
        cli::convert::APPLICATION_VERSION,
        cli::convert::PACKAGE_VERSION,
    );
}

/// Every `external_resource` declares the format and size of the bytes
/// actually stored for it, every raw media is claimed by exactly one
/// resource, and the book has `expected_pages` page images. The book's
/// structure is tested in `book`; this is the one thing only a real
/// conversion can show — that the converter bound each description to
/// the right bytes.
pub fn assert_media(kfx: &Path, expected_pages: usize) {
    use ion::syms;
    use kfxread::{parse_top_level, RawValue};

    let data = std::fs::read(kfx).unwrap();
    let parsed = kfxread::container::parse(&data).unwrap();
    let payload = |e| kfxread::container::entity_payload(&data, &parsed, e).unwrap();
    let of_type = |t: ion::Sid| parsed.entries.iter().filter(move |e| e.type_sid == t);

    let mut claimed: Vec<String> = Vec::new();
    let mut pages = 0;
    for e in of_type(syms::EXTERNAL_RESOURCE) {
        let name = parsed.sym_or_id(e.id_sid);
        let res = parse_top_level(payload(e)).unwrap();
        let int = |f| res.field(f).and_then(RawValue::as_int).unwrap();
        let declared = (int(syms::RESOURCE_WIDTH), int(syms::RESOURCE_HEIGHT));
        let location = res
            .field(syms::LOCATION)
            .and_then(RawValue::as_str)
            .unwrap();
        let media = of_type(syms::BC_RAW_MEDIA)
            .find(|m| parsed.local_name(m.id_sid) == Some(location))
            .unwrap_or_else(|| panic!("{name}: location {location:?} is not raw media"));
        let bytes = payload(media);

        let format = res.field(syms::FORMAT).and_then(RawValue::as_sym).unwrap();
        let mime = res.field(syms::MIME).and_then(RawValue::as_str).unwrap();
        let stored = if format == syms::JPG {
            assert_eq!(mime, "image/jpg", "{name}");
            let info = imaging::jpeg::parse_info(bytes).unwrap();
            (info.width, info.height)
        } else {
            assert_eq!(format, syms::PNG, "{name}: unexpected format");
            assert_eq!(mime, "image/png", "{name}");
            imaging::pipeline::dims(bytes, imaging::pipeline::SrcFormat::Png).unwrap()
        };
        assert_eq!(
            declared,
            (stored.0 as i64, stored.1 as i64),
            "{name}: declared size vs the stored bytes of {location}"
        );
        claimed.push(location.to_string());
        if !name.ends_with("-thumb") {
            pages += 1;
        }
    }
    let mut stored: Vec<String> = of_type(syms::BC_RAW_MEDIA)
        .map(|m| parsed.sym_or_id(m.id_sid))
        .collect();
    claimed.sort();
    stored.sort();
    assert_eq!(claimed, stored, "each raw media claimed exactly once");
    assert_eq!(pages, expected_pages, "page images in {kfx:?}");
}

/// Output golden: the readable dump of the converted book
/// (`kfxread::dump`) must equal the one committed as
/// `crates/cli/tests/goldens/<name>.txt`. The dump shows every fragment
/// and a digest of every stored image, so a change to the output shows
/// up in review as a diff of that file. Golden cases must pin all three
/// ids (the corpus `opts()` helper does). After a deliberate change,
/// regenerate with `UPDATE_GOLDENS=1 cargo test -p cli` and commit the
/// diff. A missing golden fails.
pub fn assert_golden(kfx: &Path, name: &str) {
    let golden = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/goldens")
        .join(format!("{name}.txt"));
    let actual = kfxread::dump::dump_container(&std::fs::read(kfx).unwrap());

    if std::env::var_os("UPDATE_GOLDENS").is_some() {
        std::fs::write(&golden, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&golden).unwrap_or_else(|e| {
        panic!("golden {golden:?} missing ({e}): generate with UPDATE_GOLDENS=1 cargo test -p cli")
    });
    if expected != actual {
        let line = expected
            .lines()
            .zip(actual.lines())
            .position(|(e, a)| e != a)
            .unwrap_or(expected.lines().count().min(actual.lines().count()));
        let show = |text: &str| text.lines().nth(line).unwrap_or("<end>").to_string();
        panic!(
            "output of {name} changed at line {}:\n  golden: {}\n  actual: {}\n\
             if intended, regenerate with UPDATE_GOLDENS=1 cargo test -p cli and review the diff",
            line + 1,
            show(&expected),
            show(&actual)
        );
    }
}
