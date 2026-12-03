//! The two-pass streaming conversion.
//!
//! Pass 1 reads each page once for metadata only (dimensions, format,
//! JFIF classification, restart markers) — one page in memory at a
//! time. Pass 2 streams every
//! entity exactly once through the container writer's SHA-1-teeing sink;
//! raw media is read lazily from the archive and pushed through its
//! transform (cover JFIF splice / re-encode) straight into the sink.

use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{anyhow, bail, Result};

use book::layout::{plan, PageDims, PlanOpts};
use book::{BookMeta, BuildOpts, CdeContentType, EntityContent, MediaRef, PageInfo, StoredFormat};
use cbz::select::Page;
use cbz::{Archive, ENTRY_SIZE_CAP};
use imaging::jpeg::ensure_jfif;
use imaging::pipeline::{
    decode, dims, downscale_dims, encode_jpeg, flatten_to_rgb, guard_dims, resize, sniff,
    thumb_dims, SrcFormat,
};
use kfxc::{Dependencies, Entity, Payload, WriteOpts};

use crate::Options;

/// Generator identity: `file_creator` / `creator_version` in
/// `kindle_audit_metadata` (docs/book.md) and the two trailer version
/// strings (docs/container.md "Generator trailer").
pub const FILE_CREATOR: &str = "cbztokfx";
pub const CREATOR_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APPLICATION_VERSION: &str = concat!("cbztokfx-", env!("CARGO_PKG_VERSION"));
pub const PACKAGE_VERSION: &str = APPLICATION_VERSION;

#[derive(Debug)]
pub struct Report {
    pub output: PathBuf,
    pub pages: usize,
    pub sections: usize,
    pub warnings: Vec<String>,
    pub output_len: u64,
}

/// What pass 2 does to one page's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transform {
    /// JPEG passthrough; the cover gets the guaranteed-JFIF splice.
    Passthrough,
    /// Store source bytes verbatim (`--keep-formats` PNG only).
    Verbatim,
    /// Decode → (optional resize) → JPEG encode.
    Reencode { width: u32, height: u32 },
}

struct PageScan {
    entry_index: usize,
    path: String,
    format: SrcFormat,
    src_w: u32,
    src_h: u32,
    /// Segment-aware restart detection (JPEG only).
    has_rst: bool,
    transform: Transform,
    stored: StoredFormat,
}

fn page_err(index: usize, path: &str, msg: impl std::fmt::Display) -> anyhow::Error {
    anyhow!("page {index} ({path:?}): {msg}")
}

/// Convert one CBZ to a KFX file per `opts`.
pub fn convert(opts: &Options) -> Result<Report> {
    let mut warnings: Vec<String> = Vec::new();

    let output = opts
        .output
        .clone()
        .unwrap_or_else(|| opts.input.with_extension("kfx"));

    // Refuse to write over the input: creating the output truncates it
    // in place (and the failure-cleanup guard would then delete it).
    // Identity, not path text: symlinked/relative aliases and, on Unix,
    // hardlinks all count. If the output does not exist yet it cannot
    // be the input.
    if is_same_file(&opts.input, &output) {
        bail!(
            "output path {:?} is the input file; choose a different output (-o)",
            output
        );
    }

    let file =
        File::open(&opts.input).map_err(|e| anyhow!("cannot open input {:?}: {e}", opts.input))?;
    let mut archive = Archive::open(file).map_err(|e| anyhow!("{:?}: {e}", opts.input))?;
    let entries = archive
        .entries()
        .map_err(|e| anyhow!("{:?}: {e}", opts.input))?;

    let (pages, select_warnings) = cbz::select::select_pages(&entries);
    warnings.extend(select_warnings);
    if pages.is_empty() {
        bail!("{:?}: no page images found in archive", opts.input);
    }

    // ComicInfo.xml (malformed metadata degrades to a warning)
    let comicinfo = match cbz::comicinfo::find_comicinfo(&entries) {
        Some(idx) => match archive
            .read_entry(idx, ENTRY_SIZE_CAP)
            .map_err(anyhow::Error::from)
            .and_then(|b| cbz::comicinfo::parse(&b).map_err(Into::into))
        {
            Ok(ci) => Some(ci),
            Err(e) => {
                warnings.push(format!("ignoring ComicInfo.xml: {e}"));
                None
            }
        },
        None => None,
    };

    // ---- pass 1: metadata only, one page in memory at a time ----
    let mut scans: Vec<PageScan> = Vec::with_capacity(pages.len());
    for (i, page) in pages.iter().enumerate() {
        let scan = scan_page(&mut archive, i, page, opts)?;
        scans.push(scan);
    }

    // restart-marker feature: segment-aware truth over STORED jpegs
    let rst_feature = scans
        .iter()
        .any(|s| s.transform == Transform::Passthrough && s.has_rst);

    // ---- plan ----
    let dims_list: Vec<PageDims> = scans
        .iter()
        .map(|s| PageDims {
            width: s.src_w,
            height: s.src_h,
        })
        .collect();
    let sections = plan(
        &dims_list,
        PlanOpts {
            pair_all: opts.pair_all,
            no_spreads: opts.no_spreads,
        },
    );

    // ---- ids + metadata ----
    // Fresh OS randomness per unpinned id, one draw each (docs/book.md
    // "Book identifiers").
    let container_id = match &opts.container_id {
        Some(id) => id.clone(),
        None => book::ids::container_id(&random_bytes()?),
    };
    let book_id = match &opts.book_id {
        Some(id) => id.clone(),
        None => book::ids::book_id(&random_bytes()?),
    };
    let asin = match &opts.asin {
        Some(id) => id.clone(),
        None => book::ids::asin(&random_bytes()?),
    };

    let ci = comicinfo.as_ref();
    let stem = opts
        .input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".into());
    let meta = BookMeta {
        title: opts
            .title
            .clone()
            .or_else(|| ci.and_then(|c| c.title.clone()))
            .or_else(|| ci.and_then(|c| c.series.clone()))
            .unwrap_or(stem),
        author: opts
            .author
            .clone()
            .or_else(|| ci.and_then(|c| c.writer.clone())),
        publisher: opts
            .publisher
            .clone()
            .or_else(|| ci.and_then(|c| c.publisher.clone())),
        language: opts
            .language
            .clone()
            .or_else(|| ci.and_then(|c| c.language_iso.clone()))
            .unwrap_or_else(|| "en".into()),
        issue_date: opts
            .issue_date
            .clone()
            .or_else(|| ci.and_then(|c| c.issue_date())),
        asin,
        book_id,
        container_id: container_id.clone(),
        cde_content_type: if opts.ebok {
            CdeContentType::Ebok
        } else {
            CdeContentType::Pdoc
        },
        file_creator: FILE_CREATOR.into(),
        creator_version: CREATOR_VERSION.into(),
    };

    // direction: RTL default; explicit non-RTL Manga values suggest LTR
    let rtl = if opts.ltr {
        false
    } else {
        match ci.and_then(|c| c.manga.as_deref()) {
            Some("YesAndRightToLeft") | None => true,
            Some(_) => false,
        }
    };

    // ---- build fragments ----
    let page_infos: Vec<PageInfo> = scans
        .iter()
        .map(|s| {
            let (w, h) = match s.transform {
                Transform::Reencode { width, height } => (width, height),
                _ => (s.src_w, s.src_h),
            };
            PageInfo {
                width: w,
                height: h,
                format: s.stored,
                thumb: opts.thumbnails.then(|| thumb_dims(s.src_w, s.src_h)),
            }
        })
        .collect();

    let built = book::build(
        &sections,
        &page_infos,
        &meta,
        &BuildOpts {
            rtl,
            rst_marker_present: rst_feature,
            publisher_panels: opts.publisher_panels,
        },
    );

    // ---- pass 2: bind media and stream the container ----
    let archive = Rc::new(RefCell::new(archive));
    let quality = opts.quality.clamp(1, 100);
    let mut entities: Vec<Entity> = Vec::with_capacity(built.entities.len());
    for be in built.entities {
        let payload = match be.content {
            EntityContent::Ion(v) => Payload::Ion(v),
            EntityContent::Media(mref) => {
                let (pi, is_thumb) = match mref {
                    MediaRef::Page(i) => (i, false),
                    MediaRef::Thumb(i) => (i, true),
                };
                let archive = Rc::clone(&archive);
                let entry_index = scans[pi].entry_index;
                let path = scans[pi].path.clone();
                let format = scans[pi].format;
                let transform = scans[pi].transform;
                let (tw, th) = thumb_dims(scans[pi].src_w, scans[pi].src_h);
                Payload::Raw(Box::new(move |w: &mut dyn Write| {
                    let to_io =
                        |e: String| std::io::Error::other(format!("page {pi} ({path:?}): {e}"));
                    let bytes = archive
                        .borrow_mut()
                        .read_entry(entry_index, ENTRY_SIZE_CAP)
                        .map_err(|e| to_io(e.to_string()))?;
                    if is_thumb {
                        // fresh decode of the SOURCE page, 4:2:0, no DRI
                        let img = decode(&bytes, format).map_err(|e| to_io(e.to_string()))?;
                        let rgb = resize(&flatten_to_rgb(&img), tw, th);
                        let jpg = encode_jpeg(&rgb, quality).map_err(|e| to_io(e.to_string()))?;
                        w.write_all(&jpg)?;
                        return Ok(jpg.len() as u64);
                    }
                    match transform {
                        // only the cover gets the JFIF splice; interior
                        // JPEGs are stored byte for byte
                        Transform::Passthrough if pi == 0 => {
                            let fixed = ensure_jfif(&bytes).map_err(|e| to_io(e.to_string()))?;
                            w.write_all(&fixed)?;
                            Ok(fixed.len() as u64)
                        }
                        Transform::Passthrough | Transform::Verbatim => {
                            w.write_all(&bytes)?;
                            Ok(bytes.len() as u64)
                        }
                        Transform::Reencode { width, height } => {
                            let img = decode(&bytes, format).map_err(|e| to_io(e.to_string()))?;
                            let mut rgb = flatten_to_rgb(&img);
                            if (rgb.width(), rgb.height()) != (width, height) {
                                rgb = resize(&rgb, width, height);
                            }
                            let jpg =
                                encode_jpeg(&rgb, quality).map_err(|e| to_io(e.to_string()))?;
                            w.write_all(&jpg)?;
                            Ok(jpg.len() as u64)
                        }
                    }
                }))
            }
        };
        entities.push(Entity {
            id: be.id,
            fragment_type: be.fragment_type,
            payload,
        });
    }

    let deps = Dependencies(built.deps);
    let write_opts = WriteOpts {
        container_id,
        application_version: APPLICATION_VERSION.into(),
        package_version: PACKAGE_VERSION.into(),
    };

    // remove a partially written output on any failure
    let mut guard = CleanupGuard {
        path: output.clone(),
        armed: true,
    };
    let sink =
        File::create(&output).map_err(|e| anyhow!("cannot create output {:?}: {e}", output))?;
    let summary =
        kfxc::write_container(entities, &deps, &write_opts, sink).map_err(|e| anyhow!("{e}"))?;
    guard.armed = false;

    Ok(Report {
        output,
        pages: scans.len(),
        sections: sections.len(),
        warnings,
        output_len: summary.total_len,
    })
}

/// Pass-1 scan of one page: read (CRC-verified), classify, measure.
fn scan_page<R: Read + std::io::Seek>(
    archive: &mut Archive<R>,
    index: usize,
    page: &Page,
    opts: &Options,
) -> Result<PageScan> {
    let bytes = archive
        .read_entry(page.meta.index, ENTRY_SIZE_CAP)
        .map_err(|e| page_err(index, &page.path, e))?;
    let format = sniff(&bytes)
        .ok_or_else(|| page_err(index, &page.path, "not a recognized image format"))?;

    let (src_w, src_h, has_rst) = match format {
        SrcFormat::Jpeg => {
            let info =
                imaging::jpeg::parse_info(&bytes).map_err(|e| page_err(index, &page.path, e))?;
            (info.width, info.height, info.has_rst)
        }
        _ => {
            let (w, h) = dims(&bytes, format).map_err(|e| page_err(index, &page.path, e))?;
            (w, h, false)
        }
    };
    guard_dims(src_w, src_h).map_err(|e| page_err(index, &page.path, e))?;
    if src_w == 0 || src_h == 0 {
        return Err(page_err(index, &page.path, "zero-sized image"));
    }

    let needs_downscale = opts.downscale && src_h > opts.target_height;
    let (transform, stored) = match (format, needs_downscale) {
        (SrcFormat::Jpeg, false) => (Transform::Passthrough, StoredFormat::Jpeg),
        (SrcFormat::Png, false) if opts.keep_formats => (Transform::Verbatim, StoredFormat::Png),
        _ => {
            let (w, h) = if needs_downscale {
                downscale_dims(src_w, src_h, opts.target_height)
            } else {
                (src_w, src_h)
            };
            (
                Transform::Reencode {
                    width: w,
                    height: h,
                },
                StoredFormat::Jpeg,
            )
        }
    };

    Ok(PageScan {
        entry_index: page.meta.index,
        path: page.path.clone(),
        format,
        src_w,
        src_h,
        has_rst,
        transform,
        stored,
    })
}

/// Best-effort "do these paths name the same file". On Unix, (device,
/// inode) identity — which also equates hardlinks; elsewhere,
/// canonicalized path equality (symlinks/relative aliases only).
/// Nonexistent paths never match.
fn is_same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(ma), Ok(mb)) => ma.dev() == mb.dev() && ma.ino() == mb.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
    }
}

/// N bytes of OS randomness — id generation is the pipeline's only
/// randomness consumer.
fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b)
        .map_err(|e| anyhow!("cannot draw OS randomness for id generation: {e}"))?;
    Ok(b)
}

struct CleanupGuard {
    path: PathBuf,
    armed: bool,
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
