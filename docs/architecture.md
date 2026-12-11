# Architecture

Sukima is a Rust application in four layers. The rule that keeps it maintainable is
simple: **only the top layer knows about NSH**. Everything below it is ordinary Rust
that can be tested without a window.

```text
┌──────────────────────────────────────────────────────────┐
│ src/            NSH app: screens, widgets, signals       │
│                 windows · text layout · input · files    │
├──────────────────────────────────────────────────────────┤
│ crates/sukima-formats    TXT · EPUB · CBZ → chapters     │
│ crates/sukima-wenku8     Wenku8 pages → chapters         │
│ crates/sukima-store      SQLite library and source cache  │
├──────────────────────────────────────────────────────────┤
│ crates/sukima-core       Book · Library · ReadingProgress│
└──────────────────────────────────────────────────────────┘
```

## The model

`Book` is the shelf's metadata: id, title, author, language, format, where the
content lives, and counts. `BookFormat::Web` marks a remote book and
`BookSource::Wenku8` keeps its numeric id, so it sits on the same shelf as an
imported one. Chapters are not part of it; they are read when a book is opened, so a
library of thousands of books is still a small database.

`Library` holds books by id and the reader's `ReadingProgress` for each. An id is
stable: a local book's id is derived from its canonical path, a Wenku8 book's from its
numeric id. Importing the same file twice replaces the entry and keeps progress.

A `Chapter` is either text or a list of comic pages. Comic pages stay in their ZIP and
are read one at a time: a decoded volume would not fit in memory beside the library.

## Reading a book

1. The app calls `pick_paths` (NSH's file dialog) and gets paths.
2. `sukima-formats::import` runs on `blocking`, off the engine thread: detect the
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

`src/ui/` is the app's visual component layer on top of `nsh/base`: the buttons,
menu, dialog, segmented control, radio choices, appearance preview, icon set,
title bar and token scales. Screens compose those components; they do not
import `nsh/base` controls or define colors, radii and type sizes of their
own. Colors are resolved from the theme tokens in `theme.json`, including the
app roles for the rail, selection, quiet text, rules and the shelf. The
component rules and scales are written down in `docs/design-system.md`.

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
card marked by a top rule rather than a lift or shadow. Covers, cards and controls use
hard 1 px rules and a paper offset only — no photographic light, halos or shelf plinth.

**Archive shelf** is the second view. It is a slender isometric bank of milk-paper
volumes: each has a sheared spine, a `0.66`-projected cover face (`atan(-0.27) ≈ -15.11°`
under NSH's `ScaleX * SkewY` composition) and a top face that meet at exact shared
vertices along one depth vector. Resting spines stay pure solid paper; as a volume pulls
out to the centre its spine smoothly transitions to a high-contrast ink binding on the
UI thread. Books currently being read carry a solid sage registration dot at the foot of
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
`assets/fonts/SukimaSerifSC-Regular.woff2`, a GB 2312 subset of Noto Serif SC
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

## Reading from Wenku8

A Wenku8 book has no file of its own. `BookSource::Wenku8` keeps its numeric id and
`BookFormat::Web` tells the shelf it is a web book. Adding one takes a page address or a
number (`sukima_wenku8::parse_book_id`), fetches the book page, reads its title, author,
cover and catalog address, then fetches the catalog. The cover is downloaded once and
stored beside the other covers.

The catalog and chapter text are cached in SQLite, beside the library. A catalog row
keeps its URL and check time; a chapter row keeps its heading, order, URL, optional body
and fetch time, keyed by URL. A refresh updates headings and order in place, so chapter
text for a URL the site still lists survives; URLs the site dropped are deleted with
their text. The store never loads every body into memory: `cached_catalog` reports which
chapters have text, and `cached_chapter` reads the one the reader asks for. A remote book
therefore opens from the cache immediately and works offline, chapter by chapter.

Illustration chapters have images instead of text. Their URLs, positions, files and pixel
sizes live in `remote_images`; the encoded JPEGs live in `illustrations/` beside the
covers. The database never holds the bytes. A fetched chapter page fills the image rows,
and the reader then fetches the missing files one at a time, updating the gallery as each
arrives; a complete chapter gets an empty body row so a whole-book download sees it as
done. `sukima_formats::image_dimensions` reads each image's size before it is displayed,
so the gallery can reserve the right height without decoding every picture into memory.

Chapters are fetched lazily. `OpenedChapter` has a heading, an optional body and its
illustrations: a local book fills every body when it is imported, while a remote book
starts with none and names the URL each body comes from. Opening a book, turning a chapter
or picking one from the contents calls `AppState::ensure_chapter`: it reads the body and
image rows from SQLite when they are there, else fetches the chapter and writes them back.
A request in flight is not repeated; a late answer for a chapter the reader has left is
kept in the list, so going back does not fetch it again. A text chapter that could not be
fetched shows why and offers a retry; an illustration chapter shows its placeholders and
the same kind of notice if an image fails.

**Download all** in the contents panel loops over the catalog's chapters whose body is
missing. A text chapter is fetched and committed; an illustration chapter fetches its page
and then each missing image, and is marked done only when every image is stored. The delay
between requests is deliberate, and the transport retries a 429, a 5xx or a dropped
connection with a growing pause; Wenku8 rate-limits a burst. A download that is interrupted
keeps what it already wrote, and the next one resumes from the first missing chapter or
image.

A cached catalog older than six hours is checked again when its book is opened; the
contents panel's **Check** asks for it explicitly. The fetched catalog is merged by URL
and the reader stays on the chapter URL they were on. A catalog that cannot be fetched,
because the app is offline, leaves the cached one in place.

`src/source.rs` is the transport. It calls NSH's `fetch` with Sukima's own user agent and
decodes the response with `sukima_wenku8::decode_page`, which follows the page's `charset`
(GBK, GB2312, Big5, UTF-8; GB18030 when it says nothing). The parsers themselves never
touch the network, so they are tested against synthetic markup without a connection.

`nsh.json` declares only what the app uses: `network` for `www.wenku8.net`,
`img.wenku8.com` and `pic.777743.xyz` (the illustration host), `fs.read` for `${dataDir}`
(covers and illustrations are local images), `picker` for imports, plus `windows` and
`application` for the window itself. Declaring capabilities turns everything else off,
which is why imports and the window are listed too.

## Reading a comic

A CBZ chapter is a list of archive entries, and a page is decoded when it is shown.
`sukima-formats::page_image` reads the entry and decodes it to straight RGBA;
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
typography: measure, line height, justification and spacing come from Sukima's theme, not
from the file. This is what makes books from different sources look like one library.

**Comic pages are decoded on demand.** CBZ gives entry names; the reader asks
`sukima-formats::page_image` for the pages it shows and hands the pixels to NSH
(`ImageSrc::rgba`). The pages are decoded away from the engine thread, the last few are
kept, and the next view is decoded behind the current one.

## Testing

- `sukima-core`: library semantics and progress.
- `sukima-formats`: decoding, heading detection, EPUB package parsing, CBZ page order,
  with fixtures built in the tests.
- `sukima-store`: books and progress round trips, schema versions, covers, the
  catalog/chapter cache and the illustration index (including refresh, deletion and an
  older-schema upgrade).
- `sukima-wenku8`: GBK decoding, book ids, and page parsers, including illustration pages,
  against synthetic markup shaped like captured pages.
- The app's pagination (`src/pagination.rs`): page counts, offsets, reflow and the
  chapter's ends, without a window.
