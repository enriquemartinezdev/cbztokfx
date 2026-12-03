//! Fragment builder: consumes the layout plan + page metadata, returns
//! entity descriptions + dependency edges. docs/book.md describes each
//! fragment.

use ion::syms;
use ion::value::{Sid, Value};

use crate::ids::base32;
use crate::layout::Section;

/// Stored (post-transform) metadata for one page.
#[derive(Clone, Copy, Debug)]
pub struct PageInfo {
    pub width: u32,
    pub height: u32,
    pub format: StoredFormat,
    /// Thumbnail stored dims, when thumbnails are enabled.
    pub thumb: Option<(u32, u32)>,
}

/// Stored image format. Non-JPEG only occurs under `--keep-formats`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredFormat {
    Jpeg,
    Png,
}

impl StoredFormat {
    fn symbol(self) -> Sid {
        match self {
            StoredFormat::Jpeg => syms::JPG,
            StoredFormat::Png => syms::PNG,
        }
    }

    fn mime(self) -> &'static str {
        match self {
            StoredFormat::Jpeg => "image/jpg",
            StoredFormat::Png => "image/png",
        }
    }
}

/// `cde_content_type` for kindle_title_metadata: PDOC marks a personal
/// document (the sideload default), EBOK a Kindle Store book.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CdeContentType {
    #[default]
    Pdoc,
    Ebok,
}

impl CdeContentType {
    pub fn as_str(self) -> &'static str {
        match self {
            CdeContentType::Pdoc => "PDOC",
            CdeContentType::Ebok => "EBOK",
        }
    }
}

pub struct BookMeta {
    pub title: String,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub language: String,
    pub issue_date: Option<String>,
    /// Emitted as both `ASIN` and `content_id`.
    pub asin: String,
    pub book_id: String,
    pub container_id: String,
    pub cde_content_type: CdeContentType,
    pub file_creator: String,
    pub creator_version: String,
}

#[derive(Default)]
pub struct BuildOpts {
    pub rtl: bool,
    /// Any stored JPEG carries genuine restart markers (segment-aware
    /// detection) — emits `yj_jpg_rst_marker_present`.
    pub rst_marker_present: bool,
    /// `--publisher-panels`: declare the `yj_publisher_panels`
    /// feature/capability pair instead of writing `virtual_panel:
    /// enabled` on templates. Publisher panels are ones the book
    /// supplies; none are written, so this only declares them.
    pub publisher_panels: bool,
}

/// Reference to media the CLI binds to a source at write time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaRef {
    Page(usize),
    Thumb(usize),
}

pub enum EntityContent {
    Ion(Value),
    Media(MediaRef),
}

pub struct BookEntity {
    pub id: Option<String>,
    pub fragment_type: Sid,
    pub content: EntityContent,
}

impl BookEntity {
    fn ion(id: Option<String>, fragment_type: Sid, value: Value) -> Self {
        BookEntity {
            id,
            fragment_type,
            content: EntityContent::Ion(value),
        }
    }
}

pub struct BuiltBook {
    pub entities: Vec<BookEntity>,
    pub deps: Vec<(String, Vec<String>)>,
}

/// The one counter behind every entity name and element id. Nothing
/// reads meaning into a value: names only have to be unique, eids
/// unique and non-zero, and `document_data`'s `max_id` has to exceed
/// every eid.
struct Ids(u64);

impl Ids {
    fn next(&mut self) -> u64 {
        let v = self.0;
        self.0 += 1;
        v
    }

    fn eid(&mut self) -> i64 {
        self.next() as i64
    }

    fn name(&mut self, prefix: &str) -> String {
        format!("{prefix}{}", base32(self.next()))
    }
}

/// An `external_resource` payload, for a page or for a thumbnail.
/// `thumbnail` names the page's thumbnail resource, when it has one.
fn resource(
    name: &str,
    format: StoredFormat,
    media: &str,
    width: u32,
    height: u32,
    thumbnail: Option<&str>,
) -> Value {
    let mut fields = vec![
        (syms::FORMAT, Value::Sym(format.symbol())),
        (syms::MIME, Value::str(format.mime())),
        (syms::LOCATION, Value::str(media)),
        (syms::RESOURCE_WIDTH, Value::Int(width as i64)),
        (syms::RESOURCE_HEIGHT, Value::Int(height as i64)),
        (syms::RESOURCE_NAME, Value::local_sym(name)),
    ];
    if let Some(t) = thumbnail {
        fields.push((syms::THUMBNAILS, Value::local_sym(t)));
    }
    Value::Struct(fields)
}

fn image_node(img_eid: i64, page: &PageInfo, ename: &str) -> Value {
    Value::Struct(vec![
        (syms::ID, Value::Int(img_eid)),
        (syms::WIDTH, Value::Int(page.width as i64)),
        (syms::HEIGHT, Value::Int(page.height as i64)),
        (syms::SIZING_BOUNDS, Value::Sym(syms::CONTENT_BOUNDS)),
        (syms::TYPE, Value::Sym(syms::IMAGE)),
        (syms::RESOURCE_NAME, Value::local_sym(ename.to_string())),
    ])
}

fn feature_entry(namespace: &str, key: &str, major: i64) -> Value {
    Value::Struct(vec![
        (syms::NAMESPACE, Value::str(namespace)),
        (syms::KEY, Value::str(key)),
        (
            syms::VERSION_INFO,
            Value::Struct(vec![(
                syms::VERSION,
                Value::Struct(vec![
                    (syms::MAJOR_VERSION, Value::Int(major)),
                    (syms::MINOR_VERSION, Value::Int(0)),
                ]),
            )]),
        ),
    ])
}

fn meta_entry(key: &str, value: Value) -> Value {
    Value::Struct(vec![(syms::KEY, Value::str(key)), (syms::VALUE, value)])
}

fn category(name: &str, entries: Vec<Value>) -> Value {
    Value::Struct(vec![
        (syms::CATEGORY, Value::str(name)),
        (syms::METADATA, Value::List(entries)),
    ])
}

fn position(eid: i64) -> Value {
    Value::Struct(vec![
        (syms::ID, Value::Int(eid)),
        (syms::OFFSET, Value::Int(0)),
    ])
}

fn nav_container(nav_type: Sid, name: &str, entries: Vec<Value>) -> BookEntity {
    BookEntity::ion(
        Some(name.to_string()),
        syms::NAV_CONTAINER,
        Value::Struct(vec![
            (syms::NAV_TYPE, Value::Sym(nav_type)),
            (syms::NAV_CONTAINER_NAME, Value::local_sym(name)),
            (syms::ENTRIES, Value::List(entries)),
        ]),
    )
}

/// Build all fragments for the planned book.
///
/// One pass over the sections draws every name and eid as it is needed
/// and collects what the book-wide fragments list. The container writer
/// stores entities by fragment type and keeps this order only inside a
/// type, so the order across types here is free.
pub fn build(
    sections: &[Section],
    pages: &[PageInfo],
    meta: &BookMeta,
    opts: &BuildOpts,
) -> BuiltBook {
    assert!(
        matches!(sections.first(), Some(Section::Single(_))),
        "first section must be a single-page cover"
    );
    assert_eq!(
        sections.iter().map(|s| s.pages().count()).sum::<usize>(),
        pages.len(),
        "plan must cover every page exactly once"
    );
    let has_spreads = sections.iter().any(|s| matches!(s, Section::Spread(..)));
    let has_thumbs = pages.iter().any(|p| p.thumb.is_some());

    // The first value, 0, goes to the cover section's name, so no eid
    // is 0, the `position_id_map` terminator.
    let mut ids = Ids(0);
    let mut entities: Vec<BookEntity> = Vec::new();
    let mut section_deps: Vec<(String, Vec<String>)> = Vec::new();
    let mut resource_deps: Vec<(String, Vec<String>)> = Vec::new();

    let mut section_names: Vec<Value> = Vec::new();
    let mut position_map: Vec<Value> = Vec::new();
    // every eid, in reading order
    let mut all_eids: Vec<i64> = Vec::new();
    // one location per page: the cover at its section template, a page
    // shown alone at its image, a spread page at its page container
    let mut locations: Vec<Value> = Vec::new();
    let mut page_list: Vec<Value> = Vec::new();
    let mut cover: Option<(i64, String)> = None;

    for (si, s) in sections.iter().enumerate() {
        let section = ids.name("c");
        let story = ids.name("l");
        let tmpl_eid = ids.eid();
        let spread = matches!(s, Section::Spread(..));

        let mut eids = vec![tmpl_eid];
        let mut content: Vec<Value> = Vec::new();
        let mut section_resources: Vec<String> = Vec::new();

        for p in s.pages() {
            let page = &pages[p];
            let container_eid = spread.then(|| ids.eid());
            let img_eid = ids.eid();
            let ename = ids.name("e");
            let media = ids.name("resource/rsrc");

            eids.extend(container_eid);
            eids.push(img_eid);
            locations.push(position(if si == 0 {
                tmpl_eid
            } else {
                container_eid.unwrap_or(img_eid)
            }));
            page_list.push(Value::Struct(vec![
                (
                    syms::REPRESENTATION,
                    Value::Struct(vec![(
                        syms::LABEL,
                        Value::str((page_list.len() + 1).to_string()),
                    )]),
                ),
                (syms::TARGET_POSITION, position(img_eid)),
            ]));
            if si == 0 {
                cover = Some((tmpl_eid, ename.clone()));
            }

            let image = image_node(img_eid, page, &ename);
            content.push(match container_eid {
                None => image,
                Some(c) => Value::Struct(vec![
                    (syms::ID, Value::Int(c)),
                    (syms::FIXED_WIDTH, Value::Int(page.width as i64)),
                    (syms::FIXED_HEIGHT, Value::Int(page.height as i64)),
                    (syms::LAYOUT, Value::Sym(syms::SCALE_FIT)),
                    (syms::FLOAT, Value::Sym(syms::CENTER)),
                    (syms::TYPE, Value::Sym(syms::CONTAINER)),
                    (syms::CONTENT_LIST, Value::List(vec![image])),
                ]),
            });

            // resources and raw media; a page's thumbnail comes before
            // the page
            let thumb_name = page.thumb.map(|(tw, th)| {
                let tname = format!("{ename}-thumb");
                let tmedia = ids.name("resource/rsrc");
                entities.push(BookEntity::ion(
                    Some(tname.clone()),
                    syms::EXTERNAL_RESOURCE,
                    resource(&tname, StoredFormat::Jpeg, &tmedia, tw, th, None),
                ));
                resource_deps.push((tname.clone(), vec![tmedia.clone()]));
                entities.push(BookEntity {
                    id: Some(tmedia),
                    fragment_type: syms::BC_RAW_MEDIA,
                    content: EntityContent::Media(MediaRef::Thumb(p)),
                });
                section_resources.push(tname.clone());
                tname
            });
            entities.push(BookEntity::ion(
                Some(ename.clone()),
                syms::EXTERNAL_RESOURCE,
                resource(
                    &ename,
                    page.format,
                    &media,
                    page.width,
                    page.height,
                    thumb_name.as_deref(),
                ),
            ));
            resource_deps.push((ename.clone(), vec![media.clone()]));
            entities.push(BookEntity {
                id: Some(media),
                fragment_type: syms::BC_RAW_MEDIA,
                content: EntityContent::Media(MediaRef::Page(p)),
            });
            section_resources.push(ename);
        }

        let mut tmpl = vec![
            (syms::ID, Value::Int(tmpl_eid)),
            (syms::STORY_NAME, Value::local_sym(story.clone())),
        ];
        match *s {
            Section::Single(p) => tmpl.extend([
                (syms::FIXED_WIDTH, Value::Int(pages[p].width as i64)),
                (syms::FIXED_HEIGHT, Value::Int(pages[p].height as i64)),
                (syms::LAYOUT, Value::Sym(syms::SCALE_FIT)),
                (syms::FLOAT, Value::Sym(syms::CENTER)),
            ]),
            Section::Spread(..) => tmpl.push((syms::LAYOUT, Value::Sym(syms::PAGE_SPREAD))),
        }
        tmpl.push((syms::TYPE, Value::Sym(syms::CONTAINER)));
        if !opts.publisher_panels {
            tmpl.push((syms::VIRTUAL_PANEL, Value::Sym(syms::ENABLED)));
        }
        entities.push(BookEntity::ion(
            Some(section.clone()),
            syms::SECTION,
            Value::Struct(vec![
                (syms::SECTION_NAME, Value::local_sym(section.clone())),
                (syms::PAGE_TEMPLATES, Value::List(vec![Value::Struct(tmpl)])),
            ]),
        ));
        entities.push(BookEntity::ion(
            Some(story.clone()),
            syms::STORYLINE,
            Value::Struct(vec![
                (syms::STORY_NAME, Value::local_sym(story)),
                (syms::CONTENT_LIST, Value::List(content)),
            ]),
        ));

        section_names.push(Value::local_sym(section.clone()));
        position_map.push(Value::Struct(vec![
            (syms::SECTION_NAME, Value::local_sym(section.clone())),
            (
                syms::CONTAINS,
                Value::List(eids.iter().copied().map(Value::Int).collect()),
            ),
        ]));
        all_eids.extend(eids);
        section_deps.push((section, section_resources));
    }

    let (cover_eid, cover_ename) = cover.expect("the cover section has a page");
    let landmarks_name = ids.name("n");
    let page_list_name = ids.name("n");
    let max_id = ids.0 as i64;

    let reading_orders = Value::List(vec![Value::Struct(vec![
        (syms::READING_ORDER_NAME, Value::Sym(syms::DEFAULT)),
        (syms::SECTIONS, Value::List(section_names)),
    ])]);
    let once = |fragment_type: Sid, value: Value| BookEntity::ion(None, fragment_type, value);

    // content_features
    let yj = "com.amazon.yjconversion";
    let mut features = vec![
        feature_entry("SDK.Marker", "CanonicalFormat", 2),
        feature_entry(yj, "yj_non_pdf_fixed_layout", 2),
    ];
    if opts.publisher_panels {
        features.push(feature_entry(yj, "yj_publisher_panels", 2));
    }
    if has_spreads {
        features.push(feature_entry(yj, "yj_double_page_spread", 1));
    }
    if has_thumbs {
        features.push(feature_entry(yj, "yj_thumbnails_present", 1));
    }
    if opts.rst_marker_present {
        features.push(feature_entry(yj, "yj_jpg_rst_marker_present", 1));
    }
    entities.push(once(
        syms::CONTENT_FEATURES,
        Value::Struct(vec![(syms::FEATURES, Value::List(features))]),
    ));

    // book_metadata: the keys every book has, then the optional ones
    let mut title_md = vec![
        meta_entry("book_id", Value::str(meta.book_id.clone())),
        meta_entry("cover_image", Value::str(cover_ename)),
        meta_entry("language", Value::str(meta.language.clone())),
        meta_entry("content_id", Value::str(meta.asin.clone())),
        meta_entry(
            "cde_content_type",
            Value::str(meta.cde_content_type.as_str()),
        ),
        meta_entry("ASIN", Value::str(meta.asin.clone())),
        meta_entry("title", Value::str(meta.title.clone())),
        meta_entry("asset_id", Value::str(meta.container_id.clone())),
    ];
    for (key, value) in [
        ("author", &meta.author),
        ("publisher", &meta.publisher),
        ("issue_date", &meta.issue_date),
    ] {
        if let Some(v) = value {
            title_md.push(meta_entry(key, Value::str(v.clone())));
        }
    }
    let audit_md = vec![
        meta_entry("file_creator", Value::str(meta.file_creator.clone())),
        meta_entry("creator_version", Value::str(meta.creator_version.clone())),
    ];
    let mut cap_md = vec![meta_entry("yj_fixed_layout", Value::Int(1))];
    if has_spreads {
        cap_md.push(meta_entry("yj_double_page_spread", Value::Int(1)));
    }
    if opts.publisher_panels {
        cap_md.push(meta_entry("yj_publisher_panels", Value::Int(1)));
    }
    entities.push(once(
        syms::BOOK_METADATA,
        Value::Struct(vec![(
            syms::CATEGORISED_METADATA,
            Value::List(vec![
                category("kindle_title_metadata", title_md),
                category("kindle_audit_metadata", audit_md),
                category("kindle_capability_metadata", cap_md),
            ]),
        )]),
    ));

    // metadata ($258) and document_data carry the same reading order
    entities.push(once(
        syms::METADATA,
        Value::Struct(vec![(syms::READING_ORDERS, reading_orders.clone())]),
    ));
    entities.push(once(
        syms::DOCUMENT_DATA,
        Value::Struct(vec![
            (
                syms::DIRECTION,
                Value::Sym(if opts.rtl { syms::RTL } else { syms::LTR }),
            ),
            (syms::WRITING_MODE, Value::Sym(syms::HORIZONTAL_TB)),
            (syms::MAX_ID, Value::Int(max_id)),
            (syms::READING_ORDERS, reading_orders),
        ]),
    ));

    // navigation: the page list, then the landmarks
    entities.push(once(
        syms::BOOK_NAVIGATION,
        Value::List(vec![Value::Struct(vec![
            (syms::READING_ORDER_NAME, Value::Sym(syms::DEFAULT)),
            (
                syms::NAV_CONTAINERS,
                Value::List(vec![
                    Value::local_sym(page_list_name.clone()),
                    Value::local_sym(landmarks_name.clone()),
                ]),
            ),
        ])]),
    ));
    entities.push(nav_container(syms::PAGE_LIST, &page_list_name, page_list));
    entities.push(nav_container(
        syms::LANDMARKS,
        &landmarks_name,
        vec![Value::Struct(vec![
            (syms::LANDMARK_TYPE, Value::Sym(syms::COVER_PAGE)),
            (
                syms::REPRESENTATION,
                Value::Struct(vec![(syms::LABEL, Value::str("cover-nav-unit"))]),
            ),
            (syms::TARGET_POSITION, position(cover_eid)),
        ])],
    ));

    // position_id_map: every eid in reading order, pid == index, then
    // the terminator
    let pid_entry = |(pid, eid): (usize, &i64)| {
        Value::Struct(vec![
            (syms::PID, Value::Int(pid as i64)),
            (syms::EID, Value::Int(*eid)),
        ])
    };
    let pid_map: Vec<Value> = all_eids
        .iter()
        .enumerate()
        .chain([(all_eids.len(), &0)])
        .map(pid_entry)
        .collect();
    entities.push(once(syms::POSITION_MAP, Value::List(position_map)));
    entities.push(once(syms::POSITION_ID_MAP, Value::List(pid_map)));
    entities.push(once(
        syms::LOCATION_MAP,
        Value::List(vec![Value::Struct(vec![(
            syms::LOCATIONS,
            Value::List(locations),
        )])]),
    ));
    entities.push(once(
        syms::RESOURCE_PATH,
        Value::Struct(vec![(syms::ENTRIES, Value::List(vec![]))]),
    ));

    section_deps.extend(resource_deps);
    BuiltBook {
        entities,
        deps: section_deps,
    }
}
