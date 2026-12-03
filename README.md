# cbztokfx

Converts a CBZ (a ZIP of page images) into a fixed-layout KFX file for
Kindle. Written in Rust; the output is a single KFX container holding
the whole book.

## Usage

Building needs Rust 1.94 or later.

```
cargo build --release
target/release/cbztokfx book.cbz                 # writes book.kfx
target/release/cbztokfx book.cbz -o out.kfx
```

| flag | default | effect |
|---|---|---|
| `-o <file>` | input with `.kfx` | output path |
| `--title` | ComicInfo Title, else Series, else file stem | book title |
| `--author` | ComicInfo Writer | author; omitted when empty |
| `--publisher` | ComicInfo Publisher | publisher; omitted when empty |
| `--language` | ComicInfo LanguageISO, else `en` | language |
| `--issue-date` | ComicInfo Year/Month/Day | issue date, `YYYY-MM-DD`; omitted when empty |
| `--ltr` | right-to-left | left-to-right reading. A ComicInfo `Manga` value other than `YesAndRightToLeft` also selects left-to-right |
| `--pair-all` | first interior page stands alone | pair interior pages from the first one |
| `--no-spreads` | off | every page is shown alone |
| `--thumbnails` | off | store a thumbnail for every page |
| `--downscale` | off | re-encode pages taller than `--target-height` |
| `--target-height` | 1350 | height for `--downscale` |
| `--quality` | 90 | JPEG quality for re-encoded pages and thumbnails |
| `--keep-formats` | off | store PNG pages as PNG instead of converting to JPEG |
| `--publisher-panels` | off | declare publisher panels (Guided View) instead of enabling the virtual panel view; see [Panel mode](#panel-mode) |
| `--ebok` | off | mark the book as a store book (`EBOK`) instead of a personal document (`PDOC`) |
| `--asin` | random | ASIN |
| `--book-id` | random | book id |
| `--container-id` | random | container id |

The three ids are random on every conversion. With all three pinned,
the same input and flags produce the same output bytes.

### Panel mode

By default the reader's virtual panel view is enabled: the device
divides each page into four quadrants itself, in reading order.
`--publisher-panels` instead declares that the book supplies its own
panels. The converter does not write any panel data, so the flag only
changes what the reader offers.

| | default (virtual panels) | `--publisher-panels` |
|---|---|---|
| 3×3 page preview grid | no | yes |
| after a pinch zoom: double tap to zoom back out | no | yes |
| after a pinch zoom: circular X button to zoom back out | no | yes |
| hold to flip quickly back or forward | yes | no |
| Aa menu: Crop margins, Virtual panel, Preview Double Page Spread | yes | no |
| page contrast | as stored | darker (roughly gamma 1.5) |

## What it does

- **Pages** are the archive's image entries (`jpg`, `jpeg`, `png`,
  `gif`, `webp`), sorted naturally and case-insensitively. Directories,
  dotfiles and `__MACOSX` entries are skipped. When two entries have
  the same name the first is kept, with a warning.
- **JPEG pages are stored byte for byte.** A JFIF header is inserted
  into the cover when it has none. PNG, GIF and WebP pages are encoded as
  color JPEG, with any transparency filled in with white.
- **Layout**: the cover is shown alone. By default the first interior
  page is also shown alone, and the portrait pages after it are paired
  into two-page spreads. Landscape pages and a leftover last page are
  shown alone.
- **Metadata** comes from `ComicInfo.xml` when present; flags override
  it. A malformed `ComicInfo.xml` is ignored with a warning.

Errors name the page they concern. A page that cannot be decoded, or
that declares more than 120 megapixels, stops the conversion, and no
output file is left behind.

## File format

- [docs/container.md](docs/container.md) — the container, byte for byte
- [docs/ion.md](docs/ion.md) — the Ion encoding used and how it differs
  from the Ion specification
- [docs/book.md](docs/book.md) — the fragments that describe the book

## Credits

- jhowell's **kfxlib**, the library inside the KFX Input and KFX Output
  calibre plugins, as the reference for the KFX format.

## License

GPL v3. See [LICENSE](LICENSE).
