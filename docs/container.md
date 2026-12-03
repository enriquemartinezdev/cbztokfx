# The KFX container

`cbztokfx` writes one file: a single KFX container holding the whole
book. This page describes that file byte for byte. The values inside it
are Amazon Ion; [ion.md](ion.md) covers the encoding and where it
departs from the Ion specification, and [book.md](book.md) covers the
fragments that make up the book.

Symbols are written here as `name ($sid)`. All fixed-width integers are
little-endian.

## File layout

```
0            CONT header            18 bytes
18           entity index table     24 bytes per entity
             document symbol table  Ion
             format capabilities    Ion, 9 bytes
             container info         Ion
             generator trailer      ASCII text
header_len   entity records         back to back, to end of file
```

Everything before `header_len` is the header. Nothing in the file is
compressed, encrypted or padded.

## CONT header

| offset | size | value |
|---|---|---|
| 0 | 4 | `CONT` |
| 4 | u16 | version, `2` |
| 6 | u32 | `header_len`: offset of the first entity record |
| 10 | u32 | offset of the container info |
| 14 | u32 | length of the container info |

## Container info

One Ion struct that locates the other header regions. Fields, in the
order written:

| field | value |
|---|---|
| `bcContId ($409)` | container id, a string |
| `bcComprType ($410)` | `0` (no compression) |
| `bcDRMScheme ($411)` | `0` (no DRM) |
| `bcIndexTabOffset ($413)` | `18` |
| `bcIndexTabLength ($414)` | 24 × entity count |
| `bcDocSymbolOffset ($415)` | offset of the document symbol table |
| `bcDocSymbolLength ($416)` | its length |
| `bcChunkSize ($412)` | `4096` |
| `bcFCapabilitiesOffset ($594)` | offset of the format capabilities |
| `bcFCapabilitiesLength ($595)` | `9` |

Offsets are from the start of the file.

## Entity index table

One 24-byte record per entity, in storage order:

| size | value |
|---|---|
| u32 | entity id, as a symbol id |
| u32 | fragment type, as a symbol id |
| u64 | offset of the entity record, relative to `header_len` |
| u64 | length of the entity record, including its own header |

An entity with a name carries the symbol id of that name, which is
always a local symbol of the document symbol table. An entity without
one — a fragment that exists once per book — carries `$348`.

The fragment type lives here. Entity payloads are not annotated with
it, with one exception: the
[container entity map](#container-entity-map).

## Document symbol table

An Ion local symbol table: the annotated struct
`$ion_symbol_table::{max_id, imports, symbols}`, fields in that order.

- `imports` is one entry, `{name: "YJ_symbols", version: 10, max_id: 834}`.
- `symbols` lists the book's local symbols: exactly the names of the
  named entities, in storage order (below).
- The outer `max_id` is 834 + the number of local symbols.

Symbol ids 1–9 are the Ion system symbols, 10–834 belong to
`YJ_symbols`, and the first local symbol is 835. This numbering differs
from standard Ion; see [ion.md](ion.md#differences-from-the-ion-specification).

Every Ion value in the file, in the header and in entity payloads,
resolves its symbol ids against this one table.

## Format capabilities

The 9 bytes `E0 01 00 EA E4 82 04 D1 B0`: an empty list annotated
`format_capabilities ($593)`.

## Generator trailer

ASCII text filling the rest of the header, with no terminator:

```
[{key:"kfxgen_package_version",value:"cbztokfx-<version>"},{key:"kfxgen_application_version",value:"cbztokfx-<version>"},{key:"kfxgen_payload_sha1",value:"<sha1>"},{key:"kfxgen_acr",value:"<container id>"}]
```

- Both version strings are `cbztokfx-` followed by the cbztokfx crate
  version (e.g. `cbztokfx-0.1.0`), identifying this tool as the
  generator.
- `<sha1>` is the SHA-1, in 40 lowercase hex digits, of every byte from
  `header_len` to the end of the file.
- `<container id>` repeats `bcContId`.

Its length does not depend on the book, which lets the writer size the
header before any entity is written.

## Entity records

Each record is a 21-byte header followed by the payload:

| offset | size | value |
|---|---|---|
| 0 | 4 | `ENTY` |
| 4 | u16 | version, `1` |
| 6 | u32 | header length, `21` |
| 10 | 11 | Ion struct `{bcComprType ($410): 0, bcDRMScheme ($411): 0}` |

The header is the same 21 bytes in every record:

```
45 4E 54 59  01 00  15 00 00 00  E0 01 00 EA D6 03 9A 20 03 9B 20
```

The payload is the rest of the record, as given by the length in the
index table:

- `bcRawMedia ($417)` entities: the image file's bytes, unframed.
- every other entity: one Ion value (see [book.md](book.md)).

## Ordering

**Storage order.** Entities are stored in ascending order of their
fragment type's symbol id, except that `bcRawMedia ($417)` is always
last. For a book that gives:

| # | fragment type | # | fragment type |
|---|---|---|---|
| 1 | `external_resource ($164)` | 9 | `resource_path ($395)` |
| 2 | `metadata ($258)` | 10 | `container_entity_map ($419)` |
| 3 | `storyline ($259)` | 11 | `book_metadata ($490)` |
| 4 | `section ($260)` | 12 | `document_data ($538)` |
| 5 | `position_map ($264)` | 13 | `location_map ($550)` |
| 6 | `position_id_map ($265)` | 14 | `content_features ($585)` |
| 7 | `book_navigation ($389)` | 15 | `bcRawMedia ($417)` |
| 8 | `nav_container ($391)` | | |

Entity names play no part in the order. Within a type, entities are
stored in this order:

| fragment type | order |
|---|---|
| `section`, `storyline` | reading order |
| `nav_container` | the page list, then the landmarks |
| `external_resource` | reading order of the pages; with thumbnails, a page's thumbnail before the page |
| `bcRawMedia` | the order of the `external_resource`s that point at them |

The index table and the entity records both follow this order, so
records are contiguous and their offsets ascend.

**Local symbol order.** The document symbol table lists the entity
names in storage order, so local symbol ids ascend through the index
table.

**Entity map order.** `container_entity_map` lists the same names in
the same order: its `contains` list equals the document symbol table's
`symbols` list.

## Container entity map

`container_entity_map ($419)` is built by the container writer from
the entities it stores. It is the one payload annotated
with its fragment type:

```
container_entity_map ($419)::{
  container_list ($252): [
    { id ($155): "<container id>",
      contains ($181): [ every named entity, in storage order ] }
  ],
  entity_dependencies ($253): [
    { id ($155): <entity>, mandatory_dependencies ($254): [ <entity>, … ] },
    …
  ]
}
```

Entity names are symbol values; the container id is a string. The
order of the dependency entries, and of the targets inside one, carries
no meaning. `cbztokfx` writes the entries in two runs:

1. one entry per section, in reading order, listing the
   `external_resource` of every page in it once; with thumbnails, a
   page's thumbnail comes before the page;
2. one entry per `external_resource`, in storage order, naming its
   `bcRawMedia`.

## Worked example

The five-page book of [book.md](book.md#worked-example), converted with
the container id pinned to `CR!TESTTESTTESTTESTTESTTESTTEST`. The file
is 1,057,838 bytes and holds 30 entities.

| offset | length | region |
|---|---|---|
| 0 | 18 | CONT header |
| 18 | 720 | entity index table (30 × 24) |
| 738 | 168 | document symbol table |
| 906 | 9 | format capabilities |
| 915 | 79 | container info |
| 994 | 249 | generator trailer |
| 1243 | 1,056,595 | entity records |

CONT header:

```
43 4F 4E 54   "CONT"
02 00         version 2
DB 04 00 00   header_len 1243
93 03 00 00   container info at 915
4F 00 00 00   container info length 79
```

Container info:

```
E0 01 00 EA                     Ion version marker
DE C9                           struct, 73 bytes
   03 99  8E 9F "CR!TEST…TEST"  $409: 31-character string
   03 9A  20                    $410: 0
   03 9B  20                    $411: 0
   03 9D  21 12                 $413: 18
   03 9E  22 02 D0              $414: 720
   03 9F  22 02 E2              $415: 738
   03 A0  21 A8                 $416: 168
   03 9C  22 10 00              $412: 4096
   04 D2  22 03 8A              $594: 906
   04 D3  21 09                 $595: 9
```

Document symbol table:

```
E0 01 00 EA                     Ion version marker
EE 01 A1                        annotation wrapper, 161 bytes
   81 83                        one annotation: $3 ($ion_symbol_table)
   DE 01 9C                     struct, 156 bytes
      88  22 03 56              max_id ($8): 854
      86  BE 95                 imports ($6): list, 21 bytes
         DE 93                  struct, 19 bytes
            84  8A "YJ_symbols" name ($4)
            85  21 0A           version ($5): 10
            88  22 03 42        max_id ($8): 834
      87  BE FD                 symbols ($7): list, 125 bytes
         82 "e4"  82 "eA"  82 "eH"  82 "eN"  82 "eV"
         82 "l1"  82 "l7"  82 "lD"  82 "lS"
         82 "c0"  82 "c6"  82 "cC"  82 "cR"
         82 "nY"  82 "nX"
         8E 8E "resource/rsrc5"  …  8E 8E "resource/rsrcW"
```

The 20 local symbols take ids 835 (`e4`) to 854 (`resource/rsrcW`).

Index table, as (id, type, offset, length):

| # | id | type | offset | length | entity |
|---|---|---|---|---|---|
| 0–4 | 835–839 | 164 | 0… | 77 each | external_resources `e4 eA eH eN eV` |
| 5 | 348 | 258 | 385 | 53 | metadata |
| 6–9 | 840–843 | 259 | 438… | | storylines `l1 l7 lD lS` |
| 10–13 | 844–847 | 260 | 794… | | sections `c0 c6 cC cR` |
| 14 | 348 | 264 | 1081 | 86 | position_map |
| 15 | 348 | 265 | 1167 | 133 | position_id_map |
| 16 | 348 | 389 | 1300 | 43 | book_navigation |
| 17 | 848 | 391 | 1343 | 135 | nav_container `nY` (page list) |
| 18 | 849 | 391 | 1478 | 78 | nav_container `nX` (landmarks) |
| 19 | 348 | 395 | 1556 | 29 | resource_path |
| 20 | 348 | 419 | 1585 | 255 | container_entity_map |
| 21 | 348 | 490 | 1840 | 514 | book_metadata |
| 22 | 348 | 538 | 2354 | 66 | document_data |
| 23 | 348 | 550 | 2420 | 73 | location_map |
| 24 | 348 | 585 | 2493 | 213 | content_features |
| 25–29 | 850–854 | 417 | 2706… | ~210 KB each | raw media `resource/rsrc5`…`rsrcW` |

Record 0 as bytes, `43 03 00 00  A4 00 00 00  00 00 00 00 00 00 00 00
4D 00 00 00 00 00 00 00`: id 835, type 164, offset 0, length 77 (the
21-byte ENTY header plus a 56-byte Ion payload). That entity therefore
occupies file bytes 1243–1319.

The entity map's dependency entries for this book, in order: `c0 →
[e4]`, `c6 → [eA]`, `cC → [eH, eN]`, `cR → [eV]`, then `e4 →
[resource/rsrc5]` through `eV → [resource/rsrcW]`.
