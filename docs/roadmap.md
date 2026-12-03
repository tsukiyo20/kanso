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

## M4 — Wenku8 (in progress)

Done:

- Add a book by its page address or number; fetch the book page and catalog over NSH's
  network stack with Sukima's user agent, decode the page's encoding, and cache the cover.
- Read chapters lazily with the parsers in `sukima-wenku8`: a chapter is read from the
  SQLite cache when it is there, else fetched and cached, and the page shows the fetch and
  its errors.
- **Download all** fills every missing chapter into SQLite, one request at a time and
  resumable, so the book can be read offline. Illustration chapters download their JPEGs
  into `illustrations/` as well.
- Illustration chapters are shown as a vertical gallery; images are cached as files with
  their URLs, paths and sizes in SQLite, so they work offline too.
- Update checks: an open book's catalog is rechecked after six hours, or on demand from
  the contents panel; chapter text is kept by URL across a refresh.
- `BookFormat::Web` and `BookSource::Wenku8` keep remote books on the same shelf and the
  same progress as imported ones.
- A `network` capability for `www.wenku8.net`, `img.wenku8.com` and the illustration host,
  plus `picker`, window and data-directory grants the app also uses.

Left:

- Login: the native form, captcha, and session cookies; then the official TXT package.
  Reading and the whole-book download above are anonymous. The site's login page
  currently shows its closure notice and has not been tested, so this may not be
  available at all.
- Exporting a downloaded book to TXT or EPUB, if it is wanted outside Sukima.
- Discovering books from inside the app (search or lists), not just a known address.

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

- Ruby and vertical writing. Both need NSH text support; see `docs/nsh-support.md`.
