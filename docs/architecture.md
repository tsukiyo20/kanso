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

## The shelf

The shelf offers what to continue, then the books themselves, standing in rows on
boards. Covers come out of the books: EPUB's `cover-image` (or its `cover` meta item)
and a CBZ's first page are written to `covers/` beside the library when a book is
imported, named by a hash of the book's id, and the book keeps that path. A book without
art gets its stable tint and its first character. The file is written atomically and an
older cover of another format is removed, so an import that changes a cover does not
confuse a lookup.

The books lean into the room with `rotate_y` and a perspective; hovering one lifts it
and turns it to face the reader. Each row sits on a board drawn at the height of the
covers. Behind the rows a shader draws a warm light that follows the pointer: the
element's `on_mouse_move` normalizes the position into a `vec2f` uniform, and the WGSL
glow redraws only when the pointer moves. `src/screens/library.rs` computes how many
books fit a row from the measured width and re-chunks on resize.

Search matches titles and authors, case aside; the sort is recent (last opened), added
or title. Both are signals, so the shelf's results rebuild as they change while the
search field itself stays put and keeps the cursor. `⌘F` puts the cursor in it and
`Escape` clears it.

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

**JSON, not SQLite, for the library.** A few hundred books are a few hundred kilobytes.
One atomically replaced file has no migration story to get wrong yet; when the library
grows features that need queries (full-text search, tags), this is the piece to replace.

**Formats are parsed, not rendered.** EPUB gives chapters, not CSS. The reader owns the
typography: measure, line height, justification and spacing come from Sukima's theme, not
from the file. This is what makes books from different sources look like one library.

**Comic pages are decoded on demand.** CBZ gives entry names; the reader asks
`sukima-formats::page_image` for the pages it shows and hands the pixels to NSH
(`ImageSrc::rgba`). The pages are decoded away from the engine thread, the last few are
kept, and the next view is decoded behind the current one.

## Open questions

- **CJK typography.** Chinese prose wants a two-character first-line indent. That needs
  `text-indent` from the text engine; it was merged into NSH in December 2026 (see
  `docs/nsh-support.md`) and the reader adopts it with the release that carries it. Until
  then the reader sets paragraphs flush left.

## Testing

- `sukima-core`: library semantics, progress, JSON round trip.
- `sukima-formats`: decoding, heading detection, EPUB package parsing, CBZ page order,
  with fixtures built in the tests.
- `sukima-store`: save/load, atomic replace, corrupt input.
- `sukima-wenku8`: page parsers against captured HTML.
- The app's pagination (`src/pagination.rs`): page counts, offsets, reflow and the
  chapter's ends, without a window.
