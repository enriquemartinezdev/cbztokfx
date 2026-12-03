# Book structure

The entities inside the [container](container.md) describe a
fixed-layout book: every page is one image, shown alone or as half of a
two-page spread. This page lists each fragment `cbztokfx` writes.

Notation: `name ($sid)` is a shared symbol used as a field name or
value; a bare name such as `c0` is a local symbol naming an entity;
quoted text is a string; `[x]` marks a field written only under the
stated condition. [ion.md](ion.md#symbols) lists every symbol.

## Order

Field order inside a struct carries no meaning: a reader looks fields
up by name. The listings show the fields `cbztokfx` writes, not an
order to rely on.

Lists are of two kinds.

In these lists the order is the content. Each one expresses reading
order, and reordering it changes the book:

| list | order |
|---|---|
| `sections` of a reading order | the sections, first to last |
| a storyline's `content_list` | the pages of a spread, first to last |
| `position_id_map` | every eid, first to last; see [below](#position_id_map-265-once) |
| `locations` of `location_map` | one per page, first to last |
| `entries` of the page-list nav container | one per page, first to last |

In these lists the order is only what `cbztokfx` happens to write. The
converter does not depend on it.

| list | written as |
|---|---|
| `features` of `content_features` | the table's row order |
| `categorised_metadata` | title, audit, capability |
| `metadata` of a category | required keys, then optional ones |
| `nav_containers` of `book_navigation` | the page list, then the landmarks |
| `position_map` | sections in reading order |
| `contains` of a `position_map` entry | ascending |
| dependency entries and their targets in `container_entity_map` | see [container.md](container.md#container-entity-map) |

The remaining lists hold one item or none, so they have no order:
`reading_orders`, `page_templates`, the outer list of `location_map`,
the outer list of `book_navigation`, the landmarks' `entries`, a page
container's `content_list`, and `resource_path`'s `entries`.

## Sections

Pages are grouped into sections in reading order. A section is one of:

| kind | pages | when |
|---|---|---|
| single | 1 | a page shown alone |
| spread | 2 | two consecutive portrait pages shown side by side |

The first section is the cover: a single holding the first page.

Planning rules:

- The first interior page is a single, unless `--pair-all`.
- After that, two consecutive pages form a spread when neither is
  landscape (wider than tall); otherwise the page is a single.
- A last page with no partner is a single.
- `--no-spreads` makes every interior page a single.

## Names and ids

The rules a book has to meet:

- no two entities have the same name;
- no two elements have the same eid, and no eid is 0, which is the
  terminator of `position_id_map`;
- `document_data`'s `max_id` is greater than every eid.

The values themselves carry no meaning, and nothing may depend on which
value a name or an eid gets.

`cbztokfx` meets the rules with one counter that supplies every name
and every eid. It starts at 0, and the first value goes to the cover
section's name, so no eid is 0. Names are a prefix plus the counter
value in base 32 with the alphabet `0123456789ABCDEFGHJKMNPRSTUVWXYZ`;
eids are the plain integer; `max_id` is the counter's value after the
last one taken. A thumbnail's resource name takes no counter value: it
is the page's resource name with `-thumb` appended.

| entity | name |
|---|---|
| section | `c…` |
| storyline | `l…` |
| page resource | `e…` |
| thumbnail resource | `e…-thumb` |
| nav container | `n…` |
| raw media | `resource/rsrc…` |

The [worked example](#worked-example) shows the values one book gets.

## Fragments

Fragments marked *(once)* are nameless; the rest are named entities.

### `content_features ($585)` *(once)*

`{features ($590): [entry, …]}`, each entry being

```
{ namespace ($586): "<namespace>", key ($492): "<key>",
  version_info ($589): { version ($5): { major_version ($587): <n>, minor_version ($588): 0 } } }
```

| namespace | key | major | when |
|---|---|---|---|
| `SDK.Marker` | `CanonicalFormat` | 2 | always |
| `com.amazon.yjconversion` | `yj_non_pdf_fixed_layout` | 2 | always |
| `com.amazon.yjconversion` | `yj_publisher_panels` | 2 | `--publisher-panels` |
| `com.amazon.yjconversion` | `yj_double_page_spread` | 1 | the book has a spread |
| `com.amazon.yjconversion` | `yj_thumbnails_present` | 1 | `--thumbnails` |
| `com.amazon.yjconversion` | `yj_jpg_rst_marker_present` | 1 | a stored JPEG has restart markers |

### `book_metadata ($490)` *(once)*

`{categorised_metadata ($491): [category, …]}`, each category being
`{category ($495): "<name>", metadata ($258): [{key ($492): "<key>", value ($307): <value>}, …]}`.

Three categories:

`kindle_title_metadata` — all values are strings:

| key | value |
|---|---|
| `book_id` | the book id |
| `cover_image` | the cover page's resource name |
| `language` | language code |
| `content_id` | the ASIN |
| `cde_content_type` | `PDOC`, or `EBOK` with `--ebok` |
| `ASIN` | the ASIN |
| `title` | title |
| `asset_id` | the container id |
| `[author]` | when known |
| `[publisher]` | when known |
| `[issue_date]` | `YYYY-MM-DD`, when known |

`kindle_audit_metadata` — `file_creator`: `"cbztokfx"`,
`creator_version`: the cbztokfx crate version (e.g. `"0.1.0"`).

`kindle_capability_metadata` — int values: `yj_fixed_layout: 1`,
`[yj_double_page_spread: 1]` when the book has a spread,
`[yj_publisher_panels: 1]` with `--publisher-panels`.

### `metadata ($258)` *(once)*

`{reading_orders ($169): [reading order]}`, with the single reading
order

```
{ reading_order_name ($178): default ($351), sections ($170): [ every section name, in reading order ] }
```

### `document_data ($538)` *(once)*

```
{ direction ($192): rtl ($375) | ltr ($376),
  writing_mode ($560): horizontal_tb ($557),
  max_id ($8): <counter end>,
  reading_orders ($169): [ the same reading order as metadata ] }
```

### `book_navigation ($389)` *(once)*

```
[ { reading_order_name ($178): default ($351),
    nav_containers ($392): [ page-list container name, landmarks container name ] } ]
```

### `section ($260)`

`{section_name ($174): <own name>, page_templates ($141): [template]}`.

Single template:

```
{ id ($155): <template eid>, story_name ($176): <storyline name>,
  fixed_width ($66): <page width>, fixed_height ($67): <page height>,
  layout ($156): scale_fit ($326), float ($140): center ($320), type ($159): container ($270)
  [, virtual_panel ($434): enabled ($441)] }
```

Spread template:

```
{ id ($155): <template eid>, story_name ($176): <storyline name>,
  layout ($156): page_spread ($437), type ($159): container ($270)
  [, virtual_panel ($434): enabled ($441)] }
```

`virtual_panel` is written unless `--publisher-panels` is given.

### `storyline ($259)`

`{story_name ($176): <own name>, content_list ($146): [ … ]}`.

For a single the list holds the page's image node. For a
spread it holds one page container per page, in reading order:

```
{ id ($155): <container eid>, fixed_width ($66): <page width>, fixed_height ($67): <page height>,
  layout ($156): scale_fit ($326), float ($140): center ($320), type ($159): container ($270),
  content_list ($146): [ image node ] }
```

The image node is the same everywhere:

```
{ id ($155): <image eid>, width ($56): <page width>, height ($57): <page height>,
  sizing_bounds ($546): content_bounds ($377), type ($159): image ($271),
  resource_name ($175): <resource name> }
```

Widths and heights are ints, in pixels of the stored image.

### `nav_container ($391)`

The landmarks container, always present:

```
{ nav_type ($235): landmarks ($236), nav_container_name ($239): <own name>,
  entries ($247): [
    { landmark_type ($238): cover_page ($233),
      representation ($241): { label ($244): "cover-nav-unit" },
      target_position ($246): { id ($155): <cover template eid>, offset ($143): 0 } } ] }
```

The page-list container, also always present:

```
{ nav_type ($235): page_list ($237), nav_container_name ($239): <own name>,
  entries ($247): [
    { representation ($241): { label ($244): "<page number>" },
      target_position ($246): { id ($155): <image eid>, offset ($143): 0 } }, … ] }
```

One entry per page in reading order, the cover included. Page numbers
count from `"1"`.

### `position_map ($264)` *(once)*

A list with one entry per section:

```
{ section_name ($174): <section name>, contains ($181): [ the section's eids ] }
```

Neither order carries meaning. `cbztokfx` writes the sections in
reading order and each section's eids ascending.

### `position_id_map ($265)` *(once)*

A list of `{pid ($184): <n>, eid ($185): <eid>}` with `pid` counting
from 0, closed by a terminator `{pid: <number of eids>, eid: 0}`.

The order is the content: this list defines the book's positions. It
holds every eid once, section by section in reading order. Within a
section the template's eid comes first, then the eids of its
storyline's nodes in document order: a page container before the image
inside it.

### `location_map ($550)` *(once)*

```
[ { locations ($182): [ { id ($155): <eid>, offset ($143): 0 }, … ] } ]
```

One location per page, in reading order:

- the cover: the eid of its section's template;
- any other page shown alone: the eid of its image;
- each page of a spread: the eid of its page container, in reading
  order.

### `resource_path ($395)` *(once)*

`{entries ($247): []}`.

### `external_resource ($164)`

One per page, named by the page's resource name:

```
{ format ($161): jpg ($285), mime ($162): "image/jpg",
  location ($165): "<media name>", resource_width ($422): <width>,
  resource_height ($423): <height>, resource_name ($175): <own name>,
  [thumbnails ($214): <thumbnail resource name>] }
```

`location` is a string holding the name of the `bcRawMedia` entity with
the image bytes. With `--keep-formats`, a PNG page has
`format: png ($284)` and `mime: "image/png"`.

With `--thumbnails`, one more per page, named `<resource name>-thumb`:
the same fields without `thumbnails`, and always `format: jpg ($285)`.

### `bcRawMedia ($417)`

The image file itself, as raw bytes. Named `resource/rsrc…`.

### `container_entity_map ($419)` *(once)*

Written by the container layer; see
[container.md](container.md#container-entity-map).

## Stored images

- A JPEG page is stored byte for byte, with one exception: if the
  cover (the first page) does not begin with a JFIF APP0 segment, this
  18-byte segment is inserted directly after the SOI marker:
  `FF E0 00 10 4A 46 49 46 00 01 01 00 00 01 00 01 00 00`.
- PNG, GIF and WebP pages are decoded, flattened onto white, and
  encoded as baseline JFIF JPEG: three components, 4:2:0, no restart
  intervals, quality `--quality` (90). `--keep-formats` stores PNG
  pages unchanged instead.
- With `--downscale`, a page taller than `--target-height` (1350) is
  re-encoded the same way at that height; the width is
  `width × target_height / height`, rounded half up, at least 1.
- A thumbnail fits a 512-pixel box with the shorter side rounded down
  (900×1350 → 341×512). It is encoded from the source page, the same
  way as a transcoded page.

`yj_jpg_rst_marker_present` is declared when a stored JPEG page has a
DRI segment with a nonzero interval, or an `FF D0`–`FF D7` marker inside
entropy-coded scan data. The same byte pairs inside other segments
(EXIF, ICC profiles) do not count.

## Book identifiers

Three identifiers are random on each conversion unless pinned with
`--container-id`, `--book-id` and `--asin`. Pinned values are written
as given.

| id | where | form |
|---|---|---|
| container id | `bcContId`, the generator trailer, `container_entity_map`, `asset_id` | `CR!` + 28 characters of Crockford base 32 (`0123456789ABCDEFGHJKMNPQRSTVWXYZ`): the first 140 bits of 32 random bytes, five bits per character, most significant first |
| book id | `book_id` | unpadded base64url of a version-4 UUID (22 characters), then a literal `0` |
| ASIN | `ASIN` and `content_id` | a version-4 UUID as 32 uppercase hex digits |

Each UUID is 16 random bytes with the high nibble of byte 6 set to `4`
and the top two bits of byte 8 set to `10`.

With all three pinned, the same input and flags give the same output
bytes.

## Worked example

Five portrait pages at 900×1350, default options. The plan is cover
`[p0]`, single `[p1]`, spread `[p2, p3]`, single `[p4]`.

| counter | assigned to |
|---|---|
| 0–5 | cover: `c0`, `l1`, template 2, image 3, `e4`, `resource/rsrc5` |
| 6–11 | single: `c6`, `l7`, template 8, image 9, `eA`, `resource/rsrcB` |
| 12–14 | spread: `cC`, `lD`, template 14 |
| 15–18 | its first page: container 15, image 16, `eH`, `resource/rsrcJ` |
| 19–22 | its second page: container 19, image 20, `eN`, `resource/rsrcP` |
| 23–28 | single: `cR`, `lS`, template 25, image 26, `eV`, `resource/rsrcW` |
| 29, 30 | `nX` — landmarks, `nY` — page list |
| 31 | `document_data` `max_id` |

Selected fragments:

```
section cC:    { section_name: cC, page_templates: [ { id: 14, story_name: lD,
                 layout: page_spread, type: container, virtual_panel: enabled } ] }

storyline lD:  { story_name: lD, content_list: [
                 { id: 15, fixed_width: 900, fixed_height: 1350, layout: scale_fit,
                   float: center, type: container, content_list: [
                     { id: 16, width: 900, height: 1350, sizing_bounds: content_bounds,
                       type: image, resource_name: eH } ] },
                 { id: 19, … content_list: [ { id: 20, … resource_name: eN } ] } ] }

position_map:  [ { section_name: c0, contains: [2, 3] },
                 { section_name: c6, contains: [8, 9] },
                 { section_name: cC, contains: [14, 15, 16, 19, 20] },
                 { section_name: cR, contains: [25, 26] } ]

position_id_map: pid 0–10 → eid 2, 3, 8, 9, 14, 15, 16, 19, 20, 25, 26,
                 then { pid: 11, eid: 0 }

location_map:  [ { locations: [ {id: 2, offset: 0}, {id: 9, offset: 0},
                                {id: 15, offset: 0}, {id: 19, offset: 0},
                                {id: 26, offset: 0} ] } ]

nav_container nY: { nav_type: page_list, nav_container_name: nY, entries: [
                 { representation: { label: "1" }, target_position: { id: 3, offset: 0 } },
                 { … "2" … id: 9 … }, { … "3" … id: 16 … },
                 { … "4" … id: 20 … }, { … "5" … id: 26 … } ] }

external_resource e4: { format: jpg, mime: "image/jpg", location: "resource/rsrc5",
                        resource_width: 900, resource_height: 1350, resource_name: e4 }
```

The container holding this book is laid out in
[container.md](container.md#worked-example).
