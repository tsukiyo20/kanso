# Roadmap

Milestones are ordered by what a reader needs next, not by what is most impressive.

## M0 — Skeleton (done)

- A Rust workspace and an NSH app mounted from `nsh.json`; GPL-3.0.
- TXT, EPUB and CBZ import on a background thread; a saved library; the reader's shell.

## M1 — Reading a novel

Done:

- **Pagination**: the engine's lines are grouped into pages the window's height can hold,
  and the page survives a resize by keeping the reader's text offset.
- Progress restored to the page, not just the chapter.
- Keyboard: `←`/`→` pages, `⌘←`/`⌘→` chapters, space for the next page.
- A chapter list, with the current chapter in view.
- A wheel or trackpad flick turns the page, one page per gesture.
- A serif CJK book face, subset to GB 2312, shipped with its license.
- The two-character first-line indent, on the engine's own `textIndent` (shipped in
  NSH 0.8).

## M2 — The library (done)

- Covers extracted from EPUB and CBZ and cached; typographic covers otherwise.
- Two views of the same books: a catalogue with one large cover, the reading note and
  a flat cover index, and a flat isometric archive shelf. The view is remembered.
- Search, filters and sort; the selected book's place, quote and progress are shared by
  both views.
- Responsive layouts: a full rail at desktop, a three-column cover index at compact, and
  a scaled shelf bank rather than a clipped room.
- A book-detail sheet with a scrim, motion, a focus trap and focus return.

## M3 — Comics (done)

- CBZ pages decoded off the main thread, cached, the next spread prefetched.
- Single page, spread and vertical-strip modes; zoom and pan.
- Right-to-left reading direction.

## M4 — Online Sources (done)

Done:

- Neutral catalog crate (`kanso-sources`) implementing **OPDS 1.2 (Atom/XML)**,
  **OPDS 2.0 (JSON)**, OpenSearch / RFC 6570 search templates, and **Kanso Source
  Protocol v1** (`manifest`, `browse`/`search`, `book`, `chapter`) with zero
  site-specific scrapers in the reader.
- Built-in public-domain OPDS presets (Project Gutenberg, Ebooks libres et
  gratuits, The Anarchist Library) with in-app discovery, search, and one-click
  EPUB/CBZ/TXT download into the local library.
- User-configurable sources supporting anonymous access, HTTP Basic Auth,
  Bearer Token, and Custom HTTP Headers, plus `HTTP 401/403` `login_url`
  handoff to the system browser for manual sign-in and human verification.
- Lazy chapter streaming and offline SQLite / illustration caching for
  `BookFormat::Web` (`BookSource::Remote`) books, resumable whole-book download,
  and periodic catalog refresh.
- Exporting a downloaded book to TXT or EPUB remains optional future work.

## M5 — Languages and light (done)

- English, Simplified Chinese and Traditional Chinese, following the system or chosen
  in Settings; every string and user-facing error is translated.
- A `settings` table in SQLite remembers the language and the appearance; both apply
  before the first frame.
- Light, dark and system appearance through adaptive colors, with a settings sheet that
  changes them at once.
- An Apple-inspired archive: a quiet left rail, a continuous header, and two views of
  the same books — a catalogue with a large cover and flat cover index, and a flat
  isometric shelf — with the view remembered per reader.
- A responsive layout: the catalogue grows a 3-column index, the shelf scales its bank,
  the rail folds to icons, and the page scrolls instead of clipping; the settings sheet
  scrolls in a short window.

## M6 — Typography

- Per-book presets, installed font names, wide facing columns, offline OpenCC conversion and macOS page speech are available.
- Vertical text uses a right-to-left grapheme grid. Ruby readings are inline. Native ruby positioning and vertical selection still depend on text support in NSH. See [NSH support](nsh-support.md).
- The [Chinese reading guide](reading-guide.zh-CN.md) covers the sample collection, volume navigation, story cards, comic tools, privacy, upgrade and test procedures.
