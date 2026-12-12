# Architecture

Kanso is a Rust application in four layers. The rule that keeps it maintainable is
simple: **only the top layer knows about NSH**. Everything below it is ordinary Rust
that can be tested without a window.

```text
┌──────────────────────────────────────────────────────────┐
│ src/            NSH app: screens, widgets, signals       │
│                 windows · text layout · input · files    │
├──────────────────────────────────────────────────────────┤
│ crates/kanso-formats    TXT · EPUB · CBZ → chapters     │
│ crates/kanso-sources    OPDS 1.2/2.0 · Source v1 JSON   │
│ crates/kanso-store      SQLite library and source cache  │
├──────────────────────────────────────────────────────────┤
│ crates/kanso-core       Book · Library · ReadingProgress│
└──────────────────────────────────────────────────────────┘
```

## The model

`Book` is the shelf's metadata: id, title, author, language, format, where the
content lives, and counts. `BookFormat::Web` marks a chapter-streamed book and
`BookSource::Remote` keeps its provider id and remote identifier, so it sits on
the same shelf as an imported one. Chapters are not part of it; they are read when
a book is opened, so a library of thousands of books is still a small database.

`Library` holds books by id and the reader's `ReadingProgress` for each. An id is
stable: a local book's id is derived from its canonical path, a remote book's from
its source and remote identifier. Importing the same file twice replaces the entry
and keeps progress.

A `Chapter` is either text or a list of comic pages. Comic pages stay in their ZIP and
are read one at a time: a decoded volume would not fit in memory beside the library.

## Reading a book

1. The app calls `pick_paths` (NSH's file dialog) and gets paths.
2. `kanso-formats::import` runs on `blocking`, off the engine thread: detect the
   format, parse it, return `ImportedBook` (metadata, chapters, optional cover bytes).
3. The book and its place are written to the SQLite store and the shelf signal is set.
4. Opening a book re-reads the file in the background and sets `Opened` on the reader
   signal. Reading progress restores the page: the saved UTF-16 offset finds the page
   that holds it once the chapter is laid out.

Parsing never blocks the UI, and a failed import becomes a notice instead of a panic.
Tasks that outlive the press that started them (opening a book, the file dialog) are
spawned under a detached owner: a task ends with the owner it was made under, and the
library's view goes away when the reader shows.

## Pagination

The text engine lays a whole chapter out as one column of lines, and a page is a window
onto it. The reader measures the height the window leaves, keeps
`floor((height - chrome) / lineHeight)` lines per page, clips the column to exactly that
many lines and moves it behind the window by `page * pageHeight`. Page boundaries are
whole lines: a page never cuts a line in half.

`src/pagination.rs` keeps the line starts the engine reports (`onTextLayout`), and answers
which page a UTF-16 offset is on and where a page starts. The reader's place is the offset
of the page's first line, not the page number: a narrower window re-breaks the lines and
changes how many pages a chapter has, but the offset still finds the page holding the
reader's text. Turning forward into a chapter opens its first page; turning back opens its
end, which the layout reports.

## Gestures

A wheel or a two-finger flick turns the page: `src/gestures.rs` adds the events of one
stream up and turns a single page when they pass a threshold. The stream ends when no
event has arrived for 140 ms, so the momentum after a flick turns nothing more and the
next flick counts again. The axis that moved further is the one meant: a horizontal flick
across a trackpad works like a vertical one.

## The interface layer

`src/ui/` is the app's visual component layer on top of `nsh/base`: the Apple
surface primitives (`surface`), buttons, menu, dialog, segmented control, radio
choices, appearance preview, icon set, title bar and token scales. Screens
compose those components; they do not import `nsh/base` controls or define
colors, radii and type sizes of their own. Colors are resolved from the theme
tokens in `theme.json`, including the app roles for selection, quiet text,
rules, reading paper and the shelf. The component rules and scales are written
down in `docs/design-system.md`.

`src/state.rs` is the store. Its signals are private; screens call tracked
reads (for bindings) and named actions (for writes), so they cannot write a
signal past the operation that owns its invariants. Async work holds the
store and writes through the same actions, or through private bookkeeping in
the store. The boundary and its reasons are in
`docs/engineering-standards.md`.

The desktop window uses an app-drawn title bar: `nsh.json` hides the system
one, `ui::titlebar` reserves the native controls' inset and provides the drag
strip, and the rail/page backgrounds reach the window edge. `⌘⇧D` opens the
developer UI gallery; it is the review surface for every shared control.

## The library

The library has two views over the same sorted and filtered books.

**Catalogue** is the default. A large flat cover (250 × 375 at 1440) sits beside the
selected book's title, summary, reading place and actions; a quiet note column carries
the cached quotation and reading record. The rest of the collection is a flat cover
index below: five columns on a wide window, three on a compact one, with the selected
card highlighted by an Apple `systemBlue` tint and focus rim.

**Archive shelf** is the second view. It is a slender isometric bank of milk-paper
volumes: each has a sheared spine, a `0.66`-projected cover face (`atan(-0.27) ≈ -15.11°`
under NSH's `ScaleX * SkewY` composition) and a top face that meet at exact shared
vertices along one depth vector. Resting spines stay pure solid paper; as a volume pulls
out to the centre its spine smoothly transitions to a high-contrast ink binding on the
UI thread. Books currently being read carry a solid `systemBlue` registration dot at the foot of
the spine. Only the centred volume, its immediate left/right neighbours and any hovered
volume mount cover art; distant queue volumes stay clean milk paper so no clipped
half-glyphs or busy art leak through the inter-spine gaps. Each volume draws its own
isometric floor shadow riding the same shallow rail curve, and an extracted volume casts
a live diagonal shadow onto its immediate right neighbour. It is still an index, not a
room: no wood, no photographic light, no plinth.

The bank moves with a horizontal drag or continuous trackpad/wheel glide and settles on
the nearest volume with a spring; hovering any resting volume peeks it forward along the
depth axis, and keyboard arrows or a press on any volume centre it too. Pressing the
centred volume opens the book-detail sheet, unfolding its cover smoothly from the
isometric plane (`skew_y`, `scale_x`) onto the flat sheet cover inside the modal's own
window layer. Multi-book collections loop infinitely inside a fixed pool framed by soft
paper-veil edge fades so the centred volume is always symmetrically flanked. The
selected volume's 3-column reading note sits directly below the stage and follows at
every detent without rebuilding the stage. The detail carries the title, summary, quote,
progress and the next three cached chapters.

`src/screens/library.rs` measures its own width and height with `on_layout`, chooses the
rail, page margins, cover sizes and the shelf scale, and rebuilds on a filter, a search,
a sort or a view switch. The collection bar's sort control is a small pop-up menu of
the three orders, checked at the current one; only the view switch sits to its right.
The shell — rail, masthead, collection bar, detail sheet — is shared; only the canvas
changes. The view is saved as `library_view` in the settings table, defaults to
`catalog`, and is also switchable with `V` or `⌘1`/`⌘2`. A search
field stays outside the dynamic canvas, so typing does not disturb the cursor. The left
rail chooses a room; `⌘F` puts the cursor in search; Return applies; Escape clears.

At 900 points the window folds the rail to 60-point icons. The catalogue switches to a
three-column cover grid and the shelf shrinks its bank; both let the page scroll instead
of clipping. The shelf is a view of the library, not a room: it has no wood, plinth or
room lighting. Its depth comes from the volumes' own top faces, spines, cover faces and
contact shadows, and its motion from the shelf's own drag/wheel spring.

Covers come out of the books: EPUB's `cover-image` (or its `cover` meta item) and a
CBZ's first page are written to `covers/` beside the library when a book is imported,
named by a hash of the book's id, and the book keeps that path. A book without art
gets one of six quiet bindings (night, paper, slate, mist, lacquer, stone) chosen by a
stable hash, with its title in the book face, its author and the small marks of an
edition. The file is written atomically and an older cover of another format is
removed, so an import that changes a cover does not confuse a lookup.

## Language and light

Every string the app shows comes from `t!` in `locales/app.yml`; the file holds English,
Simplified Chinese and Traditional Chinese under keys that name their purpose. NSH's
i18n reads the system's preferred languages unless the reader picks one; `set_locale`
changes it at once, and views that read `t!` update in place. `src/preferences.rs`
holds the two choices as small enums, applies them through NSH, and saves their keys in
the `settings` table of the library database. `AppState::new` reads them before the
first frame, so the app opens in the language and light it was left in.

The palette in `src/theme.rs` is a list of `AdaptiveColor`s: each has a light and a
dark value, so the platform switches the whole app with no work in the views. The
settings sheet offers system, light and dark; `set_color_scheme` applies the choice.
The catalogue and the shelf share the same milk paper, ink and sage accent; the shelf
adds only the quiet `shelf_*` paper tones for its spines and cover faces. There is no
second light: a view switch is a switch of layout, not of theme.

## The book face

Novels are set in a serif CJK face that ships with the app:
`assets/fonts/KansoSerifSC-Regular.woff2`, a GB 2312 subset of Noto Serif SC
renamed and cut down by `scripts/subset-font.py` (its provenance and license are in
`assets/fonts/README.md`). The `#[native_module]` function ships it with
`registry.assets(assets!())`, so the engine registers it before the first frame;
the reader names it and falls back to the system serif for the rare characters a
GB 2312 subset lacks. The interface stays in the system sans: only the page is a
book. The page asks the engine for a first-line indent of two characters
(`textIndent`, NSH 0.8), so paragraph structure never enters the text as spaces and
the saved offsets stay true.

## Finding a chapter

The chapter list is a panel over the page. It is its own region: the page under it is not
re-laid out when the list opens or closes, and the list is built when it shows. Its scroll
view carries an `ElementRef`; when the panel first lays out, it scrolls to
`chapter * rowHeight`, which is exact because rows have a fixed height.

## Online sources (OPDS & Kanso Source Protocol v1)

Kanso ships **no** site-specific scrapers. Online catalogs live in `crates/kanso-sources`,
which implements two neutral protocols documented in [docs/source-protocol.md](source-protocol.md):

1. **OPDS 1.2 (Atom/XML) & OPDS 2.0 (JSON)** with OpenSearch templates for in-app search.
   Built-in presets point to legal public-domain libraries (Standard Ebooks, Project
   Gutenberg, Internet Archive), and users can add any custom OPDS server (such as Komga,
   Kavita, or Calibre-Web). Downloaded `.epub`, `.cbz`, and `.txt` files are saved into
   `${dataDir}/downloads/` and imported as standard `BookSource::Local` library entries.
2. **Kanso Source Protocol v1 (`kanso-source-v1`)** — a minimal four-endpoint JSON contract
   for user-configured external servers that stream chapters lazily. `BookSource::Remote`
   records the provider id and remote book id (and still deserializes legacy offline-cached
   entries seamlessly).

For streamed books, the catalog, chapter text, and illustrations are cached in SQLite and
`${dataDir}/illustrations/` so previously read chapters remain available offline.
`src/source.rs` is the network transport over NSH's `fetch`, while `crates/kanso-sources`
contains pure, network-free parsers tested with synthetic fixtures.

`nsh.json` declares `capabilities.network.hosts: ["*"]` so users can reach any public OPDS
catalog or self-hosted LAN server, `fs.read` for `${dataDir}`, `picker` for local imports,
plus `windows` and `application`.

## Reading a comic

A CBZ chapter is a list of archive entries, and a page is decoded when it is shown.
`kanso-formats::page_image` reads the entry and decodes it to straight RGBA;
`src/state.rs` runs that on a worker thread, keeps the last eight pages in an LRU
(`src/comic.rs::PageCache`) and asks for the next view's pages at the same time, so a
turn rarely waits. A page that arrives after the reader moved on is dropped by the
view's token.

The stage (`src/screens/comic.rs`) fits one page or two into the measured window;
`zoom` scales that fitted size and the pan is clamped so no gap opens at an edge.
`Comic::step` moves by one page, or by two in a spread, and the chapter turns at its
ends. A spread reads left to right or right to left (`Direction`): the same pair, laid
out the other way.

The strip mode lays every page of the chapter out at the window's width, using sizes
read from the archive without decoding (`page_sizes`), and decodes only the pages the
scroll shows. Its position is the page at the top of the window, saved with the same
`Position::Page` as the other modes; only twelve decoded pages are kept around it, so
a long chapter does not fill memory.

## Deliberate choices

**No TypeScript entry.** The app is Rust from end to end (`nsh.json`'s `"rust"` and
`"root"`), so there is no JavaScript runtime in the process. NSH's Rust API is the
whole API surface we need, and it keeps start-up and memory small.

**SQLite for the library and the source cache.** Books, progress, bookmarks, cached
catalogs and chapter text are rows, not a document; a chapter download commits one row
and an update keeps the bodies of URLs that are still listed. The database lives beside
the app's `storage.json`, uses WAL, and keeps its schema version in `user_version`.
Covers, imported books and illustration JPEGs stay on disk; the cache holds text and the
image index, not image bytes or archives.

**Formats are parsed, not rendered.** EPUB gives chapters, not CSS. The reader owns the
typography: measure, line height, justification and spacing come from Kanso's theme, not
from the file. This is what makes books from different sources look like one library.

**Comic pages are decoded on demand.** CBZ gives entry names; the reader asks
`kanso-formats::page_image` for the pages it shows and hands the pixels to NSH
(`ImageSrc::rgba`). The pages are decoded away from the engine thread, the last few are
kept, and the next view is decoded behind the current one.

## Testing

- `kanso-core`: library semantics and progress.
- `kanso-formats`: decoding, heading detection, EPUB package parsing, CBZ page order,
  with fixtures built in the tests.
- `kanso-store`: books and progress round trips, schema versions, covers, the
  catalog/chapter cache and the illustration index (including refresh, deletion and an
  older-schema upgrade).
- `kanso-sources`: OPDS 1.2 (Atom/XML), OPDS 2.0 (JSON), OpenSearch template
  expansion, URL resolution and Kanso Source Protocol v1 JSON parsing.
- The app's pagination (`src/pagination.rs`): page counts, offsets, reflow and the
  chapter's ends, without a window.
