# Roadmap

Milestones are ordered by what a reader needs next, not by what is most impressive.

## M0 — Skeleton (done)

- A Rust workspace and an NSH app mounted from `nsh.json`; GPL-3.0.
- TXT, EPUB and CBZ import on a background thread; a JSON library; the reader's shell.

## M1 — Reading a novel

- **Pagination**: group the engine's lines into pages the window's height can hold; turn
  pages with keys and gestures; keep a page index across resizes.
- A chapter list, with the current chapter in view.
- Progress restored to the page, not just the chapter.
- Keyboard: `←`/`→` pages, `⌘←`/`⌘→` chapters, space for the next page.
- A serif CJK face, subset, with its license recorded.

## M2 — The shelf

- Covers extracted from EPUB and CBZ and cached; typographic covers otherwise.
- The 2.5D shelf: spines in a row, a slight turn, a book lifting toward the pointer, with
  NSH transforms and a shader light.
- Search and sort; a continue-reading row.

## M3 — Comics

- CBZ pages decoded off the main thread, cached, the next spread prefetched.
- Single page, spread and vertical-strip modes; zoom and pan.
- Right-to-left reading direction.

## M4 — Wenku8

- Fetch the book page and catalog with NSH's network stack; read chapters with the parsers
  already in `sukima-wenku8`.
- An offline cache and update checks.
- A `network` capability naming the site's hosts.

## M5 — Typography

- Ruby and vertical writing. Both need NSH text support; see `docs/nsh-support.md`.
