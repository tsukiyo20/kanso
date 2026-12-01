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
│ crates/sukima-store      library.json                    │
├──────────────────────────────────────────────────────────┤
│ crates/sukima-core       Book · Library · ReadingProgress│
└──────────────────────────────────────────────────────────┘
```

## The model

`Book` is the shelf's metadata: id, title, author, language, format, where the
content lives, and counts. Chapters are not part of it; they are read when a book is
opened, so a library of thousands of books is still a small JSON file.

`Library` holds books by id and the reader's `ReadingProgress` for each. An id is
stable: a local book's id is derived from its canonical path, a Wenku8 book's from its
numeric id. Importing the same file twice replaces the entry and keeps progress.

A `Chapter` is either text or a list of comic pages. Comic pages stay in their ZIP and
are read one at a time: a decoded volume would not fit in memory beside the library.

## Reading a book

1. The app calls `pick_paths` (NSH's file dialog) and gets paths.
2. `sukima-formats::import` runs on `blocking`, off the engine thread: detect the
   format, parse it, return `ImportedBook` (metadata, chapters, optional cover bytes).
3. The library is saved with `sukima-store` and the shelf signal is set.
4. Opening a book re-reads the file in the background and sets `Opened` on the reader
   signal. Reading progress restores the chapter.

Parsing never blocks the UI, and a failed import becomes a notice instead of a panic.

## Deliberate choices

**No TypeScript entry.** The app is Rust from end to end (`nsh.json`'s `"rust"` and
`"root"`), so there is no JavaScript runtime in the process. NSH's Rust API is the
whole API surface we need, and it keeps start-up and memory small.

**JSON, not SQLite, for the library.** A few hundred books are a few hundred kilobytes.
One atomically replaced file has no migration story to get wrong yet; when the library
grows features that need queries (full-text search, tags), this is the piece to replace.

**Formats are parsed, not rendered.** EPUB gives chapters, not CSS. The reader owns the
typography: measure, line height, justification and spacing come from Sukima's theme, not
from the file. This is what makes books from different sources look like one library.

**Comic pages are decoded on demand.** CBZ gives entry names; the reader asks
`sukima-formats::page_bytes` for the page it shows and hands the pixels to NSH
(`ImageSrc::rgba`). Caching and prefetching the next spread come with the comic reader.

## Open questions

- **Pagination.** The reader currently scrolls a chapter. Page-by-page layout needs the
  engine's line boxes (`onTextLayout`) grouped by page height, then a page index that
  survives resizes. This is the next design step.
- **CJK typography.** Chinese prose wants a two-character first-line indent. That needs
  `text-indent` from the text engine; it was merged into NSH in December 2026 (see
  `docs/nsh-support.md`) and the reader adopts it with the release that carries it. Until
  then the reader sets paragraphs flush left.
- **Fonts.** A book face (serif CJK) should ship with the app. A full Noto Serif CJK is
  ~9 MB, so the font is subset and its license recorded before it is committed.
- **Covers.** EPUB and CBZ carry cover bytes; they need a cache directory and a file
  name derived from the book id.

## Testing

- `sukima-core`: library semantics, progress, JSON round trip.
- `sukima-formats`: decoding, heading detection, EPUB package parsing, CBZ page order,
  with fixtures built in the tests.
- `sukima-store`: save/load, atomic replace, corrupt input.
- `sukima-wenku8`: page parsers against captured HTML.
- The app itself: `nsh test` once the root's TSX test is added.
