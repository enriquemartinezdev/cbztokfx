//! Tests of the fragment builder against docs/book.md.
//!
//! The format's rules are asserted as rules: names are unique, eids
//! are unique and non-zero, `max_id`
//! exceeds every eid, and every reference between fragments resolves
//! to the fragment that defines the name or id. Those tests read each
//! value from the fragment that defines it, so they hold for any
//! numbering. Field order inside a struct carries no meaning, so
//! structs are checked by field name.
//!
//! One test, `docs_book_md_worked_example`, compares literal values. Its
//! only job is to keep the worked example in docs/book.md true.

use std::collections::{BTreeMap, BTreeSet};

use book::layout::{plan, PageDims, PlanOpts, Section};
use book::{
    build, BookMeta, BuildOpts, BuiltBook, CdeContentType, EntityContent, MediaRef, PageInfo,
    StoredFormat,
};
use ion::syms;
use ion::value::{Sid, Value};

fn meta() -> BookMeta {
    BookMeta {
        title: "Test".into(),
        author: Some("Author".into()),
        publisher: None,
        language: "en".into(),
        issue_date: None,
        asin: "DEADBEEF00004000800000000000CAFE".into(),
        book_id: "B000000000000000000000".into(),
        container_id: "CR!TESTTESTTESTTESTTESTTESTTEST".into(),
        cde_content_type: CdeContentType::default(),
        file_creator: "cbztokfx".into(),
        creator_version: "0.1.0".into(),
    }
}

const THUMB: (u32, u32) = (341, 512);

/// A planned book of `n` portrait 900×1350 pages.
fn book(n: usize, thumbs: bool, plan_opts: PlanOpts) -> (Vec<Section>, Vec<PageInfo>) {
    let dims = vec![
        PageDims {
            width: 900,
            height: 1350
        };
        n
    ];
    let pages = vec![
        PageInfo {
            width: 900,
            height: 1350,
            format: StoredFormat::Jpeg,
            thumb: thumbs.then_some(THUMB),
        };
        n
    ];
    (plan(&dims, plan_opts), pages)
}

fn build_book(n: usize, thumbs: bool, plan_opts: PlanOpts, opts: &BuildOpts) -> BuiltBook {
    let (sections, pages) = book(n, thumbs, plan_opts);
    build(&sections, &pages, &meta(), opts)
}

/// The field `name` of struct `v`.
fn field(v: &Value, name: Sid) -> &Value {
    let Value::Struct(fields) = v else {
        panic!("expected struct, got {v:?}")
    };
    let mut hits = fields.iter().filter(|(n, _)| *n == name);
    let (_, value) = hits
        .next()
        .unwrap_or_else(|| panic!("no field {name} in {v:?}"));
    assert!(hits.next().is_none(), "field {name} repeated in {v:?}");
    value
}

/// The field names of struct `v`, as a set.
fn fields(v: &Value) -> BTreeSet<u32> {
    let Value::Struct(fields) = v else {
        panic!("expected struct, got {v:?}")
    };
    let names: BTreeSet<u32> = fields.iter().map(|(n, _)| n.get()).collect();
    assert_eq!(names.len(), fields.len(), "repeated field in {v:?}");
    names
}

fn names(sids: &[Sid]) -> BTreeSet<u32> {
    sids.iter().map(|s| s.get()).collect()
}

fn with(base: &[Sid], extra: Sid) -> BTreeSet<u32> {
    let mut set = names(base);
    set.insert(extra.get());
    set
}

fn list(v: &Value) -> &[Value] {
    let Value::List(items) = v else {
        panic!("expected list, got {v:?}")
    };
    items
}

fn int(v: &Value) -> i64 {
    let Value::Int(i) = v else {
        panic!("expected int, got {v:?}")
    };
    *i
}

fn string(v: &Value) -> &str {
    let Value::Str(s) = v else {
        panic!("expected string, got {v:?}")
    };
    s
}

/// The text of a local symbol: the name of another entity.
fn name(v: &Value) -> String {
    let Value::LocalSym(s) = v else {
        panic!("expected a local symbol, got {v:?}")
    };
    s.clone()
}

fn find<'a>(built: &'a BuiltBook, fragment_type: Sid, id: Option<&str>) -> &'a Value {
    let mut hits = built
        .entities
        .iter()
        .filter(|e| e.fragment_type == fragment_type && e.id.as_deref() == id);
    let e = hits
        .next()
        .unwrap_or_else(|| panic!("missing entity {fragment_type}/{id:?}"));
    assert!(hits.next().is_none(), "{fragment_type}/{id:?} stored twice");
    match &e.content {
        EntityContent::Ion(v) => v,
        _ => panic!("expected Ion content"),
    }
}

/// The names of the entities of one fragment type, in the order built.
fn ids_of(built: &BuiltBook, fragment_type: Sid) -> Vec<String> {
    built
        .entities
        .iter()
        .filter(|e| e.fragment_type == fragment_type)
        .map(|e| e.id.clone().expect("named entity"))
        .collect()
}

/// What the raw media entity `media` holds.
fn media_ref(built: &BuiltBook, media: &str) -> MediaRef {
    let e = built
        .entities
        .iter()
        .find(|e| e.fragment_type == syms::BC_RAW_MEDIA && e.id.as_deref() == Some(media))
        .unwrap_or_else(|| panic!("no raw media {media}"));
    match e.content {
        EntityContent::Media(m) => m,
        _ => panic!("raw media {media} without media content"),
    }
}

/// One page as the fragments describe it, each value read from the
/// fragment that defines it.
#[derive(Debug, PartialEq)]
struct PageView {
    /// The page container's eid; only spread pages have one.
    container: Option<i64>,
    image: i64,
    resource: String,
    media: String,
    thumb_media: Option<String>,
}

/// One section as the fragments describe it.
#[derive(Debug, PartialEq)]
struct SectionView {
    name: String,
    template: i64,
    story: String,
    pages: Vec<PageView>,
}

impl SectionView {
    /// The section's eids in reading order: the template, then per
    /// page the page container, if any, and the image.
    fn eids(&self) -> Vec<i64> {
        let mut eids = vec![self.template];
        for p in &self.pages {
            eids.extend(p.container);
            eids.push(p.image);
        }
        eids
    }
}

const SINGLE_TEMPLATE: &[Sid] = &[
    syms::ID,
    syms::STORY_NAME,
    syms::FIXED_WIDTH,
    syms::FIXED_HEIGHT,
    syms::LAYOUT,
    syms::FLOAT,
    syms::TYPE,
];
const SPREAD_TEMPLATE: &[Sid] = &[syms::ID, syms::STORY_NAME, syms::LAYOUT, syms::TYPE];
const PAGE_CONTAINER: &[Sid] = &[
    syms::ID,
    syms::FIXED_WIDTH,
    syms::FIXED_HEIGHT,
    syms::LAYOUT,
    syms::FLOAT,
    syms::TYPE,
    syms::CONTENT_LIST,
];
const IMAGE: &[Sid] = &[
    syms::ID,
    syms::WIDTH,
    syms::HEIGHT,
    syms::SIZING_BOUNDS,
    syms::TYPE,
    syms::RESOURCE_NAME,
];
const RESOURCE: &[Sid] = &[
    syms::FORMAT,
    syms::MIME,
    syms::LOCATION,
    syms::RESOURCE_WIDTH,
    syms::RESOURCE_HEIGHT,
    syms::RESOURCE_NAME,
];

fn template<'a>(built: &'a BuiltBook, section: &str) -> &'a Value {
    let sec = find(built, syms::SECTION, Some(section));
    assert_eq!(name(field(sec, syms::SECTION_NAME)), section);
    let templates = list(field(sec, syms::PAGE_TEMPLATES));
    assert_eq!(templates.len(), 1);
    &templates[0]
}

/// The section names of `fragment_type`'s single reading order.
fn reading_order(built: &BuiltBook, fragment_type: Sid) -> Vec<String> {
    let orders = list(field(
        find(built, fragment_type, None),
        syms::READING_ORDERS,
    ));
    assert_eq!(orders.len(), 1);
    assert_eq!(
        field(&orders[0], syms::READING_ORDER_NAME),
        &Value::Sym(syms::DEFAULT)
    );
    list(field(&orders[0], syms::SECTIONS))
        .iter()
        .map(name)
        .collect()
}

/// An image node's eid and the resource it names, with the node and
/// the resource checked against the planned page.
fn image_view(node: &Value, page: &PageInfo) -> (i64, String) {
    assert_eq!(fields(node), names(IMAGE));
    assert_eq!(field(node, syms::TYPE), &Value::Sym(syms::IMAGE));
    assert_eq!(int(field(node, syms::WIDTH)), page.width as i64);
    assert_eq!(int(field(node, syms::HEIGHT)), page.height as i64);
    (
        int(field(node, syms::ID)),
        name(field(node, syms::RESOURCE_NAME)),
    )
}

/// The media name an external_resource points at, with the resource's
/// own fields checked.
fn resource_media(built: &BuiltBook, resource: &str, size: (u32, u32), thumb: bool) -> String {
    let res = find(built, syms::EXTERNAL_RESOURCE, Some(resource));
    assert_eq!(name(field(res, syms::RESOURCE_NAME)), resource);
    assert_eq!(field(res, syms::FORMAT), &Value::Sym(syms::JPG));
    assert_eq!(string(field(res, syms::MIME)), "image/jpg");
    assert_eq!(int(field(res, syms::RESOURCE_WIDTH)), size.0 as i64);
    assert_eq!(int(field(res, syms::RESOURCE_HEIGHT)), size.1 as i64);
    let expect = if thumb {
        with(RESOURCE, syms::THUMBNAILS)
    } else {
        names(RESOURCE)
    };
    assert_eq!(fields(res), expect, "fields of {resource}");
    string(field(res, syms::LOCATION)).to_string()
}

/// Walk the book from its reading order down to the raw media, checking
/// the planned shape on the way: sections → template → storyline →
/// page containers → images → resources → media.
fn section_views(built: &BuiltBook, sections: &[Section], pages: &[PageInfo]) -> Vec<SectionView> {
    let order = reading_order(built, syms::DOCUMENT_DATA);
    assert_eq!(order, reading_order(built, syms::METADATA));
    assert_eq!(order.len(), sections.len());

    order
        .iter()
        .zip(sections)
        .map(|(section, planned)| {
            let tmpl = template(built, section);
            let story = name(field(tmpl, syms::STORY_NAME));
            assert_eq!(field(tmpl, syms::TYPE), &Value::Sym(syms::CONTAINER));

            let storyline = find(built, syms::STORYLINE, Some(&story));
            assert_eq!(name(field(storyline, syms::STORY_NAME)), story);
            let content = list(field(storyline, syms::CONTENT_LIST));
            let planned_pages: Vec<usize> = planned.pages().collect();
            assert_eq!(content.len(), planned_pages.len());

            let spread = matches!(planned, Section::Spread(..));
            let layout = if spread {
                syms::PAGE_SPREAD
            } else {
                syms::SCALE_FIT
            };
            assert_eq!(field(tmpl, syms::LAYOUT), &Value::Sym(layout));

            let pages = content
                .iter()
                .zip(planned_pages)
                .map(|(node, p)| {
                    let page = &pages[p];
                    let (container, image_node) = if spread {
                        assert_eq!(fields(node), names(PAGE_CONTAINER));
                        assert_eq!(field(node, syms::TYPE), &Value::Sym(syms::CONTAINER));
                        assert_eq!(int(field(node, syms::FIXED_WIDTH)), page.width as i64);
                        assert_eq!(int(field(node, syms::FIXED_HEIGHT)), page.height as i64);
                        let inner = list(field(node, syms::CONTENT_LIST));
                        assert_eq!(inner.len(), 1);
                        (Some(int(field(node, syms::ID))), &inner[0])
                    } else {
                        assert_eq!(int(field(tmpl, syms::FIXED_WIDTH)), page.width as i64);
                        assert_eq!(int(field(tmpl, syms::FIXED_HEIGHT)), page.height as i64);
                        (None, node)
                    };
                    let (image, resource) = image_view(image_node, page);

                    let media = resource_media(
                        built,
                        &resource,
                        (page.width, page.height),
                        page.thumb.is_some(),
                    );
                    assert_eq!(media_ref(built, &media), MediaRef::Page(p));
                    let thumb_media = page.thumb.map(|size| {
                        let res = find(built, syms::EXTERNAL_RESOURCE, Some(&resource));
                        let thumb = name(field(res, syms::THUMBNAILS));
                        assert_eq!(thumb, format!("{resource}-thumb"));
                        let media = resource_media(built, &thumb, size, false);
                        assert_eq!(media_ref(built, &media), MediaRef::Thumb(p));
                        media
                    });
                    PageView {
                        container,
                        image,
                        resource,
                        media,
                        thumb_media,
                    }
                })
                .collect();
            SectionView {
                name: section.clone(),
                template: int(field(tmpl, syms::ID)),
                story,
                pages,
            }
        })
        .collect()
}

/// `target_position` as an eid, with its offset checked.
fn target(entry: &Value) -> i64 {
    let position = field(entry, syms::TARGET_POSITION);
    assert_eq!(int(field(position, syms::OFFSET)), 0);
    int(field(position, syms::ID))
}

/// The nav container of `nav_type`, found through book_navigation.
fn nav_container(built: &BuiltBook, nav_type: Sid) -> &Value {
    let orders = list(find(built, syms::BOOK_NAVIGATION, None));
    assert_eq!(orders.len(), 1);
    let listed: Vec<String> = list(field(&orders[0], syms::NAV_CONTAINERS))
        .iter()
        .map(name)
        .collect();
    let stored: BTreeSet<String> = ids_of(built, syms::NAV_CONTAINER).into_iter().collect();
    assert_eq!(listed.iter().cloned().collect::<BTreeSet<_>>(), stored);
    assert_eq!(listed.len(), stored.len());
    let mut hits = listed.iter().filter_map(|n| {
        let nav = find(built, syms::NAV_CONTAINER, Some(n));
        assert_eq!(&name(field(nav, syms::NAV_CONTAINER_NAME)), n);
        (field(nav, syms::NAV_TYPE) == &Value::Sym(nav_type)).then_some(nav)
    });
    let nav = hits.next().unwrap_or_else(|| panic!("no {nav_type} nav"));
    assert!(hits.next().is_none(), "two {nav_type} nav containers");
    nav
}

/// The keys of a book_metadata category.
fn metadata_keys<'a>(built: &'a BuiltBook, category: &str) -> Vec<&'a str> {
    metadata(built, category)
        .into_iter()
        .map(|(k, _)| k)
        .collect()
}

/// The key/value entries of a book_metadata category.
fn metadata<'a>(built: &'a BuiltBook, category: &str) -> Vec<(&'a str, &'a Value)> {
    let bm = find(built, syms::BOOK_METADATA, None);
    let cat = list(field(bm, syms::CATEGORISED_METADATA))
        .iter()
        .find(|c| string(field(c, syms::CATEGORY)) == category)
        .unwrap_or_else(|| panic!("no category {category}"));
    list(field(cat, syms::METADATA))
        .iter()
        .map(|e| (string(field(e, syms::KEY)), field(e, syms::VALUE)))
        .collect()
}

fn feature_keys(built: &BuiltBook) -> BTreeSet<&str> {
    let cf = find(built, syms::CONTENT_FEATURES, None);
    list(field(cf, syms::FEATURES))
        .iter()
        .map(|e| {
            assert_eq!(
                fields(e),
                names(&[syms::NAMESPACE, syms::KEY, syms::VERSION_INFO])
            );
            string(field(e, syms::KEY))
        })
        .collect()
}

/// Every rule docs/book.md states about names, ids and the references
/// between fragments, for one planned book. Nothing here compares a
/// name or an id with a literal.
fn assert_book_rules(sections: &[Section], pages: &[PageInfo]) {
    let built = build(sections, pages, &meta(), &BuildOpts::default());
    let views = section_views(&built, sections, pages);

    // names: every entity name is unique
    let mut seen = BTreeSet::new();
    for id in built.entities.iter().filter_map(|e| e.id.as_deref()) {
        assert!(seen.insert(id), "entity name {id} used twice");
    }

    // every stored entity is one the walk reached: nothing is orphaned
    let sections_named: Vec<String> = views.iter().map(|s| s.name.clone()).collect();
    let stories: Vec<String> = views.iter().map(|s| s.story.clone()).collect();
    let all_pages: Vec<&PageView> = views.iter().flat_map(|s| &s.pages).collect();
    assert_eq!(all_pages.len(), pages.len());
    assert_eq!(ids_of(&built, syms::SECTION), sections_named);
    assert_eq!(ids_of(&built, syms::STORYLINE), stories);
    let mut resources = BTreeSet::new();
    let mut media = BTreeSet::new();
    for p in &all_pages {
        resources.insert(p.resource.clone());
        media.insert(p.media.clone());
        if let Some(t) = &p.thumb_media {
            resources.insert(format!("{}-thumb", p.resource));
            media.insert(t.clone());
        }
    }
    let stored = |t: Sid| ids_of(&built, t).into_iter().collect::<BTreeSet<_>>();
    assert_eq!(stored(syms::EXTERNAL_RESOURCE), resources);
    assert_eq!(stored(syms::BC_RAW_MEDIA), media);
    let thumbs = pages.iter().filter(|p| p.thumb.is_some()).count();
    assert_eq!(media.len(), pages.len() + thumbs, "one media per image");

    // eids: unique, non-zero (0 is the position_id_map terminator), and
    // below max_id
    let eids: Vec<i64> = views.iter().flat_map(SectionView::eids).collect();
    let eid_set: BTreeSet<i64> = eids.iter().copied().collect();
    assert_eq!(eid_set.len(), eids.len(), "an eid is used twice: {eids:?}");
    assert!(!eid_set.contains(&0), "eid 0 is the terminator: {eids:?}");
    let max_id = int(field(find(&built, syms::DOCUMENT_DATA, None), syms::MAX_ID));
    assert!(
        eids.iter().all(|&e| e < max_id),
        "max_id {max_id}: {eids:?}"
    );

    // position_id_map: every eid in reading order, then the terminator
    let positions: Vec<(i64, i64)> = list(find(&built, syms::POSITION_ID_MAP, None))
        .iter()
        .map(|e| {
            assert_eq!(fields(e), names(&[syms::PID, syms::EID]));
            (int(field(e, syms::PID)), int(field(e, syms::EID)))
        })
        .collect();
    let expect: Vec<(i64, i64)> = (0..).zip(eids.iter().copied().chain([0])).collect();
    assert_eq!(positions, expect);

    // position_map: each section's eids
    let position_map: BTreeMap<String, BTreeSet<i64>> =
        list(find(&built, syms::POSITION_MAP, None))
            .iter()
            .map(|s| {
                let contains = list(field(s, syms::CONTAINS));
                let set: BTreeSet<i64> = contains.iter().map(int).collect();
                assert_eq!(set.len(), contains.len());
                (name(field(s, syms::SECTION_NAME)), set)
            })
            .collect();
    let expect: BTreeMap<String, BTreeSet<i64>> = views
        .iter()
        .map(|s| (s.name.clone(), s.eids().into_iter().collect()))
        .collect();
    assert_eq!(position_map, expect);

    // location_map: one location per page — the cover at its template,
    // a page shown alone at its image, a spread page at its container
    let loc_map = list(find(&built, syms::LOCATION_MAP, None));
    assert_eq!(loc_map.len(), 1);
    let locations: Vec<i64> = list(field(&loc_map[0], syms::LOCATIONS))
        .iter()
        .map(|l| {
            assert_eq!(int(field(l, syms::OFFSET)), 0);
            int(field(l, syms::ID))
        })
        .collect();
    let expect: Vec<i64> = views
        .iter()
        .enumerate()
        .flat_map(|(i, s)| {
            s.pages.iter().map(move |p| match i {
                0 => s.template,
                _ => p.container.unwrap_or(p.image),
            })
        })
        .collect();
    assert_eq!(locations, expect);

    // page list: one entry per page, labelled from "1", at the image
    let page_list = nav_container(&built, syms::PAGE_LIST);
    let entries: Vec<(String, i64)> = list(field(page_list, syms::ENTRIES))
        .iter()
        .map(|e| {
            let label = string(field(field(e, syms::REPRESENTATION), syms::LABEL));
            (label.to_string(), target(e))
        })
        .collect();
    let expect: Vec<(String, i64)> = all_pages
        .iter()
        .enumerate()
        .map(|(i, p)| ((i + 1).to_string(), p.image))
        .collect();
    assert_eq!(entries, expect);

    // landmarks: the cover, at its section template
    let landmarks = list(field(nav_container(&built, syms::LANDMARKS), syms::ENTRIES));
    assert_eq!(landmarks.len(), 1);
    assert_eq!(
        field(&landmarks[0], syms::LANDMARK_TYPE),
        &Value::Sym(syms::COVER_PAGE)
    );
    assert_eq!(target(&landmarks[0]), views[0].template);

    // cover_image names the first page's resource
    let title = metadata(&built, "kindle_title_metadata");
    let cover_image = title.iter().find(|(k, _)| *k == "cover_image").unwrap().1;
    assert_eq!(string(cover_image), views[0].pages[0].resource);

    // dependencies: a section on its pages' resources (and their
    // thumbnails), a resource on its media
    let deps: BTreeMap<&str, BTreeSet<&str>> = built
        .deps
        .iter()
        .map(|(from, targets)| {
            let set: BTreeSet<&str> = targets.iter().map(String::as_str).collect();
            assert_eq!(set.len(), targets.len(), "repeated target of {from}");
            (from.as_str(), set)
        })
        .collect();
    assert_eq!(deps.len(), built.deps.len(), "a dependency source repeats");
    let mut expect: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for s in &views {
        let targets = expect.entry(s.name.clone()).or_default();
        for p in &s.pages {
            targets.insert(p.resource.clone());
            if p.thumb_media.is_some() {
                targets.insert(format!("{}-thumb", p.resource));
            }
        }
        for p in &s.pages {
            expect.insert(p.resource.clone(), BTreeSet::from([p.media.clone()]));
            if let Some(t) = &p.thumb_media {
                expect.insert(format!("{}-thumb", p.resource), BTreeSet::from([t.clone()]));
            }
        }
    }
    let expect: BTreeMap<&str, BTreeSet<&str>> = expect
        .iter()
        .map(|(k, v)| (k.as_str(), v.iter().map(String::as_str).collect()))
        .collect();
    assert_eq!(deps, expect);

    // features follow the content
    let features = feature_keys(&built);
    let has_spread = sections.iter().any(|s| matches!(s, Section::Spread(..)));
    assert_eq!(features.contains("yj_double_page_spread"), has_spread);
    assert_eq!(features.contains("yj_thumbnails_present"), thumbs > 0);
    assert_eq!(
        metadata_keys(&built, "kindle_capability_metadata").contains(&"yj_double_page_spread"),
        has_spread
    );
}

#[test]
fn names_ids_and_references_hold_for_every_layout() {
    for thumbs in [false, true] {
        for n in [1, 2, 3, 5, 6, 70] {
            for (pair_all, no_spreads) in [(false, false), (true, false), (false, true)] {
                let (sections, pages) = book(
                    n,
                    thumbs,
                    PlanOpts {
                        pair_all,
                        no_spreads,
                    },
                );
                assert_book_rules(&sections, &pages);
            }
        }
    }
}

/// The worked example of docs/book.md, value for value: five portrait
/// pages, default options. This is the only test that compares names
/// and ids with literals, and it exists to keep that example true —
/// change the numbering and this test and the example change together.
#[test]
fn docs_book_md_worked_example() {
    let (sections, pages) = book(5, false, PlanOpts::default());
    let built = build(&sections, &pages, &meta(), &BuildOpts::default());
    let page = |container, image, resource: &str, media: &str| PageView {
        container,
        image,
        resource: resource.into(),
        media: media.into(),
        thumb_media: None,
    };
    let section = |name: &str, template, story: &str, pages| SectionView {
        name: name.into(),
        template,
        story: story.into(),
        pages,
    };
    assert_eq!(
        section_views(&built, &sections, &pages),
        vec![
            section("c0", 2, "l1", vec![page(None, 3, "e4", "resource/rsrc5")]),
            section("c6", 8, "l7", vec![page(None, 9, "eA", "resource/rsrcB")]),
            section(
                "cC",
                14,
                "lD",
                vec![
                    page(Some(15), 16, "eH", "resource/rsrcJ"),
                    page(Some(19), 20, "eN", "resource/rsrcP")
                ]
            ),
            section("cR", 25, "lS", vec![page(None, 26, "eV", "resource/rsrcW")]),
        ]
    );
    let nav_name = |nav_type| {
        name(field(
            nav_container(&built, nav_type),
            syms::NAV_CONTAINER_NAME,
        ))
    };
    assert_eq!(nav_name(syms::LANDMARKS), "nX");
    assert_eq!(nav_name(syms::PAGE_LIST), "nY");
    let dd = find(&built, syms::DOCUMENT_DATA, None);
    assert_eq!(int(field(dd, syms::MAX_ID)), 31);
}

#[test]
#[should_panic(expected = "first section must be a single-page cover")]
fn first_section_must_be_a_single() {
    let (_, pages) = book(2, false, PlanOpts::default());
    build(
        &[Section::Spread(0, 1)],
        &pages,
        &meta(),
        &BuildOpts::default(),
    );
}

/// The book-wide fragments of a default five-page book.
#[test]
fn book_wide_fragments() {
    let rtl = BuildOpts {
        rtl: true,
        ..Default::default()
    };
    let built = build_book(5, false, PlanOpts::default(), &rtl);

    let dd = find(&built, syms::DOCUMENT_DATA, None);
    assert_eq!(
        fields(dd),
        names(&[
            syms::DIRECTION,
            syms::WRITING_MODE,
            syms::MAX_ID,
            syms::READING_ORDERS
        ])
    );
    assert_eq!(field(dd, syms::DIRECTION), &Value::Sym(syms::RTL));
    assert_eq!(
        field(dd, syms::WRITING_MODE),
        &Value::Sym(syms::HORIZONTAL_TB)
    );
    let ltr = build_book(5, false, PlanOpts::default(), &BuildOpts::default());
    assert_eq!(
        field(find(&ltr, syms::DOCUMENT_DATA, None), syms::DIRECTION),
        &Value::Sym(syms::LTR)
    );
    assert_eq!(
        fields(find(&built, syms::METADATA, None)),
        names(&[syms::READING_ORDERS])
    );

    // virtual panels by default, on both kinds of template
    let order = reading_order(&built, syms::DOCUMENT_DATA);
    let cover = template(&built, &order[0]);
    assert_eq!(fields(cover), with(SINGLE_TEMPLATE, syms::VIRTUAL_PANEL));
    assert_eq!(
        field(cover, syms::VIRTUAL_PANEL),
        &Value::Sym(syms::ENABLED)
    );
    let spread = template(&built, &order[2]);
    assert_eq!(fields(spread), with(SPREAD_TEMPLATE, syms::VIRTUAL_PANEL));

    assert_eq!(
        feature_keys(&built),
        BTreeSet::from([
            "CanonicalFormat",
            "yj_non_pdf_fixed_layout",
            "yj_double_page_spread"
        ])
    );

    // book_metadata: the fixture has an author, no publisher and no
    // issue date
    let title: BTreeMap<&str, &Value> = metadata(&built, "kindle_title_metadata")
        .into_iter()
        .collect();
    assert_eq!(
        title.keys().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "book_id",
            "cover_image",
            "language",
            "content_id",
            "cde_content_type",
            "ASIN",
            "title",
            "asset_id",
            "author"
        ])
    );
    let m = meta();
    assert_eq!(string(title["book_id"]), m.book_id);
    assert_eq!(string(title["ASIN"]), m.asin);
    assert_eq!(string(title["content_id"]), m.asin);
    assert_eq!(string(title["asset_id"]), m.container_id);
    assert_eq!(string(title["cde_content_type"]), "PDOC");
    assert_eq!(string(title["title"]), "Test");
    assert_eq!(string(title["author"]), "Author");
    assert_eq!(
        metadata_keys(&built, "kindle_capability_metadata")
            .into_iter()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["yj_fixed_layout", "yj_double_page_spread"])
    );
}

#[test]
fn publisher_panels_flag_shapes() {
    let opts = BuildOpts {
        publisher_panels: true,
        ..Default::default()
    };
    let built = build_book(5, false, PlanOpts::default(), &opts);

    // templates lose virtual_panel
    let order = reading_order(&built, syms::DOCUMENT_DATA);
    assert_eq!(fields(template(&built, &order[0])), names(SINGLE_TEMPLATE));
    assert_eq!(fields(template(&built, &order[2])), names(SPREAD_TEMPLATE));

    // yj_publisher_panels declared in both feature and capability lists
    assert_eq!(
        feature_keys(&built),
        BTreeSet::from([
            "CanonicalFormat",
            "yj_non_pdf_fixed_layout",
            "yj_publisher_panels",
            "yj_double_page_spread"
        ])
    );
    assert_eq!(
        metadata_keys(&built, "kindle_capability_metadata")
            .into_iter()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "yj_fixed_layout",
            "yj_double_page_spread",
            "yj_publisher_panels"
        ])
    );
}
