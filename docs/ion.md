# Ion in KFX

The structured values in a KFX container are
[Amazon Ion 1.0](https://github.com/amazon-ion/ion-docs) binary. This
page lists the part of Ion that `cbztokfx` writes and the places where
the file does not behave as the Ion specification says, so that
a stock Ion reader pointed at the file gives the wrong answer.

The container around these values is described in
[container.md](container.md).

## Where Ion appears

| region | value |
|---|---|
| document symbol table | `$ion_symbol_table::{…}` |
| format capabilities | `$593::[]` |
| container info | a struct |
| the info struct in each entity record header | a struct |
| the payload of every entity except `bcRawMedia ($417)` | a struct or a list |

Each region is the 4-byte Ion version marker `E0 01 00 EA` followed by
exactly one value. Raw media payloads and the generator trailer are not
Ion.

## Encodings written

Only six Ion types are written. Each value starts with a type
descriptor byte: type code in the high nibble, length `L` in the low
nibble. `L` below 14 is the body length; `L` = 14 means a VarUInt body
length follows.

| code | type | body |
|---|---|---|
| `2` | non-negative int | big-endian magnitude, no leading zero bytes; zero is `20` |
| `3` | negative int | big-endian magnitude of the absolute value |
| `7` | symbol | big-endian symbol id, no leading zero bytes |
| `8` | string | UTF-8 |
| `B` | list | the element values, concatenated |
| `D` | struct | for each field, a VarUInt symbol id then the value |
| `E` | annotation wrapper | VarUInt byte length of the annotation list, the annotations as VarUInt symbol ids, then one value |

A VarUInt is big-endian, seven bits per byte, with the high bit set on
the last byte only: 409 is `03 99`, 593 is `04 D1`.

Examples, all taken from the file:

```
20                 0
21 12              18
22 10 00           4096
71 9B              the symbol $155
8A "YJ_symbols"    a 10-byte string
8E 8E "resource/rsrcT"   a 14-byte string: L = 14, then VarUInt 14
B0                 an empty list
D6 03 9A 20 03 9B 20     {$410: 0, $411: 0}
E4 82 04 D1 B0     $593::[]
```

Everything is written in its shortest form. Ints in fragments are
never negative. Never written: nulls of any kind, bool, float, decimal,
timestamp, clob, blob, s-expressions, NOP padding, and the sorted-struct
form (`D1`). Dimensions and counts that some Ion data would carry as
floats or decimals are plain ints here.

Field names and annotations are always symbols from the shared range
(1–834). A symbol *value* is either shared (`jpg ($285)`) or local (an
entity name such as `c0`).

## Differences from the Ion specification

### The symbol table is not in the stream

In Ion, a version marker resets the current symbol table to the system
table, and a stream that wants more symbols must carry its own
`$ion_symbol_table` struct before the values that use it. Read by that
rule, every Ion region in a KFX file is a stream whose only symbols are
the nine system symbols, and nearly every symbol id in it is out of
range, which the specification says must be an error.

KFX instead keeps one symbol table for the whole container, in the
header, and every region is read against it. The document symbol table
region is itself only a symbol table: as an Ion stream it holds no
values at all.

### Import `max_id` counts the system symbols

In Ion the system symbols take ids 1–9, each import then takes as many
ids as its `max_id` says, and local symbols follow. An import with
`max_id: 834` would occupy 10–843, putting the first local symbol at
844.

In KFX the import's `max_id` is the highest id the import reaches, with
the nine system symbols already counted in it. `YJ_symbols` version 10
has 825 symbols, so the file says 834; the import occupies 10–834 and
the first local symbol is 835. A reader following the specification
resolves every local symbol nine places too high.

### The table's own `max_id` is meaningful

A local symbol table in Ion has two fields, `imports` and `symbols`,
and any other field is ignored. KFX adds a top-level `max_id`, written
first, holding the highest symbol id the table defines: 834 plus the
number of local symbols.

### Shared symbols have no text in the file

`YJ_symbols` is not published in any Ion catalog and the file carries no
text for it. Ion allows this — an unavailable import becomes a run of
symbols with unknown text — but it means shared symbols exist only as
numbers. `cbztokfx` writes them by number and has no name table; the
names used in these docs are for reading convenience. The ones it
writes are listed under [Symbols](#symbols).

Two system symbols double as ordinary field names: `version ($5)` in
`content_features` and `max_id ($8)` in `document_data`. That is legal
Ion, noted here because it looks odd.

### Symbol ids appear outside Ion

The entity index table stores each entity's name and fragment type as
bare 32-bit symbol ids, resolved against the document symbol table like
any symbol inside an Ion value. An entity with no name has the id of
`$348` there. A fragment's type is recorded only in that table; the
payload is a bare value rather than `type::value`.

### Raw media is not Ion

A `bcRawMedia ($417)` payload is the image file itself, with no version
marker and no blob framing. Only the fragment type in the entity index
table says that a payload is raw.

### Field order carries no meaning

Ion structs are unordered, and a reader looks fields up by name.
`cbztokfx` writes each struct's fields in one fixed order so that its
output is reproducible, but nothing may depend on that order. Which
lists are ordered is covered in [book.md](book.md#order).

## The `ion` and `kfxread` crates

`crates/ion` is an encoder for exactly the values above. The decoder is
in `crates/kfxread`, which only the test suite uses, to check the
converter's own output. Neither is a general Ion library. The decoder
accepts what the encoder emits and rejects everything else, including
valid Ion:

- any type or form listed as never written;
- ints outside the `i64` range, or with a magnitude longer than 8 bytes;
- VarUInts longer than 10 bytes or not fitting `u64`;
- symbol ids not fitting `u32`;
- nesting deeper than 128;
- a region holding anything other than one value after its version
  marker, including a second version marker.

Symbol ids are returned as numbers. The container layer names the local
ones from the document symbol table and prints the rest as `$nnn`.

## Symbols

Every shared symbol `cbztokfx` writes. Ids 3–8 are Ion system symbols;
the rest are from `YJ_symbols`.

| id | name | id | name | id | name |
|---|---|---|---|---|---|
| $3 | $ion_symbol_table | $235 | nav_type | $410 | bcComprType |
| $4 | name | $236 | landmarks | $411 | bcDRMScheme |
| $5 | version | $237 | page_list | $412 | bcChunkSize |
| $6 | imports | $238 | landmark_type | $413 | bcIndexTabOffset |
| $7 | symbols | $239 | nav_container_name | $414 | bcIndexTabLength |
| $8 | max_id | $241 | representation | $415 | bcDocSymbolOffset |
| $56 | width | $244 | label | $416 | bcDocSymbolLength |
| $57 | height | $246 | target_position | $417 | bcRawMedia |
| $66 | fixed_width | $247 | entries | $419 | container_entity_map |
| $67 | fixed_height | $252 | container_list | $422 | resource_width |
| $140 | float | $253 | entity_dependencies | $423 | resource_height |
| $141 | page_templates | $254 | mandatory_dependencies | $434 | virtual_panel |
| $143 | offset | $258 | metadata | $437 | page_spread |
| $146 | content_list | $259 | storyline | $441 | enabled |
| $155 | id | $260 | section | $490 | book_metadata |
| $156 | layout | $264 | position_map | $491 | categorised_metadata |
| $159 | type | $265 | position_id_map | $492 | key |
| $161 | format | $270 | container | $495 | category |
| $162 | mime | $271 | image | $538 | document_data |
| $164 | external_resource | $284 | png | $546 | sizing_bounds |
| $165 | location | $285 | jpg | $550 | location_map |
| $169 | reading_orders | $307 | value | $557 | horizontal_tb |
| $170 | sections | $320 | center | $560 | writing_mode |
| $174 | section_name | $326 | scale_fit | $585 | content_features |
| $175 | resource_name | $348 | null | $586 | namespace |
| $176 | story_name | $351 | default | $587 | major_version |
| $178 | reading_order_name | $375 | rtl | $588 | minor_version |
| $181 | contains | $376 | ltr | $589 | version_info |
| $182 | locations | $377 | content_bounds | $590 | features |
| $184 | pid | $389 | book_navigation | $593 | format_capabilities |
| $185 | eid | $391 | nav_container | $594 | bcFCapabilitiesOffset |
| $192 | direction | $392 | nav_containers | $595 | bcFCapabilitiesLength |
| $214 | thumbnails | $395 | resource_path |  |  |
| $233 | cover_page | $409 | bcContId |  |  |
